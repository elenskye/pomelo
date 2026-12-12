//! DevJanitor's cards: building them from the Agent's proposals, and running them when I click (rules: agent.rs).

use super::*;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TrashItem {
    pub path: String,
    /// A move on the drive: where to.
    pub to: Option<String>,
    pub why: String,
    pub size: u64,
    pub protected: Option<String>,
    /// What else to know (a task's drive folder follows a move…).
    pub note: Option<String>,
    pub kind: String,
    /// After 移到废纸篓: moved, or why not.
    pub done: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Card {
    pub id: i64,
    pub run_id: i64,
    /// trash | command | rule; 备份 (backup/cards.rs): move | drive_trash | task
    pub kind: String,
    pub state: String,
    pub title: String,
    pub items: Vec<TrashItem>,
    pub command: String,
    pub what: String,
    pub deletes: String,
    pub recoverable: String,
    pub frees: String,
    /// The command needs sudo: shown only, run in Terminal.
    pub sudo: bool,
    pub protected: Option<String>,
    pub rule: Option<Rule>,
    /// A rule: what it matches now.
    pub matches: u64,
    pub match_size: u64,
    /// A command: its output (the last part), exit code.
    pub output: String,
    pub code: Option<i32>,
    pub error: Option<String>,
    /// A backup card: the drive it's for (its UUID).
    pub drive: Option<String>,
    pub task: Option<super::super::backup::cards::TaskPlan>,
}

pub(super) fn card_row(r: &rusqlite::Row) -> rusqlite::Result<Card> {
    let body: String = r.get(3)?;
    let result: Option<String> = r.get(5)?;
    let mut c: Card = serde_json::from_str(&body).unwrap_or_default();
    c.id = r.get(0)?;
    c.run_id = r.get(1)?;
    c.kind = r.get(2)?;
    c.state = r.get(4)?;
    if let Some(res) = result.and_then(|s| serde_json::from_str::<Value>(&s).ok()) {
        if let Some(o) = res["output"].as_str() {
            c.output = o.to_string();
        }
        c.code = res["code"].as_i64().map(|x| x as i32);
        c.error = res["error"].as_str().map(str::to_string);
        if let Some(items) = res["items"].as_array() {
            for (it, done) in c.items.iter_mut().zip(items) {
                it.done = done["done"].as_bool().unwrap_or(false);
                it.error = done["error"].as_str().map(str::to_string);
            }
        }
        if let Some(id) = res["rule"].as_i64() {
            if let Some(r) = c.rule.as_mut() {
                r.id = id;
            }
        }
    }
    Ok(c)
}

pub(super) const CARD_COLS: &str = "id, run_id, kind, body, state, result";

pub fn cards_of(c: &Connection, run: i64) -> Result<Vec<Card>, String> {
    let mut s = c.prepare_cached(&format!("SELECT {CARD_COLS} FROM janitor_cards WHERE run_id = ?1 ORDER BY id")).map_err(err)?;
    let rows = s.query_map([run], card_row).map_err(err)?.collect::<Result<Vec<_>, _>>().map_err(err)?;
    Ok(rows)
}

/// The cards of the reply `message_id` (its run's).
pub fn of_message(c: &Connection, message_id: i64) -> Result<Vec<Card>, String> {
    let run: Option<i64> = c.query_row("SELECT run_id FROM messages WHERE id = ?1", [message_id], |r| r.get(0)).optional().map_err(err)?.flatten();
    run.map_or(Ok(vec![]), |r| cards_of(c, r))
}

pub fn card(c: &Connection, id: i64) -> Result<Card, String> {
    c.query_row(&format!("SELECT {CARD_COLS} FROM janitor_cards WHERE id = ?1"), [id], card_row).optional().map_err(err)?.ok_or_else(|| "这张卡片已经不在了".to_string())
}

pub fn save_card(c: &Connection, run: i64, card: &Card) -> Result<i64, String> {
    let body = serde_json::to_string(&Card { id: 0, run_id: 0, state: String::new(), output: String::new(), code: None, error: None, ..card.clone() }).map_err(err)?;
    c.execute("INSERT INTO janitor_cards (run_id, kind, body) VALUES (?1, ?2, ?3)", params![run, card.kind, body]).map_err(err)?;
    Ok(c.last_insert_rowid())
}

pub fn set_state(c: &Connection, id: i64, state: &str, result: Option<&Value>) -> Result<(), String> {
    c.execute("UPDATE janitor_cards SET state = ?1, result = ?2 WHERE id = ?3", params![state, result.map(Value::to_string), id]).map_err(err)?;
    Ok(())
}

/// The shell words that name a path (`~/x`, `$HOME/x`, `/x`), as virtual paths.
pub fn command_paths(home: &str, cmd: &str) -> Vec<String> {
    cmd.split(|c: char| c.is_whitespace() || ";&|()<>=".contains(c))
        .map(|w| w.trim_matches(['"', '\'']))
        .filter(|w| w.starts_with('/') || w.starts_with('~') || w.starts_with("$HOME") || w.starts_with("${HOME}"))
        .filter_map(|w| virt_of(home, w.split('*').next().unwrap_or(w)).ok())
        .collect()
}

/// sudo / su / doas as a command word.
pub fn needs_admin(cmd: &str) -> bool {
    cmd.split(|c: char| c.is_whitespace() || ";&|(".contains(c)).any(|w| matches!(w, "sudo" | "su" | "doas"))
}

/// A command touching a protected place: which.
pub fn command_protected(home: &str, protected: &Protected, cmd: &str) -> Option<String> {
    if cmd.split_whitespace().any(|w| w == "security") {
        return Some("钥匙串".into());
    }
    command_paths(home, cmd).iter().find_map(|p| protected.of(p)).map(str::to_string)
}

/// A proposal tool: checked, then a card in the reply (`run`).
pub fn propose(app: &AppHandle, run: i64, name: &str, args: &str) -> Answer {
    let j = app.state::<Janitor>();
    let st = app.state::<AppState>();
    // the card is checked off the youzi.db lock (sizes come from janitor.db and the disk), then saved
    let built = if super::super::backup::cards::is_tool(name) {
        super::super::backup::cards::build(&j, &super::super::backup::load_now(&st, &j), name, args)
    } else {
        build_card(&j, &site_folder(&st, &j), name, args)
    };
    let card = match built {
        Ok(c) => c,
        Err(e) => return answer("DevJanitor · 没提议成", false, e),
    };
    match st.youzi.with_db(|c| save_card(c, run, &card)) {
        Ok(_) => proposed(&card),
        Err(e) => answer("DevJanitor · 没提议成", false, e),
    }
}

/// What the model hears back about a card it proposed.
pub fn proposed(card: &Card) -> Answer {
    let what = match card.kind.as_str() {
        "trash" => format!("移到废纸篓 · {} 项 · {}", card.items.len(), gb(card.items.iter().map(|i| i.size).sum())),
        "command" => format!("跑命令 · {}", card.command.chars().take(40).collect::<String>()),
        "move" => format!("在硬盘上改名或挪 · {} 项", card.items.len()),
        "drive_trash" => format!("移到硬盘的废纸篓 · {} 项 · {}", card.items.len(), gb(card.items.iter().map(|i| i.size).sum())),
        "task" => card.task.as_ref().map_or_else(|| card.title.clone(), |t| format!("{} · {} → {}", card.title, t.source, t.target)),
        _ => format!("加进一键清理 · {}（现在有 {} 处，{}）", card.title, card.matches, gb(card.match_size)),
    };
    let note = if card.sudo { "（要管理员密码：卡片上只给命令，用户自己去终端跑）" } else if card.protected.is_some() { "（碰到受保护的地方，用户要再确认一次）" } else { "" };
    answer(format!("提议：{what}"), true, format!("放进卡片了：{what}{note}。等用户在卡片上点，回答里不用重复路径。"))
}

/// A proposal checked into a card: paths exist and get their sizes, protected places marked, sudo found,
/// a rule's pattern checked and expanded.
pub fn build_card(j: &Janitor, site: &str, name: &str, args: &str) -> Result<Card, String> {
    if rules::mentions_sealed(args) {
        return Err("碰到了不能动的地方，不提议".into());
    }
    let protected = Protected::new(&j.home, site);
    let v: Value = serde_json::from_str(args).map_err(|_| "参数不是 JSON".to_string())?;
    let text = |k: &str, max: usize| -> String { v[k].as_str().unwrap_or("").trim().chars().take(max).collect() };
    let card = match name {
        TRASH => {
            let mut items = Vec::new();
            let mut left = 300_000usize;
            for it in v["items"].as_array().cloned().unwrap_or_default().iter().take(50) {
                let p = virt_of(&j.home, it["path"].as_str().unwrap_or(""))?;
                if p == j.home || p == "/" {
                    return Err(format!("{p} 不能整个移到废纸篓"));
                }
                let real = j.real_of(&p);
                let Ok(m) = std::fs::symlink_metadata(&real) else { return Err(format!("{p} 不在（先用 pomelo_janitor_look 看清楚路径）")) };
                if items.iter().any(|x: &TrashItem| x.path == p) {
                    continue;
                }
                let (size, _) = size_of(j, &p, &mut left);
                items.push(TrashItem { path: p.clone(), why: it["why"].as_str().unwrap_or("").trim().chars().take(200).collect(), size, protected: protected.of(&p).map(str::to_string), kind: if m.is_dir() { "文件夹".into() } else { "文件".into() }, ..Default::default() });
            }
            if items.is_empty() {
                return Err("items 是空的".into());
            }
            let protected = items.iter().find_map(|i| i.protected.clone());
            Card { kind: "trash".into(), title: Some(text("title", 40)).filter(|t| !t.is_empty()).unwrap_or_else(|| "移到废纸篓".into()), items, protected, ..Default::default() }
        }
        COMMAND => {
            let cmd = v["command"].as_str().unwrap_or("").trim().to_string();
            if cmd.is_empty() {
                return Err("command 是空的".into());
            }
            if cmd.contains('\n') {
                return Err("一条命令一张卡片：不要换行（要几条就调几次）".into());
            }
            if cmd.chars().count() > 2000 {
                return Err("命令太长了".into());
            }
            if super::super::readonly::check(&cmd).is_ok() {
                return Err("这是只读命令：直接用 pomelo_janitor_run 跑、看输出，不用提议卡片".into());
            }
            Card { kind: "command".into(), title: text("what", 80), sudo: needs_admin(&cmd), protected: command_protected(&j.home, &protected, &cmd), command: cmd, what: text("what", 300), deletes: text("deletes", 300), recoverable: text("recoverable", 300), frees: text("frees", 40), ..Default::default() }
        }
        RULE => {
            let pattern = check_pattern(&j.home, &protected, v["path"].as_str().unwrap_or(""))?;
            let name = text("name", 30);
            if name.is_empty() {
                return Err("要写 name".into());
            }
            let (matches, match_size) = expand(j, &pattern);
            let rule = Rule { name: name.clone(), pattern, recognize: text("recognize", 200), rebuild: text("rebuild", 100), checked: v["checked"].as_bool().unwrap_or(false), ..Default::default() };
            Card { kind: "rule".into(), title: name, rule: Some(rule), matches, match_size, ..Default::default() }
        }
        _ => return Err("没有这个工具".into()),
    };
    Ok(card)
}

/// A rule's matches now (live: a folder name at a time), and their size.
pub fn expand(j: &Janitor, pattern: &str) -> (u64, u64) {
    let segs: Vec<&str> = pattern.trim_start_matches('/').split('/').collect();
    let mut at = vec![String::new()];
    for s in &segs {
        let mut next = Vec::new();
        for base in &at {
            let dir = if base.is_empty() { "/".to_string() } else { base.clone() };
            if s.contains('*') {
                if let Ok(r) = std::fs::read_dir(j.real_of(&dir)) {
                    for e in r.flatten() {
                        let n = e.file_name().to_string_lossy().into_owned();
                        if glob(s, &n) && !rules::sealed_name(&n) {
                            next.push(format!("{base}/{n}"));
                        }
                    }
                }
            } else if j.real_of(&format!("{base}/{s}")).exists() {
                next.push(format!("{base}/{s}"));
            }
        }
        at = next;
        if at.len() > 200 {
            break;
        }
    }
    let mut left = 300_000usize;
    let size = at.iter().map(|p| size_of(j, p, &mut left).0).sum();
    (at.len() as u64, size)
}

// ---- running cards ----

/// A command running (in memory).
#[derive(Default)]
pub struct Cmd {
    pub output: Arc<Mutex<String>>,
    pub pid: Mutex<Option<u32>>,
    pub stopped: AtomicBool,
}

pub(super) const KEEP_OUTPUT: usize = 20_000;

pub(super) fn push_output(out: &Mutex<String>, text: &str) {
    let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
    o.push_str(text);
    if o.len() > KEEP_OUTPUT * 2 {
        let cut = o.len() - KEEP_OUTPUT;
        let at = (cut..o.len()).find(|i| o.is_char_boundary(*i)).unwrap_or(o.len());
        *o = format!("…{}", &o[at..]);
    }
}

pub(super) fn tail(s: &str, n: usize) -> String {
    if s.len() <= n {
        return s.to_string();
    }
    let cut = s.len() - n;
    let at = (cut..s.len()).find(|i| s.is_char_boundary(*i)).unwrap_or(s.len());
    format!("…{}", &s[at..])
}

/// The card as the page should see it now (a running command's output is live).
pub fn card_now(app: &AppHandle, id: i64) -> Result<Card, String> {
    let mut c = app.state::<AppState>().youzi.with_db(|c| card(c, id))?;
    if let Some(run) = app.state::<Janitor>().cmds.lock().ok().and_then(|m| m.get(&id).cloned()) {
        c.output = run.output.lock().map(|o| o.clone()).unwrap_or_default();
    }
    Ok(c)
}

/// 移到废纸篓 the picked items (a protected one only when `protected_ok`).
pub fn run_trash(app: &AppHandle, id: i64, picked: &[usize], protected_ok: bool) -> Result<Card, String> {
    let st = app.state::<AppState>();
    let j = app.state::<Janitor>();
    let c = st.youzi.with_db(|c| card(c, id))?;
    let (state, result) = trash_card(&j, &c, picked, protected_ok)?;
    st.youzi.with_db(|c| set_state(c, id, state, Some(&result)))?;
    st.youzi.with_db(|c| card(c, id))
}

/// Moves a trash card's picked items to the Trash; janitor.db forgets them. (state, result) to save.
pub fn trash_card(j: &Janitor, c: &Card, picked: &[usize], protected_ok: bool) -> Result<(&'static str, Value), String> {
    if c.kind != "trash" || c.state != "pending" {
        return Err("这张卡片已经处理过了".into());
    }
    if picked.is_empty() {
        return Err("至少勾上一项".into());
    }
    let sys = j.sys();
    let home_real = j.real_of(&j.home);
    let mut results = Vec::new();
    let mut gone = Vec::new();
    let mut freed = 0;
    for (k, it) in c.items.iter().enumerate() {
        let r: Result<(), String> = if !picked.contains(&k) {
            Err("没勾".into())
        } else if it.protected.is_some() && !protected_ok {
            Err("受保护，要再确认一次".into())
        } else {
            let real = j.real_of(&it.path);
            if std::fs::symlink_metadata(&real).is_err() { Err("已经不在了".into()) } else { sys.trash(&real, &home_real) }
        };
        if r.is_ok() {
            freed += it.size;
            gone.push((0, vec![it.path.clone()], it.size));
        }
        results.push(json!({ "done": r.is_ok(), "error": r.err().filter(|e| e != "没勾") }));
    }
    let done = results.iter().filter(|r| r["done"] == true).count();
    let _ = j.with_db(|c| {
        store::forget(c, &gone)?;
        // the items it took are no longer listed
        for (_, paths, _) in &gone {
            c.execute("DELETE FROM items WHERE paths = ?1", [serde_json::to_string(paths).map_err(err)?]).map_err(err)?;
        }
        Ok(())
    });
    if done > 0 {
        let _ = j.with_db(|c| super::super::bump_trash(c, freed as i64, done as i64));
    }
    Ok((if done > 0 { "done" } else { "failed" }, json!({ "items": results, "freed": freed })))
}

/// 执行 a command card: in the background (sandbox: not run, a made-up result).
pub fn run_command(app: &AppHandle, id: i64, protected_ok: bool) -> Result<Card, String> {
    let st = app.state::<AppState>();
    let j = app.state::<Janitor>();
    let c = st.youzi.with_db(|c| card(c, id))?;
    may_run(&c, protected_ok)?;
    st.youzi.with_db(|cn| set_state(cn, id, "running", None))?;
    let cmd = Arc::new(Cmd::default());
    if let Ok(mut m) = j.cmds.lock() {
        m.insert(id, cmd.clone());
    }
    let (app2, command, mode, home) = (app.clone(), c.command.clone(), j.mode, j.real_of(&j.home));
    std::thread::spawn(move || {
        let (state, code, error) = match mode {
            Mode::Sandbox => {
                std::thread::sleep(std::time::Duration::from_millis(600));
                push_output(&cmd.output, &format!("$ {command}\n（假 Mac：这条命令没有真的跑，开发版和测试都不跑命令）\n"));
                ("done", Some(0), None)
            }
            Mode::Real => shell(&command, &home, &cmd),
        };
        let output = cmd.output.lock().map(|o| tail(&o, 8_000)).unwrap_or_default();
        let state = if cmd.stopped.load(Ordering::SeqCst) { "stopped" } else { state };
        let _ = app2.state::<AppState>().youzi.with_db(|c| set_state(c, id, state, Some(&json!({ "output": output, "code": code, "error": error }))));
        if let Ok(mut m) = app2.state::<Janitor>().cmds.lock() {
            m.remove(&id);
        }
    });
    card_now(app, id)
}

/// A command card may run: pending, no sudo, a protected place only confirmed twice.
pub fn may_run(c: &Card, protected_ok: bool) -> Result<(), String> {
    if c.kind != "command" || c.state != "pending" {
        return Err("这张卡片已经处理过了".into());
    }
    if c.sudo {
        return Err("这条命令要管理员密码：复制到终端里自己跑".into());
    }
    if c.protected.is_some() && !protected_ok {
        return Err("这条命令碰到受保护的地方，要再确认一次".into());
    }
    Ok(())
}

/// Runs a command in my login shell from home: output into `cmd`, the exit code.
pub(super) fn shell(command: &str, home: &Path, cmd: &Cmd) -> (&'static str, Option<i32>, Option<String>) {
    use std::io::Read;
    use std::os::unix::process::CommandExt;
    let child = std::process::Command::new("/bin/zsh")
        .args(["-lic", &super::super::readonly::marked(command)])
        .current_dir(home)
        .env("TERM", "dumb")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .process_group(0)
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => return ("failed", None, Some(format!("没跑起来：{e}"))),
    };
    if let Ok(mut p) = cmd.pid.lock() {
        *p = Some(child.id());
    }
    let mut readers = Vec::new();
    for mut pipe in [child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>), child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>)].into_iter().flatten() {
        let out = cmd.output.clone();
        readers.push(std::thread::spawn(move || {
            let (mut buf, mut startup) = ([0u8; 4096], super::super::readonly::Startup::default());
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                push_output(&out, &String::from_utf8_lossy(&startup.feed(&buf[..n])));
            }
            push_output(&out, &String::from_utf8_lossy(&startup.finish()));
        }));
    }
    let status = child.wait();
    for r in readers {
        let _ = r.join();
    }
    match status {
        Ok(s) if s.success() => ("done", s.code(), None),
        Ok(s) => ("failed", s.code(), Some(format!("命令没成功（退出码 {}）", s.code().map_or("—".into(), |c| c.to_string())))),
        Err(e) => ("failed", None, Some(e.to_string())),
    }
}

