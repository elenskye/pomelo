//! The file toolboxes' files: what a question may change with the engine's write tools (drafts.rs) — Excel 工具箱
//! (excel_*: .xlsx, .xlsm, .csv, .tsv), Word 工具箱 (word_*: .docx, .docm), PDF 工具箱 (pdf_*: .pdf), 文本工具箱 (txt_*:
//! Markdown, plain text; once Pomelo's own `pomelo_text`, now the engine's). Only files the question has an
//! original of — its attachments added from disk (`artifacts.source_path`), the file an older question picked to
//! change — and the 知识库's files (in place); never any other path.
//! - The system message lists them per toolbox (`engine_note`), when that toolbox's write tools are offered.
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

/// The ones of an engine's kinds (excel, word, pdf, txt).
pub fn of_engine<'a>(files: &'a [Editable], engine: &'a str) -> impl Iterator<Item = &'a Editable> + 'a {
    files.iter().filter(move |f| fits_engine(engine, &f.path))
}

/// What a toolbox may change, for the system message (〔文件〕: the list; 〔工具〕: its tools that change a file, as this
/// reply has them), when its write tools are offered.
pub const EXCEL_NOTE: &str = "- 能改的 Excel（file 写这里的名字）：〔文件〕。〔工具〕这些改文件的工具直接改，这条回答结束时写进文件，用户能一键撤销；文件正在 Excel 里开着或在受保护的地方时，改动放进确认卡片等用户确认（工具结果会说）。";
/// No file to change.
pub const EXCEL_NONE: &str = "- 这个问题没有能改的 Excel 文件（只能用 〔新建〕 新建：存到桌面，用户在对话里明确说了存到哪个文件夹才填 folder）。";
pub const WORD_NOTE: &str = "- 能改的 Word（file 写这里的名字）：〔文件〕。〔工具〕这些改文件的工具直接改，这条回答结束时写进文件，用户能一键撤销；文件正在 Word 里开着或在受保护的地方时，改动放进确认卡片等用户确认（工具结果会说）。";
pub const WORD_NONE: &str = "- 这个问题没有能改的 Word 文件（只能用 〔新建〕 新建：存到桌面，用户在对话里明确说了存到哪个文件夹才填 folder）。";
pub const PPT_NOTE: &str = "- 可改的 PPT，file 填这里的名字\n  - 〔文件〕\n- 〔工具〕在回答结束时写入，Elen 能一键撤销\n  - 文件开着或受保护时等 Elen 确认";
pub const PPT_NONE: &str = "- 用 〔新建〕 新建的 PPT 默认存桌面\n  - 只有 Elen 明确指定文件夹才填 folder";
pub const PDF_NOTE: &str = "- 能改的 PDF（file 写这里的名字）：〔文件〕。〔工具〕直接改，这条回答结束时写进文件，用户能一键撤销；文件在受保护的地方时，改动放进确认卡片等用户确认（工具结果会说）。";
pub const PDF_NONE: &str = "- 这个问题没有能改的 PDF（〔新建〕 做出的新文件存到桌面，用户在对话里明确说了存到哪个文件夹才填 folder）。";
pub const TEXT_NOTE: &str = "- 能改的文字文件（file 写这里的名字）：〔文件〕。〔工具〕直接改，这条回答结束时写进文件，用户能一键撤销；文件在受保护的地方时，改动放进确认卡片等用户确认（工具结果会说）。";
/// The tools the list says to ask about every time (〔工具〕).
pub const ASKS_NOTE: &str = "〔工具〕每次都先放进确认卡片，用户确认后才写；回答里不要说已经改好了。";

/// What a toolbox (`engine`: excel, word, pdf, txt) may change, when this reply offers its write tools: the files and
/// the tools that change them, or (none) the tools that make a new file.
pub fn engine_note(tools: &[Value], engine: &str, files: &[Editable]) -> String {
    let cat = enginekit::known();
    let offered: Vec<&str> = tools.iter().filter_map(|t| t["function"]["name"].as_str()).filter(|n| cat.lands(n) && cat.engine_of(n) == Some(engine)).collect();
    if offered.is_empty() {
        return String::new();
    }
    let changes: Vec<&str> = offered.iter().copied().filter(|n| !cat.makes_new(n)).collect();
    let makes: Vec<&str> = offered.iter().copied().filter(|n| cat.makes_new(n)).collect();
    let (some, none) = match engine {
        "ppt" => (PPT_NOTE, Some(PPT_NONE)),
        "word" => (WORD_NOTE, Some(WORD_NONE)),
        "excel" => (EXCEL_NOTE, Some(EXCEL_NONE)),
        "pdf" => (PDF_NOTE, Some(PDF_NONE)),
        _ => (TEXT_NOTE, None),
    };
    let mine: Vec<Editable> = of_engine(files, engine).cloned().collect();
    if mine.is_empty() || changes.is_empty() {
        return match none.filter(|_| !makes.is_empty()) {
            Some(n) => n.replace("〔新建〕", &makes.join("、")),
            None => String::new(),
        };
    }
    let asks: Vec<&str> = changes.iter().copied().filter(|n| cat.always_asks(n)).collect();
    let mut note = some.replace("〔文件〕", &listed(&mine)).replace("〔工具〕", &changes.join("、"));
    if !asks.is_empty() {
        note.push_str(&ASKS_NOTE.replace("〔工具〕", &asks.join("、")));
    }
    note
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

    /// Only files with an original, of the kinds the engines change; the system message's line names the tools this
    /// reply has (a tool that asks every time said so), or the new-file ones when there's no file.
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
        assert!(fits_ppt("汇报.PPTM") && !fits_ppt("汇报.ppt") && !fits_ppt("汇报.key") && !fits_ppt("汇报.potx"));
        assert_eq!(of_engine(&all, "txt").map(|e| e.name.as_str()).collect::<Vec<_>>(), ["周报.md"]);
        let tools: Vec<Value> = ["pdf_read", "pdf_edit", "pdf_redact", "pdf_split", "txt_edit", "word_create"].iter().map(|n| serde_json::json!({ "function": { "name": n } })).collect();
        let pdf = engine_note(&tools, "pdf", &all);
        assert!(pdf.contains("合同.pdf（附件）") && pdf.contains("pdf_edit、pdf_redact") && !pdf.contains("pdf_split") && pdf.contains("pdf_redact每次都先放进确认卡片"), "{pdf}");
        assert!(engine_note(&tools, "txt", &all).contains("周报.md（附件）"));
        assert_eq!(engine_note(&tools, "pdf", &[]), "- 这个问题没有能改的 PDF（pdf_split 做出的新文件存到桌面，用户在对话里明确说了存到哪个文件夹才填 folder）。");
        assert!(engine_note(&tools, "word", &all).contains("只能用 word_create 新建"));
        assert_eq!(engine_note(&tools, "excel", &all), "");
        assert_eq!(engine_note(&tools[..1], "pdf", &all), "");
    }
}
