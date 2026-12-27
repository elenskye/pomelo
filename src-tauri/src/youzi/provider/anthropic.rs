//! Anthropic's Messages API: the request body (system part, tool results, thinking, cache breakpoints) and its beta headers (rules: provider.rs).

use super::*;

pub(crate) const ANTHROPIC_VERSION: &str = "2023-06-01";
/// Before a conversation 柚子 opened (or a cut history that starts with a reply).
const SPEAK_FIRST: &str = "（你先说）";
/// `thinking.block_binding` (keep going without the blocks a changed request no longer fits).
pub(super) const BETA_BINDING: &str = "thinking-binding-controls-2026-08-01";
/// `fallbacks: "default"`: a classifier decline is answered by the model Anthropic picks.
pub(crate) const BETA_FALLBACK: &str = "server-side-fallback-2026-07-01";
/// Models documented to take `fallbacks: "default"` on the Claude API.
pub(crate) const FALLBACK_MODELS: &[&str] =&["claude-fable-5-1", "claude-fable-5", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-5"];

/// Thinking is on for this request (a 能开关 model unless asked not to; None = on, as the newer
/// models' own default and as a model that turned `disabled` down needs).
pub(super) fn anthropic_thinks(model: &CloudModel, opts: &Options) -> bool {
    match model.thinking {
        Think::Never => false,
        Think::Always => true,
        Think::Switch => opts.thinking != Some(false),
    }
}

/// The `anthropic-beta` header the body needs (empty = none).
pub(super) fn anthropic_betas(model: &CloudModel, opts: &Options) -> Vec<&'static str> {
    let mut b = vec![];
    if anthropic_thinks(model, opts) {
        b.push(BETA_BINDING);
    }
    if FALLBACK_MODELS.contains(&model.api_model.as_str()) {
        b.push(BETA_FALLBACK);
    }
    b
}

/// An assistant message's content blocks: the response's own blocks when they hold its calls,
/// else rebuilt (text, then tool_use).
pub(super) fn anthropic_assistant(m: &Msg) -> Vec<Value> {
    let own = !m.reasoning_details.is_empty()
        && m.reasoning_details.iter().all(|b| b["type"].is_string() && b["type"] != EXTRA)
        && m.tool_calls.iter().all(|c| m.reasoning_details.iter().any(|b| b["type"] == "tool_use" && b["id"] == c.id.as_str()));
    if own {
        return m.reasoning_details.clone();
    }
    let mut blocks = vec![];
    if !m.content.trim().is_empty() {
        blocks.push(json!({ "type": "text", "text": m.content }));
    }
    for c in &m.tool_calls {
        let input = serde_json::from_str::<Value>(&c.arguments).ok().filter(Value::is_object).unwrap_or_else(|| json!({}));
        blocks.push(json!({ "type": "tool_use", "id": c.id, "name": c.name, "input": input }));
    }
    blocks
}

/// A breakpoint on a message's last content block (a plain text turns into one block).
pub(super) fn cache_last_block(msg: &mut Value) {
    if let Some(t) = msg["content"].as_str().map(str::to_string) {
        msg["content"] = json!([{ "type": "text", "text": t }]);
    }
    if let Some(last) = msg["content"].as_array_mut().and_then(|a| a.last_mut()) {
        last["cache_control"] = json!({ "type": "ephemeral" });
    }
}

