//! The lookup loop's surroundings: `Host` (the app or a test) and `AppHost`, which runs each tool call.

use super::*;

/// What the lookup loop needs around it: the app (`AppHost`) or a test.
pub(super) trait Host {
    /// What the deck just made can be read and changed with, and whether by loading it first (else: from the next round on).
    fn deck_tools(&self) -> (Vec<serde_json::Value>, bool) { (vec![], false) }
    fn set_can_ask(&mut self, _can_ask: bool) {}
    async fn stream(&mut self, messages: Vec<Msg>, opts: Options) -> (Result<(), String>, Round);
    /// Runs one call within `budget` tokens.
    async fn lookup(&mut self, call: &ToolCall, budget: i64) -> data::Answer;
    /// Saves a lookup with the run and shows it.
    fn record(&self, position: usize, round: usize, call: &ToolCall, q: Query);
    /// A round that asked for lookups: its usage joins the total.
    fn fold_usage(&self);
    /// Images a lookup looked at (查知识库's look), sent after the round's results.
    fn take_images(&mut self) -> Vec<Image>;
    /// Before the round's results are sent (and before `take_images`): the calls whose results may not be after all, and
    /// what goes instead (gate.rs).
    fn withdraw(&mut self) -> Vec<(String, &'static str)> {
        vec![]
    }
}

pub(super) struct AppHost<'a> {
    pub(super) scene: tools::Scene,
    pub(super) situation: &'a tools::Situation,
    pub(super) app: &'a AppHandle,
    pub(super) shared: &'a Shared,
    pub(super) target: Target,
    pub(super) last: Instant,
    pub(super) access: data::Access,
    pub(super) today: String,
    pub(super) sources: Sources,
    /// The question as asked (date words for proposals).
    pub(super) question: String,
    /// Its files (读文件) and the 知识库 it may search (查知识库).
    pub(super) materials: Vec<skills::files::Material>,
    /// Its pictures and recordings: only the engine reads them (no text of theirs is stored).
    pub(super) media: Vec<skills::files::Material>,
    pub(super) kb: Kb,
    /// What the toolboxes may change (Excel, Word, PDF, text: skills/toolbox.rs `editable`).
    pub(super) editable: Vec<skills::toolbox::Editable>,
    /// Where files are written without a click, and what holds them (fileundo.rs).
    pub(super) place: super::super::fileundo::Place,
    /// Someone may answer a 问我 card (a new file's folder): not a 定时任务, a 委派, 备份's look.
    pub(super) can_ask: bool,
    /// Someone is there to say yes to what a call costs (with 问我 off too).
    pub(super) attended: bool,
    /// Every tool this reply may call (loaded or not), and my skills it has.
    pub(super) given: Vec<String>,
    pub(super) mine: Vec<skills::mine::Mine>,
    /// 查知识库's look: images waiting to be sent, and how many this reply looked at.
    pub(super) images: Vec<Image>,
    pub(super) looked: usize,
    /// The earlier replies on the shown path (their pending cards' items can be replaced).
    pub(super) cards: Vec<i64>,
    /// Rater 复盘 · 记录: the session whose table `record::TOOL` fills.
    pub(super) record: Option<i64>,
    /// Worker: the toolboxes only list and read.
    pub(super) reads_only: bool,
}

/// The runs of the earlier replies on the conversation's shown path (the main conversation: its last page only).
pub(super) fn earlier_runs(c: &Connection, run_id: i64) -> Result<Vec<i64>, String> {
    let session: i64 = c.query_row("SELECT session_id FROM runs WHERE id = ?1", [run_id], |r| r.get(0)).map_err(err)?;
    let shown = if super::super::talk::kind(c, session)? == super::super::talk::MAIN {
        // one page back, within the recent text the model sees
        let (mut shown, _) = bare_page(c, session, None, super::super::talk::PAGE)?;
        let from = super::super::tidy::raw_start(c, session)?;
        shown.retain(|m| m.id >= from);
        shown
    } else {
        bare_path(c, session)?
    };
    Ok(shown.into_iter().filter(|m| m.role == "assistant").filter_map(|m| m.run_id).filter(|r| *r != run_id).collect())
}

