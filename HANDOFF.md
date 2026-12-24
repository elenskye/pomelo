# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。要站主验收的在云端的验收清单，不在这里。

## 现在

- **正式版是 2.2.0**：见字如面默认用原生的写字框，「见字如面 · 设置」的「写字框」能切回旧的。站主还要用它日常写几天，记在验收清单里。
- **引擎的开关**在引擎的共用账本里，不在仓库里（`engine callers` 看）。这台 Mac 上给 pomelo 打开了出文件的 17 个：`pdf_edit`、`pdf_redact`、`pdf_searchable`、`pdf_compose_images`、`pdf_assemble`、`pdf_split`、`txt_edit`、`word_format`、`word_style`、`word_clean`、`word_compare`、`word_note`、`word_ref`、`word_math_edit`、`image_prep`、`image_render_svg`、`audio_prep`。云端转写没接，付费的联网工具打开了也不给柚子。换机器、清了账本要重开（`engine callers set pomelo <工具> on`）。
- **视觉方案** Pomelo `1.0.5`（atelier tag `pomelo-v1.0.5`；Atlas 的设计 Tabloid 1.1.2）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。
- **云端 MCP**：elenskye.com 的 DNS 在 Cloudflare，`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。

## 没做完的

1. **原生写字框**：①听写没验过（要真人说话）；②两处只碰上过一次、没找到原因，原文都没坏：一次 12 分钟的随机写字里一张 46 行的表画高了一行；「图和公式晚到」有一次没滚到指定的行；③几百个换行的长格子整格做成柚子链接要好几秒。
2. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

## 要留意

- **关机时的「没存上」没真的关过机试**：走的是和 ⌘Q、程序坞退出同一个入口，那两个在打包版里验过。
- **旧写字框的两处老毛病不修**（站主定，等它删掉）：存不上时碰到自动上锁会丢字；存不上期间别处改了那一篇，会被盖掉。
- **加密文章「存不上」又碰上自动上锁，三种极少见的不修**（站主定）：①那一篇随后被彻底删除，稿子没地方打开，只在退出时提到；②主密码换过，稿子解不开，每次打开提示一次，直到退出；③正卡着时又恢复备份，新放的附件可能指到别的文件。
- **`~/Applications` 里的 Pomelo Editor Lab、Pomelo Keys 留着**，测原生写字框用，Keys 有「辅助功能」授权（重编要用同一个签名、放同一个位置，不然得重新授权）。每次跑之前问站主借键盘；什么时候删见 `docs/roadmap.md`「以后」。
- **不开思考的模型偶尔还会「嘴上做了」**：历史里补了前几轮做成的动作（`context.rs` 的 `with_lookups`）后，DeepSeek Flash 不开思考连着改删，定时任务 4 次全对，记忆本的删除 5 次里还有 1 次没调工具就说删了（`real_scenes`，`POMELO_SCENE=memory,schedule`）。再要治本得把真的工具调用和结果放回历史。
- **柚子说「没有这个功能」**多半是没去翻按需加载的目录：改 `prompts.rs` 的底线那一句，或 `tools/load.rs` 里那件工具的目录行。
- **PPT 的写工具** pomelo 默认关着；在 `engine callers` 打开了也只在带着 .pptx 时才给，`ppt_create` 没接「不带文件也能新建」（Excel、Word 的 `FROM_NOTHING` 那样），要用先补这一处。
- **刚装新 `engine` 后第一遍 `pnpm check`** 里两条经引擎找 PDF 的测试偶尔不成（`finds_traditional_across_lines_and_on_scans`、`an_attached_pdf_is_read_with_the_pdf_tools_and_cited_by_page`），再跑就过；再出现就单独跑这两条看。引擎出了新版先装新的 `engine` 再跑 `pnpm check`。
- **写字的框里画出来的小东西都不可选**（`.ar-text [data-pv]`）：可选的不可编辑单元落在框的最开头或最末尾，WebKit 的 ⌘A 就只剩一个光标。新加的预览单元照 `bear.ts` 的 `pv()` 写。
- **重排的门槛**（`rerank::FLOOR`、`search/query.rs` 的 `SURE`、`memory.rs` 的 `USE_MIN`）只用编的 64 段、18 问量过，用下来不准再调。重排一次 25 条，候选越长越慢（一块知识库的字约 2 秒）。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、还常写不出摘要；xhigh 二十秒、全写出。
