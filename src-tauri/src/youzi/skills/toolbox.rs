//! 文本工具箱 (`pomelo_text`) (v0.4.5 improve-10): 改文件 as a plugin skill that 柚子 uses when it decides to. A
//! toolbox changes only files the question has an original of — its attachments added from disk
//! (`artifacts.source_path`), the file an older question picked to change — and the 知识库's files (in place); never
//! any other path.
//! - view=files: what may be changed (also in the system message: `note`). read: the numbered paragraphs, ending with a
//!   reminder that nothing is proposed yet (models said 「放进卡片了」 after only reading). edit: changes into the reply's
//!   card (work.rs `file_edits`, one file per reply), written only when the user ticks them and confirms.
//! - Excel 工具箱 and Word 工具箱 (v2.1.0) are the engine's excel_* and word_* tools: the files here (`editable_excel`:
//!   .xlsx, .xlsm, .csv, .tsv; `editable_word`: .docx, .docm), their write tools proposing into the card (drafts.rs).
//!   Pomelo's own Word 工具箱 (`pomelo_word`) is gone.
//! - Nothing here writes a file. 定时任务 get the toolboxes too (v0.8): their cards wait in the conversation they
//!   wrote, for the user to tick (chat.rs).

use crate::youzi::data::Answer;
use crate::youzi::knowledge::{self, Scope};
use crate::youzi::reading::{Kind, Source};
use crate::youzi::{context, files, work};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::path::Path;

pub const TEXT_TOOL: &str = "pomelo_text";

#[cfg(test)]
pub fn is_tool(name: &str) -> bool {
    name == TEXT_TOOL
}

fn listed(files: &[Editable]) -> String {
    files.iter().map(|f| format!("{}（{}）", f.name, f.from)).collect::<Vec<_>>().join("、")
}

/// What 文本工具箱 may change, for the system message (no view=files round needed).
pub fn note(tools: &[Value], text: &[Editable]) -> String {
    if !tools.iter().any(|t| t["function"]["name"].as_str() == Some(TEXT_TOOL)) || text.is_empty() {
        return String::new();
    }
    format!("- 能改的 Markdown / 纯文本（file 写这里的名字）：{}", listed(text))
}

/// A file a toolbox may change: how it's called, where it is, where it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Editable {
    pub name: String,
    pub path: String,
    pub from: String,
}

