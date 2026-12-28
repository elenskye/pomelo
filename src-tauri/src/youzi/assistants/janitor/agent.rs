//! DevJanitor's Agent (requirements「DevJanitor · Agent 页」): the detailed layer. A 柚子
//! conversation of its own (private, left out of 柚子's list, search, ⌘K and the 模块坞: preference `CHAT`,
//! library.rs `unlisted!`), with DevJanitor's model (`Settings::agent`), its SKILL and the scan's situation
//! in the system message (`system`), and its own tools instead of Pomelo's data:
//! - `LOOK` (read only): the overview, a folder's contents (names, sizes, times; sizes from janitor.db or a
//!   bounded walk), `find` under a folder (name, extension, size, untouched days), the 开发环境. Never a
//!   file's contents.
//! - Proposals, each a card in the reply (`janitor_cards`): `TRASH` (paths to the Trash), `COMMAND` (one
//!   shell command: what it does, what it deletes, whether it comes back, about how much), `RULE` (a folder
//!   kind for 一键清理). Rust checks them first: paths exist, a protected place is marked (the page asks
//!   twice), a command with sudo is only shown (no 执行), a rule only under home, outside personal folders
//!   and protected places.
//! - `RUN`: a read-only command (readonly.rs's list: du, ls, brew list, conda env list…) run right away, its output
//!   back to the model (shown as a 「查了」 line); anything else is a `COMMAND` card. The fake Mac doesn't run it.
//! - Plus 联网搜索 on its own judgment (on and with its Key) and 问我 (cloud models).
//! - The SKILL is mine to rewrite (手册 → 提示词, `SKILL_KEY` in prompts.rs, None = `SKILL`); the situation is written each time,
//!   the 一键清理 list only on request (`LOOK` cleanup). Cards I ran go back with their reply (`in_history`).
//! - Running a card: the Trash (sandbox: the fake Mac's), a command in my login shell (`zsh -lic`, from
//!   home; sandbox: not run, a made-up result), a rule into `janitor_rules` (one undo step, then a rescan).
//!   None of the first two is undone. A command runs in the background (output kept in memory while it
//!   runs, the last part saved with the card) and can be stopped (its process group).
//! - 备份 (1.1.0 Phase 2, backup/look.rs and cards.rs): the backup's part of the situation, `BACKUP` to look, and
//!   three more cards (move and trash on the drive, a task); the Agent also looks by itself after a comparison.
//! - 柚子 reads DevJanitor through `INFO` (read only), where it may (hidden, 发给云端).

use super::rules::{self, Protected};
use super::{site_folder, store, Janitor, Mode};
use crate::modules::common::{err, Tx};
use crate::youzi::data::Answer;
use crate::youzi::store::{pref_get, pref_set};
use crate::AppState;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Manager};

mod cards;
pub use cards::*;

/// The conversation's preference (must match library.rs `unlisted!`).
pub const CHAT: &str = "janitor.chat";
/// The system message says this (the mock model answers by it).
pub const MARK: &str = "你是 DevJanitor";
pub const LOOK: &str = "pomelo_janitor_look";
pub const TRASH: &str = "pomelo_janitor_trash";
pub const COMMAND: &str = "pomelo_janitor_command";
pub const RULE: &str = "pomelo_janitor_rule";
/// A read-only command, run right away (readonly.rs).
pub const RUN: &str = "pomelo_janitor_run";
/// 柚子's read-only look at DevJanitor.
pub const INFO: &str = "pomelo_janitor_info";
/// Lookup rounds a reply may take (a folder at a time needs more than 柚子's).
pub const ROUNDS: usize = 12;
/// 发给云端's key.
pub const MODULE: &str = "janitor";

#[cfg(test)]
pub fn is_proposal(name: &str) -> bool {
    [TRASH, COMMAND, RULE].contains(&name) || super::backup::cards::is_tool(name)
}

pub(super) fn answer(label: impl Into<String>, ok: bool, text: impl Into<String>) -> Answer {
    Answer { module: None, label: label.into(), state: if ok { "ok" } else { "failed" }, text: text.into(), records: vec![] }
}

/// Text cut to what `budget` tokens hold (about two characters a token, said where it was cut).
pub fn fit(text: String, budget: i64) -> String {
    let max = (budget.max(200) as usize) * 2;
    if text.chars().count() <= max {
        return text;
    }
    let cut: String = text.chars().take(max).collect();
    format!("{cut}\n（太长了，后面的没给）")
}

pub fn gb(bytes: u64) -> String {
    if bytes >= rules::GB {
        format!("{:.1} GB", bytes as f64 / rules::GB as f64)
    } else if bytes >= rules::MB {
        format!("{} MB", bytes / rules::MB)
    } else {
        format!("{} KB", (bytes / 1000).max(1))
    }
}

fn day(t: i64) -> String {
    if t <= 0 {
        "—".into()
    } else {
        super::scan::day_of(t)
    }
}

// ---- the conversation ----

/// The conversation, if it's still there.
pub fn chat(c: &Connection) -> Result<Option<i64>, String> {
    let Some(id) = pref_get::<i64>(c, CHAT).ok().flatten() else { return Ok(None) };
    let there: bool = c.query_row("SELECT EXISTS (SELECT 1 FROM sessions WHERE id = ?1)", [id], |r| r.get(0)).map_err(err)?;
    Ok(there.then_some(id))
}

pub fn is_chat(c: &Connection, session: i64) -> Result<bool, String> {
    Ok(chat(c)? == Some(session))
}

/// The conversation (made when missing): private.
pub fn open_chat(c: &Connection) -> Result<i64, String> {
    if let Some(id) = chat(c)? {
        return Ok(id);
    }
    c.execute("INSERT INTO sessions (title, title_source, private, kind) VALUES ('DevJanitor', 'user', 1, 'agent')", []).map_err(err)?;
    let id = c.last_insert_rowid();
    pref_set(c, CHAT, &id)?;
    Ok(id)
}

