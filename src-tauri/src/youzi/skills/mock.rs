//! Skills' mock model (dev builds, tests).

use super::*;

/// 「存到「/某个/文件夹」」: the folder a new file goes into (the mock's).
pub(super) fn mock_folder(q: &str) -> Option<String> {
    q.split_once("存到「").and_then(|(_, r)| r.split_once('」')).map(|(f, _)| f.to_string()).filter(|f| !f.is_empty())
}

/// What follows 「改成」 on the question's own line (the attachments' text comes after it).
fn mock_to(q: &str) -> Option<String> {
    q.split_once("改成").map(|(_, r)| r.lines().next().unwrap_or("").trim().trim_end_matches(['。', '！']).to_string())
}

/// The mock model's skill calls: what the question asks for (「/联网搜索」 → the instructions say so),
/// or 「查一下《X》」 / 「X 的导演是谁」 / 「上网搜一下 X」.
pub fn mock_calls(question: &str, system: &str) -> Vec<(&'static str, Value)> {
    let title = question.split_once('《').and_then(|(_, r)| r.split_once('》')).map(|(t, _)| t.to_string());
    let q = question.trim().to_string();
    let mut out = vec![];
    let film = ["电影", "导演", "片", "剧", "动漫", "看"].iter().any(|w| q.contains(w));
    let forced_book = system.contains(&format!("先调用 {WORKS_TOOL}（kind=book）"));
    let forced_film = system.contains(&format!("先调用 {WORKS_TOOL}（kind=film）"));
    let asked = title.is_some() && ["查一下", "作者", "导演", "是谁", "哪国"].iter().any(|w| q.contains(w));
    if forced_book || forced_film || asked {
        let titles = json!([title.unwrap_or_else(|| q.clone())]);
        let kind = if forced_film || (!forced_book && film) { "film" } else { "book" };
        out.push((WORKS_TOOL, json!({ "kind": kind, "titles": titles })));
    }
    // 联网搜索 (the engine's web_tavily, made up in mock mode: web.rs): 「上网搜一下 X」 searches X, unless the
    // question was searched up front already (「/联网搜索」, the 联网 button)
    if let Some(after) = ["上网搜一下", "上网查一下", "网上搜一下"].iter().find_map(|w| q.split_once(w).map(|(_, r)| r.trim())) {
        if !system.contains("已经用问题先搜了一次") {
            let query = after.trim_end_matches(['。', '？', '！']).trim();
            out.push((web::TOOL, json!({ "query": if query.is_empty() { q.as_str() } else { query } })));
        }
    }
    let words = |q: &str| q.split(|c: char| c.is_whitespace() || "，。？！、「」《》".contains(c)).map(str::to_string).collect::<Vec<_>>();
    // PDF 工具箱 (enginekit.rs): a PDF named in the question — 「把 合同.pdf 的标题改成 X」 changes it (pdf_edit),
    // 「把 合同.pdf 第 2 页拆出来」 makes a new one (pdf_split), 「在 合同.pdf 里找「押金」」 finds, 「合同.pdf 第 2 页」 reads,
    // else its info
    if let Some(file) = words(&q).into_iter().find(|w| w.to_lowercase().ends_with(".pdf") && w.len() > 4) {
        let file = file.as_str();
        let page: Option<u64> = q.split_once(file).and_then(|(_, r)| r.split_once('页')).map(|(b, _)| b.chars().filter(char::is_ascii_digit).collect::<String>()).and_then(|d| d.parse().ok());
        match (q.split_once('「').and_then(|(_, r)| r.split_once('」')).map(|(t, _)| t.to_string()), page) {
            _ if q.contains("标题改成") => out.push(("pdf_edit", json!({ "file": file, "info": { "title": mock_to(&q).unwrap_or_default() } }))),
            (_, Some(p)) if q.contains("拆出") => out.push(("pdf_split", json!({ "file": file, "pages": [p] }))),
            (Some(query), _) => out.push(("pdf_find", json!({ "file": file, "query": query }))),
            (None, Some(p)) => out.push(("pdf_read", json!({ "file": file, "pages": [p] }))),
            _ => out.push(("pdf_info", json!({ "file": file }))),
        }
    }
    // pictures and recordings (the engine's, offered with one attached): 「把 照片.jpg 转成 PNG」 and 「把 会议.m4a 的前
    // 10 秒截出来」 make a new file, 「会议.m4a 转成文字」 transcribes, else what the file is
    for file in words(&q) {
        let e = crate::youzi::drafts::ext(&file);
        if crate::youzi::files::is_recording(&e) {
            out.push(if q.contains("截出") {
                ("audio_prep", json!({ "file": file, "start": "0", "end": "10" }))
            } else if q.contains("转成文字") {
                ("audio_transcribe", json!({ "file": file }))
            } else {
                ("audio_info", json!({ "file": file }))
            });
        } else if crate::youzi::office::image_type(&e).is_some() {
            out.push(if e == "svg" && q.contains("PNG") {
                ("image_render_svg", json!({ "file": file }))
            } else if q.contains("PNG") {
                ("image_prep", json!({ "file": file, "format": "png" }))
            } else {
                ("image_ocr", json!({ "file": file }))
            });
        }
    }
    // 文本工具箱 (the engine's txt_*): 「把 周报.md 里「A」改成 B」 changes it (txt_edit), else it's read
    if let Some(file) = words(&q).into_iter().find(|w| crate::youzi::drafts::fits_text(w) && w.contains('.')) {
        let file = file.as_str();
        let old = q.split_once(file).and_then(|(_, r)| r.split_once('「')).and_then(|(_, r)| r.split_once('」')).map(|(t, _)| t.to_string());
        match (old, mock_to(&q)) {
            (Some(old), Some(new)) => out.push(("txt_edit", json!({ "file": file, "edits": [{ "old": old, "new": new }] }))),
            _ => out.push(("txt_read", json!({ "file": file }))),
        }
    }
    // Excel 工具箱 (the engine's, offered only when the list has them): 「存成 Excel」 proposes a new workbook; a table
    // named in the question is read (「把 预算.xlsx 的 B3 改成 3200」: changed)
    if ["存成", "写成", "做成", "新建"].iter().any(|w| q.contains(&format!("{w} Excel")) || q.contains(&format!("{w}Excel"))) {
        let mut args = json!({ "name": "柚子的表格", "sheets": [{ "name": "十月", "rows": [["项目", "金额", "日期"], ["房租", "3000", "2026-10-01"]] }] });
        if let Some(f) = mock_folder(&q) {
            args["folder"] = json!(f);
        }
        out.push(("excel_create", args));
    }
    if let Some(file) = q.split(|c: char| c.is_whitespace() || "，。？！、「」《》".contains(c)).find(|w| crate::youzi::drafts::fits_excel(w) && w.contains('.')) {
        let cell = q.split_once(file).and_then(|(_, r)| r.split_whitespace().find(|w| w.len() >= 2 && w.chars().next().is_some_and(|c| c.is_ascii_uppercase()) && w[1..].chars().all(|c| c.is_ascii_digit())));
        let to = mock_to(&q);
        match (cell, to) {
            (Some(cell), Some(value)) => out.push(("excel_edit", json!({ "file": file, "ops": [{ "action": "set_cell", "cell": cell, "value": value }] }))),
            _ => out.push(("excel_read", json!({ "file": file }))),
        }
    }
    // Word 工具箱 (the engine's, offered only when the list has them): 「存成 Word」 proposes a new document; a document
    // named in the question is read (「把 简历.docx 第 2 段「开头几个字」改成 …」: changed; the engine refuses an edit
    // without the paragraph's opening words)
    if ["存成", "写成", "做成", "新建"].iter().any(|w| q.contains(&format!("{w} Word")) || q.contains(&format!("{w}Word"))) {
        let mut args = json!({ "name": "柚子的文档", "markdown": "# 柚子的文档\n\n这是开发版的**模拟文档**。\n\n- 第一点\n- 第二点" });
        if let Some(f) = mock_folder(&q) {
            args["folder"] = json!(f);
        }
        out.push(("word_create", args));
    }
    // 「对比 旧稿.docx 和 新稿.docx」: a new document with the differences as tracked changes (word_compare)
    let docs: Vec<String> = words(&q).into_iter().filter(|w| crate::youzi::drafts::fits_word(w) && w.len() > 5).collect();
    if q.contains("对比") && docs.len() >= 2 {
        out.push(("word_compare", json!({ "old": docs[0], "new": docs[1] })));
    } else if let Some(file) = docs.first().map(String::as_str) {
        let para: Option<u64> = q.split_once(file).and_then(|(_, r)| r.split_once('段')).map(|(b, _)| b.chars().filter(char::is_ascii_digit).collect::<String>()).and_then(|d| d.parse().ok());
        let to = mock_to(&q);
        match (para, to) {
            (Some(para), Some(text)) => {
                let head = q.split_once(file).and_then(|(_, r)| r.split_once('段')).and_then(|(_, r)| r.split_once("改成")).and_then(|(b, _)| b.trim().strip_prefix('「')).and_then(|b| b.strip_suffix('」')).unwrap_or("");
                out.push(("word_edit", json!({ "file": file, "edits": [{ "para": para, "starts_with": head, "text": text }] })))
            }
            _ => out.push(("word_read", json!({ "file": file }))),
        }
    }
    // 「按柚子银行的 JD 出 5 道突击题」「补 3 道通用题」: the 题库 SKILLs (job: the words between 按 and 的)
    if (q.contains('出') || q.contains('补')) && q.contains("道") && q.contains('题') {
        let count: Option<u64> = q.split('道').next().map(|s| s.chars().rev().take_while(char::is_ascii_digit).collect::<Vec<_>>().into_iter().rev().collect::<String>()).and_then(|n| n.parse().ok());
        let job = q.split_once('按').and_then(|(_, r)| r.split_once('的')).map(|(j, _)| j.trim().to_string()).filter(|j| !j.is_empty());
        let mut args = if q.contains("突击题") || q.contains("JD") {
            json!({ "category": "job", "job": job.unwrap_or_default() })
        } else if q.contains("通用题") || q.contains("自我介绍") {
            json!({ "category": "general" })
        } else {
            json!({ "category": "resume" })
        };
        if let Some(n) = count {
            args["count"] = json!(n);
        }
        out.push((qbank::TOOL, args));
    }
    out
}
