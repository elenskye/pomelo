//! More kinds of files for 柚子, turned into what files.rs stores:
//! - Word (.docx / .doc / .rtf / .odt): engine-word (word.rs `body`).
//! - PowerPoint (.pptx): each slide's text (the zip's `ppt/slides/slideN.xml`, `<a:t>` runs, one line
//!   per paragraph), one segment per slide.
//! - Tables (engine-excel, built in): .xlsx / .xlsm / .xls / .xlsb / .ods, CSV and TSV (the engine finds the
//!   encoding and the separator; cells as they show, a formula's last result). Each worksheet's rows with content,
//!   numbered by their row in the file (as Excel shows them); the header row the engine guesses goes on top (none:
//!   the column letters). Up to `BIG_ROWS` data rows the whole table is sent; a bigger one stores only its header and
//!   first `PREVIEW_ROWS` rows, saying to read the rest with excel_read / excel_find (when the engine's list has them).
//! - Web pages: the article's text as Markdown (the installed engine's web_extract, on a temporary copy of the
//!   fetched page; its encoding from the header); the copy is that text, with the address kept.
//! - Images (PNG / JPEG / GIF / WebP / HEIC): no text; sent to cloud models only (the mock is told
//!   it can't see it). Shrunk to `MAX_SIDE` px on the long side first (macOS `sips`); HEIC → JPEG.
//! - Images inside documents: a Word / PowerPoint file's own images (from its zip, placed by the text near
//!   them or their slide; vector ones can't be sent); a PDF is looked at page by page, drawn whole (`image_pages` says
//!   which hold images). Listed by `images_text`, sent by `look_at`; skills/files.rs and knowledge.rs offer them.

use super::files::Segment;
use std::io::Read;
use std::path::Path;
use std::process::Command;

pub const BIG_ROWS: usize = 200;
pub const PREVIEW_ROWS: usize = 50;
/// Long side of an image as sent.
pub const MAX_SIDE: u32 = 1568;
const SEGMENT_CHARS: usize = 6000;
const MAX_CELL: usize = 200;

// ---------- PowerPoint ----------

/// Each slide's text, in slide order (an empty slide is an empty string).
pub fn pptx_slides(data: &[u8]) -> Result<Vec<String>, String> {
    let bad = || "读不了这个 PowerPoint 文件，可能已损坏或加了密码".to_string();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| bad())?;
    let mut slides: Vec<(u32, String)> = (0..zip.len())
        .filter_map(|i| {
            let name = zip.name_for_index(i)?.ok()?.to_string();
            let n: u32 = name.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse().ok()?;
            Some((n, name))
        })
        .collect();
    if slides.is_empty() {
        return Err(bad());
    }
    slides.sort();
    let mut out = vec![];
    for (_, name) in slides {
        let mut xml = String::new();
        zip.by_name(&name).map_err(|_| bad())?.take(20 * 1024 * 1024).read_to_string(&mut xml).map_err(|_| bad())?;
        out.push(slide_text(&xml));
    }
    Ok(out)
}

/// The character an XML reference names (`amp`, `#20013`, `#x4e2d`).
fn char_of(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        n => {
            let n = n.strip_prefix('#')?;
            let hex = n.strip_prefix('x').or_else(|| n.strip_prefix('X'));
            hex.map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32)
        }
    }
}

/// An SVG's own words: its `<text>`s and the HTML in its `<foreignObject>`s (Mermaid, draw.io), a line per text,
/// paragraph or `<tspan>` moved down; "" when it has none (drawn as outlines, or no words at all).
pub fn svg_text(xml: &str) -> String {
    use quick_xml::events::Event;
    let mut r = quick_xml::Reader::from_str(xml);
    let (mut lines, mut line, mut inside, mut hidden) = (vec![], String::new(), 0usize, 0usize);
    let mut end_line = |line: &mut String| {
        let l = std::mem::take(line).split_whitespace().collect::<Vec<_>>().join(" ");
        if !l.is_empty() {
            lines.push(l);
        }
    };
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) => match e.local_name().as_ref() {
                "text" | "foreignObject" => inside += 1,
                "style" | "script" | "title" | "desc" => hidden += 1,
                "tspan" if attr(&e, "dy").or_else(|| attr(&e, "y")).is_some() => end_line(&mut line),
                _ => {}
            },
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                "text" | "foreignObject" => {
                    inside = inside.saturating_sub(1);
                    end_line(&mut line);
                }
                "style" | "script" | "title" | "desc" => hidden = hidden.saturating_sub(1),
                "p" | "div" | "li" | "td" => end_line(&mut line),
                _ => {}
            },
            Ok(Event::Empty(e)) if e.local_name().as_ref() == "br" => end_line(&mut line),
            Ok(Event::Text(t)) if inside > 0 && hidden == 0 => line.push_str(&t.into_inner()),
            Ok(Event::CData(t)) if inside > 0 && hidden == 0 => line.push_str(&t.into_inner()),
            Ok(Event::GeneralRef(e)) if inside > 0 && hidden == 0 => line.extend(char_of(&e.into_inner())),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    end_line(&mut line);
    lines.join("\n")
}

