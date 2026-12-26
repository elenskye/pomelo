//! One "send messages, stream the reply" interface over two backends (this Mac runs no language model):
//! - cloud: Anthropic / OpenAI / Gemini / Meta / Aliyun / DeepSeek at their fixed official HTTPS endpoints (bearer key,
//!   redirects refused so a key is never forwarded; system proxy allowed),
//! - mock: canned replies (dev builds / tests), no network.
//! SSE framing is byte-based (split UTF-8 safe), bounded (4 MB per frame). Server error text is
//! never shown or stored for cloud services — only fixed Chinese messages.
//! Tools (youzi/data.rs): OpenAI-style `tools` on the request; streamed `tool_calls` deltas
//! are put together and arrive as one `Event::ToolCalls` before the finish. DeepSeek (thinking on by
//! default) wants every assistant message's `reasoning_content` back when tools are on (else 400).
//! Thinking (`Options::thinking`, what the work wants): a cloud model set as 能开关 gets the switch
//! (DeepSeek `thinking`, OpenAI `reasoning_effort: none` when off; Meta's models only think);
//! 不能 / 只能思考 ones get none. One that turns the switch down anyway (400) is asked again without it,
//! remembered for the run of the app. Aliyun: `enable_thinking`.
//! Effort (`Options::effort`; `level_for` settles it: what the request asked if the model has it, else the model's default
//! from its list, see cloud.rs), only for a model that thinks this time and in the words the list has: OpenAI / Google /
//! Meta / DeepSeek / Aliyun `reasoning_effort`, Anthropic `output_config.effort`. A strong level gets room for the thinking on a short reply cap (`room_fixed`: the caller counted). A level a
//! model turns down (400) is dropped the same way (its own level), before the switch.
//! Aliyun's content check turns a request down with a 400 of its own: said as such, never retried.
//! Usage (`Event::Usage`): what was sent (cache reads and writes included) and written, and the cache's share; every
//! cloud call (and a mock one standing for a cloud profile) is billed here (bill.rs `Tally`), and none goes out once
//! the month's bill is at its limit (`bill::allow`).
//! Google (OpenAI-compatible endpoint): a tool call's `extra_content` (Gemini's thought signature)
//! goes back on that call; `reasoning_effort: none` when off; a stream may end without [DONE].
//! Anthropic (Messages API, `anthropic_body` / `Flavor::Anthropic`): leading system messages → `system`, tool
//! results → `tool_result` blocks. A response's whole content (signed thinking, text, tool calls, in
//! order) goes back verbatim within the run's tool rounds; earlier turns carry no thinking (they are
//! rebuilt from saved text). Thinking: adaptive with summaries and `drop_block` (a later round's
//! changed tool list must not turn the request down), `disabled` when off. Cache: the whole request (top-level
//! `cache_control`), or breakpoints after the messages marked `cache` (the system part as blocks).

use super::cloud::{effort_room, CloudModel, Service, Think};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

mod anthropic;
mod textcalls;
mod sse;
mod mock;
pub(crate) use anthropic::*;
pub use sse::*;
pub use mock::*;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Msg {
    pub role: String,
    pub content: String,
    /// Assistant messages that asked for tools.
    pub tool_calls: Vec<ToolCall>,
    /// `tool` messages: the call they answer.
    pub tool_call_id: Option<String>,
    /// Assistant messages in a tool exchange: their reasoning (sent back to DeepSeek only).
    pub reasoning: Option<String>,
    /// Assistant messages in a tool exchange: Google's per-call extras (`EXTRA` entries) or Anthropic's whole
    /// content — each sent back to its own service only.
    pub reasoning_details: Vec<Value>,
    /// User messages: images sent with the text (cloud models only; chat.rs decides).
    pub images: Vec<Image>,
    /// Anthropic: a cache breakpoint at the end of this message (the main conversation: after the earlier
    /// summaries and after the history). With none marked the whole request is cached as before.
    pub cache: bool,
}

/// An image as sent: its media type and the bytes in base64.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Image {
    pub media_type: String,
    pub data: String,
}

/// A `reasoning_details` entry holding a Google tool call's `extra_content` (by the call's position).
const EXTRA: &str = "pomelo.tool_call_extra";

/// Per-service extras on the wire.
#[derive(Clone, Copy, Default)]
struct Wire {
    /// DeepSeek with tools: `reasoning_content` on assistant messages.
    reasoning: bool,
    /// Google: each tool call's `extra_content` back on it.
    extras: bool,
}

