//! Order contracts and uncertain outcomes tested entirely against local API mocks.

use std::time::Duration;

use clap::Parser;
use pascal_cli::{
    api::Client,
    cli::{Cli, Command, OrderCommand, OrderGroup},
    commands,
    credentials::{Credentials, Source},
    mcp::Server,
    output::{self, OutputFormat},
    params::SchemaParams,
    signing,
};
use ring::signature::{ED25519, UnparsedPublicKey};
use rmcp::ServerHandler;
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
fn client(server: &MockServer, timeout: Duration) -> Client {
    Client::new(&server.uri(), timeout)
        .expect("client")
        .with_write_url(&server.uri())
}
fn place() -> OrderCommand {
    serde_json::from_value(json!({"place":{"owner":OWNER,"symbol":SYMBOL,"side":"BID","price":"0.55","size":"10","client_order_id":"42"}})).expect("place")
}

#[tokio::test]
async fn cli_and_enabled_mcp_share_signed_requests_results_and_schemas() {
    let examples: Value =
        serde_json::from_str(include_str!("fixtures/writes.json")).expect("examples");
    let vectors: Value =
        serde_json::from_str(include_str!("fixtures/signing.json")).expect("vectors");
    let catalog = commands::schema::run(&SchemaParams { command: vec![] }).expect("catalog");
    for (sample, command_name, endpoint, args) in [
        (
            "place",
            "place",
            "/api/v1/orders",
            vec![
                "place",
                SYMBOL,
                "--side",
                "bid",
                "--price",
                "0.55",
                "--size",
                "10",
                "--client-order-id",
                "42",
            ],
        ),
        (
            "cancel",
            "cancel",
            "/api/v1/cancels",
            vec!["cancel", "--client-order-id", "42"],
        ),
        (
            "cancel_all",
            "cancel-all",
            "/api/v1/mass-cancels",
            vec!["cancel-all", SYMBOL],
        ),
    ] {
        let server = MockServer::start().await;
        let mut payload = examples[sample].clone();
        payload[0]["data"]["future_field"] = json!({"value":null});
        payload[0]["server_receive_time_ms"] = json!("1731536000001");
        Mock::given(method("POST"))
            .and(path(endpoint))
            .respond_with(ResponseTemplate::new(200).set_body_json(&payload))
            .expect(2)
            .mount(&server)
            .await;
        let mut cli =
            Cli::try_parse_from(["pascal", "order"].into_iter().chain(args)).expect("CLI");
        let credentials = credentials();
        let result = commands::execute(
            &client(&server, Duration::from_secs(1)),
            &mut cli.command,
            Some(&credentials),
        )
        .await
        .expect("write");
        let value = serde_json::to_value(&result).expect("JSON");
        assert_eq!(value["data"], payload[0]["data"]);
        assert_eq!(value["meta"]["seq"], payload[0]["seq"]);
        assert_eq!(
            value["meta"]["server_receive_time_ms"],
            payload[0]["server_receive_time_ms"]
        );
        let mut human = Vec::new();
        output::write_success(&mut human, &result, OutputFormat::Table).expect("human view");
        assert!(!human.is_empty());
        let mut input = vectors[sample]["request"].clone();
        input.as_object_mut().expect("object").remove("auth");
        // Use the same initial limit order for both callers.
        if sample == "place" {
            input = json!({"symbol":SYMBOL,"side":"BID","price":"0.55","size":"10","client_order_id":"42"});
        }
        input["acknowledged"] = json!(true);
        let name = format!("pascal_order_{}", command_name.replace('-', "_"));
        let mcp =
            Server::with_trading(client(&server, Duration::from_secs(1)), self::credentials());
        let tool = mcp.get_tool(&name).expect("opt-in tool");
        assert_eq!(
            tool.annotations
                .as_ref()
                .expect("annotations")
                .read_only_hint,
            Some(false)
        );
        jsonschema::validator_for(&Value::Object(tool.input_schema.as_ref().clone()))
            .expect("input schema")
            .validate(&input)
            .expect("input");
        let called = mcp
            .call(&name, input.as_object().expect("args").clone())
            .await
            .expect("call");
        assert_eq!(called.is_error, Some(false));
        assert_eq!(called.structured_content.as_ref(), Some(&value));
        let schema = catalog
            .data
            .commands
            .iter()
            .find(|c| c.command == format!("order {command_name}"))
            .expect("catalog entry");
        assert!(!schema.read_only && schema.auth_required && schema.network_required);
        jsonschema::validator_for(&catalog.data.success)
            .expect("envelope")
            .validate(&value)
            .expect("success");
        jsonschema::validator_for(&schema.output)
            .expect("data schema")
            .validate(&value["data"])
            .expect("data");
        for request in server.received_requests().await.expect("requests") {
            let body: Value = serde_json::from_slice(&request.body).expect("body");
            assert_eq!(body.as_array().expect("batch").len(), 1);
            let auth = &body[0]["auth"];
            assert_eq!(auth["owner"], OWNER);
            let timestamp = auth["client_ts_ms"]
                .as_str()
                .expect("timestamp")
                .parse()
                .expect("u64");
            let mut parameters = body[0].clone();
            parameters.as_object_mut().expect("object").remove("auth");
            parameters["owner"] = auth["owner"].clone();
            let command: OrderCommand = serde_json::from_value(json!({(command_name): parameters}))
                .expect("wire parameters");
            let bytes = signing::permit(&credentials, &command, timestamp).expect("permit");
            let signature = bs58::decode(auth["signature"].as_str().expect("signature"))
                .into_vec()
                .expect("base58");
            UnparsedPublicKey::new(&ED25519, credentials.public_key())
                .verify(&bytes, &signature)
                .expect("valid wire signature");
        }
    }
}

