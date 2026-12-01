//! Credential failures must precede the CLI's confirmation requirement.

use std::{fs, process::Command};

use serde_json::{Value, json};

mod common;

const OWNER: &str = "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB";

#[test]
fn order_checks_credentials_and_owner_before_asking_for_confirmation() {
    let dir = std::env::temp_dir().join(format!("pascal-preflight-test-{}", std::process::id()));
    fs::create_dir(&dir).expect("directory");
    let config = dir.join("config.json");
    let order = |owner: Option<&str>| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pascal"));
        command.args(["order", "cancel", "--client-order-id", "42"]);
        if let Some(owner) = owner {
            command.args(["--owner", owner]);
        }
        let output = command
            .args(["--config", config.to_str().expect("path"), "-o", "json"])
            .output()
            .expect("CLI");
        assert!(!output.status.success() && output.stderr.is_empty());
        serde_json::from_slice::<Value>(&output.stdout).expect("JSON error")["error"].clone()
    };
    // No config, an older two-file config, then a readable config: none should reach
    // confirmation.
    assert_eq!(order(Some(OWNER))["code"], "CREDENTIALS");
    common::write_config(&config, OWNER, 8);
    let current = fs::read(&config).expect("config");
    fs::write(
        &config,
        json!({"owner":OWNER,"key_file":"trading-key"}).to_string(),
    )
    .expect("older config");
    let older = order(None);
    assert_eq!(older["code"], "CREDENTIALS");
    assert!(
        older["message"]
            .as_str()
            .expect("message")
            .contains("run `pascal auth configure` again")
    );
    fs::write(&config, current).expect("config");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&config, fs::Permissions::from_mode(0o644)).expect("permissions");
        assert_eq!(order(None)["code"], "CREDENTIALS");
        fs::set_permissions(&config, fs::Permissions::from_mode(0o600)).expect("permissions");
    }
    let wrong_owner = order(Some("11111111111111111111111111111111"));
    assert_eq!(wrong_owner["code"], "USAGE");
    assert!(
        wrong_owner["message"]
            .as_str()
            .expect("message")
            .contains("owner does not match")
    );
    let ready = order(None);
    assert_eq!(
        ready,
        order(Some(OWNER)),
        "default and explicit owner use the same preflight"
    );
    assert_eq!(ready["code"], "USAGE");
    assert!(
        ready["message"]
            .as_str()
            .expect("message")
            .contains("require --yes")
    );
    common::write_config(&config, OWNER, 7);
    let wallet = order(None);
    assert_eq!(wallet["code"], "CREDENTIALS");
    assert!(
        wallet["message"]
            .as_str()
            .expect("message")
            .contains("wallet key")
    );
    fs::remove_dir_all(dir).expect("remove test files");
}

#[tokio::test]
async fn order_dispatch_uses_supplied_credentials_without_reloading_configuration() {
    use clap::Parser;
    use pascal_cli::{
        cli::Cli,
        commands,
        credentials::{Credentials, Source},
    };
    let credentials =
        Credentials::from_bytes(OWNER.parse().expect("owner"), &[8; 32], Source::ConfigFile)
            .expect("key");
    let mut cli = Cli::try_parse_from([
        "pascal",
        "order",
        "cancel",
        "--owner",
        "11111111111111111111111111111111",
        "--client-order-id",
        "42",
        "--config",
        "/nonexistent/pascal-config.json",
    ])
    .expect("order");
    // The owner mismatch stops execution locally; no write can be submitted.
    let error = match commands::run(&mut cli, Some(&credentials)).await {
        Err(error) => error,
        Ok(_) => panic!("expected owner mismatch"),
    };
    assert_eq!(error.code, "USAGE");
    assert_eq!(
        error.message,
        "requested owner does not match the configured owner"
    );
}