impl Msg {
    pub fn new(role: &str, content: &str) -> Self {
        Msg { role: role.into(), content: content.into(), ..Default::default() }
    }
    pub fn tool(call_id: &str, content: &str) -> Self {
        Msg { role: "tool".into(), content: content.into(), tool_call_id: Some(call_id.into()), ..Default::default() }
    }

    /// The message as sent.
    fn wire(&self, w: Wire) -> Value {
        let mut v = json!({ "role": self.role, "content": self.content });
        if self.role == "user" && !self.images.is_empty() {
            // OpenAI-style parts (OpenAI, Meta, Aliyun, Google's compatible endpoint): the text, then data URLs
            let mut parts = vec![json!({ "type": "text", "text": self.content })];
            parts.extend(self.images.iter().map(|i| json!({ "type": "image_url", "image_url": { "url": format!("data:{};base64,{}", i.media_type, i.data) } })));
            v["content"] = json!(parts);
        }
        if !self.tool_calls.is_empty() {
            v["tool_calls"] = self.tool_calls.iter().map(|c| json!({ "id": c.id, "type": "function", "function": { "name": c.name, "arguments": c.arguments } })).collect();
        }
        if let Some(id) = &self.tool_call_id {
            v["tool_call_id"] = json!(id);
        }
        if w.reasoning && self.role == "assistant" {
            v["reasoning_content"] = json!(self.reasoning.as_deref().unwrap_or(""));
        }
        if w.extras {
            for d in self.reasoning_details.iter().filter(|d| d["type"] == EXTRA) {
                if let Some(call) = d["index"].as_u64().and_then(|i| v["tool_calls"].get_mut(i as usize)) {
                    call["extra_content"] = d["extra_content"].clone();
                }
            }
        }
        v
    }
}

/// One tool call the model asked for (`arguments`: JSON text, as the model wrote it).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    Reasoning(String),
    Content(String),
    /// The calls of this response, complete (before `Finished`).
    ToolCalls(Vec<ToolCall>),
    /// A response's reasoning blocks (`reasoning_details`), put together (before its tool calls); none of the
    /// services now sends them back.
    ReasoningDetails(Vec<Value>),
    /// stop | length | content_filter | tool_calls
    Finished(String),
    /// Tokens: `prompt` all that was sent (cache reads `cached` and writes `written` included), `completion` written.
    Usage { prompt: i64, completion: i64, cached: i64, written: i64 },
    /// true = waiting before asking a cloud service again (a rate limit, a moment's outage); false =
    /// going on now.
    Queued(bool),
}

#[derive(Clone)]
pub enum Target {
    Cloud { model: CloudModel, key: String },
    /// `bill`: the cloud model a mock route stands for (its calls billed with the mock's usage).
    Mock { thinking: bool, bill: Option<Box<CloudModel>> },
}

