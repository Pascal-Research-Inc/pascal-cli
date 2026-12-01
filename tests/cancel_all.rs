//! Cancelling every market sends one mass cancel per market with open orders, 10 per
//! request, and reports each market on its own.

use std::process::Command as Process;
use std::time::Duration;

use clap::Parser;
use pascal_cli::{
    api::Client,
    cli::Cli,
    commands::{self, CommandResult, schema},
    credentials::{Credentials, Source},
    error::CliError,
    mcp::Server,
    output::{self, OutputFormat},
    params::SchemaParams,
};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, Request, ResponseTemplate,
    matchers::{method, path},
};

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";

fn credentials() -> Credentials {
    Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32], Source::ConfigFile)
        .expect("key")
}

fn symbols(count: usize) -> Vec<String> {
    (0..count).map(|i| format!("MARKET_{i}.YES")).collect()
}

/// A snapshot with two open orders in each market, and a mass-cancel endpoint that
/// cancels one order per requested market. Requests holding `failing` return 503.
async fn serve(markets: &[String], failing: Option<&str>) -> MockServer {
    let examples: Value =
        serde_json::from_str(include_str!("fixtures/reads.json")).expect("examples");
    let template = examples["account"]["data"]["orders"][0].clone();
    let order = move |symbol: &str| {
        let mut order = template.clone();
        order["symbol"] = json!(symbol);
        order
    };
    let mut snapshot = examples["account"].clone();
    snapshot["data"]["orders"] = markets
        .iter()
        .flat_map(|symbol| [order(symbol), order(symbol)])
        .collect();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/accounts/{OWNER}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(snapshot))
        .mount(&server)
        .await;
    let failing = failing.map(str::to_owned);
    Mock::given(method("POST"))
        .and(path("/api/v1/mass-cancels"))
        .respond_with(move |request: &Request| {
            let body: Value = serde_json::from_slice(&request.body).expect("body");
            let items = body.as_array().expect("items");
            if items.iter().any(|item| Some(item["symbol"].as_str().expect("symbol")) == failing.as_deref()) {
                return ResponseTemplate::new(503);
            }
            let results: Vec<_> = items
                .iter()
                .map(|item| {
                    json!({"status":"success","data":{"orders":[order(item["symbol"].as_str().expect("symbol"))]},"seq":"1"})
                })
                .collect();
            ResponseTemplate::new(200).set_body_json(results)
        })
        .mount(&server)
        .await;
    server
}

async fn cancel_everything(server: &MockServer) -> Result<CommandResult, CliError> {
    let mut cli =
        Cli::try_parse_from(["pascal", "order", "cancel-all", "--all-markets"]).expect("args");
    let credentials = credentials();
    commands::resolve_defaults(&mut cli.command, Some(&credentials), None)?;
    let client = Client::new(&server.uri(), Duration::from_secs(1))
        .expect("client")
        .with_write_url(&server.uri());
    commands::execute(&client, &mut cli.command, Some(&credentials)).await
}

async fn mass_cancels(server: &MockServer) -> Vec<Vec<Value>> {
    let mut requests: Vec<Vec<Value>> = server
        .received_requests()
        .await
        .expect("requests")
        .into_iter()
        .filter(|request| request.url.path() == "/api/v1/mass-cancels")
        .map(|request| {
            let body: Value = serde_json::from_slice(&request.body).expect("body");
            body.as_array().expect("items").clone()
        })
        .collect();
    requests.sort_by_key(|items| std::cmp::Reverse(items.len()));
    requests
}

