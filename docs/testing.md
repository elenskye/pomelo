# 验证方法

> 只写怎么测；什么先问我、哪些绝不碰见 CLAUDE.md，模拟的和真的怎么分见 `architecture.md`「开发版和正式版」。Rust 测试都是 `cargo test --manifest-path src-tauri/Cargo.toml <名字>`，下面只写名字（写模块名就跑那一块的全部）；`real_`、`replay_` 开头的要加 `-- --ignored --nocapture`。模拟数据长什么样、点哪里，读 `src/dev/*Mock.ts` 和测试名。

## 什么时候跑什么

| 什么时候 | 做什么 |
|---|---|
| 改完任何代码 | `pnpm check` |
| 改了写字的框（`shared/editor/`、`bear.ts`、`table.ts`）或它们的样式 | `node scripts/editor-lab.mjs --safari` |
| 改了见字如面的双指滑动（`swipe.ts`） | `node scripts/swipe-sim.mjs` 要 0 种不对（`… 7 all` 换一组随机数并列出每一种） |
| 改了组件 | `node scripts/hooks-lint.mjs`，要 0 处 |
| 改了界面、手画零件、外框 | `node scripts/ui-lint.mjs`（「界面检查」） |
| 改了外框、纸、手画零件、动效 | 在 Safari 里量流畅度（「WebKit 才有的问题」） |
| 新加或改了 Rust 命令的页面 | `?mock` 之外，在打包版的真实窗口里点一次（「真实窗口」） |
| 装正式版前 | 升级测试 |

## 界面：`?mock`

- 用 Bash 后台跑 `pnpm dev`（预览面板没有「文稿」权限，起不来），再用 `.claude/launch.json` 的 `ui-mock` 开 `http://localhost:1420/?mock`（内存里的模拟数据，不走 Rust），某页用 `/?mock#/finance`。改仓库里任何文件（文档也算）页面都会刷新、模拟数据清空，等结果时别动文件。
- 截图常慢一拍，关键结果用 JS 读页面（下拉的选项是 `[popover] [data-index]`）；拖拽用 `left_click_drag`，勾选用带 modifiers 的点击。
- **地址参数**（有哪些、取什么值读 `src/dev/mockIpc.ts` 和各 `*Mock.ts`）：`vault` 默认锁着，测试主密码 `mock-master-1`；`youzi=ready` 一打开就选好了模型，`youzi=first` 主对话和记忆本都是空的。
- **出错兜底**（只在开发版）：`window.__pomeloCrash("念念不忘")`（页的名字，或「首页」「贴纸簿」「柚子瓣」「找东西」「问柚子」）让那一块画的时候抛一次错，看兜底的卡（`design.md`「外框 › 出错兜底」），顶栏和别的页照常。

## 界面检查

`pnpm dev` 开着时 `node scripts/ui-lint.mjs`（无头 Chrome，用 visual-atelier 的 playwright-core，那边 `npm ci` 过就行；跑几分钟）：每一页和几个编辑面板在两种窗口大小里走一遍，按类列出问题（各类的意思见脚本开头），要清零。wheel-trap 在 Chrome 里多半试不出来，靠它拦。

- 后面的参数换配色和明暗（`… lint.json 1440x900 blue dark`），`ROUTES=/finance,/todo` 只查几页，`SHOTS=<文件夹>` 存编辑面板的截图。
- 故意保留的细边框加 `data-nolint`。首页问候的荧光笔会报一处（字形比行高高一点，不是出框）。

## WebKit 才有的问题

窗口是 WebKit，有些东西只在它里面慢或出错，Chrome 和内置浏览器里看不出来。