impl Target {
    /// The model its calls are billed as (bill.rs).
    pub fn billed(&self) -> Option<&CloudModel> {
        match self {
            Target::Cloud { model, .. } => Some(model),
            Target::Mock { bill, .. } => bill.as_deref(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Options {
    /// A bounded job owns retries and accounts for every HTTP request.
    pub single_attempt: bool,
    /// Reply cap; None = the model's default (cloud: the model's max output).
    pub max_tokens: Option<i64>,
    /// None keeps the model's default.
    pub thinking: Option<bool>,
    /// How hard, when the model thinks this time; None = the model's default.
    pub effort: Option<String>,
    /// `max_tokens` already counts the thinking, or fits a tight window: no more room for a strong level.
    pub room_fixed: bool,
    /// Aliyun: the model searches the web itself (`enable_search`; Pub2MD's 联网查术语).
    pub search: bool,
    /// Tool definitions (OpenAI `tools` entries); empty = none.
    pub tools: Vec<Value>,
    /// With tools: forbid calls this time (the last round must answer).
    pub no_calls: bool,
    /// Nothing will follow this request up (Pub2MD): Anthropic writes no cache (a write costs 25% more).
    pub one_off: bool,
}

const FRAME_LIMIT: usize = 4_000_000;

pub mod failure {
    pub const TOO_LARGE: &str = "模型响应的一段数据过大。";
    pub const UNAUTHORIZED: &str = "云端接口认证失败，请检查 API Key。";
    pub const CREDITS: &str = "云端接口余额不足或无权使用此模型。";
    pub const LIMITED: &str = "云端接口请求过于频繁或额度已用尽。";
    pub const REQUEST: &str = "云端接口拒绝了请求，请检查模型名和令牌上限。";
    pub const UNAVAILABLE: &str = "云端模型暂时不可用，请稍后重试。";
    pub const NETWORK: &str = "无法连接云端接口，请检查网络。";
    pub const INTERRUPTED: &str = "云端回复意外中断。";
    pub const RESPONSE: &str = "云端接口返回了无法处理的回复。";
    /// Aliyun's content check.
    pub const INSPECTED: &str = "阿里云的内容审核拦下了这次请求，可以换个模型再试。";
}

/// The service turned the request itself down (e.g. a model that takes no tools).
pub fn rejected(e: &str) -> bool {
    e == failure::REQUEST
}

/// A failure worth asking again (rate limits, a service down for a moment, a dropped connection).
fn transient(e: &str) -> bool {
    [failure::LIMITED, failure::UNAVAILABLE, failure::NETWORK].contains(&e)
}

/// How long to wait before asking again: `Retry-After` when given (at most 20 s), else 2 / 5 / 10 s.
fn backoff(attempt: usize, retry_after: Option<u64>) -> Duration {
    Duration::from_secs(retry_after.map_or([2, 5, 10][attempt.min(2)], |s| s.clamp(1, 20)))
}

/// Cloud requests asked again when they fail before anything was shown.
const RETRIES: usize = 3;

pub(crate) fn http_failure(status: u16) -> &'static str {
    match status {
        401 => failure::UNAUTHORIZED,
        402 | 403 => failure::CREDITS,
        429 => failure::LIMITED,
        400 | 404 | 413 | 422 => failure::REQUEST,
        500..=599 => failure::UNAVAILABLE,
        _ => failure::RESPONSE,
    }
}

/// A request as the model takes it: its level settled, and room on a short reply cap for thinking that hard.
pub(crate) fn level_for(model: &CloudModel, mut opts: Options) -> Options {
    opts.effort = model.effort(opts.effort.as_deref());
    if !opts.room_fixed && effort_of(model, &opts).is_some() {
        let room = effort_room(opts.effort.as_deref());
        opts.max_tokens = opts.max_tokens.map(|n| if n < room * 2 { n + room } else { n });
    }
    opts
}

/// How hard this request asks a cloud model to think: only when it thinks this time.
fn effort_of<'a>(model: &CloudModel, opts: &'a Options) -> Option<&'a str> {
    opts.effort.as_deref().filter(|_| model.thinking.thinks(opts.thinking != Some(false)))
}

/// The JSON body for a request (exposed for tests: the wire contract without any secret).
pub fn body(target: &Target, messages: &[Msg], opts: &Options) -> Value {
    if let Target::Cloud { model, .. } = target {
        if model.service == Service::Anthropic {
            let max = opts.max_tokens.unwrap_or(model.max_output_tokens).clamp(1, model.max_output_tokens);
            return anthropic_body(model, messages, opts, max);
        }
    }
    let service = |s: Service| matches!(target, Target::Cloud { model, .. } if model.service == s);
    let w = Wire { reasoning: !opts.tools.is_empty() && service(Service::DeepSeek), extras: service(Service::Google) };
    let messages: Vec<Value> = messages.iter().map(|m| m.wire(w)).collect();
    let mut b = match target {
        Target::Cloud { model, .. } => {
            let max = opts.max_tokens.unwrap_or(model.max_output_tokens).clamp(1, model.max_output_tokens);
            // only a model that can switch gets the switch (one that can't may turn the request down)
            let thinking = if model.thinking == Think::Switch { opts.thinking } else { None };
            let effort = effort_of(model, opts);
            let mut b = json!({ "model": model.api_model, "messages": messages, "stream": true, "stream_options": { "include_usage": true } });
            match model.service {
                Service::OpenAi => {
                    b["max_completion_tokens"] = json!(max);
                    b["store"] = json!(false);
                    // on without a level: the model's own
                    if thinking == Some(false) {
                        b["reasoning_effort"] = json!("none");
                    } else if let Some(e) = effort {
                        b["reasoning_effort"] = json!(e);
                    }
                }
                Service::DeepSeek => {
                    b["max_tokens"] = json!(max);
                    if let Some(t) = thinking {
                        b["thinking"] = json!({ "type": if t { "enabled" } else { "disabled" } });
                    }
                    if let Some(e) = effort {
                        b["reasoning_effort"] = json!(e);
                    }
                }
                Service::Meta => {
                    // Muse models always think ("none" is turned down); a level only
                    b["max_completion_tokens"] = json!(max);
                    if let Some(e) = effort {
                        b["reasoning_effort"] = json!(e);
                    }
                }
                Service::Google => {
                    b["max_tokens"] = json!(max);
                    // on without a level: the model's own (Gemini 3 can't think less than its least)
                    if thinking == Some(false) {
                        b["reasoning_effort"] = json!("none");
                    } else if let Some(e) = effort {
                        b["reasoning_effort"] = json!(e);
                    }
                }
                Service::Aliyun => {
                    b["max_tokens"] = json!(max);
                    if let Some(t) = thinking {
                        b["enable_thinking"] = json!(t);
                    }
                    if let Some(e) = effort {
                        b["reasoning_effort"] = json!(e);
                    }
                    if opts.search {
                        b["enable_search"] = json!(true);
                    }
                }
                Service::Anthropic => unreachable!("anthropic_body"),
            }
            b
        }
        Target::Mock { .. } => return Value::Null,
    };
    if !opts.tools.is_empty() {
        b["tools"] = json!(opts.tools);
        if opts.no_calls {
            b["tool_choice"] = json!("none");
        }
    }
    b
}

/// Explicitly incomplete replies from a model. Some services omit the finish reason.
pub(crate) fn check_finish(reason: &str) -> Result<(), String> {
    match reason {
        "length" => Err("模型回复被截断".into()),
        "content_filter" => Err("模型回复被内容审核拦下".into()),
        _ => Ok(()),
    }
}

/// The first JSON value (object or array) in a reply, fences and chatter around it ignored.
pub fn json_in(text: &str) -> Option<Value> {
    let starts: Vec<usize> = text.char_indices().filter(|(_, c)| *c == '{' || *c == '[').map(|(i, _)| i).collect();
    for s in starts {
        let mut de = serde_json::Deserializer::from_str(&text[s..]).into_iter::<Value>();
        if let Some(Ok(v)) = de.next() {
            return Some(v);
        }
    }
    None
}

/// Streams one reply, calling `on` for every event in arrival order. Ok(()) = the stream ended
/// properly ([DONE]; cloud also needs a finish reason). Cancel by dropping / aborting the task.
pub async fn stream(target: Target, messages: Vec<Msg>, opts: Options, mut on: impl FnMut(Event) + Send) -> Result<(), String> {
    if target.billed().is_some() {
        super::bill::allow()?;
    }
    let mut tally = super::bill::Tally::new(target.billed(), matches!(target, Target::Mock { .. }), &messages);
    let mut on = |e: Event| {
        tally.see(&e);
        on(e)
    };
    match &target {
        Target::Mock { thinking, .. } => mock_stream(*thinking && opts.thinking != Some(false), &messages, &opts, &mut on).await,
        Target::Cloud { model, key } => {
            let client = reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(20))
                .read_timeout(Duration::from_secs(600))
                .timeout(Duration::from_secs(1200))
                .build()
                .map_err(|e| e.to_string())?;
            let send = |opts: &Options| {
                let req = if model.service == Service::Anthropic {
                    let betas = anthropic_betas(model, opts);
                    let req = client.post(format!("{}/messages", model.service.base_url())).header("x-api-key", key.as_str()).header("anthropic-version", ANTHROPIC_VERSION);
                    if betas.is_empty() { req } else { req.header("anthropic-beta", betas.join(",")) }
                } else {
                    client.post(format!("{}/chat/completions", model.service.base_url())).bearer_auth(key)
                };
                req.header("Accept", "text/event-stream").json(&body(&target, &messages, opts)).send()
            };
            let mut opts = opts;
            if fixed_reasoning(&model.api_model) {
                opts.thinking = None;
            }
            let mut opts = level_for(model, opts);
            if opts.effort.as_deref().is_some_and(|e| fixed_effort(&model.api_model, e)) {
                opts.effort = None;
            }
            // a rate limit, a moment's outage or a dropped connection before anything was shown is
            // asked again (a tool exchange sends several requests in a row)
            let mut attempt = 0;
            loop {
                let mut shown = false;
                let mut retry_after = None;
                let result = async {
                    let mut resp = send(&opts).await.map_err(|_| failure::NETWORK.to_string())?;
                    if !opts.single_attempt && resp.status() == 400 && effort_sent(model, &opts) {
                        // a level the model doesn't take: again at its own level
                        let refused = opts.effort.take().unwrap_or_default();
                        resp = send(&opts).await.map_err(|_| failure::NETWORK.to_string())?;
                        if cfg!(test) {
                            eprintln!("[cloud] {} 不接受思考强度 {refused}（去掉后 HTTP {}）", model.api_model, resp.status());
                        }
                        if resp.status() == 200 {
                            remember(&FIXED_EFFORT, &format!("{}#{refused}", model.api_model));
                        }
                    }
                    if !opts.single_attempt && resp.status() == 400 && switch_sent(model, &opts) {
                        // reasoning that can't be switched: again with the model's own setting
                        opts.thinking = None;
                        resp = send(&opts).await.map_err(|_| failure::NETWORK.to_string())?;
                        if resp.status() == 200 {
                            remember(&FIXED_REASONING, &model.api_model);
                        }
                    }
                    if resp.status() != 200 {
                        let status = resp.status().as_u16();
                        retry_after = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse::<u64>().ok());
                        let text = if cfg!(test) || status == 400 { resp.text().await.unwrap_or_default() } else { String::new() };
                        if cfg!(test) && !opts.single_attempt {
                            eprintln!("[cloud] HTTP {status}: {}", text.chars().take(2000).collect::<String>());
                        }
                        if status == 400 && inspected(&text) {
                            return Err(failure::INSPECTED.to_string());
                        }
                        if status == 400 && out_of_credit(&text) {
                            return Err(failure::CREDITS.to_string());
                        }
                        return Err(http_failure(status).to_string());
                    }
                    let sse = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).is_some_and(|t| t.to_lowercase().starts_with("text/event-stream"));
                    if !sse {
                        return Err(failure::RESPONSE.to_string());
                    }
                    let parser = match model.service {
                        Service::Anthropic => Parser::new(Flavor::Anthropic),
                        Service::Google => Parser::new(Flavor::Cloud).google(),
                        _ => Parser::new(Flavor::Cloud),
                    };
                    let mut watch = |e: Event| {
                        shown |= matches!(e, Event::Reasoning(_) | Event::Content(_) | Event::ToolCalls(_));
                        on(e)
                    };
                    read_sse(resp, parser, &mut watch).await
                }
                .await;
                match result {
                    Err(e) if !opts.single_attempt && !shown && attempt < RETRIES && transient(&e) => {
                        if cfg!(test) {
                            eprintln!("[cloud] {e} — asking again ({})", attempt + 1);
                        }
                        on(Event::Queued(true));
                        tokio::time::sleep(backoff(attempt, retry_after)).await;
                        on(Event::Queued(false));
                        attempt += 1;
                    }
                    r => return r,
                }
            }
        }
    }
}

