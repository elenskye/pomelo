# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。

## 现在

- **正式版 2.0.5**（12-07 装）。没有在做的版本，下一步见 `docs/roadmap.md`「以后」。
- **视觉方案** Pomelo `1.0.4`（atelier tag `pomelo-v1.0.4`；Atlas 的设计 Tabloid 1.1.1）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。

## 没做完的

1. **引擎的 Excel**：柚子只拿引擎里不出新文件的工具（`skills/enginekit.rs` 按 `effects.writes` 挡），改表仍走 Pomelo 自己的 `youzi/excel.rs`。等 agent-engine v1.2.0 的 Excel 做完再换成引擎（站主 12-06 定）。
2. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

## 要留意

- **16K 的本地模型（14B）可能拿不到工具**：整套工具定义约 1.3 万 token，加上留给结果的 4K 放不下时，这一问不给工具直接答。没在真的 14B 上试过。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 二十秒、全写出，花费是 max 的 1/16。
