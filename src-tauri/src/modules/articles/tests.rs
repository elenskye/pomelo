use super::*;
use crate::db::tests::memory_db;
use serde_json::json;

pub fn add(c: &Connection, content: &str) -> i64 {
    create(c, Patch { content: Some(content.into()), ..Default::default() }).unwrap().id
}
fn ids(c: &Connection, view: &str) -> Vec<i64> {
    list(c, &Filter { view: Some(view.into()), ..Default::default() }).unwrap().iter().map(|s| s.id).collect()
}

#[test]
fn titles_previews_and_marks() {
    assert_eq!(title_of("\n#读书 #旅行\n# **东京**的第三天 #日本\n早上被*香味*叫醒。"), "东京的第三天");
    assert_eq!(title_of("```\ncode\n```\n> - [ ] 买[柚子](https://a.b)"), "买柚子");
    assert_eq!(title_of(""), "");
    assert_eq!(title_of("| 城市 | **天数** |\n| --- | --- |\n| 东京 | 5 |"), "城市 天数");
    assert_eq!(title_of("|  |  |\n| --- | --- |\n| 东京 | 5 |\n后面"), "东京 5");
    assert_eq!(preview_of("# 标题\n\n第一段 ==高亮== 和 [[别的笔记|那篇]]。\n\n---\n\n- 一条\n![](图%201.png)"), "第一段 高亮 和 那篇。 一条");
    assert_eq!(preview_of("# 标题\n\n| 城市 | **天数** |\n| :--- | ---: |\n| 东京 | a \\| b |\n|  | 3 |\n\n后面"), "城市 天数 东京 a | b 3 后面");
    assert_eq!(preview_of("# 标题\n\n> [!WARNING]\n> 注意\n\n> [!tip]- 带标题的\n> 内容\n\n[!NOTE] 不在引用里的照旧"), "注意 带标题的 内容 [!NOTE] 不在引用里的照旧");
    assert_eq!(title_of("| <br>甲<BR/>乙<br />丙 | `<br>` |\n| --- | --- |"), "甲 乙 丙 <br>");
    assert_eq!(preview_of("# 标题\n| **甲<br>乙** | [丙<BR />丁](https://a.b) |\n| --- | --- |\n| <br> | <i>字</i> |\n外面 <br>"), "甲 乙 丙 丁 <i>字</i> 外面 <br>");
    assert_eq!(title_of("格外 <br>"), "格外 <br>");
    assert_eq!(title_of("| 格外 <BR/> |"), "格外 <BR/>");
    assert_eq!(title_of("| <br> |\n| --- |\n| 下一行 |"), "下一行");
    assert_eq!(preview_of("# 标题\n```\n| <br> |\n| --- |\n```"), "<br>");
    assert_eq!(strip_marks("a * b ~c~ snake_case `x`", false), "a * b c snake_case x");
    // what a `\` makes plain reads, the `\` doesn't; in code, a formula and an address it is itself
    assert_eq!(title_of("\\# 不是\\*标题\\* \\#号 #标签"), "# 不是*标题* #号");
    assert_eq!(title_of("# 第 1\\. 章 \\\\ \\[甲](乙) \\<!-- {\"fold\":true} -->"), "第 1. 章 \\ [甲](乙) <!-- {\"fold\":true} -->");
    assert_eq!([title_of("\\- 甲"), title_of("1\\. 乙"), title_of("> \\> 丙"), title_of("> \\[!NOTE] 丁"), title_of("\\| 戊 |"), title_of("\\```js")], ["- 甲", "1. 乙", "> 丙", "[!NOTE] 丁", "| 戊 |", "`js"]);
    assert_eq!(strip_marks("`a\\.b` $\\{x\\}$ \\$5 https://a.b/\\-c C:\\用户 [里\\]面](x_(y)) ![图\\]](a(1).png)完", false), "a\\.b $\\{x\\}$ $5 https://a.b/\\-c C:\\用户 里]面 完");
    assert_eq!(strip_marks("[[A\\|B]] [[甲\\|乙|丙]] \\[[丁]] \\`戊\\`", false), "A|B 丙 [[丁]] `戊`");
    assert_eq!(title_of("| a\\|b \\*c\\* | \\\\\\| <br\\> \\` |\n| --- | --- |"), "a|b *c* \\| <br> `");
    assert_eq!(preview_of("# 题\n甲\\_乙\n```\na\\.b\n```\n丙\\.丁"), "甲_乙 a\\.b 丙.丁");
    assert_eq!(plain_text("\\# 甲\n```\na\\.b\n```\n乙\\~"), "# 甲\n\na\\.b\n\n乙~");
    assert_eq!(without_fold("一 \\<!-- {\"fold\":true} -->"), "一 \\<!-- {\"fold\":true} -->");
    assert_eq!(names_in("[x](报告(1).pdf) ![](图(1).png \"题\") [y](a_(b 后)"), ["报告(1).pdf", "图(1).png", "a_(b"].into_iter().map(String::from).collect::<HashSet<_>>());
    assert_eq!(links_in("见 [[东京的第三天]] 和 [[Rust 笔记|这篇]]，`[[不算]]` [[A\\&B]] [[x \\| y|别名]]"), ["东京的第三天", "Rust 笔记", "A&B", "x | y"]);
    assert!(names("东京的第三天#早上", "东京的第三天") && names("rust 笔记", "Rust 笔记") && !names("东京", "东京的第三天"));
    assert_eq!(encode_name("截图 (1)#.png"), "截图%20%281%29%23.png");
    // every white space the page's \s matches, as the page encodes it (encodeURIComponent)
    assert_eq!(encode_name("Shot 6.30\u{202f}PM\u{a0}a\u{3000}b<c>.png"), "Shot%206.30%E2%80%AFPM%C2%A0a%E3%80%80b%3Cc%3E.png");
    let named = names_in("![](%E5%9B%BE%201.png) [说明](<说明%20%281%29.pdf>) [站](https://a.b/x.png \"t\") ![](raw\u{a0}name.png)");
    assert_eq!(named, ["图 1.png", "说明 (1).pdf", "https://a.b/x.png", "raw\u{a0}name.png"].into_iter().map(String::from).collect::<HashSet<_>>());
    // a name with brackets: the page writes a full-width label and the real name in the target; the same names come back
    // (the page's namesIn reads the target alone too), and an older text with a raw ] in the label names the same file
    assert_eq!(file_label("a]b [c].pdf"), "a］b ［c］.pdf");
    for name in ["a]b.pdf", "[a].pdf", "x](y).pdf", "#1 [v2].pdf", "a］b.pdf"] {
        let text = format!("见 [{}]({}) 和 ![]({})", file_label(name), encode_name(name), encode_name(name));
        assert_eq!(names_in(&text), [name.to_string()].into_iter().collect::<HashSet<_>>(), "{text}");
    }
    assert_eq!(names_in("[a]b.pdf](a]b.pdf)"), ["a]b.pdf".to_string()].into_iter().collect::<HashSet<_>>());
}

