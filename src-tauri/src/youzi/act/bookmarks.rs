//! 一网打尽: a link or a folder, new or changed (moved, on the 首页).

use super::make::{Plan};
use super::*;

pub const TOOL: &str = "pomelo_write_bookmark";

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