#[tokio::test]
async fn every_order_tool_requires_literal_true_acknowledgement() {
    let server = MockServer::start().await;
    let mcp = Server::with_trading(client(&server, Duration::from_secs(1)), credentials());
    for (name, input) in [
        (
            "pascal_order_buy",
            json!({"owner":OWNER,"symbol":SYMBOL,"outcome":"no","price":"0.3","size":"1"}),
        ),
        (
            "pascal_order_sell",
            json!({"owner":OWNER,"symbol":SYMBOL,"outcome":"yes","price":"0.3","size":"1"}),
        ),
        (
            "pascal_order_place",
            json!({"owner":OWNER,"symbol":SYMBOL,"side":"BID","price":"0.5","size":"1","client_order_id":"42"}),
        ),
        (
            "pascal_order_cancel",
            json!({"owner":OWNER,"client_order_id":"42"}),
        ),
        (
            "pascal_order_cancel_all",
            json!({"owner":OWNER,"symbol":SYMBOL}),
        ),
    ] {
        let tool = mcp.get_tool(name).expect("order tool");
        let schema = jsonschema::validator_for(&Value::Object(tool.input_schema.as_ref().clone()))
            .expect("input schema");
        for acknowledgement in [
            None,
            Some(json!(false)),
            Some(json!("true")),
            Some(json!(1)),
            Some(Value::Null),
        ] {
            let mut arguments = input.as_object().expect("arguments").clone();
            if let Some(value) = acknowledgement {
                arguments.insert("acknowledged".into(), value);
            }
            assert!(!schema.is_valid(&Value::Object(arguments.clone())));
            let result = mcp.call(name, arguments).await.expect("tool result");
            assert_eq!(result.is_error, Some(true));
            let error = result.structured_content.expect("structured error");
            assert_eq!(error["error"]["code"], "USAGE");
            assert_eq!(
                error["error"]["message"],
                "Order tools require acknowledged: true, or dry_run: true for a preview"
            );
        }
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
async fn rejected_and_uncertain_writes_are_never_marked_retryable_or_retried() {
    for (status, body, code) in [
        (
            200,
            json!([{"status":"error","data":{"code":"DUPLICATE_CLIENT_ORDER_ID","message":"already open"}}]),
            "DUPLICATE_CLIENT_ORDER_ID",
        ),
        (
            401,
            json!({"status":"error","data":{"code":"UNAUTHORIZED_SIGNER","message":"not authorized"}}),
            "UNAUTHORIZED_SIGNER",
        ),
        (
            503,
            json!({"status":"error","data":{"code":"TIMEOUT","message":"unknown"}}),
            "WRITE_OUTCOME_UNKNOWN",
        ),
        (
            500,
            json!({"status":"error","data":{"code":"INTERNAL_ERROR","message":"unknown"}}),
            "WRITE_OUTCOME_UNKNOWN",
        ),
        (200, json!([]), "WRITE_OUTCOME_UNKNOWN"),
        (
            200,
            json!([{"status":"success","data":{}}]),
            "WRITE_OUTCOME_UNKNOWN",
        ),
        (502, json!({"error":"gateway"}), "WRITE_OUTCOME_UNKNOWN"),
        (307, json!({}), "WRITE_OUTCOME_UNKNOWN"),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/v1/orders"))
            .respond_with(
                ResponseTemplate::new(status)
                    .insert_header("Location", "/redirected")
                    .set_body_json(body),
            )
            .expect(1)
            .mount(&server)
            .await;
        let mut command = Command::Order(OrderGroup::Write(place()));
        let error = match commands::execute(
            &client(&server, Duration::from_secs(1)),
            &mut command,
            Some(&credentials()),
        )
        .await
        {
            Err(e) => e,
            Ok(_) => panic!("expected rejection"),
        };
        assert_eq!(error.code, code);
        assert!(!error.retryable);
        let details = error.details.as_ref().expect("reference");
        assert_eq!(details["parameters"]["client_order_id"], "42");
        // Only an uncertain write points to a check and exits 5.
        let unknown = code == "WRITE_OUTCOME_UNKNOWN";
        assert_eq!(error.exit_code, if unknown { 5 } else { 1 });
        assert_eq!(details.get("check_command").is_some(), unknown);
        let text = serde_json::to_string(&error).expect("error JSON");
        assert!(!text.contains("signature") && !text.contains("private_key"));
        assert_eq!(server.received_requests().await.expect("requests").len(), 1);
    }
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/orders"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_millis(150)))
        .expect(1)
        .mount(&server)
        .await;
    let error = match commands::execute(
        &client(&server, Duration::from_millis(30)),
        &mut Command::Order(OrderGroup::Write(place())),
        Some(&credentials()),
    )
    .await
    {
        Err(e) => e,
        Ok(_) => panic!("expected timeout"),
    };
    assert_eq!(error.code, "WRITE_OUTCOME_UNKNOWN");
    assert!(!error.retryable);
}

#[tokio::test]
async fn uncertain_writes_name_the_command_that_checks_them() {
    for (args, endpoint, check) in [
        (
            vec![
                "place",
                SYMBOL,
                "--side",
                "bid",
                "--price",
                "0.5",
                "--size",
                "1",
                "--client-order-id",
                "42",
            ],
            "/api/v1/orders",
            format!("pascal order status --client-order-id 42 --symbol {SYMBOL} --owner {OWNER}"),
        ),
        (
            vec![
                "buy",
                SYMBOL,
                "--outcome",
                "no",
                "--price",
                "0.3",
                "--size",
                "1",
                "--client-order-id",
                "43",
            ],
            "/api/v1/orders",
            format!("pascal order status --client-order-id 43 --symbol {SYMBOL} --owner {OWNER}"),
        ),
        (
            vec!["cancel", "--client-order-id", "42"],
            "/api/v1/cancels",
            format!("pascal order status --client-order-id 42 --owner {OWNER}"),
        ),
        (
            vec!["cancel", "--order-id", "987654321"],
            "/api/v1/cancels",
            format!("pascal order status --order-id 987654321 --owner {OWNER}"),
        ),
        (
            vec!["cancel-all", SYMBOL],
            "/api/v1/mass-cancels",
            format!("pascal order list --symbol {SYMBOL} --owner {OWNER}"),
        ),
    ] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path(endpoint))
            .respond_with(ResponseTemplate::new(503))
            .expect(1)
            .mount(&server)
            .await;
        let mut cli =
            Cli::try_parse_from([&["pascal", "order"], &args[..]].concat()).expect("order");
        let error = match commands::execute(
            &client(&server, Duration::from_secs(1)),
            &mut cli.command,
            Some(&credentials()),
        )
        .await
        {
            Err(error) => error,
            Ok(_) => panic!("expected an unknown outcome"),
        };
        assert_eq!(error.code, "WRITE_OUTCOME_UNKNOWN");
        assert_eq!(error.exit_code, 5);
        assert_eq!(error.details.expect("details")["check_command"], check);
    }
}

