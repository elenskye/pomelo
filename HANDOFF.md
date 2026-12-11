# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。

## 现在

- **正式版是 2.1.1**（12-11 装，钉 agent-engine `v1.2.0`）：没有本地语言模型了，本机只留向量、重排两个服务（`~/Documents/Studio/LLM`，MLX：Qwen3-Embedding-0.6B、jina-reranker-v3.5，备用 Harrier），Pomelo 打开时自动启动、退出时停掉，手册「本机服务」里留着启停。装之前做了升级测试：临时目录里 `youzi.db` 从 57 升到 58，留了 `before-v58` 备份，选本地模型的预设删了、别的预设照旧；同一个包带 `POMELO_REAL_MODELS=1` 打开，两个服务 1 秒内起来（`By: pomelo`）。装完正式版没再打开，要站主自己开一次。
- **第一次打开 2.1.1 会重算全部向量**：`search.db` 换了结构（每条向量记模型、维度、切块版本）、向量模型也换了，整个库删了重建，后台跑，跑完之前按意思搜、回想、知识库只有关键词的结果。
- **视觉方案** Pomelo `1.0.4`（atelier tag `pomelo-v1.0.4`；Atlas 的设计 Tabloid 1.1.1）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。

## 没做完的

1. **直接改文件（P6）在打包版里只点了一半**（12-10，装好的正式版配临时数据目录、模拟模型，整屏控制）：
   - 点过、对的：说「存成 Excel」，回答完卡片出来、文件在数据目录的「桌面」里（引擎读回内容对）；点「撤销」卡片变灰「已撤销」、文件进「废纸篓」；「＋ › 添加文件…」加一份 .xlsx 附件。
   - 没点的（站主不在，整屏控制没批下来；都有 Rust 测试和 `?mock`）：改一份已有的 .xlsx、.docx、.md 再撤销（逐字节回去）；一条回答改两步；改完在外面再改、点撤销出「改过 · 照样撤销」；文件在 Word 里开着时出带小锁的卡片、「先关 Word」；「存到「<文件夹>」」先出「问我」；停止一条正在改的回答。
   - 怎么接着点：`open -n --env POMELO_DATA_DIR=<临时目录> "/Applications/Pomelo OS.app"`（先确认正式版没在跑），附件用「前往文件夹」（⇧⌘G）打路径；模拟模型认「把 预算.xlsx 的 B2 改成 3200」「把 简历.docx 第 2 段改成 …」。点按钮要「按下、停 0.2 秒、松开」。
   - 站主在真桌面上：新建一份试一次撤销（真的移到废纸篓）；在 Word 里开着一份再让柚子改。
2. **保存为 Word、Rater 速查卡、Seeker 简历换成编进来的 engine-word 了，还没在打包版里点过**（12-09，agent-engine 的会话做的，`youzi/word.rs`）：Rust 测试比过结构和样式、简历逐段比过换引擎前的输出，`qlmanage` 看过。装了正式版后在 Word 里打开看一遍：保存为 Word 的表格（网格线）、公式、链接、列表缩进（比以前略窄）；速查卡；中英文简历（英文的空行）。
3. **Excel、Word 卡片的确认防重入只有测试**：点两次只写一次、重放期间取消就不写，Rust 测试过，打包版里没点过（和第 1 条一起点）。
4. **P6 没做的**：撤销副本（`youzi-undo/`）没进手册「数据」的空间统计；30 天自动清。
5. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

## 等站主做的

- **打开一次正式版**（见「现在」）。
- **告诉 Pith 的会话**：LLM 文件夹搬到了 `~/Documents/Studio/LLM`，清单是第 3 版（没有语言模型、接口也变了，见它的 `INSTALLATION.md`）；Pith 还指着旧地方，按意思搜现在只有关键词。这一轮没动 Pith。

## 要留意

- **改、建 Excel 和 Word 要 1.2.0 的 `engine`**：12-10 起装着的是 1.2.0（agent-engine 在本机发了 `v1.2.0`、重装了）；装的比这旧时柚子对 Excel、Word 只能读，新建也没有（Pomelo 自己的 Word 工具箱已拿掉，不退回旧写法）。
- **引擎钉 `v1.2.0`**（12-10 站主推了 tag；四个包一起钉，`[patch]` 拿掉了）。测试里的引擎清单跟着变成 1.2.0 的（Excel 的写工具带 `items`、都给）：工具快照重写了，模拟窗口 `context::MOCK_WINDOW` 从 32K 调到 64K、`TOOLS_ROOM` 从 2.4 万调到 3.2 万（带表格的一问整套工具定义约 2.7 万 token）。
- **测试里的引擎清单比装好的少**：`enginekit::built_in_manifest` 只有 PDF 和 Excel，装好的 `engine` 还有 Word、文本的；`the_chat_tool_set_fits_the_mock_window` 量的是前者。打包版配临时数据目录时窗口 48K 仍放不下带表格的一问（那一问不给工具、回的是排版自检），所以调到 64K；要量准得把 engine-word 的清单也编进测试（快照会大变）。
- **Word、Excel 卡片逐项去勾**靠引擎条目上的 `op`、`index`；引擎分不开的几项（条目带 `shared`）在卡片上是一个勾、一起去（`drafts::link_units`）。
- **Excel、Word 卡片的测试会自己跳过**：`drafts` 的测试真调装好的 `engine`，装的是旧的就跳过（打一行说明）；`ENGINE_BIN=<新构建的 engine>` 才真跑（见 `docs/testing.md`）。

- **助手的内置提示词升级了**：只在那个助手「手册」里的那一行标点，纸签和柚子手册的左栏都不标（2.1.0 P3 起）。
- **Muse 的隧道**：elenskye.com 的 DNS 从 12-09 起在 Cloudflare（网站 A / www CNAME 是灰云，MX、SPF 照抄 Porkbun 的）；`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。`pomelo-mcp --http` 仍只给临时数据（登录自动允许）。

- **重排一次排 50 条，长的慢**：候选每条 40 token 左右 0.7 秒，120 token 3 秒，240 token（知识库的一块）7.5 秒，600 token 17 秒。现在按意思搜、回想、知识库都排 50 条；嫌慢改 `rerank::CANDIDATES` 或清单里的 `candidates`。门槛照新模型的分数重定了（它给的是余弦，不相关的在 −0.2～0.08、相关的 0.19 以上）：`rerank::FLOOR` 0.05、`search/query.rs` 的 `SURE` 0.15、`memory.rs` 的 `USE_MIN` 0.2，只用编的 64 段、18 问量过，用下来不准再调。
- **本机服务的测试**：`POMELO_REAL_LLM=1` 跑 `real_embedding`、`real_rerank`、`real_meaning_search`、`real_knowledge`、`real_services_start_and_stop`（真的启停，跑之前正式版别开着）；LLM 那边自己的整套检查是 `tests/e2e.py`。它的 Python 环境里是绝对路径，文件夹再搬要照 `INSTALLATION.md` 重装环境。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 二十秒、全写出，花费是 max 的 1/16。
