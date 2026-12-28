//! Files the user adds (attachments; the 知识库's Inbox keeps them too, knowledge.rs):
//! - Formats: .txt / .text (any encoding the engine's decoding knows: UTF-8, UTF-16, GBK, Big5…), subtitles (.srt, .vtt: as text), .md / .markdown, .pdf (engine-pdf; pages with
//!   text — a scanned PDF is refused); Word, PowerPoint, Excel / CSV, images and saved web
//!   pages (office.rs). Only a regular file the user chose (no folders, no symlinks), at most 200 MB,
//!   with some text (images have none).
//! - Recordings and videos (`recording_type`), at most 4 GB: never read into memory. The copy is cloned (`take`:
//!   `std::fs::copy` is an APFS clone on the same disk) and has no text here: the engine's audio_* tools get its path.
//! - Adding copies the bytes into youzi-files/ (random name, never overwriting) and extracts the text
//!   once into segments: a PDF page, or a Markdown section, each at most 6000 characters. The same
//!   bytes are stored once (sha256) while that copy is intact. Storing is not undoable (it only adds
//!   a copy; 存储 in the 手册 cleans up, storage.rs). A table stored before youzi v56 is cut again from its copy the
//!   first time its segments are read (`renew`).
//! - Attachments belong to the question they were sent with; questions earlier on the path send
//!   theirs again (chat.rs).

use crate::modules::common::{err, Tx};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const MAX_BYTES: u64 = 200 * 1024 * 1024;
/// A recording's or video's (the engine's own limit).
const MAX_RECORDING: u64 = 4 * 1024 * 1024 * 1024;
const SEGMENT_CHARS: usize = 6000;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub id: i64,
    pub name: String,
    /// PDF | Markdown | 文本 | Word | PowerPoint | Excel | CSV | 图片 | 录音 | 视频 | 网页
    pub format: &'static str,
    /// PDF pages / PowerPoint slides.
    pub page_count: Option<i64>,
    pub byte_count: i64,
    pub deleted: bool,
    /// Tables: data rows.
    pub row_count: Option<i64>,
    /// 网页: its address.
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    pub ordinal: i64,
    pub page_start: Option<i64>,
    pub page_end: Option<i64>,
    /// A Markdown section's heading; a page's note (a 知识库 PDF's 本机识别, scans.rs).
    pub heading: Option<String>,
    pub content: String,
}

/// The single page a passage label names (「x.pdf · 第 3 页」, 「… · 第 3 页 · 本机识别」); None for a range or none.
pub fn page_of(label: &str) -> Option<i64> {
    let at = label.rfind("第 ")?;
    let rest = &label[at + "第 ".len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    rest[digits.len()..].starts_with(" 页").then(|| digits.parse().ok()).flatten()
}

impl Segment {
    /// 第 3 页 · 第 3 页 · 本机识别 · 第 3–4 页 · the heading · 第 2 段
    pub fn label(&self) -> String {
        match (self.page_start, self.page_end, &self.heading) {
            (Some(a), Some(b), _) if a != b => format!("第 {a}–{b} 页"),
            (Some(a), _, Some(note)) if !note.is_empty() => format!("第 {a} 页 · {note}"),
            (Some(a), _, _) => format!("第 {a} 页"),
            (_, _, Some(h)) if !h.is_empty() => h.clone(),
            _ => format!("第 {} 段", self.ordinal + 1),
        }
    }
}

const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const PPTX: &str = "application/vnd.openxmlformats-officedocument.presentationml.presentation";

fn format_of(media: &str, url: bool) -> &'static str {
    match media {
        _ if url => "网页",
        "application/pdf" => "PDF",
        "text/markdown" => "Markdown",
        DOCX | "application/msword" => "Word",
        PPTX => "PowerPoint",
        "text/csv" => "CSV",
        m if m.contains("spreadsheet") || m == "application/vnd.ms-excel" => "Excel",
        m if m.starts_with("image/") => "图片",
        m if m.starts_with("audio/") => "录音",
        m if m.starts_with("video/") => "视频",
        _ => "文本",
    }
}

/// Excel / CSV (TSV is stored as CSV).
pub fn is_table_media(media: &str) -> bool {
    matches!(format_of(media, false), "Excel" | "CSV")
}

pub fn is_image(media: &str) -> bool {
    media.starts_with("image/")
}

/// A recording's or video's media type by its extension (what the engine's audio_* tools read).
fn recording_type(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "m4a" | "m4b" => "audio/mp4",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "aif" | "aiff" | "aifc" => "audio/aiff",
        "caf" => "audio/x-caf",
        "amr" => "audio/amr",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        _ => return None,
    })
}

/// A recording or video, by its extension / its stored media type.
pub fn is_recording(ext: &str) -> bool {
    recording_type(ext).is_some()
}
pub fn is_recording_media(media: &str) -> bool {
    media.starts_with("audio/") || media.starts_with("video/")
}

pub fn is_subtitles(ext: &str) -> bool {
    matches!(ext, "srt" | "vtt")
}

// ---------- preparing ----------

/// What `store` keeps: bytes to write, or a recording's copy already in the folder (`take`).
#[derive(Debug, Clone)]
pub enum Content {
    Bytes(Vec<u8>),
    Placed(PathBuf),
}

#[derive(Debug, Clone)]
pub struct Prepared {
    pub name: String,
    pub ext: String,
    pub media_type: &'static str,
    pub data: Content,
    pub sha256: String,
    pub page_count: Option<i64>,
    pub segments: Vec<Segment>,
    pub row_count: Option<i64>,
    pub source_url: Option<String>,
}

/// A file the user chose, for `store` into `dir` (slow for a big one: call off the main thread).
fn chosen(path: &Path, dir: &Path) -> Result<Prepared, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match recording_type(&ext) {
        Some(media_type) => take(path, ext, media_type, dir),
        None => prepare(path),
    }
}

/// A recording's copy put into `dir`: cloned, never read whole.
fn take(path: &Path, ext: String, media_type: &'static str, dir: &Path) -> Result<Prepared, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).ok_or("请选择一个文件")?;
    let len = regular(path, MAX_RECORDING, "4 GB")?;
    if len == 0 {
        return Err("文件是空的".into());
    }
    folder(dir)?;
    let target = dir.join(random_name(&ext));
    let copied = (|| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::copy(path, &target)?;
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600))?;
        super::pdf::sha256_file(&target)
    })();
    match copied {
        Ok(sha256) => Ok(Prepared { name, ext, media_type, data: Content::Placed(target), sha256, page_count: None, segments: vec![], row_count: None, source_url: None }),
        Err(e) => {
            let _ = std::fs::remove_file(&target); // the fresh copy, never the user's file
            Err(format!("没能保存文件副本：{e}"))
        }
    }
}

/// Reads and extracts a file the user chose (slow for a big PDF: call off the main thread). A scan, or a
/// Word / PowerPoint file of pictures only, is one line saying so: a cloud model looks at it (读文件's look).
pub fn prepare(path: &Path) -> Result<Prepared, String> {
    match read(path, false) {
        Err(e) if e == SCANNED_PDF || e == NO_WORD_TEXT || e == NO_SLIDE_TEXT => pictures_only(path).ok_or(e),
        r => r,
    }
}

const NO_WORD_TEXT: &str = "这个 Word 文件里没有文字";
const NO_SLIDE_TEXT: &str = "这个 PowerPoint 里没有文字";

