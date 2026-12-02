//! Requests, schema validity, and CLI/MCP parity against public documentation examples.

use clap::Parser;
use pascal_cli::{
    api::Client,
    cli::Cli,
    commands,
    mcp::Server,
    output::{self, OutputFormat},
    params::SchemaParams,
};
use rmcp::ServerHandler;
use serde_json::{Value, json};
use std::time::Duration;
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{body_json, method, path, query_param},
};

const SYMBOL: &str = "SIM_EVENT_1.MARKET_1";
const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";

struct Case {
    args: Vec<&'static str>,
    tool: &'static str,
    input: Value,
    sample: &'static str,
    endpoint: String,
    query: Vec<(&'static str, &'static str)>,
    body: Option<Value>,
}

#[tokio::test]
async fn reads_share_requests_results_and_schemas_across_cli_and_mcp() {
    let fixtures: Value =
        serde_json::from_str(include_str!("fixtures/reads.json")).expect("public API examples");
    let cases = [
        Case {
            args: vec!["market", "list", "--sort", "symbol"],
            tool: "pascal_market_list",
            input: json!({"sort":"symbol"}),
            sample: "markets",
            endpoint: "/api/v1/markets".into(),
            query: vec![],
            body: None,
        },
        Case {
            args: vec!["market", "event", "sim_event_1"],
            tool: "pascal_market_event",
            input: json!({"event":"sim_event_1"}),
            sample: "markets",
            endpoint: "/api/v1/markets/search".into(),
            query: vec![],
            body: Some(json!({"events":["SIM_EVENT_1"]})),
        },
        Case {
            args: vec!["market", "get", "sim_event_1.market_1"],
            tool: "pascal_market_get",
            input: json!({"symbol":"sim_event_1.market_1"}),
            sample: "markets",
            endpoint: "/api/v1/markets/search".into(),
            query: vec![],
            body: Some(json!({"symbols":[SYMBOL]})),
        },
        Case {
            args: vec!["market", "search", "election", "--limit", "2"],
            tool: "pascal_market_search",
            input: json!({"query":"election","limit":2}),
            sample: "markets",
            endpoint: "/api/v1/markets/text-search".into(),
            query: vec![],
            body: Some(
                json!({"query":"election","limit":2,"status":"live","order_by":"volume_24h"}),
            ),
        },
        Case {
            args: vec!["market", "book", SYMBOL],
            tool: "pascal_market_book",
            input: json!({"symbol":SYMBOL}),
            sample: "books",
            endpoint: "/api/v1/books".into(),
            query: vec![("symbols", SYMBOL)],
            body: None,
        },
        Case {
            args: vec![
                "market",
                "trades",
                SYMBOL,
                "--limit",
                "2",
                "--before-cursor",
                "opaque+/= %?",
            ],
            tool: "pascal_market_trades",
            input: json!({"symbol":SYMBOL,"limit":2,"before_cursor":"opaque+/= %?"}),
            sample: "trades",
            endpoint: "/api/v1/trades".into(),
            query: vec![
                ("symbols", SYMBOL),
                ("limit", "2"),
                ("before_cursor", "opaque+/= %?"),
            ],
            body: None,
        },
        Case {
            args: vec![
                "market",
                "candles",
                SYMBOL,
                "--limit",
                "2",
                "--end-time-ms",
                "1790000000000",
            ],
            tool: "pascal_market_candles",
            input: json!({"symbol":SYMBOL,"limit":2,"end_time_ms":1790000000000u64}),
            sample: "candles",
            endpoint: "/api/v1/trade-candles".into(),
            query: vec![
                ("symbol", SYMBOL),
                ("interval", "1h"),
                ("count_back", "2"),
                ("end_time_ms", "1790000000000"),
            ],
            body: None,
        },
        Case {
            args: vec!["account", "get", "--owner", OWNER, "--symbol", SYMBOL],
            tool: "pascal_account_get",
            input: json!({"owner":OWNER,"symbol":SYMBOL}),
            sample: "account",
            endpoint: format!("/api/v1/accounts/{OWNER}"),
            query: vec![("symbol", SYMBOL), ("exclude_orders", "false")],
            body: None,
        },
        Case {
            args: vec![
                "account",
                "fills",
                "--owner",
                OWNER,
                "--symbol",
                SYMBOL,
                "--limit",
                "2",
                "--at-or-before-seq",
                "9007199254740993",
            ],
            tool: "pascal_account_fills",
            input: json!({"owner":OWNER,"symbol":SYMBOL,"limit":2,"at_or_before_seq":"9007199254740993"}),
            sample: "fills",
            endpoint: format!("/api/v1/accounts/{OWNER}/fills"),
            query: vec![
                ("symbols", SYMBOL),
                ("limit", "2"),
                ("at_or_before_seq", "9007199254740993"),
            ],
            body: None,
        },
        Case {
            args: vec!["account", "transfers", "--owner", OWNER, "--limit", "2"],
            tool: "pascal_account_transfers",
            input: json!({"owner":OWNER,"limit":2}),
            sample: "transfers",
            endpoint: format!("/api/v1/accounts/{OWNER}/transfers"),
            query: vec![("limit", "2")],
            body: None,
        },
    ];
    let catalog = commands::schema::run(&SchemaParams { command: vec![] }).expect("catalog");
    for case in cases {
        let server = MockServer::start().await;
        let mut payload = fixtures[case.sample].clone();
        // New page metadata must survive too; cursors remain opaque.
        if let Some(page) = payload["data"]
            .as_object_mut()
            .filter(|p| p.contains_key("items"))
        {
            page.insert("future_page_field".into(), json!(true));
            page.insert("next_cursor".into(), json!("cursor+/= %?"));
        }
        let mut mock = Mock::given(method(if case.body.is_some() { "POST" } else { "GET" }))
            .and(path(&case.endpoint));
        for (key, value) in &case.query {
            mock = mock.and(query_param(*key, *value));
        }
        if let Some(body) = &case.body {
            mock = mock.and(body_json(body));
        }
        mock.respond_with(ResponseTemplate::new(200).set_body_json(&payload))
            .expect(2)
            .mount(&server)
            .await;
        let client = || Client::new(&server.uri(), Duration::from_secs(2)).expect("client");
        let mut cli =
            Cli::try_parse_from(std::iter::once("pascal").chain(case.args.iter().copied()))
                .expect("CLI input");
        let result = commands::execute(&client(), &mut cli.command, None)
            .await
            .expect("CLI read");
        let value = serde_json::to_value(&result).expect("JSON");
        let mcp = Server::new(client());
        let tool = mcp.get_tool(case.tool).expect("registered tool");
        jsonschema::validator_for(&Value::Object(tool.input_schema.as_ref().clone()))
            .expect("input schema")
            .validate(&case.input)
            .expect("input conforms");
        let called = mcp
            .call(
                case.tool,
                case.input.as_object().expect("arguments").clone(),
            )
            .await
            .expect("MCP read");
        assert_eq!(called.is_error, Some(false), "{}", case.tool);
        assert_eq!(
            called.structured_content.as_ref(),
            Some(&value),
            "{}",
            case.tool
        );
        jsonschema::validator_for(&catalog.data.success)
            .expect("success envelope")
            .validate(&value)
            .expect("response conforms");
        let name = case.args[..2].join(" ");
        let schema = &catalog
            .data
            .commands
            .iter()
            .find(|c| c.command == name)
            .expect("schema")
            .output;
        jsonschema::validator_for(schema)
            .expect("data schema")
            .validate(&value["data"])
            .expect("documented result conforms");
        assert_eq!(value["meta"]["seq"], payload["seq"]);
        let expected = match case.tool {
            "pascal_market_get" => payload["data"][0].clone(),
            "pascal_market_book" => payload["data"]["books"][SYMBOL].clone(),
            _ => payload["data"].clone(),
        };
        assert_eq!(value["data"], expected, "{} preserves API data", case.tool);
        let mut human = Vec::new();
        output::write_success(&mut human, &result, OutputFormat::Table).expect("human output");
        assert!(!human.is_empty());
    }
}

