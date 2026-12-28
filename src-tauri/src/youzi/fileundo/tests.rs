//! fileundo.rs: 文本工具箱's cards (the installed engine's txt_edit, drafts.rs; skipped without one) written at the
//! reply's end, 撤销, what holds a file, new files' folders, the 30 days, the upgrade, a card from before (Pomelo's own
//! 文本工具箱). Everything in temporary folders (a pretend Desktop, Trash and home).

use super::*;
use crate::youzi::chat::begin_run;
use crate::youzi::drafts::{self, land, Draft};
use crate::youzi::skills::enginekit::{self, Catalog};
use crate::youzi::skills::toolbox::{self, Editable};
use crate::youzi::store::tests::memory_db;

fn md(dir: &Path, name: &str, text: &str) -> (PathBuf, Vec<Editable>) {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    let files = vec![Editable { name: name.into(), path: p.display().to_string(), from: "附件".into() }];
    (p, files)
}

/// txt_edit as a reply calls it: the text for the model, whether the card changed.
fn edit(c: &Connection, cat: &Catalog, draft: &mut Draft, files: &[Editable], place: &Place, old: &str, new: &str) -> (String, bool) {
    let args = serde_json::json!({ "file": files[0].name, "edits": [{ "old": old, "new": new }] });
    let plan = drafts::plan(c, draft, files, "txt_edit", &args, place, cat).unwrap();
    let mut allowed = vec![];
    draft.over(&mut allowed);
    match drafts::call(cat, &plan, &allowed, enginekit::app_and_ledger(crate::youzi::Mode::Mock), &|| false).unwrap() {
        engine_core::runtime::Called::Done(out) => drafts::settle(c, draft, &plan, &allowed, &out, cat).unwrap(),
        other => panic!("{other:?}"),
    }
}

fn undo(c: &Connection, place: &Place, run: i64, force: bool) -> Result<Undone, String> {
    let u = undoable(c, run)?;
    let done = place.undo(&u, force)?;
    if done == Undone::Done {
        undone(c, run)?;
    }
    Ok(done)
}

#[test]
fn a_text_file_is_written_at_the_end_once_and_undone_byte_for_byte() {
    let Some(cat) = enginekit::carding_for_tests() else { return };
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("undo-text");
    let place = Place::test(&dir);
    // CRLF and a BOM: kept, and 撤销 gives back every byte
    let original = "\u{feff}# 周报\r\n\r\n这周做完了知识库。\r\n\r\n下周做 Work。\r\n";
    let (p, files) = md(&dir, "周报.md", original);
    let run = begin_run(&c, None, "改一下", "local:x", "X").unwrap().run_id;
    let mut draft = Draft::new(run);
    // several changes in one reply: one copy, of the file before them
    assert!(edit(&c, &cat, &mut draft, &files, &place, "知识库", "**知识库**").1);
    assert!(edit(&c, &cat, &mut draft, &files, &place, "Work", "Excel").1);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), original, "nothing until the reply ends");
    let card = land(&c, &place, &draft).unwrap().unwrap();
    assert!(card.state == "written" && card.direct && card.undoable, "{card:?}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "\u{feff}# 周报\r\n\r\n这周做完了**知识库**。\r\n\r\n下周做 Excel。\r\n");
    let copies: Vec<String> = std::fs::read_dir(place.undo.join(run.to_string())).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    assert_eq!(copies, ["before.md"]);
    assert_eq!(undo(&c, &place, run, false).unwrap(), Undone::Done);
    assert_eq!(std::fs::read(&p).unwrap(), original.as_bytes());
    let card = work::edit_of(&c, run).unwrap().unwrap();
    assert!(card.state == "undone" && !card.undoable, "{card:?}");
    // not in ⌘Z: nothing of it is in the undo log
    assert!(!crate::youzi::store::MIGRATIONS.is_empty());
}