- **流畅度**：`pnpm dev` 开着时 `node scripts/perf-listen.mjs 1499 <结果.json>` 等结果，再 `open -a Safari "http://localhost:1420/?mock&perf=1499"`（`src/dev/perf.ts`）：页面自己开页、换页、滚动，打出帧间隔的表。Safari 要在最前面、屏幕没锁，否则不出帧。`&perfcss=<样式>` 先塞一段样式再量。一帧超过 100 毫秒就要查（`design.md`「动效 › 流畅度」）。
- **在 Safari 里遥控**：`open -g -a Safari "http://localhost:1420/?mock&drive=1498"`（`-g` 不抢前台），再 `node scripts/drive.mjs 1498 <脚本.js>`：页面（`src/dev/drive.ts`）把脚本当 async 函数体跑，打出 `return` 的东西；脚本里有 `sleep`、`$`、`$$`、`type(输入框, 字)`、`key(键)`。后台标签页不跑动画和 `requestAnimationFrame`，只能量排版和状态，过几秒还会被挂起（只跑得动一段，等的时间压短）。开发版的真窗口：`VITE_DRIVE=1498 pnpm app:dev`。靠真鼠标、键盘焦点才出现的毛病（比如有焦点的输入框滑出窗口）要在打包版里用电脑操作、全屏控制。预览面板和后台标签页没有键盘焦点，`[[`、`#` 的提示出不来：先对着输入框发 `new FocusEvent('focusin', { bubbles: true })`。
- **写字的框的测试台**（`node scripts/editor-lab.mjs [--safari [--front]]`，自己起一个 Vite，不占 1420）：查什么见 `src/dev/edlab.ts` 开头。Safari 在后台时标签页会被挂起、两分钟交不出结果，加 `--front` 把它放到前面。新的写法、新的记号先加进样本。
- **光标和退格碰到字里的图标**各家浏览器不一样：随手起一个收 POST 的（`node -e` 写文件就行）听一个端口，再 `open -g -a Safari "http://localhost:1420/?mock&edtest=<端口>"`（`src/dev/edtest.ts`），页面标题变成 `edtest ok` 才算过。
- **输入法只能在打包版里看**（脚本发的 composition 事件和真的不是一条路）：用电脑操作的全屏控制（要我同意）在临时数据目录的打包版里打拼音选字：见字如面新写一篇的空标题、段落末尾回车后、列表里；停在候选框上一秒多（会保存和刷新）再选字，字不丢、光标不跳、不多空行。Safari 里能用脚本模拟 WebKit 把字放错地方，结果应是原文在开始的位置插进那几个字。触控板的手感、新写一篇时光标的位置同样只能在打包版里看。
- **滚动条冒出来**：WebKit 里滚动区冒出滚动条时变窄了 12px，里面却不重排，等下一次有改动才缩，旧的手画边还留在屏幕上（右边成了两道）。`shared/hand.ts` 统一处理：滚动条一来一去就立刻重排、重画里面的边。新写会滚的区域用 `overflow-y-auto` 这类类名；自己写类名的，加进那里的 `SCROLLERS`。
- **样式不串**：`node scripts/css-lint.mjs`（在 `pnpm check` 里）。

## 真实窗口

- **打开**：`pnpm app:build` 后 `open -n --env POMELO_DATA_DIR=<临时目录> "src-tauri/target/release/bundle/macos/Pomelo OS.app"`，用 `screencapture -x` 截全屏看；查数据用 `sqlite3` 看临时目录。要一打开就停在某一页：先在临时目录的库里写 `INSERT INTO settings (key, value) VALUES ('dev.open', '"/canvas"')`，只管这一次启动，用过就自己清掉。
- **截图**：只有壁纸、没有窗口，是跑命令的程序没有「屏幕录制」权限：改在 Safari 里遥控查排版，或者我同意时用电脑操作截图。我在用别的 App 时，新窗口可能被台前调度缩成左边的缩略图，不是 bug，别为了截图把它拉到前面。红黄绿按截图量：圆心在 `trafficLightPosition` 的 y − 2 处，按钮之间约 23。
- **点**：交互在浏览器里测；要在真实窗口里点，用电脑操作（不用 osascript，见 CLAUDE.md；授权框由我同意），只授权「Pomelo OS」，点之前确认正式版没在运行。网页视图在后台点不动，要全屏控制；文字框有焦点时，按下松开没有间隔的点击会被吞掉，按「按下、停 0.15 秒、松开」点。
- **收尾**：`pkill -f "pomelo/src-tauri/target/release/bundle"`（带上 pomelo 这一段：别的项目也有 `target/release/bundle`；别用 osascript quit，会连正式版一起关），删掉这个 `.app`。

