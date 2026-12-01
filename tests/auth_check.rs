//! Public registration checks use documentation fixtures and local mock responses.

use std::time::Duration;

use pascal_cli::{
    api::Client,
    commands::{auth, schema},
    credentials::{Credentials, Source},
    output::{self, OutputFormat},
    params::SchemaParams,
};
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";

#[tokio::test]
async fn configured_key_must_be_active_unexpired_and_well_formed() {
    let fixtures: Value =
        serde_json::from_str(include_str!("fixtures/reads.json")).expect("examples");
    let catalog = schema::run(&SchemaParams { command: vec![] }).expect("catalog");
    let output_schema = &catalog
        .data
        .commands
        .iter()
        .find(|c| c.command == "auth check")
        .expect("check")
        .output;
    for (expiration, present, expected) in [
        ("4102444800000", true, None),
        ("1", true, Some("TRADING_KEY_EXPIRED")),
        ("not-a-time", true, Some("INVALID_RESPONSE")),
        ("4102444800000", false, Some("TRADING_KEY_INACTIVE")),
    ] {
        let server = MockServer::start().await;
        let mut payload = fixtures["trading_keys"].clone();
        payload["data"][0]["expiration_ts_ms"] = json!(expiration);
        payload["data"][0]["new_field"] = json!(true);
        if !present {
            payload["data"] = json!([]);
        }
        Mock::given(method("GET"))
            .and(path(format!("/api/v1/accounts/{OWNER}/trading-keys")))
            .respond_with(ResponseTemplate::new(200).set_body_json(&payload))
            .expect(1)
            .mount(&server)
            .await;
        let client = Client::new(&server.uri(), Duration::from_secs(1)).expect("client");
        let credentials =
            Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32], Source::ConfigFile)
                .expect("key");
        match auth::check(&client, &credentials).await {
            Ok(result) => {
                assert!(expected.is_none());
                let value = serde_json::to_value(&result).expect("JSON");
                assert_eq!(value["data"]["owner"], OWNER);
                assert_eq!(value["data"]["key"], payload["data"][0]);
                assert_eq!(value["meta"]["seq"], payload["seq"]);
                jsonschema::validator_for(output_schema)
                    .expect("data schema")
                    .validate(&value["data"])
                    .expect("data conforms");
                let mut human = Vec::new();
                output::write_success(
                    &mut human,
                    &pascal_cli::commands::CommandResult::AuthCheck(Box::new(result)),
                    OutputFormat::Table,
                )
                .expect("table");
                assert!(
                    String::from_utf8(human)
                        .expect("UTF8")
                        .contains("api-doc-key")
                );
            }
            Err(error) => assert_eq!(Some(error.code.as_str()), expected),
        }
        let requests = server.received_requests().await.expect("requests");
        assert_eq!(requests[0].body.len(), 0);
        assert!(!requests[0].headers.contains_key("authorization"));
    }
}
