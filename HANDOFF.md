# 交接

每轮开发收尾时更新（规则见 `CLAUDE.md`「工作方式」）。不是日志，也不是计划：只写接手的人要知道的现状、没做完的、等站主做的、要留意的。做完的删掉，做过什么看 `docs/roadmap.md`「已完成的版本」和 Git。

## 现在（2026-12-06）

- **正式版是 2.0.3**（12-07 00:11 装的；做了什么见 `docs/roadmap.md`「已完成的版本」；装前在临时数据目录做了升级测试：库版本 43 / 54 不变、旧数据原样）。没有在做的版本；下一版做什么见 `docs/roadmap.md`。
- **库和格式的版本**：`pomelo.db` 43、`youzi.db` 54、`search.db` 5、`ocr.db` 1、`janitor.db` 2、数据文件格式 48。
- **正式版的柚子是干净的**：主对话、记忆本、测试建的子对话 / 定时任务 / 知识库来源、12-04 试写的 2026 年度小报和「每月回顾 · 12/4」都清了（2025 的年度小报、三个内置定时任务、DevJanitor 的对话、账单留着）；`search.db` 删了重建，`mcp.log` 清空。主对话里只有柚子第一次见面的招呼（12-06 验收时打开主对话写的，记忆本还是空的）。
- **agent-engine** 钉 tag `v1.1.1`，装着的 `engine` 也是 1.1.1（柚子的引擎工具走它，`skills/enginekit.rs`）。API Key 在 `~/Documents/Sandbox/personal-api-key/`。
- **引擎的写工具不给柚子**：`enginekit.rs` 关掉所有会出新文件的引擎工具（`effects.writes` 不是 none 的），所以 1.1.0 的 `excel_edit`、`excel_create`、`excel_format`、`excel_sheet`、`excel_chart` 都没给，`excel_chart` 只列出图表也一起没了，`web_fetch` 同理。柚子改表仍走 Pomelo 自己的 `youzi/excel.rs`（Excel 工具箱）：有图表、表格对象的表仍拒绝加删行。等引擎 v1.2.0 的 Excel 做完再换成引擎（站主 2026-12-06 定）。
- **PDFium**（1.2.2 起）：`scripts/pdfium.sh` 从 agent-engine 的 `local/pdf/pdfium/` 用 `cp -c` 克隆到 `src-tauri/vendor/pdfium/`（不进 Git），`pnpm check` / `app:dev` / `app:build` / `app:install` 先跑它；许可证随 App 在 `Resources/THIRD_PARTY.txt`。1.2 的对照程序是 `youzi/pdf.rs` 末尾的 `compare`（`#[ignore]`）。
- rclone 1.76 用 Homebrew 装在这台 Mac 上（PikPak 要它；没装时「备份」页会说）。
- **视觉方案** Pomelo `1.0.4`（atelier tag `pomelo-v1.0.4`，没推；四个图标的 `-v2`，站主 12-06 直接批，没在 bench 过目；Atlas 的设计 Tabloid 1.1.1）。Design System「Pomelo 柚儿园」云端那份还是 1.0.1（之后多的只在本地，你说要再发）。
- **visual-atelier**：那边还有它自己的会话（照它的 `ROADMAP.md` 做）。这边对 Atelier 有全部权限：Pomelo 那一块和 Atelier 本体都能直接改、发版、提交，只有改别的项目的方案、给 Atelier 加新功能先问；用到前先读它的 `CLAUDE.md`（见 `CLAUDE.md`「visual-atelier」）。visual-atelier 要 Pomelo 接的改动，那边写进 `docs/atelier-sync.md`（用时再建，做完删）。
- **只读 MCP** 在 Claude Code 里登记好了、打包版的 `pomelo-mcp` 读得到正式数据（12-05 验过）。

## 没做完的

1. **备份的真实情况**（11-27 20:50 在正式版里重新对比过）：本地和云端都完整。Downloads 里勾了的 5 个都和硬盘上一样（只在硬盘上的是归档，留着）；清单勾了的 6 个在 PikPak 上都和硬盘上一样。硬盘 2 TB 还剩 1.2 TB；PikPak 用了 1.7 TB / 11 TB。真名只在对话里。
2. DevJanitor 的 Agent 答完以后再回答它的「问我」卡片，不会接着发（和以前一样，`Janitor.tsx` 传了 `onAskFollowUp={undefined}`）；要的话去掉那一行。
3. visual-atelier 的 `npm run all` 这次没全过：pith-explore 的 5 张画板对不上（12-04 起就有，不是 Pomelo 的）；`qa:determinism` 里柚子的 4 个动画 GIF 两次导出不一样（这次没碰动画，GIF 也不同步进 Pomelo）。记在 atelier 的 `CHANGELOG.md`。