## 升级测试（装正式版前做）

- 先在正式版二进制里 `grep -c -a` 各 migration 的特征 SQL，确定它在哪个版本（不读真实数据目录；`youzi.db` 的升级脚本也要查）。
- 在临时目录里用 `sqlite3` 依次执行到那个版本的 migration、`PRAGMA user_version=<版本>`、插几条会被新 migration 改动的数据，再照「真实窗口」打开新打包的 App，检查版本号、`backups/` 里的「升级前」备份和数据。
- 没有新 migration 时（只改了数据文件格式或记录的 JSON 形状）：确认二进制里已有全部 migration，用单元测试读旧形状的记录，再用临时目录打开新 App，确认能启动、版本号不变、数据没被改。

## 外框和首页

- **入口**：首页 `?mock#/`、月历 `#/calendar`、设置 `#/settings/general`（还有 `/data`、`/api`、`/modules`、`/health`）。Rust：`home`、`calendar`、`health`。外观存在 `appearance` 设置里，localStorage 也留一份（`pomelo.appearance`），清掉它刷新能看到开窗时先用哪份。
- **落签**（该怎么挂见 `design.md`「外框」的「落签」）：`?mock` 里 `(await import('/src/shared/tips.ts')).inkBottom(按钮, null)` 量最低一笔，`.tip-float .pm-tip-string` 的 top 应低 3 像素左右；窗口 1900 宽（格式条不收起）。等纸签晃完（1.1 秒）再量，第一帧往上提了 8 像素；叠着的页歪完 0.35 秒再量。内置浏览器的面板藏起来时不走帧，用无头 Chrome；Safari 后台标签页先塞 `*{animation:none!important;transition:none!important}`。
- **速记小窗**：`http://localhost:1420/capture.html?mock`（拉到 520 × 292 看；模拟数据和主页面各是各的；问柚子、翻译加 `&youzi=ready`）。用 `window.__TAURI_INTERNALS__.invoke('plugin:event|emit', { event: … })` 发 `capture-blur`（点别处收起）、`app-menu`（菜单的快捷键）、`capture-chat`、`capture-open`（从小窗打开对话和记录）。「存为 .md」在 mock 里只回一个文件名，格式转换直接调 `lite.ts` 的 `liteMarkdown` 看。Rust：`capture`。⌥Space、盖在全屏 App 上、Esc 回到原来的 App、窗口变高、菜单栏的快捷键只能在打包版真实窗口里试。

## 模块

每块列入口和 Rust 测试名，具体点什么、看什么读对应的 `*Mock.ts` 和测试。

