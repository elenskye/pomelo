//! 见字如面 (articles, after Bear): longer writing in Markdown (CommonMark + Bear's own: ~underline~,
//! ==highlight== and its colours, callouts, math, Mermaid, folding). Rules:
//! - `content` is the only source of truth; `title` (its first line that isn't only tags, without the marks)
//!   and the tags (tags.rs, Markdown: code doesn't count; `article_tags`) are derived on every write. An
//!   empty article is fine (the page creates one with the first keystroke).
//! - Lists: 全部 = not archived, not in the trash; 置顶 / 没标签的 / a tag view are within that; 归档; 废纸篓
//!   (trashed_at); 加密的 (locked, not in the trash). Pinned first, then last edited first (the trash: last
//!   trashed first). Pinning, archiving, trashing and locking keep updated_at.
//! - 废纸篓: deleting moves an article there (restorable); deleting from there (or emptying it) is for good.
//!   Deleting a tag 「连笔记一起」 moves its articles to the trash.
//! - Locked (加密): the content sealed with 芝麻开门's key (vault.rs `seal_article`), content = ''; title and
//!   tags stay readable (the list shows the title, the tag tree counts it). Reading, writing, locking and
//!   unlocking need the vault open (Touch ID or the master password); renaming / deleting a tag a locked
//!   article uses too. Locked ones are not searched and 柚子 never sees them.
//! - Attachments (attachments.rs, owner 'article'): written into the text by name — `![](名字)` a picture,
//!   `[名字](名字)` a file (the label's `[` `]` full-width: `file_label`), the name URL-encoded (any white space,
//!   parentheses, %, #, ?, < >: `encode_name`, the same as the page's). Two files of one article never share a name (the
//!   page refuses, the importers number the later one: `图 2.png`). The page sends the ids the text uses with each save, but the text decides: a file the
//!   article has and the new text still names stays linked whatever the page sent (a page behind on its files must not
//!   unlink a picture the text shows — unlinked copies are what 清理 takes away), and an id that no longer exists is
//!   left out instead of failing the save. A data file carries { name, sha256 }; importing next to a same-bytes file
//!   of another name rewrites the text to that name.
//! - Links: `[[标题]]` (also `[[标题|别名]]`, `[[标题#小标题]]` / `[[标题/小标题]]`) by title, case-insensitive; links to
//!   notes and works and `![[…]]` are links.rs's. 柚子链接 (`backlinks`) = the readable articles not in the trash and the
//!   notes linking here (links.rs).
//! - created_at (UTC, ms) is an article's identity in data files: unique.

pub mod docx;
pub mod export;
pub mod import;
pub mod scan;

use super::attachments::{self, AttachmentRecord, FileInfo, Names, Owner};
use super::common::{self, err, NOW};
use super::tags::{self, TagCount, TagPatch, TagRecord};
use super::vault::{self, Key};
use crate::AppState;
use rusqlite::types::Value;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use tauri::State;

mod transfer;
pub use transfer::*;

pub const KEY: &str = "articles";
pub const LABEL: &str = "见字如面";
pub const MAX_CHARS: usize = 500_000;
pub const TITLE_MAX: usize = 200;
const PREVIEW_CHARS: usize = 140;
pub const LOCKED: &str = "这篇加密了：先用 Touch ID 打开芝麻开门";

pub static TABLES: tags::Tables = tags::Tables {
    items: "articles",
    tags: "article_tags",
    fk: "article_id",
    meta: "article_tag_meta",
    live: "n.archived = 0 AND n.trashed_at IS NULL",
    markdown: true,
};

fn gone() -> String {
    "找不到这篇笔记，可能已经被删除了".into()
}

// ---------- text ----------

fn clean_content(s: &str) -> Result<String, String> {
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    if s.chars().count() > MAX_CHARS {
        return Err(format!("笔记太长了（最多 {MAX_CHARS} 个字）"));
    }
    Ok(s)
}

/// `line` with every letter that is no mark (`\*`; a `\` in code, a formula or an address) as one of a private kind, so
/// that nothing after it takes it for one; `put_back` undoes it.
fn set_apart(line: &str, code: bool) -> String {
    const APART: u32 = 0x10FF00;
    let apart = |c: char| char::from_u32(APART + c as u32).unwrap_or(c);
    if code {
        return line.replace('\\', &apart('\\').to_string());
    }
    if !line.contains('\\') {
        return line.to_string();
    }
    let masked = tags::mask_code(line);
    // `$…$` from `i` (bear.ts): no space at its ends, no digit after it
    let math = |i: usize| -> Option<usize> {
        let words = &masked[i + 1..];
        let end = words.char_indices().find(|&(k, c)| c == '$' && !tags::escaped(words, k))?.0;
        let ok = end > 0 && !words.starts_with(char::is_whitespace) && !words[..end].ends_with(char::is_whitespace) && !words[end + 1..].starts_with(|c: char| c.is_ascii_digit());
        ok.then_some(i + end + 2)
    };
    let mut out = String::with_capacity(line.len());
    let mut raw = 0; // up to here a `\` is only itself
    let mut it = line.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if i >= raw {
            if c == '$' {
                raw = math(i).unwrap_or(raw);
            } else if c == 'h' && (line[i..].starts_with("https://") || line[i..].starts_with("http://")) {
                raw = i + line[i..].find(|c: char| c.is_whitespace() || "<>\"'，。；！？、）】」』".contains(c)).unwrap_or(line.len() - i);
            }
        }
        let plain = c != '\\' || i < raw || !masked[i..].starts_with('\\');
        match it.peek() {
            Some(&(_, next)) if !plain && next.is_ascii_punctuation() => {
                it.next();
                out.push(apart(next));
            }
            _ => out.push(if c == '\\' { apart(c) } else { c }),
        }
    }
    out
}
fn put_back(s: &str) -> String {
    s.chars().map(|c| (c as u32).checked_sub(0x10FF00).filter(|&n| n < 0x80).and_then(char::from_u32).unwrap_or(c)).collect()
}