#[tokio::test]
async fn mcp_orders_without_a_client_id_sign_and_report_a_generated_one() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/v1/orders"))
        .respond_with(
            ResponseTemplate::new(503).set_body_json(
                json!({"status":"error","data":{"code":"TIMEOUT","message":"unknown"}}),
            ),
        )
        .expect(1)
        .mount(&server)
        .await;
    let mcp = Server::with_trading(client(&server, Duration::from_secs(1)), credentials());
    let input = json!({"symbol":SYMBOL,"side":"BID","price":"0.5","size":"1","acknowledged":true});
    let result = mcp
        .call(
            "pascal_order_place",
            input.as_object().expect("args").clone(),
        )
        .await
        .expect("tool result");
    let failure = result.structured_content.expect("failure");
    assert_eq!(failure["error"]["code"], "WRITE_OUTCOME_UNKNOWN");
    // The error reports the ID that was signed, so the order can be found.
    let reported = &failure["error"]["details"]["parameters"]["client_order_id"];
    assert!(reported.as_str().expect("ID").parse::<u64>().is_ok());
    let requests = server.received_requests().await.expect("requests");
    let sent: Value = serde_json::from_slice(&requests[0].body).expect("request body");
    assert_eq!(&sent[0]["client_order_id"], reported);
}