- **见字如面**：`?mock#/articles`（一篇加密的，`&vault=open` 时能看）。Rust：`modules::articles`、`modules::tags`。改了存盘或那一篇的读取，照这样走一遍：新写一篇（先写正文、后补标题、加图片）→ 换到别的页再回来 → 再点一次列表里开着的那行，每一步正文都要是最新的，`attachments_usage` 的 `unused` 是 0。双指滑动用 `WheelEvent`（`deltaX` 先变大再慢慢变小）模拟，鼠标拖用 `PointerEvent`（`pointerType: 'mouse'`）。搬家：`real_bear_import` 只读地核对真的 Bear（不设 `POMELO_BEAR_INTO` 时搬进内存里的库和临时文件夹；设了就搬进那个数据目录，先留「导入前」备份，App 要关着）。导出：PDF 的样子在浏览器里看 `/print.html?mock&id=4&style=pomelo|print&toc&header&meta&repeat=3`（`window.__laid` 是页数、链接和书签；加 `&word` 看拆给 Word 的块）。真的 PDF / Word 只能在打包版里出：临时数据目录打开时带 `POMELO_TRY_EXPORT='{"target":{"all":true},"options":{"format":"pdf","style":"pomelo","toc":true,"header":true,"meta":true,"dest":"<临时文件夹>"}}'`，打开 5 秒后导出一次，结果写在数据目录的 `export-try.json`（只认临时数据目录）。
- **附件**：Rust：`modules::attachments`。清理在开发版、测试和临时数据目录的打包版里不碰系统废纸篓，移进数据目录的 `attachments-trash/`。系统废纸篓那条路只有 `real_trash_takes_a_copy_under_its_own_name`（`--ignored`，往废纸篓放一个编的 `pomelo-trash-check.png`）试得到。
- **柚子链接**：`?mock#/notes`、`#/articles`（`linksMock.ts`）；书影游面板的「记一条」、五花八门「游戏」清单的「搬到玩物有志」也查一遍。Rust：`modules::links`、`modules::games`。
- **写字的框**（该怎么样见 `requirements.md`「图标库、写字的框」）：`?mock#/notes` 输入框里右键；Markdown 的在 `#/site` 的作品正文或写提示词的框里。Rust：`notes`。图标库：`#/todo` 的分组、目标，`#/notes` 的标签。
- **导入账单**（Importer）：`?mock#/finance/import`，`&finance=images|dbs|import-errors`（DBS 带一笔同额的已有记录，测候选；`import-errors` 看报错）。Rust：`finance`、`importer`。
- **一网打尽**：`?mock#/bookmarks`，拖动照 `requirements.md`「一网打尽」一样样试。Rust：`bookmarks`、`icons`。
- **呦呦漫游**：`?mock#/site`，开发版先在页面上点「建副本」（副本和假远端见 `architecture.md`「呦呦漫游」）。Rust 在临时副本上跑：`real_site_sandbox`（整套发布，推到假远端）、`real_site_edit`（读了又存一个文件都不能变）、`real_site_server`。只读真文件夹：`real_site_read`、`real_yaml_like_js_yaml`。
- **系统通知**：`?mock#/settings/general` 的「通知」。Rust：`notify`。真的通知：临时数据目录的打包版带 `POMELO_REAL_NOTIFY=1` 直接跑程序（看得到 `[notify]` 的日志），库里放一件今天到期的待办、`notify.at` 写早一点，开着 15 秒内弹；第一次会弹系统的允许框，要我本人点（和正式版共用），先告诉我。点通知打开那条要看真窗口。
- **有板有眼**：`?mock#/canvas`（真开着 visual-atelier 的 `dw serve` 才看得到右边的界面）。Rust：`canvas`；`real_canvas_bench` 用真的服务（只读真文件夹）。frame 在打包版里能不能显示要在真实窗口里看（临时数据目录用 4331 端口）。
- **Atlas**：`?mock#/atlas`；数据是 visual-atelier 的样例，`node scripts/atlas-mock.mjs` 重新生成 `src/dev/atlasMock.json`。小报在 frame 里，脚本要进 frame 找（Playwright 用 `frameLocator('.atlas-journey iframe')`）。Rust：`atlas`、`made`。
  - 真实窗口里直接翻开某一份：临时目录的库里除了 `dev.open` 写 `"/atlas"`，再写 `dev.atlas`（那一份的编号）；`dev.atlasView`、`dev.atlasRun`（立即运行，不问、直接写）的取值见 `AtlasPage.tsx`。都只管这一次启动，用过就自己清掉。
  - **真模型**（先问我）：年度总结的 Key 只在钥匙串，所以用打包版跑。`sqlite3 -readonly "<正式数据目录>/pomelo.db" ".backup <临时目录>/pomelo.db"`，`youzi.db` 同样拷一份（只拷这两个）；在拷贝里关掉别的定时任务（`UPDATE schedules SET enabled = 0 WHERE builtin IS NULL OR builtin <> 'yearly'`）和简报（偏好 `brief.enabled` 写 `false`），把年度总结的模型和强度改成要测的（`schedules` 的 `model`、`effort`），设置里写 `dev.open`、`dev.atlasRun`；再直接跑打包出来的程序（不用 `open`，才拿得到进程号、看得到日志）：`POMELO_DATA_DIR=<临时目录> POMELO_REAL_MODELS=1 POMELO_NO_INDEX=1 POMELO_ATLAS_DUMP=<文件夹> "<包>/Contents/MacOS/pomelo"`（`POMELO_NO_INDEX=1` 不建索引、不为这份拷贝启动我的向量服务；`POMELO_ATLAS_DUMP` 存下各幕的请求和回复）。写好了 `year_atlas` 多一行，用 `dev.atlas` 翻开看。新打的包第一次读钥匙串可能弹授权框，要我本人点，没点会一直等（`sample <进程号>` 里停在 `SecItemCopyMatching`），先告诉我再跑。几个模型能同时各开一个拷贝。测完杀掉进程、删掉拷贝和落盘的文件夹（里面是真实记录）。
