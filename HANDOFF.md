# 交接

每轮开发收尾时更新（规则见 `CLAUDE.md`「工作方式」）。不是日志，也不是计划：只写接手的人要知道的现状、没做完的、等站主做的、要留意的。做完的删掉，做过什么看 `docs/roadmap.md`「已完成的版本」和 Git。

## 现在（2026-12-05）

- **2.0.0 做完了（P1～P9），12-05 装了正式版**。做了什么、验收结果见 `docs/roadmap.md`「已完成的版本」，做法见 `architecture.md`「主对话和几种会话」「委派」「工具清单」「提示词清单」「柚子手册」「插件库」。
  - **P9 只读 MCP**：`src-tauri/src/mcp.rs`（JSON-RPC over stdio：initialize、ping、tools/list、tools/call；只读打开 `pomelo.db` / `youzi.db` / `search.db`，库比这版旧就不读、等 Pomelo 升级）、可执行文件 `src/bin/pomelo-mcp.rs`（Tauri 把 `src/bin` 的都打进 `Contents/MacOS` 并签名，`Cargo.toml` 写了 `default-run = "pomelo"`）、工具来自 `tools/mod.rs` 的 `Scene::Mcp` / `for_mcp`（各模块的只读查看、自建模块、`pomelo_search` 只按字搜、`pomelo_read`）。开关是 `youzi.db` 偏好 `mcp.enabled`（设置，不进撤销），最近 200 次记在数据目录的 `mcp.log`（一行一个 JSON）。手册「MCP」（`handbook/Mcp.tsx`）：开关、登记命令（复制）、能读的模块、最近。测试：`mcp/tests.rs` 和 `tests/mcp.rs`（真起 `pomelo-mcp`）。
  - 我定的：只给发给云端的模块（芝麻开门、隐藏的、不发给云端的都不给），不给 DevJanitor、Seeker；搜索只按字（不起向量服务）；开关放在手册「MCP」、默认关；`skills::instructions` 只在测试里用，改成 `#[cfg(test)]`。
  - **P9 正式版验收**（12-05，你同意在正式数据里跑、跑完清掉）：真模型 Flash Max 验了我的技能、开子对话、委派 Translator 和 DevJanitor（细节见 roadmap）；验完把 `youzi.db` 里这次加的对话、会话、run、卡片、委派、会话段、我的技能 week-review、MCP 开关和 `mcp.log` 删掉，手册上次停的页、两个设置的时间戳还原，逐表对比和验之前的拷贝一致；只留了账单里 18 行（¥0.16，真花了的）。
  - **P8 手册能改、我的技能**：`prompts.rs` 的 `edit` 条目（说明部分能改，格式和工具规矩留在代码里；调用处经 `prompts::part` / `part_of` 读；占位 `〔…〕` 登记成 slots）、命令 `youzi_prompt_save` / `youzi_prompt_keep`、界面 `handbook/PromptEdit.tsx`（恢复默认、内置升级的逐行对比）；内置技能的 SKILL.md 在 `skills/md.rs`（提示词 `skill.<键>`），「技能」那段系统消息从它来（工具快照全部重写过，只变了这段）；我的技能 `skills/mine.rs`（`my_skills`、工具 `pomelo_skill`、`tools::offer` 里 `mine_in_use`）；看全文 `youzi_whole(target)`（主对话、子对话、子代理）；手册「每处的预设」`handbook/Places.tsx`（复用各页的 hook，「预设」里的「用途 · 整理」删了）；速记小窗的「提示词」`capture/CapturePrompts.tsx`。`youzi.db` 53（`prompt_overrides.base`、`my_skills`；今日简报的提示词、DevJanitor 的 SKILL 从偏好搬进来）、数据文件格式 48（`prompts`、`mySkills`）。手册里流程图都照代码对过、改短（帮手的「本地还是云端？」、Atlas 的），子代理的卡片在 2xl 以下一列、流程图占满整宽不再横着滚。
  - 我定的：对话的底线、工具规矩、定时任务那几段锁着；DevJanitor 的开头、Atlas 的各幕和自建模块那两段、日历的填表、Seeker 的角色和任务（跟语言、格式和 JSON 绑着）也锁着，Seeker 只开放工作原则；「整理较早的对话」「分段阅读」两段归到「对话」（它们用对话自己的模型，不用整理的预设）；今日简报的心情那行拆到程序里（改过简报提示词的那份会出点，内容照用）；我的技能的 name 只能用字母、数字、- 和 _，和内置的也不重名，最多勾 30 个、只能勾对话能用的工具；子对话没勾那组也给我的技能勾的工具；复盘记录、DevJanitor、Worker 不用我的技能；每处的预设不列子对话（各自配）和定时任务（改模型要整张表存一次）；看全文的子代理是它每段提示词照真发出去的拼好；速记小窗的提示词「新建」直接建一条「新模板」打开。你定的（ASK）：能改的是子代理和帮手的说明部分；今日简报、DevJanitor 的提示词统一在手册改，页面上只读留「改」（Translator 的「另外」照旧在它页上）；我的技能用在对话和定时任务；小窗点一条是复制、小窗不动。
  - **P7 委派、Worker**：`youzi/delegate.rs`（工具 `pomelo_delegate`、最多 3 个同时做、`deliver` 接回主对话）、`youzi.db` 52（`delegations`）、委派卡 `Delegations.tsx`（挂在回复下面，DevJanitor 的卡片接在它下面）。Worker、DevJanitor 跑在 work 会话里；Worker 是 `tools/` 的 `Scene::Worker`（快照 `worker.txt`），预设在偏好 `assistant.worker`（手册「子代理」里选）。Pub2MD 多了 `enqueue`、`watch`、`stop_doc` 给委派用。手册「子代理」每项多了流程图（`handbook.rs`），大柚子委派后摆 `send`。
  - 我定的：委派是「自己做」那类工具，只给主对话，材料只能是写出来的文字和这一问带的附件；Worker 不给花钱的引擎工具、工具箱只给列文件和读；接回主对话一次一件，主对话在写或有排着的话就等写完；结论超过 3000 字截断（全文在卡上）；退出 App 时没做完的标停了、不再接回来；交给 Pub2MD 的附件先复制到临时文件夹（没做完的留着，它页面上「继续」要读），输出照它设置的文件夹；Worker 的图标是足迹、用主色。你定的（ASK）：存 `youzi.db` 新表；委派卡挂在委派的那条回复下面；Worker 的预设在手册「子代理」里选；Pub2MD 只靠它自己的花钱规矩，不先出问我。
  - ui-lint 全量跑时钱来钱往、Seeker 那 5 个状态没走到，是脚本旧了（a00a101 修好）：直接开 `/finance` 停在模块上次的页、上一个状态开着的面板挡住下一个按钮、收支表藏在导入页下面、Seeker 抽屉按钮改名「助手」且只在窄窗口有。
  - **P6 子对话的配置、模板、Inbox**：子对话的配置在 `library.rs` 的 `Setup`（三个开关、工具组、库、预设），界面共用 `SideSetup.tsx`；主对话的「开子对话」卡片在 `act/side.rs`（工具 `talk_side_open`，卡片那条带 `side`，确认前能 `youzi_card_side_edit`）；定时任务「写到」一个子对话（`schedules.target`，删了回主对话）；Inbox 是 `kb_libraries.fixed = 'inbox'`，附件副本是 `kb_sources.kind = 'file'`，发消息时 `knowledge::attach_to_inbox` 放进去。手册多了「子对话模板」（`handbook/SideTemplates.tsx`）、「提示词模板」（原来的管理弹窗，`handbook/PromptTemplates.tsx`），「管理」和附件库（`youzi_attachment_library`、`files::library`）删了。`youzi.db` 51、数据文件格式 47。
  - 我定的：Inbox 永远第一、不能拖，不放文件夹，「往知识库加」不往它里加；升级时开着知识库没选库的子对话选上全部库，关着的放掉选的；没整理过的子对话还用以前「压缩」的摘要；没勾查数据的子对话不带查数据的规矩；柚子开子对话没给提示词、名字又和某个模板一样就照模板；导入定时任务时原来写到的子对话照旧；子对话里的知识库在配置里选，输入框不再有知识库按钮；知识库只剩 Inbox 时去掉了那个大的「新建库」按钮（左上的「+」还在）；顶栏柚子的没看过的数也算子对话里的。你定的（ASK）：子对话顶上的预设菜单改它自己的；升级时以前的附件放进 Inbox，从 Inbox 删只是拿掉；临时对话的附件进 Inbox、也能查它；写到的子对话删了回主对话。
  - 顺手修了 P5 的一处：`memory::tidy_needed` 拿 UTC 日期比本地日期，早上 8 点前会以为今天整理过了。
  - **P5 记忆本**：`youzi/memory.rs`（把关、七个工具、整理、第一次见面）、`youzi.db` 50（`memo_groups` 六组、`memos`、`memo_history`、`memo_tidies`、`memo_uses`）、数据文件格式 46（`memoBook`）。手册多了「记忆本」一章（`Memo.tsx`），旧的记忆页、「使用记忆」开关、`/记住` 的确认卡片、设置里的总开关都删了；整理跟着 `tidy.rs` 的后台那一遍。
  - 我定的：记忆工具只给主对话；整理满了一天最多一次；整理和导入都不碰历史以外的东西（导入整本替换、不带历史）；记忆的编号不重用；「记下了」点开的小框能改字、换组、删；大柚子在写了记忆的回复后两分钟摆记东西的样子。你定的：第一次见面模型现写；Rater 复盘 · 记录不带记忆。
  - **P4 整理和回想**：`youzi/tidy.rs`（分段、每段摘要、满 7 天合成周、满 12 周合成月、「最近的原文」从哪条起、后台整理）、`youzi/recall.rs`（每句话按意思找旧片段、`talk_recall` 工具）、`youzi.db` 49（`talk_segments`、`talk_digests`、`run_recalls`）、`search.db` 4（`talk_chunks`）。主对话的日期点开月历跳到那天，⌘F 一条条往前找；手册多了「看全文」，整理的预设默认 Flash 快答（P8 起在「每处的预设」里选）；年度总结和 Atlas 读每月摘要。Anthropic 的请求在更早的摘要、最近的原文后面打缓存断点。
  - 我定的：整理开思考时多留回复长度（`tidy::room`，窗口的 1/4，最多 32K；不留的话 Haiku max 的思考会把回复长度用完、写不出摘要）；「看全文」只读、四块折着；想起的片段在回复上方一行「想起了」，点了跳过去。
  - **P3 主对话**：`youzi/talk.rs`（几种会话、主对话、排队和插话、并进来的定时结果、心情、分页、临时会话）、`library.rs` 改成子对话、`youzi.db` 48（清空旧对话、项目、记忆；全局指令接到人格末尾，用途预设变成子对话模板）、数据文件格式 45。`instructions.rs`、对话列表、项目、管理弹窗里的用途预设和全局指令都删了；手册多了「人格」一章。
  - 我定的：日期标题右边只放「找」和预设（月历、按日期找在 P4）；排着的几句一起发时不带记忆和知识库段落（插话、连发都是）；子对话的「新建」从模板里挑或空白；小窗「存成子对话」后跳到子对话页打开它；主对话里卡片只往回找最近一页（40 条）里没确认的，附件只跟它那一问（P4 的「最近的原文」来了再换成那个界）。
  - **留着没删的旧代码**：项目资料（`index.rs`、`files.rs` 里项目那部分）、知识库的 `Owner::Project`，库里的表空着（旧的 `memories` 表、偏好 `memory.enabled` 也还在，没人读）。旧记忆的代码 P5 全删了；其余等 2.0 收尾或单开一版。
  - 视觉方案同步到 Pomelo `1.0.3`（大柚子的新动作：写、查、委派、等点卡片……；atelier `fd4c3e6`、tag `pomelo-v1.0.3`，没推）。
  - **P2**：新工具（`youzi/own.rs`、`act/kb.rs`）、字段清单（`tools/mod.rs` 的 `F_*`）、「问我」的填空题。打开页面能打开的路径是 `own.rs` 的 `PAGES`（和 `app/modules.ts` 的子页是两份，加子页时两边都加）。
  - **工具清单**（`youzi/tools/`）：给哪些工具只由 `offer` 定；`tools/snapshots/` 是 1.3 的输出，改工具前后跑 `tools::tests`。**提示词清单**（`youzi/prompts.rs`）：P3 起人格存改过的（`prompt_overrides`），P8 全部能改。
