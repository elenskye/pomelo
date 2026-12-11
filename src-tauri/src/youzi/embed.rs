//! Turning text into vectors (search.db, the 知识库, the main conversation's recall, memories):
//! - Real: the chosen embedding model behind llmctl.sh on 127.0.0.1:8081 (`/v1/embeddings`, never through a
//!   proxy). `prepare` starts it when needed (runtime::ensure). Asymmetric: stored text goes as
//!   `input_type: "document"` with no instruction; a search question as `input_type: "query"` with the task of
//!   its place (`MEMORY_TASK` …), and the service phrases it with the model's own template.
//! - Mock (dev / tests): hashed characters and character pairs (256 dimensions), so texts sharing
//!   words score higher; never starts a process or opens a connection. A text containing
//!   「向量失败测试」 fails like an unavailable service.
//! Every stored vector carries its `Space`: the model's id (the manifest's Hugging Face id), the dimension and the
//! chunk rules' version of its kind; only vectors of the same space are compared, others count as not made yet.

use super::catalog::ServiceModel;
use super::runtime::{Runtime, Svc};
use super::Youzi;
use crate::AppState;
use serde_json::{json, Value};
use std::time::Duration;
use tauri::{AppHandle, Manager};

const MEMORY_TASK: &str = "Given a user's message, retrieve the personal notes that are relevant to it";
const PASSAGE_TASK: &str = "Given a user's question, retrieve passages from their project documents that help answer it";
const RECORD_TASK: &str = "Given a search query, retrieve the user's notes, records and conversations that match its meaning";
const TALK_TASK: &str = "Given the latest turns of a chat, retrieve earlier passages of the same long-running chat that are relevant to them";
pub const MOCK_FAILURE: &str = "向量失败测试";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    Document,
    MemoryQuery,
    PassageQuery,
    /// A search over Pomelo's records (search/query.rs).
    RecordQuery,
    /// The main conversation's latest turns, against its earlier chunks (recall.rs).
    TalkQuery,
}

#[derive(Debug, Clone, PartialEq)]
pub enum EmbedError {
    /// The service refused an input as longer than it can embed at once.
    TooLong,
    Failed(String),
}

impl From<EmbedError> for String {
    fn from(e: EmbedError) -> String {
        match e {
            EmbedError::TooLong => "资料中有一段文字太长，没法建立索引。".into(),
            EmbedError::Failed(m) => m,
        }
    }
}

/// What stored vectors are compared by: the model (its Hugging Face id), the dimension and the version of the
/// rules that cut the text into the passages embedded (each kind of vector has its own: search.db `vectors`,
/// the 知识库, the main conversation's chunks, memories).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Space {
    pub model: String,
    pub dimension: i64,
    pub chunks: i64,
}

impl Space {
    pub fn of(m: &ServiceModel, chunks: i64) -> Space {
        Space { model: m.id.clone(), dimension: m.dimension.unwrap_or(0), chunks }
    }
    /// The manifest lists no embedding model: matches nothing stored.
    pub fn is_empty(&self) -> bool {
        self.model.is_empty()
    }
    /// One text for search.db's meta (a change starts a rebuild).
    pub fn tag(&self) -> String {
        format!("{}|{}|{}", self.model, self.dimension, self.chunks)
    }
}

/// The space vectors of a kind (`chunks`: its rules' version) are stored and read in now (empty when the manifest
/// lists no embedding model).
pub fn space(p: &Youzi, chunks: i64) -> Space {
    p.runtime.service_model(Svc::Embedding).map_or_else(Space::default, |m| Space::of(&m, chunks))
}

/// Makes sure the service can answer, starting it if needed; the model to embed with.
pub async fn prepare(app: &AppHandle) -> Result<ServiceModel, String> {
    app.state::<AppState>().youzi.runtime.ensure(Svc::Embedding).await
}

