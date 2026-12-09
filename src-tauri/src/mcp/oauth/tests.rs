use super::*;

const CB: &str = "https://agent.meta.ai/api/hatch/oauth/callback";
const VERIFIER: &str = "verifier-0123456789-0123456789-0123456789-abc";

fn ago(d: Duration) -> Instant {
    Instant::now().checked_sub(d).unwrap()
}

fn register(a: &mut Auth) -> String {
    let (s, v) = a.register(format!(r#"{{"client_name":"Muse","redirect_uris":["{CB}"]}}"#).as_bytes());
    assert_eq!(s, 201, "{v}");
    v["client_id"].as_str().unwrap().to_string()
}

fn query(client: &str) -> String {
    format!("response_type=code&client_id={client}&redirect_uri={}&code_challenge={}&code_challenge_method=S256&state=xy%20z", enc(CB), s256(VERIFIER))
}

/// 连接, register, authorize, answered: where the browser goes.
fn sign_in(a: &mut Auth, allow: bool) -> (String, String) {
    a.open();
    let client = register(a);
    let w = a.authorize(&query(&client)).unwrap();
    assert_eq!(w.pair.len(), 4);
    assert!(w.pair.bytes().all(|b| b.is_ascii_digit()));
    assert_eq!(a.status(&w.id, Some(&w.cookie))["state"], "wait");
    assert_eq!(a.take_raised(), vec![Ask { id: w.id.clone(), name: "Muse".into(), host: "agent.meta.ai".into(), pair: w.pair.clone() }]);
    assert_eq!(a.asks()[0].pair, w.pair, "Pomelo shows the page's code");
    assert!(wait_page(&w.id, &w.pair).contains(&w.pair));
    assert!(a.answer(&w.id, allow));
    assert!(!a.answer(&w.id, allow), "once");
    let s = a.status(&w.id, Some(&w.cookie));
    assert_eq!(s["state"], "go");
    assert_eq!(a.status(&w.id, Some(&w.cookie))["state"], "gone", "the code is given once");
    (client, s["to"].as_str().unwrap().to_string())
}

fn code_of(to: &str) -> String {
    form(to.split_once('?').unwrap().1)["code"].clone()
}

fn exchange(a: &mut Auth, client: &str, code: &str) -> (u16, Value) {
    a.token(format!("grant_type=authorization_code&code={code}&client_id={client}&redirect_uri={}&code_verifier={VERIFIER}", enc(CB)).as_bytes())
}

fn refresh(a: &mut Auth, token: &str) -> (u16, Value) {
    a.token(format!("grant_type=refresh_token&refresh_token={token}").as_bytes())
}

#[test]
fn pkce_and_base64url() {
    // as openssl dgst -sha256 -binary | base64 (url-safe, no padding)
    assert_eq!(s256("dBjftJeZ4CVP-mB92K27uhbUpzEMRDgkh7S3m0NzeRg"), "7O_CLZ6LoiXSCmk0bjdnMavc36uKlzGB-w3MXCItOJM");
    assert_eq!(b64url(b"f"), "Zg");
    assert_eq!(b64url(b"fo"), "Zm8");
    assert_eq!(b64url(b"foo"), "Zm9v");
    assert_eq!(form("a=1+2&b=%E4%B8%AD&c")["b"], "中");
    assert_eq!(form("a=1+2&b=%E4%B8%AD&c")["a"], "1 2");
    assert_eq!(form("a=%zz&b=%4")["a"], "%zz");
    assert_eq!(enc("a b/中"), "a%20b%2F%E4%B8%AD");
    assert_eq!(cookie("a=1; pomelo_wait=xyz; b=2", COOKIE).as_deref(), Some("xyz"));
    assert_eq!(cookie("pomelo_waitx=1", COOKIE), None);
}

#[test]
fn signs_in_when_allowed_and_refreshes() {
    let mut a = Auth::new(Saved::default(), false);
    let (client, to) = sign_in(&mut a, true);
    assert!(to.starts_with(&format!("{CB}?code=")) && to.ends_with("&state=xy%20z"), "{to}");
    let code = code_of(&to);

    // a wrong verifier spends the code
    let body = |v: &str| format!("grant_type=authorization_code&code={code}&client_id={client}&redirect_uri={}&code_verifier={v}", enc(CB));
    assert_eq!(a.token(body("wrong").as_bytes()).0, 400);
    assert_eq!(a.token(body(VERIFIER).as_bytes()).0, 400, "spent");
    let (client, to) = sign_in(&mut a, true);
    let (s, v) = exchange(&mut a, &client, &code_of(&to));
    assert_eq!(s, 200, "{v}");
    let access = v["access_token"].as_str().unwrap().to_string();
    let first = v["refresh_token"].as_str().unwrap().to_string();
    assert!(a.check(&access).is_some() && a.check("nope").is_none());
    let (_, saved) = a.take_dirty().unwrap();
    assert_eq!(saved.grants.len(), 1);
    assert!(!serde_json::to_string(&saved).unwrap().contains(&first), "only its hash is kept");

    // refresh: new tokens, the old ones gone
    let (s, v) = refresh(&mut a, &first);
    assert_eq!(s, 200, "{v}");
    assert!(a.check(&access).is_none());
    let access2 = v["access_token"].as_str().unwrap().to_string();
    assert!(a.check(&access2).is_some());

    // 断开
    let id = a.grants()[0].id.clone();
    assert_eq!((a.grants()[0].refresh.as_str(), a.grants()[0].prev.as_str()), ("", ""));
    a.revoke(&id);
    assert!(a.check(&access2).is_none());
    assert!(a.grants().is_empty());
}

#[test]
fn a_refresh_token_used_again_ends_the_grant() {
    let mut a = Auth::new(Saved::default(), false);
    let (client, to) = sign_in(&mut a, true);
    let (_, v) = exchange(&mut a, &client, &code_of(&to));
    let stolen = v["refresh_token"].as_str().unwrap().to_string();
    let (s, v) = refresh(&mut a, &stolen);
    assert_eq!(s, 200);
    let (current, access) = (v["refresh_token"].as_str().unwrap().to_string(), v["access_token"].as_str().unwrap().to_string());
    a.take_dirty();
    // the old one again: refused, and the whole grant ends (the current token and its access too)
    let (s, v) = refresh(&mut a, &stolen);
    assert_eq!((s, v["error"].as_str()), (400, Some("invalid_grant")));
    assert!(a.grants().is_empty());
    assert!(a.check(&access).is_none());
    assert_eq!(refresh(&mut a, &current).0, 400);
    assert!(a.take_dirty().unwrap().1.grants.is_empty(), "kept");
}

#[test]
fn nothing_outside_the_window() {
    let mut a = Auth::new(Saved::default(), false);
    // never opened: refused, nothing kept, nothing raised
    let (s, _) = a.register(format!(r#"{{"redirect_uris":["{CB}"]}}"#).as_bytes());
    assert_eq!(s, 403);
    assert!(a.take_dirty().is_none());
    a.open();
    let client = register(&mut a);
    a.take_dirty();
    a.window = None;
    assert_eq!(a.authorize(&query(&client)).unwrap_err().0, 403);
    assert!(a.take_raised().is_empty() && a.asks().is_empty());
    assert!(a.take_dirty().is_none());

    // the window runs out
    assert_eq!(a.open(), 120);
    assert!(a.window_left() > 0);
    a.window.as_mut().unwrap().until = ago(Duration::from_secs(1));
    assert_eq!(a.window_left(), 0);
    assert_eq!(a.authorize(&query(&client)).unwrap_err().0, 403);
    assert!(a.take_raised().is_empty());

    // one sign-in a window: the second (the first still waiting) refused
    a.open();
    a.authorize(&query(&client)).unwrap();
    assert_eq!(a.window_left(), 0, "shut by the first");
    assert_eq!(a.authorize(&query(&client)).unwrap_err().0, 403);
    assert_eq!(a.take_raised().len(), 1);
    // more than one waiting: refused even with a window (连接 again drops the one not answered)
    a.window = Some(Window { until: Instant::now() + WINDOW, registers: 0 });
    assert_eq!(a.authorize(&query(&client)).unwrap_err().0, 403);
    a.open();
    assert!(a.asks().is_empty());
    assert!(a.authorize(&query(&client)).is_ok());

    // a few registrations a window
    a.open();
    for _ in 0..REGISTERS {
        register(&mut a);
    }
    assert_eq!(a.register(format!(r#"{{"redirect_uris":["{CB}"]}}"#).as_bytes()).0, 403);
}

#[test]
fn too_many_requests() {
    let mut a = Auth::new(Saved::default(), false);
    for _ in 0..PER_MINUTE {
        assert_eq!(a.token(b"grant_type=password").0, 400);
    }
    assert_eq!(a.token(b"grant_type=password").0, 429);
    a.open();
    assert_eq!(a.register(format!(r#"{{"redirect_uris":["{CB}"]}}"#).as_bytes()).0, 429);
    assert_eq!(a.authorize("client_id=x").unwrap_err().0, 429);
    // a minute later
    for h in a.hits.iter_mut() {
        *h = ago(Duration::from_secs(61));
    }
    assert_eq!(a.token(b"grant_type=password").0, 400);
}

#[test]
fn only_muse_s_callback() {
    let mut a = Auth::new(Saved::default(), false);
    for bad in [
        "https://evil.example/cb",
        "https://agent.meta.ai@evil.example/cb",
        "https://evil.example@agent.meta.ai/cb",
        "http://agent.meta.ai/cb",
        "https://agent.meta.ai:8443/cb",
        "https://agent.meta.ai/cb#x",
        "https://agent.meta.ai.evil.example/cb",
        "http://127.0.0.1:3000/cb",
    ] {
        a.open();
        assert_eq!(a.register(format!(r#"{{"redirect_uris":["{bad}"]}}"#).as_bytes()).0, 400, "{bad}");
    }
    assert!(a.take_dirty().is_none());
    // one saved before (other rules): it can't sign in now
    a.saved.clients.push(Client { id: "old".into(), name: "Muse".into(), redirect_uris: vec!["https://evil.example/cb".into()], at: 0 });
    a.open();
    let q = format!("response_type=code&client_id=old&code_challenge={}&code_challenge_method=S256", s256(VERIFIER));
    assert_eq!(a.authorize(&q).unwrap_err().0, 400);
    assert!(a.take_raised().is_empty());
}

#[test]
fn the_code_goes_back_only_to_the_browser_that_asked() {
    let mut a = Auth::new(Saved::default(), false);
    a.open();
    let client = register(&mut a);
    let w = a.authorize(&query(&client)).unwrap();
    assert!(a.answer(&w.id, true));
    // someone with the id but not the cookie: gone, and it stays for the browser that asked
    assert_eq!(a.status(&w.id, None)["state"], "gone");
    assert_eq!(a.status(&w.id, Some("guess"))["state"], "gone");
    assert_eq!(a.status(&w.id, Some(&w.cookie))["state"], "go");
}

#[test]
fn what_runs_out() {
    let mut a = Auth::new(Saved::default(), false);
    // a sign-in not answered in time
    a.open();
    let client = register(&mut a);
    let w = a.authorize(&query(&client)).unwrap();
    a.pending.get_mut(&w.id).unwrap().made = ago(WAIT);
    assert_eq!(a.status(&w.id, Some(&w.cookie))["state"], "gone");
    assert!(!a.answer(&w.id, true));

    // a code not exchanged in time
    let (client, to) = sign_in(&mut a, true);
    for c in a.codes.values_mut() {
        c.made = ago(CODE_LIFE);
    }
    assert_eq!(exchange(&mut a, &client, &code_of(&to)).0, 400);

    // an access token after its hour
    let (client, to) = sign_in(&mut a, true);
    let (_, v) = exchange(&mut a, &client, &code_of(&to));
    let access = v["access_token"].as_str().unwrap().to_string();
    for x in a.access.values_mut() {
        x.until = ago(Duration::from_secs(1));
    }
    assert!(a.check(&access).is_none());

    // a grant unused for IDLE, or older than LIFE: refresh refused, it goes
    let refresh_token = v["refresh_token"].as_str().unwrap().to_string();
    a.saved.grants[0].used = now() - IDLE;
    assert_eq!(refresh(&mut a, &refresh_token).0, 400);
    assert!(a.grants().is_empty());
    let (client, to) = sign_in(&mut a, true);
    let (_, v) = exchange(&mut a, &client, &code_of(&to));
    a.saved.grants[0].at = now() - LIFE;
    assert_eq!(refresh(&mut a, v["refresh_token"].as_str().unwrap()).0, 400);
}

#[test]
fn a_revoked_grant_stays_revoked() {
    let mut a = Auth::new(Saved::default(), false);
    let (client, to) = sign_in(&mut a, true);
    let (_, v) = exchange(&mut a, &client, &code_of(&to));
    let token = v["refresh_token"].as_str().unwrap().to_string();
    // a request's snapshot taken before 断开, written after it
    let (old, before) = a.take_dirty().unwrap();
    let id = a.grants()[0].id.clone();
    a.revoke(&id);
    let (new, after) = a.take_dirty().unwrap();
    assert!(new > old);
    let mut saver = Saver::default();
    let mut db = Saved::default();
    for (t, s) in [(new, after), (old, before)] {
        if saver.take(t) {
            db = s;
        }
    }
    assert!(db.grants.is_empty(), "the older snapshot is dropped");
    // Pomelo again: the token doesn't come back
    let mut again = Auth::new(db, false);
    assert_eq!(refresh(&mut again, &token).0, 400);

    // a stopped server's requests keep nothing more
    let (client, to) = sign_in(&mut again, true);
    again.close();
    assert_eq!(exchange(&mut again, &client, &code_of(&to)).0, 200);
    assert!(again.take_dirty().is_none());
    assert_eq!(again.window_left(), 0);
}

#[test]
fn refused_and_checked() {
    let mut a = Auth::new(Saved::default(), false);
    let (client, to) = sign_in(&mut a, false);
    assert_eq!(to, format!("{CB}?error=access_denied&state=xy%20z"));
    let c = s256("v");
    a.open();
    assert!(a.authorize(&format!("response_type=code&client_id=nope&code_challenge={c}&code_challenge_method=S256")).is_err());
    assert!(a.authorize(&format!("response_type=code&client_id={client}&redirect_uri=https%3A%2F%2Fevil.example%2Fcb&code_challenge={c}&code_challenge_method=S256")).is_err());
    assert!(a.authorize(&format!("response_type=code&client_id={client}&code_challenge={c}&code_challenge_method=plain")).is_err());
    assert!(a.take_raised().is_empty());
    assert_eq!(a.token(b"grant_type=password").0, 400);
    assert_eq!(a.token(b"grant_type=refresh_token").0, 400);
    // the scratch server approves at once, no window, any https (or this Mac's http)
    let mut auto = Auth::new(Saved::default(), true);
    assert_eq!(auto.register(br#"{"redirect_uris":["http://evil.example/cb"]}"#).0, 400);
    assert_eq!(auto.register(br#"{"redirect_uris":["https://x.example@evil.example/cb"]}"#).0, 400);
    assert_eq!(auto.register(br#"{"redirect_uris":["http://127.0.0.1:3000/cb"]}"#).0, 201);
    let (_, v) = auto.register(br#"{"client_name":"t","redirect_uris":["https://t.example/cb"]}"#);
    let client = v["client_id"].as_str().unwrap();
    let w = auto.authorize(&format!("response_type=code&client_id={client}&code_challenge={c}&code_challenge_method=S256")).unwrap();
    assert!(auto.take_raised().is_empty());
    assert_eq!(auto.status(&w.id, Some(&w.cookie))["state"], "go");
}

#[test]
fn clients_are_capped_keeping_those_signed_in() {
    let mut a = Auth::new(Saved::default(), true);
    let first = register(&mut a);
    let w = a.authorize(&format!("response_type=code&client_id={first}&code_challenge={}&code_challenge_method=S256", s256(VERIFIER))).unwrap();
    let to = a.status(&w.id, Some(&w.cookie))["to"].as_str().unwrap().to_string();
    assert_eq!(a.token(format!("grant_type=authorization_code&code={}&code_verifier={VERIFIER}", code_of(&to)).as_bytes()).0, 200);
    for _ in 0..CLIENTS + 5 {
        register(&mut a);
    }
    assert_eq!(a.saved.clients.len(), CLIENTS);
    assert!(a.saved.clients.iter().any(|c| c.id == first));
}