/// The body carries a thinking switch a model set as 能开关 may still turn down (OpenAI's / Google's
/// `reasoning_effort`, Anthropic's `disabled`, Aliyun's `enable_thinking`): a 400 is worth asking again without it.
fn switch_sent(model: &CloudModel, opts: &Options) -> bool {
    model.thinking == Think::Switch
        && match model.service {
            Service::Aliyun => opts.thinking.is_some(),
            Service::OpenAi | Service::Google | Service::Anthropic => opts.thinking == Some(false),
            Service::DeepSeek | Service::Meta => false,
        }
}

/// The body carries a thinking level.
fn effort_sent(model: &CloudModel, opts: &Options) -> bool {
    effort_of(model, opts).is_some()
}

/// Aliyun's content check (`data_inspection_failed`; DataInspectionFailed on its own API).
fn inspected(error_body: &str) -> bool {
    // or only its words: "Output data may contain inappropriate content."
    error_body.contains("data_inspection_failed") || error_body.contains("DataInspectionFailed") || error_body.contains("may contain inappropriate content")
}

/// Anthropic says an empty balance with a 400 ("Your credit balance is too low to access the Anthropic API"), not a 402:
/// without this it reads as a model that takes no tools.
fn out_of_credit(error_body: &str) -> bool {
    error_body.contains("credit balance is too low")
}

/// Cloud models that turned down a request for its thinking switch / a level, "model#level" (this run of the app).
static FIXED_REASONING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
static FIXED_EFFORT: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn listed(list: &std::sync::Mutex<Vec<String>>, api_model: &str) -> bool {
    list.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|m| m == api_model)
}

fn remember(list: &std::sync::Mutex<Vec<String>>, api_model: &str) {
    let mut l = list.lock().unwrap_or_else(|e| e.into_inner());
    if !l.iter().any(|m| m == api_model) {
        l.push(api_model.to_string());
    }
}

fn fixed_reasoning(api_model: &str) -> bool {
    listed(&FIXED_REASONING, api_model)
}

fn fixed_effort(api_model: &str, level: &str) -> bool {
    listed(&FIXED_EFFORT, &format!("{api_model}#{level}"))
}

#[cfg(test)]
mod tests;
