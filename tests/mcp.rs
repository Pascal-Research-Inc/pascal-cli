//! Exercise the real stdio transport without accessing the public API.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

mod common;

struct Session {
    child: Child,
    input: Option<ChildStdin>,
    output: Receiver<Value>,
}
impl Session {
    fn start(args: &[&str]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pascal"))
            .args(["mcp", "-o", "table"])
            .args(args)
            .env_remove("PASCAL_CLI_TIMEOUT")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("MCP server");
        let input = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout");
        let (sender, output) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let value = serde_json::from_str(&line.expect("MCP line"))
                    .expect("stdout is JSON-RPC only");
                if sender.send(value).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            input,
            output,
        }
    }
    fn send(&mut self, value: Value) {
        let input = self.input.as_mut().expect("stdin");
        writeln!(input, "{value}").expect("write");
        input.flush().expect("flush");
    }
    fn request(&mut self, id: u32, method: &str, params: Value) -> Value {
        self.send(json!({"jsonrpc":"2.0","id":id,"method":method,"params":params}));
        let response = self
            .output
            .recv_timeout(Duration::from_secs(5))
            .expect("MCP response within timeout");
        assert_eq!(response["jsonrpc"], "2.0");
        assert_eq!(response["id"], id);
        response
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn stdio_initializes_discovers_read_tools_and_reports_errors_without_human_output() {
    let mut session = Session::start(&[]);
    let hello = session.request(1,"initialize",json!({
        "protocolVersion":"2025-11-25", "capabilities":{}, "clientInfo":{"name":"test","version":"1"}
    }));
    assert_eq!(hello["result"]["serverInfo"]["name"], "pascal");
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let list = session.request(2, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().expect("tools");
    assert_eq!(tools.len(), 21);
    assert!(list["result"].get("nextCursor").is_none());
    for tool in tools {
        assert_ne!(tool["name"], "pascal_auth_check");
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        jsonschema::validator_for(&tool["inputSchema"]).expect("valid input schema");
        assert!(tool.get("outputSchema").is_none());
    }
    let failure = session.request(
        3,
        "tools/call",
        json!({"name":"pascal_market_get","arguments":{}}),
    );
    assert_eq!(failure["result"]["isError"], true);
    assert_eq!(
        failure["result"]["structuredContent"]["error"]["code"],
        "USAGE"
    );
    let unknown = session.request(
        4,
        "tools/call",
        json!({"name":"pascal_order_place","arguments":{}}),
    );
    assert_eq!(unknown["error"]["code"], -32602);
    drop(session.input.take());
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(status) = session.child.try_wait().expect("exit status") {
            assert!(status.success());
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "server exits when stdin closes"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn trading_tools_require_startup_opt_in_and_reject_another_owner_locally() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("pascal-mcp-trading-test-{}", std::process::id()));
    fs::create_dir(&dir).expect("directory");
    let config = dir.join("config.json");
    common::write_config(&config, "GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB", 8);
    let mut session = Session::start(&[
        "--enable-trading",
        "--config",
        config.to_str().expect("path"),
    ]);
    session.request(1,"initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}));
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let list = session.request(2, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().expect("tools");
    assert_eq!(tools.len(), 27);
    for tool in tools {
        assert_ne!(tool["name"], "pascal_auth_check");
        let name = tool["name"].as_str().expect("name");
        let trading = name.starts_with("pascal_order_")
            && !matches!(name, "pascal_order_list" | "pascal_order_status");
        assert_eq!(tool["annotations"]["readOnlyHint"], !trading);
        assert_eq!(tool["annotations"]["destructiveHint"], trading);
        assert!(tool.get("outputSchema").is_none());
        assert_eq!(
            tool["inputSchema"]["properties"]
                .get("acknowledged")
                .is_some(),
            trading
        );
    }
    let failed = session.request(
        3,
        "tools/call",
        json!({"name":"pascal_order_place","arguments":{
            "owner":"11111111111111111111111111111111","symbol":"SIM_EVENT_1.MARKET_1",
            "side":"BID","price":"0.5","size":"1","client_order_id":"42","acknowledged":true
        }}),
    );
    assert_eq!(failed["result"]["isError"], true);
    assert_eq!(
        failed["result"]["structuredContent"]["error"]["code"],
        "USAGE"
    );
    drop(session);
    fs::remove_dir_all(dir).expect("remove test files");
}

#[test]
fn stdio_serves_the_guide_skills_and_schema_as_resources() {
    let mut session = Session::start(&[]);
    let hello = session.request(1,"initialize",json!({
        "protocolVersion":"2025-11-25", "capabilities":{}, "clientInfo":{"name":"test","version":"1"}
    }));
    assert!(hello["result"]["capabilities"]["resources"].is_object());
    let instructions = hello["result"]["instructions"]
        .as_str()
        .expect("instructions");
    assert!(instructions.contains("pascal://context") && instructions.contains("--enable-trading"));
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let list = session.request(2, "resources/list", json!({}));
    let uris: Vec<_> = list["result"]["resources"]
        .as_array()
        .expect("resources")
        .iter()
        .map(|r| r["uri"].as_str().expect("uri").to_owned())
        .collect();
    assert_eq!(
        uris,
        [
            "pascal://context",
            "pascal://skills/pascal",
            "pascal://skills/pascal-setup",
            "pascal://schema"
        ]
    );
    let read = |session: &mut Session, id: u32, uri: &str| {
        session.request(id, "resources/read", json!({"uri": uri}))["result"]["contents"][0].clone()
    };
    let context = read(&mut session, 3, "pascal://context");
    assert_eq!(context["text"], pascal_cli::agent::CONTEXT);
    assert_eq!(context["mimeType"], "text/markdown");
    let skill = read(&mut session, 4, "pascal://skills/pascal-setup");
    assert_eq!(skill["text"], pascal_cli::agent::SKILLS[1].1);
    let schema = read(&mut session, 5, "pascal://schema");
    assert_eq!(schema["mimeType"], "application/json");
    let catalog: Value =
        serde_json::from_str(schema["text"].as_str().expect("text")).expect("JSON");
    assert!(catalog["commands"].as_array().expect("commands").len() > 30);
    let missing = session.request(6, "resources/read", json!({"uri": "pascal://nothing"}));
    assert!(missing["error"].is_object());
}

#[test]
fn stdio_writes_one_audit_line_per_tool_call_to_stderr() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_pascal"))
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("MCP server");
    let mut input = child.stdin.take().expect("stdin");
    let mut output = BufReader::new(child.stdout.take().expect("stdout")).lines();
    let mut request = |message: Value| {
        writeln!(input, "{message}").expect("write");
        input.flush().expect("flush");
    };
    request(
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
        "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}),
    );
    output.next().expect("initialized").expect("line");
    request(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    // Both calls fail validation locally, so nothing reaches the network.
    for (id, arguments) in [(2, json!({})), (3, json!({"symbol": "not a symbol"}))] {
        request(json!({"jsonrpc":"2.0","id":id,"method":"tools/call",
            "params":{"name":"pascal_market_get","arguments":arguments}}));
        output.next().expect("response").expect("line");
    }
    drop(input);
    let finished = child.wait_with_output().expect("exit");
    let lines: Vec<Value> = String::from_utf8(finished.stderr)
        .expect("text")
        .lines()
        .map(|line| serde_json::from_str(line).expect("each stderr line is JSON"))
        .collect();
    assert_eq!(lines.len(), 2);
    for (line, arguments) in lines
        .iter()
        .zip([json!({}), json!({"symbol": "not a symbol"})])
    {
        let audit = &line["mcp_audit"];
        assert_eq!(audit["tool"], "pascal_market_get");
        assert_eq!(audit["arguments"], arguments);
        assert_eq!(audit["outcome"], "USAGE");
        assert!(audit["time_ms"].is_u64() && audit["duration_ms"].is_u64());
    }
}