fn ext(p: &str) -> String {
    Path::new(p).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn fits_text(p: &str) -> bool {
    matches!(ext(p).as_str(), "md" | "markdown" | "txt" | "text")
}

/// The files the question may change with 文本工具箱: Markdown / plain text.
pub fn editable(youzi: &Connection, search: Option<&Connection>, sources: &[Source], legacy: Option<&work::Target>, kb: Option<&Scope>) -> Vec<Editable> {
    files_that(youzi, search, sources, legacy, kb, &fits_text)
}

/// The tables the question may change with Excel 工具箱 (the engine's write tools, drafts.rs): .xlsx, .xlsm, .csv, .tsv.
pub fn editable_excel(youzi: &Connection, search: Option<&Connection>, sources: &[Source], kb: Option<&Scope>) -> Vec<Editable> {
    files_that(youzi, search, sources, None, kb, &crate::youzi::drafts::fits_excel)
}

/// The documents the question may change with Word 工具箱 (the engine's write tools, drafts.rs): .docx, .docm (also the
/// file an older question picked).
pub fn editable_word(youzi: &Connection, search: Option<&Connection>, sources: &[Source], legacy: Option<&work::Target>, kb: Option<&Scope>) -> Vec<Editable> {
    files_that(youzi, search, sources, legacy, kb, &crate::youzi::drafts::fits_word)
}

/// What Excel 工具箱 may change, for the system message (〔文件〕: the list), when its write tools are offered.
pub const EXCEL_NOTE: &str = "- 能改的 Excel（file 写这里的名字）：〔文件〕。excel_edit 这些改文件的工具只是提议：改动放进确认卡片，用户勾选、确认后才写进文件；回答里不要说文件已经改好了。";
/// No file to change.
pub const EXCEL_NONE: &str = "- 这个问题没有能改的 Excel 文件（只能用 excel_create 新建，同样放进确认卡片）。";
/// Word 工具箱's.
pub const WORD_NOTE: &str = "- 能改的 Word（file 写这里的名字）：〔文件〕。word_edit 这些改文件的工具只是提议：改动放进确认卡片，用户勾选、确认后才写进文件；回答里不要说文件已经改好了。";
pub const WORD_NONE: &str = "- 这个问题没有能改的 Word 文件（只能用 word_create 新建，同样放进确认卡片）。";

/// What Excel 工具箱 (`engine` "excel") or Word 工具箱 ("word") may change, when its write tools are offered.
pub fn engine_note(tools: &[Value], engine: &str, files: &[Editable]) -> String {
    let prefix = format!("{engine}_");
    if !tools.iter().filter_map(|t| t["function"]["name"].as_str()).any(|n| n.starts_with(&prefix) && crate::youzi::skills::enginekit::writes(n)) {
        return String::new();
    }
    let (some, none) = if engine == "word" { (WORD_NOTE, WORD_NONE) } else { (EXCEL_NOTE, EXCEL_NONE) };
    if files.is_empty() {
        return none.into();
    }
    some.replace("〔文件〕", &listed(files))
}

fn files_that(youzi: &Connection, search: Option<&Connection>, sources: &[Source], legacy: Option<&work::Target>, kb: Option<&Scope>, fits: &dyn Fn(&str) -> bool) -> Vec<Editable> {
    let mut out: Vec<Editable> = vec![];
    let mut add = |name: String, path: String, from: String| {
        if fits(&path) && Path::new(&path).is_file() && !out.iter().any(|e| e.path == path) {
            out.push(Editable { name, path, from });
        }
    };
    let mut seen: Vec<i64> = vec![];
    for s in sources.iter().filter(|s| s.kind == Kind::Attachment && s.artifact > 0) {
        if seen.contains(&s.artifact) {
            continue;
        }
        seen.push(s.artifact);
        if let Ok(Some(p)) = files::source_of(youzi, s.artifact) {
            let name = Path::new(&p).file_name().map_or_else(|| p.clone(), |n| n.to_string_lossy().to_string());
            add(name, p, "附件".into());
        }
    }
    if let Some(t) = legacy {
        add(t.name.clone(), t.path.clone(), "要改的文件".into());
    }
    if let (Some(search), Some(scope)) = (search, kb) {
        for l in knowledge::listed(search, scope).unwrap_or_default().into_iter().filter(|l| l.source.kind == "folder" && l.error.is_none()) {
            if let Ok(full) = knowledge::file_path(&l.source, &l.path) {
                add(l.shown.clone(), full.display().to_string(), format!("知识库 · {}", l.library));
            }
        }
    }
    out
}

fn failed(what: &str, label: &str, why: &str) -> Answer {
    Answer { module: None, label: format!("{what} · {label}"), state: "failed", text: format!("没成：{why}"), records: vec![] }
}

/// The file `want` names: its name, its path, or a part of its name (one).
pub fn pick<'a>(files: &'a [Editable], want: &str) -> Result<&'a Editable, String> {
    let want = want.trim();
    if files.is_empty() {
        return Err("这个问题没有能改的文件（附件要从访达拖进来或点选；知识库里的也行）".into());
    }
    if want.is_empty() {
        return if files.len() == 1 { Ok(&files[0]) } else { Err(format!("file 写文件名（有：{}）", files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join("、"))) };
    }
    if let Some(f) = files.iter().find(|f| f.name == want || f.path == want) {
        return Ok(f);
    }
    let base = |f: &Editable| f.name.rsplit('/').next().unwrap_or(&f.name).to_string();
    let found: Vec<&Editable> = files.iter().filter(|f| base(f) == want || f.name.contains(want)).collect();
    match found.as_slice() {
        [one] => Ok(one),
        [] => Err(format!("没有「{want}」（能改的：{}）", files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join("、"))),
        many => Err(format!("有 {} 个文件对得上，file 写完整的名字：{}", many.len(), many.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join("、"))),
    }
}

/// A paragraph as the model sees it.
fn shown(doc: &work::Doc, i: usize) -> String {
    format!("【{}】\n{}", i + 1, doc.items[i])
}

