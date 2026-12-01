//! Batches send up to 50 signed orders or cancels in one request; each item reports
//! the result it would have had alone.

use std::io::Write;
use std::process::{Command as Process, Output, Stdio};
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
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";
const SYMBOL: &str = "SIM_EVENT_1.MARKET_1";

fn credentials() -> Credentials {
    Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32], Source::ConfigFile)
        .expect("key")
}

/// Explicit owners let previews run without a configuration.
fn ladder() -> Value {
    json!([
        {"buy": {"symbol": SYMBOL, "owner": OWNER, "outcome": "no", "price": "0.30", "size": "10"}},
        {"buy": {"symbol": SYMBOL, "owner": OWNER, "outcome": "yes", "price": "0.29", "size": "10"}},
        {"place": {"symbol": SYMBOL, "owner": OWNER, "side": "ASK", "price": "0.35", "size": "10", "post_only": true}}
    ])
}

fn file(orders: &Value) -> tempfile::NamedTempFile {
    let mut file = tempfile::NamedTempFile::new().expect("batch file");
    file.write_all(orders.to_string().as_bytes())
        .expect("write batch");
    file
}

fn pascal(args: &[&str], stdin: &str) -> Output {
    let mut child = Process::new(env!("CARGO_BIN_EXE_pascal"))
        .args(args)
        .args(["--config", "/nonexistent/pascal-batch.json", "-o", "json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("CLI");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(stdin.as_bytes())
        .expect("stdin");
    child.wait_with_output().expect("output")
}

fn catalog() -> Value {
    serde_json::to_value(schema::run(&SchemaParams { command: vec![] }).expect("catalog"))
        .expect("JSON")["data"]
        .clone()
}

/// Parse, fill in defaults, and submit a batch, as the CLI does after confirmation.
async fn submit(server: &MockServer, orders: &Value) -> Result<CommandResult, CliError> {
    let file = file(orders);
    let path = file.path().to_str().expect("path");
    let mut cli = Cli::try_parse_from(["pascal", "order", "batch", "--file", path])
        .map_err(|error| CliError::usage(error.to_string()))?;
    let credentials = credentials();
    commands::resolve_defaults(&mut cli.command, Some(&credentials), None)?;
    let client = Client::new(&server.uri(), Duration::from_secs(1))
        .expect("client")
        .with_write_url(&server.uri());
    commands::execute(&client, &mut cli.command, Some(&credentials)).await
}

async fn respond(endpoint: &str, status: u16, body: Value) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path(endpoint))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .expect(1)
        .mount(&server)
        .await;
    server
}

fn writes() -> Value {
    serde_json::from_str(include_str!("fixtures/writes.json")).expect("examples")
}

#[test]
fn batch_previews_list_every_item_offline() {
    let catalog = catalog();
    let preview = jsonschema::validator_for(&catalog["preview"]).expect("preview schema");
    let orders = ladder();
    let file = file(&orders);
    let from_file = pascal(
        &[
            "order",
            "batch",
            "--file",
            file.path().to_str().expect("path"),
            "--dry-run",
        ],
        "",
    );
    let from_stdin = pascal(
        &["order", "batch", "--file", "-", "--dry-run"],
        &orders.to_string(),
    );
    for output in [from_file, from_stdin] {
        assert!(output.status.success(), "{output:?}");
        let value: Value = serde_json::from_slice(&output.stdout).expect("JSON");
        preview.validate(&value["data"]).expect("batch preview");
        let items = value["data"].as_array().expect("one preview per item");
        assert_eq!(items.len(), 3);
        // Generated client order IDs differ, and buys show the bid or ask they become.
        let ids: Vec<_> = items
            .iter()
            .map(|item| {
                let (_, params) = item["operation"]
                    .as_object()
                    .expect("op")
                    .iter()
                    .next()
                    .expect("op");
                params["client_order_id"].as_str().expect("ID").to_owned()
            })
            .collect();
        assert!(ids[0] < ids[1] && ids[1] < ids[2]);
        assert_eq!(items[0]["exchange_order"]["side"], "ASK");
        assert_eq!(items[0]["exchange_order"]["price"], "0.700000");
        assert_eq!(items[1]["exchange_order"]["side"], "BID");
        assert!(items[2].get("exchange_order").is_none());
    }
}

