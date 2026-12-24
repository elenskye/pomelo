// 柚子's 技能 and 手册 in the browser mock (Rust skills/, handbook.rs, prompts.rs).
// ---- 技能 (skills/): switches, keys, mock lookups and web search ----
import type { SkillFlowNode, EditItem } from "@/modules/youzi/api";
import { pPromptMine, P_FLOOR, P_PERSONA, P_BRIEF_KEY } from "./youziTalkMock";
import { pBriefDefault, pYearlyFlow } from "./youziScheduleMock";
import { pky, type PSource, type PMsg, type Emit, MOCK_REPLY, MOCK_REASONING } from "./youziMock";
import { pkb, pKbName, pKbOwn } from "./youziKbMock";
import type { PQuery } from "./youziDataMock";
import { toYmd } from "@/shared/dates";
type PSkillDef = { key: string; name: string; tool: string; flow: SkillFlowNode[]; features: string[]; keys: { account: string; label: string; required: boolean }[]; auto: boolean };
export const P_SKILLS: PSkillDef[] = [
  { key: "books", name: "general-book-lookup", tool: "pomelo_find_work", flow: [{"kind":"step","text":"书名（和作者）"},{"kind":"step","text":"Wikidata 按书名找，作者对得上的优先"},{"kind":"check","ask":"Wikidata 没找到？","yes":"是","side":["Open Library 按书名找","也没有就说查不到，不编"],"join":"作者 · 国家 · 类型","no":"找到了"},{"kind":"step","text":"Open Library 核对作者"},{"kind":"check","ask":"作者对不上？","yes":"是","side":["以 Wikidata 为准，注明不一样"],"join":"作者 · 国家 · 类型","no":"对得上"},{"kind":"step","text":"作者 · 国家 · 类型"}], features: ["查书的作者、国家、类型，回答标出处","书影面板的「补全」「一句话填好」","柚子提议新书时补上作者、国家、类型","发出去的只有书名（和作者）"], keys: [], auto: true },
  { key: "films", name: "general-film-lookup", tool: "pomelo_find_work", flow: [{"kind":"step","text":"名称（和导演）"},{"kind":"step","text":"Wikidata 按名称找，导演对得上的优先"},{"kind":"check","ask":"Wikidata 没找到？","yes":"是","side":["TMDb（填了 Token）或 Jikan 按名称找","也没有就说查不到，不编"],"join":"导演 · 国家 · 类型","no":"找到了"},{"kind":"check","ask":"电影、剧集，填了 TMDb Token？","yes":"是","side":["TMDb 核对导演"],"join":"导演 · 国家 · 类型","no":"否"},{"kind":"check","ask":"是动漫？","yes":"是","side":["Jikan 核对"],"join":"导演 · 国家 · 类型","no":"否"},{"kind":"step","text":"不核对，只用 Wikidata"},{"kind":"step","text":"导演 · 国家 · 类型"}], features: ["查电影、剧集、动漫的导演、国家、类型，回答标出处","书影面板的「补全」「一句话填好」，柚子提议新影视时补上","没填 TMDb Token 时电影、剧集只用 Wikidata","发出去的只有名称（和导演）"], keys: [{ account: "tmdb", label: "TMDb Read Access Token", required: false }], auto: true },
  { key: "web", name: "general-web-search", tool: "web_tavily", flow: [{"kind":"step","text":"问题"},{"kind":"check","ask":"用了斜杠命令或「联网」？","yes":"是","side":["先拿问题直接搜一次，结果和问题一起给柚子"],"join":"柚子写搜索词","no":"否"},{"kind":"step","text":"柚子写搜索词"},{"kind":"step","text":"引擎用 Tavily 搜（web_tavily），读搜到的网页摘要"},{"kind":"again","text":"不够就换个词再搜（一条回答最多查 4 轮）","back":"柚子写搜索词"},{"kind":"step","text":"回答带来源"}], features: ["上网查新的信息，回答带来源，点了用浏览器打开","用斜杠命令时直接拿问题去搜（可能带上私人内容）","搜到的存进对话，追问还用得上","定时任务不用按「联网」，打开了、填了 Key 就能自己搜","要填 Tavily API Key"], keys: [{ account: "tavily", label: "Tavily API Key", required: true }], auto: false },
  { key: "files", name: "general-file-reader", tool: "pomelo_file", flow: [{"kind":"step","text":"这个问题带的文件"},{"kind":"check","ask":"放得进这次的篇幅？","yes":"是","side":["全文随问题发给模型"],"join":"回答标出处","no":"放不下"},{"kind":"step","text":"先给目录和按问题挑出的段落"},{"kind":"step","text":"柚子按段号读 / 按字找"},{"kind":"again","text":"不够就再读（一条回答最多查 4 轮）","back":"柚子按段号读 / 按字找"},{"kind":"check","ask":"问到文档里的图？","yes":"是","side":["列出 Word、PowerPoint、PDF 里的图片","云端模型看一张（PDF 看整页）"],"join":"回答标出处","no":"否"},{"kind":"step","text":"回答标出处"}], features: ["读附件：看目录、按段号读、按字找","资料太长时先给目录和按问题挑出的段落，再读需要的部分","云端模型能看 Word、PowerPoint 里的图片和 PDF 的整页，一个回答最多 8 张","只读已经带上的文件，不碰别的文件","内容只随这个问题发给你选的模型"], keys: [], auto: true },
  { key: "kb", name: "general-knowledge-base", tool: "pomelo_kb", flow: [{"kind":"step","text":"问题"},{"kind":"step","text":"选库：对话选的和 Inbox，没选就全部"},{"kind":"check","ask":"用的是云端模型？","yes":"是","side":["跳过设成不发给云端的文件夹"],"join":"找段落 / 列文件 / 读整篇","no":"否"},{"kind":"step","text":"找段落 / 列文件 / 读整篇"},{"kind":"check","ask":"是图片、扫描件或文档里的图？","yes":"是","side":["字在这台 Mac 上认，认完能找；样子云端模型能看"],"join":"回答标出处","no":"否"},{"kind":"again","text":"不够就再查（一条回答最多查 4 轮）","back":"找段落 / 列文件 / 读整篇"},{"kind":"step","text":"回答标出处"}], features: ["按问题在知识库里找相关的段落","列出库里有哪些文件，整篇读一个文件（看目录、按段读、按字找）","图片和扫描件里的字在这台 Mac 上认，认完能找；样子云端模型能看，Word、PowerPoint、PDF 里嵌的图片也能看","用云端模型时不查不发给云端的文件夹"], keys: [], auto: true },
  { key: "pdf", name: "general-pdf-toolkit", tool: "pdf_read", flow: [{"kind":"step","text":"这个问题带的 PDF、知识库里的 PDF"},{"kind":"step","text":"柚子按页读 / 按字找 / 看目录 / 看信息"},{"kind":"check","ask":"扫描的页？","yes":"是","side":["在这台 Mac 上识别（断网也行）"],"join":"回答按页标出处","no":"有字"},{"kind":"check","ask":"要看某一页的样子？","yes":"是","side":["现画那一页给云端模型"],"join":"回答按页标出处","no":"否"},{"kind":"again","text":"不够就再读（一条回答最多查 4 轮）","back":"柚子按页读 / 按字找 / 看目录 / 看信息"},{"kind":"check","ask":"公式、复杂排版要准（Mathpix）？","yes":"是","side":["先报价","一次超过 $3 或所有 App 最近 24 小时合计超过 $20：问你","只上传那几页，记进引擎的账本"],"join":"回答按页标出处","no":"否"},{"kind":"check","ask":"要改 PDF 或做新的 PDF？","yes":"是","side":["柚子交一步：改页序、标注、表单、目录，永久涂黑，做成可搜索的，拆出几页、拼几份、图片打包成 PDF","新建的存桌面（说了文件夹没允许过的先问你）","永久涂黑、受保护、开发版不能直接改的 → 确认卡片（做了什么、几页），你点「写入文件」才从原文件重做、写入","别的回答结束时留一份原来的、写入；文件被改过就不写","卡片上「已写入」和「撤销」（30 天内）"],"join":"回答按页标出处","no":"否"},{"kind":"step","text":"回答按页标出处"}], features: ["读附件和知识库里的 PDF：按页读、按字找（繁简、跨行也找得到）、看目录和信息","扫描的页在这台 Mac 上识别，云端模型能看某一页的样子","出处按原文件的页码，点开直接看那一页（找到的字画出来）","公式、复杂排版能交给 Mathpix（用 Pub2MD 填的 Key）：一次超过 $3 或所有 App 最近 24 小时合计超过 $20 才问你","改 PDF：页序、旋转、标注、表单、目录、信息，做成可搜索的；直接改、回答结束时写进去，卡片上一键撤销（30 天）","永久涂黑每次都先进确认卡片，你点了才写；受保护的地方的也是","拆出几页、拼几份 PDF、图片打包成 PDF：存到桌面，你说了文件夹就问一次、记住","只读、只改这次能读的 PDF，不碰别的文件；改文件的工具要先在 Pith 设置 › 引擎工具里给 Pomelo 打开"], keys: [], auto: true },
  { key: "word", name: "general-word-toolkit", tool: "word_read", flow: [{"kind":"step","text":"这个问题带的 Word、知识库里的 Word（.docx 能改）"},{"kind":"step","text":"先看结构、按段落编号读或按字找（读的是原文件现在的样子）"},{"kind":"check","ask":"要改或新建？","yes":"否","side":["回答标出处"],"join":"","no":"是"},{"kind":"check","ask":"装着的 engine 能改？","yes":"否","side":["只读，插件库里说要新的 engine"],"join":"","no":"能"},{"kind":"step","text":"柚子交一批改动：改字、表格、批注、修订、照模板填、图片、更新目录页码，或新建"},{"kind":"check","ask":"有一处没做成？","yes":"是","side":["整批不做，原因交给柚子"],"join":"柚子交一批改动：改字、表格、批注、修订、照模板填、图片、更新目录页码，或新建","no":"没有"},{"kind":"check","ask":"新建、写了文件夹？","yes":"是","side":["没允许过的问你（允许了记住；不允许或没人能问 → 桌面）"],"join":"改好这一步，接着改就照改完的样子","no":"否"},{"kind":"step","text":"改好这一步，接着改就照改完的样子"},{"kind":"again","text":"还要改（一条回答只改一个文件）","back":"柚子交一批改动：改字、表格、批注、修订、照模板填、图片、更新目录页码，或新建"},{"kind":"check","ask":"Word 里开着、受保护、开发版不能直接改？","yes":"是","side":["放进确认卡片（第几步、每一段改前改后），标上为什么","你勾选（只能取消最后一步的）、点「写入文件」","还开着 → 先关；文件被改过 → 不写","从原文件照勾的重做、留一份原来的、写入"],"join":"卡片上「已写入」和「撤销」（30 天内）","no":"否"},{"kind":"check","ask":"回答结束时文件被改过？","yes":"是","side":["不写，卡片上写原因"],"join":"","no":"没有"},{"kind":"step","text":"留一份原来的，写入文件（新建的存进桌面或那个文件夹，同名加序号）"},{"kind":"step","text":"卡片上「已写入」和「撤销」（30 天内）"},{"kind":"check","ask":"点「撤销」时文件又被改过？","yes":"是","side":["问你「改过 · 照样撤销」：照样撤就先留一份现在的"],"join":"回到这条回答之前（新建的移到废纸篓）","no":"没有"},{"kind":"step","text":"回到这条回答之前（新建的移到废纸篓）"}], features: ["读 .docx、.doc、.rtf、.odt：看结构、按段落编号读、按字找、读公式", "改字（格式原样，要留痕就写成修订）、表格、批注、接受或拒绝修订、照模板填、图片；修订和批注署名「柚子」", "新建一个 .docx：存到桌面，你说了文件夹就问一次、记住", "直接改、回答结束时写进去，卡片上一键撤销（30 天）；Word 里开着的、受保护的地方的先进确认卡片，你勾了才写；只改附件和知识库里的 .docx，文件被改过就不写", "开发版不借这台 Mac 的 Word；页图只给云端模型", "定时任务也能用：一样直接改，撤销在那次的对话里"], keys: [], auto: true },
  { key: "text", name: "general-text-toolkit", tool: "txt_read", flow: [{"kind":"step","text":"这个问题带的 Markdown / 文本、知识库里的（.md、.txt 能改）"},{"kind":"step","text":"先看信息、目录，按行号、章节读或按字找（读的是原文件现在的样子）"},{"kind":"check","ask":"要改？","yes":"否","side":["回答标出处"],"join":"","no":"是"},{"kind":"step","text":"柚子交一批改动：每处原文怎么换成新的"},{"kind":"check","ask":"有一处不行？","yes":"是","side":["整批不做，原因交给柚子"],"join":"柚子交一批改动：每处原文怎么换成新的","no":"没有"},{"kind":"step","text":"改好这一步（编码、换行照原样），接着改就照改完的样子"},{"kind":"again","text":"还要改（一条回答只改一个文件）","back":"柚子交一批改动：每处原文怎么换成新的"},{"kind":"check","ask":"在受保护的地方、开发版不能直接改？","yes":"是","side":["放进确认卡片（每处改前改后），标上为什么","你勾选（只能取消最后一步的）、点「写入文件」","文件被改过 → 不写","从原文件照勾的重做、留一份原来的、写入"],"join":"卡片上「已写入」和「撤销」（30 天内）","no":"否"},{"kind":"check","ask":"回答结束时文件被改过？","yes":"是","side":["不写，卡片上写原因"],"join":"","no":"没有"},{"kind":"step","text":"留一份原来的，写入文件"},{"kind":"step","text":"卡片上「已写入」和「撤销」（30 天内）"},{"kind":"check","ask":"点「撤销」时文件又被改过？","yes":"是","side":["问你「改过 · 照样撤销」：照样撤就先留一份现在的"],"join":"回到这条回答之前","no":"没有"},{"kind":"step","text":"回到这条回答之前"}], features: ["读 Markdown、纯文本、字幕、EPUB：看目录、按行号或章节读、按字找","改几处字：编码（GBK 这些也行）、BOM、换行照原样，没改的一个字节不动","直接改、回答结束时写进去，卡片上一键撤销（30 天）；受保护的地方的先进确认卡片","只改附件和知识库里的 .md、.txt；文件被改过就不写；改要先在 Pith 设置 › 引擎工具里给 Pomelo 打开 txt_edit","定时任务也能用：一样直接改，撤销在那次的对话里"], keys: [], auto: true },
  { key: "excel", name: "general-excel-toolkit", tool: "excel_read", flow: [{"kind":"step","text":"这个问题带的表格、知识库里的表格（.xlsx、.xlsm、.csv、.tsv 能改）"},{"kind":"step","text":"先看结构、按行号读或按字找（读的是原文件现在的样子）"},{"kind":"check","ask":"要改或新建？","yes":"否","side":["回答标出处"],"join":"","no":"是"},{"kind":"check","ask":"装着的 engine 能改？","yes":"否","side":["只读，插件库里说要新的 engine"],"join":"","no":"能"},{"kind":"step","text":"柚子交一批改动：改格子、增删行列、格式、表、图表、图片、表格对象"},{"kind":"check","ask":"有一处被拒绝？","yes":"是","side":["整批不做，原因交给柚子"],"join":"柚子交一批改动：改格子、增删行列、格式、表、图表、图片、表格对象","no":"没有"},{"kind":"check","ask":"新建、写了文件夹？","yes":"是","side":["没允许过的问你（允许了记住；不允许或没人能问 → 桌面）"],"join":"改好这一步，接着改就照改完的样子","no":"否"},{"kind":"step","text":"改好这一步，接着改就照改完的样子"},{"kind":"again","text":"还要改（一条回答只改一个文件）","back":"柚子交一批改动：改格子、增删行列、格式、表、图表、图片、表格对象"},{"kind":"check","ask":"Excel 里开着、受保护、开发版不能直接改？","yes":"是","side":["放进确认卡片（第几步、每一处改动），标上为什么","你勾选（只能取消最后一步的）、点「写入文件」","还开着 → 先关；文件被改过 → 不写","从原文件照勾的重做、留一份原来的、写入"],"join":"卡片上「已写入」和「撤销」（30 天内）","no":"否"},{"kind":"check","ask":"回答结束时文件被改过？","yes":"是","side":["不写，卡片上写原因"],"join":"","no":"没有"},{"kind":"step","text":"留一份原来的，写入文件（新建的存进桌面或那个文件夹，同名加序号）"},{"kind":"step","text":"卡片上「已写入」和「撤销」（30 天内）"},{"kind":"check","ask":"点「撤销」时文件又被改过？","yes":"是","side":["问你「改过 · 照样撤销」：照样撤就先留一份现在的"],"join":"回到这条回答之前（新建的移到废纸篓）","no":"没有"},{"kind":"step","text":"回到这条回答之前（新建的移到废纸篓）"}], features: ["读 .xlsx、.xlsm、.xls、.xlsb、.ods、CSV、TSV：按行号读、按条件查、按字找", "改格子和公式、增删行列（下面的公式跟着挪）、排序、填充、格式、表、图表、图片、表格对象", "新建一个 .xlsx：存到桌面，你说了文件夹就问一次、记住", "直接改、回答结束时写进去，卡片上一键撤销（30 天）；Excel 里开着的、受保护的地方的先进确认卡片，你勾了才写；只改附件和知识库里的，文件被改过就不写", "开发版不借这台 Mac 的 Excel；页图只给云端模型", "定时任务也能用：一样直接改，撤销在那次的对话里"], keys: [], auto: true },
  { key: "seeker", name: "seeker-toolkit", tool: "pomelo_seeker", flow: [{"kind":"step","text":"问到求职资料"},{"kind":"check","ask":"Seeker / Rater 隐藏了，或云端模型没被允许？","yes":"是","side":["不读，告诉柚子为什么"],"join":"","no":"否"},{"kind":"step","text":"挑一种查法：素材、草稿、导出、题库、练习、面试、cv/ 的文件、一份简历的正文"},{"kind":"step","text":"只读启用的，按剩下的篇幅截短"},{"kind":"again","text":"不够就换一种查法（一条回答最多查 4 轮）","back":"挑一种查法：素材、草稿、导出、题库、练习、面试、cv/ 的文件、一份简历的正文"},{"kind":"step","text":"回答"}], features: ["Seeker：素材和基本信息、中英文简历草稿、导出过的 Word 和用在哪个岗位","cv/ 的简历（列出来、读一份正文）和 material/ 的文件名","Rater：题库和练习记录、最近几轮卡片练习、面试准备和复盘","停用的素材和规则、档案、网申不读；云端模型要 Seeker 允许发给云端"], keys: [], auto: true },
  { key: "qbank_resume", name: "rater-qbank-resume", tool: "pomelo_qbank", flow: [{"kind":"step","text":"柚子写出经历、题目里的字或卡片编号"},{"kind":"check","ask":"改卡片里还没确认的题？","yes":"是","side":["Rater 的模型按你的话重写那道题的答案","换掉卡片里那一条"],"join":"你勾选、确认","no":"否"},{"kind":"check","ask":"说了题库里哪道题？","yes":"是","side":["按字找那道题（没找到或有几道 → 问你）","Rater 的模型重写它的答案"],"join":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）","no":"否"},{"kind":"step","text":"找经历：没说就用简历草稿里的（找不到 → 问你）"},{"kind":"step","text":"读这些经历、经历档案和已有的简历题"},{"kind":"step","text":"Rater 的模型照「简历题」工作流出题（一次调用）"},{"kind":"step","text":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）"},{"kind":"check","ask":"回答用不了？","yes":"是","side":["告诉柚子没出成"],"join":"","no":"否"},{"kind":"step","text":"放进确认卡片"},{"kind":"step","text":"你勾选、确认"},{"kind":"step","text":"写进题库（一步撤销）"}], features: ["按经历出面试官会追问的题，配口述稿答案","给已有的简历题重写答案","读选的经历（没说就是简历草稿里的）和经历档案","照 Rater 规则里「简历题」的工作流，一步撤销","用 Rater 选的模型写；云端模型要 Seeker 允许发给云端"], keys: [], auto: true },
  { key: "qbank_general", name: "rater-qbank-general", tool: "pomelo_qbank", flow: [{"kind":"step","text":"柚子写出题目里的字或卡片编号"},{"kind":"check","ask":"改卡片里还没确认的题？","yes":"是","side":["Rater 的模型按你的话重写那道题的答案","换掉卡片里那一条"],"join":"你勾选、确认","no":"否"},{"kind":"check","ask":"说了题库里哪道题？","yes":"是","side":["按字找那道题（没找到或有几道 → 问你）","Rater 的模型重写它的答案"],"join":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）","no":"否"},{"kind":"step","text":"读基本信息、已确认事实、经历一览和已有的通用题"},{"kind":"step","text":"Rater 的模型照「通用题」工作流出题（一次调用）"},{"kind":"step","text":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）"},{"kind":"check","ask":"回答用不了？","yes":"是","side":["告诉柚子没出成"],"join":"","no":"否"},{"kind":"step","text":"放进确认卡片"},{"kind":"step","text":"你勾选、确认"},{"kind":"step","text":"写进题库（一步撤销）"}], features: ["自我介绍、为什么投、优缺点、行为题、职业规划、反问","配口述稿答案","照 Rater 规则里「通用题」的工作流，一步撤销","用 Rater 选的模型写；云端模型要 Seeker 允许发给云端"], keys: [], auto: true },
  { key: "qbank_job", name: "rater-qbank-job", tool: "pomelo_qbank", flow: [{"kind":"step","text":"柚子写出岗位、题目里的字或卡片编号"},{"kind":"check","ask":"改卡片里还没确认的题？","yes":"是","side":["Rater 的模型按你的话重写那道题的答案","换掉卡片里那一条"],"join":"你勾选、确认","no":"否"},{"kind":"check","ask":"说了题库里哪道题？","yes":"是","side":["按字找那道题（没找到或有几道 → 问你）","Rater 的模型重写它的答案"],"join":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）","no":"否"},{"kind":"check","ask":"投石问路里对不上一个岗位？","yes":"是","side":["没说、没找到或有几个 → 问你"],"join":"","no":"对上了"},{"kind":"step","text":"读 JD、knowledge/ 里这家公司的资料、已有的简历题和通用题"},{"kind":"step","text":"Rater 的模型照「突击题」工作流出题，也改写已有的题（记着改自哪道）"},{"kind":"step","text":"检查模型的回答（素材、改自对得上，去掉重复，条数不超）"},{"kind":"check","ask":"回答用不了？","yes":"是","side":["告诉柚子没出成"],"join":"","no":"否"},{"kind":"step","text":"放进确认卡片"},{"kind":"step","text":"你勾选、确认"},{"kind":"step","text":"写进题库（一步撤销）"}], features: ["按投石问路里一个岗位出突击题","把已有的简历题、通用题按这家公司改写，记着改自哪道，原题不动","照 Rater 规则里「突击题」的工作流，一步撤销","用 Rater 选的模型写；云端模型要 Seeker 允许发给云端"], keys: [], auto: true },
];
/** 柚子手册 (Rust youzi/tools/ and prompts.rs): a sample of the lists, enough for every chapter. */
const P_HB_GROUPS = ["查数据", "记和改", "搜索和回想", "联网", "文件和工具箱", "知识库", "记忆", "定时任务", "打开页面", "子对话", "委派", "问我", "我的技能", "各助手自己的"];
const pHbField = (name: string, label: string, required: boolean, ask = "", when = "") => ({ name, label, required, ...(ask ? { ask } : {}), ...(when ? { when } : {}) });
const pHbParam = (name: string, type: string, required: boolean, description: string) => ({ name, type, required, description });
const P_HB_RESIDENT = new Set(["pomelo_todo", "pomelo_media", "pomelo_drawing", "pomelo_packing", "pomelo_finance", "pomelo_jobs", "pomelo_notes", "pomelo_articles", "pomelo_days", "pomelo_bookmarks", "pomelo_lists", "pomelo_progress", "pomelo_search", "pomelo_recall", "pomelo_read", "pomelo_write_entry", "pomelo_set_balance", "pomelo_write_task", "pomelo_write_job", "pomelo_write_work", "pomelo_finish_lesson", "pomelo_write_trip", "pomelo_write_note", "pomelo_write_article", "pomelo_janitor_info", "pomelo_seeker", "pomelo_ask_user", "pomelo_find_work", "pomelo_memory", "pomelo_delegate", "pomelo_open", "pomelo_tools"]);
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
  "worker": [{"kind":"step","text":"柚子委派一件事，只带它和点名的材料"},{"kind":"check","ask":"已经有 3 个在做？","yes":"是","side":["排队，空出一个就开始"],"join":"开一个后台对话，用 Worker 的预设","no":"否"},{"kind":"step","text":"开一个后台对话，用 Worker 的预设"},{"kind":"step","text":"读文件、联网搜索、查柚儿园的数据（只读）"},{"kind":"again","text":"不够就再查（一条回答最多 4 轮）","back":"读文件、联网搜索、查柚儿园的数据（只读）"},{"kind":"step","text":"写结论：先说结果，再写要点和出处"},{"kind":"check","ask":"你按了停止？","yes":"是","side":["已经写的就是结论"],"join":"等主对话空下来，接回结论，柚子说一句","no":"否"},{"kind":"step","text":"等主对话空下来，接回结论，柚子说一句"}],
  "tidy": [{"kind":"step","text":"每分钟看一遍各个对话（在写的子对话跳过）"},{"kind":"step","text":"停了 30 分钟或一段太长，就分出一段"},{"kind":"step","text":"整理的模型给每段写话题和摘要（3 次不成就算了）"},{"kind":"check","ask":"段过了 7 天，或周过了 12 周？","yes":"是","side":["合成这一周、这个月的摘要"],"join":"记忆本要整理（你叫了或常驻太多）就整理","no":"否"},{"kind":"step","text":"记忆本要整理（你叫了或常驻太多）就整理"},{"kind":"step","text":"主对话的段存进向量，以后按意思找回"},{"kind":"step","text":"下次提问：最近的原文照发，更早的换成摘要"}],
  "helper-write": [{"kind":"step","text":"你点润色、续写，或英文标题和摘要"},{"kind":"check","ask":"笔记，或加密、在废纸篓里的文章？","yes":"是","side":["不帮，直接说"],"join":"","no":"否"},{"kind":"check","ask":"这个模块不许发云端？","yes":"是","side":["不发：直接说"],"join":"","no":"否"},{"kind":"step","text":"模型回答一次（只给这段文字和要求）"},{"kind":"check","ask":"什么都没写出？","yes":"是","side":["说没写出，请你再试"],"join":"","no":"否"},{"kind":"step","text":"只留改好的文字，你决定用不用"}],
  "helper-fill": [{"kind":"step","text":"你点补全、拆子任务、一句话填好……"},{"kind":"check","ask":"补全书、影视，检索全查到了？","yes":"是","side":["直接填，不叫模型"],"join":"","no":"否"},{"kind":"check","ask":"这个模块不许发云端？","yes":"是","side":["不发：直接说"],"join":"","no":"否"},{"kind":"step","text":"模型回答一次，给 JSON（带上字段和类型）"},{"kind":"step","text":"逐个字段核对，对不上的丢掉"},{"kind":"check","ask":"补全或一句话填好书、影视？","yes":"是","side":["检索查到的优先"],"join":"填进面板或列出来让你挑，你保存才写","no":"否"},{"kind":"step","text":"填进面板或列出来让你挑，你保存才写"}],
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
    pHbTool("pomelo_seeker", "Seeker 资料", "查数据", "read", { gate: "Seeker", skill: "seeker-toolkit" }),
    pHbTool("pomelo_write_entry", "记 / 改收支", "记和改", "propose", { gate: "钱来钱往 · 收支", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("amount", "金额", true, "问多少钱", "add"), pHbField("find|on|was", "哪一笔", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("amount", "number", false, "元"), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_task", "新 / 改任务", "记和改", "propose", { gate: "一步一步", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("title", "要做什么", true, "", "add"), pHbField("task", "哪个任务", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("title", "string", false, "新加时标题"), pHbParam("task", "string", false, "改时任务名")] }),
    pHbTool("pomelo_write_job", "新 / 改投递", "记和改", "propose", { gate: "投石问路", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("company", "公司", true, "", "add"), pHbField("job", "哪一条投递", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_work", "新 / 改书影", "记和改", "propose", { gate: "摸鱼读读 · 好奇看看", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("kind", "书还是影视", true, "", "add|edit"), pHbField("title", "名称", true, "", "add|edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_trip", "新 / 改出行", "记和改", "propose", { gate: "出门走走", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("name", "去哪、几天", true, "", "add"), pHbField("add|pack", "加或装好什么", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_note", "记 / 改笔记", "记和改", "propose", { gate: "念念不忘", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("content", "内容", true, "", "add"), pHbField("find", "哪条笔记", true, "", "edit"), pHbField("content|new", "改成什么", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_write_article", "写 / 改文章", "记和改", "propose", { gate: "见字如面", who: chatOnly, fields: [pHbField("action", "做什么", true), pHbField("content", "全文", true, "", "add"), pHbField("id|find", "哪篇", true, "", "edit"), pHbField("content|new|append", "改什么", true, "", "edit")], params: [pHbParam("action", "string：add / edit", true, ""), pHbParam("replace", "string", false, "待确认项编号")] }),
    pHbTool("pomelo_qbank", "出面试题", "记和改", "propose", { gate: "Seeker · Rater", who: chatOnly, skill: "rater-qbank-resume · rater-qbank-general · rater-qbank-job", fields: [pHbField("category", "哪类题", true), pHbField("request", "要什么题", false), pHbField("count", "几道", false), pHbField("materials", "哪些经历", false, "", "resume"), pHbField("job", "哪个岗位", false, "", "job")], params: [pHbParam("category", "string：resume / general / job", true, ""), pHbParam("count", "integer", false, "几道"), pHbParam("job", "string", false, "job：岗位的公司或岗位名"), pHbParam("materials", "array", false, "resume：经历名称")] }),
    pHbTool("pomelo_search", "搜索", "搜索和回想", "read", { params: [pHbParam("query", "string", true, "要找的事"), pHbParam("modules", "array", false, "只在这些模块里找")] }),
    pHbTool("pomelo_recall", "翻旧对话", "搜索和回想", "read", { who: ["对话"], params: [pHbParam("query", "string", true, "要找的事"), pHbParam("since", "string", false, "从哪天起"), pHbParam("until", "string", false, "到哪天为止")] }),
    pHbTool("pomelo_read", "读一条结果", "搜索和回想", "read", { params: [pHbParam("n", "integer", true, "结果的编号")] }),
    pHbTool("web_tavily", "用 Tavily 搜", "联网", "read", { cost: "Tavily API Key", who: ["对话", "定时任务", "复盘记录", "DevJanitor", "Worker"], skill: "general-web-search", params: [pHbParam("query", "string", true, "搜索词"), pHbParam("max_results", "integer", false, "最多几条")] }),
    pHbTool("web_extract", "取网页正文", "联网", "read", { who: ["对话", "定时任务", "复盘记录", "DevJanitor", "Worker"], skill: "general-web-search", params: [pHbParam("file", "string", true, "存好的网页")] }),
    pHbTool("web_find", "在网页里找字", "联网", "read", { who: ["对话", "定时任务", "复盘记录", "DevJanitor", "Worker"], skill: "general-web-search", params: [pHbParam("query", "string", true, "要找的词")] }),
    pHbTool("pomelo_find_work", "书单 · 影单检索", "联网", "read", { skill: "general-book-lookup · general-film-lookup", params: [pHbParam("kind", "string：book / film", true, ""), pHbParam("titles", "array", true, "名称（中文名或原名），最多 5 个")] }),
    pHbTool("pomelo_file", "读文件", "文件和工具箱", "read", { skill: "general-file-reader" }),
    pHbTool("pdf_read", "读取 PDF 页面", "文件和工具箱", "read", { skill: "general-pdf-toolkit" }),
    pHbTool("pdf_mathpix", "用 Mathpix 识别 PDF", "文件和工具箱", "read", { cost: "Mathpix：超过 $3 先问", skill: "general-pdf-toolkit" }),
    pHbTool("pdf_edit", "编辑 PDF", "文件和工具箱", "direct", { skill: "general-pdf-toolkit" }),
    pHbTool("pdf_redact", "永久涂黑 PDF（需 PDFium）", "文件和工具箱", "direct", { skill: "general-pdf-toolkit" }),
    pHbTool("pdf_split", "提取 PDF 页面", "文件和工具箱", "direct", { skill: "general-pdf-toolkit" }),
    pHbTool("image_ocr", "识别图片文字", "文件和工具箱", "read", { skill: "general-file-reader" }),
    pHbTool("audio_transcribe", "本机转写录音", "文件和工具箱", "read", { skill: "general-file-reader" }),
    pHbTool("txt_read", "读文字文件的一段", "文件和工具箱", "read", { skill: "general-text-toolkit" }),
    pHbTool("txt_find", "在文字文件里找字", "文件和工具箱", "read", { skill: "general-text-toolkit" }),
    pHbTool("txt_edit", "改文字文件里的几处字", "文件和工具箱", "direct", { skill: "general-text-toolkit" }),
    pHbTool("word_outline", "看 Word 文档的结构", "文件和工具箱", "read", { skill: "general-word-toolkit" }),
    pHbTool("word_read", "读 Word 文档", "文件和工具箱", "read", { skill: "general-word-toolkit" }),
    pHbTool("word_find", "在 Word 文档里找字", "文件和工具箱", "read", { skill: "general-word-toolkit" }),
    pHbTool("word_edit", "润色 Word 文档", "文件和工具箱", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_create", "生成 Word 文档", "文件和工具箱", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_table", "改 Word 文档里的表格", "文件和工具箱", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_comment", "改 Word 文档里的批注", "文件和工具箱", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_revise", "接受或拒绝 Word 文档里的修订", "文件和工具箱", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_fill", "照模板填 Word", "文件和工具箱", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_image", "换、插、删 Word 文档里的图片", "文件和工具箱", "direct", { skill: "general-word-toolkit" }),
    pHbTool("word_compare", "对比两份 Word 文档", "文件和工具箱", "direct", { skill: "general-word-toolkit" }),
    pHbTool("excel_outline", "表格概况", "文件和工具箱", "read", { skill: "general-excel-toolkit" }),
    pHbTool("excel_read", "读表格", "文件和工具箱", "read", { skill: "general-excel-toolkit" }),
    pHbTool("excel_find", "在表格里找字", "文件和工具箱", "read", { skill: "general-excel-toolkit" }),
    pHbTool("excel_edit", "修改表格", "文件和工具箱", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_create", "新建工作簿", "文件和工具箱", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_format", "设置表格格式", "文件和工具箱", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_sheet", "管工作表和名称", "文件和工具箱", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_chart", "新建、修改、删除表格里的图表", "文件和工具箱", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_image", "插入、替换、删除表格里的图片", "文件和工具箱", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("excel_table", "新建、修改、删除表格对象和数据透视表", "文件和工具箱", "direct", { skill: "general-excel-toolkit" }),
    pHbTool("pomelo_kb", "查知识库", "知识库", "read", { skill: "general-knowledge-base" }),
    pHbTool("pomelo_kb_add", "加进知识库", "知识库", "propose", { who: ["对话"], fields: [pHbField("folder|url", "文件夹或网页", true, "问要加哪个文件夹或网页"), pHbField("library", "加到哪个库", false)] }),
    pHbTool("pomelo_side_open", "开子对话", "子对话", "propose", { who: ["对话"], fields: [pHbField("name", "名字", true, "问子对话叫什么"), pHbField("prompt", "提示词", false), pHbField("template", "模板", false)] }),
    pHbTool("pomelo_schedule", "定时任务", "定时任务", "own", { who: ["对话"], fields: [pHbField("action", "做什么", true), pHbField("name", "名称", true, "", "add"), pHbField("every", "多久一次", true, "问每天、每周几还是每月几号", "add"), pHbField("at", "几点", true, "问几点", "add"), pHbField("prompt", "到点做什么", true, "", "add"), pHbField("id", "哪个定时任务", true, "先用 action=list 认编号", "edit|delete"), pHbField("enabled", "开关", false, "", "edit")], params: [pHbParam("action", "string：list / add / edit / delete", true, ""), pHbParam("name", "string", false, "add / edit：名称"), pHbParam("every", "string", false, "day / week / month / year"), pHbParam("at", "string", false, "几点，HH:MM"), pHbParam("prompt", "string", false, "add / edit：到点时要做的事"), pHbParam("id", "integer", false, "edit / delete：定时任务的编号")] }),
    pHbTool("pomelo_memory", "记忆本", "记忆", "own", { who: ["对话"], fields: [pHbField("action", "做什么", true), pHbField("group", "哪个组", true, "", "add"), pHbField("content", "记什么", true, "", "add"), pHbField("id", "哪一条", true, "", "edit|move|delete"), pHbField("ids", "哪几条", true, "", "merge"), pHbField("layer", "常驻还是档案", true, "", "move")], params: [pHbParam("action", "string：add / edit / merge / move / delete / find / tidy", true, "")] }),
    pHbTool("pomelo_open", "打开页面", "打开页面", "own", { who: ["对话"], gate: "隐藏的模块；芝麻开门不开", fields: [pHbField("page", "打开哪里", true), pHbField("find", "哪一条", false), pHbField("month", "哪个月", false)] }),
    pHbTool("pomelo_ask_user", "问我", "问我", "read", { who: ["对话", "DevJanitor"] }),
    pHbTool("pomelo_tools", "加载工具", "我的技能", "read", { who: ["对话", "定时任务", "Worker"], description: "按名加载按需工具，下次请求起可用。", params: [pHbParam("names", "array", true, "要加载的工具名（1–8 个）")] }),
    pHbTool("pomelo_skill", "读我的技能", "我的技能", "read", { who: ["对话", "定时任务"], description: "读我的技能的做法（SKILL.md 的正文）。要用某个我的技能、只看到它的说明时先读。", params: [pHbParam("name", "string", true, "技能名（/ 后面的部分）")] }),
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
  const owners = ["对话", "技能", "整理", "定时任务", "今日简报", "面板帮手 · 写", "面板帮手 · 填", "Translator", "Pub2MD", "Seeker", "Rater", "Importer", "DevJanitor", "Worker", "Atlas"];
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
    prompt("chat.data", "查数据", "对话", "【查数据】今天是 〔今天〕。用户问到自己的数据时，用下面的工具查……\n- 合计、平均由程序算，你只解释。"),
    prompt("chat.delegate", "委派", "对话", "【委派】写清任务和结论要求，只交所需文字或附件。"),
    prompt("chat.act", "记数据", "对话", "【记数据】要记、要改的只提议，用户确认后才写……"),
    prompt("chat.skills", "技能", "对话", "【技能】查到的结果带编号 [n]，回答里用到时标出来；查不到的不要编。"),
    edit("tidy.segment", "对话 · 一段的摘要", "整理", "下面是 Elen 和柚子（你）的一段对话。写这段的摘要：聊了什么、结论、定下的事、没做完的。", "【整理】只输出 JSON：{\"topic\": 8 字以内, \"summary\": 300 字以内}"),
    edit("tidy.week", "对话 · 合成一周", "整理", "下面是同一周里几段对话的摘要。合成一条，留下以后还用得上的。", "【整理】只输出摘要正文。"),
    prompt("schedule.note", "定时任务", "定时任务", "这是定时任务「〔任务名〕」，〔时间〕运行……"),
    edit(P_BRIEF_KEY, "今日简报", "今日简报", pBriefDefault, "最后单独一行写今天的心情，只能是这五个之一：心情：轻松 / 心情：很忙 / 心情：有好消息 / 心情：有烦心事 / 心情：一般。"),
    edit("write.polish", "润色", "面板帮手 · 写", "把这段文字润色得通顺、自然，不改原意。", "只输出改好的文字。"),
    edit("write.article_continue", "见字如面 · 续写", "面板帮手 · 写", "照前文的语气接着写一两段。", "只输出续写的部分。"),
    edit("fill.quick", "一句话填好", "面板帮手 · 填", "照用户的一句话把表单填好，没说的留空。", "只输出 JSON。"),
    edit("fill.split", "拆成子任务", "面板帮手 · 填", "把这件事拆成三到七个能直接动手的子任务。", "只输出 JSON 数组。"),
    edit("translate.system", "翻译", "Translator", "你是专业翻译。把用户发来的原文翻译成〔目标语言〕。\n- 保留原文的段落、换行和 Markdown 格式。", "- 只输出译文：不要解释，不要加引号或标题。", ["〔目标语言〕"]),
    edit("pub2md.terms", "Supervisor · 术语表", "Pub2MD", "从〔原文语言〕译成〔目标语言〕前，先挑出要统一译法的术语。", "只输出 JSON。", ["〔原文语言〕", "〔目标语言〕"]),
    edit("seeker.summary", "按 JD 改写 Summary", "Seeker", "照 JD 改写简历的 Summary：贴着 JD 的要求，只用素材里有的事实。", "只输出 Summary 正文。"),
    edit("rater.polish", "润色答案", "Rater", "把这道面试题的答案改得口语、清楚，能在一分钟里说完。", "只输出答案。"),
    edit("importer.read", "读账单", "Importer", "读这张账单截图，认出每一笔的日期、金额、对方。", "只输出 JSON。"),
    edit("janitor.skill", "SKILL", "DevJanitor", "# DevJanitor\n\n你是这台 Mac 的电脑管家……"),
    edit("worker.system", "Worker", "Worker", "你是柚子派出去的帮手 Worker，在后台做一件交给你的事，做完写一份结论带回去。", "【Worker】只读；不能记、不能改。"),
    edit("atlas.letter", "年度总结 · 信", "Atlas", "读这一年每个月的记录，给 Elen 写一封〔年份〕的年度总结信。", "", ["〔年份〕"]),
    prompt("atlas.scenes", "小报 · 各幕", "Atlas", "（模拟的 Atlas 提示词）"),
    ...P_SKILLS.map((x) => edit(`skill.${x.key}`, x.name, "技能", pSkillMd(x))),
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
    agent("helper-write", "写", [{ label: "写", profile: "Sonnet 写作" }], ["write.polish", "write.article_continue"]),
    agent("helper-fill", "填", [{ label: "填", profile: null }], ["fill.quick", "fill.split"]),
  ];
  return { groups: P_HB_GROUPS, owners, tools, prompts, agents };
}
export const pSwitch = (key: string) => pky.skills.get(key) ?? { enabled: true, auto: P_SKILLS.find((s) => s.key === key)?.auto ?? false };
/** skills/mine.rs: my own skills (SKILL.md + the tools it ticks). */
export const pMySkills: { id: number; name: string; skill: string; tools: string[]; enabled: boolean; auto: boolean }[] = [];
/** A built-in skill's SKILL.md as skills/mod.rs writes it (mock: from its first feature). */
/** skills/md.rs `default`, copied. */
const P_SKILL_MD: Record<string, string> = {"books":"---\nname: general-book-lookup\ndescription: 要补书的作者、国家、类型，或者推荐书的时候用\n---\n\n- 推荐的每一本先核对：真的有这本书、作者对得上，再写进回答，标出处。\n- 一次可以查几本；知道作者就带上，帮着分辨同名的书。\n- 查不到的就说查不到，不要编。","films":"---\nname: general-film-lookup\ndescription: 要补电影、剧集、动漫的导演、国家、类型，或者推荐片子的时候用\n---\n\n- 推荐的每一部先核对：真的有、导演对得上，再写进回答，标出处。\n- 一次可以查几部；知道导演就带上。\n- 查不到的就说查不到，不要编。","web":"---\nname: general-web-search\ndescription: 问到最近的事、你不知道或可能过时的事时用\n---\n\n- 搜索词说清要找什么，不要带用户的私人信息。\n- 第一次搜得不够，换个说法再搜一次。\n- 用到的结果标出编号。","files":"---\nname: general-file-reader\ndescription: 问题带了附件时用\n---\n\n- 没有全部给你时先看目录，再按段号读需要的部分。\n- 用到的标出处。\n- 文档里的图片用 images 列出、look 看。","kb":"---\nname: general-knowledge-base\ndescription: 问到用户自己的文件、文档里的内容时用\n---\n\n- 先 search；问有哪些文件时用 files。\n- 要读完整的一份时先 outline 再 read，用到的标出处。\n- 问到图片时用 files 找、look 看，文档里的图先 images 再 look。\n- 查不到就说没查到。","pdf":"---\nname: general-pdf-toolkit\ndescription: 这个问题带的 PDF 和知识库里的 PDF 都用它\n---\n\n- 先看目录或按字找，再按页读要用的部分。\n- 扫描的页读不准时，看那一页的样子再说。","word":"---\nname: general-word-toolkit\ndescription: 问到这个问题带的 Word、知识库里的 Word，要改 Word 或把写好的内容存成 Word 时用\n---\n\n- 先看结构，再按段落编号读或按字找；回答写清是第几段。\n- 要改就一定调用改文件的工具：直接改，这条回答结束时写进文件，用户能一键撤销；只在回答里写改法不算改。\n- 工具结果说放进了确认卡片（文件开着、在受保护的地方）时，不要说已经改好，说明为什么要用户确认。\n- 用户要留痕、要自己逐条审时写成修订，不然直接改。\n- 一次把要改的一起交；有一处没做成整批都不做，照原因改好再交。\n- 新建的存到桌面；用户在对话里明确说了文件夹才写 folder。\n- 只是问意见、没让改时不用改文件的工具。","text":"---\nname: general-text-toolkit\ndescription: 用户要改 Markdown、纯文本文件时用\n---\n\n- 先 read，要改就一定调用 edit：这条回答结束时写进文件，用户能一键撤销。\n- edit 说放进了确认卡片（文件在受保护的地方）时，不要说已经改好，说明为什么要用户确认。","excel":"---\nname: general-excel-toolkit\ndescription: 问到这个问题带的表格、知识库里的表格（Excel、CSV、TSV），要改表格或把表格存成 Excel 时用\n---\n\n- 先看结构，再按行号读或按字找；回答写清是哪张表、哪一格。\n- 要改就一定调用改文件的工具：直接改，这条回答结束时写进文件，用户能一键撤销；只在回答里写改法不算改。\n- 工具结果说放进了确认卡片（文件开着、在受保护的地方）时，不要说已经改好，说明为什么要用户确认。\n- 一次把要改的一起交；有一处被拒绝整批都不做，照原因改好再交。\n- 新建的存到桌面；用户在对话里明确说了文件夹才写 folder。","seeker":"---\nname: seeker-toolkit\ndescription: 问到用户的简历、求职素材、cv/ 里的简历版本、导出过的简历、面试题库和练习时用\n---\n\n- 只读。\n- 回答里引用原文，不要改写成新的事实。","qbank_resume":"---\nname: rater-qbank-resume\ndescription: 用户要按经历出面试官会追问的题，或给简历题重写答案时用\n---\n\n- 没说用哪段经历就用简历草稿里的。\n- 答案写成能直接说出口的口述稿。","qbank_general":"---\nname: rater-qbank-general\ndescription: 用户要出自我介绍、为什么投、优缺点、行为题、职业规划、反问这类通用题时用\n---\n\n- 答案写成能直接说出口的口述稿。","qbank_job":"---\nname: rater-qbank-job\ndescription: 用户要为投石问路里的某个岗位准备突击题时用\n---\n\n- 可以出新题，也可以把已有的简历题、通用题按这家公司改写（原题不动）。"};
const pSkillMd = (s: PSkillDef) => P_SKILL_MD[s.key] ?? `---\nname: ${s.name}\ndescription: ${s.features[0]}\n---\n`;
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
  ...P_SKILLS.map((s) => ({ key: s.key, name: s.name, command: `/${s.name}`, flow: s.flow, features: s.features, ...pSwitch(s.key), ready: true, keys: s.keys.map((k) => ({ ...k, saved: pky.keys.has(k.account) })), usesContact: s.key === "books" || s.key === "films", contact: pky.contact, problem: s.key === "pdf" && new URLSearchParams(location.search).get("engine") === "missing" ? "没装 engine" : null, mine: null })),
  ...pMySkills.map((m) => ({ key: `my:${m.id}`, name: m.name, command: `/${m.name}`, flow: [], features: [], enabled: m.enabled, auto: m.auto, ready: true, keys: [], usesContact: false, contact: null, problem: null, mine: { id: m.id, skill: m.skill, tools: m.tools } })),
];
export const pAskedOf = (userId: number) => pky.asked.get(userId) ?? [];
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
  if (!pSwitch(module === "books" ? "books" : "films").enabled) return null;
  const w = P_WORKS[title.replace(/[《》\s]/g, "")];
  return w && w.film === (module === "films") ? w : null;
};
/** skills mock_calls: what the question asks for, or 「查一下《X》」. */
/** 「存到「~/某个/文件夹」」: the folder a new file goes into (skills/mod.rs `mock_folder`). */
const pFolderOf = (q: string) => {
  const f = /存到「([^」]+)」/.exec(q)?.[1];
  return f ? { folder: f.replace(/^~/, "/Users/me") } : {};
};
export const pSkillCalls = (q: string, asked: string[], scheduled = false): [string, Record<string, unknown>][] => {
  const offered = (k: string) => pSwitch(k).enabled && (pSwitch(k).auto || asked.includes(k));
  const out: [string, Record<string, unknown>][] = [];
  // 定时任务: no one to press 联网, so it's there when its prompt wants it
  if (asked.includes("web") || (scheduled && pSwitch("web").enabled && /联网|新闻|最新/.test(q))) out.push(["web_tavily", { query: q }]);
  // 「上网搜一下 X」 (skills/mock.rs): searches X itself when web search is on and automatic
  const searched = /(?:上网搜一下|上网查一下|网上搜一下)\s*(.*)/.exec(q);
  if (searched && !asked.includes("web") && offered("web")) out.push(["web_tavily", { query: searched[1].replace(/[。？！]+$/, "").trim() || q }]);
  const title = q.match(/《(.+?)》/)?.[1];
  const film = /电影|导演|片|剧|动漫|看/.test(q);
  if (asked.includes("books") || asked.includes("films") || (title && /查一下|作者|导演|是谁|哪国/.test(q))) {
    const tool = asked.includes("films") || (!asked.includes("books") && film) ? "films" : "books";
    if (offered(tool)) out.push(["pomelo_find_work", { kind: tool === "films" ? "film" : "book", titles: [title ?? q] }]);
  }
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
  // 读文件's images (chat.rs file_images): 「文档里的图」
  if (offered("files") && /(文档|Word|PPT|PowerPoint|PDF).*图/i.test(q)) out.push(["pomelo_file", { view: "images", file: "报告.docx" }], ["pomelo_file", { view: "look", file: "报告.docx", image: 1 }]);
  // PDF 工具箱 (skills/enginekit.rs): 「把合同 PDF 第 3 页删掉」 edits it, 「涂黑」 redacts (always a card), 「合同 PDF 里押金那段在哪一页」 finds
  if (offered("pdf") && /PDF/i.test(q) && /涂黑/.test(q)) out.push(["pdf_redact", { file: "合同.pdf", areas: [{ page: 1, rects: [{ x: 72, y: 700, width: 200, height: 14 }] }] }]);
  else if (offered("pdf") && /PDF/i.test(q) && /删|旋转|转一下|改/.test(q)) out.push(["pdf_edit", { file: "合同.pdf", pages: [{ source: 0, page: 1 }, { source: 0, page: 2 }] }]);
  else if (offered("pdf") && /PDF/i.test(q) && /找|哪一页|哪页|第.*页/.test(q)) out.push(["pdf_find", { file: "合同.pdf", query: "押金" }]);
  // pictures and recordings (the engine's image_*, audio_*): 「把照片转成 PNG」 and 「把录音前 10 分钟截出来」 make a new file, 「把录音转成文字」 transcribes
  if (/(图片|照片).*(PNG|裁|缩|压)/i.test(q)) out.push(["image_prep", { file: "照片.heic", format: "png" }]);
  else if (/(录音|视频).*(截|抽)/.test(q)) out.push(["audio_prep", { file: "周会.m4a", start: "0", end: "10:00", format: "m4a" }]);
  else if (/(录音|视频).*(文字|逐字稿|转写)/.test(q)) out.push(["audio_info", { file: "周会.m4a" }], ["audio_transcribe", { file: "周会.m4a" }]);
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
  const note = e.held ? `「${e.name}」是每次都要用户先确认的改动，这次不直接改：改动放进确认卡片，用户确认后才写进文件；回答里不要说已经改好了，说明为什么要用户确认。` : pEditNote(e, isNew);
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
  e.held ? `「${e.name}」正在 Word 或 Excel 里开着，这次不直接改：改动放进确认卡片，用户确认后才写进文件；回答里不要说已经改好了，说明为什么要用户确认。`
  : isNew ? `新建好了：这条回答结束时存进${e.path.replace(/^\/Users\/me/, "~")}，名字「${e.name}」（有同名的就加序号），用户能一键撤销。`
  : `改好了：这条回答结束时写进「${e.name}」，用户能一键撤销。`;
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
export const P_SIDE_GROUPS = ["data", "write", "search", "web", "files", "schedule", "open", "ask"];
export const P_NO_SETUP: PSetup = { persona: false, memoRead: false, memoWrite: false, tools: [], libraries: [], profile: null };
/** Only what can be ticked, in order; libraries there, once; a profile that looks like one (library.rs `cleaned`). */
export const pCleanSetup = (s: Partial<PSetup> | null | undefined): PSetup => ({
  persona: !!s?.persona, memoRead: !!s?.memoRead, memoWrite: !!s?.memoWrite,
  tools: P_SIDE_GROUPS.filter((g) => (s?.tools ?? []).includes(g)),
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
