//! Exercise the shared dispatcher against a local mock API.

use std::time::Duration;

use clap::Parser;
use serde_json::{Value, json};
use wiremock::matchers::{body_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use crate::cli::Cli;
use crate::error::{Category, CliError};

const MARKETS: &str = include_str!("../../tests/fixtures/markets.json");

async fn run(server: &MockServer, args: &[&str]) -> Result<Value, CliError> {
    let cli = Cli::try_parse_from(["pascal", "market"].into_iter().chain(args.iter().copied()))
        .expect("parse command");
    let success = super::run_at(cli, &server.uri()).await?;
    Ok(serde_json::to_value(success).expect("serialize response"))
}

#[tokio::test]
async fn list_preserves_exact_values_limits_and_freshness() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/v1/markets"))
        .and(header(
            "user-agent",
            concat!("pascal-cli/", env!("CARGO_PKG_VERSION")),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_raw(MARKETS, "application/json"))
        .expect(1)
        .mount(&server)
        .await;

    let value = run(&server, &["list", "--limit", "1"])
        .await
        .expect("list markets");
    assert_eq!(value["ok"], true);
    assert_eq!(value["data"].as_array().expect("rows").len(), 1);
    assert_eq!(value["data"][0].as_object().expect("market").len(), 7);
    assert_eq!(value["data"][0]["symbol"], "EXAMPLE.ALICE");
    assert_eq!(value["data"][0]["mark_price"], "0.615000");
    assert_eq!(value["data"][0]["event_description"], "Example election");
    assert_eq!(value["data"][0]["volume_24h"], "210");
    assert_eq!(
        value["meta"],
        json!({
            "schema_version": 1,
            "seq": "9007199254740993",
            "state_time_ms": "1791900000000",
            "server_time_ms": "1791900000010",
            "total": 2, "truncated": true
        })
    );
}

#[tokio::test]
async fn list_sorts_exact_volume_before_limiting_with_symbol_ties_and_missing_stats_last() {
    let server = MockServer::start().await;
    let market = |symbol, buy, sell| {
        json!({
            "symbol": symbol,
            "stats": {"last_24h": {"taker_buy_volume": buy, "taker_sell_volume": sell}}
        })
    };
    let payload = json!({"status": "success", "data": [
        {"symbol": "EXAMPLE.MISSING"},
        market("EXAMPLE.SMALL", "9", "0"),
        market("EXAMPLE.TIE_B", "10", "0"),
        market("EXAMPLE.BIG_B", "18446744073709551615", "18446744073709551614"),
        market("EXAMPLE.TIE_A", "4", "6"),
        market("EXAMPLE.BIG_A", "18446744073709551615", "18446744073709551615"),
        market("EXAMPLE.ZERO", "0", "0")
    ]});
    Mock::given(method("GET"))
        .and(path("/api/v1/markets"))
        .respond_with(ResponseTemplate::new(200).set_body_json(payload))
        .expect(3)
        .mount(&server)
        .await;

    let value = run(&server, &["list", "--fields", "symbol,volume_24h"])
        .await
        .expect("rank all markets");
    assert_eq!(
        value["data"],
        json!([
            {"symbol": "EXAMPLE.BIG_A", "volume_24h": "36893488147419103230"},
            {"symbol": "EXAMPLE.BIG_B", "volume_24h": "36893488147419103229"},
            {"symbol": "EXAMPLE.TIE_A", "volume_24h": "10"},
            {"symbol": "EXAMPLE.TIE_B", "volume_24h": "10"},
            {"symbol": "EXAMPLE.SMALL", "volume_24h": "9"},
            {"symbol": "EXAMPLE.ZERO", "volume_24h": "0"},
            {"symbol": "EXAMPLE.MISSING", "volume_24h": null}
        ])
    );

    let value = run(&server, &["list", "--limit", "1", "--fields", "symbol"])
        .await
        .expect("limit after ranking with volume omitted from output");
    assert_eq!(value["data"], json!([{"symbol": "EXAMPLE.BIG_A"}]));
    assert_eq!(value["meta"]["total"], 7);
    assert_eq!(value["meta"]["truncated"], true);

    let value = run(&server, &["list", "--sort", "symbol", "--fields", "symbol"])
        .await
        .expect("alphabetical order");
    let symbols: Vec<_> = value["data"]
        .as_array()
        .expect("rows")
        .iter()
        .map(|row| row["symbol"].as_str().expect("symbol"))
        .collect();
    assert_eq!(
        symbols,
        [
            "EXAMPLE.BIG_A",
            "EXAMPLE.BIG_B",
            "EXAMPLE.MISSING",
            "EXAMPLE.SMALL",
            "EXAMPLE.TIE_A",
            "EXAMPLE.TIE_B",
            "EXAMPLE.ZERO"
        ]
    );
}

#[tokio::test]
async fn fields_select_values_and_all_retains_full_details() {
    let server = MockServer::start().await;
    let mut payload: Value = serde_json::from_str(MARKETS).expect("fixture");
    payload["data"][0]["future_api_field"] = json!({"enabled": true});
    payload["data"][1]
        .as_object_mut()
        .expect("market")
        .remove("display_attributes");
    Mock::given(method("GET"))
        .and(path("/api/v1/markets"))
        .respond_with(ResponseTemplate::new(200).set_body_json(&payload))
        .expect(2)
        .mount(&server)
        .await;

    let value = run(
        &server,
        &[
            "list",
            "--fields",
            "taker_fee_rate,symbol,best_ask,taker_fee_rate",
        ],
    )
    .await
    .expect("select fields");
    assert_eq!(
        value["data"],
        json!([
            {"taker_fee_rate": "0.020000", "symbol": "EXAMPLE.ALICE", "best_ask": "0.620000"},
            {"taker_fee_rate": null, "symbol": "EXAMPLE.BOB", "best_ask": null}
        ])
    );
    let keys: Vec<_> = value["data"][0]
        .as_object()
        .expect("market")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["taker_fee_rate", "symbol", "best_ask"]);

    let value = run(&server, &["list", "--fields", "all", "--limit", "2"])
        .await
        .expect("all fields");
    let mut expected = payload["data"].clone();
    expected[0]["event_description"] = json!("Example election");
    expected[0]["market_description"] = json!("Alice");
    expected[0]["volume_24h"] = json!("210");
    expected[1]["event_description"] = Value::Null;
    expected[1]["market_description"] = Value::Null;
    expected[1]["volume_24h"] = json!("14");
    assert_eq!(value["data"], expected);
    assert_eq!(value["meta"]["truncated"], false);
}

