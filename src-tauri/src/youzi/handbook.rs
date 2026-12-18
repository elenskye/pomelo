//! 柚子手册 (read only): every model-facing tool (tools/), the prompts (prompts.rs) and each 子代理 with the profiles it uses,
//! its prompts, its tools and its flow (drawn like a skill's: the steps, checks and loops its code really has), as the
//! program has them. Nothing here is stored.

use super::assist::{self, Helper};
use super::assistants::rater::qbank;
use super::assistants::seeker::model as seeker_model;
use super::profiles;
use super::prompts;
use super::skills::{self, again, check, enginekit, s, Env, Flow};
use super::tools::{self, Scene};
use crate::AppState;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize)]
pub struct Use {
    /// Where in the 子代理 it is used (「翻译」「备用」).
    pub label: String,
    /// The profile's name; None = 柚子现在选的.
    pub profile: Option<String>,
    /// Its code as stored (profile:<id>; None = 柚子现在选的), for a picker.
    pub code: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Agent {
    /// Its module id (helper-write / helper-fill for the panels' two helpers).
    pub id: &'static str,
    pub name: &'static str,
    pub profiles: Vec<Use>,
    /// prompts.rs keys.
    pub prompts: Vec<&'static str>,
    pub tools: Vec<String>,
    pub flow: &'static [Flow],
}

#[derive(Debug, Clone, Serialize)]
pub struct Handbook {
    pub groups: Vec<&'static str>,
    pub owners: Vec<&'static str>,
    pub tools: Vec<tools::Listed>,
    pub prompts: Vec<prompts::Shown>,
    pub agents: Vec<Agent>,
}

/// A JSON path of a youzi.db preference (None: not set, or not a string).
fn pref_at(c: &Connection, key: &str, path: &str) -> Option<String> {
    c.query_row("SELECT json_extract(value, ?2) FROM preferences WHERE key = ?1 AND json_valid(value)", [key, path], |r| r.get::<_, Option<String>>(0)).optional().ok().flatten().flatten()
}

fn seeker_at(c: &Connection, path: &str) -> Option<String> {
    c.query_row("SELECT json_extract(options, ?1) FROM seeker_settings WHERE json_valid(options) LIMIT 1", [path], |r| r.get::<_, Option<String>>(0)).optional().ok().flatten().flatten()
}

// ---------- the flows (skills/mod.rs `Flow`; mockIpc.ts mirrors them: `handbook_flows_json`) ----------

const TR_WAY: &str = "定方向（中英互译：中文多译英，否则译中）";
const TR_CUT: &str = "按换行、句末切成放得下的几段";
const TR_NEXT: &str = "下一段交给模型（带上一段的结尾）";
/// translate.rs `youzi_translate_run`, `run`, `translate_with`.
pub const TRANSLATE_FLOW: &[Flow] = &[
    s("原文：页面上写的，或柚子委派的"),
    s(TR_WAY),
    s(TR_CUT),
    s(TR_NEXT),
    check("译文被截断？", "是", &["停下：写好的留着"], "", "否"),
    again("还有没翻的段", TR_NEXT),
    s("译文边写边存，停止时写好的留着"),
];

const P2_UPLOAD: &str = "交给 Mathpix 提取";
const P2_ORIGINAL: &str = "原文.mmd 和图片";
const P2_DO: &str = "工作模型整理或翻译一块";
const P2_SAVED: &str = "存下进度（停了能「继续」）";
const P2_END: &str = "写出译文、整理稿、术语表和日志";
const P2_DONE: &str = "结果在输出文件夹";
/// pub2md/job.rs `steps` (1–5), `clean_one` / `translate_one`, `again`.
pub const PUB2MD_FLOW: &[Flow] = &[
    s("一份文档：PDF、Word、图片或文本"),
    check("文本，或同样的文件提取过？", "是", &["直接用，不上传"], P2_ORIGINAL, "否"),
    check("超过花钱规则？", "是", &["停下，等你点「上传」"], P2_UPLOAD, "否"),
    s(P2_UPLOAD),
    s(P2_ORIGINAL),
    check("只提取？", "是", &["另存为选的格式"], "", "否"),
    s("切成块（英译中时同时定术语表）"),
    s(P2_DO),
    check("请求失败？", "是", &["过一会再问，再不行换备用模型"], P2_DO, "否"),
    check("程序检查没过？", "是", &["把关模型选：重做、拆开、自己做、接受或停下"], P2_DO, "过了"),
    check("精修开着？", "是", &["把关模型挑错改字"], P2_SAVED, "否"),
    s(P2_SAVED),
    again("还有没做完的块（几块同时做）", P2_DO),
    check("要翻译？", "是", &["把关模型通读全文，改跨块的问题"], P2_END, "否"),
    s(P2_END),
    check("选了另存为？", "是", &["Mathpix 转成 Word、PDF 等（不收费）"], P2_DONE, "否"),
    s(P2_DONE),
];

const SK_READ: &str = "读这项功能的规则、事实和经历档案";
/// seeker/model.rs `ask`, `parse`, `notes_from`; `youzi_seeker_suggest`, `youzi_seeker_review`.
pub const SEEKER_FLOW: &[Flow] = &[
    s("你点一个功能：选材、审查、润色……"),
    check("云端模型，Seeker 没允许发云端？", "是", &["不发：请你打开"], "", "否"),
    check("选材、审查、Summary，简历挂了岗位？", "是", &["按 JD 找这家公司资料里最像的段落"], SK_READ, "否"),
    s(SK_READ),
    check("超出模型的上下文？", "是", &["停下：请你少用些规则、素材，或换模型"], "", "否"),
    s("模型回答一次（不用工具，最多等 5 分钟）"),
    check("回答被截断？", "是", &["停下：请你缩小范围再试"], "", "否"),
    check("选材、润色一条素材？", "是", &["编号对不上就整个不用", "建议回到页面，你看了再采用"], "", "否"),
    s("按短名写成批注，认不出的那条丢掉"),
    s("批注留在草稿上（一步撤销），你采用或不要"),
];

/// rater/qbank.rs `chosen_model`, `call`, `generate`; practice.rs, interview.rs, record.rs.
pub const RATER_FLOW: &[Flow] = &[
    s("你点一个功能：补题、练习、面试、复盘……"),
    check("云端模型，Seeker 没允许发云端？", "是", &["不发（Rater 照 Seeker 的设置）"], "", "否"),
    check("复盘 · 记录？", "是", &["开一个只给这次复盘的对话", "模型边问边填复盘表", "你确认：存成复盘、删掉对话"], "", "否"),
    s("读规则、答案骨架和要用的资料"),
    check("超出模型的上下文？", "是", &["停下：请你少选些，或换模型"], "", "否"),
    s("模型回答一次，给 JSON（最多等 5 分钟）"),
    check("被截断，或编号、条数对不上？", "是", &["停下：请你重试或换模型"], "", "否"),
    check("补题、润色答案、挑卡？", "是", &["列在页面上，你勾选、采用才写"], "", "否"),
    s("追问、点评、速查卡、总结直接存下（一步撤销）"),
    s("要进题库或规则的，你点了才写"),
];

const IM_READ: &str = "分几份同时让模型读出每一笔";
const IM_CHECK: &str = "逐个值检查，不对的留空、标疑点";
const IM_DONE: &str = "你核对后入账（一步撤销）";
/// importer.rs `youzi_importer_extract`, then `youzi_importer_match` (the page runs it right after).
pub const IMPORTER_FLOW: &[Flow] = &[
    s("你选几份账单：Excel、PDF、截图"),
    check("收支不发云端、隐藏着？", "是", &["用不了：请你改设置"], "", "否"),
    s("Excel 变成编号的行，PDF、截图变成图片"),
    s(IM_READ),
    check("回答太长被截断？", "是", &["这份拆成两半再读"], IM_READ, "否"),
    check("有 Excel 行漏了？", "是", &["再问一次，还漏就单列一行待核对"], IM_CHECK, "否"),
    s(IM_CHECK),
    s("存成一批待核对的行（一步撤销）"),
    s("模型查重：合并、算新的，或问你"),
    check("要合并，但金额、日期、渠道对不上？", "是", &["不合并，改成问你"], IM_DONE, "否"),
    s(IM_DONE),
];

const JN_LOOK: &str = "模型看名字和大小，跑只读命令";
const JN_RUN: &str = "你点了才执行";
/// janitor/agent.rs (+ backup/look.rs, backup/cards.rs).
pub const JANITOR_FLOW: &[Flow] = &[
    s("你说一句、柚子委派，或插上硬盘自动看"),
    s("带上 SKILL 和这次扫描、备份的情况"),
    s(JN_LOOK),
    again("不够就再看、再搜（一条回答最多 12 轮）", JN_LOOK),
    s("提议卡片：废纸篓、命令、一键清理、硬盘上改名"),
    check("路径不在，或碰到不能动的地方？", "是", &["不出卡片，告诉模型"], "", "否"),
    check("命令含 sudo？", "是", &["只给命令，你去终端跑"], "", "否"),
    check("碰到受保护的地方？", "是", &["标「受保护」，执行前再确认一次"], JN_RUN, "否"),
    s(JN_RUN),
    s("规则能撤销并重扫；别的都不能撤销"),
];

const WK_OPEN: &str = "开一个后台对话，用 Worker 的预设";
const WK_LOOK: &str = "读文件、联网搜索、查柚儿园的数据（只读）";
const WK_END: &str = "等主对话空下来，接回结论，柚子说一句";
/// delegate.rs `start`, `pump`, `run_talk`, `stop`, `deliver`.
pub const WORKER_FLOW: &[Flow] = &[
    s("柚子委派一件事，只带它和点名的材料"),
    check("已经有 3 个在做？", "是", &["排队，空出一个就开始"], WK_OPEN, "否"),
    s(WK_OPEN),
    s(WK_LOOK),
    again("不够就再查（一条回答最多 4 轮）", WK_LOOK),
    s("写结论：先说结果，再写要点和出处"),
    check("你按了停止？", "是", &["已经写的就是结论"], WK_END, "否"),
    s(WK_END),
];

const TD_MEMO: &str = "记忆本要整理（你叫了或常驻太多）就整理";
/// tidy.rs `pass`, `sync`, `jobs`; memory.rs `tidy_needed`, `tidy_pass`; what a request gets: `earlier` (context.rs).
pub const TIDY_FLOW: &[Flow] = &[
    s("每分钟看一遍各个对话（在写的子对话跳过）"),
    s("停了 30 分钟或一段太长，就分出一段"),
    s("整理的模型给每段写话题和摘要（3 次不成就算了）"),
    check("段过了 7 天，或周过了 12 周？", "是", &["合成这一周、这个月的摘要"], TD_MEMO, "否"),
    s(TD_MEMO),
    s("主对话的段存进向量，以后按意思找回"),
    s("下次提问：最近的原文照发，更早的换成摘要"),
];

const HW_ASK: &str = "模型回答一次（只给这段文字和要求）";
/// assist.rs: 润色, 见字如面's 润色 and 续写, 呦呦漫游's English title and summary (`Helper::Write`).
pub const WRITE_FLOW: &[Flow] = &[
    s("你点润色、续写，或英文标题和摘要"),
    check("笔记，或加密、在废纸篓里的文章？", "是", &["不帮，直接说"], "", "否"),
    check("这个模块不许发云端？", "是", &["不发：直接说"], "", "否"),
    s(HW_ASK),
    check("什么都没写出？", "是", &["说没写出，请你再试"], "", "否"),
    s("只留改好的文字，你决定用不用"),
];

const HF_ASK: &str = "模型回答一次，给 JSON（带上字段和类型）";
const HF_DONE: &str = "填进面板或列出来让你挑，你保存才写";
/// assist.rs: 补全, 贴 JD, 拆成子任务, 笔记转待办, 可能漏带的, 一句话填好 / 改好 (`Helper::Fill`).
pub const FILL_FLOW: &[Flow] = &[
    s("你点补全、拆子任务、一句话填好……"),
    check("补全书、影视，检索全查到了？", "是", &["直接填，不叫模型"], "", "否"),
    check("这个模块不许发云端？", "是", &["不发：直接说"], "", "否"),
    s(HF_ASK),
    s("逐个字段核对，对不上的丢掉"),
    check("补全或一句话填好书、影视？", "是", &["检索查到的优先"], HF_DONE, "否"),
    s(HF_DONE),
];

/// Every 子代理's flow by id (the tests check them all).
pub const FLOWS: [(&str, &[Flow]); 11] = [
    ("translate", TRANSLATE_FLOW),
    ("pub2md", PUB2MD_FLOW),
    ("seeker", SEEKER_FLOW),
    ("rater", RATER_FLOW),
    ("importer", IMPORTER_FLOW),
    ("janitor", JANITOR_FLOW),
    ("worker", WORKER_FLOW),
    ("atlas", super::yearly::FLOW),
    ("tidy", TIDY_FLOW),
    ("helper-write", WRITE_FLOW),
    ("helper-fill", FILL_FLOW),
];

fn flow_of(id: &str) -> &'static [Flow] {
    FLOWS.iter().find(|(k, _)| *k == id).map_or(&[], |(_, f)| f)
}