/// `<a:t>` runs joined, one line per `<a:p>` paragraph.
fn slide_text(xml: &str) -> String {
    use quick_xml::events::Event;
    let is = |n: quick_xml::name::LocalName, s: &str| AsRef::<str>::as_ref(&n) == s;
    let mut r = quick_xml::Reader::from_str(xml);
    let (mut lines, mut line, mut in_text) = (vec![], String::new(), false);
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) if is(e.local_name(), "t") => in_text = true,
            Ok(Event::End(e)) if is(e.local_name(), "t") => in_text = false,
            Ok(Event::End(e)) if is(e.local_name(), "p") => {
                let l = std::mem::take(&mut line);
                if !l.trim().is_empty() {
                    lines.push(l.trim().to_string());
                }
            }
            Ok(Event::Empty(e)) if is(e.local_name(), "br") => line.push(' '),
            Ok(Event::Text(t)) if in_text => line.push_str(&t.into_inner()),
            Ok(Event::GeneralRef(e)) if in_text => line.extend(char_of(&e.into_inner())),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    if !line.trim().is_empty() {
        lines.push(line.trim().to_string());
    }
    lines.join("\n")
}

// ---------- tables ----------

#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    /// The header row's cells (none found: the column letters).
    pub header: Vec<String>,
    /// The data rows: (row in the file, cells); trailing empty columns dropped.
    pub rows: Vec<(u32, Vec<String>)>,
}

impl Sheet {
    pub fn data_rows(&self) -> usize {
        self.rows.len()
    }
}

pub fn is_table(ext: &str) -> bool {
    matches!(ext, "xlsx" | "xlsm" | "xls" | "xlsb" | "ods" | "csv" | "tsv")
}

/// A document Word 工具箱 reads (engine word_read: Word's own, and .doc, .rtf, .odt).
pub fn is_doc(ext: &str) -> bool {
    matches!(ext, "docx" | "docm" | "dotx" | "dotm" | "doc" | "rtf" | "odt")
}

/// Decks read by the installed engine.
pub fn is_slides(ext: &str) -> bool {
    matches!(ext, "pptx" | "pptm" | "potx" | "ppt" | "key")
}

/// Every worksheet with content of a spreadsheet, CSV or TSV file (engine-excel).
pub fn read_table(path: &Path, _ext: &str) -> Result<Vec<Sheet>, String> {
    use engine_excel::{Book, Open, SheetKind};
    let data = std::fs::read(path).map_err(|e| format!("无法读取文件：{e}"))?;
    let name = path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "表".into());
    let book = Book::open(&data, &Open::new(&name)).map_err(|e| format!("读不了这个表格文件：{e}"))?;
    let mut out = vec![];
    for (idx, info) in book.sheets.iter().enumerate() {
        if info.kind != SheetKind::Worksheet {
            continue;
        }
        let grid = book.grid_at(idx).map_err(|e| format!("读不了这个表格文件：{e}"))?;
        let width = grid.rows.iter().map(|r| r.cells.iter().rposition(|c| !c.trim().is_empty()).map_or(0, |i| i + 1)).max().unwrap_or(0);
        if width == 0 {
            continue;
        }
        let fit = |cells: &[String]| -> Vec<String> { (0..width).map(|i| cell(cells.get(i).map_or("", String::as_str))).collect() };
        let header = match grid.header_row.and_then(|h| grid.rows.iter().find(|r| r.row == h)) {
            Some(h) => fit(&h.cells),
            None => (0..width as u32).map(|i| engine_excel::addr::col_name(grid.first_col + i)).collect(),
        };
        let rows = grid.rows.iter().filter(|r| Some(r.row) != grid.header_row).map(|r| (r.row, fit(&r.cells))).collect();
        out.push(Sheet { name: info.name.clone(), header, rows });
    }
    if out.is_empty() {
        return Err("表格是空的，没有可以读取的内容".into());
    }
    Ok(out)
}

fn cell(s: &str) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ").replace('|', "/");
    if flat.chars().count() > MAX_CELL {
        format!("{}…", flat.chars().take(MAX_CELL).collect::<String>())
    } else {
        flat
    }
}

fn line(cells: &[String]) -> String {
    format!("| {} |", cells.join(" | "))
}

fn header(s: &Sheet) -> String {
    format!("{}\n|{}", line(&s.header), " --- |".repeat(s.header.len().max(1)))
}

/// Data row `i` (0-based) with its row in the file in front.
fn numbered(s: &Sheet, i: usize) -> String {
    format!("{}. {}", s.rows[i].0, line(&s.rows[i].1))
}

/// Where a big table's other rows are (the engine's tools, when its list has them).
fn rest_of(file: &str, sheet: &str) -> String {
    let cat = super::skills::enginekit::known();
    match (cat.has("excel_read"), cat.has("excel_find")) {
        (true, true) => format!("其他行没有给出：要看用 excel_read 按行号读、excel_find 按字找（file 填「{file}」，sheet 填「{sheet}」）。"),
        (true, false) => format!("其他行没有给出：要看用 excel_read 按行号读（file 填「{file}」，sheet 填「{sheet}」）。"),
        (false, true) => format!("其他行没有给出：要找用 excel_find（file 填「{file}」，sheet 填「{sheet}」）。"),
        _ => "其他行没有给出。".into(),
    }
}