/// 新对话: the old one goes (not undone: it never was in 柚子's list), a new one starts.
/// New row first: deleting the highest rowid first would hand the same id back, and the page, keyed on it, wouldn't switch.
pub fn new_chat(c: &Connection) -> Result<i64, String> {
    let old = chat(c)?;
    pref_set(c, CHAT, &Value::Null)?;
    let id = open_chat(c)?;
    if let Some(old) = old {
        c.execute("DELETE FROM sessions WHERE id = ?1", [old]).map_err(err)?;
    }
    Ok(id)
}

/// Where a reply goes: DevJanitor's profile (None: 柚子现在选的), which says how it thinks.
pub async fn route(app: &AppHandle, _session: i64) -> Result<crate::youzi::Route, String> {
    let st = app.state::<AppState>();
    let s = st.youzi.with_db(|c| Ok(super::settings(c)))?;
    crate::youzi::schedule::route(&st.youzi, s.agent.model.as_deref())
}

// ---- rules (Agent-proposed, added to 一键清理) ----

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Rule {
    pub id: i64,
    pub name: String,
    /// A virtual path; `*` matches within one folder name.
    pub pattern: String,
    pub recognize: String,
    pub rebuild: String,
    pub checked: bool,
    pub created_at: String,
}

pub fn rules(c: &Connection) -> Result<Vec<Rule>, String> {
    let mut s = c.prepare("SELECT id, name, pattern, recognize, rebuild, checked, created_at FROM janitor_rules ORDER BY id").map_err(err)?;
    let rows = s
        .query_map([], |r| Ok(Rule { id: r.get(0)?, name: r.get(1)?, pattern: r.get(2)?, recognize: r.get(3)?, rebuild: r.get(4)?, checked: r.get(5)?, created_at: r.get(6)? }))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    Ok(rows)
}

pub fn rename_rule(c: &Connection, id: i64, name: &str) -> Result<(), String> {
    let name: String = name.trim().chars().take(30).collect();
    if name.is_empty() {
        return Err("名字不能是空的".into());
    }
    let n = c.execute("UPDATE janitor_rules SET name = ?1 WHERE id = ?2 AND name <> ?1", params![name, id]).map_err(err)?;
    if n == 0 && c.query_row("SELECT count(*) FROM janitor_rules WHERE id = ?1", [id], |r| r.get::<_, i64>(0)).map_err(err)? == 0 {
        return Err("这条规则已经不在了".into());
    }
    Ok(())
}

pub fn delete_rule(c: &Connection, id: i64) -> Result<(), String> {
    let n = c.execute("DELETE FROM janitor_rules WHERE id = ?1", [id]).map_err(err)?;
    if n == 0 {
        return Err("这条规则已经不在了".into());
    }
    Ok(())
}

/// One folder name against a pattern with `*`.
pub fn glob(pat: &str, s: &str) -> bool {
    let parts: Vec<&str> = pat.split('*').collect();
    if parts.len() == 1 {
        return pat == s;
    }
    let mut rest = s;
    for (i, p) in parts.iter().enumerate() {
        if i == 0 {
            let Some(r) = rest.strip_prefix(p) else { return false };
            rest = r;
        } else if i == parts.len() - 1 {
            return rest.ends_with(p);
        } else {
            match rest.find(p) {
                Some(k) => rest = &rest[k + p.len()..],
                None => return false,
            }
        }
    }
    true
}

/// A virtual path against a rule's pattern (same depth, each name matching).
pub fn matches(pattern: &str, virt: &str) -> bool {
    let (a, b): (Vec<&str>, Vec<&str>) = (pattern.split('/').collect(), virt.split('/').collect());
    a.len() == b.len() && a.iter().zip(&b).all(|(p, s)| glob(p, s))
}

/// Folders under home that hold my own things: a rule never goes in them.
const PERSONAL: [&str; 12] = ["Documents", "Desktop", "Downloads", "Pictures", "Movies", "Music", "Public", "Applications", "Library/Mobile Documents", "Library/CloudStorage", "Library/Mail", "Library/Messages"];

/// A rule's pattern, checked: under home, two names deep at least, outside personal folders and protected places.
pub fn check_pattern(home: &str, protected: &Protected, pattern: &str) -> Result<String, String> {
    let p = virt_of(home, pattern)?;
    let Some(rel) = p.strip_prefix(&format!("{home}/")) else { return Err("一键清理的规则只能在个人文件夹里（工具自己的地方）".into()) };
    let segs: Vec<&str> = rel.split('/').collect();
    if segs.len() < 2 || segs.iter().any(|s| s.is_empty() || *s == "*" && segs.len() < 3) {
        return Err("规则太宽了：至少写到个人文件夹下面两层（比如 ~/.gradle/caches）".into());
    }
    if segs.iter().any(|s| *s == ".." || *s == ".") {
        return Err("路径里不能有 . 或 ..".into());
    }
    if let Some(dir) = PERSONAL.iter().find(|d| rules::within(rel, d)) {
        return Err(format!("{dir} 里是你自己的东西，不能放进一键清理"));
    }
    let fixed: String = p.split('*').next().unwrap_or(&p).trim_end_matches('/').to_string();
    if let Some(why) = protected.of(&fixed).or_else(|| protected.of(&p)) {
        return Err(format!("{why}是受保护的地方，不能放进一键清理"));
    }
    Ok(p)
}

/// "~/x", "$HOME/x", "/x" → a virtual path (no trailing slash).
pub fn virt_of(home: &str, p: &str) -> Result<String, String> {
    let p = p.trim().trim_matches(['"', '\'']);
    let v = if p == "~" || p == "$HOME" || p == "${HOME}" {
        home.to_string()
    } else if let Some(r) = p.strip_prefix("~/").or_else(|| p.strip_prefix("$HOME/")).or_else(|| p.strip_prefix("${HOME}/")) {
        format!("{home}/{r}")
    } else if p.starts_with('/') {
        p.to_string()
    } else {
        return Err(format!("「{p}」不是完整的路径（要从 / 或 ~ 开始）"));
    };
    let v = v.trim_end_matches('/').to_string();
    if v.is_empty() {
        return Err("不能是整块磁盘".into());
    }
    Ok(v)
}

