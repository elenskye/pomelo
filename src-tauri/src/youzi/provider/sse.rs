//! Server-sent events → `Event`s: byte-based framing, OpenAI-style chunks and Anthropic's events, tool calls put together (rules: provider.rs).

use super::*;

pub(super) async fn read_sse(mut resp: reqwest::Response, mut p: Parser, on: &mut (impl FnMut(Event) + Send)) -> Result<(), String> {
    loop {
        let chunk = match resp.chunk().await {
            Ok(Some(c)) => c,
            Ok(None) => break,
            Err(e) => {
                if cfg!(test) {
                    eprintln!("[cloud] the stream broke off: {e:?}");
                }
                return Err(failure::INTERRUPTED.into());
            }
        };
        for e in p.push(&chunk)? {
            on(e);
        }
        if p.done {
            break;
        }
    }
    for e in p.finish()? {
        on(e);
    }
    if cfg!(test) && p.verdict().is_err() {
        eprintln!("[cloud] the stream ended without a finish (done {}, finish seen {})", p.done, p.saw_finish);
    }
    p.verdict()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    /// OpenAI-style chat completion chunks.
    Cloud,
    /// Messages API events (message_start … message_stop).
    Anthropic,
}

/// An Anthropic content block being streamed.
pub(super) struct Block {
    kind: String,
    /// text / thinking so far; tool_use: the input JSON so far.
    text: String,
    signature: String,
    /// The block as it started (id, name, redacted data…).
    start: Value,
}

/// SSE → events. Lines are split on bytes (a newline never sits inside a UTF-8 sequence); a blank
/// line ends an event; `data:` lines join with "\n"; comments and other fields are ignored.
pub struct Parser {
    flavor: Flavor,
    line: Vec<u8>,
    payload: Vec<String>,
    payload_bytes: usize,
    pub done: bool,
    saw_finish: bool,
    /// Tool calls being streamed, by their `index`.
    calls: Vec<ToolCall>,
    /// `reasoning_details` blocks so far (fragments of one block joined) and their size;
    /// Anthropic: the response's finished content blocks, in order.
    details: Vec<Value>,
    details_bytes: usize,
    /// Google: each call's `extra_content` (by `index`); its stream may end without [DONE].
    google: bool,
    extras: Vec<Option<Value>>,
    /// Anthropic: the block being streamed, the prompt size from message_start, and whether text /
    /// thinking was already shown (a later block starts on a new paragraph).
    block: Option<Block>,
    prompt: i64,
    /// Anthropic: the cache's reads and writes within `prompt`.
    cached: i64,
    written: i64,
    shown: (bool, bool),
    /// OpenAI-style content not shown yet: a tail that may start a tool call written as text (`textcalls`), then
    /// that block itself; `recovered`: calls came from it (the finish becomes tool_calls).
    hold: String,
    leak: Option<String>,
    recovered: bool,
}

impl Parser {
    pub fn new(flavor: Flavor) -> Self {
        Parser {
            flavor,
            line: vec![],
            payload: vec![],
            payload_bytes: 0,
            done: false,
            saw_finish: false,
            calls: vec![],
            details: vec![],
            details_bytes: 0,
            google: false,
            extras: vec![],
            block: None,
            prompt: 0,
            cached: 0,
            written: 0,
            shown: (false, false),
            hold: String::new(),
            leak: None,
            recovered: false,
        }
    }

    pub fn google(mut self) -> Self {
        self.google = true;
        self
    }

    /// A piece of OpenAI-style content: shown unless it may begin (or is inside) a tool call written as text.
    fn content(&mut self, t: &str, out: &mut Vec<Event>) {
        if let Some(block) = self.leak.as_mut() {
            block.push_str(t);
            if block.len() > textcalls::LIMIT {
                out.push(Event::Content(std::mem::take(block)));
                self.leak = None;
            }
            return;
        }
        self.hold.push_str(t);
        if let Some(at) = textcalls::start(&self.hold) {
            if at > 0 {
                out.push(Event::Content(self.hold[..at].into()));
            }
            self.leak = Some(self.hold[at..].into());
            self.hold.clear();
            return;
        }
        let cut = self.hold.len() - textcalls::partial(&self.hold);
        if cut > 0 {
            out.push(Event::Content(self.hold.drain(..cut).collect()));
        }
    }

    /// End of the content: what was held back shows; a tool-call block becomes calls (or shows as it was).
    fn settle(&mut self, out: &mut Vec<Event>) {
        if !self.hold.is_empty() {
            out.push(Event::Content(std::mem::take(&mut self.hold)));
        }
        let Some(block) = self.leak.take() else { return };
        match textcalls::parse(&block) {
            Some(calls) if self.calls.iter().all(|c| c.name.is_empty()) => {
                self.calls = calls;
                self.recovered = true;
            }
            _ => out.push(Event::Content(block)),
        }
    }

