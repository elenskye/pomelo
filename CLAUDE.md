# CLAUDE.md

Pomelo OS（柚儿园）：只给我一个人用的 macOS 本地个人系统。Tauri 2 + React + TypeScript + Rust + SQLite。

## 开工前

1. **先问我这次属于哪种程度的开发**（见「版本」），定了版本号再动手。引擎的会话来改 Pomelo 不用问，见「引擎」。
2. 读 `HANDOFF.md`、`docs/roadmap.md` 和 `docs/requirements.md` 里要动的那几节；按需读 `docs/schema.md`、`design.md`、`architecture.md`、`testing.md`。
3. 要用到 visual-atelier（改视觉、同步方案、用 `dw` 看画布、改 Atelier 本身），先读它的 `CLAUDE.md`。

## 版本

- `主.次.补`。小幅优化、修 Bug 升最后一位；新功能、大幅优化升中间一位；升第一位由我决定。
- 升中间一位、第一位的分 Phase 写进 `roadmap.md`，每个 Phase 做完要真能用并说明验收结果；升最后一位的不分 Phase。
- 开新版本时 `package.json`、`src-tauri/Cargo.toml`、`src-tauri/tauri.conf.json` 三处版本号一起改。

## 最高原则

- **个人、轻量**：一台 Mac、一个人。不做账号、协作、云端、跨平台，不做「以后可能用得上」的抽象；只做当前版本（或 Phase）的事。
- **界面少写字**（2026-12-02 我定，优先级最高）：界面上不写说明文字（使用提示、解释、副标题、示例、空状态里的操作说明）；非写不可的（按钮、标签、状态、出错、确认）限几个字，能用图标、颜色、形状、位置表示的就不用字。新写、改界面都先照这条自查。
- **重要决定先问我**：数据结构、页面结构、新增依赖、功能范围，给推荐方案、写清后果，由我定。一两个决定用提问功能问；大范围的需求用问卷页（照 visual-atelier 的 `questionnaire` Skill，源文件放它的 `canvases/pomelo-<名字>/`，发成 Artifact，答案存在页面存储里读回；结论写进 `requirements.md` 后问我删不删）。界面大改先在 `prototype/ui-rN/` 做本地网页原型给我看。

## 工作方式

- **优化清单**：我写在 `docs/pomelo-improve-N.rtf`（`textutil -convert txt -stdout` 读）或直接在对话里给；做完删清单、更新 `roadmap.md`。
- **交接**：`HANDOFF.md` 每轮收尾更新：只写现状、没做完的、要留意的，做完的删掉；不是日志、不是计划。等我做的不写进去，在这一轮最后的汇报里说。
- **验收清单**：要我亲手验的（正式版、真机、我的账号才看得到的）不留在项目文档里，记在云端画布「Pomelo 验收清单」（https://claude.ai/artifact/MtPczSaes7tH1oTd1rNFs6 ，slug `a923a557-41dc-480d-a697-986eb5d3a0a9`）：每条一个勾选框、几个字、几步，复杂的加一行流程。条目是页面里的 `ITEMS`（`read_artifact` 读、`edit_version` 改，`id` 定了不改）；我勾了哪些在页面存储的 `checks/<id>`（`db_list` 读 `checks`）。开工前读一遍；能自己验的当轮验掉、不进清单；我勾过的、功能改了或没了的条目当轮删。
- **汇报**：中文、简洁：每条改了什么、我自己选的地方、旧数据会怎么变、怎么验证的；列出这一轮的提交（哈希前 7 位、提交信息、各改了什么）、`HANDOFF.md` 改了哪几条、等我做的（推送不用提）。
- **能直接改的**：这边的文档、代码、`package.json`、版本号。
- **正式版**（`pnpm app:install`，只在主目录做，装之前先做升级测试，见 `docs/testing.md`）：升最后一位的做完直接装；升中间一位、第一位的只在最后一轮收尾时装，中间的 Phase 我说要装才装。
- **Git**：在 main 上做，每轮自己提交（不用问，可以分几个），推送由我做。提交信息全英文、一行 `vX.Y.Z: 概括`，越短越好，不署名（不加 Co-Authored-By 之类）。
- **只在主目录做**：`~/Documents/Forge/pomelo`（main）是我日常用的，不开 worktree。`pnpm dev` 固定 1420 端口，同时只能一个。
- **代码格式**：没有格式化配置，照周围的写法手动排（长行）；不跑 prettier 这类工具。

## visual-atelier（视觉）

