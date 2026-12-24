//! The document's persistence protocol. The gate belongs to the caller; the database and history
//! locks are released before asking the editor to do anything.
//! - Where the article is left (places.rs) is written when its text is in the database: the editor's revision is the one
//!   saved, and `updated_at` is that text's. Anything else (unsaved, given up, changed elsewhere) keeps the place there was.
//! - Attachments are named in the text, so in one open a name (attachments.rs `name_key`) means one file for good: `files` are
//!   the article's and all that were put in, those the text gave up too, for an undo may bring their links back. Another file
//!   of such a name gets the next free one, what changed elsewhere only fills in names there are none of; only another text
//!   (taken from elsewhere, its history with it) starts afresh. Cleaning up leaves them all alone (`hold`). A save sends the
//!   ids of the ones its text names; the editor is told where all of them are (`give`) whenever that changed.
//! - Putting files in (mod.rs `attach`): `look` and `put` are the short steps, under the gate and with the database;
//!   what is read, summed and written in between is under neither.
//! - An encrypted article's key is held as long as its text is in the editor, so what was written gets saved even if 芝麻开门
//!   shut a moment ago. When that shuts, `shut` saves the text and the editor forgets it at once: nothing being composed and no
//!   question holds that up (changed elsewhere: ours counts, theirs is a step back in the history). What the database wouldn't
//!   take is kept sealed (`Kept`) and is there again, unsaved, when the article is opened the next time.
use super::{places::Spot, Editor, Frozen, Snap};
use crate::{AppState, Eyed, modules::{articles::{self, Article, Patch}, attachments, common::err, vault::{self, Key}}, undo};
use attachments::{Coming, Names};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::{collections::{BTreeMap, HashSet}, path::{Path, PathBuf}};

#[derive(Clone, Debug)]
pub(super) struct Who { id: i64, created_at: String }
/// Written into an encrypted article and not saved when 芝麻开门 shut. Opened to be written in again it goes on from here
/// (one in the trash can't be saved: it stays kept). Its files are put in and known nowhere else: held like the open one's.
/// (each file's bytes' checksum too: a backup restored since, or a data file read in, may have given its number to another)
pub(super) struct Kept { who: Who, base: Vec<u8>, pub(super) text: Vec<u8>, files: BTreeMap<String, (i64, String)>, came: Vec<i64> }
impl Kept {
    pub fn is(&self, id: i64, created_at: &str) -> bool { id == self.who.id && created_at == self.who.created_at }
    pub fn of(&self, a: &Article) -> bool { a.trashed_at.is_none() && self.is(a.id, &a.created_at) }
    pub fn files(&self) -> impl Iterator<Item = i64> + '_ { self.files.values().map(|(id, _)| *id) }
}
/// In `Open::files`: the file a name stood for when the text was kept isn't here any more. The name stays its own: no other
/// file of that name, the article's either, is taken for it.
const LOST: i64 = 0;

