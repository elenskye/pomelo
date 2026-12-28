//! The file toolboxes' files: what a question may change with the engine's write tools (drafts.rs) — Excel 工具箱
//! (excel_*: .xlsx, .xlsm, .csv, .tsv), Word 工具箱 (word_*: .docx, .docm), PDF 工具箱 (pdf_*: .pdf), 文本工具箱 (txt_*:
//! Markdown, plain text; once Pomelo's own `pomelo_text`, now the engine's), PPT (ppt_*: .pptx, .pptm). Only files the question has an
//! original of — its attachments added from disk (`artifacts.source_path`), the file an older question picked to
//! change — and the 知识库's files (in place); never any other path.
//! - The system message lists them per toolbox (`files_note`), when that toolbox's write tools are offered.
//! - VAULT (janitor/rules.rs `sealed`) is never listed, even from a 知识库.
//! - Nothing here writes a file (drafts.rs `land` does, at the reply's end). 定时任务 get the toolboxes too:
//!   their changes land the same way, a held card waits in the conversation they wrote (chat.rs).

use crate::youzi::drafts::{fits_engine, fits_excel, fits_pdf, fits_ppt, fits_text, fits_word};
use crate::youzi::knowledge::{self, Scope};
use crate::youzi::reading::{Kind, Source};
use crate::youzi::skills::enginekit;
use crate::youzi::{files, work};
use rusqlite::Connection;
use serde_json::Value;
use std::path::Path;

fn listed(files: &[Editable]) -> String {
    files.iter().map(|f| format!("{}（{}）", f.name, f.from)).collect::<Vec<_>>().join("、")
}

/// A file a toolbox may change: how it's called, where it is, where it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Editable {
    pub name: String,
    pub path: String,
    pub from: String,
}

/// How `from` starts for a 知识库 file.
pub const FROM_KB: &str = "知识库 · ";

/// The files the question may change with the toolboxes: every kind an engine's write tools change.
pub fn editable(youzi: &Connection, search: Option<&Connection>, sources: &[Source], legacy: Option<&work::Target>, kb: Option<&Scope>) -> Vec<Editable> {
    files_that(youzi, search, sources, legacy, kb, &|p| fits_excel(p) || fits_word(p) || fits_ppt(p) || fits_pdf(p) || fits_text(p))
}

/// The ones of an engine's kinds (excel, word, ppt, pdf, txt).
pub fn of_engine<'a>(files: &'a [Editable], engine: &'a str) -> impl Iterator<Item = &'a Editable> + 'a {
    files.iter().filter(move |f| fits_engine(engine, &f.path))
}

/// What a toolbox may change this time, for the system message (〔种类〕 its files' kind, 〔文件〕 the list, 〔新建〕 its tools
/// that make a new one). How a change is written is said once (mod.rs `file_rules`).
pub const CAN_CHANGE: &str = "- 能改的 〔种类〕，file 写这里的名字：〔文件〕";
/// No file to change.
pub const ONLY_NEW: &str = "- 没有能改的 〔种类〕，只能用 〔新建〕 出新文件";

/// What a toolbox (`engine`: excel, word, ppt, pdf, txt) may change, when this reply offers its write tools: the files, or
/// (none) the tools that make a new one — not for Excel, Word and PPT with nothing to read, whose own part says so
/// (mod.rs `excel_line`, `word_line`, `slides_lines`).
pub fn engine_note(tools: &[Value], engine: &str, files: &[Editable]) -> String {
    let cat = enginekit::known();
    let names: Vec<&str> = tools.iter().filter_map(|t| t["function"]["name"].as_str()).collect();
    let (makes, changes): (Vec<&str>, Vec<&str>) = names.iter().copied().filter(|n| cat.lands(n) && cat.engine_of(n) == Some(engine)).partition(|n| cat.makes_new(n));
    let (kind, reads) = match engine {
        "word" => ("Word", "word_read"),
        "excel" => ("表格", "excel_read"),
        "ppt" => ("PPT", "ppt_read"),
        "pdf" => ("PDF", ""),
        _ => ("文字文件", ""),
    };
    let mine: Vec<Editable> = of_engine(files, engine).cloned().collect();
    if !mine.is_empty() && !changes.is_empty() {
        return CAN_CHANGE.replace("〔种类〕", kind).replace("〔文件〕", &listed(&mine));
    }
    if makes.is_empty() || !(reads.is_empty() || names.contains(&reads)) {
        return String::new();
    }
    ONLY_NEW.replace("〔种类〕", kind).replace("〔新建〕", &makes.join("、"))
}