- 方案、资产和原型在 `~/Documents/Forge/visual-atelier`（Pomelo 的在 `schemes/pomelo/`，规则在它的 `DESIGN.md`）。在那边做事照它 `CLAUDE.md` 的版本、Git、tag 规矩，不照本文件的。那边还有别的会话（Atelier 自己的、Peck、Pith）：别人没提交的改动别动、别还原，只提交自己改的。
- **全部权限**（2026-11-27 我定）：Atelier 本体（`bench/`、`tooling/`、`skills/`、`docs/`、根目录的规则和配置）和 Pomelo 那块（`schemes/pomelo/`、`canvases/pomelo-*/`、`tooling/atlas/`、`tooling/handmade/`）都能直接改、提交、打 tag，不用问、不用另开会话；用着不顺就回那边改，记进它的 `CHANGELOG.md`。只有两件先问我：改别的项目的方案（Pith、Peck、Vermilion）；给 Atelier 加新功能（修小毛病、改顺手的直接做）。细则见 Atelier `CLAUDE.md`「几个会话怎么分」。方案的版本在 `schemes/pomelo/scheme.json`、tag `pomelo-v<版本>`，和 App 版本无关。
- **新设计**：先在 Atelier 的本地画布出样子（Pomelo Explore 加一页，照它的 `design-loop` Skill），我在 bench 或「有板有眼」里批；画布和 Design System 默认只在本地，我说了才发云端。批了源进 `canvases/pomelo-<名字>/`、资产进 `schemes/pomelo/`，再发版、提交、打 tag、核对 tag、同步。方案发版、Design System「Pomelo 柚儿园」的更新、同步进来都由这边的会话做。那边要 Pomelo 接的改动写进它的 `docs/atelier-sync.md`（用时再建，接完删）。
- **同步来的资产**在 `src/vendor/pomelo/`：单向，核对 tag 后 `sync`，不手改，要改回那边改。根元素的 `data-palette`、`data-theme` 由 `src/shared/appearance.ts` 写，`dark:` 只看 `data-theme`。
- **图标**：界面小图标从 `@/shared/icons` 取（名字沿用 Lucide 的；没有也不装 lucide-react）。新图标、贴纸、空状态插图回那边的 `schemes/pomelo/marks/` 画、发版同步，再在 `icons.tsx` 加一行。表情、模块贴纸用 `src/shared/marks.tsx` 的 `Mark`、`moduleMark`。
- **Atlas 的设计是冻结的快照**（`src/vendor/pomelo/atlas/<名字>-<版本>/`），不改。只升最后一位的小修替掉同一条线里旧的那份；升了前两位的两份都留，旧的照旧的画。新设计：那边定稿（名字和版本号我定）、冻结、同步，再改 `youzi/atlas.rs` 的 `DESIGN`。「呈现结果」只能加，旧的行和快照都要读得了。年度小报只有我能删（没有删它的 AI 工具，后台任务也不删）。

## 引擎

- 引擎都在 `~/Documents/Forge/agent-engine`（一个公开仓库、一个版本号）。柚子的引擎工具走装好的 `engine` 命令；Rust 在 `src-tauri/Cargo.toml` 里钉它的 `engine-core`、`engine-pdf`、`engine-excel`、`engine-word`。这边的会话能直接改用到的引擎、照那边的规矩提交和打 tag，不用问、不用另开会话；动之前读它的 `CLAUDE.md`、`HANDOFF.md`、`ROADMAP.md`，细则（改已有接口先问我、版本号、开发时指本机路径、push 先后）见引擎 `CLAUDE.md`「二、谁开发、能改谁」。没用到的引擎只读。
- **统一钉最新版本**（2026-12-01 我定）：引用的引擎都钉最新的 tag，即使只用其中一部分；开了哪些 feature、用哪些工具写在 `docs/architecture.md`。
- **引擎的会话来改 Pomelo**（2026-12-01 我定，引擎那边见它 `CLAUDE.md`「二」）：Pomelo 用到的引擎（直接、间接和当期正在接的）的会话能直接改 Pomelo：改钉、跟着改调用的代码、优化接口。必读本文件、照这里的规矩做。版本不用先问：Pomelo 正在做某一版就算进那一版；没在做时升最后一位、做完直接装正式版（先做升级测试；钉的 tag 要已推上 GitHub，没推先用 `[patch]` 指本机路径提交，等推了、换回钉 tag 再装）。加功能、改界面和我看得见的行为照旧先问我。
- **本机已有的大文件**（2026-11-28 我定）：别的仓库里已有的大文件（预编译库、模型，不进 Git）用 APFS 克隆（`cp -c`）放一份到这边不进 Git 的文件夹；不软链、不跨仓库指路径、不重新下载。现在有 PDFium 静态库（`scripts/pdfium.sh` 克隆到 `src-tauri/vendor/pdfium/`）。

## 数据规则