#[tokio::test]
async fn get_searches_exact_symbols_including_resolved_markets() {
    let server = MockServer::start().await;
    let mut payload: Value = serde_json::from_str(MARKETS).expect("fixture");
    payload["data"][0]["resolution"] = json!({
        "price": "1.000000", "seq": "9007199254740993", "market_resolution_ts_ms": "1791900000000"
    });
    Mock::given(method("POST"))
        .and(path("/api/v1/markets/search"))
        .and(body_json(json!({"symbols": ["EXAMPLE.ALICE"]})))
        .respond_with(ResponseTemplate::new(200).set_body_json(&payload))
        .expect(2)
        .mount(&server)
        .await;

    let value = run(&server, &["get", "  example.alice  "])
        .await
        .expect("get market");
    let mut expected = payload["data"][0].clone();
    expected["event_description"] = json!("Example election");
    expected["market_description"] = json!("Alice");
    expected["volume_24h"] = json!("210");
    assert_eq!(value["data"], expected);
    assert_eq!(value["meta"]["seq"], "9007199254740993");

    let value = run(
        &server,
        &["get", "EXAMPLE.ALICE", "--fields", "symbol,resolution"],
    )
    .await
    .expect("select detail fields");
    assert_eq!(
        value["data"],
        json!({
            "symbol": "EXAMPLE.ALICE", "resolution": payload["data"][0]["resolution"]
        })
    );
}