- **Seeker**：`?mock`（`seekerMock.ts`，不写文件）；先在「手册」选模型。Rust：`seeker`（照 `transfer/` 格式编的假文件夹）。
  - 内置简历模板：`the_built_in_templates_come_out_as_before_the_engine` 逐段比文字和格式（改了模板或写法、确认新的样子对了再重写期望值 `seeker/resume_layout.txt`）；`POMELO_RESUME_PREVIEW=<文件夹>` 写出两份样例，用 Word 打开看（`qlmanage` 的预览不准）；改中文样式改 `scripts/resume-templates.ts` 重新生成（只读两份模板），生成后查一遍没有个人文字。
  - 看真实规则发给模型的样子：复制一份 youzi.db，`POMELO_PROMPTS_DB=<副本> POMELO_PROMPTS_OUT=<文件.md>` 跑 `prompts_of_a_copy -- --ignored`。
  - 真模型（先问我）：`real_seeker`（`POMELO_SEEKER_OUT=<文件>`）。
- **Rater**：`?mock`，先在「手册」选模型。Rust：`rater`。
  - 真模型（先问我）：`real_qbank`、`real_interview`、`real_practice`（报告放「下载/Rater 测试/第 N 轮/」）。复盘 · 记录走柚子的对话，真模型要在打包版里点（临时数据目录，先问我）。
- **DevJanitor**：Rust：`janitor`。界面：`?mock#/janitor/clean`、`/env`、`/disk`、`/backup`、`?mock&youzi=ready#/janitor/agent`；`disk` 的数据是 Rust 扫假 Mac 的结果（`src/dev/janitorMock.json`；改了扫描或假 Mac 用 `POMELO_JANITOR_MOCK=<文件> cargo test janitor_mock_json -- --ignored` 重新生成）。
  - 看真磁盘上的速度和准确性先问我：`cargo test --release --manifest-path src-tauri/Cargo.toml real_janitor_scan -- --ignored --nocapture`（只读，跳过 Pomelo 的数据目录、Seeker 文件夹和没权限的地方）。真删、真跑命令、完全磁盘访问权限只在正式版里由我验收。
  - **备份**：Rust：`backup`（假 Mac 的「下载」对假移动硬盘）。`?mock#/janitor/backup`，`&backup=none` 还没选硬盘。真硬盘碰之前先问我，只读元信息。
  - **PikPak**：Rust：`backup` 里的 `the_cloud_`、`pikpak_`、`rclone_`（后两种要装 rclone，没装就跳过；rclone 拿本机目录当假云端）。`&pikpak=none` 没登录（密码写 `wrong` 登不上）。真 PikPak 只在正式版里由我登录、验收。
  - **柚子看一眼的真模型**（先问我）：`POMELO_CLOUD_KEY_FILE=… [POMELO_CLOUD_SERVICE=… POMELO_CLOUD_MODEL=…] [POMELO_THINK=1] cargo test real_backup_look -- --ignored --nocapture`：假 Mac 和假硬盘上跑真的 Agent，不读任何真数据。
  - 备份的真机只读检查（不写任何东西，只打印数量；碰真硬盘先问我）：`real_backup_volumes`（认出插着的移动硬盘）；`POMELO_BACKUP_PAIRS="<电脑上的文件夹>=><硬盘上的文件夹>;…" cargo test real_backup_compare -- --ignored --nocapture`（对比每一对，断言没有 VAULT）。真复制只在正式版里由我点「开始备份」验收。