/// Segments for the stored copy and the total data rows. Small tables: every row (cut every
/// `SEGMENT_CHARS`, each piece with the header). Big ones: the header and the first rows only.
/// `whole`: every row even of a big table (知识库). Row numbers are the file's.
pub fn table_segments(sheets: &[Sheet], file: &str, whole: bool) -> (Vec<Segment>, i64) {
    let total: usize = sheets.iter().map(Sheet::data_rows).sum();
    let mut out = vec![];
    let mut push = |heading: String, content: String| out.push(Segment { ordinal: out.len() as i64, page_start: None, page_end: None, heading: Some(heading), content });
    for s in sheets {
        let n = s.data_rows();
        let cols = s.header.len();
        if total > BIG_ROWS && !whole {
            let shown = n.min(PREVIEW_ROWS);
            let rows: Vec<String> = (0..shown).map(|i| numbered(s, i)).collect();
            let more = if n > shown { rest_of(file, &s.name) } else { String::new() };
            push(format!("表「{}」", s.name), format!("表「{}」共 {n} 行 {cols} 列，这里是表头和前 {shown} 行（行号在前）。{more}\n{}\n{}", s.name, header(s), rows.join("\n")));
            continue;
        }
        let mut start = 0;
        loop {
            let mut rows = vec![];
            let mut size = header(s).chars().count();
            let mut i = start;
            while i < n {
                let l = numbered(s, i);
                if !rows.is_empty() && size + l.chars().count() > SEGMENT_CHARS {
                    break;
                }
                size += l.chars().count() + 1;
                rows.push(l);
                i += 1;
            }
            let range = match (s.rows.get(start), i.checked_sub(1).and_then(|e| s.rows.get(e))) {
                _ if n == 0 => "只有表头".to_string(),
                _ if start == 0 && i == n => format!("共 {n} 行"),
                (Some(a), Some(b)) => format!("第 {}–{} 行，共 {n} 行", a.0, b.0),
                _ => format!("共 {n} 行"),
            };
            push(format!("表「{}」", s.name), format!("表「{}」（{range}，{cols} 列）\n{}\n{}", s.name, header(s), rows.join("\n")));
            if i >= n {
                break;
            }
            start = i;
        }
    }
    (out, total as i64)
}

// ---------- web pages ----------

/// (title, the article as Markdown) of a fetched page (`html`: its bytes as they came, `content_type`: the header, for the
/// encoding): the engine's web_extract on a temporary copy (the installed `engine`, enginekit.rs; local, nothing sent).
pub fn web_article(html: &[u8], url: &str, content_type: &str, mode: super::Mode) -> Result<(String, String), String> {
    use super::skills::enginekit;
    web_article_with(&enginekit::catalog(), html, url, content_type, enginekit::app_and_ledger(mode))
}

