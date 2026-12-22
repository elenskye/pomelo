//! Fitting a conversation into the model's context window:
//! - Earlier lookups in Pomelo: the results of the last `LOOKED_TURNS` replies that looked
//!   things up go with the question that led to them (clipped), once chat.rs has checked each one may
//!   still be read and sent to this model (`with_lookups`).
//! - A request = system (the composed instructions, the 记忆本) + the summaries of what came before the recent text
//!   (tidy.rs; the main conversation and 子对话) + the recent text + the new question. The question, instructions and
//!   summaries always go; history is added from the newest message back while it fits, leaving `reserve` tokens for
//!   the reply (the reply's cap is what is left). If even the question doesn't fit, the reply fails with a clear reason.
//! - Sizes are a conservative estimate (1 per CJK character, 1 per 3 others). The window is the
//!   cloud model's (a profile's 最大输入 within it); mock mode uses `MOCK_WINDOW`.

use super::chat;
use super::provider::{Msg, Target};
use super::Route;
use rusqlite::Connection;

/// Chat-template tokens per message and for the whole prompt.
pub const PER_MESSAGE: i64 = 8;
pub const PROMPT_OVERHEAD: i64 = 32;
/// The mock model's window: room for the whole chat tool set with all the engine tools (`tools::tests::the_chat_tool_set_fits_the_mock_window`,
/// on the built-in list: pdf, web, word, txt, excel = the installed `engine`'s, agent-engine 1.2.1) and for a packaged app on a
/// temporary data folder (at 48K a question with a table went without tools, 12-10).
pub const MOCK_WINDOW: i64 = 65536;

pub fn reserve(window: i64) -> i64 {
    (window / 4).clamp(1024, 8192)
}

/// What a request that thinks adds to its reply cap for the reasoning (a part of the window, at most
/// 8K): helpers sized for a short answer would otherwise spend it all on thinking.
pub fn think_room(window: i64) -> i64 {
    (window / 4).clamp(1024, 8192)
}