#[test]
fn invalid_batches_fail_before_anything_is_sent() {
    let place = |id: &str| json!({"place": {"symbol": SYMBOL, "side": "BID", "price": "0.5", "size": "1", "client_order_id": id}});
    let cancel = json!({"cancel": {"client_order_id": "1"}});
    for (orders, message) in [
        (json!([]), "1 to 50 orders"),
        (json!(vec![place("1"); 51]), "1 to 50 orders"),
        (json!([place("1"), cancel]), "only placements"),
        (
            json!([{"cancel-all": {"symbol": SYMBOL}}]),
            "cancel-all cannot be batched",
        ),
        (json!([place("7"), place("7")]), "item 2: client order ID 7"),
        (
            json!([place("1"), {"place": {"symbol": SYMBOL, "side": "BID", "price": "0.5", "size": "1", "tif": "GTT"}}]),
            "item 2: --expires-ts-ms",
        ),
        (
            json!([{"buy": {"symbol": SYMBOL, "price": "0.5", "size": "1"}}]),
            "outcome",
        ),
    ] {
        let output = pascal(
            &["order", "batch", "--file", "-", "--yes"],
            &orders.to_string(),
        );
        assert_eq!(output.status.code(), Some(2), "{orders}");
        let value: Value = serde_json::from_slice(&output.stdout).expect("JSON");
        assert_eq!(value["error"]["code"], "USAGE");
        let text = value["error"]["message"].as_str().expect("message");
        assert!(text.contains(message), "{text}");
    }
}

#[tokio::test]
async fn batch_items_succeed_or_fail_on_their_own() {
    let examples = writes();
    let rejected =
        json!({"status":"error","data":{"code":"INSUFFICIENT_COLLATERAL","message":"not enough"}});
    let server = respond(
        "/api/v1/orders",
        200,
        json!([examples["place"][0], rejected, examples["place"][0]]),
    )
    .await;
    let result = submit(&server, &ladder()).await.expect("delivered batch");
    assert_eq!(
        result.exit_code(),
        1,
        "a failed item makes the batch exit 1"
    );
    let mut human = Vec::new();
    output::write_success(&mut human, &result, OutputFormat::Table).expect("table");
    let human = String::from_utf8(human).expect("text");
    assert!(human.contains("INSUFFICIENT_COLLATERAL") && human.contains("1 of 3 failed"));
    let value = serde_json::to_value(&result).expect("JSON");
    let catalog = catalog();
    let command = catalog["commands"]
        .as_array()
        .expect("commands")
        .iter()
        .find(|c| c["command"] == "order batch")
        .expect("batch command");
    jsonschema::validator_for(&command["output"])
        .expect("output schema")
        .validate(&value["data"])
        .expect("batch data conforms");
    assert_eq!(value["ok"], true);
    assert_eq!(value["meta"]["failed"], 1);
    let items = value["data"].as_array().expect("items");
    assert_eq!(
        items[0],
        json!({"ok": true, "data": examples["place"][0]["data"], "meta": items[0]["meta"]})
    );
    assert_eq!(items[1]["ok"], false);
    assert_eq!(items[1]["error"]["code"], "INSUFFICIENT_COLLATERAL");
    // A definite rejection names its request but no check; nothing is uncertain.
    let details = &items[1]["error"]["details"];
    assert_eq!(details["parameters"]["side"], "BID");
    assert!(details.get("check_command").is_none());

    // One request carried every item, each signed on its own.
    let requests = server.received_requests().await.expect("requests");
    let body: Value = serde_json::from_slice(&requests[0].body).expect("body");
    let body = body.as_array().expect("batch body");
    assert_eq!(body.len(), 3);
    assert_eq!(body[0]["side"], "ASK");
    assert_eq!(body[0]["price"], "0.700000");
    let signatures: std::collections::HashSet<_> = body
        .iter()
        .map(|item| item["auth"]["signature"].as_str().expect("signature"))
        .collect();
    assert_eq!(signatures.len(), 3);
}