/// A line without Markdown's marks (for titles, previews, 柚子's lists): `[文字](地址)` → 文字,
/// `[[标题|别名]]` → 别名, `[[摸鱼读读/名字]]` → 名字, pictures and icons dropped; **, __, ==, ~~, `, *, _, ~ removed, a `\`
/// that makes one of them plain too (`code`: a code block's line, it makes nothing plain).
fn strip_marks(line: &str, code: bool) -> String {
    let mut s = super::notes::without_icons(&set_apart(line, code));
    // pictures, then links (text kept)
    while let Some(i) = s.find("![") {
        let Some(j) = s[i..].find("](").map(|j| i + j) else { break };
        let Some(k) = address_end(&s, j) else { break };
        s.replace_range(i..k, "");
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    loop {
        if let Some(i) = rest.find("[[") {
            if let Some(j) = rest[i..].find("]]").map(|j| i + j) {
                out.push_str(rest[..i].strip_suffix('!').unwrap_or(&rest[..i]));
                let inner = &rest[i + 2..j];
                // [[标题|别名]] → 别名; [[摸鱼读读/夜航西飞]] → 夜航西飞 (links.rs)
                match inner.split_once('|') {
                    Some((_, alias)) if !alias.trim().is_empty() => out.push_str(alias),
                    _ => out.push_str(&super::links::target_of(inner).1),
                }
                rest = &rest[j + 2..];
                continue;
            }
        }
        break;
    }
    out.push_str(rest);
    let mut s = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(i) = rest.find('[') {
        match (rest[i..].find("](").map(|j| i + j), rest[i..].find(']').map(|j| i + j)) {
            (Some(j), Some(b)) if b == j => match address_end(rest, j) {
                Some(k) => {
                    s.push_str(&rest[..i]);
                    s.push_str(&rest[i + 1..j]);
                    rest = &rest[k..];
                }
                None => break,
            },
            _ => {
                s.push_str(&rest[..=i]);
                rest = &rest[i + 1..];
            }
        }
    }
    s.push_str(rest);
    let s = s.replace("**", "").replace("__", "").replace("==", "").replace("~~", "");
    // single marks only where they hug a word (a lone * or ~ in prose stays)
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, &c) in chars.iter().enumerate() {
        if matches!(c, '`' | '*' | '~') || (c == '_' && !(i > 0 && chars[i - 1].is_alphanumeric() && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric()))) {
            let before = i > 0 && !chars[i - 1].is_whitespace();
            let after = chars.get(i + 1).is_some_and(|n| !n.is_whitespace());
            if before || after {
                continue;
            }
        }
        out.push(c);
    }
    put_back(out.trim())
}
/// Where the link whose `](` is at `j` ends (an address no link can have: at its first `)`).
fn address_end(s: &str, j: usize) -> Option<usize> {
    scan::address(s, j + 2).map(|(_, end)| end).or_else(|| s[j..].find(')').map(|k| j + k + 1))
}

/// The line without Bear's mark that it's folded (`<!-- {"fold":true} -->` at a heading's or list item's end). The
/// mark stays in the text (搬家 brings it as is); the page opens such a line folded; PDF and Word leave it out. `\<!--` is none.
pub fn without_fold(line: &str) -> &str {
    let t = line.trim_end();
    if let Some(body) = t.strip_suffix("-->") {
        if let Some(i) = body.rfind("<!--") {
            if body[i + 4..].trim() == "{\"fold\":true}" && !body[..i].ends_with('\\') {
                return t[..i].trim_end();
            }
        }
    }
    line
}

/// A callout's mark at the start of a quote's text (`[!NOTE]`, `[!TIP]-` …) taken off: the page draws it as an icon.
fn without_callout(t: &str) -> &str {
    let Some(rest) = t.strip_prefix("[!") else { return t };
    let Some(end) = rest.find(']') else { return t };
    if !["NOTE", "TIP", "IMPORTANT", "WARNING", "CAUTION"].iter().any(|k| rest[..end].eq_ignore_ascii_case(k)) {
        return t;
    }
    rest[end + 1..].trim_start_matches(['+', '-']).trim_start()
}

/// A line's own text: heading / list / quote / task markers (a callout's `[!NOTE]` too) and the tags taken off, marks
/// stripped. `code`: it is a code block's, a `\` only itself.
fn line_text(line: &str, code: bool) -> String {
    let mut t = without_fold(line).trim_start();
    let whole = t;
    loop {
        let before = t;
        t = t.trim_start_matches('>').trim_start();
        if before == t {
            break;
        }
    }
    if t.len() != whole.len() {
        t = without_callout(t);
    }
    let hashes = t.chars().take_while(|&c| c == '#').count();
    if (1..=6).contains(&hashes) && t[hashes..].starts_with([' ', '\t']) {
        t = t[hashes..].trim_start();
    }
    for m in ["- [ ] ", "- [x] ", "- [X] ", "* [ ] ", "* [x] ", "- ", "* ", "+ "] {
        if let Some(r) = t.strip_prefix(m) {
            t = r;
            break;
        }
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        if let Some(r) = t[digits..].strip_prefix(". ").or_else(|| t[digits..].strip_prefix(") ")) {
            t = r;
        }
    }
    let mut plain = String::new();
    let mut last = 0;
    for (a, b, _) in tags::tag_spans(t, true) {
        plain.push_str(&t[last..a - 1]);
        last = b;
    }
    plain.push_str(&t[last..]);
    strip_marks(&plain, code).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

/// The title: the first line with words of its own (not only tags), without the marks (a table's row as its cells'
/// words); at most 200 chars.
pub fn title_of(content: &str) -> String {
    let (_, title) = title_line(content);
    title
}

/// (index of the title line, title).
fn title_line(content: &str) -> (Option<usize>, String) {
    let mut fence = false;
    for (i, (line, in_table)) in table_lines(content).enumerate() {
        if is_fence(line) {
            fence = !fence;
            continue;
        }
        if fence || line.trim().is_empty() {
            continue;
        }
        let t = match table_words(line, in_table) {
            Some(words) => line_text(&words, false),
            None => line_text(line, false),
        };
        if !t.is_empty() {
            return (Some(i), t.chars().take(TITLE_MAX).collect());
        }
    }
    (None, String::new())
}

/// Which pipe rows belong to a table (a head followed by a rule, then pipe rows).
pub(super) fn table_lines(content: &str) -> impl Iterator<Item = (&str, bool)> {
    let mut lines = content.lines().peekable();
    let mut fence = false;
    let mut math = false;
    let mut table = false;
    let mut rule = false;
    std::iter::from_fn(move || {
        let line = lines.next()?;
        let t = line.trim();
        if is_fence(line) {
            fence = !fence;
        } else if !fence && (t == "$$" || t.starts_with("$$") && !t.ends_with("$$") || math && t.ends_with("$$")) {
            math = !math;
        }
        let row = !fence && !math && t.starts_with('|');
        let head = row && !table && lines.peek().is_some_and(|next| {
            let next = next.trim();
            (next.contains('|') || next.contains("--"))
                && next.trim_matches('|').split('|').all(|c| {
                    let c = c.trim().trim_matches(':');
                    !c.is_empty() && c.chars().all(|ch| ch == '-')
                })
        });
        table = head || table && (rule || row);
        rule = head;
        Some((line, table))
    })
}

/// A pipe row as its cells' words (None: no opening pipe; an empty one: the rule under a head).
fn table_words(line: &str, in_table: bool) -> Option<String> {
    let t = line.trim();
    if !t.starts_with('|') {
        return None;
    }
    if t.chars().all(|c| matches!(c, '|' | ':' | '-' | ' ')) {
        return Some(String::new());
    }
    let mut cells = vec![String::new()];
    let mut code = 0;
    let mut it = t.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        match c {
            '\\' if it.peek().is_some_and(|&(_, ch)| ch == '|' || ch == '`' || ch == '\\') => {
                let (_, next) = it.next().unwrap();
                if next != '|' {
                    cells.last_mut().unwrap().push(c);
                }
                cells.last_mut().unwrap().push(next);
            }
            '`' => {
                let mut ticks = 1;
                while it.peek().is_some_and(|&(_, ch)| ch == '`') {
                    it.next();
                    ticks += 1;
                }
                if code == 0 {
                    code = ticks;
                } else if code == ticks {
                    code = 0;
                }
                cells.last_mut().unwrap().extend(std::iter::repeat_n(c, ticks));
            }
            '|' if code == 0 => cells.push(String::new()),
            '<' if in_table && code == 0 => {
                if let Some(tag) = ["<br>", "<br/>", "<br />"].iter().find(|tag| t[i..].get(..tag.len()).is_some_and(|s| s.eq_ignore_ascii_case(tag))) {
                    it.nth(tag.len() - 2);
                    cells.last_mut().unwrap().push(' ');
                } else {
                    cells.last_mut().unwrap().push(c);
                }
            }
            _ => cells.last_mut().unwrap().push(c),
        }
    }
    Some(cells.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(" "))
}

