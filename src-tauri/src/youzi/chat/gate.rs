//! 查知识库 while a reply is written: I may take a source out of the 知识库, or turn its 「发给云端」 off, in the middle of it.
//! What the reply may read is looked up again before each tool runs and before what it found goes to the model: after the
//! tool, and again when the round's results are sent (another tool of the round may have waited on me). What a source
//! gone meanwhile gave isn't sent (nor kept with the reply, which the next question brings along); what was sent in an
//! earlier round can't be taken back.

use super::*;
use skills::toolbox::Editable;
use std::ops::Range;

/// What the model gets instead.
pub(super) const WITHHELD: &str = "没给你：这次读的来源里，有的刚刚移出了知识库，或不再发给云端模型。别再读它；要查别的就重新查。";
/// The same of a tool that changed a file: the change is in.
pub(super) const WITHHELD_WRITE: &str = "改动已经放进去了，不用再做。结果没给你：这个文件的来源刚刚移出了知识库，或不再发给云端模型，别再读它。";
const LABEL: &str = "知识库 · 没给（来源关了）";

pub(super) fn withheld(text: &str) -> data::Answer {
    data::Answer { module: None, label: LABEL.into(), state: "blocked", text: text.into(), records: vec![] }
}

/// A result of this round that may hold something of the 知识库.
struct Given {
    call: String,
    wrote: bool,
    /// Its images among those waiting to be sent.
    images: Range<usize>,
    /// A source closed after it, before the round's results were sent.
    gone: bool,
}

pub(super) struct Kb {
    pub(super) scope: Option<knowledge::Scope>,
    session: i64,
    cloud: bool,
    /// Gone from `scope` since the reply began: the sources, and the files of theirs a toolbox could change.
    shut: Vec<knowledge::Source>,
    shut_files: Vec<String>,
    given: Vec<Given>,
}

impl Kb {
    pub(super) fn new(scope: Option<knowledge::Scope>, session: i64, cloud: bool) -> Kb {
        Kb { scope, session, cloud, shut: vec![], shut_files: vec![], given: vec![] }
    }

    /// Takes out of the scope (and of `editable`) what may no longer be read; whether anything was. A database that can't
    /// be read: all of it.
    pub(super) fn check(&mut self, conn: &Connection, editable: &mut Vec<Editable>) -> bool {
        let Some(scope) = &mut self.scope else { return false };
        let now = knowledge::tool_scope(conn, self.session, self.cloud).ok().flatten().map(|s| s.ids()).unwrap_or_default();
        let (open, shut): (Vec<_>, Vec<_>) = std::mem::take(&mut scope.sources).into_iter().partition(|s| now.contains(&s.0.id));
        scope.sources = open;
        if shut.is_empty() {
            return false;
        }
        self.shut.extend(shut.into_iter().map(|s| s.0));
        self.given.iter_mut().for_each(|g| g.gone = true);
        let under = |s: &knowledge::Source, file: &str| s.path.as_deref().is_some_and(|p| std::path::Path::new(file).starts_with(p));
        editable.retain(|f| {
            let keep = !f.from.starts_with(skills::toolbox::FROM_KB) || scope.sources.iter().any(|s| under(&s.0, &f.path)) || !self.shut.iter().any(|s| under(s, &f.path));
            if !keep {
                self.shut_files.push(f.name.clone());
            }
            keep
        });
        if scope.sources.is_empty() {
            self.scope = None;
        }
        true
    }

    /// The citation is of a source gone since.
    pub(super) fn is_shut(&self, s: &cite::Source) -> bool {
        s.kb_source.is_some_and(|id| self.shut.iter().any(|x| x.id == id))
    }

    /// One of these sources is gone since (what a draft was made from).
    pub(super) fn any_shut(&self, sources: &[i64]) -> bool {
        self.shut.iter().any(|s| sources.contains(&s.id))
    }

    /// The file (as the model names it) was of a source gone since.
    pub(super) fn is_shut_file(&self, name: &str) -> bool {
        self.shut_files.iter().any(|f| f == name)
    }

    /// After a tool that may have read the 知识库 (`shut`: `check` just now; `images`: those waiting, from `first` on its
    /// own): its answer, or that it isn't given.
    pub(super) fn after(&mut self, call: &ToolCall, a: data::Answer, shut: bool, images: &mut Vec<Image>, first: usize) -> data::Answer {
        let wrote = a.state == "ok" && skills::enginekit::writes(&call.name);
        if shut {
            images.truncate(first);
            return withheld(if wrote { WITHHELD_WRITE } else { WITHHELD });
        }
        self.given.push(Given { call: call.id.clone(), wrote, images: first..images.len(), gone: false });
        a
    }

