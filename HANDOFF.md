# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。

## 现在

- **正式版还是 2.1.0 P1**（12-09 装）。**2.1.0 的 P1–P5、审核收尾和 P6 直接改文件（12-10）都做完**（验收见 `docs/roadmap.md`「2.1.0」）；正式版等 agent-engine v1.2.0 再装（站主 12-09 定，见下面「要留意」Excel 那条）。
- **视觉方案** Pomelo `1.0.4`（atelier tag `pomelo-v1.0.4`；Atlas 的设计 Tabloid 1.1.1）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。

## 没做完的

1. **Excel、Word、文本工具箱直接改文件（P6）还没在打包版里点过**（`youzi/fileundo.rs`、`drafts.rs` 的 `land`）：只有 Rust 测试和 `?mock`。装正式版前用临时数据目录（`POMELO_DATA_DIR`，开发版只在临时目录和数据目录里直接改；桌面、废纸篓是数据目录里的「桌面」「废纸篓」）点一遍：
   - 把一份编的 .xlsx、.docx、.md 拖进数据目录下的一个文件夹再当附件发，让柚子改：回答完卡片「已写入」，文件真变了；点撤销逐字节回去，卡片变灰「已撤销」。
   - 一条回答改两步：撤销回到这条回答之前。改完在外面再改一下文件，点撤销出「改过 · 照样撤销」，照样撤后 `youzi-undo/<run>/` 里多一份 `now.*`。
   - 在 Word 里打开那份 .docx 再让柚子改：卡片带小锁和勾，开着点「写入文件」说「先关 Word」，关了再点写进去（开发版锁文件在就算开着，真 App 在不在跑只在正式版判断）。
   - 「存成 Excel」：存进数据目录的「桌面」，同名加「 (2)」，撤销进「废纸篓」；说「存到「<数据目录里的一个文件夹>」」先出「问我」，答「是」后再说不再问。
   - 停止一条正在改的回答：改动照样写进去、能撤销。
   装了正式版后再在真桌面上新建一份试一次撤销（真的移到废纸篓）。
2. **保存为 Word、Rater 速查卡、Seeker 简历换成编进来的 engine-word 了，还没在打包版里点过**（12-09，agent-engine 的会话做的，`youzi/word.rs`）：Rust 测试比过结构和样式、简历逐段比过换引擎前的输出，`qlmanage` 看过。装了正式版后在 Word 里打开看一遍：保存为 Word 的表格（网格线）、公式、链接、列表缩进（比以前略窄）；速查卡；中英文简历（英文的空行）。
3. **Excel、Word 卡片的确认防重入只有测试**：点两次只写一次、重放期间取消就不写，Rust 测试过，打包版里没点过（和第 1 条一起点）。
4. **P6 没做的**：撤销副本（`youzi-undo/`）没进手册「数据」的空间统计；30 天自动清。
5. **Muse 的加固做完了，没和真 Muse 走过**（12-09 审核收尾，见 `docs/roadmap.md`「2.1.0」）：只有 Rust 测试和 `?mock`。要在装了正式版后接真数据时确认三件：Muse 打开的登录页（等待页）显示配对码、点允许后能回到 Muse（授权码靠 `/authorize` 设的 cookie 交回，Muse 若把登录页放进别的网站的框里 cookie 会被挡）；Muse 换 token 时没被限流挡住；回调主机还是 `agent.meta.ai`（P5 那次注册的；Muse 换了地址，注册会被拒，改 `mcp/oauth.rs` 的 `MUSE_HOSTS`）。
6. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

## 等站主做的

- **装了 2.1.0 之后接 Muse 的真数据**：柚子手册「MCP」→ Muse 填域名 `mcp.elenskye.com`、打开开关，弹出会给 Muse 的模块，看一遍点「打开」（不想给的先在「发给 MCP」里关掉；这套和本机 Agent 共用），等它显示通了；点「已连」右边的「连接」（2 分钟内有效，只收一次）；Muse App 里删掉现在的 pomelo 连接器（它的授权是 P5 试用时临时数据那份），重新加 `https://mcp.elenskye.com/mcp`；Muse 打开的页面和柚儿园弹窗各有一个 4 位数，一样才点允许（不一样就点拒绝）；再问几句、看手册「最近」标着 Muse。超时了就再点一次「连接」。装之前 Muse 连不上（没有程序接这条隧道）。

## 要留意

- **改、建 Excel 和 Word 要 1.2.0 的 `engine`**：12-10 起装着的是 1.2.0（agent-engine 在本机发了 `v1.2.0`、重装了）；装的比这旧时柚子对 Excel、Word 只能读，新建也没有（Pomelo 自己的 Word 工具箱已拿掉，不退回旧写法）。
- **`src-tauri/Cargo.toml` 里有 `[patch]`**：engine-word 的 `fill` 是 agent-engine 1.2.0 才有，`v1.2.0` 的 tag 还没推上 GitHub，只有 engine-word 指本机的 `../../agent-engine`（带着它自己的本机 engine-core；core、pdf、excel 还钉 v1.1.1，一起指本机会把 1.2.0 的 PDF、Excel 工具清单带进测试，`tools` 快照、`chat_tables` 放不进模拟窗口）。agent-engine 推了 `v1.2.0` 以后：删掉 `[patch]` 那一段、四个包改钉 `v1.2.0`、`cargo update`，那时要跟着改工具快照和窗口预算，再装正式版。
- **装下一次正式版之前**先等站主推 agent-engine 的 `v1.2.0`，照上一条改 `Cargo.toml`（`engine` 已重装）。Word 卡片逐项去勾靠引擎条目上的 `op`、`index`；引擎分不开的几项（条目带 `shared`）在卡片上是一个勾、一起去（`drafts::link_units`）。
- **Excel、Word 卡片的测试会自己跳过**：`drafts` 的测试真调装好的 `engine`，装的是旧的就跳过（打一行说明）；`ENGINE_BIN=<新构建的 engine>` 才真跑（见 `docs/testing.md`）。

- **助手的内置提示词升级了**：只在那个助手「手册」里的那一行标点，纸签和柚子手册的左栏都不标（2.1.0 P3 起）。
- **Muse 的隧道**：elenskye.com 的 DNS 从 12-09 起在 Cloudflare（网站 A / www CNAME 是灰云，MX、SPF 照抄 Porkbun 的）；`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。`pomelo-mcp --http` 仍只给临时数据（登录自动允许）。

- **16K 的本地模型（14B）可能拿不到工具**：整套工具定义约 1.3 万 token，加上留给结果的 4K 放不下时，这一问不给工具直接答。没在真的 14B 上试过。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 二十秒、全写出，花费是 max 的 1/16。