- **1.3.0**（12-03 装过）的三件事（做了什么见 `docs/roadmap.md`「已完成的版本」，做法见 `docs/architecture.md`「引擎工具」「只开一个」）：
  - **柚子的引擎工具走装好的 `engine` 命令**（`skills/enginekit.rs`；agent-engine 1.0.1，装着的 `engine` 也是 1.0.1）。站主定的：PDF、Word、文本、Excel 工具箱和联网搜索各带自己那个引擎的只读工具。我定的：只给不改文件的；花钱的（Mathpix、Tavily）只在正式版、有 Key 时给；`engine` 没装或太旧就不给，PDF 改回读文件、查知识库自己读，手册「技能」的 PDF 工具箱上写一句原因。Pub2MD、知识库识别、见字如面导出照旧编进 App。
  - **路径**：`~/Documents/GitHub/` 改名成 `~/Documents/Forge/`，网站和画布的默认文件夹、脚本、文档都跟着改了（脚本找旁边的仓库用相对路径）。API Key 在 `~/Documents/Sandbox/personal-api-key/`。
  - **开机开出两个 Pomelo**：登录时 LaunchAgent（开机自动启动）和 macOS 的「重新登录时重新打开窗口」各开一个。现在同一个数据目录只留先到的那个（`paths.rs` 的 `already_open`）。
  - **钉 agent-engine 的 tag `v1.0.1`**（`git = "https://github.com/elenskye/agent-engine"`）。装之前的升级测试：装着的 1.2.6 里带的 migration 和这版一样（`pomelo.db` 43、`youzi.db` 47），新版用临时数据目录开起来库都到最新；这版没改库。
  - **验证**：`pnpm check` 全过（12-03：样式、类型、双指滑动、写字的框；Rust 725 个过、62 个默认忽略）。引擎的测试真经装好的 `engine` 1.0.1 调（读页、找字、只能读这次的文件、报价后问过再调、停止），没装或太旧就不过。只开一个：开发版用临时数据目录连开两次，第二个 0.02 秒退出，第一个退出后能再开。插件库里「没装 engine」那一句在 `?mock&engine=missing` 里看过。没用真模型跑一遍对话。
