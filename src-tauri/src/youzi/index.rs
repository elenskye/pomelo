//! Cutting text into passages for vectors, and what a retrieved passage is:
//! - `split` packs sentences and lines into passages of about 240 estimated tokens (a short last sentence is repeated
//!   at the start of the next); `halve` cuts one the embedding service refuses as too long. The 知识库 (knowledge.rs:
//!   `pieces`, at most `MAX_CHUNKS` a file) and search.db's records (search/text.rs) cut this way.
//!   `CHUNKS` is the version of these rules for the 知识库's vectors (search.db `kb_docs.chunk_version`): bump it when
//!   they change and every file is built again.
//! - Retrieval keeps at most `LIMIT` passages: a pool of `POOL` ≥ `POOL_MIN` by similarity reordered by the rerank model,
//!   or without it the best ≥ `MIN_SCORE` (knowledge.rs `retrieve`). A `Passage` carries its 知识库 source for its
//!   citation (cite.rs) and is kept with the run (`run_passages`, reading.rs).

use super::files::Segment;
use serde::{Deserialize, Serialize};

const TARGET: i64 = 240;
const MAXIMUM: i64 = 320;
pub const MAX_CHUNKS: usize = 5000;
pub const CHUNKS: i64 = 1;
pub const LIMIT: usize = 6;
pub const MIN_SCORE: f32 = 0.35;
/// The pool the rerank model reorders, in one request.
pub const POOL: usize = super::rerank::CANDIDATES;
pub const POOL_MIN: f32 = 0.30;

// ---------- chunking ----------

fn est(s: &str) -> i64 {
    super::context::estimate(s)
}

/// Sentences: ends after a line break, 。！？；, or .!?; followed by whitespace.
fn sentences(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut cur = String::new();
    for (i, c) in chars.iter().enumerate() {
        cur.push(*c);
        let next = chars.get(i + 1).copied().unwrap_or(' ');
        if *c == '\n' || "。！？；".contains(*c) || (".!?;".contains(*c) && next.is_whitespace()) {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Windows of about TARGET tokens, ending at a space when one is near.
fn hard_split(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut start = 0;
    while start < chars.len() {
        let (mut end, mut wide, mut other) = (start, 0i64, 0i64);
        while end < chars.len() {
            let w = super::context::is_wide(chars[end]);
            let tokens = wide + i64::from(w) + (other + i64::from(!w) + 2) / 3;
            if tokens > TARGET && end > start {
                break;
            }
            if w {
                wide += 1;
            } else {
                other += 1;
            }
            end += 1;
        }
        if end < chars.len() {
            if let Some(sp) = chars[start..end].iter().rposition(|c| c.is_whitespace()) {
                if sp > (end - start) / 2 {
                    end = start + sp + 1;
                }
            }
        }
        out.push(chars[start..end].iter().collect());
        start = end;
    }
    out
}

pub fn split(text: &str) -> Vec<String> {
    let mut units = vec![];
    for u in sentences(text) {
        if est(&u) <= MAXIMUM {
            units.push(u);
        } else {
            units.extend(hard_split(&u));
        }
    }
    let mut out: Vec<String> = vec![];
    let (mut cur, mut tokens): (Vec<String>, i64) = (vec![], 0);
    for u in units {
        let size = est(&u);
        if !cur.is_empty() && tokens + size > TARGET {
            out.push(cur.concat());
            let last = cur.last().cloned().unwrap_or_default();
            let ls = est(&last);
            let carry = cur.len() > 1 && ls <= TARGET / 4 && ls + size <= MAXIMUM;
            cur = if carry { vec![last] } else { vec![] };
            tokens = if carry { ls } else { 0 };
        }
        tokens += size;
        cur.push(u);
    }
    if !cur.is_empty() {
        out.push(cur.concat());
    }
    out.into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

/// Splits near the middle at a line, space or punctuation; under 40 characters stays whole.
pub fn halve(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() < 40 {
        return vec![text.to_string()];
    }
    let mid = chars.len() / 2;
    let span = (chars.len() / 4).min(200);
    let cut = chars[mid - span..mid + span].iter().rposition(|c| c.is_whitespace() || "。！？；，,".contains(*c)).map_or(mid, |i| mid - span + i + 1);
    [chars[..cut].iter().collect::<String>(), chars[cut..].iter().collect()].into_iter().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub segment: i64,
    pub content: String,
}

pub fn pieces(segments: &[Segment]) -> Vec<Piece> {
    segments.iter().flat_map(|s| split(&s.content).into_iter().map(move |c| Piece { segment: s.ordinal, content: c })).collect()
}

// ---------- retrieval ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Passage {
    /// A saved web page's copy, else 0.
    pub artifact_id: i64,
    pub segment_ordinal: i64,
    /// 文件名 · 第 3 页
    pub label: String,
    pub content: String,
    /// Its 知识库 source (None only in runs saved before 2.0, from a project's files).
    #[serde(default)]
    pub kb: Option<super::knowledge::KbRef>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitting_packs_sentences_and_carries_a_short_last_one() {
        assert!(split("").is_empty());
        let text = "第一句。".repeat(100);
        let parts = split(&text);
        assert!(parts.len() > 1 && parts.iter().all(|p| est(p) <= MAXIMUM), "{parts:?}");
        // the short last sentence of a passage starts the next one too
        assert!(parts[1].starts_with("第一句。"));
        let long_word = "a".repeat(3000);
        assert!(split(&long_word).iter().all(|p| est(p) <= MAXIMUM));
        assert_eq!(halve("短"), ["短"]);
        let h = halve(&"一二三四五，".repeat(20));
        assert_eq!(h.len(), 2);
        assert_eq!(h.concat(), "一二三四五，".repeat(20));
    }
}