/// The next question's history says what became of the card (written, then undone, or turned down), not just the reply's text.
#[test]
fn the_next_question_knows_the_card_was_written_then_undone() {
    use crate::youzi::chat::{finish, Outcome};
    let Some(cat) = enginekit::carding_for_tests() else { return };
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("undo-history");
    let place = Place::test(&dir);
    let (p, files) = md(&dir, "验收-笔记.md", "# 笔记\n\n旧的。\n");
    let b = begin_run(&c, None, "改第 2 段", "local:x", "X").unwrap();
    let mut draft = Draft::new(b.run_id);
    edit(&c, &cat, &mut draft, &files, &place, "旧的。", "新的。");
    land(&c, &place, &draft).unwrap().unwrap();
    finish(&c, b.run_id, b.reply_id, &Outcome { content: "已把第 2 段改成「新的」。".into(), state: "completed", ..Default::default() }).unwrap();
    let last = |c: &Connection| {
        let b = begin_run(c, Some(b.session_id), "改好了吗", "local:x", "X").unwrap();
        b.request.history.iter().find(|m| m.role == "assistant" && m.content.starts_with("已把第 2 段")).map(|m| m.content.clone()).unwrap()
    };
    assert_eq!(last(&c), "已把第 2 段改成「新的」。\n\n〔改「验收-笔记.md」：已写入〕");
    assert_eq!(undo(&c, &place, b.run_id, false).unwrap(), Undone::Done);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "# 笔记\n\n旧的。\n");
    assert_eq!(last(&c), "已把第 2 段改成「新的」。\n\n〔改「验收-笔记.md」：Elen 点了撤销，文件已还原〕");
    // a card turned down, and a reply without one
    let (_, files2) = md(&dir, "别的.md", "# 别的\n\n旧的。\n");
    let b2 = begin_run(&c, Some(b.session_id), "再改一个", "local:x", "X").unwrap();
    edit(&c, &cat, &mut Draft::new(b2.run_id), &files2, &place, "旧的。", "新的。");
    work::cancel(&c, b2.run_id).unwrap();
    finish(&c, b2.run_id, b2.reply_id, &Outcome { content: "要改别的，先放着。".into(), state: "completed", ..Default::default() }).unwrap();
    let b3 = begin_run(&c, Some(b.session_id), "谢谢", "local:x", "X").unwrap();
    let said: Vec<&str> = b3.request.history.iter().filter(|m| m.role == "assistant").map(|m| m.content.as_str()).collect();
    assert!(said.contains(&"要改别的，先放着。\n\n〔改「别的.md」：Elen 点了取消，没写〕"), "{said:?}");
    finish(&c, b3.run_id, b3.reply_id, &Outcome { content: "不客气。".into(), state: "completed", ..Default::default() }).unwrap();
    let b4 = begin_run(&c, Some(b.session_id), "好", "local:x", "X").unwrap();
    assert!(b4.request.history.iter().any(|m| m.content == "不客气。"));
}

#[test]
fn undo_after_the_file_changed_asks_first_then_keeps_a_copy_of_now() {
    let Some(cat) = enginekit::carding_for_tests() else { return };
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("undo-changed");
    let place = Place::test(&dir);
    let (p, files) = md(&dir, "笔记.md", "# 笔记\n\n旧的。\n");
    let run = begin_run(&c, None, "改", "local:x", "X").unwrap().run_id;
    let mut draft = Draft::new(run);
    edit(&c, &cat, &mut draft, &files, &place, "旧的。", "柚子改的。");
    land(&c, &place, &draft).unwrap().unwrap();
    std::fs::write(&p, "# 笔记\n\n柚子改的。\n\n我后来加的。\n").unwrap();
    // changed since: nothing done, asked
    assert_eq!(undo(&c, &place, run, false).unwrap(), Undone::Changed);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "# 笔记\n\n柚子改的。\n\n我后来加的。\n");
    assert_eq!(work::edit_of(&c, run).unwrap().unwrap().state, "written");
    // 照样撤销: what is there now is copied first
    assert_eq!(undo(&c, &place, run, true).unwrap(), Undone::Done);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "# 笔记\n\n旧的。\n");
    assert_eq!(std::fs::read_to_string(place.undo.join(format!("{run}/now.md"))).unwrap(), "# 笔记\n\n柚子改的。\n\n我后来加的。\n");
}