#[tokio::test]
async fn uncertain_items_and_requests_name_their_checks_and_exit_5() {
    // One item's acknowledgement is unusable; the others still report results.
    let examples = writes();
    let timeout = json!({"status":"error","data":{"code":"TIMEOUT","message":"engine timeout"}});
    let server = respond(
        "/api/v1/orders",
        200,
        json!([examples["place"][0], timeout, examples["place"][0]]),
    )
    .await;
    let result = submit(&server, &ladder()).await.expect("delivered batch");
    assert_eq!(result.exit_code(), 5);
    let value = serde_json::to_value(&result).expect("JSON");
    let error = &value["data"][1]["error"];
    assert_eq!(error["code"], "WRITE_OUTCOME_UNKNOWN");
    let check = error["details"]["check_command"].as_str().expect("check");
    assert!(check.starts_with("pascal order status --client-order-id "));

    // The whole request is uncertain: every item gets its own check.
    let server = respond("/api/v1/orders", 503, json!({"error": "unavailable"})).await;
    let error = match submit(&server, &ladder()).await {
        Err(error) => error,
        Ok(_) => panic!("expected an unknown outcome"),
    };
    assert_eq!(error.code, "WRITE_OUTCOME_UNKNOWN");
    assert_eq!(error.exit_code, 5);
    let items = error.details.as_ref().expect("details")["items"].clone();
    assert_eq!(items.as_array().expect("items").len(), 3);
    assert!(
        items
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["check_command"].is_string())
    );

    // A request-level rejection is definite: nothing applied, so no checks.
    let limited = json!({"status":"error","data":{"code":"RATE_LIMITED","message":"slow down"}});
    let server = respond("/api/v1/orders", 429, limited).await;
    let error = match submit(&server, &ladder()).await {
        Err(error) => error,
        Ok(_) => panic!("expected a rejection"),
    };
    assert_eq!(error.code, "RATE_LIMITED");
    assert_eq!(error.exit_code, 1);
    assert!(!error.retryable);
    let items = &error.details.as_ref().expect("details")["items"];
    assert!(items[0].get("check_command").is_none());
}

#[tokio::test]
async fn cancel_batches_use_the_cancel_endpoint() {
    let examples = writes();
    let server = respond(
        "/api/v1/cancels",
        200,
        json!([examples["cancel"][0], examples["cancel"][0]]),
    )
    .await;
    let orders =
        json!([{"cancel": {"client_order_id": "42"}}, {"cancel": {"order_id": "987654321"}}]);
    let result = submit(&server, &orders).await.expect("cancels");
    assert_eq!(result.exit_code(), 0);
    let value = serde_json::to_value(&result).expect("JSON");
    assert_eq!(value["meta"]["failed"], 0);
    assert_eq!(value["data"][1]["data"], examples["cancel"][0]["data"]);
}

#[tokio::test]
async fn mcp_batches_require_acknowledgement_and_validate_items() {
    let examples = writes();
    let server = respond("/api/v1/orders", 200, json!([examples["place"][0]])).await;
    let client = Client::new(&server.uri(), Duration::from_secs(1))
        .expect("client")
        .with_write_url(&server.uri());
    let mcp = Server::with_trading(client, credentials());
    let call = |arguments: Value| {
        let mcp = &mcp;
        async move {
            mcp.call(
                "pascal_order_batch",
                arguments.as_object().expect("arguments").clone(),
            )
            .await
            .expect("tool result")
        }
    };
    let order = json!({"buy": {"symbol": SYMBOL, "outcome": "yes", "price": "0.3", "size": "1"}});
    for arguments in [
        json!({"orders": [order]}),
        json!({"orders": [order, {"cancel": {"order_id": "1"}}], "acknowledged": true}),
    ] {
        let failure = call(arguments).await;
        assert_eq!(failure.is_error, Some(true));
        assert_eq!(
            failure.structured_content.expect("failure")["error"]["code"],
            "USAGE"
        );
    }
    let sent = call(json!({"orders": [order], "acknowledged": true})).await;
    let content = sent.structured_content.expect("result");
    assert_eq!(content["ok"], true);
    assert_eq!(content["meta"]["failed"], 0);
}