/// `web_article` with a given list and ledger (tests: the installed engine's, their own ledger).
pub fn web_article_with(cat: &super::skills::enginekit::Catalog, html: &[u8], url: &str, content_type: &str, who: super::skills::enginekit::Who) -> Result<(String, String), String> {
    use super::skills::enginekit::{self, Allowed, Keys};
    use engine_core::runtime::Called;
    const NO_ARTICLE: &str = "这个网页找不到正文（可能要登录，或者内容是脚本生成的）";
    if !cat.has("web_extract") {
        return Err(format!("读网页要装好的 engine（{}）", cat.problem.clone().unwrap_or_else(|| "清单里没有 web_extract".into())));
    }
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!("pomelo-web-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    std::fs::create_dir_all(&dir).map_err(|e| format!("没能准备网页：{e}"))?;
    let path = dir.join("page.html");
    let read = (|| {
        std::fs::write(&path, html).map_err(|e| format!("没能准备网页：{e}"))?;
        let allowed = [Allowed { id: "page.html".into(), path: path.clone(), artifact: None, kb: None }];
        let mut args = serde_json::json!({ "file": "page.html", "url": url, "max_chars": 200_000 });
        if !content_type.is_empty() {
            args["content_type"] = serde_json::json!(content_type);
        }
        let (mut title, mut text) = (String::new(), String::new());
        // a long article comes in parts (`next`: where to go on), at most a million characters
        for _ in 0..5 {
            match enginekit::call_with(cat, "web_extract", &args, &allowed, &Keys::default(), who.clone(), false, &|| false)? {
                Called::Done(out) => {
                    if title.is_empty() {
                        title = out.data["title"].as_str().unwrap_or("").trim().to_string();
                    }
                    text.push_str(out.data["markdown"].as_str().unwrap_or(""));
                    match out.next.as_ref().and_then(|n| n.as_object()) {
                        Some(next) if out.data["truncated"] == true => next.iter().for_each(|(k, v)| args[k] = v.clone()),
                        _ => break,
                    }
                }
                Called::Failed(e) => {
                    return Err(match e.kind.as_str() {
                        "not_web" => "这个网址不是网页（可以下载下来当文件添加）".into(),
                        "bot_check" => "这个网站挡了程序，要在浏览器里打开".into(),
                        "no_article" => NO_ARTICLE.into(),
                        _ => format!("没读成这个网页：{}", e.message),
                    })
                }
                Called::Quote { .. } => return Err("没读成这个网页".into()),
            }
        }
        Ok((title, text.trim().to_string()))
    })();
    let _ = std::fs::remove_dir_all(&dir);
    let (title, text) = read?;
    if text.chars().count() < 20 {
        return Err(NO_ARTICLE.into());
    }
    Ok((title, text))
}

// ---------- images ----------

pub fn image_type(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" | "heif" => "image/heic",
        "avif" => "image/avif",
        "tif" | "tiff" => "image/tiff",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// (width, height) by `sips`.
pub(crate) fn size_of(path: &Path) -> Option<(u32, u32)> {
    let out = Command::new("/usr/bin/sips").args(["-g", "pixelWidth", "-g", "pixelHeight"]).arg(path).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    // (an SVG's come with decimals)
    let get = |k: &str| text.lines().find_map(|l| l.trim().strip_prefix(k).map(|v| v.trim().parse::<f64>().ok().map(|n| n.round() as u32))).flatten();
    Some((get("pixelWidth:")?, get("pixelHeight:")?))
}

/// The image as sent: (media type, base64). Shrunk to `MAX_SIDE`, big ones and the kinds models don't take made JPEG (an
/// SVG PNG), in a temporary copy (`tmp_dir`), never the stored one.
pub fn image_for_model(path: &Path, media: &str, tmp_dir: &Path) -> Result<(String, String), String> {
    converted(path, media, MAX_SIDE, tmp_dir).map(|(media_type, data)| (media_type, base64(&data)))
}

/// `image_for_model`'s bytes, at most `side` px (an SVG drawn that big when it's more than a model gets, for 本机识别).
pub fn converted(path: &Path, media: &str, side: u32, tmp_dir: &Path) -> Result<(String, Vec<u8>), String> {
    let (w, h) = size_of(path).unwrap_or((0, 0));
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let svg = media == "image/svg+xml";
    let converted = matches!(media, "image/heic" | "image/avif" | "image/tiff" | "image/bmp");
    let shrink = w.max(h) > side || (svg && side > MAX_SIDE);
    if !svg && !converted && !shrink && bytes <= 4 * 1024 * 1024 {
        let data = std::fs::read(path).map_err(|e| format!("读不了图片：{e}"))?;
        return Ok((media.to_string(), data));
    }
    std::fs::create_dir_all(tmp_dir).map_err(|e| format!("没能准备图片：{e}"))?;
    let jpeg = !svg && (converted || bytes > 4 * 1024 * 1024 || media == "image/gif" || media == "image/webp");
    let out = tmp_dir.join(format!("send-{}-{side}.{}", std::process::id(), if jpeg { "jpg" } else { "png" }));
    let mut cmd = Command::new("/usr/bin/sips");
    if shrink {
        cmd.args(["-Z", &side.to_string()]);
    }
    if jpeg {
        cmd.args(["-s", "format", "jpeg", "-s", "formatOptions", "85"]);
    } else if svg {
        cmd.args(["-s", "format", "png"]);
    }
    // paths are absolute (never taken for an option)
    let ok = cmd.arg(path).arg("--out").arg(&out).output().map(|o| o.status.success()).unwrap_or(false);
    let data = if ok { std::fs::read(&out).ok() } else { None };
    let _ = std::fs::remove_file(&out);
    let data = data.ok_or("没能缩小这张图片")?;
    Ok((if jpeg { "image/jpeg" } else if svg { "image/png" } else { media }.to_string(), data))
}

// ---------- images inside documents ----------

/// An image a Word or PowerPoint file holds, or a PDF page with images.
#[derive(Debug, Clone, PartialEq)]
pub struct Embedded {
    /// Where it is, for the model and the citation.
    pub place: String,
    /// Its part of the zip (Word, PowerPoint).
    pub part: String,
    /// Its page (1-based; PDF).
    pub page: Option<usize>,
    /// None: a kind that can't be sent (EMF, WMF, SVG…).
    pub media: Option<&'static str>,
}

/// Word, PowerPoint or PDF: the kinds whose images can be looked at.
pub fn holds_images(ext: &str) -> bool {
    matches!(ext, "docx" | "pptx" | "pptm" | "potx" | "pdf")
}

fn embedded_media(part: &str) -> Option<&'static str> {
    let ext = part.rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "svg" => None,
        e => image_type(e),
    }
}

fn zip_text(data: &[u8], name: &str) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).ok()?;
    let mut text = String::new();
    zip.by_name(name).ok()?.take(50 * 1024 * 1024).read_to_string(&mut text).ok()?;
    Some(text)
}

