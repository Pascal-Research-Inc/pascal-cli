//! Doctor reports each thing that can stop an order, with a fix; errors carry hints.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use pascal_cli::{
    api::Client,
    commands::{CommandResult, doctor, schema},
    credentials::{Credentials, Source},
    error::{Category, CliError},
    mcp::Server,
    output::{self, OutputFormat},
    params::{SchemaParams, orders::UsdAmount},
};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

fn credentials() -> Credentials {
    Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32], Source::ConfigFile)
        .expect("key")
}

fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_millis(),
    )
    .expect("milliseconds")
}

struct Account {
    clock_offset_ms: i64,
    geo_status: &'static str,
    key_days_left: Option<i64>,
    collateral: &'static str,
}

async fn serve(account: Account) -> MockServer {
    let examples: Value =
        serde_json::from_str(include_str!("fixtures/reads.json")).expect("examples");
    let server = MockServer::start().await;
    let time = (now_ms() + account.clock_offset_ms).to_string();
    let mount = |endpoint: String, body: Value| {
        Mock::given(method("GET"))
            .and(path(endpoint))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
    };
    mount(
        "/api/v1/time".into(),
        json!({"status":"success","data":{"server_time_ms":time}}),
    )
    .mount(&server)
    .await;
    mount(
        "/api/v1/geo-restrictions".into(),
        json!({"status":"success","data":{"status":account.geo_status}}),
    )
    .mount(&server)
    .await;
    let mut keys = examples["trading_keys"].clone();
    match account.key_days_left {
        Some(days) => {
            keys["data"][0]["expiration_ts_ms"] = json!((now_ms() + days * DAY_MS).to_string())
        }
        None => keys["data"] = json!([]),
    }
    mount(format!("/api/v1/accounts/{OWNER}/trading-keys"), keys)
        .mount(&server)
        .await;
    let mut snapshot = examples["account"].clone();
    snapshot["data"]["collateral_usd"] = json!(account.collateral);
    mount(format!("/api/v1/accounts/{OWNER}"), snapshot)
        .mount(&server)
        .await;
    server
}

async fn run(server: &MockServer, credentials: Result<&Credentials, CliError>) -> (Value, u8) {
    run_with_limit(server, credentials, Ok(None)).await
}

async fn run_with_limit(
    server: &MockServer,
    credentials: Result<&Credentials, CliError>,
    limit: Result<Option<UsdAmount>, String>,
) -> (Value, u8) {
    let client = Client::new(&server.uri(), Duration::from_secs(2)).expect("client");
    let result = doctor::run(&client, credentials, limit)
        .await
        .expect("report");
    let result = CommandResult::Doctor(Box::new(result));
    let mut human = Vec::new();
    output::write_success(&mut human, &result, OutputFormat::Table).expect("table");
    let human = String::from_utf8(human).expect("text");
    assert!(human.contains("Ready to trade.") || human.contains("Not ready to trade."));
    let value = serde_json::to_value(&result).expect("JSON");
    let catalog =
        serde_json::to_value(schema::run(&SchemaParams { command: vec![] }).expect("catalog"))
            .expect("JSON");
    let command = catalog["data"]["commands"]
        .as_array()
        .expect("commands")
        .iter()
        .find(|c| c["command"] == "doctor")
        .expect("doctor");
    jsonschema::validator_for(&command["output"])
        .expect("output schema")
        .validate(&value["data"])
        .expect("report conforms");
    (value["data"].clone(), result.exit_code())
}

fn statuses(report: &Value) -> Vec<(String, String)> {
    report["checks"]
        .as_array()
        .expect("checks")
        .iter()
        .map(|c| {
            (
                c["name"].as_str().expect("name").into(),
                c["status"].as_str().expect("status").into(),
            )
        })
        .collect()
}

fn find<'a>(report: &'a Value, name: &str) -> &'a Value {
    report["checks"]
        .as_array()
        .expect("checks")
        .iter()
        .find(|c| c["name"] == name)
        .expect("check")
}