- 只有 Rust 读写 SQLite；界面和柚子只调 Rust 命令，业务规则只写在 Rust 里。
- **改数据的命令都用 `state.with_undo("标签", …)`**（柚子的用 `with_youzi_undo`），只读的用 `with_db`。例行检查（`daily_sweep`）、后台自己跑的（定时任务、今日简报）和各种设置不进撤销，可撤销的编辑也不碰它们记的东西（否则 ⌘Z 会被挡住）。
- 一次改几张表用 `common::Tx::begin(conn)?`（可嵌套），不用 `unchecked_transaction`。
- **只加不改**：改结构只能新增 migration；migration、`youzi.db` 升级脚本、`transfer.rs` 格式版本、`search/store.rs` 版本都接着现有编号写，已有的永远不改。重建有子表的表注意外键动作（参考 `0018`、`0019`）。每个模块导出再导入必须完全一致（有测试）；数据文件格式变了版本加一，旧文件要能读。
- **真实数据目录** `~/Library/Application Support/Pomelo OS/`：开发和测试只用开发数据目录或临时目录，除非我明确要求绝不读写。我允许时也只碰我说的那几块：读用只读拷贝（`sqlite3 -readonly <库> ".backup <临时文件>"`），写之前先问，绝不撤回或覆盖我在正式版里做的修改。个人数据（xlsx、数据库、备份、导出文件、`prototype/`）不进 Git。
- **算出来的东西**随时能删了重建，不写 migration，不进备份、导出和撤销（用 `db::Derived` 打开）：`search.db`（改结构把 `search/store.rs` 的版本加一；新一类要搜的在 `search/sources.rs` 加一行）、`ocr.db`（`youzi/scans.rs`，改结构版本加一）、`janitor.db`、网站图标（`icons/`，只有正式数据目录的打包版联网取）。
- **建出来的模块**（五花八门、循序渐进）是数据不是代码：键 `list/编号`、`progress/编号`，编号不重用；隐藏、发给云端、搜索、柚子查数据都按单个模块算，新增读数据的地方（搜索、首页、柚子）要连它们一起照顾。
- **芝麻开门**：密码只以密文存（`modules/vault.rs` 开头）。不做成 AI 工具，不进导出、全局搜索和索引，不向我要主密码；测试只用临时目录和自己编的主密码，不往真实钥匙串写（单元测试用 `secure.rs` 的假实现）。

## 个人网站

- `~/Documents/Forge/personal-website`：独立项目（Astro，仓库 `elenskye/elenskye-website`，`main` 推上去 Vercel 自动上线），有自己的 `AGENTS.md`、`ROADMAP.md`、`DEPLOY.md`，碰之前先读。它的规矩：Agent 不审查、不代拟网站内容；push、PR、部署要站主授权；方案获批不等于开工。
- 内容只在「呦呦漫游」里编辑和发布，只在网站文件夹里，不进 `pomelo.db`、备份、导出、撤销、搜索；内容格式只在 `site/` 的 Rust 里写一份，网站改了格式我会说。
- **真的网站文件夹只读**：只读文件、只用只读的 git 命令（status、log、diff、show），提交、推送、拉取、切分支由我做。开发和测试用副本加本机的假远端（`site::mode`），绝不往真的 GitHub 推。改网站项目里的代码和文档要我说开工，只改文件、不碰 git。

## Seeker

- `~/Documents/Seeker` 是我的求职资料（不是 Git 仓库，有自己的 `AGENTS.md`）。Pomelo 里的「Seeker」是柚子的助手，资料以 `youzi.db` 为准。
- 真文件夹的边界：`AGENTS.md` 只读；`knowledge/` 只读文件夹、文件名和 `招聘索引.md`；`material/` 只看文件名（Pomelo 也只列文件名，不读内容、不发给模型；只有 DevJanitor 的 Agent 能把文件名和大小发给模型）；`cv/` 能看文件名，两份原模板 `cv/cn/seek-it-cn-template-v1.docx`、`cv/en/seek-it-keyreply-resume-v5.docx` 只读（复制到临时文件夹里测；`cv/cn/seek-it-cn-template-v2.docx` 是内置模板导出的样例，编的林小柚），别的简历要读内容先问我；原件不改、不移、不删。
- 开发和测试只用临时目录里编的资料（照 `seeker/tests.rs`），开发版打不开真的 Seeker 文件夹。简历、经历、证书这些个人资料不进 Git，文档和问卷里的例子也用编的。

## 柚子（AI）

