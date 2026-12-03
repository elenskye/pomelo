# 交接

每轮开发收尾时更新（规则见 `CLAUDE.md`「工作方式」）。不是日志，也不是计划：只写接手的人要知道的现状、没做完的、等站主做的、要留意的。做完的删掉，做过什么看 `docs/roadmap.md`「已完成的版本」和 Git。

## 现在（2026-12-03）

- **2.0.0 做到 P1**（12-03，没装，正式版还是 1.3.0；版本号三处已是 2.0.0）。P1 做了什么、验收结果见 `docs/roadmap.md`「2.0.0」，做法见 `architecture.md`「工具清单」「提示词清单」「柚子手册」。
  - **工具清单**（`youzi/tools/`）：给哪些工具只由 `offer` 定，发消息和「上下文」算用量用同一份（以前「上下文」少算了工具）。`backup/cards.rs` 只认还在给的工具名（另两个旧名不认了）；`pomelo_kb` 的定义和执行都在 `knowledge.rs`。`tools/snapshots/` 是 1.3 的输出，改工具前后跑 `tools::tests`。
  - **提示词清单**（`youzi/prompts.rs`）：60 处，只登记和显示，没改任何字。为了能列出来，几处函数和常量改成了 `pub(crate)`，DevJanitor 系统消息的开头拆成 `agent::head`（字没变）。「能改」先按「输出格式、工具规矩、底线不能改」标，P8 再拆。
  - **界面**：柚子的子页是柚子、定时、知识库、手册；手册九章：工具、技能（原插件库）、提示词、子代理、预设、本机服务、隐私、数据、管理（原「管理」弹窗原样挂着）。设置剩五张纸签，「API 接口」改叫「API」。我定的：记忆总开关放手册「数据」；面板帮手的两个预设在「子代理」里选；别处跳进手册某章用 `handbook/nav.ts` 的 `useYouziNav`（跳转时带的状态，不改记住的那一章）；技能的流程图换成手画框（ui-lint 不让页面上有直线框）。旧地址 `/settings/youzi`、`/settings/profiles` 打开是设置「通用」。
- **正式版 1.3.0**（12-03 装）。这一版三件事（做了什么见 `docs/roadmap.md`「已完成的版本」，做法见 `docs/architecture.md`「引擎工具」「只开一个」）：
  - **柚子的引擎工具走装好的 `engine` 命令**（`skills/enginekit.rs`；agent-engine 1.0.1，装着的 `engine` 也是 1.0.1）。站主定的：PDF、Word、文本、Excel 工具箱和联网搜索各带自己那个引擎的只读工具。我定的：只给不改文件的；花钱的（Mathpix、Tavily）只在正式版、有 Key 时给；`engine` 没装或太旧就不给，PDF 改回读文件、查知识库自己读，手册「技能」的 PDF 工具箱上写一句原因。Pub2MD、知识库识别、见字如面导出照旧编进 App。
  - **路径**：`~/Documents/GitHub/` 改名成 `~/Documents/Forge/`，网站和画布的默认文件夹、脚本、文档都跟着改了（脚本找旁边的仓库用相对路径）。API Key 在 `~/Documents/Sandbox/personal-api-key/`。
  - **开机开出两个 Pomelo**：登录时 LaunchAgent（开机自动启动）和 macOS 的「重新登录时重新打开窗口」各开一个。现在同一个数据目录只留先到的那个（`paths.rs` 的 `already_open`）。
  - **钉 agent-engine 的 tag `v1.0.1`**（`git = "https://github.com/elenskye/agent-engine"`）。装之前的升级测试：装着的 1.2.6 里带的 migration 和这版一样（`pomelo.db` 43、`youzi.db` 47），新版用临时数据目录开起来库都到最新；这版没改库。
  - **验证**：`pnpm check` 全过（12-03：样式、类型、双指滑动、写字的框；Rust 725 个过、62 个默认忽略）。引擎的测试真经装好的 `engine` 1.0.1 调（读页、找字、只能读这次的文件、报价后问过再调、停止），没装或太旧就不过。只开一个：开发版用临时数据目录连开两次，第二个 0.02 秒退出，第一个退出后能再开。插件库里「没装 engine」那一句在 `?mock&engine=missing` 里看过。没用真模型跑一遍对话。