    /// The reasoning blocks, then the finished tool calls, once (unnamed fragments dropped).
    fn take_calls(&mut self) -> Vec<Event> {
        let mut out = vec![];
        self.settle(&mut out);
        let extras = std::mem::take(&mut self.extras);
        let mut calls: Vec<ToolCall> = vec![];
        for (i, c) in std::mem::take(&mut self.calls).into_iter().enumerate() {
            if c.name.is_empty() {
                continue;
            }
            if let Some(x) = extras.get(i).cloned().flatten() {
                self.details.push(json!({ "type": EXTRA, "index": calls.len(), "extra_content": x }));
            }
            calls.push(c);
        }
        if !self.details.is_empty() {
            out.push(Event::ReasoningDetails(std::mem::take(&mut self.details)));
        }
        if !calls.is_empty() {
            out.push(Event::ToolCalls(calls));
        }
        out
    }

    /// A streamed piece of a reasoning block: the next piece of the same block (same type and index,
    /// no other id) joins its text; anything else starts a block.
    fn add_detail(&mut self, d: &Value) -> Result<(), String> {
        self.details_bytes += d.to_string().len();
        if self.details_bytes > FRAME_LIMIT {
            return Err(failure::TOO_LARGE.into());
        }
        if let Some(last) = self.details.last_mut() {
            let same = d.get("index").is_some_and(|i| !i.is_null()) && last.get("index") == d.get("index") && last.get("type") == d.get("type") && (d["id"].is_null() || last["id"] == d["id"]);
            if same {
                for (k, v) in d.as_object().into_iter().flatten() {
                    match (k.as_str(), v.as_str()) {
                        ("text" | "summary" | "data", Some(piece)) => last[k] = json!(format!("{}{piece}", last[k].as_str().unwrap_or(""))),
                        _ if !v.is_null() => last[k] = v.clone(),
                        _ => {}
                    }
                }
                return Ok(());
            }
        }
        self.details.push(d.clone());
        Ok(())
    }