- **名字**：AI 叫柚子，代码、文件名、偏好键里叫 youzi；钥匙串的服务名「Pomelo OS Agent」不能改（改了存过的 Key 全读不到）。代码里剩的 picky 只为读旧数据，不改名。
- 数据只在 `youzi.db`（自己的升级脚本和版本号），不为柚子给 `pomelo.db` 加 migration。
- **锁不能套着用**：`with_db` / `youzi.with_db` 的闭包里不能再调会上同一把锁的函数（如 `youzi.selection()`），会卡死整个 App。页面反复调用、可能慢的命令写成 `async`（不写的在主线程上跑，会挡住键盘和触控板）。
- **运行方式**（`youzi::mode`）：只有正式数据目录的打包版（或 `POMELO_REAL_MODELS=1`）是真的；开发版、测试、设了 `POMELO_DATA_DIR` 的打包版都是模拟（模拟模型、假的流式服务、Key 在内存，不调 `llmctl.sh`、不连 8081 / 8082 和云端、不碰钥匙串）。
- **模型和测试**：柚子只用云端模型。测试平时只用模拟的；要真模型一律用云端（`docs/testing.md`「真模型和真接口」），用之前先问我；Key 在 `POMELO_CLOUD_KEY_FILE` 指的文件里，测试代码从不读钥匙串。本机的向量、重排服务只在我特别要求时测。
- **本机模型**：`~/Documents/Studio/LLM` 由你维护（部署、整理脚本和清单、保持轻量）。不部署语言模型，只放小的向量、重排模型（MLX）。改之前说清楚，下载或删除模型文件先问我；只用它自己的文件夹和 launchd 标签，改完在它的 `INSTALLATION.md` 写现状。
- **签名**：打包用钥匙串里的自签名证书 `Pomelo Self-Signed`（`tauri.conf.json`），更新后钥匙串里的 Key 才还能读；不改回临时签名。
- **永远不做成 AI 工具**：启停模型、芝麻开门、导入导出、备份恢复、保存为 Word（由我点）、彻底删除文章和清空废纸篓、加密解锁、删年度小报。能动磁盘上文件的只有 DevJanitor 和文件工具箱（2026-12-10 我定，PDF 2026-12-17 加）：引擎写文件的工具（Word、Excel（含 CSV）、PDF、Markdown 和纯文本；图片、录音只出新文件）文件没开着就由柚子直接改、新建，回答结束时一次写进去，卡片上一键撤销（`fileundo.rs`：改之前的副本在 `youzi-undo/`，留 30 天，不进 ⌘Z、备份、导出、搜索）；开着的、受保护的地方（`janitor/rules.rs`）、开发版能直接改的文件夹外的、引擎说每次都要确认的（PDF 永久涂黑）照旧放进确认卡片等我点；VAULT 不碰。新建的存桌面，我在对话里说了别的文件夹才问一次、记住。云端 Key 和技能的 Key（Tavily、TMDb、Mathpix）只在钥匙串，不进数据库、日志、导出。
- **查数据**：只调各模块的只读函数；能不能读、能不能发给云端都在 Rust 里判断（芝麻开门、隐藏的模块挡掉），界面只传当前页面和记录编号。合计和统计只写一份，查询和页面共用。
- **写数据**（Pomelo 的数据；磁盘上的文件见上一条）：模型只能提议，Rust 用模块自己的校验在撤回的事务里试写后存成卡片，我确认后才写，整张卡片一步 `with_undo`。**删除也是提议**（2026-12-28 我定，所有模块、所有层级，靠卡片和 ⌘Z 兜住）：只有 `pomelo_delete` 一个工具（`act/delete.rs`），模型给条件、Rust 去找，条件说不清的才逐条点名（卡片标「柚子判断的」）；连带影响写在卡片上（`records/doom.rs`），新加能删的一类在那里加。写工具和云端 MCP 的 Muse 是同一套（`records/`），不另写一份。没确认的卡片，模型用同一个工具加 `replace`（编号）换掉其中一条（`act/card.rs`）。
- **模型预设**（`profiles.rs`）：调模型的地方只存预设（`profile:<id>`，没选 = 柚子现在选的），用 `Youzi::route_for` 或 `schedule::route`（后台任务用）拿路线；思考和强度只从 `route.level` 取、每次照它传，不另存、不在别处让我选（界面用 `ModelMenu.tsx` 的 `ProfilePicker`）。模型做不做得到在 `provider.rs` 按 `cloud::Think` 处理，强度只在 `level_for` 定；连续调用很多次的中间步骤不传强度；直连接口的（`pub2md/search.rs`）照 `CloudModel::effort`。开思考时用 `Route::with_thinking` / `context::think_room` 多留回复长度。
- **账单**：云端调用都经 `provider::stream`，在那里记账、查限额；新加直连接口的调用自己 `bill::allow` 和 `bill::record`；经引擎的云端转写在 `skills/transcribe.rs` 问、查限额、记账。
- **问我（ASK）**（`ask.rs`）：只给对话；不能等人的后台任务不给。
- **工具和提示词**：新工具先在 `tools/mod.rs` 的 `SPECS` 登记（定义写在自己的模块里），给不给只在 `offer` 定；**新工具默认按需**（进 `pomelo_tools` 目录），进常驻必须过 `tools::tests` 的预算测试；名字都以 `pomelo_` 开头，同一类事用一个工具加选项（`action` 这类，`.selector`），不拆成几个；自己做、提议的工具带字段清单（`.fields`，只对某几个选项的用 `.on`，缺了必填的由 `chat.rs` 拦下叫它问我）。改名、合并只在 `LEGACY` 记模型的旧名（旧消息、我改过的提示词和我的技能照旧认）；确认卡片存内部操作名，读取时保留它。写在代码里的提示词登记进 `prompts.rs`：我能改的只把说明部分登记成 `edit`（输出格式、工具规矩、程序每次填的留在代码里），调用处用 `prompts::part` 读，程序要往里填的写成 `〔…〕` 登记进 slots；内置技能只有做法能改（`skill.<键>`），名字和「什么时候用」写死在 `skills/md.rs`。**写法**（2026-12-28 我定）：句末不写句号，善用换行、`- ` 和两格缩进分层，标题用 `##`；要模型写出成品的，写明「正常使用标点」；柚子自己的提示词写 Elen，助手的写「用户」。改了给哪些工具或哪段规则，`tools::tests` 的快照会报，有意改的才重写。新工具、改工具照引擎的 `docs/tool-spec.md`（`~/Documents/Forge/agent-engine`），各场合的预算在 `tools::tests`。
- **技能**就是 `tools/mod.rs` 的 `Group`（内置、插件两类，每个一个开关；子对话勾的也是它），新工具要归进一个，名字、分类、加新的由我定。没有斜杠命令和「自动用」：开着就由柚子自己决定用（2026-12-26 我定）。有做法的内置技能在 `skills/md.rs`；流程图（`skills/mod.rs` 的 `Flow`、`yearly::FLOW`）照代码真实的判断和循环写，改流程要一起改。发给 Wikidata / Open Library 的请求带我填的联系邮箱（偏好 `skills.contact`，不写进代码）。
- **助手**（`assistants/`）：名字由我定，新加的先问我（现在有 Translator、Pub2MD、Seeker、Rater、Importer、DevJanitor、Atlas）。
- **定时任务、今日简报、年度总结**：Pomelo 的数据只读，不给写数据的工具；定时任务能联网搜索、用文件工具箱（2026-12-10 我定：和对话一样直接改、撤销在那次的对话里，开着的进卡片；新建的只存桌面）；简报和年度总结不给查数据的工具（Rust 先用 `data.rs` 读好）。开机自动启动只有正式数据目录的打包版登记，测试不碰真实的登录项。
- 模拟模型和 `mockIpc.ts` 都要能模拟查数据、提议写数据、定时任务、简报和年度总结；按意思搜用模拟的向量和重排，联网搜索、书单 / 影单检索用模拟的结果。