fn pictures_only(path: &Path) -> Option<Prepared> {
    let name = path.file_name()?.to_string_lossy().to_string();
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    let data = std::fs::read(path).ok()?;
    let (media_type, page_count, content) = match ext.as_str() {
        "pdf" => {
            let n = super::pdf::page_count(&data).ok()? as i64;
            ("application/pdf", Some(n), format!("（这份 PDF 没有文字，可能是扫描件，共 {n} 页：只有云端模型能按页看它的样子。）"))
        }
        "docx" | "pptx" | "pptm" | "potx" => {
            let n = super::office::embedded_images(&data, &ext).ok()?.len();
            if n == 0 {
                return None;
            }
            if ext == "docx" {
                (DOCX, None, format!("（这个 Word 文件里没有文字，只有 {n} 张图片：只有云端模型能看。）"))
            } else {
                (PPTX, Some(super::office::pptx_slides(&data).ok()?.len() as i64), format!("（这个 PowerPoint 里没有文字，只有 {n} 张图片：只有云端模型能看。）"))
            }
        }
        _ => return None,
    };
    let segments = vec![Segment { ordinal: 0, page_start: page_count.map(|_| 1), page_end: page_count, heading: None, content }];
    Some(Prepared { name, ext, media_type, sha256: super::pdf::sha256_hex(&data), data: Content::Bytes(data), page_count, segments, row_count: None, source_url: None })
}

/// A PDF without a text layer (a scan): the knowledge base lists it by name only, like an image.
pub const SCANNED_PDF: &str = "PDF 没有可提取的文字，可能是扫描版；请先转换成带文字的 PDF";

/// A regular file (no folder, no symlink) of at most `max` bytes: how many it has. Nothing of a VAULT (rules.rs).
fn regular(path: &Path, max: u64, shown: &str) -> Result<u64, String> {
    let sealed = |p: &Path| super::assistants::janitor::rules::sealed(&p.to_string_lossy());
    if sealed(path) || std::fs::canonicalize(path).is_ok_and(|p| sealed(&p)) {
        return Err("这个文件不能加".into());
    }
    let meta = std::fs::symlink_metadata(path).map_err(|_| "文件不存在或没有读取权限".to_string())?;
    if !meta.file_type().is_file() {
        return Err("请选择普通文件，不能添加文件夹或符号链接".into());
    }
    if meta.len() > max {
        return Err(format!("文件太大了（超过 {shown}）"));
    }
    Ok(meta.len())
}

/// A file's bytes: a regular file, at most 200 MB, not empty.
pub fn checked_bytes(path: &Path) -> Result<Vec<u8>, String> {
    regular(path, MAX_BYTES, "200 MB")?;
    let data = std::fs::read(path).map_err(|e| format!("无法读取文件：{e}"))?;
    if data.is_empty() {
        return Err("文件是空的，没有可以读取的文字".into());
    }
    Ok(data)
}

/// `whole_tables`: every row of a big table as text (知识库 files are searched, not sent whole; the rest of an
/// attachment's big table is the engine's excel_read / excel_find).
pub fn read(path: &Path, whole_tables: bool) -> Result<Prepared, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).ok_or("请选择一个文件")?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let media_type = match ext.as_str() {
        "txt" | "text" | "srt" | "vtt" => "text/plain",
        "md" | "markdown" => "text/markdown",
        "pdf" => "application/pdf",
        "docx" => DOCX,
        "doc" => "application/msword",
        e if super::office::is_slides(e) => PPTX,
        "xlsx" | "xlsm" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "xls" => "application/vnd.ms-excel",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "csv" | "tsv" => "text/csv",
        e => super::office::image_type(e).ok_or("只支持文本、Markdown、PDF、Word、PowerPoint、Excel、CSV、图片、录音和视频")?,
    };
    let data = checked_bytes(path)?;
    let mut row_count = None;
    let (page_count, segments) = if is_image(media_type) {
        (None, vec![])
    } else if media_type == DOCX || media_type == "application/msword" {
        let (text, marked) = super::word::body(&data)?;
        if text.trim().is_empty() {
            return Err(NO_WORD_TEXT.into());
        }
        (None, split_text(text.trim(), marked))
    } else if matches!(ext.as_str(), "ppt" | "key") {
        // Conversion requires the real app and the installed engine.
        (None, split_text("演示文稿，仅供 ppt_read、ppt_find 读取", false))
    } else if media_type == PPTX {
        let slides = super::office::pptx_slides(&data)?;
        let segments: Vec<Segment> = slides
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.trim().is_empty())
            .enumerate()
            .map(|(ordinal, (i, t))| Segment { ordinal: ordinal as i64, page_start: Some(i as i64 + 1), page_end: Some(i as i64 + 1), heading: None, content: t.clone() })
            .collect();
        if segments.is_empty() {
            return Err(NO_SLIDE_TEXT.into());
        }
        (Some(slides.len() as i64), segments)
    } else if super::office::is_table(&ext) {
        let sheets = super::office::read_table(path, &ext)?;
        let (segments, rows) = super::office::table_segments(&sheets, &name, whole_tables);
        row_count = Some(rows);
        (None, segments)
    } else if media_type == "application/pdf" {
        let pages = super::pdf::pages(&data)?;
        let segments: Vec<Segment> = pages
            .iter()
            .enumerate()
            .filter(|(_, t)| !t.trim().is_empty())
            .enumerate()
            .map(|(ordinal, (i, t))| Segment { ordinal: ordinal as i64, page_start: Some(i as i64 + 1), page_end: Some(i as i64 + 1), heading: None, content: t.trim().to_string() })
            .collect();
        if segments.is_empty() {
            return Err(SCANNED_PDF.into());
        }
        (Some(pages.len() as i64), segments)
    } else {
        let text = decode(&data)?;
        if text.trim().is_empty() {
            return Err("文件只有空白，没有可以读取的文字".into());
        }
        let spoken = if is_subtitles(&ext) { split_subtitles(&text) } else { vec![] };
        (None, if spoken.is_empty() { split_text(&text, media_type == "text/markdown") } else { spoken })
    };
    Ok(Prepared { name, ext, media_type, sha256: super::pdf::sha256_hex(&data), data: Content::Bytes(data), page_count, segments, row_count, source_url: None })
}

/// A pasted image (⌘V): only images; named by the page.
pub fn prepare_image(name: &str, data: Vec<u8>) -> Result<Prepared, String> {
    let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_else(|| "png".into());
    let media_type = super::office::image_type(&ext).ok_or("只能粘贴图片")?;
    if data.is_empty() || data.len() as u64 > MAX_BYTES {
        return Err("图片是空的或太大了".into());
    }
    Ok(Prepared { name: name.to_string(), ext, media_type, sha256: super::pdf::sha256_hex(&data), data: Content::Bytes(data), page_count: None, segments: vec![], row_count: None, source_url: None })
}

/// A saved web page: its article as Markdown is the copy.
pub fn prepare_web(url: &str, title: &str, text: &str) -> Prepared {
    let host = url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url).trim_start_matches("www.");
    let name = if title.trim().is_empty() { host.to_string() } else { title.trim().chars().take(80).collect::<String>() };
    let data = text.as_bytes().to_vec();
    Prepared { name, ext: "md".into(), media_type: "text/markdown", sha256: super::pdf::sha256_hex(&data), data: Content::Bytes(data), page_count: None, segments: split_text(text, true), row_count: None, source_url: Some(url.to_string()) }
}

