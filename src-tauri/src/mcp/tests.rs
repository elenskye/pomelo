use super::*;
use crate::db::tests::temp_dir;

fn rpc(s: &mut Server, id: i64, method: &str, params: Value) -> Value {
    s.handle(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })).unwrap()
}

fn call(s: &mut Server, name: &str, args: Value) -> (String, bool) {
    let r = rpc(s, 9, "tools/call", json!({ "name": name, "arguments": args }));
    (r["result"]["content"][0]["text"].as_str().unwrap().to_string(), r["result"]["isError"].as_bool().unwrap())
}

fn names(r: &Value) -> Vec<String> {
    r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
}

#[test]
fn shakes_hands_lists_and_reads_what_may_go() {
    let dir = temp_dir("mcp-read");
    sample(&dir, true).unwrap();
    let mut s = Server::new(dir.to_path_buf());
    let r = rpc(&mut s, 1, "initialize", json!({ "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": { "name": "t", "version": "0" } }));
    assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(r["result"]["serverInfo"]["name"], "pomelo");
    assert!(r["result"]["capabilities"]["tools"].is_object());
    assert!(s.handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    assert_eq!(rpc(&mut s, 2, "ping", json!({}))["result"], json!({}));

    let r = rpc(&mut s, 3, "tools/list", json!({}));
    let tools = names(&r);
    // the modules' views (not the hidden 念念不忘), the made ones none, search and read; nothing of 柚子's own
    for t in ["pomelo_todo", "pomelo_days", "pomelo_media", "pomelo_search", "pomelo_read"] {
        assert!(tools.contains(&t.to_string()), "{t}: {tools:?}");
    }
    for t in ["pomelo_notes", "talk_recall", "memory_add", "pomelo_recall", "pomelo_memory", "pomelo_schedule", "pomelo_kb", "pomelo_lists", "ask_me"] {
        assert!(!tools.iter().any(|x| x == t), "{t}: {tools:?}");
    }
    assert!(r["result"]["tools"].as_array().unwrap().iter().all(|t| t["annotations"]["readOnlyHint"] == true && t["inputSchema"]["type"] == "object"));
    let search = r["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "pomelo_search").unwrap();
    assert!(search["description"].as_str().unwrap().contains("按字") && !search["description"].as_str().unwrap().contains("recall"));

    let (text, err) = call(&mut s, "pomelo_todo", json!({ "view": "today" }));
    assert!(!err && text.contains("交开题报告"), "{text}");
    let (text, err) = call(&mut s, "pomelo_days", json!({ "view": "list" }));
    assert!(!err && text.contains("妈妈"), "{text}");
    // 摸鱼读读 isn't given to MCP: refused, said so
    let (text, err) = call(&mut s, "pomelo_books", json!({ "view": "list" }));
    assert!(!err && text.contains("不发给 MCP") && !text.contains("小王子") && !text.contains("本地模型"), "{text}");
    // hidden: no tool at all
    let (text, err) = call(&mut s, "pomelo_notes", json!({ "view": "recent" }));
    assert!(err && text.contains("没有叫 pomelo_notes"), "{text}");
    // search by words, then read a result in full; the refused module isn't searched
    let (text, err) = call(&mut s, "pomelo_search", json!({ "query": "开题" }));
    assert!(!err && text.contains("[1]") && text.contains("交开题报告"), "{text}");
    let (text, err) = call(&mut s, "pomelo_read", json!({ "n": 1 }));
    assert!(!err && text.contains("交开题报告"), "{text}");
    let (text, _) = call(&mut s, "pomelo_search", json!({ "query": "小王子" }));
    assert!(text.starts_with("没有找到"), "{text}");
    assert_eq!(rpc(&mut s, 4, "resources/list", json!({}))["error"]["code"], -32601);

    // every call logged, newest first, no data in it
    let log = recent(&dir, 50);
    assert_eq!(log.len(), 7);
    assert_eq!(log[0].tool, "pomelo_search");
    assert_eq!(log.iter().map(|e| e.state.as_str()).collect::<Vec<_>>(), ["ok", "ok", "ok", "failed", "blocked", "ok", "ok"]);
    assert!(log.iter().all(|e| !e.at.is_empty()));

    // the databases are only read
    let c = Connection::open(dir.join("pomelo.db")).unwrap();
    assert_eq!(c.query_row("SELECT count(*) FROM todo_tasks", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
}

#[test]
fn refuses_when_off_or_without_data() {
    let dir = temp_dir("mcp-off");
    let mut s = Server::new(dir.to_path_buf());
    let r = rpc(&mut s, 1, "initialize", json!({ "protocolVersion": "2025-06-18" }));
    assert!(r["error"]["message"].as_str().unwrap().contains("先打开一次柚儿园"), "{r}");
    sample(&dir, false).unwrap();
    let r = rpc(&mut s, 1, "initialize", json!({ "protocolVersion": "2099-01-01" }));
    assert_eq!(r["error"]["message"], OFF);
    assert_eq!(rpc(&mut s, 2, "tools/list", json!({}))["error"]["message"], OFF);
    let (text, err) = call(&mut s, "pomelo_todo", json!({ "view": "today" }));
    assert!(err && text == OFF);
    assert_eq!(recent(&dir, 5)[0].state, "off");
    // switched on while connected: works from the next call; an unknown version gets the newest
    let y = Connection::open(dir.join("youzi.db")).unwrap();
    store::pref_set(&y, ENABLED, &true).unwrap();
    let r = rpc(&mut s, 3, "initialize", json!({ "protocolVersion": "2099-01-01" }));
    assert_eq!(r["result"]["protocolVersion"], PROTOCOLS[0]);
    assert!(!call(&mut s, "pomelo_todo", json!({ "view": "today" })).1);
}

#[test]
fn an_older_database_is_left_for_pomelo_to_upgrade() {
    let dir = temp_dir("mcp-old");
    sample(&dir, true).unwrap();
    Connection::open(dir.join("pomelo.db")).unwrap().pragma_update(None, "user_version", 40).unwrap();
    let mut s = Server::new(dir.to_path_buf());
    let r = rpc(&mut s, 1, "initialize", json!({}));
    assert!(r["error"]["message"].as_str().unwrap().contains("旧版本"), "{r}");
}

#[test]
fn serve_reads_lines_and_answers_requests_only() {
    let dir = temp_dir("mcp-serve");
    sample(&dir, true).unwrap();
    let input = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } }).to_string(),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string(),
        "not json".to_string(),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "pomelo_days", "arguments": { "view": "soon" } } }).to_string(),
    ]
    .join("\n");
    let mut out = vec![];
    serve(dir.to_path_buf(), input.as_bytes(), &mut out).unwrap();
    let lines: Vec<Value> = String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["id"], 1);
    assert_eq!(lines[1]["error"]["code"], -32700);
    assert_eq!(lines[2]["id"], 2);
    assert_eq!(lines[2]["result"]["isError"], false);
}