#[tokio::test]
async fn invalid_tool_inputs_fail_locally_and_api_errors_use_the_same_envelope() {
    let server = MockServer::start().await;
    let mcp = Server::new(Client::new(&server.uri(), Duration::from_secs(2)).expect("client"));
    let catalog = commands::schema::run(&SchemaParams { command: vec![] }).expect("catalog");
    let failure = jsonschema::validator_for(&catalog.data.failure).expect("failure envelope");
    for (tool, input) in [
        (
            "pascal_market_event",
            json!({"event":"SIM_EVENT_1.MARKET_1"}),
        ),
        ("pascal_market_event", json!({"event":"1EVENT"})),
        ("pascal_market_search", json!({"query":"  "})),
        ("pascal_market_search", json!({"query":"a".repeat(33)})),
        ("pascal_market_search", json!({"query":"valid","limit":101})),
        ("pascal_market_trades", json!({"symbol":SYMBOL,"limit":501})),
        (
            "pascal_market_trades",
            json!({"symbol":SYMBOL,"before_cursor":"x","at_or_before_seq":"1"}),
        ),
        (
            "pascal_market_trades",
            json!({"symbol":SYMBOL,"at_or_before_seq":"18446744073709551616"}),
        ),
        (
            "pascal_market_trades",
            json!({"symbol":SYMBOL,"at_or_before_seq":"000000000000000000001"}),
        ),
        ("pascal_account_get", json!({"owner":"../account"})),
        (
            "pascal_account_get",
            json!({"owner":"111111111111111111111111111111111"}),
        ),
        (
            "pascal_market_candles",
            json!({"symbol":SYMBOL,"interval":"2h"}),
        ),
        (
            "pascal_market_book",
            json!({"symbol":SYMBOL,"unexpected":true}),
        ),
    ] {
        let result = mcp
            .call(tool, input.as_object().expect("object").clone())
            .await
            .expect("tool error");
        assert_eq!(result.is_error, Some(true));
        let error = result.structured_content.expect("structured error");
        assert_eq!(error["error"]["code"], "USAGE");
        failure.validate(&error).expect("error conforms");
    }
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .is_empty()
    );
    assert!(
        mcp.call(
            "pascal_order_place",
            json!({}).as_object().expect("object").clone()
        )
        .await
        .is_err()
    );
    Mock::given(method("GET"))
        .and(path("/api/v1/trades"))
        .respond_with(ResponseTemplate::new(503).set_body_json(
            json!({"status":"error","data":{"code":"HISTORY_NOT_READY","message":"Later"}}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    let result = mcp
        .call(
            "pascal_market_trades",
            json!({"symbol":SYMBOL})
                .as_object()
                .expect("object")
                .clone(),
        )
        .await
        .expect("API error");
    assert_eq!(result.is_error, Some(true));
    assert_eq!(
        result.structured_content.expect("error")["error"]["code"],
        "HISTORY_NOT_READY"
    );
}

#[tokio::test]
async fn an_event_without_markets_is_not_found() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/markets/search"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"status":"success","data":[]})),
        )
        .mount(&server)
        .await;
    let client = Client::new(&server.uri(), Duration::from_secs(2)).expect("client");
    let mut cli = Cli::try_parse_from(["pascal", "market", "event", "MISSING"]).expect("args");
    let error = match commands::execute(&client, &mut cli.command, None).await {
        Err(error) => error,
        Ok(_) => panic!("expected not found"),
    };
    assert_eq!(error.code, "EVENT_NOT_FOUND");
}