#[test]
fn a_data_file_that_swaps_two_names_keeps_each_link() {
    let c = memory_db();
    let dir = tempfile_dir();
    // two files here, each under the other's name in the data file
    let one = attachments::store(&c, &dir, "b.png", b"one").unwrap();
    let two = attachments::store(&c, &dir, "a.png", b"two").unwrap();
    let sha = |b: &[u8]| crate::youzi::pdf::sha256_hex(b);
    let rec: ArticlesRecord = serde_json::from_value(json!({"articles": [{
        "content": "![](a.png) ![](b.png) [x](a.png) [y](c%20d.png)", "createdAt": "2026-01-02T03:04:05.000Z",
        "attachments": [{"name": "a.png", "sha256": sha(b"one")}, {"name": "b.png", "sha256": sha(b"two")}]
    }]}))
    .unwrap();
    replace_all(&c, &rec).unwrap();
    let a = get(&c, 1, None).unwrap();
    assert_eq!(a.content, "![](b.png) ![](a.png) [x](b.png) [y](c%20d.png)");
    assert_eq!(a.attachments.iter().map(|f| f.id).collect::<Vec<_>>(), [one.id, two.id]);
}

#[test]
fn a_save_keeps_the_files_its_text_names() {
    let c = memory_db();
    let dir = tempfile_dir();
    let pic = attachments::store(&c, &dir, "图 1.png", b"one").unwrap();
    let doc = attachments::store(&c, &dir, "说明.pdf", b"two").unwrap();
    let link = |f: &FileInfo| format!("![]({})", encode_name(&f.name));
    let ids = |a: &Article| a.attachments.iter().map(|f| f.id).collect::<Vec<_>>();
    let text = format!("# 有图\n{}\n{}", link(&pic), link(&doc));
    let id = create(&c, Patch { content: Some(text.clone()), attachments: Some(vec![pic.id, doc.id]), ..Default::default() }).unwrap().id;
    // a page behind on its files (an empty list, an id that is gone): the text still names both, both stay, the text is saved
    let a = update(&c, id, Patch { content: Some(format!("{text}\n又写了一句")), attachments: Some(vec![]), ..Default::default() }, None).unwrap();
    assert_eq!((ids(&a), a.content.ends_with("又写了一句")), (vec![pic.id, doc.id], true));
    let a = update(&c, id, Patch { content: Some(format!("{text}\n再一句")), attachments: Some(vec![doc.id, 9999]), ..Default::default() }, None).unwrap();
    assert_eq!((ids(&a), a.content.ends_with("再一句")), (vec![doc.id, pic.id], true));
    // a line taken out of the text: its file goes; another file sent under a kept name takes that name's place
    let a = update(&c, id, Patch { content: Some(format!("# 有图\n{}", link(&pic))), attachments: Some(vec![pic.id]), ..Default::default() }, None).unwrap();
    assert_eq!(ids(&a), [pic.id]);
    c.execute("INSERT INTO attachment_files (name, stored, kind, bytes, sha256) VALUES ('图 1.png', NULL, 'image', 0, 'x')", []).unwrap();
    let twin = c.last_insert_rowid();
    let a = update(&c, id, Patch { content: Some(format!("# 有图\n{}\n换了一张", link(&pic))), attachments: Some(vec![twin]), ..Default::default() }, None).unwrap();
    assert_eq!(ids(&a), [twin]);
    // files alone (no text): the list is taken as sent
    let a = update(&c, id, Patch { attachments: Some(vec![]), ..Default::default() }, None).unwrap();
    assert!(a.attachments.is_empty());
}