// ---- sizes and listings, live ----

/// A folder's size by walking it, at most `left` entries (false: it stopped early).
fn du(real: &Path, allocated: bool, left: &mut usize) -> (u64, bool) {
    let mut total = 0u64;
    let mut stack = vec![real.to_path_buf()];
    let dev = std::fs::symlink_metadata(real).map(|m| m.dev()).unwrap_or(0);
    let mut seen = std::collections::HashSet::new();
    while let Some(d) = stack.pop() {
        let Ok(r) = std::fs::read_dir(&d) else { continue };
        for e in r.flatten() {
            if rules::sealed_name(&e.file_name().to_string_lossy()) {
                continue;
            }
            if *left == 0 {
                return (total, false);
            }
            *left -= 1;
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                if m.dev() == dev {
                    stack.push(e.path());
                }
            } else if m.nlink() <= 1 || seen.insert((m.dev(), m.ino())) {
                total += if allocated { m.blocks() * 512 } else { m.len() };
            }
        }
    }
    (total, true)
}

fn size_of(j: &Janitor, virt: &str, left: &mut usize) -> (u64, bool) {
    if let Ok(Some(n)) = j.with_db(|c| store::node_at(c, virt)) {
        return (n.size, true);
    }
    let real = j.real_of(virt);
    match std::fs::symlink_metadata(&real) {
        Ok(m) if m.is_dir() => du(&real, j.mode == Mode::Real, left),
        Ok(m) => (if j.mode == Mode::Real { m.blocks() * 512 } else { m.len() }, true),
        Err(_) => (0, true),
    }
}

fn mtime(real: &Path) -> i64 {
    std::fs::symlink_metadata(real).map(|m| m.mtime()).unwrap_or(0)
}

fn folder(j: &Janitor, protected: &Protected, virt: &str) -> Result<String, String> {
    let real = j.real_of(virt);
    let rd = std::fs::read_dir(&real).map_err(|e| if e.kind() == std::io::ErrorKind::PermissionDenied { "没权限读这个文件夹（需要完全磁盘访问权限）".to_string() } else { format!("打不开：{e}") })?;
    let mut left = 300_000usize;
    let mut rows: Vec<(String, u64, bool, i64, &'static str)> = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if rules::sealed_name(&name) {
            continue;
        }
        let child = if virt == "/" { format!("/{name}") } else { format!("{virt}/{name}") };
        let kind = match e.file_type() {
            Ok(t) if t.is_symlink() => "替身",
            Ok(t) if t.is_dir() => "文件夹",
            _ => "文件",
        };
        let (size, whole) = if kind == "替身" { (0, true) } else { size_of(j, &child, &mut left) };
        rows.push((name, size, whole, mtime(&e.path()), kind));
    }
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let total: u64 = rows.iter().map(|r| r.1).sum();
    let mut out = format!("{virt}（{} 项，共约 {}{}）\n", rows.len(), gb(total), protected.of(virt).map(|p| format!("，受保护：{p}")).unwrap_or_default());
    for (name, size, whole, t, kind) in rows.iter().take(80) {
        out.push_str(&format!("- {name}{} · {kind} · {}{} · 改于 {}\n", if *kind == "文件夹" { "/" } else { "" }, if *whole { "" } else { "至少 " }, gb(*size), day(*t)));
    }
    if rows.len() > 80 {
        out.push_str(&format!("（还有 {} 项更小的没列）\n", rows.len() - 80));
    }
    Ok(out)
}

fn find(j: &Janitor, protected: &Protected, virt: &str, args: &Value) -> Result<String, String> {
    let name = args["name"].as_str().map(str::to_lowercase).filter(|s| !s.is_empty());
    let ext = args["ext"].as_str().map(|s| s.trim_start_matches('.').to_lowercase()).filter(|s| !s.is_empty());
    let min = (args["minMb"].as_f64().unwrap_or(0.0).max(0.0) * rules::MB as f64) as u64;
    let days = args["olderDays"].as_i64().unwrap_or(0);
    let before = super::unix_now() - days * 86400;
    let real = j.real_of(virt);
    let allocated = j.mode == Mode::Real;
    let mut left = 500_000usize;
    let mut hits: Vec<(String, u64, i64)> = Vec::new();
    let mut stack = vec![(real.clone(), virt.to_string())];
    let mut complete = true;
    while let Some((d, v)) = stack.pop() {
        let Ok(r) = std::fs::read_dir(&d) else { continue };
        for e in r.flatten() {
            if left == 0 {
                complete = false;
                break;
            }
            left -= 1;
            let Ok(m) = e.metadata() else { continue };
            let n = e.file_name().to_string_lossy().into_owned();
            if rules::sealed_name(&n) {
                continue;
            }
            let cv = format!("{v}/{n}");
            if m.is_dir() {
                stack.push((e.path(), cv));
                continue;
            }
            let size = if allocated { m.blocks() * 512 } else { m.len() };
            let low = n.to_lowercase();
            if size < min || m.mtime() > before && days > 0 || name.as_ref().is_some_and(|w| !low.contains(w.as_str())) || ext.as_ref().is_some_and(|x| !low.ends_with(&format!(".{x}"))) {
                continue;
            }
            hits.push((cv, size, m.mtime()));
        }
    }
    hits.sort_by(|a, b| b.1.cmp(&a.1));
    let total: u64 = hits.iter().map(|h| h.1).sum();
    let mut out = format!("在 {virt} 里找到 {} 个文件，共 {}{}\n", hits.len(), gb(total), if complete { "" } else { "（文件太多，只找了一部分）" });
    for (p, size, t) in hits.iter().take(60) {
        out.push_str(&format!("- {p} · {} · 改于 {}{}\n", gb(*size), day(*t), protected.of(p).map(|w| format!(" · 受保护：{w}")).unwrap_or_default()));
    }
    Ok(out)
}