#[derive(Clone)]
pub(super) struct Open {
    pub no: u64,
    pub(super) who: Option<Who>,
    /// An encrypted article's.
    key: Option<Key>,
    seed: String,
    base: String,
    /// The article's, as `base` is its text; "" for a new one.
    updated_at: String,
    saved_rev: u64,
    pub(super) files: BTreeMap<String, i64>,
    /// Those of them put in since it was saved (LOST too: the article may have another of that name): a text that names one is
    /// to be saved though no letter of it changed.
    came: Vec<i64>,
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
    /// 芝麻开门 is shut, and the encrypted article with it.
    fn shut(&self, open: u64);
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

/// A file on its way in, under the name it came with; `not`: those of these bytes that have them no longer (their copies were
/// changed; until `settle`, all that are to be looked at).
pub(super) struct Come { file: Coming, name: String, picture: bool, not: Vec<i64>, eyed: Option<Eyed> }
impl Come {
    pub fn new(file: Coming, name: &str, picture: bool) -> Self { Self { file, name: if picture { "" } else { name }.into(), picture, not: vec![], eyed: None } }
    /// The slow part, after `look` and before `put`.
    pub fn settle(&mut self, dir: &Path, had: &[(i64, PathBuf)]) -> Result<(), String> {
        self.file.settle(dir, had)?;
        if let Some(i) = self.not.iter().position(|id| self.file.had() == Some(*id)) { self.not.truncate(i); }
        Ok(())
    }
}
/// (which file it is about)
pub(super) fn told(name: &str, why: String) -> String { format!("{name}：{why}") }

fn files(article: &Article) -> BTreeMap<String, i64> {
    article.attachments.iter().map(|f| (f.name.clone(), f.id)).collect()
}
/// The article's files of names there are none of.
fn fill(known: &mut BTreeMap<String, i64>, article: &Article) {
    let had: HashSet<String> = known.keys().map(|n| attachments::name_key(n)).collect();
    known.extend(files(article).into_iter().filter(|(n, _)| !had.contains(&attachments::name_key(n))));
}

/// The article with its text. `key` is what opened it: 芝麻开门's if there was none, None for one that isn't encrypted.
pub(super) fn read(state: &AppState, c: &Connection, id: i64, key: &mut Option<Key>) -> Result<Article, String> {
    let a = articles::get(c, id, key.as_ref())?;
    if !a.locked { *key = None; }
    if a.open { return Ok(a); }
    *key = Some(state.vault_key().map_err(|_| "笔记已加密".to_string())?);
    articles::get(c, id, key.as_ref())
}
pub(super) fn current(state: &AppState, c: &Connection, who: &Who, key: &mut Option<Key>) -> Result<Option<Article>, String> {
    let stamp: Option<String> = c.query_row("SELECT created_at FROM articles WHERE id=?1", [who.id], |r| r.get(0)).optional().map_err(err)?;
    if stamp.as_ref() != Some(&who.created_at) { return Ok(None); }
    read(state, c, who.id, key).map(Some)
}

fn empty(text: &str) -> bool {
    text.lines().all(|line| {
        let hashes = line.bytes().take_while(|b| *b == b'#').count();
        line.trim().is_empty() || ((1..=6).contains(&hashes) && line[hashes..].bytes().all(|b| b == b' ' || b == b'\t'))
    })
}

fn patch(text: &str, known: &BTreeMap<String, i64>, article: Option<&Article>) -> Patch {
    let mut all = known.clone();
    if let Some(article) = article { fill(&mut all, article); }
    let names = Names::new(all.iter().map(|(name, id)| (name.as_str(), *id)));
    let named: HashSet<i64> = articles::names_in(text).iter().filter_map(|n| names.get(n)).filter(|id| *id != LOST).collect();
    Patch {
        content: Some(text.into()),
        attachments: Some(all.into_values().filter(|id| named.contains(id)).collect()),
        ..Default::default()
    }
}

fn write(c: &Connection, text: &str, known: &BTreeMap<String, i64>, article: Option<&Article>, key: Option<&Key>) -> Result<Article, String> {
    let p = patch(text, known, article);
    if let Some(article) = article {
        // (`update` leaves an article what its text still names: not what a lost one's name would lead to)
        let lost: HashSet<String> = known.iter().filter(|(_, id)| **id == LOST).map(|(name, _)| attachments::name_key(name)).collect();
        if !lost.is_empty() {
            let left: Vec<i64> = article.attachments.iter().filter(|f| !lost.contains(&attachments::name_key(&f.name))).map(|f| f.id).collect();
            attachments::set(c, attachments::Owner::Article, article.id, &left)?;
        }
        articles::update(c, article.id, p, key)
    } else {
        // (an encrypted one that is gone meanwhile comes back encrypted)
        let new = articles::create(c, p)?;
        match key { Some(key) => articles::set_locked(c, new.id, true, key), None => Ok(new) }
    }
}

impl Open {
    pub fn new(no: u64, article: Option<&Article>, key: Option<Key>, seed: String) -> Self {
        Self {
            no, who: article.map(|a| Who { id: a.id, created_at: a.created_at.clone() }), key,
            base: article.map(|a| a.content.clone()).unwrap_or_else(|| seed.clone()),
            updated_at: article.map(|a| a.updated_at.clone()).unwrap_or_default(),
            seed, saved_rev: 0, files: article.map(files).unwrap_or_default(), came: vec![], given: BTreeMap::new(),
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
            Some(who) => state.with_db(|c| current(state, c, who, &mut self.key.clone())),
            None => Ok(None),
        }
    }
    pub fn encrypted(&self) -> bool { self.key.is_some() }
    pub fn key(&self) -> Option<Key> { self.key.clone() }
    /// What it was given up with goes on, on top of what it was made of. (`key`: the article may be encrypted no longer.)
    pub fn resume(&mut self, state: &AppState, kept: &Kept, key: &Key) -> Result<String, String> {
        let (text, base) = (vault::unseal_article(key, &kept.text)?, vault::unseal_article(key, &kept.base)?);
        let files = state.with_db(|c| kept.files.iter().map(|(name, (id, sha))| Ok((name.clone(), attachments::same(c, *id, name, sha)?.unwrap_or(LOST), kept.came.contains(id)))).collect::<Result<Vec<_>, String>>())?;
        self.base = base;
        self.came = files.iter().filter(|(_, id, came)| *came || *id == LOST).map(|(_, id, _)| *id).collect();
        self.files.extend(files.into_iter().map(|(name, id, _)| (name, id)));
        Ok(text)
    }
    /// 芝麻开门 is shut: saved if it can be, for the editor is to forget it. What couldn't be is given back, and what was
    /// changed elsewhere too: which one counts is the user's to say, when it is open again. Nothing can be written once the
    /// last of it is taken.
    pub fn shut(&mut self, state: &AppState, editor: &impl Editor, events: &impl Events) -> Option<Kept> {
        let mut result = self.leave(state, editor, events, false);
        if result == Outcome::Composing {
            editor.abandon(self.no);
            result = editor.peek(self.no).map_or(Outcome::Failed, |snap| self.save(state, events, snap));
        }
        if result == Outcome::Ok { return None; }
        let snap = match editor.freeze(self.no) { Frozen::Snap(snap) => snap, _ => editor.peek(self.no)? };
        let (key, who) = (self.key.as_ref()?, self.who.clone()?);
        let files = self.files.iter().map(|(name, id)| (name.clone(), (*id, state.with_db(|c| attachments::sha_of(c, *id)).unwrap_or_default()))).collect();
        Some(Kept { who, base: vault::seal_article(key, &self.base), text: vault::seal_article(key, &snap.text), files, came: self.came.clone() })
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
        self.hold(state);
        let now = paths(state, &self.files);
        if now == self.given { return; }
        editor.files(self.no, &now);
        self.given = now;
    }
    /// The same for the text's own way to the editor, which takes them along.
    pub fn knows(&mut self, state: &AppState) -> Files {
        self.given = paths(state, &self.files);
        self.given.clone()
    }
    /// The editor has the text, as its revision `rev`.
    pub fn shown(&mut self, rev: u64) { self.saved_rev = rev; }

