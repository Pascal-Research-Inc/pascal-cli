//! Exercise the real stdio transport without accessing the public API.

use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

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
    assert_eq!(tools.len(), 17);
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
    let key = dir.join("key.json");
    fs::write(&key, serde_json::to_vec(&vec![8u8; 32]).expect("seed")).expect("key");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&key, fs::Permissions::from_mode(0o600)).expect("permissions");
    }
    let config = dir.join("config.json");
    fs::write(
        &config,
        json!({"owner":"GmaDrppBC7P5ARKV8g3djiwP89vz1jLK23V2GBjuAEGB","key_file":key}).to_string(),
    )
    .expect("config");
    let mut session = Session::start(&[
        "--enable-trading",
        "--config",
        config.to_str().expect("path"),
    ]);
    session.request(1,"initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}));
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let list = session.request(2, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().expect("tools");
    assert_eq!(tools.len(), 20);
    for tool in tools {
        assert_ne!(tool["name"], "pascal_auth_check");
        let trading = tool["name"]
            .as_str()
            .expect("name")
            .starts_with("pascal_order_");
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
