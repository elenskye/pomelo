// 柚子's 技能 and 手册 in the browser mock (Rust skills/, handbook.rs, prompts.rs).
// ---- 技能 (skills/): switches, keys, mock lookups and web search ----
import type { SkillFlowNode, EditItem } from "@/modules/youzi/api";
import { pPromptMine, P_FLOOR, P_PERSONA, P_BRIEF_KEY } from "./youziTalkMock";
import { pBriefDefault, pYearlyFlow } from "./youziScheduleMock";
import { pky, type PSource, type PMsg, type Emit, MOCK_REPLY, MOCK_REASONING } from "./youziMock";
import { pkb, pKbName, pKbOwn } from "./youziKbMock";
import type { PQuery } from "./youziDataMock";
import { toYmd } from "@/shared/dates";
type PSkillDef = { key: string; name: string; group: string; flow: SkillFlowNode[]; keys: { account: string; label: string; required: boolean }[] };
/** tools/mod.rs `GROUPS` (key, name), 插件 from 联网搜索 on. */
export const P_GROUPS: [string, string][] = [["records", "查数据"], ["changes", "记和改"], ["search", "搜索和回想"], ["memory", "记忆本"], ["kb", "知识库"], ["reader", "读文件"], ["schedule", "定时任务"], ["open", "打开页面"], ["side", "子对话 · 委派"], ["ask", "问我"], ["works", "书影检索"], ["career", "求职资料 · 出题"], ["online", "联网搜索"], ["pdf", "PDF"], ["office", "Word · Excel"], ["text", "PPT · 文本"], ["media", "图片 · 录音"]];
export const P_SKILLS: PSkillDef[] = [
  { key: "books", name: "general-book-lookup", group: "works", flow: [{"kind":"step","text":"书名（和作者）"},{"kind":"step","text":"Wikidata 按书名找，作者对得上的优先"},{"kind":"check","ask":"Wikidata 没找到？","yes":"是","side":["Open Library 按书名找","也没有就说查不到，不编"],"join":"作者 · 国家 · 类型","no":"找到了"},{"kind":"step","text":"Open Library 核对作者"},{"kind":"check","ask":"作者对不上？","yes":"是","side":["以 Wikidata 为准，注明不一样"],"join":"作者 · 国家 · 类型","no":"对得上"},{"kind":"step","text":"作者 · 国家 · 类型"}], keys: [] },
  { key: "films", name: "general-film-lookup", group: "works", flow: [{"kind":"step","text":"名称（和导演）"},{"kind":"step","text":"Wikidata 按名称找，导演对得上的优先"},{"kind":"check","ask":"Wikidata 没找到？","yes":"是","side":["TMDb（填了 Token）或 Jikan 按名称找","也没有就说查不到，不编"],"join":"导演 · 国家 · 类型","no":"找到了"},{"kind":"check","ask":"电影、剧集，填了 TMDb Token？","yes":"是","side":["TMDb 核对导演"],"join":"导演 · 国家 · 类型","no":"否"},{"kind":"check","ask":"是动漫？","yes":"是","side":["Jikan 核对"],"join":"导演 · 国家 · 类型","no":"否"},{"kind":"step","text":"不核对，只用 Wikidata"},{"kind":"step","text":"导演 · 国家 · 类型"}], keys: [{ account: "tmdb", label: "TMDb Read Access Token", required: false }] },
  { key: "web", name: "general-web-search", group: "online", flow: [{"kind":"step","text":"问题"},{"kind":"step","text":"柚子写搜索词"},{"kind":"step","text":"引擎用 Tavily 搜（web_tavily），读搜到的网页摘要"},{"kind":"again","text":"不够就换个词再搜（一条回答最多查 12 轮）","back":"柚子写搜索词"},{"kind":"step","text":"回答带来源"}], keys: [{ account: "tavily", label: "Tavily API Key", required: true }] },
  { key: "files", name: "general-file-reader", group: "reader", flow: [{"kind":"step","text":"这个问题带的文件"},{"kind":"check","ask":"放得进这次的篇幅？","yes":"是","side":["全文随问题发给模型"],"join":"回答标出处","no":"放不下"},{"kind":"step","text":"先给目录和按问题挑出的段落"},{"kind":"step","text":"柚子按段号读 / 按字找"},{"kind":"again","text":"不够就再读（一条回答最多查 12 轮）","back":"柚子按段号读 / 按字找"},{"kind":"check","ask":"问到文档里的图？","yes":"是","side":["列出 Word、PowerPoint、PDF 里的图片","云端模型看一张（PDF 看整页）"],"join":"回答标出处","no":"否"},{"kind":"step","text":"回答标出处"}], keys: [] },
  { key: "kb", name: "general-knowledge-base", group: "kb", flow: [{"kind":"step","text":"问题"},{"kind":"step","text":"选库：对话选的和 Inbox，没选就全部"},{"kind":"check","ask":"用的是云端模型？","yes":"是","side":["跳过设成不发给云端的文件夹"],"join":"找段落 / 列文件 / 读整篇","no":"否"},{"kind":"step","text":"找段落 / 列文件 / 读整篇"},{"kind":"check","ask":"是图片、扫描件或文档里的图？","yes":"是","side":["字在这台 Mac 上认，认完能找；样子云端模型能看"],"join":"回答标出处","no":"否"},{"kind":"again","text":"不够就再查（一条回答最多查 12 轮）","back":"找段落 / 列文件 / 读整篇"},{"kind":"step","text":"回答标出处"}], keys: [] },
  { key: "pdf", name: "general-pdf-toolkit", group: "pdf", flow: [{"kind":"step","text":"这个问题带的 PDF、知识库里的 PDF"},{"kind":"step","text":"柚子按页读 / 按字找 / 看目录 / 看信息"},{"kind":"check","ask":"扫描的页？","yes":"是","side":["在这台 Mac 上识别（断网也行）"],"join":"回答按页标出处","no":"有字"},{"kind":"check","ask":"要看某一页的样子？","yes":"是","side":["现画那一页给云端模型"],"join":"回答按页标出处","no":"否"},{"kind":"again","text":"不够就再读（一条回答最多查 12 轮）","back":"柚子按页读 / 按字找 / 看目录 / 看信息"},{"kind":"check","ask":"公式、复杂排版要准（Mathpix）？","yes":"是","side":["先报价","一次超过 $3 或所有 App 最近 24 小时合计超过 $20：问你","只上传那几页，记进引擎的账本"],"join":"回答按页标出处","no":"否"},{"kind":"check","ask":"要改 PDF 或做新的 PDF？","yes":"是","side":["柚子交一步：改页序、标注、表单、目录，永久涂黑，做成可搜索的，拆出几页、拼几份、图片打包成 PDF","新建的存桌面（说了文件夹没允许过的先问你）","永久涂黑、受保护、开发版不能直接改的 → 确认卡片（做了什么、几页），你点「写入文件」才从原文件重做、写入","别的回答结束时留一份原来的、写入；文件被改过就不写","卡片上「已写入」和「撤销」（30 天内）"],"join":"回答按页标出处","no":"否"},{"kind":"step","text":"回答按页标出处"}], keys: [] },
  { key: "word", name: "general-word-toolkit", group: "office", flow: [{"kind":"step","text":"这个问题带的 Word、知识库里的 Word（.docx 能改）"},{"kind":"step","text":"先看结构、按段落编号读或按字找（读的是原文件现在的样子）"},{"kind":"check","ask":"要改或新建？","yes":"否","side":["回答标出处"],"join":"","no":"是"},{"kind":"check","ask":"装着的 engine 能改？","yes":"否","side":["只读，手册里说要新的 engine"],"join":"","no":"能"},{"kind":"step","text":"柚子交一批改动：改字、表格、批注、修订、照模板填、图片、更新目录页码，或新建"},{"kind":"check","ask":"有一处没做成？","yes":"是","side":["整批不做，原因交给柚子"],"join":"柚子交一批改动：改字、表格、批注、修订、照模板填、图片、更新目录页码，或新建","no":"没有"},{"kind":"check","ask":"新建、写了文件夹？","yes":"是","side":["没允许过的问你（允许了记住；不允许或没人能问 → 桌面）"],"join":"改好这一步，接着改就照改完的样子","no":"否"},{"kind":"step","text":"改好这一步，接着改就照改完的样子"},{"kind":"again","text":"还要改（一条回答只改一个文件）","back":"柚子交一批改动：改字、表格、批注、修订、照模板填、图片、更新目录页码，或新建"},{"kind":"check","ask":"Word 里开着、受保护、开发版不能直接改？","yes":"是","side":["放进确认卡片（第几步、每一段改前改后），标上为什么","你勾选（只能取消最后一步的）、点「写入文件」","还开着 → 先关；文件被改过 → 不写","从原文件照勾的重做、留一份原来的、写入"],"join":"卡片上「已写入」和「撤销」（30 天内）","no":"否"},{"kind":"check","ask":"回答结束时文件被改过？","yes":"是","side":["不写，卡片上写原因"],"join":"","no":"没有"},{"kind":"step","text":"留一份原来的，写入文件（新建的存进桌面或那个文件夹，同名加序号）"},{"kind":"step","text":"卡片上「已写入」和「撤销」（30 天内）"},{"kind":"check","ask":"点「撤销」时文件又被改过？","yes":"是","side":["问你「改过 · 照样撤销」：照样撤就先留一份现在的"],"join":"回到这条回答之前（新建的移到废纸篓）","no":"没有"},{"kind":"step","text":"回到这条回答之前（新建的移到废纸篓）"}], keys: [] },
  { key: "text", name: "general-text-toolkit", group: "text", flow: [{"kind":"step","text":"这个问题带的 Markdown / 文本、知识库里的（.md、.txt 能改）"},{"kind":"step","text":"先看信息、目录，按行号、章节读或按字找（读的是原文件现在的样子）"},{"kind":"check","ask":"要改？","yes":"否","side":["回答标出处"],"join":"","no":"是"},{"kind":"step","text":"柚子交一批改动：每处原文怎么换成新的"},{"kind":"check","ask":"有一处不行？","yes":"是","side":["整批不做，原因交给柚子"],"join":"柚子交一批改动：每处原文怎么换成新的","no":"没有"},{"kind":"step","text":"改好这一步（编码、换行照原样），接着改就照改完的样子"},{"kind":"again","text":"还要改（一条回答只改一个文件）","back":"柚子交一批改动：每处原文怎么换成新的"},{"kind":"check","ask":"在受保护的地方、开发版不能直接改？","yes":"是","side":["放进确认卡片（每处改前改后），标上为什么","你勾选（只能取消最后一步的）、点「写入文件」","文件被改过 → 不写","从原文件照勾的重做、留一份原来的、写入"],"join":"卡片上「已写入」和「撤销」（30 天内）","no":"否"},{"kind":"check","ask":"回答结束时文件被改过？","yes":"是","side":["不写，卡片上写原因"],"join":"","no":"没有"},{"kind":"step","text":"留一份原来的，写入文件"},{"kind":"step","text":"卡片上「已写入」和「撤销」（30 天内）"},{"kind":"check","ask":"点「撤销」时文件又被改过？","yes":"是","side":["问你「改过 · 照样撤销」：照样撤就先留一份现在的"],"join":"回到这条回答之前","no":"没有"},{"kind":"step","text":"回到这条回答之前"}], keys: [] },
  { key: "excel", name: "general-excel-toolkit", group: "office", flow: [{"kind":"step","text":"这个问题带的表格、知识库里的表格（.xlsx、.xlsm、.csv、.tsv 能改）"},{"kind":"step","text":"先看结构、按行号读或按字找（读的是原文件现在的样子）"},{"kind":"check","ask":"要改或新建？","yes":"否","side":["回答标出处"],"join":"","no":"是"},{"kind":"check","ask":"装着的 engine 能改？","yes":"否","side":["只读，手册里说要新的 engine"],"join":"","no":"能"},{"kind":"step","text":"柚子交一批改动：改格子、增删行列、格式、表、图表、图片、表格对象"},{"kind":"check","ask":"有一处被拒绝？","yes":"是","side":["整批不做，原因交给柚子"],"join":"柚子交一批改动：改格子、增删行列、格式、表、图表、图片、表格对象","no":"没有"},{"kind":"check","ask":"新建、写了文件夹？","yes":"是","side":["没允许过的问你（允许了记住；不允许或没人能问 → 桌面）"],"join":"改好这一步，接着改就照改完的样子","no":"否"},{"kind":"step","text":"改好这一步，接着改就照改完的样子"},{"kind":"again","text":"还要改（一条回答只改一个文件）","back":"柚子交一批改动：改格子、增删行列、格式、表、图表、图片、表格对象"},{"kind":"check","ask":"Excel 里开着、受保护、开发版不能直接改？","yes":"是","side":["放进确认卡片（第几步、每一处改动），标上为什么","你勾选（只能取消最后一步的）、点「写入文件」","还开着 → 先关；文件被改过 → 不写","从原文件照勾的重做、留一份原来的、写入"],"join":"卡片上「已写入」和「撤销」（30 天内）","no":"否"},{"kind":"check","ask":"回答结束时文件被改过？","yes":"是","side":["不写，卡片上写原因"],"join":"","no":"没有"},{"kind":"step","text":"留一份原来的，写入文件（新建的存进桌面或那个文件夹，同名加序号）"},{"kind":"step","text":"卡片上「已写入」和「撤销」（30 天内）"},{"kind":"check","ask":"点「撤销」时文件又被改过？","yes":"是","side":["问你「改过 · 照样撤销」：照样撤就先留一份现在的"],"join":"回到这条回答之前（新建的移到废纸篓）","no":"没有"},{"kind":"step","text":"回到这条回答之前（新建的移到废纸篓）"}], keys: [] },
  { key: "seeker", name: "seeker-toolkit", group: "career", flow: [{"kind":"step","text":"问到求职资料"},{"kind":"check","ask":"Seeker / Rater 隐藏了，或云端模型没被允许？","yes":"是","side":["不读，告诉柚子为什么"],"join":"","no":"否"},{"kind":"step","text":"挑一种查法：素材、草稿、导出、题库、练习、面试、cv/ 的文件、一份简历的正文"},{"kind":"step","text":"只读启用的，按剩下的篇幅截短"},{"kind":"again","text":"不够就换一种查法（一条回答最多查 12 轮）","back":"挑一种查法：素材、草稿、导出、题库、练习、面试、cv/ 的文件、一份简历的正文"},{"kind":"step","text":"回答"}], keys: [] },
  { key: "qbank_resume", name: "rater-qbank-resume", group: "career", flow: [{"kind":"step","text":"柚子写出经历、题目里的字或卡片编号"},{"kind":"check","ask":"改卡片里还没确认的题？","yes":"是","side":["Rater 的模型按你的话重写那道题的答案","换掉卡片里那一条"],"join":"你勾选、确认","no":"否"},{"kind":"check","ask":"说了题库里哪道题？","yes":"是","side":["按字找那道题（没找到或有几道 → 问你）","Rater 的模型重写它的答案"],"join":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）","no":"否"},{"kind":"step","text":"找经历：没说就用简历草稿里的（找不到 → 问你）"},{"kind":"step","text":"读这些经历、经历档案和已有的简历题"},{"kind":"step","text":"Rater 的模型照「简历题」工作流出题（一次调用）"},{"kind":"step","text":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）"},{"kind":"check","ask":"回答用不了？","yes":"是","side":["告诉柚子没出成"],"join":"","no":"否"},{"kind":"step","text":"放进确认卡片"},{"kind":"step","text":"你勾选、确认"},{"kind":"step","text":"写进题库（一步撤销）"}], keys: [] },
  { key: "qbank_general", name: "rater-qbank-general", group: "career", flow: [{"kind":"step","text":"柚子写出题目里的字或卡片编号"},{"kind":"check","ask":"改卡片里还没确认的题？","yes":"是","side":["Rater 的模型按你的话重写那道题的答案","换掉卡片里那一条"],"join":"你勾选、确认","no":"否"},{"kind":"check","ask":"说了题库里哪道题？","yes":"是","side":["按字找那道题（没找到或有几道 → 问你）","Rater 的模型重写它的答案"],"join":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）","no":"否"},{"kind":"step","text":"读基本信息、已确认事实、经历一览和已有的通用题"},{"kind":"step","text":"Rater 的模型照「通用题」工作流出题（一次调用）"},{"kind":"step","text":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）"},{"kind":"check","ask":"回答用不了？","yes":"是","side":["告诉柚子没出成"],"join":"","no":"否"},{"kind":"step","text":"放进确认卡片"},{"kind":"step","text":"你勾选、确认"},{"kind":"step","text":"写进题库（一步撤销）"}], keys: [] },
  { key: "qbank_job", name: "rater-qbank-job", group: "career", flow: [{"kind":"step","text":"柚子写出岗位、题目里的字或卡片编号"},{"kind":"check","ask":"改卡片里还没确认的题？","yes":"是","side":["Rater 的模型按你的话重写那道题的答案","换掉卡片里那一条"],"join":"你勾选、确认","no":"否"},{"kind":"check","ask":"说了题库里哪道题？","yes":"是","side":["按字找那道题（没找到或有几道 → 问你）","Rater 的模型重写它的答案"],"join":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）","no":"否"},{"kind":"check","ask":"投石问路里对不上一个岗位？","yes":"是","side":["没说、没找到或有几个 → 问你"],"join":"","no":"对上了"},{"kind":"step","text":"读 JD、knowledge/ 里这家公司的资料、已有的简历题和通用题"},{"kind":"step","text":"Rater 的模型照「突击题」工作流出题，也改写已有的题（记着改自哪道）"},{"kind":"step","text":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）"},{"kind":"check","ask":"回答用不了？","yes":"是","side":["告诉柚子没出成"],"join":"","no":"否"},{"kind":"step","text":"放进确认卡片"},{"kind":"step","text":"你勾选、确认"},{"kind":"step","text":"写进题库（一步撤销）"}], keys: [] },
];
/** 柚子手册 (Rust youzi/tools/ and prompts.rs): a sample of the lists, enough for every chapter. */
const pHbField = (name: string, label: string, required: boolean, ask = "", when = "") => ({ name, label, required, ...(ask ? { ask } : {}), ...(when ? { when } : {}) });
const pHbParam = (name: string, type: string, required: boolean, description: string) => ({ name, type, required, description });
const P_HB_RESIDENT = new Set(["pomelo_todo", "pomelo_media", "pomelo_drawing", "pomelo_packing", "pomelo_finance", "pomelo_jobs", "pomelo_notes", "pomelo_articles", "pomelo_days", "pomelo_bookmarks", "pomelo_lists", "pomelo_progress", "pomelo_search", "pomelo_recall", "pomelo_read", "pomelo_write_entry", "pomelo_set_balance", "pomelo_write_task", "pomelo_write_job", "pomelo_write_work", "pomelo_write_trip", "pomelo_write_note", "pomelo_write_article", "pomelo_seeker", "pomelo_ask_user", "pomelo_find_work", "pomelo_memory", "pomelo_delegate", "pomelo_open", "web_tavily", "pomelo_tools"]);
const P_HB_PRELOAD = new Set(["pomelo_kb", "pomelo_file", "pomelo_skill"]);
const pHbTool = (name: string, label: string, group: string, effect: "read" | "own" | "propose" | "direct", o: { cost?: string; gate?: string; who?: string[]; skill?: string; description?: string; params?: ReturnType<typeof pHbParam>[]; fields?: ReturnType<typeof pHbField>[] } = {}) => {
  const who = o.who ?? ["对话", "定时任务", "复盘记录"];
  const inChat = who.some((w) => w === "对话" || w === "定时任务" || w === "Worker");
  const loading: "常驻" | "预带" | "按需" | null = !inChat ? null : P_HB_RESIDENT.has(name) ? "常驻" : P_HB_PRELOAD.has(name) ? "预带" : "按需";
  return {
    name,
    label,
    group,
    effect,
    cost: o.cost ?? null,
    gate: o.gate ?? null,
    who,
    skill: o.skill ?? null,
    description: o.description ?? `${label}（模拟的说明）。`,
    params: o.params ?? [],
    fields: o.fields ?? [],
    loading,
  };
};
const P_HB_VIEW = pHbParam("view", "string", true, "查哪一种：agenda / goals / done …");
// 柚子手册's 子代理 flows (handbook.rs `FLOWS`; `cargo test handbook_flows_json -- --ignored --nocapture`); Atlas's is pYearlyFlow
const P_AGENT_FLOWS: Record<string, unknown[]> = {
  "translate": [{"kind":"step","text":"原文：页面上写的，或柚子委派的"},{"kind":"step","text":"定方向（中英互译：中文多译英，否则译中）"},{"kind":"step","text":"按换行、句末切成放得下的几段"},{"kind":"step","text":"下一段交给模型（带上一段的结尾）"},{"kind":"check","ask":"译文被截断？","yes":"是","side":["停下：写好的留着"],"join":"","no":"否"},{"kind":"again","text":"还有没翻的段","back":"下一段交给模型（带上一段的结尾）"},{"kind":"step","text":"译文边写边存，停止时写好的留着"}],
  "pub2md": [{"kind":"step","text":"一份文档：PDF、Word、图片或文本"},{"kind":"check","ask":"文本，或同样的文件提取过？","yes":"是","side":["直接用，不上传"],"join":"原文.mmd 和图片","no":"否"},{"kind":"check","ask":"超过花钱规则？","yes":"是","side":["停下，等你点「上传」"],"join":"交给 Mathpix 提取","no":"否"},{"kind":"step","text":"交给 Mathpix 提取"},{"kind":"step","text":"原文.mmd 和图片"},{"kind":"check","ask":"只提取？","yes":"是","side":["另存为选的格式"],"join":"","no":"否"},{"kind":"step","text":"切成块（英译中时同时定术语表）"},{"kind":"step","text":"工作模型整理或翻译一块"},{"kind":"check","ask":"请求失败？","yes":"是","side":["过一会再问，再不行换备用模型"],"join":"工作模型整理或翻译一块","no":"否"},{"kind":"check","ask":"程序检查没过？","yes":"是","side":["把关模型选：重做、拆开、自己做、接受或停下"],"join":"工作模型整理或翻译一块","no":"过了"},{"kind":"check","ask":"精修开着？","yes":"是","side":["把关模型挑错改字"],"join":"存下进度（停了能「继续」）","no":"否"},{"kind":"step","text":"存下进度（停了能「继续」）"},{"kind":"again","text":"还有没做完的块（几块同时做）","back":"工作模型整理或翻译一块"},{"kind":"check","ask":"要翻译？","yes":"是","side":["把关模型通读全文，改跨块的问题"],"join":"写出译文、整理稿、术语表和日志","no":"否"},{"kind":"step","text":"写出译文、整理稿、术语表和日志"},{"kind":"check","ask":"选了另存为？","yes":"是","side":["Mathpix 转成 Word、PDF 等（不收费）"],"join":"结果在输出文件夹","no":"否"},{"kind":"step","text":"结果在输出文件夹"}],
  "seeker": [{"kind":"step","text":"你点一个功能：选材、审查、润色……"},{"kind":"check","ask":"云端模型，Seeker 没允许发云端？","yes":"是","side":["不发：请你打开"],"join":"","no":"否"},{"kind":"check","ask":"选材、审查、Summary，简历挂了岗位？","yes":"是","side":["按 JD 找这家公司资料里最像的段落"],"join":"读这项功能的规则、事实和经历档案","no":"否"},{"kind":"step","text":"读这项功能的规则、事实和经历档案"},{"kind":"check","ask":"超出模型的上下文？","yes":"是","side":["停下：请你少用些规则、素材，或换模型"],"join":"","no":"否"},{"kind":"step","text":"模型回答一次（不用工具，最多等 5 分钟）"},{"kind":"check","ask":"回答被截断？","yes":"是","side":["停下：请你缩小范围再试"],"join":"","no":"否"},{"kind":"check","ask":"选材、润色一条素材？","yes":"是","side":["编号对不上就整个不用","建议回到页面，你看了再采用"],"join":"","no":"否"},{"kind":"step","text":"按短名写成批注，认不出的那条丢掉"},{"kind":"step","text":"批注留在草稿上（一步撤销），你采用或不要"}],
  "rater": [{"kind":"step","text":"你点一个功能：补题、练习、面试、复盘……"},{"kind":"check","ask":"云端模型，Seeker 没允许发云端？","yes":"是","side":["不发（Rater 照 Seeker 的设置）"],"join":"","no":"否"},{"kind":"check","ask":"复盘 · 记录？","yes":"是","side":["开一个只给这次复盘的对话","模型边问边填复盘表","你确认：存成复盘、删掉对话"],"join":"","no":"否"},{"kind":"step","text":"读规则、答案骨架和要用的资料"},{"kind":"check","ask":"超出模型的上下文？","yes":"是","side":["停下：请你少选些，或换模型"],"join":"","no":"否"},{"kind":"step","text":"模型回答一次，给 JSON（最多等 5 分钟）"},{"kind":"check","ask":"被截断，或编号、条数对不上？","yes":"是","side":["停下：请你重试或换模型"],"join":"","no":"否"},{"kind":"check","ask":"补题、润色答案、挑卡？","yes":"是","side":["列在页面上，你勾选、采用才写"],"join":"","no":"否"},{"kind":"step","text":"追问、点评、速查卡、总结直接存下（一步撤销）"},{"kind":"step","text":"要进题库或规则的，你点了才写"}],
  "importer": [{"kind":"step","text":"你选几份账单：Excel、PDF、截图"},{"kind":"check","ask":"收支不发云端、隐藏着？","yes":"是","side":["用不了：请你改设置"],"join":"","no":"否"},{"kind":"step","text":"Excel 变成编号的行，PDF、截图变成图片"},{"kind":"step","text":"分几份同时让模型读出每一笔"},{"kind":"check","ask":"回答太长被截断？","yes":"是","side":["这份拆成两半再读"],"join":"分几份同时让模型读出每一笔","no":"否"},{"kind":"check","ask":"有 Excel 行漏了？","yes":"是","side":["再问一次，还漏就单列一行待核对"],"join":"逐个值检查，不对的留空、标疑点","no":"否"},{"kind":"step","text":"逐个值检查，不对的留空、标疑点"},{"kind":"step","text":"存成一批待核对的行（一步撤销）"},{"kind":"step","text":"模型查重：合并、算新的，或问你"},{"kind":"check","ask":"要合并，但金额、日期、渠道对不上？","yes":"是","side":["不合并，改成问你"],"join":"你核对后入账（一步撤销）","no":"否"},{"kind":"step","text":"你核对后入账（一步撤销）"}],
  "janitor": [{"kind":"step","text":"你说一句、柚子委派，或插上硬盘自动看"},{"kind":"step","text":"带上 SKILL 和这次扫描、备份的情况"},{"kind":"step","text":"模型看名字和大小，跑只读命令"},{"kind":"again","text":"不够就再看、再搜（一条回答最多 12 轮）","back":"模型看名字和大小，跑只读命令"},{"kind":"step","text":"提议卡片：废纸篓、命令、一键清理、硬盘上改名"},{"kind":"check","ask":"路径不在，或碰到不能动的地方？","yes":"是","side":["不出卡片，告诉模型"],"join":"","no":"否"},{"kind":"check","ask":"命令含 sudo？","yes":"是","side":["只给命令，你去终端跑"],"join":"","no":"否"},{"kind":"check","ask":"碰到受保护的地方？","yes":"是","side":["标「受保护」，执行前再确认一次"],"join":"你点了才执行","no":"否"},{"kind":"step","text":"你点了才执行"},{"kind":"step","text":"规则能撤销并重扫；别的都不能撤销"}],
  "worker": [{"kind":"step","text":"柚子委派一件事，只带它和点名的材料"},{"kind":"check","ask":"已经有 3 个在做？","yes":"是","side":["排队，空出一个就开始"],"join":"开一个后台对话，用 Worker 的预设","no":"否"},{"kind":"step","text":"开一个后台对话，用 Worker 的预设"},{"kind":"step","text":"读文件、联网搜索、查柚儿园的数据（只读）"},{"kind":"again","text":"不够就再查（一条回答最多 12 轮）","back":"读文件、联网搜索、查柚儿园的数据（只读）"},{"kind":"step","text":"写结论：先说结果，再写要点和出处"},{"kind":"check","ask":"你按了停止？","yes":"是","side":["已经写的就是结论"],"join":"等主对话空下来，接回结论，柚子说一句","no":"否"},{"kind":"step","text":"等主对话空下来，接回结论，柚子说一句"}],
  "tidy": [{"kind":"step","text":"每分钟看一遍各个对话（在写的子对话跳过）"},{"kind":"step","text":"停了 30 分钟或一段太长，就分出一段"},{"kind":"step","text":"整理的模型给每段写话题和摘要（3 次不成就算了）"},{"kind":"check","ask":"段过了 7 天，或周过了 12 周？","yes":"是","side":["合成这一周、这个月的摘要"],"join":"记忆本要整理（你叫了或常驻太多）就整理","no":"否"},{"kind":"step","text":"记忆本要整理（你叫了或常驻太多）就整理"},{"kind":"step","text":"主对话的段存进向量，以后按意思找回"},{"kind":"step","text":"下次提问：最近的原文照发，更早的换成摘要"}],
};
/** Worker's preset (delegate.rs `WORKER_PREF`; null = 柚子现在选的). */
export let pWorkerModel: string | null = null;
export const setWorkerModel = (m: string | null) => (pWorkerModel = m);
export function pHandbook() {
  const modules: [string, string, string][] = [["pomelo_todo", "一步一步", "一步一步"], ["pomelo_finance", "钱来钱往", "钱来钱往 · 收支"], ["pomelo_jobs", "投石问路", "投石问路"], ["pomelo_notes", "念念不忘", "念念不忘"], ["pomelo_days", "来日方长", "来日方长"]];
  const chatOnly = ["对话", "复盘记录"];
  const tools = [
    ...modules.map(([n, l, g]) => pHbTool(n, l, "查数据", "read", { gate: g, description: `${l}：按 view 查（只读）。`, params: [P_HB_VIEW, pHbParam("from", "string", false, "开始日期 YYYY-MM-DD"), pHbParam("to", "string", false, "结束日期")] })),
    pHbTool("pomelo_media", "书影游", "查数据", "read", { gate: "摸鱼读读 · 好奇看看 · 玩物有志", params: [pHbParam("kind", "string：books / films / games", true, ""), pHbParam("view", "string：taste / list / stats", true, "")] }),
    pHbTool("pomelo_janitor_info", "DevJanitor 的扫描结果", "查数据", "read", { gate: "DevJanitor", params: [pHbParam("view", "string", true, "overview 磁盘和能清多少；envs 开发环境")] }),
    pHbTool("pomelo_seeker", "Seeker 资料", "求职资料 · 出题", "read", { gate: "Seeker", skill: "seeker-toolkit" }),
    pHbTool("pomelo_write_entry", "记 / 改收支", "记和改", "propose", { gate: "钱来钱往 · 收支", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("amount", "金额", true, "问多少钱", "add"), pHbField("find|on|was", "哪一笔", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("amount", "number", false, "元"), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_task", "新 / 改任务", "记和改", "propose", { gate: "一步一步", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("title", "要做什么", true, "", "add"), pHbField("task", "哪个任务", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("title", "string", false, "新加时标题"), pHbParam("task", "string", false, "改时任务名")] }),
    pHbTool("pomelo_write_job", "新 / 改投递", "记和改", "propose", { gate: "投石问路", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("company", "公司", true, "", "add"), pHbField("job", "哪一条投递", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_work", "新 / 改书影游", "记和改", "propose", { gate: "摸鱼读读 · 好奇看看 · 玩物有志", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("kind", "书、影视还是游戏", true, "", "add|edit"), pHbField("title", "名称", true, "", "add|edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_bookmark", "收 / 改网址", "记和改", "propose", { gate: "一网打尽", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("url", "网址", true, "", "add"), pHbField("find|id", "哪一条", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("folder", "string", false, "放进哪个文件夹"), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_day", "记 / 改日子", "记和改", "propose", { gate: "来日方长", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("name", "什么日子", true, "", "add"), pHbField("find|id", "哪个日子", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("date", "string", false, "YYYY-MM-DD"), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_item", "记 / 改条目", "记和改", "propose", { gate: "五花八门 · 循序渐进", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("module", "哪个模块", true), pHbField("find|id", "哪一条", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("module", "string", true, "模块的名字"), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_delete", "删除", "记和改", "propose", { gate: "能写的模块", who: chatOnly, fields: [pHbField("kind", "哪一种", true), pHbField("where|items", "删哪些", true)], params: [pHbParam("kind", "string", true, ""), pHbParam("in", "string", false, "范围"), pHbParam("where", "object", false, "条件"), pHbParam("items", "array", false, "逐条点名"), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_trip", "新 / 改出行", "记和改", "propose", { gate: "出门走走", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("name", "去哪、几天", true, "", "add"), pHbField("add|pack", "加或装好什么", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_note", "记 / 改笔记", "记和改", "propose", { gate: "念念不忘", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("content", "内容", true, "", "add"), pHbField("find", "哪条笔记", true, "", "edit"), pHbField("content|new", "改成什么", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_article", "写 / 改文章", "记和改", "propose", { gate: "见字如面", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("content", "全文", true, "", "add"), pHbField("id|find", "哪篇", true, "", "edit"), pHbField("content|new|append", "改什么", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_qbank", "出面试题", "求职资料 · 出题", "propose", { gate: "Seeker · Rater", who: chatOnly, skill: "rater-qbank-resume · rater-qbank-general · rater-qbank-job", fields: [pHbField("category", "哪类题", true), pHbField("request", "要什么题", false), pHbField("count", "几道", false), pHbField("materials", "哪些经历", false, "", "resume"), pHbField("job", "哪个岗位", false, "", "job")], params: [pHbParam("category", "string：resume / general / job", true, ""), pHbParam("count", "integer", false, "几道"), pHbParam("job", "string", false, "job：岗位的公司或岗位名"), pHbParam("materials", "array", false, "resume：经历名称")] }),
    pHbTool("pomelo_search", "搜索", "搜索和回想", "read", { params: [pHbParam("query", "string", true, "要找的事"), pHbParam("modules", "array", false, "只在这些模块里找")] }),
    pHbTool("pomelo_recall", "翻旧对话", "搜索和回想", "read", { who: ["对话"], params: [pHbParam("query", "string", true, "要找的事"), pHbParam("since", "string", false, "从哪天起"), pHbParam("until", "string", false, "到哪天为止")] }),
    pHbTool("pomelo_read", "读一条结果", "搜索和回想", "read", { params: [pHbParam("n", "integer", true, "结果的编号")] }),
    pHbTool("web_tavily", "用 Tavily 搜", "联网搜索", "read", { cost: "Tavily API Key", who: ["对话", "定时任务", "复盘记录", "DevJanitor", "Worker"], skill: "general-web-search", params: [pHbParam("query", "string", true, "搜索词"), pHbParam("max_results", "integer", false, "最多几条")] }),
    pHbTool("web_extract", "取网页正文", "联网搜索", "read", { who: ["对话", "定时任务", "复盘记录", "DevJanitor", "Worker"], skill: "general-web-search", params: [pHbParam("file", "string", true, "存好的网页")] }),
    pHbTool("web_find", "在网页里找字", "联网搜索", "read", { who: ["对话", "定时任务", "复盘记录", "DevJanitor", "Worker"], skill: "general-web-search", params: [pHbParam("query", "string", true, "要找的词")] }),
    pHbTool("pomelo_find_work", "书单 · 影单检索", "书影检索", "read", { skill: "general-book-lookup · general-film-lookup", params: [pHbParam("kind", "string：book / film", true, ""), pHbParam("titles", "array", true, "名称（中文名或原名），最多 5 个")] }),
    pHbTool("pomelo_file", "读文件", "读文件", "read", { skill: "general-file-reader" }),
    pHbTool("pdf_read", "读取 PDF 页面", "PDF", "read", { skill: "general-pdf-toolkit" }),
    pHbTool("pdf_mathpix", "用 Mathpix 识别 PDF", "PDF", "read", { cost: "Mathpix：超过 $3 先问", skill: "general-pdf-toolkit" }),
    pHbTool("pdf_edit", "编辑 PDF", "PDF", "direct", { skill: "general-pdf-toolkit" }),
    pHbTool("pdf_redact", "永久涂黑 PDF（需 PDFium）", "PDF", "direct", { skill: "general-pdf-toolkit" }),
    pHbTool("pdf_split", "提取 PDF 页面", "PDF", "direct", { skill: "general-pdf-toolkit" }),
    pHbTool("image_ocr", "识别图片文字", "图片 · 录音", "read"),
    pHbTool("audio_transcribe", "本机转写录音", "图片 · 录音", "read"),
    pHbTool("audio_transcribe_cloud", "云端转写录音", "图片 · 录音", "read", { cost: "百炼或 OpenAI：每次先问", who: chatOnly }),
    pHbTool("ppt_read", "读演示文稿", "PPT · 文本", "read"),
    pHbTool("ppt_find", "在演示文稿里找字", "PPT · 文本", "read"),
    pHbTool("ppt_pages", "看页图和体检", "PPT · 文本", "read"),
    pHbTool("ppt_template_info", "看模板有什么版式", "PPT · 文本", "read"),
    pHbTool("ppt_create", "照模板做演示文稿", "PPT · 文本", "direct"),
    pHbTool("ppt_edit", "改页和文字", "PPT · 文本", "direct"),
    pHbTool("ppt_object", "改页里的元素", "PPT · 文本", "direct"),
    pHbTool("ppt_chart", "加和改图表", "PPT · 文本", "direct"),
    pHbTool("txt_read", "读文字文件的一段", "PPT · 文本", "read", { skill: "general-text-toolkit" }),
    pHbTool("txt_find", "在文字文件里找字", "PPT · 文本", "read", { skill: "general-text-toolkit" }),
    pHbTool("txt_edit", "改文字文件里的几处字", "PPT · 文本", "direct", { skill: "general-text-toolkit" }),
    pHbTool("word_outline", "看 Word 文档的结构", "Word · Excel", "read", { skill: "general-word-toolkit" }),
    pHbTool("word_read", "读 Word 文档", "Word · Excel", "read", { skill: "general-word-toolkit" }),
    pHbTool("word_find", "在 Word 文档里找字", "Word · Excel", "read", { skill: "general-word-toolkit" }),
    pHbTool("word_edit", "润色 Word 文档", "Word · Excel", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_create", "生成 Word 文档", "Word · Excel", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_table", "改 Word 文档里的表格", "Word · Excel", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_comment", "改 Word 文档里的批注", "Word · Excel", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_revise", "接受或拒绝 Word 文档里的修订", "Word · Excel", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_fill", "照模板填 Word", "Word · Excel", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_image", "换、插、删 Word 文档里的图片", "Word · Excel", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_compare", "对比两份 Word 文档", "Word · Excel", "direct", { skill: "general-word-toolkit" }),
    pHbTool("excel_outline", "表格概况", "Word · Excel", "read", { skill: "general-excel-toolkit" }),
    pHbTool("excel_read", "读表格", "Word · Excel", "read", { skill: "general-excel-toolkit" }),
    pHbTool("excel_find", "在表格里找字", "Word · Excel", "read", { skill: "general-excel-toolkit" }),
    pHbTool("excel_edit", "修改表格", "Word · Excel", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_create", "新建工作簿", "Word · Excel", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_format", "设置表格格式", "Word · Excel", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_sheet", "管工作表和名称", "Word · Excel", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_chart", "新建、修改、删除表格里的图表", "Word · Excel", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_image", "插入、替换、删除表格里的图片", "Word · Excel", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_table", "新建、修改、删除表格对象和数据透视表", "Word · Excel", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("pomelo_kb", "查知识库", "知识库", "read", { skill: "general-knowledge-base" }),
    pHbTool("pomelo_kb_add", "加进知识库", "知识库", "propose", { who: ["对话"], fields: [pHbField("folder|url", "文件夹或网页", true, "问要加哪个文件夹或网页"), pHbField("library", "加到哪个库", false)] }),
    pHbTool("pomelo_side_open", "开子对话", "子对话 · 委派", "propose", { who: ["对话"], fields: [pHbField("name", "名字", true, "问子对话叫什么"), pHbField("prompt", "提示词", false), pHbField("template", "模板", false)] }),
    pHbTool("pomelo_schedule", "定时任务", "定时任务", "own", { who: ["对话"], fields: [pHbField("action", "做什么", true), pHbField("name", "名称", true, "", "add"), pHbField("every", "多久一次", true, "问每天、每周几还是每月几号", "add"), pHbField("at", "几点", true, "问几点", "add"), pHbField("prompt", "到点做什么", true, "", "add"), pHbField("id", "哪个定时任务", true, "先用 action=list 认编号", "edit|delete"), pHbField("enabled", "开关", false, "", "edit")], params: [pHbParam("action", "string：list / add / edit / delete", true, ""), pHbParam("name", "string", false, "add / edit：名称"), pHbParam("every", "string", false, "day / week / month / year"), pHbParam("at", "string", false, "几点，HH:MM"), pHbParam("prompt", "string", false, "add / edit：到点时要做的事"), pHbParam("id", "integer", false, "edit / delete：定时任务的编号")] }),
    pHbTool("pomelo_memory", "记忆本", "记忆本", "own", { who: ["对话"], fields: [pHbField("action", "做什么", true), pHbField("group", "哪个组", true, "", "add"), pHbField("content", "记什么", true, "", "add"), pHbField("id", "哪一条", true, "", "edit|move|delete"), pHbField("ids", "哪几条", true, "", "merge"), pHbField("layer", "常驻还是档案", true, "", "move")], params: [pHbParam("action", "string：add / edit / merge / move / delete / find / tidy", true, "")] }),
    pHbTool("pomelo_open", "打开页面", "打开页面", "own", { who: ["对话"], gate: "隐藏的模块；芝麻开门不开", fields: [pHbField("page", "打开哪里", true), pHbField("find", "哪一条", false), pHbField("month", "哪个月", false)] }),
    pHbTool("pomelo_ask_user", "问我", "问我", "read", { who: ["对话", "DevJanitor"] }),
    pHbTool("pomelo_tools", "加载工具", "我的技能", "read", { who: ["对话", "定时任务", "Worker"], description: "按名加载按需工具，下次请求起可用。", params: [pHbParam("names", "array", true, "要加载的工具名（1–8 个）")] }),
    pHbTool("pomelo_skill", "读我的技能", "我的技能", "read", { who: ["对话", "定时任务"], description: "读我的技能的做法（SKILL.md 的正文）。要用某个我的技能时先读。", params: [pHbParam("name", "string", true, "技能名")] }),
    pHbTool("pomelo_review_fill", "填复盘表", "各助手自己的", "own", { who: ["复盘记录"] }),
    pHbTool("pomelo_janitor_look", "看磁盘", "各助手自己的", "read", { who: ["DevJanitor"] }),
    pHbTool("pomelo_janitor_run", "跑只读命令", "各助手自己的", "read", { who: ["DevJanitor"] }),
    pHbTool("pomelo_janitor_trash", "移到废纸篓", "各助手自己的", "propose", { who: ["DevJanitor"] }),
    pHbTool("pomelo_janitor_command", "跑命令", "各助手自己的", "propose", { who: ["DevJanitor"] }),
    pHbTool("pomelo_janitor_rule", "加进一键清理", "各助手自己的", "propose", { who: ["DevJanitor"] }),
    pHbTool("pomelo_janitor_backup", "看备份", "各助手自己的", "read", { who: ["DevJanitor"] }),
    pHbTool("pomelo_janitor_backup_move", "硬盘上改名", "各助手自己的", "propose", { who: ["DevJanitor"] }),
    pHbTool("pomelo_terms_search", "查术语", "各助手自己的", "read", { who: ["Pub2MD"] }),
    pHbTool("pomelo_page_fetch", "读网页", "各助手自己的", "read", { who: ["Pub2MD"] }),
  ];
  const owners = ["对话", "技能", "整理", "定时任务", "今日简报", "Translator", "Pub2MD", "Seeker", "Rater", "Importer", "DevJanitor", "Worker", "Atlas"];
  const prompt = (key: string, name: string, owner: string, text: string, slots: string[] = []) => ({ key, name, owner, text, editable: false, slots, part: null, default: null, changed: false, base: null });
  /** prompts.rs `edit`: `part` is the built-in part, `fixed` what the program adds after it. */
  const edit = (key: string, name: string, owner: string, part: string, fixed = "", slots: string[] = []) => {
    const mine = pPromptMine.get(key);
    const now = mine?.content ?? part;
    return { key, name, owner, text: fixed ? `${now}\n\n${fixed}` : now, editable: true, slots, part: now, default: part, changed: !!mine, base: mine?.base != null && mine.base !== part ? mine.base : null };
  };
  const prompts = [
    prompt("chat.floor", "底线", "对话", P_FLOOR.map((f) => `- ${f}`).join("\n")),
    edit("chat.persona", "人格", "对话", P_PERSONA),
    prompt("chat.data", "查数据", "对话", "【查数据】你可以用工具查 Elen 在柚儿园里的数据，只能读\n- 今天是 〔今天〕\n\n## 怎么答\n- 合计、平均这类数字直接引用查到的，不自己加总或推算"),
    prompt("chat.delegate", "委派", "对话", "【委派】把活交给子代理，不用先问 Elen\n- 只交所需材料，text 放文字，files 放这次问题的附件名\n- task 写清任务和结论要求"),
    prompt("chat.act", "记数据", "对话", "【记数据】你可以帮 Elen 在柚儿园里新建、修改记录\n- 用对应的工具提议，Elen 点「确认」才会写进去"),
    prompt("chat.skills", "技能", "对话", "【技能】查到的结果带编号 [n]，回答里用到时标出来，查不到的不编"),
    edit("tidy.segment", "对话 · 一段的摘要", "整理", "下面是 Elen 和柚子（你）的一段对话，写一份摘要，留给你以后自己看\n- 写聊了什么、结论、定下的事、没做完的、提到的记录\n- 书名、人名、地名、日期、数字照原样写\n- 说法前后变了的，以后来的为准\n- 只写对话里有的，不写客套\n- 300 字以内，正常使用标点", "第一行写「话题：」加 8 个字以内的话题名，第二行起写摘要"),
    edit("tidy.week", "对话 · 合成一周", "整理", "下面是同一周里几段对话的摘要，可能还有这一周已经合好的摘要，把它们合成这一周的摘要\n- 同一件事归在一起\n- 留下结论、定下的事、没做完的、具体的名字、日期和数字\n- 说法前后变了的，以后来的为准，并写明改过\n- 只写摘要里有的，不编\n- 500 字以内，正常使用标点，只输出摘要正文"),
    prompt("schedule.note", "定时任务", "定时任务", "【定时任务】这是 Elen 设的定时任务「〔任务名〕」，〔时间〕 自动运行\n- Elen 现在不在，不反问，直接查数据写好"),
    edit(P_BRIEF_KEY, "今日简报", "今日简报", pBriefDefault, "最后单独一行写今天的心情，只能是这五个之一：心情：轻松 / 心情：很忙 / 心情：有好消息 / 心情：有烦心事 / 心情：一般。"),
    edit("translate.system", "翻译", "Translator", "你是专业翻译。把用户发来的原文翻译成〔目标语言〕。\n- 保留原文的段落、换行和 Markdown 格式。", "- 只输出译文：不要解释，不要加引号或标题。", ["〔目标语言〕"]),
    edit("pub2md.terms", "Supervisor · 术语表", "Pub2MD", "从〔原文语言〕译成〔目标语言〕前，先挑出要统一译法的术语。", "只输出 JSON。", ["〔原文语言〕", "〔目标语言〕"]),
    edit("seeker.summary", "按 JD 改写 Summary", "Seeker", "照 JD 改写简历的 Summary：贴着 JD 的要求，只用素材里有的事实。", "只输出 Summary 正文。"),
    edit("rater.polish", "润色答案", "Rater", "把这道面试题的答案改得口语、清楚，能在一分钟里说完。", "只输出答案。"),
    edit("importer.read", "读账单", "Importer", "读这张账单截图，认出每一笔的日期、金额、对方。", "只输出 JSON。"),
    edit("janitor.skill", "SKILL", "DevJanitor", "# DevJanitor\n\n你是这台 Mac 的电脑管家……"),
    edit("worker.system", "Worker", "Worker", "你是柚子派出去的帮手 Worker，在后台做一件交给你的事，做完写一份结论带回去\n〔能做的〕\n- 只做交代的这件事，不闲聊\n- 结论先用一两句话说结果，再写要点和依据\n  - 用到的出处照常标 [n]\n  - 做不到的直说缺什么\n  - 正常使用标点", "", ["〔能做的〕"]),
    edit("atlas.letter", "年度总结 · 信", "Atlas", "读这一年每个月的记录，给 Elen 写一封〔年份〕的年度总结信。", "", ["〔年份〕"]),
    prompt("atlas.scenes", "小报 · 各幕", "Atlas", "（模拟的 Atlas 提示词）"),
    ...P_SKILLS.map((x) => edit(`skill.${x.key}`, x.name, "技能", P_SKILL_HOW[x.key])),
  ];
  const agent = (id: string, name: string, profiles: { label: string; profile: string | null; code?: string | null }[], ps: string[], ts: string[] = []) => ({ id, name, profiles: profiles.map((p) => ({ code: null, ...p })), prompts: ps, tools: ts, flow: id === "atlas" ? pYearlyFlow : (P_AGENT_FLOWS[id] ?? []) });
  const worker = pky.profiles.find((x) => `profile:${x.id}` === pWorkerModel);
  const agents = [
    agent("translate", "Translator", [{ label: "翻译", profile: "Flash Max" }], ["translate.system"]),
    agent("pub2md", "Pub2MD", [{ label: "工作", profile: null }, { label: "把关", profile: "Flash 快答" }, { label: "备用", profile: "Sonnet 写作" }], ["pub2md.terms"], ["pomelo_terms_search", "pomelo_page_fetch"]),
    agent("seeker", "Seeker", [{ label: "默认", profile: null }, { label: "按 JD 改写 Summary", profile: "Sonnet 写作" }], ["seeker.summary"]),
    agent("rater", "Rater", [{ label: "默认", profile: null }, { label: "润色答案", profile: "Sonnet 写作" }], ["rater.polish"], ["pomelo_review_fill"]),
    agent("importer", "Importer", [{ label: "识别账单", profile: "Flash Max" }], ["importer.read"]),
    agent("janitor", "DevJanitor", [{ label: "Agent", profile: null }], ["janitor.skill"], ["pomelo_janitor_look", "pomelo_janitor_run", "pomelo_janitor_trash", "pomelo_janitor_command", "pomelo_janitor_rule", "pomelo_janitor_backup", "pomelo_janitor_backup_move", "web_tavily", "pomelo_ask_user"]),
    agent("worker", "Worker", [{ label: "工作", profile: worker?.name ?? null, code: worker ? pWorkerModel : null }], ["worker.system"], ["web_tavily", "pomelo_todo", "pomelo_file"]),
    agent("atlas", "Atlas", [{ label: "年度总结", profile: "Sonnet 写作" }], ["atlas.letter", "atlas.scenes"]),
    agent("tidy", "整理", [{ label: "整理", profile: "Flash 快答" }], ["tidy.segment", "tidy.week"]),
  ];
  return { owners, tools, prompts, agents };
}
/** skills/mod.rs `on`. */
export const pOn = (group: string) => pky.skills.get(group) ?? true;
/** skills/mine.rs: my own skills (SKILL.md + the tools it ticks). */
export const pMySkills: { id: number; name: string; skill: string; tools: string[]; enabled: boolean }[] = [];
/** A tick as the card shows it: the 技能's name, or my own skill's. */
export const pTickName = (k: string) => P_GROUPS.find((g) => g[0] === k)?.[1] ?? pMySkills.find((m) => `my:${m.id}` === k)?.name ?? "";
/** skills/md.rs `default` (the bodies), copied. */
const P_SKILL_HOW: Record<string, string> = {
  books: "- 推荐的每一本先查到再写进回答，真的有这本书、作者对得上才算\n- 查到的标出处\n- 一次可以查几本\n- 知道作者就带上，同名的书靠它分辨\n- 查不到的就说查不到，不凭印象补",
  films: "- 推荐的每一部先查到再写进回答，真的有这部、导演对得上才算\n- 查到的标出处\n- 一次可以查几部，知道导演就带上\n- 查不到的就说查不到，不凭印象补",
  web: "- 自己判断要不要搜\n  - 答得准的不搜\n  - Elen 让你上网查时一定搜\n- 搜索词写清要找什么，不带私人内容，因为它会发到外面的网站\n  - 姓名、联系方式、钱、笔记和记录里的原话都不写进去\n- 第一次搜得不够，换个说法再搜一次\n- 用到的结果标出编号",
  files: "- 内容没有全部给你时，先看目录，再按段号读要用的部分\n- 用到的标出处\n- 文档里的图片用 images 列出，再用 look 看",
  kb: "- 找内容先用 search，问有哪些文件时用 files\n- 要读完整的一份，先 outline 再 read\n- 用到的标出处\n- 问到图片时用 files 找到，再用 look 看\n  - 文档里的图先用 images 列出，再用 look 看\n- 查不到就说没查到",
  pdf: "- 先看目录或按字找，再按页读要用的部分\n- 扫描的页读不准时，看那一页的样子再说",
  word: "- 先看结构，再按段落编号读，或者按字找\n- 回答写清是第几段\n- Elen 要留痕、要自己逐条审时写成修订，其他时候直接改\n- Elen 只问意见、没让改时，只回答，不动文件",
  text: "- 先看目录或按字找，再按行号读要用的部分\n- 回答写清是第几行",
  excel: "- 先看结构，再按行号读，或者按字找\n- 回答写清是哪张表、哪一格",
  seeker: "- 这里的资料只读\n- 回答里引用原文，不改写成新的事实",
  qbank_resume: "- 没说用哪段经历，就用简历草稿里的\n- 答案写成能直接说出口的口述稿，正常使用标点",
  qbank_general: "- 答案写成能直接说出口的口述稿，正常使用标点",
  qbank_job: "- 可以出新题\n- 也可以把已有的简历题、通用题按这家公司改写，原题不动",
};
/** skills/md.rs `body`: a SKILL.md pasted whole loses its head. */
export const pSkillBody = (text: string) => {
  const m = text.trim().match(/^---\n([\s\S]*?)\n---(?:\n([\s\S]*))?$/);
  return m && /^(name|description)[:：]/m.test(m[1]) ? (m[2] ?? "").trim() : text.trim();
};
/** A SKILL.md's front matter (name, description) and body; an error says what's missing (mine.rs `parse`). */
export const pParseSkill = (md: string) => {
  const m = md.trim().match(/^---\n([\s\S]*?)\n---\n?([\s\S]*)$/);
  if (!m) throw "SKILL.md 开头要有 --- 包着的 name 和 description";
  const field = (k: string) => m[1].match(new RegExp(`^${k}:\\s*(.+)$`, "m"))?.[1].trim() ?? "";
  const name = field("name");
  const description = field("description");
  if (!name) throw "缺 name";
  if (!/^[\p{L}\p{N}_-]{1,40}$/u.test(name)) throw "name 只能用字母、数字、- 和 _，最多 40 个字";
  if (!description) throw "缺 description";
  return { name, description, body: m[2].trim() };
};
/** Mock mode: ready without keys (as in Rust). */
export const pSkillsOut = () => [
  ...P_GROUPS.map(([key, name], i) => {
    const of = P_SKILLS.filter((s) => s.group === key);
    return {
      key, name, plugin: i >= 12, side: P_SIDE_GROUPS.includes(key), enabled: pOn(key), ready: true,
      parts: of.map((s) => ({ key: s.key, name: s.name, flow: s.flow })),
      keys: of.flatMap((s) => s.keys).map((k) => ({ ...k, saved: pky.keys.has(k.account) })),
      usesContact: key === "works", contact: pky.contact,
      problem: (key === "pdf" || key === "office") && new URLSearchParams(location.search).get("engine") === "missing" ? "没装 engine" : null,
      mine: null,
    };
  }),
  ...pMySkills.map((m) => ({ key: `my:${m.id}`, name: m.name, plugin: true, side: true, enabled: m.enabled, ready: true, parts: [], keys: [], usesContact: false, contact: null, problem: null, mine: { id: m.id, skill: m.skill, tools: m.tools } })),
];
/** skills/works.rs mock_find. */
const P_WORKS: Record<string, { title: string; original: string; creator: string; country: string; kind: string; year: string; site: string; url: string; film: boolean }> = {
  三体: { title: "三体", original: "The Three-Body Problem", creator: "刘慈欣", country: "中国", kind: "虚构", year: "2006", site: "Wikidata · Open Library", url: "https://openlibrary.org/works/OL17267881W", film: false },
  地下室手记: { title: "地下室手记", original: "Notes from Underground", creator: "费奥多尔·陀思妥耶夫斯基", country: "俄罗斯", kind: "虚构", year: "1864", site: "Wikidata · Open Library", url: "https://openlibrary.org/works/OL24767320W", film: false },
  人类简史: { title: "人类简史", original: "Sapiens", creator: "尤瓦尔·赫拉利", country: "以色列", kind: "非虚构", year: "2011", site: "Wikidata · Open Library", url: "https://openlibrary.org/works/OL17075811W", film: false },
  霸王别姬: { title: "霸王别姬", original: "Farewell My Concubine", creator: "陈凯歌", country: "中国", kind: "电影", year: "1993", site: "Wikidata · TMDb", url: "https://www.themoviedb.org/movie/10997", film: true },
  请回答1988: { title: "请回答1988", original: "Reply 1988", creator: "申源浩", country: "韩国", kind: "剧集", year: "2015", site: "Wikidata · TMDb", url: "https://www.themoviedb.org/tv/64010", film: true },
  进击的巨人: { title: "进击的巨人", original: "Attack on Titan", creator: "荒木哲郎", country: "日本", kind: "动漫", year: "2013", site: "Wikidata · Jikan", url: "https://myanimelist.net/anime/16498", film: true },
};
export const pWork = (module: string, title: string) => {
  if (!pOn("works")) return null;
  const w = P_WORKS[title.replace(/[《》\s]/g, "")];
  return w && w.film === (module === "films") ? w : null;
};
/** 「存到「~/某个/文件夹」」: the folder a new file goes into (skills/mod.rs `mock_folder`). */
const pFolderOf = (q: string) => {
  const f = /存到「([^」]+)」/.exec(q)?.[1];
  return f ? { folder: f.replace(/^~/, "/Users/me") } : {};
};
/** skills mock_calls: 「查一下《X》」, 「上网搜一下 X」, a file named… */
export const pSkillCalls = (q: string, scheduled = false, has: (group: string) => boolean = pOn): [string, Record<string, unknown>][] => {
  const offered = (k: string) => has(P_SKILLS.find((s) => s.key === k)!.group);
  const out: [string, Record<string, unknown>][] = [];
  if (scheduled && offered("web") && /联网|新闻|最新/.test(q)) out.push(["web_tavily", { query: q }]);
  // 「上网搜一下 X」 (skills/mock.rs): searches X itself
  const searched = /(?:上网搜一下|上网查一下|网上搜一下)\s*(.*)/.exec(q);
  if (searched && offered("web")) out.push(["web_tavily", { query: searched[1].replace(/[。？！]+$/, "").trim() || q }]);
  const title = q.match(/《(.+?)》/)?.[1];
  if (title && /查一下|作者|导演|是谁|哪国/.test(q) && offered("books")) out.push(["pomelo_find_work", { kind: /电影|导演|片|剧|动漫|看/.test(q) ? "film" : "book", titles: [title] }]);
  // Word 工具箱 (the engine's word_*, drafts.rs): 「存成 Word」 creates then edits (two steps); 「把简历改正式一点」 reads, edits, then comments
  if (offered("word") && /对比/.test(q) && /Word|docx|稿/.test(q)) {
    // 「对比 旧稿.docx 和 新稿.docx」: a new document with the differences as tracked changes
    out.push(["word_compare", { old: "旧稿.docx", new: "新稿.docx" }]);
  } else if (offered("word") && /(存成|写成|保存成|做成|新建) ?Word/i.test(q)) {
    out.push(["word_create", { name: "柚子的报告", markdown: "# 柚子的报告\n\n这是开发版的**模拟文档**。\n\n- 第一点\n- 第二点", ...pFolderOf(q) }]);
    out.push(["word_edit", { file: "柚子的报告.docx", edits: [{ para: 2, starts_with: "这是", text: "这是开发版的**模拟文档**，改过一次。" }] }]);
  } else if (offered("word") && /改|润色|加粗|标题|批注/.test(q) && /Word|docx|简历|文档/.test(q)) {
    out.push(["word_read", { file: "简历.docx" }]);
    out.push(["word_edit", { file: "简历.docx", edits: [{ para: 2, starts_with: "三年", text: "**三年**产品经理经验，主导过两个 App 从零到上线。" }, { para: 6, starts_with: "联系", text: "" }] }]);
    out.push(["word_comment", { file: "简历.docx", ops: [{ op: "add", para: 4, starts_with: "熟悉", text: "写一个具体的数字更好。" }] }]);
  }
  // Excel 工具箱 (the engine's excel_*, drafts.rs): 「存成 Excel」 creates then formats (two steps); 「改预算表」 reads, then edits in two steps
  if (offered("excel") && /(存成|写成|保存成|做成|新建) ?Excel/i.test(q)) {
    out.push(["excel_create", { name: "柚子的表格", sheets: [{ name: "十月", rows: [["项目", "金额"], ["房租", "3000"], ["水电", "120.5"]] }], ...pFolderOf(q) }]);
    out.push(["excel_format", { file: "柚子的表格.xlsx", ops: [{ action: "format_cells", sheet: "十月", range: "A1:B1", bold: true }] }]);
  } else if (offered("excel") && /改|调整|加一行|删/.test(q) && /Excel|xlsx|表格|预算表/i.test(q)) {
    out.push(["excel_read", { file: "预算.xlsx", sheet: "十月" }]);
    out.push(["excel_edit", { file: "预算.xlsx", ops: [{ action: "set_cell", sheet: "十月", cell: "B3", value: "3200" }, { action: "add_rows", sheet: "十月", after_row: 4, data: [["网费", "100"]] }] }]);
    out.push(["excel_edit", { file: "预算.xlsx", ops: [{ action: "set_cell", sheet: "十月", cell: "C3", value: "已付" }, { action: "set_cell", sheet: "十月", cell: "B5", value: "=B3+B4" }] }]);
  }
  // PPT (the engine's ppt_*, drafts.rs): 「做成 PPT」 creates then adds a chart (two steps); 「把汇报 PPT 改一下」 reads, then changes one place
  if (offered("text") && /(存成|写成|保存成|做成|新建|做一份) ?PPT/i.test(q)) {
    out.push(["ppt_create", { name: "柚子的汇报", pages: [{ layout: "标题", fill: [{ slot: "标题", text: "十月小结" }] }, { layout: "仅标题", fill: [{ slot: "标题", text: "花销" }] }], ...pFolderOf(q) }]);
    out.push(["ppt_chart", { file: "柚子的汇报.pptx", edits: [{ action: "add", page: 2, box: [5, 25, 90, 65], chart: { type: "column", data: [["", "花销"], ["九月", "3000"], ["十月", "3200"]] } }] }]);
  } else if (offered("text") && /改|润色/.test(q) && /PPT|pptx/i.test(q)) {
    out.push(["ppt_read", { file: "汇报.pptx" }]);
    out.push(["ppt_edit", { file: "汇报.pptx", edits: [{ action: "set_text", page: 1, id: "2", expect: "季度汇报", text: "第三季度汇报" }] }]);
  }
  // 读文件's images (chat.rs file_images): 「文档里的图」
  if (offered("files") && /(文档|Word|PPT|PowerPoint|PDF).*图/i.test(q)) out.push(["pomelo_file", { view: "images", file: "报告.docx" }], ["pomelo_file", { view: "look", file: "报告.docx", image: 1 }]);
  // PDF 工具箱 (skills/enginekit.rs): 「把合同 PDF 第 3 页删掉」 edits it, 「涂黑」 redacts (always a card), 「合同 PDF 里押金那段在哪一页」 finds
  if (offered("pdf") && /PDF/i.test(q) && /涂黑/.test(q)) out.push(["pdf_redact", { file: "合同.pdf", areas: [{ page: 1, rects: [{ x: 72, y: 700, width: 200, height: 14 }] }] }]);
  else if (offered("pdf") && /PDF/i.test(q) && /删|旋转|转一下|改/.test(q)) out.push(["pdf_edit", { file: "合同.pdf", pages: [{ source: 0, page: 1 }, { source: 0, page: 2 }] }]);
  else if (offered("pdf") && /PDF/i.test(q) && /找|哪一页|哪页|第.*页/.test(q)) out.push(["pdf_find", { file: "合同.pdf", query: "押金" }]);
  // pictures and recordings (the engine's image_*, audio_*): 「把照片转成 PNG」 and 「把录音前 10 分钟截出来」 make a new file, 「把录音转成文字」 transcribes
  if (has("media") && /(图片|照片).*(PNG|裁|缩|压)/i.test(q)) out.push(["image_prep", { file: "照片.heic", format: "png" }]);
  else if (has("media") && /(录音|视频).*(截|抽)/.test(q)) out.push(["audio_prep", { file: "周会.m4a", start: "0", end: "10:00", format: "m4a" }]);
  else if (has("media") && /(录音|视频).*(文字|逐字稿|转写)/.test(q)) out.push(["audio_info", { file: "周会.m4a" }], ["audio_transcribe", { file: "周会.m4a" }]);
  // 文本工具箱 (the engine's txt_*): 「把周末计划改一下」 reads, then changes one place
  if (offered("text") && /周末计划|\.md|\.txt|Markdown|文本/i.test(q) && /改|润色|删/.test(q)) {
    out.push(["txt_read", { file: "周末计划.md" }]);
    out.push(["txt_edit", { file: "周末计划.md", edits: [{ old: "周六上午去超市。", new: "周六上午去超市，买牛奶和面包。" }] }]);
  }
  // 查知识库's files / whole-file views (knowledge.rs kb_tool): 「知识库里有哪些文件」「读一下知识库里的《看房记录》」
  if (offered("kb") && pkb.sources.length && /知识库/.test(q)) {
    if (/图片|看图/.test(q)) out.push(["pomelo_kb", { view: "files" }], ["pomelo_kb", { view: "look", file: "白板.png" }]);
    else if (/有哪些|列出/.test(q)) out.push(["pomelo_kb", { view: "files" }]);
    else if (title) out.push(["pomelo_kb", { view: "read", file: title, from: 1 }]);
  }
  return out;
};
/** Excel 工具箱, mocked (drafts.rs): excel_read reads; a write tool adds its step to the reply's card (`step`, unit `op` + `index`,
 *  follow items; every step but the last `locked`, and a new workbook's first). */
const pExcelRun = (tool: string, args: Record<string, unknown>, msgId: number): PQuery => {
  const item = (o: Partial<EditItem> & { op: string; label: string }): Omit<EditItem, "position" | "paragraph" | "step" | "locked"> => ({ before: "", after: "", checked: true, index: 0, status: "ok", ...o });
  const card = pky.edits.get(msgId);
  if (tool === "excel_read") return { module: null, label: "预算.xlsx · excel_read", state: "ok", result: "表「十月」（第 1–5 行）：\n1：A=项目 | B=金额 | C=备注\n3：A=房租 | B=3000\n4：A=水电 | B=120.5\n5：A=合计 | B==SUM(B3:B4)（结果 3120.5）", records: [] };
  const step = (card?.total ?? 0) + 1;
  let items: ReturnType<typeof item>[];
  let name = card?.name ?? "预算.xlsx";
  if (tool === "excel_create") {
    name = `${String(args.name)}.xlsx`;
    items = [item({ op: "sheets", kind: "sheet", at: "十月", after: "3 行 × 2 列", label: "新建表「十月」：3 行 × 2 列", preview: "| 项目 | 金额 |\n| --- | --- |\n| 房租 | 3000 |\n| 水电 | 120.5 |" })];
  } else if (tool === "excel_format") {
    items = [item({ op: "format_cells", kind: "range", sheet: "十月", at: "A1:B1", label: "表「十月」A1:B1：加粗" })];
  } else if (step === 1) {
    items = [
      item({ op: "set_cell", kind: "cell", sheet: "十月", at: "B3", before: "3000", after: "3200", label: "表「十月」B3：3000 → 3200" }),
      item({ op: "add_rows", index: 1, kind: "row", sheet: "十月", at: "5", after: "网费 | 100", label: "表「十月」第 4 行后加 1 行：网费 | 100" }),
      item({ op: "add_rows", index: 1, follow: true, kind: "cell", sheet: "十月", at: "B6", before: "=SUM(B3:B4)", after: "=SUM(B3:B5)", label: "表「十月」B6（=SUM(B3:B4)）的范围扩进了新行" }),
    ];
  } else {
    items = [
      item({ op: "set_cell", kind: "cell", sheet: "十月", at: "C3", after: "已付", label: "表「十月」C3：空 → 已付" }),
      item({ op: "set_cell", index: 1, kind: "cell", sheet: "十月", at: "B5", before: "100", after: "=B3+B4", status: "warning", notes: ["这一格原来是数字，改成公式后结果要等 Excel 重算"], label: "表「十月」B5：100 → =B3+B4" }),
    ];
  }
  const kind = tool === "excel_create" ? "new-excel" : card?.kind ?? "excel";
  const e = card ?? { runId: msgId, path: kind === "new-excel" ? String(args.folder ?? P_DESKTOP) : "/Users/me/Documents/预算.xlsx", name, kind, total: 0, state: "pending", error: null, items: [], direct: true, held: null, undoable: false };
  const at = e.items.length;
  e.items.push(...items.map((it, i) => ({ ...it, position: at + i, paragraph: step, step })));
  e.total = step;
  e.items.forEach((it) => (it.locked = (it.step ?? 0) < step || (e.kind === "new-excel" && it.step === 1) || undefined));
  pky.edits.set(msgId, e);
  const note = pEditNote(e, tool === "excel_create");
  return { module: null, label: `${name} · ${tool}`, state: "ok", result: `${items.map((i) => i.label).join("\n")}\n\n${note}`, records: [] };
};
/** Word 工具箱, mocked (drafts.rs): word_read reads; a write tool adds its step to the reply's card (items in document
 *  order, unit `op` + `index`; Word's `note`; word_create one row with its Markdown, locked). */
const pWordRun = (tool: string, args: Record<string, unknown>, msgId: number): PQuery => {
  const item = (o: Partial<EditItem> & { op: string; label: string }): Omit<EditItem, "position" | "paragraph" | "step" | "locked"> => ({ before: "", after: "", checked: true, index: 0, ...o });
  const card = pky.edits.get(msgId);
  if (tool === "word_read" || tool === "word_outline" || tool === "word_find") {
    const lines = P_RESUME.map((t, i) => `第 ${i + 1} 段：${t}`);
    return { module: null, label: `简历.docx · ${tool}`, state: "ok", result: ["《简历.docx》正文 6 段：", ...lines].join("\n"), records: [] };
  }
  const step = (card?.total ?? 0) + 1;
  let items: ReturnType<typeof item>[];
  let name = card?.name ?? "简历.docx";
  if (tool === "word_create") {
    name = `${String(args.name)}.docx`;
    items = [item({ op: "create", kind: "added", label: "4 段", preview: String(args.markdown) })];
  } else if (tool === "word_compare") {
    name = "新稿-对比.docx";
    items = [item({ op: "compare", kind: "changed", before: P_RESUME[1], after: "三年产品经验，负责过两个 App，主导过一次改版。", label: "第 2 段" }), item({ op: "compare", kind: "added", after: "会用 Figma 画原型。", label: "第 5 段" })];
  } else if (tool === "word_comment") {
    items = [item({ op: "add", kind: "changed", before: P_RESUME[3], after: P_RESUME[3], label: "第 4 段", note: "加了批注 1：写一个具体的数字更好。" })];
  } else if (card?.kind === "new-word") {
    items = [item({ op: "edit", kind: "changed", before: "这是开发版的**模拟文档**。", after: "这是开发版的**模拟文档**，改过一次。", label: "第 2 段" })];
  } else {
    items = [
      item({ op: "edit", kind: "changed", before: P_RESUME[1], after: "**三年**产品经理经验，主导过两个 App 从零到上线。", label: "第 2 段" }),
      item({ op: "edit", index: 1, kind: "deleted", before: P_RESUME[5], label: "第 6 段" }),
    ];
  }
  const kind = tool === "word_create" || tool === "word_compare" ? "new-word" : card?.kind ?? "word";
  const e = card ?? { runId: msgId, path: kind === "new-word" ? String(args.folder ?? P_DESKTOP) : "/Users/me/Documents/简历.docx", name, kind, total: 0, state: "pending", error: null, items: [], direct: true, held: null, undoable: false };
  const at = e.items.length;
  e.items.push(...items.map((it, i) => ({ ...it, position: at + i, paragraph: step, step })));
  e.total = step;
  e.items.forEach((it) => (it.locked = (it.step ?? 0) < step || (e.kind === "new-word" && it.step === 1) || undefined));
  pky.edits.set(msgId, e);
  const note = pEditNote(e, tool === "word_create" || tool === "word_compare");
  return { module: null, label: `${name} · ${tool}`, state: "ok", result: `${items.map((i) => i.label).join("\n")}\n\n${note}`, records: [] };
};
/** 文本工具箱, mocked (drafts.rs, the engine's txt_*): txt_read reads; txt_edit adds a step, one row a change (its text before and after; removable: op `edits` + its index). */
const P_NOTES = ["# 周末计划", "", "周六上午去超市。", "", "周日看一部电影。"];
const pTextRun = (tool: string, args: Record<string, unknown>, msgId: number): PQuery => {
  if (tool !== "txt_edit") return { module: null, label: `周末计划.md · ${tool}`, state: "ok", result: P_NOTES.map((t, i) => `〔第 ${i + 1} 行〕${t}`).join("\n"), records: [] };
  const card = pky.edits.get(msgId);
  const step = (card?.total ?? 0) + 1;
  const edits = (args.edits as { old: string; new: string }[] | undefined) ?? [];
  const e = card ?? { runId: msgId, path: "/Users/me/Documents/周末计划.md", name: "周末计划.md", kind: "text" as const, total: 0, state: "pending" as const, error: null, items: [], direct: true, held: null, undoable: false };
  const at = e.items.length;
  e.items.push(...edits.map((x, i) => ({ position: at + i, paragraph: step, step, op: "edits", index: i, kind: "text", label: `第 3 行`, before: x.old, after: x.new, checked: true })));
  e.total = step;
  e.items.forEach((it) => (it.locked = (it.step ?? 0) < step || undefined));
  pky.edits.set(msgId, e);
  return { module: null, label: `${e.name} · txt_edit`, state: "ok", result: `改了 ${edits.length} 处\n\n${pEditNote(e, false)}`, records: [] };
};
/** The PPT tools, mocked (drafts.rs): a row a page made or a place changed; a new deck's pages stay ticked. */
const pPptRun = (tool: string, args: Record<string, unknown>, msgId: number): PQuery => {
  if (!["ppt_create", "ppt_edit", "ppt_object", "ppt_chart"].includes(tool)) return { module: null, label: `汇报.pptx · ${tool}`, state: "ok", result: "汇报.pptx，共 1 页\n第 1 页（标题）\n- 2 标题：季度汇报", records: [] };
  const card = pky.edits.get(msgId);
  const step = (card?.total ?? 0) + 1;
  const isNew = tool === "ppt_create";
  const row = (index: number, page: number, before: string, after: string) => ({ op: isNew ? "pages" : "edits", index, kind: "page", label: `第 ${page} 页`, before, after });
  const rows = isNew ? ["十月小结", "花销"].map((t, i) => row(i, i + 1, "", t)) : tool === "ppt_chart" ? [row(0, 2, "", "柱形图：九月 3000，十月 3200")] : [row(0, 1, "季度汇报", "第三季度汇报")];
  const e = card ?? { runId: msgId, path: isNew ? String(args.folder ?? P_DESKTOP) : "/Users/me/Documents/汇报.pptx", name: isNew ? `${String(args.name)}.pptx` : "汇报.pptx", kind: isNew ? ("new-ppt" as const) : ("ppt" as const), total: 0, state: "pending" as const, error: null, items: [], direct: true, held: null, undoable: false };
  const at = e.items.length;
  e.items.push(...rows.map((r, i) => ({ ...r, position: at + i, paragraph: step, step, checked: true })));
  e.total = step;
  e.items.forEach((it) => (it.locked = (it.step ?? 0) < step || (e.kind === "new-ppt" && it.step === 1) || undefined));
  pky.edits.set(msgId, e);
  return { module: null, label: `PPT · ${tool} · ${e.name} · 改了`, state: "ok", result: `${rows.map((r) => `${r.label}：${r.after}`).join("\n")}\n\n${pEditNote(e, isNew)}`, records: [] };
};
/** PDF 工具箱's write tools, mocked (drafts.rs): one locked row saying what was done; pdf_redact always waits for a click (`confirm`); pdf_split makes a new file. */
const pPdfRun = (tool: string, args: Record<string, unknown>, msgId: number): PQuery => {
  const card = pky.edits.get(msgId);
  const step = (card?.total ?? 0) + 1;
  const isNew = tool === "pdf_split";
  const title = tool === "pdf_redact" ? "永久涂黑 PDF" : isNew ? "提取 PDF 页面" : "编辑 PDF";
  const pages = isNew ? ((args.pages as unknown[] | undefined)?.length ?? 1) : 2;
  const e = card ?? { runId: msgId, path: isNew ? P_DESKTOP : "/Users/me/Documents/合同.pdf", name: isNew ? "合同-提取.pdf" : "合同.pdf", kind: isNew ? ("new-pdf" as const) : ("pdf" as const), total: 0, state: "pending" as const, error: null, items: [], direct: true, held: null as string | null, undoable: false };
  if (tool === "pdf_redact") {
    e.direct = false;
    e.held = "confirm";
  }
  e.items.push({ position: e.items.length, paragraph: step, step, op: tool, index: 0, kind: "pdf", label: `${title} · ${pages} 页`, before: "", after: "", checked: true, locked: true });
  e.total = step;
  pky.edits.set(msgId, e);
  const note = e.held ? `「${e.name}」是每次都要 Elen 先确认的改动，这次不直接改：改动放进确认卡片，Elen 确认后才写进文件\n- 回答里说明为什么要 Elen 确认，不说已经写进文件` : pEditNote(e, isNew);
  return { module: null, label: `${e.name} · ${tool}`, state: "ok", result: `${title}，${pages} 页\n\n${note}`, records: [] };
};
/** The picture and recording tools, mocked: image_prep and audio_prep make a new file (one locked row), the others read. */
const pMediaRun = (tool: string, msgId: number): PQuery => {
  if (tool === "audio_info") return { module: null, label: "录音 · 《周会.m4a》的信息", state: "ok", result: "周会.m4a：M4A，42:10，还没有逐字稿", records: [] };
  if (tool === "audio_transcribe") return { module: null, label: "录音 · 转写《周会.m4a》· 转完了", state: "ok", result: "[0:00] 今天先说分工。\n[0:06] 下周三之前把方案定下来。", records: [] };
  const image = tool === "image_prep";
  const row = image ? "整理图片 · 3024 × 4032" : "裁切和转换录音 · 10:00";
  const e = { runId: msgId, path: P_DESKTOP, name: image ? "照片.png" : "周会.m4a", kind: image ? ("new-image" as const) : ("new-audio" as const), total: 1, state: "pending" as const, error: null, items: [{ position: 0, paragraph: 1, step: 1, op: tool, index: 0, kind: image ? "image" : "audio", label: row, before: "", after: "", checked: true, locked: true }], direct: true, held: null, undoable: false };
  pky.edits.set(msgId, e);
  return { module: null, label: `${image ? "图片" : "录音"} · ${tool} · ${e.name} · 改了`, state: "ok", result: `${row}\n\n${pEditNote(e, true)}`, records: [] };
};
/** Where a new file goes (the mock's Desktop). */
export const P_DESKTOP = "/Users/me/Desktop";
/** What the model is told after a step (drafts.rs CARDED · CARDED_NEW · CARDED_HELD). */
export const pEditNote = (e: { name: string; path: string; held: string | null }, isNew: boolean) =>
  e.held ? `「${e.name}」正在 Word 或 Excel 里开着，这次不直接改：改动放进确认卡片，Elen 确认后才写进文件\n- 回答里说明为什么要 Elen 确认，不说已经写进文件`
  : isNew ? `新建好了：这条回答结束时存进${e.path.replace(/^\/Users\/me/, "~")}，名字「${e.name}」，Elen 能一键撤销\n- 那里有同名的就加序号`
  : `改好了：这条回答结束时写进「${e.name}」，Elen 能一键撤销`;
/** drafts.rs `job`'s refusals: a locked unit unticked, nothing ticked. */
export const pEngineCheck = (items: EditItem[], picked: number[]) => {
  if (!items.some((i) => i.step != null)) return;
  if (items.some((i) => i.locked && !picked.includes(i.position))) throw "只能取消最后一步的改动";
  if (!picked.length) throw "至少勾上一处";
};
/** One skill call, mocked: its pages / works numbered as web sources (skills/mod.rs). */
const P_RESUME = ["# 张小柚 · 产品经理", "三年产品经验，负责过两个 App。", "## 工作经历", "熟悉数据分析，会用一点 SQL。", "（表格）", "联系方式：zhang@example.com"];
export const pSkillRun = (tool: string, args: Record<string, unknown>, sources: PSource[], msgId = 0): PQuery => {
  if (tool.startsWith("excel_")) return pExcelRun(tool, args, msgId);
  if (tool.startsWith("word_")) return pWordRun(tool, args, msgId);
  if (tool.startsWith("txt_")) return pTextRun(tool, args, msgId);
  if (tool.startsWith("ppt_")) return pPptRun(tool, args, msgId);
  if (tool.startsWith("image_") || tool.startsWith("audio_")) return pMediaRun(tool, msgId);
  if (["pdf_edit", "pdf_redact", "pdf_split"].includes(tool)) return pPdfRun(tool, args, msgId);
  if (tool === "pdf_find") {
    const n = sources.length + 1;
    sources.push({ n, kind: "passage", module: null, recordKind: null, id: null, parent: null, day: null, artifactId: 1, segment: null, title: "合同.pdf · 第 3 页", detail: "附件和资料", content: "第七条 押金在退房验收后七天内退还，逾期按日加付利息。", pdfPage: 3, pdfLabel: "iii", pdfRects: [[90, 594, 336, 17]] });
    return { module: null, label: "PDF · 在《合同.pdf》里找 · 1 处", state: "ok", result: `找到 1 处「押金」：\n- 第 3 页（页上印着 iii）：第七条 **押金**在退房验收后七天内退还，逾期按日加付利息。\n\n引用时标：第 1 处（第 3 页）[${n}]`, records: [] };
  }
  if (tool === "pomelo_file") {
    if (args.view === "images") return { module: null, label: "读文件 · 《报告.docx》里的图片", state: "ok", result: "《报告.docx》里有 2 张图片，view=look 用 image 写图号：\n图 1：在「十月的开销」那里\n图 2：在「结论」那里（这种矢量图看不了）", records: [] };
    const n = sources.length + 1;
    sources.push({ n, kind: "passage", module: null, recordKind: null, id: null, parent: null, day: null, artifactId: null, segment: 1000001, title: "报告.docx · 第 1 张图（在「十月的开销」那里）", detail: "附件和资料", content: "（看的是图片：第 1 张图（在「十月的开销」那里））" });
    return { module: null, label: "读文件 · 看《报告.docx》第 1 张图（在「十月的开销」那里）", state: "ok", result: `[${n}] 《报告.docx》第 1 张图 附在下面那条消息里（模拟：一张十月开销的柱状图）。`, records: [] };
  }
  const web = (url: string, title: string, site: string, content: string) => {
    const found = sources.find((x) => x.kind === "web" && x.url === url);
    if (found) return found.n;
    const s: PSource = { n: sources.length + 1, kind: "web", module: null, recordKind: null, id: null, parent: null, day: null, artifactId: null, segment: null, title, detail: site, content, url };
    sources.push(s);
    return s.n;
  };
  if (tool === "pomelo_kb") {
    const all = pkb.sources.flatMap((src) => src.docs.map((d) => ({ src, d, shown: src.kind === "folder" ? `${pKbName(src)}/${d.path}` : pKbName(src) })));
    if (args.view === "files") {
      const lines = all.map((x) => `- ${x.shown}（${x.d.image ? (x.d.text ? "图片，字能读，样子用 look 看" : x.d.words !== undefined ? "图片，还在本机识别，用 look 看" : "图片，没认出字，用 look 看") : x.d.path.split(".").pop()!.toUpperCase()} · 1 KB · ${toYmd(new Date())}${x.d.error ? ` · 读不了：${x.d.error}` : ""}）`);
      return { module: null, label: `知识库 · 文件（${all.length} 个）`, state: "ok", result: [`知识库里一共 ${all.length} 个文件：`, ...lines].join("\n"), records: [] };
    }
    const want = String(args.file ?? "");
    if (args.view === "look") {
      const img = all.find((x) => x.d.image && x.shown.includes(want));
      if (!img) return { module: null, label: `知识库 · 看图「${want}」· 没查成`, state: "failed", result: `没查成：知识库里没有「${want}」这张图片`, records: [] };
      const lib = pkb.libraries.find((l) => l.id === img.src.libraryId)?.name ?? "";
      const n = sources.length + 1;
      sources.push({ n, kind: "passage", module: null, recordKind: null, id: null, parent: null, day: null, artifactId: null, segment: 0, title: `${img.shown} · 图片`, detail: `知识库 · ${lib}`, content: "", kbSource: img.src.id, kbPath: img.d.path });
      return { module: null, label: `知识库 · 看图《${img.shown}》`, state: "ok", result: `[${n}] 图片《${img.shown}》（知识库 · ${lib}）附在下面那条消息里（模拟：白板上写着下周的三件事）。`, records: [] };
    }
    const hit = all.find((x) => !x.d.error && (!x.d.image || x.d.text) && x.shown.includes(want));
    if (!hit) return { module: null, label: `知识库 · 「${want}」· 没查成`, state: "failed", result: `没查成：知识库里没有「${want}」（用 view=files 看有哪些）`, records: [] };
    const name = hit.d.path.split("/").pop() || pKbName(hit.src);
    const lib = pkb.libraries.find((l) => l.id === hit.src.libraryId)?.name ?? "";
    const n = sources.length + 1;
    sources.push({ n, kind: "passage", module: null, recordKind: null, id: null, parent: null, day: null, artifactId: null, segment: 0, title: `${name} · 第 1 段`, detail: `知识库 · ${lib}`, content: hit.d.text, kbSource: hit.src.id, kbPath: hit.d.path });
    return { module: null, label: `知识库 · 读《${name}》第 1 段`, state: "ok", result: `【[${n}] ${name} · 第 1 段】\n${hit.d.text}`, records: [] };
  }
  // 联网搜索: the engine's web_tavily, made up here as in Rust (skills/web.rs `mock`: one basic search's price)
  if (tool === "web_tavily") {
    const q = String(args.query);
    const lines = [1, 2, 3].map((i) => {
      const n = web(`https://example.com/mock/${i}?q=${encodeURIComponent(q)}`, `模拟网页 ${i}：${q}`, "example.com", `这是开发版的模拟搜索结果，讲的是「${q}」的第 ${i} 件事。`);
      return `[${n}] 模拟网页 ${i}：${q}（example.com）：这是开发版的模拟搜索结果，讲的是「${q}」的第 ${i} 件事。`;
    });
    return { module: "web", label: `联网搜索「${q.slice(0, 20)}」· 3 条 · $0.008`, state: "ok", result: [`网上搜「${q}」找到的（按相关程度排）：`, ...lines].join("\n"), records: [] };
  }
  // pomelo_find_work (and the names before it, tools/mod.rs `LEGACY`)
  const books = tool === "pomelo_find_book" || (tool !== "pomelo_find_film" && args.kind !== "film");
  const titles = (args.titles as string[]) ?? [];
  let hits = 0;
  const lines = titles.map((t) => {
    const w = P_WORKS[t.replace(/[《》\s]/g, "")];
    if (!w || w.film === books) return `「${t}」：没查到（${books ? "Wikidata、Open Library " : "Wikidata、TMDb、Jikan "}都没有这一${books ? "本" : "部"}）。不要编它的信息。`;
    hits++;
    const line = `${books ? `《${w.title}》` : w.title}：原名 ${w.original}；${books ? "作者" : "导演"} ${w.creator}；国家 ${w.country}；类型 ${w.kind}；${w.year} 年。核对：${w.site.replace(" · ", " 和 ")} 一致（模拟）`;
    return `[${web(w.url, books ? `《${w.title}》` : w.title, w.site, line)}] ${line}`;
  });
  const name = books ? "书单检索" : "影单检索";
  return { module: "web", label: `${name}「${titles[0] ?? ""}」${titles.length > 1 ? `等 ${titles.length} ${books ? "本" : "部"}` : ""} · 查到 ${hits} 个`, state: hits ? "ok" : "failed", result: lines.join("\n"), records: [] };
};

export const pAnswer = (qs: PQuery[]) => {
  const cited = qs.flatMap((x) => x.result.split("\n")).map((l) => /^\[(\d+)\] /.exec(l)?.[1]).filter(Boolean).slice(0, 2);
  if (cited.length) return `这是开发版的**模拟回答**：搜到的记录里，最相关的是这几条${cited.map((n) => `[${n}]`).join("")}。`;
  const starts = qs.map((x) => x.result.split("请在回答开头写明「")[1]?.split("」")[0]).filter(Boolean).map((x) => `${x}。`);
  const quotes = qs.filter((x) => x.state === "ok").map((x) => `\n> ${x.result.split("\n").slice(0, 4).join("\n> ")}\n`);
  const body = quotes.length ? `这是开发版的**模拟回答**，下面是查到的内容的开头：\n${quotes.join("")}` : "这是开发版的**模拟回答**。";
  return `${starts.join("")}${starts.length ? "\n\n" : ""}${body}`;
};
export const pStream = (msg: PMsg, thinking: boolean, prompt: string, emit: Emit, done: (state: string, error: string | null) => void, answer?: string) => {
  if (prompt.includes("失败测试")) return window.setTimeout(() => done("failed", "模拟的失败：模型回复意外中断。"), 300);
  const reply = answer ?? (prompt.includes("滚动测试") ? Array.from({ length: 60 }, (_, i) => `第 ${i + 1} 段模拟回复：这里有一些用于检查长内容滚动的文字。\n\n`).join("") : MOCK_REPLY);
  const parts: [boolean, string][] = [...(thinking ? ([[true, MOCK_REASONING]] as [boolean, string][]) : []), [false, reply]];
  let pi = 0, ci = 0, step = 0, started = 0;
  const tick = () => {
    if (pi >= parts.length) return done("completed", null);
    const [isR, text] = parts[pi];
    const chars = [...text];
    const piece = chars.slice(ci, ci + 3 + (step++ % 5)).join("");
    ci += [...piece].length;
    if (isR) {
      started ||= Date.now();
      msg.reasoning += piece;
      emit({ kind: "reasoning", text: piece });
    } else {
      if (started && msg.reasoningMs == null) msg.reasoningMs = Date.now() - started;
      msg.content += piece;
      emit({ kind: "content", text: piece });
    }
    if (ci >= chars.length) (pi++, (ci = 0));
    const r = [...pky.runs.values()].find((x) => x.msg === msg);
    if (r) r.timer = window.setTimeout(tick, 20);
  };
  return window.setTimeout(tick, 20);
};

export type PNode = PMsg & { parent: number | null; activeChild: number | null };
export type PSession = {
  id: number; title: string; titleSource: "auto" | "user"; updatedAt: string; root: number | null; nodes: PNode[];
  /** 子对话 order (library.rs) */
  sortOrder: number | null;
  scheduled: boolean; scheduleId: number | null; unseen: boolean; createdAt: string; private?: boolean; thinking?: boolean; effort?: string | null; knowledge?: boolean;
  /** talk.rs: main · side (子对话) · temp (小窗 / 速记) · agent · work (a schedule's run). */
  kind: "main" | "side" | "temp" | "agent" | "work"; prompt?: string; icon?: string | null;
  /** library.rs `Setup` (its 知识库 is pkb.own) */
  setup?: { persona: boolean; memoRead: boolean; memoWrite: boolean; tools: string[]; profile: string | null };
};
export type PSetup = { persona: boolean; memoRead: boolean; memoWrite: boolean; tools: string[]; libraries: number[]; profile: string | null };
/** What a 子对话 can tick (tools/mod.rs `SIDE_GROUPS`). */
export const P_SIDE_GROUPS = P_GROUPS.map((g) => g[0]).filter((k) => !["memory", "kb", "side"].includes(k));
export const P_NO_SETUP: PSetup = { persona: false, memoRead: false, memoWrite: false, tools: [], libraries: [], profile: null };
/** Only what can be ticked, in order; libraries there, once; a profile that looks like one (library.rs `cleaned`). */
export const pCleanSetup = (s: Partial<PSetup> | null | undefined): PSetup => ({
  persona: !!s?.persona, memoRead: !!s?.memoRead, memoWrite: !!s?.memoWrite,
  tools: [...P_SIDE_GROUPS, ...pMySkills.map((m) => `my:${m.id}`)].filter((g) => (s?.tools ?? []).includes(g)),
  libraries: [...new Set(s?.libraries ?? [])].filter((l) => pkb.libraries.some((x) => x.id === l)),
  profile: s?.profile?.startsWith("profile:") ? s.profile : null,
});
export const pSetupOf = (x: PSession): PSetup => ({ ...P_NO_SETUP, ...x.setup, libraries: pKbOwn(x.id) });
export const pSetSetup = (x: PSession, s: Partial<PSetup> | null | undefined) => {
  const c = pCleanSetup(s);
  x.setup = { persona: c.persona, memoRead: c.memoRead, memoWrite: c.memoWrite, tools: c.tools, profile: c.profile };
  pkb.own.set(`s${x.id}`, c.libraries);
  x.knowledge = c.libraries.length > 0;
};
