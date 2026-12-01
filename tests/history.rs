//! Historical reads use only public documentation examples and local HTTP mocks.

use std::time::Duration;

use clap::Parser;
use pascal_cli::{
    api::Client,
    cli::Cli,
    commands::{self, schema},
    mcp::Server,
    output::{self, OutputFormat},
    params::{
        SchemaParams,
        history::{BatchTradesParams, PositionHistoryParams, ResolvedMarketsParams},
    },
};
use rmcp::ServerHandler;
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path, query_param},
};

mod common;

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";
const SYMBOL: &str = "SIM_EVENT_1.MARKET_1";
const SYMBOLS: &str = "SIM_EVENT_1.MARKET_1,SIM_EVENT_1.MARKET_2";
const LOWER: &str = "sim_event_1.market_1,sim_event_1.market_2";
const CURSOR: &str = "opaque+/= %?";

fn fixtures() -> Value {
    serde_json::from_str(include_str!("fixtures/history.json")).expect("public examples")
}

fn client(server: &MockServer) -> Client {
    Client::new(&server.uri(), Duration::from_secs(2)).expect("client")
}

struct Case {
    sample: &'static str,
    args: Vec<&'static str>,
    input: Value,
    endpoint: String,
    query: Vec<(&'static str, &'static str)>,
}

