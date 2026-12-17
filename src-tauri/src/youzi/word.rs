//! Word (.docx) that Pomelo makes or reads itself, through the built-in engine-word (2.1.0; 柚子's own Word
//! tools are the installed `engine`'s, drafts.rs). Callers run these off the main thread (spawn_blocking).
//! - `markdown_to_docx`: a reply as a document (保存为 Word, Rater's 速查卡): the engine's Markdown reader and
//!   `create`, the cited sources under 「出处」 at the end. Its look is Pomelo's from before 2.1.0, given to the
//!   engine as a small template (`template`): 苹方 / Helvetica Neue 11 pt, 标题 1–3 16 / 14 / 12 pt, 引用 grey
//!   italic, 代码 Menlo on #F2F0EC, grid tables in #BFBFBF, A4 with 2.54 cm margins. `$…$` is a real formula.
//! - `text`: a document's body for the model: a paragraph a line with the engine's marks (# heading, - / 1.
//!   list, **bold**, *italic*, <u>underline</u>), a table a line per row 「| 格 | 格 |」, empty lines left out.
//! - `body`: an attachment's text (files.rs): .docx as `text` (so its headings cut the segments); .doc, .rtf, .odt
//!   the engine reads as plain text (it borrows macOS `textutil` for those). Pages is refused here: the engine would
//!   borrow Pages through AppleScript.
//! - `paragraphs`, `fill_lines`: Seeker's resume from a template — its body paragraphs by the engine's numbers
//!   (from 1), and the body replaced by lines each written like paragraph N (the engine's `fill` with `lines`).

use engine_word::neutral::{self, Font};
use engine_word::read::{Container, Parts};
use engine_word::{create, fill, Cancel, Document, ReadOptions, View};
use std::io::Write;

fn err(e: engine_word::Error) -> String {
    e.to_string()
}

// ---------- a reply as a document ----------

/// The look for the styles the template leaves to the engine (标题 4–6, links, notes…): the template's fonts and colours.
fn look() -> neutral::Look {
    let font = Font { latin: "Helvetica Neue".into(), east_asia: "PingFang SC".into() };
    let mut look = neutral::Look { size_pt: 11.0, line: 1.3, ..Default::default() };
    look.fonts = neutral::Fonts { body: font.clone(), heading: font, title: None, code: "Menlo".into() };
    look.colors.soft = Some("#666666".into());
    look.colors.code = Some("#F2F0EC".into());
    look.colors.line = Some("#BFBFBF".into());
    look.colors.accent = Some("#BFBFBF".into());
    look.page.margins_cm = neutral::Margins { top: 2.54, right: 2.54, bottom: 2.54, left: 2.54 };
    look
}

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

/// Pomelo's styles, named as the engine looks them up (Word's own names; 代码, 行内代码, 细线表格, 表格文字 are the engine's).
fn styles() -> String {
    let heading = |n: u32, size: u32| {
        format!(
            r#"<w:style w:type="paragraph" w:styleId="Heading{n}"><w:name w:val="heading {n}"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="{}" w:after="120"/><w:outlineLvl w:val="{}"/></w:pPr><w:rPr><w:b/><w:sz w:val="{size}"/></w:rPr></w:style>"#,
            if n == 1 { 360 } else { 240 },
            n - 1
        )
    };
    let border = |side: &str| format!(r#"<w:{side} w:val="single" w:sz="4" w:space="0" w:color="BFBFBF"/>"#);
    let borders: String = ["top", "left", "bottom", "right", "insideH", "insideV"].map(border).concat();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Helvetica Neue" w:hAnsi="Helvetica Neue" w:eastAsia="PingFang SC" w:cs="Helvetica Neue"/><w:sz w:val="22"/><w:lang w:val="en-US" w:eastAsia="zh-CN"/></w:rPr></w:rPrDefault><w:pPrDefault><w:pPr><w:spacing w:after="120" w:line="312" w:lineRule="auto"/></w:pPr></w:pPrDefault></w:docDefaults><w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:qFormat/></w:style>{}{}{}<w:style w:type="paragraph" w:styleId="Quote"><w:name w:val="Quote"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:ind w:left="567"/></w:pPr><w:rPr><w:i/><w:color w:val="666666"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Code"><w:name w:val="代码"/><w:basedOn w:val="Normal"/><w:pPr><w:spacing w:after="0" w:line="264" w:lineRule="auto"/><w:shd w:val="clear" w:color="auto" w:fill="F2F0EC"/></w:pPr><w:rPr><w:rFonts w:ascii="Menlo" w:hAnsi="Menlo"/><w:sz w:val="18"/></w:rPr></w:style><w:style w:type="character" w:styleId="CodeChar"><w:name w:val="行内代码"/><w:rPr><w:rFonts w:ascii="Menlo" w:hAnsi="Menlo"/><w:shd w:val="clear" w:color="auto" w:fill="F2F0EC"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="ListParagraph"><w:name w:val="List Paragraph"/><w:basedOn w:val="Normal"/><w:qFormat/><w:pPr><w:spacing w:after="60"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="TableText"><w:name w:val="表格文字"/><w:basedOn w:val="Normal"/></w:style><w:style w:type="table" w:styleId="TableGrid"><w:name w:val="细线表格"/><w:tblPr><w:tblBorders>{borders}</w:tblBorders><w:tblCellMar><w:left w:w="100" w:type="dxa"/><w:right w:w="100" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style></w:styles>"#,
        heading(1, 32),
        heading(2, 28),
        heading(3, 24)
    )
}