## DevJanitor

- 柚子的电脑管家助手，代码里叫 janitor。
- **运行方式**：只有正式数据目录的打包版扫真磁盘、真删、真跑命令。开发版、测试、设了 `POMELO_DATA_DIR` 的打包版扫临时目录里编的「假 Mac」（删除、废纸篓、开发环境都是编的，命令返回编的结果）。要看真磁盘上的速度和准确性先问我，只读地扫（名字和大小），跳过 Pomelo 的数据目录和 Seeker 文件夹，不删、不跑命令。
- **存哪**：扫描结果在 `janitor.db`（算出来的，改结构版本加一）；设置、Agent 加的一键清理规则、Agent 的对话在 `youzi.db`。
- **Agent 只能提议**：移到废纸篓、跑命令、加进一键清理三种卡片（备份另有在硬盘上改名或挪一种），我点了才执行；含 sudo 的只给命令、不出「执行」。唯一例外是 `janitor/readonly.rs` 清单里的只读命令（不接管道、重定向、变量）：Agent 自己跑、直接看输出；加命令要确认它真的只读。清理、移到废纸篓、跑命令不进撤销；加、删一键清理的规则用 `with_youzi_undo`。能自己决定联网搜索。
- **备份**：要备份的文件任何程序和模型都不打开、不预览、不算校验码（复制和上传本身除外），只读名字和元信息。名字叫 VAULT 的（`~/Downloads/VAULT.sparsebundle`、移动硬盘上的 `VAULT/`）不列、不进、不备份、名字也不发给模型，Agent 查文件夹和只读命令也拦（`rules.rs`）；你自己也绝不读。硬盘上只加不删，改名走卡片；PikPak 只动它那个文件夹，多出来的、被换掉的挪进那里的 ARCHIVE，我点了才传。开发和测试用假 Mac 里编的「下载」和移动硬盘、rclone 拿本机目录当假云端；真硬盘、真云端先问我，真硬盘只读元信息。真实的文件夹名不写进文档、测试和提交，例子用编的。
- **受保护的地方**只在 `janitor/rules.rs` 写一份，卡片、一键清理、Agent 加的规则、柚子的文件工具箱（只进卡片，2026-12-10 我定）都查：Pomelo 的数据目录、钥匙串、`~/Documents/Studio/LLM`、Seeker 文件夹、个人网站文件夹里除了依赖和构建产物的东西、系统本身。能看、名字能发给模型；Agent 的卡片碰到它们标「受保护」、执行前再确认一次；一键清理永远不进。