#[tokio::test]
async fn a_ready_account_passes_every_check() {
    let server = serve(Account {
        clock_offset_ms: 0,
        geo_status: "unrestricted",
        key_days_left: Some(30),
        collateral: "100.000000",
    })
    .await;
    let credentials = credentials();
    let (report, exit) = run(&server, Ok(&credentials)).await;
    assert_eq!(report["ready"], true);
    assert_eq!(exit, 0);
    assert_eq!(
        statuses(&report),
        [
            ("api_clock".into(), "ok".into()),
            ("region".into(), "ok".into()),
            ("credentials".into(), "ok".into()),
            ("trading_key".into(), "ok".into()),
            ("collateral".into(), "ok".into()),
            ("open_orders".into(), "ok".into()),
            ("order_limit".into(), "ok".into()),
        ]
    );
    assert_eq!(
        find(&report, "order_limit")["detail"],
        "no per-order limit is set"
    );
    assert_eq!(
        find(&report, "open_orders")["detail"],
        "1 open orders in 1 markets"
    );
    assert!(
        report["checks"]
            .as_array()
            .expect("checks")
            .iter()
            .all(|c| c.get("remedy").is_none())
    );
}

#[tokio::test]
async fn problems_come_with_fixes_and_only_failures_block_trading() {
    // A skewed clock fails; an expiring key and an empty account only warn.
    let server = serve(Account {
        clock_offset_ms: -10_000,
        geo_status: "close_only",
        key_days_left: Some(2),
        collateral: "0.000000",
    })
    .await;
    let credentials = credentials();
    let (report, exit) = run(&server, Ok(&credentials)).await;
    assert_eq!(report["ready"], false);
    assert_eq!(exit, 1);
    let clock = find(&report, "api_clock");
    assert_eq!(clock["status"], "fail");
    assert!(
        clock["detail"]
            .as_str()
            .expect("detail")
            .contains("ahead of Pascal's")
    );
    assert_eq!(
        clock["remedy"],
        "Enable automatic time sync on this machine."
    );
    assert_eq!(find(&report, "region")["status"], "warn");
    assert_eq!(find(&report, "trading_key")["status"], "warn");
    assert_eq!(find(&report, "collateral")["status"], "warn");

    // An unregistered key fails with the same hint its error carries.
    let server = serve(Account {
        clock_offset_ms: 0,
        geo_status: "unrestricted",
        key_days_left: None,
        collateral: "5.000000",
    })
    .await;
    let (report, exit) = run(&server, Ok(&credentials)).await;
    assert_eq!(exit, 1);
    let key = find(&report, "trading_key");
    assert_eq!(key["status"], "fail");
    assert!(
        key["remedy"]
            .as_str()
            .expect("remedy")
            .contains("pascal auth configure")
    );
}

#[tokio::test]
async fn missing_credentials_skip_the_checks_that_need_them() {
    let server = serve(Account {
        clock_offset_ms: 0,
        geo_status: "unrestricted",
        key_days_left: Some(30),
        collateral: "1.000000",
    })
    .await;
    let missing = CliError::new(
        Category::Validation,
        "CREDENTIALS",
        "cannot read configuration",
    );
    let (report, exit) = run(&server, Err(missing)).await;
    assert_eq!(exit, 1);
    assert_eq!(
        statuses(&report),
        [
            ("api_clock".into(), "ok".into()),
            ("region".into(), "ok".into()),
            ("credentials".into(), "fail".into()),
            ("trading_key".into(), "skipped".into()),
            ("collateral".into(), "skipped".into()),
            ("open_orders".into(), "skipped".into()),
            ("order_limit".into(), "ok".into()),
        ]
    );
    assert!(
        find(&report, "credentials")["remedy"]
            .as_str()
            .expect("remedy")
            .contains("pascal auth configure --owner OWNER")
    );

    // Without --enable-trading, MCP's doctor says how to enable it, and it reports
    // the server's own order limit.
    let mcp = Server::new(Client::new(&server.uri(), Duration::from_secs(2)).expect("client"))
        .with_max_order_usd(Some("50".parse().expect("limit")));
    let result = mcp
        .call("pascal_doctor", serde_json::Map::new())
        .await
        .expect("tool result");
    let report = result.structured_content.expect("report")["data"].clone();
    assert_eq!(
        find(&report, "credentials")["remedy"],
        "Start the server with `pascal mcp --enable-trading`."
    );
    assert_eq!(
        find(&report, "order_limit")["detail"],
        "each order may lock at most 50.000000 USD of collateral"
    );
}

