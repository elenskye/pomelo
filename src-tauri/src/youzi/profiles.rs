//! 模型预设 (v1.2.5, 设置 → 模型预设): every call of 柚子 goes through one. A profile is a cloud model (cloud.rs's list)
//! with how it's called: 思考 and 思考强度, 最大输入 (the window the context is
//! fitted to: the conversation is summarized past it), 最大输出 (the reply cap), and a note. Nowhere else picks a model
//! or a level: the top bar, 定时任务, 今日简报, the helpers and each assistant keep a profile code (`profile:<id>`; none,
//! another code or a deleted one = 柚子现在选的, `Youzi::profile`).
//! - Kept in youzi.db `preferences` (`ai.profiles`, the order the menus show; seeded once with `defaults`, like
//!   `cloud.models`). A setting: never undone, never exported.
//! - Saving fits it to its model: a model that can't think never thinks, one that only can always does, a level it
//!   doesn't have goes, the limits stay within the model's. A cloud model used by a profile can't be deleted.

use super::cloud::{self, Level, Think};
use super::store::{pref_get, pref_set};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const KEY: &str = "ai.profiles";
/// How a choice names a profile.
pub const CODE: &str = "profile:";
/// The one seeded as 柚子现在选的.
pub const FIRST: &str = "flash-max";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub id: String,
    pub name: String,
    /// `cloud:<model id>` (youzi.db 0058 dropped the old `local:<key>` ones)
    pub model: String,
    pub thinking: bool,
    /// 思考强度, one of the model's (None: the API's own).
    #[serde(default)]
    pub effort: Option<String>,
    /// 最大输入 (None: the model's window).
    #[serde(default)]
    pub max_input: Option<i64>,
    /// 最大输出 (None: the model's).
    #[serde(default)]
    pub max_output: Option<i64>,
    #[serde(default)]
    pub note: String,
}

impl Profile {
    pub fn code(&self) -> String {
        format!("{CODE}{}", self.id)
    }
    pub fn level(&self) -> Level {
        Level::of(self.thinking, self.effort.as_deref())
    }
    pub fn cloud_id(&self) -> Option<&str> {
        self.model.strip_prefix("cloud:")
    }
}

/// The profile id a choice names (None: not a profile's code).
pub fn id_of(code: &str) -> Option<&str> {
    code.strip_prefix(CODE).filter(|id| !id.is_empty())
}

/// What a model can be called with: its thinking, levels, window and reply cap.
#[derive(Debug, Clone, PartialEq)]
pub struct Fits {
    pub think: Think,
    pub efforts: Vec<String>,
    pub window: i64,
    pub max_output: i64,
}

impl Fits {
    pub fn cloud(m: &cloud::CloudModel) -> Fits {
        Fits { think: m.thinking, efforts: m.efforts.clone(), window: m.context_window, max_output: m.max_output_tokens }
    }
}

/// The recommended profiles (v1.2.5, the user's choice of 2026-12-01): Flash Max where it can (the everyday one; a
/// feature good on it is good), Sonnet High where the writing matters, Opus High for the best writing, Terra, Ember
/// (compressed past 180K) and Flash without thinking for quick work.
pub fn defaults() -> Vec<Profile> {
    let p = |id: &str, name: &str, model: &str, thinking: bool, effort: Option<&str>, max_input: Option<i64>, note: &str| Profile {
        id: id.into(),
        name: name.into(),
        model: format!("cloud:{model}"),
        thinking,
        effort: effort.map(String::from),
        max_input,
        max_output: None,
        note: note.into(),
    };
    vec![
        p(FIRST, "Flash Max", "deepseek-flash", true, Some("max"), None, "日常主力，便宜、能看图。大部分功能先用它，它写得够好就说明这个功能好用。"),
        p("sonnet-write", "Sonnet 写作", "claude-sonnet-5-5", true, Some("high"), None, "写作要求高的地方：润色、续写、简历、年度总结。"),
        p("opus-write", "Opus 写作", "claude-opus-5-5", true, Some("high"), None, "写作、排版设计、去 AI 味最好的，价格是 Sonnet 的两倍。"),
        p("terra", "Terra", "gpt-6.1-terra", true, Some("medium"), Some(272_000), "性价比高、很稳；272K 以内不涨价。"),
        p("ember", "Ember", "muse-ember-1.0", true, None, Some(180_000), "便宜、快、能看图，适合文件分类、改名、看图归档；180K 就压缩（200K 以上涨价）。"),
        p("flash-quick", "Flash 快答", "deepseek-flash", false, None, None, "不思考，快：翻译、速记这类短活。"),
    ]
}

