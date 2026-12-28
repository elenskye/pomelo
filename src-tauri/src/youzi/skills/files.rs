//! 读文件 (`pomelo_file`): the question's own files — attachments (this and earlier
//! questions on the path) — read from their stored text, never any other
//! file. Three views: `outline` (each file's segments: 第 3 页 / a heading, how it starts), `read`
//! (segments by number, 1-based as the outline shows them) and `find` (segments containing every word).
//! What it reads is numbered as a source (cite.rs) for the reply to cite. `read_view` / `find_view` /
//! `outline` are shared with 查知识库's whole-file reading (knowledge.rs `browse`). Two more views, run in chat.rs
//! off the database's lock: `images` lists what a Word / PowerPoint / PDF holds, `look` sends one to a cloud model
//! (office.rs; numbered as a source, at most `MAX_IMAGES` a reply with the rest).
//! - Long material (`excerpts`): when the question's files don't fit and this skill is offered, the
//!   question goes with their outline and the segments that share the most words with it (rarer words
//!   count more; at most 8, each at least half the best score, cut to about 1500 characters; a file
//!   none of whose segments was picked shows its first one), and 柚子 reads the rest with the tool —
//!   instead of reading everything in segments first. The outline numbers segments 「第 3 段」, never
//!   in brackets, so they aren't taken for citations.

use crate::youzi::cite::Sources;
use crate::youzi::context;
use crate::youzi::data::Answer;
use crate::youzi::files::{self, Segment};
use crate::youzi::reading::{Kind, Source};
use rusqlite::Connection;
use serde_json::Value;

pub const TOOL: &str = "pomelo_file";
pub const PDF_READ: &str = "pdf_read";
/// What 读文件 and 查知识库 say of a PDF (the PDF 工具箱 reads them, 1.2.0): its tools as the engine's list has them.
/// None: this reply hasn't got pdf_read (`given`: its 技能 is off or not ticked; `engine` missing, too old, stuck), so
/// they read PDFs themselves, from the stored text.
pub fn pdf_hint(given: bool) -> Option<String> {
    given.then(|| super::enginekit::pdf_hint(&super::enginekit::known())).flatten()
}

fn is_pdf(m: &Material) -> bool {
    ext_of(&m.name) == "pdf"
}
const EXCERPT_CHARS: usize = 1500;
const OUTLINE_START: usize = 24;
/// Long material: at most this many segments go with the question, each scoring at least this share of the best.
const PICK_MAX: usize = 8;
const PICK_SHARE: f64 = 0.5;

/// A file the question carries.
#[derive(Debug, Clone, PartialEq)]
pub struct Material {
    pub artifact: i64,
    pub name: String,
}

/// The question's text files, in order (images and recordings have nothing to read: `media`).
pub fn materials(sources: &[Source]) -> Vec<Material> {
    let mut out: Vec<Material> = vec![];
    for s in sources.iter().filter(|s| matches!(s.kind, Kind::Attachment | Kind::Excerpt) && s.artifact > 0) {
        if !out.iter().any(|m| m.artifact == s.artifact) {
            out.push(Material { artifact: s.artifact, name: s.name.clone() });
        }
    }
    out
}

/// Its images, recordings and videos: the engine's image_* and audio_* tools read them.
pub fn media(sources: &[Source]) -> Vec<Material> {
    sources.iter().filter(|s| matches!(s.kind, Kind::Image | Kind::Recording) && s.artifact > 0).map(|s| Material { artifact: s.artifact, name: s.name.clone() }).collect()
}