/// Runs a 文本工具箱 call; true when the reply's card changed (to send it to the page).
pub fn run(conn: &Connection, run_id: i64, files: &[Editable], arguments: &str, budget: i64) -> (Answer, bool) {
    let what = "文本工具箱";
    let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
    let est = context::estimate;
    let budget = budget.min(crate::youzi::data::MAX_RESULT * 2);
    let view = args["view"].as_str().unwrap_or("files");
    if view == "files" {
        if files.is_empty() {
            return (Answer { module: None, label: format!("{what} · 没有能改的文件"), state: "ok", text: "这个问题没有能改的文件：附件要从访达拖进来或点选（粘贴的截图、附件库里选的没有原文件），知识库里的文件也能改。".into(), records: vec![] }, false);
        }
        let lines: Vec<String> = files.iter().map(|f| format!("- {}（{}）", f.name, f.from)).collect();
        return (Answer { module: None, label: format!("{what} · 能改的文件（{} 个）", files.len()), state: "ok", text: format!("能改的文件：\n{}", lines.join("\n")), records: vec![] }, false);
    }
    let f = match pick(files, args["file"].as_str().unwrap_or("")) {
        Ok(f) => f,
        Err(e) => return (failed(what, "没找到文件", &e), false),
    };
    // a kind it handles, a regular file, not too big
    let doc = match work::target(&f.path).and_then(|_| work::read(Path::new(&f.path))) {
        Ok(d) => d,
        Err(e) => return (failed(what, &format!("《{}》", f.name), &e), false),
    };
    let total = doc.items.len();
    match view {
        "edit" => {
            let changes: Vec<(usize, String)> = args["changes"]
                .as_array()
                .map(|xs| {
                    xs.iter()
                        .filter_map(|c| {
                            let n = c["paragraph"].as_u64().or_else(|| c["paragraph"].as_str().and_then(|s| s.trim().parse().ok()))?;
                            Some((n as usize, c["text"].as_str().unwrap_or("").to_string()))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if changes.is_empty() {
                return (failed(what, "没提议", "changes 写每段的段号和改好的整段文字"), false);
            }
            let target = work::Target { path: f.path.clone(), name: f.name.clone() };
            let (mut kept, mut refused, mut same) = (vec![], vec![], 0);
            for (n, after) in changes {
                let Some(i) = n.checked_sub(1).filter(|i| *i < total) else {
                    refused.push(format!("第 {n} 段：没有这一段（共 {total} 段）"));
                    continue;
                };
                let before = &doc.items[i];
                let after = after.trim_end().to_string();
                if after == before.trim_end() {
                    same += 1;
                    continue;
                }
                match work::check(&doc, i).and_then(|_| work::propose_change(conn, run_id, &target, &doc, i, before, &after)) {
                    Ok(()) => kept.push(if after.trim().is_empty() {
                        format!("{n}（整段删掉，不留空段）")
                    } else {
                        match after.split("\n\n").filter(|p| !p.trim().is_empty()).count() {
                            0 | 1 => n.to_string(),
                            k => format!("{n}（后面加 {} 段）", k - 1),
                        }
                    }),
                    Err(e) => refused.push(format!("第 {n} 段：{e}")),
                }
            }
            let mut lines = vec![];
            if !kept.is_empty() {
                lines.push(format!("已放进确认卡片：《{}》第 {} 段。还没写进文件：用户勾选后点「写入文件」才写，回答里不要说已经改好了。", f.name, kept.join("、")));
            }
            if same > 0 {
                lines.push(format!("{same} 段和原文一样，没放进去。"));
            }
            if !refused.is_empty() {
                lines.push(format!("没放进去的：\n{}", refused.join("\n")));
            }
            let state = if kept.is_empty() { "failed" } else { "ok" };
            (Answer { module: None, label: format!("{what} · 提议改《{}》{} 段", f.name, kept.len()), state, text: lines.join("\n"), records: vec![] }, !kept.is_empty())
        }
        _ => {
            let num = |k: &str| args[k].as_u64().or_else(|| args[k].as_str().and_then(|s| s.trim().parse().ok())).map(|n| n as usize);
            let from = num("from").unwrap_or(1).max(1);
            if from > total {
                return (failed(what, &format!("《{}》", f.name), &format!("只有 {total} 段")), false);
            }
            let to = num("to").unwrap_or(total).clamp(from, total);
            let mut lines = vec![];
            let mut used = 0;
            let mut last = from - 1;
            for i in from - 1..to {
                let line = shown(&doc, i);
                if used + est(&line) > budget && i > from - 1 {
                    lines.push(format!("……第 {}–{to} 段放不下了，下次从 from={} 接着读", i + 1, i + 1));
                    break;
                }
                used += est(&line);
                lines.push(line);
                last = i + 1;
            }
            let head = format!("《{}》共 {total} 段，这是第 {from}–{last} 段：", f.name);
            let tail = "（这是原文，还没有改动，卡片里也还没有东西：要改就调用 view=edit，把改好的整段文字写进 changes；edit 返回「已放进确认卡片」才算提议了。）";
            (Answer { module: None, label: format!("{what} · 读《{}》第 {from}–{last} 段（共 {total} 段）", f.name), state: "ok", text: format!("{head}\n\n{}\n\n{tail}", lines.join("\n\n")), records: vec![] }, false)
        }
    }
}

pub fn tool() -> Value {
    let description = "改用户的 Markdown 和纯文本文件。只能改这个问题的附件（它们的原文件）和知识库里的这类文件。view=files：看能改哪些；view=read：按段号读（from、to），段落是空行隔开的块，每段前面是【段号】。view=edit：提议改动（changes：每段的段号和改好的整段文字，保持原来的格式标记；要删掉一段就写空文字），放进确认卡片，用户勾选后才写进文件；一条回答只改一个文件，改之前先 read 要改的部分。只在回答里写改法不会进卡片。段号不是出处编号：回答里写「第 n 段」，不要写成 [n]。";
    let props = json!({
        "view": { "type": "string", "enum": ["files", "read", "edit"] },
        "file": { "type": "string", "description": "read / edit：文件名（files 列出的；只有一个文件时可以不写）" },
        "from": { "type": "integer", "description": "read：从第几段（1 开始）" },
        "to": { "type": "integer", "description": "read：到第几段" },
        "changes": { "type": "array", "description": "edit：要改的段落", "items": { "type": "object", "properties": { "paragraph": { "type": "integer", "description": "段号" }, "text": { "type": "string", "description": "改好的整段文字" } }, "required": ["paragraph", "text"] } }
    });
    json!({ "type": "function", "function": { "name": TEXT_TOOL, "description": description, "parameters": { "type": "object", "properties": props, "required": ["view"] } } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::files::tests::add;
    use crate::youzi::store::tests::memory_db;

    fn att(c: &Connection, a: i64) -> Source {
        let _ = c;
        Source { kind: Kind::Attachment, artifact: a, ordinal: 0, label: "x".into(), content: String::new(), kb: None, earlier: false }
    }

    /// 改文件 by tools: only files with an original; read, propose (one file per reply); Word and Excel go to the
    /// engine's toolboxes.
    #[test]
    fn toolboxes_read_and_propose_into_the_card() {
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("toolbox");
        let doc_path = dir.join("求职信.docx");
        std::fs::write(&doc_path, b"docx").unwrap();
        let md_path = dir.join("周报.md");
        std::fs::write(&md_path, "# 周报\n\n这周做完了知识库。\n\n下周做 Work。\n").unwrap();
        let other = dir.join("另一份.md");
        std::fs::write(&other, "# 另一份\n\n旧的。\n").unwrap();
        // attachments: ones added from disk (have an original), one pasted (none)
        let a = add(&c, &dir, "求职信.docx", b"docx");
        files::remember_source(&c, a, &doc_path).unwrap();
        let pasted = add(&c, &dir, "截图.md", b"# x\ny");
        let m = add(&c, &dir, "周报.md", b"# x");
        files::remember_source(&c, m, &md_path).unwrap();
        let o = add(&c, &dir, "另一份.md", b"# y");
        files::remember_source(&c, o, &other).unwrap();
        let sources = vec![att(&c, a), att(&c, pasted), att(&c, m), att(&c, o)];
        // Word: the engine's toolbox (drafts.rs); text: this one
        let word = editable_word(&c, None, &sources, None, None);
        assert_eq!(word.iter().map(|e| (e.name.as_str(), e.from.as_str())).collect::<Vec<_>>(), [("求职信.docx", "附件")]);
        let text = editable(&c, None, &sources, None, None);
        assert_eq!(text.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["周报.md", "另一份.md"]);
        let rid = crate::youzi::chat::begin_run(&c, None, "改一下", "local:x", "X").unwrap().run_id;
        let (a1, _) = run(&c, rid, &text, r#"{"view":"files"}"#, 4000);
        assert!(a1.text.contains("- 周报.md（附件）"), "{a1:?}");
        let (r, changed) = run(&c, rid, &text, r#"{"view":"read","file":"周报.md","from":1,"to":2}"#, 4000);
        assert!(!changed && r.text.contains("【1】\n# 周报") && r.text.contains("【2】\n这周做完了知识库。") && r.label.contains("第 1–2 段（共 3 段）"), "{r:?}");
        // edit: into the card (not the file); a missing paragraph refused
        let (e, changed) = run(&c, rid, &text, r#"{"view":"edit","file":"周报.md","changes":[{"paragraph":2,"text":"这周做完了**知识库**。"},{"paragraph":9,"text":"y"}]}"#, 4000);
        assert!(changed && e.text.contains("已放进确认卡片：《周报.md》第 2 段") && e.text.contains("第 9 段：没有这一段"), "{e:?}");
        let card = work::edit_of(&c, rid).unwrap().unwrap();
        assert_eq!((card.kind.as_str(), card.items.len(), card.items[0].paragraph), ("markdown", 1, 2));
        // the same paragraph again replaces it; another file in the same reply is refused
        run(&c, rid, &text, r#"{"view":"edit","file":"周报.md","changes":[{"paragraph":2,"text":"这周做完了*知识库*。"}]}"#, 4000);
        let card = work::edit_of(&c, rid).unwrap().unwrap();
        assert_eq!(card.items.len(), 1);
        assert!(card.items[0].after.contains("*知识库*"));
        let (x, _) = run(&c, rid, &text, r#"{"view":"edit","file":"另一份.md","changes":[{"paragraph":2,"text":"改了"}]}"#, 4000);
        assert!(x.state == "failed" && x.text.contains("只改一个文件"), "{x:?}");
        // confirming writes it
        let written = work::write(&c, rid, &[card.items[0].position]).unwrap();
        assert_eq!(written.state, "written");
        assert_eq!(std::fs::read_to_string(&md_path).unwrap(), "# 周报\n\n这周做完了*知识库*。\n\n下周做 Work。\n");
        // a 知识库 file goes by 「文件夹/路径」: written in place all the same
        std::fs::create_dir_all(dir.join("资料")).unwrap();
        let kb_path = dir.join("资料").join("笔记.md");
        std::fs::write(&kb_path, "# 笔记\n\n旧的一段。\n").unwrap();
        let kb = [Editable { name: "资料/笔记.md".into(), path: kb_path.display().to_string(), from: "知识库 · 测试".into() }];
        let rid3 = crate::youzi::chat::begin_run(&c, None, "改知识库", "local:x", "X").unwrap().run_id;
        let (k, _) = run(&c, rid3, &kb, r#"{"view":"edit","file":"笔记.md","changes":[{"paragraph":2,"text":"新的一段。"}]}"#, 4000);
        assert_eq!(k.state, "ok", "{k:?}");
        let pos = work::edit_of(&c, rid3).unwrap().unwrap().items[0].position;
        assert_eq!(work::write(&c, rid3, &[pos]).unwrap().state, "written");
        assert_eq!(std::fs::read_to_string(&kb_path).unwrap(), "# 笔记\n\n新的一段。\n");
        // no files: says how to give one
        let (none, _) = run(&c, rid3, &[], r#"{"view":"read"}"#, 4000);
        assert!(none.state == "failed" && none.text.contains("从访达拖进来"));
        // the system message's lines: the engine's toolboxes only when their write tools are offered (none in tests)
        let tools = vec![tool()];
        assert!(note(&tools, &text).contains("周报.md（附件）"));
        assert_eq!(engine_note(&tools, "word", &word), "");
    }
}
