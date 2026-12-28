//! 云端转写 (the engine's `audio_transcribe_cloud`; 2026-12-28): a recording to 百炼 or OpenAI, for telling who spoke or
//! when this Mac's own transcription (free) isn't good enough.
//! - Keys: 设置 → API's Aliyun and OpenAI (`Saved`). Neither: not offered; one: only that service in the definition and
//!   in the call. A call gets only the key of the service it goes to (`route`: the engine's own rule), no other tool any.
//! - Asked before it spends, whatever it costs (`go`): the engine's quote first (worked out here, nothing sent), then a
//!   问我 card, then the call capped at that quote. Only where someone answers (`SCENES`, never `unattended`); mock mode
//!   has none. A finished transcript is handed back for nothing, without a card.
//! - One yes covers the job to its end (`Agreed`, by conversation, file and settings): going on (`next`, also in a later
//!   question) isn't asked again while what is left costs no more than what is left of the sum said. `fresh` and each
//!   request to do over (`redo_unknown`) are asked about on their own. Kept in memory: after a restart, or a 停止 in the
//!   middle of a call, it asks again. After the yes the limit and the recording are looked at again: I may take hours.
//! - Billed (`billed`) in the thread that ran the call, so 停止, which drops the reply's task, doesn't lose it: the
//!   engine's own net figure in USD, also in the month's bill (bill.rs), whose limit it stops at. A call that ended
//!   without saying (killed in the middle): what this app's total in the engine's ledger grew by. The ledger doesn't say
//!   which call a line is of, so calls go one at a time (`TURN`).

use super::enginekit::{self, Allowed, Catalog, Keys, Who, BAILIAN, CLOUD_TRANSCRIPTION, OPENAI};
use crate::youzi::ask::Question;
use crate::youzi::bill;
use crate::youzi::cloud::{KeyStore, Service};
use crate::youzi::data::clip;
use crate::youzi::tools::Scene;
use engine_core::call::Quote;
use engine_core::runtime::{Called, Quoted};
use engine_core::spend::Ledger;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::SystemTime;

/// Where it may be given: someone is there to say yes.
pub const SCENES: &[Scene] = &[Scene::Chat, Scene::Record];
/// Money that isn't a difference (the engine's sums of small floats).
const SAME: f64 = 1e-6;

/// Which of the two services has a key saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Saved {
    pub bailian: bool,
    pub openai: bool,
}

impl Saved {
    pub fn of(keys: &KeyStore) -> Saved {
        Saved { bailian: keys.has(Service::Aliyun.code()), openai: keys.has(Service::OpenAi.code()) }
    }

    pub fn any(self) -> bool {
        self.bailian || self.openai
    }

    /// The only one there is.
    fn only(self) -> Option<&'static str> {
        match (self.bailian, self.openai) {
            (true, false) => Some(BAILIAN),
            (false, true) => Some(OPENAI),
            _ => None,
        }
    }

    /// The tool's definition with only what these keys can do.
    pub fn fit(self, def: &mut Value) {
        let Some(only) = self.only() else { return };
        let f = &mut def["function"];
        if let Some(p) = f["parameters"]["properties"].as_object_mut() {
            if let Some(s) = p.get_mut("service") {
                s["enum"] = json!([only]);
            }
            if only == OPENAI {
                p.remove("speakers");
                p.remove("speaker_count");
            }
        }
        let note = if only == OPENAI { "现在只有 OpenAI 的 Key，都送 OpenAI，分不了说话人" } else { "现在只有百炼的 Key，都送百炼" };
        f["description"] = json!(format!("{}\n{note}", f["description"].as_str().unwrap_or("")));
    }

    /// The model's arguments with the only service there is a key for.
    pub fn settle(self, mut args: Value) -> Result<Value, String> {
        let Some(only) = self.only() else { return if self.any() { Ok(args) } else { Err("没有百炼或 OpenAI 的 Key：用 audio_transcribe 在本机转".into()) } };
        if only == OPENAI && args["speakers"] == true {
            return Err("区分说话人只有百炼做得到，现在没有百炼的 Key（设置 → API 的 Aliyun）".into());
        }
        match args["service"].as_str() {
            Some(s) if s != only => Err(format!("没有{}的 Key，只能送{}", name_of(s), name_of(only).trim_end())),
            _ => {
                args["service"] = json!(only);
                Ok(args)
            }
        }
    }
}

/// (with the space Chinese text puts around a Latin name)
fn name_of(service: &str) -> &'static str {
    if service == OPENAI { " OpenAI " } else { "百炼" }
}

/// Where a call goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Route {
    /// `BAILIAN` | `OPENAI`: the engine's name for the service and its key.
    pub service: &'static str,
    pub speakers: bool,
}