impl AppHost<'_> {
    /// Where she may propose a delete, results say each record's kind and id: what she names one by.
    fn tags(&self) -> data::Tags {
        if self.given(act::delete::TOOL) { data::Tags::All } else { data::Tags::None }
    }

    fn given(&self, tool: &str) -> bool {
        self.given.iter().any(|n| n == tool)
    }

    /// Sends a card that changed: this reply's, or an earlier reply's.
    fn send_card(&self, run: i64) {
        if let Ok(Some(card)) = self.app.state::<AppState>().youzi.with_db(|c| act::card_of(c, run)) {
            let _ = self.shared.channel.send(if run == self.shared.run_id { StreamEvent::Card { card } } else { StreamEvent::EarlierCard { card } });
        }
    }

    /// ASK: the card goes to the page and this reply stops here until I answer (or 停止 ends its task).
    async fn ask_me(&self, call: &ToolCall) -> data::Answer {
        let not_asked = |text: String| data::Answer::failed("没问成", text);
        let questions = match ask::parse(&call.arguments) {
            Ok(q) => q,
            Err(e) => return not_asked(e),
        };
        match self.ask_questions(&questions).await {
            Ok(said) => data::Answer { module: None, label: "问了你".into(), state: "ok", text: said.text, records: vec![] },
            Err(e) => not_asked(e),
        }
    }

    /// A 问我 card (the model's, or a paid call's question): the reply waits for my answer.
    async fn ask_questions(&self, questions: &[ask::Question]) -> Result<ask::Said, String> {
        let st = self.app.state::<AppState>();
        let card = st.youzi.with_db(|c| ask::save(c, self.shared.run_id, questions))?;
        // what it wrote so far is safe while it waits
        {
            let b = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner());
            let _ = st.youzi.with_db(|c| checkpoint(c, self.shared.reply_id, &b.content, &b.reasoning));
        }
        let answer = self.shared.ask.open(card.id);
        let _ = self.shared.channel.send(StreamEvent::Ask { ask: card });
        st.youzi.changed();
        let said = answer.await.map_err(|_| "没等到回答。".to_string())?;
        st.youzi.changed();
        Ok(said)
    }

    /// The files this question may hand the engine: its own files (stored copies; one a toolbox may change: the
    /// original) and its 知识库's; the file this reply proposed changes to as the card leaves
    /// it.
    fn engine_files(&self) -> Vec<skills::enginekit::Allowed> {
        let st = self.app.state::<AppState>();
        let dir = st.youzi.files_dir().to_path_buf();
        let mut out: Vec<skills::enginekit::Allowed> = st
            .youzi
            .with_db(|c| {
                Ok(self
                    .materials
                    .iter()
                    .chain(&self.media)
                    .filter_map(|m| {
                        // a file a toolbox may change: its original as it is now (else the stored copy, read only)
                        let original = self.editable.iter().any(|f| f.name == m.name).then(|| files::source_of(c, m.artifact).ok().flatten()).flatten().map(std::path::PathBuf::from);
                        let path = original.or_else(|| files::path_of(c, &dir, m.artifact).ok())?;
                        Some(skills::enginekit::Allowed { id: m.name.clone(), path, artifact: Some(m.artifact), kb: None })
                    })
                    .collect())
            })
            .unwrap_or_default();
        if let Some(scope) = &self.kb.scope {
            let listed = st.search.with_db(|c| knowledge::listed(c, scope)).unwrap_or_default();
            out.extend(listed.into_iter().filter_map(|l| skills::enginekit::Allowed::from_kb(l, &dir)));
        }
        // (a draft made from a source closed since isn't read either)
        if !self.draft_shut() {
            self.shared.draft.lock().unwrap_or_else(|e| e.into_inner()).over(&mut out);
        }
        out.retain(|a| !self.kb.is_shut_file(&a.id) && !super::super::assistants::janitor::rules::sealed(&a.id));
        out
    }

    /// The reply's draft holds something of a source closed since.
    fn draft_shut(&self) -> bool {
        self.shared.draft.lock().unwrap_or_else(|e| e.into_inner()).staged.as_ref().is_some_and(|s| self.kb.any_shut(&s.kb))
    }

    /// Sources taken out of the 知识库, or no longer sent to a cloud model, since the reply began leave it.
    fn check_kb(&mut self) -> bool {
        let (kb, editable) = (&mut self.kb, &mut self.editable);
        self.app.state::<AppState>().youzi.with_db(|c| Ok(kb.check(c, editable))).unwrap_or(false)
    }

    /// A new file's folder (the `folder` of a write tool that makes a new file): one allowed before (or the Desktop) as it is; one not
    /// allowed yet is asked about with a 问我 card (yes: remembered); otherwise, and with nobody there to ask (定时任务),
    /// the Desktop and why. (the folder, a word for the model)
    async fn new_folder(&self, asked: Option<&str>) -> (Option<String>, Option<String>) {
        use super::super::fileundo::{self, Folder};
        let st = self.app.state::<AppState>();
        let to_desktop = |why: &str| (None, Some(format!("没存到「{}」（{why}），存到桌面。", asked.unwrap_or_default())));
        match st.youzi.with_db(|c| Ok(self.place.folder_for(c, asked, self.can_ask))).unwrap_or(Folder::Desktop("读不了设置")) {
            Folder::Use(p) => (Some(p.display().to_string()), None),
            Folder::Desktop(why) => to_desktop(why),
            Folder::Ask(p) => match self.ask_questions(&[fileundo::ask_folder(&p)]).await {
                Ok(said) if said.yes() => {
                    let _ = st.youzi.with_db(|c| fileundo::allow_folder(c, &p));
                    (Some(p.display().to_string()), None)
                }
                _ => to_desktop("Elen 没同意"),
            },
        }
    }

    /// 引擎工具 (skills/enginekit.rs): one `engine call` on the question's files, off the main thread. A paid call the
    /// engine's spend rule asks about waits for a 问我 card first; no sends nothing. 云端转写 is asked about whatever it
    /// costs (skills/transcribe.rs).
    async fn engine(&mut self, call: &ToolCall, budget: i64) -> data::Answer {
        let from = data::from_files(&call.arguments, self.engine_files().iter().filter_map(|a| a.kb.as_ref().map(|k| (a.id.as_str(), k.source))));
        let a = self.engine_call(call, budget).await;
        data::Answer { module: a.module.or(Some(from)), ..a }
    }

    async fn engine_call(&mut self, call: &ToolCall, budget: i64) -> data::Answer {
        use skills::enginekit;
        let name = call.name.clone();
        let failed = |text: String| data::Answer::failed(format!("引擎 · {name} · 没成"), format!("没成：{text}"));
        let cloud = matches!(self.target, Target::Cloud { .. });
        let room = MAX_IMAGES.saturating_sub(self.looked);
        let real = self.app.state::<AppState>().youzi.mode == super::super::Mode::Real;
        let args = match enginekit::adjust(&name, serde_json::from_str(&call.arguments).unwrap_or_default(), cloud, room, real) {
            Ok(a) => a,
            Err(e) => return failed(e),
        };
        // a paid call goes out only while the month's bill allows (like a model request; 云端转写 looks once it knows
        // that it costs something)
        let cloud_transcription = name == enginekit::CLOUD_TRANSCRIPTION;
        if enginekit::metered(&name) && !cloud_transcription {
            if let Err(e) = super::super::bill::allow() {
                return failed(e);
            }
        }
        // 联网搜索 in mock mode: made up here, never Tavily (web.rs)
        if name == skills::web::TOOL && !real {
            let before = self.sources.0.len();
            let a = skills::mock_web(&args, &mut self.sources, budget);
            publish(self.app, self.shared, &self.sources, before);
            return a;
        }
        let allowed = self.engine_files();
        if enginekit::writes(&name) && !enginekit::continues(&name, &args) {
            return self.engine_write(&name, &args, &allowed).await;
        }
        let file = args["file"].as_str().and_then(|f| enginekit::resolve(&allowed, f).ok()).cloned();
        let st = self.app.state::<AppState>();
        let mode = st.youzi.mode;
        if cloud_transcription {
            return self.transcribe_cloud(args, &allowed, file, room, budget).await;
        }
        let read = |account: &str| st.youzi.keys.read(account).ok().map(zeroize::Zeroizing::new);
        let keys = enginekit::Keys {
            mathpix: if enginekit::MATHPIX.contains(&name.as_str()) { read(enginekit::ID_ACCOUNT).zip(read(enginekit::KEY_ACCOUNT)) } else { None },
            tavily: if enginekit::paid(&name) == Some(enginekit::Paid::Tavily) { read(skills::web::ACCOUNT) } else { None },
            transcription: None,
        };
        let run = |yes: bool| {
            let (a, n, k, keys, done) = (allowed.clone(), name.clone(), args.clone(), keys.clone(), self.shared.done.clone());
            tauri::async_runtime::spawn_blocking(move || enginekit::call(&n, &k, &a, &keys, mode, yes, &done))
        };
        let mut result = run(false).await;
        // the engine's spend rule: asked when it says so (a card that waits for me), then again with yes
        if let Ok(Ok(engine_core::runtime::Called::Quote { quote, why })) = &result {
            if !self.attended {
                return failed("这一次要先问 Elen 同不同意花钱，现在没人能答，没有发请求。".into());
            }
            let q = enginekit::ask_question(&name, file.as_ref().map_or("文件", |f| f.id.as_str()), quote.as_ref(), why.as_deref().unwrap_or(""));
            let yes = match self.ask_questions(&[q]).await {
                Ok(said) => said.yes(),
                Err(e) => return failed(e),
            };
            if !yes {
                return data::Answer::failed(format!("引擎 · {name} · 你没同意"), format!("Elen 没同意，没有上传，一个请求都没发。别再试这一次的 {name}。"));
            }
            result = run(true).await;
        }
        match result {
            Ok(Ok(engine_core::runtime::Called::Done(out))) => {
                let before = self.sources.0.len();
                let (a, images) = enginekit::answer(&name, file.as_ref(), &allowed, &out, &mut self.sources, cloud, room, self.images.len(), budget);
                publish(self.app, self.shared, &self.sources, before);
                self.looked += images.len();
                self.images.extend(images);
                a
            }
            Ok(Ok(engine_core::runtime::Called::Quote { why, .. })) => failed(why.unwrap_or_else(|| "说了好还是要先问".into())),
            Ok(Ok(engine_core::runtime::Called::Failed(e))) => enginekit::failed(&name, &e),
            Ok(Err(e)) => failed(e),
            Err(e) => failed(e.to_string()),
        }
    }

    /// 云端转写 (skills/transcribe.rs): quoted, asked about, run and billed.
    async fn transcribe_cloud(&mut self, args: serde_json::Value, allowed: &[skills::enginekit::Allowed], file: Option<skills::enginekit::Allowed>, room: usize, budget: i64) -> data::Answer {
        use skills::{enginekit, transcribe};
        let name = enginekit::CLOUD_TRANSCRIPTION;
        let failed = |text: String| data::Answer::failed("录音 · 云端转写 · 没成", format!("没成：{text}"));
        if !self.attended {
            return failed("花钱前要先问 Elen，现在没人能答，没有上传".into());
        }
        let youzi = &self.app.state::<AppState>().youzi;
        let args = match transcribe::Saved::of(&youzi.keys).settle(args) {
            Ok(a) => a,
            Err(e) => return failed(e),
        };
        let Some(file) = file else {
            return failed(enginekit::resolve(allowed, args["file"].as_str().unwrap_or_default()).err().unwrap_or_default());
        };
        let desk = CloudDesk { host: self, allowed, keys: transcribe::route(&args).keys(&youzi.keys), who: enginekit::app_and_ledger(youzi.mode) };
        match transcribe::go(&desk, self.shared.session_id, &file, &args, &transcribe::JOBS).await {
            transcribe::Ended::Called(engine_core::runtime::Called::Done(out)) => {
                let before = self.sources.0.len();
                let (a, _) = enginekit::answer(name, Some(&file), allowed, &out, &mut self.sources, true, room, self.images.len(), budget);
                publish(self.app, self.shared, &self.sources, before);
                a
            }
            transcribe::Ended::Called(engine_core::runtime::Called::Failed(e)) => enginekit::failed(name, &e),
            transcribe::Ended::Called(engine_core::runtime::Called::Quote { .. }) => failed("要先问花钱".into()),
            transcribe::Ended::Refused => data::Answer::failed(format!("录音 · 云端转写《{}》· 你没同意", file.id), "Elen 没同意，录音没有上传，也没花钱\n别再试云端转写，要转就用 audio_transcribe 在本机转"),
            transcribe::Ended::Failed(e) => failed(e),
        }
    }

    /// Write tools go through drafts.rs, which checks whether Pomelo can put the result into a card.
    async fn engine_write(&mut self, name: &str, args: &serde_json::Value, allowed: &[skills::enginekit::Allowed]) -> data::Answer {
        use skills::enginekit;
        let what = match enginekit::known().engine_of(name) {
            Some("ppt") => "PPT",
            Some("word") => "Word 工具箱",
            Some("excel") => "Excel 工具箱",
            Some("pdf") => "PDF 工具箱",
            Some("txt") => "文本工具箱",
            Some("image") => "图片",
            Some("audio") => "录音",
            _ => "引擎",
        };
        let files = self.editable.as_slice();
        let failed = |text: String| data::Answer::failed(format!("{what} · {name} · 没成"), format!("没成：{text}"));
        if self.reads_only {
            return failed("你只能读文件，不能改或新建。".into());
        }
        if self.draft_shut() {
            return failed("这份草稿用到的知识库来源刚刚移出了知识库，或不再发给云端模型，不能再接着改\n已经做好的那一版会照常放好".into());
        }
        // a new file's folder: Pomelo's own argument, decided (asked) here
        let mut args = args.clone();
        let mut folder_note = None;
        if enginekit::makes_new(name) {
            let asked = args.as_object_mut().and_then(|o| o.remove("folder")).and_then(|f| f.as_str().map(str::to_string));
            let (folder, note) = self.new_folder(asked.as_deref()).await;
            if let Some(f) = folder {
                args["folder"] = serde_json::json!(f);
            }
            folder_note = note;
        }
        let args = &args;
        let st = self.app.state::<AppState>();
        let place = &self.place;
        let shared = self.shared;
        let cat = enginekit::known();
        let plan = match st.youzi.with_db(|c| super::super::drafts::plan(c, &shared.draft.lock().unwrap_or_else(|e| e.into_inner()), files, name, args, place, &cat)) {
            Ok(p) => p,
            Err(e) => return data::Answer::failed(format!("{what} · {name} · 没成"), e),
        };
        let who = enginekit::app_and_ledger(st.youzi.mode);
        let (p, a, done) = (plan.clone(), allowed.to_vec(), self.shared.done.clone());
        let list = cat.clone();
        let called = tauri::async_runtime::spawn_blocking(move || super::super::drafts::call(&list, &p, &a, who, &|| done.load(std::sync::atomic::Ordering::SeqCst))).await;
        let out = match called {
            Ok(Ok(engine_core::runtime::Called::Done(out))) => out,
            Ok(Ok(engine_core::runtime::Called::Failed(e))) => return enginekit::failed(name, &e),
            Ok(Ok(engine_core::runtime::Called::Quote { .. })) => return failed("要先问花钱".into()),
            Ok(Err(e)) => return failed(e),
            Err(e) => return failed(e.to_string()),
        };
        match st.youzi.with_db(|c| super::super::drafts::settle(c, &mut shared.draft.lock().unwrap_or_else(|e| e.into_inner()), &plan, allowed, &out, &cat)) {
            Ok((text, carded)) => {
                let text = match &folder_note {
                    Some(n) if carded => format!("{n}\n{text}"),
                    _ => text,
                };
                if carded {
                    self.shared.buf.lock().unwrap_or_else(|e| e.into_inner()).has_output = true;
                    if let Ok(Some(edit)) = st.youzi.with_db(|c| work::edit_of(c, self.shared.run_id)) {
                        let _ = self.shared.channel.send(StreamEvent::Edit { edit });
                    }
                }
                let made = || shared.draft.lock().unwrap_or_else(|e| e.into_inner()).staged.as_ref().filter(|_| carded).map(|s| s.id.clone());
                let file = plan.target.as_ref().map(|t| t.id.clone()).or_else(made).unwrap_or_else(|| args["name"].as_str().unwrap_or("").to_string());
                let did = if carded { "改了" } else if super::super::drafts::previewed(&plan) { "预览" } else { "没改" };
                data::Answer { module: None, label: format!("{what} · {name} · {file} · {did}"), state: if carded || super::super::drafts::previewed(&plan) { "ok" } else { "failed" }, text, records: vec![] }
            }
            Err(e) => failed(e),
        }
    }

    /// 读文件's `images` and `look`: a file's stored copy read off the database's lock; what a cloud model looks
    /// at goes after this round's results, numbered as a source.
    async fn file_images(&mut self, args: &serde_json::Value) -> data::Answer {
        let failed = |label: String, why: String| data::Answer::failed(format!("读文件 · {label}"), format!("没成：{why}"));
        let look = args["view"] == "look";
        if look && !matches!(self.target, Target::Cloud { .. }) {
            return failed("看图".into(), "现在的模型看不了图片".into());
        }
        if look && self.looked >= MAX_IMAGES {
            return failed("看图 · 太多了".into(), format!("这条回答已经看了 {MAX_IMAGES} 张图片，不能再看了。"));
        }
        let m = match skills::files::pick_one(&self.materials, args) {
            Ok(m) => m.clone(),
            Err(e) => return failed("没有这个文件".into(), e),
        };
        let st = self.app.state::<AppState>();
        let dir = st.youzi.files_dir().to_path_buf();
        let path = match st.youzi.with_db(|c| files::path_of(c, &dir, m.artifact)) {
            Ok(p) => p,
            Err(e) => return failed(format!("《{}》", m.name), e),
        };
        let ext = skills::files::ext_of(&m.name);
        // PDFs are the PDF 工具箱's while it can read them (else their images are read here like the other files')
        if let Some(hint) = skills::files::pdf_hint(self.given(skills::files::PDF_READ)).filter(|_| ext == "pdf") {
            return failed(format!("《{}》", m.name), hint);
        }
        if !super::super::office::holds_images(&ext) {
            return failed(format!("《{}》", m.name), "这种文件里的图片看不了（能看 .docx、.pptx、.pdf 的）".into());
        }
        let name = m.name.clone();
        let wanted = args.clone();
        let tmp = std::env::temp_dir().join("pomelo-youzi-images");
        let read = tauri::async_runtime::spawn_blocking(move || {
            let data = std::fs::read(&path).map_err(|e| format!("读不了：{e}"))?;
            if look {
                let (place, media_type, data) = super::super::office::look_at(&data, &ext, &wanted, &tmp)?;
                Ok((place, Some(provider::Image { media_type, data })))
            } else {
                Ok::<_, String>((super::super::office::images_text(&name, &data, &ext)?, None))
            }
        })
        .await
        .map_err(|e| e.to_string())
        .and_then(|r| r);
        match read {
            Ok((text, None)) => data::Answer { module: None, label: format!("读文件 · 《{}》里的图片", m.name), state: "ok", text, records: vec![] },
            Ok((place, Some(image))) => {
                let before = self.sources.0.len();
                let number = args["image"].as_i64().or_else(|| args["page"].as_i64()).unwrap_or(0);
                let n = self.sources.passage(m.artifact, skills::files::IMAGE_SEGMENT + number, &format!("{} · {place}", m.name), "附件和资料", &format!("（看的是图片：{place}）"));
                publish(self.app, self.shared, &self.sources, before);
                self.looked += 1;
                self.images.push(image);
                data::Answer { module: None, label: format!("读文件 · 看《{}》{place}", m.name), state: "ok", text: format!("[{n}] 《{}》{place} 附在下面那条消息里：看了再回答，用到时标 [{n}]。", m.name), records: vec![] }
            }
            Err(e) => failed(format!("《{}》", m.name), e),
        }
    }

    /// A write tool: checked, then into the reply's card (sent to the page), or with `replace` in a
    /// pending item's place (this reply's card or an earlier one's). A 新书影 gets its creator /
    /// country / 类型 from 书单 / 影单检索 first (when this reply has it).
    async fn propose(&self, call: &ToolCall) -> data::Answer {
        if let Some(refusal) = act::refused(&self.access, &call.name, &call.arguments) {
            return refusal;
        }
        let st = self.app.state::<AppState>();
        let (replace, arguments) = act::replacing(&call.arguments);
        let target = match replace {
            Some(r) => match st.youzi.with_db(|c| act::card::find_ref(c, &self.cards, self.shared.run_id, &r)) {
                Ok((run, pos, tool)) if act::is_act(&tool) => Some((run, pos)),
                Ok(_) => return act::answer(&call.name, Err(format!("编号 {r} 是题库的题：用题库的工具加 replace 改")), false),
                Err(e) => return act::answer(&call.name, Err(e), false),
            },
            None => None,
        };
        let arguments = match act::work_to_look_up(&call.name, &arguments).filter(|_| self.given(skills::WORKS_TOOL)) {
            Some((module, title, hint)) => act::with_work(&arguments, skills::work(self.app, module, &title, hint.as_deref()).await.as_ref()),
            None => arguments,
        };
        let proposal = st.with_db(|c| act::propose(c, &call.name, &arguments, &self.question, &self.today));
        let placed = proposal.and_then(|p| {
            let (run, n) = match target {
                Some((run, pos)) => {
                    st.youzi.with_db(|c| act::card::replace(c, run, pos, &p))?;
                    (run, pos as usize + 1)
                }
                None => (self.shared.run_id, st.youzi.with_db(|c| act::add(c, self.shared.run_id, &p))?),
            };
            self.send_card(run);
            Ok((act::card::reference(run, n as i64 - 1), n, p))
        });
        act::answer(&call.name, placed.as_ref().map(|(r, n, p)| (r.as_str(), *n, p)).map_err(|e| e.clone()), target.is_some())
    }
}