// ---- the situation (system message, overview, 柚子's look) ----

/// The scan's situation. `list`: the 一键清理 categories and the listed groups line by line (柚子's INFO);
/// the Agent gets their totals and looks at the list itself when it needs it (`LOOK` cleanup).
fn situation(j: &Janitor, s: &super::Settings, rules: &[Rule], list: bool) -> String {
    let ov = super::overview(j, s, rules).ok();
    let Some(ov) = ov.filter(|o| o.summary.is_some()) else { return "还没扫描过：先跟用户说去「磁盘」页等扫描做完（或点重新扫描）。".into() };
    let sum = ov.summary.as_ref().expect("checked");
    let mut out = String::new();
    out.push_str(&format!("扫描于 {}。", day(sum["scannedAt"].as_i64().unwrap_or(0))));
    if let (Some(t), Some(f)) = (sum["disk"]["total"].as_u64(), sum["disk"]["free"].as_u64()) {
        out.push_str(&format!("磁盘 {}，还剩 {}；系统和其他 {}。", gb(t), gb(f), gb(sum["disk"]["system"].as_u64().unwrap_or(0))));
    }
    if sum["fullDiskAccess"] == false {
        out.push_str(&format!("没有完全磁盘访问权限，{} 处没扫。", sum["denied"].as_u64().unwrap_or(0)));
    }
    if list {
        out.push_str(&format!("\n一键清理里能清 {}（用户在「清理」页点）：\n", gb(ov.cleanable)));
        for g in &ov.categories {
            out.push_str(&format!("- {} {}（{} 项）\n", g.name, gb(g.size), g.items.len()));
        }
        if !ov.groups.is_empty() {
            out.push_str("只列出来、等用户挑的：\n");
            for g in &ov.groups {
                out.push_str(&format!("- {} {}（{} 项）\n", g.name, gb(g.size), g.items.len()));
            }
        }
    } else {
        let items: usize = ov.categories.iter().map(|g| g.items.len()).sum();
        let listed: u64 = ov.groups.iter().map(|g| g.size).sum();
        out.push_str(&format!("\n清理页有一份清单：一键清理 {} 类 {items} 项，能清 {}（用户自己点）；只列出来、等用户挑的 {} 组，共 {}。要看清单里有什么，用 pomelo_janitor_look 的 cleanup。\n", ov.categories.len(), gb(ov.cleanable), ov.groups.len(), gb(listed)));
    }
    if let Ok(Some(view)) = super::ring_view(j, &j.home.clone()) {
        let top: Vec<String> = view.node.children.iter().take(10).map(|k| format!("{} {}", k.name, gb(k.size))).collect();
        out.push_str(&format!("个人文件夹（{}）里最大的：{}\n", j.home, top.join("、")));
    }
    let envs = j.envs();
    if !envs.is_empty() {
        out.push_str(&format!("开发环境：{}\n", envs.iter().map(|e| format!("{} {}", e.name, gb(e.size))).collect::<Vec<_>>().join("、")));
    }
    if let Some(d) = sum["docker"].as_object() {
        out.push_str(&format!("Docker 一共 {}。\n", gb(d.get("size").and_then(Value::as_u64).unwrap_or(0))));
    }
    out
}

/// The 清理 page's list (`LOOK` cleanup): each 一键清理 category and listed group with its items.
fn cleanup_text(j: &Janitor, s: &super::Settings, rules: &[Rule]) -> String {
    let Ok(ov) = super::overview(j, s, rules) else { return "清单读不出来（等下一次扫描）。".into() };
    if ov.summary.is_none() {
        return "还没扫描过：先跟用户说去「磁盘」页等扫描做完（或点重新扫描）。".into();
    }
    let mut out = format!("## 一键清理（能清 {}，用户在「清理」页勾、点）\n", gb(ov.cleanable));
    let row = |i: &super::Item| {
        let mut bits = vec![gb(i.size), i.paths.first().cloned().unwrap_or_default()];
        if i.checked {
            bits.push("默认勾上".into());
        }
        for t in [&i.in_use, &i.protected, &i.note, &i.tag].into_iter().flatten() {
            bits.push(t.clone());
        }
        format!("- {} · {}\n", i.title, bits.into_iter().filter(|b| !b.is_empty()).collect::<Vec<_>>().join(" · "))
    };
    for g in &ov.categories {
        out.push_str(&format!("### {} · {}（{} 项）\n", g.name, gb(g.size), g.items.len()));
        if let Some(r) = &g.rebuild {
            out.push_str(&format!("怎么重建：{r}\n"));
        }
        for i in g.items.iter().take(30) {
            out.push_str(&row(i));
        }
        if g.items.len() > 30 {
            out.push_str(&format!("- …还有 {} 项\n", g.items.len() - 30));
        }
    }
    if ov.categories.is_empty() {
        out.push_str("（没有）\n");
    }
    out.push_str("\n## 只列出来、等用户挑的（选了移到废纸篓）\n");
    for g in &ov.groups {
        out.push_str(&format!("### {} · {}（{} 项）\n", g.name, gb(g.size), g.items.len()));
        for i in g.items.iter().take(20) {
            out.push_str(&row(i));
        }
        if g.items.len() > 20 {
            out.push_str(&format!("- …还有 {} 项\n", g.items.len() - 20));
        }
    }
    if ov.groups.is_empty() {
        out.push_str("（没有）\n");
    }
    out
}