- **PDFium**（1.2.2 起）：`scripts/pdfium.sh` 从 agent-engine 的 `local/pdf/pdfium/` 用 `cp -c` 克隆到 `src-tauri/vendor/pdfium/`（不进 Git），`pnpm check` / `app:dev` / `app:build` / `app:install` 先跑它；许可证随 App 在 `Resources/THIRD_PARTY.txt`。1.2 的对照程序是 `youzi/pdf.rs` 末尾的 `compare`（`#[ignore]`）。
- **库和格式的版本**：`pomelo.db` 43、`youzi.db` 53、`search.db` 4、`ocr.db` 1、`janitor.db` 2、数据文件格式 48。
- rclone 1.76 用 Homebrew 装在这台 Mac 上（PikPak 要它；没装时「备份」页会说）。
- **视觉方案** Pomelo `1.0.3`（Atlas 的设计 Tabloid 1.1.1，1.0.x 做的照 1.0.3 画）。Design System「Pomelo 柚儿园」云端那份还是 1.0.1（1.0.2、1.0.3 多的只在本地，你说要再发）。
- **visual-atelier**：那边还有它自己的会话（照它的 `ROADMAP.md` 做）。这边对 Atelier 有全部权限：Pomelo 那一块和 Atelier 本体都能直接改、发版、提交，只有改别的项目的方案、给 Atelier 加新功能先问；用到前先读它的 `CLAUDE.md`（见 `CLAUDE.md`「visual-atelier」）。visual-atelier 要 Pomelo 接的改动，那边写进 `docs/atelier-sync.md`（用时再建，做完删）。

