//! Check the CLI's core output and exit-status contract through the real binary.

use std::process::{Command, Output};

use serde_json::{Value, json};

fn run(args: &[&str], format: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pascal"));
    command
        .args(args)
        .env_remove("PASCAL_CLI_OUTPUT")
        .env_remove("PASCAL_CLI_TIMEOUT");
    if let Some(format) = format {
        command.env("PASCAL_CLI_OUTPUT", format);
    }
    command.output().expect("run pascal")
}

fn response(output: &Output) -> Value {
    assert!(output.stderr.is_empty(), "{output:?}");
    serde_json::from_slice(&output.stdout).expect("stdout is one JSON response")
}

#[test]
fn version_is_local_and_defaults_to_json_when_piped() {
    let output = run(&["version"], None);
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        response(&output),
        json!({
            "ok": true,
            "data": { "version": env!("CARGO_PKG_VERSION") },
            "meta": { "schema_version": 1 },
        }),
    );
}

#[test]
fn output_flags_override_the_environment() {
    let output = run(&["version"], Some("table"));
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    assert_eq!(
        output.stdout,
        format!("version  {}\n", env!("CARGO_PKG_VERSION")).as_bytes(),
    );

    let output = run(&["version", "-o", "json"], Some("table"));
    assert!(output.status.success());
    assert_eq!(response(&output)["ok"], true);
}

#[test]
fn invalid_input_returns_a_json_usage_error() {
    for args in [
        vec![],
        vec!["version", "--unknown"],
        vec!["market", "list", "--limit", "0"],
        vec!["market", "list", "--sort", "unknown"],
        vec!["market", "list", "--limit"],
        vec!["market", "lis"],
        vec!["market", "list", "--timeout", "0"],
        vec!["version", "--read-url", "https://example.com"],
        vec!["market", "list", "--fields", "unknown"],
        vec!["market", "list", "--fields", "symbol,"],
        vec!["market", "get", "EXAMPLE.ALICE", "--fields", "all,symbol"],
        vec!["market", "get"],
        vec!["market", "get", " "],
        vec!["market", "get", "nope"],
    ] {
        let output = run(&args, None);
        assert_eq!(output.status.code(), Some(2));
        let response = response(&output);
        assert_eq!(response["ok"], false);
        assert_eq!(response["error"]["code"], "USAGE");
        assert_eq!(response["error"]["category"], "validation");
        let message = response["error"]["message"].as_str().expect("message");
        assert!(!message.is_empty());
        assert!(!message.contains('\n'), "{message}");
        assert!(!message.starts_with("error:"), "{message}");
        assert!(
            !message.contains("Usage:") && !message.contains("tip:"),
            "{message}"
        );
        if args == ["market", "get"] {
            assert!(message.contains("<SYMBOL>"), "{message}");
        }
    }
}

#[test]
fn usage_errors_respect_the_requested_format() {
    let output = run(&["version", "--unknown", "-o", "json"], Some("table"));
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(response(&output)["error"]["code"], "USAGE");

    let output = run(&["version", "--unknown"], Some("table"));
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    let message = String::from_utf8_lossy(&output.stderr);
    assert!(message.starts_with("error:") && message.contains("Usage:"));
}

#[test]
fn help_and_version_flags_return_text_successfully() {
    for flag in ["--help", "--version"] {
        let output = run(&[flag], Some("json"));
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        assert!(String::from_utf8_lossy(&output.stdout).contains("pascal"));
        assert!(serde_json::from_slice::<Value>(&output.stdout).is_err());
    }
}
