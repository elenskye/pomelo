# 视觉规范

> 这里管柚儿园的视觉语言（气质、颜色、字、手画、图标、外框、动效、文案）和几页共用的控件该用哪个；不管功能（`requirements.md`）、做界面的规则（`CLAUDE.md`「界面规则」）、测法（`testing.md`）和每一页自己的布局、宽度、按钮上的字（以代码为准）。视觉的源头在 visual-atelier，那边写了的这里只留结论和指针。

## 气质

**一张摊开的桌面，上面是手账。** 清爽、有活力、手作感：手画的墨线、错开一点的颜色、带白边的贴纸、胶带和纸。纸、胶带、贴纸可以歪，字永远是正的、清楚的。处处有小动静，动起来都像纸和贴纸。内容是主角，颜色只表示分类、状态和重点。柚子是唯一的角色（就是 AI，也是顶栏、菜单栏和 App 图标）。

不要：后台表格感、通用的细线图标、装饰堆砌（一张卡片最多两条胶带、一张贴纸）。

## 这套视觉从哪来

方案在 visual-atelier 的 `schemes/pomelo/`，规则在它的 `DESIGN.md`（下面简称「方案」），单向同步到 `src/vendor/pomelo/`（同步来的有什么、怎么改见 `CLAUDE.md`「visual-atelier」）。这边自己写的只有三样：把变量接到 Tailwind 的 `src/index.css`、外框的摆法 `src/app/frame.css`、各页自己的布局。样子、画法、动效都用同步来的，不另写一版。

## 颜色

5 套配色（蓝笔 `blue` 默认、紫笔 `purple`、黑笔 `kraft`、柚黄桌面 `yellow`、薄荷桌面 `mint`），各有浅色和深色，设置 › 外观里换，主窗口和速记小窗一起换。色值、对比度（方案那边都查过，这边不另查）、默认的模块色见方案「色彩」。

- **不写死色值**，只用变量：角色色 `--color-*`（`ink`、`paper`、`card`、`line`、`primary`、`selected`、`marker`、`link`、`danger`…）、Tailwind 的名字（`bg-background`、`text-foreground`、`bg-card`、`bg-muted`、`text-muted-foreground`、`bg-accent`、`text-destructive`…，`index.css` 接到 `pomelo.css`）；完整清单看 `pomelo.css`、`ds.css`、`tokens.ts`。
- **分类色**（`--color-cat-*`）只给圆点、图表、贴纸、标签的底，不拿来写字。**模块色** `--module-<键>`：页面里模块的小图标；在贴纸簿换过颜色的由 `src/app/moduleLooks.ts` 写在根元素上盖掉。
- **选项色** `--tag-1-*`～`--tag-8-*`：按顺序配，第 9 个起从头再来，不能自己选（`src/shared/tags.tsx`）；状态标签用 `--status-*`（`status.tsx`）。
- **图表**只用 `--chart-*`，跟着分类走、不跟着排名走；收入 `--chart-1`、支出 `--chart-2`，排不上的合成「其他」。
- **柚子链接**的颜色 `--pm-link-pomelo` 和网址链接分开，五套配色一样。柚黄 `--color-yuzu` 只当底色和点睛，不当文字。
- **便签、贴纸、印出来的纸不跟明暗走**（便签纸、贴纸的填色、年度小报和信封）：深色模式下也是浅色，所以便签（`.pm-note`）和胶带上的字、强调色用便签的墨色 `--color-on-sticky`。

## 字

- 界面是手札体：`font-sans` 就是 `index.css` 的 `Pomelo Hand`，常规和粗体各指到手札体自带的那一款（直接写 `Hannotate SC`，粗体会被系统描粗、发糊）。
- **例外**：柚子里读长文的地方（问题和回答的正文、译文、提示词）和见字如面的正文用苹方 `font-reading`；文件路径和代码用 `font-mono`。
- 数字等宽，金额右对齐就齐。字要清楚（不歪、不缩放、不出框）见方案「字体与排版」，`ui-lint` 会查。

## 手画的框和线

