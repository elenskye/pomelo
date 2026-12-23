//! The document's persistence protocol. The gate belongs to the caller; the database and history
//! locks are released before asking the editor to do anything.
//! - Where the article is left (places.rs) is written when its text is in the database: the editor's revision is the one
//!   saved, and `updated_at` is that text's. Anything else (unsaved, given up, changed elsewhere) keeps the place there was.
//! - Attachments are named in the text, so a name means one file: `files` are those the saved text has, `added` those put in
//!   since, which another file of the same name (whatever its case: export writes them side by side) can't replace. A name the
//!   text gave up is free again; `past` still knows its file, for an undo that brings the link back (the copy and its row
//!   stay until the user cleans up, attachments.rs). A save sends the ids of the ones its text names; the editor is told where
//!   all of them are (`give`) whenever that changed.
//! - Putting files in (mod.rs `attach`): `look` and `put` are the short steps, under the gate and with the database;
//!   what is read, summed and written in between is under neither.
use super::{places::Spot, Editor, Frozen, Snap};
use crate::{AppState, modules::{articles::{self, Article, Patch}, attachments, common::err}, undo};
use attachments::Coming;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::{collections::BTreeMap, path::PathBuf};

#[derive(Clone, Debug)]
pub(super) struct Who { id: i64, created_at: String }

#[derive(Clone)]
pub(super) struct Open {
    pub no: u64,
    pub(super) who: Option<Who>,
    seed: String,
    base: String,
    /// The article's, as `base` is its text; "" for a new one.
    updated_at: String,
    saved_rev: u64,
    files: BTreeMap<String, i64>,
    added: BTreeMap<String, i64>,
    past: BTreeMap<String, i64>,
    /// What the editor was told of them.
    given: Files,
    conflict: Option<Option<Article>>,
    dropped: bool,
    leaving: bool,
    read_only: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Outcome { Ok, Failed, Conflict, Composing }

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum Opened {
    Open { article: Option<Article> },
    Stuck { open: u64, id: Option<i64>, seed: String },
    Gone,
}

pub(super) trait Events {
    fn saved(&self, open: u64, article: &Article);
    fn failed(&self, open: u64, message: &str);
    fn conflict(&self, open: u64);
    fn gone(&self, open: u64);
    /// Something couldn't be added (its reason).
    fn refused(&self, open: u64, message: &str);
}

/// What the user put in: files (pasted, dropped), or a picture's bytes (PNG).
pub(super) enum What { Files(Vec<PathBuf>), Picture(Vec<u8>) }
/// What to write into the text for it.
#[derive(Debug, PartialEq, Serialize)]
pub(crate) struct Attached { pub name: String, pub image: bool }

/// Attachments by the name the text has, and where they are; None: not on this Mac.
pub(super) type Files = BTreeMap<String, Option<PathBuf>>;
fn paths(state: &AppState, files: &BTreeMap<String, i64>) -> Files {
    if files.is_empty() { return BTreeMap::new(); }
    let dir = attachments::folder_of(&state.paths.root);
    state.with_db(|c| Ok(files.iter().map(|(name, id)| (name.clone(), attachments::path_of(c, &dir, *id).ok())).collect())).unwrap_or_default()
}

pub(super) fn taken(name: &str) -> String { format!("已有同名的「{name}」") }
/// (which file it is about)
pub(super) fn told(name: &str, why: String) -> String { if why.starts_with("已有") { why } else { format!("{name}：{why}") } }

fn files(article: &Article) -> BTreeMap<String, i64> {
    article.attachments.iter().map(|f| (f.name.clone(), f.id)).collect()
}

pub(super) fn current(c: &Connection, who: &Who) -> Result<Option<Article>, String> {
    let stamp: Option<String> = c.query_row("SELECT created_at FROM articles WHERE id=?1", [who.id], |r| r.get(0)).optional().map_err(err)?;
    if stamp.as_ref() != Some(&who.created_at) { return Ok(None); }
    articles::get(c, who.id, None).map(Some)
}

fn empty(text: &str) -> bool {
    text.lines().all(|line| {
        let hashes = line.bytes().take_while(|b| *b == b'#').count();
        line.trim().is_empty() || ((1..=6).contains(&hashes) && line[hashes..].bytes().all(|b| b == b' ' || b == b'\t'))
    })
}

fn patch(text: &str, known: &BTreeMap<String, i64>, article: Option<&Article>) -> Patch {
    let mut all = known.clone();
    if let Some(article) = article { all.extend(files(article)); }
    let names = articles::names_in(text);
    Patch {
        content: Some(text.into()),
        attachments: Some(all.into_iter().filter(|(name, _)| names.contains(name)).map(|(_, id)| id).collect()),
        ..Default::default()
    }
}

fn write(c: &Connection, text: &str, known: &BTreeMap<String, i64>, article: Option<&Article>) -> Result<Article, String> {
    let p = patch(text, known, article);
    if let Some(article) = article {
        if article.locked { return Err("笔记已加密".into()); }
        articles::update(c, article.id, p, None)
    } else {
        articles::create(c, p)
    }
}

impl Open {
    pub fn new(no: u64, article: Option<&Article>, seed: String) -> Self {
        Self {
            no, who: article.map(|a| Who { id: a.id, created_at: a.created_at.clone() }),
            base: article.map(|a| a.content.clone()).unwrap_or_else(|| seed.clone()),
            updated_at: article.map(|a| a.updated_at.clone()).unwrap_or_default(),
            seed, saved_rev: 0, files: article.map(files).unwrap_or_default(), added: BTreeMap::new(), past: article.map(files).unwrap_or_default(), given: BTreeMap::new(),
            conflict: None, dropped: false, leaving: false, read_only: article.is_some_and(|a| a.trashed_at.is_some()),
        }
    }