pub const NAME_MAX: usize = 40;
pub const NOTE_MAX: usize = 500;

/// The list (seeding the defaults once).
pub fn list(conn: &Connection) -> Result<Vec<Profile>, String> {
    match pref_get::<Vec<Profile>>(conn, KEY).map_err(|_| "无法读取模型预设。".to_string())? {
        Some(l) => Ok(l),
        None => {
            let d = defaults();
            pref_set(conn, KEY, &d)?;
            Ok(d)
        }
    }
}

pub fn get(conn: &Connection, id: &str) -> Result<Option<Profile>, String> {
    Ok(list(conn)?.into_iter().find(|p| p.id == id))
}

/// `input` fitted to its model (`fits`: None when the model is gone), or what's wrong.
pub fn fitted(input: &Profile, fits: Option<&Fits>) -> Result<Profile, String> {
    let mut p = input.clone();
    p.name = p.name.trim().to_string();
    p.note = p.note.trim().to_string();
    if p.name.is_empty() || p.name.chars().count() > NAME_MAX || p.name.chars().any(char::is_control) {
        return Err(format!("预设名要写，最多 {NAME_MAX} 个字。"));
    }
    if p.note.chars().count() > NOTE_MAX {
        return Err(format!("预设说明最多 {NOTE_MAX} 个字。"));
    }
    let f = fits.ok_or("选一个模型。")?;
    p.thinking = match f.think {
        Think::Never => false,
        Think::Always => true,
        Think::Switch => p.thinking,
    };
    p.effort = p.effort.map(|e| e.trim().to_lowercase()).filter(|e| p.thinking && f.efforts.contains(e));
    let k = |n: i64| if n % 1000 == 0 { format!("{}K", n / 1000) } else { n.to_string() };
    if let Some(n) = p.max_input {
        if !(4096..=f.window).contains(&n) {
            return Err(format!("最大输入要在 4096 到这个模型的上限 {} 之间。", k(f.window)));
        }
    }
    let input = p.max_input.unwrap_or(f.window);
    if let Some(n) = p.max_output {
        if !(256..=f.max_output).contains(&n) || n >= input {
            return Err(format!("最大输出要在 256 到这个模型的上限 {} 之间，并且小于最大输入。", k(f.max_output.min(input - 1))));
        }
    }
    Ok(p)
}

/// Edits (`id` given) or adds a profile, fitted to its model; returns it.
pub fn save(conn: &Connection, mut input: Profile, fits: Option<&Fits>) -> Result<Profile, String> {
    let mut all = list(conn)?;
    if input.id.is_empty() {
        input.id = new_id();
    }
    let saved = fitted(&input, fits)?;
    if all.iter().any(|p| p.id != saved.id && p.name == saved.name) {
        return Err(format!("已经有叫「{}」的预设了。", saved.name));
    }
    match all.iter_mut().find(|p| p.id == saved.id) {
        Some(p) => *p = saved.clone(),
        None => all.push(saved.clone()),
    }
    pref_set(conn, KEY, &all)?;
    Ok(saved)
}

/// The last one stays (every call needs one).
pub fn delete(conn: &Connection, id: &str) -> Result<(), String> {
    let all = list(conn)?;
    if all.len() <= 1 && all.iter().any(|p| p.id == id) {
        return Err("至少要留一个预设。".into());
    }
    pref_set(conn, KEY, &all.into_iter().filter(|p| p.id != id).collect::<Vec<_>>())
}

/// The list in `ids`' order (the menus follow it).
pub fn reorder(conn: &Connection, ids: &[String]) -> Result<(), String> {
    let all = list(conn)?;
    let same = ids.len() == all.len() && ids.iter().collect::<HashSet<_>>().len() == ids.len() && ids.iter().all(|i| all.iter().any(|p| &p.id == i));
    if !same {
        return Err("预设列表已经变了，请重新拖一次".into());
    }
    pref_set(conn, KEY, &ids.iter().filter_map(|i| all.iter().find(|p| &p.id == i).cloned()).collect::<Vec<_>>())
}