元素上写 `data-hand="种类"`，`src/shared/hand.ts` 就把它画进去（主窗口和速记小窗开头都调 `startHand()`；怎么补画见它开头），同一个 `data-seed` 永远画出同一条线。有哪些种类（纸、桌面、卡、便签、按钮、输入框、选中的底、荧光笔、勾选框、开关、星星……）看 `hand.ts` 和 `handmade.js`。

1. **纸上的白卡自动变手画卡**：写 `rounded-card border bg-card` 的框（表格、列表、卡片）在纸上和问柚子的小窗里自动换成手画卡。菜单、弹窗、面板里的和比一行还小的不换；不想换加 `data-no-hand`。
2. **手画的边画在字下面一层**（会滚、会裁的盒子怎么包见 `CLAUDE.md`「界面规则」）：卡片里的行、格子不另涂白底（`frame.css` 已让它们透明），选中、指着的行涂底色时两边让出 3；盖在纸上的整页（导入账单）不涂底色，直接画在纸上。
3. **焦点是把线描粗**：输入框有焦点时不另套方框。

## 图标和贴纸

画法、数量见方案「标志与图标」。取用：界面小图标 `@/shared/icons`（24 格一笔单线，跟着文字颜色）；模块贴纸 `src/shared/marks.tsx` 的 `Mark`、`moduleMark`（要跟着「图标和颜色」走用 `src/app/ModuleIcon.tsx`）；柚子的脸 `src/app/Pomelo.tsx` 的 `PomeloFace`；柚子的小记号 `YouziBadge`（小图标 `Bird` 画的也是柚子）；我挑的图标 `src/shared/iconLibrary.tsx`（存成 `i:<键>`）；写字的框里右键能插图标（见 `requirements.md`「图标库、写字的框」）。模块的「图标和颜色」在 `src/app/LookPicker.tsx`，规则见 `requirements.md`「界面外框」。

## 外框

整套外框照方案「方向」里的「外框」（B3 桌面拼贴：顶栏、开着的页、纸签、贴纸簿、柚子瓣、找东西），那边写了的这里不重复；有哪些按钮、怎么用见 `requirements.md`「界面外框」，出现、收起的动静见「动效」。代码在 `src/app/`，摆法在 `frame.css`。

- **窗口**不滚动、不回弹，只有里面的区域滚；滚动条平时是一小段淡墨线，鼠标移进那一块才显出来（根元素的 `pm-scroll`）。
- **问柚子的小窗**（`src/modules/youzi/SideChat.tsx`）：一张手画的卡站在桌面右边，桌面和纸让出位置；窗口窄时浮在纸上面。里面的白卡也换成手画卡。
- **落签**：指着小按钮、贴纸时，名字写在一张小纸签上，挂在一根线上垂下来晃两下（`pm-tip-host` + `<Tip>`，`IconButton` 自带）。挂在最上面一层，不被纸边、卡片挡住，靠窗口边时往里挪；线从按钮正中画出来的那一笔下面一点点垂下（不是框的下面）；被指着时自己会动的（叠着的页、歪一下的贴纸），线跟着它走。怎么量见 `src/shared/tips.ts` 开头。
- **出错兜底**（`src/shared/Oops.tsx`）：画的时候出错，只有那一块换成一张手画卡（哪里、错误、再试一次、复制错误；浮层是角上一张小卡、能收起），别处照常用。
- **柚子的表情**：平常的动静见方案「动效」；什么时候换见 `requirements.md`「界面外框」的「柚子的表情」。
- **速记小窗**（`src/capture/`）：一页方格纸，控件和主窗口一样是手画的；提示词的列表和编辑和柚子的提示词模板是同一份（`CapturePrompts.tsx`）。

## 首页（桌面）

`src/home/`；放哪些块、怎么拖见 `requirements.md`「首页（桌面）」。每一块是一张便签（白卡、横线卡、分类色淡底的卡、黄便签或小票），都歪一点、贴一两条胶带；样子照 visual-atelier 的 `canvases/pomelo-pages` 的 Desk / DeskRight。

## 日历

`src/calendar/`；是什么、放哪些见 `requirements.md`「日历」。纸上一张白卡的月历；四种各一种分类色：待办薄荷、日子樱粉、出行橙、面试葡萄紫。

## 典型页

