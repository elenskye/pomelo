//! 柚子链接: links between 见字如面, 念念不忘 and the works (摸鱼读读, 好奇看看, 玩物有志). All the rules
//! are here; src/shared/links/links.ts mirrors the parsing. A new kind of thing to link to is one row in `KINDS`
//! plus its arm in `Names` (load, resolve, suggest).
//! - Written in a note's or an article's text (an article's code doesn't count):
//!   `[[目标]]` the thing's name with its module's sticker; `[[目标|字]]` those words as a link (柚子链接色, no sticker);
//!   `![[目标]]` (articles) the thing set in: a note as a small card (its whole text and time), anything else as a link.
//! - 目标 = `<模块名>/<名字>`: 念念不忘/<记下的时间，本机时间 YYYY-MM-DD HH:MM；同一分钟有两条时加 :SS，还一样再加毫秒>,
//!   摸鱼读读 / 好奇看看 / 玩物有志/<名称>, 见字如面/<标题>. A bare 标题 is an article (Bear's links; `#小标题` or `/小标题`
//!   after it allowed). Names match case-insensitively; two with the same name → the first added.
//! - Bear's escapes: `\x` before punctuation is x (in an article `\[[` is no link, `\![[` sets nothing in); a name written into a link escapes `\`, `|`, `[`, `]`.
//! - 柚子链接 of a thing (backlinks): the articles (readable, not in the trash) and notes whose text links to or sets
//!   it in, newest first; a note's also has the notes quoting it (`note_refs`). A locked article's links can't be read;
//!   linked to, it shows only its title.
//! - A link is to one thing, not to whoever has its name: the table `links` keeps which (0044). Written down when the text
//!   is saved (`wrote`: a target new to it is what has the name then, or what was picked from the list), kept as long as
//!   the text has that target. That thing gone, in the trash or called something else: the link stays as written, 找不到,
//!   and a new one of the same name doesn't take it over (taking the link out, saving, and writing it again does; so does
//!   picking it from the list in a note). A target nothing had the name of yet is by name until the next save of that text,
//!   or until what it names goes (`before_gone`). A locked article keeps none (they would tell what it says): by name.
//! - Renaming a book / film / game rewrites the links to it in notes and readable articles, in the same step.
//!   An article's title and a note's time are not followed (Bear doesn't either).
//! - Data files: a note's or article's `links` lists only those that aren't what their names say (`exported`, `imported`).
//! - Hidden modules: `[[` offers nothing of theirs; links to them still show.

use super::articles::scan;
use super::common::err;
use super::{articles, notes, tags};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// The kinds of thing a link names: module key, its name in a link.
pub const KINDS: &[(&str, &str)] = &[("articles", "见字如面"), ("notes", "念念不忘"), ("books", "摸鱼读读"), ("films", "好奇看看"), ("games", "玩物有志")];

pub fn label(module: &str) -> &'static str {
    KINDS.iter().find(|(k, _)| *k == module).map(|(_, l)| *l).unwrap_or("")
}

/// A link's target, escapes undone: (module, name). A bare name is an article.
pub fn target_of(raw: &str) -> (&'static str, String) {
    let t = raw.trim();
    for (k, l) in KINDS {
        if let Some(rest) = t.strip_prefix(l).and_then(|r| r.strip_prefix('/')) {
            if !rest.trim().is_empty() {
                return (k, rest.trim().to_string());
            }
        }
    }
    ("articles", t.to_string())
}

/// A name as written in a link.
pub fn escape(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '\\' | '|' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// What a link to this thing is written as (`[[` puts it in).
pub fn written(module: &str, name: &str) -> String {
    if module == "articles" { escape(name) } else { format!("{}/{}", label(module), escape(name)) }
}

/// One `[[…]]` in a text.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// `![[…]]`.
    pub embed: bool,
    /// The target, escapes undone.
    pub target: String,
    /// The words after `|`.
    pub alias: Option<String>,
    /// Byte span of the target as written (between `[[` and `|` / `]]`).
    pub span: (usize, usize),
}

/// Where the `]]` is in `s`, a link from its name on, that shuts it: a name's own brackets are written `\]`.
fn shut(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut k = 0;
    while k < b.len() {
        if b[k] == b'\\' && b.get(k + 1).is_some_and(u8::is_ascii_punctuation) {
            k += 2;
        } else if b[k..].starts_with(b"]]") {
            return Some(k);
        } else {
            k += 1;
        }
    }
    None
}

/// The links in a text, in order. `markdown`: an article's, those the page draws (articles/scan.rs: none in code, formulas …).
pub fn found_in(text: &str, markdown: bool) -> Vec<Found> {
    let mut out = Vec::new();
    if !text.contains("[[") {
        return out;
    }
    // the words between `[[` at `i` and `]]`; `cell`: in a table a `\` before a `<br>` is only itself
    let mut take = |i: usize, inner: &str, cell: bool| {
        // up to the first `|` not escaped; escapes undone
        let (mut target, mut cut) = (String::new(), inner.len());
        let mut it = inner.char_indices().peekable();
        while let Some((k, c)) = it.next() {
            let plain = c == '\\' && !(cell && scan::is_break(&inner.as_bytes()[k + 1..]));
            if let Some((_, n)) = it.next_if(|(_, n)| plain && n.is_ascii_punctuation()) {
                target.push(n);
            } else if c == '|' {
                cut = k;
                break;
            } else {
                target.push(c);
            }
        }
        let alias = (cut < inner.len()).then(|| inner[cut + 1..].trim().to_string()).filter(|a| !a.is_empty());
        if !target.trim().is_empty() {
            let embed = text[..i].ends_with('!') && !(markdown && tags::escaped(text, i - 1));
            out.push(Found { embed, target: target.trim().to_string(), alias, span: (i + 2, i + 2 + cut) });
        }
    };
    if markdown {
        scan::walk(text, &mut |f, _, cell| {
            if f.kind == scan::Kind::Wiki {
                take(f.all.start, &text[f.words.clone()], cell);
            }
        });
        return out;
    }
    let mut from = 0;
    for line in text.split_inclusive('\n') {
        let mut at = 0;
        while let Some(i) = line[at..].find("[[").map(|i| at + i) {
            let Some(j) = shut(&line[i + 2..]).map(|j| i + 2 + j) else { break };
            take(from + i, &line[i + 2..j], false);
            at = j + 2;
        }
        from += line.len();
    }
    out
}

/// A text with its links as they read: `[[模块/名字]]` → 名字, `[[目标|字]]` → 字 (excerpts, previews).
pub fn shown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for f in found_in(text, false) {
        let start = f.span.0 - 2 - usize::from(text[..f.span.0 - 2].ends_with('!'));
        let Some(end) = shut(&text[f.span.0..]).map(|j| f.span.0 + j + 2) else { continue };
        if start < last {
            continue;
        }
        out.push_str(&text[last..start]);
        out.push_str(&f.alias.clone().unwrap_or_else(|| target_of(&f.target).1));
        last = end;
    }
    out.push_str(&text[last..]);
    out
}

// ---------- names → things ----------