/// Two lines' worth of plain text after the title (code kept as text, fences and rules dropped, a table as its cells'
/// words).
pub fn preview_of(content: &str) -> String {
    let (at, _) = title_line(content);
    let mut words = Vec::new();
    let mut n = 0;
    let mut fence = false;
    for (i, (line, in_table)) in table_lines(content).enumerate() {
        fence ^= is_fence(line);
        if Some(i) == at || is_fence(line) || line.trim().trim_matches(['-', '*', '_', ' ']).is_empty() {
            continue;
        }
        let t = line_text(&table_words(line, in_table).unwrap_or_else(|| line.to_string()), fence);
        if t.is_empty() {
            continue;
        }
        n += t.chars().count() + 1;
        words.push(t);
        if n > PREVIEW_CHARS {
            break;
        }
    }
    let s = words.join(" ");
    if s.chars().count() > PREVIEW_CHARS {
        s.chars().take(PREVIEW_CHARS).collect::<String>() + "…"
    } else {
        s
    }
}

/// The whole text as plain lines (柚子 reads it; marks off, structure kept).
pub fn plain_text(content: &str) -> String {
    let mut fence = false;
    let line = |l: &str| {
        fence ^= is_fence(l);
        if is_fence(l) { String::new() } else { line_text(l, fence) }
    };
    content.lines().map(line).collect::<Vec<_>>().join("\n").trim().to_string()
}

/// The targets of `[[…]]` links in the text (outside code), alias dropped, escapes undone.
pub fn links_in(content: &str) -> Vec<String> {
    super::links::found_in(content, true).into_iter().map(|f| f.target).collect()
}

/// A link target names this title (case-insensitive; `#小标题` or `/小标题` after it allowed).
pub(crate) fn names(target: &str, title: &str) -> bool {
    let t = target.trim().to_lowercase();
    let title = title.trim().to_lowercase();
    if title.is_empty() {
        return false;
    }
    t == title || t.rsplit_once('#').is_some_and(|(a, _)| a.trim() == title) || t.rsplit_once('/').is_some_and(|(a, _)| a.trim() == title)
}