#[tokio::test]
async fn public_history_examples_have_matching_cli_mcp_schemas_and_requests() {
    let cases = [
        Case {
            sample: "position_history",
            args: vec![
                "account",
                "closed-positions",
                "--owner",
                OWNER,
                "--symbols",
                LOWER,
                "--order-by",
                "realized_pnl",
                "--sort-order",
                "asc",
                "--limit",
                "2",
                "--before-cursor",
                CURSOR,
            ],
            input: json!({"symbols":["sim_event_1.market_1","sim_event_1.market_2"],"order_by":"realized_pnl","sort_order":"asc","limit":2,"before_cursor":CURSOR}),
            endpoint: format!("/api/v2/accounts/{OWNER}/position-instances"),
            query: vec![
                ("symbols", SYMBOLS),
                ("order_by", "realized_pnl"),
                ("sort_order", "asc"),
                ("limit", "2"),
                ("before_cursor", CURSOR),
            ],
        },
        Case {
            sample: "resolutions",
            args: vec![
                "account",
                "resolutions",
                "--owner",
                OWNER,
                "--limit",
                "2",
                "--at-or-before-seq",
                "9007199254740993",
            ],
            input: json!({"limit":2,"at_or_before_seq":"9007199254740993"}),
            endpoint: format!("/api/v1/accounts/{OWNER}/position-resolutions"),
            query: vec![("limit", "2"), ("at_or_before_seq", "9007199254740993")],
        },
        Case {
            sample: "pnl",
            args: vec!["account", "pnl", "--owner", OWNER],
            input: json!({}),
            endpoint: format!("/api/v1/accounts/{OWNER}/history"),
            query: vec![],
        },
        Case {
            sample: "pnl_movers",
            args: vec![
                "account",
                "pnl-movers",
                "--owner",
                OWNER,
                "--window",
                "7d",
                "--symbols",
                LOWER,
                "--order-by",
                "pnl_change",
                "--sort-order",
                "asc",
                "--limit",
                "1",
            ],
            input: json!({"window":"7d","symbols":["sim_event_1.market_1","sim_event_1.market_2"],"order_by":"pnl_change","sort_order":"asc","limit":1}),
            endpoint: format!("/api/v1/accounts/{OWNER}/pnl-movers"),
            query: vec![
                ("window", "7d"),
                ("symbols", SYMBOLS),
                ("order_by", "pnl_change"),
                ("sort_order", "asc"),
                ("limit", "1"),
            ],
        },
        Case {
            sample: "resolved",
            args: vec![
                "market",
                "resolved",
                "--lookback",
                "3d",
                "--order-by",
                "volume_24h",
                "--limit",
                "100",
            ],
            input: json!({"lookback":"3d","order_by":"volume_24h","limit":100}),
            endpoint: "/api/v1/markets/resolved".into(),
            query: vec![
                ("lookback", "3d"),
                ("order_by", "volume_24h"),
                ("limit", "100"),
            ],
        },
        Case {
            sample: "mark_price_candles",
            args: vec![
                "market",
                "mark-price-candles",
                SYMBOL,
                "--interval",
                "1m",
                "--end-time-ms",
                "1731536000000",
                "--limit",
                "2",
            ],
            input: json!({"symbol":SYMBOL,"interval":"1m","end_time_ms":1731536000000u64,"limit":2}),
            endpoint: "/api/v1/mark-price-candles".into(),
            query: vec![
                ("symbol", SYMBOL),
                ("interval", "1m"),
                ("end_time_ms", "1731536000000"),
                ("count_back", "2"),
            ],
        },
        Case {
            sample: "mark_price_candles_batch",
            args: vec![
                "market",
                "mark-price-candles-batch",
                "--symbols",
                LOWER,
                "--interval",
                "5m",
                "--end-time-ms",
                "1731536000000",
                "--start-time-ms",
                "1731535900000",
            ],
            input: json!({"symbols":["sim_event_1.market_1","sim_event_1.market_2"],"interval":"5m","end_time_ms":1731536000000u64,"start_time_ms":1731535900000u64}),
            endpoint: "/api/v1/mark-price-candles/batch".into(),
            query: vec![
                ("symbols", SYMBOLS),
                ("interval", "5m"),
                ("end_time_ms", "1731536000000"),
                ("start_time_ms", "1731535900000"),
            ],
        },
        Case {
            sample: "trades_batch",
            args: vec!["market", "trades-batch", "--symbols", LOWER, "--limit", "2"],
            input: json!({"symbols":["sim_event_1.market_1","sim_event_1.market_2"],"limit":2}),
            endpoint: "/api/v1/trades/batch".into(),
            query: vec![("symbols", SYMBOLS), ("limit", "2")],
        },
    ];
    let examples = fixtures();
    let catalog = schema::run(&SchemaParams { command: vec![] })
        .expect("catalog")
        .data;
    let temp = tempfile::tempdir().expect("directory");
    let config = temp.path().join("config.json");
    common::write_config(&config, OWNER, 8);
    for case in cases {
        let server = MockServer::start().await;
        let mut payload = examples[case.sample].clone();
        if let Some(data) = payload["data"].as_object_mut() {
            data.insert("future_field".into(), json!({"value":null}));
        }
        if let Some(array) = payload["data"].as_array_mut() {
            array[0]["future_field"] = json!(null);
        }
        if case.sample == "pnl_movers" {
            payload["data"]["entries"][0]["volume_contracts"] =
                json!("340282366920938463463374607431768211455");
        }
        let mut mock = Mock::given(method("GET")).and(path(&case.endpoint));
        for (key, value) in &case.query {
            mock = mock.and(query_param(*key, *value));
        }
        mock.respond_with(ResponseTemplate::new(200).set_body_json(&payload))
            .expect(2)
            .mount(&server)
            .await;
        let mut cli =
            Cli::try_parse_from(std::iter::once("pascal").chain(case.args.iter().copied()))
                .expect("CLI input");
        let result = commands::execute(&client(&server), &mut cli.command, None)
            .await
            .expect("CLI read");
        let value = serde_json::to_value(&result).expect("JSON");
        let tool_name = format!("pascal_{}_{}", case.args[0], case.sample);
        let mcp = Server::new(client(&server)).with_config(Some(&config));
        let tool = mcp.get_tool(&tool_name).expect("public tool");
        assert_eq!(
            tool.annotations
                .as_ref()
                .expect("annotations")
                .read_only_hint,
            Some(true)
        );
        jsonschema::validator_for(&Value::Object(tool.input_schema.as_ref().clone()))
            .expect("input schema")
            .validate(&case.input)
            .expect("input conforms");
        let called = mcp
            .call(
                &tool_name,
                case.input.as_object().expect("arguments").clone(),
            )
            .await
            .expect("tool result");
        assert_eq!(called.is_error, Some(false), "{tool_name}");
        assert_eq!(called.structured_content.as_ref(), Some(&value));
        assert_eq!(
            value["data"], payload["data"],
            "no fields or decimal strings are dropped"
        );
        assert_eq!(value["meta"]["seq"], payload["seq"]);
        let definition = catalog
            .commands
            .iter()
            .find(|c| format!("pascal_{}", c.command.replace([' ', '-'], "_")) == tool_name)
            .expect("definition");
        assert!(definition.read_only && !definition.auth_required);
        jsonschema::validator_for(&definition.output)
            .expect("output schema")
            .validate(&value["data"])
            .expect("output conforms");
        let mut human = Vec::new();
        output::write_success(&mut human, &result, OutputFormat::Table).expect("human rendering");
        assert!(!human.is_empty());
        for request in server.received_requests().await.expect("requests") {
            assert_eq!(
                request.url.query_pairs().count(),
                case.query.len(),
                "only documented parameters are sent"
            );
        }
    }
}

