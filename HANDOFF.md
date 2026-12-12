# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。

## 现在

- **正式版是 2.1.2**（12-12 装，钉 agent-engine `v1.2.1`，装着的 `engine` 也是 1.2.1）。没有新 migration，旧数据不变。装完没再打开，要站主自己开一次。
- **本机服务**（`~/Documents/Studio/LLM`，MLX 的向量、重排）：Pomelo 打开时没起就启动，退出时不停（Pith 也要用）；手册「本机服务」里留着启停。
- **视觉方案** Pomelo `1.0.4`（atelier tag `pomelo-v1.0.4`；Atlas 的设计 Tabloid 1.1.1）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。

## 没做完的

1. **打包版里还没点过的**（别的 12-12 用 2.1.2 的包配临时数据目录、模拟模型点过了）：
   - 改一份 .md 再撤销、一条回答对同一份文件改两步：模拟模型没有这两种说法，只有 Rust 测试。
   - Rater 速查卡、Seeker 简历在 Word 里看一遍（`youzi/word.rs` 换成 engine-word 之后；Rust 测试比过结构和样式，保存为 Word 的那份看过了）。
   - 站主在真桌面上：新建一份试一次撤销（真的移到废纸篓）；在 Word 里真开着一份再让柚子改。
   - 怎么点：`open -n --env POMELO_DATA_DIR=<临时目录> <包>`（先确认正式版没在跑）。模拟模型认「把 预算.xlsx 的 B2 改成 3200」「把 简历.docx 第 2 段「这一段开头几个字」改成 …」「存成 Excel 存到「<文件夹>」」，文件先加成附件；系统临时目录里的文件才直接改，旁边放一个 `~$文件名` 就算开着。
2. **云端 MCP 的隧道自己重连**（`mcp/remote.rs` 的 `keep_tunnel`）只有测试，没在真隧道上断一次看它回来；站主打开正式版后看手册「MCP」里是不是连上了。
3. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

## 等站主做的

- **打开一次正式版**：顺带把云端 MCP 的隧道接回来（以后开机没网时它自己会再试）。
- **告诉 Pith 的会话**：LLM 文件夹在 `~/Documents/Studio/LLM`，清单是第 3 版，重排默认 25 条；服务现在常驻，谁用谁启动、都不停（见它的 `INSTALLATION.md`）。
- **推送**这一轮的提交。

## 要留意

- **改、建 Excel 和 Word 要装着 1.2.0 以上的 `engine`**；装的比这旧时柚子对 Excel、Word 只能读。`drafts` 的测试真调装好的 `engine`，旧的就跳过（`ENGINE_BIN=<新构建的 engine>` 才真跑，见 `docs/testing.md`）。
- **测试里的引擎清单比装好的少**：`enginekit::built_in_manifest` 只有 PDF 和 Excel，装好的还有 Word、文本的；`the_chat_tool_set_fits_the_mock_window` 量的是前者。要量准得把 engine-word 的清单也编进测试（快照会大变）。
- **云端 MCP**：elenskye.com 的 DNS 在 Cloudflare，`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。只认 Muse 的登录回跳（`MUSE_HOSTS`）。
- **重排一次排 25 条，长的慢**：候选每条 40 token 左右 0.4 秒，120 token 1 秒，240 token（知识库的一块）2.2 秒，600 token 8 秒。门槛（`rerank::FLOOR`、`search/query.rs` 的 `SURE`、`memory.rs` 的 `USE_MIN`）只用编的 64 段、18 问量过，用下来不准再调。
- **本机服务的测试**：`POMELO_REAL_LLM=1` 跑 `real_*` 那几条（真的启停，跑之前正式版别开着）。LLM 那边的 Python 环境里是绝对路径，文件夹再搬要照 `INSTALLATION.md` 重装环境。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 二十秒、全写出，花费是 max 的 1/16。
