# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。要站主验收的在云端的验收清单，不在这里。

## 现在

- **正式版是 2.1.7**。**正在做 2.2.0**（原生编辑器）：Phase 1–4 做完，第 1–4 关全过；见字如面里默认还是旧写字框，原生的藏在 `POMELO_NATIVE=1` 后面（加密的文章还用旧的）。**Phase 5 的代码写完、不用键盘的检查全过**，差最后一遍真键盘和打包版里的附件，见「没做完的」。
- **main 上的 2.2.0 比正式版多几处修复**（见字如面存盘失败不切篇、导出 Word 的表格、粘贴截图出两张、导出丢掉第一行的表头或图片、分隔行只有一根横线的表格不认、记号收不回去、拼字中 ⌘Z、各种写字框的撤销改成一段一段、退出前先存完、迟到的保存写进另一篇、新建重试多出一篇、表格里的 `<br>` 换行；柚子查满轮数的空回答和历史里带做成的动作），站主说先不装（12-22）。
- **引擎的开关**在引擎的共用账本里，不在仓库里（`engine callers` 看）。这台 Mac 上给 pomelo 打开了改文件的 14 个：`pdf_edit`、`pdf_redact`、`pdf_searchable`、`pdf_compose_images`、`pdf_assemble`、`pdf_split`、`txt_edit`、`word_format`、`word_style`、`word_clean`、`word_compare`、`word_note`、`word_ref`、`word_math_edit`。`web_search` 和 OpenAlex 的四个关着。换机器、清了账本要重开（`engine callers set pomelo <工具> on`）。
- **视觉方案** Pomelo `1.0.5`（atelier tag `pomelo-v1.0.5`；Atlas 的设计 Tabloid 1.1.2）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。
- **云端 MCP**：elenskye.com 的 DNS 在 Cloudflare，`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。

## 没做完的

1. **2.2.0 Phase 5**，都要屏幕开着、站主同意用键盘：①第 1–5 关的真键盘和微信输入法全过过一遍（12-24 零点），之后又改过打字、粘贴、排版，要在现在的代码上再跑（小样和打包版都已用 `8f9c146` 重编）；②打包版加临时数据目录：点开收起公式和流程图、⌘Q 重开回原位、放进附件（同名不同内容自动叫 `b 2.pdf`、放进大文件马上 ⌘Q）、听写。过了就把 `docs/roadmap.md` 的 Phase 5 标成做完，删掉 `~/Documents/Sandbox/pomelo-phase5/`。结果在 `~/Downloads/v2.2.0 验收/Phase 5/验收结果.md`。③没找到原因的一处：一次 12 分钟的随机写字里，一张 46 行的表画高了一行，原文没坏，之后几百万步没再碰上。
2. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

## 要留意

- **这台 Mac 上 SwiftPM 用不了**（只有命令行工具）：原生编辑器用 `swiftc` 直接编，见 `docs/editor/plan.md`「这台 Mac 的限制」。
- **关机时的「没存上」没真的关过机试**：走的是和 ⌘Q、程序坞退出同一个入口，那两个在打包版里验过。
- **`~/Applications` 里的 Pomelo Editor Lab、Pomelo Keys** 是测原生编辑器用的，Keys 有「辅助功能」授权（重编要用同一个签名、放同一个位置，不然得重新授权）。2.2.0 做完删掉，授权也去掉。
- **导出的基线**在 `~/Downloads/v2.2.0 验收/导出基线/`（4 篇编的样本，PDF、Word 各两种样式，不进 Git）：2.2.0 Phase 6 拿它比，做完再删。
- **不开思考的模型偶尔还会「嘴上做了」**：历史里补了前几轮做成的动作（`context.rs` 的 `with_lookups`）后，DeepSeek Flash 不开思考连着改删，定时任务 4 次全对，记忆本的删除 5 次里还有 1 次没调工具就说删了（`real_scenes`，`POMELO_SCENE=memory,schedule`）。再要治本得把真的工具调用和结果放回历史。
- **柚子说「没有这个功能」**多半是没去翻按需加载的目录：改 `prompts.rs` 的底线那一句，或 `tools/load.rs` 里那件工具的目录行。
- **PPT 的写工具** pomelo 默认关着；在 `engine callers` 打开了也只在带着 .pptx 时才给，`ppt_create` 没接「不带文件也能新建」（Excel、Word 的 `FROM_NOTHING` 那样），要用先补这一处。
- **刚装新 `engine` 后第一遍 `pnpm check`** 里两条经引擎找 PDF 的测试偶尔不成（`finds_traditional_across_lines_and_on_scans`、`an_attached_pdf_is_read_with_the_pdf_tools_and_cited_by_page`），再跑就过；再出现就单独跑这两条看。引擎出了新版先装新的 `engine` 再跑 `pnpm check`。
- **写字的框里画出来的小东西都不可选**（`.ar-text [data-pv]`）：可选的不可编辑单元落在框的最开头或最末尾，WebKit 的 ⌘A 就只剩一个光标。新加的预览单元照 `bear.ts` 的 `pv()` 写。
- **重排的门槛**（`rerank::FLOOR`、`search/query.rs` 的 `SURE`、`memory.rs` 的 `USE_MIN`）只用编的 64 段、18 问量过，用下来不准再调。重排一次 25 条，候选越长越慢（一块知识库的字约 2 秒）。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、还常写不出摘要；xhigh 二十秒、全写出。