impl AppHost<'_> {
    /// 往知识库加: checked, then into the reply's card (a web page is fetched now, its copy saved when confirmed).
    async fn kb_add(&self, call: &ToolCall) -> data::Answer {
        let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
        let page = match args["url"].as_str().map(str::trim).filter(|u| !u.is_empty() && args["folder"].as_str().is_none_or(|f| f.trim().is_empty())) {
            Some(u) => match super::super::files::web_page(self.app, u).await {
                Ok((url, title, text)) => Some(act::kb::Page { url, title, text }),
                Err(e) => return act::kb::answer(Err(format!("网页没打开：{e}")), self.shared.run_id),
            },
            None => None,
        };
        let st = self.app.state::<AppState>();
        let root = st.paths.root.clone();
        let run = self.shared.run_id;
        let placed = st.youzi.with_db(|c| {
            let (item, title, fields) = act::kb::prepare(c, &args, &root, page)?;
            let n = act::kb::add(c, run, &item, &title, &fields)?;
            Ok((n, title, fields))
        });
        if placed.is_ok() {
            self.send_card(run);
        }
        act::kb::answer(placed, run)
    }

    /// 开子对话: checked, then into the reply's card (or in place of a pending item of it, `replace`).
    fn side_open(&self, call: &ToolCall) -> data::Answer {
        let st = self.app.state::<AppState>();
        let (replace, arguments) = act::replacing(&call.arguments);
        let args: serde_json::Value = serde_json::from_str(&arguments).unwrap_or_default();
        let run = self.shared.run_id;
        let placed = st.youzi.with_db(|c| {
            let target = match &replace {
                Some(r) => match act::card::find_ref(c, &self.cards, run, r)? {
                    (run, pos, tool) if tool == act::side::TOOL => Some((run, pos)),
                    _ => return Err(format!("编号 {r} 不是开子对话的那一条")),
                },
                None => None,
            };
            let (item, title, fields) = act::side::prepare(c, &args)?;
            let (at, n) = match target {
                Some((at, pos)) => {
                    act::side::replace(c, at, pos, &item, &title, &fields)?;
                    (at, pos as usize + 1)
                }
                None => (run, act::side::add(c, run, &item, &title, &fields)?),
            };
            Ok((at, n, title, fields))
        });
        match placed {
            Ok((at, n, title, fields)) => {
                self.send_card(at);
                act::side::answer(Ok((n, title, fields)), at, replace.is_some())
            }
            Err(e) => act::side::answer(Err(e), run, false),
        }
    }
}