## 界面规则

做界面的规矩只写在这里；视觉和控件表见 `docs/design.md`。

- 少写字照「最高原则」；列表行只放最必要的信息；只有一种东西的列表不写小标题。
- 先用现成的组件（`design.md`「控件」），不用细边框的原生输入框，不自己拼 `pm-*` 类名。我能挑图标的地方用图标库（`IconDialog` / `IconField` / `StoredIcon`，存成 `i:<键>`）。小按钮的名字用 `pm-tip-host` + `<Tip>`，纸签只写动作（记录名放 `IconButton` 的 `label`、纸签写 `tip`）。浮在字或按钮旁的卡用 `.pm-float` + `shared/fit.ts`（量了再摆，不出窗口；带标题的能拖，`useDragFit`）。弹窗用 `Modal`，自己写 `<dialog>` 的用 `shared/dialog.ts` 的 `showDialog`。改名都用 `InlineName`，不弹窗。
- 颜色只用变量（图表只用 `--chart-*`；新模块的颜色 `--module-<键>` 在那边的 `schemes/pomelo/tokens/targets.json` 定、同步过来，这边在 `app/modules.ts` 写 `color: "var(--module-<键>)"`）。字体只用 `font-sans`（不直接写 `Hannotate SC`）；柚子里读长文的地方（回答、译文、提示词）和见字如面正文用苹方 `font-reading`，是仅有的例外。便签（`.pm-note`）上用便签的墨色。
- 白卡照写 `rounded-card border bg-card`，在纸上自己变成手画卡。手画的边画在字下面一层：会滚、会裁的盒子外面一层画边、里面一层滚，能滚的区域用 `-m-1 … p-1`（套在手画的框里的滚动区不用负边距，上下留几像素，字才不会从框底穿出去）。拖动排序用鼠标事件（`shared/sortable`），不用浏览器自带的拖放。
- 动效只加减类名：先在 `ds.css` 里找零件，没有的回 visual-atelier 加，这边不写关键帧。
- 要点「保存」才存的草稿用 `useLeaveGuard`（`app/leave.tsx`）登记，离开那页会先问；侧边面板用 `usePanelSelection` 就已登记，面板的草稿用 `shared/draft.ts` 的 `useFollowingDraft`。
- 每一页、桌面和每个浮层都包 `shared/Oops.tsx`（浮层用 `look="layer"` 加 `onClose`，照 `App.tsx` 里贴纸簿的写法）；hook 不写在提前返回的后面；页面用 `usePageContext` 告诉柚子小窗现在在哪。
- 有焦点的输入框不能在窗口外面（WebKit 会把整个窗口的内容挪上去）：从窗口外滑进来的东西进了窗口再给焦点，滑走前先放开。
- 窗口是 WebKit：不放实时的 SVG 滤镜，整页大小的层不改 `z-index`、不反复新建；改了外框、纸、手画零件或动效，在 Safari 里量一遍流畅度。
- 外框照 `requirements.md`「界面外框」和 `design.md`「外框」；各模块自己的布局不动。普通模块的页面和面板里不放 AI 按钮（见 `requirements.md`「定位和原则」）；通往助手的入口放在那一栏标题右边（`Field` 的 `action` + `AssistAction`）。
- 样式只管自己：模块的规则写在自己的盒子下面或带自己的前缀，不写单个通用类名或只有元素打头的规则（css-lint 拦）。会滚的区域里只为裁切的盒子（截断的字、折起来的卡片、左滑才露出的按钮）用 `overflow: clip`，不用 `hidden`（WebKit 里会接走滚轮，ui-lint 的 wheel-trap 查；`truncate`、`line-clamp-*` 已在 `index.css` 改成 `clip`）。
- 改了界面跑 `node scripts/ui-lint.mjs`（要清零）和 `node scripts/hooks-lint.mjs`；改了写字的框（`shared/editor/`）、`bear.ts` 或它们的样式再跑 `node scripts/editor-lab.mjs --safari`。