/// The profiles that use cloud model `id`.
pub fn using(conn: &Connection, id: &str) -> Result<Vec<String>, String> {
    let code = format!("cloud:{id}");
    Ok(list(conn)?.into_iter().filter(|p| p.model == code).map(|p| p.name).collect())
}

fn new_id() -> String {
    let mut b = [0u8; 6];
    let _ = getrandom::fill(&mut b);
    format!("p-{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;

    #[test]
    fn defaults_fit_their_models() {
        let models = cloud::defaults();
        for p in defaults() {
            let m = models.iter().find(|m| Some(m.id.as_str()) == p.cloud_id()).expect(&p.name);
            assert_eq!(fitted(&p, Some(&Fits::cloud(m))).unwrap(), p, "{}", p.name);
        }
        assert_eq!(defaults()[0].id, FIRST);
    }

    #[test]
    fn saving_fits_the_model() {
        let c = memory_db();
        assert_eq!(list(&c).unwrap().len(), 6);
        let opus = Fits::cloud(cloud::defaults().iter().find(|m| m.id == "claude-opus-5-5").unwrap());
        let base = Profile { id: String::new(), name: " 长文 ".into(), model: "cloud:claude-opus-5-5".into(), thinking: false, effort: Some("ultra".into()), max_input: Some(200_000), max_output: None, note: String::new() };
        let saved = save(&c, base.clone(), Some(&opus)).unwrap();
        // only thinks, no such level
        assert_eq!((saved.name.as_str(), saved.thinking, saved.effort.as_deref(), saved.id.starts_with("p-")), ("长文", true, None, true));
        assert_eq!(save(&c, Profile { effort: Some("XHIGH".into()), ..saved.clone() }, Some(&opus)).unwrap().effort.as_deref(), Some("xhigh"));
        assert_eq!(list(&c).unwrap().len(), 7);
        // a model that can't think
        let quiet = Fits { think: Think::Never, efforts: vec!["low".into()], window: 131_072, max_output: 8192 };
        let q = save(&c, Profile { id: String::new(), name: "Q".into(), thinking: true, effort: Some("low".into()), max_input: None, ..base.clone() }, Some(&quiet)).unwrap();
        assert!(!q.thinking && q.effort.is_none());
        for (bad, why) in [
            (Profile { name: "  ".into(), ..base.clone() }, "预设名"),
            (Profile { max_input: Some(2_000_000), ..base.clone() }, "最大输入"),
            (Profile { max_output: Some(300_000), ..base.clone() }, "最大输出"),
            (Profile { max_input: Some(8192), max_output: Some(8192), ..base.clone() }, "最大输出"),
            (Profile { name: "Flash Max".into(), ..base.clone() }, "已经有"),
        ] {
            assert!(save(&c, bad, Some(&opus)).unwrap_err().contains(why), "{why}");
        }
        assert!(save(&c, base.clone(), None).is_err());
        assert_eq!(using(&c, "deepseek-flash").unwrap(), ["Flash Max", "Flash 快答"]);
        let ids: Vec<String> = list(&c).unwrap().iter().map(|p| p.id.clone()).rev().collect();
        reorder(&c, &ids).unwrap();
        assert_eq!(list(&c).unwrap()[0].id, ids[0]);
        for id in &ids[1..] {
            delete(&c, id).unwrap();
        }
        assert!(delete(&c, &ids[0]).unwrap_err().contains("至少"));
        assert_eq!(id_of("profile:x"), Some("x"));
        assert_eq!((id_of("cloud:x"), id_of("profile:")), (None, None));
    }

    /// Translator and Pub2MD keep their settings under `settings` (v46 reset the top level): v47 resets them there.
    #[test]
    fn v47_resets_translator_and_pub2md_where_their_choices_are() {
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::configure(&c).unwrap();
        crate::db::migrate_with(&mut c, &crate::youzi::store::MIGRATIONS[..45], None).unwrap();
        let prefs = [
            ("assistant.translate", r#"{"settings":{"model":"cloud:x","thinking":true,"source":"auto"},"input":"hi","output":"你好","modelName":"X"}"#),
            ("assistant.pub2md", r#"{"settings":{"worker":"cloud:x","supervisor":"profile:terra","backup":"cloud:y","style":"academic"},"recent":[{"folder":"/tmp/a"}]}"#),
        ];
        for (k, v) in prefs {
            c.execute("INSERT INTO preferences (key, value) VALUES (?1, ?2)", [k, v]).unwrap();
        }
        crate::db::migrate_with(&mut c, &crate::youzi::store::MIGRATIONS[..46], None).unwrap();
        crate::db::migrate_with(&mut c, crate::youzi::store::MIGRATIONS, None).unwrap();
        let json = |k: &str| serde_json::from_str::<serde_json::Value>(&c.query_row("SELECT value FROM preferences WHERE key = ?1", [k], |r| r.get::<_, String>(0)).unwrap()).unwrap();
        let t = json("assistant.translate");
        assert_eq!(t, serde_json::json!({ "settings": { "model": null, "thinking": true, "source": "auto" }, "input": "hi", "output": "你好", "modelName": "X" }));
        // a profile picked after 1.2.5 stays
        let p = json("assistant.pub2md");
        assert_eq!(p, serde_json::json!({ "settings": { "worker": null, "supervisor": "profile:terra", "backup": "", "style": "academic" }, "recent": [{ "folder": "/tmp/a" }] }));
        let saved = crate::youzi::assistants::pub2md::load(&c).settings;
        assert_eq!((saved.worker, saved.supervisor.as_deref(), saved.backup.as_str()), (None, Some("profile:terra"), ""));
        assert_eq!(crate::youzi::assistants::translate::load(&c).settings.model, None);
    }

    /// 2.1.1: profiles on a local model go (an emptied list too), `model.last_local` goes, a choice of one falls back.
    #[test]
    fn v58_drops_local_profiles() {
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::configure(&c).unwrap();
        crate::db::migrate_with(&mut c, &crate::youzi::store::MIGRATIONS[..57], None).unwrap();
        let mut kept = defaults();
        kept.truncate(2);
        let local = Profile { id: "local1".into(), name: "本地".into(), model: "local:qwen".into(), thinking: false, effort: None, max_input: None, max_output: None, note: String::new() };
        let mixed = vec![kept[0].clone(), local.clone(), kept[1].clone()];
        c.execute("INSERT INTO preferences (key, value) VALUES ('ai.profiles', ?1)", [serde_json::to_string(&mixed).unwrap()]).unwrap();
        for (k, v) in [("model.selection", r#""profile:local1""#), ("model.last_local", r#""qwen""#), ("brief.model", r#""profile:local1""#)] {
            c.execute("INSERT OR REPLACE INTO preferences (key, value) VALUES (?1, ?2)", [k, v]).unwrap();
        }
        let run = |c: &mut rusqlite::Connection| crate::db::migrate_with(c, crate::youzi::store::MIGRATIONS, None).unwrap();
        run(&mut c);
        let pref = |c: &Connection, k: &str| c.query_row("SELECT value FROM preferences WHERE key = ?1", [k], |r| r.get::<_, String>(0)).ok();
        assert_eq!(list(&c).unwrap(), kept); // the others, in their order, unchanged
        assert_eq!(pref(&c, "model.last_local"), None);
        assert_eq!(pref(&c, "model.selection").as_deref(), Some(r#""profile:local1""#)); // left as it was …
        // … and read as 柚子现在选的 (the first), as a deleted profile's code always is
        let dir = crate::db::tests::temp_dir("youzi-v58");
        let p = crate::youzi::Youzi::init(&crate::paths::DataPaths::new(dir.to_path_buf()), &dir, crate::youzi::Mode::Mock);
        p.with_db(|c| {
            pref_set(c, KEY, &kept)?;
            pref_set(c, "model.selection", &"profile:local1")
        })
        .unwrap();
        assert_eq!(p.selection().unwrap().id, kept[0].id);
        assert_eq!(p.profile(Some("profile:local1")).unwrap().id, kept[0].id);
        // only local ones: the key goes and the recommended ones come back
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::configure(&c).unwrap();
        crate::db::migrate_with(&mut c, &crate::youzi::store::MIGRATIONS[..57], None).unwrap();
        c.execute("INSERT INTO preferences (key, value) VALUES ('ai.profiles', ?1)", [serde_json::to_string(&vec![local]).unwrap()]).unwrap();
        run(&mut c);
        assert_eq!(pref(&c, KEY), None);
        assert_eq!(list(&c).unwrap(), defaults());
    }

    #[test]
    fn v46_starts_every_choice_over_as_a_profile() {
        let mut c = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::configure(&c).unwrap();
        crate::db::migrate_with(&mut c, &crate::youzi::store::MIGRATIONS[..45], None).unwrap();
        let prefs = [
            ("cloud.models", r#"[{"id":"x","name":"X","apiModel":"x","service":"openRouter","contextWindow":200000,"maxOutputTokens":8192}]"#),
            ("model.selection", r#""cloud:x""#),
            ("assist.model", r#""cloud:x""#),
            ("assist.level", r#""high""#),
            ("brief.model", r#""cloud:x""#),
            ("assistant.translate", r#"{"model":"cloud:x","thinking":true,"source":"auto"}"#),
            ("assistant.pub2md", r#"{"worker":"cloud:x","supervisor":"local:q","backup":"cloud:x","style":"academic"}"#),
            ("assistant.importer", r#"{"model":"cloud:x","level":"high","points":[{"text":"a","on":true}]}"#),
            ("assistant.janitor", r#"{"staleDays":9,"agent":{"model":"cloud:x","thinking":true}}"#),
            ("rater.options", r#"{"model":"cloud:x","thinking":true,"features":{"follow":{"model":"cloud:y"}}}"#),
        ];
        for (k, v) in prefs {
            c.execute("INSERT INTO preferences (key, value) VALUES (?1, ?2)", [k, v]).unwrap();
        }
        c.execute("INSERT INTO seeker_settings (id, options) VALUES (1, ?1)", [r#"{"model":"cloud:x","cloudAllowed":true,"features":{"select":{"model":"local:q"}}}"#]).unwrap();
        c.execute("UPDATE schedules SET model = 'cloud:x'", []).unwrap();
        crate::db::migrate_with(&mut c, &crate::youzi::store::MIGRATIONS[..46], None).unwrap();
        let pref = |k: &str| c.query_row("SELECT value FROM preferences WHERE key = ?1", [k], |r| r.get::<_, String>(0)).ok();
        let json = |k: &str| serde_json::from_str::<serde_json::Value>(&pref(k).unwrap()).unwrap();
        // the recommended models and profiles, seeded on the next read
        assert_eq!((pref("cloud.models"), pref(KEY)), (None, None));
        assert_eq!((cloud::models(&c).unwrap().len(), list(&c).unwrap().len()), (5, 6));
        assert_eq!((pref("model.selection").as_deref(), pref("assist.write").as_deref(), pref("assist.model"), pref("assist.level"), pref("brief.model")), (Some(r#""profile:flash-max""#), Some(r#""profile:sonnet-write""#), None, None, None));
        assert_eq!((json("assistant.translate")["model"].clone(), json("assistant.translate")["source"].clone()), (serde_json::Value::Null, serde_json::json!("auto")));
        let p = json("assistant.pub2md");
        assert_eq!((p["worker"].is_null(), p["supervisor"].is_null(), p["backup"].as_str(), p["style"].as_str()), (true, true, Some(""), Some("academic")));
        assert_eq!((json("assistant.importer")["model"].as_str(), json("assistant.importer")["points"][0]["text"].as_str()), (Some("profile:flash-max"), Some("a")));
        assert_eq!((json("assistant.janitor")["agent"].clone(), json("assistant.janitor")["staleDays"].as_i64()), (serde_json::json!({}), Some(9)));
        let r = json("rater.options");
        assert_eq!((r["model"].as_str(), r["features"].clone()), (Some("profile:flash-max"), serde_json::json!({ "polish": { "model": "profile:sonnet-write" } })));
        let options: serde_json::Value = serde_json::from_str(&c.query_row("SELECT options FROM seeker_settings", [], |r| r.get::<_, String>(0)).unwrap()).unwrap();
        assert_eq!((options["model"].as_str(), options["cloudAllowed"].as_bool(), options["features"]["polish"]["model"].as_str(), options["features"].get("select")), (Some("profile:flash-max"), Some(true), Some("profile:sonnet-write"), None));
        let models: Vec<(Option<String>, Option<String>)> = c.prepare("SELECT builtin, model FROM schedules ORDER BY id").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap();
        assert!(models.iter().all(|(b, m)| if b.as_deref() == Some("yearly") { m.as_deref() == Some("profile:sonnet-write") } else { m.is_none() }), "{models:?}");
        c.query_row("SELECT count(*) FROM bill", [], |r| r.get::<_, i64>(0)).unwrap();
    }
}