/// 云端转写's call in this reply (skills/transcribe.rs `go`): the engine off the main thread, my answer from a 问我 card.
struct CloudDesk<'a, 'b> {
    host: &'a AppHost<'b>,
    allowed: &'a [skills::enginekit::Allowed],
    keys: skills::enginekit::Keys,
    who: skills::enginekit::Who,
}

impl skills::transcribe::Desk for CloudDesk<'_, '_> {
    fn allow(&self) -> Result<(), String> {
        super::super::bill::allow()
    }
    async fn quote(&self, args: &serde_json::Value) -> Result<engine_core::runtime::Quoted, String> {
        use skills::enginekit;
        let (a, args, keys, who, done) = (self.allowed.to_vec(), args.clone(), self.keys.clone(), self.who.clone(), self.host.shared.done.clone());
        tauri::async_runtime::spawn_blocking(move || enginekit::quote_with(&enginekit::catalog(), enginekit::CLOUD_TRANSCRIPTION, &args, &a, &keys, who, &|| done.load(Ordering::SeqCst))).await.map_err(|e| e.to_string())?
    }
    async fn ask(&self, q: ask::Question) -> Result<bool, String> {
        self.host.ask_questions(&[q]).await.map(|said| said.yes())
    }
    async fn run(&self, args: &serde_json::Value, max_usd: f64) -> (Result<engine_core::runtime::Called, String>, f64) {
        use skills::{enginekit, transcribe};
        let (a, args, keys, who, done) = (self.allowed.to_vec(), args.clone(), self.keys.clone(), self.who.clone(), self.host.shared.done.clone());
        // (billed in there: 停止 drops this task, not that thread)
        tauri::async_runtime::spawn_blocking(move || transcribe::billed(&enginekit::catalog(), &args, &a, &keys, who, max_usd, &|| done.load(Ordering::SeqCst), &super::super::bill::keep)).await.unwrap_or_else(|e| (Err(e.to_string()), 0.0))
    }
}

