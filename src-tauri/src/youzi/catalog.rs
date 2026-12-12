//! The model manifest (`~/Documents/Studio/LLM/config/models.json`, version 3), shared with
//! `llmctl.sh`: embedding models (8081) and rerank models (8082), small MLX services; no language
//! (chat) models. The chosen one of a kind (else its first) is the one Pomelo uses. Same
//! validation as the script's "Model manifest" section: a manifest accepted here is one the
//! script can start. Pomelo only reads the LLM folder.

use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::HashSet;

pub const SUPPORTED_VERSION: i64 = 3;
const KINDS: [&str; 2] = ["embedding", "rerank"];
const CONTEXT: std::ops::RangeInclusive<i64> = 512..=1_048_576;
const DIMENSION: std::ops::RangeInclusive<i64> = 1..=65_536;
const RERANK_LIMIT: std::ops::RangeInclusive<i64> = 1..=1_048_576;
/// Candidates a rerank request carries when the manifest doesn't say (rerank::CANDIDATES).
pub const CANDIDATES: usize = 25;

/// An embedding or rerank model; its API model name is its key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceModel {
    pub key: String,
    /// The Hugging Face model id: what stored vectors record as their model.
    pub id: String,
    pub name: String,
    pub title: String,
    pub note: Option<String>,
    pub quant: String,
    #[serde(skip)]
    pub path: String,
    pub context: i64,
    /// Embedding only: the vectors' length.
    pub dimension: Option<i64>,
    /// Rerank only: how many candidates a request carries.
    pub candidates: Option<i64>,
}

impl ServiceModel {
    /// Rerank: candidates per request (the manifest's, else CANDIDATES).
    pub fn candidates(&self) -> usize {
        self.candidates.map_or(CANDIDATES, |c| c as usize)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Catalog {
    pub embedding: Vec<ServiceModel>,
    pub rerank: Vec<ServiceModel>,
}

pub fn parse(text: &str) -> Result<Catalog, String> {
    parse_inner(text).map_err(|e| format!("模型清单有误：{e}"))
}

fn parse_inner(text: &str) -> Result<Catalog, String> {
    let root: Value = serde_json::from_str(text).map_err(|_| "不是有效的 JSON".to_string())?;
    let obj = root.as_object().ok_or("不是有效的 JSON")?;
    let version = obj.get("version").ok_or("清单缺少“version”")?.as_i64().ok_or("清单的 version 的类型不对")?;
    if version != SUPPORTED_VERSION {
        return Err(format!("不支持版本 {version}，应为 {SUPPORTED_VERSION}"));
    }
    let python = obj.get("python").ok_or("清单缺少“python”")?.as_str().ok_or("清单的 python 的类型不对")?;
    if !relative_path(python) {
        return Err("python 必须是 LLM 目录内的相对路径".into());
    }
    let list = |kind: &str| -> Result<&Vec<Value>, String> { obj.get(kind).ok_or(format!("清单缺少“{kind}”"))?.as_array().ok_or(format!("清单的 {kind} 的类型不对")) };
    let mut cat = Catalog::default();
    let mut names = HashSet::new();
    for kind in KINDS {
        let label = if kind == "embedding" { "向量模型" } else { "重排模型" };
        for (i, v) in list(kind)?.iter().enumerate() {
            let place = format!("第 {} 个{label}", i + 1);
            let m = v.as_object().ok_or_else(|| format!("{place}的类型不对"))?;
            let e = Entry { m, place: &place };
            let (key, id, name, title, quant, path) = (e.s("key")?, e.s("id")?, e.s("name")?, e.s("title")?, e.s("quant")?, e.s("path")?);
            let context = e.int("context")?;
            let note = e.opt("note")?;
            if !valid_name(&key) {
                return Err(format!("{place}的 key“{key}”只能用字母、数字和 . _ -，且不能以 - 或 . 开头"));
            }
            if KINDS.contains(&key.as_str()) {
                return Err(format!("{place}的 key“{key}”是类名，不能用"));
            }
            if id.is_empty() || name.is_empty() || title.is_empty() {
                return Err(format!("{place}需要 id、name 和 title"));
            }
            if !relative_path(&path) {
                return Err(format!("{place}的 path 必须是 LLM 目录内的相对路径"));
            }
            e.range("context", context, &CONTEXT)?;
            let (mut dimension, mut candidates) = (None, None);
            if kind == "embedding" {
                let d = e.int("dimension")?;
                e.range("dimension", d, &DIMENSION)?;
                dimension = Some(d);
                if !e.s("query")?.contains("{text}") {
                    return Err(format!("{place}的 query 里要有 {{text}}"));
                }
                if e.s("task")?.is_empty() {
                    return Err(format!("{place}的 task 不能为空"));
                }
            } else {
                for f in ["documentTokens", "queryTokens", "blockSize", "candidates"] {
                    let v = e.int(f)?;
                    e.range(f, v, &RERANK_LIMIT)?;
                    if f == "candidates" {
                        candidates = Some(v);
                    }
                }
            }
            if !names.insert(key.clone()) {
                return Err(format!("“{key}”被多个模型使用"));
            }
            let model = ServiceModel { key, id, name, title, note, quant, path, context, dimension, candidates };
            if kind == "embedding" {
                cat.embedding.push(model);
            } else {
                cat.rerank.push(model);
            }
        }
    }
    Ok(cat)
}

struct Entry<'a> {
    m: &'a Map<String, Value>,
    place: &'a str,
}

impl Entry<'_> {
    fn req(&self, k: &str) -> Result<&Value, String> {
        match self.m.get(k) {
            None => Err(format!("{}缺少“{k}”", self.place)),
            Some(Value::Null) => Err(format!("{}的 {k} 不能为空", self.place)),
            Some(v) => Ok(v),
        }
    }
    fn s(&self, k: &str) -> Result<String, String> {
        self.req(k)?.as_str().map(String::from).ok_or_else(|| format!("{}的 {k} 的类型不对", self.place))
    }
    /// as_i64 is None for fractions (8192.5) and strings.
    fn int(&self, k: &str) -> Result<i64, String> {
        self.req(k)?.as_i64().ok_or_else(|| format!("{}的 {k} 的类型不对", self.place))
    }
    fn range(&self, k: &str, v: i64, r: &std::ops::RangeInclusive<i64>) -> Result<(), String> {
        if r.contains(&v) {
            Ok(())
        } else {
            Err(format!("{}的 {k} 应在 {}～{} 之间", self.place, r.start(), r.end()))
        }
    }
    fn opt(&self, k: &str) -> Result<Option<String>, String> {
        match self.m.get(k) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(x)) => Ok(Some(x.clone())),
            _ => Err(format!("{}的 {k} 的类型不对", self.place)),
        }
    }
}