    pub fn stuck(&self) -> Opened {
        Opened::Stuck { open: self.no, id: self.who.as_ref().map(|w| w.id), seed: self.seed.clone() }
    }
    /// Told once: the user may look at both before choosing; leaving asks again.
    pub fn conflicted(&self) -> bool { self.conflict.is_some() }
    pub fn report_conflict(&self, events: &impl Events) {
        if self.conflict.is_some() { events.conflict(self.no); }
    }
    pub fn article(&self, state: &AppState) -> Result<Option<Article>, String> {
        match &self.who {
            Some(who) => state.with_db(|c| current(c, who)),
            None => Ok(None),
        }
    }

    /// Where it is now, if that is in the text the database has.
    pub fn place(&self, state: &AppState, editor: &impl Editor) {
        let Some(who) = &self.who else { return };
        let Some((rev, spot)) = editor.spot(self.no) else { return };
        if rev != self.saved_rev { return; }
        state.places.write(who.id, &who.created_at, &Spot { updated_at: self.updated_at.clone(), ..spot });
    }

    /// Tells the editor where the article's files are, if that is news.
    pub fn give(&mut self, state: &AppState, editor: &impl Editor) {
        let now = paths(state, &self.past);
        if now == self.given { return; }
        editor.files(self.no, &now);
        self.given = now;
    }
    /// The same for the text's own way to the editor, which takes them along.
    pub fn knows(&mut self, state: &AppState) -> Files {
        self.given = paths(state, &self.past);
        self.given.clone()
    }
    /// The editor has the text, as its revision `rev`.
    pub fn shown(&mut self, rev: u64) { self.saved_rev = rev; }

    /// The file the text has under this name, and what it is called there.
    fn holds(&self, name: &str) -> Option<(&String, i64)> {
        let name = name.to_lowercase();
        self.added.iter().chain(&self.files).find(|(n, _)| n.to_lowercase() == name).map(|(n, id)| (n, *id))
    }
    /// May it come in, and where is it already? A picture gets its name here (as EditorParts.tsx `named` calls a pasted one),
    /// or is the one the text has. Then, whether the text has it: that copy has to do.
    pub fn look(&self, state: &AppState, file: &mut Coming, picture: bool) -> Result<(Vec<(i64, PathBuf)>, bool), String> {
        let dir = attachments::folder_of(&state.paths.root);
        state.with_db(|c| {
            if picture { file.name = self.called(c, file)?; }
            let Some((name, id)) = self.holds(&file.name) else { return Ok((file.copies(c, &dir, true)?, false)) };
            if attachments::sha_of(c, id)? != file.sha { return Err(taken(name)); }
            let had: Vec<_> = attachments::path_of(c, &dir, id).map(|p| (id, p)).into_iter().collect();
            let has = !had.is_empty();
            Ok((had, has))
        })
    }
    fn called(&self, c: &Connection, file: &Coming) -> Result<String, String> {
        for (name, id) in self.added.iter().chain(&self.files) {
            if attachments::sha_of(c, *id)? == file.sha { return Ok(name.clone()); }
        }
        let now = c.query_row("SELECT strftime('截图 %Y-%m-%d %H.%M.%S.png', 'now', 'localtime')", [], |r| r.get::<_, String>(0)).map_err(err)?;
        Ok(attachments::free_among(&now, |n| self.holds(n).is_some()))
    }
    /// They are the article's now: what to write for them, and why not for some.
    pub fn put(&mut self, state: &AppState, come: Vec<(Coming, bool)>) -> (Vec<Attached>, Vec<String>) {
        let dir = attachments::folder_of(&state.paths.root);
        let (mut out, mut refused) = (vec![], vec![]);
        for (mut file, picture) in come {
            let was = file.name.clone();
            let kept = state.with_db(|c| {
                // (looked at again: something else may have come in meanwhile)
                if picture { file.name = self.called(c, &file)?; }
                let Some((name, id)) = self.holds(&file.name) else {
                    let into = file.missing(c, true)?;
                    return file.register(c, &dir, into);
                };
                if attachments::sha_of(c, id)? != file.sha { return Err(taken(name)); }
                if attachments::path_of(c, &dir, id).is_ok() { attachments::info(c, id) } else { file.register(c, &dir, Some(id)) }
            });
            match kept {
                Ok(f) => {
                    self.added.insert(f.name.clone(), f.id);
                    self.past.insert(f.name.clone(), f.id);
                    out.push(Attached { image: f.kind == "image", name: f.name });
                }
                Err(e) => refused.push(told(&was, e)),
            }
        }
        (out, refused)
    }
    pub fn file(&self, name: &str) -> Option<i64> { self.past.get(name).copied() }
    /// What was put in is in the text that was just saved, or was taken out of it again.
    fn settled(&mut self) { self.added.clear(); }