/// Saves the sources from `from` on and sends the whole list.
pub(super) fn publish(app: &AppHandle, shared: &Shared, sources: &Sources, from: usize) {
    if sources.0.len() <= from {
        return;
    }
    let _ = app.state::<AppState>().youzi.with_db(|c| sources.0[from..].iter().try_for_each(|s| cite::save(c, shared.run_id, s)));
    let _ = shared.channel.send(StreamEvent::Sources { list: sources.0.clone() });
}

impl Host for AppHost<'_> {
    // Reapply the same scene and skill gates once the draft actually exists.
    fn deck_tools(&self) -> (Vec<serde_json::Value>, bool) {
        if self.shared.draft.lock().unwrap_or_else(|e| e.into_inner()).staged.is_none() {
            return (vec![], false);
        }
        let mut s = self.situation.clone();
        s.ctx.slides = true;
        let st = self.app.state::<AppState>();
        let plan = st.youzi.with_db(|c| Ok(tools::offer(c, st.youzi.env(), &self.access, self.scene, &s))).ok().flatten();
        let Some(plan) = plan else { return (vec![], false) };
        // (a scene without the directory, 复盘记录: all its tools are in `tools`)
        let on_demand = plan.tools.iter().any(|d| tools::load::name(d) == tools::load::TOOL);
        let extra = if on_demand { plan.deferred } else { plan.tools };
        (extra.into_iter().filter(|d| {
            let n = tools::load::name(d);
            n.starts_with("ppt_") && !self.given(n)
        }).collect(), on_demand)
    }

    fn set_can_ask(&mut self, can_ask: bool) {
        self.can_ask = can_ask;
    }
    async fn stream(&mut self, messages: Vec<Msg>, opts: Options) -> (Result<(), String>, Round) {
        stream_round(self.app, self.shared, &self.target, messages, opts, &mut self.last).await
    }
    async fn lookup(&mut self, call: &ToolCall, budget: i64) -> data::Answer {
        self.check_kb();
        let first = self.images.len();
        let a = self.run(call, budget).await;
        if !matches!(tools::handler(&call.name), Some(tools::Handler::Kb | tools::Handler::Engine | tools::Handler::Read)) {
            return a;
        }
        let shut = self.check_kb();
        self.kb.after(call, a, shut, &mut self.images, first)
    }
    fn record(&self, position: usize, round: usize, call: &ToolCall, q: Query) {
        // A card (including a replacement on an earlier reply), an action or a question can stand alone.
        if tools::acted(&call.name, &q.state) {
            self.shared.buf.lock().unwrap_or_else(|e| e.into_inner()).has_output = true;
        }
        if !tools::kept(&call.name, &q.state) {
            return;
        }
        let _ = self.app.state::<AppState>().youzi.with_db(|c| data::save_query(c, self.shared.run_id, position, round, call, &q));
        if call.id != tools::load::PRELOAD_CALL && !tools::silent(&call.name, &q.state) {
            let _ = self.shared.channel.send(StreamEvent::Query(q));
        }
    }
    fn fold_usage(&self) {
        let mut b = self.shared.buf.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((p, c)) = b.usage.take() {
            b.extra = (b.extra.0 + p, b.extra.1 + c);
        }
    }
    fn take_images(&mut self) -> Vec<Image> {
        std::mem::take(&mut self.images)
    }
    fn withdraw(&mut self) -> Vec<(String, &'static str)> {
        self.check_kb();
        let gone = self.kb.withdrawn(&mut self.images);
        let _ = self.app.state::<AppState>().youzi.with_db(|c| gone.iter().try_for_each(|(call, text)| Kb::forget(c, self.shared.run_id, call, text)));
        gone
    }
}