/// One file's outline: 「第 3 段 · 第 2 页：开头的字…」 per segment (a long one shows its start and end);
/// no brackets, which are for citing.
pub(crate) fn outline(name: &str, segs: &[Segment], lines_max: usize) -> String {
    // how it starts, after its own heading line
    let start = |s: &Segment| {
        let c = s.content.trim_start();
        let body = if c.starts_with('#') { c.split_once('\n').map_or("", |x| x.1) } else { c };
        crate::youzi::data::clip(body, OUTLINE_START)
    };
    let line = |s: &Segment| {
        let (n, label) = (format!("第 {} 段", s.ordinal + 1), s.label());
        if label == n { format!("{n}：{}", start(s)) } else { format!("{n} · {label}：{}", start(s)) }
    };
    let mut out = vec![format!("《{name}》共 {} 段：", segs.len())];
    if segs.len() <= lines_max {
        out.extend(segs.iter().map(line));
    } else {
        let head = lines_max * 2 / 3;
        out.extend(segs[..head].iter().map(line));
        out.push(format!("……（中间还有 {} 段）", segs.len() - head - (lines_max - head)));
        out.extend(segs[segs.len() - (lines_max - head)..].iter().map(line));
    }
    out.join("\n")
}

/// Words of a question to match: pairs of Chinese characters, Latin words of 2+ letters.
fn terms(q: &str) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    let chars: Vec<char> = q.to_lowercase().chars().collect();
    let han = |c: char| ('\u{4e00}'..='\u{9fff}').contains(&c);
    for w in chars.windows(2) {
        if han(w[0]) && han(w[1]) {
            out.push(w.iter().collect());
        }
    }
    let mut word = String::new();
    for c in chars.iter().chain(std::iter::once(&' ')) {
        if c.is_ascii_alphanumeric() {
            word.push(*c);
        } else {
            if word.len() >= 2 {
                out.push(std::mem::take(&mut word));
            }
            word.clear();
        }
    }
    out.sort();
    out.dedup();
    out
}

/// How much each word says: rarer across the segments counts more, one in most of them almost nothing.
fn weights(contents: &[String], terms: &[String]) -> Vec<f64> {
    let n = contents.len() as f64;
    terms.iter().map(|t| ((n + 1.0) / (contents.iter().filter(|c| c.contains(t.as_str())).count() as f64 + 0.5)).ln().max(0.0)).collect()
}

fn score(lower: &str, terms: &[String], weights: &[f64]) -> f64 {
    terms.iter().zip(weights).filter(|(t, _)| lower.contains(t.as_str())).map(|(_, w)| w).sum()
}

/// The question with the outline of material too long to send whole.
pub fn long_prompt(question: &str, directory: &str) -> String {
    format!("{question}\n\n以下附件和资料太长，没有全部给你。这是它们的目录（「第几段」是 pomelo_file 读的时候用的段号，不是出处编号）：\n\n{directory}")
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() > n { format!("{}\n……（这一段后面还有，没给）", s.chars().take(n).collect::<String>()) } else { s.to_string() }
}