    /// The round's results about to be sent (after a last `check`): the calls whose results aren't given after all (a
    /// source closed since, whichever check saw it), and what the model gets instead; their images go.
    pub(super) fn withdrawn(&mut self, images: &mut Vec<Image>) -> Vec<(String, &'static str)> {
        let gone: Vec<Given> = std::mem::take(&mut self.given).into_iter().filter(|g| g.gone).collect();
        for g in gone.iter().rev() {
            images.drain(g.images.clone());
        }
        gone.into_iter().map(|g| (g.call, if g.wrote { WITHHELD_WRITE } else { WITHHELD })).collect()
    }

    /// A result kept with the reply before it was withdrawn: not kept.
    pub(super) fn forget(conn: &Connection, run_id: i64, call: &str, text: &str) -> Result<(), String> {
        conn.execute("UPDATE run_queries SET label = ?3, state = 'blocked', result = ?4, records = '[]' WHERE run_id = ?1 AND call_id = ?2", params![run_id, call, LABEL, text]).map(|_| ()).map_err(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;
    use serde_json::json;

    const SECRET: &str = "押金七天内退还";

    /// A reply on two folders: what a tool of `rounds` reads is one of them, and I close it in the middle.
    struct Closing {
        c: Connection,
        kb: Kb,
        editable: Vec<Editable>,
        run: i64,
        source: i64,
        images: Vec<Image>,
        rounds: std::collections::VecDeque<Vec<ToolCall>>,
        sent: Vec<Vec<Msg>>,
        ran: Vec<bool>,
    }

    impl Closing {
        fn check(&mut self) -> bool {
            self.kb.check(&self.c, &mut self.editable)
        }
    }

    impl Host for Closing {
        async fn stream(&mut self, messages: Vec<Msg>, _: Options) -> (Result<(), String>, Round) {
            self.sent.push(messages);
            (Ok(()), Round { calls: self.rounds.pop_front().unwrap_or_default(), content: "好".into(), ..Default::default() })
        }
        /// As AppHost's: checked, run, checked. (「关」 in a question: I close the source while it runs.)
        async fn lookup(&mut self, call: &ToolCall, _: i64) -> data::Answer {
            self.check();
            let first = self.images.len();
            let may = self.kb.scope.as_ref().is_some_and(|s| s.ids().contains(&self.source));
            self.ran.push(may);
            if call.arguments.contains("关") {
                knowledge::set_cloud(&self.c, self.source, false).unwrap();
            }
            if call.name == ask::TOOL {
                return data::Answer { module: None, label: "问了你".into(), state: "ok", text: "是".into(), records: vec![] };
            }
            if may {
                self.images.push(Image { media_type: "image/png".into(), data: SECRET.into() });
            }
            let a = data::Answer { module: None, label: "查知识库".into(), state: "ok", text: if may { SECRET.into() } else { "没有".into() }, records: vec![] };
            let shut = self.check();
            self.kb.after(call, a, shut, &mut self.images, first)
        }
        fn record(&self, position: usize, round: usize, call: &ToolCall, q: Query) {
            data::save_query(&self.c, self.run, position, round, call, &q).unwrap();
        }
        fn fold_usage(&self) {}
        fn take_images(&mut self) -> Vec<Image> {
            std::mem::take(&mut self.images)
        }
        fn withdraw(&mut self) -> Vec<(String, &'static str)> {
            self.check();
            let gone = self.kb.withdrawn(&mut self.images);
            gone.iter().for_each(|(call, text)| Kb::forget(&self.c, self.run, call, text).unwrap());
            gone
        }
    }

    /// 「发给云端」 turned off while a reply runs: before a tool, while it runs, while a later one of its round waits on me.
    #[test]
    fn a_source_closed_in_the_middle_of_a_reply_isnt_read_or_sent() {
        let call = |name: &str, q: &str| ToolCall { id: format!("c-{name}-{q}"), name: name.into(), arguments: json!({ "view": "search", "query": q, "questions": [{ "question": q, "kind": "judge" }] }).to_string() };
        let (kb, ask) = (|q: &str| call(knowledge::TOOL, q), |q: &str| call(ask::TOOL, q));
        // the rounds; whether each tool could read the source; how many times what it read was sent
        for (rounds, could, sent) in [
            (vec![vec![kb("押金")], vec![kb("再查")]], vec![true, true], 2),
            (vec![vec![ask("关")], vec![kb("押金")]], vec![true, false], 0),
            (vec![vec![kb("关")], vec![kb("再查")]], vec![true, false], 0),
            (vec![vec![kb("押金"), ask("关")], vec![kb("再查")]], vec![true, true, false], 0),
            // (seen by the check before the round's last tool, not by the one before sending)
            (vec![vec![kb("押金"), ask("关"), kb("再查")]], vec![true, true, false], 0),
            (vec![vec![kb("押金")], vec![kb("关")]], vec![true, true], 1),
        ] {
            let c = memory_db();
            let dir = crate::db::tests::temp_dir("gate");
            let folder = |name: &str| { let p = dir.join(name); std::fs::create_dir_all(&p).unwrap(); p };
            let lib = knowledge::create_library(&c, "生活").unwrap();
            let source = knowledge::add_folder(&c, lib, &folder("租房"), &dir.join("data")).unwrap();
            knowledge::add_folder(&c, lib, &folder("别的"), &dir.join("data")).unwrap();
            let b = begin_run(&c, Some(crate::youzi::talk::main_id(&c).unwrap()), "押金怎么退", "cloud:x", "X").unwrap();
            let file = |from: &str, folder: &str, name: &str| Editable { name: name.into(), path: std::fs::canonicalize(dir.join(folder)).unwrap().join(name).display().to_string(), from: from.into() };
            let editable = vec![file("附件", "租房", "附.md"), file("知识库 · 生活", "租房", "合同.md"), file("知识库 · 生活", "别的", "周报.md")];
            let scope = knowledge::tool_scope(&c, b.session_id, true).unwrap();
            let mut h = Closing { kb: Kb::new(scope, b.session_id, true), editable, run: b.run_id, source, images: vec![], rounds: rounds.into(), sent: vec![], ran: vec![], c };
            let tools: Vec<serde_json::Value> = [knowledge::tool(), json!({ "type": "function", "function": { "name": ask::TOOL, "parameters": { "type": "object", "properties": {} } } })].into();
            let messages = vec![Msg::new("user", "押金怎么退")];
            tauri::async_runtime::block_on(answer_with_lookups(&mut h, &tools, &[], &Default::default(), &Counter, &b.request, messages, 100_000, 100)).unwrap();
            assert_eq!(h.ran, could);
            let last = h.sent.last().unwrap();
            assert_eq!(last.iter().filter(|m| m.content.contains(SECRET)).count(), sent, "{last:?}");
            assert_eq!(last.iter().flat_map(|m| &m.images).count(), sent);
            // nor kept for the next question
            assert_eq!(h.c.query_row("SELECT count(*) FROM run_queries WHERE result LIKE ?1", [format!("%{SECRET}%")], |r| r.get::<_, i64>(0)).unwrap(), sent as i64);
            let closed = could.contains(&false) || sent == 1;
            let left: Vec<&str> = h.editable.iter().map(|e| e.name.as_str()).collect();
            assert_eq!((left, h.kb.is_shut_file("合同.md")), if closed { (vec!["附.md", "周报.md"], true) } else { (vec!["附.md", "合同.md", "周报.md"], false) });
            // its citation can't be read again by its number
            let mut cited = Sources::default();
            let of = |source: i64| Passage { artifact_id: 0, segment_ordinal: 0, label: "合同.md".into(), content: SECRET.into(), kb: Some(knowledge::KbRef { source, path: "合同.md".into(), library: "生活".into() }) };
            cited.knowledge(&of(source));
            assert_eq!(h.kb.is_shut(cite::numbered(&cited, r#"{"n":"[1]"}"#).unwrap()), closed);
        }
    }

    /// Taken out of the 知识库; and a tool that changed a file says the change is in.
    #[test]
    fn a_change_made_before_the_source_closed_is_still_said() {
        let c = memory_db();
        let dir = crate::db::tests::temp_dir("gate-write");
        let lib = knowledge::create_library(&c, "生活").unwrap();
        let source = knowledge::add_folder(&c, lib, &dir, &dir.join("data")).unwrap();
        let session = crate::youzi::talk::main_id(&c).unwrap();
        let mut kb = Kb::new(knowledge::tool_scope(&c, session, false).unwrap(), session, false);
        assert!(!kb.check(&c, &mut vec![]));
        knowledge::set_cloud(&c, source, false).unwrap();
        assert!(!kb.check(&c, &mut vec![])); // (a model on this Mac may)
        knowledge::remove_source(&c, source).unwrap();
        assert!(kb.check(&c, &mut vec![]) && kb.scope.is_none());
        let name = skills::enginekit::known().tools.iter().map(|t| t.1.name.clone()).find(|n| skills::enginekit::writes(n)).unwrap();
        let done = data::Answer { module: None, label: "改了".into(), state: "ok", text: SECRET.into(), records: vec![] };
        let call = ToolCall { id: "c".into(), name, arguments: "{}".into() };
        assert_eq!(kb.after(&call, done, true, &mut vec![], 0).text, WITHHELD_WRITE);
    }
}
