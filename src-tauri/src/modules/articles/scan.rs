//! The inline constructs of an article's Markdown, found in one pass: src/modules/articles/scan.ts, the same names (its
//! start says what the rules are and why nothing may walk to the line's end twice; native/editor/Sources/Parse/Scan.swift
//! is the third). `scripts/editor-parity.mjs` holds the page's and the editor's readings together and writes what they find
//! into native/editor/corpus/found.json, which `tests` holds this one to. Offsets are bytes.
//! `walk` is for whoever wants a text's tags or links as the page draws them: what is in code, in a formula, in another
//! construct's marks is none.

use crate::modules::tags::escaped;
use std::collections::HashMap;
use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Escape,
    Code,
    Math,
    Image,
    Wiki,
    Footnote,
    Link,
    Bold,
    Strike,
    Highlight,
    Italic,
    Underline,
    Autolink,
    Icon,
    Tag,
    Url,
}

/// The whole of it and its words (a link's label, a tag without its `#`).
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub kind: Kind,
    pub all: Range<usize>,
    pub words: Range<usize>,
}

/// JS's `\s` (U+FEFF is one, U+0085 isn't).
pub fn space(c: char) -> bool {
    c == '\u{feff}' || (c != '\u{85}' && c.is_whitespace())
}
fn line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Whether a `<br>` (`<br >`, `<br/>`, `<br />`, any case) is at the start of `s`.
pub fn is_break(s: &[u8]) -> bool {
    let [b'<', b'b' | b'B', b'r' | b'R', rest @ ..] = s else { return false };
    let rest = rest.strip_prefix(b" ").unwrap_or(rest);
    rest.strip_prefix(b"/").unwrap_or(rest).starts_with(b">")
}

// ---------- addresses ----------

/// Just after a `](`: where the address ends and where the link does (None: it is no link's), then where the walk stopped. An
/// address ends at a `)` that closes nothing in it (one level of pairs), at a space or tab, or at white space of any kind
/// with a "title" after it. All in one line.
fn walk_address(t: &str, f: usize) -> (Option<(usize, usize)>, usize) {
    let b = t.as_bytes();
    let hi = b.len();
    let blank = |c: char| c != '\n' && space(c);
    let (mut i, mut pair, mut run) = (f, None, f);
    while i < hi && b[i] != b')' {
        if i >= run && (b[i] <= b' ' || b[i] >= 0xc2) && t[i..].starts_with(blank) {
            run = hi - t[i..].trim_start_matches(blank).len();
            if b.get(run) == Some(&b'"') {
                if let Some(close) = t[run + 1..].find(['"', '\n']).map(|n| run + 1 + n).filter(|&c| b[c] == b'"' && b.get(c + 1) == Some(&b')')) {
                    return (Some((i, close + 2)), i);
                }
            }
        }
        if matches!(b[i], b' ' | b'\t' | b'\n') {
            break;
        }
        if b[i] == b'(' {
            if let Some(n) = bracket(b, i + 1).filter(|&n| b[n] == b')') {
                (i, pair) = (n, Some(n));
            }
        }
        i += 1;
    }
    if i < hi && b[i] == b')' {
        return (Some((i, i + 1)), i);
    }
    // else the last pair's `)` was the link's own
    (pair.map(|p| (p, p + 1)), i)
}
/// The first bracket or white space from `p` on: what says whether a `(` before it has its `)`.
fn bracket(b: &[u8], p: usize) -> Option<usize> {
    (p..b.len()).find(|&n| matches!(b[n], b'(' | b')' | b' ' | b'\t' | b'\n'))
}