/// Long material: the outline of each file (text) and the segments picked for the question (as
/// excerpt sources), within about `budget` tokens.
pub fn excerpts(conn: &Connection, question: &str, sources: &[Source], budget: i64) -> Result<(String, Vec<Source>), String> {
    let mats = materials(sources);
    let mut files_segs: Vec<(Material, Vec<Segment>)> = vec![];
    for m in mats {
        let segs = files::segments(conn, m.artifact)?;
        if !segs.is_empty() {
            files_segs.push((m, segs));
        }
    }
    let est = context::estimate;
    let lines_max = ((budget / 4) / (files_segs.len().max(1) as i64 * 20)).clamp(6, 60) as usize;
    let directory = files_segs.iter().map(|(m, segs)| outline(&m.name, segs, lines_max)).collect::<Vec<_>>().join("\n\n");
    let mut left = budget - est(&directory);
    let t = terms(question);
    let lowers: Vec<String> = files_segs.iter().flat_map(|(_, segs)| segs.iter().map(|s| s.content.to_lowercase())).collect();
    let w = weights(&lowers, &t);
    let mut ranked: Vec<(f64, usize, usize)> = vec![]; // (score, file, segment)
    let mut k = 0;
    for (fi, (_, segs)) in files_segs.iter().enumerate() {
        for si in 0..segs.len() {
            ranked.push((score(&lowers[k], &t, &w), fi, si));
            k += 1;
        }
    }
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    // the best few: the rest are in the outline for the tool
    let best = ranked.first().map_or(0.0, |r| r.0);
    let mut picked: Vec<(usize, usize)> = vec![];
    let take = |fi: usize, si: usize, picked: &mut Vec<(usize, usize)>, left: &mut i64| {
        let cost = est(&clip(&files_segs[fi].1[si].content, EXCERPT_CHARS)) + 16;
        if !picked.contains(&(fi, si)) && cost <= *left {
            *left -= cost;
            picked.push((fi, si));
        }
    };
    for (sc, fi, si) in ranked.iter().copied() {
        if sc <= 0.0 || sc < best * PICK_SHARE || picked.len() >= PICK_MAX {
            break;
        }
        take(fi, si, &mut picked, &mut left);
    }
    for fi in 0..files_segs.len() {
        if !picked.iter().any(|p| p.0 == fi) {
            take(fi, 0, &mut picked, &mut left);
        }
    }
    picked.sort();
    let out = picked
        .into_iter()
        .map(|(fi, si)| {
            let (m, segs) = &files_segs[fi];
            let s = &segs[si];
            Source { kind: Kind::Excerpt, artifact: m.artifact, ordinal: s.ordinal, name: m.name.clone(), label: format!("{} · {}", m.name, s.label()), content: clip(&s.content, EXCERPT_CHARS), kb: None, earlier: false }
        })
        .collect();
    Ok((directory, out))
}

fn failed(label: &str, why: &str) -> Answer {
    Answer::failed(format!("读文件 · {label}"), format!("没读成：{why}"))
}

/// Runs `pomelo_file` (`pdf`: the reply has pdf_read).
pub fn run(conn: &Connection, mats: &[Material], sources: &mut Sources, arguments: &str, budget: i64, pdf: bool) -> Answer {
    run_with(conn, mats, sources, arguments, budget, pdf_hint(pdf).as_deref())
}

/// `run` with what to say of a PDF given (`pdf_hint`; None: PDFs are read here like the other files).
pub fn run_with(conn: &Connection, mats: &[Material], sources: &mut Sources, arguments: &str, budget: i64, pdf_hint: Option<&str>) -> Answer {
    let args: Value = serde_json::from_str(arguments).unwrap_or(Value::Null);
    if mats.is_empty() {
        return failed("没有文件", "这个问题没有带文件");
    }
    // no file said: all of them (outline, find); else the one it names (skills/mod.rs `pick_file`)
    let mut chosen: Vec<&Material> = match super::pick_file(mats, args["file"].as_str().unwrap_or(""), |m, w| m.name == w, |m| m.name.as_str()) {
        super::Picked::One(m) => vec![m],
        super::Picked::Unsaid => mats.iter().collect(),
        super::Picked::Many(many) => many,
        super::Picked::Nothing => return failed("没有这个文件", &format!("file 写文件名（有：{}）", mats.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join("、"))),
    };
    // PDFs are the PDF 工具箱's (pdf_*) while it can read them
    let pdfs: Vec<String> = chosen.iter().filter(|m| pdf_hint.is_some() && is_pdf(m)).map(|m| format!("《{}》", m.name)).collect();
    let hint = pdf_hint.unwrap_or_default();
    chosen.retain(|m| pdf_hint.is_none() || !is_pdf(m));
    if chosen.is_empty() {
        return failed(&pdfs.join("、"), hint);
    }
    let pdf_note = if pdfs.is_empty() { String::new() } else { format!("\n\n{} 是 PDF，不在这里：{hint}", pdfs.join("、")) };
    let budget = budget.min(crate::youzi::data::MAX_RESULT * 2);
    let est = context::estimate;
    let segs_of = |m: &Material| files::segments(conn, m.artifact);
    match args["view"].as_str().unwrap_or("outline") {
        "read" => {
            if chosen.len() > 1 {
                return failed("要说是哪个文件", &format!("file 写文件名（有：{}）", chosen.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join("、")));
            }
            let m = chosen[0];
            match segs_of(m) {
                Ok(segs) => read_view("读文件", &m.name, &segs, &args, budget, &mut |seg, label, content| sources.passage(m.artifact, seg.ordinal, label, "附件和资料", content)),
                Err(e) => failed(&m.name, &e),
            }
        }
        "find" => {
            let loaded: Vec<(&Material, Vec<Segment>)> = chosen.iter().filter_map(|m| segs_of(m).ok().map(|s| (*m, s))).collect();
            let files: Vec<(&str, &[Segment])> = loaded.iter().map(|(m, s)| (m.name.as_str(), s.as_slice())).collect();
            let mut a = find_view("读文件", &files, &args, budget, &mut |i, seg, label, snippet| sources.passage(loaded[i].0.artifact, seg.ordinal, label, "附件和资料", snippet));
            a.text.push_str(&pdf_note);
            a
        }
        _ => {
            let mut parts = vec![];
            for m in &chosen {
                match segs_of(m) {
                    Ok(segs) => parts.push(outline(&m.name, &segs, 40)),
                    Err(e) => parts.push(format!("《{}》读不了：{e}", m.name)),
                }
            }
            let mut text = parts.join("\n\n");
            if est(&text) > budget {
                text = format!("{}\n……（目录太长，后面没给；指定 file 再看）", text.chars().take((budget * 2) as usize).collect::<String>());
            }
            text.push_str(&pdf_note);
            Answer { module: None, label: format!("读文件 · 目录（{} 个文件）", chosen.len()), state: "ok", text, records: vec![] }
        }
    }
}