/// CJK and other full-width characters (one token each in the estimate).
pub fn is_wide(c: char) -> bool {
    matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

/// Conservative size of a text.
pub fn estimate(text: &str) -> i64 {
    engine_core::tool::estimate(text) as i64 + 1
}

// ---------- sizes ----------

/// Sizes the texts of a request (the estimate: no service here counts tokens).
pub struct Counter;

impl Counter {
    pub fn for_target(_: &Target) -> Counter {
        Counter
    }

    pub async fn count(&self, text: &str) -> i64 {
        estimate(text)
    }
}

/// A whole request: its messages and the prompt's overhead.
pub async fn size(counter: &Counter, messages: &[Msg]) -> i64 {
    let mut used = PROMPT_OVERHEAD;
    for m in messages {
        used += counter.count(&m.content).await + PER_MESSAGE;
    }
    used
}

/// The window a reply works in.
pub async fn window(route: &Route) -> i64 {
    route.window
}

// ---------- requests ----------

/// One message of a path, as far as the model is concerned.
pub struct Turn {
    pub id: i64,
    pub role: String,
    pub content: String,
    pub state: String,
    /// Replies: what they looked up in Pomelo.
    pub queries: Vec<super::data::Query>,
    /// Replies: what they asked me (ASK).
    pub asks: Vec<super::ask::Ask>,
    /// Replies: what the cards I clicked came to (DevJanitor's: agent.rs `in_history`; the file card's: work.rs `in_history`).
    pub cards: String,
}

/// Replies whose lookups follow-up questions still get, and how much of each result.
pub const LOOKED_TURNS: usize = 3;
pub const LOOKED_RESULT: i64 = 1500;

impl Turn {
    /// Questions always count; replies only once finished with some text (a stopped reply's text
    /// counts, a failed or empty one doesn't).
    fn in_history(&self) -> bool {
        self.role == "user" || (self.state != "streaming" && !self.content.trim().is_empty())
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Request {
    /// The composed instructions.
    pub system: String,
    /// Lookup rounds before it must answer (None: data::MAX_ROUNDS; DevJanitor's conversation takes more).
    pub rounds: Option<usize>,
    /// The 记忆本's pinned layer (memory.rs), after the instructions in the same message.
    pub memory: String,
    /// How to look things up in Pomelo (data.rs), last in the system message; set by chat.rs.
    pub data: String,
    /// What came before the recent text (tidy.rs), as sent.
    pub summary: Option<String>,
    /// Earlier turns after the summary, oldest first.
    pub history: Vec<Msg>,
    /// Explicit tool loads indexed by their reply in history.
    pub loads: Vec<(usize, super::tools::load::Loaded)>,
    pub prompt: String,
    /// Material sent with the question (reading.rs); set by chat.rs.
    pub sources: Vec<super::reading::Source>,
    /// Earlier lookups: (history index of the question, what its reply looked up).
    pub looked: Vec<(usize, Vec<super::data::Query>)>,
    /// The skills the question asked for (「/名称」, 联网; skills/), kept for its new versions.
    pub skills: Vec<String>,
    /// The page the question was asked on (the 小窗), added to it by `with_page`.
    pub page: Option<super::data::Query>,
    /// A 定时任务's run (schedule.rs): no write tools.
    pub read_only: bool,
    /// 年度总结 (yearly.rs): the year it reads month by month instead of answering with lookups.
    pub yearly: Option<String>,
    /// The profile's 思考 (`route.level`, set by chat.rs `generate`): the model is asked to think (when it can switch).
    pub thinking: bool,
    /// The profile's 思考强度 (the same; None: the model's default).
    pub effort: Option<String>,
    /// 改文件 (work.rs): the file the question asked to change; its reply proposes changes instead.
    pub edit: Option<super::work::Target>,
    /// The main conversation: where its recent text starts (the summaries of what came before are `summary`;
    /// recall.rs looks before it). Its messages carry Anthropic cache breakpoints after the summaries and the history.
    pub main_from: Option<i64>,
    /// A 子对话: where its recent text starts (no recall; the same cache breakpoints).
    pub side_from: Option<i64>,
    /// Archive memos are found for the question (the main conversation always; a 子对话 with 读记忆).
    pub archive: bool,
}

impl Request {
    /// The question gets its page: in full when `full` says this model may see it, else only where.
    pub fn with_page(&mut self, full: impl Fn(&super::data::Query) -> bool) {
        if let Some(q) = self.page.take() {
            self.prompt = format!("{}\n\n{}", self.prompt, super::data::page_block(&q, q.state == "ok" && full(&q)));
        }
    }
    /// Adds allowed lookups and completed actions to their questions (the last LOOKED_TURNS).
    pub fn with_lookups(&mut self, allowed: impl Fn(&super::data::Query) -> bool) {
        let looked = std::mem::take(&mut self.looked);
        for (i, queries) in looked.iter().rev().take(LOOKED_TURNS) {
            let parts: Vec<String> = queries.iter().filter(|q| q.state == "ok" && allowed(q)).map(|q| format!("### {}\n{}", q.label, clip_tokens(&super::cite::unnumbered(&q.result), LOOKED_RESULT))).collect();
            let Some(m) = self.history.get_mut(*i) else { continue };
            if !parts.is_empty() {
                m.content = format!("{}\n\n【回答这个问题时查到的柚儿园数据，之后可能有变化】\n{}", m.content, parts.join("\n\n"));
            }
            let done: Vec<_> = queries.iter().filter(|q| q.state == super::own::DONE && allowed(q)).map(|q| q.label.replace(['\r', '\n'], " ")).collect();
            if !done.is_empty() {
                m.content.push_str(&format!("\n\n【这一轮调用工具做成的，没调用工具就没做成】\n{}", done.join("\n")));
            }
        }
    }
    /// Everything, before fitting.
    #[cfg(test)]
    pub fn messages(&self) -> Vec<Msg> {
        self.messages_from(0)
    }
    fn messages_from(&self, skip: usize) -> Vec<Msg> {
        self.messages_with(skip, &self.prompt)
    }
    /// Instructions, memories, then how to look things up: the system message.
    pub fn system_text(&self) -> String {
        [self.system.as_str(), self.memory.as_str(), self.data.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("\n\n")
    }
    /// Leaving out the `skip` oldest history messages, with `last` as the question's text.
    pub fn messages_with(&self, skip: usize, last: &str) -> Vec<Msg> {
        let mut out = vec![];
        let system = self.system_text();
        if !system.is_empty() {
            out.push(Msg::new("system", &system));
        }
        if let Some(s) = &self.summary {
            out.push(Msg::new("system", s));
        }
        let cache = self.main_from.is_some() || self.side_from.is_some();
        if let (true, Some(m)) = (cache, out.last_mut()) {
            m.cache = true;
        }
        out.extend(self.history.iter().skip(skip).cloned());
        if let (true, Some(m)) = (cache, out.last_mut().filter(|m| m.role != "system")) {
            m.cache = true;
        }
        out.push(Msg::new("user", last));
        out
    }
}

/// `text` cut by lines to about `max` tokens (estimated).
fn clip_tokens(text: &str, max: i64) -> String {
    if estimate(text) <= max {
        return text.to_string();
    }
    let mut out = String::new();
    for line in text.lines() {
        if estimate(&out) + estimate(line) > max {
            out.push_str("……（后面略）");
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// The 记忆本's pinned layer goes with this session by its kind: the main conversation, temp sessions and schedules'
/// runs; a 委派's own conversation (Worker, DevJanitor: also `work`) never — a 子代理 neither reads nor writes it. A
/// 子对话 by its 读记忆 (`library::setup`), not here.
pub fn reads_memory(conn: &Connection, session_id: i64, kind: &str) -> Result<bool, String> {
    Ok(match kind {
        super::talk::MAIN | super::talk::TEMP => true,
        super::talk::WORK => super::delegate::agent_of(conn, session_id).is_none(),
        _ => false,
    })
}

/// What the system message carries for `session_id`: its own part, the 记忆本's pinned layer (when it goes), its kind, and
/// whether a 子对话 reads the 记忆本.
fn told(conn: &Connection, session_id: i64) -> Result<(String, String, String, bool), String> {
    let system = super::talk::system(conn, session_id)?;
    // the 记忆本's pinned layer: the main conversation, temp sessions and schedules' runs read it
    // a 子对话 when its 读记忆 is on
    let kind = super::talk::kind(conn, session_id)?;
    let side_reads = kind == super::talk::SIDE && super::library::setup(conn, session_id)?.memo_read;
    let memory = if reads_memory(conn, session_id, &kind)? || side_reads { super::memory::section(conn)? } else { String::new() };
    Ok((system, memory, kind, side_reads))
}

/// Besides the recent text, what a window must hold that the request doesn't show yet: the tools' definitions with the
/// lookup, writing and skill rules (the main conversation's whole set: `tools::tests`), and what follows the question
/// (recalled passages, archive memos).
pub const TOOLS_ROOM: i64 = 32_000;
pub const ASIDE_ROOM: i64 = 4000;
/// The recent text's least budget.
pub const MIN_RAW: i64 = 1000;

/// The recent text's budget in `window` (None: tidy.rs's RAW as it is), `fixed` being what always goes with it (the
/// system message with the 记忆本 and the question): RAW, or — in a window too small for it beside that, the summaries
/// (EARLIER_TOKENS at most), TOOLS_ROOM, ASIDE_ROOM and the room `chat::generate` keeps (`reserve` for the results, then
/// `select`'s for the reply) — what is left, at 4/5: the text grows to 1.25× before tidy.rs moves its start, and still
/// fits (2.0 review: past a fixed RAW a small window's `fit` dropped the oldest of it every time, summarised nowhere and
/// recalled from nowhere).
pub fn raw_budget(window: Option<i64>, fixed: i64) -> i64 {
    let Some(w) = window else { return super::tidy::RAW };
    let left = w - TOOLS_ROOM - reserve(w);
    let room = left - reserve(left) - fixed - ASIDE_ROOM - super::tidy::EARLIER_TOKENS - PROMPT_OVERHEAD - 3 * PER_MESSAGE;
    super::tidy::RAW.min(room * 4 / 5).max(MIN_RAW)
}

/// Where a tidied session's recent text starts for a question `prompt` answered in `window` (`raw_budget`; moves the
/// stored start when it must); 0 for one that isn't tidied (all of it is history). Recall looks before the same start.
pub fn recent_from(conn: &Connection, session_id: i64, prompt: &str, window: Option<i64>) -> Result<i64, String> {
    if !super::tidy::tidied(&super::talk::kind(conn, session_id)?) {
        return Ok(0);
    }
    let budget = match window {
        None => super::tidy::RAW,
        Some(_) => {
            let (system, memory, _, _) = told(conn, session_id)?;
            raw_budget(window, estimate(&system) + estimate(&memory) + estimate(prompt))
        }
    };
    super::tidy::raw_from(conn, session_id, budget)
}

/// The request for a question asked after `turns` (the path before it) in `session_id`.
#[cfg(test)]
pub fn request(conn: &Connection, session_id: i64, turns: &[Turn], prompt: &str) -> Result<Request, String> {
    request_at(conn, session_id, turns, prompt, None)
}

/// `request` with the recent text starting at `from` (`recent_from`; None: for tidy.rs's RAW).
pub fn request_at(conn: &Connection, session_id: i64, turns: &[Turn], prompt: &str, from: Option<i64>) -> Result<Request, String> {
    // the main conversation: what came before the recent text as summaries (tidy.rs)
    // a 子对话 is tidied like the main conversation
    let (system, memory, kind, side_reads) = told(conn, session_id)?;
    if super::tidy::tidied(&kind) {
        let from = match from {
            Some(f) => f,
            None => super::tidy::raw_from(conn, session_id, super::tidy::RAW)?,
        };
        let (history, looked, loads) = history_of(conn, turns.iter().filter(|t| t.id >= from))?;
        let earlier = super::tidy::earlier(conn, session_id, from)?;
        if kind == super::talk::MAIN {
            return Ok(Request { system, memory, summary: earlier.text(), history, prompt: prompt.to_string(), looked, loads, main_from: Some(from), ..Default::default() });
        }
        let summary = earlier.text_under(super::tidy::EARLIER_SIDE_HEAD);
        return Ok(Request { system, memory, summary, history, prompt: prompt.to_string(), looked, loads, side_from: Some(from), archive: side_reads, ..Default::default() });
    }
    let (history, looked, loads) = history_of(conn, turns.iter())?;
    Ok(Request { system, memory, history, prompt: prompt.to_string(), looked, loads, ..Default::default() })
}

/// The history the model gets from `turns`, and the earlier lookups by question.
#[allow(clippy::type_complexity)]
fn history_of<'a>(conn: &Connection, turns: impl Iterator<Item = &'a Turn>) -> Result<(Vec<Msg>, Vec<(usize, Vec<super::data::Query>)>, Vec<(usize, super::tools::load::Loaded)>), String> {
    let (mut history, mut looked, mut loads) = (vec![], vec![], vec![]);
    for t in turns {
        if !t.in_history() {
            // An action can be the whole reply. Keep it on the question without sending an empty assistant message.
            if t.state == "complete" && history.last().is_some_and(|m: &Msg| m.role == "user") {
                let done: Vec<_> = t.queries.iter().filter(|q| q.state == super::own::DONE).cloned().collect();
                if !done.is_empty() {
                    looked.push((history.len() - 1, done));
                }
            }
            continue;
        }
        if t.role == "assistant" && !t.queries.is_empty() && history.last().is_some_and(|m: &Msg| m.role == "user") {
            looked.push((history.len() - 1, t.queries.clone()));
        }
        if t.role == "assistant" {
            loads.extend(super::tools::load::records(conn, t.id)?.into_iter().map(|r| (history.len(), r)));
        }
        history.push(Msg::new(&t.role, &format!("{}{}", super::ask::in_history(&t.content, &t.asks), t.cards)));
    }
    Ok((history, looked, loads))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Sizes {
    pub system: Option<i64>,
    pub summary: Option<i64>,
    pub history: Vec<i64>,
    pub prompt: i64,
}

impl Sizes {
    pub async fn of(req: &Request, counter: &Counter) -> Sizes {
        let mut history = vec![];
        for m in &req.history {
            history.push(counter.count(&m.content).await);
        }
        Sizes {
            system: match req.system_text() {
                s if s.is_empty() => None,
                s => Some(counter.count(&s).await),
            },
            summary: match &req.summary {
                Some(s) => Some(counter.count(s).await),
                None => None,
            },
            history,
            prompt: counter.count(&req.prompt).await,
        }
    }
    /// What always goes: the question, instructions and summary.
    fn base(&self) -> i64 {
        PROMPT_OVERHEAD + self.prompt + PER_MESSAGE + self.system.map_or(0, |t| t + PER_MESSAGE) + self.summary.map_or(0, |t| t + PER_MESSAGE)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selection {
    /// Oldest history messages left out.
    pub dropped: usize,
    pub used: i64,
    /// The reply's cap.
    pub max_tokens: i64,
}

/// None = even the question (with instructions and summary) leaves no room for a reply.
pub fn select(s: &Sizes, window: i64) -> Option<Selection> {
    let reserve = reserve(window);
    let mut used = s.base();
    if used + reserve > window {
        return None;
    }
    let mut kept = 0;
    for t in s.history.iter().rev() {
        let cost = t + PER_MESSAGE;
        if used + cost + reserve > window {
            break;
        }
        used += cost;
        kept += 1;
    }
    Some(Selection { dropped: s.history.len() - kept, used, max_tokens: window - used })
}

/// The messages to send and the reply's cap, or why it can't be sent.
pub fn fit(req: &Request, s: &Sizes, window: i64) -> Result<(Vec<Msg>, i64), String> {
    match select(s, window) {
        Some(sel) => Ok((req.messages_from(sel.dropped), sel.max_tokens)),
        None if select(&Sizes { prompt: s.prompt, ..Default::default() }, window).is_some() => Err(format!(
            "指令或摘要太长：约 {} token，加上这条消息后放不进当前模型的 {window} token 上下文。请缩短指令，或切换上下文更大的模型。",
            s.system.unwrap_or(0) + s.summary.unwrap_or(0)
        )),
        None => Err(format!("这条消息太长：约 {} token，当前模型的上下文只有 {window} token，还要给回复留出空间。请缩短后再发送。", s.prompt)),
    }
}

/// The conversation's shown path (a tidied one's recent text) and its turns as the next question's request reads them
/// (`request`).
#[cfg(test)]
pub fn turns_of(c: &Connection, session_id: i64) -> Result<(Vec<chat::Message>, Vec<Turn>), String> {
    turns_from(c, session_id, recent_from(c, session_id, "", None)?)
}

/// The same from message `from` on (`recent_from`): the main conversation reads only those (chat.rs `path_from`).
pub fn turns_from(c: &Connection, session_id: i64, from: i64) -> Result<(Vec<chat::Message>, Vec<Turn>), String> {
    let (shown, _) = chat::path_from(c, session_id, from)?;
    let mut turns = vec![];
    for m in &shown {
        let queries = if m.role == "assistant" { super::data::queries_of_message(c, m.id)? } else { vec![] };
        turns.push(Turn { id: m.id, role: m.role.clone(), content: m.content.clone(), state: m.state.clone(), queries, asks: m.asks.clone(), cards: format!("{}{}", super::assistants::janitor::agent::in_history(&m.janitor), super::work::in_history(m.edit.as_ref())) });
    }
    Ok((shown, turns))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;

    fn sizes(prompt: i64, history: &[i64]) -> Sizes {
        Sizes { prompt, history: history.to_vec(), ..Default::default() }
    }

    #[test]
    fn completed_actions_follow_their_questions_as_labels_only() {
        use crate::youzi::data::{Access, Query};
        let access = Access { cloud: true, hidden: vec!["books".into()], ..Default::default() };
        let done = Query { module: Some("youzi".into()), label: "关闭定时任务「早报」".into(), state: "done".into(), result: "动作详情".into(), records: vec![] };
        let mut req = Request { history: vec![Msg::new("user", "问题"); LOOKED_TURNS + 1], ..Default::default() };
        req.looked = (0..=LOOKED_TURNS).map(|i| (i, vec![done.clone()])).collect();
        req.looked[1].1.extend([
            Query { module: Some("web".into()), state: "ok".into(), label: "搜索".into(), result: "查到的内容".into(), records: vec![] },
            Query { label: "记下了：偏好".into(), ..done.clone() },
            Query { module: Some("books".into()), label: "打开了书".into(), ..done.clone() },
            Query { state: "failed".into(), label: "没做成".into(), ..done.clone() },
            Query { state: "ok".into(), label: "提议".into(), ..done },
        ]);
        req.with_lookups(|q| access.may_send(q));
        assert_eq!(req.history[0].content, "问题");
        assert_eq!(req.history[1].content, "问题\n\n【回答这个问题时查到的柚儿园数据，之后可能有变化】\n### 搜索\n查到的内容\n\n【这一轮调用工具做成的，没调用工具就没做成】\n关闭定时任务「早报」\n记下了：偏好");
        assert_eq!(req.history[2].content, "问题\n\n【这一轮调用工具做成的，没调用工具就没做成】\n关闭定时任务「早报」");
    }

    #[test]
    fn estimates_and_reserves() {
        assert_eq!(estimate("你好"), 3);
        assert_eq!(estimate("abcdef"), 3);
        assert_eq!(estimate(""), 1);
        assert_eq!((reserve(2048), reserve(16384), reserve(1_000_000)), (1024, 4096, 8192));
    }

    #[test]
    fn history_is_added_newest_first_while_it_fits() {
        // window 8192: reserve 2048, base 32 + 100 + 8 = 140
        let s = sizes(100, &[3000, 2000, 1000]);
        let sel = select(&s, 8192).unwrap();
        assert_eq!(sel.dropped, 1); // 140 + 1008 + 2008 = 3156; + 3008 > 6144
        assert_eq!(sel.max_tokens, 8192 - 3156);
        // the question alone too long / instructions too long
        let req = Request { prompt: "q".into(), ..Default::default() };
        assert!(fit(&req, &sizes(7000, &[]), 8192).unwrap_err().starts_with("这条消息太长"));
        let big = Sizes { system: Some(7000), ..sizes(10, &[]) };
        assert!(fit(&req, &big, 8192).unwrap_err().starts_with("指令或摘要太长"));
        let req = Request { system: "s".into(), memory: "m".into(), summary: Some("摘要".into()), history: vec![Msg::new("user", "旧"), Msg::new("assistant", "答")], prompt: "q".into(), ..Default::default() };
        let (msgs, _) = fit(&req, &Sizes { system: Some(1), summary: Some(1), history: vec![7000, 10], prompt: 1 }, 8192).unwrap();
        assert_eq!(msgs.iter().map(|m| m.content.as_str()).collect::<Vec<_>>(), ["s\n\nm", "摘要", "答", "q"]);
    }

    /// A 委派's own conversation (work, with a delegations row) gets no 记忆本; a 定时任务's run (work too) does.
    #[test]
    fn a_delegated_conversation_carries_no_memory() {
        let c = memory_db();
        let g = crate::youzi::memory::groups(&c).unwrap()[0].id;
        crate::youzi::memory::add(&c, g, "我在准备雅思", "pinned", crate::youzi::memory::By::me()).unwrap();
        let work = |c: &Connection| -> i64 {
            c.execute("INSERT INTO sessions (title, title_source, kind) VALUES ('t', 'user', 'work')", []).unwrap();
            c.last_insert_rowid()
        };
        let scheduled = work(&c);
        assert!(request(&c, scheduled, &[], "q").unwrap().memory.contains("我在准备雅思"));
        for agent in ["worker", "janitor"] {
            let s = work(&c);
            c.execute("INSERT INTO delegations (agent, task, session_id) VALUES (?1, '查', ?2)", rusqlite::params![agent, s]).unwrap();
            assert!(request(&c, s, &[], "q").unwrap().memory.is_empty(), "{agent}");
        }
    }
}
