//! Process contracts: streams, exit codes, offline discovery, and validated schemas.

use std::collections::BTreeSet;
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{CommandFactory, Parser};
use pascal_cli::cli::Cli;
use pascal_cli::commands::schema;
use pascal_cli::params::orders::OrderId;
use pascal_cli::params::{MarketGetParams, MarketListParams, SchemaParams};
use serde_json::{Value, json};

fn run(args: &[&str], output_env: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_pascal"));
    command
        .args(args)
        .env_remove("PASCAL_CLI_OUTPUT")
        .env_remove("PASCAL_CLI_TIMEOUT");
    if let Some(value) = output_env {
        command.env("PASCAL_CLI_OUTPUT", value);
    }
    command.output().expect("run pascal")
}

fn response(output: &Output) -> Value {
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(output.stdout.last(), Some(&b'\n'));
    serde_json::from_slice(&output.stdout).expect("stdout is one JSON response")
}

#[test]
fn version_is_offline_and_defaults_to_json_when_piped() {
    let output = run(&["version"], None);
    assert!(output.status.success());
    assert_eq!(
        response(&output),
        json!({
            "ok": true, "data": {"version": env!("CARGO_PKG_VERSION"), "schema_version": 2},
            "meta": {"schema_version": 2}
        })
    );
}

#[test]
fn output_flags_override_the_environment() {
    let output = run(&["version"], Some("table"));
    assert!(output.status.success() && output.stderr.is_empty());
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("Version"));
    for flag in [&["-o", "json"][..], &["--output=json"], &["-ojson"]] {
        let args = [vec!["version"], flag.to_vec()].concat();
        let output = run(&args, Some("table"));
        assert!(output.status.success());
        assert_eq!(response(&output)["ok"], true);
    }
}

#[test]
fn invalid_arguments_are_json_usage_errors_with_exit_2() {
    for args in [
        vec![],
        vec!["--unknown"],
        vec!["market", "list", "--limit", "0"],
        vec!["market", "list", "--limit", "4294967296"],
        vec!["market", "list", "--sort", "unknown"],
        vec!["market", "list", "--timeout", "0"],
        vec!["market", "list", "--limit"],
        vec!["market", "get"],
        vec!["market", "get", "nope"],
        vec!["market", "get", "A.B.C"],
        vec!["market", "get", "1EVENT.MARKET"],
        vec!["market", "get", "EVENT._MARKET"],
        vec!["market", "get", "A.B", "--", "-otable"],
        vec!["version", "--dry-run"],
        vec!["account", "position-history", "--limit", "1001"],
        vec!["account", "closed-positions", "--order-by", "open_time"],
        vec!["account", "pnl-movers", "--window", "1d"],
        vec!["market", "resolved", "--limit", "20"],
        vec!["market", "resolved", "--lookback", "7d"],
        vec![
            "market",
            "trades-batch",
            "--symbols",
            "A.B",
            "--limit",
            "51",
        ],
        vec![
            "market",
            "mark-price-candles-batch",
            "--symbols",
            "A.B",
            "--limit",
            "201",
        ],
        vec!["mcp", "--dry-run"],
        vec!["watch", "book", "A.B", "--count", "0"],
        vec!["watch", "all-trades", "--duration", "0"],
        vec!["watch", "account", "--owner", "invalid"],
        vec!["watch", "candles", "A.B", "--interval", "1s"],
        vec!["watch", "book", "A.B", "--dry-run"],
    ] {
        let output = run(&args, None);
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        let value = response(&output);
        assert_eq!(value["ok"], false);
        assert_eq!(value["error"]["code"], "USAGE");
        assert_eq!(value["error"]["category"], "validation");
        assert_eq!(value["error"]["retryable"], false);
        assert!(
            !value["error"]["message"]
                .as_str()
                .expect("message")
                .is_empty()
        );
    }
}

#[test]
fn parse_errors_respect_explicit_output_and_environment() {
    for flag in [&["-o", "json"][..], &["--output=json"], &["-ojson"]] {
        let args = [vec!["version", "--unknown"], flag.to_vec()].concat();
        let output = run(&args, Some("table"));
        assert_eq!(output.status.code(), Some(2));
        assert_eq!(response(&output)["error"]["code"], "USAGE");
    }
    let output = run(&["version", "--unknown"], Some("table"));
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Usage:"));
    let output = run(&["version", "-o", "invalid"], None);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(response(&output)["error"]["code"], "USAGE");
}

