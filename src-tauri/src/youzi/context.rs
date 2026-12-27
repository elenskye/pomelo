//! Fitting a conversation into the model's context window:
//! - Earlier tool calls go again as calls with their results, between the question and its reply (`with_lookups`): what
//!   was called with what, and whether it worked. Told only in words (a reply's 「删掉了」), a model without thinking
//!   learns to say so without calling (2.2.5: half of the changes asked for in a row were only claimed). Reads'
//!   results go for the last `LOOKED_TURNS` such replies (clipped), once chat.rs has checked each one may still be read
//!   and sent to this model. A question dropped for room takes its calls along; without tools in the request they are
//!   text on the question (`calls_as_text`; Anthropic refuses calls without `tools`). Short of room, the oldest calls go
//!   before any words do.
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
    /// Replies: their tool calls.
    pub queries: Vec<super::data::Past>,
    /// Replies: what they asked me (ASK).
    pub asks: Vec<super::ask::Ask>,
    /// Replies: what the cards I clicked came to (DevJanitor's: agent.rs `in_history`; the file card's: work.rs `in_history`).
    pub cards: String,
}

/// Replies whose lookups follow-up questions still get, and how much of each result.
pub const LOOKED_TURNS: usize = 3;
pub const LOOKED_RESULT: i64 = 1500;
/// How much of what a change came to, and of a call's arguments (a long text in them: `ARG_TEXT` characters).
const OUTCOME: i64 = 300;
const ARGS: i64 = 600;
const ARG_TEXT: usize = 200;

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
    /// Earlier tool calls: (history index of the question, its reply's), until `with_lookups` makes them `past`.
    pub looked: Vec<(usize, Vec<super::data::Past>)>,
    /// The same as sent: the calls and their results, right after that question.
    pub past: Vec<(usize, Vec<Msg>)>,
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
    /// The earlier calls this model may see, as sent again; the page a recent question was asked on joins its text.
    pub fn with_lookups(&mut self, allowed: impl Fn(&super::data::Query) -> bool) {
        let mut looked = std::mem::take(&mut self.looked);
        // an item 柚子 proposed anew (`replace`): the earlier versions weren't what I confirmed
        let mut replaced = std::collections::HashSet::new();
        for p in looked.iter_mut().rev().flat_map(|(_, calls)| calls.iter_mut().rev()).filter(|p| !p.later.is_empty()) {
            for (id, fate) in &mut p.later {
                if replaced.contains(id) {
                    *fate = super::act::card::Fate::Replaced;
                }
            }
            if super::act::replacing(&p.call.arguments).0.is_some() {
                replaced.extend(p.later.iter().map(|x| x.0.clone()));
            }
        }
        let old = looked.len().saturating_sub(LOOKED_TURNS);
        for (n, (i, calls)) in looked.iter().enumerate() {
            let recent = n >= old;
            let Some(m) = self.history.get_mut(*i) else { continue };
            if let Some(p) = calls.iter().find(|p| recent && p.is_page() && p.q.state == "ok" && allowed(&p.q)) {
                m.content = format!("{}\n\n【问这个问题时开着的页面，之后可能有变化】\n### {}\n{}", m.content, p.q.label, clip_tokens(&super::cite::unnumbered(&p.q.result), LOOKED_RESULT));
            }
            let msgs = replayed(*i, calls, recent, &allowed);
            if !msgs.is_empty() {
                self.past.push((*i, msgs));
            }
        }
    }
    /// Everything, before fitting.
    #[cfg(test)]
    pub fn messages(&self) -> Vec<Msg> {
        self.messages_with(0, &self.prompt)
    }
    /// Instructions, memories, then how to look things up: the system message.
    pub fn system_text(&self) -> String {
        [self.system.as_str(), self.memory.as_str(), self.data.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("\n\n")
    }
    /// Leaving out the `skip` oldest history messages, with `last` as the question's text.
    #[cfg(test)]
    pub fn messages_with(&self, skip: usize, last: &str) -> Vec<Msg> {
        self.messages_for(&Selection { dropped: skip, told: skip, used: 0, max_tokens: 0 }, last)
    }
    /// What `sel` keeps, with `last` as the question's text.
    pub fn messages_for(&self, sel: &Selection, last: &str) -> Vec<Msg> {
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
        for (i, m) in self.history.iter().enumerate().skip(sel.dropped) {
            out.push(m.clone());
            out.extend(self.past.iter().filter(|(at, _)| *at == i && i >= sel.told).flat_map(|(_, msgs)| msgs.iter().cloned()));
        }
        if let (true, Some(m)) = (cache, out.last_mut().filter(|m| m.role != "system")) {
            m.cache = true;
        }
        out.push(Msg::new("user", last));
        out
    }
}