/// An attachment's name as written in a link, exactly as the page writes it (bear.ts `encodeName`, Attach.swift): what would
/// end the address, or be a cell's, code's or an escape's (% ( ) # ? < > | \ `), and every character JS's \s matches (a
/// no-break or narrow space in a screenshot's name, a full-width one) as its UTF-8 bytes in %XX.
pub fn encode_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '%' | '(' | ')' | '#' | '?' | '<' | '>' | '|' | '\\' | '`') || scan::space(c) {
            let mut b = [0u8; 4];
            for x in c.encode_utf8(&mut b).bytes() {
                out.push_str(&format!("%{x:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A file link's label as the page writes it (bear.ts `fileLabel`): the name, its `[` `]` as the full-width ones (a `]`
/// would end the label early; the target carries the real name).
pub fn file_label(name: &str) -> String {
    name.replace('[', "［").replace(']', "］")
}

/// A target as the page reads it (bear.ts `decodeName`): out of its `<…>`, its %XX undone if they are all right.
fn decode_name(raw: &str) -> String {
    let s = raw.strip_prefix('<').unwrap_or(raw);
    let s = s.strip_suffix('>').unwrap_or(s);
    let b = s.as_bytes();
    let whole = (0..b.len()).all(|i| b[i] != b'%' || b.get(i + 1..i + 3).is_some_and(|h| h.iter().all(u8::is_ascii_hexdigit)));
    let name = attachments::percent_decode(s);
    if whole && !(name.contains('\u{fffd}') && !s.contains('\u{fffd}')) { name } else { s.to_string() }
}
/// Every name a target as written may stand for: as the page reads it (in a table's cell too), as it is, its %XX undone one
/// by one.
fn readings(raw: &str) -> Vec<String> {
    let bare = raw.strip_prefix('<').unwrap_or(raw);
    let bare = bare.strip_suffix('>').unwrap_or(bare);
    let mut out = vec![decode_name(raw)];
    if raw.contains('\\') {
        let cell = scan::cell_read(bare);
        out.extend([decode_name(&cell), attachments::percent_decode(&cell)]);
    }
    if raw.contains(['%', '<', '>']) {
        out.extend([raw.to_string(), bare.to_string(), attachments::percent_decode(bare)]);
    }
    let mut seen = HashSet::new();
    out.retain(|name| seen.insert(name.clone()));
    out
}
/// Short enough for a file's name: 255 letters at most (attachments.rs `clean_name`), each up to four pieces (a letter and its
/// accents), a piece up to twelve bytes in %XX. Longer ones aren't read: each `](` of a text of nothing else leads to all the rest of it.
fn nameable(raw: &str) -> bool {
    let b = raw.as_bytes();
    if b.len() > 4 * 12 * 255 + 2 {
        return false;
    }
    let hex = |i: usize| b.get(i + 1..i + 3).filter(|h| h.iter().all(u8::is_ascii_hexdigit)).and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
    let (mut i, mut letters) = (0, 0);
    while i < b.len() && letters <= 4 * 255 {
        let (c, len) = if b[i] == b'%' { hex(i).map_or((b'%', 1), |c| (c, 3)) } else { (b[i], 1) };
        // (a backslash may be the cell's)
        letters += usize::from(c & 0xc0 != 0x80 && c != b'\\');
        i += len;
    }
    i == b.len()
}
/// What the text's pictures and links lead to, in order, each as the page reads it.
fn targets(text: &str) -> impl Iterator<Item = String> + '_ {
    let mut addresses = scan::Addresses::new(text);
    let at = move |(i, _): (usize, &str)| addresses.find(i + 2).filter(|(end, _)| *end > i + 2).map(|(end, _)| &text[i + 2..end]);
    text.match_indices("](").filter_map(at).filter(|raw| nameable(raw)).flat_map(readings)
}
/// The names of files a text may link to: a file whose name isn't here is unlinked with the next save, then cleaned away.
/// So it is more than the page reads (bear.ts `namesIn`): wherever a `](` is (code too) and what follows isn't just as
/// `encode_name` writes a name, all of it up to each place where one could end (its first two dozen, in its line).
pub(crate) fn names_in(text: &str) -> HashSet<String> {
    let mut out: HashSet<String> = targets(text).collect();
    let mut addresses = scan::Addresses::new(text);
    let (mut seen, mut stop) = (HashSet::new(), 0);
    for (i, _) in text.match_indices("](") {
        let sure = addresses.find(i + 2).is_some_and(|(end, close)| {
            let raw = &text[i + 2..end];
            // (a bracket first: it isn't `encode_name`'s, and the next `](` has one)
            !raw.contains('(') && encode_name(&decode_name(raw)) == raw && !text[close..].chars().take(255).take_while(|c| !scan::space(*c)).any(|c| c == ')')
        });
        if sure {
            continue;
        }
        // (a name is at most 255 bytes, each written as three at most)
        let rest = &text[i + 2..];
        if stop < i + 2 {
            stop = rest.find('\n').map_or(text.len(), |k| i + 2 + k);
        }
        let line = (801..rest.len()).find(|&k| rest.is_char_boundary(k)).unwrap_or(rest.len()).min(stop - i - 2);
        if !seen.insert(&rest[..line]) {
            continue;
        }
        let ends = rest[..line].char_indices().filter(|&(k, c)| k > 0 && (c == ')' || scan::space(c))).map(|(k, _)| k);
        for end in ends.take(24).chain([line]) {
            out.extend(readings(&rest[..end]));
        }
    }
    out
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

// ---------- rows ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: i64,
    pub title: String,
    /// Plain text after the title (empty when locked).
    pub preview: String,
    pub pinned: bool,
    pub archived: bool,
    pub trashed: bool,
    pub locked: bool,
    pub tags: Vec<String>,
    /// The first picture the text shows (attachment id), for the list.
    pub thumb: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub id: i64,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Article {
    pub id: i64,
    pub title: String,
    /// The Markdown ('' while locked and not opened).
    pub content: String,
    pub pinned: bool,
    pub archived: bool,
    pub trashed_at: Option<String>,
    pub locked: bool,
    /// The content is here (not locked, or opened with the vault key).
    pub open: bool,
    pub tags: Vec<String>,
    pub attachments: Vec<FileInfo>,
    /// 柚子链接: articles and notes linking here, newest first (links.rs).
    pub backlinks: Vec<super::links::Backlink>,
    pub created_at: String,
    pub updated_at: String,
}

struct Row {
    id: i64,
    title: String,
    content: String,
    sealed: Option<Vec<u8>>,
    pinned: bool,
    archived: bool,
    trashed_at: Option<String>,
    created_at: String,
    updated_at: String,
}

const COLS: &str = "a.id, a.title, a.content, a.sealed, a.pinned, a.archived, a.trashed_at, a.created_at, a.updated_at";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Row> {
    Ok(Row {
        id: r.get(0)?,
        title: r.get(1)?,
        content: r.get(2)?,
        sealed: r.get(3)?,
        pinned: r.get(4)?,
        archived: r.get(5)?,
        trashed_at: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

fn load(conn: &Connection, id: i64) -> Result<Row, String> {
    conn.query_row(&format!("SELECT {COLS} FROM articles a WHERE a.id = ?1"), [id], row).optional().map_err(err)?.ok_or_else(gone)
}

fn tags_of(conn: &Connection) -> Result<HashMap<i64, Vec<String>>, String> {
    let mut st = conn.prepare("SELECT article_id, tag FROM article_tags ORDER BY article_id, tag").map_err(err)?;
    let mut out: HashMap<i64, Vec<String>> = HashMap::new();
    for r in st.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).map_err(err)? {
        let (id, t) = r.map_err(err)?;
        out.entry(id).or_default().push(t);
    }
    Ok(out)
}

/// Tags in the order the text has them (a locked one: as stored).
fn ordered_tags(r: &Row, stored: Vec<String>) -> Vec<String> {
    if r.sealed.is_some() {
        stored
    } else {
        tags::tags_in(&r.content, true)
    }
}

/// The first picture the text shows, among the article's files.
fn thumb_of(content: &str, files: &[FileInfo]) -> Option<i64> {
    let names = Names::new(files.iter().map(|f| (f.name.as_str(), f)));
    targets(content).find_map(|name| names.get(&name).filter(|f| f.kind == "image" && !f.missing)).map(|f| f.id)
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Filter {
    /// all (default) | pinned | untagged | archived | trash | locked
    #[serde(default)]
    pub view: Option<String>,
    /// Includes sub-tags (within 全部).
    #[serde(default)]
    pub tag: Option<String>,
    /// Words (space-separated), all must appear in the title or the text.
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub id: Option<i64>,
    /// Local dates last edited, inclusive (柚子).
    #[serde(default)]
    pub from: Option<String>,
    #[serde(default)]
    pub to: Option<String>,
}

pub fn list(conn: &Connection, f: &Filter) -> Result<Vec<Summary>, String> {
    let mut conds: Vec<String> = Vec::new();
    let mut args: Vec<Value> = Vec::new();
    let mut arg = |v: Value| {
        args.push(v);
        format!("?{}", args.len())
    };
    let view = f.view.as_deref().unwrap_or("all");
    let live = "a.archived = 0 AND a.trashed_at IS NULL";
    match view {
        "all" => conds.push(live.into()),
        "pinned" => conds.push(format!("{live} AND a.pinned = 1")),
        "untagged" => conds.push(format!("{live} AND NOT EXISTS (SELECT 1 FROM article_tags t WHERE t.article_id = a.id)")),
        "archived" => conds.push("a.archived = 1 AND a.trashed_at IS NULL".into()),
        "trash" => conds.push("a.trashed_at IS NOT NULL".into()),
        "locked" => conds.push("a.sealed IS NOT NULL AND a.trashed_at IS NULL".into()),
        "any" => {}
        v => return Err(format!("不认识的列表：{v}")),
    }
    if let Some(t) = common::clean(f.tag.clone()) {
        let p = arg(Value::Text(t.trim_start_matches('#').to_string()));
        conds.push(format!("EXISTS (SELECT 1 FROM article_tags t WHERE t.article_id = a.id AND (t.tag = {p} OR substr(t.tag, 1, length({p}) + 1) = {p} || '/'))"));
    }
    for w in f.q.as_deref().unwrap_or("").split_whitespace() {
        let p = arg(Value::Text(w.to_string()));
        conds.push(format!("(instr(lower(a.title), lower({p})) > 0 OR instr(lower(a.content), lower({p})) > 0)"));
    }
    if let Some(id) = f.id {
        let p = arg(Value::Integer(id));
        conds.push(format!("a.id = {p}"));
    }
    if let Some(d) = common::clean(f.from.clone()) {
        let p = arg(Value::Text(d));
        conds.push(format!("date(a.updated_at, 'localtime') >= {p}"));
    }
    if let Some(d) = common::clean(f.to.clone()) {
        let p = arg(Value::Text(d));
        conds.push(format!("date(a.updated_at, 'localtime') <= {p}"));
    }
    let order = if view == "trash" { "a.trashed_at DESC, a.id DESC" } else { "a.pinned DESC, a.updated_at DESC, a.id DESC" };
    let filter = if conds.is_empty() { "1 = 1".to_string() } else { conds.join(" AND ") };
    let mut st = conn.prepare(&format!("SELECT {COLS} FROM articles a WHERE {filter} ORDER BY {order}")).map_err(err)?;
    let rows = st.query_map(params_from_iter(args), row).map_err(err)?.collect::<Result<Vec<_>, _>>().map_err(err)?;
    let mut tags = tags_of(conn)?;
    let files = attachments::all_of(conn, Owner::Article)?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let stored = tags.remove(&r.id).unwrap_or_default();
            Summary {
                id: r.id,
                preview: if r.sealed.is_some() { String::new() } else { preview_of(&r.content) },
                thumb: if r.sealed.is_some() { None } else { thumb_of(&r.content, files.get(&r.id).map(Vec::as_slice).unwrap_or_default()) },
                tags: ordered_tags(&r, stored),
                title: r.title,
                pinned: r.pinned,
                archived: r.archived,
                trashed: r.trashed_at.is_some(),
                locked: r.sealed.is_some(),
                created_at: r.created_at,
                updated_at: r.updated_at,
            }
        })
        .collect())
}

/// Readable articles (not locked) not in the trash, with their text: for links, 柚子, the year's summary.
pub fn readable(conn: &Connection) -> Result<Vec<(i64, String, String)>, String> {
    let mut st = conn.prepare("SELECT id, title, content FROM articles WHERE sealed IS NULL AND trashed_at IS NULL ORDER BY updated_at DESC, id DESC").map_err(err)?;
    let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    Ok(rows)
}

fn assemble(conn: &Connection, r: Row, content: Option<String>) -> Result<Article, String> {
    let stored = tags_of(conn)?.remove(&r.id).unwrap_or_default();
    let tags = match &content {
        Some(c) => tags::tags_in(c, true),
        None => stored,
    };
    let open = content.is_some();
    Ok(Article {
        id: r.id,
        backlinks: super::links::backlinks(conn, KEY, r.id)?,
        attachments: attachments::of(conn, Owner::Article, r.id)?,
        content: content.unwrap_or_default(),
        title: r.title,
        pinned: r.pinned,
        archived: r.archived,
        trashed_at: r.trashed_at,
        locked: r.sealed.is_some(),
        open,
        tags,
        created_at: r.created_at,
        updated_at: r.updated_at,
    })
}

/// An article as the page shows it; a locked one is opened when `key` is given (else its content is '').
pub fn get(conn: &Connection, id: i64, key: Option<&Key>) -> Result<Article, String> {
    let r = load(conn, id)?;
    let content = match (&r.sealed, key) {
        (None, _) => Some(r.content.clone()),
        (Some(blob), Some(k)) => Some(vault::unseal_article(k, blob)?),
        (Some(_), None) => None,
    };
    assemble(conn, r, content)
}

/// Titles of the articles not in the trash (for `[[` and opening a link), last edited first.
pub fn titles(conn: &Connection) -> Result<Vec<Link>, String> {
    let mut st = conn.prepare("SELECT id, title FROM articles WHERE trashed_at IS NULL AND title <> '' ORDER BY updated_at DESC, id DESC").map_err(err)?;
    let rows = st.query_map([], |r| Ok(Link { id: r.get(0)?, title: r.get(1)? })).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    Ok(rows)
}

// ---------- writing ----------

/// A time as articles keep it (UTC, ms: 2026-11-13T06:41:08.000Z) from a form SQLite reads (`…Z`, `…+08:00`).
pub(crate) fn stamp_of(conn: &Connection, s: &str) -> Option<String> {
    conn.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ', ?1)", [s], |r| r.get::<_, Option<String>>(0)).ok().flatten()
}

/// A new text for a readable article (links.rs follows a renamed work).
pub(crate) fn rewrite(conn: &Connection, id: i64, text: &str) -> Result<(), String> {
    put_text(conn, id, text, None)
}

/// Writes a new text (title, tags, updated_at follow); a locked article is sealed again with `key`.
fn put_text(conn: &Connection, id: i64, text: &str, key: Option<&Key>) -> Result<(), String> {
    let text = clean_content(text)?;
    let r = load(conn, id)?;
    let title = title_of(&text);
    match &r.sealed {
        None => conn.execute(&format!("UPDATE articles SET content = ?1, title = ?2, updated_at = {NOW} WHERE id = ?3"), params![text, title, id]),
        Some(_) => {
            let k = key.ok_or_else(|| LOCKED.to_string())?;
            conn.execute(&format!("UPDATE articles SET sealed = ?1, title = ?2, updated_at = {NOW} WHERE id = ?3"), params![vault::seal_article(k, &text), title, id])
        }
    }
    .map_err(err)?;
    tags::sync(conn, &TABLES, id, &tags::tags_in(&text, true))
}

/// How a tag's rename / delete reads, rewrites and removes articles (`key`: the vault's, for locked ones).
struct ArticleItems<'a> {
    key: Option<&'a Key>,
}
impl tags::Items for ArticleItems<'_> {
    fn tables(&self) -> &'static tags::Tables {
        &TABLES
    }
    fn text(&self, conn: &Connection, id: i64) -> Result<String, String> {
        let r = load(conn, id)?;
        match (&r.sealed, self.key) {
            (None, _) => Ok(r.content),
            (Some(blob), Some(k)) => vault::unseal_article(k, blob),
            (Some(_), None) => Err(format!("「{}」加密了：先用 Touch ID 打开芝麻开门再改标签", r.title)),
        }
    }
    fn valid(&self, _: &str) -> bool {
        true
    }
    fn write(&self, conn: &Connection, id: i64, text: &str) -> Result<(), String> {
        put_text(conn, id, text, self.key)
    }
    fn remove(&self, conn: &Connection, ids: &[i64]) -> Result<(), String> {
        for id in ids {
            conn.execute(&format!("UPDATE articles SET trashed_at = {NOW} WHERE id = ?1 AND trashed_at IS NULL"), [id]).map_err(err)?;
        }
        Ok(())
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Patch {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub archived: Option<bool>,
    /// Attachment file ids the text uses, in order (replaces the list).
    #[serde(default)]
    pub attachments: Option<Vec<i64>>,
}

pub fn create(conn: &Connection, p: Patch) -> Result<Article, String> {
    let content = clean_content(p.content.as_deref().unwrap_or(""))?;
    let files = attachments::clean_ids(conn, &p.attachments.unwrap_or_default())?;
    let stamp = common::free_stamp(conn, "articles", None)?;
    let tx = common::Tx::begin(conn)?;
    tx.execute(
        "INSERT INTO articles (title, content, pinned, archived, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![title_of(&content), content, p.pinned.unwrap_or(false), p.archived.unwrap_or(false), stamp],
    )
    .map_err(err)?;
    let id = tx.last_insert_rowid();
    tags::sync(&tx, &TABLES, id, &tags::tags_in(&content, true))?;
    attachments::set(&tx, Owner::Article, id, &files)?;
    tx.commit()?;
    get(conn, id, None)
}

/// An article written elsewhere (imports): its own times (missing or unreadable = now; a taken created_at is
/// nudged by 1 ms) and states, the files its text uses. The caller owns the transaction.
#[allow(clippy::too_many_arguments)]
pub(crate) fn insert(conn: &Connection, content: &str, created: Option<&str>, updated: Option<&str>, pinned: bool, archived: bool, trashed_at: Option<&str>, files: &[i64]) -> Result<i64, String> {
    let content = clean_content(content)?;
    let stamp = common::free_stamp(conn, "articles", created.and_then(|s| stamp_of(conn, s)))?;
    let updated = updated.and_then(|s| stamp_of(conn, s)).filter(|u| *u >= stamp).unwrap_or_else(|| stamp.clone());
    let trashed = trashed_at.and_then(|s| stamp_of(conn, s));
    conn.execute(
        "INSERT INTO articles (title, content, pinned, archived, trashed_at, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![title_of(&content), content, pinned, archived, trashed, stamp, updated],
    )
    .map_err(err)?;
    let id = conn.last_insert_rowid();
    tags::sync(conn, &TABLES, id, &tags::tags_in(&content, true))?;
    attachments::set(conn, Owner::Article, id, files)?;
    Ok(id)
}

/// Text and files are an edit (updated_at); pinning and archiving alone are not. A locked article's text needs `key`.
pub fn update(conn: &Connection, id: i64, p: Patch, key: Option<&Key>) -> Result<Article, String> {
    let r = load(conn, id)?;
    let tx = common::Tx::begin(conn)?;
    if let Some(c) = &p.content {
        let old = match (&r.sealed, key) {
            (None, _) => r.content.clone(),
            (Some(blob), Some(k)) => vault::unseal_article(k, blob)?,
            (Some(_), None) => return Err(LOCKED.into()),
        };
        if *c != old {
            put_text(&tx, id, c, key)?;
        }
    }
    if let Some(files) = &p.attachments {
        let had = attachments::of(&tx, Owner::Article, id)?;
        // ids that are gone are left out (the text is saved all the same)
        let mut files: Vec<i64> = files.iter().copied().filter(|i| attachments::info(&tx, *i).is_ok()).collect();
        // with a text: a file the article has and the text still names stays, unless that name is a sent one's (even if only
        // but for its case: the article must not have two for it, whoever reads it next would take the other)
        if let Some(c) = &p.content {
            let sent: Vec<FileInfo> = files.iter().filter_map(|i| attachments::info(&tx, *i).ok()).collect();
            let sent = Names::new(sent.iter().map(|f| (f.name.as_str(), ())));
            let old = Names::new(had.iter().map(|f| (f.name.as_str(), f.id)));
            let stay: HashSet<i64> = names_in(c).iter().filter(|n| sent.get(n).is_none()).filter_map(|n| old.get(n)).collect();
            for f in &had {
                if files.len() < attachments::MAX_PER_RECORD && !files.contains(&f.id) && stay.contains(&f.id) {
                    files.push(f.id);
                }
            }
        }
        let files = attachments::clean_ids(&tx, &files)?;
        if had.iter().map(|f| f.id).collect::<Vec<_>>() != files {
            attachments::set(&tx, Owner::Article, id, &files)?;
            tx.execute(&format!("UPDATE articles SET updated_at = {NOW} WHERE id = ?1"), [id]).map_err(err)?;
        }
    }
    if let Some(v) = p.pinned {
        tx.execute("UPDATE articles SET pinned = ?1 WHERE id = ?2 AND pinned <> ?1", params![v, id]).map_err(err)?;
    }
    if let Some(v) = p.archived {
        tx.execute("UPDATE articles SET archived = ?1 WHERE id = ?2 AND archived <> ?1", params![v, id]).map_err(err)?;
    }
    tx.commit()?;
    get(conn, id, key)
}

/// To the trash (restorable).
pub fn trash(conn: &Connection, id: i64) -> Result<(), String> {
    load(conn, id)?;
    conn.execute(&format!("UPDATE articles SET trashed_at = {NOW} WHERE id = ?1 AND trashed_at IS NULL"), [id]).map_err(err)?;
    Ok(())
}

pub fn restore(conn: &Connection, id: i64) -> Result<(), String> {
    load(conn, id)?;
    conn.execute("UPDATE articles SET trashed_at = NULL WHERE id = ?1", [id]).map_err(err)?;
    Ok(())
}

/// For good (its links to files go too).
pub fn delete(conn: &Connection, id: i64) -> Result<(), String> {
    if conn.execute("DELETE FROM articles WHERE id = ?1", [id]).map_err(err)? == 0 {
        return Err(gone());
    }
    attachments::prune(conn)
}

/// Empties the trash; returns how many went.
pub fn empty_trash(conn: &Connection) -> Result<usize, String> {
    let n = conn.execute("DELETE FROM articles WHERE trashed_at IS NOT NULL", []).map_err(err)?;
    attachments::prune(conn)?;
    Ok(n)
}

/// Locks (seals the text with the vault key) or unlocks (back to plain text) an article.
pub fn set_locked(conn: &Connection, id: i64, lock: bool, key: &Key) -> Result<Article, String> {
    let r = load(conn, id)?;
    match (&r.sealed, lock) {
        (None, true) => {
            conn.execute("UPDATE articles SET sealed = ?1, content = '' WHERE id = ?2", params![vault::seal_article(key, &r.content), id]).map_err(err)?;
        }
        (Some(blob), false) => {
            let text = vault::unseal_article(key, blob)?;
            conn.execute("UPDATE articles SET content = ?1, sealed = NULL WHERE id = ?2", params![text, id]).map_err(err)?;
        }
        _ => {}
    }
    get(conn, id, Some(key))
}

// ---------- tags (tags.rs) ----------

pub fn rename_tag(conn: &Connection, from: &str, to: &str, key: Option<&Key>) -> Result<usize, String> {
    tags::rename(conn, &ArticleItems { key }, from, to)
}
/// (articles changed or moved to the trash, 0).
pub fn delete_tag(conn: &Connection, tag: &str, with_articles: bool, key: Option<&Key>) -> Result<(usize, usize), String> {
    tags::delete(conn, &ArticleItems { key }, tag, with_articles)
}
pub fn place_tag(conn: &Connection, tag: &str, parent: Option<&str>, order: &[String], key: Option<&Key>) -> Result<usize, String> {
    tags::place(conn, &ArticleItems { key }, tag, parent, order)
}

// ---------- overview (left column) ----------

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub all: i64,
    pub pinned: i64,
    pub untagged: i64,
    pub archived: i64,
    pub trash: i64,
    pub locked: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub counts: Counts,
    pub tags: Vec<TagCount>,
    /// Pinned (first-level) tags in use, in pin order.
    pub pinned: Vec<String>,
}

pub fn overview(conn: &Connection) -> Result<Overview, String> {
    let n = |cond: &str| -> Result<i64, String> { conn.query_row(&format!("SELECT count(*) FROM articles a WHERE {cond}"), [], |r| r.get(0)).map_err(err) };
    let live = "a.archived = 0 AND a.trashed_at IS NULL";
    let counts = Counts {
        all: n(live)?,
        pinned: n(&format!("{live} AND a.pinned = 1"))?,
        untagged: n(&format!("{live} AND NOT EXISTS (SELECT 1 FROM article_tags t WHERE t.article_id = a.id)"))?,
        archived: n("a.archived = 1 AND a.trashed_at IS NULL")?,
        trash: n("a.trashed_at IS NOT NULL")?,
        locked: n("a.sealed IS NOT NULL AND a.trashed_at IS NULL")?,
    };
    let (tags, pinned) = tags::tree(conn, &TABLES)?;
    Ok(Overview { counts, tags, pinned })
}

// ---------- commands ----------

/// The vault key when 芝麻开门 is open (no prompt; counts as use).
fn open_key(state: &AppState) -> Option<Key> {
    state.vault_key().ok()
}

// The commands the page calls while I write (each save, and the lists and links it refreshes) are `async`: they run
// off the main thread, which hands the window its keys and wheel events — on it they held those up (a two-finger swipe
// right after typing came late and in lumps). The page sends its saves one after another (Editor.tsx).
#[tauri::command]
pub async fn articles_list(state: State<'_, AppState>, filter: Filter) -> Result<Vec<Summary>, String> {
    state.with_db(|c| list(c, &filter))
}
#[tauri::command]
pub async fn articles_overview(state: State<'_, AppState>) -> Result<Overview, String> {
    state.with_db(|c| overview(c))
}
#[tauri::command]
pub async fn articles_titles(state: State<'_, AppState>) -> Result<Vec<Link>, String> {
    state.with_db(|c| titles(c))
}
/// A locked one comes open only while 芝麻开门 is (else `open` is false and the page offers Touch ID).
#[tauri::command]
pub async fn article_get(state: State<'_, AppState>, id: i64) -> Result<Article, String> {
    let key = state.with_db(|c| Ok(load(c, id)?.sealed.is_some()))?.then(|| open_key(&state)).flatten();
    state.with_db(|c| get(c, id, key.as_ref()))
}
#[tauri::command]
pub async fn article_create(state: State<'_, AppState>, patch: Patch) -> Result<Article, String> {
    create_saved(&state, patch)
}
fn create_saved(state: &AppState, patch: Patch) -> Result<Article, String> {
    state.with_undo_tx("新建笔记", |c| create(c, patch))
}
#[tauri::command]
pub async fn article_update(state: State<'_, AppState>, id: i64, patch: Patch, created_at: Option<String>) -> Result<Article, String> {
    update_saved(&state, id, patch, created_at.as_deref())
}
fn update_saved(state: &AppState, id: i64, patch: Patch, created_at: Option<&str>) -> Result<Article, String> {
    let label = match (&patch.content, &patch.attachments, patch.pinned, patch.archived) {
        (None, None, Some(true), None) => "置顶笔记",
        (None, None, Some(false), None) => "取消置顶",
        (None, None, None, Some(true)) => "归档笔记",
        (None, None, None, Some(false)) => "取消归档",
        _ => "修改笔记",
    };
    let body = patch.content.is_some();
    let edit = |c: &Connection| {
        let r = load(c, id)?;
        if created_at.is_some_and(|stamp| stamp != r.created_at) { return Err(gone()); }
        let key = if body && r.sealed.is_some() { Some(state.vault_key()?) } else { None };
        update(c, id, patch, key.as_ref())
    };
    if body || created_at.is_some() { state.with_undo_tx(label, edit) }
    else { state.with_undo(label, edit) }
}
#[tauri::command]
pub fn article_trash(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_undo("删除笔记", |c| trash(c, id))
}
#[tauri::command]
pub fn article_restore(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_undo("捡回笔记", |c| restore(c, id))
}
#[tauri::command]
pub fn article_delete(state: State<AppState>, id: i64) -> Result<(), String> {
    state.with_undo("彻底删除笔记", |c| delete(c, id))
}
#[tauri::command]
pub fn articles_empty_trash(state: State<AppState>) -> Result<usize, String> {
    state.with_undo("清空废纸篓", empty_trash)
}
/// Needs 芝麻开门 open (the page asks for Touch ID first).
#[tauri::command]
pub fn article_lock(state: State<AppState>, id: i64, lock: bool) -> Result<Article, String> {
    let key = state.vault_key().map_err(|_| "先用 Touch ID 打开芝麻开门".to_string())?;
    if lock {
        state.search.unwiped()?;
    }
    state.with_no_undo_of("articles", id, |c| set_locked(c, id, lock, &key))
}
#[tauri::command]
pub fn articles_tag_set(state: State<AppState>, tag: String, patch: TagPatch) -> Result<(), String> {
    state.with_undo(patch.label(), |c| tags::set(c, &TABLES, &tag, patch))
}
#[tauri::command]
pub fn articles_tag_rename(state: State<AppState>, from: String, to: String) -> Result<usize, String> {
    let key = open_key(&state);
    state.with_undo("标签改名", |c| rename_tag(c, &from, &to, key.as_ref()))
}
#[tauri::command]
pub fn articles_tag_place(state: State<AppState>, tag: String, parent: Option<String>, order: Vec<String>) -> Result<usize, String> {
    let moved = tags::parent_of(tag.trim().trim_start_matches('#')) != parent.as_deref().map(|p| p.trim().trim_start_matches('#')).filter(|p| !p.is_empty());
    let key = if moved { open_key(&state) } else { None };
    state.with_undo(if moved { "移动标签" } else { "标签排序" }, |c| place_tag(c, &tag, parent.as_deref(), &order, key.as_ref()))
}
#[tauri::command]
pub fn articles_tag_pins(state: State<AppState>, order: Vec<String>) -> Result<(), String> {
    state.with_undo("置顶标签排序", |c| tags::order_pins(c, &TABLES, &order))
}
/// (articles changed or moved to the trash, 0).
#[tauri::command]
pub fn articles_tag_delete(state: State<AppState>, tag: String, articles: bool) -> Result<(usize, usize), String> {
    let key = open_key(&state);
    state.with_undo(if articles { "删除标签和笔记" } else { "删除标签" }, |c| delete_tag(c, &tag, articles, key.as_ref()))
}

#[cfg(test)]
pub mod tests;

#[cfg(test)]
mod save_tests {
    use super::*;
    use crate::{db::tests::temp_dir, paths::DataPaths, undo, youzi::Mode};

    #[test]
    fn stale_body_save_cannot_update_a_reused_id() {
        let dir = temp_dir("article-save-identity");
        let state = AppState::init(DataPaths::new(dir.to_path_buf()), &dir, Mode::Mock);
        let a = create_saved(&state, Patch { content: Some("A".into()), ..Default::default() }).unwrap();
        state.with_db(|c| delete(c, a.id)).unwrap();
        let b = create_saved(&state, Patch { content: Some("B".into()), ..Default::default() }).unwrap();
        assert_eq!(a.id, b.id);
        state.with_db(|c| { c.execute("UPDATE articles SET created_at='2000-01-01T00:00:00.000Z'", []).map_err(err)?; Ok(()) }).unwrap();
        let patch = Patch { content: Some("A甲".into()), ..Default::default() };
        assert_eq!(update_saved(&state, a.id, patch, Some(&a.created_at)).err().as_deref(), Some(gone().as_str()));
        assert_eq!(state.with_db(|c| get(c, b.id, None)).unwrap().content, "B");
        let b = state.with_db(|c| get(c, b.id, None)).unwrap();
        assert_eq!(update_saved(&state, b.id, Patch { content: Some("B乙".into()), ..Default::default() }, Some(&b.created_at)).unwrap().content, "B乙");
        assert!(update_saved(&state, b.id, Patch { pinned: Some(true), ..Default::default() }, None).unwrap().pinned);
    }

    #[test]
    fn failed_readback_rolls_back_article_creation_and_body_update() {
        let dir = temp_dir("article-save-readback");
        let state = AppState::init(DataPaths::new(dir.to_path_buf()), &dir, Mode::Mock);
        state.with_db(|c| c.execute_batch("ALTER TABLE notes RENAME TO saved_notes").map_err(err)).unwrap();
        assert!(create_saved(&state, Patch { content: Some("A".into()), ..Default::default() }).is_err());
        assert_eq!(state.with_db(|c| c.query_row("SELECT count(*) FROM articles", [], |r| r.get::<_, i64>(0)).map_err(err)).unwrap(), 0);
        assert!(undo::step_back(&state, false).unwrap().label.is_none());
        state.with_db(|c| c.execute_batch("ALTER TABLE saved_notes RENAME TO notes").map_err(err)).unwrap();
        let a = create_saved(&state, Patch { content: Some("A".into()), ..Default::default() }).unwrap();
        state.with_db(|c| c.execute_batch("ALTER TABLE notes RENAME TO saved_notes").map_err(err)).unwrap();
        assert!(update_saved(&state, a.id, Patch { content: Some("A甲".into()), ..Default::default() }, Some(&a.created_at)).is_err());
        state.with_db(|c| c.execute_batch("ALTER TABLE saved_notes RENAME TO notes").map_err(err)).unwrap();
        assert_eq!(state.with_db(|c| get(c, a.id, None)).unwrap().content, "A");
        assert_eq!(undo::step_back(&state, false).unwrap().label.as_deref(), Some("新建笔记"));
        assert!(state.with_db(|c| get(c, a.id, None)).is_err());
    }
}
