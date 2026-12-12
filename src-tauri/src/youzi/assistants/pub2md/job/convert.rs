//! Pub2MD step 5, 另存为: the results through Mathpix's converter, images given back Mathpix's links (rules: job.rs).

use super::*;

/// Mathpix's image links last this long after 提取.
pub(super) const LINK_DAYS: f64 = 30.0;

/// 另存为: each result sent to Mathpix's converter (the engine's `convert`; the mock's simulated one writes
/// stand-ins). Returns the files written; what didn't go is in `convert_notes`.
pub(super) async fn convert(report: &Report, folder: &Path, job: &mut Job, m: &Mathpix, files: &[String], cancel: &Cancel) -> Vec<String> {
    let formats = job.formats.clone();
    let names: Vec<&str> = formats.iter().map(|f| f.name()).collect();
    let fresh = job.extracted_on.is_empty() || days_since(&job.extracted_on) < LINK_DAYS;
    let mut made = vec![];
    for (i, file) in files.iter().enumerate() {
        report.step(&format!("另存为 {}（{}/{}）…", names.join("、"), i + 1, files.len()));
        let Ok(text) = std::fs::read_to_string(folder.join(file)) else { continue };
        let (mmd, left_out) = linked(&text, if fresh { &job.images } else { &[] });
        if left_out > 0 {
            let why = if fresh { "不是 Mathpix 识别出的图，没有它的链接" } else { "提取已超过 30 天，Mathpix 的图片链接失效了" };
            job.convert_notes.push(format!("{file}：{left_out} 张图没放进去（{why}）"));
        }
        let stem = file.rsplit_once('.').map_or(file.as_str(), |(s, _)| s);
        let result = mathpix_convert(m, &mmd, &formats, cancel).await;
        match result {
            Err(e) if cancel.is_cancelled() => {
                job.convert_notes.push(format!("{file} 没能另存：{e}"));
                break;
            }
            Err(e) => job.convert_notes.push(format!("{file} 没能另存：{e}")),
            Ok(outs) => {
                for (f, r) in outs {
                    let name = format!("{stem}.{}", f.key());
                    match r.and_then(|b| std::fs::write(folder.join(&name), b).map_err(|e| format!("没能写：{e}"))) {
                        Ok(()) => made.push(name),
                        Err(e) => job.convert_notes.push(format!("{file} 没能另存为 {}：{e}", f.name())),
                    }
                }
            }
        }
    }
    job.converted = true;
    event(job, format!("另存为 {}：{} 个文件", names.join("、"), made.len()));
    made
}

/// Days since a "YYYY-MM-DD" date (SQLite's calendar; 0 when it can't tell).
pub(super) fn days_since(date: &str) -> f64 {
    rusqlite::Connection::open_in_memory().and_then(|c| c.query_row("SELECT julianday('now', 'localtime') - julianday(?1)", [date], |r| r.get::<_, Option<f64>>(0))).ok().flatten().unwrap_or(0.0)
}

/// The text for the converter: assets/ images given back their links; images it can't reach (no link, a
/// local path) taken out. Returns it and how many were taken out.
pub(super) fn linked(text: &str, links: &[(String, String)]) -> (String, usize) {
    let mut out = text.to_string();
    for (name, url) in links {
        out = out.replace(&format!("{ASSETS}/{name}"), url);
    }
    let reachable = |target: &str| target.starts_with("https://") || target.starts_with("http://");
    let mut left_out = 0;
    // ![alt](target) and \includegraphics[…]{target}
    let mut result = String::with_capacity(out.len());
    let mut rest = out.as_str();
    loop {
        let md = rest.find("![");
        let tex = rest.find("\\includegraphics");
        let Some(at) = [md, tex].into_iter().flatten().min() else { break };
        result.push_str(&rest[..at]);
        let tail = &rest[at..];
        let span = if Some(at) == md {
            tail.find("](").and_then(|o| tail[o + 2..].find(')').map(|c| (o + 2, o + 2 + c, o + 3 + c))).filter(|(_, _, end)| !tail[..*end].contains('\n'))
        } else {
            // past the options: \includegraphics[alt={},max width=\textwidth]{target}
            let mut o = "\\includegraphics".len();
            if tail[o..].starts_with('[') {
                let mut depth = 0;
                o = tail[o..].char_indices().find(|(_, c)| {
                    depth += match c { '{' => 1, '}' => -1, _ => 0 };
                    *c == ']' && depth == 0
                }).map_or(tail.len(), |(e, _)| o + e + 1);
            }
            tail[o..].starts_with('{').then_some(o).and_then(|o| tail[o + 1..].find('}').map(|c| (o + 1, o + 1 + c, o + 2 + c))).filter(|(_, _, end)| !tail[..*end].contains('\n'))
        };
        match span {
            Some((a, b, end)) => {
                if reachable(tail[a..b].trim()) {
                    result.push_str(&tail[..end]);
                } else {
                    left_out += 1;
                }
                rest = &tail[end..];
            }
            None => {
                result.push_str(&tail[..2]);
                rest = &tail[2..];
            }
        }
    }
    result.push_str(rest);
    (result, left_out)
}