## 文档规则

- **给我看的**：`README.md`、`CLAUDE.md`、`AGENTS.md`、`HANDOFF.md`、`docs/`。越短越好，通俗、全中文；只写现状、规则和决定，以及代码里看不出、删了会让开发变差的东西。不写变更历史、只为旧数据的说明、读代码就知道的做法和数字；各页的具体样子以代码为准。
- **不给我看的**：代码、注释、脚本、提交信息，按 Agent 效率最高的方式写；单个文件的细则写在它开头。
- **一件事只写在一处**，别处只写「见 `某文档`「某节」」：`README.md` 是什么、怎么用、数据在哪；`CLAUDE.md` 给 Agent 的规则和代码地图；`HANDOFF.md` 现状、没做完的、要留意的；`roadmap.md` 正在做的版本的 Phase、以后做什么、做完的大线；`requirements.md` 功能做什么、我的决定；`architecture.md` 做法和为什么；`schema.md` 表、字段和数据文件格式里代码看不出的约定；`design.md` 视觉、共用的摆法和控件；`testing.md` 怎么测。哪样变了就改哪份。

## 代码地图

只列目录名看不出来的入口；开头有规则摘要的文件先读开头。

- **Rust**（`src-tauri/src/`）：`modules/` 每个模块一个文件（`common.rs` 校验、日期、排序、`Tx`；`links.rs` 柚子链接，能链到新的一类在 `KINDS` 加一行；`tags.rs` 念念不忘和见字如面共用的 #标签；`kinds.rs` 可自定义的类型；`custom.rs` · `lists.rs` · `progress.rs` 五花八门和循序渐进）；`search/mod.rs` ⌘K 按字找，`search/query.rs` 意思相近、柚子的搜索和回想，`search/text.rs` 分词（改了把 `RULES` 加一）；`undo.rs` 撤销（SQLite session，两个库）；`secure.rs` 钥匙串、Touch ID、剪贴板；`print.rs` 见字如面导出的隐藏窗口；`canvas.rs` 有板有眼（问 bench，不存数据）；`dock.rs` 贴纸簿的实时小字；`mcp.rs` + `bin/pomelo-mcp.rs` MCP（本地只读；云端给 Muse，能写五个模块：`mcp/write.rs`）；`records/` 柚子和 Muse 共用的记录：种类、怎么写、怎么删。
- **柚子**（`youzi/`）：`mod.rs` 运行方式和后台循环；`provider.rs` 流式连接、记账（`provider/mock.rs` 模拟模型的总入口）；`runtime.rs` · `catalog.rs` 本机的向量、重排服务和模型清单；`embed.rs` · `rerank.rs` 调它们；`chat.rs` 对话的读写和命令（`chat/generate.rs` 生成循环、`host.rs` 工具分发、`runs.rs` 正在跑的回答）；`talk.rs` 主对话；`library.rs` 子对话；`context.rs` 上下文预算；`tidy.rs` · `recall.rs` 整理和回想；`tools/` 工具清单（`snapshots/` 各场合给的工具）；`act/` 提议和确认卡片；`own.rs` 自己做（定时任务、打开页面）；`delegate.rs` 委派；`skills/enginekit.rs` 引擎工具；`handbook.rs` 手册的数据；`data.rs` 查 Pomelo 数据（各模块的查询在 `data/`，简报和年度总结读的在 `data/digest.rs`、`year.rs`）；`work.rs` 改文件的卡片、保存为 Word，`fileundo.rs` 直接改文件的门槛、副本和撤销，`word.rs` 经编进来的 engine-word 生成和读 Word（保存为 Word、速查卡、Seeker 简历）；`drafts.rs` Excel、Word、PDF、文本工具箱的卡片（引擎的写工具先在临时文件夹改，回答结束时 `land` 写进去；`drafts/old.rs` 旧卡片转成新写法）；`scans.rs` 扫描件识别。助手在 `assistants/`（`janitor/` 里 `rules.rs` 类别、受保护和 VAULT，`fake.rs` 假 Mac，`readonly.rs` 只读命令，`backup/` 备份；`seeker/` 的内置简历模板在 `src-tauri/templates/`）。
- **界面**（`src/`）：`app/` 外壳（`App.tsx` 快捷键和例行检查、`tabs.tsx` 开着的页、`dock.ts` 贴纸簿（代码里还叫模块坞）、`modules.ts` 模块和子页的登记）；`print/`、`capture/` 是 Vite 的另两个入口（打印页、速记小窗；小窗要 `startHand()`）；`modules/articles/`（`bear.ts` Bear 的写法怎么画（导出、打印、预览），`render.ts` 公式代码流程图和打印页共用，`swipe.ts` 双指滑动改了跑 `scripts/swipe-sim.mjs`）；`modules/youzi/`（`handbook/` 手册一章一个文件、`nav.ts` 跳进手册用 `useYouziNav`；`ChatView.tsx` · `conversation.tsx` · `useChat.tsx` 对话；`ModelMenu.tsx` 的 `ProfilePicker`）；书影游共用 `shared/collection/`；`shared/editor/` 写字的框（`LiveText` 底子，新模块要写字用 `LiteEditor`）；`shared/links/` 柚子链接（改了能被链到的东西调 `linksChanged`）。几处共用的：`youzi/SideSetup.tsx`（子对话配置卡、手册模板、卡片上的「改」）、`youzi/templateEditor.ts` 和 `capture/CapturePrompts.tsx`（提示词模板，手册和速记小窗同一份）、`youzi/assistants/translator.tsx`（和速记小窗）；`assistants/seekerJobs.tsx` 让模型调用离开页面也跑完。
- **见字如面的正文**（原生，Swift，做法见 `docs/architecture.md`「见字如面的写字框（原生）」）：`native/editor/Sources/`（`Document/` 原文和撤销、`Parse/` 读 Markdown、`Table/` 表格、`View/` 视图和手感、`Bridge/` 和 Rust、网页说话），`native/editor/Lab`、`native/keys` 是测试用的小样和发按键的；Rust 那半 `src-tauri/src/native_editor/`；网页那半 `src/modules/articles/Native*.tsx`、`native*.ts`，借网页画公式的窗口 `src/render/`。
- **测试和脚本**：`src/dev/mockIpc.ts` 浏览器里的模拟后端的入口（新命令加进那个模块的 `*Mock.ts`，共用的编号、类型、撤销在 `mockCore.ts`，柚子的在 `youzi*Mock.ts`；`janitorMock` 由 Rust 扫假 Mac 生成、`atlasMock` 由 `scripts/atlas-mock.mjs` 生成）；`src/dev/` 里还有流畅度、写字框自测和 Safari 遥控（见 `docs/testing.md`）。`scripts/resume-templates.ts` 生成内置简历模板。界面原型在 `prototype/ui-rN/`（不进 Git）。