/// A text file's words, whatever it was saved as: the engine's decoding (a BOM, UTF-8, UTF-16, else guessed: GBK, Big5,
/// Shift_JIS…; refused when it isn't text), newlines made `\n`, the BOM gone.
pub fn decode(data: &[u8]) -> Result<String, String> {
    engine_core::encoding::decode(data, None).map(|d| d.text).map_err(|_| "无法识别文件文字，请将文本另存为 UTF-8 后再添加".to_string())
}

/// Markdown headings (outside code fences) start sections; each section is cut every 6000
/// characters. Every character lands in exactly one segment.
pub fn split_text(text: &str, markdown: bool) -> Vec<Segment> {
    let mut sections: Vec<(Option<String>, String)> = vec![];
    let (mut heading, mut current, mut fence): (Option<String>, String, Option<char>) = (None, String::new(), None);
    let lines: Vec<&str> = text.split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        let marker = if t.starts_with("```") {
            Some('`')
        } else if t.starts_with("~~~") {
            Some('~')
        } else {
            None
        };
        if let Some(m) = marker {
            if fence == Some(m) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(m);
            }
        }
        let hashes = t.chars().take_while(|c| *c == '#').count();
        let is_heading = markdown && fence.is_none() && (1..=6).contains(&hashes) && t[hashes..].starts_with(char::is_whitespace);
        if is_heading {
            if !current.is_empty() {
                sections.push((heading.clone(), std::mem::take(&mut current)));
            }
            heading = Some(t[hashes..].trim().to_string());
        }
        current.push_str(line);
        if i < lines.len() - 1 {
            current.push('\n');
        }
    }
    if !current.is_empty() {
        sections.push((heading, current));
    }
    let mut out = vec![];
    for (h, content) in sections {
        let chars: Vec<char> = content.chars().collect();
        for piece in chars.chunks(SEGMENT_CHARS) {
            out.push(Segment { ordinal: out.len() as i64, page_start: None, page_end: None, heading: h.clone(), content: piece.iter().collect() });
        }
    }
    out
}

/// Subtitles (srt, vtt): what is said, without the numbers, times and styles. A segment is about one passage
/// (index.rs), its heading the time it starts at (「00:12:05」). Empty: no cue in it.
fn split_subtitles(text: &str) -> Vec<Segment> {
    let mut out: Vec<Segment> = vec![];
    for (start, said) in cues(text) {
        if let Some(s) = out.last_mut() {
            let longer = format!("{}\n{said}", s.content);
            if super::index::split(&longer).len() == 1 {
                s.content = longer;
                continue;
            }
        }
        let time = format!("{:02}:{:02}:{:02}", start / 3600, start / 60 % 60, start % 60);
        out.push(Segment { ordinal: out.len() as i64, page_start: None, page_end: None, heading: Some(time), content: said });
    }
    out
}

/// Each cue's start (seconds) and words, those without words left out. A cue runs from its time line to the next one's
/// (a blank line missing or doubled is fine), less the next one's number; a vtt's ends at the blank line (then come
/// ids, NOTE, STYLE).
fn cues(text: &str) -> Vec<(u64, String)> {
    let vtt = text.trim_start().starts_with("WEBVTT");
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let times: Vec<(usize, u64)> = lines.iter().enumerate().filter_map(|(i, l)| cue_start(l).map(|t| (i, t))).collect();
    let is_number = |l: &str| !l.is_empty() && l.chars().all(|c| c.is_ascii_digit());
    let numbered = times.first().is_some_and(|(i, _)| lines[..*i].iter().rev().find(|l| !l.is_empty()).is_some_and(|l| is_number(l)));
    let mut out = vec![];
    for (k, (i, start)) in times.iter().enumerate() {
        let next = times.get(k + 1).map(|t| t.0);
        let block = &lines[i + 1..next.unwrap_or(lines.len())];
        let mut said: Vec<&str> = if vtt { block.iter().take_while(|l| !l.is_empty()).copied().collect() } else { block.iter().filter(|l| !l.is_empty()).copied().collect() };
        if !vtt && numbered && next.is_some() && said.last().is_some_and(|l| is_number(l)) {
            said.pop();
        }
        let said = said.into_iter().map(cue_words).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
        if !said.is_empty() {
            out.push((*start, said));
        }
    }
    out
}

/// `00:01:02,500 --> …` (a vtt's hours may be missing) → 62.
fn cue_start(line: &str) -> Option<u64> {
    let (from, to) = line.split_once("-->")?;
    let secs = |s: &str| -> Option<u64> {
        let clock = s.split([',', '.']).next()?;
        let parts: Vec<u64> = clock.split(':').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
        (2..=3).contains(&parts.len()).then(|| parts.iter().fold(0, |t, p| t * 60 + p))
    };
    secs(to.split_whitespace().next()?)?;
    secs(from.trim())
}

/// A cue's line without its styles (`<i>`, `<c.x>`, `{\an8}`); `<v 林小柚>` reads 「林小柚：」.
fn cue_words(line: &str) -> String {
    let (mut out, mut rest) = (String::new(), line);
    while let Some(at) = rest.find(['<', '{']) {
        out.push_str(&rest[..at]);
        let tag = &rest[at..];
        let style = if tag.starts_with('{') { tag[1..].starts_with('\\') } else { tag[1..].starts_with(|c: char| c == '/' || c.is_ascii_alphanumeric()) };
        match tag.find(if tag.starts_with('{') { '}' } else { '>' }).filter(|_| style) {
            Some(end) => {
                let inner = &tag[1..end];
                if let Some((_, who)) = inner.split_once(' ').filter(|(v, who)| (*v == "v" || v.starts_with("v.")) && !who.trim().is_empty()) {
                    out.push_str(who.trim());
                    out.push('：');
                }
                rest = &tag[end + 1..];
            }
            None => {
                out.push_str(&tag[..1]);
                rest = &tag[1..];
            }
        }
    }
    out.push_str(rest);
    let out = out.replace("&nbsp;", " ").replace("&lrm;", "").replace("&rlm;", "").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
    out.trim().to_string()
}

// ---------- storing ----------

fn random_name(ext: &str) -> String {
    let mut b = [0u8; 12];
    let _ = getrandom::fill(&mut b);
    format!("{}.{ext}", b.iter().map(|x| format!("{x:02x}")).collect::<String>())
}

/// The folder for copies (created 0700 if missing; never a symlink).
fn folder(dir: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(dir) {
        Ok(m) if m.file_type().is_dir() => Ok(()),
        Ok(_) => Err("柚子的文件夹不是普通文件夹".into()),
        Err(_) => {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).recursive(true).create(dir).map_err(|e| format!("没能建立柚子的文件夹：{e}"))
        }
    }
}

