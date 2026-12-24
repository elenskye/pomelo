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
    assert_eq!(targets("[x](报告(1).pdf) ![](图(1).png \"题\") [y](a_(b 后)").collect::<Vec<_>>(), ["报告(1).pdf", "图(1).png"]);
    assert_eq!(links_in("见 [[东京的第三天]] 和 [[Rust 笔记|这篇]]，`[[不算]]` [[A\\&B]] [[x \\| y|别名]]"), ["东京的第三天", "Rust 笔记", "A&B", "x | y"]);
    assert!(names("东京的第三天#早上", "东京的第三天") && names("rust 笔记", "Rust 笔记") && !names("东京", "东京的第三天"));
    assert_eq!(encode_name("截图 (1)#.png"), "截图%20%281%29%23.png");
    // every white space the page's \s matches, as the page encodes it (encodeURIComponent)
    assert_eq!(encode_name("Shot 6.30\u{202f}PM\u{a0}a\u{3000}b<c>.png"), "Shot%206.30%E2%80%AFPM%C2%A0a%E3%80%80b%3Cc%3E.png");
    let named = names_in("![](%E5%9B%BE%201.png) [说明](<说明%20%281%29.pdf>) [站](https://a.b/x.png \"t\") ![](raw\u{a0}name.png)");
    assert!(["图 1.png", "说明 (1).pdf", "https://a.b/x.png", "raw\u{a0}name.png"].iter().all(|n| named.contains(*n)), "{named:?}");
    // a name with brackets: the page writes a full-width label and the real name in the target; the same names come back
    // (the page's namesIn reads the target alone too), and an older text with a raw ] in the label names the same file
    assert_eq!(file_label("a]b [c].pdf"), "a］b ［c］.pdf");
    for name in ["a]b.pdf", "[a].pdf", "x](y).pdf", "#1 [v2].pdf", "a］b.pdf"] {
        let text = format!("见 [{}]({}) 和 ![]({})", file_label(name), encode_name(name), encode_name(name));
        assert!(targets(&text).next().as_deref() == Some(name) && names_in(&text).contains(name), "{text}");
    }
    assert!(names_in("[a]b.pdf](a]b.pdf)").contains("a]b.pdf"));
}

/// Files' names, each as it is written now and was before, in the text and in a cell, whatever follows it: the page's and
/// the editor's readings are held to the same table (scripts/editor-parity.mjs).
#[test]
fn every_way_a_name_was_written_is_known() {
    #[derive(Deserialize)]
    struct Table {
        names: Vec<Name>,
        places: HashMap<String, Vec<String>>,
        titles: Vec<String>,
    }
    #[derive(Deserialize)]
    struct Name {
        name: String,
        now: String,
        #[serde(default)]
        old: Vec<String>,
        cell: Option<Vec<String>>,
    }
    let table: Table = serde_json::from_str(include_str!("../../../../native/editor/corpus/names.json")).unwrap();
    let mut n = 0;
    for Name { name, now, old, cell } in &table.names {
        assert_eq!(encode_name(name), *now);
        for (place, forms) in [("text", old), ("cell", cell.as_ref().unwrap_or(old))] {
            for (place, title, form) in table.places[place].iter().flat_map(|p| table.titles.iter().map(move |t| (p, t))).flat_map(|(p, t)| forms.iter().chain([now]).map(move |f| (p, t, f))) {
                let text = place.replace('@', &format!("{form}{title}"));
                assert!(names_in(&text).contains(name), "{name}: {text:?}");
                // the thumbnail and what a data file or 搬家 renames go by the first link's own reading
                assert!(targets(&text).any(|x| x == *name), "{name}: {text:?}");
                n += 1;
            }
        }
    }
    assert!(n > 1000, "{n}");
    // where a name ends isn't sure: all it may be; what no link leads to is no name
    let named = names_in("[x](旧(1.png) 和 [y](a b.png) `[z](c.png)` [u](e)f.png) d.png");
    assert!(["旧(1.png", "a b.png", "c.png", "e", "e)f.png"].iter().all(|n| named.contains(*n)) && !named.contains("d.png"), "{named:?}");
}