#[test]
fn input_schemas_and_parsers_agree_on_symbol_bounds_and_discrete_limits() {
    fn accepts<T: serde::de::DeserializeOwned + schemars::JsonSchema>(input: Value, valid: bool) {
        let validator = jsonschema::validator_for(&schema::schema::<T>()).expect("schema");
        assert_eq!(validator.is_valid(&input), valid, "schema: {input}");
        assert_eq!(
            serde_json::from_value::<T>(input.clone()).is_ok(),
            valid,
            "parser: {input}"
        );
    }
    for (input, valid) in [
        (json!({}), true),
        (json!({"limit":50,"order_by":"volume_24h"}), true),
        (json!({"limit":20}), false),
        (json!({"limit":"50"}), false),
        (json!({"lookback":"7d"}), false),
    ] {
        accepts::<ResolvedMarketsParams>(input, valid);
    }
    for (input, valid) in [
        (json!({}), true),
        (json!({"symbols":[SYMBOL],"limit":1000}), true),
        (json!({"symbols":[]}), false),
        (json!({"symbols":vec![SYMBOL;101]}), false),
        (json!({"limit":1001}), false),
        (json!({"at_or_before_seq":"1"}), false),
    ] {
        accepts::<PositionHistoryParams>(input, valid);
    }
    for (input, valid) in [
        (json!({"symbols":[SYMBOL]}), true),
        (json!({"symbols":vec![SYMBOL;20],"limit":50}), true),
        (json!({"symbols":[]}), false),
        (json!({"symbols":vec![SYMBOL;21]}), false),
        (json!({"symbols":[SYMBOL],"limit":51}), false),
    ] {
        accepts::<BatchTradesParams>(input, valid);
    }
    let canonical = schema::run(&SchemaParams {
        command: vec!["account".into(), "position-history".into()],
    })
    .expect("canonical")
    .data;
    let alias = schema::run(&SchemaParams {
        command: vec!["account".into(), "closed-positions".into()],
    })
    .expect("alias")
    .data;
    assert_eq!(canonical.commands[0].command, alias.commands[0].command);
    assert_eq!(canonical.commands[0].input, alias.commands[0].input);
}

#[tokio::test]
async fn invalid_history_inputs_fail_before_any_http_request() {
    let server = MockServer::start().await;
    let mcp = Server::new(client(&server));
    for (tool, mut input) in [
        (
            "pascal_account_resolutions",
            json!({"before_cursor":"opaque","at_or_before_seq":"1"}),
        ),
        ("pascal_account_position_history", json!({"limit":0})),
        (
            "pascal_account_position_history",
            json!({"symbols":vec![SYMBOL;101]}),
        ),
        (
            "pascal_account_position_history",
            json!({"order_by":"open_time"}),
        ),
        (
            "pascal_account_position_history",
            json!({"at_or_before_seq":"1"}),
        ),
        ("pascal_account_pnl_movers", json!({})),
        ("pascal_account_pnl_movers", json!({"window":"1d"})),
        (
            "pascal_account_pnl_movers",
            json!({"window":"7d","limit":101}),
        ),
        ("pascal_account_pnl", json!({"timeframe":"year"})),
    ] {
        input["owner"] = json!(OWNER);
        let result = mcp
            .call(tool, input.as_object().expect("arguments").clone())
            .await
            .expect("tool result");
        assert_eq!(
            result.structured_content.expect("failure")["error"]["code"],
            "USAGE"
        );
    }
    for (tool, input) in [
        ("pascal_market_resolved", json!({"limit":20})),
        ("pascal_market_resolved", json!({"lookback":"7d"})),
        (
            "pascal_market_mark_price_candles",
            json!({"symbol":SYMBOL,"start_time_ms":200,"end_time_ms":100}),
        ),
        (
            "pascal_market_mark_price_candles_batch",
            json!({"symbols":[SYMBOL],"limit":201}),
        ),
        (
            "pascal_market_mark_price_candles_batch",
            json!({"symbols":vec![SYMBOL;21]}),
        ),
        ("pascal_market_trades_batch", json!({"symbols":[]})),
        (
            "pascal_market_trades_batch",
            json!({"symbols":[SYMBOL],"limit":51}),
        ),
    ] {
        let result = mcp
            .call(tool, input.as_object().expect("arguments").clone())
            .await
            .expect("tool result");
        assert_eq!(
            result.structured_content.expect("failure")["error"]["code"],
            "USAGE"
        );
    }
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .is_empty()
    );
}