/// Gives a segment its source number (its label and the text given), for the reply to cite.
pub(crate) type Cite<'a> = &'a mut dyn FnMut(&Segment, &str, &str) -> i64;

/// `view=read`: segments `from`–`to` (1-based, as the outline shows) of one file, numbered as sources.
pub(crate) fn read_view(what: &str, name: &str, segs: &[Segment], args: &Value, budget: i64, cite: Cite) -> Answer {
    let est = context::estimate;
    let num = |k: &str| args[k].as_u64().or_else(|| args[k].as_str().and_then(|s| s.trim().parse().ok())).map(|n| n as usize);
    let from = num("from").unwrap_or(1).max(1);
    let to = num("to").unwrap_or(from).max(from).min(segs.len());
    if from > segs.len() {
        return Answer::failed(format!("{what} · {name}"), format!("没读成：只有 {} 段", segs.len()));
    }
    let mut lines = vec![];
    let mut used = 0;
    for s in &segs[from - 1..to] {
        let room = (budget - used - 32).max(0) as usize;
        if room < 50 {
            lines.push(format!("……第 {}–{to} 段放不下了，下次少读几段", s.ordinal + 1));
            break;
        }
        let content = clip(&s.content, room.min(6000));
        let label = format!("{name} · {}", s.label());
        let n = cite(s, &label, &content);
        let line = format!("【[{n}] {label}】\n{content}");
        used += est(&line);
        lines.push(line);
    }
    Answer { module: None, label: format!("{what} · 读《{name}》第 {from}{} 段", if to > from { format!("–{to}") } else { String::new() }), state: "ok", text: lines.join("\n\n"), records: vec![] }
}