/// The engine's own rule: the service asked for; else 百炼 for speakers, Chinese and auto, OpenAI for English.
pub fn route(args: &Value) -> Route {
    let speakers = args["speakers"] == true;
    let service = match args["service"].as_str() {
        Some(OPENAI) => OPENAI,
        Some(_) => BAILIAN,
        None if !speakers && args["language"] == "en" => OPENAI,
        None => BAILIAN,
    };
    Route { service, speakers }
}

impl Route {
    /// The interface whose key it uses.
    pub fn api(self) -> Service {
        if self.service == OPENAI { Service::OpenAi } else { Service::Aliyun }
    }

    /// (the service's model, as the engine names it; the bill's line)
    fn model(self) -> (&'static str, &'static str) {
        match (self.service, self.speakers) {
            (OPENAI, _) => ("gpt-transcribe", "OpenAI 转写"),
            (_, true) => ("qwen-audio-3.1-asr-flash-filetrans", "百炼转写 · 分人"),
            _ => ("qwen-audio-3.1-asr-flash", "百炼转写"),
        }
    }

    /// The one key the call carries.
    pub fn keys(self, store: &KeyStore) -> Keys {
        Keys { transcription: store.read(self.api().code()).ok().map(|k| (self.service, k.into())), ..Keys::default() }
    }
}

// ---------- asking ----------

/// What I said yes to and is still going on.
#[derive(Debug, Clone, PartialEq)]
pub struct Agreed {
    /// Of the sum the card said, not spent yet.
    left: f64,
    /// The requests I agreed to do over.
    redone: Vec<String>,
}

pub type Jobs = Mutex<HashMap<String, Agreed>>;

/// This run's jobs.
pub static JOBS: std::sync::LazyLock<Jobs> = std::sync::LazyLock::new(Jobs::default);

/// One job: the same recording (as it is now) with the same settings, in one conversation.
fn job(session: i64, file: &Allowed, args: &Value) -> String {
    let meta = std::fs::metadata(&file.path).ok();
    let stamp = meta.map(|m| (m.len(), m.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_nanos().to_string())));
    let r = route(args);
    let or = |k: &str, d: Value| if args[k].is_null() { d } else { args[k].clone() };
    json!([session, file.path.to_string_lossy(), stamp, r.service, r.speakers, args["speaker_count"], args["start"], args["end"], or("track", json!(1)), or("language", json!("auto"))]).to_string()
}

fn money(usd: f64) -> String {
    if usd < 0.01 { "不到 $0.01".into() } else { format!("约 ${:.2}", (usd * 100.0 - SAME).ceil() / 100.0) }
}

/// The card: which recording, how long, about how much, to whom.
fn question(file: &str, args: &Value, quote: &Quote, redo: bool, more: bool, why: &str) -> Question {
    let r = route(args);
    let name = name_of(r.service);
    let part = match (args["start"].as_str(), args["end"].as_str()) {
        (Some(a), Some(b)) => format!("（{a} 到 {b}）"),
        (Some(a), None) => format!("（从 {a} 起）"),
        (None, Some(b)) => format!("（到 {b} 为止）"),
        _ => String::new(),
    };
    let file = clip(file, 60);
    let mut q = if redo { format!("《{file}》{part}有一段没拿到结果，可能已经收过钱。再送{name}转一次？") } else { format!("把《{file}》{part}送{name}转写？") };
    if more {
        q.push_str("剩下的比上次说的贵。");
    }
    q.push_str(&format!("要转 {}，{}。", enginekit::clock((quote.units.max(0.0) * 1000.0) as u64), money(quote.usd)));
    if r.speakers {
        q.push_str("录音会在百炼留 48 小时。");
    }
    q.push_str(why);
    Question { question: q, kind: "judge".into(), options: vec!["是".into(), "否".into()] }
}

/// What `go` needs around it: the app (chat/host.rs) or a test.
pub(crate) trait Desk {
    /// The month's bill still allows it.
    fn allow(&self) -> Result<(), String>;
    async fn quote(&self, args: &Value) -> Result<Quoted, String>;
    /// My answer to a 问我 card.
    async fn ask(&self, q: Question) -> Result<bool, String>;
    /// Runs it, at most for `max_usd`; what it spent.
    async fn run(&self, args: &Value, max_usd: f64) -> (Result<Called, String>, f64);
}

/// How a call ended.
#[derive(Debug)]
pub(crate) enum Ended {
    Called(Called),
    /// I said no: nothing was sent.
    Refused,
    /// Nothing was sent, or the engine broke down.
    Failed(String),
}