#[tokio::test]
async fn position_history_cursors_are_opaque_and_reads_stop_at_one_page() {
    let server = MockServer::start().await;
    let endpoint = format!("/api/v2/accounts/{OWNER}/position-instances");
    let mut first = fixtures()["position_history"].clone();
    first["data"]["next_cursor"] = json!(CURSOR);
    Mock::given(method("GET"))
        .and(path(&endpoint))
        .and(query_param("before_cursor", CURSOR))
        .and(query_param("symbols", SYMBOLS))
        .and(query_param("order_by", "realized_pnl"))
        .and(query_param("sort_order", "asc"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"status":"success","data":{"items":[]},"seq":"67892"})),
        )
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(&endpoint))
        .respond_with(ResponseTemplate::new(200).set_body_json(first))
        .with_priority(2)
        .expect(1)
        .mount(&server)
        .await;
    let mut cli = Cli::try_parse_from([
        "pascal",
        "account",
        "position-history",
        "--owner",
        OWNER,
        "--symbols",
        SYMBOLS,
        "--order-by",
        "realized_pnl",
        "--sort-order",
        "asc",
    ])
    .expect("history");
    let first = commands::execute(&client(&server), &mut cli.command, None)
        .await
        .expect("first page");
    let value = serde_json::to_value(first).expect("JSON");
    assert_eq!(value["data"]["next_cursor"], CURSOR);
    assert_eq!(server.received_requests().await.expect("requests").len(), 1);
    let mut cli = Cli::try_parse_from([
        "pascal",
        "account",
        "closed-positions",
        "--owner",
        OWNER,
        "--symbols",
        SYMBOLS,
        "--order-by",
        "realized_pnl",
        "--sort-order",
        "asc",
        "--before-cursor",
        CURSOR,
    ])
    .expect("continue");
    let last = commands::execute(&client(&server), &mut cli.command, None)
        .await
        .expect("last page");
    let mut human = Vec::new();
    output::write_success(&mut human, &last, OutputFormat::Table).expect("empty table");
    assert_eq!(
        String::from_utf8(human).expect("text"),
        "No results found.\n"
    );
    assert_eq!(
        serde_json::to_value(last).expect("JSON")["data"],
        json!({"items":[]})
    );
}

#[tokio::test]
async fn historical_readiness_errors_keep_public_codes_and_retryability() {
    for (args, endpoint, code) in [
        (
            vec!["account", "position-history", "--owner", OWNER],
            format!("/api/v2/accounts/{OWNER}/position-instances"),
            "HISTORY_NOT_READY",
        ),
        (
            vec!["account", "pnl-movers", "--owner", OWNER, "--window", "24h"],
            format!("/api/v1/accounts/{OWNER}/pnl-movers"),
            "SERVICE_UNAVAILABLE",
        ),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path(endpoint))
            .respond_with(ResponseTemplate::new(503).set_body_json(
                json!({"status":"error","data":{"code":code,"message":"Not ready"}}),
            ))
            .expect(1)
            .mount(&server)
            .await;
        let mut cli = Cli::try_parse_from(std::iter::once("pascal").chain(args)).expect("command");
        let error = match commands::execute(&client(&server), &mut cli.command, None).await {
            Err(error) => error,
            Ok(_) => panic!("expected error"),
        };
        assert_eq!(error.code, code);
        assert!(error.retryable);
    }
}

#[tokio::test]
async fn pnl_timeframe_keeps_only_that_window_unchanged() {
    let mut payload = fixtures()["pnl"].clone();
    let day = payload["data"]["items"][0].clone();
    payload["data"]["items"] = ["day", "week", "month", "all_time"]
        .iter()
        .map(|timeframe| {
            let mut item = day.clone();
            item["timeframe"] = json!(timeframe);
            item["future_field"] = json!(timeframe);
            item
        })
        .collect();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/accounts/{OWNER}/history")))
        .respond_with(ResponseTemplate::new(200).set_body_json(&payload))
        .mount(&server)
        .await;
    for (timeframe, index) in [("week", 1), ("all_time", 3)] {
        let mut cli = Cli::try_parse_from([
            "pascal",
            "account",
            "pnl",
            "--owner",
            OWNER,
            "--timeframe",
            timeframe,
        ])
        .expect("args");
        let result = commands::execute(&client(&server), &mut cli.command, None)
            .await
            .expect("history");
        let value = serde_json::to_value(result).expect("JSON");
        assert_eq!(
            value["data"]["items"],
            json!([payload["data"]["items"][index]])
        );
    }
    assert!(Cli::try_parse_from(["pascal", "account", "pnl", "--timeframe", "year"]).is_err());
}
