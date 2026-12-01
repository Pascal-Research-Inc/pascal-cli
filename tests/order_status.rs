//! Order lookups combine the public account snapshot with the newest fills.

use std::time::Duration;

use clap::Parser;
use pascal_cli::{
    api::Client,
    cli::Cli,
    commands::{self, schema},
    mcp::Server,
    output::{self, OutputFormat},
    params::SchemaParams,
};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path, query_param},
};

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";
const SYMBOL: &str = "SIM_EVENT_1.MARKET_1";
const ORDER_ID: &str = "987654321";

fn fixtures() -> Value {
    serde_json::from_str(include_str!("fixtures/reads.json")).expect("examples")
}

/// A server whose snapshot holds `orders` and whose newest fills page holds `fills`.
async fn serve(orders: Vec<Value>, fills: Vec<Value>, next_cursor: Option<&str>) -> MockServer {
    let examples = fixtures();
    let mut snapshot = examples["account"].clone();
    snapshot["data"]["orders"] = json!(orders);
    let mut page = examples["fills"].clone();
    page["data"]["items"] = json!(fills);
    if let Some(cursor) = next_cursor {
        page["data"]["next_cursor"] = json!(cursor);
    }
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/accounts/{OWNER}")))
        .and(query_param("symbol", SYMBOL))
        .respond_with(ResponseTemplate::new(200).set_body_json(snapshot))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/accounts/{OWNER}/fills")))
        .and(query_param("symbols", SYMBOL))
        .and(query_param("limit", "500"))
        .respond_with(ResponseTemplate::new(200).set_body_json(page))
        .mount(&server)
        .await;
    server
}

fn open_order() -> Value {
    fixtures()["account"]["data"]["orders"][0].clone()
}

fn fill(order_id: &str, client_order_id: &str, size: &str) -> Value {
    let mut fill = fixtures()["fills"]["data"]["items"][0].clone();
    fill["order_id"] = json!(order_id);
    fill["client_order_id"] = json!(client_order_id);
    fill["fill_size"] = json!(size);
    fill
}

async fn run(server: &MockServer, args: &[&str]) -> Value {
    let client = Client::new(&server.uri(), Duration::from_secs(2)).expect("client");
    let args = [
        &["pascal", "order"],
        args,
        &["--owner", OWNER, "--symbol", SYMBOL],
    ]
    .concat();
    let mut cli = Cli::try_parse_from(&args).expect("arguments");
    let result = commands::execute(&client, &mut cli.command, None)
        .await
        .expect("lookup");
    let mut human = Vec::new();
    output::write_success(&mut human, &result, OutputFormat::Table).expect("table");
    assert!(!human.is_empty());
    let value = serde_json::to_value(result).expect("JSON");
    let name = format!("order {}", args[2]);
    let catalog = schema::run(&SchemaParams { command: vec![] }).expect("catalog");
    let command = catalog
        .data
        .commands
        .iter()
        .find(|c| c.command == name)
        .expect("registered command");
    jsonschema::validator_for(&command.output)
        .expect("output schema")
        .validate(&value["data"])
        .expect("data conforms");
    value
}

#[tokio::test]
async fn status_reports_open_closed_and_not_found_orders() {
    // An open order's fills match its exchange ID, so an older order that reused
    // client ID 42 is ignored.
    let server = serve(
        vec![open_order()],
        vec![fill(ORDER_ID, "42", "3"), fill("111", "42", "2")],
        None,
    )
    .await;
    let open = run(&server, &["status", "--client-order-id", "42"]).await["data"].clone();
    assert_eq!(open["status"], "open");
    assert_eq!(open["order"], open_order());
    assert_eq!(open["filled_contracts"], "3");
    assert_eq!(open["fills"], json!([fill(ORDER_ID, "42", "3")]));
    assert_eq!(open["order_ids"], json!([ORDER_ID]));

    // A closed order is found through its fills; two exchange orders sharing a client
    // ID are both reported instead of guessed between.
    let server = serve(
        vec![],
        vec![fill(ORDER_ID, "42", "3"), fill("111", "42", "2")],
        None,
    )
    .await;
    let closed = run(&server, &["status", "--client-order-id", "42"]).await["data"].clone();
    assert_eq!(closed["status"], "closed");
    assert!(closed.get("order").is_none());
    assert_eq!(closed["filled_contracts"], "5");
    assert_eq!(closed["order_ids"], json!([ORDER_ID, "111"]));
    let by_exchange_id = run(&server, &["status", "--order-id", ORDER_ID]).await["data"].clone();
    assert_eq!(by_exchange_id["status"], "closed");
    assert_eq!(by_exchange_id["filled_contracts"], "3");
    assert_eq!(by_exchange_id["order_ids"], json!([ORDER_ID]));

    // Absent from both reads; the cursor shows that older fills were not checked.
    let server = serve(vec![], vec![fill("111", "7", "1")], Some("older")).await;
    let missing = run(&server, &["status", "--client-order-id", "42"]).await["data"].clone();
    assert_eq!(missing["status"], "not_found");
    assert_eq!(missing["filled_contracts"], "0");
    assert_eq!(missing["fills"], json!([]));
    assert_eq!(missing["next_cursor"], "older");
}

#[tokio::test]
async fn list_returns_the_snapshot_orders_unchanged() {
    let mut order = open_order();
    order["future_field"] = json!({"kept": true});
    let server = serve(vec![order.clone()], vec![], None).await;
    let value = run(&server, &["list"]).await;
    assert_eq!(value["data"], json!([order]));
    assert!(value["meta"]["seq"].is_string());
}

#[tokio::test]
async fn mcp_lookups_are_read_only_tools_that_validate_ids() {
    let server = serve(vec![open_order()], vec![], None).await;
    let mcp = Server::new(Client::new(&server.uri(), Duration::from_secs(2)).expect("client"));
    let call = |arguments: Value| {
        let mcp = &mcp;
        async move {
            mcp.call(
                "pascal_order_status",
                arguments.as_object().expect("arguments").clone(),
            )
            .await
            .expect("tool result")
        }
    };
    let found = call(json!({"owner":OWNER,"symbol":SYMBOL,"order_id":ORDER_ID})).await;
    assert_eq!(
        found.structured_content.expect("result")["data"]["status"],
        "open"
    );
    for ids in [
        json!({}),
        json!({"client_order_id":"42","order_id":ORDER_ID}),
    ] {
        let mut arguments = json!({"owner":OWNER,"symbol":SYMBOL});
        arguments
            .as_object_mut()
            .expect("arguments")
            .extend(ids.as_object().expect("ids").clone());
        let failure = call(arguments).await;
        assert_eq!(failure.is_error, Some(true));
        assert_eq!(
            failure.structured_content.expect("failure")["error"]["code"],
            "USAGE"
        );
    }
    let listed = mcp
        .call(
            "pascal_order_list",
            json!({"owner":OWNER,"symbol":SYMBOL})
                .as_object()
                .expect("arguments")
                .clone(),
        )
        .await
        .expect("tool result");
    assert_eq!(
        listed.structured_content.expect("result")["data"],
        json!([open_order()])
    );
}