/// Worker's tools as `tools::offer` gives a delegation that has everything to work on (files with a PDF and text, big
/// tables; every module readable): the toolboxes only list and read, the engine's free PDF reads, nothing paid by the call.
fn worker_tools(c: &Connection, env: Env) -> Vec<String> {
    let made = vec![
        super::data::Made { key: "list/0".into(), name: String::new(), template: crate::modules::custom::Template::List },
        super::data::Made { key: "progress/0".into(), name: String::new(), template: crate::modules::custom::Template::Progress },
    ];
    let access = super::data::Access { hidden: vec![], cloud: true, cloud_allowed: vec![super::assistants::janitor::agent::MODULE.into()], made };
    let ctx = skills::Ctx { files: true, kb: false, text: true, scheduled: true, pdf: true, tables: true, docs: true };
    let situation = tools::Situation { ctx, unattended: true, attachment_engines: vec!["pdf".into(), "txt".into(), "excel".into(), "word".into()], ..Default::default() };
    let plan = tools::offer(c, env, &access, Scene::Worker, &situation).unwrap_or_default();
    let mut names: Vec<String> = plan.tools.iter().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect();
    for t in &plan.deferred {
        if let Some(n) = t["function"]["name"].as_str().filter(|n| !names.iter().any(|x| x == n)) {
            names.push(n.to_string());
        }
    }
    names
}

