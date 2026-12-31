# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。要站主验收的在云端的验收清单，不在这里。

## 现在

- **正式版是 2.2.8**：见字如面只有原生的写字框，别处都用网页的，不再互换。
- **引擎的开关**在引擎的共用账本里，不在仓库里（`engine callers` 看）。这台 Mac 上给 pomelo 打开了 23 个：`pdf_edit`、`pdf_redact`、`pdf_searchable`、`pdf_compose_images`、`pdf_assemble`、`pdf_split`、`txt_edit`、`word_format`、`word_style`、`word_clean`、`word_compare`、`word_note`、`word_ref`、`word_math_edit`、`image_prep`、`image_render_svg`、`audio_prep`，和 PPT 的 `ppt_template_info`、`ppt_create`、`ppt_edit`、`ppt_object`、`ppt_chart`、`ppt_pages`。付费的联网工具打开了也不给柚子；云端转写（`audio_transcribe_cloud`）引擎默认就开着，柚子有 Key 才有它。换机器、清了账本要重开（`engine callers set pomelo <工具> on`）。
- **视觉方案** Pomelo `1.0.5`（atelier tag `pomelo-v1.0.5`；Atlas 的设计 Tabloid 1.1.2）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。
- **云端 MCP**：elenskye.com 的 DNS 在 Cloudflare，`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。

## 没做完的

1. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

## 要留意

- **关机时的「没存上」没真的关过机试**：走的是和 ⌘Q、程序坞退出同一个入口，那两个在打包版里验过。
- **加密文章「存不上」又碰上自动上锁，三种极少见的不修**（站主定）：①那一篇随后被彻底删除，稿子没地方打开，只在退出时提到；②主密码换过，稿子解不开，每次打开提示一次，直到退出；③正卡着时又恢复备份，新放的附件可能指到别的文件。
- **`~/Applications` 里的 Pomelo Editor Lab、Pomelo Keys 留着**，测原生写字框用（一直要用，不删），Keys 有「辅助功能」授权（重编要用同一个签名、放同一个位置，不然得重新授权）。每次跑之前问站主借键盘。
- **柚子删东西**（`pomelo_delete`）和补的写工具只用模拟的模型测过，真模型会不会照查到的编号点名、该用条件还是点名，用下来不准改 `act/delete.rs` 的说明。常驻工具卡在 9000 的预算线上（现 8998），「写书影游」因此改成按需加载，再往常驻里加先要腾地方。
- **柚子链接认的是哪一篇**记在 `links` 表（规则在 `links.rs` 开头）。一篇正文里同一个名字只认一个；加密的文章锁着时，它链到的书影游改了名，解密后那条链接是「找不到」，再改回原名也不接上。
- **完成时间**：上一层跟不跟着子任务走，看它的日子是不是正好等于最晚做完的子任务那天，没记「是不是手填的」；手填的日子碰巧和子任务同一天，之后也会跟着走。
- **柚子说「没有这个功能」**多半是没去翻按需加载的目录：改 `prompts.rs` 的底线那一句，或 `tools/load.rs` 里那件工具的目录行。
- **云端转写**没真的上传过：报价、问卡片、记账用编的引擎结果测过，真的等站主在正式版里试一次。
- **`ppt_pages`**（看页图，借 PowerPoint 或 Keynote）只在正式版里有，没在真机上看过。
- **刚装新 `engine` 后第一遍 `pnpm check`** 里两条经引擎找 PDF 的测试偶尔不成（`finds_traditional_across_lines_and_on_scans`、`an_attached_pdf_is_read_with_the_pdf_tools_and_cited_by_page`），再跑就过；再出现就单独跑这两条看。引擎出了新版先装新的 `engine` 再跑 `pnpm check`；共用的那个还没换时，用 `ENGINE_BIN=<新版的路径>` 单给测试指一份。
- **原生写字框的测试怕机器忙**：打包、编译同时跑时，要等图的（`files: one picture under two names`）会等超时，`random view 1/4` 也出过一次（宽度 700 对 684，原因没查到）。单独跑过就不是真的坏。
- **写字的框里画出来的小东西都不可选**：可选的不可编辑单元落在框的最开头或最末尾，WebKit 的 ⌘A 就只剩一个光标。
- **重排的门槛**（`rerank::FLOOR`、`search/query.rs` 的 `SURE`、`memory.rs` 的 `USE_MIN`）只用编的 64 段、18 问量过，用下来不准再调。重排一次 25 条，候选越长越慢（一块知识库的字约 2 秒）。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、还常写不出摘要；xhigh 二十秒、全写出。