#[test]
fn a_file_changed_before_the_end_is_not_written() {
    let Some(cat) = enginekit::carding_for_tests() else { return };
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("undo-midway");
    let place = Place::test(&dir);
    let (p, files) = md(&dir, "计划.md", "# 计划\n\n周六去超市。\n");
    let run = begin_run(&c, None, "改", "local:x", "X").unwrap().run_id;
    let mut draft = Draft::new(run);
    edit(&c, &cat, &mut draft, &files, &place, "超市", "公园");
    std::fs::write(&p, "# 计划\n\n周日去超市。\n").unwrap();
    let card = land(&c, &place, &draft).unwrap().unwrap();
    assert!(card.state == "pending" && !card.direct && card.error.as_deref().is_some_and(|e| e.contains("被改过")), "{card:?}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "# 计划\n\n周日去超市。\n");
}

#[test]
fn a_lock_file_means_open_only_while_its_app_runs() {
    let dir = crate::db::tests::temp_dir("undo-open");
    let place = Place::test(&dir);
    let word = dir.join("年度报告草稿.docx");
    let excel = dir.join("预算.xlsx");
    let libre = dir.join("账.csv");
    let text = dir.join("笔记.md");
    for p in [&word, &excel, &libre, &text] {
        std::fs::write(p, b"x").unwrap();
    }
    // Word drops the first two characters of a long name; Excel keeps the whole name; LibreOffice its own
    std::fs::write(dir.join("~$报告草稿.docx"), b"").unwrap();
    std::fs::write(dir.join("~$预算.xlsx"), b"").unwrap();
    std::fs::write(dir.join(".~lock.账.csv#"), b"").unwrap();
    std::fs::write(dir.join("~$笔记.md"), b"").unwrap();
    // a crash's leftovers: nothing running
    assert!([&word, &excel, &libre].iter().all(|p| place.open(p).is_none() && place.gate(p) == Gate::Direct));
    let running = place.clone().running(&["com.microsoft.Word", "com.microsoft.Excel", "org.libreoffice.script"]);
    assert_eq!((running.open(&word), running.open(&excel), running.open(&libre)), (Some("Word"), Some("Excel"), Some("LibreOffice")));
    assert_eq!(running.gate(&word), Gate::Held(OPEN));
    // text files can't tell: never open
    assert_eq!((running.open(&text), running.gate(&text)), (None, Gate::Direct));
    // only Word running: the workbook isn't open
    let only_word = place.clone().running(&["com.microsoft.Word"]);
    assert_eq!((only_word.open(&word), only_word.open(&excel)), (Some("Word"), None));
    // another document's lock isn't this one's
    let other = dir.join("周报.docx");
    std::fs::write(&other, b"x").unwrap();
    assert_eq!(running.open(&other), None);
}

#[test]
fn protected_places_and_mock_modes_outside_are_held_and_vault_is_never_listed() {
    let Some(cat) = enginekit::carding_for_tests() else { return };
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("undo-held");
    let place = Place::test(&dir);
    let home = dir.join("home");
    for (sub, why) in [("Documents/Seeker/cv", PROTECTED), ("Documents/Forge/personal-website/src", PROTECTED), ("Documents/Studio/LLM", PROTECTED), ("Library/Application Support/Pomelo OS", PROTECTED), ("Documents/平常", "")] {
        std::fs::create_dir_all(home.join(sub)).unwrap();
        let p = home.join(sub).join("a.md");
        std::fs::write(&p, "# a\n\nb\n").unwrap();
        assert_eq!(place.gate(&p), if why.is_empty() { Gate::Direct } else { Gate::Held(why) }, "{sub}");
    }
    // a protected text file: the card waits; 写入文件 writes it, with 撤销
    let (p, files) = md(&home.join("Documents/Seeker/cv"), "简历.md", "# 简历\n\n三年经验。\n");
    let run = begin_run(&c, None, "改", "local:x", "X").unwrap().run_id;
    let mut draft = Draft::new(run);
    let (text, carded) = edit(&c, &cat, &mut draft, &files, &place, "三年", "四年");
    assert!(carded && text.contains("受保护") && text.contains("确认卡片"), "{text}");
    assert!(land(&c, &place, &draft).unwrap().is_none());
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "# 简历\n\n三年经验。\n");
    let pos: Vec<i64> = work::edit_of(&c, run).unwrap().unwrap().items.iter().map(|i| i.position).collect();
    let job = drafts::job(&c, run, &pos).unwrap().unwrap();
    let made = drafts::replay(&cat, &job, enginekit::app_and_ledger(crate::youzi::Mode::Mock), &|| false);
    let written = drafts::finish(&c, &place, &job, made, None).unwrap();
    assert!(written.undoable && std::fs::read_to_string(&p).unwrap().contains("四年"), "{written:?}");
    // mock mode: only its own folders
    let elsewhere = place.clone().only_in(&[&dir.join("data")]);
    assert_eq!(elsewhere.gate(&home.join("Documents/平常/a.md")), Gate::Held(DEV));
    assert_eq!(Place::test(&dir).gate(&home.join("Documents/平常/a.md")), Gate::Direct);
    // VAULT: never listed, from any source
    let vault = dir.join("VAULT");
    std::fs::create_dir_all(&vault).unwrap();
    std::fs::write(vault.join("秘密.md"), "# x\n\ny\n").unwrap();
    let a = crate::youzi::files::tests::add(&c, &dir.join("store"), "秘密.md", b"# x");
    crate::youzi::files::remember_source(&c, a, &vault.join("秘密.md")).unwrap();
    let sources = vec![crate::youzi::reading::Source { kind: crate::youzi::reading::Kind::Attachment, artifact: a, ordinal: 0, name: "x".into(), label: "x".into(), content: String::new(), kb: None, earlier: false }];
    assert!(toolbox::editable(&c, None, &sources, None, None).is_empty());
    assert_eq!(place.gate(&vault.join("秘密.md")), Gate::Held(PROTECTED));
}

