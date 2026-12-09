# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。

## 现在

- **正式版还是 2.1.0 P1**（12-09 装）。**2.1.0 的 P1–P5 和审核收尾都做完**（验收见 `docs/roadmap.md`「2.1.0」）；正式版等 agent-engine v1.2.0 再装（站主 12-09 定，见下面「要留意」Excel 那条）。
- **视觉方案** Pomelo `1.0.4`（atelier tag `pomelo-v1.0.4`；Atlas 的设计 Tabloid 1.1.1）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。

## 没做完的

1. **Excel、Word 工具箱换成引擎了，还没在打包版里点过**（12-09，agent-engine 的会话做的，`youzi/drafts.rs`）：卡片只在 `?mock` 里看过，「写入文件」「保存」两个命令只有 Rust 测试。装正式版前用临时数据目录点一遍（Word 也点：改字、加批注、新建）。
5. **保存为 Word、Rater 速查卡、Seeker 简历换成编进来的 engine-word 了，还没在打包版里点过**（12-09，agent-engine 的会话做的，`youzi/word.rs`）：Rust 测试比过结构和样式、简历逐段比过换引擎前的输出，`qlmanage` 看过。装了正式版后在 Word 里打开看一遍：保存为 Word 的表格（网格线）、公式、链接、列表缩进（比以前略窄）；速查卡；中英文简历（英文的空行）。
2. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

3. **Muse 的加固做完了，没和真 Muse 走过**（12-09 审核收尾，见 `docs/roadmap.md`「2.1.0」）：只有 Rust 测试和 `?mock`。要在装了正式版后接真数据时确认三件：Muse 打开的登录页（等待页）显示配对码、点允许后能回到 Muse（授权码靠 `/authorize` 设的 cookie 交回，Muse 若把登录页放进别的网站的框里 cookie 会被挡）；Muse 换 token 时没被限流挡住；回调主机还是 `agent.meta.ai`（P5 那次注册的；Muse 换了地址，注册会被拒，改 `mcp/oauth.rs` 的 `MUSE_HOSTS`）。
4. **Excel、Word 卡片的确认防重入只有测试**：点两次只写一次、重放期间取消就不写，Rust 测试过，打包版里没点过（和第 1 条一起点）。

## 等站主做的

- **装了 2.1.0 之后接 Muse 的真数据**：柚子手册「MCP」→ Muse 填域名 `mcp.elenskye.com`、打开开关，弹出会给 Muse 的模块，看一遍点「打开」（不想给的先在「发给 MCP」里关掉；这套和本机 Agent 共用），等它显示通了；点「已连」右边的「连接」（2 分钟内有效，只收一次）；Muse App 里删掉现在的 pomelo 连接器（它的授权是 P5 试用时临时数据那份），重新加 `https://mcp.elenskye.com/mcp`；Muse 打开的页面和柚儿园弹窗各有一个 4 位数，一样才点允许（不一样就点拒绝）；再问几句、看手册「最近」标着 Muse。超时了就再点一次「连接」。装之前 Muse 连不上（没有程序接这条隧道）。

## 要留意

- **改、建 Excel 和 Word 要 1.2.0 的 `engine`**：装着的是 1.1.1（没有带 `items` 的写工具），这时柚子对 Excel、Word 只能读，新建也没有（Pomelo 自己的 Word 工具箱已拿掉，不退回旧写法）；现在的正式版（P1）还是旧写法，不受影响。
- **`src-tauri/Cargo.toml` 里有 `[patch]`**：engine-word 的 `fill` 是 agent-engine 1.2.0 才有，还没发版，只有 engine-word 指本机的 `../../agent-engine`（带着它自己的本机 engine-core；core、pdf、excel 还钉 v1.1.1，一起指本机会把 1.2.0 的 PDF、Excel 工具清单带进测试，`tools` 快照、`chat_tables` 放不进模拟窗口）。agent-engine 推了 `v1.2.0` 以后：删掉 `[patch]` 那一段、四个包改钉 `v1.2.0`、`cargo update`，那时要跟着改工具快照和窗口预算，再装正式版。
- **引擎的 `word_table` 一次几项时条目归错了**（agent-engine 本机 1.2.0 的构建）：`ops` 里有两项以上时，所有条目的 `op`、`index` 都算成第一项的，卡片上去勾会拿掉错的那项。只一项时对。等引擎修好再发 1.2.0。**装下一次正式版之前**先等 agent-engine 发 `v1.2.0`、重装 `engine`，同时照上一条改 `Cargo.toml`。
- **Excel、Word 卡片的测试会自己跳过**：`drafts` 的测试真调装好的 `engine`，装的是旧的就跳过（打一行说明）；`ENGINE_BIN=<新构建的 engine>` 才真跑（见 `docs/testing.md`）。

- **助手的内置提示词升级了**：只在那个助手「手册」里的那一行标点，纸签和柚子手册的左栏都不标（2.1.0 P3 起）。
- **Muse 的隧道**：elenskye.com 的 DNS 从 12-09 起在 Cloudflare（网站 A / www CNAME 是灰云，MX、SPF 照抄 Porkbun 的）；`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。`pomelo-mcp --http` 仍只给临时数据（登录自动允许）。

- **16K 的本地模型（14B）可能拿不到工具**：整套工具定义约 1.3 万 token，加上留给结果的 4K 放不下时，这一问不给工具直接答。没在真的 14B 上试过。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 二十秒、全写出，花费是 max 的 1/16。
