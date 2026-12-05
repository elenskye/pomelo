//! 柚子手册 (2.0 P1, read only): every tool (tools/), the prompts (prompts.rs) and each 子代理 with the profiles it uses,
//! its prompts, its tools and its flow (drawn like a skill's: the steps, checks and loops its code really has), as the
//! program has them. Nothing here is stored.

use super::assist::{self, Helper};
use super::assistants::rater::qbank;
use super::assistants::seeker::model as seeker_model;
use super::profiles;
use super::prompts;
use super::skills::{again, check, enginekit, s, Flow};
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

const TR_WAY: &str = "定方向：中英互译时中文多 → 英语，其余 → 简体中文";
const TR_NEXT: &str = "下一段交给模型（第二段起带上一段译文的结尾）";
/// translate.rs `translate_with`, `run`.
pub const TRANSLATE_FLOW: &[Flow] = &[
    s("原文（页面上写的，或柚子委派的）"),
    check("选的本地模型没在运行？", "是", &["先启动它"], TR_WAY, "否"),
    s(TR_WAY),
    s("按换行（再按句末）切成放得下的几段"),
    s(TR_NEXT),
    check("译文被截断？", "是", &["停下：已经写的留着"], "", "否"),
    again("还有没翻的段", TR_NEXT),
    s("译文（边写边存，停止时写好的留着）"),
];

const P2_UPLOAD: &str = "交给 Mathpix 提取";
const P2_ORIGINAL: &str = "原文.mmd 和图片";
const P2_CUT: &str = "切成段：工作模型起草，把关模型审";
const P2_NEXT: &str = "下一段的下一步：整理 → 翻译（几段同时做，前面的先）";
const P2_CHECK: &str = "程序检查这一步";
const P2_SAVED: &str = "存下进度（停了能「继续」）";
const P2_END: &str = "写出译文、整理稿、术语表、工作日志";
const P2_DONE: &str = "结果在输出文件夹";
/// pub2md/job.rs (steps 1–5).
pub const PUB2MD_FLOW: &[Flow] = &[
    s("一份文档：PDF、Word、图片（MD、TXT 直接当原文）"),
    check("同样的文件提取过？", "是", &["用上次 Mathpix 的结果"], P2_ORIGINAL, "否"),
    check("超过花钱规则（一份 $0.5，24 小时 $5）？", "是", &["停下，等你点「上传」"], P2_UPLOAD, "否"),
    s(P2_UPLOAD),
    s(P2_ORIGINAL),
    check("只提取？", "是", &["另存为选的格式"], "", "否"),
    s("画原页图（PDF、图片）"),
    check("英译中？", "是", &["同时：把关模型上网查术语，定术语表"], P2_CUT, "否"),
    s(P2_CUT),
    s(P2_NEXT),
    s("工作模型做（整理时云端模型看原页图；简繁先 OpenCC 转）"),
    check("请求失败？", "是", &["再问一次，再不行换备用模型"], P2_CHECK, "否"),
    s(P2_CHECK),
    check("没过？", "是", &["把关模型排错：带提示重试、拆开、多想、自己做、接受或停下", "每段每步最多 2 次、整份最多 6 次，超了就停（做完的留着）"], P2_SAVED, "过了"),
    check("精修开着？", "是", &["把关模型挑出要改的，原话只出现一次才改"], P2_SAVED, "否"),
    s(P2_SAVED),
    again("还有没做完的段", P2_NEXT),
    check("要翻译？", "是", &["把关模型通读全文，改跨段的问题"], P2_END, "否"),
    s(P2_END),
    check("选了另存为？", "是", &["Mathpix 转成 Word、PDF、LaTeX、HTML（不收费）"], P2_DONE, "否"),
    s(P2_DONE),
];

const SK_READ: &str = "读这项功能的规则、豁免、已确认事实、相关经历档案（同一种语言）";
/// seeker/model.rs `ask`, `youzi_seeker_suggest`, `youzi_seeker_review`.
pub const SEEKER_FLOW: &[Flow] = &[
    s("你点一个功能：选材、审查、润色要点、改写 Summary、润色一条素材"),
    check("云端模型，Seeker 没允许发云端？", "是", &["不发：请你打开，或换本地模型"], "", "否"),
    check("选材、审查、改写 Summary，简历是为某个岗位做的？", "是", &["用 JD 找这家公司资料里最像的段落"], SK_READ, "否"),
    s(SK_READ),
    s("简历写成带短名的 Markdown（S1 章节、E1 经历、P1 要点）"),
    check("超出模型的上下文？", "是", &["停下：请你少用些规则、素材，或换模型"], "", "否"),
    s("模型回答一次（不用工具，最多等 5 分钟）"),
    s("按它能改的短名核对，认不出的那条丢掉"),
    check("选材、润色一条素材？", "是", &["建议回到页面，什么都不存", "你看了再采用"], "", "否"),
    s("批注留在草稿上（一步撤销）"),
    s("你在草稿上采用或不要"),
];