/// A reply's calls as sent again: one assistant message a round with its calls, each followed by its result.
fn replayed(at: usize, calls: &[super::data::Past], recent: bool, allowed: &impl Fn(&super::data::Query) -> bool) -> Vec<Msg> {
    let mut out: Vec<Msg> = vec![];
    let mut results: Vec<Msg> = vec![];
    let mut round = None;
    for (n, p) in calls.iter().enumerate() {
        let (name, arguments) = super::tools::current_call(&p.call.name, &p.call.arguments).unwrap_or_else(|| (p.call.name.clone(), p.call.arguments.clone()));
        let Some(text) = told_again(&name, p, recent, allowed) else { continue };
        // the ids are ours: the services' own may repeat between replies, and these stay the same every time (the cache)
        let call = super::provider::ToolCall { id: format!("past_{at}_{n}"), name, arguments: clip_arguments(&arguments) };
        if round != Some(p.round) {
            out.append(&mut results);
            out.push(Msg { role: "assistant".into(), ..Default::default() });
            round = Some(p.round);
        }
        results.push(Msg::tool(&call.id, &text));
        out.iter_mut().rev().find(|m| m.role == "assistant").expect("pushed").tool_calls.push(call);
    }
    out.append(&mut results);
    out
}

/// What a call came to, for later questions; None: the call isn't told at all (loads come back by themselves, a
/// question to me is in the reply's text, a module closed to this model).
fn told_again(name: &str, p: &super::data::Past, recent: bool, allowed: &impl Fn(&super::data::Query) -> bool) -> Option<String> {
    use super::tools::{self, Effect};
    let q = &p.q;
    if p.is_page() || name == tools::load::TOOL || name == super::ask::TOOL || q.state == "unsupported" {
        return None;
    }
    let mine = q.module.is_some() && allowed(q);
    if !mine && (q.module.is_some() || tools::gated(name)) {
        return None;
    }
    let read = q.state == "ok" && tools::effect(name) == Some(Effect::Read);
    let text = match read {
        true if mine && recent => format!("{}\n（当时查到的，之后可能有变化）", clip_tokens(&super::cite::unnumbered(&q.result), LOOKED_RESULT)),
        true => format!("{}（结果没再附上，要用就再调用一次）", q.label),
        false if q.result.trim().is_empty() => q.label.clone(),
        false => clip_tokens(&q.result, OUTCOME),
    };
    Some([text.as_str(), super::act::card::told(&p.later).as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join("\n"))
}

/// A call's arguments within ARGS, still a JSON object: long texts cut; still too long: only its short values, cut again.
fn clip_arguments(arguments: &str) -> String {
    use serde_json::Value;
    fn cut(v: &mut Value, max: usize) {
        match v {
            Value::String(s) if s.chars().count() > max + 5 => *s = s.chars().take(max).chain("……（略）".chars()).collect(),
            Value::Array(a) => a.iter_mut().for_each(|x| cut(x, max)),
            Value::Object(o) => o.values_mut().for_each(|x| cut(x, max)),
            _ => {}
        }
    }
    let Some(mut v) = serde_json::from_str::<Value>(arguments).ok().filter(Value::is_object) else { return "{}".into() };
    if estimate(arguments) > ARGS {
        cut(&mut v, ARG_TEXT);
        if estimate(&v.to_string()) > ARGS {
            v.as_object_mut().expect("an object").retain(|_, x| !x.is_array() && !x.is_object());
        }
        let mut max = ARG_TEXT;
        while estimate(&v.to_string()) > ARGS && max > 10 {
            max /= 2;
            cut(&mut v, max);
        }
        return v.to_string();
    }
    arguments.to_string()
}

/// The earlier calls as text on the question they followed (a request without tools).
pub fn calls_as_text(messages: &mut Vec<Msg>) {
    let mut out: Vec<Msg> = Vec::with_capacity(messages.len());
    for m in messages.drain(..) {
        if m.role == "tool" {
            if let Some(q) = out.last_mut() {
                q.content.push_str(&format!("\n- {}", m.content));
            }
        } else if !m.tool_calls.is_empty() {
            if let Some(q) = out.last_mut().filter(|q| !q.content.contains(CALLS_HEAD)) {
                q.content.push_str(&format!("\n\n{CALLS_HEAD}"));
            }
        } else {
            out.push(m);
        }
    }
    *messages = out;
}
const CALLS_HEAD: &str = "【回答这个问题时调用工具的结果，之后可能有变化】";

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
fn history_of<'a>(conn: &Connection, turns: impl Iterator<Item = &'a Turn>) -> Result<(Vec<Msg>, Vec<(usize, Vec<super::data::Past>)>, Vec<(usize, super::tools::load::Loaded)>), String> {
    let (mut history, mut looked, mut loads) = (vec![], vec![], vec![]);
    for t in turns {
        if !t.in_history() {
            // a reply can be all action (or break off after it): what it did still happened
            let acted = t.queries.iter().any(|p| super::tools::acted(&p.call.name, &p.q.state) || (p.q.state == "ok" && super::tools::effect(&p.call.name) == Some(super::tools::Effect::Direct)));
            if acted && t.state != "streaming" && history.last().is_some_and(|m: &Msg| m.role == "user") {
                looked.push((history.len() - 1, t.queries.clone()));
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
    /// Its earlier calls (`Request::past`) by the history message they follow; 0 = none there.
    pub calls: Vec<i64>,
    pub prompt: i64,
}

impl Sizes {
    pub async fn of(req: &Request, counter: &Counter) -> Sizes {
        let (mut history, mut calls) = (vec![], vec![]);
        for (i, m) in req.history.iter().enumerate() {
            history.push(counter.count(&m.content).await);
            let mut n = 0;
            for p in req.past.iter().filter(|(at, _)| *at == i).flat_map(|(_, msgs)| msgs) {
                n += PER_MESSAGE + counter.count(&p.content).await;
                for c in &p.tool_calls {
                    n += PER_MESSAGE + counter.count(&c.name).await + counter.count(&c.arguments).await;
                }
            }
            calls.push(n);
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
            calls,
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
    /// Calls go from this history message on (never before `dropped`).
    pub told: usize,
    pub used: i64,
    /// The reply's cap.
    pub max_tokens: i64,
}

/// What was said first, then the calls behind it, each from the newest back: old calls make room before any words do
/// (tidy.rs starts the recent text by its words; words dropped here are neither summarised nor recalled).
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
    let dropped = s.history.len() - kept;
    let mut told = s.history.len();
    while told > dropped {
        let cost = s.calls.get(told - 1).copied().unwrap_or(0);
        if used + cost + reserve > window {
            break;
        }
        used += cost;
        told -= 1;
    }
    Some(Selection { dropped, told, used, max_tokens: window - used })
}

/// The messages to send and the reply's cap, or why it can't be sent.
pub fn fit(req: &Request, s: &Sizes, window: i64) -> Result<(Vec<Msg>, i64), String> {
    match select(s, window) {
        Some(sel) => Ok((req.messages_for(&sel, &req.prompt), sel.max_tokens)),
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

    use crate::youzi::data::{Access, Past, Query};

    fn past(round: i64, tool: &str, arguments: &str, module: Option<&str>, state: &str, result: &str) -> Past {
        let call = crate::youzi::provider::ToolCall { id: "call_0".into(), name: tool.into(), arguments: arguments.into() };
        Past { round, call, q: Query { module: module.map(str::to_string), label: format!("标签 {tool}"), state: state.into(), result: result.into(), records: vec![] }, later: vec![] }
    }

    /// (role, the tools called or the text)
    fn said(msgs: &[Msg]) -> Vec<(&str, String)> {
        msgs.iter().map(|m| (m.role.as_str(), if m.tool_calls.is_empty() { m.content.clone() } else { m.tool_calls.iter().map(|c| format!("{} {}", c.name, c.arguments)).collect::<Vec<_>>().join(" + ") })).collect()
    }

    #[test]
    fn earlier_calls_go_again_with_what_they_came_to() {
        let access = Access { cloud: true, hidden: vec!["books".into()], cloud_allowed: vec!["jobs".into(), "books".into()], ..Default::default() };
        let memo = "pomelo_memory";
        let mut req = Request { history: vec![Msg::new("user", "删掉雅思"), Msg::new("assistant", "删了"), Msg::new("user", "查查"), Msg::new("assistant", "没成")], ..Default::default() };
        req.looked = vec![
            (0, vec![past(1, "pomelo_tools", "{}", None, "loaded", "已加载"), past(1, memo, r#"{"action":"delete","id":2}"#, Some("youzi"), "done", "忘掉了：雅思")]),
            (
                2,
                vec![
                    past(1, "pomelo_jobs", "{}", Some("jobs"), "ok", "[1] 甲公司"),
                    past(1, "pomelo_media", r#"{"kind":"books"}"#, Some("books"), "ok", "隐藏的书"),
                    past(2, memo, r#"{"action":"delete","id":9}"#, None, "failed", "没有编号 9 的记忆"),
                    past(2, "pomelo_write_job", r#"{"company":"私事"}"#, None, "failed", "说不清是哪个模块的"),
                    past(2, crate::youzi::ask::TOOL, "{}", None, "ok", "答过了"),
                    past(3, "gone_tool", "{}", None, "failed", "没有这个工具"),
                ],
            ),
        ];
        req.with_lookups(|q| access.may_send(q));
        let want = [
            ("user", "删掉雅思".to_string()),
            ("assistant", r#"pomelo_memory {"action":"delete","id":2}"#.into()),
            ("tool", "忘掉了：雅思".into()),
            ("assistant", "删了".into()),
            ("user", "查查".into()),
            ("assistant", "pomelo_jobs {}".into()),
            ("tool", "- 甲公司\n（当时查到的，之后可能有变化）".into()),
            ("assistant", r#"pomelo_memory {"action":"delete","id":9}"#.into()),
            ("tool", "没有编号 9 的记忆".into()),
            ("assistant", "没成".into()),
            ("user", "再问".into()),
        ];
        let sent = req.messages_with(0, "再问");
        assert_eq!(said(&sent), want);
        // every result answers the call right before it, and no id comes twice
        let ids: Vec<&str> = sent.iter().flat_map(|m| &m.tool_calls).map(|c| c.id.as_str()).collect();
        assert_eq!(ids, sent.iter().filter_map(|m| m.tool_call_id.as_deref()).collect::<Vec<_>>());
        assert_eq!(ids.iter().collect::<std::collections::HashSet<_>>().len(), ids.len());
        // a question left out for room takes its calls along: nothing answers a call that isn't there
        assert_eq!(said(&req.messages_with(1, "再问")), [&want[3..], &[]].concat());
        // their size counts with the question's
        let s = tauri::async_runtime::block_on(Sizes::of(&req, &Counter));
        assert!(s.history[0] == estimate("删掉雅思") && s.calls[0] > 2 * PER_MESSAGE && s.calls[1] == 0, "{s:?}");
        // no room for everything: the oldest calls go first, the words stay
        let all = select(&s, 100_000).unwrap();
        assert_eq!((all.dropped, all.told), (0, 0));
        let tight = (0..100_000).find_map(|w| select(&s, w).filter(|x| x.dropped == 0)).unwrap();
        assert_eq!((tight.dropped, tight.told), (0, 3));
        assert_eq!(said(&req.messages_for(&tight, "再问")).iter().map(|m| m.0).collect::<Vec<_>>(), ["user", "assistant", "user", "assistant", "user"]);
        // without tools in the request: text on the question
        let mut flat = sent.clone();
        calls_as_text(&mut flat);
        assert!(flat.iter().all(|m| m.role != "tool" && m.tool_calls.is_empty()));
        assert_eq!(flat[0].content, format!("删掉雅思\n\n{CALLS_HEAD}\n- 忘掉了：雅思"));
        assert_eq!(flat[2].content, format!("查查\n\n{CALLS_HEAD}\n- - 甲公司\n（当时查到的，之后可能有变化）\n- 没有编号 9 的记忆"));
    }

    #[test]
    fn old_results_and_long_arguments_are_cut() {
        let long = serde_json::json!({ "action": "add", "content": "字".repeat(2000), "tags": ["甲"] }).to_string();
        let n = LOOKED_TURNS + 1;
        let mut req = Request { history: vec![Msg::new("user", "问"); n], ..Default::default() };
        req.looked = (0..n).map(|i| (i, vec![past(1, "pomelo_jobs", "{}", Some("jobs"), "ok", "甲公司"), past(2, "pomelo_write_article", &long, Some("articles"), "ok", "放进卡片")])).collect();
        req.with_lookups(|_| true);
        let results: Vec<&str> = req.past.iter().map(|(_, m)| m[1].content.as_str()).collect();
        assert_eq!(results[0], "标签 pomelo_jobs（结果没再附上，要用就再调用一次）");
        assert!(results[1..].iter().all(|r| r.starts_with("甲公司\n")));
        // a change is told for as long as its question is there
        assert!(req.past.iter().all(|(_, m)| m[3].content == "放进卡片"));
        let v: serde_json::Value = serde_json::from_str(&req.past[0].1[2].tool_calls[0].arguments).unwrap();
        assert_eq!((v["action"].as_str(), v["tags"][0].as_str(), v["content"].as_str().unwrap().chars().count()), (Some("add"), Some("甲"), ARG_TEXT + 5));
        assert_eq!(clip_arguments("不是 JSON"), "{}");
    }

    #[test]
    fn arguments_of_many_texts_still_fit() {
        let many = serde_json::Value::Object((0..20).map(|i| (format!("f{i}"), serde_json::json!("字".repeat(300)))).chain([("action".to_string(), serde_json::json!("add")), ("id".to_string(), serde_json::json!(7))]).collect()).to_string();
        let cut = clip_arguments(&many);
        let v: serde_json::Value = serde_json::from_str(&cut).unwrap();
        assert!(estimate(&cut) <= ARGS, "{}", estimate(&cut));
        assert_eq!((v["action"].as_str(), v["id"].as_i64()), (Some("add"), Some(7)));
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
        let (msgs, _) = fit(&req, &Sizes { system: Some(1), summary: Some(1), history: vec![7000, 10], prompt: 1, ..Default::default() }, 8192).unwrap();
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
