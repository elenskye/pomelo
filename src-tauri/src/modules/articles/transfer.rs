//! 见字如面's part of the data file: { articles: [{ content, sealed?, title?, tags?, pinned?, archived?, trashedAt?, … }] }.

use super::*;

// ---------- import / export: { articles: [{ content, sealed?, title?, tags?, pinned?, archived?, trashedAt?,
//            attachments?: [{ name, sha256 }], createdAt, updatedAt }], tags?: [{ tag, pinned?, icon?, order? }] } ----------

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArticleRecord {
    /// '' when locked.
    #[serde(default)]
    pub content: String,
    /// Locked: the sealed text (hex), and the title and tags it had.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sealed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trashed_at: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<AttachmentRecord>,
    /// Missing = now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// 柚子链接 that aren't what their names say (links.rs; a locked one: none). v50 and older: none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<crate::modules::links::LinkRecord>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArticlesRecord {
    #[serde(default)]
    pub articles: Vec<ArticleRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<TagRecord>,
}

impl ArticlesRecord {
    pub fn len(&self) -> usize {
        self.articles.len()
    }
}

pub fn validate_records(rec: &ArticlesRecord) -> Result<(), String> {
    let mut stamps = HashSet::new();
    for (i, a) in rec.articles.iter().enumerate() {
        let ctx = |e: String| format!("{LABEL}第 {} 篇：{e}", i + 1);
        clean_content(&a.content).map_err(ctx)?;
        attachments::check_records(&a.attachments).map_err(ctx)?;
        crate::modules::links::check_records(&a.links, &a.created_at).map_err(ctx)?;
        for s in [&a.created_at, &a.updated_at, &a.trashed_at].into_iter().flatten() {
            super::super::notes::check_stamp(s).map_err(ctx)?;
        }
        if let Some(s) = &a.created_at {
            if !stamps.insert(s.as_str()) {
                return Err(ctx(format!("和前面一篇的时间相同（{s}）")));
            }
        }
        match &a.sealed {
            Some(h) => {
                if !a.content.is_empty() || unhex(h).is_none_or(|b| b.len() < 25) {
                    return Err(ctx("加密的内容不对".into()));
                }
                if a.title.as_ref().is_some_and(|t| t.chars().count() > TITLE_MAX) {
                    return Err(ctx("标题太长了".into()));
                }
                for t in &a.tags {
                    tags::clean_tag(t).map_err(ctx)?;
                }
            }
            None if a.title.is_some() || !a.tags.is_empty() => return Err(ctx("没加密的不用写标题和标签（从正文里算）".into())),
            None => {}
        }
    }
    tags::check_records(LABEL, &rec.tags)
}

pub fn count(conn: &Connection) -> Result<i64, String> {
    conn.query_row("SELECT count(*) FROM articles", [], |r| r.get(0)).map_err(err)
}

/// The text with the links to each file that has a new name now leading to that, in one pass (it may be another's old one).
pub(super) fn rename_links(text: &str, files: &Names<Option<&str>>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut addresses = scan::Addresses::new(text);
    let (mut at, mut last) = (0, 0);
    while let Some(from) = text[at..].find("](").map(|i| at + i + 2) {
        at = from;
        let Some((end, _)) = addresses.find(from).filter(|&(end, _)| nameable(&text[from..end])) else { continue };
        if let Some(new) = readings(&text[from..end]).iter().find_map(|name| files.get(name)).flatten() {
            out.push_str(&text[last..from]);
            out.push_str(&encode_name(new));
            (at, last) = (end, end);
        }
    }
    out.push_str(&text[last..]);
    out
}

/// Replaces all articles. Caller owns the transaction, and sets what their links are to after it (transfer.rs).
pub fn replace_all(conn: &Connection, rec: &ArticlesRecord) -> Result<usize, String> {
    validate_records(rec)?;
    conn.execute("DELETE FROM articles", []).map_err(err)?;
    attachments::prune(conn)?;
    for a in &rec.articles {
        let stamp = match &a.created_at {
            Some(s) => s.clone(),
            None => common::free_stamp(conn, "articles", None)?,
        };
        let files = attachments::import_records(conn, &a.attachments, true)?;
        // a same-bytes file already here under another name: the text follows its name (all links at once: a swap works)
        let names = files.iter().map(|id| attachments::info(conn, *id).map(|f| f.name)).collect::<Result<Vec<_>, _>>()?;
        let content = rename_links(&a.content, &Names::new(a.attachments.iter().zip(&names).map(|(r, name)| (r.name.as_str(), (*name != r.name).then_some(name.as_str())))));
        let sealed = a.sealed.as_deref().and_then(unhex);
        let (title, tag_list) = match &sealed {
            Some(_) => (a.title.clone().unwrap_or_default(), a.tags.clone()),
            None => (title_of(&content), tags::tags_in(&content, true)),
        };
        conn.execute(
            "INSERT INTO articles (title, content, sealed, pinned, archived, trashed_at, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, coalesce(?8, ?7))",
            params![title, content, sealed, a.pinned, a.archived, a.trashed_at, stamp, a.updated_at],
        )
        .map_err(|e| format!("{LABEL}：{e}"))?;
        let id = conn.last_insert_rowid();
        tags::sync(conn, &TABLES, id, &tag_list)?;
        attachments::set(conn, Owner::Article, id, &files)?;
    }
    tags::import_records(conn, &TABLES, &rec.tags)?;
    Ok(rec.len())
}

/// Oldest first.
pub fn export(conn: &Connection) -> Result<ArticlesRecord, String> {
    let mut st = conn.prepare(&format!("SELECT {COLS} FROM articles a ORDER BY a.created_at")).map_err(err)?;
    let rows = st.query_map([], row).map_err(err)?.collect::<Result<Vec<_>, _>>().map_err(err)?;
    let mut tags = tags_of(conn)?;
    let files = attachments::all_of(conn, Owner::Article)?;
    let mut linked = crate::modules::links::exported(conn)?;
    let articles = rows
        .into_iter()
        .map(|r| {
            let stored = tags.remove(&r.id).unwrap_or_default();
            let locked = r.sealed.is_some();
            Ok(ArticleRecord {
                attachments: attachments::records_of(files.get(&r.id).map(Vec::as_slice).unwrap_or_default(), conn)?,
                sealed: r.sealed.as_deref().map(hex),
                title: locked.then_some(r.title),
                tags: if locked { stored } else { vec![] },
                content: r.content,
                pinned: r.pinned,
                archived: r.archived,
                trashed_at: r.trashed_at,
                created_at: Some(r.created_at),
                updated_at: Some(r.updated_at),
                links: linked.remove(&(KEY, r.id)).unwrap_or_default(),
            })
        })
        .collect::<Result<_, String>>()?;
    Ok(ArticlesRecord { articles, tags: tags::export_records(conn, &TABLES)? })
}
