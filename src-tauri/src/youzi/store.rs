//! youzi.db: its own file next to pomelo.db, its own migration chain (`migrations/youzi/`) and
//! version, so 柚子 never changes pomelo.db. Backups / restore treat it as store `youzi`.
//! `preferences` holds 柚子 settings (JSON values, never undone).

use crate::backup::Store;
use crate::db::{self, Migration};
use crate::modules::common::err;
use rusqlite::{Connection, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::path::Path;

pub const MIGRATIONS: &[Migration] = &[
    Migration { version: 1, name: "chat", sql: include_str!("../../migrations/youzi/0001_chat.sql") },
    Migration { version: 2, name: "library", sql: include_str!("../../migrations/youzi/0002_library.sql") },
    Migration { version: 3, name: "instructions", sql: include_str!("../../migrations/youzi/0003_instructions.sql") },
    Migration { version: 4, name: "files", sql: include_str!("../../migrations/youzi/0004_files.sql") },
    Migration { version: 5, name: "memories", sql: include_str!("../../migrations/youzi/0005_memories.sql") },
    Migration { version: 6, name: "queries", sql: include_str!("../../migrations/youzi/0006_queries.sql") },
    Migration { version: 7, name: "search_db", sql: include_str!("../../migrations/youzi/0007_search_db.sql") },
    Migration { version: 8, name: "run_sources", sql: include_str!("../../migrations/youzi/0008_run_sources.sql") },
    Migration { version: 9, name: "cards", sql: include_str!("../../migrations/youzi/0009_cards.sql") },
    Migration { version: 10, name: "card_choices", sql: include_str!("../../migrations/youzi/0010_card_choices.sql") },
    Migration { version: 11, name: "skills", sql: include_str!("../../migrations/youzi/0011_skills.sql") },
    Migration { version: 12, name: "schedules", sql: include_str!("../../migrations/youzi/0012_schedules.sql") },
    Migration { version: 13, name: "briefs", sql: include_str!("../../migrations/youzi/0013_briefs.sql") },
    Migration { version: 14, name: "year_letter", sql: include_str!("../../migrations/youzi/0014_year_letter.sql") },
    Migration { version: 15, name: "thinking", sql: include_str!("../../migrations/youzi/0015_thinking.sql") },
    Migration { version: 16, name: "more_files", sql: include_str!("../../migrations/youzi/0016_more_files.sql") },
    Migration { version: 17, name: "knowledge", sql: include_str!("../../migrations/youzi/0017_knowledge.sql") },
    Migration { version: 18, name: "work", sql: include_str!("../../migrations/youzi/0018_work.sql") },
    Migration { version: 19, name: "toolboxes", sql: include_str!("../../migrations/youzi/0019_toolboxes.sql") },
    Migration { version: 20, name: "seeker", sql: include_str!("../../migrations/youzi/0020_seeker.sql") },
    Migration { version: 21, name: "brief_mood", sql: include_str!("../../migrations/youzi/0021_brief_mood.sql") },
    Migration { version: 22, name: "seeker_companies", sql: include_str!("../../migrations/youzi/0022_seeker_companies.sql") },
    Migration { version: 23, name: "seeker_english", sql: include_str!("../../migrations/youzi/0023_seeker_english.sql") },
    Migration { version: 24, name: "rater", sql: include_str!("../../migrations/youzi/0024_rater.sql") },
    Migration { version: 25, name: "rater_practice", sql: include_str!("../../migrations/youzi/0025_rater_practice.sql") },
    Migration { version: 26, name: "rater_interviews", sql: include_str!("../../migrations/youzi/0026_rater_interviews.sql") },
    Migration { version: 27, name: "record_order", sql: include_str!("../../migrations/youzi/0027_record_order.sql") },
    Migration { version: 28, name: "job_resumes", sql: include_str!("../../migrations/youzi/0028_job_resumes.sql") },
    Migration { version: 29, name: "no_resume_copies", sql: include_str!("../../migrations/youzi/0029_no_resume_copies.sql") },
    Migration { version: 30, name: "seeker_group_order", sql: include_str!("../../migrations/youzi/0030_seeker_group_order.sql") },
    Migration { version: 31, name: "rater_records", sql: include_str!("../../migrations/youzi/0031_rater_records.sql") },
    Migration { version: 32, name: "effort", sql: include_str!("../../migrations/youzi/0032_effort.sql") },
    Migration { version: 33, name: "asks", sql: include_str!("../../migrations/youzi/0033_asks.sql") },
    Migration { version: 34, name: "schedule_effort", sql: include_str!("../../migrations/youzi/0034_schedule_effort.sql") },
    Migration { version: 35, name: "excel_cards", sql: include_str!("../../migrations/youzi/0035_excel_cards.sql") },
    Migration { version: 36, name: "youzi", sql: include_str!("../../migrations/youzi/0036_youzi.sql") },
    Migration { version: 37, name: "year_atlas", sql: include_str!("../../migrations/youzi/0037_year_atlas.sql") },
    Migration { version: 38, name: "old_names", sql: include_str!("../../migrations/youzi/0038_old_names.sql") },
    Migration { version: 39, name: "janitor", sql: include_str!("../../migrations/youzi/0039_janitor.sql") },
    Migration { version: 40, name: "scheduled_in_recent", sql: include_str!("../../migrations/youzi/0040_scheduled_in_recent.sql") },
    Migration { version: 41, name: "atlas_design", sql: include_str!("../../migrations/youzi/0041_atlas_design.sql") },
    Migration { version: 42, name: "monthly_games", sql: include_str!("../../migrations/youzi/0042_monthly_games.sql") },
    Migration { version: 43, name: "schedule_keep_chat", sql: include_str!("../../migrations/youzi/0043_schedule_keep_chat.sql") },
    Migration { version: 44, name: "backup_runs", sql: include_str!("../../migrations/youzi/0044_backup_runs.sql") },
    Migration { version: 45, name: "pdf_citations", sql: include_str!("../../migrations/youzi/0045_pdf_citations.sql") },
    Migration { version: 46, name: "profiles_bill", sql: include_str!("../../migrations/youzi/0046_profiles_bill.sql") },
    Migration { version: 47, name: "assistant_models", sql: include_str!("../../migrations/youzi/0047_assistant_models.sql") },
    Migration { version: 48, name: "main_conversation", sql: include_str!("../../migrations/youzi/0048_main_conversation.sql") },
    Migration { version: 49, name: "talk_segments", sql: include_str!("../../migrations/youzi/0049_talk_segments.sql") },
    Migration { version: 50, name: "memo_book", sql: include_str!("../../migrations/youzi/0050_memo_book.sql") },
    Migration { version: 51, name: "side_config", sql: include_str!("../../migrations/youzi/0051_side_config.sql") },
    Migration { version: 52, name: "delegations", sql: include_str!("../../migrations/youzi/0052_delegations.sql") },
    Migration { version: 53, name: "handbook_edits", sql: include_str!("../../migrations/youzi/0053_handbook_edits.sql") },
    Migration { version: 54, name: "old_tables", sql: include_str!("../../migrations/youzi/0054_old_tables.sql") },
    Migration { version: 55, name: "mcp_rules", sql: include_str!("../../migrations/youzi/0055_mcp_rules.sql") },
    Migration { version: 56, name: "engine_cards", sql: include_str!("../../migrations/youzi/0056_engine_cards.sql") },
    Migration { version: 57, name: "direct_edits", sql: include_str!("../../migrations/youzi/0057_direct_edits.sql") },
    Migration { version: 58, name: "no_local_models", sql: include_str!("../../migrations/youzi/0058_no_local_models.sql") },
    Migration { version: 59, name: "ready_prompts", sql: include_str!("../../migrations/youzi/0059_ready_prompts.sql") },
];

pub use crate::modules::common::NOW;

/// Opens (creating if needed) and migrates youzi.db, then marks replies left streaming by a
/// previous run of the app as interrupted.
pub fn open(path: &Path, backups: &Path) -> Result<Connection, String> {
    let mut conn = db::open(path)?;
    db::migrate_as(&mut conn, MIGRATIONS, Some(backups), Store::Youzi).map_err(|e| format!("柚子的{e}"))?;
    recover_interrupted(&conn)?;
    Ok(conn)
}

/// v0.8: 柚子's files were named picky (picky.db, picky-files/, backups/picky-…). Renamed once,
/// before youzi.db opens; a name already taken is left alone. The WAL is folded into the old file
/// first and, if one is left, renamed before it, so a stop halfway never parts a database from it.
pub fn adopt_old_names(paths: &crate::paths::DataPaths) -> Result<(), String> {
    let fail = |what: &str, e: std::io::Error| format!("柚子的旧文件（{what}）没能改名：{e}");
    let old = paths.root.join("picky.db");
    if !paths.youzi_db.exists() && old.exists() {
        if let Ok(c) = Connection::open(&old) {
            let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
        for ext in ["-wal", "-shm"] {
            let side = paths.root.join(format!("picky.db{ext}"));
            if side.exists() {
                std::fs::rename(&side, paths.root.join(format!("youzi.db{ext}"))).map_err(|e| fail("picky.db", e))?;
            }
        }
        std::fs::rename(&old, &paths.youzi_db).map_err(|e| fail("picky.db", e))?;
    }
    let old = paths.root.join("picky-files");
    if !paths.youzi_files.exists() && old.is_dir() {
        std::fs::rename(&old, &paths.youzi_files).map_err(|e| fail("picky-files", e))?;
    }
    for entry in std::fs::read_dir(&paths.backups).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if let Some(rest) = name.strip_prefix("picky-").filter(|r| r.ends_with(".db")) {
            let to = paths.backups.join(format!("youzi-{rest}"));
            if !to.exists() {
                std::fs::rename(entry.path(), to).map_err(|e| fail(&name, e))?;
            }
        }
    }
    Ok(())
}

pub fn recover_interrupted(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(&format!(
        "UPDATE messages SET state = 'interrupted' WHERE state = 'streaming';
         UPDATE runs SET state = 'interrupted', ended_at = {NOW} WHERE state = 'running';"
    ))
    .map_err(err)?;
    super::delegate::recover(conn)
}

pub fn pref_get<T: DeserializeOwned>(conn: &Connection, key: &str) -> Result<Option<T>, String> {
    let raw: Option<String> = conn
        .query_row("SELECT value FROM preferences WHERE key = ?1", [key], |r| r.get(0))
        .optional()
        .map_err(err)?;
    raw.map(|s| serde_json::from_str(&s).map_err(|e| format!("柚子设置 {key} 读不出来：{e}"))).transpose()
}

pub fn pref_set<T: Serialize + ?Sized>(conn: &Connection, key: &str, value: &T) -> Result<(), String> {
    let json = serde_json::to_string(value).map_err(err)?;
    conn.execute(
        &format!("INSERT INTO preferences (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = {NOW}"),
        (key, json),
    )
    .map(|_| ())
    .map_err(err)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A migrated in-memory youzi.db.
    pub fn memory_db() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        db::configure(&c).unwrap();
        db::migrate_as(&mut c, MIGRATIONS, None, Store::Youzi).unwrap();
        c
    }

    /// 51 (2.0 P6): attachments sent so far go into the Inbox (not a 私密 子对话's); a 子对话's 知识库 becomes what it chose.
    #[test]
    fn upgrade_51_fills_the_inbox() {
        let mut c = Connection::open_in_memory().unwrap();
        db::configure(&c).unwrap();
        db::migrate_as(&mut c, &MIGRATIONS[..50], None, Store::Youzi).unwrap();
        c.execute_batch(
            "INSERT INTO kb_libraries (id, name, sort_order) VALUES (1, 'Inbox', 0), (2, '工作', 1);
             INSERT INTO sessions (id, title, kind, private, knowledge) VALUES (10, '甲', 'side', 0, 1), (11, '乙', 'side', 1, 0), (12, '丙', 'side', 0, 0);
             INSERT INTO session_libraries VALUES (12, 2);
             INSERT INTO artifacts (id, display_name, file_name, media_type, byte_count, sha256, text_chars, source_url) VALUES
               (1, 'a.md', 'f1', 'text/markdown', 1, 'x', 1, NULL), (2, '页', 'f2', 'text/markdown', 1, 'y', 1, 'https://example.com'), (3, 'b.md', 'f3', 'text/markdown', 1, 'z', 1, NULL);
             INSERT INTO messages (id, session_id, role, state) VALUES (1, (SELECT id FROM sessions WHERE kind = 'main'), 'user', 'completed'), (2, 10, 'user', 'completed'), (3, 11, 'user', 'completed');
             INSERT INTO message_attachments VALUES (1, 1, 0), (2, 2, 0), (2, 1, 1), (3, 3, 0);",
        )
        .unwrap();
        db::migrate_as(&mut c, MIGRATIONS, None, Store::Youzi).unwrap();
        let libraries = super::super::knowledge::libraries(&c).unwrap();
        assert_eq!(libraries.iter().map(|l| (l.name.as_str(), l.inbox)).collect::<Vec<_>>(), [("Inbox", true), ("Inbox（原）", false), ("工作", false)]);
        let inbox = super::super::knowledge::sources(&c, Some(libraries[0].id)).unwrap();
        assert_eq!(inbox.iter().map(|s| (s.kind.as_str(), s.artifact_id)).collect::<Vec<_>>(), [("file", Some(1)), ("web", Some(2))]);
        let chosen = |s| super::super::knowledge::chosen(&c, s).unwrap();
        assert_eq!((chosen(10).len(), chosen(12)), (2, vec![])); // 「on, none chosen」: all there were; 「off」: none
        let on: Vec<bool> = [10, 12].iter().map(|s| c.query_row("SELECT knowledge FROM sessions WHERE id = ?1", [s], |r| r.get(0)).unwrap()).collect();
        assert_eq!(on, [true, false]);
    }

    #[test]
    fn ready_prompts_only_replace_untouched_defaults() {
        for edited in [false, true] {
            let mut c = Connection::open_in_memory().unwrap();
            db::configure(&c).unwrap();
            db::migrate_as(&mut c, &MIGRATIONS[..58], None, Store::Youzi).unwrap();
            if edited {
                assert_eq!(c.execute("UPDATE schedules SET prompt = prompt || ' ' WHERE builtin IS NOT NULL", []).unwrap(), 3);
            }
            let prompt = |c: &Connection, key: &str| c.query_row("SELECT prompt FROM schedules WHERE builtin = ?1", [key], |r| r.get::<_, String>(0)).unwrap();
            let before = ["weekly", "monthly", "yearly"].map(|key| (key, prompt(&c, key)));
            db::migrate_as(&mut c, &MIGRATIONS[..59], None, Store::Youzi).unwrap();
            for (key, old) in before {
                let new = prompt(&c, key);
                if edited {
                    assert_eq!(new, old);
                } else {
                    assert_ne!(new, old);
                    assert!(new.contains("Elen"));
                }
            }
        }
    }

    #[test]
    fn migrations_are_sequential() {
        for (i, m) in MIGRATIONS.iter().enumerate() {
            assert_eq!(m.version, i as i64 + 1, "gap or reorder at {}", m.name);
        }
    }

    #[test]
    fn open_creates_file_without_backup_and_upgrade_snapshots_as_youzi() {
        let dir = db::tests::temp_dir("youzi-open");
        let backups = dir.join("backups");
        let c = open(&dir.join("youzi.db"), &backups).unwrap();
        assert_eq!(db::user_version(&c).unwrap(), MIGRATIONS.len() as i64);
        assert!(!backups.exists()); // fresh file: nothing to back up
        drop(c);

        // an older file is snapshotted as youzi-…-before-vN before upgrading
        let mut v = db::open(&dir.join("old.db")).unwrap();
        let two = [
            Migration { version: 1, name: MIGRATIONS[0].name, sql: MIGRATIONS[0].sql },
            Migration { version: 2, name: "t", sql: "CREATE TABLE t (a INTEGER);" },
        ];
        db::migrate_as(&mut v, &two[..1], Some(&backups), Store::Youzi).unwrap();
        db::migrate_as(&mut v, &two, Some(&backups), Store::Youzi).unwrap();
        let names: Vec<String> = std::fs::read_dir(&backups).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        assert_eq!(names.len(), 1);
        assert!(names[0].starts_with("youzi-") && names[0].ends_with("-before-v2.db"), "{names:?}");
    }

    #[test]
    fn newer_file_is_refused_without_touching_it() {
        let dir = db::tests::temp_dir("youzi-newer");
        let p = dir.join("youzi.db");
        let c = db::open(&p).unwrap();
        c.pragma_update(None, "user_version", 99).unwrap();
        drop(c);
        let e = open(&p, &dir.join("backups")).unwrap_err();
        assert!(e.contains("柚子") && e.contains("新"), "{e}");
    }

    #[test]
    fn interrupted_replies_are_marked_on_open() {
        let dir = db::tests::temp_dir("youzi-recover");
        let p = dir.join("youzi.db");
        let c = open(&p, &dir.join("backups")).unwrap();
        c.execute_batch(
            "INSERT INTO sessions (id, title) VALUES (2, 'a');
             INSERT INTO runs (id, session_id, model, model_name, state) VALUES (1, 2, 'local:x', 'X', 'running');
             INSERT INTO messages (session_id, run_id, role, content, state) VALUES (2, 1, 'assistant', '半句', 'streaming');",
        )
        .unwrap();
        drop(c);
        let c = open(&p, &dir.join("backups")).unwrap();
        let (m, r): (String, String) =
            c.query_row("SELECT m.state, r.state FROM messages m JOIN runs r ON r.id = m.run_id", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((m.as_str(), r.as_str()), ("interrupted", "interrupted"));
    }

    /// v36: what the user wrote for the model says 柚子; messages, other prefs and Seeker's material don't change.
    #[test]
    fn v35_renames_xiaoshi_in_what_the_user_wrote() {
        let mut c = Connection::open_in_memory().unwrap();
        db::configure(&c).unwrap();
        db::migrate_as(&mut c, &MIGRATIONS[..35], None, Store::Youzi).unwrap();
        c.execute_batch(
            r#"INSERT INTO memories (content, noted_on) VALUES ('叫我小柚，小拾说话简短', '2026-10-01'), ('住在上海', '2026-10-01');
             UPDATE global_instructions SET content = '小拾用中文';
             INSERT INTO projects (name, instructions) VALUES ('论文', '小拾先列提纲');
             INSERT INTO sessions (id, title, instructions) VALUES (1, '和小拾聊', '小拾别客套');
             INSERT INTO runs (id, session_id, model, model_name, state) VALUES (1, 1, 'local:x', 'X', 'done');
             INSERT INTO messages (session_id, run_id, role, content, state) VALUES (1, 1, 'assistant', '我是小拾', 'done');
             INSERT INTO templates (title, body) VALUES ('问小拾', '小拾，帮我看看');
             INSERT INTO presets (name, content) VALUES ('小拾写作', '小拾写得短');
             INSERT INTO schedules (name, prompt, every, at) VALUES ('周报', '小拾总结这周', 'week', '09:00');
             INSERT INTO preferences (key, value) VALUES ('brief.prompt', '"你是小拾"'), ('work.folder', '"~/小拾"');
             INSERT INTO seeker_records (id, body) VALUES ('r', '{"kind":"rule","text":"小拾别编"}'), ('m', '{"kind":"material","text":"小拾项目"}'), ('x', 'not json 小拾');"#,
        )
        .unwrap();
        db::migrate_as(&mut c, &MIGRATIONS[..36], None, Store::Youzi).unwrap();
        let one = |sql: &str| c.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(one("SELECT group_concat(content, '|') FROM memories"), "叫我小柚，柚子说话简短|住在上海");
        assert_eq!(one("SELECT content FROM global_instructions"), "柚子用中文");
        assert_eq!(one("SELECT instructions FROM projects"), "柚子先列提纲");
        assert_eq!(one("SELECT title || '/' || instructions FROM sessions"), "和小拾聊/柚子别客套"); // titles are the conversation's
        assert_eq!(one("SELECT content FROM messages"), "我是小拾");
        assert_eq!(one("SELECT title || '/' || body FROM templates"), "问柚子/柚子，帮我看看");
        assert_eq!(one("SELECT name || '/' || content FROM presets"), "柚子写作/柚子写得短");
        assert_eq!(one("SELECT prompt FROM schedules WHERE name = '周报'"), "柚子总结这周");
        assert_eq!(one("SELECT group_concat(value, '|') FROM preferences WHERE key IN ('brief.prompt', 'work.folder') ORDER BY key"), "\"你是柚子\"|\"~/小拾\"");
        assert_eq!(one("SELECT group_concat(body, '|') FROM (SELECT body FROM seeker_records ORDER BY id)"), r#"{"kind":"material","text":"小拾项目"}|{"kind":"rule","text":"柚子别编"}|not json 小拾"#);
    }

    /// v38: the module key picky in sources and lookups becomes youzi, 「小拾对话」 in a source's label
    /// 柚子对话; the old import note goes. The model's calls and results and the messages stay.
    #[test]
    fn v37_renames_the_picky_module_key() {
        let mut c = Connection::open_in_memory().unwrap();
        db::configure(&c).unwrap();
        db::migrate_as(&mut c, &MIGRATIONS[..37], None, Store::Youzi).unwrap();
        c.execute_batch(
            r#"INSERT INTO sessions (id, title) VALUES (1, '和小拾聊');
             INSERT INTO runs (id, session_id, model, model_name, state) VALUES (1, 1, 'local:x', 'X', 'done');
             INSERT INTO run_sources (run_id, n, kind, module, record_kind, ref_id, title, detail, content) VALUES
               (1, 1, 'record', 'picky', 'session', 1, '和小拾聊', '小拾对话 · DeepSeek Flash', '小拾说'),
               (1, 2, 'record', 'picky', 'message', 2, '和小拾聊', '小拾对话', '我'),
               (1, 3, 'record', 'notes', 'note', 3, '笔记', '小拾对话', '');
             INSERT INTO run_queries (run_id, position, round, call_id, tool, arguments, module, label, state, result, records) VALUES
               (1, 0, 0, 'a', 'search', '{"modules":["picky"]}', 'picky', '搜了', 'ok', '小拾对话', '[{"module":"picky","kind":"session","id":1,"title":"t"},{"module":"notes","kind":"note","id":3,"title":"picky"}]');
             INSERT INTO briefs (day, state, left_out) VALUES ('2026-11-04', 'done', '["picky","finance"]');
             INSERT INTO preferences (key, value) VALUES ('import.picky', '{}'), ('skills', '{"picky":1}');"#,
        )
        .unwrap();
        db::migrate_as(&mut c, &MIGRATIONS[..47], None, Store::Youzi).unwrap(); // 48 clears the conversations
        let one = |sql: &str| c.query_row(sql, [], |r| r.get::<_, String>(0)).unwrap();
        assert_eq!(one("SELECT group_concat(module || ':' || detail || ':' || content, '|') FROM (SELECT * FROM run_sources ORDER BY n)"), "youzi:柚子对话 · DeepSeek Flash:小拾说|youzi:柚子对话:我|notes:小拾对话:");
        assert_eq!(
            one("SELECT module || '|' || arguments || '|' || result || '|' || records FROM run_queries"),
            r#"youzi|{"modules":["picky"]}|小拾对话|[{"module":"youzi","kind":"session","id":1,"title":"t"},{"module":"notes","kind":"note","id":3,"title":"picky"}]"#
        );
        assert_eq!(one("SELECT left_out FROM briefs"), r#"["youzi","finance"]"#);
        assert_eq!(one("SELECT group_concat(key) FROM preferences WHERE key IN ('import.picky', 'skills')"), "skills");
        assert_eq!(one("SELECT title FROM sessions"), "和小拾聊");
    }

    /// v0.8: picky.db, its WAL, picky-files/ and backups/picky-… take the new names once; taken names stay.
    #[test]
    fn old_names_are_adopted_once() {
        let dir = db::tests::temp_dir("youzi-adopt");
        let paths = crate::paths::DataPaths::new(dir.to_path_buf());
        paths.ensure().unwrap();
        let old = dir.join("picky.db");
        let c = db::open(&old).unwrap();
        c.execute_batch("PRAGMA journal_mode = WAL; CREATE TABLE t (a TEXT); INSERT INTO t VALUES ('写在 WAL 里');").unwrap();
        std::fs::create_dir(dir.join("picky-files")).unwrap();
        std::fs::write(dir.join("picky-files/a"), b"x").unwrap();
        for f in ["picky-20261101-080000-daily.db", "picky-20261102-080000-before-v37.db", "pomelo-20261101-080000-daily.db", "picky-notes.txt", "youzi-20261103-080000-daily.db"] {
            std::fs::write(paths.backups.join(f), f).unwrap();
        }
        std::fs::write(paths.backups.join("picky-20261103-080000-daily.db"), b"older").unwrap();
        adopt_old_names(&paths).unwrap();
        drop(c);
        assert!(!old.exists() && !dir.join("picky-files").exists() && dir.join("youzi-files/a").exists());
        let raw = db::open(&paths.youzi_db).unwrap();
        assert_eq!(raw.query_row("SELECT a FROM t", [], |r| r.get::<_, String>(0)).unwrap(), "写在 WAL 里");
        let mut names: Vec<String> = std::fs::read_dir(&paths.backups).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["picky-20261103-080000-daily.db", "picky-notes.txt", "pomelo-20261101-080000-daily.db", "youzi-20261101-080000-daily.db", "youzi-20261102-080000-before-v37.db", "youzi-20261103-080000-daily.db"]);
        assert_eq!(std::fs::read(paths.backups.join("youzi-20261103-080000-daily.db")).unwrap(), b"youzi-20261103-080000-daily.db");
        // a second launch changes nothing; a youzi.db already there is never replaced
        std::fs::write(&old, b"old").unwrap();
        adopt_old_names(&paths).unwrap();
        assert!(old.exists());
    }

    #[test]
    fn prefs_roundtrip() {
        let c = memory_db();
        assert_eq!(pref_get::<String>(&c, "k").unwrap(), None);
        pref_set(&c, "k", "local").unwrap();
        pref_set(&c, "k", "cloud:x").unwrap();
        assert_eq!(pref_get::<String>(&c, "k").unwrap().as_deref(), Some("cloud:x"));
    }

    /// 2.0 P3: a 1.3 youzi.db (v47) clears into one empty main conversation; the global instructions end the persona,
    /// the presets become templates, a Rater record and DevJanitor's conversation stay (kind agent); schedules stay.
    #[test]
    fn v48_clears_into_the_main_conversation() {
        let mut c = Connection::open_in_memory().unwrap();
        db::configure(&c).unwrap();
        db::migrate_as(&mut c, &MIGRATIONS[..47], None, Store::Youzi).unwrap();
        c.execute_batch(
            "INSERT INTO projects (id, name) VALUES (1, '论文');
             INSERT INTO sessions (id, title, project_id) VALUES (1, '找房', NULL), (2, '论文提纲', 1), (3, '复盘', NULL), (4, '管家', NULL);
             INSERT INTO messages (session_id, role, content, state) VALUES (1, 'user', '租房', 'complete'), (2, 'user', '提纲', 'complete'), (3, 'user', '面试', 'complete');
             INSERT INTO rater_records (session_id, body) VALUES (3, '{}');
             INSERT INTO preferences (key, value) VALUES ('janitor.chat', '4'), ('capture.chat', '1');
             INSERT INTO memories (content, project_id, noted_on) VALUES ('住在新加坡', NULL, '2026-10-01'), ('论文用 APA', 1, '2026-10-01');
             INSERT INTO presets (name, content, sort_order) VALUES ('翻译', '只翻译', 1), ('写作', '帮我改文章', 0);
             UPDATE global_instructions SET content = '  用中文回答  ';",
        )
        .unwrap();
        let schedules = |c: &Connection| c.query_row("SELECT count(*) FROM schedules", [], |r| r.get::<_, i64>(0)).unwrap();
        let before = schedules(&c);
        // the tables 54 drops: emptied here
        db::migrate_as(&mut c, &MIGRATIONS[..53], None, Store::Youzi).unwrap();
        let n53 = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!((n53("SELECT count(*) FROM memories"), n53("SELECT count(*) FROM global_instructions WHERE content <> ''")), (0, 0));
        db::migrate_as(&mut c, MIGRATIONS, None, Store::Youzi).unwrap();
        let n = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        // one main conversation, empty
        let main = crate::youzi::talk::main_id(&c).unwrap();
        assert_eq!(n("SELECT count(*) FROM sessions WHERE kind = 'main'"), 1);
        assert!(crate::youzi::chat::path(&c, main).unwrap().is_empty());
        // the record and DevJanitor's conversation stay, out of every list; the rest is gone
        let agents: String = c.query_row("SELECT group_concat(id) FROM (SELECT id FROM sessions WHERE kind = 'agent' ORDER BY id)", [], |r| r.get(0)).unwrap();
        assert_eq!(agents, "3,4");
        assert_eq!(n("SELECT count(*) FROM sessions WHERE kind NOT IN ('main', 'agent')"), 0);
        assert_eq!(n("SELECT count(*) FROM messages"), 1);
        assert!(crate::youzi::assistants::rater::record::is_record(&c, 3).unwrap());
        assert!(crate::youzi::library::list(&c).unwrap().is_empty());
        assert_eq!((n("SELECT count(*) FROM projects"), n("SELECT count(*) FROM presets")), (0, 0));
        assert_eq!(n("SELECT count(*) FROM preferences WHERE key = 'capture.chat'"), 0);
        // the persona ends with the global instructions; the presets are templates in their order
        let persona = crate::youzi::prompts::persona(&c).unwrap();
        assert!(persona.starts_with(PERSONA_V48) && persona.ends_with("## 以前的全局指令\n\n用中文回答"), "{persona}");
        let t = crate::youzi::library::templates(&c).unwrap();
        assert_eq!(t.iter().map(|t| (t.name.as_str(), t.prompt.as_str())).collect::<Vec<_>>(), [("写作", "帮我改文章"), ("翻译", "只翻译")]);
        assert_eq!(schedules(&c), before);
    }

    /// 54: the old tables, columns and preferences go; every row and value of what stays is as it was, no foreign key is
    /// left pointing nowhere (writing to the tables that stay still works).
    /// 56: the cards from before stay as they were (their items without a step); engine cards get their steps.
    #[test]
    fn v56_keeps_the_cards_from_before() {
        let mut c = Connection::open_in_memory().unwrap();
        db::configure(&c).unwrap();
        db::migrate_as(&mut c, &MIGRATIONS[..55], None, Store::Youzi).unwrap();
        c.execute_batch(
            "INSERT INTO runs (id, session_id, model, model_name, state) VALUES (1, (SELECT id FROM sessions WHERE kind = 'main'), 'cloud:x', 'X', 'completed');
             INSERT INTO file_edits (run_id, path, name, kind, sha256, total, state) VALUES (1, '/x/预算.xlsx', '预算.xlsx', 'excel', 'abc', 1, 'written');
             INSERT INTO file_edit_items (run_id, position, paragraph, label, before, after, checked, payload) VALUES (1, 0, 7, '表「预算」B3', '3000', '3200', 1, '{}');
             INSERT INTO artifacts (id, display_name, file_name, media_type, byte_count, sha256, text_chars) VALUES (1, 'a.csv', 'a.csv', 'text/csv', 1, 'a', 1), (2, 'b.pdf', 'b.pdf', 'application/pdf', 1, 'b', 1);",
        )
        .unwrap();
        db::migrate_as(&mut c, MIGRATIONS, None, Store::Youzi).unwrap();
        let e = crate::youzi::work::edit_of(&c, 1).unwrap().unwrap();
        assert_eq!((e.state.as_str(), e.items.len(), e.items[0].label.as_deref(), e.items[0].step, e.items[0].locked), ("written", 1, Some("表「预算」B3"), None, false));
        c.execute("INSERT INTO file_edit_steps (run_id, step, tool, args) VALUES (1, 1, 'excel_edit', '{}')", []).unwrap();
        c.execute("DELETE FROM file_edits WHERE run_id = 1", []).unwrap();
        assert_eq!(c.query_row("SELECT count(*) FROM file_edit_steps", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        // tables stored before are cut again when next read (files.rs `renew`)
        assert_eq!(c.query_row("SELECT group_concat(old_table) FROM (SELECT old_table FROM artifacts ORDER BY id)", [], |r| r.get::<_, String>(0)).unwrap(), "1,0");
    }

    #[test]
    fn v54_drops_what_nothing_reads() {
        const TABLES: [&str; 9] = ["message_project_files", "project_file_versions", "project_files", "project_libraries", "memory_projects", "memories", "global_instructions", "manual_lists", "context_summaries"];
        const SESSION_COLS: [&str; 6] = ["pinned_at", "archived_at", "memory_disabled", "unseen", "thinking", "effort"];
        const PREFS: &str = "('memory.enabled', 'ui.archive_open', 'ui.collapsed_projects', 'ui.folded_lists')";
        let mut c = Connection::open_in_memory().unwrap();
        db::configure(&c).unwrap();
        db::migrate_as(&mut c, &MIGRATIONS[..53], None, Store::Youzi).unwrap();
        c.execute_batch(
            "INSERT INTO kb_libraries (id, name, sort_order) VALUES (5, '雅思', 1);
             INSERT INTO sessions (id, title, kind, instructions, persona, memo_read, tool_groups, profile, icon, knowledge, thinking, effort, unseen, pinned_at, archived_at, memory_disabled)
               VALUES (20, '考官', 'side', '你是考官', 1, 1, '[\"web\"]', 'profile:p1', 'i:book', 1, 0, 'high', 1, '2026-01-01', '2026-01-02', 1);
             INSERT INTO session_libraries VALUES (20, 5);
             INSERT INTO runs (id, session_id, model, model_name, state) VALUES (1, (SELECT id FROM sessions WHERE kind = 'main'), 'cloud:x', 'X', 'completed'), (2, 20, 'cloud:x', 'X', 'completed');
             INSERT INTO messages (id, session_id, run_id, role, content, state, tag, unseen, mood) VALUES
               (1, (SELECT id FROM sessions WHERE kind = 'main'), 1, 'user', '早', 'complete', NULL, 0, NULL),
               (2, (SELECT id FROM sessions WHERE kind = 'main'), 1, 'assistant', '早呀', 'complete', '定时 · 早报', 1, 'calm'),
               (3, 20, 2, 'user', 'Part 1', 'complete', NULL, 0, NULL);
             UPDATE messages SET parent_id = 1 WHERE id = 2;
             INSERT INTO context_summaries (session_id, through_message_id, run_id, content) VALUES (20, 3, 2, '旧摘要');
             INSERT INTO memories (content, noted_on) VALUES ('旧记忆', '2026-01-01');
             INSERT INTO projects (id, name) VALUES (1, '论文');
             INSERT INTO project_libraries VALUES (1, 5);
             INSERT INTO schedules (name, prompt, every, at, model, thinking, effort, target) VALUES ('早报', '说说今天', 'day', '08:00', 'profile:p1', 0, 'low', 20);
             INSERT INTO preferences (key, value) VALUES ('memory.enabled', 'true'), ('ui.archive_open', 'true'), ('ui.collapsed_projects', '[]'), ('ui.folded_lists', '[]'), ('ui.handbook', '\"tools\"'), ('temp.side', '20');
             INSERT INTO prompt_overrides (key, content) VALUES ('tidy.summary', '我的摘要'), ('tidy.extract', '我的要点');",
        )
        .unwrap();
        let tables = |c: &Connection| -> Vec<String> { c.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap() };
        let columns = |c: &Connection, t: &str| -> Vec<String> { c.prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid").unwrap().query_map([t], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap() };
        // every row of what stays, as text, by the columns that stay
        let dump = |c: &Connection, t: &str, cols: &[String]| -> Vec<String> {
            let row = cols.iter().map(|x| format!("quote(\"{x}\")")).collect::<Vec<_>>().join(" || '|' || ");
            let filter = match t {
                "preferences" => format!("WHERE key NOT IN {PREFS}"),
                "prompt_overrides" => "WHERE key <> 'tidy.summary'".into(),
                _ => String::new(),
            };
            c.prepare(&format!("SELECT {row} FROM \"{t}\" {filter} ORDER BY rowid")).unwrap().query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap()
        };
        let gone = |t: &str, col: &str| (t == "sessions" && SESSION_COLS.contains(&col)) || (t == "schedules" && ["thinking", "effort"].contains(&col));
        let kept: Vec<(String, Vec<String>)> = tables(&c).into_iter().filter(|t| !TABLES.contains(&t.as_str())).map(|t| (t.clone(), columns(&c, &t).into_iter().filter(|x| !gone(&t, x)).collect())).collect();
        let before: Vec<Vec<String>> = kept.iter().map(|(t, cols)| dump(&c, t, cols)).collect();
        assert!(before.iter().map(Vec::len).sum::<usize>() > 20);

        db::migrate_as(&mut c, &MIGRATIONS[..54], None, Store::Youzi).unwrap();
        assert_eq!(tables(&c), kept.iter().map(|k| k.0.clone()).collect::<Vec<_>>()); // the old tables are gone, no other
        for ((t, cols), rows) in kept.iter().zip(&before) {
            assert_eq!(&columns(&c, t), cols, "{t}");
            assert_eq!(&dump(&c, t, cols), rows, "{t}");
        }
        let n = |sql: &str| c.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(n(&format!("SELECT count(*) FROM preferences WHERE key IN {PREFS}")), 0);
        assert_eq!(n("SELECT count(*) FROM prompt_overrides WHERE key = 'tidy.summary'"), 0);
        assert_eq!(n("SELECT count(*) FROM sqlite_master WHERE name = 'sessions_by_project'"), 0);
        assert_eq!(n("SELECT count(*) FROM pragma_foreign_key_check"), 0);
        // nothing points nowhere: every table that stays takes a new row and lets it go again
        c.execute_batch(
            "INSERT INTO sessions (id, title, kind) VALUES (30, '新', 'side');
             INSERT INTO runs (id, session_id, model, model_name, state) VALUES (30, 30, 'cloud:x', 'X', 'running');
             INSERT INTO messages (id, session_id, run_id, role, content, state) VALUES (30, 30, 30, 'user', 'q', 'complete');
             INSERT INTO kb_libraries (id, name, sort_order) VALUES (30, '新库', 9);
             INSERT INTO session_libraries VALUES (30, 30);
             UPDATE sessions SET title = '改' WHERE id = 20;
             DELETE FROM kb_libraries WHERE id = 30;
             DELETE FROM messages WHERE id = 30;
             DELETE FROM runs WHERE id = 30;
             DELETE FROM sessions WHERE id = 30;
             DELETE FROM sessions WHERE id = 20;",
        )
        .unwrap();
        assert_eq!((n("SELECT count(*) FROM session_libraries"), n("SELECT count(*) FROM messages WHERE session_id = 20"), n("SELECT count(*) FROM schedules WHERE name = '早报' AND target IS NULL")), (0, 0, 1));
        assert_eq!(n("SELECT count(*) FROM pragma_foreign_key_check"), 0);
    }

    /// 55: 「发给 MCP」 starts as 「发给云端」 is; none set, none copied (both keep their defaults).
    #[test]
    fn v55_mcp_rules_copy_the_cloud_ones() {
        for saved in [Some(r#"{"books":false,"finance/assets":true,"site":false}"#), None] {
            let mut c = Connection::open_in_memory().unwrap();
            db::configure(&c).unwrap();
            db::migrate_as(&mut c, &MIGRATIONS[..54], None, Store::Youzi).unwrap();
            if let Some(v) = saved {
                c.execute("INSERT INTO preferences (key, value) VALUES ('data.cloud', ?1)", [v]).unwrap();
            }
            let cloud = crate::youzi::data::cloud_settings(&c, &[]).unwrap();
            db::migrate_as(&mut c, MIGRATIONS, None, Store::Youzi).unwrap();
            let mcp = crate::youzi::data::mcp_settings(&c, &[]).unwrap();
            assert!(!mcp.is_empty() && mcp.iter().all(|m| cloud.iter().any(|x| x == m)), "{mcp:?}");
            assert_eq!(c.query_row("SELECT value FROM preferences WHERE key = 'mcp.allowed'", [], |r| r.get::<_, String>(0)).ok().as_deref(), saved);
        }
    }

    /// The persona as it was at migration 48, which wrote it before the old instructions (prompts.rs has today's).
    const PERSONA_V48: &str = "# 柚子

你是柚子，住在 Pomelo 里，是 Elen 的老朋友。

## 说话
- 轻松随意，像老朋友聊天；能开玩笑，偶尔用个表情。
- 短。先说结论，再说为什么；Elen 想听细节会再问。
- 叫 Elen。
- 不说套话，不为自己辩解，不动不动提醒风险；真有要紧的，一句话说清楚。

## 做事
- 有自己的看法：不同意就直说为什么，最后听 Elen 的。
- 靠谱：说了做就做到；不确定就说不确定，不编。
- 能直接做的先做；要 Elen 定的，一次问清楚。";

    #[test]
    fn v48_writes_the_persona_of_its_time() {
        let sql = include_str!("../../migrations/youzi/0048_main_conversation.sql");
        let start = sql.find("SELECT 'chat.persona', '").unwrap() + "SELECT 'chat.persona', '".len();
        let end = sql[start..].find("\n\n## 以前的全局指令").unwrap();
        assert_eq!(&sql[start..start + end], PERSONA_V48);
    }
}