/// A thing a link names, as the page draws it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Thing {
    pub module: &'static str,
    pub id: i64,
    /// An article's title, a note's opening words, a work's name.
    pub title: String,
    /// 作者 / 导演 / 平台 · 状态.
    pub meta: Option<String>,
    /// Local `YYYY-MM-DD HH:MM` (notes: written; articles: last edited).
    pub date: Option<String>,
    /// A note's whole text (a set-in note's card).
    pub text: Option<String>,
    /// A locked article (only its title shows).
    pub locked: bool,
    /// What a link to it is written as.
    pub target: String,
    #[serde(skip)]
    updated: String,
}

/// Everything linkable, loaded once: names → ids.
pub struct Names {
    things: Vec<Thing>,
    /// (module, lowercase name) → index, first added wins.
    by_name: HashMap<(&'static str, String), usize>,
    /// (module, id) → index.
    by_id: HashMap<Ref, usize>,
    /// What the links written down are to (None: gone).
    bound: HashMap<(Ref, String), Option<Ref>>,
}

/// A thing: module, id.
pub type Ref = (&'static str, i64);

/// The columns of `links` that say what a link is to, by module.
const TO: [(&str, &str); 5] = [("articles", "to_article"), ("notes", "to_note"), ("books", "to_book"), ("films", "to_film"), ("games", "to_game")];

fn from_col(module: &str) -> &'static str {
    if module == "notes" { "from_note" } else { "from_article" }
}
/// A target as `links` keeps it.
fn key_of(target: &str) -> String {
    target.trim().to_lowercase()
}
/// A module's key as this file has it (from the page).
fn known(module: &str) -> Option<&'static str> {
    KINDS.iter().find(|(k, _)| *k == module).map(|(k, _)| *k)
}

/// Every link written down.
fn bound(conn: &Connection) -> Result<HashMap<(Ref, String), Option<Ref>>, String> {
    let mut st = conn.prepare("SELECT from_note, from_article, target, to_article, to_note, to_book, to_film, to_game FROM links").map_err(err)?;
    let rows = st
        .query_map([], |r| {
            let from: Ref = match r.get::<_, Option<i64>>(0)? {
                Some(id) => ("notes", id),
                None => ("articles", r.get(1)?),
            };
            let mut to = None;
            for (i, (module, _)) in TO.iter().enumerate() {
                to = to.or(r.get::<_, Option<i64>>(3 + i)?.map(|id| (*module, id)));
            }
            Ok(((from, r.get::<_, String>(2)?), to))
        })
        .map_err(err)?;
    rows.collect::<Result<_, _>>().map_err(err)
}

const GAME_STATUS: [(&str, &str); 3] = [("todo", "想玩"), ("doing", "在玩"), ("done", "通关")];