模块里面是四种典型页搭出来的，共用的零件都在 `src/shared/`。

| 典型页 | 怎么搭 |
|---|---|
| 列表型 | 左边一列，右边标题、统计、分段筛选、白卡里的条目 |
| 表格型 | 工具栏和白卡里的表 |
| 详情型 | `panel.tsx` 的 `SidePanel`：右边滑出一张手画的卡，编辑不跳转 |
| 统计型 | 数字卡加 `charts.tsx` 的图 |

- 页头用 `ui.tsx` 的 `PageHeader`：大标题，不放图标（模块的贴纸拍在纸角上）。
- **左边一列**：容器 `.side-list`，一行 `.side-row`；选中的那行加 `on`，里面第一个放 `<Picked />`（垫一块手剪的底）、字加粗，不整行涂色；固定的几项和下面的列表之间用 `.side-rule`。
- **图表**（`charts.tsx`）：自己画的，柱子和甜甜圈是手剪的色块加墨线描边，折线是手画的线，只有一个坐标轴；悬停有提示，数字在旁边的清单里也都看得到。

## 控件

样子都是 Design System 的（`ds.css` 的 `pm-*`），这边包成组件；先用现成的（规则见 `CLAUDE.md`「界面规则」）。

| 要什么 | 用哪个 |
|---|---|
| 按钮、图标按钮 | `ui.tsx` 的 `Button`、`IconButton`（名字放落签）、`RefreshButton` |
| 输入框 | `ui.tsx` 的 `TextInput`、`TextArea`（`grow` 跟着字长高）、`SearchInput`；手画卡里的框包 `QuietFields.Provider`（边淡一档） |
| 写字的框 | `editor/` 的 `LiteEditor`（念念不忘的格式）、`MdField`（写提示词） |
| 下拉、长列表选择 | `Dropdown.tsx`、`PickField.tsx` |
| 分段、开关、进度条 | `ui.tsx` 的 `Segmented`、`Switch`、`ProgressBar` |
| 待办的勾 | `modules/todo/TaskList.tsx` 的 `ActionCircle` |
| 评分、日期 | `StarRating.tsx`、`DateInput.tsx`、`MonthInput.tsx` |
| 标签 | `status.tsx` 的 `StatusTag`、`tags.tsx` 的 `Tag`（`pm-chip`） |
| 提醒、确认框 | `feedback.tsx` 的 `useToast`、`useConfirm`（写什么见「文案」） |
| 弹窗 | `Modal.tsx`（三档宽度看它的 `size`）；Esc 取消；打开时光标的规矩见 `dialog.ts` 开头 |
| 浮在字旁的卡 | `.pm-float` + `src/shared/fit.ts` |
| 就地改名 | `InlineName.tsx` |
| 小菜单（右键、「⋯」） | `src/app/Menu.tsx`；写字的框的纸条菜单是 `shared/editor/MdMenu.tsx` |
| 空状态 | `ui.tsx` 的 `EmptyState`（给 `art` 画那一页的插图） |
| 拖动排序 | `sortable.tsx` |
| 面板里柚子的操作 | `ui.tsx` 的 `Field` 的 `action` + `modules/youzi/Assist.tsx` 的 `AssistAction` |

- **钱**：带币种符号（¥ / S$ / HK$ / US$），千分位，整数不写「.00」；收入写「+」，负的写「-」。
- **差异**（润色、改文件、笔记改写）：删掉的淡墨加删除线，新加的垫选中色。
- **↻ 刷新**：显示文件夹内容的页面（呦呦漫游、Seeker、知识库、有板有眼）都在顶上一行最右边放一个。

## 动效

像纸和贴纸在桌上动，什么东西出现都先画出来再弹一下（性格、数值和 calm / expressive 两档见方案「动效」）。动效全是同步来的零件（在 `ds.css` 里），**这边只加减类名**（`is-in`、`is-pop`、`is-leaving`…；`hand.ts` 的 `flash` 让只放一次的动画重新放），不另写关键帧。不做声音。