/// Where a stored copy is, checked to be a regular file inside `dir`.
pub fn path_of(conn: &Connection, dir: &Path, id: i64) -> Result<PathBuf, String> {
    let (file, deleted): (String, Option<String>) = conn
        .query_row("SELECT file_name, deleted_at FROM artifacts WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()
        .map_err(err)?
        .ok_or("找不到这个文件")?;
    if deleted.is_some() {
        return Err("文件已删除".into());
    }
    copy_path(dir, &file)
}

/// The same by its stored name.
pub fn copy_path(dir: &Path, file: &str) -> Result<PathBuf, String> {
    if file.contains('/') || file.contains("..") {
        return Err("文件路径无效".into());
    }
    let p = dir.join(file);
    match std::fs::symlink_metadata(&p) {
        Ok(m) if m.file_type().is_file() => Ok(p),
        _ => Err("文件不见了，可能已被删除".into()),
    }
}

/// `name`, or 「名字 (2).扩展名」… when `taken` (lower case) has it; taken from now on.
pub fn numbered(name: &str, taken: &mut HashSet<String>) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > name.rfind('/').map_or(0, |s| s + 1) => name.split_at(i),
        _ => (name, ""),
    };
    let mut n = 1;
    let mut out = name.to_string();
    while !taken.insert(out.to_lowercase()) {
        n += 1;
        out = format!("{stem} ({n}){ext}");
    }
    out
}

/// Stores a prepared file (reusing an intact copy of the same bytes; a recording's by its size, not read again under
/// the database's lock). Returns its id.
pub fn store(conn: &Connection, dir: &Path, p: &Prepared) -> Result<i64, String> {
    let same: Vec<i64> = {
        let mut st = conn.prepare("SELECT id FROM artifacts WHERE sha256 = ?1 AND deleted_at IS NULL ORDER BY id").map_err(err)?;
        let rows = st.query_map([&p.sha256], |r| r.get(0)).map_err(err)?;
        rows.collect::<Result<_, _>>().map_err(err)?
    };
    for id in same {
        if let Ok(path) = path_of(conn, dir, id) {
            match &p.data {
                Content::Bytes(_) if std::fs::read(&path).is_ok_and(|b| super::pdf::sha256_hex(&b) == p.sha256) => return Ok(id),
                Content::Placed(placed) if std::fs::metadata(&path).ok().map(|m| m.len()) == std::fs::metadata(placed).ok().map(|m| m.len()) => {
                    let _ = std::fs::remove_file(placed);
                    return Ok(id);
                }
                _ => {}
            }
        }
    }
    let (target, byte_count) = match &p.data {
        Content::Placed(placed) => (placed.clone(), std::fs::metadata(placed).map_err(|e| format!("没能保存文件副本：{e}"))?.len()),
        Content::Bytes(data) => {
            folder(dir)?;
            let target = dir.join(random_name(&p.ext));
            let write = || -> std::io::Result<()> {
                use std::os::unix::fs::OpenOptionsExt;
                let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&target)?;
                f.write_all(data)?;
                f.sync_all()
            };
            write().map_err(|e| format!("没能保存文件副本：{e}"))?;
            (target, data.len() as u64)
        }
    };
    let file_name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let saved = (|| {
        let tx = Tx::begin(conn)?;
        let chars: i64 = p.segments.iter().map(|s| s.content.chars().count() as i64).sum();
        tx.execute(
            "INSERT INTO artifacts (display_name, file_name, media_type, byte_count, sha256, page_count, text_chars, row_count, source_url) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![p.name, file_name, p.media_type, byte_count as i64, p.sha256, p.page_count, chars, p.row_count, p.source_url],
        )
        .map_err(err)?;
        let id = tx.last_insert_rowid();
        for s in &p.segments {
            tx.execute(
                "INSERT INTO artifact_segments (artifact_id, ordinal, page_start, page_end, heading, content) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, s.ordinal, s.page_start, s.page_end, s.heading, s.content],
            )
            .map_err(err)?;
        }
        tx.commit()?;
        Ok::<i64, String>(id)
    })();
    if saved.is_err() {
        let _ = std::fs::remove_file(&target); // the fresh copy just written, never the user's file
    }
    saved
}

const INFO_COLS: &str = "a.id, a.display_name, a.media_type, a.page_count, a.byte_count, a.deleted_at IS NOT NULL, a.row_count, a.source_url";

fn info_row(r: &rusqlite::Row) -> rusqlite::Result<FileInfo> {
    let url: Option<String> = r.get(7)?;
    Ok(FileInfo { id: r.get(0)?, name: r.get(1)?, format: format_of(&r.get::<_, String>(2)?, url.is_some()), page_count: r.get(3)?, byte_count: r.get(4)?, deleted: r.get(5)?, row_count: r.get(6)?, url })
}

/// A copy's media type.
pub fn media_of(conn: &Connection, id: i64) -> Result<String, String> {
    conn.query_row("SELECT media_type FROM artifacts WHERE id = ?1", [id], |r| r.get(0)).map_err(err)
}

pub fn info(conn: &Connection, id: i64) -> Result<Option<FileInfo>, String> {
    conn.query_row(&format!("SELECT {INFO_COLS} FROM artifacts a WHERE a.id = ?1"), [id], info_row).optional().map_err(err)
}