    fn accepted(&mut self, article: &Article, rev: u64) {
        self.who = Some(Who { id: article.id, created_at: article.created_at.clone() });
        self.base = article.content.clone();
        self.updated_at = article.updated_at.clone();
        self.saved_rev = rev;
        self.has(article);
    }
    fn has(&mut self, article: &Article) {
        self.files = files(article);
        self.past.extend(self.files.clone());
    }

    pub fn save(&mut self, state: &AppState, events: &impl Events, snap: Snap) -> Outcome {
        if self.dropped || self.read_only { return Outcome::Ok; }
        if self.conflict.is_some() {
            events.conflict(self.no);
            return Outcome::Conflict;
        }
        if snap.rev == self.saved_rev || snap.text.replace("\r\n", "\n").replace('\r', "\n") == self.base || (self.who.is_none() && (snap.text == self.seed || empty(&snap.text))) {
            self.saved_rev = snap.rev;
            return Outcome::Ok;
        }
        enum Saved { Article(Article), Conflict(Option<Article>) }
        let label = if self.who.is_some() { "修改笔记" } else { "新建笔记" };
        let result = state.with_undo_tx(label, |c| {
            let theirs = match &self.who {
                Some(who) => current(c, who)?,
                None => None,
            };
            if theirs.as_ref().is_some_and(|a| a.locked) { return Err("笔记已加密".into()); }
            if self.who.is_some() && theirs.as_ref().is_none_or(|a| a.content != self.base) {
                return Ok(Saved::Conflict(theirs));
            }
            write(c, &snap.text, &self.past, theirs.as_ref()).map(Saved::Article)
        });
        match result {
            Ok(Saved::Article(article)) => {
                self.accepted(&article, snap.rev);
                events.saved(self.no, &article);
                Outcome::Ok
            }
            Ok(Saved::Conflict(theirs)) => {
                self.conflict = Some(theirs);
                events.conflict(self.no);
                Outcome::Conflict
            }
            Err(message) => {
                events.failed(self.no, &message);
                Outcome::Failed
            }
        }
    }

    /// Written down after a pause or when the keyboard goes elsewhere, and where it is with it.
    pub fn due(&mut self, state: &AppState, editor: &impl Editor, events: &impl Events) -> Outcome {
        // (asked first: what comes in between is in the text, but not known to be)
        let settled = editor.waiting(self.no) == 0;
        let Some(snap) = editor.peek(self.no) else { return Outcome::Failed };
        let result = self.save(state, events, snap);
        if result == Outcome::Ok {
            if settled { self.settled(); }
            self.place(state, editor);
            self.give(state, editor);
        }
        result
    }

    pub fn leave(&mut self, state: &AppState, editor: &impl Editor, events: &impl Events, thaw: bool) -> Outcome {
        let result = match editor.freeze(self.no) {
            Frozen::Snap(snap) => self.save(state, events, snap),
            Frozen::Composing => Outcome::Composing,
            Frozen::Gone => Outcome::Failed,
        };
        if result == Outcome::Ok {
            self.settled();
            self.place(state, editor);
            if thaw && !self.leaving { editor.thaw(self.no); }
            else { self.leaving = true; }
        } else {
            self.leaving = false;
            editor.thaw(self.no);
        }
        result
    }