- **Pub2MD**：`?mock`（选文件依次拿到编的文件）。Rust：`pub2md`（引擎的假 Mathpix）。真测见「真模型和真接口」。

## 柚子

- **工具和提示词清单**：`tools::tests` 的 `offers_as_before` 把各场景的工具和规则跟 `src-tauri/src/youzi/tools/snapshots/` 逐字比。快照和 `the_chat_tool_set_fits_the_mock_window` 都用 `enginekit::built_in_manifest`，相当于引擎开关全开，覆盖了默认关闭但可以打开的工具。确认是有意变化才用 `POMELO_SNAPSHOT_WRITE=1 cargo test --manifest-path src-tauri/Cargo.toml offers_as_before` 重写，再看 `git diff`。提示词见 `youzi::prompts`。
- **入口**：`?mock#/youzi`（加 `&youzi=ready` 跳过选模型，`&youzi=first` 主对话和记忆本都是空的），手册 `#/youzi/handbook`，速记小窗的「提示词」在 `capture.html?mock&youzi=ready`。模拟模型认问题里的哪些话（开子对话、委派、问我、改文件、想起了、面板帮手……）读 `youziMock.ts`。Rust 测试名和模块名一致（`talk`、`library`、`schedule`、`delegate`、`own`、`act`、`ask`、`memory`、`tidy`、`recall`、`skills::mine`、`assist`……）；`youzi::store` 的升级脚本用编的旧库测。
- **问我（ASK）**：先 `window.__TAURI_INTERNALS__.invoke('youzi_cloud_key_save', { service: 'deepSeek', key: 'x' })` 和 `youzi_select` 选云端模型，再问「问我测试」。真模型（先问我）：`POMELO_CLOUD_KEY_FILE=… POMELO_ASK_OUT=<文件>` 跑 `real_ask`，报告放 `~/Downloads/ASK 测试/`。
- **在真实窗口里点柚子**：`?mock` 里柚子做的不进 ⌘Z；打包版用临时数据目录时模拟的云端模型窗口是 64K，整套工具放得下，同样几句能在真实窗口里点。
- **模拟模型认提示词里的字**：整理的摘要、分段阅读、「同一个月」几处按提示词原文认请求类型，手册里把这几段改得面目全非后模拟版回通用的话（真模型不受影响）。
- **改文件的工具箱（Excel、Word、PDF、文本）和直接改**：Rust 跑 `drafts`、`fileundo` 和 `a_scheduled_task_changes_a_file_itself`。它们在模拟模式下真调装好的 1.5.2 以上的 `engine`、写完读回来比（GBK 的文字文件、Word 排版、对比两份 Word、改 PDF 再撤销、永久涂黑先进卡片、拆和拼 PDF 都有），可以用 `ENGINE_BIN=<agent-engine>/target/release/engine` 指定构建。引擎默认关着的写工具由测试自己临时文件夹里的开关文件打开（`enginekit::test_ledger`），不碰 Pith 的设置。文件内容由引擎验收。卡片测试只用临时目录里的假桌面、假废纸篓和假的在跑的 App（`Place::test`）。
  - `?mock` 里模拟模型认的：「把 合同.pdf 的标题改成 …」「把 合同.pdf 第 2 页拆出来」（Rust 的模拟）、「把合同 PDF 第 3 页删掉」「把合同 PDF 涂黑」（浏览器里的模拟），「把 周报.md 里「…」改成 …」「把周末计划改一下」，「对比 旧稿.docx 和 新稿.docx」。开发版本身用引擎的默认开关，这几个写工具要在 Pith 设置里给 Pomelo 打开才出现。