## 等你做的

1. **推送**：visual-atelier 的 `main` 和 tag `pomelo-v1.0.4`；Pomelo 的 `main`。
2. **P4、P5 的验收报告**：`~/Downloads/v2.0 验收/P4/real_longtalk.md`、`P5/real_memo.md`，同一个文件夹里还有代验用的 Word、扫描件和导出的文件。看完不留就删。
3. **MCP 的开关**现在开着；「钱来钱往 · 资产」发给云端也开着，所以 Claude Code 读得到资产。不想给就在手册「隐私」的「发给云端」里去掉那一项，不用 MCP 时关掉手册「MCP」的开关。
4. **重启一次电脑**看 Dock 里是不是只有一个 Pomelo（1.3.0 的修复；手动连开两次已经看过）。
5. **在 Pomelo 里提交网站的 `AGENTS.md`**（改了一行路径，没提交）。「呦呦漫游」和画布的默认文件夹在 1.3.0 里已是 `~/Documents/Forge/…`；以前在「设置 → 模块」里手动指过旧路径的，改一下。

只有你能做的小事：

1. **见字如面用输入法打几个字**：代验时文字是直接插进去的，没走输入法的拼写过程。
2. 钥匙串访问里「Pomelo OS 芝麻开门」：下次用主密码打开芝麻开门后只留最新的一项，其余手动删。
3. 一网打尽里没显示全的网址填的是网站首页，要换成具体的页：Paint 里三个「课后挑战」（`appqm4zd22n4131.h5.xiaoeknow.com`）、《原创绘画全攻略》《通用板绘上手》（`appwtd0zghj7591.h5.xet.pomoho.com`）；API 里的「API keys」（`console.mathpix.com`）；Scholar 里的 ESS「Themes - Politics」（`ess.sikt.no/en/`）。
4. Excel 原表的小瑕疵，需要时在 App 里改：「绘画大地图」在 3 门课里同时是第 0 节和第 1 节；有一节课名只有「加餐 -」；`7S_1` 和 `7S_2` 同名。

## 要留意

