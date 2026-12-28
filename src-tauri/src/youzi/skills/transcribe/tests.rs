use super::*;
use crate::youzi::tools::{self, load, Situation};
use crate::youzi::Mode;
use engine_core::call::{ToolError, Usage};
use engine_core::runtime::Done;
use std::cell::RefCell;
use std::path::Path;

const ALIYUN: &str = "aliyun";
const OPEN_AI: &str = "openAI";

fn usage(usd: f64) -> Usage {
    Usage { service: BAILIAN.into(), unit: "second".into(), units: 60.0, usd, estimated: false }
}

/// The engine's answers, played in order: what each quote says and how each run ends (its data's status, what it spent).
#[derive(Default)]
struct Script {
    quotes: RefCell<Vec<f64>>,
    runs: RefCell<Vec<(&'static str, f64)>>,
    says: RefCell<Vec<bool>>,
    over: std::cell::Cell<bool>,
    /// Happens while the card waits for me.
    meanwhile: Option<Box<dyn Fn(&Script)>>,
    asked: RefCell<Vec<String>>,
    caps: RefCell<Vec<f64>>,
}

fn done(status: &str) -> Done {
    // (`Done` has a private field: through the engine's own reading of an answer)
    // (a folder each: the tests run side by side)
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = crate::db::tests::temp_dir(&format!("transcribe-done-{}", N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    let cat = enginekit::tests::answering(&dir, &json!({ "text": "[0:01] 你好", "data": { "status": status } }));
    match enginekit::call_with(&cat, "pdf_info", &json!({}), &[], &Keys::default(), ("t".into(), Some("off".into())), false, &|| false) {
        Ok(Called::Done(d)) => d,
        other => panic!("{other:?}"),
    }
}

impl Desk for Script {
    fn allow(&self) -> Result<(), String> {
        if self.over.get() { Err(bill::OVER.into()) } else { Ok(()) }
    }
    async fn quote(&self, _: &Value) -> Result<Quoted, String> {
        let usd = self.quotes.borrow_mut().remove(0);
        Ok(Quoted::Ready { quote: Some(Quote { service: BAILIAN.into(), unit: "second".into(), units: 3723.0, usd }), why: None, confirm: false })
    }
    async fn ask(&self, q: Question) -> Result<bool, String> {
        self.asked.borrow_mut().push(q.question);
        if let Some(f) = &self.meanwhile {
            f(self);
        }
        Ok(self.says.borrow_mut().remove(0))
    }
    async fn run(&self, _: &Value, max_usd: f64) -> (Result<Called, String>, f64) {
        self.caps.borrow_mut().push(max_usd);
        let (status, usd) = self.runs.borrow_mut().remove(0);
        let called = if status == "failed" { Called::Failed(ToolError::new("network", "断网", "", true)) } else { Called::Done(done(status)) };
        (Ok(called), usd)
    }
}

fn recording(dir: &Path) -> Allowed {
    std::fs::write(dir.join("a.m4a"), b"x").unwrap();
    Allowed { id: "周会.m4a".into(), path: dir.join("a.m4a"), artifact: Some(1), kb: None }
}

fn play(s: &Script, file: &Allowed, args: &Value, jobs: &Jobs) -> Ended {
    tauri::async_runtime::block_on(go(s, 7, file, args, jobs))
}

#[test]
fn it_goes_where_the_engine_would_send_it() {
    for (args, service, speakers) in [
        (json!({}), BAILIAN, false),
        (json!({ "language": "zh" }), BAILIAN, false),
        (json!({ "language": "en" }), OPENAI, false),
        (json!({ "language": "en", "speakers": true }), BAILIAN, true),
        (json!({ "language": "en", "service": "bailian" }), BAILIAN, false),
        (json!({ "service": "openai" }), OPENAI, false),
    ] {
        assert_eq!(route(&args), Route { service, speakers }, "{args}");
    }
    // each with its own key, and only that one
    let store = KeyStore::memory();
    store.save(ALIYUN, "a-key").unwrap();
    store.save(OPEN_AI, "o-key").unwrap();
    for (args, service, key) in [(json!({}), BAILIAN, "a-key"), (json!({ "language": "en" }), OPENAI, "o-key")] {
        let keys = route(&args).keys(&store);
        assert_eq!(keys.transcription.as_ref().map(|(s, k)| (*s, k.as_str())), Some((service, key)));
        assert!(keys.mathpix.is_none() && keys.tavily.is_none());
    }
}

/// Offered with a recording, a key and someone to ask; what one key can't do isn't in the definition.
#[test]
fn it_is_given_only_with_a_key_a_recording_and_someone_to_ask() {
    let youzi = crate::youzi::store::tests::memory_db();
    let access = crate::youzi::data::Access { cloud: true, ..Default::default() };
    let audio = Situation { ctx: crate::youzi::skills::Ctx { files: true, ..Default::default() }, attachment_engines: vec!["audio".into()], ..Default::default() };
    let given = |saved: &[&str], mode: Mode, scene: Scene, s: &Situation| -> Option<(Value, tools::Plan)> {
        let keys = KeyStore::memory();
        saved.iter().for_each(|k| keys.save(k, "test").unwrap());
        let plan = tools::offer(&youzi, crate::youzi::skills::Env { mode, keys: &keys }, &access, scene, s)?;
        plan.tools.iter().chain(&plan.deferred).find(|d| load::name(d) == CLOUD_TRANSCRIPTION).cloned().map(|d| (d, plan))
    };
    let both = [ALIYUN, OPEN_AI];
    let (def, plan) = given(&both, Mode::Real, Scene::Chat, &audio).unwrap();
    let props = &def["function"]["parameters"]["properties"];
    assert_eq!(props["service"]["enum"], json!([BAILIAN, OPENAI]));
    assert!(props.get("speakers").is_some());
    // on demand: in the directory, within a deferred tool's budget; the instructions say when
    assert!(plan.deferred.contains(&def) && load::directory(&plan.deferred).contains("audio_transcribe_cloud："));
    assert!(crate::youzi::context::estimate(&def.to_string()) <= 1000);
    assert!(plan.skilled.contains("audio_transcribe_cloud 送到云端转"), "{}", plan.skilled);
    // one key: only that service
    let (def, _) = given(&[ALIYUN], Mode::Real, Scene::Chat, &audio).unwrap();
    assert_eq!(def["function"]["parameters"]["properties"]["service"]["enum"], json!([BAILIAN]));
    assert!(def["function"]["parameters"]["properties"].get("speakers").is_some());
    let (def, _) = given(&[OPEN_AI], Mode::Real, Scene::Record, &audio).unwrap();
    let props = &def["function"]["parameters"]["properties"];
    assert!(props["service"]["enum"] == json!([OPENAI]) && props.get("speakers").is_none() && props.get("speaker_count").is_none(), "{props}");
    // no key (another service's doesn't count), mock mode, no recording, nobody to ask
    assert!(given(&[], Mode::Real, Scene::Chat, &audio).is_none() && given(&["deepSeek", "tavily"], Mode::Real, Scene::Chat, &audio).is_none());
    assert!(given(&both, Mode::Mock, Scene::Chat, &audio).is_none());
    assert!(given(&both, Mode::Real, Scene::Chat, &Situation::default()).is_none());
    for scene in [Scene::Scheduled, Scene::Worker, Scene::Janitor] {
        assert!(given(&both, Mode::Real, scene, &audio).is_none(), "{scene:?}");
    }
    assert!(given(&both, Mode::Real, Scene::Chat, &Situation { unattended: true, ..audio.clone() }).is_none());
    assert!(tools::for_mcp(&access).iter().all(|(s, _)| s.name != CLOUD_TRANSCRIPTION));
    // the 手册: what it costs and who has it
    let listed = tools::handbook(&enginekit::known()).into_iter().find(|t| t.name == CLOUD_TRANSCRIPTION).unwrap();
    assert!(listed.cost.is_some_and(|c| c.contains("每次先问")) && listed.who.len() == SCENES.len());
}

#[test]
fn the_arguments_keep_to_the_keys_there_are() {
    let (ali, oai) = (Saved { bailian: true, openai: false }, Saved { bailian: false, openai: true });
    assert_eq!(ali.settle(json!({ "language": "en" })).unwrap()["service"], BAILIAN);
    assert_eq!(oai.settle(json!({ "language": "zh" })).unwrap()["service"], OPENAI);
    assert!(oai.settle(json!({ "speakers": true })).unwrap_err().contains("百炼"));
    assert!(ali.settle(json!({ "service": "openai" })).unwrap_err().contains("OpenAI"));
    assert_eq!(Saved { bailian: true, openai: true }.settle(json!({ "language": "en" })).unwrap(), json!({ "language": "en" }));
    assert!(Saved { bailian: false, openai: false }.settle(json!({})).is_err());
}

#[test]
fn it_asks_before_it_spends_and_no_sends_nothing() {
    let file = recording(&crate::db::tests::temp_dir("transcribe-ask"));
    let jobs = Jobs::default();
    // small money too; the card says which recording, how long, how much, to whom, and that it is kept
    let s = Script { quotes: vec![0.0194].into(), says: vec![false].into(), ..Default::default() };
    assert!(matches!(play(&s, &file, &json!({ "speakers": true, "start": "1:00" }), &jobs), Ended::Refused));
    assert_eq!(s.asked.borrow().as_slice(), ["把《周会.m4a》（从 1:00 起）送百炼转写？要转 1:02:03，约 $0.02。录音会在百炼留 48 小时。"]);
    assert!(s.caps.borrow().is_empty() && jobs.lock().unwrap().is_empty());
    // yes: once, within what was said; OpenAI keeps no 48 hours
    let s = Script { quotes: vec![0.0014].into(), says: vec![true].into(), runs: vec![("done", 0.001)].into(), ..Default::default() };
    assert!(matches!(play(&s, &file, &json!({ "language": "en" }), &jobs), Ended::Called(Called::Done(_))));
    assert_eq!(s.asked.borrow().as_slice(), ["把《周会.m4a》送 OpenAI 转写？要转 1:02:03，不到 $0.01。"]);
    assert_eq!(s.caps.borrow().as_slice(), [0.0014]);
    assert!(jobs.lock().unwrap().is_empty(), "done: the next one is asked about again");
    // a finished transcript is free: no card, and nothing may be spent; also over the month's limit
    let s = Script { quotes: vec![0.0].into(), runs: vec![("done", 0.0)].into(), over: true.into(), ..Default::default() };
    assert!(matches!(play(&s, &file, &json!({}), &jobs), Ended::Called(Called::Done(_))));
    assert!(s.asked.borrow().is_empty() && s.caps.borrow().as_slice() == [0.0]);
    // over the month's limit: neither asked nor sent
    let s = Script { quotes: vec![0.5].into(), over: true.into(), ..Default::default() };
    assert!(matches!(play(&s, &file, &json!({}), &jobs), Ended::Failed(e) if e == bill::OVER));
    assert!(s.asked.borrow().is_empty() && s.caps.borrow().is_empty());
}

/// The card may wait for hours: the month's limit reached by then, or another recording in its place, sends nothing.
#[test]
fn a_yes_is_checked_again_before_it_sends() {
    let dir = crate::db::tests::temp_dir("transcribe-late");
    let file = recording(&dir);
    let jobs = Jobs::default();
    let path = file.path.clone();
    let meanwhile: [Box<dyn Fn(&Script)>; 2] = [Box::new(|s| s.over.set(true)), Box::new(move |_| std::fs::write(&path, b"another recording").unwrap())];
    for f in meanwhile {
        let s = Script { quotes: vec![0.5].into(), says: vec![true].into(), meanwhile: Some(f), ..Default::default() };
        assert!(matches!(play(&s, &file, &json!({}), &jobs), Ended::Failed(_)));
        assert!(s.asked.borrow().len() == 1 && s.caps.borrow().is_empty() && jobs.lock().unwrap().is_empty());
    }
}

/// 停止 drops the reply's task in the middle of a call: what was agreed to goes, the next call asks.
#[test]
fn a_call_stopped_in_the_middle_leaves_no_yes_behind() {
    struct Stuck;
    impl Desk for Stuck {
        fn allow(&self) -> Result<(), String> {
            Ok(())
        }
        async fn quote(&self, _: &Value) -> Result<Quoted, String> {
            Ok(Quoted::Ready { quote: Some(Quote { service: BAILIAN.into(), unit: "second".into(), units: 60.0, usd: 1.0 }), why: None, confirm: false })
        }
        async fn ask(&self, _: Question) -> Result<bool, String> {
            Ok(true)
        }
        async fn run(&self, _: &Value, _: f64) -> (Result<Called, String>, f64) {
            std::future::pending().await
        }
    }
    let dir = crate::db::tests::temp_dir("transcribe-stopped");
    let file = recording(&dir);
    let jobs = Jobs::default();
    let args = json!({});
    let mut call = Box::pin(go(&Stuck, 7, &file, &args, &jobs));
    assert!(std::future::Future::poll(call.as_mut(), &mut std::task::Context::from_waker(std::task::Waker::noop())).is_pending());
    drop(call);
    assert!(jobs.lock().unwrap().is_empty());
}

#[test]
fn one_yes_covers_the_job_to_its_end() {
    let dir = crate::db::tests::temp_dir("transcribe-job");
    let file = recording(&dir);
    let jobs = Jobs::default();
    let s = Script {
        quotes: vec![1.0, 0.6, 0.6, 0.9, 0.4].into(),
        says: vec![true, true].into(),
        runs: vec![("partial", 0.4), ("failed", 0.0), ("partial", 0.2), ("partial", 0.5), ("done", 0.4)].into(),
        ..Default::default()
    };
    let (first, next) = (json!({ "file": "周会.m4a" }), json!({ "file": "周会.m4a", "track": 1, "after": "记号", "fresh": false }));
    play(&s, &file, &first, &jobs);
    // going on, and again after a failure: not asked
    play(&s, &file, &next, &jobs);
    play(&s, &file, &next, &jobs);
    assert_eq!(s.asked.borrow().len(), 1);
    // what is left costs more than what is left of the sum: asked
    play(&s, &file, &next, &jobs);
    assert!(s.asked.borrow().len() == 2 && s.asked.borrow()[1].contains("剩下的比上次说的贵"), "{:?}", s.asked.borrow());
    assert!(matches!(play(&s, &file, &next, &jobs), Ended::Called(Called::Done(_))));
    assert!(s.asked.borrow().len() == 2 && jobs.lock().unwrap().is_empty());

    // a yes is for that recording as it was, those settings, that conversation
    let asks = |file: &Allowed, args: Value| {
        let s = Script { quotes: vec![0.1].into(), says: vec![false].into(), runs: vec![("partial", 0.0)].into(), ..Default::default() };
        play(&s, file, &args, &jobs);
        let n = s.asked.borrow().len();
        n == 1
    };
    let agree = || {
        jobs.lock().unwrap().insert(job(7, &file, &first), Agreed { left: 0.5, redone: vec![] });
    };
    agree();
    assert!(!asks(&file, first.clone()) && asks(&file, json!({ "speakers": true })) && asks(&file, json!({ "end": "5:00" })));
    assert!(asks(&file, json!({ "fresh": true })), "from the start again");
    agree();
    std::fs::write(&file.path, b"another recording").unwrap();
    assert!(asks(&file, first.clone()));
    assert_ne!(job(7, &file, &first), job(8, &file, &first));
}

#[test]
fn doing_a_lost_request_over_is_asked_about_on_its_own() {
    let file = recording(&crate::db::tests::temp_dir("transcribe-redo"));
    let jobs = Jobs::default();
    let s = Script { quotes: vec![1.0, 0.8, 0.5].into(), says: vec![true, true].into(), runs: vec![("partial", 0.1), ("partial", 0.3), ("done", 0.5)].into(), ..Default::default() };
    let redo = json!({ "redo_unknown": "0123456789abcdef" });
    play(&s, &file, &json!({}), &jobs);
    play(&s, &file, &redo, &jobs);
    assert!(s.asked.borrow().len() == 2 && s.asked.borrow()[1].contains("可能已经收过钱"), "{:?}", s.asked.borrow());
    // the number goes along when it goes on: not asked twice
    play(&s, &file, &redo, &jobs);
    assert_eq!(s.asked.borrow().len(), 2);
}

/// Through the engine's command (one made up here): only its own key goes, capped; what it says it cost is in the bill.
#[cfg(unix)]
#[test]
fn what_it_cost_is_billed() {
    let dir = crate::db::tests::temp_dir("transcribe-bill");
    let file = recording(&dir);
    let who = || -> Who { ("Pomelo".into(), Some(dir.join("ledgers").display().to_string())) };
    let args = json!({ "file": "周会.m4a", "speakers": true });
    let store = KeyStore::memory();
    store.save(ALIYUN, "a-key").unwrap();
    let keys = route(&args).keys(&store);
    let rows = RefCell::new(vec![]);
    let run = |reply: Value| {
        let cat = enginekit::tests::answering(&dir, &reply);
        billed(&cat, &args, std::slice::from_ref(&file), &keys, who(), 0.02, &|| false, &|e| rows.borrow_mut().push(e))
    };
    let (called, usd) = run(json!({ "text": "[0:01] 你好", "data": { "status": "partial", "model": "qwen-new" }, "usage": usage(0.015) }));
    assert!(matches!(called, Ok(Called::Done(_))) && usd == 0.015);
    // failed after it paid; an estimate put right; nothing spent: no row
    let mut e = ToolError::new("result_unknown", "没拿到", "", false);
    e.usage = Some(Box::new(Usage { estimated: true, ..usage(0.004) }));
    assert_eq!(run(json!({ "error": e })).1, 0.004);
    assert_eq!(run(json!({ "text": "好", "data": { "status": "done" }, "usage": usage(-0.001) })).1, -0.001);
    assert_eq!(run(json!({ "text": "好", "data": { "status": "done" } })).1, 0.0);
    let rows = rows.into_inner();
    assert_eq!(rows.iter().map(|r| (r.model.as_str(), r.model_name.as_str(), r.estimated)).collect::<Vec<_>>(), [("qwen-new", "百炼转写 · 分人", false), ("qwen-audio-3.1-asr-flash-filetrans", "百炼转写 · 分人", true), ("qwen-audio-3.1-asr-flash-filetrans", "百炼转写 · 分人", false)]);
    let c = crate::youzi::store::tests::memory_db();
    rows.iter().for_each(|r| bill::insert(&c, r).unwrap());
    let b = bill::summary(&c, None).unwrap();
    assert!((b.usd - 0.018).abs() < 1e-9 && b.models.len() == 1);
    // in USD, as the engine says it (not ¥ like the service's models)
    assert_eq!((b.models[0].service.as_str(), b.models[0].yuan, b.models[0].calls), ("aliyun", None, 3));
    // the month's total goes up
    let before = bill::gauge().usd;
    bill::keep(rows[0].clone());
    assert!(bill::gauge().usd >= before + 0.0149);
}

/// Killed in the middle, it says nothing: what the engine wrote into its ledger before sending counts.
#[test]
fn a_call_that_never_answered_is_billed_from_the_ledger() {
    let dir = crate::db::tests::temp_dir("transcribe-ledger");
    let who: Who = ("Pomelo".into(), Some(dir.display().to_string()));
    let book = Ledger::At(dir.to_path_buf()).book("audio", BAILIAN);
    assert_eq!(in_ledger(&who, BAILIAN), 0.0);
    book.begin_request("0123456789abcdef", &engine_core::spend::Entry::of("Pomelo", &usage(0.003))).unwrap();
    book.record_usage("Pith", &usage(1.0)).unwrap();
    assert_eq!((in_ledger(&who, BAILIAN), in_ledger(&who, OPENAI)), (0.003, 0.0));
    // only what this call added: the line above, a moment ago, was another's
    let file = recording(&dir);
    let cat = enginekit::tests::answering(&dir, &json!({ "error": ToolError::new("network", "断网", "", true) }));
    let rows = std::cell::Cell::new(0);
    let (_, usd) = billed(&cat, &json!({ "file": "周会.m4a" }), std::slice::from_ref(&file), &Keys::default(), who, 0.02, &|| false, &|_| rows.set(rows.get() + 1));
    assert_eq!((usd, rows.get()), (0.0, 0));
}

/// Only this tool carries the key, and it never runs without a cap.
#[cfg(unix)]
#[test]
fn only_this_tool_carries_the_key() {
    use std::os::unix::fs::PermissionsExt;
    let dir = crate::db::tests::temp_dir("transcribe-keys");
    let file = recording(&dir);
    let cat = enginekit::tests::answering(&dir, &json!({}));
    std::fs::write(dir.join("engine"), "#!/bin/sh\necho \"$@\" > \"$0.args\"\ncat > \"$0.context\"\ncase \"$*\" in *--quote-only*) echo '{\"quote\":{\"service\":\"bailian\",\"unit\":\"second\",\"units\":60,\"usd\":0.0003},\"confirm\":false}' ;; *) echo '{\"text\":\"好\"}' ;; esac\n").unwrap();
    std::fs::set_permissions(dir.join("engine"), std::fs::Permissions::from_mode(0o700)).unwrap();
    let keys = Keys { transcription: Some((BAILIAN, "a-key".to_string().into())), ..Keys::default() };
    let who = || -> Who { ("Pomelo".into(), Some("off".into())) };
    let (args, all) = (json!({ "file": "周会.m4a" }), std::slice::from_ref(&file));
    let sent = || (std::fs::read_to_string(dir.join("engine.args")).unwrap(), serde_json::from_slice::<Value>(&std::fs::read(dir.join("engine.context")).unwrap()).unwrap());
    let q = enginekit::quote_with(&cat, CLOUD_TRANSCRIPTION, &args, all, &keys, who(), &|| false).unwrap();
    assert!(matches!(q, Quoted::Ready { quote: Some(q), .. } if q.usd == 0.0003));
    let (argv, context) = sent();
    assert!(argv.contains("--quote-only") && !argv.contains("--yes") && !argv.contains("a-key"), "{argv}");
    assert_eq!(context["keys"], json!({ "bailian": "a-key" }));
    assert_eq!(context["audio"]["bailian_region"], "beijing");
    enginekit::call_within(&cat, CLOUD_TRANSCRIPTION, &args, all, &keys, who(), true, Some(0.0003), &|| false).unwrap();
    assert!(sent().0.contains("--yes --max-usd 0.0003"), "{}", sent().0);
    enginekit::call_with(&cat, "audio_transcribe", &args, all, &keys, who(), false, &|| false).unwrap();
    assert!(!sent().1.to_string().contains("a-key"));
    std::fs::remove_file(dir.join("engine.args")).unwrap();
    assert!(enginekit::call_with(&cat, CLOUD_TRANSCRIPTION, &args, all, &keys, who(), true, &|| false).is_err());
    assert!(!dir.join("engine.args").exists(), "not even started");
}

/// The engine pinned here still names its models and services so.
#[test]
fn the_bill_names_the_engines_models() {
    use engine_audio::cloud::{flash_identity, long_identity, openai_identity};
    let of = |args: Value| (route(&args).service.to_string(), route(&args).model().0.to_string());
    for (args, id) in [(json!({}), flash_identity(Default::default())), (json!({ "speakers": true }), long_identity(Default::default())), (json!({ "service": "openai" }), openai_identity())] {
        assert_eq!(of(args), (id.route, id.model));
    }
}
