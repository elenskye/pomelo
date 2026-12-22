# macOS 中文 Markdown 编辑器怎样做到 Bear 的手感

## 1. 结论

**选 C，先在 F 的同进程独立窗口验证，再嵌回 Tauri。把握 75%〔推测〕**，衡量优先投入这条路线的信心。正文用系统文本视图 NSTextView 和第一代排版引擎 TextKit 1。一是 Bear 2 和 Lettera 的开发者都确认用过这套引擎。二是你的长文测速有余量，本机也验证了记号可以零宽隐藏。三是你接受正文整表选中，可单独处理格内拼音和横滚。先与 Bear 对照，再做粗体边界、一张宽表和一次跨区撤销。只要能重现丢字、错格或原文损坏，就暂停扩展。[B01](#b01) [B11](#b11) [N03](#n03) [X01](#x01) [X02](#x02)

## 2. 路线对比表

**全表为推测。** 风险指做到指定行为的困难。F 决定窗口归属，可以和 C、D、E 组合。这里的原生输入指由 macOS 界面框架 AppKit 的文字控件接收输入法事件。TK1 与 TK2 分别指 TextKit 1 和 2。WebKit 是 WKWebView 使用的网页引擎。文中“锚点”是重排以后仍能找回的文字位置，“视口”是当前看得见的部分。Core Text 只承担底层文字排版。

| 路线 | 手感上限 | 中文输入风险 | 表格难度 | 嵌入难度 | 长期维护风险 | 最可能失败的地方 |
|---|---|---|---|---|---|---|
| A 修逐行网页编辑器 | 常规输入可顺，复杂边界需自证 | 高 | 高 | 已完成 | 高 | 重画一行，系统仍在用旧节点。向下移动、拖选与拼字要一起复测 [W02](#w02) [W09](#w09) |
| B1 CodeMirror 6 | 源码编辑高，可隐藏记号 | 中高 | 中高 | 低 | 中 | 格内再套编辑器后焦点、撤销和输入法互扰 [W06](#w06) [W09](#w09) [R12](#r12) |
| B2 ProseMirror | 结构编辑、表格高 | 中高 | 中 | 低 | 中高 | 保存时重写未改动的 Markdown，空白单元格拼音另验 [W10](#w10) [W11](#w11) [W12](#w12) [W13](#w13) |
| B3 Lexical | 富文本高 | 中高 | 中高 | 低 | 中高 | 表格、双链等往返规则需自建，仍需维护 Safari 补丁 [W14](#w14) |
| **C 显式 TextKit 1** | **正文高，表格取决于自制组件** | 正文低、交界中高 | 高 | 中高 | 中高 | 隐藏字符仍会被删，长段落和附件使排版变慢 [X01](#x01) [R02b](#r02b) |
| D 显式 TextKit 2 | 正文高，长文初开占优 | 正文低、交界中高 | 高，[R06](#r06) 可缩短验证 | 中高 | 中 | 高度估算、选区错位、旧 API 触发切换 [X02](#x02) [N04](#n04) [R02d](#r02d) |
| E Core Text 自绘 | 理论高，需补齐整套编辑行为 | 最高 | 很高 | 中高 | 最高 | 能画出光标，却给错候选坐标、读屏范围或删除边界 [R10](#r10) |
| F 同进程原生窗口，或独立 App | 随所选引擎 | 同引擎，少跨网页切焦 | 同引擎 | 窗口低，独立 App 中高 | 同进程低，双进程高 | 菜单归属、关窗保存、双写旧版本 [N12](#n12) [N13](#n13) |

## 3. 现有问题归因表

现象以任务书第 3 节为准〔已证实·用户实测〕。未读取现有编辑器源码，下面的根因均为**推测**，附有可排除该猜测的检查。表内 px 是原测单位，pt 是 Mac 布局点，不能直接等同。[X00](#x00)

| 现象 | 可能原因与确认办法 | 网页能否修好 | 换原生自动解决吗 | 依据 |
|---|---|---|---|---|
| ↓ 入列表跳行首，↑ 正常 | 看按键前、浏览器移动后、重画后三次选区和横坐标。第二次就错则查列表前缀与 WebKit，第三次才错则查恢复 | 能。记住期望横坐标，跳过不可编辑前缀。先用无脚本同结构重放 | 仅普通行受益。自绘缩进、附件仍要测 | [W06](#w06) [R02c](#r02c) |
| 链接展开下跳 30 px | 固定宽度，分别去掉网址和显隐逻辑，比较换行数及滚动量 | 能。行内只露短记号，长地址在原位旁浮层编辑 | 否。长串参与折行仍撑高 | [B07](#b07) [W06](#w06) [X01](#x01) |
| 粗体右移 17 px | 星号从零宽变回占位。单独切换字重和星号测量 | 能。固定文字位置，用旁注或预留位显示 | 否。实测重显两个星号也移约 15.94 pt | [X01](#x01) [N03](#n03) |
| 一次 ⌘Z 撤掉 60 字 | 连续操作合并过长，记录每笔编辑和历史边界 | 能。按确认、停顿和语义命令分组 | 否。两代默认均能重现 | [X03](#x03) [N05](#n05) [W07](#w07) |
| 网页粘贴只剩文字 | 先查剪贴板是否提供 HTML，再看读取及转换 | 有富文本时能。保留纯文本粘贴入口 | 否。系统会读格式，仍需明确转成哪种 Markdown | [B10](#b10) [W01](#w01) [W10](#w10) [N06](#n06) [R03](#r03) |
| 拖动变复制 | 记录源范围、修饰键、落点、拖动操作类型，排查默认处理和自定义插入同时发生 | 能。同篇移动要原子地删源、校正落点再插，落回选区不改动 | 普通文本可能改善，整表与跨视图需路由 | [W08](#w08) [W10](#w10) [N06](#n06) [R01a](#r01a) |
| 无文内查找 | 产品未实现 | 能。查找后展开折叠、进入对应格 | 否。可启用系统查找条，附件、隐藏范围另接 | [W08](#w08) [N06](#n06) [B22](#b22) |
| 重开不回原位 | 没存状态或只存滚动比例。记录解析前后视口首字 | 能。按文档存字符锚点、点偏移和选区 | 否。两代都须恢复，第二代可分两步校正 | [R01](#r01) [N04](#n04) [B06](#b06) |
| 3 万字约 4 ms、6 万字约 7 ms | 原测不是可见延迟的完整分布，缺表格与长尾 | 无需为均值重写，先测输入到显示 | 不保证更快。开文与打字是不同指标 | [X00](#x00) [R02b](#r02b) |

## 4. 逐组回答

### 4.1 Bear 的手感来自哪里

**结论〔较可信〕** 原生系统承担文字输入和选区的基础工作，Bear 另外设计了标记显隐、局部解析、跨类型粘贴、表格和位置记忆。只有这些规则一起工作，才能解释同一套系统控件之间的差距。[B01](#b01) [B02](#b02) [B03](#b03) [B06](#b06) [B10](#b10) [B11](#b11) [B42](#b42)

| 证据等级 | 能确定的事实 | 证据的边界 |
|---|---|---|
| 已证实 | 2024 年 10 月 Danilo Bonardi 在讨论 Bear 2.3.4 时确认用 TextKit 1，编辑器部分用 C/C++ 并与 TextKit 集成。官方博客能核对发言账号 [B11](#b11) [B13](#b13) | 没查到当前全部版本的引擎承诺，也没有证据把 C++ 限定为解析器 |
| 已证实 | 2021 年 Panda 公告披露为 Bear 2 开发 IceMark 解析器。2026 年公测公告及合同开发者 Christian Tietze 说明 Lettera 继承 Bear 编辑引擎，Mac 代码用 Swift、AppKit、TextKit 1 [B01](#b01) [B02](#b02) [B44](#b44) | Panda 是编辑器试验项目，Lettera 是后来的独立应用。不能从同源推出每个菜单、表格和宿主类完全相同 |
| 已证实 | 团队说组合输入采用标准接口，表格完全自建，优先保证书写和浏览，牺牲一些内存及重绘速度 [B03](#b03) [B42](#b42) | 未披露一格一视图、附件或自绘的选择。不能声称 Bear 用了下文推荐结构 |
| 已证实 | 系统提供输入法回调、文字选区、拖放、撤销合并和查找接口 [N02](#n02) [N05](#n05) [N06](#n06) [N07](#n07) | 列表续号、来源格式优先级、隐藏边界处如何删、跨格复制和重开时限都需产品定义 |

| 动作 | 可以当作基线的行为 | 必须亲测的差异 |
|---|---|---|
| 显隐、选字、删除 | 已证实，选中粗体会见星号，曾有链接边界漏选。折叠会处理选区 [B17](#b17) [B07](#b07) [B27](#b27) | 逐字符还是逐段触发、是否零位移、反向跨段拖选。旧版有右移个案 [B30](#b30) |
| 撤销、拖放 | 已证实，列表项可拖动重排，表格撤销有修复记录 [B20](#b20) [B08](#b08) | 60 字、停顿或句号切分，普通文字拖动与 ⌥ 的精确语义 [B29](#b29) [B37](#b37) |
| 各种粘贴 | 已证实，默认取可用富文本转 Markdown，可强制纯文本、代码，选中文字贴网址可建链接，支持 HTML 表 [B10](#b10) [B18](#b18) [B24](#b24) [B26](#b26) | 多种富格式并存的优先次序、嵌套列表保真度、取 HTML 的差异 |
| 列表 | 已证实，编号续增，两次 ↩ 退出或退级，⇧↩ 无项目符号，Tab 与 ⇧Tab 改缩进 [B20](#b20) [B21](#b21) | 空项及非空项首 ⌫ 分开测。不能从“可退格清掉编号”推导全部规则 [B28](#b28) |
| 表格 | 已证实，可格内编辑和多格式复制，旧 Panda 支持格内回车，后续自动定宽多次调整 [B12](#b12) [B23](#b23) [B05](#b05) | Tab 末格、方向键、跨格选区待实测。拖列宽是本项目要求，2025 年团队明确当时没有 [B04](#b04) [B14](#b14) [B32](#b32) |
| 查找与重开 | 已证实，⌘F 查当前笔记，⌘G 下一个。短期在本机记位置，过期或异机改动可重置 [B06](#b06) [B22](#b22) | 超时长度、冷启动、折叠区与链接地址命中规则待实测 |

**正文记号怎样出现〔推测〕** 标题的井号始终预留左边距。粗体默认隐藏，光标碰到语法范围才露出本对记号。先试真实零宽隐藏与重排，再试在固定边距显示对应记号。边注需要自己的点击区域，点击后能改原文，不能盖住相邻汉字。网址浮层提供完整地址编辑。若用户选到半组记号，根据选区方向把两端映射到合法的原文边界，普通复制取可见文字，复制 Markdown 补齐必要包裹。是否精确符合 Bear 由 M03–M08 决定。[X01](#x01) [B07](#b07) [B17](#b17)

以第 9 节复测的 Mac 版本作裁判。Bear 2 的历史事实与 3.x 版本变更分列。未运行 Bear 或 Lettera，也未把用户个案当成现行规范。

### 4.2 网页路线的上限

**结论〔推测〕** 网页路线值得保留作对照。以纯文本和工具链复用为先，选 CodeMirror 6（CM6）。若跨格操作决定成败，优先测 ProseMirror 表格。二者的核心源码取迁址前后的 2026 年 4 月快照，后续另列补丁。[W17](#w17)

| 问题 | 可复核证据 | 对这个项目的判断〔推测〕 |
|---|---|---|
| 网页能否提供 Mac 式编辑 | 已证实·MarkEdit 作者明确采用系统 WebView 和 CM6。多年使用 iA Writer 的 Bryce Wray 用它写了大半篇评测，认为操作和手感像 Mac 应用。[W16](#w16) | 这是有分量的个人体验。检索项目 Wiki、作者评测、MacStories、Mac Power Users 与 Hacker News，没查到对中文拼音、隐标和跨格选择三者的公认对照。 |
| WKWebView 的控制边界 | 已证实·Mac 端 WebKit 接收系统未确认文本、异步查询候选定位矩形并转到屏幕坐标。W3C 草案里拼字更新的 `beforeinput` 不可取消，粘贴、拖放可携带 HTML。[W01](#w01) [W02](#w02) | 普通网页脚本无法直接替换系统输入客户的定位回调，也不能要求系统重放某次拼字。可保持真实可编辑光标与所画光标重合。没查到任务书中某个问题在网页上原则上无解。 |
| CM6 的现成功能 | 已证实·垂直移动保存期望横坐标。可替换、隐藏区间，另设不可进入的范围供方向键跳过。提供列表续写与退格、内部移动、查找、滚动快照。普通粘贴读纯文本或网址。[W06](#w06) [W08](#w08) | 富文本转换、跨启动保存、还原时锚点定位仍要做。用整块替换画表格，格内编辑、进入退出、整格选择和统一撤销均须补齐。若记号同时设成永远跳过，光标也无法触发露出。 |
| ProseMirror | 已证实·能读 HTML，Mac 默认按 ⌥ 拖才复制。表格插件可选格、按矩形粘贴、拖列宽，某些跨格文本选区会被收回。默认 Markdown 输出以 `**` 写粗体、按起始序号重新编号，没有表格输出规则。[W10](#w10) [W11](#w11) [W12](#w12) | 表格外层加局部横向滚动。禁止用全篇重新生成来保存未改的原文，否则 `__粗体__` 等写法会变。必须为自有语法、列宽与源码位置建立映射。 |
| Lexical | 已证实·有独立表格选区，默认 Markdown 转换列表未列入表格。桌面 WebKit 对确认和取消采用不同路径，另过滤键码 229。0.16.0 有 Safari 中文退格多删报告，2026-05 还修过 Safari 韩语拼字写入制表符节点导致冻结。[W14](#w14) | 后者是制表符，不能据此断言中文表格有相同故障。仍需写自定义 Markdown 转换并验证原文能否无损往返。 |

**反例〔已证实〕** Bear 自己也有网页版本，并公开改过拼音和表格换格。团队的体验评价不能替代独立对照。MarkEdit 已有可编辑表格扩展，能把格内改动归入主编辑器的撤销记录。A 的九项表现不足以断言网页有硬上限。[B45](#b45) [B46](#b46) [R11](#r11) [R12](#r12)

### 4.3 中文输入

**结论〔推测〕** C 和 D 都把拼字交给同一个系统控件。真正拉开差距的是拼字过程中，谁还能移动光标、换掉正在编辑的对象，或按过期位置拒绝提交。先把这三种操作隔离，再比较引擎。[N02](#n02) [R02d](#r02d) [W09](#w09)

输入法（IME）在选词前放入一段可反复替换的“组合串”。例如 `zhong` 仍可能变成 `中文`。AppKit 的 `setMarkedText` 更新它，传入选区相对新串起点。替换范围与编辑器已有选区是文档坐标。`unmarkText` 只表示解除标记，不能一律当取消。候选定位用屏幕坐标。〔已证实〕[N02](#n02)

| A / B 的拼字场景 | 已证实的具体记录 | 应如何验证与处理〔推测〕 |
|---|---|---|
| 按回车确认候选 | 2026-04 WebKit 主干改事件顺序，06-15 因回归撤回，12-22 主干 Mac 默认值仍为关。macOS 27.0 Safari 网页有人记录先结束拼字，再收到 `isComposing=false` 的回车。CM6 和 ProseMirror 快照各有 100 与 500 毫秒的防误判条件。[W03](#w03) [W04](#w04) [W07](#w07) [W10](#w10) | 在目标 WKWebView 记录实际事件和文档变更。分别测确认回车、紧接的第二次回车、鼠标选候选后立即回车。别只看一个布尔值，也别照搬固定延时吞键。 |
| 光标跳、拼音消失、误删 | macOS 15.7.7、Safari 26.5、系统中文，CM6 作者复现装饰变化改变拼字选区，补丁提高邻接节点复用。真换前方部件仍有风险，强制重置选区会终止拼字。MarkEdit 在 macOS 15.6 有 `#ceshi` 中断报告，另对粗体后拼字误删做保护。[W09](#w09) [W15](#w15) | A 冻结活动行及前方会改变定位的结构，B 保留内核处理输入的权力，外部插件停下重编号、替换部件、重新分词着色和焦点修复。别照搬“禁止往前改”，选中重拼和系统修订可能合法替换前文。 |
| 空表格、空块重复上屏 | Safari 14.1／15.0 旧例中，空表头拼字可多列，空正文格可保留拼音和汉字，修补提案未合并。另一例中，Safari 26.5／macOS 26.5.1 确认日语拼字会移除空的相对定位块，2026-08 主干已修。[W13](#w13) [W05](#w05) | 分测表头、首格、末格、空列表行，逐次核对行列数与原文。两例不假定同一病因，也都不能判定 27.3 仍有问题。 |
| 撤销、失焦、候选框 | 旧 ProseMirror 案例撤销后从“你好”退回 `nihao`。两个内核快照都按拼字另作分组处理，普通相邻输入的默认间隔参数为 500 毫秒。MarkEdit 另处理拼音结束通知和滚动。[W07](#w07) [W11](#w11) [W15](#w15) | 拼字中 ⌘Z 不让网页、原生菜单和历史栈同时执行。切焦前保持原节点，按实际提交或取消收尾，核对最终文本一次，切文档丢弃过期回调。表格横滚、缩放、切窗时录屏验候选框。没查到 27.3 上三项的统一行为保证。 |

| 路线 | 失效方式与证据 | 处理办法〔推测〕 |
|---|---|---|
| A | 已证实，网页组合更新不能靠每次取消来接管。前邻节点变化也可能破坏选区 [W01](#w01) [W09](#w09) | 保留当前不重画、不把临时拼音写回的策略。锁住组成段及前邻布局。结束后对齐最终文本与最后一次输入事件，按修订号去重 |
| B | 已证实，CM6 有邻接部件问题，ProseMirror 有空格重复和撤销旧例，Lexical 有 WebKit 专门分支 [W09](#w09) [W11](#w11) [W13](#w13) [W14](#w14) | 只让内核接收编辑。外层 React 不逐键重灌全文。嵌套格只留一个活动输入目标，合并入主编辑器的撤销记录 |
| C | 已证实，Edmund 旧方案让0.01 pt、透明的标记样式传给新字。TextEdit 另有 2024 年拼音选区越界报告，未列系统版 [R02a](#r02a) [R09a](#r09a) | 组合前校正输入样式，组合中不重设字体、选区与文字，不给组合串加隐藏属性。不要用透明小字代替零宽 |
| D | 已证实，Edmund #365 在 macOS 27.0 的表上一行拼字时，旧范围把光标吸进首格，又把确认误判为删表。维护者记录恢复路径触发了回退 [R02d](#r02d) | 解析结果落后时，暂停吸附与表边界拦截。记录回退通知，恢复后再测候选框和表格。对高亮任务提交前后都查状态 [R08](#r08) |
| E | 已证实，CodeEditTextView 自管组合串、撤销及屏幕矩形，有路径直接把选区放到串末 [R10](#r10) | 要实现 NSTextInputClient 整套输入接口，支持串内移动、非空替换、点击命中、候选定位、失焦收尾和撤销。额外成本对当前瓶颈帮助小 |

**一笔输入怎样结束〔推测〕** 让活动控件先处理候选键、Esc、回车和 ⌘Z。组合期间暂停隐藏记号的范围变化、续项、重编号和异步高亮回写。高亮可计算，落地时必须同时匹配文档、版本、选区和组合状态。只有输入法放行的换行命令才续列表，编号从受影响的同层起更新到稳定为止，与换行同撤。换格、关窗或弹窗时保留旧输入对象，观察系统最终提交或取消，再更新一次 Markdown。禁止旧回调写入新文档。[R02d](#r02d) [R04a](#r04a) [R05](#r05) [W03](#w03)

**候选框如何查错〔推测〕** 先记当前组合区的首行矩形，再转换到屏幕，与实际光标所在行对比。组合串跨行时要比较输入法实际请求的子范围。候选窗本身可能为避开屏幕边缘而翻到上方，不能只看窗口朝向。若文字命中正确、矩形却落在前一格，先查横滚偏移、缩放和屏幕坐标，再查输入法。[N02](#n02) [R09](#r09) [R10](#r10) [W02](#w02)

**撤销策略〔推测〕** 组合中不把每个字母入栈。正文、格内及结构命令共用一份文档历史，禁止相同改动被系统与自建历史各记一次。先试系统 UndoManager 加显式分段。粘贴、拖移、换格、结构变更前后切断合并。普通中文先试连续 5 次确认或句末、停顿 1 秒即切开，取先到者，依据 I10–I14 再校准。整段单次确认不可拆。若跨格销毁后重做需要已消失的视图，改用按文档位置记录的可逆补丁。[N05](#n05) [X03](#x03) [R02](#r02) [R07](#r07)

### 4.4 表格

**结论〔推测〕** 首选“正文中一个表格占位，表内一个可复用的多行 NSTextView”。正文拖过它选整表，格内按文字选择，跨格按矩形选择，三种状态互斥。这符合你明确接受的边界。优先验证换格时拼音只提交一次、撤销顺序正确、宽表不抢纵滚。[B03](#b03) [R06](#r06) [R07](#r07) [R12](#r12)

| 做法 | 拼音与选区 | 撤销和复制 | 横滚、列宽、长表 | 实例与限制 |
|---|---|---|---|---|
| NSTextTable 原生段落表 | 同一文本视图，段落样式指向各格。文字选区连续，矩形另做 | 系统可记普通文字，增删行、列对齐和 Markdown 转换另做 | 局部横滚没有独立容器，须另包或重排。长表测整段布局 | 已证实 [N08](#n08) [R13](#r13)。PortableMind 另补空白单元格输入和点击短格。适合作对照 |
| D 用附件视图承载表格 | 附件即文字流中代表整块内容的对象。子视图接输入，父视图把表当一个字符 | 单元格历史须归文档，跨格导出自制 | 可放横向滚动区，27 新增复用策略。整张表一个巨大附件仍需内部按可见行绘制 | 已证实接口 [N09](#n09)。没查到 Bear 用此法的证据 |
| C 用占位附件加同层表格视图 | 按占位矩形定位，只有活动格拥有文字视图。换格等待旧输入收尾 | 格内更新带表、行、列标识，跨格复制同时给制表符文本、HTML、自有格式 | 纵向随正文，横向只动表。缓存列宽、行高，固定正在拼字的格 | 推测首选。[R06](#r06) 是相近的 D 实例，使用单行输入框，不能原样照搬 |
| 每格一个文字视图 | 单格原生，焦点频繁切换，跨格用独立控制器 | 同步格变更后统一记历史，跨格选择需拦默认复制 | 横滚易做，600×6 若全常驻即 3,600 个控件，需复用 | 已证实 [R07](#r07) 的结构，规模风险为推测 |
| 在主视图自绘格线、文字和光标 | 文字可留在原文，折行后视觉位置与系统候选坐标可能分离 | 可共用原文历史，矩形复制、竖线保护、视觉命中需自写 | 宽表要额外做变换和裁剪，长表可逐行画 | 已证实 [R02](#r02)。Edmund 有专用光标和复制逻辑。若连输入也自绘，成本接近 E |

**最危险的是换格〔推测〕** B2 拼到一半点 C2，应先登记去向，保留 B2 的输入对象和文档版本。等系统完成本次提交或取消，再落一次正文补丁、转换选区、移交焦点。超时留在 B2 并保留内容，不把未知状态当作已提交。滚离可见区也不能回收活动格。格内优先走文字命令，抵达边缘再交给表格，表格边缘再交给正文。[B16](#b16) [R02d](#r02d) [R04a](#r04a) [R06a](#r06a)

**原文只有一份〔推测〕** SQLite 仍只保存 Markdown 正文。编辑用的临时显示文本可把整张表缩成一个占位符，建立原文区间与显示区间的双向索引。Rust 用 UTF-8 字节，AppKit 用 UTF-16 单位，两者按段换算，不能以“第几个可见字”代替。每次只替换改动过的单元格，保留未改空格、换行、对齐冒号、转义竖线和未知语法。选整表复制时取原文，禁止把占位字符写回。[N02](#n02) [N10](#n10) [R02](#r02) [R06a](#r06a) [R13](#r13)

**边界和滚动如何落地〔推测〕** 单击格内用实际换行后的文字布局定位插入点，不能总跳格尾。拖过邻格时冻结起格，改画矩形，不让父视图同时扩选。多格复制输出制表符文本，含制表符或换行时另给带格结构的 HTML。同篇拖移或粘贴矩形只记一个操作。拖列宽时锁定当前第一条可见行，释放后再算受影响的行高。超长表只画视口附近，按行高累加定位，避免整表生成一张超大位图。[R02](#r02) [R06a](#r06a) [R07a](#r07a) [R12](#r12)

**列宽是显示偏好〔推测〕** 先存在正文之外的本地视图状态，键为文档、表头与相邻正文锚点，同名表再加顺序。匹配不确定就重算，避免错表。格内软折行不写换行，显式换行沿用现有方言。若原来没有约定，先试 `<br>` 并测字面标签、反斜杠和代码。标准管道表没有列宽字段。[B14](#b14) [N10](#n10)

### 4.5 TextKit 1 与 2

**结论〔推测〕** 当前选 1，保留与 2 共用的原文、表格和测试接口。1 的优势是可以直接控制哪些字形参与排版。2 的优势是按可见区域排版和新版附件支持。单机项目应看真实文档的首键、定位、换格和滚动，不能用打开时间给两者总排名。[N01](#n01) [N03](#n03) [N04](#n04) [N09](#n09)

| 维度 | TextKit 1 | TextKit 2 |
|---|---|---|
| 打开、打字 | 用户 6 万字 22 / 0.29 ms，20 万字 62 / 0.62 ms | 用户 6 万字 6 / 1.39 ms，20 万字 6 / 1.33 ms。数值分别为打开和打字中位数 [X00](#x00) |
| 滚动、高度 | 用户这份 6 万字样本高度准确。混排、超长单段、全文刷新可能阻塞，1 也能配置不连续布局 [R02b](#r02b) [N03](#n03) | 初估 30,349 对 46,640，低估 34.9%。苹果工程师建议先排目标范围，再对齐视口。全文精确高度需要全文布局。高速缩放时视口范围为空有旧报告 [X00](#x00) [N04](#n04) [R09a](#r09a) |
| 光标、选区 | 零宽字形可跳过，但退格与反向选择可切破分隔符。不能假设字形和字符一一对应 [X01](#x01) [N01](#n01) | 没有对等的逐字形 API。靠显示映射或排版片段实现。Edmund 修过删除光标漂移，历史反馈含选区错误，未证实 27.3 仍存在 [R02c](#r02c) [R09](#r09) |
| 附件、滚动、导出 | 交互附件需自管子视图位置、滚出和复用。打印另建离屏实例 [N01](#n01) [R08](#r08) | 27 可在编辑同段、移出视口时复用附件视图。WWDC 演示以 UIKit 为例，本机 AppKit 头文件也有注册接口。读旧管理器、插入系统表格、打印路径须监控 [N01](#n01) [N09](#n09) [X02](#x02) |
| 27 的变化 | 两代都要检查自定义鼠标处理。27 引入 NSTextSelectionManager 管理拖选、连击等，覆盖 mouseDown 可能走兼容路径 | 这条鼠标兼容路径与排版引擎回退是两件事。优先让系统处理正文，表格只接管自身事件 [N07](#n07) |

**苹果态度〔已证实〕** WWDC22 明确鼓励采用 2，也演示了需要 1 时从初始化就选 1。当前文档把旧管理器称为 legacy。27.3 SDK 的 NSLayoutManager 类声明没有弃用标记。没查到停更、移除时间表或永久兼容承诺。[N01](#n01) [N03](#n03)

| 实际项目 | 时间与改变 | 可用于决策的证据 |
|---|---|---|
| Edmund | 2026-06-11，1 → 2 | 已证实迁移。作者报告 200 KB 混排文档末尾首次按键曾达 14 秒，改按视口排版及自画区块。是特定实现的结果，不能与用户纯文字数字直接对比 [R02b](#r02b) |
| PortableMind | 2026-04-26，2 → 1 | 已证实显式迁移。用系统表格换掉自制片段和格编辑层，另补 Tab、空格及序列化。约 1.3 万字符的验证没有覆盖本任务大表与拼音 [R13](#r13) |
| Albatross | 作者明确 2 → 1，未给迁移日 | 已证实本人归因于超长段排版。因日期未知，不计入两年内确定样本 [N11](#n11) |
| Coffee、EdgeMark | 2026-11 公开描述、2026-06 从网页转 2 | 已证实 2 有真实写作实现。Coffee 先处理可见部分，EdgeMark 从 WKWebView 迁至 Swift 引擎。两者都不能充当 1 → 2 计数 [N11](#n11) |

<a id="probes"></a>

#### 本机验证记录

2026-12-22，macOS 27.3（26C62），SDK 27.3（26C57），arm64，Swift 6.4.4。用单独 Swift 程序调用 AppKit，测试数据只在内存。未把系统输入源切到拼音，未投递真实按键。运行时有系统服务连接警告，以下只采信返回的文本、范围、字形坐标和切换通知，不能据此证明候选窗、键盘路由或体感。**已证实仅限这些调用条件。**

| 编号 | 可重复步骤 | 实际观察 | 工程含义〔推测〕 |
|---|---|---|---|
| <a id="x01"></a>X01 | 420×380 pt，系统字体 16 pt，TK1 的字形生成回调把 `前**中文**后` 下标 1、2、5、6 置为 `.null`，始终不露。行首调用三次向右再退格。另从尾反向扩选三次 | 向右 0 → 3 → 4 → 7。退格得到 `前**中文*后`。反向选出 `中文**后`。重显时“中”的横坐标由 20.875 变 36.814 pt | 隐藏和可编辑性分开管。光标触边先揭示，未显时退格不能默删单个记号。反向选区也须映射 |
| <a id="x02"></a>X02 | 每路径新建 10 个富文本 TK2 视图。2×2 表，每格一个以换行结束、带 NSTextTableBlock 的段落。依次检查初始、操作后、强制排版后、主循环再跑约 60 ms 后的 `textLayoutManager != nil`，监听切换通知 | 1 表示仍在 TK2。用 insertText 或向存储 append 表格各 10/10 为 1110。读取 layoutManager 10/10 为 1000。各回退组各 10 次通知。普通文字及空附件各 10/10 为 1111 | 与任务书一致。只查调用返回时会漏判。60 ms 仅是观察窗口，应全程监听，不能把等待固定时长当修复 |
| <a id="x03"></a>X03 | 两代启用 allowsUndo，由代理提供 UndoManager。逐次调用 insertText 插入“字”60 次，每次运行主循环约 2 ms。再在第 11、21…次前主动断组合 | 两代默认一次撤销均由 60 到 0。显式切分后均为 50、40、30、20、10、0。另做四次合成拼字再提交也都一次清空 | 系统分组有用，但不保证符合中文写作。切分计数只用于实验 |
| <a id="x04"></a>X04 | 两代在 `**甲👩🏽‍💻乙**` 选中“乙”，设组合串 z → zhong → zhongwen，最后提交“中文” | 选区从位置 10、长度 1 开始。组合范围起点保持 10，长度 1、5、8。终点 12，无重复。结束时 hasMarkedText 为假，markedRange 却为位置 14、长度 0 | 本机与头文件“未标记时位置为 NSNotFound”的描述有差异。先看 hasMarkedText，再校验有效范围 N02 |
| <a id="x05"></a>X05 | TK1 2×2 表，右上留空或加零宽空格，先改左格或不改，直接插入或先合成 ni 再提交“你”，共 8 种 | 8 种结果的“你”都属于第 1 行第 2 列，未复现 R13 的逸出。使用占位符的 4 种原始存储均仍有零宽字符 | 这里是程序设选区。还要点按空格、切焦和保存重开。不应默认给所有空格塞占位符 |

### 4.6 原生编辑器嵌入 Tauri

**结论〔推测〕** 在同进程独立窗口把编辑核心做成可移植的 NSViewController，再挂为 WKWebView 的同级视图。主线程负责界面，Rust 保留 SQLite 写入权。编辑中只传修订号和已确认的局部更改，网页不逐键重建原生控件。[N12](#n12) [N13](#n13) [R05](#r05)

**已证实** Tauri 的 `with_webview` 在主线程给出 WKWebView 和窗口句柄，Wry 的主视图路径另有父容器。Unsloth 已在同父视图中调整两个网页层的前后顺序，Readest 给 WKWebView 加原生截图覆盖层并处理翻转坐标。它们验证了接口和层级操作，没查到完全同构且经中文长测的 Tauri 写作产品。[N12](#n12) [N13](#n13)

| 事项 | 具体处理与验收〔推测〕 |
|---|---|
| 同级 NSView | 在主线程取得实际父视图，添加独立滚动区。不要替换 Wry 的 contentView。锁定项目当前 Tauri、Wry 版本，重建网页或销毁窗口时解除监听 [N12](#n12) |
| 子窗口或 F | 子窗口可随母窗移动，但要另测全屏、空间切换、遮挡、成为键盘窗口和关闭顺序。F 的独立窗口更适合隔离问题。若拆进程仍只留一个写入者并校验版本 [N14](#n14) |
| 弹层与动效 | 网页层叠次序不能盖过原生兄弟。小菜单用原生弹层。整页遮罩或翻页先结束输入，再以原生快照过渡，隐藏且禁用原控件命中，结束后只恢复仍有效的焦点 [N13](#n13) |
| 焦点与命令 | 当前接收键盘的对象称第一响应者。正文、格内、网页搜索三者只准一个消费 ⌘Z、⌘F、⌘V、Tab。菜单按响应链投递，原生编辑激活时关闭重复的网页和全局快捷键。检查切焦返回值与实际对象 [N14](#n14) |
| 滚动与缩放 | 编辑区域由一个纵向 NSScrollView 管。表内按手势主方向选滚动方，惯性阶段不反复换手。网页上报占位矩形与可视宽度，用已知两端坐标标定 网页布局的 CSS 像素到点，按翻转关系变换，不重复乘屏幕倍率。窗口改变、侧栏和页面缩放重新同步 [R06](#r06) [R07](#r07) [N12](#n12) [N13](#n13) |
| 深色、排版与恢复 | 两侧共用字体、基线、缩进、语义颜色和缩放参数，主题变化只换显示属性。保存首可见段、行内点偏移、选区方向、折叠状态和前后文。先按字符定位，图片高度稳定后再校正一次 [R01](#r01) [R08](#r08) [N04](#n04) |
| PDF | 冻结同一已提交版本。屏幕和打印调用同一段落、表格、公式、Mermaid、图片尺寸与绘制函数。离屏以纸宽排版，由 NSPrintOperation 和分页回调输出。去掉光标、展开折叠，宽表按可打印宽度重排，逐行分页并重复表头，超高单行按文字行分。禁止截取可见的横滚区域 [N15](#n15) [R08](#r08) |
| Word | 原有导出器继续读 Markdown 与资源清单。若缺失功能，按解析出的标题、列表、单元格生成可编辑 DOCX，图形复用同一渲染资源。系统有 Office Open XML 类型，不能保证扩展语义及分页一致 [N15](#n15) |

**功能归属〔推测〕** 正文负责左边距标题、折叠、有序／无序／任务列表、引用、提示块、多色高亮和代码着色。双链只在输入法结束后接管补全。公式和 Mermaid 复用现有渲染器生成按原文、主题、宽度缓存的资源，图片和文件保留稳定标识与替代文字。解析、搜索、复制、导出都从原文与同一份范围表取值。打印复用绘制逻辑，仍需独立的纸张分页规则。[B19](#b19) [B38](#b38) [B39](#b39) [B40](#b40) [B41](#b41) [R08](#r08)

### 4.7 开源项目怎么用

**结论〔推测〕** 用系统 NSTextView 作 C 的底子。直接拿 [R06](#r06) 试验 D 的表格，[R02](#r02) 作为原文直编对照。若回网页，先试 [R12](#r12)。没有一个已查项目同时证明格内多行拼音、永久隐表语法、列宽、双链、原文无损和导出都满足。第 5 节列出可复用范围。[R01](#r01) [R02](#r02) [R03](#r03) [R06](#r06) [R12](#r12) [R13](#r13)

### 4.8 把手感变成可重放的检查

**结论〔推测〕** 先把“文字和选区对不对”与“显示够不够快”分开。每次失败保留最短操作序列和前后原文。候选框和输入法真实行为必须另测。[N02](#n02) [N16](#n16) [R02a](#r02a) [W05](#w05)

| 层次 | 怎么做 | 不能证明什么 |
|---|---|---|
| 纯数据 | 固定随机种子生成插入、双向选区、折叠、剪贴、格内改字、移动、撤销和重做。每步与慢速完整解析对照，核对原文字节和选区映射 | 不覆盖原生事件 |
| 控件回放 | 记录相对时间、文档版本、响应者、命令、替换范围、组合区、选区、滚动锚点、布局引擎。用测试文本回放 setMarkedText、insertText、unmarkText、撤销、横滚与切焦。重复一轮随机延迟，专测过期结果 [X04](#x04) [R02a](#r02a) | 只检验应用如何处理回调，不能用合成事件宣称系统拼音通过 |
| 真输入法 | 固定系统简体拼音和布局，在专用测试窗由获授权的本机测试进程投递按下／抬起的物理键码，包括空格、数字选词、Esc、⌘Z。每组先检查确实出现组合回调，失焦即停。候选变化时记录所选词，不能假设第一候选恒定。鼠标选词和触控板惯性人工复核 [N16](#n16) | 直接 typeText 中文、脚本派发网页事件或粘贴整词都不证明拼字路径 |
| 显示与长测 | 同机同宽同字号，固定显示刷新率。标记按键、提交、排版、绘制各时点，录屏逐帧量下段首字与光标。p95 即 95% 样本不超过的值。用帧数比较可见延迟，另外记最差值、峰值内存和空闲后存活视图数 [N16](#n16) | 主线程函数耗时不等于像素上屏。若录像只到 60 帧，不能声称测准 8 ms 差异 |

## 5. 可借鉴的开源项目表

截至 2026-12-22，逐仓核对默认分支、许可与下列文件。日期为当时可见的分支头提交（UTC，含发布脚本），近 90 天有提交标「近期」，更早标「较早」。这些日期只表示仓库活动。源码说明均为静态核查，未跑这批项目。许可按对应版本列示，另列两项许可有别的参照。Clearly 限制用途，PortableMind 尚未授权。

| 项目、许可、维护记录 | 已证实 · 路线与源码行号 | 推测 · 复用建议（限制见链接） |
|---|---|---|
| R01 [FSNotes](https://github.com/glushchenko/fsnotes) · [MIT](https://github.com/glushchenko/fsnotes/blob/e91d3190e6f34575205c2eb1b91fc2ef03dfa716/LICENSE#L1-L5) · [2026-12-06](https://github.com/glushchenko/fsnotes/commit/e91d3190e6f34575205c2eb1b91fc2ef03dfa716)（近期） | C。[Mac 文本视图 12](https://github.com/glushchenko/fsnotes/blob/e91d3190e6f34575205c2eb1b91fc2ef03dfa716/FSNotes/View/EditTextView.swift#L12) 用 [LayoutManager.swift 38–43](https://github.com/glushchenko/fsnotes/blob/e91d3190e6f34575205c2eb1b91fc2ef03dfa716/FSNotes/LayoutManager.swift#L38-L43) 调 [NotesTextProcessor.swift 113–137](https://github.com/glushchenko/fsnotes/blob/e91d3190e6f34575205c2eb1b91fc2ef03dfa716/FSNotesCore/NotesTextProcessor.swift#L113-L137) 置 `.null`。[滚动恢复 63–102](https://github.com/glushchenko/fsnotes/blob/e91d3190e6f34575205c2eb1b91fc2ef03dfa716/FSNotes/EditorViewController%2BScrollPosition.swift#L63-L102) 保存首个可见字形对应字符。 | 可抽取藏标记和字符锚点算法。[刷新 170–209](https://github.com/glushchenko/fsnotes/blob/e91d3190e6f34575205c2eb1b91fc2ef03dfa716/FSNotesCore/NotesTextProcessor.swift#L170-L209) 枚举全文属性，激活粒度为段或代码块。应改为仅比较新旧活动范围，另保存行内纵向偏移。 |
| R02 [Edmund](https://github.com/I7T5/Edmund) · [Apache 2.0](https://github.com/I7T5/Edmund/blob/af21db16428a4b58eabbfa4f1bf7191caa00efca/LICENSE#L1-L5) · [2026-12-01](https://github.com/I7T5/Edmund/commit/af21db16428a4b58eabbfa4f1bf7191caa00efca)（近期） | D。[TableInlineEditing 3–31](https://github.com/I7T5/Edmund/blob/af21db16428a4b58eabbfa4f1bf7191caa00efca/Sources/EdmundCore/Editing/EditorTextView%2BTableInlineEditing.swift#L3-L31) 在正文内改格子，[TableCellCaret 3–29](https://github.com/I7T5/Edmund/blob/af21db16428a4b58eabbfa4f1bf7191caa00efca/Sources/EdmundCore/Rendering/EditorTextView%2BTableCellCaret.swift#L3-L29) 重绘折行格的光标与选区。[TableCopy 105–114](https://github.com/I7T5/Edmund/blob/af21db16428a4b58eabbfa4f1bf7191caa00efca/Sources/EdmundCore/Editing/EditorTextView%2BTableCopy.swift#L105-L114) 同写制表符文本和私有格数据。 | 可抽取 [EdmundCore 模块 12–39](https://github.com/I7T5/Edmund/blob/af21db16428a4b58eabbfa4f1bf7191caa00efca/Package.swift#L12-L39) 做独立对照，清单未导出库产品。[自建撤销 3–18](https://github.com/I7T5/Edmund/blob/af21db16428a4b58eabbfa4f1bf7191caa00efca/Sources/EdmundCore/TextView/EditorTextView%2BUndo.swift#L3-L18) 绕过系统栈。须验证折行格候选框，关掉切原文入口，补验独立横滚和手调列宽。 |
| R03 [swift-markdown-engine](https://github.com/werk-42/swift-markdown-engine) · [Apache 2.0](https://github.com/werk-42/swift-markdown-engine/blob/8f61b9e424192131fa72c08906696b911e0ecffe/LICENSE#L1-L5) · [2026-12-17](https://github.com/werk-42/swift-markdown-engine/commit/8f61b9e424192131fa72c08906696b911e0ecffe)（近期） | D，[Nodes 团队自述 17–25](https://github.com/werk-42/swift-markdown-engine/blob/8f61b9e424192131fa72c08906696b911e0ecffe/README.md#L17-L25)。[PasteHandling 24–56](https://github.com/werk-42/swift-markdown-engine/blob/8f61b9e424192131fa72c08906696b911e0ecffe/Sources/MarkdownEngine/TextView/NativeTextView/NativeTextView%2BPasteHandling.swift#L24-L56) 优先保留自家 Markdown，再转有块结构的 HTML。[TextDelegate 129–146](https://github.com/werk-42/swift-markdown-engine/blob/8f61b9e424192131fa72c08906696b911e0ecffe/Sources/MarkdownEngine/TextView/Coordinator/NativeTextViewCoordinator%2BTextDelegate.swift#L129-L146) 跳过拼字并区分复杂提交。 | 可直接试包和粘贴逻辑。[Tables 227–243](https://github.com/werk-42/swift-markdown-engine/blob/8f61b9e424192131fa72c08906696b911e0ecffe/Sources/MarkdownEngine/Styling/MarkdownStyler%2BTables.swift#L227-L243) 的活动分支仍显示淡色竖线，[宽表 34–59](https://github.com/werk-42/swift-markdown-engine/blob/8f61b9e424192131fa72c08906696b911e0ecffe/Sources/MarkdownEngine/Renderer/WideTableOverlay.swift#L34-L59) 显示图片。行内加粗单独粘贴也要另验。 |
| R04 [MarkEdit](https://github.com/MarkEdit-app/MarkEdit) · [MIT](https://github.com/MarkEdit-app/MarkEdit/blob/83fe78ed01fe2bacf8043389f92c067610b868e1/LICENSE#L1-L5) · [2026-12-21](https://github.com/MarkEdit-app/MarkEdit/commit/83fe78ed01fe2bacf8043389f92c067610b868e1)（近期） | B。[EditorWebView.swift 60–66](https://github.com/MarkEdit-app/MarkEdit/blob/83fe78ed01fe2bacf8043389f92c067610b868e1/MarkEditMac/Sources/Editor/Views/EditorWebView.swift#L60-L66) 包 WKWebView，[内核 36–42](https://github.com/MarkEdit-app/MarkEdit/blob/83fe78ed01fe2bacf8043389f92c067610b868e1/README.md#L36-L42) 是 CodeMirror 6。[input/index.ts 41–69](https://github.com/MarkEdit-app/MarkEdit/blob/83fe78ed01fe2bacf8043389f92c067610b868e1/CoreEditor/src/modules/input/index.ts#L41-L69) 限制拼字提交越过起始位置误删，[selection/index.ts 196–206](https://github.com/MarkEdit-app/MarkEdit/blob/83fe78ed01fe2bacf8043389f92c067610b868e1/CoreEditor/src/modules/selection/index.ts#L196-L206) 避免组合期延迟重定位。 | 可移植修正与测试。[table.ts 7–34](https://github.com/MarkEdit-app/MarkEdit/blob/83fe78ed01fe2bacf8043389f92c067610b868e1/CoreEditor/src/styling/nodes/table.ts#L7-L34) 只证明等宽和预览，交互表格另见 [R11](#r11)–[R12](#r12)。保护起点的办法依赖[折叠选区 57–77](https://github.com/MarkEdit-app/MarkEdit/blob/83fe78ed01fe2bacf8043389f92c067610b868e1/CoreEditor/src/modules/events/index.ts#L57-L77)，不能套到选区替换。 |
| R05 [Clearly](https://github.com/Shpigford/clearly) · [FSL-1.1-MIT](https://github.com/Shpigford/clearly/blob/e79f602d17806820b473f86b4ce3664e85692808/LICENSE#L1-L93) · [2026-08-28](https://github.com/Shpigford/clearly/commit/e79f602d17806820b473f86b4ce3664e85692808)（较早） | 原生编辑、网页预览。[EditorView.swift 328–355](https://github.com/Shpigford/clearly/blob/e79f602d17806820b473f86b4ce3664e85692808/Clearly/EditorView.swift#L328-L355) 避免界面绑定旧值抹掉标记文字，外部整篇替换后清旧撤销。[TableSupport.swift 3–25](https://github.com/Shpigford/clearly/blob/e79f602d17806820b473f86b4ce3664e85692808/Packages/ClearlyCore/Sources/ClearlyCore/Rendering/TableSupport.swift#L3-L25) 输出网页脚本。 | 只借鉴状态回写。[预览分离 134–145](https://github.com/Shpigford/clearly/blob/e79f602d17806820b473f86b4ce3664e85692808/README.md#L134-L145)，无法直接提供格内编辑。当前代码可见，许可含竞争用途限制，各版本公开满两年后另授 MIT。 |
| R06 [MarkdownKit](https://github.com/emdzej/markdownkit) · [Apache 2.0](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/LICENSE#L1-L5) · [2026-12-14](https://github.com/emdzej/markdownkit/commit/f9ba08545d57101846aaebaa473553198b4cb751)（近期） | D，[Notes my Way 引擎说明 15–27](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/README.md#L15-L27)。[拖列宽 194–219](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/Sources/MarkdownEngineCore/Renderer/TableGridView.swift#L194-L219)、[活动格输入框 227–254](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/Sources/MarkdownEngineCore/Renderer/TableGridView.swift#L227-L254)、[横滚分流 109–115](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/Sources/MarkdownEngineCore/Renderer/WideTableOverlay.swift#L109-L115) 都有代码。[整表替换 17–31](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/Sources/MarkdownEngineCore/TextView/NativeTextView/NativeTextView%2BTables.swift#L17-L31) 前后断开撤销合并。 | 最适合直接跑表格小样。[仅单行 391–404](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/Sources/MarkdownEngineCore/Renderer/TableGridView.swift#L391-L404)，激活时落格尾，[提交重排表源码 172–203](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/Sources/MarkdownEngineCore/Parser/MarkdownTable.swift#L172-L203)，列宽写扩展 `{cols="…"}`。要禁用[原文命令 376–387](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/Sources/MarkdownEngineCore/Renderer/TableGridView.swift#L376-L387)。[分支说明 353–376](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/README.md#L353-L376) 已移除双链，接口未稳定。 |
| R07 [BlockInputKit](https://github.com/afollestad/BlockInputKit) · [LGPLv3](https://github.com/afollestad/BlockInputKit/blob/19abc0cd7b02368391e5aacdf0a218eeee78bcc7/LICENSE.txt#L1-L12) · [2026-09-14](https://github.com/afollestad/BlockInputKit/commit/19abc0cd7b02368391e5aacdf0a218eeee78bcc7)（较早） | 原生分块。[每格独立文本视图 7–13](https://github.com/afollestad/BlockInputKit/blob/19abc0cd7b02368391e5aacdf0a218eeee78bcc7/Sources/BlockInputKit/AppKit/BlockItem/BlockInputTableCellTextView.swift#L7-L13)，[连续滚动定向 31–49](https://github.com/afollestad/BlockInputKit/blob/19abc0cd7b02368391e5aacdf0a218eeee78bcc7/Sources/BlockInputKit/AppKit/BlockItem/BlockInputTableOverflowScrollView.swift#L31-L49)，[先同步再记撤销 33–50](https://github.com/afollestad/BlockInputKit/blob/19abc0cd7b02368391e5aacdf0a218eeee78bcc7/Sources/BlockInputKit/AppKit/Mutation/BlockInputView%2BTableCellEditing.swift#L33-L50)。 | 借格间选区及滚动算法。[表格限制 645–674](https://github.com/afollestad/BlockInputKit/blob/19abc0cd7b02368391e5aacdf0a218eeee78bcc7/README.md#L645-L674) 包括跨格不施加格式、整表复制会规范化源码、按内容自动定宽。整套接入需接受其块模型。 |
| R08 [CotEditor](https://github.com/coteditor/CotEditor) · [源码 Apache 2.0，图像 CC BY-NC-ND 4.0](https://github.com/coteditor/CotEditor/blob/73b4496b8a12832ade6612a6ab1a51d6864f8d30/LICENSE#L1-L10) · [2026-12-22](https://github.com/coteditor/CotEditor/commit/73b4496b8a12832ade6612a6ab1a51d6864f8d30)（近期） | C。[LayoutManager 32–40](https://github.com/coteditor/CotEditor/blob/73b4496b8a12832ade6612a6ab1a51d6864f8d30/CotEditor/Sources/Document%20Window/Text%20View/LayoutManager.swift#L32-L40) 继承旧布局管理器。[异步高亮 1724–1752](https://github.com/coteditor/CotEditor/blob/73b4496b8a12832ade6612a6ab1a51d6864f8d30/CotEditor/Sources/Document%20Window/Text%20View/EditorTextView.swift#L1724-L1752) 在计算前后都检查拼字与选区。[打印视图 91–108](https://github.com/coteditor/CotEditor/blob/73b4496b8a12832ade6612a6ab1a51d6864f8d30/CotEditor/Sources/Document/Print/PrintTextView.swift#L91-L108) 为纸张另建布局。 | 借高亮前后的拼字检查及打印结构。[定位为纯文本 1–5](https://github.com/coteditor/CotEditor/blob/73b4496b8a12832ade6612a6ab1a51d6864f8d30/README.md#L1-L5)，不能直接供富表格使用。[颜色修正 1592–1612](https://github.com/coteditor/CotEditor/blob/73b4496b8a12832ade6612a6ab1a51d6864f8d30/CotEditor/Sources/Document%20Window/Text%20View/EditorTextView.swift#L1592-L1612) 也展示了主题变更后撤销可能带回旧属性。 |
| R09 [STTextView](https://github.com/krzyzanowskim/STTextView) · [GPLv3 或商业版](https://github.com/krzyzanowskim/STTextView/blob/c7d519318b06ebb7a99a641e4aa8831105d3b7d4/LICENSE.md#L1-L11) · [2026-10-06](https://github.com/krzyzanowskim/STTextView/commit/c7d519318b06ebb7a99a641e4aa8831105d3b7d4)（近期） | TextKit 2 自建 NSView，[替代 NSTextView 5–14](https://github.com/krzyzanowskim/STTextView/blob/c7d519318b06ebb7a99a641e4aa8831105d3b7d4/README.md#L5-L14)。[输入客户端 40–71](https://github.com/krzyzanowskim/STTextView/blob/c7d519318b06ebb7a99a641e4aa8831105d3b7d4/Sources/STTextViewAppKit/STTextView%2BNSTextInputClient.swift#L40-L71) 处理组合属性，[坐标转换 174–195](https://github.com/krzyzanowskim/STTextView/blob/c7d519318b06ebb7a99a641e4aa8831105d3b7d4/Sources/STTextViewAppKit/STTextView%2BNSTextInputClient.swift#L174-L195) 把文字矩形转为屏幕坐标。 | 只借诊断和复现。[反馈清单 233–261](https://github.com/krzyzanowskim/STTextView/blob/c7d519318b06ebb7a99a641e4aa8831105d3b7d4/README.md#L233-L261) 记录了光标、选区、长行问题，部分已修，不能推到 27.3。自建视图要另管输入客户端。 |
| R10 [CodeEditTextView](https://github.com/CodeEditApp/CodeEditTextView) · [MIT](https://github.com/CodeEditApp/CodeEditTextView/blob/d7ac3f11f22ec2e820187acce8f3a3fb7aa8ddec/LICENSE.md#L1-L4) · [2025-07-30](https://github.com/CodeEditApp/CodeEditTextView/commit/d7ac3f11f22ec2e820187acce8f3a3fb7aa8ddec)（较早） | E。[Typesetter 204–220](https://github.com/CodeEditApp/CodeEditTextView/blob/d7ac3f11f22ec2e820187acce8f3a3fb7aa8ddec/Sources/CodeEditTextView/TextLine/Typesetter/Typesetter.swift#L204-L220) 直接创建 Core Text 行。[设置组合串 92–117](https://github.com/CodeEditApp/CodeEditTextView/blob/d7ac3f11f22ec2e820187acce8f3a3fb7aa8ddec/Sources/CodeEditTextView/TextView/TextView%2BNSTextInput.swift#L92-L117) 暂停撤销，[候选框与命中 228–252](https://github.com/CodeEditApp/CodeEditTextView/blob/d7ac3f11f22ec2e820187acce8f3a3fb7aa8ddec/Sources/CodeEditTextView/TextView/TextView%2BNSTextInput.swift#L228-L252) 互转坐标。 | 仅作工作量样本。[作者限定为代码行 19–28](https://github.com/CodeEditApp/CodeEditTextView/blob/d7ac3f11f22ec2e820187acce8f3a3fb7aa8ddec/README.md#L19-L28)。组合更新将选区设到标记末尾，未按传入的选区重建串内光标。 |
| R11 [MarkEdit Interactive Tables](https://github.com/MarkEdit-app/MarkEdit-interactive-tables) · [MIT](https://github.com/MarkEdit-app/MarkEdit-interactive-tables/blob/b2077c307506bcb37835537e2be49963637a2871/LICENSE#L1-L4) · [2026-12-14](https://github.com/MarkEdit-app/MarkEdit-interactive-tables/commit/b2077c307506bcb37835537e2be49963637a2871)（近期） | B。[main.ts 1–28](https://github.com/MarkEdit-app/MarkEdit-interactive-tables/blob/b2077c307506bcb37835537e2be49963637a2871/main.ts#L1-L28) 接入 [R12 的 1.3.0 版 28–32](https://github.com/MarkEdit-app/MarkEdit-interactive-tables/blob/b2077c307506bcb37835537e2be49963637a2871/package.json#L28-L32)。[配置 36–48](https://github.com/MarkEdit-app/MarkEdit-interactive-tables/blob/b2077c307506bcb37835537e2be49963637a2871/README.md#L36-L48) 可切浏览器原生选区和编辑器绘制选区。 | 借宿主桥。[旧版兼容 3–10](https://github.com/MarkEdit-app/MarkEdit-interactive-tables/blob/b2077c307506bcb37835537e2be49963637a2871/src/compatibility.ts#L3-L10) 防格内点击冒泡被当作滚动条点击。需去除显示源码命令。 |
| R12 [codemirror-markdown-tables](https://github.com/MarkEdit-app/codemirror-markdown-tables) · [MIT](https://github.com/MarkEdit-app/codemirror-markdown-tables/blob/f2625c36324430e9245b9d829873bef45696f786/LICENSE#L1-L4) · [2026-11-11](https://github.com/MarkEdit-app/codemirror-markdown-tables/commit/f2625c36324430e9245b9d829873bef45696f786)（近期） | B。[格内嵌套编辑器 44–82](https://github.com/MarkEdit-app/codemirror-markdown-tables/blob/f2625c36324430e9245b9d829873bef45696f786/src/lib/componentModels/table/cell/cellEditor/cellEditor.ts#L44-L82)，[整表同步并共用主撤销栈 125–165](https://github.com/MarkEdit-app/codemirror-markdown-tables/blob/f2625c36324430e9245b9d829873bef45696f786/src/lib/codemirror/decoration/tableWidget.svelte.ts#L125-L165)，[横向滚动 12–23](https://github.com/MarkEdit-app/codemirror-markdown-tables/blob/f2625c36324430e9245b9d829873bef45696f786/src/lib/codemirror/decoration/tableWidgetTheme.ts#L12-L23)，[跨格框选与导航 62–89](https://github.com/MarkEdit-app/codemirror-markdown-tables/blob/f2625c36324430e9245b9d829873bef45696f786/README.md#L62-L89)。 | 可直接试作网页对照。[resize 109–126](https://github.com/MarkEdit-app/codemirror-markdown-tables/blob/f2625c36324430e9245b9d829873bef45696f786/src/lib/componentActions/resize/resizeActions.ts#L109-L126) 这条路径增减行列数量，没查到调单列宽度。[格内扩展 224–228](https://github.com/MarkEdit-app/codemirror-markdown-tables/blob/f2625c36324430e9245b9d829873bef45696f786/README.md#L224-L228) 不自动继承主编辑器快捷键。 |
| R13 [PortableMind md-editor](https://github.com/rickkoloski/portablemind-md-editor-mac) · [尚未许可](https://github.com/rickkoloski/portablemind-md-editor-mac/blob/8cca3c85d3e7edb351671a9dbd06723b9bcec59e/README.md#L126-L137) · [2026-12-10](https://github.com/rickkoloski/portablemind-md-editor-mac/commit/8cca3c85d3e7edb351671a9dbd06723b9bcec59e)（近期） | C，原生段落表格。[短格点击修正 93–140](https://github.com/rickkoloski/portablemind-md-editor-mac/blob/8cca3c85d3e7edb351671a9dbd06723b9bcec59e/Sources/Editor/LiveRenderTextView.swift#L93-L140)、[空白格输入与 Tab 205–266](https://github.com/rickkoloski/portablemind-md-editor-mac/blob/8cca3c85d3e7edb351671a9dbd06723b9bcec59e/Sources/Editor/LiveRenderTextView.swift#L205-L266)、[零宽占位 20–44](https://github.com/rickkoloski/portablemind-md-editor-mac/blob/8cca3c85d3e7edb351671a9dbd06723b9bcec59e/Sources/Editor/Renderer/Tables/TK1TableBuilder.swift#L20-L44)。 | 只参考问题和实验。[序列化 37–54](https://github.com/rickkoloski/portablemind-md-editor-mac/blob/8cca3c85d3e7edb351671a9dbd06723b9bcec59e/Sources/Editor/Renderer/Tables/TK1Serializer.swift#L37-L54) 与 [移除零宽字符 103–116](https://github.com/rickkoloski/portablemind-md-editor-mac/blob/8cca3c85d3e7edb351671a9dbd06723b9bcec59e/Sources/Editor/Renderer/Tables/TK1Serializer.swift#L103-L116) 需防止丢失对齐或用户原有字符。未找到开源许可。 |

## 6. 第一步的小样怎么做

**先录 12 项，再写一页原生样本。** 先拿同一份无隐私内容的测试文档，在 Bear 和现有编辑器各做 M03、M04、M05、I04、I06、I10、I11、L01、T10、T21、T22、T24。实际遇到当前版本不支持的动作，记录“不支持”，按你的硬需求另判。不要先迁数据库、重写解析器或接通全套工具栏。〔推测〕

样本内容用标题、带粗体和 120 字符网址的两段、从 8 开始的三级列表、一个任务、4 行 3 列和一张 8 列宽表。表上留一行，表内留空单元格、折行中文、转义竖线与两处同名链接。另放一张延迟得知高度的图片。取相同片段生成 6 万、20 万字及一个 2 万字不换段的副本。统一版心宽、字重、行距，先关闭自动纠正和打字机模式，再用日常设置复测。[X00](#x00) [B08](#b08) [R02b](#r02b)

以下次数和阈值是为本项目设的**初始验收线〔推测〕**，都不是 Bear 已公布的成绩。对照用同一操作的 Bear 实测值。没有 Bear 值时可按绝对线找故障，暂不宣布追平。

| 顺序及范围 | 通过标准 | 不通过时做什么 |
|---|---|---|
| 0 固定基线 | 12 项各三次，存应用版本、实际键序、录像和复制出的原文。同一动作不稳定则补至十次，列所有结果 | 先区分版本、偏好、输入源和文档。不要把猜测写死成产品规则 |
| 1 同进程独窗，纯正文与记号 | 用 NSTextView(usingTextLayoutManager: false)。M03–M12、L01–L02 每项 20 次，左右双向和前后按键都测。零残缺记号、零多余停顿。非换行移动时下段纵移 ≤1 pt，短粗体首字横移 ≤2 pt，或明确记录并接受与 Bear 实测相同的偏移 | 重显必挤字时先改成边注或固定预留位，地址改浮层。若精确点击与选区仍无法同时满足，单独试 D 的同一段。不要靠频繁重放光标补救 [X01](#x01) |
| 2 真拼音、列表与撤销 | 普通段、粗体边、链接边、空列表、有序项、表上一行，每处 50 次，含覆盖选区、退格、Esc、数字、两次回车和切焦。300 次零吞字、重复、意外续项、旧正文被撤。I10–I14 结果可解释，连续 60 字不被一次清空 | 禁用装饰和自动规则逐一加回。无装饰也错时在系统纯文本控件与 D 复验，先判输入源还是编辑器。若只 C 错，转 D |
| 3 一张活动表格 | T02–T24。改左格再点空右格、宽表横滚选词、组合时切格各 50 次。零错格、零漏字、零竖线闪现。点折行中部落在所点字符，候选显示在当前格附近。跨格复制到表格软件恢复相同行列，拖列宽后重开偏差 ≤1 pt | 仅活动单元格失焦出错，保留正文，试 [R07](#r07) 的可见格多视图。若都失败，试 [R02](#r02) 的同一主视图。若仅表格能在网页通过，才重评 B |
| 4 文档级撤销与无损 | 依次在 B2 改字、加一行、回正文写字。三次撤销依次退正文、退结构、退格内字，重做完全还原。连续 100 循环，未改字节、换行、列对齐、双链、表外数据零变化 | 若依赖旧视图或两个撤销栈各消费一次，停止接功能。改用带版本的原文补丁，写入前验证旧范围和文本 |
| 5 混排与长用 | 6 万字为日常门槛，20 万字、超长段和 600×6 为压力诊断。冷热打开各 10 次，记录到可输入及末尾首键。常规编辑至少 200 次，按同帧率录像，p95 不比 Bear 多一帧。快速滚动 50 轮，图片加载后静止锚点误差 ≤2 pt，无反跳、焦点漂移或崩溃 | 若只 C 在日常样本持续慢，取同一输入换 D 对拍。压力样本慢先看全量重绘、布局和常驻格数，单独标延迟，不允许损坏正文 |
| 6 最小嵌入和导出 | 只接一个宿主矩形、一次弹窗、一次切篇。100 轮弹出、⌘F、撤销、缩放、明暗切换不丢焦、不双发。取一张跨页宽表、一张图、一道公式，PDF 不漏列、不切字。Word 保留可编辑文字和表格 | 独窗通过、嵌入失败，直接保留 F 的同进程窗口。PDF 漏内容先停接导出，检查离屏分页，不回头重写输入核心 |

**怎样从失败找到原因〔推测〕** 记录每次回调之前和之后的文档版本、目标控件、原文范围及光标矩形。同一动作依次关掉样式、表格覆盖层和网页桥接，一次只改一项。只在开启样式时失败，修范围映射。只在有表时失败，查焦点移交与行高。独窗正常而嵌入失败，查宿主事件。出现切换通知时先抓首次调用位置，防止把 TK1 的结果标成 TK2。[N01](#n01) [X02](#x02)

**长测脚本〔推测〕** 每次改输入逻辑，跑 10 个固定种子，每个 1,000 步，混入过期高亮、滚动、撤销、重做和切篇。每 100 步重放到同一修订，比较原文和选区。再做 45 分钟真机循环，每 5 分钟打开相同文档后关掉，等异步任务结束。连续三轮存活视图数仍上涨就查引用关系。失败保存种子、最近 30 步和当时视口，二分缩短到稳定复现。只记录测试文本。[N16](#n16) [R02a](#r02a)

**何时值得迁移〔推测〕** 第 1–4 关有任何数据损坏都不进入主应用。通过后，拿三段日常写作任务各做两轮，交替先用 Bear 或小样。只计被迫停笔、纠正错位和意外撤销的次数。六轮至少五轮小样不多于 Bear，且你盲看裁掉应用外框的录屏时没有反复察觉同一类跳动，再补剩余功能。此门槛是个人验收，不作统计显著性声明。最后用第 9 节全表和自有语法导出样本做迁移验收，保留旧编辑器只读回看，避免双写。

## 7. 反面意见

| 最可能判断错的地方 | 反证 | 会改变推荐的结果〔推测〕 |
|---|---|---|
| 把实现问题当成平台问题 | 已证实，CM6 能保留目标横坐标，有格内扩展。MarkEdit 有独立好评，Bear 也维护网页编辑器 [W06](#w06) [W16](#w16) [R12](#r12) [B46](#b46) | 在现有 WKWebView 中，B1 以同一组动作通过第 1–5 关，且没有可辨别的中文差距，就保留网页宿主与 PDF 管线 |
| 高估 TK1 的长期优势 | 已证实，Edmund 的混排首键迫使迁移，27 新增附件复用与折叠实践。TK1 隐字退格又确实会破坏源文 [R02b](#r02b) [N09](#n09) [X01](#x01) | D 用 [R06](#r06) 改多行输入后，在相同样本零回退、零原文损坏，C 仍出现长尾或删错。此时换 D |
| 自建表格做多了 | 已证实，PortableMind 用系统表格成功减少自绘代码，空白格文字逸出又未在本机简单调用中复现 [R13](#r13) [X05](#x05) | 若放在独立横滚区里的第二个系统表格视图能通过第 3、4 关，保留 C，换表格实现 |
| 强求嵌入反而破坏原生手感 | 已证实，宿主和原生都能改焦点，图层和键盘事件分属不同对象 [N12](#n12) [N13](#n13) [N14](#n14) | 独窗稳定、同级视图在弹窗或动画期间可重复丢候选，采用 F。避免为了视觉一体牺牲输入稳定性 |

## 8. 没查清的问题

| 未知 | 已查范围与下一项能排除歧义的证据 |
|---|---|
| 当前 Bear 的宿主类、表格内部对象和撤销策略 | 查过团队公告、开发者回复、Lettera 项目页、Mac 帮助及版本史。需要开发者说明才能定内部类。外部手感可直接按 M、I、T 组录像，尤其是拖选方向和撤销边界 [B01](#b01) [B03](#b03) [B08](#b08) [B11](#b11) |
| 当前版本的标记位移、精确换格、查找隐藏内容及位置失效时间 | 帮助只给部分结果。按第 9 节固定版本复核。2.x 与 3.x 单独记，冷启动和短期切回分开 [B05](#b05) [B06](#b06) [B07](#b07) [B21](#b21) |
| 27.3 自带 WebKit 具体含哪些补丁 | 已查主干、缺陷库和旧版 Safari 复现。必须对目标 WKWebView 记录构建信息、实际键序、组合状态和选区，不能按 Safari 或主干日期代入 [W02](#w02) [W03](#w03) [W04](#w04) [W05](#w05) |
| 现有 App 的真实事件顺序、列宽存法和导出方言 | 目前依据任务书。拿同一段 Markdown 的编辑前后字节、带版本的事件轨迹和现有 PDF／Word 金样比较。未假设具体仓库或修改项目 [X00](#x00) |
| 后续系统会否移除 TK1、旧缺陷在本机是否仍在 | 查过 WWDC21、22、26、27 发布说明、27.3 SDK、开发者反馈。没有公开期限。每次 SDK 升级保留 [X01](#x01)–[X05](#x05)、长表与真机拼音回归 [N01](#n01) [N03](#n03) [N07](#n07) [R09a](#r09a) |
| 实际长期表现 | 这次没有运行开源编辑器、Bear 和完整宿主。源码可证明路径存在，无法证明终端手感。第 6 节给出上线前能推翻建议的实验 |

## 9. Bear 行为对照清单（附录）

只在专用测试笔记上操作。先记 Bear 版本与构建号、macOS、输入源、字体、行宽、缩放、屏幕倍率。打开「隐藏 Markdown」，有打字机模式时先关闭。Bear 2.9.4、3.0.2 都改过表格，3.0.3 加入打字机模式，跨版本分开记录 [B05](#b05)、[B08](#b08)。以下是可验证的预期，未在 Bear 实机执行。

给每行记「Bear 实际 / 小样实际 / 录像帧号」。量位移时固定同一可见字和下一段首字，分开记横移、纵移、换行数和滚动量，用屏幕点（pt）比较。需要核对源文时用「Copy As → Markdown」粘进纯文本对照窗 [B25](#b25)。不能只看渲染效果。

### 9.1 记号、选区与删除

| 编号 | 单项操作与具体步骤 | Bear 预期或应记录的结果 | 依据 |
|---|---|---|---|
| M01 | 写 `甲 **乙丙** 丁 **戊己**`，把光标移至下段 | 星号隐藏，粗体保留 | 已证实 [B17](#b17)、[B19](#b19) |
| M02 | 只选中「乙丙」 | 对应粗体的星号可见。第二组是否仍隐藏待实测 | 已证实 [B17](#b17) |
| M03 | 从「甲」逐次按 → 穿过两组粗体，逐键截图 | 待实测。记每次显隐在进入段落、碰到边界或进入词内的哪一步发生，有无多按一次才前进 | [B17](#b17) 只明确选中 |
| M04 | 在隐藏星号的「乙丙」间单击，用前后帧比「乙」的横坐标 | 待实测。2.0.7 有用户报告词首右移，无可靠固定距离 | 二手 [B30](#b30) |
| M05 | 把 标签为「乙丙」的链接 放行尾，地址补至 120 字符，用 → 进入 | 待实测。记是否露出完整地址、下段跳多少、移出后是否回原处 | [B07](#b07) 只涉及选取 |
| M06 | 从左向右拖过链接标签，复制 Markdown | 待实测。核对两侧括号、地址是否成对进入剪贴板。历史上出现过漏选记号 | 已证实存在过问题 [B07](#b07) |
| M07 | 从链接右侧反向拖回同一可见起点，复制 Markdown | 待实测。与 M06 逐字比较，记录鼠标松开前后位置 | [B07](#b07)、[B30](#b30) 为测试线索 |
| M08 | 写 `## 乙丙`，从下段按 ↑ 进入标题 | 待实测。记左侧是标题图标还是井号、正文起点是否移动 | [B19](#b19) 仅确认标题格式 |
| M09 | 选「乙丙」按英文半角左括号 | 两边加括号，原字保留 | 已证实 [B18](#b18) |
| M10 | 从第一段末字按住 ⇧ 连按 ↓，跨空行及列表，复制 Markdown | 待实测。核对换行、缩进、列表前缀和选区方向 | 未见具体规则 |
| M11 | 跨两段拖选「粗体后半 → 下一段前半」，按 ⌫ | 待实测。记录合段、残留记号和光标落点 | 未见具体规则 |
| M12 | 输入 `甲👩🏽‍💻乙`，在「乙」前按一次 ⌫ | 待实测。看删除完整表情还是一个组成部分，光标是否越过「甲」 | 未见具体规则 |
| M13 | 拖选列表中文字后输入半角双引号，静止一秒 | 应包裹选区。检查行底残影，旧版 Mac 有报告 | 已证实 [B18](#b18)、[B09](#b09) |
| M14 | 粗体输入模式写「甲」，再次按 ⌘B 后写「乙」 | 「乙」退出粗体 | 已证实 [B18](#b18) |
| M15 | 将光标置于标题下第三段，鼠标移到标题左侧点折叠箭头 | 隐去子内容。原选区会被隐藏时，开发者描述会移到标题附近 | 已证实 [B19](#b19)、[B27](#b27) |

### 9.2 拼音与撤销

| 编号 | 单项操作与具体步骤 | Bear 预期或应记录的结果 | 依据 |
|---|---|---|---|
| I01 | 在 `甲乙` 中间输入 `zhongwen`，空格确认「中文」 | 待实测。记候选框位置、原文、光标与提交次数 | [B42](#b42) 是团队对旧版的说明 |
| I02 | 拼到 `zhongw` 时按 ⌫，再补 `wen` 选词 | 待实测。记录删除的是待选字母还是已经写好的字 | 未见具体规则 |
| I03 | 在粗体结尾拼 `shurufa`，按 Esc | 待实测。查取消后是否残留字母、星号或多余撤销步骤 | 未见具体规则 |
| I04 | 在有序列表项尾拼 `zhongwen`，候选打开时按 ↩ | 待实测。区分输入源提交原拼音、确认候选、编辑器续项 | 未见具体规则 |
| I05 | 输入 `[[` 后拼已有中文文章标题，候选可见时按 ↓ | 待实测。分别记录输入法、文章补全框、正文光标哪一个响应 | [B19](#b19)、[B42](#b42) |
| I06 | 在高亮词中拼字，候选未确认时按 ⌘Z | 待实测。记录旧正文、组合串、候选和下一次撤销各发生什么 | 未见具体规则 |
| I07 | 拼字未完成时按 ⌘Tab 切应用再返回 | 待实测。记录保留、取消或提交，检查是否多次上屏或跨位置插入 | 未见具体规则 |
| I08 | 在 6 万字末段拼字，同时用触控板滚动半屏 | 待实测。记候选框与插入点距离、滚动是否回弹 | 未见具体规则 |
| I09 | 在同一英文行中间用拼音插入首个汉字 | 待实测。量行高、基线、下一行纵坐标，不与记号位移混算 | 二手 [B31](#b31) |
| I10 | 用系统拼音分 30 次确认「中文」，不移动光标，按一次 ⌘Z | 待实测。数实际退回多少字，不能先认定会按词撤销 | 未见分组规则 |
| I11 | 重做 I10，在第 15 次后停 3 秒 | 待实测。记录一次 ⌘Z 回到第几次确认，比较 I10 | 未见时间阈值 |
| I12 | 重做 I10，在第 15 次后加一个中文句号 | 待实测。记录标点是否切分撤销 | 未见分组规则 |
| I13 | 用英文键盘连续敲 60 个字母再 ⌘Z | 待实测。与 I10 区分连续打字和多次输入法确认 | 未见分组规则 |
| I14 | 写「甲乙」，按 ←，插入「中」，按 ⌘Z | 待实测。记撤销内容和光标回到何处 | 未见分组规则 |
| I15 | 删除测试文字，切另一篇后立即切回按 ⌘Z | 待实测。2.3.9、macOS 14.4.1 用户曾报告无法撤销，须和同篇连续撤销分开 | 二手 [B29](#b29) |

### 9.3 粘贴、拖动与列表

| 编号 | 单项操作与具体步骤 | Bear 预期或应记录的结果 | 依据 |
|---|---|---|---|
| P01 | Safari 选含粗体、链接和二级列表的网页片段，⌘C 后在空行 ⌘V | 有富文本时优先取它转 Markdown。逐项保留程度待实测 | 已证实 [B10](#b10) |
| P02 | 保留 P01 剪贴板，在另一空行选 Paste From → Plain Text | 走纯文本路径。原文本若含 Markdown，仍要检查其渲染 | 已证实 [B10](#b10) |
| P03 | 保留 P01 剪贴板，选 Paste From → HTML | 待实测。记菜单是否可用、链接与缩进同 P01 有何差别 | 二手 [B36](#b36) |
| P04 | 在 TextEdit 富文本模式复制带粗体和缩进的两段，⌘V | 有富文本时转 Markdown。段距和列表层级是否丢失待实测 | 已证实 [B10](#b10) |
| P05 | 在纯文本模式复制字面 `**中文**`，粘到空行 | 应显示粗体，移出后隐藏星号 | 较可信 [B10](#b10)、[B17](#b17) |
| P06 | 选中「资料」，把已复制的单个 URL 粘上 | 保留标签「资料」，变为链接 | 已证实 [B18](#b18) |
| P07 | 复制两行 Swift，右键 Paste From → Code | 作为代码片段插入，检查语言是否需要手选 | 已证实 [B26](#b26) |
| P08 | 复制带表头的 HTML 表到普通空行 | 支持以表格形式导入。逐格核对中文、空格及换行 | 已证实 [B24](#b24) |
| P09 | 拖动同篇已选中的「乙丙」到下一段，释放 | 待实测。记源是否消失、目标是否只插入一次，以及一次撤销的结果 | 二手 [B37](#b37) 仅提到可拖选区 |
| P10 | 按住 ⌥ 重复 P09 | 待实测。区分复制、移动和忽略 | 未见具体规则 |
| P11 | 鼠标长按第二个无序列表圆点，拖到第一项前 | 列表项重新排序。含子项时另记子项是否同行 | 已证实 [B20](#b20) |
| L01 | 等宽短行下放更长列表，上一行第 6 个汉字后按 ↓ | 待实测。记着陆字符及屏幕横坐标，不能预设首列或同字符序号 | 未见具体规则 |
| L02 | 从 L01 落点按 ↑ | 待实测。记录是否恢复原横向位置 | 未见具体规则 |
| L03 | 行首写 `8. 甲`，末尾 ↩ | 续为 9，继续写字再回车观察到 10 时缩进 | 已证实 [B20](#b20) |
| L04 | 写 `- 甲`，末尾 ↩ | 应续出同级空项 | 较可信 [B20](#b20) |
| L05 | 在顶层列表项末连按两次 ↩ | 退出列表。嵌套层中相同操作可退一级 | 已证实 [B20](#b20) |
| L06 | 在有内容的列表项末 ⇧↩ | 新行没有项目符号 | 已证实 [B20](#b20) |
| L07 | 置光标在第二项，按 Tab | 向内缩进一级 | 已证实 [B20](#b20)、[B21](#b21) |
| L08 | 置光标在子项，按 ⇧Tab | 向外退一级 | 已证实 [B20](#b20)、[B21](#b21) |
| L09 | 在自动续出的空编号后按一次 ⌫ | 团队建议用退格清掉编号以换列表类型。精确剩余字符待实测 | 已证实有此建议 [B28](#b28) |
| L10 | 在非空二级无序项首字前按一次 ⌫ | 待实测。区分退一级、去前缀或合并上一行 | 未见具体规则 |
| L11 | 删除有序列表第 2 项 | 待实测。检查第 3 项是否变号，记撤销是否同时还原编号 | [B20](#b20) 仅确认续号 |
| L12 | ⌘T 创建任务，写「甲」，按 ⌘. | 切换完成状态。另记是否自动排序及对应设置 | 已证实 [B21](#b21) |
| L13 | 已勾选任务行末按 ↩ | 待实测。记是否续未勾选任务、继承缩进 | 未见具体规则 |

### 9.4 表格

用 3 列 4 行表，每格写不同坐标，第一行是表头。多行测试在 B2 进行。表外上下各加一段作定位参照。

| 编号 | 单项操作与具体步骤 | Bear 预期或应记录的结果 | 依据 |
|---|---|---|---|
| T01 | 空行按 ⌥⌘T | 创建表格，表头加粗 | 已证实 [B21](#b21)、[B23](#b23) |
| T02 | 在 B2 点入、输入「甲」并移出 | 可直接编辑。检查进入、退出、选中整表时有无竖线或分隔行短暂露出 | 已证实可编辑 [B23](#b23)，显隐待实测 |
| T03 | B2 中按 Tab | 待实测。记目标坐标、落点和前一格的选区变化 | 二手 [B33](#b33) |
| T04 | B2 中按 ⇧Tab | 待实测。记是否回 A2、全选还是仅放光标 | 二手 [B33](#b33) |
| T05 | 最后一格按 Tab | 待实测。区分增行、回绕、跳出 | 二手 [B33](#b33) |
| T06 | B2 的两字间按 ↩ | Panda 旧版在格内换行。现版结果和复制出来的换行表示待实测 | 已证实旧版 [B12](#b12) |
| T07 | B2 内有两行，在首行按 ↓ | 待实测。看先走格内下一行还是 B3 | 未见具体规则 |
| T08 | B2 最末行按 ↓ | 待实测。记录 B3 的落点、滚动量 | 未见具体规则 |
| T09 | B2 首字前按 ← | 待实测。记留格、跨到 A2 或跳出表 | 未见具体规则 |
| T10 | 由 A2 拖到 B3 后复制 | 待实测。区分矩形、连续文本、整表、仅单格。2025 年用户称无多格选择 | 二手 [B32](#b32) |
| T11 | 从表前段中拖过表至表后段中，复制 Markdown | 待实测。查表是否被当成整体、上下段边界是否残缺 | 未见具体规则 |
| T12 | 先选一段正文，再直接点入 B2 | Panda 旧版清除正文选区。现版待实测 | 已证实旧版 [B12](#b12) |
| T13 | B2 内按 ⌃⌘↓ | 当前快捷键页列为加行。另核对菜单，旧博客写 ⌃⌘↩ | 已证实资料有差异 [B21](#b21)、[B24](#b24) |
| T14 | B2 内按 ⌃⌘→ | 当前快捷键页列为加列。另核对菜单，旧博客写 ⇧⌘↩ | 已证实资料有差异 [B21](#b21)、[B24](#b24) |
| T15 | B2 内按 ⌃⌘⌫ | 删除行 | 已证实 [B21](#b21) |
| T16 | B2 内按 ⌃⇧⌘⌫ | 删除列 | 已证实 [B21](#b21) |
| T17 | 点 B2 三点菜单，选择居中 | B 列居中 | 已证实 [B24](#b24) |
| T18 | 打开单元格菜单，检查整表复制项 | 可复制为 CSV、HTML 或 Markdown | 已证实 [B23](#b23) |
| T19 | 拖 B、C 列分界线并重开 | 2025 年开发者明确当时没有手调。现版能否拖和持久化待实测，作为本项目独立需求 | 已证实历史限制 [B04](#b04)、[B14](#b14) |
| T20 | 缩到正文只容 40 个汉字，加入 8 列长文字，在表内横滑 | 宽表可能出现横滚。记正文是否跟移、斜滑归属、折行高度 | 较可信 [B05](#b05)、[B08](#b08) |
| T21 | 横滚到最右格，输入 `zhongwen` 保留候选 | 待实测。候选框是否跟随当前格，明暗色下是否下沉或看不清 | 旧版繁中报告 [B15](#b15) |
| T22 | B2 拼字中点 C2，随后回到 B2 | 待实测。检查末字丢失、重复、写到新格。韩文旧例仅说明值得测 | [B16](#b16) |
| T23 | B2 有候选时按 Tab | 待实测。记输入法、表格、窗口谁处理了按键 | 未见具体规则 |
| T24 | B2 改字后增一行，再回正文写字，逐次 ⌘Z | 待实测。记录正文、结构、单格撤销顺序和焦点，随后逐步重做 | [B08](#b08) 只确认历史修复 |
| T25 | 在 B2 输入 `[[` 并拼出中文标题 | 旧版支持格内文章链接补全，候选窗口重叠和上屏顺序待实测 | 已证实旧版 [B43](#b43) |
| T26 | 在 600 行 × 6 列的副本顶部和底部各点一格 | 2.6.5 宣布修复长表意外滚动。记当前焦点及滚动目标是否反向偏移 | 已证实修复记录 [B08](#b08)、[B35](#b35) |
| T27 | 打开同一长表，在笔记内查找最后一格的唯一词 | 待实测。记命中、时间和内存峰值，先测 100 行再扩大 | [B03](#b03) 提供压力样本，[B08](#b08) 记录后续优化 |

### 9.5 查找、重开与其他嵌入内容

| 编号 | 单项操作与具体步骤 | Bear 预期或应记录的结果 | 依据 |
|---|---|---|---|
| F01 | 在正文按 ⌘F，搜「中文」，按 ↩ | 在当前笔记中定位首个命中 | 已证实 [B22](#b22) |
| F02 | 多个命中时按 ⌘G | 跳下一处 | 已证实 [B22](#b22) |
| F03 | 多个命中时按 ⇧⌘G | 跳上一处 | 已证实 [B22](#b22) |
| F04 | 在正文按 ⌥⌘F，输入替换词，点全部替换 | 替换笔记文本，图片和 PDF 内文字不改 | 已证实 [B22](#b22) |
| F05 | 查找只存在于折叠段的词 | 待实测。记是否展开、关闭查找后是否还原 | 未见具体规则 |
| F06 | 查找仅在链接目标中的网址片段 | 待实测。记是否命中隐藏地址，是否撑开链接 | 未见具体规则 |
| F07 | 长文滚到第 200 段，光标放第 8 字后，切另一篇 5 秒再切回 | 设计上短期保留本机滚动和光标，具体 5 秒结果待实测 | 已证实 [B06](#b06) |
| F08 | 重做 F07，隔 30 分钟、次日各观察一次 | 状态会超时清除，时限未公开。用两份副本，避免中途重新访问 | 已证实 [B06](#b06) |
| F09 | 记录同一位置，退出 Bear 后立即重开 | 待实测。分开记打开哪篇、首段位置、选区和焦点 | [B06](#b06) 没有承诺跨重启 |
| F10 | 把代码块中第二行选中 | 待实测。量围栏显示时的高度变化、选中的行是否换了 | [B12](#b12)、二手 [B34](#b34) |
| F11 | 代码块内第一次按 ⌘A | 仅选代码 | 已证实 [B18](#b18) |
| F12 | 延续 F11 再按 ⌘A | 全选整篇 | 已证实 [B18](#b18) |
| F13 | 选中文字按 ⇧⌘M，点标记图标 | 默认绿色，可切换五种颜色 | 已证实 [B38](#b38) |
| F14 | 写 `> [!TIP]`，下一行写 `> 示例`，点提示块图标 | 可换提示类型 | 已证实 [B39](#b39) |
| F15 | 点击已有行内公式 `$x^2$` | 显示源码，右侧实时预览，移出后收起源码 | 已证实 [B40](#b40) |
| F16 | 点开独立块公式 | 源码下方预览，移出后隐藏源码 | 已证实 [B40](#b40) |
| F17 | 点击已有 Mermaid 图 | 上方出现代码，下方预览，移出后收起代码 | 已证实 [B41](#b41) |
| F18 | 悬停图片并拖动右下角手柄 | 图片缩放，另记锚点和邻近段是否跳动 | 已证实可缩放 [B19](#b19) |
| F19 | 右键 PDF 附件，选择隐藏预览 | 收起 PDF 预览，记录光标位置 | 已证实 [B19](#b19) |

## 10. 来源列表

检索与本机验证截至 2026-12-22。**已证实**指原始文档、源码、作者直接陈述或可复查的测试结果，只覆盖列出的版本和条件。**较可信**指多个独立来源方向一致。**推测**指归因、选型和验收建议。用户复现只能证明确有该报告，不能认定所有机器都会发生。未标日的在线文档以检索日为准。源码行号对应链接中的提交，非项目当前安装版本。

### 本机、系统、迁移与宿主

| 编号 | 日期 | 性质与出处 |
|---|---|---|
| <a id="x00"></a>X00 | 2026-12-22 收到 | 一手，用户《调研任务书》第 2、3 节与本次确认的整表选区边界。机型 M3、18 GB、macOS 27.3。任务书未给原始计时脚本，未把它与本机回调实验合并统计 |
| X01–X05 | 2026-12-22 | 一手，[第 4.5 节的本机验证记录](#probes)。测试用系统头文件相对 `AppKit.framework/Headers` 定位 |
| <a id="n01"></a>N01 | 2021-06、2022-06 | 一手，[WWDC21，38:08 起，切换机制](https://developer.apple.com/videos/play/wwdc2021/10061/?time=2288)、[WWDC22，兼容模式、表格、打印与字形 API](https://developer.apple.com/videos/play/wwdc2022/10090/)、[AppKit TextKit 现行说明](https://developer.apple.com/documentation/appkit/textkit)、[显式初始化](https://developer.apple.com/documentation/appkit/nstextview/init%28usingtextlayoutmanager%3A%29) |
| <a id="n02"></a>N02 | SDK 27.3，在线页未标日 | 一手，[NSTextInputClient](https://developer.apple.com/documentation/appkit/nstextinputclient)、[组合串与相对选区](https://developer.apple.com/documentation/appkit/nstextinputclient/setmarkedtext%28_%3Aselectedrange%3Areplacementrange%3A%29)、[解除标记](https://developer.apple.com/documentation/appkit/nstextinputclient/unmarktext%28%29)。本机 NSTextInputClient.h 33–77，尤其 43、55、71 行 |
| <a id="n03"></a>N03 | SDK 27.3，在线页未标日 | 一手，[NSLayoutManager](https://developer.apple.com/documentation/appkit/nslayoutmanager)、[null 字形](https://developer.apple.com/documentation/appkit/nslayoutmanager/glyphproperty/null)。本机 NSLayoutManager.h 45、69、130、183、394–395 行，NSTextView.h 97–101 行 |
| <a id="n04"></a>N04 | 2024-08 | 一手，[苹果技术支持工程师解释目标范围定位、视口和滚动条估算](https://developer.apple.com/forums/thread/761364)，[切换通知](https://developer.apple.com/documentation/appkit/nstextview/didswitchtonslayoutmanagernotification)，NSTextView.h 729–730 行 |
| <a id="n05"></a>N05 | SDK 27.3，在线页未标日 | 一手，[切断撤销合并](https://developer.apple.com/documentation/appkit/nstextview/breakundocoalescing%28%29)、[变更前检查](https://developer.apple.com/documentation/appkit/nstextview/shouldchangetext%28in%3Areplacementstring%3A%29)。NSTextView.h 403–408、669 行。回放专用 insertText 不是业务改文档的通用接口 |
| <a id="n06"></a>N06 | 未标日 | 一手，[NSTextView](https://developer.apple.com/documentation/appkit/nstextview)、[读取粘贴板](https://developer.apple.com/documentation/appkit/nstextview/readselection%28from%3A%29)、[拖动类型](https://developer.apple.com/documentation/appkit/nstextview/dragoperation%28for%3Atype%3A%29)、[查找条](https://developer.apple.com/documentation/appkit/nstextview/usesfindbar)、[NSTextFinder](https://developer.apple.com/documentation/appkit/nstextfinder) |
| <a id="n07"></a>N07 | macOS 27，2026 | 一手，[苹果发布说明，AppKit 条目 163365571](https://developer.apple.com/documentation/macos-release-notes/macos-27-release-notes) |
| <a id="n08"></a>N08 | 苹果归档，旧版 | 一手，[Using Text Tables，尤其 Listing 3](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/TextLayout/Articles/TextTables.html)、[NSTextTable](https://developer.apple.com/documentation/appkit/nstexttable)。本机 NSTextTable.h 151–166 行。旧文只用来确认模型 |
| <a id="n09"></a>N09 | 2026-06，SDK 27.3 | 一手，[WWDC26 折叠、19:56 后附件复用](https://developer.apple.com/videos/play/wwdc2026/370/)、[NSTextAttachmentViewProvider](https://developer.apple.com/documentation/appkit/nstextattachmentviewprovider)。本机 NSTextView.h 59–61、499–500 行，NSTextLayoutManager.h 383–400 行 |
| <a id="n10"></a>N10 | 2019-04-06 | 一手，[GitHub Flavored Markdown 0.29 表格语法与竖线转义](https://github.github.com/gfm/#tables-extension-)。仅作兼容参照，当前 App 自定义语法优先 |
| <a id="n11"></a>N11 | 未标日、2026-11-28、2026-06-05 | 一手，[Rob Winters 的 Albatross 迁回复盘](https://robwinters.github.io/portfolio.html)、[Coffee 作者谈首屏、表格和折叠](https://forums.swift.org/t/coffee-a-markdown-notes-app-for-mac-built-on-appkit-and-textkit-2-with-an-mcp-server-in-swift/91177)、[EdgeMark 2.0 迁移提交](https://github.com/Ender-Wang/EdgeMark/commit/e6781dad4587e58c8cae3040a1e5695b9a75d1b7) |
| <a id="n12"></a>N12 | 2026-12-22、12-13 | 一手，Tauri [平台句柄 199–224](https://github.com/tauri-apps/tauri/blob/58698d1102a6e7e64a529fd395391ea488bec268/crates/tauri/src/webview/mod.rs#L199-L224)、[主线程与版本提示 1942–2006](https://github.com/tauri-apps/tauri/blob/58698d1102a6e7e64a529fd395391ea488bec268/crates/tauri/src/webview/mod.rs#L1942-L2006)、[窗口句柄 1746–1768](https://github.com/tauri-apps/tauri/blob/58698d1102a6e7e64a529fd395391ea488bec268/crates/tauri/src/window/mod.rs#L1746-L1768)。Wry [父视图与焦点 749–778](https://github.com/tauri-apps/wry/blob/53c99f5dfa3ba5227f73ca2f45290a9c27db439d/src/wkwebview/mod.rs#L749-L778)、[页面缩放 1054–1060](https://github.com/tauri-apps/wry/blob/53c99f5dfa3ba5227f73ca2f45290a9c27db439d/src/wkwebview/mod.rs#L1054-L1060) |
| <a id="n13"></a>N13 | 2026-12-22 快照 | 一手，[Unsloth 共父视图层次 browser_layer.rs 135–165](https://github.com/unslothai/unsloth/blob/2d37cab6f732e8c971e98616f64cfb6abe684e9c/studio/src-tauri/src/browser_layer.rs#L135-L165)、[Readest 原生快照与坐标 macos.rs 171–224](https://github.com/readest/readest/blob/4711eda12166c317e0a15c41b4de7be90a49485b/apps/readest-app/src-tauri/plugins/tauri-plugin-native-bridge/src/platform/macos.rs#L171-L224) |
| <a id="n14"></a>N14 | 归档及现行 API，未标日 | 一手，[事件与响应链](https://developer.apple.com/library/archive/documentation/Cocoa/Conceptual/EventOverview/EventArchitecture/EventArchitecture.html)、[makeFirstResponder](https://developer.apple.com/documentation/appkit/nswindow/makefirstresponder%28_%3A%29)、[addChildWindow](https://developer.apple.com/documentation/appkit/nswindow/addchildwindow%28_%3Aordered%3A%29) |
| <a id="n15"></a>N15 | 未标日 | 一手，[NSPrintOperation](https://developer.apple.com/documentation/appkit/nsprintoperation)、[分页范围](https://developer.apple.com/documentation/appkit/nsview/knowspagerange%28_%3A%29)、[页面矩形](https://developer.apple.com/documentation/appkit/nsview/rectforpage%28_%3A%29)、[Office Open XML](https://developer.apple.com/documentation/foundation/nsattributedstring/documenttype/officeopenxml) |
| <a id="n16"></a>N16 | 未标日 | 一手，[虚拟键码事件](https://developer.apple.com/documentation/coregraphics/cgevent/init%28keyboardeventsource%3Avirtualkey%3Akeydown%3A%29)、[XCUITest 的 typeText](https://developer.apple.com/documentation/xcuiautomation/xcuielement/typetext%28_%3A%29)、[XCTOSSignpostMetric 测量时间段](https://developer.apple.com/documentation/xctest/xctossignpostmetric)。试验次数、记录字段和阈值为本报告建议 |

### Bear 与 Lettera

| 代号 | 来源与链接 | 日期 | 证据性质 |
|---|---|---|---|
| <a id="b01"></a>B01 | [Christian Tietze 参与 Lettera 的技术说明](https://christiantietze.de/portfolio/lettera/) | 未注明，述及 2026-06 公测 | 一手，合同开发者 |
| <a id="b02"></a>B02 | [Panda 2595 与 IceMark](https://community.bear.app/t/panda-release-notes-1-0-2595/2377) | 2021-12-22 | 一手，matteo 公告 |
| <a id="b03"></a>B03 | [表格性能与内存](https://community.bear.app/t/table-performance-and-memory-use/18309) | 2025-10-06 至 07 | 一手，matteo 说明设计取舍。用量为二手用户个案 |
| <a id="b04"></a>B04 | [手动调列宽的提案](https://community.bear.app/t/resizable-table-columns/16723) | 2025-05-15 | 一手，matteo 回复 |
| <a id="b05"></a>B05 | [表格自动宽度变更](https://community.bear.app/t/table-cells-no-longer-word-wrap-within-fixed-table-width/19894) | 2026-09-24、10-13 | 一手，trix180 回复。实际体验为二手 |
| <a id="b06"></a>B06 | [光标与滚动位置保留多久](https://community.bear.app/t/scroll-position-not-being-retained-should-count-as-a-bug/17423) | 2025-07-17、2026-06-15 | 一手，matteo 回复 |
| <a id="b07"></a>B07 | [链接选取与记号边界](https://community.bear.app/t/highlighting-links-a-little-buggy/15276) | 2025-02-23 | 一手，rexikan 确认当时的已知问题 |
| <a id="b08"></a>B08 | [Bear Mac App Store 版本历史](https://apps.apple.com/us/app/bear-markdown-notes-journal/id1091189122?mt=12) | 2.6.5 于 2025-11-18，2.9.4 于 2026-09-02，3.0.2 于 10-13，3.0.3 于 10-26 | 一手，开发者更新说明 |
| <a id="b09"></a>B09 | [Mac 列表选择残影](https://community.bear.app/t/rendering-bug-on-selective-formatting/19671) | 2026-07-31、09-30 | 一手，trix180 对 Mac TextView 的回应。复现环境来自用户 |
| <a id="b10"></a>B10 | [默认富文本粘贴及纯文本通道](https://community.bear.app/t/copy-existing-markdown-and-paste-into-bear-is-losing-some-formatting/18764) | 2026-01-30 | 一手，trix180 回复 |
| <a id="b11"></a>B11 | [Danilo Bonardi 谈 Bear 的 TextKit 版本和 C/C++ 部分](https://www.reddit.com/r/bearapp/comments/1gblwgy/is_bear_getting_apple_intelligence_integration/) | 2024-10-25、10-29 | 一手，开发者在 Reddit 的直接回复。账号见 B13 |
| <a id="b12"></a>B12 | [Panda 1949 的表格与代码块操作](https://community.bear.app/t/panda-release-note-1-0-1949/1734) | 2021-06-04 | 一手，旧版公告 |
| <a id="b13"></a>B13 | [官方博客对 Danilo 的 Reddit 账号链接](https://blog.bear.app/2017/06/thank-you-yes-you-for-our-2017-apple-design-award/)及[社区管理团队](https://community.bear.app/about) | 2017-06-07，更新于 2024-01-30。团队页未标日 | 一手，账号核验 |
| <a id="b14"></a>B14 | [列宽与隐藏元数据的编辑问题](https://community.bear.app/t/table-formatting-feels-a-bit-limited/17238) | 2025-06-15、06-17、07-14 | 一手，trix180 回复 |
| <a id="b15"></a>B15 | [表内中日文下沉及暗色对比度](https://community.bear.app/t/when-entering-cjk-characters-in-a-table-the-characters-are-misaligned/11214) | 2023-07-12 至 14 | 二手，Bear 2.0、2.0.2 用户交叉报告 |
| <a id="b16"></a>B16 | [韩文离开表格丢末字](https://community.bear.app/t/last-character-is-disappeared-on-the-table-when-i-type-with-korean-and-click-outside-of-the-cell/11451) | 2023-07-26、08-08 | 一手，matteo 称内部已修复。二手，用户复现 |
| <a id="b17"></a>B17 | [Bear 2 发版说明](https://blog.bear.app/2023/07/bear-2-is-here/) | 2023-07-11，更新于 2026-12-15 | 一手，官方博客 |
| <a id="b18"></a>B18 | [Bear 十周年回顾与编辑细节](https://blog.bear.app/2026/11/bear-turns-10-and-it-still-feels-like-day-one/) | 2026-11-03 | 一手，官方博客 |
| <a id="b19"></a>B19 | [编辑器操作](https://bear.app/faq/how-to-use-bears-editor/) | 未注明 | 一手，官方帮助 |
| <a id="b20"></a>B20 | [列表和任务](https://bear.app/faq/lists-and-todos-in-bear/) | 未注明 | 一手，官方帮助 |
| <a id="b21"></a>B21 | [Mac 快捷键](https://bear.app/faq/mac-keyboard-shortcuts/) | 未注明 | 一手，官方帮助 |
| <a id="b22"></a>B22 | [文内查找与替换](https://bear.app/faq/how-to-search-text-inside-notes-in-bear/) | 未注明 | 一手，官方帮助 |
| <a id="b23"></a>B23 | [表格帮助](https://bear.app/faq/how-to-use-tables-in-bear/) | 未注明 | 一手，官方帮助 |
| <a id="b24"></a>B24 | [表格对齐、复制与旧快捷键](https://blog.bear.app/2024/05/5-tips-for-using-tables-in-bear/) | 2024-05-28 | 一手，官方博客。快捷键与 B21 有出入 |
| <a id="b25"></a>B25 | [按指定格式复制选区](https://bear.app/faq/copy-portions-of-notes-as-html-rtf-txt-or-markdown/) | 未注明 | 一手，官方帮助 |
| <a id="b26"></a>B26 | [粘贴为代码及语法高亮](https://bear.app/faq/show-syntax-highlighting-for-your-code-snippets-in-notes/) | 未注明 | 一手，官方帮助 |
| <a id="b27"></a>B27 | [折叠时的选区迁移](https://community.bear.app/t/folding-improved/12475) | 2024-05-14 至 15 | 一手，官方预告与 matteo 回复 |
| <a id="b28"></a>B28 | [编号与项目符号切换](https://community.bear.app/t/a-mix-of-numbered-and-bullet-list-is-possible-in-bear/13176) | 2024-06-25 | 一手，rexikan 回复 |
| <a id="b29"></a>B29 | [切换笔记后撤销失败](https://community.bear.app/t/undo-doesnt-work-after-switching-notes/14584) | 2025-01-05 至 2026-02-20 | 二手，用户报告 |
| <a id="b30"></a>B30 | [粗体词头移动与拖选](https://www.reddit.com/r/bearapp/comments/15sl4uh/) | 2023-08-16 至 23 | 二手，2.0.7 与 macOS 13.5，其他人未必复现 |
| <a id="b31"></a>B31 | [中日英混排时行高变化](https://community.bear.app/t/line-height-is-not-fixed-when-chinese-japanese-characters-are-mixed-with-english-characters/17100) | 2025-05-27 | 二手，用户反馈 |
| <a id="b32"></a>B32 | [用户报告多格选择限制](https://community.bear.app/t/tables-could-be-exciting/17298)和[另一讨论](https://www.reddit.com/r/bearapp/comments/1iivsz2/) | 2025-06-17、02-06 至 06-30 | 二手，不能据此断言当前版本不支持 |
| <a id="b33"></a>B33 | [表格末格 Tab](https://www.reddit.com/r/bearapp/comments/1bvkqom/)与[方向键个案](https://www.reddit.com/r/bearapp/comments/19f05kf/) | 2024-04-04、01-25 | 二手，用户讨论，未提供跨格完整规则 |
| <a id="b34"></a>B34 | [代码块选取时高度变化](https://community.bear.app/t/code-block-changes-height-and-cursor-position-on-selection/13041) | 2024-06-10 | 二手，用户反馈 |
| <a id="b35"></a>B35 | [Bear 2.6.4 在 macOS 26.1 点击长表反向滚动](https://community.bear.app/t/table-scrolling-bug-on-mac/18456) | 2025-11-17 至 24 | 一手，trix180 说明修复版本。复现来自用户 |
| <a id="b36"></a>B36 | [粘贴 HTML 与普通粘贴的差异](https://community.bear.app/t/formatting-issues-with-bullets-from-pasting-from-claude-or-using-wispr-flow-dictation/18479) | 2025-12-05 | 二手，用户反馈 |
| <a id="b37"></a>B37 | [拖动选区和列表项](https://community.bear.app/t/blocks-paragraph-re-order/12762) | 2024-05-18 至 19 | 二手，用户反馈 |
| <a id="b38"></a>B38 | [多色高亮](https://bear.app/faq/the-multi-color-highlighter-tool/) | 未注明 | 一手，官方帮助 |
| <a id="b39"></a>B39 | [提示块](https://bear.app/faq/callouts/) | 未注明 | 一手，官方帮助 |
| <a id="b40"></a>B40 | [数学公式的编辑和预览](https://bear.app/faq/how-to-write-math-formulas-in-bear/) | 未注明 | 一手，官方帮助 |
| <a id="b41"></a>B41 | [Mermaid 图的编辑和预览](https://bear.app/faq/how-to-add-mermaid-diagrams-in-bear/) | 未注明 | 一手，官方帮助 |
| <a id="b42"></a>B42 | [团队对中、日、韩文组合输入的说明](https://community.bear.app/t/korean-language-autocompletion-for-quick-open-linking-notes-tag-entry-in-korean-doesnt-appear-immediately/12209) | 2024-11-29 | 一手，matteo 回复。没有公开拼音各键的精确规则 |
| <a id="b43"></a>B43 | [Bear 2 测试版 9695 的表内链接与补全](https://community.bear.app/t/bear-2-beta-update-9695/3582) | 2022-10-14 | 一手，旧版公告 |
| <a id="b44"></a>B44 | [Lettera 公测公告及 Panda 沿革](https://blog.bear.app/2026/06/introducing-lettera-a-native-markdown-editor-for-mac-now-in-beta/) | 2026-06-18 | 一手，Bear 与 Lettera 团队 |
| <a id="b45"></a>B45 | [Bear Web 官方介绍](https://bear.app/faq/bear-web/)与[限制](https://bear.app/faq/bear-web-requirements-and-limitations/) | 未注明，述及 2026-11-24 | 一手，产品自述，未独立验证手感 |
| <a id="b46"></a>B46 | Bear Web [组合输入改进](https://community.bear.app/t/bear-web-update-2025-04-14/16132)与[表格跨格和退格修复](https://community.bear.app/t/bear-web-update-v0-14-2025-07-07/17469) | 2025-04-14、07-07 | 一手，仅限网页版本 |

### 网页来源

| 编号 | 日期 | 类型 | 来源 |
|---|---|---|---|
| <a id="w01"></a>W01 | 2026-11-20 | 一手·标准草案 | [W3C Input Events Level 2，§6.1](https://www.w3.org/TR/2026/WD-input-events-2-20261120/) · 拼字、撤销、粘贴、拖放的事件及可取消性。浏览器支持另验。 |
| <a id="w02"></a>W02 | 2026-12-22 | 一手·WebKit 主干 | Mac 输入接口 [WebViewImpl.mm 候选定位 L6646–6678](https://github.com/WebKit/WebKit/blob/708d832ad30146328e39237ea00533692bc54c67/Source/WebKit/UIProcess/mac/WebViewImpl.mm#L6646-L6678)、[同文件标记文本 L6875–6950](https://github.com/WebKit/WebKit/blob/708d832ad30146328e39237ea00533692bc54c67/Source/WebKit/UIProcess/mac/WebViewImpl.mm#L6875-L6950)。 |
| <a id="w03"></a>W03 | 2026-04-08、06-15、12-22 | 一手·WebKit | [启用 #311717](https://bugs.webkit.org/show_bug.cgi?id=311717) → [撤回 #317127](https://bugs.webkit.org/show_bug.cgi?id=317127) → [UnifiedWebPreferences.yaml 默认值 L3501–3508](https://github.com/WebKit/WebKit/blob/708d832ad30146328e39237ea00533692bc54c67/Source/WTF/Scripts/Preferences/UnifiedWebPreferences.yaml#L3501-L3508)。 |
| <a id="w04"></a>W04 | 2026-09-16、10-16 | 一手·用户报告 | [WebKit #324380 及评论 2](https://bugs.webkit.org/show_bug.cgi?id=324380#c2) · 后者只采集了 macOS 27.0 Safari 网页的按键日志。 |
| <a id="w05"></a>W05 | 2026-08-13、08-14 | 一手·复现与修复 | [WebKit #321674](https://bugs.webkit.org/show_bug.cgi?id=321674)、[TypingCommand.cpp L924–932](https://github.com/WebKit/WebKit/blob/fefaaed9dfdeba70532cb1fe804847743dce4398/Source/WebCore/editing/TypingCommand.cpp#L924-L932)、[Mac 回归样例 L4–18](https://github.com/WebKit/WebKit/blob/fefaaed9dfdeba70532cb1fe804847743dce4398/LayoutTests/editing/mac/input/ime-commit-preserves-empty-positioned-block.html#L4-L18)。 |
| <a id="w06"></a>W06 | 2026-04-15 快照 | 一手·CodeMirror 6 | 定位与装饰 [cursor.ts L112–138](https://github.com/codemirror/view/blob/fbff59ba004d80d8c914f64c42586387b08706ac/src/cursor.ts#L112-L138)、[decoration.ts L224–258](https://github.com/codemirror/view/blob/fbff59ba004d80d8c914f64c42586387b08706ac/src/decoration.ts#L224-L258)、[editorview.ts L1054–1095](https://github.com/codemirror/view/blob/fbff59ba004d80d8c914f64c42586387b08706ac/src/editorview.ts#L1054-L1095)。 |
| <a id="w07"></a>W07 | 2026-04-15 快照 | 一手·CodeMirror 6 | 撤销与拼字 [history.ts L12–45](https://github.com/codemirror/commands/blob/5b9bac974f2c4af3e20b045adef949667872ecad/src/history.ts#L12-L45)、[history.ts L319–336](https://github.com/codemirror/commands/blob/5b9bac974f2c4af3e20b045adef949667872ecad/src/history.ts#L319-L336)、[input.ts L170–184](https://github.com/codemirror/view/blob/fbff59ba004d80d8c914f64c42586387b08706ac/src/input.ts#L170-L184)、[input.ts L816–848](https://github.com/codemirror/view/blob/fbff59ba004d80d8c914f64c42586387b08706ac/src/input.ts#L816-L848)。 |
| <a id="w08"></a>W08 | 2026-04-15 快照 | 一手·CodeMirror 6 | 拖放及普通粘贴 [input.ts L645–704](https://github.com/codemirror/view/blob/fbff59ba004d80d8c914f64c42586387b08706ac/src/input.ts#L645-L704)、[lang-markdown/index.ts L8–18](https://github.com/codemirror/lang-markdown/blob/8f73fd5013a1aaa3d3319f9165fff3100d159124/src/index.ts#L8-L18)、[search.ts L613–624](https://github.com/codemirror/search/blob/4db1811530f9e77239e5de8bd7bb155ffc0377e0/src/search.ts#L613-L624)、[editorview.ts 滚动快照 L917–932](https://github.com/codemirror/view/blob/fbff59ba004d80d8c914f64c42586387b08706ac/src/editorview.ts#L917-L932)。 |
| <a id="w09"></a>W09 | 2026-06-07 至 07-02 | 一手·作者论坛 | [CM #9785 复现及作者附补丁 7a9fc0a424](https://discuss.codemirror.net/t/bug-ime-selection-is-not-updated-when-decoration-mark-contains-multiple-decoration-replace-decorations/9785)、[相邻部件 #9799 后续两项修补](https://discuss.codemirror.net/t/ime-input-may-break-when-cursor-is-adjacent-to-widget-due-to-cm-widgetbuffer-reconstruction/9799)。后帖作者未确认完全复现。 |
| <a id="w10"></a>W10 | 2026-04-01 快照 | 一手·ProseMirror | Safari 兼容、粘贴及拖放 [input.ts L435–451](https://github.com/ProseMirror/prosemirror-view/blob/ca4c78e9b56f1b164c0b3758b59d8748f11b7534/src/input.ts#L435-L451)、[input.ts L655–678](https://github.com/ProseMirror/prosemirror-view/blob/ca4c78e9b56f1b164c0b3758b59d8748f11b7534/src/input.ts#L655-L678)、[input.ts L731–764](https://github.com/ProseMirror/prosemirror-view/blob/ca4c78e9b56f1b164c0b3758b59d8748f11b7534/src/input.ts#L731-L764)。 |
| <a id="w11"></a>W11 | 2022-09-19、2026-04-01 快照 | 一手·用户报告及源码 | [中文撤销退到拼音的旧例，平台未注明](https://discuss.prosemirror.net/t/incorrect-undo-behaviour-for-chineses-characters-need-help-thx-very-much/4910) · ProseMirror [history.ts L263–286](https://github.com/ProseMirror/prosemirror-history/blob/445409bc99c88550c2312f5610829ecb25105a5f/src/history.ts#L263-L286)、[history.ts L365–395](https://github.com/ProseMirror/prosemirror-history/blob/445409bc99c88550c2312f5610829ecb25105a5f/src/history.ts#L365-L395)、[to_markdown.ts L73–155](https://github.com/ProseMirror/prosemirror-markdown/blob/6b95bfe7b1252ae04f50b3eb9577da1a866b3620/src/to_markdown.ts#L73-L155)。 |
| <a id="w12"></a>W12 | 2025-12-24 · 1.8.5 | 一手·prosemirror-tables | [发行提交](https://github.com/ProseMirror/prosemirror-tables/commit/eb522f25959a1e4515a4ff5ce7e3a939f19c55e9) · [index.ts L83–145](https://github.com/ProseMirror/prosemirror-tables/blob/eb522f25959a1e4515a4ff5ce7e3a939f19c55e9/src/index.ts#L83-L145)、[tableview.ts L9–29](https://github.com/ProseMirror/prosemirror-tables/blob/eb522f25959a1e4515a4ff5ce7e3a939f19c55e9/src/tableview.ts#L9-L29)、[cellselection.ts L415–472](https://github.com/ProseMirror/prosemirror-tables/blob/eb522f25959a1e4515a4ff5ce7e3a939f19c55e9/src/cellselection.ts#L415-L472)、[input.ts L129–171](https://github.com/ProseMirror/prosemirror-tables/blob/eb522f25959a1e4515a4ff5ce7e3a939f19c55e9/src/input.ts#L129-L171)、[columnresizing.ts L327–354](https://github.com/ProseMirror/prosemirror-tables/blob/eb522f25959a1e4515a4ff5ce7e3a939f19c55e9/src/columnresizing.ts#L327-L354)。 |
| <a id="w13"></a>W13 | 2022-03-24、2024-06-28、2025-05-19 | 一手·用户复现与提案 | [Safari 表格空单元格用例](https://discuss.prosemirror.net/t/ime-composing-problems-on-td-or-th-element-in-safari-browser/4501) · [PR #233 已关、未合并](https://github.com/ProseMirror/prosemirror-tables/pull/233)。 |
| <a id="w14"></a>W14 | 2024-07-04、2026-05-30、12-22 | 一手·Lexical | [Safari 删除多删一字 #6370，仅旧版本](https://github.com/meta/lexical/issues/6370)、[LexicalTabNode.ts 韩语修复 L60–73](https://github.com/meta/lexical/blob/150bf8a8e7a67ffe5883044a1ec34a6f28ea6b6c/packages/lexical/src/nodes/LexicalTabNode.ts#L60-L73)、[LexicalEvents.ts L2076–2117](https://github.com/meta/lexical/blob/86635b5e3793c07413b15e3f742ee7cb8e43ed9f/packages/lexical/src/LexicalEvents.ts#L2076-L2117)、[LexicalTableSelection.ts L128–161](https://github.com/meta/lexical/blob/86635b5e3793c07413b15e3f742ee7cb8e43ed9f/packages/lexical-table/src/LexicalTableSelection.ts#L128-L161)、[MarkdownTransformers.ts L1570–1618](https://github.com/meta/lexical/blob/86635b5e3793c07413b15e3f742ee7cb8e43ed9f/packages/lexical-markdown/src/MarkdownTransformers.ts#L1570-L1618)。 |
| <a id="w15"></a>W15 | 2025-07-03、2026-06-10、11-14 | 一手·MarkEdit | [#956 系统中文](https://github.com/MarkEdit-app/MarkEdit/issues/956)、[同日 #958 测量保护](https://github.com/MarkEdit-app/MarkEdit/commit/38b64b258831bd9e7e7ee5772e87617fa1f54c1c)、[另案 #1473 误删](https://github.com/MarkEdit-app/MarkEdit/commit/286aec633378eb4f6067b5c59d2310f5c2d2d8fd)、[input/index.ts L41–89](https://github.com/MarkEdit-app/MarkEdit/blob/9235d60b706e86d57100d0916f6f084d21db035f/CoreEditor/src/modules/input/index.ts#L41-L89)、[同文件 L144–178](https://github.com/MarkEdit-app/MarkEdit/blob/9235d60b706e86d57100d0916f6f084d21db035f/CoreEditor/src/modules/input/index.ts#L144-L178)、[events/index.ts L57–105](https://github.com/MarkEdit-app/MarkEdit/blob/9235d60b706e86d57100d0916f6f084d21db035f/CoreEditor/src/modules/events/index.ts#L57-L105)、[formatContent.ts L16–24](https://github.com/MarkEdit-app/MarkEdit/blob/9235d60b706e86d57100d0916f6f084d21db035f/CoreEditor/src/modules/commands/formatContent.ts#L16-L24)。 |
| <a id="w16"></a>W16 | 2026-06-20、2026-07 至 08 | 一手·作者说明与个人试用 | [Bryce Wray 的使用记录](https://www.brycewray.com/posts/2026/06/markedit-textedit-markdown/) · [MarkEdit 团队选型说明](https://github.com/MarkEdit-app/MarkEdit/wiki/Why-MarkEdit)（动态 Wiki，检索快照修订日分别为 07-10、08-29）。 |
| <a id="w17"></a>W17 | 2026-04-01、04-15 | 一手·项目迁址 | [ProseMirror View](https://github.com/ProseMirror/prosemirror-view/commit/ca4c78e9b56f1b164c0b3758b59d8748f11b7534)、[CodeMirror View](https://github.com/codemirror/view/commit/fbff59ba004d80d8c914f64c42586387b08706ac) 的开发已转至 code.haverbeke.berlin。上列 4 月 GitHub 行号锚定可复核快照，不能代替正在安装的包版本。 |

### 原始仓库与提交

下表均为一手资料。第 5 节的行号链接固定到同一版本。缺陷报告只证明有人记录该现象。

| 编号 | 日期（UTC） | 原始版本与定位 |
|---|---|---|
| <a id="r01"></a>R01 | 2026-12-06 | [FSNotes · e91d3190](https://github.com/glushchenko/fsnotes/commit/e91d3190e6f34575205c2eb1b91fc2ef03dfa716)，Mac 端藏标记、内部拖动、滚动锚点 |
| <a id="r02"></a>R02 | 2026-12-01 | [Edmund · af21db16](https://github.com/I7T5/Edmund/commit/af21db16428a4b58eabbfa4f1bf7191caa00efca)，同文档表格、拼字保护、撤销与回归测试 |
| <a id="r03"></a>R03 | 2026-12-17 | [swift-markdown-engine · 8f61b9e4](https://github.com/werk-42/swift-markdown-engine/commit/8f61b9e424192131fa72c08906696b911e0ecffe)，表格图片、活动源码、HTML 转换 |
| <a id="r04"></a>R04 | 2026-12-21 | [MarkEdit · 83fe78ed](https://github.com/MarkEdit-app/MarkEdit/commit/83fe78ed01fe2bacf8043389f92c067610b868e1)，WKWebView 桥接与拼字保护 |
| <a id="r05"></a>R05 | 2026-08-28 | [Clearly · e79f602d](https://github.com/Shpigford/clearly/commit/e79f602d17806820b473f86b4ce3664e85692808)，界面状态回写与预览 |
| <a id="r06"></a>R06 | 2026-12-14 | [MarkdownKit · f9ba0854](https://github.com/emdzej/markdownkit/commit/f9ba08545d57101846aaebaa473553198b4cb751)，Swift 包、单个输入框与横滚容器 |
| <a id="r07"></a>R07 | 2026-09-14 | [BlockInputKit · 19abc0cd](https://github.com/afollestad/BlockInputKit/commit/19abc0cd7b02368391e5aacdf0a218eeee78bcc7)，分块编辑、跨格选择与滚轮分流 |
| <a id="r08"></a>R08 | 2026-12-22 | [CotEditor · 73b4496b](https://github.com/coteditor/CotEditor/commit/73b4496b8a12832ade6612a6ab1a51d6864f8d30)，旧版布局、打印与异步装饰 |
| <a id="r09"></a>R09 | 2026-10-06 | [STTextView · c7d51931](https://github.com/krzyzanowskim/STTextView/commit/c7d519318b06ebb7a99a641e4aa8831105d3b7d4)，输入客户端与问题清单 |
| <a id="r10"></a>R10 | 2025-07-30 | [CodeEditTextView · d7ac3f11](https://github.com/CodeEditApp/CodeEditTextView/commit/d7ac3f11f22ec2e820187acce8f3a3fb7aa8ddec)，自排版及输入法边界 |
| <a id="r11"></a>R11 | 2026-12-14 | [MarkEdit Interactive Tables · b2077c30](https://github.com/MarkEdit-app/MarkEdit-interactive-tables/commit/b2077c307506bcb37835537e2be49963637a2871)，MarkEdit 表格扩展 1.4.0 |
| <a id="r12"></a>R12 | 2026-11-11 | [codemirror-markdown-tables · f2625c36](https://github.com/MarkEdit-app/codemirror-markdown-tables/commit/f2625c36324430e9245b9d829873bef45696f786)，CodeMirror 表格内核 1.3.0 |
| <a id="r01a"></a>R01a | 2026-12-06 | [FSNotes 内部拖移 13–35](https://github.com/glushchenko/fsnotes/blob/e91d3190e6f34575205c2eb1b91fc2ef03dfa716/FSNotes/View/EditTextView%2BDragOperation.swift#L13-L35)。可参考删除后校正落点的计算，实际实现宜先验完剪贴板再删原文。 |
| <a id="r02a"></a>R02a | 2026-06-06 | [Edmund 修复透明输入属性继承](https://github.com/I7T5/Edmund/commit/c3dabefe9873f43d182504df159e8507cd113df6)，[当前组合串与撤销测试 99–116](https://github.com/I7T5/Edmund/blob/af21db16428a4b58eabbfa4f1bf7191caa00efca/Tests/EdmundTests/InternationalInputTests.swift#L99-L116)。 |
| <a id="r02b"></a>R02b | 2026-06-11 | [原混排基准](https://github.com/I7T5/Edmund/commit/ca6525cc93c9de93547ef71259c6b7609284b88c)、[切换至 TextKit 2](https://github.com/I7T5/Edmund/commit/50cbe6bf9757c0196acd243e2d590cce156b7973)、[去掉旧块装饰并监视回退](https://github.com/I7T5/Edmund/commit/bff6f47ab68c53b16df492597d540e5af9a0bf8e)、[视口上方变高的回归](https://github.com/I7T5/Edmund/commit/63307e0a962c624d7e2840a318f6ac28f6f45bf6)。 |
| <a id="r02c"></a>R02c | 2026-07-07 | [Edmund 跨块后删除光标漂移的复盘及修补](https://github.com/I7T5/Edmund/commit/46dc6ee407b78d68e53d10bd06ecc976d9b4eacd)。 |
| <a id="r02d"></a>R02d | 2026-09-24 至 10-01 | [表上一行简中拼音中断 #365](https://github.com/I7T5/Edmund/issues/365)（用户一手报告，macOS 27.0），[维护者修复](https://github.com/I7T5/Edmund/commit/0acf4bf878a8ffa633783f78470975b8635c03dc)。现版对应 [选区路由 1293–1308](https://github.com/I7T5/Edmund/blob/af21db16428a4b58eabbfa4f1bf7191caa00efca/Sources/EdmundCore/TextView/EditorTextView.swift#L1293-L1308)、[表格删除保护 44–65](https://github.com/I7T5/Edmund/blob/af21db16428a4b58eabbfa4f1bf7191caa00efca/Sources/EdmundCore/TextView/EditorTextView%2BEditFlow.swift#L44-L65)、[延迟重绘 146–158](https://github.com/I7T5/Edmund/blob/af21db16428a4b58eabbfa4f1bf7191caa00efca/Sources/EdmundCore/TextView/EditorTextView%2BEditFlow.swift#L146-L158)。 |
| <a id="r04a"></a>R04a | 2026-06-13、07-29、11-14 | MarkEdit [拼字滚动](https://github.com/MarkEdit-app/MarkEdit/commit/75d1196f2a282c896c0408bdcc563ebe96908001)、[阻止组合时格式化与重设选区](https://github.com/MarkEdit-app/MarkEdit/commit/4eaf04d450ec99a83604063c21e90b997df12ad1)、[主视图和单元格的焦点边界](https://github.com/MarkEdit-app/MarkEdit/commit/9235d60b706e86d57100d0916f6f084d21db035f)。 |
| <a id="r06a"></a>R06a | 2026-12-14 | [MarkdownKit 可嵌入产品 15–26](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/Package.swift#L15-L26)、[换格与离焦提交 294–351](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/Sources/MarkdownEngineCore/Renderer/TableGridView.swift#L294-L351)、[列宽扩展与竖线转义 6–16](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/Sources/MarkdownEngineCore/Parser/MarkdownTable.swift#L6-L16)、[按整表尺寸绘图 204–254](https://github.com/emdzej/markdownkit/blob/f9ba08545d57101846aaebaa473553198b4cb751/Sources/MarkdownEngineCore/Styling/TableGridLayout.swift#L204-L254)。 |
| <a id="r07a"></a>R07a | 2026-09-14 | [BlockInputKit 键盘跨格选择 4–27](https://github.com/afollestad/BlockInputKit/blob/19abc0cd7b02368391e5aacdf0a218eeee78bcc7/Sources/BlockInputKit/AppKit/BlockItem/BlockInputTableView%2BKeyboardSelection.swift#L4-L27)、[底层 NSTextView 1–9](https://github.com/afollestad/BlockInputKit/blob/19abc0cd7b02368391e5aacdf0a218eeee78bcc7/Sources/BlockInputKit/AppKit/BlockInputTextView.swift#L1-L9)。 |
| <a id="r09a"></a>R09a | 2024-05-09、2025-08-16 | STTextView 作者提供的 [TextEdit 简中拼音异常选区 FB13789916](https://gist.github.com/krzyzanowskim/340c5810fc427e346b7c4b06d46b1e10) 与 [快速缩放或拖滚动条后视口范围为空 FB19698121](https://gist.github.com/krzyzanowskim/4d831e0f44035b605768ff9d2a4c285e)，后者日期为页面最近活动日，两者均未注明精确系统版本。 |
| <a id="r13"></a>R13 | 2026-04-26、05-22、12-10 | [迁回复盘 3–31](https://github.com/rickkoloski/portablemind-md-editor-mac/blob/7ddfe2648b84020b9dc3c08f6070b179c0ce495f/docs/current_work/stepwise_results/d17_textkit1_migration_COMPLETE.md#L3-L31)、[手动验证及局限 163–184](https://github.com/rickkoloski/portablemind-md-editor-mac/blob/7ddfe2648b84020b9dc3c08f6070b179c0ce495f/docs/current_work/stepwise_results/d17_textkit1_migration_COMPLETE.md#L163-L184)、[显式 TK1 初始化](https://github.com/rickkoloski/portablemind-md-editor-mac/commit/a5b1aedf535b3ac19d4221dcb539e1d4d26a63c3)、[删除自绘层](https://github.com/rickkoloski/portablemind-md-editor-mac/commit/04ac86874915e4d317340574d9f2b8def18a3628)、[空单元格诊断 122–165](https://github.com/rickkoloski/portablemind-md-editor-mac/blob/8cca3c85d3e7edb351671a9dbd06723b9bcec59e/docs/current_work/issues/table_typing_bug_diagnostic.md#L122-L165) |