#[test]
fn views_trash_and_backlinks() {
    let c = memory_db();
    let a = add(&c, "# 东京的第三天\n#旅行/日本 早上");
    let b = add(&c, "# 计划\n看 [[东京的第三天#早上]]");
    let u = add(&c, "没有标签");
    update(&c, b, Patch { pinned: Some(true), ..Default::default() }, None).unwrap();
    assert_eq!(ids(&c, "all"), [b, u, a]);
    assert_eq!(ids(&c, "untagged"), [b, u]);
    assert_eq!(get(&c, a, None).unwrap().backlinks.iter().map(|l| (l.module, l.id, l.title.as_str())).collect::<Vec<_>>(), [("articles", b, "计划")]);
    update(&c, u, Patch { archived: Some(true), ..Default::default() }, None).unwrap();
    trash(&c, b).unwrap();
    assert_eq!((ids(&c, "all"), ids(&c, "archived"), ids(&c, "trash")), (vec![a], vec![u], vec![b]));
    assert!(get(&c, a, None).unwrap().backlinks.is_empty());
    let o = overview(&c).unwrap();
    assert_eq!((o.counts.all, o.counts.archived, o.counts.trash, o.tags.len()), (1, 1, 1, 2));
    restore(&c, b).unwrap();
    assert_eq!(ids(&c, "pinned"), [b]);
    trash(&c, u).unwrap();
    assert_eq!(empty_trash(&c).unwrap(), 1);
    assert_eq!(count(&c).unwrap(), 2);
    // searching: words in the title or the text
    assert_eq!(list(&c, &Filter { q: Some("东京 早上".into()), ..Default::default() }).unwrap().len(), 2);
}

#[test]
fn tags_skip_code_and_deleting_with_articles_trashes() {
    let c = memory_db();
    let a = add(&c, "#读书 正文 `#不是`\n```\n#也不是\n```");
    let b = add(&c, "#读书/摘抄 b");
    assert_eq!(get(&c, a, None).unwrap().tags, ["读书"]);
    rename_tag(&c, "读书", "阅读", None).unwrap();
    assert_eq!(get(&c, a, None).unwrap().content, "#阅读 正文 `#不是`\n```\n#也不是\n```");
    assert_eq!(get(&c, b, None).unwrap().tags, ["阅读/摘抄"]);
    assert_eq!(delete_tag(&c, "阅读/摘抄", true, None).unwrap(), (1, 0));
    assert_eq!(ids(&c, "trash"), [b]);
    // only the tag: the article stays, now empty of it
    let d = add(&c, "#孤单");
    assert_eq!(delete_tag(&c, "孤单", false, None).unwrap(), (1, 0));
    assert_eq!(get(&c, d, None).unwrap().content, "");
}