- **PDFium**（1.2.2 起）：`scripts/pdfium.sh` 从 agent-engine 的 `local/pdf/pdfium/` 用 `cp -c` 克隆到 `src-tauri/vendor/pdfium/`（不进 Git），`pnpm check` / `app:dev` / `app:build` / `app:install` 先跑它；许可证随 App 在 `Resources/THIRD_PARTY.txt`。1.2 的对照程序是 `youzi/pdf.rs` 末尾的 `compare`（`#[ignore]`）。
- **库和格式的版本**：`pomelo.db` 43、`youzi.db` 47（1.2.6 的 47 只改数据）、`search.db` 3、`ocr.db` 1、`janitor.db` 2、数据文件格式 44。
- rclone 1.76 用 Homebrew 装在这台 Mac 上（PikPak 要它；没装时「备份」页会说）。
- **视觉方案** Pomelo `1.0.2`（Atlas 的设计 Tabloid 1.1.1，1.0.x 做的照 1.0.3 画）。Design System「Pomelo 柚儿园」云端那份还是 1.0.1（1.0.2 多的 14 个小图标只在本地，你说要再发）。
- **visual-atelier**：那边还有它自己的会话（照它的 `ROADMAP.md` 做）。这边对 Atelier 有全部权限：Pomelo 那一块和 Atelier 本体都能直接改、发版、提交，只有改别的项目的方案、给 Atelier 加新功能先问；用到前先读它的 `CLAUDE.md`（见 `CLAUDE.md`「visual-atelier」）。visual-atelier 要 Pomelo 接的改动，那边写进 `docs/atelier-sync.md`（用时再建，做完删）。

## 没做完的

0. **2.0.0 做完 P1，下一个是 P2**（`docs/v2-plan.md`；照它开头的用法，一个会话一个 Phase）。
1. **备份的真实情况**（11-27 20:50 在正式版里重新对比过）：本地和云端都完整。Downloads 里勾了的 5 个都和硬盘上一样（只在硬盘上的是归档，留着）；清单勾了的 6 个在 PikPak 上都和硬盘上一样。硬盘 2 TB 还剩 1.2 TB；PikPak 用了 1.7 TB / 11 TB。真名只在对话里。

## 等你做的

0. **P1 打包版的验收还差一步**：我这边正式版开着、也没拿到点窗口的授权，没在打包版里点过。你要么自己试：`pnpm app:build` 后 `open -n --env POMELO_DATA_DIR=<临时目录> "src-tauri/target/release/bundle/macos/Pomelo OS.app"`，进「柚子 → 手册」，在「预设」改一个预设、在「隐私」关一个「发给云端」，退出再开，两处都还在；要么先退出正式版、给「Pomelo OS」点窗口的授权，下一个会话代做。
0. **2.0**：安排会话照 `docs/v2-plan.md` 一个 Phase 一个 Phase 做。要你出面的地方：P3 开头批界面原型（`prototype/ui-r5/`）和大柚子的新动作；P4、P5 看「下载」里的验收报告；P9 在 Claude Code 里接一次只读 MCP。问卷删不删说一声。
0. **1.3.0 装好了**：重启一次电脑看 Dock 里是不是只有一个 Pomelo；带一份 Word 问柚子，「查了」里该有 `word_*`。
0. **在 Pomelo 里提交网站的 `AGENTS.md`**（改了一行路径，没提交）。「呦呦漫游」和画布的默认文件夹在 1.3.0 里已是 `~/Documents/Forge/…`；以前在「设置 → 模块」里手动指过旧路径的，改一下。

人工验收清单（1.2.5 及以前的）已在正式版里代做完：Key 都在、月度限额 $10、DevJanitor 的 SKILL 加上了第 8 条「备份」、一步一步分组的 emoji、今日简报的提示词、柚子的右键菜单、柚子瓣、贴纸簿关掉后顶栏、年度总结「留对话」默认关，都看过了。剩下只有你能做的：