/// `view=find`: the segments of these files with every word of `keyword`, most hits first, as numbered
/// snippets (`cite` also gets the file's index).
pub(crate) fn find_view(what: &str, files: &[(&str, &[Segment])], args: &Value, budget: i64, cite: &mut dyn FnMut(usize, &Segment, &str, &str) -> i64) -> Answer {
    let est = context::estimate;
    let words: Vec<String> = args["keyword"].as_str().unwrap_or("").split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return failed("没有要找的字", "keyword 写要找的字");
    }
    let mut hits: Vec<(usize, usize, &Segment)> = vec![];
    for (i, (_, segs)) in files.iter().enumerate() {
        for s in segs.iter() {
            let lower = s.content.to_lowercase();
            if words.iter().all(|w| lower.contains(w.as_str())) {
                hits.push((words.iter().map(|w| lower.matches(w.as_str()).count()).sum(), i, s));
            }
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0));
    let total = hits.len();
    let mut lines = vec![if total == 0 { format!("没找到同时有「{}」的段落。", words.join(" ")) } else { format!("找到 {total} 段（按出现次数排）：") }];
    let mut used = est(&lines[0]);
    for (_, i, s) in hits {
        let lower = s.content.to_lowercase();
        let at = lower.find(words[0].as_str()).map_or(0, |b| lower[..b].chars().count());
        let snippet: String = s.content.chars().skip(at.saturating_sub(150)).take(400).collect();
        let label = format!("{} · {}", files[i].0, s.label());
        let body = format!("{label}（第 {} 段）：{}", s.ordinal + 1, crate::youzi::data::clip(&snippet, 400));
        if used + est(&body) + 4 > budget {
            lines.push("……后面的放不下了，可以换更具体的字".into());
            break;
        }
        let line = format!("[{}] {body}", cite(i, s, &label, &snippet));
        used += est(&line);
        lines.push(line);
    }
    let within = if files.len() == 1 { format!("在《{}》里", files[0].0) } else { String::new() };
    Answer { module: None, label: format!("{what} · {within}找「{}」· {total} 段", words.join(" ")), state: "ok", text: lines.join("\n"), records: vec![] }
}

/// The file `args.file` names (only one: it may go unsaid; skills/mod.rs `pick_file`).
pub fn pick_one<'a>(mats: &'a [Material], args: &Value) -> Result<&'a Material, String> {
    match super::pick_file(mats, args["file"].as_str().unwrap_or(""), |m, w| m.name == w, |m| m.name.as_str()) {
        super::Picked::One(m) => Ok(m),
        _ => Err(format!("file 写文件名（有：{}）", mats.iter().map(|m| m.name.as_str()).collect::<Vec<_>>().join("、"))),
    }
}

/// A file's extension, lower case.
pub fn ext_of(name: &str) -> String {
    name.rsplit_once('.').map(|(_, x)| x.to_lowercase()).unwrap_or_default()
}

/// Which of the question's files hold images, for the system message (a cloud model can look at them).
pub fn images_note(conn: &Connection, dir: &std::path::Path, mats: &[Material]) -> String {
    let mut bits = vec![];
    for m in mats {
        let ext = ext_of(&m.name);
        if ext == "pdf" {
            bits.push(format!("《{}》（PDF，能按页看）", m.name));
        } else if let Ok(path) = files::path_of(conn, dir, m.artifact) {
            let n = crate::youzi::office::media_count(&path, &ext);
            if n > 0 {
                bits.push(format!("《{}》（{n} 张图）", m.name));
            }
        }
    }
    if bits.is_empty() { String::new() } else { format!("- 能看图片的：{}\n  - 问到图、图表、扫描件时，用 pomelo_file 的 view=images 列出，再用 view=look 看", bits.join("、")) }
}

/// A citation's segment for an image (apart from the file's text segments).
pub const IMAGE_SEGMENT: i64 = 1_000_000;

/// What 读文件 and 查知识库 say of the views they share (one file's segments, its images).
pub const VIEWS: &str = "- view=outline 看目录，给每段的段号和开头\n- view=read 按段号读，用 from、to\n- view=find 按字找段落，用 keyword";
pub const IMAGES: &str = "- view=images 列出 Word、PowerPoint、PDF 里的图片\n- view=look 看一张，image 写图号，PDF 用 page 写第几页\n  - 一次一张，只有云端模型能看";