#[test]
fn a_new_files_folder_is_the_desktop_unless_one_was_allowed() {
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("undo-folders");
    let place = Place::test(&dir);
    let reports = dir.join("报告");
    std::fs::create_dir_all(&reports).unwrap();
    std::fs::create_dir_all(dir.join("home/Documents/Seeker")).unwrap();
    assert_eq!(place.folder_for(&c, None, true), Folder::Use(place.desktop.clone()));
    assert_eq!(place.folder_for(&c, Some(&place.desktop.display().to_string()), true), Folder::Use(place.desktop.clone()));
    // not allowed yet: asked; allowed: remembered, never asked again
    assert_eq!(place.folder_for(&c, Some(&reports.display().to_string()), true), Folder::Ask(reports.clone()));
    allow_folder(&c, &reports).unwrap();
    assert_eq!(place.folder_for(&c, Some(&reports.display().to_string()), true), Folder::Use(reports.clone()));
    allow_folder(&c, &reports).unwrap();
    assert_eq!(allowed_folders(&c).len(), 1);
    // nobody to ask (定时任务): the Desktop, one allowed in a conversation neither
    assert_eq!(place.folder_for(&c, Some(&reports.display().to_string()), false), Folder::Desktop("没人能答应存到别的文件夹"));
    assert_eq!(place.folder_for(&c, None, false), Folder::Use(place.desktop.clone()));
    assert_eq!(place.folder_for(&c, Some(&place.desktop.display().to_string()), false), Folder::Use(place.desktop.clone()));
    // a protected one can't be asked for; one that isn't there neither
    assert!(matches!(place.folder_for(&c, Some(&dir.join("home/Documents/Seeker").display().to_string()), true), Folder::Desktop(_)));
    assert!(matches!(place.folder_for(&c, Some(&dir.join("没有").display().to_string()), true), Folder::Desktop(_)));
    assert!(matches!(place.folder_for(&c, Some("相对/路径"), true), Folder::Desktop(_)));
    // mock mode outside its folders: the Desktop
    assert!(matches!(place.clone().only_in(&[&dir.join("data")]).folder_for(&c, Some(&reports.display().to_string()), true), Folder::Desktop(_)));
    assert!(ask_folder(&reports).question.contains("报告"));
}

#[test]
fn copies_go_after_thirty_days_and_their_cards_lose_undo() {
    let Some(cat) = enginekit::carding_for_tests() else { return };
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("undo-sweep");
    let place = Place::test(&dir);
    let (p, files) = md(&dir, "a.md", "# a\n\nb\n");
    let mut runs = vec![];
    for _ in 0..2 {
        let run = begin_run(&c, None, "改", "local:x", "X").unwrap().run_id;
        let mut draft = Draft::new(run);
        let now = std::fs::read_to_string(&p).unwrap();
        let old = now.lines().last().unwrap().to_string();
        edit(&c, &cat, &mut draft, &files, &place, &old, &format!("c{run}"));
        land(&c, &place, &draft).unwrap().unwrap();
        runs.push(run);
    }
    // the first one is 31 days old; a folder of a card that's gone
    c.execute("UPDATE file_edits SET decided_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now', '-31 days') WHERE run_id = ?1", [runs[0]]).unwrap();
    std::fs::create_dir_all(place.undo.join("99999")).unwrap();
    assert!(!work::edit_of(&c, runs[0]).unwrap().unwrap().undoable);
    assert!(undoable(&c, runs[0]).unwrap_err().contains("30 天"));
    assert_eq!(sweep(&c, &place.undo).unwrap(), 2);
    assert!(!place.undo.join(runs[0].to_string()).exists() && !place.undo.join("99999").exists());
    assert!(place.undo.join(runs[1].to_string()).exists() && work::edit_of(&c, runs[1]).unwrap().unwrap().undoable);
}

