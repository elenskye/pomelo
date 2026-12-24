# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。要站主验收的在云端的验收清单，不在这里。

## 现在

- **正式版是 2.1.7**。**正在做 2.2.0**（原生编辑器）：Phase 1–5 做完，第 1–5 关全过，Phase 6 做到一半（见「没做完的」）；见字如面里默认还是旧写字框，原生的藏在 `POMELO_NATIVE=1` 后面。结果在 `~/Downloads/v2.2.0 验收/`。
- **main 上的 2.2.0 比正式版多几处修复**（见字如面存盘失败不切篇、导出 Word 的表格、粘贴截图出两张、导出丢掉第一行的表头或图片、分隔行只有一根横线的表格不认、记号收不回去、拼字中 ⌘Z、各种写字框的撤销改成一段一段、退出前先存完、迟到的保存写进另一篇、新建重试多出一篇、表格里的 `<br>` 换行；柚子查满轮数的空回答和历史里带做成的动作），站主说先不装（12-22）。
- **引擎的开关**在引擎的共用账本里，不在仓库里（`engine callers` 看）。这台 Mac 上给 pomelo 打开了改文件的 14 个：`pdf_edit`、`pdf_redact`、`pdf_searchable`、`pdf_compose_images`、`pdf_assemble`、`pdf_split`、`txt_edit`、`word_format`、`word_style`、`word_clean`、`word_compare`、`word_note`、`word_ref`、`word_math_edit`。`web_search` 和 OpenAlex 的四个关着。换机器、清了账本要重开（`engine callers set pomelo <工具> on`）。
- **视觉方案** Pomelo `1.0.5`（atelier tag `pomelo-v1.0.5`；Atlas 的设计 Tabloid 1.1.2）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。
- **云端 MCP**：elenskye.com 的 DNS 在 Cloudflare，`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。

## 没做完的

1. **2.2.0 Phase 6 做到一半**（12-24 站主要关电脑，停在这里）。摆法和引擎的决定：格式条原生重画、浮在字上；不钉住时一根小条跟着选区；被链到画在文末；书架的卡片由原生接着画；引擎出的新图片、录音和新建 Word 一样存桌面、能撤销；`.vtt` 不存；云端转写不接；知识库也收 srt/vtt、TIFF、AVIF、BMP、SVG；录音、视频不进 Inbox。
   - **main 上已有**（小测试过了，真窗口一样没试）：加密文章进原生、外观、盖住时不闪、横滑收栏、被链到、书架拖放、朗读、Esc 交给网页、网页一侧的弹窗和提示（`NativeTools.tsx`，原生那半还没接，现在按了没反应）。
   - **三个本地分支等着合**（都从 735b729 起，前两个各有一笔 `stub` 要跳过）：`wip/engine-1.7.0`（接完了，还没复核；知识库收新格式还没动手）、`wip/p6-bar`（格式条、菜单、提示，做完）、`wip/p6-format`（格式命令和快捷键，最后一笔是没做完、没跑全套测试的）。
   - **合的时候**：接线写好了，在 `~/Downloads/v2.2.0 验收/Phase 6/接着做/Tools.swift`（放进 `Sources/Bridge/`；还要在 `EditorHost` 加 `wondered`、`wonder`，建好时调 `equip()`，在 `Does.swift` 加 `sizes`、`dress`、`bar`、`write`、`suggested`）；`Bars` 的底部留白和 `Foot.swift` 的 `roomy()` 都写 `contentInsets`，合成一处（用 `barRoom`）；`Wear.swift` 要重染条、加 `chosen` 颜色。同一个文件夹里有任务书和 `nt.sh`（编一次、几组测试并行跑）。
   - **之后**：Codex 审查、全套检查、真窗口第 6 关、和导出基线比、升级测试；两家 App 退出后装 engine 1.7.0、Pomelo 2.2.0、Pith 3.7.0（引擎和 App 要一起装：接了 1.7.0 的 Pomelo 不认 1.6.0；Pith 装之前先看它有没有做到一半的第 2 期）；清编译缓存、删 `wip/` 分支。
2. **2.2.0 别的**：①听写在原生写字框里没验过（要真人说话）；②没找到原因的一处：一次 12 分钟的随机写字里，一张 46 行的表画高了一行，原文没坏，之后几百万步没再碰上。
3. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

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
