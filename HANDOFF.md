# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。

## 现在

- **正式版是 2.1.7**（12-20 装）：钉 agent-engine `v1.6.0`，装着的 `engine` 也是 1.6.0。没有新 migration，旧数据不变。只多了一样：对话里带着 .pptx 时预带引擎的 `ppt_read`、`ppt_find`（PPT 别的工具 pomelo 默认关着，`engine callers` 看）。
- **工具**（规范正本是引擎的 `docs/tool-spec.md`）：主对话常驻 32 件、约 8,700 token（上限 9,000），低频的和引擎工具箱进 `pomelo_tools` 的目录、用前按名加载；小窗只带核心和当前页那个模块的查和写。旧工具名（旧消息、你改过的提示词、你的技能、没确认的卡片）照旧认。
- **引擎的开关**在引擎的共用账本里，不在仓库里（`engine callers` 看）。12-17 在这台 Mac 上给 pomelo 打开了改文件的 14 个：`pdf_edit`、`pdf_redact`、`pdf_searchable`、`pdf_compose_images`、`pdf_assemble`、`pdf_split`、`txt_edit`、`word_format`、`word_style`、`word_clean`、`word_compare`、`word_note`、`word_ref`、`word_math_edit`。`web_search` 和 OpenAlex 的四个关着。换机器、清了账本要重开（`engine callers set pomelo <工具> on`）。
- **本机服务**（`~/Documents/Studio/LLM`，MLX 的向量、重排）：Pomelo 打开时没起就启动，退出时不停（Pith 也要用）；手册「服务」里留着启停。
- **视觉方案** Pomelo `1.0.5`（atelier tag `pomelo-v1.0.5`；Atlas 的设计 Tabloid 1.1.2，认日元）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。

## 没做完的

1. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

## 要留意

- **PPT（2.1.7）**：`ppt_read`、`ppt_find` 没在真模型上试过（测试经装着的 `engine` 读、找过样本）。它们跟着「文件」技能、只在这一问带着 .pptx 时给；知识库里的 .pptx 照旧只有 Pomelo 自己切的段。PPT 的写工具 pomelo 默认关着：以后在 `engine callers` 打开了，也只在带着 .pptx 时才给，`ppt_create` 没接「不带文件也能新建」（Excel、Word 的 `FROM_NOTHING` 那样），要用先补这一处。
- **刚装新 `engine` 后第一遍 `pnpm check`** 里两条经引擎找 PDF 的测试没成（`finds_traditional_across_lines_and_on_scans`、`an_attached_pdf_is_read_with_the_pdf_tools_and_cited_by_page`），之后三遍全过、单独跑也过，没抓到引擎交回的错；再出现就单独跑这两条看。
- **2.1.6 没用真模型走过的**（测试和模拟都过了）：导入账单的回复多了一栏「哪几行不是交易」（`nonTransactions`），没读成的块和漏掉的行会自己再读一次，多花一两次请求；柚子改备注、币种、任务标题这些新能改的项目；各助手的回复写到一半断了、被审核拦下，现在当作没成、说明原因，以前会当成写完了。
- **按需加载**：加载过哪些记在 `run_queries`（`pomelo_tools` / `loaded`，预带的那条不显示），重开、切分支照它恢复，整理后掉出窗口的自己卸载。真模型验过主对话（`real_loading`，编的数据；DeepSeek Flash、Sonnet 各五句）：建定时任务、开子对话、新建 Excel 都先加载再调，记账、查投递直接调。**没用真模型走过的**：带附件的预带、小窗、定时任务和 Worker 的加载、整理后卸载。正式版里柚子要是说「没有这个功能」，多半是没去翻目录，改 `prompts.rs` 的底线那一句或 `tools/load.rs` 里那件的目录行。
- **带齐四类附件时**工具定义比基础多约 5,750 token（13 件读工具 4,636，加上目录从 6 行长到 50 多行的 1,128）；预算测试照这个数卡（`tools::tests::main_tool_budget`）。
- **你的技能里只勾了一个旧的写工具**（如「新任务」）：现在给的是合并后的那件，新建和修改都能提议（原来只能新建）。
- **2.1.4 没在真东西上试过的**（测试和模拟都过了）：
  - 表格：鼠标、触控板拖列宽和横向滚动的手感；导出 Word、PDF 里表格的样子。
  - ⌘A 之后直接用输入法打字换掉整篇：拼字是 WebKit 自己换的，只换它选得上的那部分，开头或结尾是表格时那一行的竖线会留下（删除、粘贴、打英文、复制没这个问题）。
  - 柚子合并、改名后的工具（`pomelo_memory`、`pomelo_schedule`、`pomelo_qbank`、`pomelo_find_work`），真模型会不会照 `action`、`category`、`kind` 调；不对就改 `tools/mod.rs` 里的说明。
  - PDF、文本的改文件工具和 `web_tavily` 经引擎的真路；Pub2MD 查术语改走 `web_tavily` 只编译过。
- **写字的框里画出来的小东西都不可选**（`.ar-text [data-pv]` 的 `user-select: none`）：可选的不可编辑单元落在框的最开头或最末尾，WebKit 的 ⌘A 就只剩一个光标。新加的预览单元照 `bear.ts` 的 `pv()` 写就带上了。
- **Safari 的测试台**要 Safari 真在最前面、看得见才交结果；站主在用电脑时会被切到后面，两分钟超时不等于卡死，等空了再跑。
- **测试真调装着的 `engine`**（要 1.6.0 以上）；引擎出了新版先装新的 `engine` 再跑 `pnpm check`。
- **离开前问一句**包的是 react-router 的 `UNSAFE_NavigationContext`（`app/leave.tsx`）：升 react-router 后在 `?mock` 里改一个面板再换页，看还问不问。新加要点「保存」的编辑记得 `useLeaveGuard`。
- **清理附件**：正式版移到系统废纸篓（按原来的名字），开发版、测试和临时数据目录的打包版移进数据目录的 `attachments-trash/`；库里那一行留着（「不在这台 Mac 上」），编号不重用，同一个文件再加进来接回原来那一行。
- **云端 MCP**：elenskye.com 的 DNS 在 Cloudflare，`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。只认 Muse 的登录回跳（`MUSE_HOSTS`）。
- **重排一次排 25 条，长的慢**：候选每条 40 token 左右 0.4 秒，120 token 1 秒，240 token（知识库的一块）2.2 秒，600 token 8 秒。门槛（`rerank::FLOOR`、`search/query.rs` 的 `SURE`、`memory.rs` 的 `USE_MIN`）只用编的 64 段、18 问量过，用下来不准再调。
- **本机服务的测试**：`POMELO_REAL_LLM=1` 跑 `real_*` 那几条（真的启停，跑之前正式版别开着）。LLM 那边的 Python 环境里是绝对路径，文件夹再搬要照 `INSTALLATION.md` 重装环境。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 二十秒、全写出，花费是 max 的 1/16。