/// The 子代理, as they are set now.
fn agents(c: &Connection, env: Env) -> Vec<Agent> {
    let names: Vec<(String, String)> = profiles::list(c).unwrap_or_default().into_iter().map(|p| (p.code(), p.name)).collect();
    let name = |code: Option<String>| code.and_then(|code| names.iter().find(|(c, _)| *c == code).map(|(_, n)| n.clone()));
    let one = |label: &str, code: Option<String>| Use { label: label.to_string(), profile: name(code.clone()), code };
    let tools_of = |scene: Scene| tools::SPECS.iter().filter(|s| s.scenes == [scene]).map(|s| s.name.to_string()).collect::<Vec<_>>();
    let yearly: Option<String> = c.query_row("SELECT model FROM schedules WHERE builtin = 'yearly'", [], |r| r.get(0)).optional().ok().flatten().flatten();
    // Seeker / Rater: the default, then each function that has its own
    let seeker = std::iter::once(one("默认", seeker_at(c, "$.model"))).chain(seeker_model::FUNCTIONS.iter().filter_map(|(k, label)| seeker_at(c, &format!("$.features.{k}.model")).map(|m| one(label, Some(m))))).collect();
    let rater = std::iter::once(one("默认", pref_at(c, "rater.options", "$.model"))).chain(qbank::FEATURES.iter().filter_map(|(k, label)| pref_at(c, "rater.options", &format!("$.features.{k}.model")).map(|m| one(label, Some(m))))).collect();
    let mut janitor_tools = tools_of(Scene::Janitor);
    janitor_tools.extend([super::skills::web::TOOL.to_string(), super::ask::TOOL.to_string()]);
    vec![
        Agent { id: "translate", name: "Translator", profiles: vec![one("翻译", pref_at(c, "assistant.translate", "$.settings.model"))], prompts: prompts::of_owner("Translator"), tools: vec![], flow: flow_of("translate") },
        Agent {
            id: "pub2md",
            name: "Pub2MD",
            profiles: vec![one("工作", pref_at(c, "assistant.pub2md", "$.settings.worker")), one("把关", pref_at(c, "assistant.pub2md", "$.settings.supervisor")), one("备用", pref_at(c, "assistant.pub2md", "$.settings.backup").filter(|b| !b.is_empty()))],
            prompts: prompts::of_owner("Pub2MD"),
            tools: tools_of(Scene::Pub2md),
            flow: flow_of("pub2md"),
        },
        Agent { id: "seeker", name: "Seeker", profiles: seeker, prompts: prompts::of_owner("Seeker"), tools: vec![], flow: flow_of("seeker") },
        Agent { id: "rater", name: "Rater", profiles: rater, prompts: prompts::of_owner("Rater"), tools: tools_of(Scene::Record), flow: flow_of("rater") },
        Agent { id: "importer", name: "Importer", profiles: vec![one("识别账单", pref_at(c, "assistant.importer", "$.model"))], prompts: prompts::of_owner("Importer"), tools: vec![], flow: flow_of("importer") },
        Agent { id: "janitor", name: "DevJanitor", profiles: vec![one("Agent", pref_at(c, "assistant.janitor", "$.agent.model"))], prompts: prompts::of_owner("DevJanitor"), tools: janitor_tools, flow: flow_of("janitor") },
        Agent { id: "worker", name: "Worker", profiles: vec![one("工作", super::delegate::worker_model(c))], prompts: prompts::of_owner("Worker"), tools: worker_tools(c, env), flow: flow_of("worker") },
        Agent { id: "atlas", name: "Atlas", profiles: vec![one("年度总结", yearly)], prompts: prompts::of_owner("Atlas"), tools: vec![], flow: flow_of("atlas") },
        Agent { id: "tidy", name: "整理", profiles: vec![one("整理", super::tidy::profile(c).ok())], prompts: prompts::of_owner("整理"), tools: vec![], flow: flow_of("tidy") },
        Agent { id: "helper-write", name: "写", profiles: vec![one("写", assist::model_choice(c, Helper::Write))], prompts: prompts::of_owner("面板帮手 · 写"), tools: vec![], flow: flow_of("helper-write") },
        Agent { id: "helper-fill", name: "填", profiles: vec![one("填", assist::model_choice(c, Helper::Fill))], prompts: prompts::of_owner("面板帮手 · 填"), tools: vec![], flow: flow_of("helper-fill") },
    ]
}