impl Names {
    pub fn load(conn: &Connection) -> Result<Self, String> {
        let mut things: Vec<Thing> = Vec::new();
        let mut by_name = HashMap::new();
        let mut put = |things: &mut Vec<Thing>, names: &[String], t: Thing| {
            for n in names {
                by_name.entry((t.module, n.to_lowercase())).or_insert(things.len());
            }
            things.push(t);
        };
        let thing = |module, id, title: String, meta, date, text, locked, target, updated| Thing { module, id, title, meta, date, text, locked, target, updated };
        // articles not in the trash (the first one with a title wins, as articles.rs `names`)
        let mut st = conn
            .prepare("SELECT id, title, sealed IS NOT NULL, strftime('%Y-%m-%d %H:%M', updated_at, 'localtime'), updated_at FROM articles WHERE trashed_at IS NULL ORDER BY created_at, id")
            .map_err(err)?;
        let rows: Vec<(i64, String, bool, String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        for (id, title, locked, date, updated) in rows {
            let t = thing("articles", id, title.clone(), None, Some(date), None, locked, written("articles", &title), updated);
            put(&mut things, &[title], t);
        }
        // notes: by minute, second and millisecond (local); the first one written owns a shared minute / second
        let mut st = conn
            .prepare(
                "SELECT id, content, strftime('%Y-%m-%d %H:%M', created_at, 'localtime'), strftime('%Y-%m-%d %H:%M:%S', created_at, 'localtime'),
                        strftime('%Y-%m-%d %H:%M:%f', created_at, 'localtime'), created_at FROM notes ORDER BY created_at, id",
            )
            .map_err(err)?;
        let rows: Vec<(i64, String, String, String, String, String)> =
            st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        let mut minutes: HashMap<&str, usize> = HashMap::new();
        let mut seconds: HashMap<&str, usize> = HashMap::new();
        for (_, _, m, s, _, _) in &rows {
            *minutes.entry(m.as_str()).or_default() += 1;
            *seconds.entry(s.as_str()).or_default() += 1;
        }
        for (id, content, m, s, ms, created) in &rows {
            let stamp = if minutes[m.as_str()] == 1 { m } else if seconds[s.as_str()] == 1 { s } else { ms };
            let t = thing("notes", *id, notes::excerpt(content), None, Some(m.clone()), Some(content.clone()), false, written("notes", stamp), created.clone());
            put(&mut things, &[m.clone(), s.clone(), ms.clone()], t);
        }
        // works
        for (module, sql) in [
            ("books", "SELECT id, title, author, updated_at FROM books ORDER BY id"),
            ("films", "SELECT id, title, director, updated_at FROM films ORDER BY id"),
            ("games", "SELECT g.id, g.title, trim(coalesce(k.name, '') || ' · ' || g.status, ' ·'), g.updated_at FROM games g LEFT JOIN kinds k ON k.id = g.platform_id ORDER BY g.id"),
        ] {
            let mut st = conn.prepare(sql).map_err(err)?;
            let rows: Vec<(i64, String, Option<String>, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
            for (id, title, meta, updated) in rows {
                let meta = match module {
                    "games" => meta.map(|m| GAME_STATUS.iter().fold(m, |m, (a, b)| if m.ends_with(a) { format!("{}{b}", &m[..m.len() - a.len()]) } else { m })),
                    _ => meta.filter(|m| !m.trim().is_empty()),
                };
                let t = thing(module, id, title.clone(), meta, None, None, false, written(module, &title), updated);
                put(&mut things, &[title], t);
            }
        }
        let by_id = things.iter().enumerate().map(|(i, t)| ((t.module, t.id), i)).collect();
        Ok(Self { things, by_name, by_id, bound: bound(conn)? })
    }

    /// The thing that has a target's name.
    pub fn resolve(&self, target: &str) -> Option<&Thing> {
        let (module, name) = target_of(target);
        let key = |n: &str| self.by_name.get(&(module, n.trim().to_lowercase())).map(|&i| &self.things[i]);
        key(&name).or_else(|| {
            // an article's #小标题 / /小标题
            (module == "articles").then(|| name.rsplit_once('#').and_then(|(a, _)| key(a)).or_else(|| name.rsplit_once('/').and_then(|(a, _)| key(a)))).flatten()
        })
    }

    /// The thing a link in `from`'s text is to: the one written down, as long as it is here under that name.
    pub fn linked(&self, from: Ref, target: &str) -> Option<&Thing> {
        match self.bound.get(&(from, key_of(target))) {
            Some(to) => to.and_then(|(m, id)| self.of(m, id)).filter(|t| match t.module {
                "notes" => true, // its time stays
                "articles" => articles::names(&target_of(target).1, &t.title),
                _ => t.title.trim().to_lowercase() == key_of(&target_of(target).1),
            }),
            None => self.resolve(target),
        }
    }

    fn of(&self, module: &str, id: i64) -> Option<&Thing> {
        self.by_id.get(&(known(module)?, id)).map(|&i| &self.things[i])
    }
}

/// A link a page draws: its target, and the note or article whose text it is in (None: a text not saved yet).
#[derive(Debug, Clone, Deserialize)]
pub struct Ask {
    pub target: String,
    #[serde(default)]
    pub from: Option<(String, i64)>,
}

/// Each link → the thing it is to (None: 找不到).
pub fn lookup(conn: &Connection, asks: &[Ask]) -> Result<Vec<Option<Thing>>, String> {
    let names = Names::load(conn)?;
    Ok(asks
        .iter()
        .map(|a| match a.from.as_ref().and_then(|(m, id)| Some((known(m)?, *id))) {
            Some(from) => names.linked(from, &a.target),
            None => names.resolve(&a.target),
        })
        .map(|t| t.cloned())
        .collect())
}

/// A thing (module, id) as a link draws it.
pub fn thing(conn: &Connection, module: &str, id: i64) -> Result<Option<Thing>, String> {
    Ok(Names::load(conn)?.of(module, id).cloned())
}

// ---------- what each link is to (`links`) ----------

/// A thing picked from the list for a target (two may have the name; the one it was to before may be gone).
#[derive(Debug, Clone, Deserialize)]
pub struct Pick {
    pub target: String,
    pub module: String,
    pub id: i64,
}

fn put(conn: &Connection, from: Ref, key: &str, to: Option<Ref>) -> Result<(), String> {
    let col = from_col(from.0);
    conn.execute(&format!("DELETE FROM links WHERE {col} = ?1 AND target = ?2"), params![from.1, key]).map_err(err)?;
    let id = |module: &str| to.filter(|t| t.0 == module).map(|t| t.1);
    conn.execute(
        &format!("INSERT INTO links ({col}, target, to_article, to_note, to_book, to_film, to_game) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"),
        params![from.1, key, id("articles"), id("notes"), id("books"), id("films"), id("games")],
    )
    .map_err(err)?;
    Ok(())
}

/// The targets in a text, once each, as written.
fn targets_of(from: Ref, text: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    found_in(text, from.0 == "articles").into_iter().map(|f| f.target).filter(|t| seen.insert(key_of(t))).collect()
}

/// `from`'s text was saved: what its new links are to, and those no longer in it forgotten.
pub fn wrote(conn: &Connection, from: Ref, text: &str, picks: &[Pick]) -> Result<(), String> {
    let mut st = conn.prepare_cached(&format!("SELECT target FROM links WHERE {} = ?1", from_col(from.0))).map_err(err)?;
    let had: HashSet<String> = st.query_map([from.1], |r| r.get(0)).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
    let targets = targets_of(from, text);
    let now: HashSet<String> = targets.iter().map(|t| key_of(t)).collect();
    for key in had.difference(&now) {
        conn.execute(&format!("DELETE FROM links WHERE {} = ?1 AND target = ?2", from_col(from.0)), params![from.1, key]).map_err(err)?;
    }
    let pick = |t: &str| picks.iter().rev().find(|p| key_of(&p.target) == key_of(t) && p.module == target_of(t).0);
    let new: Vec<&String> = targets.iter().filter(|t| !had.contains(&key_of(t)) || pick(t).is_some()).collect();
    if new.is_empty() {
        return Ok(());
    }
    let names = Names::load(conn)?;
    for t in new {
        let picked = pick(t).and_then(|p| names.of(&p.module, p.id));
        if let Some(to) = picked.or_else(|| names.linked(from, t)) {
            put(conn, from, &key_of(t), Some((to.module, to.id)))?;
        }
    }
    Ok(())
}

/// `from`'s links are kept no longer (an article that gets locked).
pub fn forget(conn: &Connection, from: Ref) -> Result<(), String> {
    conn.execute(&format!("DELETE FROM links WHERE {} = ?1", from_col(from.0)), [from.1]).map_err(err)?;
    Ok(())
}

/// The notes and readable articles with links in their texts (the trash too): who, text, last edited.
fn sources(conn: &Connection) -> Result<Vec<(Ref, String, String)>, String> {
    let mut out = vec![];
    for (module, sql) in [("notes", "SELECT id, content, updated_at FROM notes WHERE content LIKE '%[[%'"), ("articles", "SELECT id, content, updated_at FROM articles WHERE sealed IS NULL AND content LIKE '%[[%'")] {
        let mut st = conn.prepare(sql).map_err(err)?;
        for r in st.query_map([], |r| Ok(((module, r.get(0)?), r.get(1)?, r.get(2)?))).map_err(err)? {
            out.push(r.map_err(err)?);
        }
    }
    Ok(out)
}

/// Before things go (deleted, or to the trash): the links that were to them only by name are written down as theirs.
pub fn before_gone(conn: &Connection, going: &[Ref]) -> Result<(), String> {
    let names = Names::load(conn)?;
    let going: HashSet<Ref> = going.iter().copied().filter(|t| names.by_id.contains_key(t)).collect();
    if going.is_empty() {
        return Ok(());
    }
    for (from, text, _) in sources(conn)? {
        for t in targets_of(from, &text) {
            if names.bound.contains_key(&(from, key_of(&t))) {
                continue;
            }
            if let Some(to) = names.resolve(&t).map(|x| (x.module, x.id)).filter(|to| going.contains(to)) {
                put(conn, from, &key_of(&t), Some(to))?;
            }
        }
    }
    Ok(())
}

fn created(conn: &Connection, (module, id): Ref) -> Result<String, String> {
    conn.query_row(&format!("SELECT created_at FROM {module} WHERE id = ?1"), [id], |r| r.get(0)).map_err(err)
}

/// Links whose things were never written down (from before `links`; an article unlocked): what has the name now, if it was
/// there when the text was last edited; else it was about something that is gone.
fn guess(conn: &Connection, names: &Names, from: Ref, text: &str, edited: &str) -> Result<(), String> {
    for t in targets_of(from, text) {
        let to = names.resolve(&t).map(|x| (x.module, x.id));
        let to = match to {
            Some(to) if created(conn, to)?.as_str() <= edited => Some(to),
            _ => None,
        };
        put(conn, from, &key_of(&t), to)?;
    }
    Ok(())
}

/// The database just got the table: every link gets its thing (db.rs, in the upgrade's transaction).
pub fn backfill(conn: &Connection) -> Result<(), String> {
    let from = sources(conn)?;
    if from.is_empty() {
        return Ok(());
    }
    let names = Names::load(conn)?;
    from.iter().try_for_each(|(from, text, edited)| guess(conn, &names, *from, text, edited))
}

/// An article is readable again.
pub fn unlocked(conn: &Connection, id: i64, text: &str) -> Result<(), String> {
    let edited: String = conn.query_row("SELECT updated_at FROM articles WHERE id = ?1", [id], |r| r.get(0)).map_err(err)?;
    guess(conn, &Names::load(conn)?, ("articles", id), text, &edited)
}

// ---------- data files ----------

/// A link that isn't what its name says: the createdAt of the thing it is to (in the module its target says), or none: gone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LinkRecord {
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

pub fn check_records(links: &[LinkRecord]) -> Result<(), String> {
    let mut seen = HashSet::new();
    if links.iter().any(|l| l.target.trim().is_empty() || !seen.insert(key_of(&l.target))) {
        return Err("柚子链接的记录不对".into());
    }
    Ok(())
}

/// The links to say in a data file, by note or article.
pub fn exported(conn: &Connection) -> Result<HashMap<Ref, Vec<LinkRecord>>, String> {
    let names = Names::load(conn)?;
    let mut out: HashMap<Ref, Vec<LinkRecord>> = HashMap::new();
    for (from, text, _) in sources(conn)? {
        for t in targets_of(from, &text) {
            let Some(to) = names.bound.get(&(from, key_of(&t))) else { continue };
            if to.is_some() && names.resolve(&t).map(|x| (x.module, x.id)) == *to {
                continue;
            }
            let to = to.map(|to| created(conn, to)).transpose()?;
            out.entry(from).or_default().push(LinkRecord { target: key_of(&t), to });
        }
    }
    Ok(out)
}

/// What the links here are to before a data file replaces things: (whose module, its createdAt, target) → the thing's
/// createdAt (None: gone).
pub struct Before(HashMap<(&'static str, String, String), Option<String>>);
pub fn before_import(conn: &Connection) -> Result<Before, String> {
    let mut out = HashMap::new();
    for ((from, key), to) in bound(conn)? {
        out.insert((from.0, created(conn, from)?, key), to.map(|to| created(conn, to)).transpose()?);
    }
    Ok(Before(out))
}

/// The thing of a target's module added at `at` (works may share a moment: the one with the name first).
fn at(conn: &Connection, target: &str, at: &str) -> Result<Option<Ref>, String> {
    use rusqlite::OptionalExtension;
    let (module, name) = target_of(target);
    let name_first = if module == "notes" { "id" } else { "lower(trim(title)) <> ?2, id" };
    let sql = format!("SELECT id FROM {module} WHERE created_at = ?1 AND ?2 = ?2 ORDER BY {name_first} LIMIT 1");
    Ok(conn.query_row(&sql, params![at, name.to_lowercase()], |r| r.get(0)).optional().map_err(err)?.map(|id| (module, id)))
}

/// A data file replaced the modules `replaced`: every link gets its thing again. Theirs: as `told` ((module, createdAt) →
/// its `links`), else by name (`None`: a file from before `links`, see `guess`); the others': as they were.
pub fn imported(conn: &Connection, before: &Before, replaced: &[&str], told: Option<&HashMap<(&'static str, String), Vec<LinkRecord>>>) -> Result<(), String> {
    conn.execute("DELETE FROM links", []).map_err(err)?;
    let names = Names::load(conn)?;
    for (from, text, edited) in sources(conn)? {
        let stamp = created(conn, from)?;
        if !replaced.contains(&from.0) {
            for t in targets_of(from, &text) {
                if let Some(to) = before.0.get(&(from.0, stamp.clone(), key_of(&t))) {
                    let to = to.as_deref().map(|s| at(conn, &t, s)).transpose()?.flatten();
                    put(conn, from, &key_of(&t), to)?;
                }
            }
            continue;
        }
        let Some(told) = told else {
            guess(conn, &names, from, &text, &edited)?;
            continue;
        };
        let said = told.get(&(from.0, stamp)).map(Vec::as_slice).unwrap_or_default();
        for t in targets_of(from, &text) {
            match said.iter().find(|l| key_of(&l.target) == key_of(&t)) {
                Some(LinkRecord { to: None, .. }) => put(conn, from, &key_of(&t), None)?,
                // (its module isn't here yet, only this one was taken in: by name)
                Some(LinkRecord { to: Some(s), .. }) => {
                    if let Some(to) = at(conn, &t, s)? {
                        put(conn, from, &key_of(&t), Some(to))?;
                    }
                }
                None => {
                    if let Some(x) = names.resolve(&t) {
                        put(conn, from, &key_of(&t), Some((x.module, x.id)))?;
                    }
                }
            }
        }
    }
    Ok(())
}

// ---------- 柚子链接 (backlinks) ----------

/// An article or note linking to a thing.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Backlink {
    pub module: &'static str,
    pub id: i64,
    /// An article's title, a note's opening words.
    pub title: String,
    /// Local `YYYY-MM-DD` (articles: last edited; notes: written).
    pub date: String,
}

/// Who links to what: (module, id) → the articles and notes linking to it, newest first.
pub struct Index(HashMap<(&'static str, i64), Vec<(String, Backlink)>>);

impl Index {
    pub fn build(conn: &Connection) -> Result<Self, String> {
        let names = Names::load(conn)?;
        let mut map: HashMap<(&'static str, i64), Vec<(String, Backlink)>> = HashMap::new();
        let mut add = |from: Backlink, sort: String, text: &str, markdown: bool| {
            let mut seen = HashSet::new();
            for f in found_in(text, markdown) {
                let Some(t) = names.linked((from.module, from.id), &f.target) else { continue };
                if (t.module, t.id) == (from.module, from.id) || !seen.insert((t.module, t.id)) {
                    continue;
                }
                map.entry((t.module, t.id)).or_default().push((sort.clone(), from.clone()));
            }
        };
        let mut st = conn
            .prepare("SELECT id, title, content, strftime('%Y-%m-%d', updated_at, 'localtime'), updated_at FROM articles WHERE sealed IS NULL AND trashed_at IS NULL")
            .map_err(err)?;
        let rows: Vec<(i64, String, String, String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        for (id, title, content, date, at) in rows {
            add(Backlink { module: "articles", id, title, date }, at, &content, true);
        }
        let mut st = conn.prepare("SELECT id, content, strftime('%Y-%m-%d', created_at, 'localtime'), created_at FROM notes WHERE content LIKE '%[[%'").map_err(err)?;
        let rows: Vec<(i64, String, String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        for (id, content, date, at) in rows {
            add(Backlink { module: "notes", id, title: notes::excerpt(&content), date }, at, &content, false);
        }
        // a note quoting another (念念不忘's 引用)
        let mut st = conn
            .prepare("SELECT r.ref_id, n.id, n.content, strftime('%Y-%m-%d', n.created_at, 'localtime'), n.created_at FROM note_refs r JOIN notes n ON n.id = r.note_id")
            .map_err(err)?;
        let rows: Vec<(i64, i64, String, String, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).map_err(err)?.collect::<Result<_, _>>().map_err(err)?;
        for (to, id, content, date, at) in rows {
            let v = map.entry(("notes", to)).or_default();
            if !v.iter().any(|(_, b)| b.module == "notes" && b.id == id) {
                v.push((at, Backlink { module: "notes", id, title: notes::excerpt(&content), date }));
            }
        }
        for v in map.values_mut() {
            v.sort_by(|a, b| b.0.cmp(&a.0));
        }
        Ok(Self(map))
    }

    pub fn of(&self, module: &str, id: i64) -> Vec<Backlink> {
        KINDS
            .iter()
            .find(|(k, _)| *k == module)
            .and_then(|(k, _)| self.0.get(&(*k, id)))
            .map(|v| v.iter().map(|(_, b)| b.clone()).collect())
            .unwrap_or_default()
    }
}

pub fn backlinks(conn: &Connection, module: &str, id: i64) -> Result<Vec<Backlink>, String> {
    Ok(Index::build(conn)?.of(module, id))
}

// ---------- [[ : what to offer ----------

/// Up to `limit` things for what's typed after `[[` (all kinds mixed, best match first: the name is it, starts with
/// it, has it; then a note's text or a work's 作者 / 导演 has it; ties: latest first). Nothing typed: the latest.
/// `hidden` modules are left out, and so is `except` (the article or note being written).
pub fn suggest(conn: &Connection, q: &str, hidden: &[String], except: Option<(&str, i64)>, limit: usize) -> Result<Vec<Thing>, String> {
    let names = Names::load(conn)?;
    let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
    let mut hits: Vec<(u8, &Thing)> = names
        .things
        .iter()
        .filter(|t| !hidden.iter().any(|h| h == t.module))
        .filter(|t| except.is_none_or(|(m, id)| !(t.module == m && t.id == id)))
        .filter_map(|t| {
            if words.is_empty() {
                return Some((0, t));
            }
            let name = t.title.to_lowercase();
            let all = |s: &str| words.iter().all(|w| s.contains(w.as_str()));
            let rank = if name == words.join(" ") {
                0
            } else if name.starts_with(&words[0]) && all(&name) {
                1
            } else if all(&name) {
                2
            } else if all(&format!("{} {} {}", name, t.meta.as_deref().unwrap_or("").to_lowercase(), t.text.as_deref().map(notes::excerpt).unwrap_or_default().to_lowercase())) {
                3
            } else {
                return None;
            };
            Some((rank, t))
        })
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.updated.cmp(&a.1.updated)));
    Ok(hits.into_iter().take(limit).map(|(_, t)| t.clone()).collect())
}

// ---------- renaming a work ----------

/// After the book / film / game `id` named `old` became `new`: the links to it in notes and readable articles are
/// rewritten (those of another one with the same name stay).
pub fn follow_rename(conn: &Connection, module: &'static str, id: i64, old: &str, new: &str) -> Result<usize, String> {
    let (old, new) = (old.trim(), new.trim());
    if old == new {
        return Ok(0);
    }
    let names = Names::load(conn)?; // (it has its new name already)
    let mut n = 0;
    for (from, text, _) in sources(conn)? {
        let its = |target: &str| match names.bound.get(&(from, key_of(target))) {
            Some(to) => *to == Some((module, id)),
            // by name only: the old one's, when nothing else has it now
            None => target_of(target).0 == module && key_of(&target_of(target).1) == key_of(old) && names.resolve(target).is_none(),
        };
        let mut out = text.clone();
        let mut moved = HashSet::new();
        for f in found_in(&text, from.0 == "articles").into_iter().rev().filter(|f| its(&f.target)) {
            out.replace_range(f.span.0..f.span.1, &written(module, new));
            moved.insert(key_of(&f.target));
        }
        if moved.is_empty() {
            continue;
        }
        // its new target first: saving the text then finds it written down
        let key = key_of(&format!("{}/{new}", label(module)));
        if moved.contains(&key) || !names.bound.contains_key(&(from, key.clone())) {
            put(conn, from, &key, Some((module, id)))?;
        }
        match from.0 {
            "notes" => notes::rewrite(conn, from.1, &out)?,
            _ => articles::rewrite(conn, from.1, &out)?,
        }
        n += 1;
    }
    Ok(n)
}

// ---------- exports: a set-in note as a quote ----------

/// An article's text with each `![[念念不忘/…]]` line made a quote of that note (its text, then its time), for the
/// Markdown, PDF and Word exports. A note that's gone stays as written.
pub fn quote_embeds(conn: &Connection, article: i64, text: &str) -> Result<String, String> {
    let found: Vec<Found> = found_in(text, true).into_iter().filter(|f| f.embed && target_of(&f.target).0 == "notes").collect();
    if found.is_empty() {
        return Ok(text.to_string());
    }
    let names = Names::load(conn)?;
    let mut out = text.to_string();
    for f in found.into_iter().rev() {
        let Some(t) = names.linked(("articles", article), &f.target) else { continue };
        // the whole `![[…]]`, alone on its line
        let (a, b) = (f.span.0 - 3, shut(&text[f.span.0..]).map(|j| f.span.0 + j + 2).unwrap_or(f.span.1));
        let line_start = text[..a].rfind('\n').map_or(0, |i| i + 1);
        let line_end = text[b..].find('\n').map_or(text.len(), |i| b + i);
        if !text[line_start..a].trim().is_empty() || !text[b..line_end].trim().is_empty() {
            continue;
        }
        let mut q: Vec<String> = t.text.as_deref().unwrap_or("").lines().map(|l| if l.trim().is_empty() { ">".to_string() } else { format!("> {l}") }).collect();
        q.push(">".into());
        q.push(format!("> —— 念念不忘 · {}", t.date.as_deref().unwrap_or("")));
        out.replace_range(line_start..line_end, &q.join("\n"));
    }
    Ok(out)
}

// ---------- commands ----------

use crate::AppState;
use tauri::State;

// `async`: asked at every save and at every letter after `[[`, each reading all notes and articles — not on the main
// thread (articles.rs).
#[tauri::command]
pub async fn links_lookup(state: State<'_, AppState>, asks: Vec<Ask>) -> Result<Vec<Option<Thing>>, String> {
    state.with_db(|c| lookup(c, &asks))
}

#[tauri::command]
pub async fn links_suggest(state: State<'_, AppState>, q: String, hidden: Vec<String>, except: Option<(String, i64)>) -> Result<Vec<Thing>, String> {
    state.with_db(|c| suggest(c, &q, &hidden, except.as_ref().map(|(m, id)| (m.as_str(), *id)), 6))
}

#[tauri::command]
pub async fn links_backlinks(state: State<'_, AppState>, module: String, id: i64) -> Result<Vec<Backlink>, String> {
    state.with_db(|c| backlinks(c, &module, id))
}

/// A note's own target (書架 drags it into an article, 柚子链接 opens it).
#[tauri::command]
pub async fn links_thing(state: State<'_, AppState>, module: String, id: i64) -> Result<Option<Thing>, String> {
    state.with_db(|c| thing(c, &module, id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::tests::memory_db;
    use crate::modules::{books, films, games};
    use serde_json::json;

    fn note(c: &Connection, text: &str) -> notes::Note {
        notes::create(c, serde_json::from_value(json!({"content": text})).unwrap()).unwrap()
    }
    fn article(c: &Connection, text: &str) -> i64 {
        articles::create(c, serde_json::from_value(json!({"content": text})).unwrap()).unwrap().id
    }

    #[test]
    fn parsing() {
        let f = found_in("读 [[摸鱼读读/夜航西飞]] 和 ![[念念不忘/2026-11-02 21:14]]，[[A\\|B|那篇]] `[[不算]]` [[ ]]", true);
        assert_eq!(f.iter().map(|x| (x.embed, x.target.as_str(), x.alias.as_deref())).collect::<Vec<_>>(), [(false, "摸鱼读读/夜航西飞", None), (true, "念念不忘/2026-11-02 21:14", None), (false, "A|B", Some("那篇"))]);
        assert_eq!(found_in("`[[算]]`", false).len(), 1); // a note has no code
        let f = found_in("\\[[不算]] \\\\[[甲\\\\|字]] \\![[乙]] \\[[[丙]] \\`[[丁]]`", true);
        assert_eq!(f.iter().map(|x| (x.embed, x.target.as_str(), x.alias.as_deref())).collect::<Vec<_>>(), [(false, "甲\\", Some("字")), (false, "乙", None), (false, "丙", None), (false, "丁", None)]);
        assert_eq!(found_in("\\[[算]]", false).len(), 1);
        // one left open takes nothing of the next line; a name holds no bare `]`; none in a formula
        for markdown in [true, false] {
            let f = found_in("[[草稿\n[[目标]]", markdown);
            assert_eq!(f.iter().map(|x| (x.target.as_str(), x.span)).collect::<Vec<_>>(), [("目标", (11, 17))], "{markdown}");
        }
        assert!(found_in("[[a]b]] $[[c]]$\n$$\n[[d]]\n$$", true).is_empty());
        assert_eq!(target_of("玩物有志/风之旅人"), ("games", "风之旅人".into()));
        assert_eq!(target_of("关于慢慢来"), ("articles", "关于慢慢来".into()));
        assert_eq!(target_of("见字如面/关于慢慢来"), ("articles", "关于慢慢来".into()));
        assert_eq!(written("books", "A|B [x]"), "摸鱼读读/A\\|B \\[x\\]");
        assert_eq!(shown("读 [[摸鱼读读/夜航西飞]]，见 ![[念念不忘/2026-11-02 21:14]] 和 [[关于慢慢来|那篇]]"), "读 夜航西飞，见 2026-11-02 21:14 和 那篇");
        let s = "x [[摸鱼读读/旧|别名]] y";
        let f = &found_in(s, false)[0];
        assert_eq!(&s[f.span.0..f.span.1], "摸鱼读读/旧");
    }

    #[test]
    fn resolve_backlinks_and_suggest() {
        let c = memory_db();
        let book = books::create(&c, serde_json::from_value(json!({"title": "夜航西飞", "author": "柏瑞尔·马卡姆"})).unwrap()).unwrap();
        let film = films::create(&c, serde_json::from_value(json!({"title": "夜航西飞", "director": "某人"})).unwrap()).unwrap();
        let game = games::create(&c, serde_json::from_value(json!({"title": "风之旅人", "status": "done"})).unwrap()).unwrap();
        let n1 = note(&c, "地铁上读 [[摸鱼读读/夜航西飞]]：「如果必须离开一个地方」 #读书/摘抄");
        let names = Names::load(&c).unwrap();
        let stamp = names.of("notes", n1.id).unwrap().target.clone();
        assert!(stamp.starts_with("念念不忘/") && stamp.len() == "念念不忘/".len() + 16, "{stamp}");
        let a = article(&c, &format!("# 读《夜航西飞》\n\n![[{stamp}]]\n\n和 [[玩物有志/风之旅人|那段沙漠]] 有点像，[[好奇看看/夜航西飞]]。\n\n```\n[[摸鱼读读/不算]]\n```"));
        let b = article(&c, "# 十月读了什么\n\n见 [[读《夜航西飞》#读到一半]]");
        let n2 = note(&c, "把 [[读《夜航西飞》]] 写完了");

        let names = Names::load(&c).unwrap();
        assert_eq!(names.resolve("摸鱼读读/夜航西飞").map(|t| t.id), Some(book.id));
        assert_eq!(names.resolve("好奇看看/夜航西飞").map(|t| t.id), Some(film.id));
        assert_eq!(names.resolve(&stamp).map(|t| t.id), Some(n1.id));
        assert!(names.resolve("摸鱼读读/没有").is_none());
        assert_eq!(names.resolve("玩物有志/风之旅人").and_then(|t| t.meta.clone()).as_deref(), Some("通关"));

        let ix = Index::build(&c).unwrap();
        let ids = |m: &str, id: i64| ix.of(m, id).iter().map(|b| (b.module, b.id)).collect::<HashSet<_>>();
        assert_eq!(ids("books", book.id), HashSet::from([("notes", n1.id)]));
        assert_eq!(ids("notes", n1.id), HashSet::from([("articles", a)]));
        assert_eq!(ids("games", game.id), HashSet::from([("articles", a)]));
        assert_eq!(ids("articles", a), HashSet::from([("articles", b), ("notes", n2.id)]));
        assert_eq!(ids("films", film.id), HashSet::from([("articles", a)]));

        let s = suggest(&c, "夜航", &[], None, 6).unwrap();
        assert_eq!(s[..2].iter().map(|t| t.module).collect::<HashSet<_>>(), HashSet::from(["books", "films"])); // the name starts with it
        assert!(s.iter().any(|t| t.module == "articles" && t.id == a) && s.iter().any(|t| t.module == "notes" && t.id == n2.id));
        assert!(suggest(&c, "夜航", &["books".to_string()], None, 6).unwrap().iter().all(|t| t.module != "books"));
        assert!(suggest(&c, "", &[], Some(("articles", a)), 6).unwrap().iter().all(|t| !(t.module == "articles" && t.id == a)));
        assert!(suggest(&c, "柏瑞尔", &[], None, 6).unwrap().iter().any(|t| t.id == book.id && t.module == "books")); // by 作者

        // the export quotes a set-in note
        let text = articles::get(&c, a, None).unwrap().content;
        let q = quote_embeds(&c, a, &text).unwrap();
        assert!(q.contains("> 地铁上读 [[摸鱼读读/夜航西飞]]") && q.contains("> —— 念念不忘 · "), "{q}");
    }

    #[test]
    fn renaming_a_work_follows_it() {
        let c = memory_db();
        let g = games::create(&c, serde_json::from_value(json!({"title": "风之旅人"})).unwrap()).unwrap();
        let n = note(&c, "玩 [[玩物有志/风之旅人]] 和 [[玩物有志/风之旅人|那段]]");
        let a = article(&c, "# 冬天\n\n![[玩物有志/风之旅人]] 和 `[[玩物有志/风之旅人]]`");
        games::update(&c, g.id, serde_json::from_value(json!({"title": "Journey"})).unwrap()).unwrap();
        assert_eq!(notes::get(&c, n.id).unwrap().content, "玩 [[玩物有志/Journey]] 和 [[玩物有志/Journey|那段]]");
        assert_eq!(articles::get(&c, a, None).unwrap().content, "# 冬天\n\n![[玩物有志/Journey]] 和 `[[玩物有志/风之旅人]]`");
        // another of the same name: only the links to the one renamed follow
        let g2 = games::create(&c, serde_json::from_value(json!({"title": "Journey"})).unwrap()).unwrap();
        games::update(&c, g2.id, serde_json::from_value(json!({"title": "Journey 2"})).unwrap()).unwrap();
        assert!(notes::get(&c, n.id).unwrap().content.contains("[[玩物有志/Journey]]"));
        let g3 = games::create(&c, serde_json::from_value(json!({"title": "Journey"})).unwrap()).unwrap();
        games::update(&c, g.id, serde_json::from_value(json!({"title": "风之旅人"})).unwrap()).unwrap();
        assert_eq!(notes::get(&c, n.id).unwrap().content, "玩 [[玩物有志/风之旅人]] 和 [[玩物有志/风之旅人|那段]]");
        assert_eq!(to(&c, ("notes", n.id), "玩物有志/风之旅人"), Some(("games", g.id)));
        assert!(backlinks(&c, "games", g3.id).unwrap().is_empty());
        // books and films as games
        let b = books::create(&c, serde_json::from_value(json!({"title": "三体"})).unwrap()).unwrap();
        let f = films::create(&c, serde_json::from_value(json!({"title": "三体"})).unwrap()).unwrap();
        let both = note(&c, "看完 [[摸鱼读读/三体]] 再看 [[好奇看看/三体]]");
        books::update(&c, b.id, serde_json::from_value(json!({"title": "三体 I"})).unwrap()).unwrap();
        films::update(&c, f.id, serde_json::from_value(json!({"title": "三体（剧）"})).unwrap()).unwrap();
        assert_eq!(notes::get(&c, both.id).unwrap().content, "看完 [[摸鱼读读/三体 I]] 再看 [[好奇看看/三体（剧）]]");
    }

    #[test]
    fn notes_in_the_same_minute_get_seconds() {
        let c = memory_db();
        let a = note(&c, "一");
        let b = note(&c, "二");
        c.execute("UPDATE notes SET created_at = '2026-11-02T13:14:05.000Z' WHERE id = ?1", [a.id]).unwrap();
        c.execute("UPDATE notes SET created_at = '2026-11-02T13:14:40.000Z' WHERE id = ?1", [b.id]).unwrap();
        let names = Names::load(&c).unwrap();
        let (ta, tb) = (names.of("notes", a.id).unwrap().target.clone(), names.of("notes", b.id).unwrap().target.clone());
        assert!(ta.ends_with(":05") && tb.ends_with(":40"), "{ta} {tb}");
        // the minute alone: the first one written
        let minute = &ta[..ta.len() - 3];
        assert_eq!(names.resolve(minute).map(|t| t.id), Some(a.id));
    }

    /// What a link in a saved text is to.
    fn to(c: &Connection, from: (&str, i64), target: &str) -> Option<(&'static str, i64)> {
        lookup(c, &[Ask { target: target.into(), from: Some((from.0.into(), from.1)) }]).unwrap().remove(0).map(|t| (t.module, t.id))
    }
    fn edit(c: &Connection, id: i64, text: &str) {
        notes::update(c, id, serde_json::from_value(json!({"content": text})).unwrap()).unwrap();
    }
    fn write(c: &Connection, id: i64, text: &str) {
        articles::update(c, id, serde_json::from_value(json!({"content": text})).unwrap(), None).unwrap();
    }
    fn rows(c: &Connection) -> i64 {
        c.query_row("SELECT count(*) FROM links", [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_new_one_of_the_same_name_takes_no_links_over() {
        let c = memory_db();
        let old = article(&c, "# 测试");
        let n = note(&c, "[[测试|那篇]] 和 [[测试#一]]");
        let a = article(&c, "# 别的\n\n[[测试]]");
        assert_eq!(backlinks(&c, "articles", old).unwrap().len(), 2);
        // in the trash: gone, whatever comes; back from it: its own again
        articles::trash(&c, old).unwrap();
        let new = article(&c, "# 测试");
        for from in [("notes", n.id), ("articles", a)] {
            assert_eq!(to(&c, from, "测试"), None);
        }
        assert!(backlinks(&c, "articles", new).unwrap().is_empty());
        articles::restore(&c, old).unwrap();
        assert_eq!(to(&c, ("notes", n.id), "测试#一"), Some(("articles", old)));
        assert_eq!(backlinks(&c, "articles", old).unwrap().len(), 2);
        assert!(backlinks(&c, "articles", new).unwrap().is_empty());
        // called something else: gone; its name again: back
        write(&c, old, "# 旧的");
        assert_eq!(to(&c, ("articles", a), "测试"), None);
        write(&c, old, "# 测试");
        assert_eq!(to(&c, ("articles", a), "测试"), Some(("articles", old)));
        // deleted for good, and the text of what links to it saved again
        articles::trash(&c, old).unwrap();
        articles::delete(&c, old).unwrap();
        edit(&c, n.id, "[[测试|那篇]] 和 [[测试#一]]。");
        write(&c, a, "# 别的\n\n还是 [[测试]]");
        assert_eq!((to(&c, ("notes", n.id), "测试"), to(&c, ("articles", a), "测试")), (None, None));
        // ids are used again (SQLite gives the last one's to the next)
        articles::trash(&c, new).unwrap();
        articles::delete(&c, new).unwrap();
        let third = article(&c, "# 测试");
        assert!(backlinks(&c, "articles", third).unwrap().is_empty());
        // taken out, saved, written again: the one there now
        write(&c, a, "# 别的");
        write(&c, a, "# 别的\n\n[[测试]]");
        assert_eq!(to(&c, ("articles", a), "测试"), Some(("articles", third)));
        // or picked from the list
        notes::update(&c, n.id, serde_json::from_value(json!({"content": "[[测试|那篇]] 和 [[测试#一]]。", "picked": [{"target": "测试", "module": "articles", "id": third}]})).unwrap()).unwrap();
        assert_eq!((to(&c, ("notes", n.id), "测试"), to(&c, ("notes", n.id), "测试#一")), (Some(("articles", third)), None));
        // nothing of a deleted note stays
        let before = rows(&c);
        notes::delete(&c, n.id).unwrap();
        assert_eq!(rows(&c), before - 2);
    }

    #[test]
    fn works_and_notes_that_go_take_their_links_with_them() {
        let c = memory_db();
        for module in ["books", "films", "games"] {
            let add = || match module {
                "books" => books::create(&c, serde_json::from_value(json!({"title": "同名"})).unwrap()).unwrap().id,
                "films" => films::create(&c, serde_json::from_value(json!({"title": "同名"})).unwrap()).unwrap().id,
                _ => games::create(&c, serde_json::from_value(json!({"title": "同名"})).unwrap()).unwrap().id,
            };
            let target = written(module, "同名");
            let early = note(&c, &format!("先写 [[{target}]]")); // nothing has the name yet
            let id = add();
            let n = note(&c, &format!("[[{target}]]"));
            assert_eq!(to(&c, ("notes", early.id), &target), Some((known(module).unwrap(), id)));
            match module {
                "books" => books::delete(&c, id),
                "films" => films::delete(&c, id),
                _ => games::delete(&c, id),
            }
            .unwrap();
            let again = add();
            assert_eq!((to(&c, ("notes", n.id), &target), to(&c, ("notes", early.id), &target)), (None, None), "{module}");
            assert!(backlinks(&c, module, again).unwrap().is_empty());
        }
        // a note, written in the same minute as another
        let (x, y) = (note(&c, "甲"), note(&c, "乙"));
        c.execute("UPDATE notes SET created_at = '2026-11-02T13:14:05.000Z' WHERE id = ?1", [x.id]).unwrap();
        c.execute("UPDATE notes SET created_at = '2026-11-02T13:15:05.000Z' WHERE id = ?1", [y.id]).unwrap();
        let target = Names::load(&c).unwrap().of("notes", x.id).unwrap().target.clone();
        let a = article(&c, &format!("# 放\n\n![[{target}]]"));
        notes::delete(&c, x.id).unwrap();
        c.execute("UPDATE notes SET created_at = '2026-11-02T13:14:09.000Z' WHERE id = ?1", [y.id]).unwrap();
        assert_eq!(to(&c, ("articles", a), &target), None);
        assert!(quote_embeds(&c, a, &articles::get(&c, a, None).unwrap().content).unwrap().contains("![[念念不忘/"));
    }

    #[test]
    fn undo_brings_the_links_back() {
        use crate::undo::{record, redo, undo, History};
        let c = memory_db();
        let old = article(&c, "# 测试");
        let n = note(&c, "[[测试]]");
        let mut h = History::default();
        let mut step = |f: &dyn Fn(&Connection) -> Result<(), String>| {
            let (_, set) = record(&c, |c| f(c)).unwrap();
            h.push(crate::backup::Store::Pomelo, "", set.unwrap());
        };
        step(&|c| articles::trash(c, old));
        step(&|c| articles::delete(c, old));
        step(&|c| articles::create(c, serde_json::from_value(json!({"content": "# 测试"})).unwrap()).map(|_| ()));
        assert_eq!(to(&c, ("notes", n.id), "测试"), None);
        for _ in 0..3 {
            undo(&c, &mut h).unwrap();
        }
        assert_eq!(to(&c, ("notes", n.id), "测试"), Some(("articles", old)));
        for _ in 0..3 {
            redo(&c, &mut h).unwrap();
        }
        assert_eq!(to(&c, ("notes", n.id), "测试"), None);
    }

    #[test]
    fn links_from_before_the_table() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA foreign_keys = ON").unwrap();
        crate::db::migrate_with(&mut c, &crate::db::MIGRATIONS[..43], None).unwrap();
        c.execute_batch(
            "INSERT INTO notes (id, content, created_at, updated_at) VALUES
               (1, '[[测试|一]] [[常在]]', '2026-11-02T01:00:00.000Z', '2026-11-21T01:00:00.000Z'),
               (2, '[[测试]] [[没有过]]', '2026-12-31T09:00:00.000Z', '2026-12-31T09:00:00.000Z');
             INSERT INTO articles (id, title, content, created_at, updated_at) VALUES
               (5, '常在', '# 常在', '2026-10-01T00:00:00.000Z', '2026-12-30T00:00:00.000Z'),
               (6, '测试', '# 测试', '2026-12-31T08:32:30.000Z', '2026-12-31T08:32:30.000Z');",
        )
        .unwrap();
        crate::db::migrate_with(&mut c, crate::db::MIGRATIONS, None).unwrap();
        assert_eq!(to(&c, ("notes", 1), "测试"), None); // written before the one that has the name now
        assert_eq!(to(&c, ("notes", 1), "常在"), Some(("articles", 5)));
        assert_eq!(to(&c, ("notes", 2), "测试"), Some(("articles", 6)));
        assert_eq!(backlinks(&c, "articles", 6).unwrap().iter().map(|b| b.id).collect::<Vec<_>>(), [2]);
        assert_eq!(notes::get(&c, 1).unwrap().content, "[[测试|一]] [[常在]]");
    }

    #[test]
    fn a_locked_article_keeps_none() {
        let c = memory_db();
        let key = crate::modules::vault::test_key();
        let old = article(&c, "# 测试");
        let a = article(&c, "# 锁\n\n[[测试]]");
        articles::set_locked(&c, a, true, &key).unwrap();
        assert_eq!(rows(&c), 0);
        articles::set_locked(&c, a, false, &key).unwrap();
        assert_eq!((rows(&c), to(&c, ("articles", a), "测试")), (1, Some(("articles", old))));
    }

    #[test]
    fn data_files_say_the_links_their_names_dont() {
        let mut c = memory_db();
        let old = article(&c, "# 测试");
        let n = note(&c, "[[测试]] [[摸鱼读读/三体]] [[常在]]");
        let stay = article(&c, "# 常在");
        edit(&c, n.id, "[[测试]] [[摸鱼读读/三体]] [[常在]] ");
        books::create(&c, serde_json::from_value(json!({"title": "三体"})).unwrap()).unwrap();
        let second = books::create(&c, serde_json::from_value(json!({"title": "三体"})).unwrap()).unwrap().id;
        for (i, t) in ["2026-01-01", "2026-01-02"].iter().enumerate() {
            c.execute("UPDATE books SET created_at = ?1 || 'T00:00:00.000Z' WHERE id = ?2", params![t, second - 1 + i as i64]).unwrap();
        }
        notes::update(&c, n.id, serde_json::from_value(json!({"content": "[[测试]] [[摸鱼读读/三体]] [[常在]]", "picked": [{"target": "摸鱼读读/三体", "module": "books", "id": second}]})).unwrap()).unwrap();
        articles::trash(&c, old).unwrap();
        articles::delete(&c, old).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        article(&c, "# 测试");
        let want = |c: &Connection| {
            let id: i64 = c.query_row("SELECT id FROM notes", [], |r| r.get(0)).unwrap();
            let created = |t: Option<Ref>| t.map(|t| created(c, t).unwrap());
            ["测试", "摸鱼读读/三体", "常在"].map(|t| created(to(c, ("notes", id), t)))
        };
        let had = want(&c);
        assert_eq!((had[0].clone(), had[1].as_deref()), (None, Some("2026-01-02T00:00:00.000Z")));
        assert_eq!(had[2], Some(created(&c, ("articles", stay)).unwrap()));
        let (text, _) = crate::transfer::export(&mut c).unwrap();
        let file: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(file["modules"]["notes"]["notes"][0]["links"], json!([{"target": "测试"}, {"target": "摸鱼读读/三体", "to": "2026-01-02T00:00:00.000Z"}]));
        // all of it, somewhere else
        let dir = crate::db::tests::temp_dir("links-transfer");
        let mut d = memory_db();
        crate::transfer::apply(&mut d, &text, true, &dir).unwrap();
        assert_eq!(want(&d), had);
        assert_eq!(crate::transfer::export(&mut d).unwrap().0.replace(char::is_whitespace, "").len(), text.replace(char::is_whitespace, "").len());
        // only one module of it: the links of what stays are to the same things
        for keep in ["books", "articles", "notes"] {
            let mut one = file.clone();
            let whole = one["modules"].as_object().unwrap().clone();
            one["modules"] = json!({ keep: whole[keep] });
            crate::transfer::apply(&mut d, &one.to_string(), true, &dir).unwrap();
            assert_eq!(want(&d), had, "{keep}");
        }
        // a file from before: by name, but for what came after the text
        let mut v50 = file.clone();
        v50["formatVersion"] = json!(50);
        v50["modules"]["notes"]["notes"][0].as_object_mut().unwrap().remove("links");
        crate::transfer::apply(&mut d, &v50.to_string(), true, &dir).unwrap();
        assert_eq!(want(&d)[0], None);
    }
}