/// An attribute of an element by its local name, unescaped.
fn attr(e: &quick_xml::events::BytesStart, key: &str) -> Option<String> {
    e.attributes().flatten().find(|a| AsRef::<str>::as_ref(&a.key.local_name()) == key).and_then(|a| quick_xml::escape::unescape(&a.value).ok().map(|v| v.to_string()))
}

/// A part's relationships: id → its path in the zip (`dir`: the folder of the part they belong to).
fn relations(data: &[u8], rels: &str, dir: &str) -> std::collections::HashMap<String, String> {
    use quick_xml::events::Event;
    let mut out = std::collections::HashMap::new();
    let Some(xml) = zip_text(data, rels) else { return out };
    let mut r = quick_xml::Reader::from_str(xml.as_str());
    loop {
        match r.read_event() {
            Ok(Event::Empty(e) | Event::Start(e)) if e.local_name().as_ref() == "Relationship" => {
                if let (Some(id), Some(target)) = (attr(&e, "Id"), attr(&e, "Target")) {
                    let mut path: Vec<&str> = if target.starts_with('/') { vec![] } else { dir.split('/').collect() };
                    for piece in target.trim_start_matches('/').split('/') {
                        match piece {
                            ".." => {
                                path.pop();
                            }
                            "." => {}
                            p => path.push(p),
                        }
                    }
                    out.insert(id, path.join("/"));
                }
            }
            Ok(Event::Eof) | Err(_) => return out,
            _ => {}
        }
    }
}

/// The images of a Word document in reading order, each placed by the text near it.
fn word_images(data: &[u8]) -> Result<Vec<Embedded>, String> {
    use quick_xml::events::Event;
    let bad = || "读不了这个 Word 文件，可能已损坏或加了密码".to_string();
    let xml = zip_text(data, "word/document.xml").ok_or_else(bad)?;
    let rels = relations(data, "word/_rels/document.xml.rels", "word");
    let mut r = quick_xml::Reader::from_str(xml.as_str());
    let (mut para, mut last, mut in_text) = (String::new(), String::new(), false);
    let mut out: Vec<Embedded> = vec![];
    let mut add = |id: Option<String>, near: &str| {
        let Some(part) = id.and_then(|i| rels.get(&i).cloned()) else { return };
        if !out.iter().any(|e| e.part == part) {
            let media = embedded_media(&part);
            out.push(Embedded { place: if near.is_empty() { "在文档开头".into() } else { format!("在「{}」那里", super::data::clip(near, 24)) }, part, page: None, media });
        }
    };
    loop {
        match r.read_event() {
            Ok(Event::Start(e)) if e.local_name().as_ref() == "t" => in_text = true,
            Ok(Event::End(e)) if e.local_name().as_ref() == "t" => in_text = false,
            Ok(Event::Text(t)) if in_text => para.push_str(&t.into_inner()),
            Ok(Event::End(e)) if e.local_name().as_ref() == "p" => {
                if !para.trim().is_empty() {
                    last = std::mem::take(&mut para);
                }
                para.clear();
            }
            Ok(Event::Empty(e) | Event::Start(e)) if e.local_name().as_ref() == "blip" => add(attr(&e, "embed"), if para.trim().is_empty() { &last } else { &para }),
            Ok(Event::Empty(e) | Event::Start(e)) if e.local_name().as_ref() == "imagedata" => add(attr(&e, "id"), if para.trim().is_empty() { &last } else { &para }),
            Ok(Event::Eof) | Err(_) => return Ok(out),
            _ => {}
        }
    }
}

