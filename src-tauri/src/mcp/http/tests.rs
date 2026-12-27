use super::*;

fn req(method: &str, url: &str, headers: &[(&str, &str)], body: &str) -> Req {
    let mut h: Vec<(String, String)> = vec![("Host".into(), "mcp.test".into())];
    h.extend(headers.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    Req { method: method.into(), url: url.into(), headers: h, body: body.as_bytes().to_vec() }
}

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pomelo-test-{}-mcp-http-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    crate::mcp::sample(&dir, true).unwrap();
    dir
}

fn muse(dir: &Path, auto: bool) -> Http {
    Http::new(dir.to_path_buf(), Auth::new(oauth::Saved::default(), auto), Guard::new(Some("mcp.test"), 8765, false), desk(dir))
}

fn desk(dir: &Path) -> Desk {
    Desk::new(Plain::new(dir.join("pomelo.db")))
}

#[test]
fn signs_in_then_reads_in_sessions() {
    let dir = scratch("read");
    let h = muse(&dir, true);

    // no token: 401 pointing at the metadata, which points at the sign-in
    let r = h.route(&req("POST", "/mcp", &[], r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#));
    assert_eq!(r.status, 401);
    assert_eq!(r.headers[0].1, "Bearer resource_metadata=\"https://mcp.test/.well-known/oauth-protected-resource\"");
    let r = h.route(&req("GET", "/.well-known/oauth-protected-resource/mcp", &[], ""));
    assert_eq!(serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["authorization_servers"][0], "https://mcp.test");
    let r = h.route(&req("GET", "/.well-known/oauth-authorization-server", &[], ""));
    assert_eq!(serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["token_endpoint"], "https://mcp.test/token");
    assert_eq!(h.route(&req("POST", "/mcp", &[("Authorization", "Bearer nope")], "{}")).status, 401);
    assert_eq!(h.route(&req("OPTIONS", "/mcp", &[], "")).status, 401);
    assert_eq!(h.route(&req("DELETE", "/mcp", &[], "")).status, 401);

    let token = sign_in_for_tests(&h);
    let auth = format!("Bearer {token}");
    let call = |h: &Http, session: Option<&str>, msg: Value| {
        let mut hs = vec![("Authorization", auth.as_str())];
        if let Some(s) = session {
            hs.push((SESSION_HEADER, s));
        }
        h.route(&req("POST", "/mcp", &hs, &msg.to_string()))
    };
    let r = call(&h, None, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": "Muse", "version": "1" } } }));
    assert_eq!((r.status, r.asked.as_str()), (200, "initialize(Muse 1, 2025-06-18)"));
    let id = r.session().unwrap().to_string();
    assert_eq!(id.len(), 32);
    let r = call(&h, Some(&id), json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    assert_eq!((r.status, r.body.is_none()), (202, true));

    // search, then read [1] in the same session; another session hasn't searched
    let r = call(&h, Some(&id), json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "pomelo_search", "arguments": { "query": "开题报告" } } }));
    assert!(r.body.as_deref().unwrap().contains("交开题报告"), "{r:?}");
    let read = json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "pomelo_read", "arguments": { "n": 1 } } });
    let v: Value = serde_json::from_str(call(&h, Some(&id), read.clone()).body.as_deref().unwrap()).unwrap();
    assert_eq!(v["result"]["isError"], false, "{v}");
    let other = call(&h, None, json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })).session().unwrap().to_string();
    let v: Value = serde_json::from_str(call(&h, Some(&other), read).body.as_deref().unwrap()).unwrap();
    assert_eq!(v["result"]["isError"], true, "{v}");
    // logged as Muse's
    let log = crate::mcp::recent(&dir, 5);
    assert!(log.iter().all(|e| e.via.as_deref() == Some("muse")), "{log:?}");

    // a session is its grant's: another grant's token can't use it
    let token2 = sign_in_for_tests(&h);
    let r = h.route(&req("POST", "/mcp", &[("Authorization", &format!("Bearer {token2}")), (SESSION_HEADER, &id)], &json!({ "jsonrpc": "2.0", "id": 9, "method": "ping" }).to_string()));
    assert_eq!(r.status, 404);

    // a batch; an unknown session; GET; another path; bad JSON; DELETE ends it
    let r = call(&h, Some(&id), json!([{ "jsonrpc": "2.0", "id": 4, "method": "ping" }, { "jsonrpc": "2.0", "method": "notifications/cancelled" }]));
    assert_eq!(serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap().as_array().unwrap().len(), 1);
    assert_eq!(call(&h, Some("nope"), json!({ "jsonrpc": "2.0", "id": 5, "method": "ping" })).status, 404);
    assert_eq!(h.route(&req("GET", "/mcp", &[("Authorization", &auth)], "")).status, 405);
    assert_eq!(h.route(&req("GET", "/elsewhere", &[], "")).status, 404);
    assert_eq!(h.route(&req("POST", "/mcp", &[("Authorization", &auth)], "{")).status, 400);
    assert_eq!(h.route(&req("DELETE", "/mcp", &[("Authorization", &auth), (SESSION_HEADER, &id)], "")).status, 200);
    assert_eq!(call(&h, Some(&id), json!({ "jsonrpc": "2.0", "id": 6, "method": "ping" })).status, 404);

    // Muse's switch off: it says so (the Agents' switch is another)
    let youzi = crate::youzi::store::open(&dir.join("youzi.db"), &dir.join("backups")).unwrap();
    crate::youzi::store::pref_set(&youzi, crate::mcp::REMOTE, &false).unwrap();
    let r = call(&h, None, json!({ "jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": { "name": "pomelo_days", "arguments": { "view": "list" } } }));
    assert!(r.body.as_deref().unwrap().contains("没开云端 MCP"), "{r:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn only_its_own_host_and_origin() {
    let dir = scratch("host");
    let h = muse(&dir, false);
    let at = |host: &str, extra: &[(&str, &str)]| {
        let mut hs: Vec<(String, String)> = vec![("Host".into(), host.into())];
        hs.extend(extra.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        h.route(&Req { method: "GET".into(), url: "/.well-known/oauth-authorization-server".into(), headers: hs, body: vec![] })
    };
    // the 域名 and this Mac on its port
    assert_eq!(at("mcp.test", &[]).status, 200);
    assert_eq!(at("MCP.test", &[]).status, 200);
    assert_eq!(at("127.0.0.1:8765", &[]).status, 200);
    assert_eq!(at("localhost:8765", &[]).status, 200);
    // DNS rebinding and the like: another name, another port, no Host
    for bad in ["evil.example", "evil.example:8765", "127.0.0.1:9999", "mcp.test.evil.example", "x.trycloudflare.com"] {
        assert_eq!(at(bad, &[]).status, 403, "{bad}");
    }
    assert_eq!(h.route(&Req { method: "GET".into(), url: "/authorize".into(), ..Default::default() }).status, 403);
    // an Origin must be the same host
    assert_eq!(at("mcp.test", &[("Origin", "https://mcp.test")]).status, 200);
    for bad in ["https://evil.example", "null", "http://127.0.0.1:8765"] {
        assert_eq!(at("mcp.test", &[("Origin", bad)]).status, 403, "{bad}");
    }
    // the addresses come from the checked host, never X-Forwarded-*
    let r = at("mcp.test", &[("X-Forwarded-Proto", "http"), ("X-Forwarded-Host", "evil.example")]);
    assert_eq!(serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["issuer"], "https://mcp.test");
    let r = at("127.0.0.1:8765", &[("X-Forwarded-Proto", "https")]);
    assert_eq!(serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["issuer"], "http://127.0.0.1:8765");
    // a quick tunnel's name only when allowed
    let quick = Http::new(dir.clone(), Auth::new(oauth::Saved::default(), true), Guard::new(None, 8766, true), desk(&dir));
    let r = quick.route(&req("GET", "/.well-known/oauth-protected-resource", &[], ""));
    assert_eq!(r.status, 403);
    let r = quick.route(&Req { method: "GET".into(), url: "/.well-known/oauth-protected-resource".into(), headers: vec![("Host".into(), "a-b.trycloudflare.com".into())], body: vec![] });
    assert_eq!(r.status, 200);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_sign_in_over_http_out_of_its_window() {
    let dir = scratch("window");
    let h = muse(&dir, false);
    let cb = r#"{"client_name":"Muse","redirect_uris":["https://agent.meta.ai/api/hatch/oauth/callback"]}"#;
    // not opened: refused, nothing to click
    assert_eq!(h.route(&req("POST", "/register", &[], cb)).status, 403);
    let r = h.route(&req("GET", "/authorize?client_id=x", &[], ""));
    assert_eq!(r.status, 403);
    assert!(r.headers.iter().all(|(k, _)| *k != "Set-Cookie"));
    assert!(lock(&h.auth).take_raised().is_empty());
    // opened: the page shows the code Pomelo shows; the status only for the cookie's browser
    lock(&h.auth).open();
    let client = serde_json::from_str::<Value>(h.route(&req("POST", "/register", &[], cb)).body.as_deref().unwrap()).unwrap()["client_id"].as_str().unwrap().to_string();
    let r = h.route(&req("GET", &format!("/authorize?response_type=code&client_id={client}&code_challenge={}&code_challenge_method=S256", oauth::s256("verifier-0123456789-0123456789-0123456789-abc")), &[], ""));
    assert_eq!(r.status, 200);
    let set = &r.headers.iter().find(|(k, _)| *k == "Set-Cookie").unwrap().1;
    assert!(set.contains("HttpOnly") && set.contains("Secure") && set.contains("SameSite=Lax"), "{set}");
    let ask = lock(&h.auth).take_raised().remove(0);
    let page = r.body.unwrap();
    assert!(page.contains(&format!(">{}<", ask.pair)), "{page}");
    let id = page.split("const id=\"").nth(1).unwrap().split('"').next().unwrap().to_string();
    let status = |cookie: &str| {
        let r = h.route(&req("GET", &format!("/authorize/status?id={id}"), &[("Cookie", cookie)], ""));
        serde_json::from_str::<Value>(r.body.as_deref().unwrap()).unwrap()["state"].as_str().unwrap().to_string()
    };
    assert_eq!(status(set.split(';').next().unwrap()), "wait");
    assert!(lock(&h.auth).answer(&ask.id, true));
    assert_eq!(status("pomelo_wait=someone-else"), "gone");
    assert_eq!(status(set.split(';').next().unwrap()), "go");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn writes_and_deletes_over_http_by_grant() {
    let dir = scratch("write");
    let h = muse(&dir, true);
    let (one, two) = (format!("Bearer {}", sign_in_for_tests(&h)), format!("Bearer {}", sign_in_for_tests(&h)));
    // no session: both sign-ins share a server, and are told apart all the same
    let call = |auth: &str, name: &str, args: Value| {
        let r = h.route(&req("POST", "/mcp", &[("Authorization", auth)], &json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } }).to_string()));
        let v: Value = serde_json::from_str(r.body.as_deref().unwrap()).unwrap();
        (v["result"]["content"][0]["text"].as_str().unwrap().to_string(), v["result"]["isError"].as_bool().unwrap())
    };
    let (text, err) = call(&one, "pomelo_update_media", json!({ "kind": "game", "action": "add", "title": "山谷" }));
    assert!(!err && text.contains("〔game 1〕"), "{text}");
    let items = json!([{ "kind": "game", "id": 1 }]);
    let (text, err) = call(&one, "pomelo_delete", json!({ "items": items }));
    assert!(!err && text.contains("还没有删除"), "{text}");
    let code = text.split("confirm \"").nth(1).unwrap().split('"').next().unwrap().to_string();
    let (text, err) = call(&two, "pomelo_delete", json!({ "items": items, "confirm": code }));
    assert!(err && text.contains("确认码不对"), "{text}");
    let (text, err) = call(&one, "pomelo_delete", json!({ "items": items, "confirm": code }));
    assert!(!err && text.starts_with("已删除"), "{text}");
    let c = crate::db::open(&dir.join("pomelo.db")).unwrap();
    assert_eq!(c.query_row("SELECT count(*) FROM games", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    // without a token nothing is written
    assert_eq!(h.route(&req("POST", "/mcp", &[], r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"pomelo_update_media","arguments":{"kind":"game","action":"add","title":"x"}}}"#)).status, 401);
    let _ = std::fs::remove_dir_all(&dir);
}
