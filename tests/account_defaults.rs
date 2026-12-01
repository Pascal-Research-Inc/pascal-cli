//! Configured owners work without exposing or loading trading keys for public reads.

use std::{fs, path::PathBuf, process::Command as Process, time::Duration};

use clap::Parser;
use pascal_cli::{
    api::Client,
    cli::{Cli, Command},
    credentials,
    mcp::Server,
};
use rmcp::ServerHandler;
use serde_json::{Value, json};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{method, path},
};

mod common;

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";
const OTHER: &str = "11111111111111111111111111111111";

fn configuration(name: &str) -> (PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("pascal-owner-{name}-{}", std::process::id()));
    fs::create_dir_all(root.join("pascal")).expect("directory");
    let config = root.join("pascal/config.json");
    common::write_config(&config, OWNER, 8);
    (root, config)
}

#[test]
fn cli_previews_and_watch_resolve_the_configured_owner_without_loading_a_key() {
    let (root, config) = configuration("cli");
    for (operation, args) in [
        (
            "place",
            vec![
                "place",
                "EXAMPLE.ALICE",
                "--side",
                "bid",
                "--price",
                "0.5",
                "--size",
                "1",
                "--client-order-id",
                "42",
            ],
        ),
        ("cancel", vec!["cancel", "--client-order-id", "42"]),
        ("cancel-all", vec!["cancel-all", "EXAMPLE.ALICE"]),
    ] {
        for default_path in [true, false] {
            let mut process = Process::new(env!("CARGO_BIN_EXE_pascal"));
            process
                .arg("order")
                .args(&args)
                .args(["--dry-run", "-o", "json"])
                .env_remove("PASCAL_CLI_CONFIG")
                .env_remove(credentials::OWNER_ENV)
                .env_remove(credentials::KEY_ENV)
                .env("XDG_CONFIG_HOME", &root);
            if !default_path {
                process.arg("--config").arg(&config);
                process.env("XDG_CONFIG_HOME", root.join("unused"));
            }
            let output = process.output().expect("preview");
            assert!(
                output.status.success() && output.stderr.is_empty(),
                "{output:?}"
            );
            let value: Value = serde_json::from_slice(&output.stdout).expect("JSON");
            assert_eq!(value["data"]["operation"][operation]["owner"], OWNER);
        }
    }
    let mut cli = Cli::try_parse_from([
        "pascal",
        "watch",
        "account",
        "--config",
        config.to_str().expect("path"),
    ])
    .expect("optional account");
    cli.command
        .resolve_owner(|| credentials::configured_owner(cli.global.config.as_deref()))
        .expect("configured default");
    let Command::Watch(command) = cli.command else {
        panic!("watch")
    };
    assert_eq!(
        command.subscription().expect("subscription"),
        json!({"channel":"account","owner":OWNER,"exclude_orders":false})
    );
    for args in [
        vec!["account", "get"],
        vec!["watch", "account"],
        vec!["order", "cancel", "--client-order-id", "42", "--dry-run"],
    ] {
        let output = Process::new(env!("CARGO_BIN_EXE_pascal"))
            .args(args)
            .args([
                "--config",
                root.join("absent.json").to_str().expect("path"),
                "-o",
                "json",
            ])
            .output()
            .expect("missing config");
        assert_eq!(output.status.code(), Some(1));
        let failure: Value = serde_json::from_slice(&output.stdout).expect("failure");
        assert_eq!(failure["error"]["code"], "CREDENTIALS");
    }
    fs::remove_dir_all(root).expect("cleanup");
}

#[tokio::test]
async fn read_only_mcp_uses_configured_owners_and_preserves_explicit_overrides() {
    let (root, config) = configuration("mcp");
    let server = MockServer::start().await;
    let fixtures: Value =
        serde_json::from_str(include_str!("fixtures/reads.json")).expect("examples");
    let mcp = Server::new(Client::new(&server.uri(), Duration::from_secs(2)).expect("client"))
        .with_config(Some(&config));
    for (operation, suffix, sample) in [
        ("get", "", "account"),
        ("fills", "/fills", "fills"),
        ("transfers", "/transfers", "transfers"),
    ] {
        Mock::given(method("GET"))
            .and(path(format!("/api/v1/accounts/{OWNER}{suffix}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(&fixtures[sample]))
            .expect(1)
            .mount(&server)
            .await;
        let name = format!("pascal_account_{operation}");
        let tool = mcp.get_tool(&name).expect("public tool");
        jsonschema::validator_for(&Value::Object(tool.input_schema.as_ref().clone()))
            .expect("input schema")
            .validate(&json!({}))
            .expect("owner is optional");
        let result = mcp
            .call(&name, json!({}).as_object().expect("arguments").clone())
            .await
            .expect("tool result");
        assert_eq!(result.is_error, Some(false));
    }
    // An explicit owner works even after the local configuration is removed.
    fs::remove_file(&config).expect("remove config");
    Mock::given(method("GET"))
        .and(path(format!("/api/v1/accounts/{OTHER}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(&fixtures["account"]))
        .expect(1)
        .mount(&server)
        .await;
    let result = mcp
        .call(
            "pascal_account_get",
            json!({"owner":OTHER})
                .as_object()
                .expect("arguments")
                .clone(),
        )
        .await
        .expect("public read");
    assert_eq!(result.is_error, Some(false));
    let failure = mcp
        .call(
            "pascal_account_get",
            json!({}).as_object().expect("arguments").clone(),
        )
        .await
        .expect("missing config result");
    assert_eq!(
        failure.structured_content.expect("failure")["error"]["code"],
        "CREDENTIALS"
    );
    fs::remove_dir_all(root).expect("cleanup");
}