## 没做完的

0. **2.0 留下的旧代码**：`youzi_summarize`（「整理较早的对话」`tidy.summary` 的命令）界面上已经没人调；项目资料那部分（见上「留着没删的旧代码」）。下一版（2.0.x）清。
0. **MCP 还没让 Claude Code 真调过工具**：`claude mcp add` 登记后 `claude mcp list` 是 ✔ Connected，但这台 Mac 上 `claude -p` 的登录过期了，没在 Claude Code 里真问一句；打包版里的 `pomelo-mcp` 用 stdin / stdout 读过正式数据。
1. **备份的真实情况**（11-27 20:50 在正式版里重新对比过）：本地和云端都完整。Downloads 里勾了的 5 个都和硬盘上一样（只在硬盘上的是归档，留着）；清单勾了的 6 个在 PikPak 上都和硬盘上一样。硬盘 2 TB 还剩 1.2 TB；PikPak 用了 1.7 TB / 11 TB。真名只在对话里。

## 等你做的

0. **P4、P5 的验收报告**：`~/Downloads/v2.0 验收/P4/real_longtalk.md`（聊一个月后问 27 题）、`P5/real_memo.md`（柚子自己记一个月后的记忆本、改口的事、整理前后、每次调用）；同一个文件夹里还有代验用的 Word、扫描件和导出的 PDF / Word / Markdown。看完不留就删。
0. **接一次只读 MCP**：手册「MCP」打开开关、复制命令在终端跑，然后在 Claude Code 里问一句（比如「今天有什么待办」）。不用时关掉开关。
0. **2.0 的问卷**删不删说一声。
0. **重启一次电脑**看 Dock 里是不是只有一个 Pomelo（1.3.0 的修复；手动连开两次已经看过）。
0. **在 Pomelo 里提交网站的 `AGENTS.md`**（改了一行路径，没提交）。「呦呦漫游」和画布的默认文件夹在 1.3.0 里已是 `~/Documents/Forge/…`；以前在「设置 → 模块」里手动指过旧路径的，改一下。

