# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。

## 现在

- **正式版 2.1.0 P1**（12-09 装）。**在做 2.1.0**：计划和站主 12-08 的决定在 `docs/roadmap.md`「2.1.0」；**P1 做完**（验收见 roadmap），下一步 P2。
- **两个定时任务**（12-09 站主要的，在 App 侧栏「Scheduled」）：`pomelo-v210-phase2`、`pomelo-v210-phase3`，每小时查一次（P3 那个 12-09 02:30 前不做），上一个 Phase 做完并提交了就用 Opus 5.5 做下一个，做完自己关掉；中途要站主定的照推荐做、记进本文件「要留意」。
- **视觉方案** Pomelo `1.0.4`（atelier tag `pomelo-v1.0.4`；Atlas 的设计 Tabloid 1.1.1）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。

## 没做完的

1. **引擎的 Excel**：柚子只拿引擎里不出新文件的工具（`skills/enginekit.rs` 按 `effects.writes` 挡），改表仍走 Pomelo 自己的 `youzi/excel.rs`。等 agent-engine v1.2.0 的 Excel 做完再换成引擎（站主 12-06 定）。
2. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

## 等站主做的

- **有序列表在 Safari 里跑一次**：`node scripts/editor-lab.mjs --safari`，跑的时候把 Safari 放在最前面（后台标签页会被挂起，P1 没跑完）。
- **P4**：在 Muse App 里加自定义连接器、问几句（到时给地址和步骤）。
- **P5 之前**：一个托管在 Cloudflare 的域名（或子域名）和 `cloudflared` 的登录。

## 要留意

- **P4 可能要加 Rust 依赖**（HTTP 服务），加之前先问站主。

- **16K 的本地模型（14B）可能拿不到工具**：整套工具定义约 1.3 万 token，加上留给结果的 4K 放不下时，这一问不给工具直接答。没在真的 14B 上试过。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 二十秒、全写出，花费是 max 的 1/16。