    fn add_call_delta(&mut self, d: &Value) -> Result<(), String> {
        let i = d["index"].as_u64().map_or(self.calls.len().saturating_sub(usize::from(d.get("id").is_none())), |i| i as usize);
        if i > 64 {
            return Err(failure::TOO_LARGE.into());
        }
        if self.calls.len() <= i {
            self.calls.resize(i + 1, ToolCall::default());
        }
        if self.google {
            if let Some(x) = d.get("extra_content").filter(|x| x.is_object()) {
                if self.extras.len() <= i {
                    self.extras.resize(i + 1, None);
                }
                self.extras[i] = Some(x.clone());
            }
        }
        let c = &mut self.calls[i];
        if let Some(id) = d["id"].as_str().filter(|s| !s.is_empty()) {
            c.id = id.into();
        }
        if let Some(n) = d["function"]["name"].as_str() {
            c.name.push_str(n);
        }
        if let Some(a) = d["function"]["arguments"].as_str() {
            c.arguments.push_str(a);
        }
        Ok(())
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Event>, String> {
        let mut out = vec![];
        for &b in bytes {
            if self.done {
                break;
            }
            if b != b'\n' {
                self.line.push(b);
                if self.line.len() > FRAME_LIMIT {
                    return Err(failure::TOO_LARGE.into());
                }
                continue;
            }
            if self.line.last() == Some(&b'\r') {
                self.line.pop();
            }
            let text = String::from_utf8_lossy(&self.line).into_owned();
            self.line.clear();
            if text.is_empty() {
                out.extend(self.emit()?);
            } else {
                self.read(&text)?;
            }
        }
        Ok(out)
    }

    /// End of body: a last unterminated line / event still counts.
    pub fn finish(&mut self) -> Result<Vec<Event>, String> {
        if self.done {
            return Ok(vec![]);
        }
        if !self.line.is_empty() {
            if self.line.last() == Some(&b'\r') {
                self.line.pop();
            }
            let text = String::from_utf8_lossy(&self.line).into_owned();
            self.line.clear();
            self.read(&text)?;
        }
        let mut out = self.emit()?;
        out.extend(self.take_calls());
        Ok(out)
    }

    pub fn verdict(&self) -> Result<(), String> {
        if (self.done || self.google) && self.saw_finish { Ok(()) } else { Err(failure::INTERRUPTED.into()) }
    }

    fn read(&mut self, text: &str) -> Result<(), String> {
        let Some(data) = text.strip_prefix("data:") else { return Ok(()) };
        let data = data.strip_prefix(' ').unwrap_or(data);
        self.payload_bytes += data.len();
        if self.payload_bytes > FRAME_LIMIT {
            return Err(failure::TOO_LARGE.into());
        }
        self.payload.push(data.trim_end().to_string());
        Ok(())
    }

    fn emit(&mut self) -> Result<Vec<Event>, String> {
        if self.payload.is_empty() {
            return Ok(vec![]);
        }
        let text = self.payload.join("\n");
        self.payload.clear();
        self.payload_bytes = 0;
        if text.trim() == "[DONE]" {
            self.done = true;
            return Ok(self.take_calls());
        }
        let v: Value = serde_json::from_str(&text).map_err(|_| failure::RESPONSE.to_string())?;
        if let Some(e) = v.get("error").filter(|e| !e.is_null()) {
            if cfg!(test) {
                eprintln!("[cloud] error in the stream: {}", text.chars().take(2000).collect::<String>());
            }
            // a status in the stream (429: a burst limit), and Alibaba's content check (on the output
            // too: it can come after the reasoning has begun)
            if inspected(&text) {
                return Err(failure::INSPECTED.into());
            }
            let code = e["code"].as_u64().or_else(|| e["code"].as_str().and_then(|c| c.parse().ok())).map_or(500, |c| c as u16);
            return Err(http_failure(code).into());
        }
        if self.flavor == Flavor::Anthropic {
            return self.anthropic(&v);
        }
        let mut out = vec![];
        for c in v["choices"].as_array().into_iter().flatten() {
            if c.get("index").and_then(Value::as_i64).is_some_and(|i| i != 0) {
                continue;
            }
            let reason = c["finish_reason"].as_str();
            if reason.is_some_and(|r| ["error", "aborted", "insufficient_system_resource"].contains(&r)) {
                return Err(failure::INTERRUPTED.into());
            }
            let d = &c["delta"];
            let reasoning = d["reasoning_content"].as_str().or(d["reasoning"].as_str());
            if let Some(r) = reasoning.filter(|s| !s.is_empty()) {
                out.push(Event::Reasoning(r.into()));
            }
            if let Some(t) = d["content"].as_str().filter(|s| !s.is_empty()) {
                self.content(t, &mut out);
            }
            for call in d["tool_calls"].as_array().into_iter().flatten() {
                self.add_call_delta(call)?;
            }
            for detail in d["reasoning_details"].as_array().into_iter().flatten() {
                self.add_detail(detail)?;
            }
            if let Some(r) = reason {
                if self.saw_finish {
                    continue;
                }
                // fixed reasons only: arbitrary server text never reaches stored data
                if !["stop", "length", "content_filter", "tool_calls"].contains(&r) {
                    return Err(failure::RESPONSE.into());
                }
                self.saw_finish = true;
                out.extend(self.take_calls());
                out.push(Event::Finished(if self.recovered && r == "stop" { "tool_calls" } else { r }.into()));
            }
        }
        let pair = match (v["usage"]["prompt_tokens"].as_i64(), v["usage"]["completion_tokens"].as_i64()) {
            (Some(p), Some(c)) => Some((p, c)),
            _ => None,
        };
        if let Some((p, c)) = pair.filter(|(p, c)| *p >= 0 && *c >= 0) {
            // the cache's share: OpenAI-style `prompt_tokens_details.cached_tokens`, DeepSeek `prompt_cache_hit_tokens`
            let u = &v["usage"];
            let cached = u["prompt_tokens_details"]["cached_tokens"].as_i64().or_else(|| u["prompt_cache_hit_tokens"].as_i64()).unwrap_or(0).clamp(0, p);
            out.push(Event::Usage { prompt: p, completion: c, cached, written: 0 });
        }
        Ok(out)
    }

    /// One Messages API event. Finished blocks collect in `details` (what goes back verbatim);
    /// a `fallback` block (another model took over mid-reply) leaves only the text before it.
    fn anthropic(&mut self, v: &Value) -> Result<Vec<Event>, String> {
        let mut out = vec![];
        let input = |u: &Value| ["input_tokens", "cache_creation_input_tokens", "cache_read_input_tokens"].iter().filter_map(|k| u[*k].as_i64()).sum::<i64>();
        match v["type"].as_str().unwrap_or("") {
            "message_start" => {
                let u = &v["message"]["usage"];
                self.prompt = input(u);
                self.cached = u["cache_read_input_tokens"].as_i64().unwrap_or(0);
                self.written = u["cache_creation_input_tokens"].as_i64().unwrap_or(0);
            }
            "content_block_start" => {
                let b = &v["content_block"];
                let kind = b["type"].as_str().unwrap_or("").to_string();
                let text = b[if kind == "thinking" { "thinking" } else { "text" }].as_str().unwrap_or("").to_string();
                self.block = Some(Block { kind, text: String::new(), signature: b["signature"].as_str().unwrap_or("").into(), start: b.clone() });
                if !text.is_empty() {
                    out.extend(self.anthropic_piece(&text));
                }
            }
            "content_block_delta" => {
                let d = &v["delta"];
                match d["type"].as_str().unwrap_or("") {
                    "text_delta" => out.extend(self.anthropic_piece(d["text"].as_str().unwrap_or(""))),
                    "thinking_delta" => out.extend(self.anthropic_piece(d["thinking"].as_str().unwrap_or(""))),
                    "signature_delta" => {
                        if let Some(b) = self.block.as_mut() {
                            b.signature.push_str(d["signature"].as_str().unwrap_or(""));
                        }
                    }
                    "input_json_delta" => {
                        if let Some(b) = self.block.as_mut() {
                            b.text.push_str(d["partial_json"].as_str().unwrap_or(""));
                        }
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let Some(b) = self.block.take() else { return Ok(out) };
                let done = match b.kind.as_str() {
                    "text" if !b.text.is_empty() => Some(json!({ "type": "text", "text": b.text })),
                    "thinking" => Some(json!({ "type": "thinking", "thinking": b.text, "signature": b.signature })),
                    "redacted_thinking" => Some(b.start),
                    "tool_use" => {
                        let arguments = if b.text.trim().is_empty() { "{}".to_string() } else { b.text };
                        let input = serde_json::from_str::<Value>(&arguments).ok().filter(Value::is_object).unwrap_or_else(|| json!({}));
                        self.calls.push(ToolCall { id: b.start["id"].as_str().unwrap_or("").into(), name: b.start["name"].as_str().unwrap_or("").into(), arguments });
                        Some(json!({ "type": "tool_use", "id": b.start["id"], "name": b.start["name"], "input": input }))
                    }
                    "fallback" => {
                        self.details.retain(|d| d["type"] == "text");
                        self.calls.clear();
                        None
                    }
                    _ => None,
                };
                if let Some(d) = done {
                    self.details_bytes += d.to_string().len();
                    if self.details_bytes > FRAME_LIMIT {
                        return Err(failure::TOO_LARGE.into());
                    }
                    self.details.push(d);
                }
            }
            "message_delta" => {
                let u = &v["usage"];
                if input(u) > 0 {
                    self.prompt = input(u);
                    self.cached = u["cache_read_input_tokens"].as_i64().unwrap_or(self.cached);
                    self.written = u["cache_creation_input_tokens"].as_i64().unwrap_or(self.written);
                }
                if let Some(r) = v["delta"]["stop_reason"].as_str() {
                    if !self.saw_finish {
                        self.saw_finish = true;
                        // fixed reasons only: arbitrary server text never reaches stored data
                        let reason = match r {
                            "max_tokens" | "model_context_window_exceeded" => "length",
                            "tool_use" => "tool_calls",
                            "refusal" => "content_filter",
                            _ => "stop",
                        };
                        out.extend(self.take_calls());
                        out.push(Event::Finished(reason.into()));
                    }
                }
                if let Some(c) = u["output_tokens"].as_i64().filter(|c| *c >= 0) {
                    out.push(Event::Usage { prompt: self.prompt, completion: c, cached: self.cached, written: self.written });
                }
            }
            "message_stop" => self.done = true,
            _ => {} // ping and newer events
        }
        Ok(out)
    }

    /// Streamed text or thinking: shown as it comes (a later block of the same kind starts a new
    /// paragraph), kept for the block.
    fn anthropic_piece(&mut self, piece: &str) -> Vec<Event> {
        let Some(b) = self.block.as_mut() else { return vec![] };
        if piece.is_empty() || !(b.kind == "text" || b.kind == "thinking") {
            return vec![];
        }
        let thinking = b.kind == "thinking";
        let first = b.text.is_empty();
        b.text.push_str(piece);
        let shown = if thinking { &mut self.shown.1 } else { &mut self.shown.0 };
        let mut out = vec![];
        if first && *shown {
            out.push(if thinking { Event::Reasoning("\n\n".into()) } else { Event::Content("\n\n".into()) });
        }
        *shown = true;
        out.push(if thinking { Event::Reasoning(piece.into()) } else { Event::Content(piece.into()) });
        out
    }
}