/// The template: Pomelo's styles and an A4 page (2.54 cm margins); no numbering (the engine writes its lists).
fn template() -> Result<Vec<u8>, String> {
    let parts = [
        ("[Content_Types].xml", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/><Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>"#.to_string()),
        ("_rels/.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_string()),
        ("word/_rels/document.xml.rels", r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#.to_string()),
        ("word/document.xml", format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document {W}><w:body><w:p/><w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="708" w:footer="708" w:gutter="0"/></w:sectPr></w:body></w:document>"#)),
        ("word/styles.xml", styles()),
    ];
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in parts {
        w.start_file(name, opts).map_err(|e| e.to_string())?;
        w.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    Ok(w.finish().map_err(|e| e.to_string())?.into_inner())
}

/// A reply (Markdown) as a .docx; `sources`: lines listed under 「出处」 at the end (none: no section).
pub fn markdown_to_docx(md: &str, sources: &[String]) -> Result<Vec<u8>, String> {
    let sources: Vec<String> = sources.iter().map(|s| s.replace('\n', " ")).collect();
    let mut doc = neutral::from_markdown(md, &sources);
    doc.look = look();
    let opts = create::Options { template: Some(template()?), ..Default::default() };
    create::docx(&doc, &opts).map(|c| c.bytes).map_err(err)
}

// ---------- reading ----------

fn read(bytes: &[u8], view: View) -> Result<engine_word::Reading, String> {
    read_doc(&Document::open(bytes).map_err(err)?, view)
}

fn read_doc(doc: &Document, view: View) -> Result<engine_word::Reading, String> {
    doc.read(&ReadOptions { from: 1, limit: usize::MAX, max_chars: usize::MAX, parts: Parts::BODY, view }).map_err(err)
}

/// An attached Word file's text (see the top): (text, whether it is `text`'s Markdown-like marks).
pub fn body(bytes: &[u8]) -> Result<(String, bool), String> {
    use engine_word::Format;
    let bad = || "读不了这个 Word 文件，可能已损坏或加了密码".to_string();
    match engine_word::sniff(bytes) {
        Format::Docx => Ok((marked(&read_doc(&Document::open(bytes).map_err(|_| bad())?, View::Marked)?), true)),
        Format::Doc | Format::Rtf | Format::Odt => {
            let t = engine_word::legacy::text(bytes, &Cancel::new()).map_err(|_| bad())?;
            Ok((t.text.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{000c}'], "\n"), false))
        }
        Format::Encrypted => Err("这个 Word 文件加了密码，读不了".into()),
        _ => Err(bad()),
    }
}

/// The body for the model (see the top): a paragraph a line, a table a line per row.
pub fn text(bytes: &[u8]) -> Result<String, String> {
    Ok(marked(&read(bytes, View::Marked)?))
}

fn marked(reading: &engine_word::Reading) -> String {
    let mut lines: Vec<String> = vec![];
    // the table row being read: (table, row), its cells (col, text)
    let mut row: Option<((usize, usize), Vec<(usize, String)>)> = None;
    let flush = |lines: &mut Vec<String>, row: &mut Option<((usize, usize), Vec<(usize, String)>)>| {
        if let Some((_, cells)) = row.take().filter(|(_, c)| c.iter().any(|(_, t)| !t.is_empty())) {
            lines.push(format!("| {} |", cells.into_iter().map(|c| c.1).collect::<Vec<_>>().join(" | ")));
        }
    };
    for p in reading.paras.iter().filter(|p| !p.copy) {
        let t = p.text.trim();
        match p.container {
            Container::Table { table, row: r, col } => {
                if row.as_ref().is_some_and(|(at, _)| *at != (table, r)) {
                    flush(&mut lines, &mut row);
                }
                let cells = &mut row.get_or_insert_with(|| ((table, r), vec![])).1;
                match cells.last_mut() {
                    Some((c, text)) if *c == col => {
                        if !t.is_empty() {
                            *text = [text.as_str(), t].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ");
                        }
                    }
                    _ => cells.push((col, t.to_string())),
                }
            }
            _ => {
                flush(&mut lines, &mut row);
                if !t.is_empty() {
                    lines.push(t.to_string());
                }
            }
        }
    }
    flush(&mut lines, &mut row);
    lines.join("\n")
}

// ---------- Seeker: a resume from the template ----------

/// The template's body paragraphs as plain text, paragraph N at N - 1 (None: a blank one).
pub fn paragraphs(bytes: &[u8]) -> Result<Vec<Option<String>>, String> {
    let reading = read(bytes, View::Plain)?;
    let mut out = vec![None; reading.total];
    for p in &reading.paras {
        if let Some(slot) = p.para.checked_sub(1).and_then(|i| out.get_mut(i)) {
            *slot = (!p.plain.trim().is_empty()).then(|| p.plain.clone());
        }
    }
    if out.iter().all(Option::is_none) {
        return Err("模板里没有文字".into());
    }
    Ok(out)
}

/// The template with its body replaced by `lines` (paragraph number, text), each written like that paragraph
/// (`\t` columns, `**粗体**`, an empty text a blank paragraph); every other part stays as it is.
pub fn fill_lines(template: &[u8], lines: &[(usize, String)]) -> Result<Vec<u8>, String> {
    let doc = Document::open(template).map_err(err)?;
    let lines = lines.iter().map(|(like, text)| fill::Line { like: *like, text: text.clone() }).collect();
    let args = fill::FillArgs { lines: Some(lines), ..Default::default() };
    fill::apply(&doc, &args, &Cancel::new()).map(|f| f.bytes).map_err(err)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Text of a .docx through macOS's own reader (proves Word-like apps can open it).
    pub fn textutil_text(dir: &std::path::Path, data: &[u8]) -> String {
        let p = dir.join("check.docx");
        std::fs::write(&p, data).unwrap();
        let out = std::process::Command::new("/usr/bin/textutil").args(["-convert", "txt", "-stdout"]).arg(&p).output().unwrap();
        assert!(out.status.success());
        String::from_utf8_lossy(&out.stdout).to_string()
    }

    /// A part of a .docx as text.
    pub fn part(data: &[u8], name: &str) -> String {
        use std::io::Read;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).unwrap();
        let mut out = String::new();
        zip.by_name(name).unwrap().read_to_string(&mut out).unwrap();
        out
    }

    /// A reply keeps its structure and Pomelo's look; a formula is a real one.
    #[test]
    fn a_report_opens_with_its_structure_and_look() {
        let dir = crate::db::tests::temp_dir("word-report");
        let md = "# 租房调研\n\n结论：选朝阳那套 [1]。\n第二行。\n\n## 比较\n\n| 房子 | 月租 |\n|---|---|\n| 朝阳 | 6500 |\n| 海淀 | 5200 |\n\n- 采光好\n  - 朝南\n- 通勤 35 分钟\n\n1. 先签合同\n2. 再搬家\n\n> 中介说可以再谈。\n\n```\nrent = 6500\n```\n\n押金 $d = 2r$。\n";
        let data = markdown_to_docx(md, &["[1] 看房记录.md · 结论".into()]).unwrap();
        let shown = textutil_text(&dir, &data);
        for want in ["租房调研", "结论：选朝阳那套 [1]。", "第二行。", "比较", "朝阳", "6500", "采光好", "朝南", "先签合同", "中介说可以再谈。", "rent = 6500", "出处", "[1] 看房记录.md · 结论"] {
            assert!(shown.contains(want), "missing {want} in {shown}");
        }
        assert_eq!(text(&data).unwrap(), "# 租房调研\n结论：选朝阳那套 [1]。\n第二行。\n## 比较\n| **房子** | **月租** |\n| 朝阳 | 6500 |\n| 海淀 | 5200 |\n- 采光好\n- 朝南\n- 通勤 35 分钟\n1. 先签合同\n1. 再搬家\n中介说可以再谈。\nrent = 6500\n押金 $d=2r$。\n# 出处\n[1] 看房记录.md · 结论");
        let xml = part(&data, "word/document.xml");
        for has in [r#"<w:pStyle w:val="Quote"/>"#, r#"<w:pStyle w:val="Code"/>"#, r#"<w:tblStyle w:val="TableGrid"/>"#, r#"<w:ilvl w:val="1"/>"#, "<m:oMath>", r#"<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440""#] {
            assert!(xml.contains(has), "{has}");
        }
        let styles = part(&data, "word/styles.xml");
        for kept in [r#"w:eastAsia="PingFang SC""#, r#"<w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/><w:pPr><w:keepNext/><w:spacing w:before="360" w:after="120"/><w:outlineLvl w:val="0"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/>"#, r#"<w:insideV w:val="single" w:sz="4" w:space="0" w:color="BFBFBF"/>"#, r#"<w:i/><w:color w:val="666666"/>"#] {
            assert!(styles.contains(kept), "{kept}");
        }
    }
}