1. **1.2.5 的新模型**：想用的话问 Ember、Terra 各一句，再看账单里那两行的钱数对不对（Meta 没用真 Key 试过）。
2. **用你自己的 PDF 试 1.2**：知识库放一份自己的扫描件（开 App 20 秒后自己识别），问一句、点出处看那一页；Pub2MD 放一份 100 页以上的，会停在「等你确认」。
3. **四个旧图标里的小点从来没显示过**（半径 0.9 以下的实心点画不出来）：「磁盘」`hard-drive` 的两个指示灯、`calendar-days`、「是什么」`circle-question-mark`、`message-circle-question`。是批过的，要改得开新名字重画，你定要不要改。
4. **要你动手的几样**：见字如面用输入法新写一篇、导出 PDF（两种样式）、Word、Markdown 各一次；Atlas 的玩物有志、自建模块、见字如面三幕要新写一份年度总结才有（「立即运行」花钱，你定）。
5. 12-01 的「每月回顾」那条回答后半截是没跑的查询（DeepSeek 写成了文字）：1.2.6 起会照样去查，想要完整的在「定时 → 每月回顾」点「立即运行」。
6. 钥匙串访问里「Pomelo OS 芝麻开门」：下次用主密码打开芝麻开门后只留最新的一项，其余手动删。
7. 一网打尽里没显示全的网址填的是网站首页，要换成具体的页：Paint 里三个「课后挑战」（`appqm4zd22n4131.h5.xiaoeknow.com`）、《原创绘画全攻略》《通用板绘上手》（`appwtd0zghj7591.h5.xet.pomoho.com`）；API 里的「API keys」（`console.mathpix.com`）；Scholar 里的 ESS「Themes - Politics」（`ess.sikt.no/en/`）。
8. Excel 原表的小瑕疵，需要时在 App 里改：「绘画大地图」在 3 门课里同时是第 0 节和第 1 节；有一节课名只有「加餐 -」；`7S_1` 和 `7S_2` 同名。

## 要留意

- **模型预设**（1.2.5）：各处只存预设（`profile:<id>`），预设删了回到柚子现在选的；对话以前记的思考开关和强度不再读。旧的 OpenRouter Key 还在钥匙串那一项里，下次存、删任何 Key 时自动去掉。账单从 1.2.5 装好那一刻起记，没有以前的；Pub2MD 联网查术语的搜索费（OpenAI、Claude、Gemini 自带的搜索）不计价。
- **碎行的 PDF**（1.2.3）：1.2.3 以前建进知识库的 Notion 导出 PDF，段落还是一两个字一行的碎片（文件没改，扫描时不会重读）；在那个来源的菜单里点「重新建立索引」就换成整行。以前附进对话、项目文件里的那份字是附的时候读的，没去动。
- **柚子的 PDF 工具箱**（1.2 Phase 4，1.3.0 起 `skills/enginekit.rs`）：技能（手册的「技能」）多了 general-pdf-toolkit；读文件、查知识库不再读 PDF（按意思搜、列文件照旧）。Mathpix 照 engine-pdf 的花钱规矩：一次超过 $0.5、或所有接 engine-pdf 的 App 最近 24 小时合计超过 $5 才出「问我」卡片。共用账本是 `~/Library/Application Support/engine-pdf/mathpix-ledger.jsonl`（Pith 也记在这里；测试真跑的记成「Pomelo（测试）」）；开发版的在开发数据目录的 `ledgers/engine-pdf/` 下，模拟的服务不记账。Mathpix 的 Key 和 Pub2MD 共用。检索到的知识库、资料段落正好是 PDF 的一页时，出处也存页码、点开画那一页（1.2.1 起的回答，`cite.rs` 的 `pdf_page_of`；之前的回答点开还是那段字）。
- **Pub2MD 换成引擎**（1.2 Phase 5）：上传一拿到就存进 `.pub2md/job.json`，停止、退出后继续不会再传；1.1 留下的半截任务（只有 `pdfId`）接着等、下载。过了花钱的门槛（100 页以上、没存页数的 Word、24 小时合计过 $5）停在「等你确认」，点「上传」才传，柚子也会冒一句。另存为偶尔某个格式转不出来（Mathpix 那边），engine-pdf 自己隔 15 秒把那几种再交一次（只一次，转格式不扣费）；还不行就照旧记在工作日志里。远端的识别结果照旧不删（另存为要用它的图片链接）。