#[tokio::test]
async fn disabled_tools_invalid_parameters_and_wrong_owners_never_send_requests() {
    let server = MockServer::start().await;
    let readonly = Server::new(client(&server, Duration::from_secs(1)));
    assert!(readonly.get_tool("pascal_order_place").is_none());
    assert!(
        readonly
            .call(
                "pascal_order_place",
                json!({}).as_object().expect("args").clone()
            )
            .await
            .is_err()
    );
    let mcp = Server::with_trading(client(&server, Duration::from_secs(1)), credentials());
    for mut input in [
        json!({"owner":"11111111111111111111111111111111","symbol":SYMBOL,"side":"BID","price":"0.5","size":"1","client_order_id":"42"}),
        json!({"owner":OWNER,"symbol":SYMBOL,"side":"BID","price":"0.1234567","size":"1","client_order_id":"42"}),
        json!({"owner":OWNER,"symbol":SYMBOL,"side":"BID","price":"0.5","size":"0","client_order_id":"42"}),
        json!({"owner":OWNER,"symbol":SYMBOL,"side":"BID","price":"0.5","size":"1","client_order_id":"18446744073709551615"}),
        json!({"owner":OWNER,"symbol":SYMBOL,"side":"BID","price":"0.5","size":"1","client_order_id":"42","tif":"GTT"}),
        json!({"owner":OWNER,"symbol":SYMBOL,"side":"BID","price":"0.5","size":"1","client_order_id":"42","allow_missing_replace":true}),
    ] {
        input["acknowledged"] = json!(true);
        let result = mcp
            .call(
                "pascal_order_place",
                input.as_object().expect("args").clone(),
            )
            .await
            .expect("tool result");
        assert_eq!(result.is_error, Some(true));
        assert_eq!(
            result.structured_content.expect("error")["error"]["code"],
            "USAGE"
        );
    }
    let result = mcp
        .call(
            "pascal_order_cancel",
            json!({"owner":OWNER,"order_id":"1","client_order_id":"2","acknowledged":true})
                .as_object()
                .expect("args")
                .clone(),
        )
        .await
        .expect("result");
    assert_eq!(result.is_error, Some(true));
    assert!(
        server
            .received_requests()
            .await
            .expect("requests")
            .is_empty()
    );
}