/// The question's files in the system message: what each toolbox may change, then `images` (files.rs `images_note`).
pub fn files_note(tools: &[Value], files: &[Editable], images: &str) -> String {
    let notes = ["txt", "word", "excel", "ppt", "pdf"].map(|e| engine_note(tools, e, files));
    let images = if tools.iter().any(|t| t["function"]["name"] == "pdf_read") && images.contains("（PDF，能按页看）") {
        if images.contains(" 张图）") { "- 非 PDF 文档里的图片用 pomelo_file 的 view=images 列出，再用 view=look 看" } else { "" }
    } else { images };
    let lines: Vec<&str> = notes.iter().map(String::as_str).chain([images]).filter(|n| !n.is_empty()).collect();
    if lines.is_empty() { String::new() } else { format!("【这次的文件】\n{}", lines.join("\n")) }
}

fn files_that(youzi: &Connection, search: Option<&Connection>, sources: &[Source], legacy: Option<&work::Target>, kb: Option<&Scope>, fits: &dyn Fn(&str) -> bool) -> Vec<Editable> {
    let mut out: Vec<Editable> = vec![];
    let mut add = |name: String, path: String, from: String| {
        if fits(&path) && Path::new(&path).is_file() && !crate::youzi::assistants::janitor::rules::sealed(&path) && !out.iter().any(|e| e.path == path) {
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
            add(s.name.clone(), p, "附件".into());
        }
    }
    if let Some(t) = legacy {
        add(t.name.clone(), t.path.clone(), "要改的文件".into());
    }
    if let (Some(search), Some(scope)) = (search, kb) {
        for l in knowledge::listed(search, scope).unwrap_or_default().into_iter().filter(|l| l.source.kind == "folder" && l.error.is_none()) {
            if let Ok(full) = knowledge::file_path(&l.source, &l.path) {
                add(l.shown.clone(), full.display().to_string(), format!("{FROM_KB}{}", l.library));
            }
        }
    }
    out
}

