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
    assert!(text(&r).contains("不发给 MCP") && !text(&r).contains("小王子"), "{r}");
    drop(input);
    assert!(child.wait().unwrap().success());
    let _ = std::fs::remove_dir_all(&dir);
}

/// One HTTP/1.1 request on its own connection: (status, Mcp-Session-Id, body).
fn http(addr: &str, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, Option<String>, String) {
    let (status, sid, _, body) = http_full(addr, method, path, headers, body);
    (status, sid, body)
}

/// As `http`, with the `Set-Cookie` it got.
fn http_full(addr: &str, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> (u16, Option<String>, Option<String>, String) {
    use std::io::Read;
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    let extra: String = headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
    let host = if headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("Host")) { String::new() } else { format!("Host: {addr}\r\n") };
    write!(s, "{method} {path} HTTP/1.1\r\n{host}Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (head, rest) = out.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    let sid = head.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case("mcp-session-id")).map(|(_, v)| v.to_string()));
    let cookie = head.lines().find_map(|l| l.split_once(": ").filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie")).map(|(_, v)| v.split(';').next().unwrap_or("").to_string()));
    (status, sid, cookie, rest.to_string())
}

#[test]
fn over_http_on_scratch_data() {
    use pomelo_lib::mcp::oauth;
    let dir = std::env::temp_dir().join(format!("pomelo-test-{}-mcp-http-bin", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    pomelo_lib::mcp::sample(&dir, true).unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_pomelo-mcp")).args(["--http", "127.0.0.1:0"]).env("POMELO_DATA_DIR", &dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
    let mut err = BufReader::new(child.stderr.take().unwrap());
    let mut first = String::new();
    err.read_line(&mut first).unwrap();
    let addr = first.split("http://").nth(1).and_then(|r| r.split('/').next()).unwrap().to_string();
    std::thread::spawn(move || std::io::copy(&mut err, &mut std::io::sink()));

    // no token: 401; the sign-in (approved at once on scratch data)
    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } }).to_string();
    assert_eq!(http(&addr, "POST", "/mcp", &[], &init).0, 401);
    // another Host (DNS rebinding): refused
    assert_eq!(http(&addr, "POST", "/mcp", &[("Host", "evil.example")], &init).0, 403);
    let (_, _, body) = http(&addr, "POST", "/register", &[], r#"{"client_name":"t","redirect_uris":["https://t.example/cb"]}"#);
    let client = serde_json::from_str::<Value>(&body).unwrap()["client_id"].as_str().unwrap().to_string();
    let verifier = "verifier-0123456789-0123456789-0123456789-xyz";
    let (status, _, cookie, page) = http_full(&addr, "GET", &format!("/authorize?response_type=code&client_id={client}&code_challenge={}&code_challenge_method=S256", oauth::s256(verifier)), &[], "");
    assert_eq!(status, 200, "{page}");
    let id = page.split("const id=\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    let cookie = cookie.expect("the waiting browser's cookie");
    let (_, _, body) = http(&addr, "GET", &format!("/authorize/status?id={id}"), &[], "");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["state"], "gone", "not without the cookie");
    let (_, _, body) = http(&addr, "GET", &format!("/authorize/status?id={id}"), &[("Cookie", cookie.as_str())], "");
    let to = serde_json::from_str::<Value>(&body).unwrap()["to"].as_str().unwrap().to_string();
    let code = oauth::form(to.split_once('?').unwrap().1)["code"].clone();
    let (_, _, body) = http(&addr, "POST", "/token", &[], &format!("grant_type=authorization_code&code={code}&client_id={client}&code_verifier={verifier}"));
    let bearer = format!("Bearer {}", serde_json::from_str::<Value>(&body).unwrap()["access_token"].as_str().unwrap());
    let auth = [("Authorization", bearer.as_str())];

    let (status, sid, body) = http(&addr, "POST", "/mcp", &auth, &init);
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("\"pomelo\""), "{body}");
    let sid = sid.unwrap();
    let with = [auth[0], ("Mcp-Session-Id", sid.as_str())];
    assert_eq!(http(&addr, "POST", "/mcp", &with, &json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string()).0, 202);
    let (_, _, body) = http(&addr, "POST", "/mcp", &with, &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "pomelo_days", "arguments": { "view": "list" } } }).to_string());
    assert!(body.contains("妈妈"), "{body}");
    // it writes (this folder's database only), and what it wrote is read back
    let call = |name: &str, args: Value| http(&addr, "POST", "/mcp", &with, &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": name, "arguments": args } }).to_string()).2;
    let body = call("pomelo_update_todo", json!({ "object": "task", "action": "add", "name": "交房租", "group": "学习" }));
    assert!(body.contains("已写好") && body.contains("\"isError\":false"), "{body}");
    assert!(call("pomelo_todo", json!({ "view": "tree", "group": "学习" })).contains("交房租"));
    assert_eq!(http(&addr, "GET", "/mcp", &with, "").0, 405);
    let _ = child.kill();
    let _ = child.wait();

    // the installed app's folder (no POMELO_DATA_DIR) is refused
    let out = Command::new(env!("CARGO_BIN_EXE_pomelo-mcp")).args(["--http", "127.0.0.1:0"]).env_remove("POMELO_DATA_DIR").env("HOME", &dir).output().unwrap();
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("临时"), "{out:?}");
    let _ = std::fs::remove_dir_all(&dir);
}