人工验收清单（到 2.0.0 P9）已在正式版里代做完。剩下只有你能做的：

1. **四个旧图标里的小点从来没显示过**（半径 0.9 以下的实心点画不出来）：「磁盘」`hard-drive` 的两个指示灯、`calendar-days`、「是什么」`circle-question-mark`、`message-circle-question`。是批过的，要改得开新名字重画，你定要不要改。
2. **见字如面用输入法打几个字**：代验时文字是直接插进去的，没走输入法的拼写过程。
3. 钥匙串访问里「Pomelo OS 芝麻开门」：下次用主密码打开芝麻开门后只留最新的一项，其余手动删。
4. 一网打尽里没显示全的网址填的是网站首页，要换成具体的页：Paint 里三个「课后挑战」（`appqm4zd22n4131.h5.xiaoeknow.com`）、《原创绘画全攻略》《通用板绘上手》（`appwtd0zghj7591.h5.xet.pomoho.com`）；API 里的「API keys」（`console.mathpix.com`）；Scholar 里的 ESS「Themes - Politics」（`ess.sikt.no/en/`）。
5. Excel 原表的小瑕疵，需要时在 App 里改：「绘画大地图」在 3 门课里同时是第 0 节和第 1 节；有一节课名只有「加餐 -」；`7S_1` 和 `7S_2` 同名。

## 要留意

