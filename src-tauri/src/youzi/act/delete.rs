//! Deleting records of any module: the model gives conditions (Rust finds what they fit) or names records one by one; the card lists every one and what goes along; one undo step.

use super::make::{Plan};
use super::*;

pub const TOOL: &str = "pomelo_delete";

/// What one card item deletes (stored as its input).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Doom {
    pub items: Vec<One>,
    /// The model picked them itself, one by one (the card says so); else a condition found them.
    #[serde(default)]
    pub judged: bool,
    /// What goes along or changes with them, a line each.
    #[serde(default)]
    pub notes: Vec<String>,
    /// All of it as stored when proposed, hashed: confirming deletes only that.
    #[serde(default)]
    pub print: String,
}

/// One record on the card.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct One {
    pub kind: String,
    pub id: i64,
    pub title: String,
    /// The model's reason (`judged`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// 「连 3 个子任务」
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub along: Option<String>,
}

/// None: not offered.
pub fn definition(_access: &Access) -> Option<Value> {
    None
}

pub fn plan(_c: &Connection, _a: &Value, _question: &str, _today: &str) -> Result<Plan, String> {
    Err("还没做好".into())
}

/// Writes it through the module's own functions.
pub fn apply(_c: &Connection, _op: &Op, _today: &str) -> Result<ops::Written, String> {
    Err("还没做好".into())
}