- **侧栏展开**用 `shared/Fold.tsx`（零件 `fold`），只有手点的才动。
- **减少动态效果**：系统开了就全都不动，直接是最后的样子，循环停下（`index.css` 里统一关掉，同步来的零件自己也有回退）。用定时器、用代码挪东西的地方先问 `hand.ts` 的 `reducedMotion()`。
- **流畅度**（窗口是 WebKit；规矩见 `CLAUDE.md`「界面规则」，量法见 `testing.md`「WebKit 才有的问题」）：纸纹是一小块算好的噪声平铺；叠着的页怎么开层见 `frame.css`（谁在上面写死在元素上，最上面那页用 `will-change: opacity`）。

## Atlas

页面在 `src/modules/atlas/`；有哪些页、能做什么见 `requirements.md`「Atlas（年度总结）」，封面和各幕怎么画、聊天页的泡泡见 visual-atelier 的 `schemes/pomelo/atlas/README.md`。

- **照哪一版画**：快照在 `src/vendor/pomelo/atlas/<名字>-<版本>/`；画的时候找同一条线（前两位一样）里装着的那一份（`designs.ts` 的 `resolve`），规则见 `requirements.md`「Atlas（年度总结）」的「设计有名字和版本」。设计还没读进来、或那一版不画封面时，封面是一张写着年份和版本的素纸；没写过的年份是虚线的空封面。
- **翻开的小报**（`Journey.tsx`）放在一个 frame 里（为什么见 `architecture.md`「Atlas」），看到的就是在 visual-atelier 画布上验收的样子；配色、明暗、减少动态效果都传进去。首页的信封（`home/YearCard.tsx`）也是那一版设计画的。

## 文案

- 全中文，保留俏皮的叫法，像柚子在跟你说话。按钮用简单动词：新增、保存、删除、导出。
- **少写字**（规则见 `CLAUDE.md`「最高原则」）：不提示快捷键、怎么操作、可以撤销；输入框不放示例；设置页的 (?) 里也只写一两句。
- 空白页、空的块一句俏皮话（「书架空空，去摸会儿鱼吧」），不附操作说明。
- 列表行只放最必要的信息；只有一种东西的列表不写小标题，一页里有两种以上才各写各的名字。
- 删除前确认，确认框里只写会一起删掉什么。

## 共用的约定

- **行和卡片上的操作**平时不显示，悬停才出小图标；删一行是行尾红色 × 或红色垃圾桶。
- **虚线框**表示还不算数或已经不在：程序自带的规则、追问卡、没记完的复盘、没写过的年份、不在这台 Mac 上的附件、删掉的笔记。
- **后台在做的事**（建立索引、Pub2MD、扫描、发布）：细进度条、淡墨的步骤和用时、「停止」；失败是红字原因加「重试」。
- **页面要用的文件夹或服务不在时**：页面中间一句话说原因，加去修的按钮（如「去设置」）。开发版用的是编的东西时（呦呦漫游的副本、DevJanitor 的假 Mac），页头一个淡墨小胶囊写明。
- **边写边显示的框**（念念不忘和它的卡片、速记、记到念念不忘、呦呦漫游的正文、写提示词的框）照见字如面排（见 `requirements.md`「笔记「念念不忘」」的「正文」）。
- **见字如面导出的 PDF / Word**：两种样式照 visual-atelier 的画布 Notes-PDF-Pomelo / Notes-PDF-Print（`src/print/print.css`）；柚儿园跟着配色（浅色），印刷的颜色固定。

## 柚子

主对话、子对话、问柚子的小窗、速记小窗、DevJanitor 的 Agent、Rater 的复盘对话是同一套对话的样子（`modules/youzi/list.css`、`ChatView.tsx`），样子以代码为准；这里只记约定。

- 大柚子（`BigPomelo.tsx`）的表情跟柚子在做的事和最后一条回复的心情走，夜里困了。
- 回复下面的卡片、委派卡、想起了、做了的一行都是淡墨的小字或窄的手画卡；卡片做完后底部换成淡墨的结果。
- 柚子的助手每个是一页自己的工作台：页头是名字加一个小柚子，子页在纸签上；「手册」页每个功能一行，右边是预设下拉（跟默认 / 柚子现在选的 / 各预设），下面是它的提示词、工具和流程图（`handbook/AssistantBook.tsx`，六个助手同一份）。