/// The tags and `[[links]]` of every sample, and the links of a note with that text, as the page finds them (scripts/editor-parity.mjs writes the list).
#[test]
fn tags_and_links_are_those_the_page_draws() {
    #[derive(Deserialize)]
    struct Has {
        tags: Vec<String>,
        links: Vec<Vec<Option<String>>>,
        note: Vec<(String, String, Option<String>, bool)>,
    }
    let all: std::collections::BTreeMap<String, Has> = serde_json::from_str(include_str!("../../../../native/editor/corpus/found.json")).unwrap();
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../native/editor/corpus");
    assert_eq!(std::fs::read_dir(&corpus).unwrap().filter(|f| f.as_ref().unwrap().path().extension().is_some_and(|x| x == "md")).count(), all.len());
    for (name, has) in all {
        let text = std::fs::read_to_string(corpus.join(format!("{name}.md"))).unwrap();
        let spans = tags::tag_spans(&text, true);
        assert_eq!(spans.iter().map(|t| t.2.clone()).collect::<Vec<_>>(), has.tags, "{name}");
        // one taken away: the lines without it stay as they are
        for tag in &has.tags {
            let gone = tags::strip_tag(&text, tag, true);
            let with: HashSet<usize> = spans.iter().filter(|t| t.2 == *tag || t.2.starts_with(&format!("{tag}/"))).map(|t| text[..t.0].matches('\n').count()).collect();
            let mut left = gone.split('\n');
            assert!(text.split('\n').enumerate().filter(|(i, _)| !with.contains(i)).all(|(_, l)| left.any(|x| x == l)), "{name}: {tag}");
        }
        assert_eq!(crate::modules::links::found_in(&text, true).into_iter().zip(&has.links).map(|(f, l)| vec![Some(f.target), f.alias].into_iter().take(l.len()).collect::<Vec<_>>()).collect::<Vec<_>>(), has.links, "{name}");
        assert_eq!(crate::modules::links::found_in(&text, true).len(), has.links.len(), "{name}");
        let note = crate::modules::links::found_in(&text, false).into_iter().map(|f| (text[f.span.0..f.span.1].to_string(), f.target, f.alias, f.embed));
        assert_eq!(note.collect::<Vec<_>>(), has.note, "{name}");
    }
}

/// A line of marks that find no partner: nothing goes through it once for each of them.
#[test]
fn long_lines_of_marks() {
    for bit in ["[", "![", "[[", "**a ", "*a ", "~~", "~a ", "==🟢a ", "`", "`a``b```c", "$a ", "\\", "\\`", "](", "[a](b ", "(", "<https://", "_a ", "　\""] {
        let long = bit.repeat(20_000 / bit.len());
        for text in [format!("#甲 {long}"), format!("| #甲 {long} |\n|---|")] {
            let best = (0..3).map(|_| (std::time::Instant::now(), tags::tags_in(&text, true)).0.elapsed().as_millis()).min().unwrap();
            // (a debug build)
            assert!(best < 200, "{bit:?}: {best} ms");
        }
    }
    // as many links as a long article can have, none of them written as `encode_name` does
    for link in ["[a](b) ", "[a](b(c d) ", "[a](%62 \\"] {
        // (once in time will do: the clock runs on while other programs have the machine)
        let text = link.repeat(60_000 / link.len());
        let mut spent = (0..3).map(|_| (std::time::Instant::now(), names_in(&text)).0.elapsed().as_millis());
        assert!(spent.any(|ms| ms < 20_000), "{link:?}");
    }
}

/// A name may be written in pieces (NFD) and those in %XX: 각 is 27 letters then.
#[test]
fn the_longest_names_are_read_however_written() {
    for (c, n) in [("각", 250), ("\u{1100}\u{1161}\u{11a8}", 250), ("e\u{302}\u{301}", 250), ("柚", 250), ("😀", 250)] {
        let name = format!("{}.png", c.repeat(n));
        let raw: String = name.bytes().map(|b| format!("%{b:02X}")).collect();
        for raw in [raw, name.clone()] {
            assert!(names_in(&format!("![]({raw})")).iter().any(|x| crate::modules::attachments::name_key(x) == crate::modules::attachments::name_key(&name)), "{c}");
        }
    }
}

/// As many of them as a long article can have, whatever follows: none is gone through again for each.
#[test]
fn long_lines_of_links() {
    let (mut slow, mut spent) = (vec![], vec![]);
    for bit in ["](", "](a ", "](()", "](x](a)", "](<", "](%41", "](\\", "](　"] {
        for end in ["", ")"] {
            let text = format!("甲 {}{end}", bit.repeat(200_000 / bit.chars().count()));
            let mut time = |what: &str, run: &dyn Fn()| {
                // (once in time will do: other programs have the machine too)
                let ms: Vec<_> = (0..3).map(|_| (std::time::Instant::now(), run()).0.elapsed().as_millis()).scan(false, |done, ms| (!std::mem::replace(done, ms < 2_000)).then_some(ms)).collect();
                if ms.iter().all(|ms| *ms >= 2_000) { slow.push(format!("{what} {bit:?}…{end:?}: {ms:?} ms")); }
                spent.push((ms[ms.len() - 1], format!("{what} {bit:?}…{end:?}")));
            };
            time("targets", &|| assert!(targets(&text).count() < 200_000));
            time("names_in", &|| drop(names_in(&text)));
            time("scan", &|| drop(scan::scan(&text, false)));
            time("title", &|| drop(title_of(&text)));
            time("preview", &|| drop(preview_of(&text)));
            time("tags", &|| drop(tags::tags_in(&text, true)));
            time("relink", &|| drop(import::relink(&text, |_| None)));
            time("rename", &|| drop(transfer::rename_links(&text, &Names::new([("b.png", None)]))));
        }
    }
    spent.sort();
    println!("{:?}", &spent[spent.len() - 8..]);
    assert!(slow.is_empty(), "{slow:#?}");
}

