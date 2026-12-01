//! Exercise the dispatcher against a local mock API.

use clap::Parser;
use serde_json::{Value, json};
use std::time::Duration;
use wiremock::matchers::{body_json, header, method, path};

use crate::commands::schema;
use crate::output::{self, OutputFormat};
use crate::params::SchemaParams;
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::cli::Cli;
use crate::error::CliError;

const MARKETS: &str = include_str!("../../tests/fixtures/markets.json");

async fn run(server: &MockServer, args: &[&str]) -> Result<Value, CliError> {
    let mut cli = Cli::try_parse_from(["pascal", "market"].into_iter().chain(args.iter().copied()))
        .expect("parse command");
    let success = super::run_at(&mut cli, &server.uri(), None).await?;
    Ok(serde_json::to_value(success).expect("serialize response"))
}

async fn serve(method_name: &str, endpoint: &str, status: u16, body: &str) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method(method_name))
        .and(path(endpoint))
        .respond_with(ResponseTemplate::new(status).set_body_raw(body, "application/json"))
        .expect(1)
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn account_reads_default_to_config_and_explicit_owners_bypass_it() {
    let owner = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";
    let other = "11111111111111111111111111111111";
    let dir = std::env::temp_dir().join(format!("pascal-read-defaults-{}", std::process::id()));
    std::fs::create_dir(&dir).expect("directory");
    let config = dir.join("config.json");
    std::fs::write(
        &config,
        json!({"owner":owner,"trading_private_key":"08".repeat(32)}).to_string(),
    )
    .expect("config");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let private = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(&config, private).expect("permissions");
    }
    let fixtures: Value =
        serde_json::from_str(include_str!("../../tests/fixtures/reads.json")).expect("examples");
    let server = MockServer::start().await;
    for (operation, suffix, sample) in [
        ("get", "", "account"),
        ("fills", "/fills", "fills"),
        ("transfers", "/transfers", "transfers"),
    ] {
        for target in [owner, other] {
            Mock::given(method("GET"))
                .and(path(format!("/api/v1/accounts/{target}{suffix}")))
                .respond_with(ResponseTemplate::new(200).set_body_json(&fixtures[sample]))
                .expect(1)
                .mount(&server)
                .await;
        }
        let mut cli = Cli::try_parse_from([
            "pascal",
            "account",
            operation,
            "--config",
            config.to_str().expect("path"),
        ])
        .expect("default owner");
        super::run_at(&mut cli, &server.uri(), None)
            .await
            .expect("read without key file");
        let mut cli = Cli::try_parse_from([
            "pascal",
            "account",
            operation,
            "--owner",
            other,
            "--config",
            "/nonexistent/unused-config.json",
        ])
        .expect("explicit owner");
        super::run_at(&mut cli, &server.uri(), None)
            .await
            .expect("explicit public read without config");
    }
    let history: Value = serde_json::from_str(include_str!("../../tests/fixtures/history.json"))
        .expect("history examples");
    for (operation, version, endpoint, sample) in [
        (
            "position-history",
            "v2",
            "position-instances",
            "position_history",
        ),
        ("resolutions", "v1", "position-resolutions", "resolutions"),
        ("pnl", "v1", "history", "pnl"),
        ("pnl-movers", "v1", "pnl-movers", "pnl_movers"),
    ] {
        Mock::given(method("GET"))
            .and(path(format!("/api/{version}/accounts/{owner}/{endpoint}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(&history[sample]))
            .expect(1)
            .mount(&server)
            .await;
        let mut args = vec![
            "pascal",
            "account",
            operation,
            "--config",
            config.to_str().expect("path"),
        ];
        if operation == "pnl-movers" {
            args.extend(["--window", "7d"]);
        }
        let mut cli = Cli::try_parse_from(args).expect("default owner");
        super::run_at(&mut cli, &server.uri(), None)
            .await
            .expect("history without key file");
    }
    std::fs::remove_dir_all(dir).expect("cleanup");
}

#[tokio::test]
async fn list_ranks_by_volume_limits_and_keeps_unknown_fields() {
    let mut payload: Value = serde_json::from_str(MARKETS).expect("fixture");
    payload["data"][1]["future_field"] = json!({"enabled": true});
    let server = serve("GET", "/api/v1/markets", 200, &payload.to_string()).await;

    let value = run(&server, &["list", "--limit", "1"]).await.expect("list");
    validate_response("market list", &value);
    let market = &value["data"][0];
    assert_eq!(market["symbol"], "EXAMPLE.ALICE");
    assert_eq!(market["future_field"], json!({"enabled": true}));
    assert_eq!(market["display_attributes"]["reference"]["kind"], "polygon");
    assert_eq!(
        market["stats"]["all_time"]["taker_buy_volume"],
        "9007199254740993"
    );
    assert_eq!(
        value["meta"],
        json!({
            "schema_version": 2,
            "seq": "9007199254740993",
            "state_time_ms": "1791900000000",
            "server_time_ms": "1791900000010",
            "total": 2,
            "truncated": true
        })
    );
}

#[tokio::test]
async fn get_finds_the_exact_symbol() {
    let mut payload: Value = serde_json::from_str(MARKETS).expect("fixture");
    payload["data"][1]["resolution"] = json!({"price":"1.000000", "seq":"9007199254740994", "market_resolution_ts_ms":"1792000000000"});
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/markets/search"))
        .and(body_json(json!({"symbols": ["EXAMPLE.ALICE"]})))
        .and(header(
            "user-agent",
            concat!("pascal-cli/", env!("CARGO_PKG_VERSION")),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(&payload))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/v1/markets/search"))
        .and(body_json(json!({"symbols": ["EXAMPLE.CAROL"]})))
        .respond_with(ResponseTemplate::new(200).set_body_json(&payload))
        .expect(1)
        .mount(&server)
        .await;

    let value = run(&server, &["get", "example.alice"]).await.expect("get");
    assert_eq!(value["data"]["symbol"], "EXAMPLE.ALICE");
    validate_response("market get", &value);
    assert_eq!(value["data"]["resolution"]["price"], "1.000000");

    let error = run(&server, &["get", "EXAMPLE.CAROL"])
        .await
        .expect_err("missing");
    assert_eq!(error.code, "SYMBOL_NOT_FOUND");
}

#[tokio::test]
async fn errors_keep_api_codes_and_flag_unexpected_responses() {
    let missing_field = r#"{"status":"success","data":[{"symbol":"EXAMPLE.ALICE"}]}"#;
    for (status, body, code, retryable) in [
        (
            503,
            r#"{"status":"error","data":{"code":"NOT_READY","message":"Try again"}}"#,
            "NOT_READY",
            true,
        ),
        (
            400,
            r#"{"status":"error","data":{"code":"INVALID_REQUEST","message":"Bad"}}"#,
            "INVALID_REQUEST",
            false,
        ),
        (429, "Too many requests", "HTTP_429", true),
        (200, missing_field, "INVALID_RESPONSE", false),
        (200, "not JSON", "INVALID_RESPONSE", false),
        (
            200,
            r#"{"status":"success","data":{}}"#,
            "INVALID_RESPONSE",
            false,
        ),
        (503, MARKETS, "HTTP_503", true),
        (
            200,
            r#"{"status":"error","data":{"code":"NOT_READY","message":"Later"}}"#,
            "NOT_READY",
            true,
        ),
        (
            200,
            r#"{"status":"error","data":{"code":"FUTURE_ERROR","message":"Unknown"}}"#,
            "FUTURE_ERROR",
            false,
        ),
        (
            429,
            r#"{"status":"error","data":{"code":"FUTURE_ERROR","message":"Unknown"}}"#,
            "FUTURE_ERROR",
            true,
        ),
    ] {
        let server = serve("GET", "/api/v1/markets", status, body).await;
        let error = run(&server, &["list"]).await.expect_err("API failure");
        assert_eq!((error.code.as_str(), error.retryable), (code, retryable));
    }
}

fn validate_response(name: &str, response: &Value) {
    let catalog = schema::run(&SchemaParams { command: vec![] }).expect("catalog");
    let command = catalog
        .data
        .commands
        .iter()
        .find(|c| c.command == name)
        .expect("command");
    let validator = jsonschema::validator_for(&catalog.data.success).expect("success envelope");
    validator
        .validate(response)
        .expect("response conforms to published schema");
    let data_validator =
        jsonschema::validator_for(&command.output).expect("standalone data schema");
    data_validator
        .validate(&response["data"])
        .expect("data conforms to standalone schema");
    let mut invalid = response.clone();
    invalid["ok"] = json!(false);
    assert!(
        !validator.is_valid(&invalid),
        "success must require ok=true"
    );
    invalid = response.clone();
    invalid["meta"]["schema_version"] = json!(1);
    assert!(
        !validator.is_valid(&invalid),
        "contract version is constrained"
    );
}

#[tokio::test]
async fn volume_sort_is_exact_breaks_ties_and_keeps_missing_stats_last() {
    let fixture: Value = serde_json::from_str(MARKETS).expect("fixture");
    let market = |symbol: &str, counts: Option<(&str, &str)>| {
        let mut value = fixture["data"][0].clone();
        value["symbol"] = json!(symbol);
        if let Some((buy, sell)) = counts {
            value["stats"]["last_24h"]["taker_buy_volume"] = json!(buy);
            value["stats"]["last_24h"]["taker_sell_volume"] = json!(sell);
        } else {
            value.as_object_mut().expect("object").remove("stats");
        }
        value
    };
    let payload = json!({"status":"success", "data": [
        market("EXAMPLE.MISSING", None),
        market("EXAMPLE.TIE_B", Some(("10", "0"))),
        market("EXAMPLE.BIG_B", Some(("18446744073709551615", "18446744073709551614"))),
        market("EXAMPLE.TIE_A", Some(("4", "6"))),
        market("EXAMPLE.BIG_A", Some(("18446744073709551615", "18446744073709551615"))),
        market("EXAMPLE.ZERO", Some(("0", "0")))
    ]});
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/markets"))
        .respond_with(ResponseTemplate::new(200).set_body_json(payload))
        .expect(3)
        .mount(&server)
        .await;
    let value = run(&server, &["list"]).await.expect("list");
    let symbols = |v: &Value| {
        v["data"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|m| m["symbol"].as_str().expect("symbol").to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        symbols(&value),
        [
            "EXAMPLE.BIG_A",
            "EXAMPLE.BIG_B",
            "EXAMPLE.TIE_A",
            "EXAMPLE.TIE_B",
            "EXAMPLE.ZERO",
            "EXAMPLE.MISSING"
        ]
    );
    let value = run(&server, &["list", "--limit", "1"])
        .await
        .expect("limited list");
    assert_eq!(symbols(&value), ["EXAMPLE.BIG_A"]);
    assert_eq!(value["meta"]["total"], 6);
    assert_eq!(value["meta"]["truncated"], true);
    let value = run(&server, &["list", "--sort", "symbol"])
        .await
        .expect("symbol list");
    assert_eq!(
        symbols(&value),
        [
            "EXAMPLE.BIG_A",
            "EXAMPLE.BIG_B",
            "EXAMPLE.MISSING",
            "EXAMPLE.TIE_A",
            "EXAMPLE.TIE_B",
            "EXAMPLE.ZERO"
        ]
    );
}

#[tokio::test]
async fn request_timeout_is_enforced_without_retrying() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/markets"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(MARKETS, "application/json")
                .set_delay(Duration::from_secs(2)),
        )
        .expect(1)
        .mount(&server)
        .await;
    let error = run(&server, &["list", "--timeout", "1"])
        .await
        .expect_err("timeout");
    assert_eq!(error.code, "TIMEOUT");
    assert!(error.retryable);
    assert_eq!(error.exit_code, 1);
}

#[tokio::test]
async fn rendering_preserves_json_and_sanitizes_only_the_human_view() {
    let mut payload: Value = serde_json::from_str(MARKETS).expect("fixture");
    payload["data"][1]["display_attributes"]["event_description"] =
        json!("Example\nelection\t\u{1b}[31m");
    payload["data"][1]["display_attributes"]["future_nested"] = json!({"new": [true, null]});
    payload["data"][1]["best_ask"] = Value::Null;
    let server = serve("GET", "/api/v1/markets", 200, &payload.to_string()).await;
    let mut cli = Cli::try_parse_from(["pascal", "market", "list", "--limit", "1"]).expect("parse");
    let result = super::run_at(&mut cli, &server.uri(), None)
        .await
        .expect("result");
    let mut json_bytes = Vec::new();
    output::write_success(&mut json_bytes, &result, OutputFormat::Json).expect("JSON");
    let value: Value = serde_json::from_slice(&json_bytes).expect("JSON response");
    assert_eq!(value["data"][0], payload["data"][1]);
    assert!(
        !value["data"][0]
            .as_object()
            .expect("object")
            .contains_key("listing_ts_ms")
    );
    validate_response("market list", &value);
    let mut table = Vec::new();
    output::write_success(&mut table, &result, OutputFormat::Table).expect("table");
    let table = String::from_utf8(table).expect("UTF-8");
    assert_eq!(table.lines().count(), 2);
    assert!(!table.contains('\t') && !table.contains('\u{1b}'));
    assert!(table.contains("EXAMPLE.ALICE"));
}

#[tokio::test]
async fn empty_market_list_is_a_success_in_both_formats() {
    let server = serve(
        "GET",
        "/api/v1/markets",
        200,
        r#"{"status":"success","data":[]}"#,
    )
    .await;
    let mut cli = Cli::try_parse_from(["pascal", "market", "list"]).expect("parse");
    let result = super::run_at(&mut cli, &server.uri(), None)
        .await
        .expect("empty result");
    let value = serde_json::to_value(&result).expect("serialize");
    assert_eq!(value["data"], json!([]));
    assert_eq!(value["meta"]["total"], 0);
    assert_eq!(value["meta"]["truncated"], false);
    validate_response("market list", &value);
    let mut table = Vec::new();
    output::write_success(&mut table, &result, OutputFormat::Table).expect("table");
    assert_eq!(table, b"No results found.\n");
}