- **改过的提示词和模拟模型**：模拟模型有几处按提示词里的字认是哪种请求（整理的摘要、分段阅读、「同一个月」），把这几段改得面目全非后模拟版会回通用的话；真模型不受影响。Atlas 每月那段在手册的预览里把「1 月」换成〔月份〕，改的字里正好写了「1 月」预览里也会被换（只影响预览）。

- **Inbox 的图标**借了收纳盒 `Archive`（图标库里没有 Inbox 的）；要专门的就回 visual-atelier 画一个。
- **记忆本的真模型表现**（P5 报告）：一条常带两三处相关的细节（猫和猫粮、雅思目标和考试日期），没拆；改口时偶尔还在括号里写原来的（「原定 11-20，已推迟」），整理会清掉；「在读的书」这类它当聊天、没记。「新记的和某条很像」那道检查用向量，测试里没起向量服务，没在真向量上测过。
- **整理用 Haiku max 不划算**：真模型测过，max 一段要想三四分钟（几万 token 的思考），前 3 天 1762 秒、8 次里 2 次没写出摘要；xhigh 一段二十秒、全写出，花费是 max 的 1/16。整理的预设别选 max。
- **周摘要会丢一次性的小事**：P4 报告里答错的 4 题，每段的摘要里都有，合成周摘要后没了，靠回想找原文；测试里回想用的是模拟向量（没起本机向量服务），真向量找不找得回没测。更早的摘要才用了 1.4K（上限 6K），P5 或以后可以考虑近几周留段摘要不合。Sonnet 5.5 不能关思考（关了会 400，`provider.rs` 去掉再发一次，能用）。
- **16K 的本地模型（14B）可能拿不到工具**：对话的整套工具定义按程序的估算约 1.3 万 token（P2 前约 1.1 万），加上留给结果的 4K，16K 放不下时这一问就不查数据、不提议、直接答。本地模型用自己的分词器数，实际可能少一些；没在真的 14B 上试（只在你要求时测本地模型）。9B 的 32K、云端都放得下。开发版的模拟窗口原来也是 16K，所以打包版的模拟模型一直用不上工具，现在改成 32K。
- **模型预设**（1.2.5）：各处只存预设（`profile:<id>`），预设删了回到柚子现在选的；对话以前记的思考开关和强度不再读。旧的 OpenRouter Key 还在钥匙串那一项里，下次存、删任何 Key 时自动去掉。账单从 1.2.5 装好那一刻起记，没有以前的；Pub2MD 联网查术语的搜索费（OpenAI、Claude、Gemini 自带的搜索）不计价。
- **碎行的 PDF**（1.2.3）：1.2.3 以前建进知识库的 Notion 导出 PDF，段落还是一两个字一行的碎片（文件没改，扫描时不会重读）；在那个来源的菜单里点「重新建立索引」就换成整行。以前附进对话、项目文件里的那份字是附的时候读的，没去动。
- **柚子的 PDF 工具箱**（1.2 Phase 4，1.3.0 起 `skills/enginekit.rs`）：技能（手册的「技能」）多了 general-pdf-toolkit；读文件、查知识库不再读 PDF（按意思搜、列文件照旧）。Mathpix 照 engine-pdf 的花钱规矩：一次超过 $0.5、或所有接 engine-pdf 的 App 最近 24 小时合计超过 $5 才出「问我」卡片。共用账本是 `~/Library/Application Support/engine-pdf/mathpix-ledger.jsonl`（Pith 也记在这里；测试真跑的记成「Pomelo（测试）」）；开发版的在开发数据目录的 `ledgers/engine-pdf/` 下，模拟的服务不记账。Mathpix 的 Key 和 Pub2MD 共用。检索到的知识库、资料段落正好是 PDF 的一页时，出处也存页码、点开画那一页（1.2.1 起的回答，`cite.rs` 的 `pdf_page_of`；之前的回答点开还是那段字）。
- **Pub2MD 换成引擎**（1.2 Phase 5）：上传一拿到就存进 `.pub2md/job.json`，停止、退出后继续不会再传；1.1 留下的半截任务（只有 `pdfId`）接着等、下载。过了花钱的门槛（100 页以上、没存页数的 Word、24 小时合计过 $5）停在「等你确认」，点「上传」才传，柚子也会冒一句。另存为偶尔某个格式转不出来（Mathpix 那边），engine-pdf 自己隔 15 秒把那几种再交一次（只一次，转格式不扣费）；还不行就照旧记在工作日志里。远端的识别结果照旧不删（另存为要用它的图片链接）。