## 新增一个模块

1. 新增 migration，加进 `db.rs` 的 `MIGRATIONS`
2. 写 `src-tauri/src/modules/xxx.rs`（参考 `jobs.rs`），在 `mod.rs`、`lib.rs` 注册；写导出再导入的往返测试
3. 需要「类型」：在 `kinds.rs` 的 `TABLES` 加一行（列名必须叫 `kind_id`），默认值写进 migration
4. `transfer.rs` 加一个 `Payload`（含 `kind_modules`），格式版本加一；`search/sources.rs` 加要搜的字段，页面用 `useOpenRequest` 打开搜到的记录；要上首页的在 `home.rs` 加一块；柚子要能查的在 `youzi/data.rs` 加查询
5. 前端：`src/modules/xxx/`，在 `app/modules.ts`、`main.tsx` 注册，`app/dock.ts` 的 `DEFAULT` 里定它在贴纸簿哪个分类；有子页的在 `modules.ts` 写 `subs`、页面用 `useSubPage`；模块颜色和贴纸回 visual-atelier 加；命令和示例数据写一份 `src/dev/xxxMock.ts`、接进 `mockIpc.ts`；页面用 `usePageContext`
6. 更新文档

五花八门、循序渐进建的模块不走这一步。

## 常用命令和验证

| 命令 | 作用 |
|---|---|
| `pnpm check` | 样式不串 + 类型检查 + 双指滑动的模拟 + 写字的框的测试台 + 原生编辑器和对拍 + Rust 测试，每次改完都要跑 |
| `pnpm app:dev` · `pnpm app:build` | 运行开发版 · 只打包不安装 |
| `pnpm app:install` | 打包并装进「应用程序」（什么时候装见「工作方式」） |
| `pnpm clean:build` | 清编译缓存（超过 20 GB 时自动清；别改回带调试信息的编译设置） |

- 界面用 Bash 后台跑 `pnpm dev`，再开 `ui-mock` 的 `http://localhost:1420/?mock`；`?mock` 不走 Rust，新加或改了 Rust 命令的页面还要在打包版里用临时数据目录点一次（不用 osascript 碰 System Events）。其余见 `docs/testing.md`。

## 环境

- macOS，Apple M3，18 GB 内存。Node 24、pnpm（`~/Library/pnpm/bin`）、Rust（`~/.cargo/bin`），非交互终端里先加进 PATH。
- 辅助脚本用 TypeScript（Node），不引入 Python。