#[tokio::test]
async fn every_market_with_open_orders_is_cancelled_ten_per_request() {
    let markets = symbols(12);
    let server = serve(&markets, None).await;
    let result = cancel_everything(&server).await.expect("cancelled");
    assert_eq!(result.exit_code(), 0);
    let mut human = Vec::new();
    output::write_success(&mut human, &result, OutputFormat::Table).expect("table");
    assert!(
        String::from_utf8(human)
            .expect("text")
            .contains("MARKET_11.YES")
    );
    let value = serde_json::to_value(&result).expect("JSON");
    let catalog =
        serde_json::to_value(schema::run(&SchemaParams { command: vec![] }).expect("catalog"))
            .expect("JSON");
    let command = catalog["data"]["commands"]
        .as_array()
        .expect("commands")
        .iter()
        .find(|c| c["command"] == "order cancel-all")
        .expect("cancel-all");
    jsonschema::validator_for(&command["output"])
        .expect("output schema")
        .validate(&value["data"])
        .expect("data conforms");
    assert_eq!(value["meta"]["failed"], 0);
    let items = value["data"].as_array().expect("one result per market");
    assert_eq!(items.len(), 12);
    for (item, symbol) in items.iter().zip(&markets) {
        assert_eq!(item["data"]["orders"][0]["symbol"], symbol.as_str());
    }
    // Each market appears once, signed alone, in requests of at most 10.
    let requests = mass_cancels(&server).await;
    assert_eq!(requests.iter().map(Vec::len).collect::<Vec<_>>(), [10, 2]);
    for item in requests.iter().flatten() {
        let keys: Vec<_> = item.as_object().expect("item").keys().collect();
        assert_eq!(keys, ["symbol", "auth"]);
    }
}

#[tokio::test]
async fn a_failed_request_never_hides_the_markets_that_were_cancelled() {
    let markets = symbols(12);
    let server = serve(&markets, Some("MARKET_11.YES")).await;
    let result = cancel_everything(&server)
        .await
        .expect("per-market results");
    assert_eq!(result.exit_code(), 5);
    let value = serde_json::to_value(&result).expect("JSON");
    assert_eq!(value["meta"]["failed"], 2);
    let items = value["data"].as_array().expect("items");
    assert!(items[..10].iter().all(|item| item["ok"] == true));
    for (item, symbol) in items[10..].iter().zip(&markets[10..]) {
        assert_eq!(item["error"]["code"], "WRITE_OUTCOME_UNKNOWN");
        assert_eq!(
            item["error"]["details"]["check_command"],
            format!("pascal order list --symbol {symbol} --owner {OWNER}")
        );
    }
}

#[tokio::test]
async fn no_open_orders_means_nothing_to_send() {
    let server = serve(&[], None).await;
    let result = cancel_everything(&server).await.expect("nothing to cancel");
    assert_eq!(result.exit_code(), 0);
    let value = serde_json::to_value(&result).expect("JSON");
    assert_eq!(value["data"], json!([]));
    assert_eq!(value["meta"]["failed"], 0);
    assert!(mass_cancels(&server).await.is_empty());
}

#[tokio::test]
async fn the_scope_must_be_explicit() {
    let run = |args: &[&str]| {
        Process::new(env!("CARGO_BIN_EXE_pascal"))
            .args(["order", "cancel-all"])
            .args(args)
            .args(["--owner", OWNER, "--dry-run", "-o", "json"])
            .output()
            .expect("CLI")
    };
    for args in [&[][..], &["EXAMPLE.ALICE", "--all-markets"]] {
        assert_eq!(run(args).status.code(), Some(2), "{args:?}");
    }
    let preview = run(&["--all-markets"]);
    assert!(preview.status.success());
    let value: Value = serde_json::from_slice(&preview.stdout).expect("JSON");
    assert_eq!(
        value["data"]["operation"],
        json!({"cancel-all": {"all_markets": true, "owner": OWNER}})
    );

    let server = serve(&symbols(1), None).await;
    let client = Client::new(&server.uri(), Duration::from_secs(1))
        .expect("client")
        .with_write_url(&server.uri());
    let mcp = Server::with_trading(client, credentials());
    let call = |arguments: Value| {
        let mcp = &mcp;
        async move {
            mcp.call(
                "pascal_order_cancel_all",
                arguments.as_object().expect("arguments").clone(),
            )
            .await
            .expect("tool result")
        }
    };
    for arguments in [
        json!({"acknowledged": true}),
        json!({"symbol": "EXAMPLE.ALICE", "all_markets": true, "acknowledged": true}),
    ] {
        let failure = call(arguments).await;
        assert_eq!(
            failure.structured_content.expect("failure")["error"]["code"],
            "USAGE"
        );
    }
    let cancelled = call(json!({"all_markets": true, "acknowledged": true})).await;
    let content = cancelled.structured_content.expect("result");
    assert_eq!(content["meta"]["failed"], 0);
    assert_eq!(content["data"].as_array().expect("markets").len(), 1);
}