#[test]
fn the_log_keeps_the_last_ones() {
    let dir = temp_dir("mcp-log");
    for i in 0..(LOG_KEEP + 5) {
        log(&dir, &LogEntry { at: String::new(), tool: format!("t{i}"), label: String::new(), state: "ok".into(), via: None });
    }
    let all = recent(&dir, 1000);
    assert_eq!(all.len(), LOG_KEEP);
    assert_eq!(all[0].tool, format!("t{}", LOG_KEEP + 4));
    // past twice the limit the file is cut back to the last ones (no temporary file left)
    for i in 0..(LOG_KEEP * 2) {
        log(&dir, &LogEntry { at: String::new(), tool: format!("u{i}"), label: String::new(), state: "ok".into(), via: None });
    }
    let lines = std::fs::read_to_string(dir.join(LOG)).unwrap().lines().count();
    assert!(lines <= LOG_KEEP * 2 && lines >= LOG_KEEP, "{lines}");
    assert_eq!(recent(&dir, 1)[0].tool, format!("u{}", LOG_KEEP * 2 - 1));
    assert!(std::fs::read_dir(&*dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
}

/// Several MCP processes logging at once: each line appended, none lost.
#[test]
fn logs_written_at_once_all_stay() {
    let dir = temp_dir("mcp-log-race");
    let root = dir.to_path_buf();
    let threads: Vec<_> = (0..4)
        .map(|t| {
            let root = root.clone();
            std::thread::spawn(move || {
                for i in 0..40 {
                    log(&root, &LogEntry { at: String::new(), tool: format!("t{t}-{i}"), label: String::new(), state: "ok".into(), via: None });
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    let all = recent(&root, 1000);
    assert_eq!(all.len(), 160);
    assert!(all.iter().all(|e| e.tool.starts_with('t')));
}

/// 柚子's conversations take none of the search's places: a task among many conversations of its name is still found.
#[test]
fn searching_leaves_conversations_out_before_counting() {
    let dir = temp_dir("mcp-search-youzi");
    sample(&dir, true).unwrap();
    let paths = DataPaths::new(dir.to_path_buf());
    let youzi = store::open(&paths.youzi_db, &paths.backups).unwrap();
    let pomelo = db::open(&paths.db).unwrap();
    // 20 conversations named like the task, indexed
    for i in 0..20 {
        crate::youzi::library::create(&youzi, &format!("开题报告 {i}"), "", None).unwrap();
    }
    let search = crate::search::store::open(&paths.search_db).unwrap();
    for (i, s) in crate::search::sources::SOURCES.iter().enumerate().filter(|(_, s)| s.db == crate::search::sources::Db::Youzi) {
        crate::search::indexer::apply(&search, i, crate::search::sources::read(&youzi, s).unwrap()).unwrap();
    }
    let mask = search_mask(&[], &access(&pomelo, &youzi));
    assert!(crate::search::sources::SOURCES.iter().enumerate().all(|(i, s)| s.module != "youzi" || mask & (1 << i) == 0));
    drop((youzi, pomelo, search));
    let mut s = Server::new(dir.to_path_buf());
    let (text, err) = call(&mut s, "pomelo_search", json!({ "query": "开题报告" }));
    assert!(!err && text.contains("交开题报告"), "{text}");
}

#[test]
fn the_line_for_claude_code() {
    assert_eq!(line("/A/pomelo-mcp", None), "claude mcp add pomelo -- \"/A/pomelo-mcp\"");
    assert_eq!(line("/A/pomelo-mcp", Some(Path::new("/tmp/x"))), "claude mcp add pomelo -e POMELO_DATA_DIR=\"/tmp/x\" -- \"/A/pomelo-mcp\"");
    assert_eq!(muse_line("/A/pomelo-mcp", None), "muse mcp add pomelo -- \"/A/pomelo-mcp\"");
    assert_eq!(muse_line("/A/pomelo-mcp", Some(Path::new("/tmp/x"))), "muse mcp add pomelo -- env POMELO_DATA_DIR=\"/tmp/x\" \"/A/pomelo-mcp\"");
}

/// Made-up data for trying an Agent by hand: `POMELO_MCP_SAMPLE=<empty folder> cargo test mcp::tests::sample_folder -- --ignored`.
#[test]
#[ignore]
fn sample_folder() {
    let dir = std::env::var("POMELO_MCP_SAMPLE").expect("POMELO_MCP_SAMPLE");
    sample(Path::new(&dir), true).unwrap();
}

#[test]
fn media_uses_mcp_permissions_for_new_and_old_names() {
    let dir = temp_dir("mcp-media");
    sample(&dir, true).unwrap();
    let p = Connection::open(dir.join("pomelo.db")).unwrap();
    let y = Connection::open(dir.join("youzi.db")).unwrap();
    let mut s = Server::new(dir.to_path_buf());
    for (allowed, hidden, denied) in [("books", "films", "games"), ("films", "games", "books"), ("games", "books", "films")] {
        crate::settings::set(&p, data::HIDDEN_KEY, &json!([hidden])).unwrap();
        for k in ["books", "films", "games"] { data::set_mcp(&y, k, k != denied, &[]).unwrap(); }
        let r = rpc(&mut s, 3, "tools/list", json!({}));
        let media = r["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == data::MEDIA_TOOL).unwrap();
        assert_eq!(media["inputSchema"]["properties"]["kind"]["enum"], json!([allowed]));
        for k in ["books", "films", "games"] {
            let modern = call(&mut s, data::MEDIA_TOOL, json!({"kind":k,"view":"list"}));
            let legacy = call(&mut s, &format!("pomelo_{k}"), json!({"view":"list"}));
            assert_eq!(modern, legacy);
            if k == hidden { assert!(modern.0.contains("隐藏")); }
            if k == denied { assert!(modern.0.contains("不发给 MCP")); }
            if k == allowed { assert!(!modern.1 && !modern.0.contains("不发给 MCP") && !modern.0.contains("隐藏")); }
        }
    }
    assert!(call(&mut s, data::MEDIA_TOOL, json!({"kind":"finance","view":"list"})).1);
}