/// The addresses of the links in `t`, asked for from its front to its end.
pub struct Addresses<'a> {
    t: &'a str,
    /// The last walk: from where, to where, what it found. One starting on its way goes the same way.
    last: Option<(usize, usize, Option<(usize, usize)>)>,
}
impl<'a> Addresses<'a> {
    pub fn new(t: &'a str) -> Self {
        Self { t, last: None }
    }
    /// Just after a `](`: where the address ends and where the link does (after its `)`).
    pub fn find(&mut self, f: usize) -> Option<(usize, usize)> {
        if let Some((_, _, got)) = self.last.filter(|&(from, to, _)| f >= from && f <= to) {
            // (but for one in a pair of brackets that it went past: that ends in there)
            let b = self.t.as_bytes();
            return if bracket(b, f).is_some_and(|n| b[n] == b')') { walk_address(self.t, f).0 } else { got.filter(|(end, _)| f <= *end) };
        }
        let (got, to) = walk_address(self.t, f);
        self.last = Some((f, to, got));
        got
    }
}
/// The same for one link by itself.
pub fn address(text: &str, from: usize) -> Option<(usize, usize)> {
    walk_address(text, from).0
}

/// An address in a table's cell without the cell's own backslashes: of those before a pipe or a backtick two are one, an odd
/// one makes it plain.
pub fn cell_read(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut n = 0;
    for c in raw.chars() {
        if c == '\\' {
            n += 1;
            continue;
        }
        out.extend(std::iter::repeat_n('\\', if matches!(c, '|' | '`') { n / 2 } else { n }));
        out.push(c);
        n = 0;
    }
    out.extend(std::iter::repeat_n('\\', n));
    out
}

// ---------- a line's constructs ----------

struct Letters<'a> {
    t: &'a str,
    b: &'a [u8],
}
impl Letters<'_> {
    /// A byte, 0 outside.
    fn at(&self, p: usize) -> u8 {
        self.b.get(p).copied().unwrap_or(0)
    }
    /// (p: anywhere, in the middle of a letter too)
    fn char(&self, p: usize) -> Option<char> {
        match self.b.get(p)? {
            c if *c < 0x80 => Some(*c as char),
            c if *c < 0xc0 => None,
            _ => self.t[p..].chars().next(),
        }
    }
    fn space(&self, p: usize) -> bool {
        self.char(p).is_some_and(space)
    }
    fn space_before(&self, p: usize) -> bool {
        if self.b[p - 1] < 0x80 { space(self.b[p - 1] as char) } else { self.t[..p].ends_with(space) }
    }
    /// (`\p{L}`, `\p{N}`; the few signs that are alphabetic without being letters are taken for them)
    fn letter(&self, p: usize) -> bool {
        self.char(p).is_some_and(|c| c == '_' || c.is_alphanumeric())
    }
    fn starts(&self, p: usize, s: &str) -> bool {
        self.b.get(p..).is_some_and(|t| t.starts_with(s.as_bytes()))
    }
    fn is_break(&self, p: usize) -> bool {
        self.b.get(p..).is_some_and(is_break)
    }
    fn escaped(&self, p: usize) -> bool {
        escaped(self.t, p)
    }
    /// A mark's partner at `p`: not plain, a word right before it.
    fn partner(&self, p: usize, c: u8) -> bool {
        self.b[p] == c && p > 0 && !self.space_before(p) && !self.escaped(p)
    }
    fn twice(&self, p: usize, c: u8) -> bool {
        self.partner(p, c) && self.at(p + 1) == c
    }
}

/// The first place from `q` on that fits, remembered.
#[derive(Default)]
struct Next(Option<(usize, usize)>);
impl Next {
    fn find(&mut self, x: &Letters, q: usize, fits: impl Fn(&Letters, usize) -> bool) -> usize {
        let known = match self.0 {
            Some((from, at)) if q >= from && q <= at => return at,
            Some((from, _)) if q < from => Some(from),
            _ => None,
        };
        let mut p = q.min(x.b.len());
        while p < x.b.len() && Some(p) != known && !fits(x, p) {
            p += 1;
        }
        match (known, self.0) {
            (Some(from), Some((_, at))) if p == from => at,
            (Some(_), _) => p,
            _ => {
                self.0 = Some((q, p));
                p
            }
        }
    }
}