- **定时任务**：`#/youzi/schedules`，建一个「联网查最新的新闻，存成 Excel」的任务立即运行，看它写的对话里的卡片；年度总结的「留对话」开着、关着各立即运行一次。
- **流程图**：`every_flow_joins_its_own_steps`；改了 Rust 里的流程，跑 `skill_flows_json -- --ignored --nocapture` 拿 JSON，替换 `src/dev/youziBookMock.ts` 里 `P_SKILLS` 的 `flow`（年度总结换 `youziScheduleMock.ts` 的 `pYearlyFlow`）。
- **本地 MCP**：Rust `mcp` 和 `cargo test --test mcp`（真的起 `pomelo-mcp`，编的数据）。打包版接 Claude Code 用临时的配置文件、不改它的设置：`claude -p "…" --mcp-config <临时 json> --strict-mcp-config`，json 里 `command` 是包里的 `pomelo-mcp`、`env` 的 `POMELO_DATA_DIR` 指编的数据，不碰真实数据目录。不经柚儿园、直接拿编的数据试 Muse：`POMELO_MCP_SAMPLE=<空文件夹> cargo test --lib mcp::tests::sample_folder -- --ignored` 编数据，`POMELO_DATA_DIR=<那个文件夹> pomelo-mcp --http`，再 `cloudflared tunnel --url http://127.0.0.1:8767`（临时地址，不要登录），站主在 Muse App 加 `<地址>/mcp`。
- **云端 MCP**：Rust `mcp::oauth`（每条拒绝都有测试）、`mcp::http`、`mcp::remote`。界面：`?mock#/youzi/handbook` →「服务」的「云端 MCP」。整套连 Muse：打包版用临时数据（`sample_folder` 编的，Muse 开关已开）`POMELO_DATA_DIR=<文件夹> POMELO_MCP_TUNNEL=quick` 起，临时隧道的地址在手册「服务」，站主在临时数据那个窗口里点「连接」，再在 Muse 加连接器，对上配对码点允许。
- **搜索速度**：`cargo test --release --manifest-path src-tauri/Cargo.toml search_speed -- --ignored --nocapture`（编的大数据量）。

## 真模型和真接口（都先问我）

各测试的开关写在它开头的注释里，下面只写常用的。要读站主数据拷贝的真模型测试会被自动模式的安全检查拦下，只能跑不碰真数据的那种。

- **云端**（一律用它）：`POMELO_CLOUD_KEY_FILE=<放 Key 的文件>`（`~/Documents/Sandbox/personal-api-key/` 里每家一个，Mathpix 那份两行：App ID、App Key），柚子的真模型测试都用它；默认 DeepSeek Flash；`POMELO_CLOUD_SERVICE`（openai、anthropic、google、meta、aliyun；不设是 DeepSeek）和 `POMELO_CLOUD_MODEL=<模型>` 换服务和模型。思考关不掉的模型加 `POMELO_CLOUD_THINK=always`，强度用 `POMELO_CLOUD_EFFORTS=low,high,max`。测试打出云端的原始报错（`[cloud]` 开头），App 里不显示。只用编的数据。
- **柚子**：`POMELO_CLOUD_KEY_FILE=… POMELO_ASK='问题1|问题2' cargo test --manifest-path src-tauri/Cargo.toml real_lookups -- --ignored --nocapture`（编的数据，在内存里）。
  - 主对话的真清单（常驻 + `pomelo_tools` 目录，看它会不会先加载再调）：同样的开关跑 `real_loading`。
  - 其余（各测试的开关见它开头）：`real_assist`、`real_quick`、`real_brief`、`real_translate`、`real_read_file`、`real_toolbox`、`real_schedule`（搜索结果是模拟的）、`real_file_images`、`real_kb_image`、`real_site_draft`。
  - PDF 工具箱：`real_pdf_toolkit`（走装好的 `engine`，没装或太旧就不过，`POMELO_SKIP_ENGINE_TESTS=1` 才跳过；加 `POMELO_MATHPIX_KEY_FILE=…` 时真的识别 1 页，记进引擎的共用账本「Pomelo（测试）」）。