const RT_KEEP: &str = "要进题库或规则的，你点了才写（一步撤销）";
/// rater/qbank.rs `chosen_model`, `call`, `generate`; practice.rs, interview.rs, record.rs.
pub const RATER_FLOW: &[Flow] = &[
    s("你点一个功能：补题、润色答案、挑卡、追问、点评、准备面试、复盘"),
    check("云端模型，Seeker 没允许发云端？", "是", &["不发（Rater 照 Seeker 的设置）"], "", "否"),
    check("复盘 · 记录？", "是", &["开一个只给这次复盘的对话（不进对话列表）", "模型边问边填复盘表", "你确认：存成复盘、删掉对话（一步撤销）"], "", "否"),
    s("读这项功能的规则、答案骨架和要用的资料（素材、经历档案、JD、公司资料、题库）"),
    check("超出模型的上下文？", "是", &["停下：请你少选些，或换模型"], "", "否"),
    s("Rater 的模型回答一次，给 JSON（不用工具）"),
    s("程序核对编号和条数"),
    check("补题、润色答案？", "是", &["列出来让你勾选，或给出改动让你采用"], RT_KEEP, "否"),
    s("挑的卡、追问、点评、速查卡、总结放在页面上"),
    s(RT_KEEP),
];

const IM_READ: &str = "几份同时交给模型，读出每一笔（算作、分类、备注、疑点）";
const IM_CHECK: &str = "逐个值检查，不对的留空、标疑点";
const IM_DONE: &str = "你核对后入账（一步撤销）";
/// importer.rs `youzi_importer_extract`, then `youzi_importer_match` (the page runs it right after).
pub const IMPORTER_FLOW: &[Flow] = &[
    s("你选几份账单：Excel、PDF、截图"),
    check("不是云端模型，或钱来钱往不许发云端、隐藏着？", "是", &["用不了：换预设或改设置"], "", "否"),
    s("Excel 变成编号的文字行，PDF 和截图变成图片，分成几份"),
    s(IM_READ),
    check("回答太长被截断？", "是", &["这份拆成两半再读"], IM_READ, "否"),
    check("有 Excel 行漏了？", "是", &["再问一次，还漏就单列一行待核对"], IM_CHECK, "否"),
    s(IM_CHECK),
    s("存成一批待核对的行（一步撤销）"),
    s("查重：每一笔和日期前后的账对照，模型判断合并、新的或问你"),
    check("要合并，但金额、币种、时间、渠道对不上？", "是", &["不合并，改成问你"], IM_DONE, "否"),
    s(IM_DONE),
];

const JN_LOOK: &str = "模型看概览、文件夹、按条件找、开发环境（只看名字和大小）";
const JN_RUN: &str = "你点了才执行";
/// janitor/agent.rs.
pub const JANITOR_FLOW: &[Flow] = &[
    s("你在 Agent 页说一句（或柚子委派）"),
    s("系统消息带上 SKILL 和这次扫描的情况"),
    s(JN_LOOK),
    check("要跑只读命令（du、ls、brew list……）？", "是", &["直接跑，输出交回模型（假 Mac 里不真跑）"], JN_LOOK, "否"),
    again("不够就再看、再搜（一条回答最多 12 轮）", JN_LOOK),
    s("提议卡片：移到废纸篓、跑命令、加进一键清理（备份另有几种）"),
    s("Rust 先查：路径在不在、碰没碰受保护的地方"),
    check("命令含 sudo？", "是", &["只给命令，不出「执行」"], "", "否"),
    check("碰到受保护的地方？", "是", &["标「受保护」，执行前再确认一次"], JN_RUN, "否"),
    s(JN_RUN),
    s("废纸篓、命令不能撤销；规则一步撤销，再扫一遍"),
];

const WK_OPEN: &str = "开一个后台对话，用 Worker 的预设";
const WK_LOOK: &str = "读交给它的文件、联网搜索、查柚儿园的数据（工具箱只列、只读）";
const WK_END: &str = "结论回到主对话，柚子说一句";
/// delegate.rs `start`, `pump`, `run_talk`, `deliver`.
pub const WORKER_FLOW: &[Flow] = &[
    s("柚子委派一件事（只带这件事和点名的材料）"),
    check("已经有 3 个在做？", "是", &["排队，前面的做完一个就开始"], WK_OPEN, "否"),
    s(WK_OPEN),
    s(WK_LOOK),
    again("不够就再查", WK_LOOK),
    s("写结论：先说结果，再写要点和出处（不记、不改、不提卡片，不问你）"),
    check("你按了停止？", "是", &["已经写的就是结论"], WK_END, "否"),
    s(WK_END),
];

const TD_EMBED: &str = "分好的段切成小块存进向量，以后按意思找回";
/// tidy.rs `pass`, `sync`, `jobs`; what a request gets: `earlier` (context.rs).
pub const TIDY_FLOW: &[Flow] = &[
    s("每分钟一次：主对话和各个子对话（正在写的子对话跳过）"),
    s("停了 30 分钟或一段太长，就分出一段"),
    s("分好的段：整理的模型写话题（8 字内）和摘要（300 字内；3 次不成就不写）"),
    check("有段过了 7 天，或周过了 12 周？", "是", &["合成这一周的、这个月的摘要"], "记忆本要整理（你叫了，或常驻太多）就整理", "否"),
    s("记忆本要整理（你叫了，或常驻太多）就整理"),
    s(TD_EMBED),
    s("下次提问：最近的原文照发，更早的换成月、周、段的摘要"),
];