#[tokio::test]
async fn check_preview_place_inspect_and_cancel_form_one_complete_workflow() {
    let server = MockServer::start().await;
    let reads: Value = serde_json::from_str(include_str!("fixtures/reads.json")).expect("reads");
    let writes: Value = serde_json::from_str(include_str!("fixtures/writes.json")).expect("writes");
    let mut keys = reads["trading_keys"].clone();
    keys["data"][0]["expiration_ts_ms"] = json!("4102444800000");
    let mut placed = writes["place"].clone();
    placed[0]["data"]["order"]["size_original"] = json!("1");
    placed[0]["data"]["order"]["size_remaining"] = json!("1");
    placed[0]["data"]["order"]["size_filled"] = json!("0");
    placed[0]["data"]["order"]["notional_filled"] = json!("0.000000");
    placed[0]["data"]["order"]["post_only"] = json!(true);
    placed[0]["data"]["fills"] = json!([]);
    let mut open = reads["account"].clone();
    open["data"]["orders"] = json!([placed[0]["data"]["order"]]);
    let mut cancelled = writes["cancel"].clone();
    cancelled[0]["data"] = placed[0]["data"]["order"].clone();
    cancelled[0]["data"]["size_remaining"] = json!("0");
    let mut closed = open.clone();
    closed["data"]["orders"] = json!([]);
    let mut fills = reads["fills"].clone();
    fills["data"]["items"] = json!([]);
    for (verb, endpoint, payload) in [
        (
            "GET",
            format!("/api/v1/accounts/{OWNER}/trading-keys"),
            keys,
        ),
        ("POST", "/api/v1/orders".into(), placed),
        ("POST", "/api/v1/cancels".into(), cancelled),
        ("GET", format!("/api/v1/accounts/{OWNER}/fills"), fills),
    ] {
        Mock::given(method(verb))
            .and(path(endpoint))
            .respond_with(ResponseTemplate::new(200).set_body_json(payload))
            .expect(1)
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/accounts/{OWNER}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(open))
        .up_to_n_times(1)
        .with_priority(1)
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/accounts/{OWNER}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(closed))
        .with_priority(2)
        .expect(1)
        .mount(&server)
        .await;
    let client = client(&server, Duration::from_secs(1));
    let credentials = credentials();
    commands::execute(
        &client,
        &mut Command::Auth(pascal_cli::cli::AuthCommand::Check),
        Some(&credentials),
    )
    .await
    .expect("registered key");
    let mut cli = Cli::try_parse_from([
        "pascal",
        "order",
        "place",
        SYMBOL,
        "--owner",
        OWNER,
        "--side",
        "bid",
        "--price",
        "0.55",
        "--size",
        "1",
        "--client-order-id",
        "42",
        "--post-only",
        "--dry-run",
        "--config",
        "/nonexistent/preview.json",
    ])
    .expect("order");
    let preview = commands::run(&mut cli, None)
        .await
        .expect("offline preview");
    assert_eq!(
        serde_json::to_value(preview).expect("JSON")["data"]["dry_run"],
        true
    );
    assert_eq!(server.received_requests().await.expect("requests").len(), 1);
    // Submit the previewed order unchanged.
    let Command::Order(OrderGroup::Write(OrderCommand::Place(params))) = &mut cli.command else {
        panic!("place")
    };
    params.write.dry_run = false;
    commands::execute(&client, &mut cli.command, Some(&credentials))
        .await
        .expect("place");
    let mut account = Cli::try_parse_from([
        "pascal", "account", "get", "--owner", OWNER, "--symbol", SYMBOL,
    ])
    .expect("account");
    let open = commands::execute(&client, &mut account.command, None)
        .await
        .expect("inspect");
    assert_eq!(
        serde_json::to_value(open).expect("JSON")["data"]["orders"][0]["client_order_id"],
        "42"
    );
    let mut fills = Cli::try_parse_from([
        "pascal", "account", "fills", "--owner", OWNER, "--symbol", SYMBOL,
    ])
    .expect("fills");
    commands::execute(&client, &mut fills.command, None)
        .await
        .expect("inspect fills");
    let mut cancel = Cli::try_parse_from([
        "pascal",
        "order",
        "cancel",
        "--owner",
        OWNER,
        "--client-order-id",
        "42",
    ])
    .expect("cancel");
    commands::execute(&client, &mut cancel.command, Some(&credentials))
        .await
        .expect("cancel");
    let closed = commands::execute(&client, &mut account.command, None)
        .await
        .expect("inspect after cancel");
    assert_eq!(
        serde_json::to_value(closed).expect("JSON")["data"]["orders"],
        json!([])
    );
    assert_eq!(server.received_requests().await.expect("requests").len(), 6);
}