#[tokio::test]
async fn get_distinguishes_invalid_and_missing_symbols() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/markets/search"))
        .and(body_json(json!({"symbols": ["EXAMPLE.UNKNOWN"]})))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"status": "success", "data": []})),
        )
        .expect(1)
        .mount(&server)
        .await;

    for symbol in ["nope", "EVENT.MARKET.EXTRA", ".MARKET", "EVENT.", ".", " "] {
        let error = run(&server, &["get", symbol])
            .await
            .expect_err("invalid symbol format");
        assert_eq!(error.exit_code, 2);
        assert_eq!(error.code, "USAGE");
        assert_eq!(error.category, Category::Validation);
        assert!(error.message.contains("EVENT.MARKET"));
    }
    let requests = server.received_requests().await.expect("requests");
    assert!(requests.is_empty());

    let error = run(&server, &["get", "EXAMPLE.UNKNOWN"])
        .await
        .expect_err("missing symbol");
    assert_eq!(error.exit_code, 1);
    assert_eq!(error.code, "SYMBOL_NOT_FOUND");
    assert_eq!(error.category, Category::NotFound);
}

#[tokio::test]
async fn list_reports_api_http_and_decoding_errors_without_retrying() {
    let unknown = r#"{"status":"error","data":{"code":"FUTURE_ERROR","message":"More detail"}}"#;
    for (status, body, code, category) in [
        (
            200,
            r#"{"status":"error","data":{"code":"NOT_READY","message":"Try again later"}}"#,
            "NOT_READY",
            "unavailable",
        ),
        (
            400,
            r#"{"status":"error","data":{"code":"INVALID_JSON","message":"Invalid body"}}"#,
            "INVALID_JSON",
            "validation",
        ),
        (
            503,
            r#"{"status":"error","data":{"code":"INVALID_REQUEST","message":"Invalid fields"}}"#,
            "INVALID_REQUEST",
            "validation",
        ),
        (
            200,
            r#"{"status":"error","data":{"code":"TIMEOUT","message":"Upstream timed out"}}"#,
            "TIMEOUT",
            "unavailable",
        ),
        (200, unknown, "FUTURE_ERROR", "api"),
        (429, unknown, "FUTURE_ERROR", "rate_limit"),
        (503, unknown, "FUTURE_ERROR", "unavailable"),
        (429, "Too many requests", "HTTP_429", "rate_limit"),
        (200, "not JSON", "INVALID_RESPONSE", "api"),
        (
            200,
            r#"{"status":"success","data":{}}"#,
            "INVALID_RESPONSE",
            "api",
        ),
        (
            200,
            r#"{"status":"success","data":[1]}"#,
            "INVALID_RESPONSE",
            "api",
        ),
        (503, MARKETS, "HTTP_503", "unavailable"),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v1/markets"))
            .respond_with(ResponseTemplate::new(status).set_body_raw(body, "application/json"))
            .expect(1)
            .mount(&server)
            .await;
        let error = run(&server, &["list"]).await.expect_err("API failure");
        assert_eq!(error.exit_code, 1);
        assert_eq!(error.code, code);
        let value = serde_json::to_value(&error).expect("serialize error");
        assert_eq!(value["category"], category);
        if let Ok(payload) = serde_json::from_str::<Value>(body)
            && payload["status"] == "error"
        {
            assert_eq!(value["message"], payload["data"]["message"]);
        }
    }
}

#[tokio::test]
async fn list_respects_the_request_timeout() {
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
    assert_eq!(error.exit_code, 1);
    assert_eq!(error.code, "TIMEOUT");
    assert_eq!(error.category, Category::Network);
}