#[test]
fn locked_needs_the_key() {
    let c = memory_db();
    let k = vault::test_key();
    let a = add(&c, "# 给小林的信\n#私人 生日快乐");
    let locked = set_locked(&c, a, true, &k).unwrap();
    assert!(locked.locked && locked.open && locked.content.contains("生日快乐"));
    let raw: (String, Vec<u8>) = c.query_row("SELECT content, sealed FROM articles WHERE id = ?1", [a], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert!(raw.0.is_empty() && !String::from_utf8_lossy(&raw.1).contains("生日"));
    let shut = get(&c, a, None).unwrap();
    assert!(!shut.open && shut.content.is_empty() && shut.title == "给小林的信" && shut.tags == ["私人"]);
    assert_eq!(list(&c, &Filter::default()).unwrap()[0].preview, "");
    assert!(list(&c, &Filter { q: Some("生日".into()), ..Default::default() }).unwrap().is_empty());
    assert_eq!(update(&c, a, Patch { content: Some("x".into()), ..Default::default() }, None).unwrap_err(), LOCKED);
    update(&c, a, Patch { content: Some("# 给小林的信\n#私人 改了".into()), ..Default::default() }, Some(&k)).unwrap();
    assert!(rename_tag(&c, "私人", "秘密", None).is_err());
    rename_tag(&c, "私人", "秘密", Some(&k)).unwrap();
    assert_eq!(get(&c, a, Some(&k)).unwrap().content, "# 给小林的信\n#秘密 改了");
    assert!(vault::unseal_article(&vault::test_key(), &raw.1).is_err());
    let back = set_locked(&c, a, false, &k).unwrap();
    assert!(!back.locked && back.content.ends_with("改了"));
    assert!(readable(&c).unwrap().iter().any(|(id, _, _)| *id == a));
}

#[test]
fn export_import_round_trip() {
    let a = memory_db();
    let dir = tempfile_dir();
    let pic = attachments::store(&a, &dir, "图 1.png", b"\x89PNG fake").unwrap();
    let x = create(&a, Patch { content: Some(format!("# 有图\n#读书 ![]({})", encode_name(&pic.name))), attachments: Some(vec![pic.id]), ..Default::default() }).unwrap();
    assert_eq!(list(&a, &Filter::default()).unwrap()[0].thumb, Some(pic.id));
    let y = add(&a, "# 锁着的\n#私人 秘密");
    set_locked(&a, y, true, &vault::test_key()).unwrap();
    let z = add(&a, "归档的");
    update(&a, z, Patch { archived: Some(true), pinned: Some(true), ..Default::default() }, None).unwrap();
    let w = add(&a, "扔掉的");
    trash(&a, w).unwrap();
    tags::set(&a, &TABLES, "读书", serde_json::from_value(json!({"pinned": true, "icon": "i:book-open"})).unwrap()).unwrap();
    let rec = export(&a).unwrap();
    let v = serde_json::to_value(&rec).unwrap();
    assert_eq!(v["articles"][1]["title"], "锁着的");
    assert_eq!(v["articles"][1]["tags"], json!(["私人"]));
    assert_eq!(v["articles"][1]["content"], "");
    let b = memory_db();
    replace_all(&b, &serde_json::from_value(v.clone()).unwrap()).unwrap();
    assert_eq!(serde_json::to_value(export(&b).unwrap()).unwrap(), v);
    assert_eq!(overview(&b).unwrap(), overview(&a).unwrap());
    assert_eq!(get(&b, 1, None).unwrap().title, get(&a, x.id, None).unwrap().title);
    // the same bytes already here under another name: the text follows that name
    let c = memory_db();
    attachments::store(&c, &dir, "旧名字.png", b"\x89PNG fake").unwrap();
    replace_all(&c, &serde_json::from_value(v).unwrap()).unwrap();
    assert!(get(&c, 1, None).unwrap().content.contains("![](旧名字.png)"));
    assert!(list(&c, &Filter { view: Some("any".into()), ..Default::default() }).unwrap().iter().find(|s| s.title == "有图").unwrap().thumb.is_some());
    // a bad record
    let bad: ArticlesRecord = serde_json::from_value(json!({"articles": [{"content": "x", "title": "y"}]})).unwrap();
    assert!(validate_records(&bad).is_err());
}

fn tempfile_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pomelo-articles-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
