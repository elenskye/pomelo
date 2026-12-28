//! 五花八门 / 循序渐进: an item of a list, a lesson of a course, new or changed.

use super::make::{Plan};
use super::*;

pub const TOOL: &str = "pomelo_write_item";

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
