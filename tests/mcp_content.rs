//! MCP tools describe themselves for agents, and oversized results fail with a hint
//! naming the inputs that narrow them.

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

fn reads() -> Value {
    serde_json::from_str(include_str!("fixtures/reads.json")).expect("examples")
}

#[tokio::test]
async fn oversized_results_fail_with_a_narrowing_hint() {
    let mut page = reads()["trades"].clone();
    let trade = page["data"]["items"][0].clone();
    page["data"]["items"] = json!(vec![trade; 500]);
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/trades"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&page))
        .mount(&server)
        .await;
    let mcp = Server::new(Client::new(&server.uri(), Duration::from_secs(2)).expect("client"));
    let call = |limit: u32| {
        let mcp = &mcp;
        async move {
            let arguments = json!({"symbol": SYMBOL, "limit": limit});
            mcp.call(
                "pascal_market_trades",
                arguments.as_object().expect("args").clone(),
            )
            .await
            .expect("tool result")
        }
    };
    let large = call(500).await;
    assert_eq!(large.is_error, Some(true));
    let error = large.structured_content.expect("failure")["error"].clone();
    assert_eq!(error["code"], "RESULT_TOO_LARGE");
    // The symbol is required, so only the optional limit is suggested.
    assert_eq!(error["hint"], "Call it again with a narrower limit.");
}

#[test]
fn tools_and_instructions_explain_what_agents_get_wrong() {
    let client = Client::new("http://127.0.0.1:9", Duration::from_secs(1)).expect("client");
    let credentials =
        Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32], Source::ConfigFile)
            .expect("key");
    let mcp = Server::with_trading(client, credentials);
    let description = |name: &str| {
        mcp.get_tool(name)
            .and_then(|tool| tool.description)
            .unwrap_or_else(|| panic!("{name} has a description"))
            .to_string()
    };
    assert!(description("pascal_order_buy").contains("buying No asks at 1 minus it"));
    assert!(description("pascal_order_status").contains("does not prove a rejection"));
    assert!(description("pascal_market_book").contains("best No price"));
    let instructions = mcp.get_info().instructions.expect("instructions");
    for phrase in [
        "pascal://context",
        "pascal_doctor",
        OWNER,
        "acknowledged: true",
        "error.details.check_command",
        "RESULT_TOO_LARGE",
    ] {
        assert!(instructions.contains(phrase), "{phrase}");
    }
}

#[tokio::test]
async fn order_tools_preview_with_dry_run_and_no_acknowledgement() {
    // An unreachable API proves that a dry run sends nothing.
    let client = Client::new("http://127.0.0.1:9", Duration::from_secs(1))
        .expect("client")
        .with_write_url("http://127.0.0.1:9");
    let credentials =
        Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32], Source::ConfigFile)
            .expect("key");
    let mcp = Server::with_trading(client, credentials)
        .with_max_order_usd(Some("50".parse().expect("limit")));
    let call = |tool: &'static str, arguments: Value| {
        let mcp = &mcp;
        async move {
            let schema = mcp.get_tool(tool).expect("tool").input_schema;
            let valid = jsonschema::validator_for(&Value::Object(schema.as_ref().clone()))
                .expect("input schema")
                .is_valid(&arguments);
            let result = mcp
                .call(tool, arguments.as_object().expect("arguments").clone())
                .await
                .expect("tool result");
            (valid, result.structured_content.expect("content"))
        }
    };
    let buy = json!({"symbol": SYMBOL, "outcome": "no", "price": "0.3", "size": "10"});
    let mut preview = buy.clone();
    preview["dry_run"] = json!(true);
    let (valid, content) = call("pascal_order_buy", preview).await;
    assert!(valid);
    let data = &content["data"];
    assert_eq!(data["dry_run"], true);
    assert_eq!(data["operation"]["buy"]["owner"], OWNER);
    assert!(data["operation"]["buy"]["client_order_id"].is_string());
    assert_eq!(data["exchange_order"]["side"], "ASK");
    assert_eq!(data["exchange_order"]["price"], "0.700000");

    let batch = json!({"orders": [{"buy": buy}, {"sell": buy}], "dry_run": true});
    let (valid, content) = call("pascal_order_batch", batch).await;
    assert!(valid);
    assert_eq!(content["data"].as_array().expect("previews").len(), 2);

    // The order limit applies to previews, and a preview never stands in for a write.
    let mut large = json!({"symbol": SYMBOL, "outcome": "yes", "price": "0.9", "size": "1000"});
    large["dry_run"] = json!(true);
    let (_, content) = call("pascal_order_buy", large).await;
    assert_eq!(content["error"]["code"], "MAX_ORDER_USD_EXCEEDED");
    for dry_run in [json!(false), json!("true")] {
        let mut arguments = buy.clone();
        arguments["dry_run"] = dry_run;
        let (valid, content) = call("pascal_order_buy", arguments).await;
        assert!(!valid);
        assert_eq!(content["error"]["code"], "USAGE");
    }
}
