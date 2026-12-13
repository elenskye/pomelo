# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。

## 现在

- **正式版是 2.1.3 里只带修复的那份**（12-13 装）：从 2.1.2（`65504e9`）加见字如面、附件和草稿的修复打的包，钉 agent-engine `v1.2.1`，装着的 `engine` 也是 1.2.1，不含下一条引擎那一半。没有新 migration，旧数据不变。
- **2.1.3 引擎那一半做完、没装**（12-13，agent-engine 1.3.0 第 3 期的会话做的）：`src-tauri/Cargo.toml` 用 `[patch]` 指本机的 agent-engine 1.3.0；读清单、调用都交 `caller: "pomelo"`，`MIN_VERSION` 1.3.0；柚子代码里不再挡改文件的工具，给不给看引擎的开关（默认值就是原来给的那些，看不出差别）；还接不了的（PDF 的几个、`txt_edit`、`word_format`、`word_style`、`word_clean`、`word_compare`）开了也只回模型一句「还接不了」、文件不动。**等 agent-engine `v1.3.0` 推上去**（Pith 3.1.0 收尾时打）：改回钉 tag、装 `engine` 1.3.0，再做升级测试、从 main 装完整的 2.1.3。在那之前别装新 `engine`：正式版读清单不交 `caller`，会被当成「其他」，Mathpix、Tavily 会从清单里消失。
- **本机服务**（`~/Documents/Studio/LLM`，MLX 的向量、重排）：Pomelo 打开时没起就启动，退出时不停（Pith 也要用）；手册「本机服务」里留着启停。
- **视觉方案** Pomelo `1.0.4`（atelier tag `pomelo-v1.0.4`；Atlas 的设计 Tabloid 1.1.1）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。

## 没做完的

1. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。
2. **离开页面就丢的草稿**（12-13 排查出来、没改，怎么改等站主定）：要点「保存」的地方（呦呦漫游的作品、各页和站点信息，书影游、求职、记账、待办的侧边面板）和念念不忘（新便签没存的字和附件；正在改的便签被点标签、筛选、搜索换出列表；「转成待办」的面板）离开那一页就没了，不提醒。
3. **排查出来的小毛病**（没改）：手册里失焦才存的框，直接离开页面那一下不存；`useAutosave` 没等存成功就算存过、几次保存不排队；侧边面板的草稿只在打开时取一次，底下的记录变了不跟；便签保存途中打的字、提醒开关和标签多选连点的先后；导入的两个同名不同内容的文件会连到同一张图（`import.rs` 的 `Files::keep`）；附件链接的名字里有 `]`、叫 `#1.pdf` 这样的名字画不对。

## 等站主做的

- **推送**这一轮的提交。
- **定「离开页面就丢的草稿」怎么改**（上面第 2 条）：离开前问一句，还是把草稿留着回来接着写。

## 要留意

- **2.1.3 要 1.3.0 以上的 `engine`**（旧的不认 `caller`，柚子就没有引擎工具）。测试真调 `engine`：现在用 `ENGINE_BIN=<agent-engine>/target/release/engine`（见 `docs/testing.md`）；不带它跑 `pnpm check`，`drafts`、`enginekit` 和一条 PDF 对话的测试共 24 条会失败（装着的是 1.2.1）。
- **清理附件**：正式版移到系统废纸篓（按原来的名字），开发版、测试和临时数据目录的打包版移进数据目录的 `attachments-trash/`；库里那一行留着（「不在这台 Mac 上」），编号不重用，同一个文件再加进来接回原来那一行。旧的导入里名字带不间断空格的附件页面上画不出来，但保存不会再把它断开。
- **偶尔失败的测试**：`drafts::tests::an_open_workbook_waits_for_a_click_and_is_refused_while_still_open` 在整套里失败过一次（`written.undoable` 是 false），单跑、重跑都过，原因没查到；再遇到就查 `work::edit_of` 里 `undoable` 那几个条件。
- **云端 MCP**：elenskye.com 的 DNS 在 Cloudflare，`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。只认 Muse 的登录回跳（`MUSE_HOSTS`）。
- **重排一次排 25 条，长的慢**：候选每条 40 token 左右 0.4 秒，120 token 1 秒，240 token（知识库的一块）2.2 秒，600 token 8 秒。门槛（`rerank::FLOOR`、`search/query.rs` 的 `SURE`、`memory.rs` 的 `USE_MIN`）只用编的 64 段、18 问量过，用下来不准再调。
- **本机服务的测试**：`POMELO_REAL_LLM=1` 跑 `real_*` 那几条（真的启停，跑之前正式版别开着）。LLM 那边的 Python 环境里是绝对路径，文件夹再搬要照 `INSTALLATION.md` 重装环境。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 二十秒、全写出，花费是 max 的 1/16。