/// Mathpix's converter through the engine: submit, wait for each format (5 minutes at most), fetch each. A format
/// Mathpix fails on now and then (seen right after a fresh 提取) the engine asks once more after a pause
/// (`Options::convert_retry_after`, 15 s); it costs nothing.
pub(super) async fn mathpix_convert(m: &Mathpix, mmd: &str, formats: &[Format], cancel: &Cancel) -> Result<Vec<(Format, Result<Vec<u8>, String>)>, String> {
    let (mut o, k, c, text) = (m.options.clone(), m.keys.clone(), cancel.clone(), mmd.to_string());
    o.max_wait = Duration::from_secs(300);
    o.poll_interval = Duration::from_secs(2);
    o.request_timeout = Duration::from_secs(120);
    let keys: Vec<&'static str> = formats.iter().map(|f| f.key()).collect();
    let out = tauri::async_runtime::spawn_blocking(move || mathpix::convert(&text, &keys, &k, &o, &c)).await.map_err(|e| e.to_string())?.map_err(|e| match e {
        EngineError::Mathpix(ref x) if x.kind == MathpixErrorKind::TooLarge => "文件超过了 Mathpix 转格式的 10 MB 上限".to_string(),
        e => said(&e),
    })?;
    Ok(formats
        .iter()
        .map(|f| {
            let r = match out.iter().find(|c| c.format == f.key()).map(|c| &c.result) {
                Some(Ok(bytes)) => Ok(bytes.clone()),
                Some(Err(EngineError::Mathpix(e))) if e.kind == MathpixErrorKind::Timeout => Err("Mathpix 5 分钟还没转好".into()),
                Some(Err(e)) => Err(said(e)),
                None => Err("Mathpix 没能转出来".into()),
            };
            (*f, r)
        })
        .collect())
}

/// A result for the page's 预览: its assets/ images inlined as data: links (each up to 8 MB, 40 MB in all).
pub fn inline_images(text: &str, folder: &Path) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut total = 0usize;
    let prefix = format!("{ASSETS}/");
    while let Some(i) = rest.find(&prefix) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let end = tail.find(|c: char| c.is_whitespace() || ")}\"'<>]".contains(c)).unwrap_or(tail.len());
        let path = &tail[..end];
        let name = &path[prefix.len()..];
        let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
        let mime = match ext.as_str() {
            "jpg" | "jpeg" => Some("image/jpeg"),
            "png" => Some("image/png"),
            "gif" => Some("image/gif"),
            "webp" => Some("image/webp"),
            "svg" => Some("image/svg+xml"),
            _ => None,
        };
        let data = (!name.contains("..") && !name.contains('/')).then(|| std::fs::read(folder.join(ASSETS).join(name)).ok()).flatten().filter(|d| d.len() <= 8_000_000 && total + d.len() <= 40_000_000);
        match (mime, data) {
            (Some(m), Some(d)) => {
                total += d.len();
                out.push_str(&format!("data:{m};base64,{}", crate::youzi::office::base64(&d)));
            }
            _ => out.push_str(path),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}
