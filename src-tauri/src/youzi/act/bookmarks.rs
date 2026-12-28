//! 一网打尽: a link or a folder, new or changed (record.rs; how it reads on the card is here).

use super::ops::{line, Line};
use super::*;
use crate::modules::bookmarks;

pub const TOOL: &str = crate::records::write::BOOKMARK;

pub fn show(c: &Connection, id: i64) -> Result<Vec<Line>, String> {
    let all = bookmarks::list(c)?;
    let (b, path) = bookmarks::in_order(&all).into_iter().find(|(b, _)| b.id == id).ok_or("找不到这一条，可能已经被删除了")?;
    let at = if path.is_empty() { "最外层".into() } else { path.join(" / ") };
    let mut v = vec![line("名称", Some(b.title.clone())), line("在", Some(at))];
    if !b.is_folder() {
        v.insert(1, line("网址", Some(b.url.clone())));
        v.push(line("首页", b.on_home.then(|| "放着".into())));
    }
    Ok(v)
}