    /// The files cleaning up leaves alone.
    pub fn hold(&self, state: &AppState) { state.hold_files(self.files.values().copied().collect()); }

    /// The file a name stands for, and how it is written.
    fn holds(&self, name: &str) -> Option<(&String, i64)> {
        Names::new(self.files.iter().map(|(n, id)| (n.as_str(), (n, *id)))).get(name)
    }
    pub fn file(&self, name: &str) -> Option<i64> { self.holds(name).map(|(_, id)| id) }
    /// What it is to be called: its own name, or the first with a number that is free or has these very bytes already. A picture
    /// has none (EditorParts.tsx `named` calls a pasted one so); one there is will do.
    fn called(&self, c: &Connection, come: &mut Come) -> Result<(String, Option<i64>), String> {
        let same = |id: i64| !come.not.contains(&id) && attachments::sha_of(c, id).is_ok_and(|s| s == come.file.sha);
        if come.picture {
            if let Some((name, id)) = self.files.iter().find(|(_, id)| same(**id)) { return Ok((name.clone(), Some(*id))); }
            if come.name.is_empty() { come.name = c.query_row("SELECT strftime('截图 %Y-%m-%d %H.%M.%S.png', 'now', 'localtime')", [], |r| r.get(0)).map_err(err)?; }
        }
        let name = attachments::free_among(&come.name, |n| self.file(n).is_some_and(|id| !same(id)));
        Ok(self.holds(&name).map(|(n, id)| (n.clone(), Some(id))).unwrap_or((name, None)))
    }
    /// Where it may be already: each of these bytes here that it could be, in turn, then any of the name that is left for it.
    /// None of them is cleaned up as long as `come` is there.
    pub fn look(&self, state: &AppState, come: &mut Come) -> Result<Vec<(i64, PathBuf)>, String> {
        let dir = attachments::folder_of(&state.paths.root);
        state.with_db(|c| {
            let mut had = vec![];
            loop {
                let (name, id) = self.called(c, come)?;
                come.file.name = name;
                let Some(id) = id else { had.extend(come.file.copies(c, &dir, true)?); break };
                // (not on this Mac: this will be its copy)
                let Ok(path) = attachments::path_of(c, &dir, id) else { break };
                had.push((id, path));
                come.not.push(id);
            }
            come.eyed = Some(state.eye_files(had.iter().map(|(id, _)| *id).collect()));
            Ok(had)
        })
    }
    /// They are the article's now: what to write for them, and why not for some.
    pub fn put(&mut self, state: &AppState, come: Vec<Come>) -> (Vec<Attached>, Vec<String>) {
        let dir = attachments::folder_of(&state.paths.root);
        let (mut out, mut refused) = (vec![], vec![]);
        for mut one in come {
            let was = one.name.clone();
            let kept = state.with_db(|c| {
                // (asked again: something else may have come in meanwhile)
                let (name, id) = self.called(c, &mut one)?;
                // (let go of only when it is the article's)
                let (mut file, _eyed) = (one.file, one.eyed);
                let f = match id {
                    Some(id) if attachments::path_of(c, &dir, id).is_ok() => attachments::info(c, id)?,
                    Some(id) => file.register(c, &dir, Some(id))?,
                    None => {
                        if file.name != name { file.apart(c, &dir)?; }
                        file.name = name;
                        let into = file.missing(c, true)?;
                        file.register(c, &dir, into)?
                    }
                };
                if self.files.insert(f.name.clone(), f.id) != Some(f.id) { self.came.push(f.id); }
                self.hold(state);
                Ok(f)
            });
            match kept {
                Ok(f) => out.push(Attached { image: f.kind == "image", name: f.name }),
                Err(e) => refused.push(told(&was, e)),
            }
        }
        (out, refused)
    }
    fn accepted(&mut self, article: &Article, rev: u64) {
        self.who = Some(Who { id: article.id, created_at: article.created_at.clone() });
        self.base = article.content.clone();
        self.updated_at = article.updated_at.clone();
        self.saved_rev = rev;
        self.came.clear();
        fill(&mut self.files, article);
    }
    /// The text is the one the article has, and names nothing that was put in since.
    fn clean(&self, snap: &Snap) -> bool {
        if snap.rev != self.saved_rev && snap.text.replace("\r\n", "\n").replace('\r', "\n") != self.base { return false; }
        if self.came.is_empty() { return true; }
        let names = Names::new(self.files.iter().map(|(name, id)| (name.as_str(), *id)));
        !articles::names_in(&snap.text).iter().filter_map(|n| names.get(n)).any(|id| self.came.contains(&id))
    }
    /// Its text is another one now, from elsewhere, and what could be undone is gone.
    fn anew(&mut self, state: &AppState, editor: &impl Editor, article: &Article, rev: u64) {
        self.files.clear();
        self.accepted(article, rev);
        self.give(state, editor);
    }