/// 57: the cards from before keep showing, without 撤销.
#[test]
fn upgrade_57_keeps_the_old_cards() {
    use crate::backup::Store;
    use crate::db;
    use crate::youzi::store::MIGRATIONS;
    let mut c = Connection::open_in_memory().unwrap();
    db::configure(&c).unwrap();
    db::migrate_as(&mut c, &MIGRATIONS[..56], None, Store::Youzi).unwrap();
    let run = begin_run(&c, None, "改", "local:x", "X").unwrap().run_id;
    c.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total, state, decided_at) VALUES (?1, '/x/a.md', 'a.md', 'markdown', 's', 2, 'written', strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))", [run]).unwrap();
    c.execute("INSERT INTO file_edit_items (run_id, position, paragraph, before, after) VALUES (?1, 0, 2, '旧', '新')", [run]).unwrap();
    db::migrate_as(&mut c, MIGRATIONS, None, Store::Youzi).unwrap();
    let card = work::edit_of(&c, run).unwrap().unwrap();
    assert!(card.state == "written" && !card.direct && card.held.is_none() && !card.undoable && card.items[0].after == "新", "{card:?}");
    assert!(undoable(&c, run).is_err());
}

/// A card from before (Pomelo's own 文本工具箱: kind markdown, a row per paragraph, no steps): a written one still
/// shows and its 撤销 still works; one still waiting shows and can't be written (nothing lost: its rows stay on it).
#[test]
fn an_old_text_card_still_shows_and_undoes_and_a_waiting_one_is_refused() {
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("undo-old-text");
    let place = Place::test(&dir);
    let (p, _) = md(&dir, "周报.md", "# 周报\n\n旧的。\n");
    let before = std::fs::read(&p).unwrap();
    // written by the old toolbox: the copy, the sha256 after, as it left them
    let run = begin_run(&c, None, "改", "local:x", "X").unwrap().run_id;
    c.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total, direct) VALUES (?1, ?2, '周报.md', 'markdown', ?3, 3, 1)", rusqlite::params![run, p.display().to_string(), crate::youzi::pdf::sha256_hex(&before)]).unwrap();
    c.execute("INSERT INTO file_edit_items (run_id, position, paragraph, before, after) VALUES (?1, 0, 2, '旧的。', '新的。')", [run]).unwrap();
    let (after, snap) = place.replace(run, &p, "周报.md", &crate::youzi::pdf::sha256_hex(&before), "# 周报\n\n新的。\n".as_bytes(), |_, _| Ok(())).unwrap();
    let card = work::written(&c, run, &[0], Some((&after, Some(&snap)))).unwrap();
    assert!(card.undoable && card.items[0].step.is_none() && card.items[0].after == "新的。", "{card:?}");
    assert!(land(&c, &place, &Draft::new(run)).unwrap().is_none());
    let u = undoable(&c, run).unwrap();
    assert_eq!(place.undo(&u, false).unwrap(), Undone::Done);
    assert_eq!(std::fs::read(&p).unwrap(), before);
    // still waiting: shown with its rows, 写入文件 refused, 取消 works
    let waiting = begin_run(&c, None, "改", "local:x", "X").unwrap().run_id;
    c.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total, held) VALUES (?1, ?2, '周报.md', 'text', 's', 3, 'protected')", rusqlite::params![waiting, p.display().to_string()]).unwrap();
    c.execute("INSERT INTO file_edit_items (run_id, position, paragraph, before, after) VALUES (?1, 0, 2, '旧的。', '新的。')", [waiting]).unwrap();
    let card = work::edit_of(&c, waiting).unwrap().unwrap();
    assert!(card.state == "pending" && card.items.len() == 1 && card.items[0].before == "旧的。", "{card:?}");
    assert!(drafts::job(&c, waiting, &[0]).unwrap().is_none());
    assert!(work::write(&c, waiting).unwrap_err().contains("旧的卡片"));
    assert!(land(&c, &place, &Draft::new(waiting)).unwrap().is_none());
    assert_eq!(work::cancel(&c, waiting).unwrap().state, "cancelled");
    assert_eq!(std::fs::read(&p).unwrap(), before);
}
