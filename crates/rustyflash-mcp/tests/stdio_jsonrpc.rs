#![forbid(unsafe_code)]

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn stdio_jsonrpc_handshake_lists_all_7_tools_and_3_resources() {
    let bin = env!("CARGO_BIN_EXE_rustyflash-mcp");
    let mut child = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn rustyflash-mcp");

    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);

    // 1. initialize
    let init_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "rustyflash-test", "version": "0.1.0" }
        }
    });
    writeln!(stdin, "{init_req}").unwrap();
    stdin.flush().unwrap();

    let mut line = String::new();
    reader.read_line(&mut line).unwrap();
    let init_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(init_resp["id"], 1);
    assert_eq!(init_resp["result"]["serverInfo"]["name"], "rustyflash-mcp");

    // 2. notifications/initialized
    let notif = serde_json::json!({
        "jsonrpc": "2.0",
        "method": "notifications/initialized"
    });
    writeln!(stdin, "{notif}").unwrap();
    stdin.flush().unwrap();

    // 3. tools/list
    let tools_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/list",
        "params": {}
    });
    writeln!(stdin, "{tools_req}").unwrap();
    stdin.flush().unwrap();

    line.clear();
    reader.read_line(&mut line).unwrap();
    let tools_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    let tools = tools_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 7, "expected 7 MCP tools, got {tools:?}");

    // 4. resources/list
    let res_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "resources/list",
        "params": {}
    });
    writeln!(stdin, "{res_req}").unwrap();
    stdin.flush().unwrap();

    line.clear();
    reader.read_line(&mut line).unwrap();
    let res_resp: serde_json::Value = serde_json::from_str(&line).unwrap();
    let resources = res_resp["result"]["resources"].as_array().unwrap();
    assert_eq!(
        resources.len(),
        3,
        "expected 3 MCP resources, got {resources:?}"
    );

    drop(stdin);
    let _ = child.wait();
}
