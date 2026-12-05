//! 只读 MCP (2.0 P9): the real `pomelo-mcp` started as an Agent starts it, over stdin / stdout, on made-up data in a
//! temporary folder (`POMELO_DATA_DIR`): handshake, list, 一步一步 and 来日方长 read, a module not sent to the cloud refused.

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn an_agent_starts_it_and_reads() {
    let dir = std::env::temp_dir().join(format!("pomelo-test-{}-mcp-bin", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    pomelo_lib::mcp::sample(&dir, true).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_pomelo-mcp")).env("POMELO_DATA_DIR", &dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut ask = |msg: Value| -> Option<Value> {
        writeln!(input, "{msg}").unwrap();
        input.flush().unwrap();
        msg.get("id")?;
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        Some(serde_json::from_str(&line).unwrap())
    };
    let r = ask(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "0" } } })).unwrap();
    assert_eq!(r["result"]["serverInfo"]["name"], "pomelo");
    ask(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    let r = ask(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).unwrap();
    let tools: Vec<&str> = r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(tools.contains(&"pomelo_todo") && tools.contains(&"pomelo_days") && !tools.contains(&"pomelo_notes"), "{tools:?}");
    let text = |r: &Value| r["result"]["content"][0]["text"].as_str().unwrap().to_string();
    let r = ask(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "pomelo_todo", "arguments": { "view": "today" } } })).unwrap();
    assert!(text(&r).contains("交开题报告"), "{r}");
    let r = ask(json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "pomelo_days", "arguments": { "view": "list" } } })).unwrap();
    assert!(text(&r).contains("妈妈"), "{r}");
    let r = ask(json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "pomelo_books", "arguments": { "view": "list" } } })).unwrap();
    assert!(text(&r).contains("不发给云端模型") && !text(&r).contains("小王子"), "{r}");
    drop(input);
    assert!(child.wait().unwrap().success());
    let _ = std::fs::remove_dir_all(&dir);
}