/// The same addresses and names as when each `](` is read by itself.
#[test]
fn links_read_together_are_those_read_one_by_one() {
    fn one_by_one(text: &str) -> HashSet<String> {
        let mut out: HashSet<String> = text.match_indices("](").filter_map(|(i, _)| scan::address(text, i + 2).filter(|(end, _)| *end > i + 2).map(|(end, _)| &text[i + 2..end])).flat_map(readings).collect();
        for (i, _) in text.match_indices("](") {
            let sure = scan::address(text, i + 2).is_some_and(|(end, close)| {
                let raw = &text[i + 2..end];
                encode_name(&decode_name(raw)) == raw && !text[close..].chars().take(255).take_while(|c| !scan::space(*c)).any(|c| c == ')')
            });
            if sure { continue; }
            let rest = &text[i + 2..];
            let line = rest.char_indices().find(|&(k, c)| c == '\n' || k > 800).map_or(rest.len(), |(k, _)| k);
            let ends = rest[..line].char_indices().filter(|&(k, c)| k > 0 && (c == ')' || scan::space(c))).map(|(k, _)| k);
            for end in ends.take(24).chain([line]) { out.extend(readings(&rest[..end])); }
        }
        out
    }
    const BITS: [&str; 22] = ["](", "](", "](", "](", "(", ")", "()", "(a)", " ", "\t", "\n", "　", "\u{a0}", "\"", " \"题\")", "　\"题\")", "a.png", "图", "%E5%9B%BE", "%2", "\\", "<"];
    let mut state = 20261224u32;
    let mut random = |n: usize| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 16) as usize % n
    };
    let mut again = 0;
    for k in 0..20_000 {
        // (rarely a blank: the walks are long, and go through each other)
        let (n, few) = (1 + random(if k % 50 == 0 { 300 } else { 24 }), k % 3 == 0);
        let text: String = (0..n).map(|_| BITS[loop { let b = random(BITS.len()); if !few || !(8..=13).contains(&b) || random(20) == 0 { break b } }]).collect();
        let mut together = scan::Addresses::new(&text);
        for (i, _) in text.match_indices("](") {
            assert_eq!(together.find(i + 2), scan::address(&text, i + 2), "{text:?} at {i}");
            again += 1;
        }
        assert_eq!(names_in(&text), one_by_one(&text), "{text:?}");
    }
    assert!(again > 50_000, "{again}");
    // the longest a name can be written is a name still
    let long = "图".repeat(251) + ".png";
    let full: String = long.bytes().map(|b| format!("%{b:02X}")).collect();
    for form in [&long, &full, &format!("<{full}>")] { assert!(targets(&format!("![]({form})")).any(|n| n == long)); }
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
    // under the name another of the article's files has: it keeps its own (not here, rather than the other one)
    let d = memory_db();
    let [one, two] = [(b"\x89PNG 1"), (b"\x89PNG 2")].map(|b| attachments::store(&d, &dir, "一.png", b).unwrap().id);
    let shas = [one, two].map(|id| attachments::sha_of(&d, id).unwrap());
    let rec = json!({"articles": [{"content": "![](二.png) ![](一.PNG)", "attachments": [{"name": "二.png", "sha256": shas[0]}, {"name": "一.png", "sha256": shas[1]}]}]});
    replace_all(&d, &serde_json::from_value(rec.clone()).unwrap()).unwrap();
    let got = get(&d, 1, None).unwrap();
    assert_eq!((got.content.as_str(), got.attachments.iter().map(|f| (f.name.as_str(), f.missing)).collect::<Vec<_>>()), ("![](二.png) ![](一.PNG)", vec![("二.png", true), ("一.png", false)]));
    // read back where it was written: each the row it was, though the same bytes are there under another name
    let own = attachments::store_exact(&d, &dir, "二.png", b"\x89PNG 1").unwrap().id;
    replace_all(&d, &serde_json::from_value(rec).unwrap()).unwrap();
    assert_eq!(get(&d, 1, None).unwrap().attachments.iter().map(|f| (f.id, f.missing)).collect::<Vec<_>>(), [(own, false), (two, false)]);
    let rec = json!({"articles": [{"content": "![](二.png)", "attachments": [{"name": "二.png", "sha256": shas[0]}]}]});
    replace_all(&d, &serde_json::from_value(rec).unwrap()).unwrap();
    assert_eq!(get(&d, 1, None).unwrap().content, "![](二.png)");
    // a link that says it in another case follows too
    let e = memory_db();
    attachments::store(&e, &dir, "三.png", b"\x89PNG 1").unwrap();
    replace_all(&e, &serde_json::from_value(json!({"articles": [{"content": "![](A.PNG)", "attachments": [{"name": "a.png", "sha256": shas[0]}]}]})).unwrap()).unwrap();
    assert_eq!(get(&e, 1, None).unwrap().content, "![](三.png)");
    // a bad record
    let bad: ArticlesRecord = serde_json::from_value(json!({"articles": [{"content": "x", "title": "y"}]})).unwrap();
    assert!(validate_records(&bad).is_err());
}

fn tempfile_dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pomelo-articles-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