/// 停下 a running command (its whole process group).
pub fn stop_command(app: &AppHandle, id: i64) -> Result<Card, String> {
    let run = app.state::<Janitor>().cmds.lock().ok().and_then(|m| m.get(&id).cloned());
    let Some(run) = run else { return card_now(app, id) };
    run.stopped.store(true, Ordering::SeqCst);
    if let Some(pid) = run.pid.lock().ok().and_then(|p| *p) {
        let _ = std::process::Command::new("/bin/kill").args(["-TERM", "--", &format!("-{pid}")]).status();
    }
    card_now(app, id)
}

/// 加进一键清理: one undo step (the rule and the card), then a rescan picks it up.
pub fn add_rule(app: &AppHandle, id: i64) -> Result<Card, String> {
    let st = app.state::<AppState>();
    let j = app.state::<Janitor>();
    let protected = Protected::new(&j.home, &site_folder(&st, &j));
    st.with_youzi_undo("加进一键清理", |c| rule_in(c, &j.home, &protected, id).map(|_| ()))?;
    let site = site_folder(&st, &j);
    let rs = st.youzi.with_db(|c| rules(c)).unwrap_or_default();
    j.start(site, rs, true);
    st.youzi.with_db(|c| card(c, id))
}

/// A rule card's rule into janitor_rules (checked again), the card done: the rule's id.
pub fn rule_in(c: &Connection, home: &str, protected: &Protected, id: i64) -> Result<i64, String> {
    let card = card(c, id)?;
    if card.kind != "rule" || card.state != "pending" {
        return Err("这张卡片已经处理过了".into());
    }
    let r = card.rule.clone().ok_or("卡片里没有规则")?;
    let pattern = check_pattern(home, protected, &r.pattern)?;
    let tx = Tx::begin(c)?;
    tx.execute("INSERT INTO janitor_rules (name, pattern, recognize, rebuild, checked) VALUES (?1, ?2, ?3, ?4, ?5)", params![r.name, pattern, r.recognize, r.rebuild, r.checked]).map_err(err)?;
    let rule_id = tx.last_insert_rowid();
    set_state(&tx, id, "done", Some(&json!({ "rule": rule_id })))?;
    tx.commit()?;
    Ok(rule_id)
}

/// 不要 a card.
pub fn cancel(app: &AppHandle, id: i64) -> Result<Card, String> {
    let st = app.state::<AppState>();
    st.youzi.with_db(|c| {
        let card = card(c, id)?;
        if card.state != "pending" {
            return Err("这张卡片已经处理过了".into());
        }
        set_state(c, id, "cancelled", None)?;
        self::card(c, id)
    })
}
