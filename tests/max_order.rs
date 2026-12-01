//! --max-order-usd caps the collateral one order can lock, before anything is signed.

use std::io::Write;
use std::process::{Command, Output, Stdio};
use std::time::Duration;

use pascal_cli::{
    api::Client,
    credentials::{Credentials, Source},
    mcp::Server,
};
use rmcp::ServerHandler;
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";
const SYMBOL: &str = "SIM_EVENT_1.MARKET_1";

fn pascal(args: &[&str], env: &[(&str, &str)], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pascal"))
        .args(args)
        .args(["--dry-run", "-o", "json"])
        .env_remove("PASCAL_CLI_MAX_ORDER_USD")
        .envs(env.iter().copied())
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

fn order(args: &[&str]) -> Vec<String> {
    let mut all: Vec<String> = ["order"]
        .iter()
        .chain(args)
        .map(|s| s.to_string())
        .collect();
    all.extend(["--owner".into(), OWNER.into()]);
    all
}

#[test]
fn orders_that_could_lock_more_than_the_limit_are_rejected() {
    let limit = ["--max-order-usd", "50"];
    // (order, collateral it could lock, allowed by a 50 USD limit)
    for (args, allowed) in [
        (
            vec![
                "buy",
                SYMBOL,
                "--outcome",
                "yes",
                "--price",
                "0.6",
                "--size",
                "80",
            ],
            true,
        ), // 48
        (
            vec![
                "buy",
                SYMBOL,
                "--outcome",
                "yes",
                "--price",
                "0.5",
                "--size",
                "100",
            ],
            true,
        ), // 50, at the limit
        (
            vec![
                "buy",
                SYMBOL,
                "--outcome",
                "yes",
                "--price",
                "0.6",
                "--size",
                "100",
            ],
            false,
        ), // 60
        // Buying No at 0.30 is an ask at 0.70 that locks 0.30 per contract.
        (
            vec![
                "buy",
                SYMBOL,
                "--outcome",
                "no",
                "--price",
                "0.3",
                "--size",
                "200",
            ],
            false,
        ), // 60
        (
            vec![
                "place", SYMBOL, "--side", "bid", "--price", "0.2", "--size", "100",
            ],
            true,
        ), // 20
        (
            vec![
                "place", SYMBOL, "--side", "ask", "--price", "0.2", "--size", "100",
            ],
            false,
        ), // 80
        // Reduce-only orders, including every sell, can only shrink a position.
        (
            vec![
                "sell",
                SYMBOL,
                "--outcome",
                "yes",
                "--price",
                "0.9",
                "--size",
                "1000",
            ],
            true,
        ),
        (
            vec![
                "place",
                SYMBOL,
                "--side",
                "bid",
                "--price",
                "0.9",
                "--size",
                "1000",
                "--reduce-only",
            ],
            true,
        ),
        (vec!["cancel-all", SYMBOL], true),
    ] {
        let mut args = order(&args);
        args.extend(limit.iter().map(|s| s.to_string()));
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = pascal(&args, &[], "");
        let value: Value = serde_json::from_slice(&output.stdout).expect("JSON");
        if allowed {
            assert!(output.status.success(), "{args:?}: {value}");
        } else {
            assert_eq!(output.status.code(), Some(1), "{args:?}");
            assert_eq!(value["error"]["code"], "MAX_ORDER_USD_EXCEEDED");
            let message = value["error"]["message"].as_str().expect("message");
            assert!(message.contains("above the --max-order-usd limit of 50.000000 USD"));
        }
    }

    // The environment variable sets the same limit.
    let over = order(&[
        "buy",
        SYMBOL,
        "--outcome",
        "yes",
        "--price",
        "0.6",
        "--size",
        "100",
    ]);
    let over: Vec<&str> = over.iter().map(String::as_str).collect();
    let output = pascal(&over, &[("PASCAL_CLI_MAX_ORDER_USD", "50")], "");
    assert_eq!(output.status.code(), Some(1));

    // One batch item over the limit stops the whole batch and is named.
    let batch = json!([
        {"buy": {"symbol": SYMBOL, "owner": OWNER, "outcome": "yes", "price": "0.1", "size": "10"}},
        {"buy": {"symbol": SYMBOL, "owner": OWNER, "outcome": "yes", "price": "0.9", "size": "100"}}
    ]);
    let output = pascal(
        &["order", "batch", "--file", "-", "--max-order-usd", "50"],
        &[],
        &batch.to_string(),
    );
    assert_eq!(output.status.code(), Some(1));
    let value: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert!(
        value["error"]["message"]
            .as_str()
            .expect("message")
            .starts_with("item 2: ")
    );
}

#[test]
fn limits_must_be_positive_usd_amounts() {
    for limit in ["0", "-5", "1.1234567", "abc", "1.", "1e3"] {
        let args = order(&["cancel-all", SYMBOL, "--max-order-usd", limit]);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        assert_eq!(pascal(&args, &[], "").status.code(), Some(2), "{limit}");
    }
}

#[tokio::test]
async fn an_mcp_operator_limit_binds_every_order_tool_call() {
    let server = MockServer::start().await;
    let examples: Value =
        serde_json::from_str(include_str!("fixtures/writes.json")).expect("examples");
    Mock::given(method("POST"))
        .and(path("/api/v1/orders"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&examples["place"]))
        .expect(1)
        .mount(&server)
        .await;
    let client = Client::new(&server.uri(), Duration::from_secs(1))
        .expect("client")
        .with_write_url(&server.uri());
    let credentials =
        Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32], Source::ConfigFile)
            .expect("key");
    let mcp = Server::with_trading(client, credentials)
        .with_max_order_usd(Some("50".parse().expect("limit")));
    let instructions = mcp.get_info().instructions.expect("instructions");
    assert!(instructions.contains("more than 50.000000 USD"));
    let call = |tool: &str, arguments: Value| {
        let mcp = &mcp;
        let tool = tool.to_owned();
        async move {
            mcp.call(&tool, arguments.as_object().expect("arguments").clone())
                .await
                .expect("tool result")
        }
    };
    let over = call(
        "pascal_order_buy",
        json!({"symbol":SYMBOL,"outcome":"yes","price":"0.6","size":"100","acknowledged":true}),
    )
    .await;
    assert_eq!(
        over.structured_content.expect("failure")["error"]["code"],
        "MAX_ORDER_USD_EXCEEDED"
    );
    let batch = call(
        "pascal_order_batch",
        json!({"orders":[{"buy":{"symbol":SYMBOL,"outcome":"yes","price":"0.9","size":"100"}}],"acknowledged":true}),
    )
    .await;
    assert_eq!(
        batch.structured_content.expect("failure")["error"]["code"],
        "MAX_ORDER_USD_EXCEEDED"
    );
    // A sell can always exit a position; it is the only request that reaches the API.
    let exit = call(
        "pascal_order_sell",
        json!({"symbol":SYMBOL,"outcome":"yes","price":"0.9","size":"1000","acknowledged":true}),
    )
    .await;
    assert_eq!(exit.structured_content.expect("result")["ok"], true);
}