/// The whole 手册. The engine's list is read off the main thread (it may start `engine`).
#[tauri::command]
pub async fn youzi_handbook(app: AppHandle) -> Result<Handbook, String> {
    let cat = tauri::async_runtime::spawn_blocking(enginekit::catalog).await.map_err(|e| e.to_string())?;
    let st = app.state::<AppState>();
    // one lock at a time
    let (today, act) = st.with_db(|c| Ok(prompts::Sources::pomelo(c)))?;
    let (agents, (seeker, rater), mine, bases) = st.youzi.with_db(|c| Ok((agents(c, st.youzi.env()), prompts::Sources::youzi(c), prompts::mine(c)?, prompts::bases(c)?)))?;
    let shown = prompts::shown(&prompts::Sources { today, act, seeker, rater, mine }, &bases);
    let listed = tools::handbook(&cat);
    let groups = tools::GROUPS.iter().map(|g| g.label()).filter(|g| listed.iter().any(|t| t.group == *g)).collect();
    Ok(Handbook { groups, owners: prompts::OWNERS.to_vec(), tools: listed, prompts: shown, agents })
}

/// A 子代理's prompts as sent (看全文): name and text, mine where I changed them.
pub fn agent_prompts(st: &AppState, id: &str) -> Result<Vec<(String, String)>, String> {
    let (today, act) = st.with_db(|c| Ok(prompts::Sources::pomelo(c)))?;
    let (list, (seeker, rater), mine) = st.youzi.with_db(|c| Ok((agents(c, st.youzi.env()), prompts::Sources::youzi(c), prompts::mine(c)?)))?;
    let agent = list.into_iter().find(|a| a.id == id).ok_or("没有这个子代理")?;
    let shown = prompts::shown(&prompts::Sources { today, act, seeker, rater, mine }, &Default::default());
    Ok(agent.prompts.iter().filter_map(|k| shown.iter().find(|p| p.key == *k)).map(|p| (p.name.to_string(), p.text.clone())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;

    /// Every 子代理 has its flow (skills/mod.rs `every_flow_joins_its_own_steps` checks them), and no flow is listed twice.
    #[test]
    fn every_agent_has_a_flow() {
        let c = memory_db();
        let keys = crate::youzi::cloud::KeyStore::memory();
        let list = agents(&c, Env { mode: crate::youzi::Mode::Mock, keys: &keys });
        for a in &list {
            assert!(!a.flow.is_empty(), "{}", a.id);
        }
        assert_eq!(list.len(), FLOWS.len());
        assert!(FLOWS.iter().all(|(id, _)| list.iter().any(|a| a.id == *id)));
    }

    /// Worker's tools are what `tools::offer` gives it: the toolboxes' reads (the engine's PDF, text…); no writing, no
    /// 问我, nothing paid by the call but 联网搜索.
    #[test]
    fn worker_lists_what_it_is_offered() {
        let c = memory_db();
        let keys = crate::youzi::cloud::KeyStore::memory();
        let env = Env { mode: crate::youzi::Mode::Mock, keys: &keys };
        let list = agents(&c, env);
        let worker = &list.iter().find(|a| a.id == "worker").unwrap().tools;
        assert!(worker.iter().any(|t| t == "pdf_read") && worker.iter().any(|t| t == "pomelo_todo") && worker.iter().any(|t| t == "txt_read"), "{worker:?}");
        for t in worker {
            // (联网搜索's web_tavily is paid by the call but a Worker always searched)
            assert!((!enginekit::metered(t) || t == skills::web::TOOL) && !enginekit::writes(t) && t != super::super::ask::TOOL, "{t}");
            assert!(tools::effect(t) == Some(tools::Effect::Read), "{t}");
        }
        // the toolboxes it gets only read
        let plan = tools::offer(&c, env, &super::super::data::Access { hidden: vec![], cloud: true, cloud_allowed: vec![], made: vec![] }, Scene::Worker, &tools::Situation { ctx: skills::Ctx { files: true, kb: false, text: true, scheduled: true, pdf: true, tables: true, docs: true }, attachment_engines: vec!["pdf".into(), "txt".into(), "excel".into(), "word".into()], ..Default::default() }).unwrap();
        assert!(plan.tools.iter().any(|t| t["function"]["name"] == "txt_find"));
        assert!(!plan.tools.iter().any(|t| t["function"]["name"].as_str().is_some_and(enginekit::writes)));
    }

    /// The flows as JSON for mockIpc.ts (`cargo test handbook_flows_json -- --ignored --nocapture`).
    #[test]
    #[ignore]
    fn handbook_flows_json() {
        for (id, flow) in FLOWS {
            println!("FLOW {id} {}", serde_json::to_string(flow).unwrap());
        }
    }
}
