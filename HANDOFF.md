# 交接

每轮收尾更新（规则见 `CLAUDE.md`「工作方式」）：只写接手的人要知道、代码里看不出的现状，做完的删掉。

## 现在

- **正式版还是 2.1.0 P1**（12-09 装）。**2.1.0 的 P1–P5 都做完**（验收见 `docs/roadmap.md`「2.1.0」），站主会另开会话审核；正式版等 agent-engine v1.2.0 再装（站主 12-09 定，见下面「要留意」Excel 那条）。
- **视觉方案** Pomelo `1.0.4`（atelier tag `pomelo-v1.0.4`；Atlas 的设计 Tabloid 1.1.1）。Design System「Pomelo 柚儿园」云端那份停在 1.0.1，之后的只在本地，站主说了再发。

## 没做完的

1. **Excel 工具箱换成引擎了，还没在打包版里点过**（12-09，agent-engine 的会话做的，`youzi/drafts.rs`）：卡片只在 `?mock` 里看过，「写入文件」「保存」两个命令只有 Rust 测试。装正式版前用临时数据目录点一遍。
2. **Atlas**：12 月 31 日真模型第一次写完全年，照写出来的样子调各幕的提示词。

3. **Muse 的登录要先加固**（12-09 审核，agent-engine 的会话；细目在 agent-engine 的 `local/runs/v1.2.0/phase15/pomelo-muse.md`）：「允许」能被公网上任何人冒充（授权码经谁都能轮询的 `/authorize/status` 交回，弹窗和真 Muse 的一样）、弹窗能被刷；每次打开都带 `--overwrite-dns`（域名填错会盖掉网站的 DNS）；断开后撤销的授权重启可能复活；refresh token 不过期；没有 Host / Origin 校验。**修好之前别接真数据**。
4. **Excel 卡片的确认没防重入**（同一次审核，`pomelo-p1-3.md`）：点两次「保存」会存出两份，重放期间点取消照样写。

## 等站主做的

- **装了 2.1.0、上面第 3 条修好之后接 Muse 的真数据**：柚子手册「MCP」→ Muse 填域名 `mcp.elenskye.com`、打开开关（等它显示通了）；Muse App 里删掉现在的 pomelo 连接器（它的授权是 P5 试用时临时数据那份），重新加 `https://mcp.elenskye.com/mcp`，柚儿园弹「允许」点允许，再问几句、看手册「最近」标着 Muse。装之前 Muse 连不上（没有程序接这条隧道）。

## 要留意

- **改、建 Excel 要 1.2.0 的 `engine`**：装着的是 1.1.1（没有带 `items` 的写工具），这时柚子对 Excel 只能读，新建也没有；现在的正式版（P1）还是旧写法，不受影响。**装下一次正式版之前**先等 agent-engine 发 `v1.2.0`、重装 `engine`，同时把 `Cargo.toml` 里三个引擎包改钉 `v1.2.0`。
- **Excel 卡片的测试会自己跳过**：`drafts` 的测试真调装好的 `engine`，装的是旧的就跳过（打一行说明）；`ENGINE_BIN=<新构建的 engine>` 才真跑（见 `docs/testing.md`）。

- **助手的内置提示词升级了**：只在那个助手「手册」里的那一行标点，纸签和柚子手册的左栏都不标（2.1.0 P3 起）。
- **Muse 的隧道**：elenskye.com 的 DNS 从 12-09 起在 Cloudflare（网站 A / www CNAME 是灰云，MX、SPF 照抄 Porkbun 的）；`mcp.elenskye.com` 指隧道 `pomelo`，用 Homebrew 的 `cloudflared` 和 `~/.cloudflared` 里的登录。`pomelo-mcp --http` 仍只给临时数据（登录自动允许）。

- **16K 的本地模型（14B）可能拿不到工具**：整套工具定义约 1.3 万 token，加上留给结果的 4K 放不下时，这一问不给工具直接答。没在真的 14B 上试过。
- **整理的预设别选 max**：Haiku max 一段要想三四分钟、8 次里 2 次没写出摘要；xhigh 二十秒、全写出，花费是 max 的 1/16。