fn envs_text(j: &Janitor) -> String {
    let envs = j.envs();
    if envs.is_empty() {
        return "还没有开发环境的结果（等下一次扫描）。".into();
    }
    let mut out = String::new();
    for e in envs {
        out.push_str(&format!("## {} · {}{}\n", e.name, gb(e.size), e.note.map(|n| format!(" · {n}")).unwrap_or_default()));
        for i in e.items {
            let mut bits = vec![gb(i.size)];
            if let Some(v) = &i.version {
                bits.push(v.clone());
            }
            if let Some(b) = &i.by {
                bits.push(format!("{b}装的"));
            }
            if i.default {
                bits.push("默认".into());
            }
            if let Some(n) = i.packages {
                bits.push(format!("{n} 个包"));
            }
            if !i.top.is_empty() {
                bits.push(format!("最大：{}", i.top.iter().map(|(n, s)| format!("{n} {}", gb(*s))).collect::<Vec<_>>().join("、")));
            }
            for t in [&i.tag, &i.protected].into_iter().flatten() {
                bits.push(t.clone());
            }
            if i.admin {
                bits.push("删要管理员密码".into());
            }
            out.push_str(&format!("- {}{} · {}\n", if i.part { "  " } else { "" }, i.title, [i.path.clone().unwrap_or_default()].into_iter().chain(bits).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")));
        }
    }
    out
}

pub(crate) const SKILL: &str = "## 工作方式（DevJanitor 的 SKILL）
1. 先看下面「现在的情况」；要细节用 pomelo_janitor_look：folder 看一个文件夹里有什么（名字、大小、改于何时），find 在一个文件夹里按名字、扩展名、大小、多久没改找文件，envs 看开发环境，cleanup 看清理页的清单（一键清理每一类有哪些、多大、在哪，和只列出来、等用户挑的），overview 看总的。只能看名字、大小和时间，看不到文件内容。
2. 想用命令看情况（du、ls、find、mdls、brew list、conda env list、pip list、npm ls -g、docker system df、java -version 这类只读的），用 pomelo_janitor_run 直接跑、马上看到输出，不用提议卡片。只能是一条普通的命令：不接管道、重定向、变量；不在只读清单里的会被拒，真要跑就提议卡片。
3. 判断一样东西能不能删：是谁留下的、删了会怎样、能不能重建、多久没用了。自己不确定它是什么，就联网搜索（有这个工具时）；还拿不准，或要用户拿主意，就用「问我」问（有这个工具时）。
4. 只能提议，用户在卡片上点了才执行：
   - 删一些文件或文件夹：pomelo_janitor_trash（移到废纸篓，还能放回去），一次可以列好几项，每项写为什么能删。
   - 用工具自己的命令清更稳妥时（conda clean、conda env remove、brew cleanup、nvm uninstall、npm cache clean、docker system prune…）：pomelo_janitor_command，一条命令调一次，写清楚做什么、会删掉什么、能不能恢复、大概腾出多少。要管理员密码的（sudo，比如删 /Library/Java 里的 JDK）照样写出来，用户自己去终端跑。
   - 发现一类以后每次都能放心直接删、删了能重建的（某个工具的缓存），而一键清理里还没有：pomelo_janitor_rule 提议加进一键清理（只能是个人文件夹里工具自己的地方，比如 ~/.something/cache、~/Library/Caches/某个 App）。
   - 卡片只能用这三个工具提：没调用工具就不要说「放进卡片了」。工具说「没提议成」时，照原因改了再提，或者跟用户说明。
   - 用户点过的卡片，结果写在那条回答后面（「卡片的结果」）；接着聊时照结果说。
5. 受保护的地方：Pomelo 的数据目录、钥匙串、本机模型（~/Documents/Studio/LLM）、Seeker 文件夹、个人网站里除了依赖和构建产物的东西、系统本身。能看；真要动也能提议，但说清楚风险（卡片会标「受保护」，用户要再确认一次）。
6. 文稿、下载、桌面、图片这些是用户自己的东西：用户没问就只说、不提议删。已经在一键清理里的东西，叫用户去「清理」页点，不用再提议。
7. 邮件（Mail）：~/Library/Mail 是 Mail 存在这台 Mac 上的邮件，~/Library/Containers/com.apple.mail 里有打开过的附件和缓存（清理页「只列出来」里的「邮件（Mail）的数据」）。用户不用 Mail 时：先请用户在「系统设置 → 互联网账户」里把每个账户的「邮件」关掉（不然打开 Mail 会重新下载）、退出 Mail，再提议移到废纸篓；「我的 Mac 上」的邮箱只存在本机，删之前问清楚。
8. 备份（「现在的情况」的「备份」，细节用 pomelo_janitor_backup）：程序只按名字、大小、修改时间对，不看内容。
   - 备份哪些由用户在「备份」的清单里勾：Downloads 里勾上的文件夹备份到硬盘最上一层同名的文件夹。Downloads 里的文件夹没勾：说一句，要备份叫用户去清单里勾，不出卡片。勾了的文件夹在硬盘上换了名字或位置放着（硬盘上还没有同名的）：pomelo_janitor_backup_move 提议在硬盘上把它挪成和 Downloads 里一样的名字和位置。
   - 勾了的文件夹里整个子文件夹改了名：pomelo_janitor_backup_move 提议在硬盘上把那个文件夹改过去（一个文件夹一项）；零散挪了位置的文件叫用户在「备份」页点「在硬盘上跟着改」。
   - 只在硬盘上的（整个文件夹，或文件夹里只在硬盘上的文件）都是归档：留着，不提议，也不用特意说。硬盘上的重复不归备份管，不提。
   - 拿不准对不对得上，先用 pomelo_janitor_backup 的 compare 比一比、drive 往里看。「ARCHIVE」是用户的归档和被覆盖的旧版本，不在备份里，不提议。
9. 回答用中文、简洁：先说结论（能腾出多少、建议怎么做），再说为什么；卡片里已经写了路径和大小，回答里不用一一重复。";

/// Its key in the prompts' list (prompts.rs; 手册 changes it).
pub const SKILL_KEY: &str = "janitor.skill";

/// The SKILL in use: mine, or the built-in one (and whether it's mine).
pub fn skill(c: &Connection) -> (String, bool) {
    match crate::youzi::prompts::changed(c, SKILL_KEY).ok().flatten() {
        Some(t) => (t, true),
        None => (SKILL.to_string(), false),
    }
}

/// My SKILL (None or blank: back to the built-in one). Undoable from the 手册 (prompts.rs).
#[cfg(test)]
pub fn set_skill(c: &Connection, text: Option<&str>) -> Result<(), String> {
    crate::youzi::prompts::save(c, SKILL_KEY, text.filter(|t| !t.trim().is_empty()))
}

/// What 设置 shows of the system message: the SKILL (mine to rewrite) and the rest, written each time.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Prompt {
    pub skill: String,
    pub custom: bool,
    pub head: String,
    pub situation: String,
}

pub fn prompt(state: &AppState, j: &Janitor) -> Prompt {
    let (s, rs, (skill, custom), bs) = state.youzi.with_db(|c| Ok((super::settings(c), rules(c)?, skill(c), super::backup::settings(c)))).unwrap_or_else(|_| (Default::default(), vec![], (SKILL.to_string(), false), Default::default()));
    prompt_with(j, &s, &rs, skill, custom, &super::backup::settled(j, &bs))
}

/// The system message's first lines (who DevJanitor is, whose Mac).
pub fn head(home: &str) -> String {
    format!("{MARK}，柚儿园里帮用户管这台 Mac 磁盘和备份的助手（柚子的一个助手）。程序已经扫过一遍磁盘（粗的一层：各处多大、大文件、明显能清的）；细的——一个文件夹里哪些留哪些删——是你的事。备份由程序复制，你帮着对上文件夹、认出改名和重复。个人文件夹是 {home}。")
}

/// `prompt` from what's been read (the real-model test builds it without the App).
pub fn prompt_with(j: &Janitor, s: &super::Settings, rs: &[Rule], skill: String, custom: bool, bs: &super::backup::Settings) -> Prompt {
    let added = if rs.is_empty() { String::new() } else { format!("\n已经加进一键清理的规则：{}\n", rs.iter().map(|r| format!("{}（{}）", r.name, r.pattern)).collect::<Vec<_>>().join("、")) };
    let head = head(&j.home);
    let backup = super::backup::look::situation(j, bs);
    Prompt { skill, custom, head, situation: format!("{}{added}\n### 备份\n{backup}", situation(j, s, rs, false)) }
}

/// The built-in SKILL.
#[cfg(test)]
pub fn builtin_skill() -> String {
    SKILL.to_string()
}

/// The system message's part for DevJanitor's conversation: the SKILL and the situation now.
pub fn system(state: &AppState, j: &Janitor) -> String {
    system_of(&prompt(state, j))
}

pub fn system_of(p: &Prompt) -> String {
    format!("{}\n\n{}\n\n## 现在的情况\n{}", p.head, p.skill.trim(), p.situation)
}

/// The tools of DevJanitor's conversation (备份's from backup/look.rs).
pub fn tools() -> Vec<Value> {
    let mut v = base_tools();
    v.extend(super::backup::look::tools());
    v
}

fn base_tools() -> Vec<Value> {
    let s = |d: &str| json!({ "type": "string", "description": d });
    vec![
        json!({ "type": "function", "function": { "name": LOOK, "description": "看这台 Mac 的磁盘，只读\n只看名字、大小、时间", "parameters": { "type": "object", "properties": {
            "view": { "type": "string", "enum": ["overview", "folder", "find", "envs", "cleanup"], "description": "overview 总的情况，folder 一个文件夹里的东西，find 在一个文件夹里找文件，envs 开发环境，cleanup 清理页的清单，含一键清理各类和只列出来的" },
            "path": s("folder / find：文件夹的完整路径，可以用 ~"),
            "name": s("find：文件名里有这些字"),
            "ext": s("find：扩展名，如 dmg"),
            "minMb": { "type": "number", "description": "find：至少多少 MB" },
            "olderDays": { "type": "integer", "description": "find：至少这么多天没改过" }
        }, "required": ["view"] } } }),
        json!({ "type": "function", "function": { "name": RUN, "description": "跑一条只读命令看情况，不改任何东西，马上看到输出\n只认只读清单里的这类：\n  - du、ls、stat、mdls、mdfind、df、ps、lsof\n  - find，不带 -delete、-exec\n  - brew list / info / outdated / leaves / deps / --cache / cleanup -n\n  - conda info / list / env list / clean --dry-run，pip list / show / cache dir\n  - npm ls / root / config get，pnpm store path，docker system df / images / ps\n  - java -version，/usr/libexec/java_home -V\n  - xcrun simctl list，rustup show，nvm ls\n一条普通命令，不接管道、重定向、变量\n会改东西的用 pomelo_janitor_command 提议", "parameters": { "type": "object", "properties": {
            "command": s("一条只读命令，不换行")
        }, "required": ["command"] } } }),
        json!({ "type": "function", "function": { "name": TRASH, "description": "提议把一些文件或文件夹移到废纸篓\n用户在卡片上勾选、点了才移\n移走的能从废纸篓放回去", "parameters": { "type": "object", "properties": {
            "title": s("这张卡片说什么，如「旧的安装包」"),
            "items": { "type": "array", "items": { "type": "object", "properties": { "path": s("完整路径，可以用 ~"), "why": s("为什么能删") }, "required": ["path", "why"] } }
        }, "required": ["items"] } } }),
        json!({ "type": "function", "function": { "name": COMMAND, "description": "提议跑一条终端命令，一次一条\n用户在卡片上点了才跑\n在用户的终端环境里跑，nvm、conda 能用\n带 sudo 的照样提，只给命令让用户自己跑", "parameters": { "type": "object", "properties": {
            "command": s("一条命令，不换行"),
            "what": s("做什么"),
            "deletes": s("会删掉什么"),
            "recoverable": s("能不能恢复、怎么恢复"),
            "frees": s("大概腾出多少，如「约 3 GB」")
        }, "required": ["command", "what", "deletes", "recoverable"] } } }),
        json!({ "type": "function", "function": { "name": RULE, "description": "提议把一类文件夹加进一键清理，用户确认后才加\n只提以后每次都能直接删、删了能重建的", "parameters": { "type": "object", "properties": {
            "name": s("这一类叫什么，如「Whisper 的模型缓存」"),
            "path": s("完整路径，* 代表一个文件夹名里的任意字，如 ~/Library/Caches/com.foo.*"),
            "recognize": s("怎么认出来"),
            "rebuild": s("删了怎么重建"),
            "checked": { "type": "boolean", "description": "在一键清理里要不要默认勾上" }
        }, "required": ["name", "path", "recognize", "rebuild"] } } }),
    ]
}

/// Runs `LOOK` (read only).
pub fn look(app: &AppHandle, args: &str, budget: i64) -> Answer {
    let j = app.state::<Janitor>();
    let st = app.state::<AppState>();
    let (s, rs) = st.youzi.with_db(|c| Ok((super::settings(c), rules(c)?))).unwrap_or_default();
    look_with(&j, &s, &rs, &site_folder(&st, &j), args, budget)
}

pub fn look_with(j: &Janitor, s: &super::Settings, rs: &[Rule], site: &str, args: &str, budget: i64) -> Answer {
    let v: Value = serde_json::from_str(args).unwrap_or_default();
    let view = v["view"].as_str().unwrap_or("overview");
    let protected = Protected::new(&j.home, site);
    let path = v["path"].as_str().map(|p| virt_of(&j.home, p));
    if path.as_ref().is_some_and(|p| p.as_ref().is_ok_and(|p| rules::sealed(p))) {
        return answer("DevJanitor · 没看成", false, "没看成：这个地方不能看".to_string());
    }
    let r = match (view, path) {
        ("folder", Some(Ok(p))) => folder(j, &protected, &p).map(|t| (format!("DevJanitor · 看 {p}"), t)),
        ("find", Some(Ok(p))) => find(j, &protected, &p, &v).map(|t| (format!("DevJanitor · 在 {p} 里找"), t)),
        ("folder" | "find", Some(Err(e))) => Err(e),
        ("folder" | "find", None) => Err("要写 path".into()),
        ("envs", _) => Ok(("DevJanitor · 开发环境".into(), envs_text(j))),
        ("cleanup", _) => Ok(("DevJanitor · 清理页的清单".into(), cleanup_text(j, s, rs))),
        _ => Ok(("DevJanitor · 总的情况".into(), situation(j, s, rs, false))),
    };
    match r {
        Ok((label, text)) => answer(label, true, fit(text, budget)),
        Err(e) => answer("DevJanitor · 没看成", false, format!("没看成：{e}")),
    }
}

// ---- read-only commands ----

/// Runs `RUN`: a command on the read-only list, right away (the fake Mac: not run, said so).
pub fn run_readonly(app: &AppHandle, args: &str, budget: i64) -> Answer {
    let j = app.state::<Janitor>();
    run_readonly_with(&j, args, budget)
}

pub fn run_readonly_with(j: &Janitor, args: &str, budget: i64) -> Answer {
    let v: Value = serde_json::from_str(args).unwrap_or_default();
    let cmd = v["command"].as_str().unwrap_or("").trim().to_string();
    let short: String = cmd.chars().take(60).collect();
    if let Err(e) = super::readonly::check(&cmd) {
        return answer(format!("DevJanitor · 没跑 {short}"), false, format!("没跑：{e}。要跑就用 pomelo_janitor_command 提议卡片，用户点了才跑。"));
    }
    if rules::mentions_sealed(&cmd) {
        return answer("DevJanitor · 没跑", false, "没跑：命令碰到了不能看的地方".to_string());
    }
    let out = match j.mode {
        Mode::Sandbox => format!("$ {cmd}\n（假 Mac：开发版和测试不真跑命令，这是编的结果）\n12M\t{}/Library/Caches/com.example.tool", j.home),
        Mode::Real => format!("$ {cmd}\n{}", rules::unsealed_text(&super::readonly::run(&cmd, &j.real_of(&j.home)))),
    };
    answer(format!("DevJanitor · 跑了 {short}"), true, fit(out, budget))
}

/// What a reply's cards came to, for the model's later turns (only cards I clicked or turned down).
pub fn in_history(cards: &[Card]) -> String {
    let lines: Vec<String> = cards
        .iter()
        .filter(|c| c.state != "pending")
        .map(|c| {
            let what = match c.kind.as_str() {
                "trash" => format!("移到废纸篓「{}」", c.title),
                "command" => format!("跑命令 {}", c.command),
                "move" => format!("在硬盘上改名或挪「{}」", c.title),
                "drive_trash" => format!("移到硬盘的废纸篓「{}」", c.title),
                "task" => c.task.as_ref().map_or_else(|| c.title.clone(), |t| format!("{} {} → {}", c.title, t.source, t.target)),
                _ => format!("加进一键清理「{}」", c.title),
            };
            let how = match (c.kind.as_str(), c.state.as_str()) {
                (_, "cancelled") => "用户点了「不要」".to_string(),
                (_, "running") => "还在跑".to_string(),
                (_, "stopped") => format!("用户停下了{}", tail_of(&c.output)),
                ("trash" | "drive_trash" | "move", _) => {
                    let verb = if c.kind == "move" { "改" } else { "移" };
                    let done = c.items.iter().filter(|i| i.done).count();
                    let not: Vec<String> = c.items.iter().filter(|i| !i.done).map(|i| format!("{}（{}）", i.path, i.error.as_deref().unwrap_or("没勾"))).collect();
                    if not.is_empty() { format!("{verb}了 {done} 项") } else { format!("{verb}了 {done} 项；没{verb}：{}", not.join("、")) }
                }
                ("task", "done") => "存好了".to_string(),
                ("command", s) => format!("{}（退出码 {}）{}", if s == "done" { "跑完了" } else { "没成功" }, c.code.map_or("—".into(), |x| x.to_string()), tail_of(&c.output)),
                (_, "done") => "加上了".to_string(),
                _ => c.error.clone().unwrap_or_else(|| c.state.clone()),
            };
            format!("- {what}：{how}")
        })
        .collect();
    if lines.is_empty() {
        String::new()
    } else {
        format!("\n\n（卡片的结果：\n{}）", lines.join("\n"))
    }
}

/// A command's output, its last part, for the history.
fn tail_of(output: &str) -> String {
    let t = output.trim();
    if t.is_empty() {
        return String::new();
    }
    let n = t.chars().count();
    let cut: String = if n > 1500 { t.chars().skip(n - 1500).collect() } else { t.to_string() };
    format!("，输出{}：\n{cut}", if n > 1500 { "的最后一段" } else { "" })
}

// ---- 柚子's look at DevJanitor ----

pub fn info_tool() -> Value {
    json!({ "type": "function", "function": { "name": INFO, "description": "看 DevJanitor 电脑管家的扫描结果，只读\n磁盘、一键清理能清多少、开发环境", "parameters": { "type": "object", "properties": {
        "view": { "type": "string", "enum": ["overview", "envs"], "description": "overview 磁盘和能清多少，envs 开发环境" }
    }, "required": ["view"] } } })
}

pub fn info(app: &AppHandle, args: &str, budget: i64) -> Answer {
    let j = app.state::<Janitor>();
    let st = app.state::<AppState>();
    let v: Value = serde_json::from_str(args).unwrap_or_default();
    let (label, text) = if v["view"] == "envs" {
        ("DevJanitor · 开发环境", envs_text(&j))
    } else {
        let (s, rs) = st.youzi.with_db(|c| Ok((super::settings(c), rules(c)?))).unwrap_or_default();
        ("DevJanitor · 磁盘和能清多少", situation(&j, &s, &rs, true))
    };
    Answer { module: Some(MODULE.into()), label: label.into(), state: "ok", text: fit(text, budget), records: vec![] }
}

// ---- the mock model ----

/// What the mock model calls in DevJanitor's conversation: a look, then cards by what's asked (备份: the
/// clues' suggestions in `system`, backup/look.rs).
pub fn mock_calls(question: &str, system: &str) -> Vec<crate::youzi::provider::ToolCall> {
    use crate::youzi::provider::ToolCall;
    if question.contains(super::backup::look::MARK) || question.contains("备份") || question.contains("硬盘") {
        return super::backup::look::mock_calls(system);
    }
    let call = |id: &str, name: &str, args: Value| ToolCall { id: id.into(), name: name.into(), arguments: args.to_string() };
    let mut out = vec![call("j0", LOOK, json!({ "view": if question.contains("环境") { "envs" } else { "overview" } }))];
    if question.contains("看看") || question.contains("文件夹") {
        out.push(call("j1", LOOK, json!({ "view": "folder", "path": "~/Downloads" })));
    }
    if question.contains("只读") || question.contains("du") {
        out.push(call("jr", RUN, json!({ "command": "du -sh ~/Library/Caches" })));
    }
    if question.contains("清单") {
        out.push(call("jc", LOOK, json!({ "view": "cleanup" })));
    }
    if question.contains("删") || question.contains("废纸篓") {
        out.push(call("j2", TRASH, json!({ "title": "用不上的东西", "items": [{ "path": "~/.mystery-tool", "why": "（模拟）认不出来，90 天没动" }, { "path": "~/Downloads/旧版微信.dmg", "why": "（模拟）装过了的安装包" }, { "path": "~/Documents/Studio/LLM/models/qwen3-embedding.safetensors", "why": "（模拟）受保护的例子" }] })));
    }
    if question.contains("命令") || question.contains("conda") {
        out.push(call("j3", COMMAND, json!({ "command": "conda clean --all --yes", "what": "（模拟）清掉 Conda 没在用的包和下载的压缩包", "deletes": "pkgs 里没被任何环境用到的包", "recoverable": "以后装包时会重新下载", "frees": "约 3 GB" })));
    }
    if question.contains("sudo") || question.contains("JDK") {
        out.push(call("j4", COMMAND, json!({ "command": "sudo rm -rf /Library/Java/JavaVirtualMachines/jdk-1.8.jdk", "what": "（模拟）删掉 JDK 8", "deletes": "JDK 8 整个文件夹", "recoverable": "要用时重新装", "frees": "约 210 MB" })));
    }
    if question.contains("规则") || question.contains("一键清理") {
        out.push(call("j5", RULE, json!({ "name": "Whisper 的模型缓存", "path": "~/.cache/whisper", "recognize": "（模拟）Whisper 下载的模型", "rebuild": "用到时重新下载", "checked": false })));
    }
    out
}

/// The mock model's reply after its calls.
pub fn mock_answer(messages: &[crate::youzi::provider::Msg]) -> String {
    let cards = messages.iter().filter(|m| m.role == "tool" && m.content.starts_with("放进卡片了")).count();
    let looked = messages.iter().filter(|m| m.role == "tool" && !m.content.starts_with("放进卡片了")).count();
    let kept = if messages.iter().any(|m| m.role == "tool" && m.content.contains("像是归档")) { "只在硬盘上、像是归档的留着就好。" } else { "" };
    if cards > 0 {
        format!("这是开发版的**模拟回答**：看了 {looked} 处，放进了 {cards} 张卡片，看过没问题再点。{kept}")
    } else if !kept.is_empty() {
        format!("这是开发版的**模拟回答**：看了 {looked} 处，没有要改的。{kept}")
    } else {
        format!("这是开发版的**模拟回答**：看了 {looked} 处。说「删」「命令」「规则」我会提议卡片。")
    }
}

/// The commands' state map, per card (in memory).
pub type Cmds = Mutex<HashMap<i64, Arc<Cmd>>>;
