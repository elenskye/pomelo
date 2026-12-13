# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。

## 现在

- **正式版是 2.1.2**（12-13 重装，钉 agent-engine `v1.2.1`，装着的 `engine` 也是 1.2.1）。没有新 migration，旧数据不变。2.1.2 的验收清单 12-13 在正式版真实窗口里走完了。
- **2.1.3 做完、没装**（12-13，agent-engine 1.3.0 第 3 期的会话做的）：`src-tauri/Cargo.toml` 用 `[patch]` 指本机的 agent-engine 1.3.0；读清单、调用都交 `caller: "pomelo"`，`MIN_VERSION` 1.3.0；柚子代码里不再挡改文件的工具，给不给看引擎的开关（默认值就是原来给的那些，看不出差别）；还接不了的（PDF 的几个、`txt_edit`、`word_format`、`word_style`、`word_clean`、`word_compare`）开了也只回模型一句「还接不了」、文件不动。**等 agent-engine `v1.3.0` 推上去**（Pith 3.1.0 收尾时打）：改回钉 tag、装 `engine` 1.3.0，再做升级测试、装正式版。在那之前别装新 `engine`：2.1.2 读清单不交 `caller`，会被当成「其他」，Mathpix、Tavily 会从清单里消失。
- **本机服务**（`~/Documents/Studio/LLM`，MLX 的向量、重排）：Pomelo 打开时没起就启动，退出时不停（Pith 也要用）；手册「本机服务」里留着启停。
- **视觉方案** Pomelo `1.0.4`（atelier tag `pomelo-v1.0.4`；Atlas 的设计 Tabloid 1.1.1）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。

## 没做完的

1. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

## 等站主做的

- **告诉 Pith 的会话**（做过就删）：LLM 文件夹在 `~/Documents/Studio/LLM`，清单是第 3 版，重排默认 25 条；服务现在常驻，谁用谁启动、都不停（见它的 `INSTALLATION.md`）。
- **柚子「子对话」里的「新的子对话」**是 12-13 验收用的，留着没删，不要了自己删。验收出的速查卡和两份简历在「下载/v2.1.2 验收/」。
- **推送**这一轮的提交。

## 要留意

- **2.1.3 要 1.3.0 以上的 `engine`**（旧的不认 `caller`，柚子就没有引擎工具）。测试真调 `engine`：现在用 `ENGINE_BIN=<agent-engine>/target/release/engine`（见 `docs/testing.md`）。
- **偶尔失败的测试**：`drafts::tests::an_open_workbook_waits_for_a_click_and_is_refused_while_still_open` 在整套里失败过一次（`written.undoable` 是 false），单跑、重跑都过，原因没查到；再遇到就查 `work::edit_of` 里 `undoable` 那几个条件。
- **云端 MCP**：elenskye.com 的 DNS 在 Cloudflare，`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。只认 Muse 的登录回跳（`MUSE_HOSTS`）。
- **重排一次排 25 条，长的慢**：候选每条 40 token 左右 0.4 秒，120 token 1 秒，240 token（知识库的一块）2.2 秒，600 token 8 秒。门槛（`rerank::FLOOR`、`search/query.rs` 的 `SURE`、`memory.rs` 的 `USE_MIN`）只用编的 64 段、18 问量过，用下来不准再调。
- **本机服务的测试**：`POMELO_REAL_LLM=1` 跑 `real_*` 那几条（真的启停，跑之前正式版别开着）。LLM 那边的 Python 环境里是绝对路径，文件夹再搬要照 `INSTALLATION.md` 重装环境。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 二十秒、全写出，花费是 max 的 1/16。