const HW_ASK: &str = "模型回答一次（只给这段文字和这次的要求）";
/// assist.rs: 润色, 见字如面's 润色 and 续写, 呦呦漫游's English title and summary (`Helper::Write`).
pub const WRITE_FLOW: &[Flow] = &[
    s("你在面板上点润色、续写，或英文标题和摘要"),
    check("念念不忘的笔记，或文章加密了、在废纸篓里？", "是", &["不帮，直接说"], "", "否"),
    check("云端模型，这个模块不许发云端？", "是", &["不发：请你换本地模型"], "", "否"),
    check("选的本地模型没在运行？", "是", &["先启动它"], HW_ASK, "否"),
    s(HW_ASK),
    s("去掉引号、代码框和「改好的：」这类开头"),
    s("放在面板上，你决定用不用"),
];

const HF_READ: &str = "Rust 逐个字段读，对不上的丢掉（日期再核一遍）";
const HF_DONE: &str = "填进面板或列出来让你挑，你保存才写";
/// assist.rs: 补全, 贴 JD, 拆成子任务, 笔记转待办, 可能漏带的, 一句话填好 / 改好 (`Helper::Fill`).
pub const FILL_FLOW: &[Flow] = &[
    s("你在面板上点补全、贴 JD、拆子任务、一句话填好或改好……"),
    check("云端模型，这个模块不许发云端？", "是", &["不发：请你换本地模型"], "", "否"),
    check("选的本地模型没在运行？", "是", &["先启动它"], "模型回答一次，给 JSON（带上这个模块的字段和类型）", "否"),
    s("模型回答一次，给 JSON（带上这个模块的字段和类型）"),
    s(HF_READ),
    check("一句话填好新书、新影视？", "是", &["书单 / 影单检索按名字查作者、国家、类型，查到就用它的"], HF_DONE, "否"),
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

/// The 子代理, as they are set now.
fn agents(c: &Connection) -> Vec<Agent> {
    let names: Vec<(String, String)> = profiles::list(c).unwrap_or_default().into_iter().map(|p| (p.code(), p.name)).collect();
    let name = |code: Option<String>| code.and_then(|code| names.iter().find(|(c, _)| *c == code).map(|(_, n)| n.clone()));
    let one = |label: &str, code: Option<String>| Use { label: label.to_string(), profile: name(code.clone()), code };
    let tools_of = |scene: Scene| tools::SPECS.iter().filter(|s| s.scenes == [scene]).map(|s| s.name.to_string()).collect::<Vec<_>>();
    let yearly: Option<String> = c.query_row("SELECT model FROM schedules WHERE builtin = 'yearly'", [], |r| r.get(0)).optional().ok().flatten().flatten();
    // Seeker / Rater: the default, then each function that has its own
    let seeker = std::iter::once(one("默认", seeker_at(c, "$.model"))).chain(seeker_model::FUNCTIONS.iter().filter_map(|(k, label)| seeker_at(c, &format!("$.features.{k}.model")).map(|m| one(label, Some(m))))).collect();
    let rater = std::iter::once(one("默认", pref_at(c, "rater.options", "$.model"))).chain(qbank::FEATURES.iter().filter_map(|(k, label)| pref_at(c, "rater.options", &format!("$.features.{k}.model")).map(|m| one(label, Some(m))))).collect();
    let mut janitor_tools = tools_of(Scene::Janitor);
    janitor_tools.extend([super::skills::WEB_TOOL.to_string(), super::ask::TOOL.to_string()]);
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
        Agent { id: "worker", name: "Worker", profiles: vec![one("工作", super::delegate::worker_model(c))], prompts: prompts::of_owner("Worker"), tools: tools::SPECS.iter().filter(|s| s.scenes.contains(&Scene::Worker)).map(|s| s.name.to_string()).collect(), flow: flow_of("worker") },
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
    let (agents, (seeker, rater)) = st.youzi.with_db(|c| Ok((agents(c), prompts::Sources::youzi(c))))?;
    let shown = prompts::shown(&prompts::Sources { today, act, seeker, rater });
    let listed = tools::handbook(&cat);
    let groups = tools::GROUPS.iter().map(|g| g.label()).filter(|g| listed.iter().any(|t| t.group == *g)).collect();
    Ok(Handbook { groups, owners: prompts::OWNERS.to_vec(), tools: listed, prompts: shown, agents })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::youzi::store::tests::memory_db;

    /// Every 子代理 has its flow (skills/mod.rs `every_flow_joins_its_own_steps` checks them), and no flow is listed twice.
    #[test]
    fn every_agent_has_a_flow() {
        let c = memory_db();
        let list = agents(&c);
        for a in &list {
            assert!(!a.flow.is_empty(), "{}", a.id);
        }
        assert_eq!(list.len(), FLOWS.len());
        assert!(FLOWS.iter().all(|(id, _)| list.iter().any(|a| a.id == *id)));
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