    pub fn stay(&mut self, editor: &impl Editor) {
        self.leaving = false;
        self.dropped = false;
        editor.thaw(self.no);
    }

    pub fn drop(&mut self, editor: &impl Editor) -> Result<(), String> {
        if self.conflict.is_some() { return Err("请先解决冲突".into()); }
        editor.abandon(self.no);
        self.dropped = true;
        self.leaving = true;
        Ok(())
    }

    pub fn refresh(&mut self, state: &AppState, editor: &impl Editor, events: &impl Events) -> Result<(), String> {
        if self.who.is_none() || self.dropped || self.conflict.is_some() { return Ok(()); }
        let theirs = self.article(state)?;
        if theirs.as_ref().is_some_and(|a| a.locked) { return Err("笔记已加密".into()); }
        if theirs.as_ref().is_some_and(|a| a.content == self.base) {
            let theirs = theirs.as_ref().unwrap();
            self.has(theirs);
            self.updated_at = theirs.updated_at.clone();
            self.give(state, editor);
            return Ok(());
        }
        let Some(snap) = editor.peek(self.no) else { return Ok(()); };
        if snap.rev == self.saved_rev || snap.text.replace("\r\n", "\n").replace('\r', "\n") == self.base {
            if let Some(article) = &theirs {
                if editor.replace(self.no, snap.rev, &article.content) {
                    self.accepted(article, snap.rev + 1);
                    self.give(state, editor);
                    return Ok(());
                }
            } else if let Frozen::Snap(frozen) = editor.freeze(self.no) {
                if frozen.rev == snap.rev {
                    self.dropped = true;
                    self.leaving = true;
                    events.gone(self.no);
                    return Ok(());
                }
                editor.thaw(self.no);
            }
        }
        self.conflict = Some(theirs);
        events.conflict(self.no);
        Ok(())
    }

    pub fn resolve(&mut self, state: &AppState, editor: &impl Editor, events: &impl Events, mine: bool) -> &'static str {
        let Some(expected) = self.conflict.as_ref() else { return "ok"; };
        let Frozen::Snap(snap) = editor.freeze(self.no) else { return "failed"; };
        enum Resolved { Again(Option<Article>), Saved(Article), Gone }
        let out = state.with_undo_steps(|c, steps| {
            let theirs = match &self.who { Some(who) => current(c, who)?, None => None };
            if theirs.as_ref().is_some_and(|a| a.locked) { return Err("笔记已加密".into()); }
            if theirs.as_ref().map(|a| (&a.content, &a.created_at)) != expected.as_ref().map(|a| (&a.content, &a.created_at)) {
                return Ok(Resolved::Again(theirs));
            }
            let (ours, change) = undo::record(c, |c| write(c, &snap.text, &self.past, theirs.as_ref()))?;
            if let Some(change) = change { steps.push((if theirs.is_some() { "修改笔记" } else { "新建笔记" }.into(), change)); }
            if mine { return Ok(Resolved::Saved(ours)); }
            let (article, change) = undo::record(c, |c| {
                if let Some(theirs) = &theirs {
                    articles::update(c, ours.id, Patch { content: Some(theirs.content.clone()), ..Default::default() }, None)?;
                    crate::modules::attachments::set(c, crate::modules::attachments::Owner::Article, ours.id, &theirs.attachments.iter().map(|a| a.id).collect::<Vec<_>>())?;
                    articles::get(c, ours.id, None).map(Some)
                } else {
                    articles::trash(c, ours.id)?;
                    Ok(None)
                }
            })?;
            if let Some(change) = change { steps.push(("修改笔记".into(), change)); }
            Ok(article.map_or(Resolved::Gone, Resolved::Saved))
        });
        let result = match out {
            Ok(Resolved::Again(theirs)) => { self.conflict = Some(theirs); "again" }
            Ok(Resolved::Saved(article)) => {
                if !mine && !editor.replace(self.no, snap.rev, &article.content) {
                    events.failed(self.no, "正文换回失败");
                    editor.thaw(self.no);
                    return "failed";
                }
                self.conflict = None;
                self.accepted(&article, snap.rev + u64::from(!mine));
                events.saved(self.no, &article);
                "ok"
            }
            Ok(Resolved::Gone) => { self.conflict = None; self.dropped = true; self.leaving = true; events.gone(self.no); "ok" }
            Err(message) => { events.failed(self.no, &message); "failed" }
        };
        if !self.dropped { editor.thaw(self.no); }
        result
    }
}
