//! What each kind of reply is offered, word for word (snapshots/): the tools' JSON and the three parts of the system
//! message. Taken from 1.3's code before the tools went into one list (2.0 P1); a change shows as a diff here.
//!   POMELO_SNAPSHOT_WRITE=1 cargo test tools::tests   (writes them anew)

use super::*;
use crate::youzi::cloud::KeyStore;
use crate::youzi::data::tests::{seed_finance, seed_jobs, TODAY};
use crate::youzi::Mode;
use std::path::PathBuf;

fn pomelo() -> Connection {
    let c = crate::db::tests::memory_db();
    seed_jobs(&c);
    seed_finance(&c);
    for (t, name) in [("list", "想去的地方"), ("progress", "钢琴课")] {
        crate::modules::custom::create(&c, serde_json::from_value(serde_json::json!({ "template": t, "name": name })).unwrap()).unwrap();
    }
    c
}

fn access(c: &Connection, cloud: bool, hidden: &[&str]) -> data::Access {
    let made = data::made(c);
    let mut allowed: Vec<String> = data::MODULES.iter().filter(|m| m.key != "finance").map(|m| m.key.to_string()).collect();
    allowed.extend([data::FIN_FLOW.to_string(), janitor::MODULE.to_string(), data::SEEKER.to_string()]);
    allowed.extend(made.iter().map(|m| m.key.clone()));
    data::Access { hidden: hidden.iter().map(|s| s.to_string()).collect(), cloud, cloud_allowed: allowed, made }
}

struct Case {
    name: &'static str,
    cloud: bool,
    hidden: &'static [&'static str],
    scene: Scene,
    situation: Situation,
    mode: Mode,
    keys: &'static [&'static str],
}

fn ctx(files: bool, kb: bool, text: bool, pdf: bool) -> skills::Ctx {
    skills::Ctx { files, kb, text, scheduled: false, pdf }
}

fn cases() -> Vec<Case> {
    let plain = |name, cloud, scene| Case { name, cloud, hidden: &[], scene, situation: Situation::default(), mode: Mode::Mock, keys: &[] };
    vec![
        plain("chat_cloud", true, Scene::Chat),
        plain("chat_local", false, Scene::Chat),
        Case { hidden: &["finance", "books", "rater", "seeker", "janitor", "list/1"], ..plain("chat_hidden", true, Scene::Chat) },
        Case { hidden: &["todo", "books", "films", "games", "drawing", "packing", "finance", "jobs", "notes", "articles", "days", "bookmarks", "list/1", "progress/2", "janitor", "rater", "seeker"], ..plain("chat_all_hidden", false, Scene::Chat) },
        Case { situation: Situation { ctx: skills::Ctx { scheduled: true, ..ctx(false, false, false, false) }, ..Default::default() }, ..plain("scheduled", true, Scene::Scheduled) },
        Case { situation: Situation { ctx: ctx(true, false, true, true), tables: true, ..Default::default() }, ..plain("chat_files", false, Scene::Chat) },
        Case { situation: Situation { ctx: ctx(false, true, true, true), asked: vec![skills::WEB.into(), skills::BOOKS.into()], ..Default::default() }, ..plain("chat_kb_asked", true, Scene::Chat) },
        plain("record", true, Scene::Record),
        plain("janitor_cloud", true, Scene::Janitor),
        Case { situation: Situation { unattended: true, ..Default::default() }, ..plain("janitor_unattended", true, Scene::Janitor) },
        plain("janitor_local", false, Scene::Janitor),
        Case { situation: Situation { ctx: ctx(true, true, false, true), ..Default::default() }, mode: Mode::Real, ..plain("real_no_keys", true, Scene::Chat) },
        Case {
            situation: Situation { ctx: ctx(true, true, false, true), asked: vec![skills::WEB.into()], ..Default::default() },
            mode: Mode::Real,
            keys: &[skills::web::ACCOUNT, skills::enginekit::ID_ACCOUNT, skills::enginekit::KEY_ACCOUNT],
            ..plain("real_keys", true, Scene::Chat)
        },
    ]
}

fn render(case: &Case, pomelo: &Connection, youzi: &Connection) -> String {
    let keys = KeyStore::memory();
    for k in case.keys {
        keys.save(k, "test").unwrap();
    }
    let env = Env { mode: case.mode, keys: &keys };
    let access = access(pomelo, case.cloud, case.hidden);
    let Some(mut plan) = offer(youzi, env, &access, case.scene, &case.situation) else { return "(nothing offered)\n".into() };
    with_writing(&mut plan, pomelo, &access, TODAY, case.scene);
    let data_part = if plan.own { String::new() } else { data::instructions(TODAY, &access, plan.verify) };
    format!(
        "== tools\n{}\n== 查数据\n{}\n== 记数据\n{}\n== 技能\n{}\n== forced {:?} · reads_files {} · verify {} · own {}\n",
        serde_json::to_string_pretty(&plan.tools).unwrap(),
        data_part,
        plan.writing,
        plan.skilled,
        plan.forced,
        plan.reads_files,
        plan.verify,
        plan.own
    )
}

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/youzi/tools/snapshots")
}

#[test]
fn offers_as_before() {
    let pomelo = pomelo();
    let youzi = crate::youzi::store::tests::memory_db();
    let write = std::env::var_os("POMELO_SNAPSHOT_WRITE").is_some();
    let mut differ = vec![];
    for case in cases() {
        let got = render(&case, &pomelo, &youzi);
        let path = dir().join(format!("{}.txt", case.name));
        if write {
            std::fs::create_dir_all(dir()).unwrap();
            std::fs::write(&path, &got).unwrap();
            continue;
        }
        let want = std::fs::read_to_string(&path).unwrap_or_else(|_| panic!("没有快照 {}（POMELO_SNAPSHOT_WRITE=1 先写）", path.display()));
        if got != want {
            let line = got.lines().zip(want.lines()).position(|(a, b)| a != b).unwrap_or(0);
            differ.push(format!("{}: 第 {} 行起不一样\n  现在：{}\n  快照：{}", case.name, line + 1, got.lines().nth(line).unwrap_or(""), want.lines().nth(line).unwrap_or("")));
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}
