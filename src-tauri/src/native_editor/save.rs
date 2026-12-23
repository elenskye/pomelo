//! The document's persistence protocol. The gate belongs to the caller; the database and history
//! locks are released before asking the editor to do anything.
use super::{Editor, Frozen, Snap};
use crate::{AppState, modules::{articles::{self, Article, Patch}, common::err}, undo};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub(super) struct Who { id: i64, created_at: String }

#[derive(Clone)]
pub(super) struct Open {
    pub no: u64,
    who: Option<Who>,
    seed: String,
    base: String,
    saved_rev: u64,
    files: BTreeMap<String, i64>,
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
}

fn files(article: &Article) -> BTreeMap<String, i64> {
    article.attachments.iter().map(|f| (f.name.clone(), f.id)).collect()
}

fn current(c: &Connection, who: &Who) -> Result<Option<Article>, String> {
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
    pub fn new(no: u64, article: Option<&Article>, seed: String, rev: u64) -> Self {
        Self {
            no, who: article.map(|a| Who { id: a.id, created_at: a.created_at.clone() }),
            base: article.map(|a| a.content.clone()).unwrap_or_else(|| seed.clone()),
            seed, saved_rev: rev, files: article.map(files).unwrap_or_default(),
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

    fn accepted(&mut self, article: &Article, rev: u64) {
        self.who = Some(Who { id: article.id, created_at: article.created_at.clone() });
        self.base = article.content.clone();
        self.saved_rev = rev;
        self.files.extend(files(article));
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
            write(c, &snap.text, &self.files, theirs.as_ref()).map(Saved::Article)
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

    pub fn leave(&mut self, state: &AppState, editor: &impl Editor, events: &impl Events, thaw: bool) -> Outcome {
        let result = match editor.freeze(self.no) {
            Frozen::Snap(snap) => self.save(state, events, snap),
            Frozen::Composing => Outcome::Composing,
            Frozen::Gone => Outcome::Failed,
        };
        if result == Outcome::Ok {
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
        if self.who.is_none() || self.dropped { return Ok(()); }
        let theirs = self.article(state)?;
        if theirs.as_ref().is_some_and(|a| a.locked) { return Err("笔记已加密".into()); }
        if self.conflict.is_none() && theirs.as_ref().is_some_and(|a| a.content == self.base) {
            self.files.extend(files(theirs.as_ref().unwrap()));
            return Ok(());
        }
        let Some(snap) = editor.peek(self.no) else { return Ok(()); };
        if self.conflict.is_none() && (snap.rev == self.saved_rev || snap.text.replace("\r\n", "\n").replace('\r', "\n") == self.base) {
            if let Some(article) = &theirs {
                if editor.replace(self.no, snap.rev, &article.content) {
                    self.accepted(article, snap.rev + 1);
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
            let (ours, change) = undo::record(c, |c| write(c, &snap.text, &self.files, theirs.as_ref()))?;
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