/// The file `want` names: its name, its path, or a part of its name (one; skills/mod.rs `pick_file`).
pub fn pick<'a>(files: &'a [Editable], want: &str) -> Result<&'a Editable, String> {
    if files.is_empty() {
        return Err("这个问题没有能改的这类文件（附件要从访达拖进来或点选；知识库里的也行）".into());
    }
    let names = |list: &[&Editable]| list.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join("、");
    match super::pick_file(files, want, |f, w| f.name == w || f.path == w, |f| f.name.as_str()) {
        super::Picked::One(f) => Ok(f),
        super::Picked::Unsaid => Err(format!("file 写文件名（有：{}）", names(&files.iter().collect::<Vec<_>>()))),
        super::Picked::Nothing => Err(format!("没有「{}」（能改的：{}）", want.trim(), names(&files.iter().collect::<Vec<_>>()))),
        super::Picked::Many(many) => Err(format!("有 {} 个文件对得上，file 写完整的名字：{}", many.len(), names(&many))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::files::tests::add;
    use crate::youzi::store::tests::memory_db;

    fn drafts_ext(name: &str) -> &str {
        name.rsplit('.').next().unwrap_or("")
    }

    fn att(a: i64, name: &str) -> Source {
        Source { kind: Kind::Attachment, artifact: a, ordinal: 0, name: name.into(), label: name.into(), content: String::new(), kb: None, earlier: false }
    }

    /// Only files with an original, of the kinds the engines change; the system message lists them, or names the tools
    /// this reply has that make a new file when there's none.
    #[test]
    fn the_toolboxes_list_what_they_may_change() {
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("toolbox");
        let mut sources = vec![];
        for name in ["求职信.docx", "周报.md", "合同.pdf", "预算.xlsx", "汇报.pptx", "照片.png"] {
            let path = dir.join(name);
            let bytes = match drafts_ext(name) {
                "pdf" => crate::youzi::pdf::tests::sample_pdf(&["x"]),
                "xlsx" => crate::youzi::drafts::tests::sample_xlsx(),
                "pptx" => engine_ppt::samples::all().into_iter().find(|(n, _)| *n == "report.pptx").unwrap().1,
                "docx" => crate::youzi::word::markdown_to_docx("# x", &[]).unwrap(),
                e => format!("# {e}").into_bytes(),
            };
            std::fs::write(&path, &bytes).unwrap();
            let a = add(&c, &dir, name, &bytes);
            files::remember_source(&c, a, &path).unwrap();
            sources.push(att(a, name));
        }
        // a pasted one: no original
        sources.push(att(add(&c, &dir, "截图.md", b"# x"), "截图.md"));
        let all = editable(&c, None, &sources, None, None);
        assert_eq!(all.iter().map(|e| (e.name.as_str(), e.from.as_str())).collect::<Vec<_>>(), [("求职信.docx", "附件"), ("周报.md", "附件"), ("合同.pdf", "附件"), ("预算.xlsx", "附件"), ("汇报.pptx", "附件")]);
        // an extension counts whole: the read-only 「汇报.ppt」 isn't 「汇报.pptx」
        assert!(pick(&all, "汇报.ppt").is_err());
        assert!(["汇报.pptx", "汇报", "报.pptx", "/别处/汇报.pptx"].iter().all(|w| pick(&all, w).is_ok_and(|f| f.name == "汇报.pptx")));
        assert!(fits_ppt("汇报.PPTM") && !fits_ppt("汇报.ppt") && !fits_ppt("汇报.key") && !fits_ppt("汇报.potx"));
        assert_eq!(of_engine(&all, "txt").map(|e| e.name.as_str()).collect::<Vec<_>>(), ["周报.md"]);
        let tools: Vec<Value> = ["pdf_read", "pdf_edit", "pdf_redact", "pdf_split", "txt_edit", "word_create", "word_read"].iter().map(|n| serde_json::json!({ "function": { "name": n } })).collect();
        assert_eq!(engine_note(&tools, "pdf", &all), "- 能改的 PDF，file 写这里的名字：合同.pdf（附件）");
        assert!(engine_note(&tools, "txt", &all).contains("周报.md（附件）"));
        assert_eq!(engine_note(&tools, "pdf", &[]), "- 没有能改的 PDF，只能用 pdf_split 出新文件");
        assert!(engine_note(&tools, "word", &all).contains("只能用 word_create 出新文件"));
        // nothing to read either: its own part of 【技能】 says so
        assert_eq!(engine_note(&tools[..6], "word", &all), "");
        assert_eq!(engine_note(&tools, "excel", &all), "");
        assert_eq!(engine_note(&tools[..1], "pdf", &all), "");
        assert_eq!(files_note(&tools[..1], &all, ""), "");
        let pdf = "- 能看图片的：《合同.pdf》（PDF，能按页看）\n  - 问到图、图表、扫描件时，用 pomelo_file 的 view=images 列出，再用 view=look 看";
        assert_eq!(files_note(&tools[..1], &all, pdf), "");
        assert!(files_note(&[], &all, pdf).contains("合同.pdf"));
        assert_eq!(files_note(&tools[4..5], &all, "- 图"), "【这次的文件】\n- 能改的 文字文件，file 写这里的名字：周报.md（附件）\n- 图");
    }
}