- **知识库扫描件的本机识别**（1.2 Phase 2，`youzi/scans.rs`）：开发版、测试、模拟模式也用真的 Vision（在本机、不联网，不是模型）。启动 20 秒后 worker 开始，先把 1.2 之前只列名字的扫描件排进队列；「停下」只管那个文件夹、到下次启动为止。识别完的文件要等向量服务开着（或下次用知识库提问）才建索引。Vision 中文约一成错字，段落标「本机识别」。

- **DevJanitor 的大小**：克隆出来的（Peck 评测的工作区、访达里复制的）共用的部分只算一次；清理页每项写的是删了真能腾出来的，环境页项目的 target 也照这个写。Claude 桌面版的数据里 `vm_bundles` 有 11 GB（它的虚拟机映像），不在一键清理里，要清得先关掉 Claude。
- **.DS_Store**：清掉后那些文件夹的图标位置、排序回到默认，访达再打开时会再建，删了还会回来。
- **visual-atelier 的权限**（2026-11-27 定）：这边的会话对 Atelier 有全部权限（本体也能直接改、照那边的规矩提交和打 tag），用到前先读它的 `CLAUDE.md`，见 `CLAUDE.md`「visual-atelier」。
- **改用到的引擎**（2026-11-27 定）：Pomelo 用到的引擎（含间接用到的）可以直接改、照那边的规矩提交和打 tag，见 `CLAUDE.md`「引擎」；1.3.0 起引擎都在 `~/Documents/Forge/agent-engine`。
- 柚子自动看一眼备份：线索变了才问 Agent 的模型（云端的话名字和路径会发出去）；Downloads 里没在清单里勾的文件夹，柚子只说一句、不出卡片；只在硬盘上的是归档，不提。本地 9B 模型不开思考时偶尔只写建议、不出卡片，DevJanitor 的 Agent 用本地模型时开思考更稳。
- Downloads 里新出现的文件夹（比如测试结果）会出在清单里、默认不勾，柚子看一眼时会提一句；不打算留的看完就删。
- 真模型测试要读站主数据拷贝的（比如 Atlas 的年度总结）会被自动模式的安全检查拦下，只能跑不碰真数据的那种。
- PikPak 同步时别点「停下」、别关柚儿园：停在半路会留下 PikPak 藏起来的半成品占着名字，下次同步会自动收拾（多跑一遍）。
- PikPak：要挪进 ARCHIVE 的比对出来的多 100 个以上时会停下（停之前挪的已在 ARCHIVE 里），点「重新对比」再同步，这是故意的。名字和 PikPak App 传的一致（全角原样，半角 : ? * 这些换成 _）。ARCHIVE 里「… (stuck 时间)」的文件夹看起来是空的，里面是 PikPak 藏起来的没传完的半成品，留着无妨。
- 每装一次新版，打开时 macOS 弹一次钥匙串授权框（Key），第一次用 Touch ID 开芝麻开门前再弹一次：输登录密码、点「始终允许」（原因见 `architecture.md`「开发版和正式版」）。
- Importer：没有月份的截图靠星期几推月份，微信转账算支出还是不计收支，都因模型而异，导入前加一条提示词清单最稳。
- 卡片练习、面试的追问和复盘建议，参考答案偶尔会替你补资料里没有的过程，存进题库前看一眼。
- Atlas：12 月 31 日真模型第一次写完全年，再按写出来的样子调各幕的提示词。
- `prototype/` 里现在没有真实的导入文件（`pomelo-import.json` 等），`transfer::tests::real_` 和 `seed_scratch_db` 会报「文件不在」，要用时先放回去。