struct Scan<'a> {
    x: Letters<'a>,
    cell: bool,
    stop: Next,
    twice: [Next; 4],
    star: Next,
    bar: Next,
    tilde: Next,
    dollar: Next,
    bracket: Next,
    label: Next,
    noted: Next,
    angle: Next,
    /// The runs of backticks that can close code, by how many they are; the next to look at of each.
    runs: Option<HashMap<usize, (Vec<usize>, usize)>>,
    addresses: Addresses<'a>,
}

const PATCHES: [&str; 5] = ["🟢", "🔴", "🔵", "🟡", "🟣"];

impl Scan<'_> {
    /// `[words](address)` whose words start at `s`.
    fn link(&mut self, kind: Kind, a: usize, s: usize) -> Option<Found> {
        let e = self.label.find(&self.x, s, |x, p| x.b[p] == b']' && !x.escaped(p));
        if self.x.at(e + 1) != b'(' {
            return None;
        }
        let (_, end) = self.addresses.find(e + 2)?;
        Some(Found { kind, all: a..end, words: s..e })
    }
    /// Words from `s` up to the partner at `e`, `m` letters long.
    fn pair(&mut self, kind: Kind, a: usize, s: usize, e: usize, m: usize) -> Option<Found> {
        let ok = e < self.x.b.len() && e < self.stop.find(&self.x, s, |x, p| x.char(p).is_some_and(line_end));
        ok.then_some(Found { kind, all: a..e + m, words: s..e })
    }
    fn twice(&mut self, c: u8, q: usize) -> usize {
        let k = match c {
            b'*' => 0,
            b'_' => 1,
            b'~' => 2,
            _ => 3,
        };
        self.twice[k].find(&self.x, q, |x, p| x.twice(p, c))
    }
    /// The backticks at `i`: how many they are, where the words of the code they open end.
    fn code(&mut self, i: usize) -> Option<(usize, usize)> {
        let (b, cell) = (self.x.b, self.cell);
        if i > 0 && b[i - 1] == b'`' && !self.x.escaped(i - 1) {
            return None;
        }
        let ticks = |p: usize| b[p..].iter().take_while(|&&c| c == b'`').count();
        if self.runs.is_none() {
            let mut all: HashMap<usize, (Vec<usize>, usize)> = HashMap::new();
            let mut p = i;
            while p < b.len() {
                if b[p] != b'`' {
                    p += 1;
                    continue;
                }
                let q = p + ticks(p);
                let from = p + usize::from(cell && self.x.escaped(p));
                if q > from {
                    all.entry(q - from).or_default().0.push(from);
                }
                p = q;
            }
            self.runs = Some(all);
        }
        let n = ticks(i);
        let (at, k) = self.runs.as_mut()?.get_mut(&n)?;
        while at.get(*k).is_some_and(|&p| p < i + n) {
            *k += 1;
        }
        let e = *at.get(*k)?;
        (e < self.stop.find(&self.x, i + n, |x, p| x.char(p).is_some_and(line_end))).then_some((n, e))
    }

    fn one(&mut self, i: usize) -> Option<Found> {
        let n = self.x.b.len();
        let (c, d) = (self.x.b[i], self.x.at(i + 1));
        let found = |kind, all: Range<usize>, s, e| Some(Found { kind, all, words: s..e });
        match c {
            b'\\' if d.is_ascii_punctuation() && !(self.cell && self.x.is_break(i + 1)) => found(Kind::Escape, i..i + 2, i + 1, i + 2),
            b'`' => {
                let (m, e) = self.code(i)?;
                found(Kind::Code, i..e + m, i + m, e)
            }
            b'$' if i + 1 < n && !self.x.space(i + 1) => {
                let e = self.dollar.find(&self.x, i + 1, |x, p| x.b[p] == b'$' && !x.escaped(p));
                let ok = e < n && e > i + 1 && !self.x.space_before(e) && !self.x.at(e + 1).is_ascii_digit();
                ok.then(|| Found { kind: Kind::Math, all: i..e + 1, words: i + 1..e })
            }
            b'!' if d == b'[' => self.link(Kind::Image, i, i + 2),
            b'[' => {
                if d == b'[' {
                    let e = self.bracket.find(&self.x, i + 2, |x, p| x.b[p] == b']' && !x.escaped(p));
                    if e > i + 2 && self.x.at(e + 1) == b']' {
                        return found(Kind::Wiki, i..e + 2, i + 2, e);
                    }
                } else if d == b'^' {
                    let e = self.noted.find(&self.x, i + 2, |x, p| x.b[p] == b']' || x.space(p));
                    if e > i + 2 && self.x.at(e) == b']' {
                        return found(Kind::Footnote, i..e + 1, i + 2, e);
                    }
                }
                self.link(Kind::Link, i, i + 1)
            }
            b'*' | b'_' | b'~' | b'=' => {
                if d == c && i + 2 < n && !self.x.space(i + 2) {
                    let kind = match c {
                        b'~' => Kind::Strike,
                        b'=' => Kind::Highlight,
                        _ => Kind::Bold,
                    };
                    // a highlight's colour is its mark, if there are words after it
                    if let Some(p) = PATCHES.iter().find(|p| c == b'=' && self.x.starts(i + 2, p)).map(|p| i + 2 + p.len()).filter(|&p| p < n) {
                        let e = self.twice(c, p + 1);
                        if let Some(f) = self.pair(kind, i, p, e, 2) {
                            return Some(f);
                        }
                    }
                    let e = self.twice(c, i + 3);
                    if let Some(f) = self.pair(kind, i, i + 2, e, 2) {
                        return Some(f);
                    }
                }
                if c == b'=' || i + 1 >= n || self.x.space(i + 1) {
                    return None;
                }
                if c == b'_' {
                    if self.x.t[..i].chars().next_back().is_some_and(|c| c == '_' || c.is_alphanumeric()) {
                        return None;
                    }
                    let e = self.bar.find(&self.x, i + 2, |x, p| x.partner(p, b'_') && !x.letter(p + 1));
                    return self.pair(Kind::Italic, i, i + 1, e, 1);
                }
                if d == c {
                    return None;
                }
                if c == b'*' {
                    let e = self.star.find(&self.x, i + 2, |x, p| x.partner(p, b'*') && x.at(p + 1) != b'*' && !(x.b[p - 1] == b'*' && !x.escaped(p - 1)));
                    return self.pair(Kind::Italic, i, i + 1, e, 1);
                }
                if i > 0 && self.x.b[i - 1] == b'~' {
                    return None;
                }
                let e = self.tilde.find(&self.x, i + 1, |x, p| x.b[p] == b'~' && !x.escaped(p));
                let ok = e < n && !self.x.space_before(e) && self.x.at(e + 1) != b'~';
                ok.then(|| Found { kind: Kind::Underline, all: i..e + 1, words: i + 1..e })
            }
            b'<' => {
                let m = ["https://", "http://"].iter().find(|s| self.x.starts(i + 1, s))?.len();
                let e = self.angle.find(&self.x, i + 1 + m, |x, p| matches!(x.b[p], b'<' | b'>') || x.space(p));
                if e > i + 1 + m && self.x.at(e) == b'>' { found(Kind::Autolink, i..e + 1, i + 1, e) } else { None }
            }
            b':' if self.x.starts(i, ":pm-") => {
                let e = i + 4 + self.x.b[i + 4..].iter().take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || **c == b'-').count();
                if e > i + 4 && self.x.at(e) == b':' { found(Kind::Icon, i..e + 1, i + 4, e) } else { None }
            }
            b'#' if i == 0 || self.x.space_before(i) => {
                let words = &self.x.t[i + 1..];
                let len = words.char_indices().find(|&(p, c)| c == '#' || space(c) || (self.cell && self.x.is_break(i + 1 + p))).map_or(words.len(), |(p, _)| p);
                if len > 0 { found(Kind::Tag, i..i + 1 + len, i + 1, i + 1 + len) } else { None }
            }
            b'h' | b'w' => {
                let m = ["https://", "http://", "www."].iter().find(|s| self.x.starts(i, s))?.len();
                if i > 0 && (self.x.b[i - 1] == b'/' || self.x.b[i - 1] == b'_' || self.x.b[i - 1].is_ascii_alphanumeric()) {
                    return None;
                }
                let words = &self.x.t[i + m..];
                let len = words.find(|c| space(c) || "<>\"'，。；！？、）】」』".contains(c)).unwrap_or(words.len());
                if len > 0 { found(Kind::Url, i..i + m + len, i, i + m + len) } else { None }
            }
            _ => None,
        }
    }
}