#[test]
fn help_and_version_flags_remain_successful_text() {
    for flag in ["--help", "--version"] {
        let output = run(&[flag], Some("json"));
        assert!(output.status.success() && output.stderr.is_empty());
        assert!(String::from_utf8_lossy(&output.stdout).contains("pascal"));
        assert!(serde_json::from_slice::<Value>(&output.stdout).is_err());
    }
}

#[test]
fn schema_covers_every_public_command_with_valid_standalone_schemas() {
    fn leaves(command: &clap::Command, prefix: &str, out: &mut BTreeSet<String>) {
        for sub in command
            .get_subcommands()
            .filter(|sub| !matches!(sub.get_name(), "help" | "mcp" | "context"))
        {
            let name = format!("{prefix}{}", sub.get_name());
            if sub.has_subcommands() {
                leaves(sub, &format!("{name} "), out);
            } else {
                out.insert(name);
            }
        }
    }
    let output = run(&["schema"], None);
    assert!(output.status.success());
    let value = response(&output);
    let commands = value["data"]["commands"].as_array().expect("commands");
    let names: BTreeSet<_> = commands
        .iter()
        .map(|c| c["command"].as_str().expect("name").to_owned())
        .collect();
    assert_eq!(names.len(), commands.len(), "no duplicate registrations");
    let mut expected = BTreeSet::new();
    let mut root = Cli::command();
    root.build();
    leaves(&root, "", &mut expected);
    assert_eq!(names, expected);
    let described = |value: &Value| value["description"].as_str().is_some_and(|d| !d.is_empty());
    for command in commands {
        let name = command["command"].as_str().expect("command name");
        let trading = name.starts_with("order ") && !matches!(name, "order list" | "order status");
        assert!(command.get("response").is_none());
        for key in ["input", "output"] {
            jsonschema::validator_for(&command[key]).expect("valid standalone schema");
        }
        // Inputs document --help, MCP tool parameters, and the catalog at once.
        let properties = command["input"]["properties"].as_object();
        for (id, property) in properties.into_iter().flatten() {
            assert!(described(property), "{name} input {id} needs a description");
        }
        for arg in command["args"].as_array().expect("arguments") {
            let id = arg["id"].as_str().expect("argument id");
            assert!(described(arg), "{name} argument {id} needs a description");
            // Order write controls are CLI-only: MCP uses acknowledged, and its
            // operator sets the order limit when starting the server.
            let cli_only = trading && matches!(id, "yes" | "dry_run" | "max_order_usd");
            assert!(
                cli_only || command["input"]["properties"].get(id).is_some(),
                "{id} must be described by the input schema"
            );
        }
        assert_eq!(command["streaming"], name.starts_with("watch "));
        assert_eq!(
            command["read_only"],
            !trading && !matches!(name, "auth configure" | "agent install")
        );
        assert_eq!(
            command["auth_required"],
            trading || matches!(name, "auth status" | "auth check")
        );
    }
    let own = commands
        .iter()
        .find(|c| c["command"] == "schema")
        .expect("schema command");
    let success = jsonschema::validator_for(&value["data"]["success"]).expect("success envelope");
    success.validate(&value).expect("catalog response conforms");
    jsonschema::validator_for(&own["output"])
        .expect("catalog data schema")
        .validate(&value["data"])
        .expect("catalog data conforms");
    jsonschema::validator_for(&value["data"]["global_input"]).expect("global input schema");
    assert_eq!(
        value["data"]["global_input"]["properties"]["timeout"]["default"],
        15
    );
    let version = response(&run(&["version"], None));
    let command = commands
        .iter()
        .find(|c| c["command"] == "version")
        .expect("version command");
    success.validate(&version).expect("version conforms");
    jsonschema::validator_for(&command["output"])
        .expect("version data schema")
        .validate(&version["data"])
        .expect("version data conforms");
}