/// A copy's segments, one cut the old way cut again first (`renew`).
pub fn segments(conn: &Connection, id: i64) -> Result<Vec<Segment>, String> {
    if let Some(db) = conn.path().filter(|p| !p.is_empty()) {
        renew(conn, &crate::paths::youzi_files_beside(Path::new(db)), id)?;
    }
    let mut st = conn.prepare("SELECT ordinal, page_start, page_end, heading, content FROM artifact_segments WHERE artifact_id = ?1 ORDER BY ordinal").map_err(err)?;
    let rows = st.query_map([id], |r| Ok(Segment { ordinal: r.get(0)?, page_start: r.get(1)?, page_end: r.get(2)?, heading: r.get(3)?, content: r.get(4)? })).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

/// A table stored before youzi v56 (`artifacts.old_table`: rows numbered from the first data row, a big one pointing at
/// the gone pomelo_table) is cut again from its copy, once, as adding it would now (physical row numbers, the engine's
/// excel_read / excel_find for the rest). Subtitles stored before 2.2.0 (cut like any text: segments without a time) are
/// cut by their times. A copy that is gone or can't be read keeps its old segments.
pub fn renew(conn: &Connection, dir: &Path, id: i64) -> Result<(), String> {
    let old: Option<(String, bool, bool, Option<i64>)> = conn
        .query_row(
            "SELECT display_name, old_table, (lower(file_name) GLOB '*.srt' OR lower(file_name) GLOB '*.vtt') AND EXISTS (SELECT 1 FROM artifact_segments s WHERE s.artifact_id = a.id AND s.heading IS NULL), row_count
               FROM artifacts a WHERE id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .optional()
        .map_err(err)?;
    let Some((name, table, _, rows)) = old.filter(|o| o.1 || o.2) else { return Ok(()) };
    let Ok(path) = path_of(conn, dir, id) else { return Ok(()) };
    let (segs, rows) = if table {
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let Ok(sheets) = super::office::read_table(&path, &ext) else { return Ok(()) };
        let (segs, rows) = super::office::table_segments(&sheets, &name, false);
        (segs, Some(rows))
    } else {
        let segs = std::fs::read(&path).ok().and_then(|b| decode(&b).ok()).map(|t| split_subtitles(&t)).unwrap_or_default();
        if segs.is_empty() {
            return Ok(()); // no time in it: text
        }
        (segs, rows)
    };
    let tx = Tx::begin(conn)?;
    tx.execute("DELETE FROM artifact_segments WHERE artifact_id = ?1", [id]).map_err(err)?;
    for s in &segs {
        tx.execute("INSERT INTO artifact_segments (artifact_id, ordinal, page_start, page_end, heading, content) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![id, s.ordinal, s.page_start, s.page_end, s.heading, s.content]).map_err(err)?;
    }
    let chars: i64 = segs.iter().map(|s| s.content.chars().count() as i64).sum();
    tx.execute("UPDATE artifacts SET text_chars = ?1, row_count = ?2, old_table = 0 WHERE id = ?3", params![chars, rows, id]).map_err(err)?;
    tx.commit()
}

/// A readable copy (not deleted, with text), or why not.
pub fn usable(conn: &Connection, id: i64) -> Result<FileInfo, String> {
    let f = info(conn, id)?.ok_or("附件不存在了，请重新选择")?;
    if f.deleted {
        return Err(format!("「{}」已删除，请重新选择", f.name));
    }
    Ok(f)
}

// ---------- in messages ----------

pub fn attach(conn: &Connection, message_id: i64, ids: &[i64]) -> Result<(), String> {
    let mut seen = vec![];
    for id in ids {
        if seen.contains(id) {
            continue;
        }
        usable(conn, *id)?;
        conn.execute("INSERT INTO message_attachments (message_id, artifact_id, position) VALUES (?1, ?2, ?3)", params![message_id, id, seen.len() as i64]).map_err(err)?;
        seen.push(*id);
    }
    Ok(())
}

pub fn attachments_of(conn: &Connection, message_id: i64) -> Result<Vec<FileInfo>, String> {
    let mut st = conn.prepare(&format!("SELECT {INFO_COLS} FROM message_attachments m JOIN artifacts a ON a.id = m.artifact_id WHERE m.message_id = ?1 ORDER BY m.position")).map_err(err)?;
    let rows = st.query_map([message_id], info_row).map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

// ---------- commands ----------

/// Stores a copy of a file the user chose (from the dialog or dropped on the window), remembering where
/// it came from (the file Word 工具箱 / 文本工具箱 change).
#[tauri::command]
pub async fn youzi_import_file(app: tauri::AppHandle, path: String) -> Result<FileInfo, String> {
    use tauri::Manager;
    let st = app.state::<crate::AppState>();
    let dir = st.youzi.files_dir().to_path_buf();
    let (p, d) = (PathBuf::from(&path), dir.clone());
    let prepared = tauri::async_runtime::spawn_blocking(move || chosen(&p, &d)).await.map_err(|e| e.to_string())??;
    st.youzi.with_db(|c| {
        let id = store(c, &dir, &prepared)?;
        remember_source(c, id, Path::new(&path))?;
        info(c, id)?.ok_or_else(|| "没能保存文件副本".to_string())
    })
}

/// Where a copy came from (the latest file with its content).
pub fn remember_source(conn: &Connection, id: i64, path: &Path) -> Result<(), String> {
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    conn.execute("UPDATE artifacts SET source_path = ?1 WHERE id = ?2", params![full.display().to_string(), id]).map(|_| ()).map_err(err)
}

/// The file a copy came from, if it was added from disk and is still there.
pub fn source_of(conn: &Connection, id: i64) -> Result<Option<String>, String> {
    let p: Option<String> = conn.query_row("SELECT source_path FROM artifacts WHERE id = ?1", [id], |r| r.get(0)).optional().map_err(err)?.flatten();
    Ok(p.filter(|p| Path::new(p).is_file()))
}

fn save(app: &tauri::AppHandle, prepared: &Prepared) -> Result<FileInfo, String> {
    use tauri::Manager;
    let st = app.state::<crate::AppState>();
    let dir = st.youzi.files_dir().to_path_buf();
    st.youzi.with_db(|c| {
        let id = store(c, &dir, prepared)?;
        info(c, id)?.ok_or_else(|| "没能保存文件副本".to_string())
    })
}

/// A pasted image (⌘V in the input).
#[tauri::command]
pub fn youzi_import_image(app: tauri::AppHandle, name: String, bytes: Vec<u8>) -> Result<FileInfo, String> {
    save(&app, &prepare_image(&name, bytes)?)
}

/// http(s) only; a bare address gets https://.
pub fn clean_url(url: &str) -> Result<String, String> {
    let u = url.trim();
    let u = if u.contains("://") { u.to_string() } else { format!("https://{u}") };
    let host = u.split("://").nth(1).unwrap_or("").split(['/', '?', '#']).next().unwrap_or("");
    if !(u.starts_with("https://") || u.starts_with("http://")) || host.is_empty() || !host.contains('.') || u.chars().any(char::is_whitespace) {
        return Err("网址不对，应为 https://… 这样的网页地址".into());
    }
    Ok(u)
}

const MAX_PAGE: usize = 5 * 1024 * 1024;

/// (the page's bytes, its Content-Type).
async fn fetch_page(url: &str) -> Result<(Vec<u8>, String), String> {
    let c = reqwest::Client::builder().user_agent("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Pomelo").timeout(std::time::Duration::from_secs(20)).build().map_err(|e| e.to_string())?;
    let r = c.get(url).send().await.map_err(|e| if e.is_timeout() { "网页 20 秒都没打开，稍后再试".to_string() } else { "打不开这个网页，检查一下网址和网络".to_string() })?;
    if !r.status().is_success() {
        return Err(format!("网页打不开（{}）", r.status().as_u16()));
    }
    let kind = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_lowercase();
    if !kind.is_empty() && !kind.contains("html") && !kind.contains("text") {
        return Err("这个网址不是网页（可以下载下来当文件添加）".into());
    }
    let bytes = r.bytes().await.map_err(|_| "网页没能读完".to_string())?;
    if bytes.len() > MAX_PAGE {
        return Err("网页太大了".into());
    }
    Ok((bytes.to_vec(), kind))
}

/// A made-up page (dev builds and tests: no network).
pub fn mock_page(url: &str) -> (String, String) {
    let host = url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url).to_string();
    (format!("示例网页（{host}）"), format!("# 示例网页\n\n这是开发版的模拟网页正文，没有联网。\n\n## 第一部分\n\n租房前要看采光、噪音和通勤时间；押一付三，合同要看清楚。\n\n## 第二部分\n\n网址：{url}"))
}

/// A web page by its address: the article's text is saved as a copy (dev builds: a made-up page).
#[tauri::command]
pub async fn youzi_import_web(app: tauri::AppHandle, url: String) -> Result<FileInfo, String> {
    let (url, title, text) = web_page(&app, &url).await?;
    save(&app, &prepare_web(&url, &title, &text))
}

/// A web page's article: (address, title, text); mock mode makes one up.
pub async fn web_page(app: &tauri::AppHandle, url: &str) -> Result<(String, String, String), String> {
    use tauri::Manager;
    let url = clean_url(url)?;
    let mode = app.state::<crate::AppState>().youzi.mode;
    let (title, text) = if mode == super::Mode::Mock {
        mock_page(&url)
    } else {
        let (html, kind) = fetch_page(&url).await?;
        let u = url.clone();
        tauri::async_runtime::spawn_blocking(move || super::office::web_article(&html, &u, &kind, mode)).await.map_err(|e| e.to_string())??
    };
    Ok((url, title, text))
}

/// Opens a stored copy in its default app.
#[tauri::command]
pub fn youzi_open_file(app: tauri::AppHandle, id: i64) -> Result<(), String> {
    use tauri::Manager;
    use tauri_plugin_opener::OpenerExt;
    let st = app.state::<crate::AppState>();
    let dir = st.youzi.files_dir().to_path_buf();
    let path = st.youzi.with_db(|c| path_of(c, &dir, id))?;
    app.opener().open_path(path.display().to_string(), None::<&str>).map_err(|e| format!("打不开这个文件：{e}"))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;

    pub fn temp_file(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    /// Stores a file with these contents; returns its id.
    pub fn add(c: &Connection, dir: &Path, name: &str, bytes: &[u8]) -> i64 {
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let files = dir.join("files");
        store(c, &files, &chosen(&temp_file(&src, name, bytes), &files).unwrap()).unwrap()
    }

    /// A zip of (name, text) entries, stored (what .pptx / .xlsx are).
    fn zipped(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, text) in entries {
            w.start_file(*name, opts).unwrap();
            w.write_all(text.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    /// A real page through the same path (one GET, no user data). Opt-in:
    ///   POMELO_REAL_WEB=1 cargo test real_web_page -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_web_page() {
        if std::env::var("POMELO_REAL_WEB").as_deref() != Ok("1") {
            return;
        }
        let url = clean_url("https://en.wikipedia.org/wiki/Pomelo").unwrap();
        let (html, kind) = tauri::async_runtime::block_on(fetch_page(&url)).unwrap();
        let cat = crate::youzi::skills::enginekit::installed_for_tests().unwrap();
        let (title, text) = super::super::office::web_article_with(&cat, &html, &url, &kind, crate::youzi::skills::enginekit::app_and_ledger(crate::youzi::Mode::Mock)).unwrap();
        println!("{title}\n{}…", text.chars().take(400).collect::<String>());
        assert!(title.contains("Pomelo") && text.contains("citrus"));
        let p = prepare_web(&url, &title, &text);
        assert!(p.segments.len() > 1);
    }

    #[test]
    fn word_powerpoint_excel_csv_and_images() {
        let dir = crate::db::tests::temp_dir("youzi-office");
        // Word (engine-word): one made by textutil from text, and an old .doc (the engine reads its text)
        let txt = temp_file(&dir, "src.txt", "租房笔记\n押一付三，合同看清楚。".as_bytes());
        for (name, kind) in [("笔记.docx", "docx"), ("笔记.doc", "doc")] {
            let out = dir.join(name);
            assert!(std::process::Command::new("/usr/bin/textutil").args(["-convert", kind, "-output"]).arg(&out).arg(&txt).status().unwrap().success());
            let p = prepare(&out).unwrap();
            assert_eq!(format_of(p.media_type, false), "Word");
            assert!(p.segments[0].content.contains("租房笔记\n押一付三，合同看清楚。"), "{name}: {}", p.segments[0].content);
        }
        assert!(prepare(&temp_file(&dir, "坏.docx", b"PK not a zip")).unwrap_err().contains("读不了这个 Word 文件"));
        // PowerPoint: one segment per slide with text, labelled by slide
        let slide = |t: &str| format!(r#"<p:sld xmlns:a="a" xmlns:p="p"><a:p><a:r><a:t>{t}</a:t></a:r></a:p></p:sld>"#);
        let pptx = temp_file(&dir, "汇报.pptx", &zipped(&[("ppt/slides/slide2.xml", &slide("第二页")), ("ppt/slides/slide1.xml", &slide("开场")), ("ppt/slides/slide10.xml", &slide(""))]));
        let p = prepare(&pptx).unwrap();
        assert_eq!((p.page_count, p.segments.len(), p.segments[1].label(), p.segments[1].content.as_str()), (Some(3), 2, "第 2 页".to_string(), "第二页"));
        // no text: a scan, or pictures only, is one line saying so (a cloud model looks at it); nothing at all is refused
        let scan = temp_file(&dir, "收据.pdf", &crate::youzi::pdf::tests::sample_pdf(&["", ""]));
        let p = prepare(&scan).unwrap();
        assert_eq!((p.media_type, p.page_count, p.segments.len(), p.segments[0].label()), ("application/pdf", Some(2), 1, "第 1–2 页".to_string()));
        assert!(p.segments[0].content.contains("可能是扫描件，共 2 页"), "{}", p.segments[0].content);
        assert_eq!(read(&scan, false).err().as_deref(), Some(SCANNED_PDF)); // the 知识库 still lists it by name
        let pic = r#"<p:sld xmlns:a="a" xmlns:p="p" xmlns:r="r"><a:blip r:embed="rId1"/></p:sld>"#;
        let rels = r#"<Relationships xmlns="p"><Relationship Id="rId1" Type="t" Target="../media/image1.png"/></Relationships>"#;
        let shots = temp_file(&dir, "截图.pptx", &zipped(&[("ppt/slides/slide1.xml", pic), ("ppt/slides/_rels/slide1.xml.rels", rels), ("ppt/media/image1.png", "png")]));
        let p = prepare(&shots).unwrap();
        assert_eq!((p.page_count, p.segments[0].content.as_str()), (Some(1), "（这个 PowerPoint 里没有文字，只有 1 张图片：只有云端模型能看。）"));
        let empty = temp_file(&dir, "空.pptx", &zipped(&[("ppt/slides/slide1.xml", &slide(""))]));
        assert_eq!(prepare(&empty).err().as_deref(), Some(NO_SLIDE_TEXT));
        // Excel: a minimal workbook
        let xlsx = temp_file(&dir, "城市.xlsx", &zipped(&[
            ("[Content_Types].xml", r#"<?xml version="1.0"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#),
            ("_rels/.rels", r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#),
            ("xl/workbook.xml", r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="人口" sheetId="1" r:id="rId1"/></sheets></workbook>"#),
            ("xl/_rels/workbook.xml.rels", r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#),
            ("xl/worksheets/sheet1.xml", r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>城市</t></is></c><c r="B1" t="inlineStr"><is><t>人口</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>上海</t></is></c><c r="B2"><v>2487</v></c></row></sheetData></worksheet>"#),
        ]));
        let p = prepare(&xlsx).unwrap();
        assert_eq!((format_of(p.media_type, false), p.row_count), ("Excel", Some(1)));
        assert!(p.segments[0].content.contains("2. | 上海 | 2487 |"), "{}", p.segments[0].content);
        // a big CSV keeps a preview; the rest is the engine's excel_read / excel_find
        let mut csv = String::from("编号,名称\n");
        for i in 1..=300 {
            csv.push_str(&format!("{i},第{i}项\n"));
        }
        let path = temp_file(&dir, "清单.csv", csv.as_bytes());
        let p = prepare(&path).unwrap();
        assert_eq!((p.row_count, p.segments.len()), (Some(300), 1));
        assert!(p.segments[0].content.contains("前 50 行") && p.segments[0].content.contains("file 填「清单.csv」") && p.segments[0].content.contains("51. | 50 | 第50项 |"), "{}", p.segments[0].content);
        assert_eq!(read(&path, true).unwrap().segments.iter().filter(|s| s.content.contains("301. | 300 | 第300项 |")).count(), 1);
        // images: no text; a big one is shrunk for sending
        let png = dir.join("小.png");
        std::fs::write(&png, super::super::office::tests_png()).unwrap();
        let big = dir.join("大.png");
        assert!(std::process::Command::new("/usr/bin/sips").args(["-z", "40", "3000"]).arg(&png).arg("--out").arg(&big).output().unwrap().status.success());
        let p = prepare(&big).unwrap();
        assert_eq!((format_of(p.media_type, false), p.segments.len()), ("图片", 0));
        let (media, data) = super::super::office::image_for_model(&big, "image/png", &dir.join("tmp")).unwrap();
        assert_eq!(media, "image/png");
        // the PNG header's width (bytes 16–19), after base64
        let table = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let bits: Vec<u8> = data.bytes().take(32).map(|c| table.iter().position(|t| *t == c).unwrap() as u8).collect();
        let bytes: Vec<u8> = bits.chunks(4).flat_map(|q| [q[0] << 2 | q[1] >> 4, q[1] << 4 | q[2] >> 2, q[2] << 6 | q[3]]).collect();
        assert_eq!(u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]), 1568);
        assert!(prepare_image("粘贴的图片.png", std::fs::read(&png).unwrap()).is_ok() && prepare_image("x.txt", b"a".to_vec()).is_err());
        // a web page's text, with its address
        let p = prepare_web("https://example.com/a", "租房笔记", "# 租房\n\n押一付三");
        assert_eq!((p.name.as_str(), p.source_url.as_deref(), format_of(p.media_type, true)), ("租房笔记", Some("https://example.com/a"), "网页"));
        assert_eq!(clean_url("example.com/x").unwrap(), "https://example.com/x");
        assert!(clean_url("ftp://x.com").is_err() && clean_url("not a url").is_err());
    }

    #[test]
    fn markdown_splits_by_heading_outside_fences_and_long_sections() {
        let s = split_text("intro\n# A\none\n```\n# not a heading\n```\n## B\ntwo", true);
        assert_eq!(s.iter().map(|x| x.heading.clone()).collect::<Vec<_>>(), [None, Some("A".into()), Some("B".into())]);
        assert_eq!(s.iter().map(|x| x.content.as_str()).collect::<String>(), "intro\n# A\none\n```\n# not a heading\n```\n## B\ntwo");
        let long = "字".repeat(13_000);
        let s = split_text(&long, false);
        assert_eq!(s.iter().map(|x| x.content.chars().count()).collect::<Vec<_>>(), [6000, 6000, 1000]);
        assert_eq!((s[2].label(), Segment { ordinal: 0, page_start: Some(3), page_end: Some(4), heading: None, content: "".into() }.label()), ("第 3 段".into(), "第 3–4 页".into()));
        assert_eq!([page_of("a.pdf · 第 12 页"), page_of("报告第 3 页.pdf · 第 5 页 · 本机识别"), page_of("a.pdf · 第 3–4 页"), page_of("a.md · 引言")], [Some(12), Some(5), None, None]);
    }

    #[test]
    fn preparing_checks_format_text_and_encoding() {
        let dir = crate::db::tests::temp_dir("youzi-prepare");
        assert!(prepare(&temp_file(&dir, "a.zip", b"x")).unwrap_err().contains("只支持"));
        assert!(prepare(&temp_file(&dir, "a.txt", b"")).unwrap_err().contains("空的"));
        assert!(prepare(&temp_file(&dir, "b.txt", b" \n ")).unwrap_err().contains("空白"));
        assert!(prepare(&temp_file(&dir, "c.txt", &[0xff, 0x00, 0x80])).is_err());
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("你好\r\n世界".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(prepare(&temp_file(&dir, "d.txt", &utf16)).unwrap().segments[0].content, "你好\n世界");
        // saved as GBK (no BOM): the engine guesses it
        let gbk: &[u8] = &[0xd5, 0xf2, 0xc9, 0xcf, 0xb5, 0xc4, 0xc8, 0xcb, 0xcb, 0xb5, 0xa3, 0xac, 0xbd, 0xf1, 0xc4, 0xea, 0xb5, 0xc4, 0xd3, 0xea, 0xc0, 0xb4, 0xb5, 0xc3, 0xd4, 0xe7, 0xa1, 0xa3, 0x0d, 0x0a, 0xb5, 0xda, 0xb6, 0xfe, 0xd0, 0xd0, 0xd2, 0xb2, 0xca, 0xc7, 0xd6, 0xd0, 0xce, 0xc4, 0xa1, 0xa3];
        assert_eq!(prepare(&temp_file(&dir, "g.txt", gbk)).unwrap().segments[0].content, "镇上的人说，今年的雨来得早。\n第二行也是中文。");
        std::os::unix::fs::symlink(dir.join("d.txt"), dir.join("e.txt")).unwrap();
        assert!(prepare(&dir.join("e.txt")).unwrap_err().contains("符号链接"));
        let pdf = prepare(&temp_file(&dir, "f.pdf", &crate::youzi::pdf::tests::sample_pdf(&["Page one", "Page two"]))).unwrap();
        assert_eq!((pdf.page_count, pdf.segments.len(), pdf.segments[1].label()), (Some(2), 2, "第 2 页".into()));
    }

    #[test]
    fn same_bytes_are_stored_once() {
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("youzi-store");
        let a = add(&c, &dir, "笔记.md", b"# Hi\ntext");
        assert_eq!(add(&c, &dir, "另一个名字.md", b"# Hi\ntext"), a);
        assert_eq!(std::fs::read_dir(dir.join("files")).unwrap().count(), 1);
        assert_eq!(segments(&c, a).unwrap()[0].heading.as_deref(), Some("Hi"));
        // a copy that went missing is not reused
        std::fs::remove_file(path_of(&c, &dir.join("files"), a).unwrap()).unwrap();
        let b = add(&c, &dir, "笔记.md", b"# Hi\ntext");
        assert_ne!(a, b);
    }

    /// A recording is cloned, never read whole: 200 MB doesn't bind it, 4 GB does; the same one is kept once.
    #[test]
    fn a_recording_is_cloned_and_kept_once() {
        use std::os::unix::fs::PermissionsExt;
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("youzi-recording");
        let files = dir.join("files");
        // (sparse: 300 MB on no disk; a few real bytes, so there is something to share)
        let src = temp_file(&dir, "周会.m4a", &vec![7u8; 1 << 20]);
        std::fs::OpenOptions::new().write(true).open(&src).unwrap().set_len(300 << 20).unwrap();
        let p = chosen(&src, &files).unwrap();
        assert_eq!((format_of(p.media_type, false), p.segments.len()), ("录音", 0));
        let id = store(&c, &files, &p).unwrap();
        let kept = path_of(&c, &files, id).unwrap();
        assert_eq!((std::fs::metadata(&kept).unwrap().len(), std::fs::metadata(&kept).unwrap().permissions().mode() & 0o777), (300 << 20, 0o600));
        if let Some(info) = crate::youzi::assistants::janitor::system::clone_info(&kept) {
            assert!(info.shared && info.private < 1 << 20, "not a clone: {info:?}");
        }
        assert_eq!(store(&c, &files, &chosen(&src, &files).unwrap()).unwrap(), id);
        assert_eq!(std::fs::read_dir(&files).unwrap().count(), 1);
        // nothing of a VAULT, however it is named
        std::fs::create_dir_all(dir.join("vault.x")).unwrap();
        for p in [temp_file(&dir.join("vault.x"), "周会.m4a", b"moov"), temp_file(&dir, "Vault.pptx", b"PK")] {
            assert!(chosen(&p, &files).is_err());
        }
        // a video too; over 4 GB, empty, or a link: refused, nothing left behind
        let video = temp_file(&dir, "讲座.MOV", b"moov");
        assert_eq!(format_of(chosen(&video, &files).unwrap().media_type, false), "视频");
        let n = std::fs::read_dir(&files).unwrap().count();
        let big = temp_file(&dir, "很长.mp4", b"x");
        std::fs::OpenOptions::new().write(true).open(&big).unwrap().set_len(MAX_RECORDING + 1).unwrap();
        assert!(chosen(&big, &files).unwrap_err().contains("4 GB"));
        assert!(chosen(&temp_file(&dir, "空.wav", b""), &files).unwrap_err().contains("空的"));
        std::os::unix::fs::symlink(&src, dir.join("链接.m4a")).unwrap();
        assert!(chosen(&dir.join("链接.m4a"), &files).unwrap_err().contains("符号链接"));
        assert_eq!(std::fs::read_dir(&files).unwrap().count(), n);
    }

    /// Subtitles are text; the picture kinds models don't take are sent as JPEG, an SVG as PNG.
    #[test]
    fn subtitles_and_the_other_picture_kinds() {
        let dir = crate::db::tests::temp_dir("youzi-kinds");
        for name in ["会.srt", "会.vtt"] {
            let p = prepare(&temp_file(&dir, name, "1\n00:00:01,000 --> 00:00:02,000\n先说分工\n".as_bytes())).unwrap();
            assert_eq!((format_of(p.media_type, false), p.segments.len(), p.segments[0].label(), p.segments[0].content.as_str()), ("文本", 1, "00:00:01".to_string(), "先说分工"), "{name}");
        }
        // no cue in it: read as it is
        assert_eq!(prepare(&temp_file(&dir, "稿.srt", "只是一段话".as_bytes())).unwrap().segments[0].content, "只是一段话");
        let png = temp_file(&dir, "a.png", &super::super::office::tests_png());
        for (ext, format, sent) in [("avif", "avif", "image/jpeg"), ("tiff", "tiff", "image/jpeg"), ("bmp", "bmp", "image/jpeg"), ("heic", "heic", "image/jpeg")] {
            let out = dir.join(format!("a.{ext}"));
            let made = std::process::Command::new("/usr/bin/sips").args(["-s", "format", format]).arg(&png).arg("--out").arg(&out).output().unwrap();
            assert!(made.status.success() && out.is_file(), "{ext}: {made:?}");
            let p = prepare(&out).unwrap();
            assert_eq!((format_of(p.media_type, false), p.segments.len()), ("图片", 0), "{ext}");
            assert_eq!(super::super::office::image_for_model(&out, p.media_type, &dir.join("tmp")).unwrap().0, sent, "{ext}");
        }
        let svg = temp_file(&dir, "a.svg", br##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#f00"/></svg>"##);
        let p = prepare(&svg).unwrap();
        let (media, data) = super::super::office::image_for_model(&svg, p.media_type, &dir.join("tmp")).unwrap();
        assert_eq!((format_of(p.media_type, false), media.as_str(), data.starts_with("iVBOR")), ("图片", "image/png", true));
    }

    #[test]
    fn subtitles_are_cut_by_time_without_numbers_and_styles() {
        // a blank line missing, one too many, a line that is only a number, entities, styles
        let srt = "1\r\n00:00:01,000 --> 00:00:02,000\r\n{\\an8}<font color=\"#fff\">开头</font>\r\n2\r\n00:00:03,000 --> 00:00:04,000\r\n\r\n2026\r\n\r\n3\r\n01:02:05,5 --> 01:02:06,000\r\nA &amp; B，3 < 5\r\n";
        assert_eq!(cues(srt), [(1, "开头".to_string()), (3, "2026".into()), (3725, "A & B，3 < 5".into())]);
        // not numbered: a number is what is said
        assert_eq!(cues("00:01,0 --> 00:02,0\n42\n\n00:03,0 --> 00:04,0\n好"), [(1, "42".to_string()), (3, "好".into())]);
        let vtt = "\u{feff}WEBVTT - 课\n\nSTYLE\n::cue { color: red }\n\n第一条\n00:01.000 --> 00:02.000 line:0\n<v.loud 林小柚>你好</v>\n\nNOTE 不算\n\n00:03.000 --> 00:04.000\n<i></i>\n";
        assert_eq!(cues(vtt.trim_start_matches('\u{feff}')), [(1, "林小柚：你好".to_string())]);
        // long ones: a passage each, by time
        let long: String = (0..200).map(|i| format!("{}\n00:{:02}:{:02},000 --> 00:59:00,000\n这是第{i}句话，说一点点事情。\n\n", i + 1, i / 60, i % 60)).collect();
        let segs = split_subtitles(&long);
        assert!(segs.len() > 5 && segs.iter().all(|s| crate::youzi::index::split(&s.content).len() == 1));
        assert_eq!((segs[0].label(), segs.iter().map(|s| s.content.lines().count()).sum::<usize>()), ("00:00:00".into(), 200));
    }

    /// A table stored before youzi v56 is cut again the first time it is read (physical row numbers, no pomelo_table);
    /// one whose copy is gone keeps its old segments.
    #[test]
    fn old_table_segments_are_cut_again_when_read() {
        let root = crate::db::tests::temp_dir("youzi-old-table");
        let mut c = Connection::open(root.join("youzi.db")).unwrap();
        crate::db::configure(&c).unwrap();
        crate::db::migrate_as(&mut c, crate::youzi::store::MIGRATIONS, None, crate::backup::Store::Youzi).unwrap();
        let mut csv = String::from("编号,名称\n");
        for i in 1..=300 {
            csv.push_str(&format!("{i},第{i}项\n"));
        }
        let old = "表「清单」共 300 行 2 列，这里是表头和前 50 行（行号在前）。其他行没有给出：要看用 pomelo_table 查（file 填「清单.csv」，sheet 填「清单」）。\n| 编号 | 名称 |\n1. | 1 | 第1项 |";
        let stored = |file: &str| {
            c.execute("INSERT INTO artifacts (display_name, file_name, media_type, byte_count, sha256, text_chars, row_count, old_table) VALUES ('清单.csv', ?1, 'text/csv', 1, ?1, 1, 300, 1)", [file]).unwrap();
            let id = c.last_insert_rowid();
            c.execute("INSERT INTO artifact_segments (artifact_id, ordinal, heading, content) VALUES (?1, 0, '表「清单」', ?2)", params![id, old]).unwrap();
            id
        };
        let files = crate::paths::youzi_files_beside(&root.join("youzi.db"));
        std::fs::create_dir_all(&files).unwrap();
        std::fs::write(files.join("a.csv"), &csv).unwrap();
        let (a, gone) = (stored("a.csv"), stored("b.csv"));
        let segs = segments(&c, a).unwrap();
        let text: String = segs.iter().map(|s| s.content.as_str()).collect();
        assert!(!text.contains("pomelo_table") && text.contains("2. | 1 | 第1项 |") && text.contains("file 填「清单.csv」"), "{text}");
        assert_eq!(c.query_row("SELECT old_table, row_count FROM artifacts WHERE id = ?1", [a], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).unwrap(), (0, 300));
        assert_eq!(segments(&c, a).unwrap(), segs);
        assert_eq!(segments(&c, gone).unwrap()[0].content, old);
        // a copy that can't be read keeps them too
        std::fs::write(files.join("b.csv"), "\n\n").unwrap();
        assert_eq!(segments(&c, gone).unwrap()[0].content, old);
    }
}