/// One call: quoted, asked about when it costs something not agreed to yet, run.
pub(crate) async fn go(desk: &impl Desk, session: i64, file: &Allowed, args: &Value, jobs: &Jobs) -> Ended {
    let open = || jobs.lock().unwrap_or_else(|e| e.into_inner());
    let (quote, why) = match desk.quote(args).await {
        Ok(Quoted::Ready { quote: Some(q), why, .. }) if q.usd.is_finite() => (q, why.unwrap_or_default()),
        Ok(Quoted::Ready { .. }) => return Ended::Failed("引擎算不出价钱，没有上传".into()),
        Ok(Quoted::Failed(e)) => return Ended::Called(Called::Failed(e)),
        Err(e) => return Ended::Failed(e),
    };
    let key = job(session, file, args);
    if quote.usd > 0.0 {
        if let Err(e) = desk.allow() {
            return Ended::Failed(e);
        }
        let had = open().get(&key).cloned();
        let redo = args["redo_unknown"].as_str().filter(|id| !had.as_ref().is_some_and(|a| a.redone.iter().any(|r| r == id)));
        let more = had.as_ref().is_some_and(|a| quote.usd > a.left + SAME);
        if had.is_none() || more || redo.is_some() || args["fresh"] == true {
            match desk.ask(question(&file.id, args, &quote, redo.is_some(), more, &why)).await {
                Ok(true) => {
                    if let Err(e) = desk.allow() {
                        return Ended::Failed(e);
                    }
                    if job(session, file, args) != key {
                        return Ended::Failed("录音在等 Elen 回答时变了，没有上传。原样再调一次，会重新报价".into());
                    }
                }
                Ok(false) => {
                    open().remove(&key);
                    return Ended::Refused;
                }
                Err(e) => return Ended::Failed(e),
            }
            let mut redone = had.map(|a| a.redone).unwrap_or_default();
            redone.extend(redo.map(String::from));
            open().insert(key.clone(), Agreed { left: quote.usd, redone });
        }
    }
    // (taken out while it runs: 停止 drops this in the middle, and what was spent by then isn't known here)
    let agreed = open().remove(&key);
    let (called, spent) = desk.run(args, quote.usd.max(0.0)).await;
    let done = matches!(&called, Ok(Called::Done(d)) if d.data["status"] != "partial");
    if let Some(a) = agreed.filter(|_| !done) {
        open().insert(key, Agreed { left: a.left - spent, ..a });
    }
    match called {
        // (it changed between the quote and the call)
        Ok(Called::Quote { .. }) => Ended::Failed("价钱和刚才报的不一样了，没有上传。原样再调一次，会重新报价".into()),
        Ok(c) => Ended::Called(c),
        Err(e) => Ended::Failed(e),
    }
}

// ---------- running and the bill ----------

/// One call at a time.
static TURN: Mutex<()> = Mutex::new(());

/// The call through `engine`, and what it cost put into the month's bill (slow: off the main thread).
#[allow(clippy::too_many_arguments)]
pub fn billed(cat: &Catalog, args: &Value, allowed: &[Allowed], keys: &Keys, who: Who, max_usd: f64, stopped: &(dyn Fn() -> bool + Sync), bill: &dyn Fn(bill::Entry)) -> (Result<Called, String>, f64) {
    let _turn = loop {
        match TURN.try_lock() {
            Ok(t) => break t,
            Err(std::sync::TryLockError::Poisoned(e)) => break e.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) if stopped() => return (Err("停了，没有上传".into()), 0.0),
            Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(200)),
        }
    };
    let before = in_ledger(&who, route(args).service);
    // (asked about already: yes, also over the engine's own 24-hour line, which the card said)
    let called = enginekit::call_within(cat, CLOUD_TRANSCRIPTION, args, allowed, keys, who.clone(), true, Some(max_usd), stopped);
    let (usage, extra, model) = match &called {
        Ok(Called::Done(d)) => (d.usage.as_ref(), d.extra_usage.as_slice(), d.data["model"].as_str()),
        Ok(Called::Failed(e)) => (e.usage.as_deref(), e.extra_usage.as_slice(), None),
        _ => (None, [].as_slice(), None),
    };
    let r = route(args);
    let (usd, estimated) = match usage {
        Some(u) => (enginekit::spent(usage, extra), u.estimated),
        None if matches!(called, Ok(Called::Done(_) | Called::Quote { .. })) => (0.0, false),
        None => (in_ledger(&who, r.service) - before, true),
    };
    if usd.abs() > SAME {
        let (id, name) = r.model();
        bill(bill::Entry { service: r.api(), model: model.unwrap_or(id).into(), model_name: name.into(), profile: String::new(), usage: bill::Usage::default(), cost: Some(usd), currency: "USD", usd, estimated, mock: false });
    }
    (called, usd)
}

/// What the engine's ledger has from this app at a service, all told (what it puts right later is under the day the
/// request began).
fn in_ledger((app, at): &Who, service: &str) -> f64 {
    let ledger = match at.as_deref() {
        None => Ledger::Shared,
        Some("off") => Ledger::Off,
        Some(dir) => Ledger::At(dir.into()),
    };
    ledger.book("audio", service).entries(SystemTime::UNIX_EPOCH).iter().filter(|e| e.app == *app).map(|e| e.usd).sum()
}

#[cfg(test)]
mod tests;