#[test]
fn scoped_schema_and_failures_are_offline_and_machine_readable() {
    let output = run(&["schema", "market", "list"], None);
    assert!(output.status.success());
    let value = response(&output);
    let commands = value["data"]["commands"].as_array().expect("commands");
    assert_eq!(commands.len(), 1);
    assert_eq!(commands[0]["command"], "market list");
    let failure_schema = &value["data"]["failure"];
    let validator = jsonschema::validator_for(failure_schema).expect("failure schema");
    for (args, code) in [(&["schema", "missing"][..], 1), (&["market", "get"][..], 2)] {
        let output = run(args, None);
        assert_eq!(output.status.code(), Some(code));
        let failure = response(&output);
        validator.validate(&failure).expect("failure conforms");
        let mut invalid = failure.clone();
        invalid["ok"] = json!(true);
        assert!(!validator.is_valid(&invalid));
    }
    let output = run(&["schema", "missing", "-o", "table"], None);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty() && !output.stderr.is_empty());
}

#[test]
fn json_parameters_share_cli_defaults_constraints_and_symbol_validation() {
    let catalog = schema::run(&SchemaParams { command: vec![] }).expect("catalog");
    let list = catalog
        .data
        .commands
        .iter()
        .find(|c| c.command == "market list")
        .expect("list");
    assert_eq!(list.input["properties"]["limit"]["default"], 20);
    assert_eq!(list.input["properties"]["limit"]["minimum"], 1);
    let validator = jsonschema::validator_for(&list.input).expect("input schema");
    for (input, valid) in [
        (json!({}), true),
        (json!({"limit":1,"sort":"symbol"}), true),
        (json!({"limit":0}), false),
        (json!({"limit":4294967296u64}), false),
        (json!({"limit":"1"}), false),
        (json!({"sort":"unknown"}), false),
        (json!({"unexpected":true}), false),
    ] {
        assert_eq!(validator.is_valid(&input), valid, "{input}");
        assert_eq!(
            serde_json::from_value::<MarketListParams>(input.clone()).is_ok(),
            valid,
            "{input}"
        );
    }
    let params: MarketListParams = serde_json::from_value(json!({})).expect("defaults");
    assert_eq!(params.limit.get(), 20);
    let cli = Cli::try_parse_from(["pascal", "market", "list"]).expect("CLI defaults");
    let pascal_cli::cli::Command::Market(pascal_cli::cli::MarketCommand::List(cli_params)) =
        cli.command
    else {
        panic!("list")
    };
    assert_eq!(params.limit, cli_params.limit);
    assert_eq!(
        serde_json::to_value(params.sort).expect("sort"),
        serde_json::to_value(cli_params.sort).expect("sort")
    );
    let get = catalog
        .data
        .commands
        .iter()
        .find(|c| c.command == "market get")
        .expect("get");
    let validator = jsonschema::validator_for(&get.input).expect("symbol schema");
    for symbol in [
        "example.alice",
        "A.B",
        "A.1",
        "nope",
        "A.B.C",
        "1A.B",
        "A._B",
        "A.B ",
        "A.é",
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAA.BB",
    ] {
        let input = json!({"symbol":symbol});
        let parsed = serde_json::from_value::<MarketGetParams>(input.clone());
        let cli = Cli::try_parse_from(["pascal", "market", "get", symbol]);
        assert_eq!(parsed.is_ok(), cli.is_ok(), "{symbol}");
        assert_eq!(validator.is_valid(&input), parsed.is_ok(), "{symbol}");
        if let Ok(params) = parsed {
            assert_eq!(params.symbol.as_str(), symbol.to_ascii_uppercase());
        }
    }
}

#[test]
fn closing_stdout_early_is_a_successful_pipe_termination() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pascal"))
        .arg("schema")
        .env_remove("PASCAL_CLI_OUTPUT")
        .env_remove("PASCAL_CLI_TIMEOUT")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    drop(child.stdout.take());
    let output = child.wait_with_output().expect("wait");
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
}