/// What a piece of words that is read by itself holds, in order; not what is in those.
pub fn scan(t: &str, cell: bool) -> Vec<Found> {
    let mut s = Scan {
        x: Letters { t, b: t.as_bytes() },
        cell,
        stop: Next::default(),
        twice: Default::default(),
        star: Next::default(),
        bar: Next::default(),
        tilde: Next::default(),
        dollar: Next::default(),
        bracket: Next::default(),
        label: Next::default(),
        noted: Next::default(),
        angle: Next::default(),
        runs: None,
        addresses: Addresses::new(t),
    };
    let (mut out, mut i) = (Vec::new(), 0);
    while i < t.len() {
        match s.one(i) {
            Some(f) => {
                i = f.all.end;
                out.push(f);
            }
            None => i += 1,
        }
    }
    out
}

// ---------- a text's lines ----------

fn trim(s: &str) -> &str {
    s.trim_matches(space)
}
/// A table's rule line (bear.ts `TABLE_SEP`).
fn is_rule_row(line: &str) -> bool {
    let first = line.split(line_end).next().unwrap_or("");
    let t = trim(line);
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    (first.contains('|') || first.contains("--"))
        && t.split('|').all(|c| {
            let c = trim(c);
            let c = c.strip_prefix(':').unwrap_or(c);
            let c = c.strip_suffix(':').unwrap_or(c);
            !c.is_empty() && c.bytes().all(|b| b == b'-')
        })
}
/// A fence's opening line: its mark's letter and how many.
fn fence(line: &str) -> Option<(char, usize)> {
    let t = line.trim_start_matches(space);
    let c = t.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = t.trim_start_matches(c);
    let n = t.len() - rest.len();
    let after = rest.trim_start_matches(space).trim_start_matches(|c| c != '`' && !space(c));
    (n >= 3 && !after.contains(line_end)).then_some((c, n))
}
/// How long the `> ` in front of a line is.
fn quote(line: &str) -> Option<usize> {
    let mut t = line.trim_start_matches(space);
    let from = t.len();
    while let Some(r) = t.strip_prefix('>') {
        t = r.strip_prefix([' ', '\t']).unwrap_or(r);
    }
    (t.len() < from && !t.contains(line_end)).then_some(line.len() - t.len())
}
fn callout(t: &str) -> Option<usize> {
    let end = t.strip_prefix("[!")?.find(']')? + 2;
    let known = ["NOTE", "TIP", "IMPORTANT", "WARNING", "CAUTION"].iter().any(|k| t[2..end].eq_ignore_ascii_case(k));
    known.then(|| end + 1 + usize::from(t[end + 1..].starts_with(['+', '-'])))
}
/// A row's cells' words.
fn cells(line: &str) -> Vec<Range<usize>> {
    let b = line.as_bytes();
    let ticks = |p: usize| b[p..].iter().take_while(|&&c| c == b'`').count();
    // where the code the backticks at `i` open ends (they, when nothing closes it)
    let code_end = |i: usize| {
        let n = ticks(i);
        let mut k = i + n;
        while k < b.len() {
            match b[k] {
                b'\\' => k += 2,
                b'`' => {
                    let m = ticks(k);
                    k += m;
                    if m == n {
                        return k;
                    }
                }
                _ => k += 1,
            }
        }
        i + n
    };
    let Some(mut start) = line.find('|').map(|p| p + 1) else { return vec![] };
    let mut out = Vec::new();
    let mut add = |a: usize, z: usize| {
        let t = &line[a..z];
        let words = trim(t);
        if !words.is_empty() {
            let a = a + (t.len() - t.trim_start_matches(space).len());
            out.push(a..a + words.len());
        }
    };
    let mut i = start;
    while i < b.len() {
        match b[i] {
            b'`' => i = code_end(i),
            b'\\' => i += 2,
            c => {
                if c == b'|' {
                    add(start, i);
                    start = i + 1;
                }
                i += 1;
            }
        }
    }
    add(start.min(b.len()), b.len());
    out
}