impl AppHost<'_> {
    async fn run(&mut self, call: &ToolCall, budget: i64) -> data::Answer {
        use tools::Handler as H;
        match tools::handler(&call.name) {
            Some(H::Search) => {
                let before = self.sources.0.len();
                let mut a = cite::search(self.app, &self.access, &mut self.sources, &call.arguments, budget).await;
                a.text = crate::records::tag_found(&a.text, &self.sources, self.tags());
                publish(self.app, self.shared, &self.sources, before);
                a
            }
            Some(H::Recall) => {
                let before = self.sources.0.len();
                let a = super::super::recall::search(self.app, &self.access, &mut self.sources, &call.arguments, budget).await;
                publish(self.app, self.shared, &self.sources, before);
                a
            }
            Some(H::Memory) => memory::run_tool(self.app, &call.arguments, self.shared.reply_id).await,
            Some(H::Mine) => {
                let (state, text) = match skills::mine::read(&self.mine, &call.arguments) {
                    Ok(t) => ("ok", t),
                    Err(e) => ("failed", e),
                };
                data::Answer { module: None, label: format!("我的技能 · {}", serde_json::from_str::<serde_json::Value>(&call.arguments).ok().and_then(|v| v["name"].as_str().map(|n| n.trim().trim_start_matches('/').to_string())).unwrap_or_default()), state, text, records: vec![] }
            }
            Some(H::Read) if cite::numbered(&self.sources, &call.arguments).is_some_and(|s| self.kb.is_shut(s)) => withheld(WITHHELD),
            Some(H::Read) => cite::read(self.app, &self.access, &self.sources, &call.arguments, &self.today, budget),
            Some(H::File) if matches!(serde_json::from_str::<serde_json::Value>(&call.arguments).unwrap_or_default()["view"].as_str(), Some("images" | "look")) => {
                let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
                self.file_images(&args).await
            }
            Some(H::File) => {
                let before = self.sources.0.len();
                let pdf = self.given(skills::files::PDF_READ);
                let (mats, sources) = (&self.materials, &mut self.sources);
                let a = self.app.state::<AppState>().youzi.with_db(|c| Ok(skills::files::run(c, mats, sources, &call.arguments, budget, pdf))).unwrap_or_else(|e| data::Answer::failed("读文件 · 没读成", format!("没读成：{e}")));
                publish(self.app, self.shared, &self.sources, before);
                a
            }
            Some(H::Kb) => {
                let before = self.sources.0.len();
                let args: serde_json::Value = serde_json::from_str(&call.arguments).unwrap_or_default();
                let pdf = self.given(skills::files::PDF_READ);
                let a = match &self.kb.scope {
                    // a cloud model looks at an image (at most MAX_IMAGES a reply)
                    Some(scope) if args["view"] == "look" && matches!(self.target, Target::Cloud { .. }) => {
                        if self.looked >= MAX_IMAGES {
                            data::Answer::failed("知识库 · 看图 · 太多了", format!("这条回答已经看了 {MAX_IMAGES} 张图片，不能再看了。"))
                        } else {
                            let (a, image) = knowledge::look(self.app, scope, &mut self.sources, &args).await;
                            if let Some(i) = image {
                                self.looked += 1;
                                self.images.push(i);
                            }
                            a
                        }
                    }
                    Some(scope) => {
                        let mut a = knowledge::kb_tool(self.app, scope, &mut self.sources, &call.arguments, budget, pdf).await;
                        // passages it found on a PDF's page bring the page (a cloud model; at most MAX_IMAGES a reply)
                        let room = MAX_IMAGES.saturating_sub(self.looked).min(knowledge::MAX_PAGE_IMAGES);
                        if a.state == "ok" && matches!(args["view"].as_str(), None | Some("search")) && matches!(self.target, Target::Cloud { .. }) && room > 0 {
                            let found: Vec<(i64, (i64, String, String))> = self.sources.0[before..].iter().filter_map(|s| Some((s.n, (s.kb_source?, s.kb_path.clone()?, s.title.clone())))).collect();
                            let (marks, pages) = knowledge::page_images(self.app, found.iter().map(|f| f.1.clone()).collect(), room).await;
                            let base = self.images.len();
                            let notes: Vec<String> = found.iter().zip(&marks).filter_map(|((n, _), m)| m.map(|k| format!("[{n}] 所在那一页的页图是下面那条消息里的第 {} 张图", base + k + 1))).collect();
                            if !notes.is_empty() {
                                a.text.push_str(&format!("

{}", notes.join("
")));
                            }
                            self.looked += pages.len();
                            self.images.extend(pages);
                        }
                        a
                    }
                    None => data::Answer::failed("查知识库 · 没有可查的", "这个对话没有可以查的知识库。"),
                };
                publish(self.app, self.shared, &self.sources, before);
                a
            }
            Some(H::JanitorLook) => {
                let (app, args) = (self.app.clone(), call.arguments.clone());
                tauri::async_runtime::spawn_blocking(move || janitor::look(&app, &args, budget)).await.unwrap_or_else(|e| data::Answer::failed("DevJanitor · 没看成", e.to_string()))
            }
            Some(H::BackupLook) => {
                let (app, args) = (self.app.clone(), call.arguments.clone());
                tauri::async_runtime::spawn_blocking(move || super::super::assistants::janitor::backup::look::tool(&app, &args, budget)).await.unwrap_or_else(|e| data::Answer::failed("备份 · 没看成", e.to_string()))
            }
            Some(H::JanitorRun) => {
                let (app, args) = (self.app.clone(), call.arguments.clone());
                tauri::async_runtime::spawn_blocking(move || janitor::run_readonly(&app, &args, budget)).await.unwrap_or_else(|e| data::Answer::failed("DevJanitor · 没跑成", e.to_string()))
            }
            Some(H::JanitorPropose) => {
                let (app, name, args, run) = (self.app.clone(), call.name.clone(), call.arguments.clone(), self.shared.run_id);
                let a = tauri::async_runtime::spawn_blocking(move || janitor::propose(&app, run, &name, &args)).await.unwrap_or_else(|e| data::Answer::failed("DevJanitor · 没提议成", e.to_string()));
                // the cards show while the reply goes on (and while it waits on 问我)
                if a.state == "ok" {
                    if let Ok(cards) = self.app.state::<AppState>().youzi.with_db(|c| janitor::cards_of(c, run)) {
                        let _ = self.shared.channel.send(StreamEvent::Janitor { cards });
                    }
                }
                a
            }
            Some(H::JanitorInfo) => janitor::info(self.app, &call.arguments, budget),
            Some(H::Act) => match tools::write_operation(&call.name, &call.arguments) {
                Some(name) => self.propose(&ToolCall { name: name.into(), ..call.clone() }).await,
                None => data::Answer::failed("没提议成", "action 只能是 add / edit"),
            },
            Some(H::KbAdd) => self.kb_add(call).await,
            Some(H::SideOpen) => self.side_open(call),
            Some(H::Delegate) => {
                let a = super::super::delegate::start(self.app, self.shared.run_id, &call.arguments, &self.materials);
                if a.state == "ok" {
                    if let Ok(list) = self.app.state::<AppState>().youzi.with_db(|c| super::super::delegate::of_run(c, self.shared.run_id)) {
                        let _ = self.shared.channel.send(StreamEvent::Delegations { list });
                    }
                }
                a
            }
            Some(H::Schedule) => {
                let a = super::super::own::run_schedule(&self.app.state::<AppState>(), &call.arguments);
                if a.state == super::super::own::DONE {
                    let _ = self.app.emit("youzi-schedules", ());
                }
                a
            }
            Some(H::Open) => super::super::own::open(self.app, &self.access, &call.arguments),
            Some(H::Ask) => self.ask_me(call).await,
            Some(H::Qbank) => {
                let (a, run) = skills::qbank::run(self.app, &self.access, self.shared.run_id, &self.cards, &call.arguments).await;
                self.send_card(run);
                a
            }
            Some(H::Record) => match self.record {
                Some(session) => self.app.state::<AppState>().youzi.with_db(|c| record::fill(c, session, &call.arguments)).map_or_else(
                    |e| data::Answer::failed("复盘表 · 没填上", format!("没填上：{e}")),
                    |(d, text)| data::Answer { module: None, label: format!("填复盘表（{} 个问题{}）", d.review.items.len(), if d.ready { "，填好了" } else { "" }), state: "ok", text, records: vec![] },
                ),
                None => data::Answer::failed("复盘表 · 没填上", "这个对话不是复盘记录。"),
            },
            Some(H::Seeker) => self
                .app
                .state::<AppState>()
                .youzi
                .with_db(|c| Ok(skills::seeker::run(c, self.app.state::<AppState>().youzi.mode, &self.access, &call.arguments, budget)))
                .unwrap_or_else(|e| data::Answer::failed("Seeker 资料 · 没读成", format!("没读成：{e}"))),
            Some(H::Engine) => self.engine(call, budget).await,
            Some(H::Lookup) => {
                let before = self.sources.0.len();
                let a = skills::run(self.app, &mut self.sources, &call.name, &call.arguments, budget).await;
                publish(self.app, self.shared, &self.sources, before);
                a
            }
            // a module's views; an unknown name gets data.rs's 「没有这个查询」 (Pub2MD's tools are never offered here)
            Some(H::Data | H::Pub2md | H::Load) | None => self
                .app
                .state::<AppState>()
                .with_db(|c| Ok(data::run_as(c, &self.access, &call.name, &call.arguments, &self.today, budget, self.tags())))
                .unwrap_or_else(|e| data::Answer::failed("没查成", format!("没查成：{e}"))),
        }
    }
}