pub(super) fn anthropic_body(model: &CloudModel, messages: &[Msg], opts: &Options, max: i64) -> Value {
    let lead = messages.iter().take_while(|m| m.role == "system").count();
    let system: Vec<&str> = messages[..lead].iter().map(|m| m.content.as_str()).filter(|s| !s.trim().is_empty()).collect();
    let marked = !opts.one_off && messages.iter().any(|m| m.cache);
    let mut out: Vec<Value> = vec![];
    let mut results: Vec<Value> = vec![];
    let flush = |out: &mut Vec<Value>, results: &mut Vec<Value>| {
        if !results.is_empty() {
            out.push(json!({ "role": "user", "content": std::mem::take(results) }));
        }
    };
    for m in &messages[lead..] {
        if m.role == "tool" {
            let mut r = json!({ "type": "tool_result", "tool_use_id": m.tool_call_id.as_deref().unwrap_or("") });
            if !m.content.is_empty() {
                r["content"] = json!(m.content);
            }
            results.push(r);
            continue;
        }
        // images looked at during a tool exchange go with its results (one user turn)
        if m.role == "user" && !m.images.is_empty() && !results.is_empty() {
            results.extend(m.images.iter().map(|i| json!({ "type": "image", "source": { "type": "base64", "media_type": i.media_type, "data": i.data } })));
            results.push(json!({ "type": "text", "text": m.content }));
            continue;
        }
        flush(&mut out, &mut results);
        let before = out.len();
        if m.role == "assistant" {
            let blocks = anthropic_assistant(m);
            if !blocks.is_empty() {
                // the conversation must start with the user: 柚子's greeting, or a reply first after a history cut
                if out.is_empty() {
                    out.push(json!({ "role": "user", "content": SPEAK_FIRST }));
                }
                out.push(json!({ "role": "assistant", "content": blocks }));
            }
        } else if !m.images.is_empty() {
            let mut blocks: Vec<Value> = m.images.iter().map(|i| json!({ "type": "image", "source": { "type": "base64", "media_type": i.media_type, "data": i.data } })).collect();
            blocks.push(json!({ "type": "text", "text": m.content }));
            out.push(json!({ "role": "user", "content": blocks }));
        } else if !m.content.trim().is_empty() {
            out.push(json!({ "role": "user", "content": m.content }));
        }
        if marked && m.cache && out.len() > before {
            cache_last_block(out.last_mut().expect("pushed"));
        }
    }
    flush(&mut out, &mut results);
    let mut b = json!({ "model": model.api_model, "max_tokens": max, "messages": out, "stream": true });
    if !opts.one_off && !marked {
        b["cache_control"] = json!({ "type": "ephemeral" });
    }
    if marked && !system.is_empty() {
        // the system part as blocks, a breakpoint after the last marked one
        let last = messages[..lead].iter().rposition(|m| m.cache && !m.content.trim().is_empty());
        let blocks: Vec<Value> = messages[..lead]
            .iter()
            .enumerate()
            .filter(|(_, m)| !m.content.trim().is_empty())
            .map(|(i, m)| if Some(i) == last { json!({ "type": "text", "text": m.content, "cache_control": { "type": "ephemeral" } }) } else { json!({ "type": "text", "text": m.content }) })
            .collect();
        b["system"] = json!(blocks);
    } else if !system.is_empty() {
        b["system"] = json!(system.join("\n\n"));
    }
    if anthropic_thinks(model, opts) {
        b["thinking"] = json!({ "type": "adaptive", "display": "summarized", "block_binding": { "prefix_mismatch_behavior": "drop_block" } });
        if let Some(e) = effort_of(model, opts) {
            b["output_config"] = json!({ "effort": e });
        }
    } else if model.thinking == Think::Switch {
        b["thinking"] = json!({ "type": "disabled" });
    }
    if FALLBACK_MODELS.contains(&model.api_model.as_str()) {
        b["fallbacks"] = json!("default");
    }
    if !opts.tools.is_empty() {
        let tools: Vec<Value> = opts
            .tools
            .iter()
            .map(|t| {
                let f = &t["function"];
                let mut tool = json!({ "name": f["name"], "input_schema": f.get("parameters").filter(|p| p.is_object()).cloned().unwrap_or_else(|| json!({ "type": "object", "properties": {} })) });
                if let Some(d) = f["description"].as_str() {
                    tool["description"] = json!(d);
                }
                tool
            })
            .collect();
        b["tools"] = json!(tools);
        if opts.no_calls {
            b["tool_choice"] = json!({ "type": "none" });
        }
    }
    b
}