#[test]
fn order_dry_runs_are_unsigned_offline_and_use_the_preview_schema() {
    let catalog = response(&run(&["schema"], None));
    let preview = jsonschema::validator_for(&catalog["data"]["preview"]).expect("preview schema");
    let success = jsonschema::validator_for(&catalog["data"]["success"]).expect("success schema");
    let owner = "11111111111111111111111111111111";
    for (name, args) in [
        (
            "place",
            vec![
                "place",
                "EXAMPLE.ALICE",
                "--owner",
                owner,
                "--side",
                "bid",
                "--price",
                "0.55",
                "--size",
                "01",
                "--client-order-id",
                "0042",
            ],
        ),
        (
            "buy",
            vec![
                "buy",
                "EXAMPLE.ALICE",
                "--owner",
                owner,
                "--outcome",
                "no",
                "--price",
                "0.3",
                "--size",
                "10",
            ],
        ),
        (
            "cancel",
            vec!["cancel", "--owner", owner, "--client-order-id", "0042"],
        ),
        (
            "cancel-all",
            vec!["cancel-all", "EXAMPLE.ALICE", "--owner", owner],
        ),
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_pascal"))
            .arg("order")
            .args(args)
            .args([
                "--dry-run",
                "--config",
                "/nonexistent/pascal-preview-config.json",
                "-o",
                "json",
            ])
            .output()
            .expect("preview without credentials");
        assert!(result.status.success());
        let value = response(&result);
        success.validate(&value).expect("success envelope");
        preview.validate(&value["data"]).expect("preview data");
        assert_eq!(value["data"]["dry_run"], true);
        assert_eq!(value["data"]["operation"][name]["owner"], owner);
        assert_eq!(value["meta"], json!({"schema_version":2}));
        let text = value.to_string();
        assert!(!text.contains("signature") && !text.contains("client_ts_ms"));
        // Buying No at 0.30 is sent as an ask at 0.70; other operations need no translation.
        let exchange_order = &value["data"]["exchange_order"];
        if name == "buy" {
            assert_eq!(value["data"]["operation"][name]["price"], "0.300000");
            assert_eq!(exchange_order["side"], "ASK");
            assert_eq!(exchange_order["price"], "0.700000");
            assert_eq!(exchange_order["reduce_only"], false);
            assert_eq!(
                exchange_order["client_order_id"],
                value["data"]["operation"][name]["client_order_id"]
            );
        } else {
            assert!(exchange_order.is_null());
        }
        if name == "place" {
            assert_eq!(value["data"]["operation"][name]["price"], "0.550000");
            assert_eq!(value["data"]["operation"][name]["size"], "1");
            assert_eq!(value["data"]["operation"][name]["client_order_id"], "42");
        }
    }
    let invalid = run(
        &[
            "order",
            "place",
            "EXAMPLE.ALICE",
            "--owner",
            owner,
            "--side",
            "bid",
            "--price",
            "0.5",
            "--size",
            "1",
            "--client-order-id",
            "42",
            "--tif",
            "gtt",
            "--dry-run",
        ],
        None,
    );
    assert_eq!(invalid.status.code(), Some(2));
    assert_eq!(response(&invalid)["error"]["code"], "USAGE");
}

#[test]
fn omitted_client_order_ids_default_to_increasing_unix_microseconds() {
    let now = || {
        let elapsed = SystemTime::now().duration_since(UNIX_EPOCH).expect("clock");
        u64::try_from(elapsed.as_micros()).expect("microseconds")
    };
    let preview = || {
        let output = run(
            &[
                "order",
                "place",
                "EXAMPLE.ALICE",
                "--owner",
                "11111111111111111111111111111111",
                "--side",
                "bid",
                "--price",
                "0.5",
                "--size",
                "1",
                "--dry-run",
            ],
            None,
        );
        assert!(output.status.success());
        let id = &response(&output)["data"]["operation"]["place"]["client_order_id"];
        id.as_str()
            .expect("generated ID")
            .parse::<u64>()
            .expect("u64")
    };
    let before = now();
    let (first, second) = (preview(), preview());
    assert!(before <= first && first < second && second <= now());

    // One process never repeats an ID, even within a microsecond.
    let ids: Vec<_> = (0..1000)
        .map(|_| OrderId::generate().expect("ID").value())
        .collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));

    let catalog = schema::run(&SchemaParams { command: vec![] }).expect("catalog");
    let place = catalog
        .data
        .commands
        .iter()
        .find(|c| c.command == "order place")
        .expect("place");
    let required = place.input["required"].as_array().expect("required inputs");
    assert!(!required.contains(&json!("client_order_id")));
}
