# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。

## 现在

- **正式版是 2.1.4**（12-17 装）：钉 agent-engine `v1.5.1`，装着的 `engine` 也是 1.5.1。没有新 migration，旧数据不变。
- **引擎的开关**在引擎的共用账本里，不在仓库里（`engine callers` 看）。12-17 在这台 Mac 上给 pomelo 打开了改文件的 14 个：`pdf_edit`、`pdf_redact`、`pdf_searchable`、`pdf_compose_images`、`pdf_assemble`、`pdf_split`、`txt_edit`、`word_format`、`word_style`、`word_clean`、`word_compare`、`word_note`、`word_ref`、`word_math_edit`。`web_search` 和 OpenAlex 的四个关着。换机器、清了账本要重开（`engine callers set pomelo <工具> on`）。
- **本机服务**（`~/Documents/Studio/LLM`，MLX 的向量、重排）：Pomelo 打开时没起就启动，退出时不停（Pith 也要用）；手册「服务」里留着启停。
- **视觉方案** Pomelo `1.0.4`（atelier tag `pomelo-v1.0.4`；Atlas 的设计 Tabloid 1.1.1）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。

## 没做完的

1. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

## 要留意

- **2.1.4 没在真东西上试过的**（测试和模拟都过了）：
  - 表格：鼠标、触控板拖列宽和横向滚动的手感；导出 Word、PDF 里表格的样子。
  - ⌘A 之后直接用输入法打字换掉整篇：拼字是 WebKit 自己换的，只换它选得上的那部分，开头或结尾是表格时那一行的竖线会留下（删除、粘贴、打英文、复制没这个问题）。
  - 柚子合并、改名后的工具（`pomelo_memory`、`pomelo_schedule`、`pomelo_qbank`、`pomelo_find_work`），真模型会不会照 `action`、`category`、`kind` 调；不对就改 `tools/mod.rs` 里的说明。
  - PDF、文本的改文件工具和 `web_tavily` 经引擎的真路；Pub2MD 查术语改走 `web_tavily` 只编译过。
- **写字的框里画出来的小东西都不可选**（`.ar-text [data-pv]` 的 `user-select: none`）：可选的不可编辑单元落在框的最开头或最末尾，WebKit 的 ⌘A 就只剩一个光标。新加的预览单元照 `bear.ts` 的 `pv()` 写就带上了。
- **Safari 的测试台**要 Safari 真在最前面、看得见才交结果；站主在用电脑时会被切到后面，两分钟超时不等于卡死，等空了再跑。
- **测试真调装着的 `engine`**（要 1.5.1 以上，旧的不认 `caller`）；引擎出了新版先装新的 `engine` 再跑 `pnpm check`。
- **离开前问一句**包的是 react-router 的 `UNSAFE_NavigationContext`（`app/leave.tsx`）：升 react-router 后在 `?mock` 里改一个面板再换页，看还问不问。新加要点「保存」的编辑记得 `useLeaveGuard`。
- **清理附件**：正式版移到系统废纸篓（按原来的名字），开发版、测试和临时数据目录的打包版移进数据目录的 `attachments-trash/`；库里那一行留着（「不在这台 Mac 上」），编号不重用，同一个文件再加进来接回原来那一行。
- **云端 MCP**：elenskye.com 的 DNS 在 Cloudflare，`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。只认 Muse 的登录回跳（`MUSE_HOSTS`）。
- **重排一次排 25 条，长的慢**：候选每条 40 token 左右 0.4 秒，120 token 1 秒，240 token（知识库的一块）2.2 秒，600 token 8 秒。门槛（`rerank::FLOOR`、`search/query.rs` 的 `SURE`、`memory.rs` 的 `USE_MIN`）只用编的 64 段、18 问量过，用下来不准再调。
- **本机服务的测试**：`POMELO_REAL_LLM=1` 跑 `real_*` 那几条（真的启停，跑之前正式版别开着）。LLM 那边的 Python 环境里是绝对路径，文件夹再搬要照 `INSTALLATION.md` 重装环境。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 二十秒、全写出，花费是 max 的 1/16。