/// The pieces of a text whose words are read each by itself (`true`: a table's cell): not code, nor a `$$` block's. bear.ts
/// `blocks`, `lineHtml`. (What is in front of a heading's or an item's words is left on: it is no construct's.)
fn pieces(text: &str) -> Vec<(Range<usize>, bool)> {
    let mut lines = Vec::new();
    let mut at = 0;
    for l in text.split('\n') {
        lines.push((at, l));
        at += l.len() + 1;
    }
    let row = |i: usize| lines.get(i).is_some_and(|(_, l)| l.trim_start_matches(space).starts_with('|'));
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let (at, l) = lines[i];
        i += 1;
        if let Some((c, n)) = fence(l) {
            while i < lines.len() && !(trim(lines[i].1).len() >= n && trim(lines[i].1).chars().all(|x| x == c)) {
                i += 1;
            }
            i += 1;
            continue;
        }
        let t = trim(l);
        if t == "$$" || (t.starts_with("$$") && !t.ends_with("$$")) {
            if let Some(n) = lines[i..].iter().position(|(_, l)| trim(l).ends_with("$$")) {
                i += n + 1;
                continue;
            }
        }
        if t.len() > 4 && t.starts_with("$$") && t.ends_with("$$") && !t[2..t.len() - 2].contains(line_end) {
            continue;
        }
        if row(i - 1) && lines.get(i).is_some_and(|(_, l)| is_rule_row(l)) {
            out.extend(cells(l).into_iter().map(|c| (at + c.start..at + c.end, true)));
            i += 1;
            while row(i) {
                let (at, l) = lines[i];
                out.extend(cells(l).into_iter().map(|c| (at + c.start..at + c.end, true)));
                i += 1;
            }
            continue;
        }
        if quote(l).is_some() {
            i -= 1;
            let first = i;
            while let Some((at, l, q)) = lines.get(i).and_then(|&(at, l)| Some((at, l, quote(l)?))) {
                let called = if i == first { callout(&l[q..]) } else { None };
                out.push((at + q + called.unwrap_or_else(|| definition(&l[q..]))..at + l.len(), false));
                i += 1;
            }
            continue;
        }
        let words = super::without_fold(l);
        out.push((at + definition(words)..at + words.len(), false));
    }
    out
}
/// How long a footnote's `[^1]: ` is, on the line that says what it is.
fn definition(l: &str) -> usize {
    let Some(rest) = l.strip_prefix("[^") else { return 0 };
    let id = rest.find(|c| c == ']' || space(c)).unwrap_or(0);
    let Some(after) = rest[id..].strip_prefix("]:").filter(|_| id > 0) else { return 0 };
    let words = after.trim_start_matches([' ', '\t']);
    if words.contains(line_end) { 0 } else { l.len() - words.len() }
}

/// Every construct of a text, what is in others too (`link`: in a link's label; `cell`: in a table).
pub fn walk(text: &str, each: &mut impl FnMut(&Found, bool, bool)) {
    fn inside(text: &str, at: Range<usize>, cell: bool, link: bool, each: &mut impl FnMut(&Found, bool, bool)) {
        let base = at.start;
        for f in scan(&text[at], cell) {
            let f = Found { kind: f.kind, all: f.all.start + base..f.all.end + base, words: f.words.start + base..f.words.end + base };
            each(&f, link, cell);
            match f.kind {
                Kind::Link => inside(text, f.words, cell, true, each),
                Kind::Bold | Kind::Strike | Kind::Highlight | Kind::Italic | Kind::Underline => inside(text, f.words, cell, link, each),
                _ => {}
            }
        }
    }
    for (at, cell) in pieces(text) {
        inside(text, at, cell, false, each);
    }
}