- **知识库扫描件的本机识别**（1.2 Phase 2，`youzi/scans.rs`）：开发版、测试、模拟模式也用真的 Vision（在本机、不联网，不是模型）。启动 20 秒后 worker 开始，先把 1.2 之前只列名字的扫描件排进队列；「停下」只管那个文件夹、到下次启动为止。识别完的文件要等向量服务开着（或下次用知识库提问）才建索引。Vision 中文约一成错字，段落标「本机识别」。

- **DevJanitor 的大小**：克隆出来的（Peck 评测的工作区、访达里复制的）共用的部分只算一次；清理页每项写的是删了真能腾出来的，环境页项目的 target 也照这个写。Claude 桌面版的数据里 `vm_bundles` 有 11 GB（它的虚拟机映像），不在一键清理里，要清得先关掉 Claude。
- **.DS_Store**：清掉后那些文件夹的图标位置、排序回到默认，访达再打开时会再建，删了还会回来。
- **visual-atelier 的权限**（2026-11-27 定）：这边的会话对 Atelier 有全部权限（本体也能直接改、照那边的规矩提交和打 tag），用到前先读它的 `CLAUDE.md`，见 `CLAUDE.md`「visual-atelier」。
- **改用到的引擎**（2026-11-27 定）：Pomelo 用到的引擎（含间接用到的）可以直接改、照那边的规矩提交和打 tag，见 `CLAUDE.md`「引擎」；1.3.0 起引擎都在 `~/Documents/Forge/agent-engine`。
- 柚子自动看一眼备份：线索变了才问 Agent 的模型（云端的话名字和路径会发出去）；Downloads 里没在清单里勾的文件夹，柚子只说一句、不出卡片；只在硬盘上的是归档，不提。本地 9B 模型不开思考时偶尔只写建议、不出卡片，DevJanitor 的 Agent 用本地模型时开思考更稳。
- Downloads 里新出现的文件夹（比如测试结果）会出在清单里、默认不勾，柚子看一眼时会提一句；不打算留的看完就删。
- 真模型测试要读站主数据拷贝的（比如 Atlas 的年度总结）会被自动模式的安全检查拦下，只能跑不碰真数据的那种。
- PikPak 同步时别点「停下」、别关柚儿园：停在半路会留下 PikPak 藏起来的半成品占着名字，下次同步会自动收拾（多跑一遍）。
- PikPak：要挪进 ARCHIVE 的比对出来的多 100 个以上时会停下（停之前挪的已在 ARCHIVE 里），点「重新对比」再同步，这是故意的。名字和 PikPak App 传的一致（全角原样，半角 : ? * 这些换成 _）。ARCHIVE 里「… (stuck 时间)」的文件夹看起来是空的，里面是 PikPak 藏起来的没传完的半成品，留着无妨。
- 每装一次新版，打开时 macOS 弹一次钥匙串授权框（Key），第一次用 Touch ID 开芝麻开门前再弹一次：输登录密码、点「始终允许」（原因见 `architecture.md`「开发版和正式版」）。
- Importer：没有月份的截图靠星期几推月份，微信转账算支出还是不计收支，都因模型而异，导入前加一条提示词清单最稳。
- 卡片练习、面试的追问和复盘建议，参考答案偶尔会替你补资料里没有的过程，存进题库前看一眼。
- Atlas：12 月 31 日真模型第一次写完全年，再按写出来的样子调各幕的提示词。
- `prototype/` 里现在没有真实的导入文件（`pomelo-import.json` 等），`transfer::tests::real_` 和 `seed_scratch_db` 会报「文件不在」，要用时先放回去。
