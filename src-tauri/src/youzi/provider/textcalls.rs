//! Tool calls a model wrote into its reply as text (DeepSeek, now and then, after a few rounds of real calls):
//! `<|open|>tools<|sep|><|open|>call tool="pomelo_finance" index="1"<|sep|><|open|>argument key="view"
//! type="string"<|sep|>entries<|close|>argument<|sep|><|close|>call<|sep|>…<|close|>tools<|sep|>` (bars may be
//! full-width). Held back from the stream and run as calls; anything that doesn't parse shows as it came.

use super::ToolCall;
use serde_json::{json, Map, Value};

const MARKS: [&str; 2] = ["<|open|>tools", "<｜open｜>tools"];
/// A block longer than this is not a tool call: it shows.
pub const LIMIT: usize = 64 * 1024;

pub fn start(s: &str) -> Option<usize> {
    let dsml = s.char_indices().filter(|(_, c)| *c == '<').map(|(i, _)| i).find(|&i| dsml_open(&s[i..]) == Some(true));
    MARKS.iter().filter_map(|m| s.find(m)).chain(dsml).min()
}

/// The other markup (DeepSeek V4.1): `<｜｜DSML｜｜ calls>` `<｜｜DSML｜｜ invoke name="pomelo_notes">`
/// `<｜｜DSML｜｜ parameter name="view" string="true">recent</｜｜DSML｜｜ parameter>` … (one or two bars, either width).
/// Some(true): `tail` opens such a tag; Some(false): it may, once more comes; None: it doesn't.
fn dsml_open(tail: &str) -> Option<bool> {
    let rest = tail.strip_prefix('<')?.trim_start_matches(['|', '｜']);
    if rest.len() < tail.len() - 1 && rest.starts_with("DSML") {
        return Some(true);
    }
    "DSML".starts_with(rest).then_some(false)
}

/// Bytes at the end of `s` that could be the start of a mark (held back until the next piece).
pub fn partial(s: &str) -> usize {
    let from = s.len().saturating_sub(MARKS[1].len());
    s.char_indices().filter(|(i, c)| *i >= from && *c == '<').map(|(i, _)| &s[i..]).find(|tail| MARKS.iter().any(|m| m.starts_with(tail)) || dsml_open(tail).is_some()).map_or(0, str::len)
}

pub fn parse(block: &str) -> Option<Vec<ToolCall>> {
    if block.contains("DSML") {
        return parse_dsml(block);
    }
    let b = block.replace('｜', "|");
    let mut out = vec![];
    for part in b.split("<|open|>call ").skip(1) {
        let (head, body) = part.split_once("<|sep|>")?;
        let name = attr(head, "tool")?;
        let body = body.split("<|close|>call").next().unwrap_or(body);
        let mut args = Map::new();
        for a in body.split("<|open|>argument ").skip(1) {
            let (head, rest) = a.split_once("<|sep|>")?;
            let (raw, _) = rest.split_once("<|close|>argument")?;
            let value = match attr(head, "type") {
                None | Some("string") => json!(raw),
                _ => serde_json::from_str(raw.trim()).unwrap_or_else(|_| json!(raw)),
            };
            args.insert(attr(head, "key")?.into(), value);
        }
        out.push(ToolCall { id: format!("txtcall{:02}", out.len() + 1), name: name.into(), arguments: Value::Object(args).to_string() });
    }
    (!out.is_empty()).then_some(out)
}

fn parse_dsml(block: &str) -> Option<Vec<ToolCall>> {
    // one plain bar, no space after the tag's name part: `<|DSML|invoke name="…">`
    let mut b = block.replace('｜', "|");
    while b.contains("||") {
        b = b.replace("||", "|");
    }
    while b.contains("|DSML| ") {
        b = b.replace("|DSML| ", "|DSML|");
    }
    let mut out = vec![];
    for part in b.split("<|DSML|invoke ").skip(1) {
        let (head, body) = part.split_once('>')?;
        let name = attr(head, "name")?;
        let body = body.split("</|DSML|invoke>").next().unwrap_or(body);
        let mut args = Map::new();
        for p in body.split("<|DSML|parameter ").skip(1) {
            let (head, rest) = p.split_once('>')?;
            let (raw, _) = rest.split_once("</|DSML|parameter>")?;
            let value = match attr(head, "string") {
                Some("false") => serde_json::from_str(raw.trim()).unwrap_or_else(|_| json!(raw)),
                _ => json!(raw),
            };
            args.insert(attr(head, "name")?.into(), value);
        }
        out.push(ToolCall { id: format!("txtcall{:02}", out.len() + 1), name: name.into(), arguments: Value::Object(args).to_string() });
    }
    (!out.is_empty()).then_some(out)
}

fn attr<'a>(head: &'a str, key: &str) -> Option<&'a str> {
    let at = head.find(&format!("{key}=\""))? + key.len() + 2;
    let len = head[at..].find('"')?;
    Some(&head[at..at + len]).filter(|v| !v.is_empty())
}