- **2.0.1 第一次打开**：`search.db` 整个重建（按字的索引马上好；向量、知识库的分段在后台重算，算完之前「意思相近」找得少）。
- **电脑操作点不动**：微信输入法开着、文字框有焦点时，自动点击（按下松开没有间隔）第一下会被吞掉，换成 ABC 就没有；手点不受影响（`docs/testing.md`「真实窗口」）。
- **第一次见面的招呼**只带人格、记忆本规则和「第一次见面」，不带工具（12-06 正式版里 Flash Max 带着整套工具说明编了一段对话来回，那条已删）。
- **DeepSeek 把工具调用写成文字**：有 `<|open|>tools…` 和 `<｜｜DSML｜｜ …>` 两种，都在 `provider.rs` 的 `textcalls` 里认；再出新写法照那里加。
- **内置技能「读文件」的说明改过字**（去掉了「项目资料」）：在手册里改过这一段的会出「内置升级」的点，内容照用。
- **改过的提示词和模拟模型**：模拟模型有几处按提示词里的字认是哪种请求（整理的摘要、分段阅读、「同一个月」），把这几段改得面目全非后模拟版会回通用的话；真模型不受影响。Atlas 每月那段在手册的预览里把「1 月」换成〔月份〕，改的字里正好写了「1 月」预览里也会被换（只影响预览）。
- **Inbox 的图标**借了收纳盒 `Archive`（图标库里没有 Inbox 的）；要专门的就回 visual-atelier 画一个。
- **记忆本的真模型表现**（P5 报告）：一条常带两三处相关的细节，没拆；改口时偶尔还在括号里写原来的，整理会清掉；「在读的书」这类它当聊天、没记。「新记的和某条很像」那道检查 12-06 在正式版真向量上验过（拦下了，回了编号）。
- **整理用 Haiku max 不划算**：max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 一段二十秒、全写出，花费是 max 的 1/16。整理的预设别选 max。
- **周摘要会丢一次性的小事**：P4 报告里答错的 4 题，每段的摘要里都有，合成周摘要后没了，靠回想找原文。回想 12-06 在正式版真向量上验过（找到了原话）。更早的摘要才用了 1.4K（上限 6K），以后可以考虑近几周留段摘要不合。Sonnet 5.5 不能关思考（关了会 400，`provider.rs` 去掉再发一次，能用）。
- **16K 的本地模型（14B）可能拿不到工具**：对话的整套工具定义约 1.3 万 token，加上留给结果的 4K，16K 放不下时这一问就不查数据、不提议、直接答。没在真的 14B 上试（只在你要求时测本地模型）。9B 的 32K、云端都放得下。
- **模型预设**（1.2.5）：各处只存预设（`profile:<id>`），预设删了回到柚子现在选的。旧的 OpenRouter Key 还在钥匙串那一项里，下次存、删任何 Key 时自动去掉。账单从 1.2.5 装好那一刻起记；Pub2MD 联网查术语的搜索费不计价。
- **碎行的 PDF**（1.2.3）：1.2.3 以前建进知识库的 Notion 导出 PDF，段落还是碎片；在那个来源的菜单里点「重新建立索引」就换成整行。
- **柚子的 PDF 工具箱**（`skills/enginekit.rs`）：Mathpix 照 engine-pdf 的花钱规矩：一次超过 $0.5、或所有接 engine-pdf 的 App 最近 24 小时合计超过 $5 才出「问我」卡片。共用账本是 `~/Library/Application Support/engine-pdf/mathpix-ledger.jsonl`；开发版的在开发数据目录的 `ledgers/engine-pdf/` 下，模拟的服务不记账。Mathpix 的 Key 和 Pub2MD 共用。
- **Pub2MD**：上传一拿到就存进 `.pub2md/job.json`，停止、退出后继续不会再传。过了花钱的门槛停在「等你确认」，点「上传」才传。另存为偶尔某个格式转不出来，engine-pdf 隔 15 秒再交一次；还不行就记在工作日志里。远端的识别结果不删。
- **知识库扫描件的本机识别**（`youzi/scans.rs`）：开发版、测试也用真的 Vision（本机、不联网）。启动 20 秒后 worker 开始；「停下」只管那个文件夹、到下次启动为止。识别完的文件要等向量服务开着才建索引。Vision 中文约一成错字，段落标「本机识别」。
- **DevJanitor 的大小**：克隆出来的共用部分只算一次；清理页每项写的是删了真能腾出来的。Claude 桌面版的 `vm_bundles` 有 11 GB，不在一键清理里，要清得先关掉 Claude。
- **.DS_Store**：清掉后那些文件夹的图标位置、排序回到默认，访达再打开时会再建。
- 柚子自动看一眼备份：线索变了才问 Agent 的模型（云端的话名字和路径会发出去）；只在硬盘上的是归档，不提。本地 9B 模型不开思考时偶尔只写建议、不出卡片。
- Downloads 里新出现的文件夹会出在清单里、默认不勾，柚子看一眼时会提一句。
- 真模型测试要读站主数据拷贝的会被自动模式的安全检查拦下，只能跑不碰真数据的那种。
- PikPak 同步时别点「停下」、别关柚儿园：停在半路会留下半成品占着名字，下次同步会自动收拾。要挪进 ARCHIVE 的多 100 个以上时会停下，点「重新对比」再同步。名字里半角 : ? * 换成 _。
- 每装一次新版，打开时 macOS 弹一次钥匙串授权框（Key），第一次用 Touch ID 开芝麻开门前再弹一次：输登录密码、点「始终允许」（原因见 `architecture.md`「开发版和正式版」）。
- Importer：没有月份的截图靠星期几推月份，微信转账算支出还是不计收支，都因模型而异，导入前加一条提示词清单最稳。
- 卡片练习、面试的追问和复盘建议，参考答案偶尔会替你补资料里没有的过程，存进题库前看一眼。
- Atlas：12 月 31 日真模型第一次写完全年，再按写出来的样子调各幕的提示词。
- `prototype/` 里现在没有真实的导入文件，`transfer::tests::real_` 和 `seed_scratch_db` 会报「文件不在」，要用时先放回去。