/// The task a question is searched with (None: stored text).
fn task(input: Input) -> Option<&'static str> {
    match input {
        Input::Document => None,
        Input::PassageQuery => Some(PASSAGE_TASK),
        Input::RecordQuery => Some(RECORD_TASK),
        Input::MemoryQuery => Some(MEMORY_TASK),
        Input::TalkQuery => Some(TALK_TASK),
    }
}

/// The request body: stored text as is, a question with its task (the service adds the model's template).
pub fn body(texts: &[String], input: Input) -> Value {
    match task(input) {
        None => json!({ "input": texts, "input_type": "document" }),
        Some(t) => json!({ "input": texts, "input_type": "query", "task": t }),
    }
}

/// One vector per text, in order (batches of 16), each `model.dimension` long.
pub async fn embed(rt: &Runtime, model: &ServiceModel, texts: &[String], input: Input) -> Result<Vec<Vec<f32>>, EmbedError> {
    if rt.is_mock() {
        if texts.iter().any(|t| t.contains(MOCK_FAILURE)) {
            return Err(EmbedError::Failed("模拟：8081 向量服务没有就绪。".into()));
        }
        return Ok(texts.iter().map(|t| mock_vector(t)).collect());
    }
    let c = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(30)).build().map_err(|e| EmbedError::Failed(e.to_string()))?;
    let mut out = vec![];
    for batch in texts.chunks(16) {
        let resp = c
            .post(format!("{}/v1/embeddings", Svc::Embedding.root()))
            .json(&body(batch, input))
            .send()
            .await
            .map_err(|_| EmbedError::Failed("连不上 8081 向量服务。".into()))?;
        let status = resp.status().as_u16();
        let body = resp.text().await.unwrap_or_default();
        if status != 200 {
            // HTTP 400 "input (N tokens) is too large to process; the limit is M tokens"
            let head: String = body.chars().take(2000).collect();
            return Err(if head.contains("too large") || head.contains("context size") { EmbedError::TooLong } else { EmbedError::Failed("8081 向量服务返回了错误。".into()) });
        }
        let v: Value = serde_json::from_str(&body).map_err(|_| EmbedError::Failed("8081 向量服务返回了无法读取的结果。".into()))?;
        let want = model.dimension.unwrap_or(0);
        if v["dimension"].as_i64().is_some_and(|d| d != want) {
            return Err(EmbedError::Failed(format!("8081 向量服务返回的向量是 {} 维，模型清单写的是 {want} 维。", v["dimension"])));
        }
        let mut items: Vec<&Value> = v["data"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
        if items.len() != batch.len() {
            return Err(EmbedError::Failed("8081 向量服务返回的数量不对。".into()));
        }
        items.sort_by_key(|i| i["index"].as_i64().unwrap_or(0));
        for i in items {
            let vec: Vec<f32> = i["embedding"].as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).map(|x| x as f32).collect()).unwrap_or_default();
            if vec.is_empty() {
                return Err(EmbedError::Failed("8081 向量服务返回了空向量。".into()));
            }
            if vec.len() as i64 != want {
                return Err(EmbedError::Failed(format!("8081 向量服务返回的向量是 {} 维，模型清单写的是 {want} 维。", vec.len())));
            }
            out.push(vec);
        }
    }
    Ok(out)
}