/// The images of a PowerPoint file, slide by slide.
fn slide_images(data: &[u8]) -> Result<Vec<Embedded>, String> {
    use quick_xml::events::Event;
    let zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|_| "读不了这个 PowerPoint 文件，可能已损坏或加了密码".to_string())?;
    let mut slides: Vec<u32> = (0..zip.len()).filter_map(|i| zip.name_for_index(i)?.ok()?.strip_prefix("ppt/slides/slide")?.strip_suffix(".xml")?.parse().ok()).collect();
    slides.sort();
    let mut out = vec![];
    for n in slides {
        let Some(xml) = zip_text(data, &format!("ppt/slides/slide{n}.xml")) else { continue };
        let rels = relations(data, &format!("ppt/slides/_rels/slide{n}.xml.rels"), "ppt/slides");
        let mut seen: Vec<String> = vec![];
        let mut r = quick_xml::Reader::from_str(xml.as_str());
        loop {
            match r.read_event() {
                Ok(Event::Empty(e) | Event::Start(e)) if e.local_name().as_ref() == "blip" => {
                    if let Some(part) = attr(&e, "embed").and_then(|i| rels.get(&i).cloned()) {
                        if !seen.contains(&part) {
                            seen.push(part.clone());
                            let media = embedded_media(&part);
                            out.push(Embedded { place: format!("第 {n} 页"), part, page: None, media });
                        }
                    }
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
    }
    Ok(out)
}

/// What a document holds: its images, a PDF's pages with images.
pub fn embedded_images(data: &[u8], ext: &str) -> Result<Vec<Embedded>, String> {
    match ext {
        "docx" => word_images(data),
        "pptx" | "pptm" | "potx" => slide_images(data),
        "pdf" => Ok(super::pdf::image_pages(data)?.into_iter().map(|(page, n)| Embedded { place: if n > 1 { format!("第 {page} 页（{n} 张图）") } else { format!("第 {page} 页") }, part: String::new(), page: Some(page), media: Some("image/jpeg") }).collect()),
        _ => Err("这种文件里的图片看不了（能看 .docx、.pptx、.pdf 的）".into()),
    }
}

/// The list the model reads (`view=images`).
pub fn images_text(name: &str, data: &[u8], ext: &str) -> Result<String, String> {
    let list = embedded_images(data, ext)?;
    if ext == "pdf" {
        let pages = super::pdf::pages(data)?;
        let blank: Vec<String> = pages.iter().enumerate().filter(|(_, t)| t.trim().is_empty()).map(|(i, _)| (i + 1).to_string()).collect();
        let mut lines = vec![format!("《{name}》共 {} 页，view=look 用 page 看某一页的样子（包括它的图和图表）。", pages.len())];
        lines.push(if list.is_empty() { "没有页面嵌着图片。".to_string() } else { format!("有图片的页：{}", list.iter().map(|e| e.place.as_str()).collect::<Vec<_>>().join("、")) });
        if !blank.is_empty() {
            lines.push(format!("没有文字的页（可能是扫描件）：第 {} 页", blank.join("、")));
        }
        return Ok(lines.join("\n"));
    }
    if list.is_empty() {
        return Ok(format!("《{name}》里没有图片。"));
    }
    let lines: Vec<String> = list.iter().enumerate().map(|(i, e)| format!("图 {}：{}{}", i + 1, e.place, if e.media.is_none() { "（这种矢量图看不了）" } else { "" })).collect();
    Ok(format!("《{name}》里有 {} 张图片，view=look 用 image 写图号：\n{}", list.len(), lines.join("\n")))
}

/// One image of a document as sent (`view=look`: `image`, its number; a PDF's `page`): (where it is, media type, base64).
pub fn look_at(data: &[u8], ext: &str, args: &serde_json::Value, tmp_dir: &Path) -> Result<(String, String, String), String> {
    let num = |k: &str| args[k].as_u64().or_else(|| args[k].as_str().and_then(|s| s.trim().parse().ok())).map(|n| n as usize);
    if ext == "pdf" {
        let page = num("page").or_else(|| num("image")).ok_or("page 写要看第几页")?;
        let count = super::pdf::page_count(data)?;
        if page == 0 || page > count {
            return Err(format!("只有 {count} 页"));
        }
        let jpeg = super::pdf::page_jpeg(data, page, MAX_SIDE)?;
        return Ok((format!("第 {page} 页"), "image/jpeg".into(), base64(&jpeg)));
    }
    let list = embedded_images(data, ext)?;
    if list.is_empty() {
        return Err("这个文件里没有图片".into());
    }
    let n = num("image").ok_or("image 写图号（view=images 列出的）")?;
    let e = n.checked_sub(1).and_then(|i| list.get(i)).ok_or_else(|| format!("只有 {} 张图片", list.len()))?;
    let media = e.media.ok_or("这张是矢量图，看不了")?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|e| e.to_string())?;
    let mut bytes = vec![];
    zip.by_name(&e.part).map_err(|_| "这张图片在文件里找不到".to_string())?.take(200 * 1024 * 1024).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(tmp_dir).map_err(|e| format!("没能准备图片：{e}"))?;
    let ext_of = e.part.rsplit_once('.').map_or("png", |(_, x)| x);
    let file = tmp_dir.join(format!("embedded-{}-{n}.{ext_of}", std::process::id()));
    std::fs::write(&file, &bytes).map_err(|e| format!("没能准备图片：{e}"))?;
    let sent = image_for_model(&file, media, tmp_dir);
    let _ = std::fs::remove_file(&file);
    let (media_type, b64) = sent?;
    Ok((format!("第 {n} 张图（{}）", e.place), media_type, b64))
}

/// How many images a Word or PowerPoint file holds, by its media folder (quick, for the system message).
pub fn media_count(path: &Path, ext: &str) -> usize {
    let folder = match ext {
        "docx" => "word/media/",
        "pptx" | "pptm" | "potx" => "ppt/media/",
        _ => return 0,
    };
    let Ok(file) = std::fs::File::open(path) else { return 0 };
    let Ok(zip) = zip::ZipArchive::new(file) else { return 0 };
    zip.file_names().filter(|n| n.as_ref().is_ok_and(|n| n.starts_with(folder))).count()
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

/// A 1×1 PNG (tests).
#[cfg(test)]
pub fn tests_png() -> Vec<u8> {
    vec![
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
        0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
        0x44, 0xAE, 0x42, 0x60, 0x82,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_svgs_own_words() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg"><title>题</title><style>.a{}</style><text>押<tspan>金</tspan> A &amp; &#x4e2d;<tspan x="0" dy="1em">第二行</tspan></text><foreignObject><div xmlns="http://www.w3.org/1999/xhtml"><p>签合同</p><style>.b{}</style>交钥匙</div></foreignObject><path d="M0 0"/></svg>"#;
        assert_eq!(svg_text(svg), "押金 A & 中\n第二行\n签合同\n交钥匙");
        assert_eq!(svg_text(r#"<svg><path d="M0 0"/><title>x</title></svg>"#), "");
        assert_eq!(svg_text("not xml <"), "");
    }

    #[test]
    fn tables_read_by_the_engine_with_their_rows() {
        let dir = crate::db::tests::temp_dir("office-tables");
        // a CSV: quotes, an empty row skipped, the file's row numbers
        let p = dir.join("水果.csv");
        std::fs::write(&p, "名称,备注\r\n\"苹果, 红\",\"说 \"\"好\"\"\"\r\n,\r\n香蕉,黄|绿\r\n").unwrap();
        let sheets = read_table(&p, "csv").unwrap();
        assert_eq!(sheets.len(), 1);
        assert_eq!(sheets[0].header, ["名称", "备注"]);
        assert_eq!(sheets[0].rows, [(2, vec!["苹果, 红".to_string(), "说 \"好\"".to_string()]), (4, vec!["香蕉".to_string(), "黄/绿".to_string()])]);
        // a TSV
        let t = dir.join("表.tsv");
        std::fs::write(&t, "a\tb\n1\t2\n").unwrap();
        assert_eq!(read_table(&t, "tsv").unwrap()[0].rows, [(2, vec!["1".to_string(), "2".to_string()])]);
        // an empty one
        let e = dir.join("空.csv");
        std::fs::write(&e, "\n\n").unwrap();
        assert!(read_table(&e, "csv").is_err());
    }

    fn sheet(n: usize) -> Sheet {
        Sheet { name: "Sheet1".into(), header: vec!["城市".to_string(), "人口".to_string()], rows: (1..=n).map(|i| (i as u32 + 1, vec![format!("城{i}"), format!("{}", i * 10)])).collect() }
    }

    #[test]
    fn small_tables_whole_big_ones_previewed() {
        let (segs, total) = table_segments(&[sheet(3)], "城市.xlsx", false);
        assert_eq!(total, 3);
        assert!(segs[0].content.contains("共 3 行") && segs[0].content.contains("4. | 城3 | 30 |"), "{}", segs[0].content);
        let big = [sheet(500)];
        let (segs, total) = table_segments(&big, "城市.xlsx", false);
        assert_eq!((segs.len(), total), (1, 500));
        assert!(segs[0].content.contains("前 50 行") && segs[0].content.contains("51. | 城50") && !segs[0].content.contains("52. |"));
        // the engine's tools, as far as its list has them (tests: engine-excel's own)
        assert!(segs[0].content.contains("excel_read 按行号读、excel_find 按字找（file 填「城市.xlsx」，sheet 填「Sheet1」）"), "{}", segs[0].content);
        // 知识库: every row, cut into pieces each with the header
        let (segs, _) = table_segments(&big, "城市.xlsx", true);
        assert!(segs.len() > 1 && segs.iter().any(|s| s.content.contains("501. | 城500")) && !segs[0].content.contains("excel_read"));
        assert!(segs[1].content.contains("| 城市 | 人口 |") && segs[1].content.contains("第 "), "{}", segs[1].content);
    }

    #[test]
    fn slide_text_by_paragraph() {
        let xml = r#"<p:sld xmlns:a="a" xmlns:p="p"><p:txBody><a:p><a:r><a:t>标题 &amp; 副</a:t></a:r><a:r><a:t>题</a:t></a:r></a:p><a:p><a:r><a:t>第二段</a:t></a:r></a:p><a:p></a:p></p:txBody></p:sld>"#;
        assert_eq!(slide_text(xml), "标题 & 副题\n第二段");
    }

    /// A page's article through the installed engine's web_extract (local: the page is a file here).
    #[test]
    fn web_article_markdown() {
        let Some(cat) = super::super::skills::enginekit::installed_for_tests() else { return };
        let who = super::super::skills::enginekit::app_and_ledger(super::super::Mode::Mock);
        let html = format!("<html><head><title>租房笔记</title></head><body><nav>菜单 首页</nav><article><h1>租房笔记</h1><p>{}</p><p>押一付三，合同看清楚。</p></article></body></html>", "看房要注意采光、噪音和通勤时间。".repeat(20));
        let (title, text) = web_article_with(&cat, html.as_bytes(), "https://example.com/a", "text/html", who.clone()).unwrap();
        assert_eq!(title, "租房笔记");
        assert!(text.contains("押一付三") && !text.contains("菜单"), "{text}");
        assert!(web_article_with(&cat, b"<html><body></body></html>", "https://example.com", "", who.clone()).unwrap_err().contains("找不到正文"));
        // the header's charset: a GBK page reads right
        let gbk: Vec<u8> = b"<html><head><title>t</title></head><body><article><p>".iter().copied().chain(std::iter::repeat_n([0xc4u8, 0xe3, 0xba, 0xc3], 30).flatten()).chain(b"</p></article></body></html>".iter().copied()).collect();
        let (_, text) = web_article_with(&cat, &gbk, "https://example.com/g", "text/html; charset=gbk", who).unwrap();
        assert!(text.contains("你好你好"), "{text}");
    }

    fn zipped(parts: &[(&str, &[u8])]) -> Vec<u8> {
        use std::io::Write;
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default();
        for (name, data) in parts {
            w.start_file(*name, opts).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    const RELS: &str = r#"<Relationships xmlns="p"><Relationship Id="rId1" Type="t" Target="media/image1.png"/><Relationship Id="rId2" Type="t" Target="/word/media/chart.emf"/><Relationship Id="rId3" Type="t" Target="../media/image1.png"/></Relationships>"#;

    #[test]
    fn images_inside_word_and_powerpoint() {
        let png = tests_png();
        let doc = r#"<w:document xmlns:w="w" xmlns:a="a" xmlns:r="r"><w:body><w:p><w:r><w:t>第一段说明这张图的文字</w:t></w:r></w:p><w:p><w:r><w:drawing><a:blip r:embed="rId1"/></w:drawing></w:r></w:p><w:p><w:r><w:t>第二段</w:t></w:r><w:r><w:drawing><a:blip r:embed="rId2"/></w:drawing></w:r></w:p></w:body></w:document>"#;
        let docx = zipped(&[("word/document.xml", doc.as_bytes()), ("word/_rels/document.xml.rels", RELS.as_bytes()), ("word/media/image1.png", &png), ("word/media/chart.emf", b"emf")]);
        let list = embedded_images(&docx, "docx").unwrap();
        assert_eq!(list.iter().map(|e| (e.place.as_str(), e.part.as_str(), e.media)).collect::<Vec<_>>(), [("在「第一段说明这张图的文字」那里", "word/media/image1.png", Some("image/png")), ("在「第二段」那里", "word/media/chart.emf", None)]);
        let text = images_text("报告.docx", &docx, "docx").unwrap();
        assert!(text.contains("有 2 张图片") && text.contains("图 2：在「第二段」那里（这种矢量图看不了）"), "{text}");
        let dir = crate::db::tests::temp_dir("office-embedded");
        let (place, media, data) = look_at(&docx, "docx", &json!({ "image": 1 }), &dir).unwrap();
        assert_eq!((place.as_str(), media.as_str(), data.is_empty()), ("第 1 张图（在「第一段说明这张图的文字」那里）", "image/png", false));
        assert!(look_at(&docx, "docx", &json!({ "image": 2 }), &dir).unwrap_err().contains("矢量图"));
        assert!(look_at(&docx, "docx", &json!({ "image": 9 }), &dir).unwrap_err().contains("只有 2 张"));
        assert!(look_at(&docx, "docx", &json!({}), &dir).unwrap_err().contains("图号"));
        // PowerPoint: by slide, in slide order
        let slide = r#"<p:sld xmlns:p="p" xmlns:a="a" xmlns:r="r"><a:blip r:embed="rId3"/><a:blip r:embed="rId3"/></p:sld>"#;
        let pptx = zipped(&[("ppt/slides/slide2.xml", slide.as_bytes()), ("ppt/slides/_rels/slide2.xml.rels", RELS.as_bytes()), ("ppt/slides/slide1.xml", b"<p:sld xmlns:p=\"p\"/>"), ("ppt/media/image1.png", &png)]);
        let list = embedded_images(&pptx, "pptx").unwrap();
        assert_eq!(list.iter().map(|e| (e.place.as_str(), e.part.as_str())).collect::<Vec<_>>(), [("第 2 页", "ppt/media/image1.png")]);
        assert_eq!(look_at(&pptx, "pptx", &json!({ "image": 1 }), &dir).unwrap().0, "第 1 张图（第 2 页）");
        let f = dir.join("a.pptx");
        std::fs::write(&f, &pptx).unwrap();
        assert_eq!(media_count(&f, "pptx"), 1);
        // none, and a kind that holds none
        let plain = zipped(&[("word/document.xml", b"<w:document xmlns:w=\"w\"/>")]);
        assert!(images_text("空.docx", &plain, "docx").unwrap().contains("没有图片"));
        assert!(embedded_images(&plain, "xlsx").is_err());
    }

    #[test]
    fn a_pdf_is_looked_at_page_by_page() {
        let pdf = crate::youzi::pdf::tests::sample_pdf(&["Page one", ""]);
        let text = images_text("扫描.pdf", &pdf, "pdf").unwrap();
        assert!(text.contains("共 2 页") && text.contains("没有页面嵌着图片") && text.contains("没有文字的页（可能是扫描件）：第 2 页"), "{text}");
        let dir = crate::db::tests::temp_dir("office-pdf");
        let (place, media, data) = look_at(&pdf, "pdf", &json!({ "page": 1 }), &dir).unwrap();
        assert_eq!((place.as_str(), media.as_str()), ("第 1 页", "image/jpeg"));
        assert!(data.starts_with("/9j/")); // JPEG
        assert!(look_at(&pdf, "pdf", &json!({ "page": 3 }), &dir).unwrap_err().contains("只有 2 页"));
    }

    #[test]
    fn base64_like_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