    pub fn save(&mut self, state: &AppState, events: &impl Events, snap: Snap) -> Outcome {
        if self.dropped || self.read_only { return Outcome::Ok; }
        if self.conflict.is_some() {
            events.conflict(self.no);
            return Outcome::Conflict;
        }
        if self.clean(&snap) || (self.who.is_none() && (snap.text == self.seed || empty(&snap.text))) {
            self.saved_rev = snap.rev;
            return Outcome::Ok;
        }
        enum Saved { Article(Article), Conflict(Option<Article>) }
        let label = if self.who.is_some() { "修改笔记" } else { "新建笔记" };
        let mut key = self.key.clone();
        let result = state.with_undo_tx(label, |c| {
            let theirs = match &self.who {
                Some(who) => current(state, c, who, &mut key)?,
                None => None,
            };
            if self.who.is_some() && theirs.as_ref().is_none_or(|a| a.content != self.base) {
                return Ok(Saved::Conflict(theirs));
            }
            write(c, &snap.text, &self.files, theirs.as_ref(), key.as_ref()).map(Saved::Article)
        });
        self.key = key;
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
        let Some(snap) = editor.peek(self.no) else { return Outcome::Failed };
        let result = self.save(state, events, snap);
        if result == Outcome::Ok {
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
        let theirs = match &self.who { Some(who) => state.with_db(|c| current(state, c, who, &mut self.key))?, None => None };
        if theirs.as_ref().is_some_and(|a| a.content == self.base) {
            let theirs = theirs.as_ref().unwrap();
            fill(&mut self.files, theirs);
            self.updated_at = theirs.updated_at.clone();
            self.give(state, editor);
            return Ok(());
        }
        let Some(snap) = editor.peek(self.no) else { return Ok(()); };
        if self.clean(&snap) {
            if let Some(article) = &theirs {
                if editor.replace(self.no, snap.rev, &article.content) {
                    self.anew(state, editor, article, snap.rev + 1);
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
        let mut key = self.key.clone();
        let out = state.with_undo_steps(|c, steps| {
            let theirs = match &self.who { Some(who) => current(state, c, who, &mut key)?, None => None };
            if theirs.as_ref().map(|a| (&a.content, &a.created_at)) != expected.as_ref().map(|a| (&a.content, &a.created_at)) {
                return Ok(Resolved::Again(theirs));
            }
            let (ours, change) = undo::record(c, |c| write(c, &snap.text, &self.files, theirs.as_ref(), key.as_ref()))?;
            if let Some(change) = change { steps.push((if theirs.is_some() { "修改笔记" } else { "新建笔记" }.into(), change)); }
            if mine { return Ok(Resolved::Saved(ours)); }
            let (article, change) = undo::record(c, |c| {
                if let Some(theirs) = &theirs {
                    articles::update(c, ours.id, Patch { content: Some(theirs.content.clone()), ..Default::default() }, key.as_ref())?;
                    crate::modules::attachments::set(c, crate::modules::attachments::Owner::Article, ours.id, &theirs.attachments.iter().map(|a| a.id).collect::<Vec<_>>())?;
                    articles::get(c, ours.id, key.as_ref()).map(Some)
                } else {
                    articles::trash(c, ours.id)?;
                    Ok(None)
                }
            })?;
            if let Some(change) = change { steps.push(("修改笔记".into(), change)); }
            Ok(article.map_or(Resolved::Gone, Resolved::Saved))
        });
        self.key = key;
        let result = match out {
            Ok(Resolved::Again(theirs)) => { self.conflict = Some(theirs); "again" }
            Ok(Resolved::Saved(article)) => {
                if !mine && !editor.replace(self.no, snap.rev, &article.content) {
                    events.failed(self.no, "正文换回失败");
                    editor.thaw(self.no);
                    return "failed";
                }
                self.conflict = None;
                if mine {
                    self.accepted(&article, snap.rev);
                    self.give(state, editor);
                } else { self.anew(state, editor, &article, snap.rev + 1); }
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
