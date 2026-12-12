//! Pub2MD: the results in order, the page's 提示词 and the work log (rules: job.rs).

use super::*;

/// One kind of result (`ext`: the chunk files; `stem`: 译文 / 整理稿): one file, or one an article.
pub(super) fn write_set(folder: &Path, job: &Job, ext: &str, stem: &str) -> Result<Vec<String>, String> {
    let suffix = if job.md { "md" } else { "mmd" };
    let mut by_article: Vec<(usize, Vec<String>)> = vec![];
    let mut chunks: Vec<&ChunkJob> = job.chunks.iter().collect();
    chunks.sort_by_key(|c| c.chunk.start);
    for (k, cj) in chunks.iter().enumerate() {
        // a part not translated: its cleaned text
        let file = if ext == "tr" && cj.tr == State::Skipped { "out" } else { ext };
        let text = std::fs::read_to_string(chunk_file(folder, cj.chunk.start, file)).map_err(|_| format!("第 {} 块的结果不见了", k + 1))?;
        match by_article.last_mut() {
            Some((a, v)) if *a == cj.chunk.article => v.push(text),
            _ => by_article.push((cj.chunk.article, vec![text])),
        }
    }
    let many = by_article.len() > 1;
    let mut out = vec![];
    for (a, texts) in by_article {
        let name = if many {
            let title = job.articles.iter().find(|x| x.article == a).map(|x| safe_name(&x.title)).unwrap_or_else(|| format!("第 {a} 篇"));
            format!("{stem} {a} · {}.{suffix}", title.chars().take(40).collect::<String>())
        } else {
            format!("{stem}.{suffix}")
        };
        std::fs::write(folder.join(&name), texts.join("\n\n") + "\n").map_err(|e| format!("没能写 {name}：{e}"))?;
        out.push(name);
    }
    Ok(out)
}

/// The results in order: 译文, 整理稿 (not for a text file), 术语表. Returns the names written.
pub fn assemble(folder: &Path, job: &Job) -> Result<Vec<String>, String> {
    let mut out = vec![];
    if job.steps == Steps::Translate {
        out.extend(write_set(folder, job, "tr", "译文")?);
    }
    if job.kind != Some(Kind::Text) {
        out.extend(write_set(folder, job, "out", "整理稿")?);
    }
    if let Some(terms) = job.terms.as_ref().filter(|t| !t.is_empty()) {
        let rows: String = terms.iter().map(|t| format!("| {} | {} | {} |\n", t.source.replace('|', "\\|"), t.target.replace('|', "\\|"), t.note.replace('|', "\\|"))).collect();
        std::fs::write(folder.join(TERMS_FILE), format!("# 术语表 · {}\n\n{}\n\n| 原文 | 译文 | 说明 |\n|---|---|---|\n{rows}", job.name, job.terms_note)).map_err(|e| format!("没能写术语表：{e}"))?;
        out.push(TERMS_FILE.into());
    }
    Ok(out)
}

pub(super) fn duration(s: u64) -> String {
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, 0, x) => format!("{x} 秒"),
        (0, m, x) => format!("{m} 分 {x} 秒"),
        (h, m, _) => format!("{h} 小时 {m} 分"),
    }
}

pub(super) fn state_name(s: State, by_supervisor: bool) -> &'static str {
    match s {
        State::Done if by_supervisor => "完成（Supervisor 做的）",
        State::Done => "完成",
        State::Accepted => "Supervisor 接受",
        State::Skipped => "不翻",
        State::Pending => "还没做完",
    }
}


/// What the two models are told with these settings (the page's 提示词): (who · what, the rules), marks
/// left off. `web`: 联网查术语 as it would be; `p`: the parts in use.
pub fn prompts_shown(s: &Settings, web: bool, p: &prompts::Parts) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    if s.steps == Steps::Extract {
        return out;
    }
    let translate = s.steps == Steps::Translate;
    let w = prompts::wishes(&s.style, &s.domains, &s.prompt);
    let (from, to) = s.lang.says();
    let mut add = |who: &str, text: String| out.push((who.to_string(), prompts::unmarked(&text).to_string()));
    add("Worker · 整理", prompts::worker_system(&p.worker, s.md, s.english_only, Part::Body, true));
    if translate {
        add("Worker · 翻译", if s.lang.script().is_some() { prompts::script_system(&p.script, s.lang.script() == Some(true), &w) } else { prompts::translate_system(&p.translate, from, to, s.md, &w, false) });
    }
    let b = Budget::for_window(131_072, TARGET);
    add("Supervisor · 审定切块", prompts::plan_system(&p.plan, b.target, b.max));
    if translate && s.lang == Lang::EnZh {
        add("Supervisor · 术语表", prompts::terms_system(&p.terms, from, to, &w, web));
    }
    add("Supervisor · 出错排查", prompts::fix_system(&p.fix, false, s.md));
    if s.refine {
        add("Supervisor · 精修", prompts::review_system(&p.review, translate, s.md));
    }
    if translate {
        add("Supervisor · 通读", prompts::read_system(&p.read));
    }
    out
}