#[tokio::test]
async fn an_invalid_order_limit_fails_with_its_fix() {
    let server = serve(Account {
        clock_offset_ms: 0,
        geo_status: "unrestricted",
        key_days_left: Some(30),
        collateral: "1.000000",
    })
    .await;
    let credentials = credentials();
    let (report, exit) = run_with_limit(
        &server,
        Ok(&credentials),
        Err("PASCAL_CLI_MAX_ORDER_USD is invalid: expected a USD amount".into()),
    )
    .await;
    assert_eq!(exit, 1);
    let limit = find(&report, "order_limit");
    assert_eq!(limit["status"], "fail");
    assert!(
        limit["remedy"]
            .as_str()
            .expect("remedy")
            .contains("PASCAL_CLI_MAX_ORDER_USD")
    );
}

#[tokio::test]
async fn geo_restrictions_warn_on_close_only_and_fail_when_order_placement_is_blocked() {
    let credentials = credentials();

    let close_only = serve(Account {
        clock_offset_ms: 0,
        geo_status: "close_only",
        key_days_left: Some(30),
        collateral: "100.000000",
    })
    .await;
    let (report, exit) = run(&close_only, Ok(&credentials)).await;
    assert_eq!(report["ready"], true);
    assert_eq!(exit, 0);
    let region = find(&report, "region");
    assert_eq!(region["status"], "warn");
    assert!(
        region["detail"]
            .as_str()
            .expect("detail")
            .contains("GEO_RESTRICTED")
    );
    assert!(region["remedy"].is_string());

    for status in ["trading_restricted", "withdraw_only", "blocked"] {
        let restricted = serve(Account {
            clock_offset_ms: 0,
            geo_status: status,
            key_days_left: Some(30),
            collateral: "100.000000",
        })
        .await;
        let (report, exit) = run(&restricted, Ok(&credentials)).await;
        assert_eq!(report["ready"], false, "{status}");
        assert_eq!(exit, 1, "{status}");
        let region = find(&report, "region");
        assert_eq!(region["status"], "fail", "{status}");
        assert!(region["remedy"].is_string(), "{status}");
    }
}

#[test]
fn errors_with_one_known_fix_carry_a_hint() {
    for (code, phrase) in [
        ("CLIENT_TS_EXPIRED", "time sync"),
        ("CLIENT_TS_TOO_FAR_IN_FUTURE", "time sync"),
        ("UNAUTHORIZED", "pascal doctor"),
        ("TRADING_KEY_EXPIRED", "renew a trading key"),
        ("INSUFFICIENT_COLLATERAL", "pascal account get"),
    ] {
        let error = CliError::new(Category::Api, code, "rejected");
        assert!(
            error.hint.as_deref().expect("hint").contains(phrase),
            "{code}"
        );
        let failure =
            serde_json::to_value(pascal_cli::response::Failure::new(&error)).expect("JSON");
        assert!(failure["error"]["hint"].is_string());
    }
    let error = CliError::new(Category::Api, "SYMBOL_NOT_FOUND", "no market");
    assert!(error.hint.is_none());
    assert!(
        serde_json::to_value(&error)
            .expect("JSON")
            .get("hint")
            .is_none()
    );
}