/// The parameters of those views (`file`: what names a file there).
pub fn view_params(file: &str) -> serde_json::Map<String, Value> {
    let int = |d: &str| serde_json::json!({ "type": "integer", "description": d });
    let mut p = serde_json::Map::new();
    p.insert("file".into(), serde_json::json!({ "type": "string", "description": file }));
    p.insert("from".into(), int("read：起始段号，从 1 开始"));
    p.insert("to".into(), int("read：结束段号，默认同 from"));
    p.insert("keyword".into(), serde_json::json!({ "type": "string", "description": "find：要找的字，空格隔开的都要有" }));
    p.insert("image".into(), int("look：images 列出的图号"));
    p.insert("page".into(), int("look：PDF 的第几页"));
    p
}

/// The tool definition.
pub fn tool() -> Value {
    let mut props = view_params("文件名，只有一个文件时可以不写");
    props.insert("view".into(), serde_json::json!({ "type": "string", "enum": ["outline", "read", "find", "images", "look"] }));
    serde_json::json!({ "type": "function", "function": {
        "name": TOOL,
        "description": format!("读这个问题带的附件\n资料太长、没有全部给到时用它补读\n{VIEWS}\n{IMAGES}"),
        "parameters": { "type": "object", "properties": props, "required": ["view"] }
    } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::files::tests::add;
    use crate::youzi::store::tests::memory_db;

    #[test]
    fn reading_finding_and_excerpts() {
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("skill-files");
        let md: String = (1..=12).map(|i| format!("# 第{i}节\n{}\n\n", if i == 9 { "押金在退房验收后七天内退还。".to_string() } else { "这一节讲别的事情。".repeat(30) })).collect();
        let a = add(&c, &dir, "租房手册.md", md.as_bytes());
        let label = |s: &Segment| format!("租房手册.md · {}", s.label());
        let segs = files::segments(&c, a).unwrap();
        let src: Vec<Source> = segs.iter().map(|s| Source { kind: Kind::Attachment, artifact: a, ordinal: s.ordinal, name: "租房手册.md".into(), label: label(s), content: s.content.clone(), kb: None, earlier: false }).collect();
        let mats = materials(&src);
        assert_eq!(mats, [Material { artifact: a, name: "租房手册.md".into() }]);
        let mut sources = Sources::default();
        let o = run(&c, &mats, &mut sources, r#"{"view":"outline"}"#, 4000, true);
        assert!(o.text.contains("《租房手册.md》共 12 段") && o.text.contains("第 9 段 · 第9节：押金在退房验收后七天内退还") && !o.text.contains("[9]"), "{}", o.text);
        let f = run(&c, &mats, &mut sources, r#"{"view":"find","keyword":"押金 退还"}"#, 4000, true);
        assert!(f.text.contains("找到 1 段") && f.text.contains("（第 9 段）"), "{}", f.text);
        let r = run(&c, &mats, &mut sources, r#"{"view":"read","from":9}"#, 4000, true);
        assert!(r.text.starts_with("【[1] 租房手册.md · 第9节】") && r.text.contains("七天内退还"), "{}", r.text); // found before: same number
        assert_eq!(sources.0.len(), 1);
        assert!(run(&c, &mats, &mut sources, r#"{"view":"read","file":"别的.md","from":1}"#, 4000, true).state == "failed");
        // long material: the outline and the segment that matches the question first
        let (directory, picked) = excerpts(&c, "押金什么时候退还", &src, 600).unwrap();
        assert!(directory.contains("共 12 段"));
        assert_eq!(picked[0].ordinal, 8);
        assert!(picked.iter().all(|p| p.kind == Kind::Excerpt));
        // words in every segment don't pull them all in
        let (_, picked) = excerpts(&c, "这一节讲的押金什么时候退还", &src, 4000).unwrap();
        assert_eq!(picked.iter().map(|p| p.ordinal).collect::<Vec<_>>(), [8]);
    }

    /// A Word file (read by engine-word): its headings cut the segments, its tables are rows; 读文件's outline, find and
    /// read work on them as on Markdown.
    #[test]
    fn a_word_file_is_cut_by_its_headings() {
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("skill-files-word");
        let docx = crate::youzi::word::markdown_to_docx("# 租房笔记\n\n先看采光和通勤。\n\n## 比较\n\n| 房子 | 月租 |\n|---|---|\n| 朝阳 | 6500 |\n| 海淀 | 5200 |\n\n## 合同\n\n押一付三，押金退房后七天内退还。", &[]).unwrap();
        let a = add(&c, &dir, "租房.docx", &docx);
        let segs = files::segments(&c, a).unwrap();
        assert_eq!(segs.iter().map(|s| s.heading.as_deref()).collect::<Vec<_>>(), [Some("租房笔记"), Some("比较"), Some("合同")]);
        assert!(segs[1].content.contains("| 朝阳 | 6500 |"), "{}", segs[1].content);
        let src: Vec<Source> = segs.iter().map(|s| Source { kind: Kind::Attachment, artifact: a, ordinal: s.ordinal, name: "租房.docx".into(), label: format!("租房.docx · {}", s.label()), content: s.content.clone(), kb: None, earlier: false }).collect();
        let mats = materials(&src);
        let mut sources = Sources::default();
        let o = run(&c, &mats, &mut sources, r#"{"view":"outline"}"#, 4000, true);
        assert!(o.text.contains("《租房.docx》共 3 段") && o.text.contains("第 2 段 · 比较："), "{}", o.text);
        let f = run(&c, &mats, &mut sources, r#"{"view":"find","keyword":"押金 退还"}"#, 4000, true);
        assert!(f.text.contains("找到 1 段") && f.text.contains("（第 3 段）"), "{}", f.text);
        let r = run(&c, &mats, &mut sources, r#"{"view":"read","from":2}"#, 4000, true);
        assert!(r.text.contains("租房.docx · 比较") && r.text.contains("海淀 | 5200"), "{}", r.text);
    }

    #[test]
    fn pdfs_are_left_to_the_pdf_toolkit() {
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("skill-files-pdf");
        let md = add(&c, &dir, "笔记.md", "# 一\n押金的事。".as_bytes());
        let pdf = add(&c, &dir, "合同.pdf", &crate::youzi::pdf::tests::sample_pdf(&["Deposit returned in seven days"]));
        let mats = vec![Material { artifact: md, name: "笔记.md".into() }, Material { artifact: pdf, name: "合同.pdf".into() }];
        let mut sources = Sources::default();
        let o = run(&c, &mats, &mut sources, r#"{"view":"outline"}"#, 4000, true);
        assert!(o.text.contains("笔记.md") && o.text.contains("《合同.pdf》 是 PDF") && o.text.contains("pdf_read"), "{}", o.text);
        assert!(!o.text.contains("Deposit"));
        let r = run(&c, &mats, &mut sources, r#"{"view":"read","file":"合同.pdf"}"#, 4000, true);
        assert_eq!(r.state, "failed");
        assert!(r.text.contains("pdf_find"), "{}", r.text);
        let f = run(&c, &mats, &mut sources, r#"{"view":"find","keyword":"Deposit"}"#, 4000, true);
        assert!(f.text.contains("是 PDF") && sources.0.is_empty(), "{}", f.text);
        // no pdf_read to send them to (`engine` missing, too old, stuck): 读文件 reads the PDF's stored text itself
        let o = run_with(&c, &mats, &mut sources, r#"{"view":"outline"}"#, 4000, None);
        assert!(o.text.contains("Deposit") && !o.text.contains("pdf_") && !o.text.contains("是 PDF"), "{}", o.text);
        let r = run_with(&c, &mats, &mut sources, r#"{"view":"read","file":"合同.pdf","from":1}"#, 4000, None);
        assert!(r.state == "ok" && r.text.contains("Deposit returned in seven days") && !sources.0.is_empty(), "{}", r.text);
    }
}