pub fn mock_vector(text: &str) -> Vec<f32> {
    let mut v = vec![0f32; 256];
    let chars: Vec<char> = text.to_lowercase().chars().filter(|c| !c.is_whitespace() && !c.is_ascii_punctuation() && !"，。！？；：、（）《》「」“”".contains(*c)).collect();
    let mut add = |piece: &[char]| {
        let mut h: u32 = 2_166_136_261;
        for c in piece {
            h = (h ^ *c as u32).wrapping_mul(16_777_619);
        }
        v[(h % 256) as usize] += 1.0;
    };
    for i in 0..chars.len() {
        add(&chars[i..=i]);
        if i + 1 < chars.len() {
            add(&chars[i..=i + 1]);
        }
    }
    v
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut dot, mut na, mut nb) = (0f32, 0f32, 0f32);
    for (x, y) in a.iter().zip(b) {
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na.sqrt() * nb.sqrt())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::runtime::LlmPaths;
    use crate::youzi::Mode;
    use std::path::Path;

    #[test]
    fn mock_vectors_score_shared_words_higher() {
        let q = mock_vector("向量数据库怎么选");
        assert!(cosine(&q, &mock_vector("选择向量数据库的几个标准")) > cosine(&q, &mock_vector("周末去公园散步")));
        assert!((cosine(&q, &q) - 1.0).abs() < 1e-5);
        assert_eq!(cosine(&[0.0, 0.0], &[1.0, 0.0]), 0.0);
        let rt = Runtime::new(Mode::Mock, LlmPaths::new(Path::new("/nonexistent-home")));
        let m = rt.service_model(Svc::Embedding).unwrap();
        let r = tauri::async_runtime::block_on(embed(&rt, &m, &[format!("x{MOCK_FAILURE}")], Input::PassageQuery));
        assert!(matches!(r, Err(EmbedError::Failed(_))));
        // the mock model's vectors are as long as its manifest says
        let v = tauri::async_runtime::block_on(embed(&rt, &m, &["租房".into()], Input::Document)).unwrap();
        assert_eq!(v[0].len() as i64, m.dimension.unwrap());
    }

    #[test]
    fn documents_go_plain_and_questions_with_their_task() {
        let texts = ["合同和押金".to_string()];
        assert_eq!(body(&texts, Input::Document), json!({ "input": ["合同和押金"], "input_type": "document" }));
        let q = body(&texts, Input::MemoryQuery);
        assert_eq!((q["input_type"].as_str(), q["task"].as_str(), q.get("model")), (Some("query"), Some(MEMORY_TASK), None));
        assert_eq!(q["input"][0], "合同和押金"); // never phrased here: the service adds the template
        for (input, task) in [(Input::PassageQuery, PASSAGE_TASK), (Input::RecordQuery, RECORD_TASK), (Input::TalkQuery, TALK_TASK)] {
            assert_eq!(body(&texts, input)["task"].as_str(), Some(task));
        }
        // a space is the model's id, the dimension and a kind's chunk rules
        let m = crate::youzi::catalog::preview().embedding.remove(0);
        let s = Space::of(&m, 3);
        assert_eq!((s.model.as_str(), s.dimension, s.chunks, s.tag().as_str()), ("mock/Qwen3-Embedding-0.6B", 256, 3, "mock/Qwen3-Embedding-0.6B|256|3"));
        assert!(Space::default().is_empty());
    }

    /// Against the real 8081 service (start it first: `~/Documents/Studio/LLM/scripts/llmctl.sh start embedding`).
    /// POMELO_REAL_LLM=1 cargo test real_embedding -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_embedding() {
        if std::env::var("POMELO_REAL_LLM").as_deref() != Ok("1") {
            return;
        }
        let home = std::env::var("HOME").unwrap();
        let text = std::fs::read_to_string(Path::new(&home).join("Documents/Studio/LLM/config/models.json")).unwrap();
        let model = super::super::catalog::parse(&text).unwrap().embedding.remove(0);
        let rt = Runtime::new(Mode::Real, LlmPaths::new(Path::new(&home)));
        let texts = ["找房子", "整理了一下租房要注意的事：合同、押金、水电燃气的交接。", "午饭 35 元，和同事吃了牛肉面。"].map(String::from);
        let q = tauri::async_runtime::block_on(embed(&rt, &model, &texts[..1], Input::MemoryQuery)).unwrap().remove(0);
        let docs = tauri::async_runtime::block_on(embed(&rt, &model, &texts[1..], Input::Document)).unwrap();
        let (rent, lunch) = (cosine(&q, &docs[0]), cosine(&q, &docs[1]));
        println!("{} dims; 租房 {rent:.3}, 午饭 {lunch:.3}", q.len());
        assert_eq!(q.len() as i64, model.dimension.unwrap());
        assert!(rent > lunch);
    }
}
