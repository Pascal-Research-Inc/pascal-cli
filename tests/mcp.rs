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
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pascal"))
            .args(["mcp", "-o", "table"])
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
    let mut session = Session::start();
    let hello = session.request(1,"initialize",json!({
        "protocolVersion":"2025-11-25", "capabilities":{}, "clientInfo":{"name":"test","version":"1"}
    }));
    assert_eq!(hello["result"]["serverInfo"]["name"], "pascal");
    session.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let list = session.request(2, "tools/list", json!({}));
    let tools = list["result"]["tools"].as_array().expect("tools");
    assert_eq!(tools.len(), 9);
    assert!(list["result"].get("nextCursor").is_none());
    for tool in tools {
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