/// The work log (工作日志.md).
pub fn log(job: &Job, how: &str) -> String {
    let kind = match job.kind {
        Some(Kind::Pdf) => "PDF",
        Some(Kind::Word) => "Word",
        Some(Kind::Images) => "图片",
        Some(Kind::Text) => "文本",
        None => "文件",
    };
    let translating = job.steps == Steps::Translate;
    let files: Vec<&str> = job.sources.iter().map(|s| s.rsplit('/').next().unwrap_or(s)).collect();
    let mut s = format!("# 工作日志 · {}\n\n", job.name);
    s.push_str(&format!("- 结果：{how}\n"));
    s.push_str(&format!("- 文件：{}（{kind}，{} 页）\n", files.join("、"), job.pages));
    s.push_str(&format!("- 开始：{}；用时 {}（停下的时间不算）\n", job.started, duration(job.elapsed)));
    let steps = match job.steps {
        Steps::Extract => "只提取",
        Steps::Clean => "提取 + 整理",
        Steps::Translate if job.kind == Some(Kind::Text) => "翻译",
        Steps::Translate => "提取 + 整理 + 翻译",
    };
    s.push_str(&format!("- 做了：{steps}；输出 {}；双语内容{}；精修{}\n", if job.md { "Markdown" } else { "MMD" }, if job.english_only { "只留英文" } else { "都留" }, if job.refine { "开" } else { "关" }));
    if translating {
        let (from, to) = job.lang.says();
        let pick = |list: &[(&'static str, &'static str, &'static str)], k: &str| -> &'static str { list.iter().find(|x| x.0 == k).map_or("", |x| x.1) };
        let skip = kept_parts(job);
        s.push_str(&format!("- 翻译：{from} → {to}；文体 {}；领域 {}；不翻：{}\n", pick(super::super::STYLES, &job.style), super::super::domain_names(&job.domains), if skip.is_empty() { "无".to_string() } else { skip.join("、") }));
        if !job.prompt.trim().is_empty() {
            s.push_str(&format!("- 自己写的要求：{}\n", job.prompt.trim()));
        }
        if needs_terms(job) {
            s.push_str(&format!("- 术语表：{}\n", if job.terms_note.is_empty() { "还没定" } else { &job.terms_note }));
        }
    }
    if !job.formats.is_empty() {
        s.push_str(&format!("- 另存为：{}\n", job.formats.iter().map(|f| f.name()).collect::<Vec<_>>().join("、")));
    }
    if job.kind != Some(Kind::Text) {
        let uploaded = match &job.submitted {
            Some(s) => format!("上传了一次（{} 页）", s.num_pages().unwrap_or(s.pages_sent())),
            None if job.pdf_id.is_some() => "上传了一次".into(),
            None => "还没上传".into(),
        };
        s.push_str(&format!("- Mathpix：{}\n", if job.reused { "文件和上次的一样，用了上次的结果".into() } else { uploaded }));
    }
    if job.steps != Steps::Extract {
        if !job.models.is_empty() {
            s.push_str(&format!("- 模型：{}\n", job.models));
        }
        s.push_str(&format!("- 请求：Worker {} 次，Supervisor {} 次，共 {} 次\n", job.worker_requests, job.supervisor_requests, job.worker_requests + job.supervisor_requests));
    }
    if !job.chunks.is_empty() {
        s.push_str(if translating { "\n## 切块\n\n| 块 | 原文页 | 部分 | 约词元 | 请求 | 用时 | 整理 | 翻译 |\n|---|---|---|---|---|---|---|---|\n" } else { "\n## 切块\n\n| 块 | 原文页 | 部分 | 约词元 | 请求 | 用时 | 整理 |\n|---|---|---|---|---|---|---|\n" });
        for (i, c) in job.chunks.iter().enumerate() {
            let pages = if c.pages.0 == 0 { "—".to_string() } else if c.pages.0 == c.pages.1 { c.pages.0.to_string() } else { format!("{}～{}", c.pages.0, c.pages.1) };
            let article = if job.articles.len() > 1 { format!("第 {} 篇 · ", c.chunk.article) } else { String::new() };
            let clean = if job.kind == Some(Kind::Text) { "—" } else { state_name(c.state, c.by_supervisor) };
            s.push_str(&format!("| {} | {pages} | {article}{} | {} | {} | {} | {clean} |", i + 1, c.chunk.part.name(), c.tokens, c.requests, duration(c.seconds)));
            if translating {
                s.push_str(&format!(" {} |", state_name(c.tr, false)));
            }
            s.push('\n');
        }
        let detail: Vec<String> = job
            .chunks
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.chunk.note.is_empty() || !c.notes.is_empty())
            .map(|(i, c)| {
                let mut line = format!("- 第 {} 块", i + 1);
                if !c.chunk.note.is_empty() {
                    line.push_str(&format!("：交代「{}」", c.chunk.note));
                }
                if !c.notes.is_empty() {
                    line.push_str(&format!("；经过：{}", c.notes.join("；")));
                }
                line
            })
            .collect();
        if !detail.is_empty() {
            s.push_str(&format!("\n## 每块的交代和经过\n\n{}\n", detail.join("\n")));
        }
    }
    if job.articles.len() > 1 {
        s.push_str(&format!("\n## 文章\n\n{}\n", job.articles.iter().map(|a| format!("- 第 {} 篇：{}", a.article, a.title)).collect::<Vec<_>>().join("\n")));
    }
    if !job.plan_notes.is_empty() {
        s.push_str(&format!("\n## Supervisor 的切法里没采用的\n\n{}\n", job.plan_notes.iter().map(|n| format!("- {n}")).collect::<Vec<_>>().join("\n")));
    }
    if !job.read_notes.is_empty() {
        s.push_str(&format!("\n## 通读\n\n{}\n", job.read_notes.iter().map(|n| format!("- {n}")).collect::<Vec<_>>().join("\n")));
    }
    if !job.convert_notes.is_empty() {
        s.push_str(&format!("\n## 另存为\n\n{}\n", job.convert_notes.iter().map(|n| format!("- {n}")).collect::<Vec<_>>().join("\n")));
    }
    s.push_str(&format!("\n## 经过\n\n{}\n", job.events.iter().map(|e| format!("- {e}")).collect::<Vec<_>>().join("\n")));
    s
}