pub fn valid_name(v: &str) -> bool {
    match v.chars().next() {
        None | Some('-') | Some('.') => false,
        _ => v.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)),
    }
}

fn relative_path(v: &str) -> bool {
    !v.is_empty() && !v.starts_with('/') && !v.split('/').any(|p| p == ".." || p == ".")
}

/// Mock mode's manifest: the real models' shape, never read from the LLM folder. The mock ids
/// differ from the real ones because mock vectors are a different model.
pub fn preview() -> Catalog {
    let s = |key: &str, name: &str, dimension: Option<i64>, candidates: Option<i64>| ServiceModel {
        key: key.into(),
        id: format!("mock/{name}"),
        name: name.into(),
        title: name.into(),
        note: Some("模拟清单".into()),
        quant: "BF16".into(),
        path: format!("models/preview/{key}"),
        context: 8192,
        dimension,
        candidates,
    };
    Catalog {
        embedding: vec![s("mock-embedding", "Qwen3-Embedding-0.6B", Some(256), None), s("mock-harrier", "Harrier OSS v1 0.6B", Some(256), None)],
        rerank: vec![s("mock-reranker", "jina-reranker-v3.5", None, Some(CANDIDATES as i64))],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = r#"{"version":3,"python":"runtimes/venv/bin/python",
      "embedding":[{"key":"emb","id":"Org/Emb-0.6B","name":"Emb","title":"Emb","note":"x","quant":"BF16","path":"models/embedding/emb",
        "dimension":1024,"context":8192,"query":"Instruct: {task}\nQuery:{text}","task":"Find notes"},
       {"key":"emb2","id":"Org/Emb2","name":"Emb2","title":"Emb2","quant":"BF16","path":"models/embedding/emb2",
        "dimension":768,"context":2048,"query":"{text}","task":"Find"}],
      "rerank":[{"key":"rr","id":"Org/Rr","name":"Rr","title":"Rr","quant":"BF16","path":"models/rerank/rr","context":12288,
        "documentTokens":2048,"queryTokens":2048,"blockSize":125,"candidates":25}]}"#;

    #[test]
    fn valid_manifest() {
        let c = parse(VALID).unwrap();
        assert_eq!(c.embedding.len(), 2);
        let e = &c.embedding[0];
        assert_eq!((e.key.as_str(), e.id.as_str(), e.dimension, e.note.as_deref()), ("emb", "Org/Emb-0.6B", Some(1024), Some("x")));
        assert_eq!(c.embedding[1].note, None);
        assert_eq!((c.rerank[0].key.as_str(), c.rerank[0].candidates(), c.rerank[0].dimension), ("rr", 25, None));
        // empty lists are allowed: those services just aren't available
        let c = parse(&VALID.replace(r#""rerank":[{"#, r#""rerank":[],"x":[{"#)).unwrap();
        assert!(c.rerank.is_empty());
        // an old chat list is ignored
        assert!(parse(&VALID.replace(r#""embedding":["#, r#""chat":[{"key":"c"}],"embedding":["#)).is_ok());
    }

    #[test]
    fn invalid_manifests_explain_why() {
        let cases = [
            ("nope", "不是有效的 JSON"),
            (&VALID.replace(r#""version":3"#, r#""version":2"#), "不支持版本 2"),
            (&VALID.replace(r#""python":"runtimes/venv/bin/python","#, ""), "清单缺少“python”"),
            (&VALID.replace("runtimes/venv/bin/python", "/abs"), "python 必须是"),
            (&VALID.replace(r#""rerank":"#, r#""rr":"#), "清单缺少“rerank”"),
            (&VALID.replace(r#""key":"emb2","#, ""), "第 2 个向量模型缺少“key”"),
            (&VALID.replace(r#""id":"Org/Rr","#, ""), "第 1 个重排模型缺少“id”"),
            (&VALID.replace(r#""id":"Org/Rr""#, r#""id":"""#), "需要 id、name 和 title"),
            (&VALID.replace(r#""context":2048"#, r#""context":"2048""#), "第 2 个向量模型的 context 的类型不对"),
            (&VALID.replace(r#""context":2048"#, r#""context":2048.5"#), "第 2 个向量模型的 context 的类型不对"),
            (&VALID.replace(r#""context":2048"#, r#""context":100"#), "context 应在"),
            (&VALID.replace(r#""dimension":768"#, r#""dimension":0"#), "dimension 应在"),
            (&VALID.replace(r#""dimension":768,"#, ""), "第 2 个向量模型缺少“dimension”"),
            (&VALID.replace("models/embedding/emb2", "/abs/emb2"), "path 必须是"),
            (&VALID.replace("models/rerank/rr", "../rr"), "第 1 个重排模型的 path 必须是"),
            (&VALID.replace(r#""key":"rr""#, r#""key":"emb""#), "“emb”被多个模型使用"),
            (&VALID.replace(r#""key":"rr""#, r#""key":"rerank""#), "“rerank”是类名"),
            (&VALID.replace(r#""key":"emb2""#, r#""key":"-emb""#), "只能用字母"),
            (&VALID.replace("Query:{text}", "Query:"), "query 里要有 {text}"),
            (&VALID.replace(r#""task":"Find""#, r#""task":"""#), "第 2 个向量模型的 task 不能为空"),
            (&VALID.replace(r#","task":"Find""#, ""), "第 2 个向量模型缺少“task”"),
            (&VALID.replace(r#""candidates":25"#, r#""candidates":0"#), "candidates 应在"),
            (&VALID.replace(r#""blockSize":125,"#, ""), "第 1 个重排模型缺少“blockSize”"),
            (&VALID.replace(r#""context":12288"#, r#""context":12288,"note":3"#), "第 1 个重排模型的 note 的类型不对"),
        ];
        for (text, want) in cases {
            let e = parse(text).unwrap_err();
            assert!(e.starts_with("模型清单有误：") && e.contains(want), "{want}: {e}");
        }
    }

    /// The real manifest in the LLM folder (read-only; skipped when absent) parses.
    #[test]
    fn the_llm_folder_manifest_parses() {
        let Some(home) = std::env::var_os("HOME") else { return };
        let Ok(text) = std::fs::read_to_string(std::path::Path::new(&home).join("Documents/Studio/LLM/config/models.json")) else { return };
        let c = parse(&text).unwrap();
        assert!(!c.embedding.is_empty() && !c.rerank.is_empty());
        assert!(c.embedding.iter().all(|m| m.id.contains('/') && m.dimension.is_some()));
    }

    #[test]
    fn preview_is_valid_shape() {
        let p = preview();
        assert_eq!((p.embedding.len(), p.rerank.len()), (2, 1));
        assert!(p.embedding.iter().chain(&p.rerank).all(|m| valid_name(&m.key) && m.id.starts_with("mock/")));
    }
}
