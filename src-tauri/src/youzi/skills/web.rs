//! 联网搜索 (插件库): the engine's web_tavily (Tavily), called like every engine tool (chat.rs → enginekit.rs) with the
//! key from the keychain (cloud.rs KeyStore, account `tavily`) in the call's context; the engine records what it spent
//! in its shared ledger, the 「查了」 line says it (enginekit.rs `spent`, `extra_usage` included). Only while the
//! month's bill allows (bill.rs `allow`), like a model request.
//! - Here: a result as numbered web sources (`results`, skills/mod.rs `web_results`), and mock mode's made-up search
//!   (dev builds, tests: Tavily is never called): three pages about the query, one basic search's price
//!   (`MOCK_USD`); 「联网失败测试」 fails like Tavily down.
//! - Before 2.1.4 Pomelo called Tavily itself as `pomelo_web_search` (`OLD_TOOL`): a skill of mine that ticked it gets
//!   web_tavily (tools/mod.rs `LEGACY`); old replies show their 「查了」 lines as they were saved.

use serde_json::{json, Value};

pub const ACCOUNT: &str = "tavily";
/// The engine's search tool.
pub const TOOL: &str = "web_tavily";
/// Pomelo's own search before 2.1.4.
pub const OLD_TOOL: &str = "pomelo_web_search";
pub const MOCK_FAILURE: &str = "联网失败测试";
/// What one basic search costs (1 Tavily credit, the engine's price): mock mode says it spent that.
pub const MOCK_USD: f64 = 0.008;

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    pub title: String,
    pub url: String,
    pub content: String,
}

/// The site a url is on (「example.com」).
pub fn site(url: &str) -> String {
    let host = url.split("://").nth(1).unwrap_or(url).split(['/', '?', '#']).next().unwrap_or("");
    host.trim_start_matches("www.").to_string()
}


/// The pages of a web_tavily result (its `data`), in its order.
pub fn pages(data: &Value) -> Vec<Page> {
    data["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let url = r["url"].as_str()?.to_string();
            Some(Page { title: r["title"].as_str().filter(|t| !t.trim().is_empty()).unwrap_or(&url).trim().to_string(), content: r["content"].as_str().unwrap_or("").trim().to_string(), url })
        })
        .collect()
}

/// Mock mode's web_tavily: the `data` the engine would give.
pub fn mock(query: &str) -> Result<Value, String> {
    if query.trim().is_empty() {
        return Err("query 不能为空".into());
    }
    if query.contains(MOCK_FAILURE) {
        return Err("模拟：连不上 Tavily。".into());
    }
    let results: Vec<Value> = (1..=3)
        .map(|i| {
            json!({
                "title": format!("模拟网页 {i}：{query}"),
                "url": format!("https://example.com/mock/{i}?q={}", query.chars().filter(|c| c.is_alphanumeric()).collect::<String>()),
                "content": format!("这是开发版的模拟搜索结果，讲的是「{query}」的第 {i} 件事。"),
                "score": 1.0 - i as f64 / 10.0,
            })
        })
        .collect();
    Ok(json!({ "query": query, "results": results }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_mock_pages_and_the_old_name() {
        assert_eq!(site("https://www.example.com/a/b?c=1"), "example.com");
        assert_eq!(site("http://news.ycombinator.com"), "news.ycombinator.com");
        let p = pages(&mock("台风").unwrap());
        assert_eq!(p.len(), 3);
        assert!(p[0].title.contains("台风") && p[0].url.starts_with("https://example.com/mock/1"));
        assert!(mock(MOCK_FAILURE).is_err());
        // the engine's own shape: a result without a title is named by its address
        assert_eq!(pages(&json!({ "results": [{ "title": " ", "url": "https://a.example.com/x", "content": "c", "score": 0.5 }, { "title": "no url" }] }))[0].title, "https://a.example.com/x");
        assert_eq!((crate::youzi::tools::current(OLD_TOOL), crate::youzi::tools::current("pomelo_todo")), (TOOL, "pomelo_todo"));
    }
}