- **主对话一个月**（整理和记忆本的验收，站主同意直接跑，每次最多 $8）：`POMELO_CLOUD_KEY_FILE=~/Documents/Sandbox/personal-api-key/anthropic` 跑 `real_longtalk`（`youzi/tidy/longtalk.rs` 开头），报告放「下载」里的短路径文件夹。同一个文件里的 `real_memo` 测记忆本。
- **向量和重排**（本机，只在我特别要求时；都加 `POMELO_REAL_LLM=1`）：`~/Documents/Studio/LLM/scripts/llmctl.sh start embedding`（或 `rerank`）后跑 `real_embedding`、`real_rerank`，用完停；`real_services_start_and_stop`、`real_meaning_search`、`real_knowledge`（临时目录里编的文件夹）自己启停（先确认都没在跑）。
- **导入账单**：样本 `~/Documents/Sandbox/pomelo-finance-data`（只读），答案在 `phase5-r2-evaluation/gold.json`：`POMELO_CLOUD_KEY_FILE=… POMELO_CLOUD_SERVICE=… POMELO_CLOUD_MODEL=… POMELO_IMPORTER_DIR=<样本> POMELO_IMPORTER_OUT=<结果.json>` 跑 `real_importer`（强度 `POMELO_IMPORTER_LEVEL=max`）。只在内存里，只写结果文件；报告放 `~/Downloads/Importer 测试/第 N 轮/`。
- **Pub2MD**（先说用量，我同意再测；Mathpix 按页收费）：Key 文件我给；结果放 `~/Downloads/Pub2MD 测试/第 N 轮/`（过程放 `运行记录/`，写进 `测试记录.md`）。`cargo test --manifest-path src-tauri/Cargo.toml real_pub2md -- --ignored --exact youzi::assistants::pub2md::job::tests::real_pub2md --nocapture`：真的 Mathpix 和云端模型走完整个流程。跑的时候用 Monitor 边算费用边盯输出（到我给的上限就停）；真花的钱记在引擎的共用账本（`~/Library/Application Support/engine-pdf/mathpix-ledger.jsonl`，「Pomelo（测试）」）。`POMELO_MATHPIX_LOG=1` 打出每个请求和回应的开头（不带 Key 和账号）。别用 `grep` 过滤这份输出（有压缩包的字节，grep 会当二进制吞掉后面的行），用 `grep -a`。`real_pub2md_probe` 单问 Supervisor 一步（不用 Mathpix）。改了切块或检查，`POMELO_REPLAY=<以前的结果文件夹>` 跑 `replay_` 拿真结果回放。
- **书单 / 影单检索**：`POMELO_REAL_WEB=1` 跑 `real_works`（示例书名，可以直接跑）；柚子的真模型测试加 `POMELO_REAL_WEB=1` 就用真检索。Tavily 要我的 Key，真的联网搜索只在正式版里试。
- **网站图标**：`real_site_icons`（几个公开网站，只取首页和图标）；正式版打开一网打尽时才去取。
- **真实导入文件**（`prototype/` 里的 `pomelo-import.json` 等，只在本机）：`POMELO_SEED_DB=<临时目录>/pomelo.db` 跑 `seed_scratch_db -- --ignored` 生成含全部导入文件的临时数据库；`transfer::tests::real_ -- --ignored` 跑读它们的测试。

## 界面原型

`prototype/ui-rN/` 改 `app.js` / `style.css` 后跑 `node build.mjs` 合成单个 `index.html`（双击能开）。预览面板直接打开 `file://` 地址，打开的是快照：改完要重新打开，刷新不算。
