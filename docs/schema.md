# 数据结构

表和字段以 `src-tauri/migrations/`（`youzi.db` 的在 `migrations/youzi/`）为准，这里只写代码看不出的约定：字段的含义和取值、跨表的约束、为什么这样存、数据文件的兼容规则。功能和看得到的规则见 `requirements.md`，存放、备份、撤销、加密的做法见 `architecture.md`，细则在各 Rust 文件开头（模块的在 `modules/<模块>.rs`）。

## 通用约定

- 多数表有 `id`、`created_at`、`updated_at`，常带 `note`、`sort_order`（小的在前，新加的排最后）；`xxx_id` 指向那张表。
- 日期 `2026-09-28`、年月 `2026-09`、年 `2026`；选项存英文代码。文字去首尾空格，空的存成「没填」。
- 删上一级时下面的一起删，另写明的除外。改数据都能 ⌘Z，不进撤销的另写明（见 `architecture.md`「撤销」）。

## 状态、类型、设置

书单、影单、游戏、绘画课节共用一套状态：

| 代码 | 摸鱼读读 | 好奇看看 | 玩物有志 | 随意画画 |
|---|---|---|---|---|
| `unmarked` | 待标记 | 待标记 | — | — |
| `todo` | 想读 | 想看 | 想玩 | 未开始 |
| `doing` | 在读 | 在看 | 在玩 | 进行中 |
| `done` | 已读 | 已看 | 通关 | 已完成 |

- 新建的书影是 `unmarked`，游戏、课节是 `todo`；循序渐进也没有 `unmarked`。
- **完成时间**：书影游记年，课节记年月；标完成时没填就填今年 / 当月，改回别的状态不清（课节圆圈上的「取消完成」例外，等于撤销）。

**kinds**（能自己改的类型）：`module`、`name`（同模块不重名，最多 20 字）。记录只存 `kind_id`，删了变「未分类」。各组（默认值写在 migration 里）：`books`、`films`、`games`、`game_platform` 平台（列是 `games.platform_id`，删了变没填）、`drawing`、`packing`、`fin_out` / `fin_in` 支出 / 收入分类、`job_channel` 投递渠道；每个循序渐进模块一组 `progress/编号`（开始是空的）。

**settings**（`key`、`value` JSON；不进撤销和导出）：

- 界面：`ui.dock` 贴纸簿的分类、顺序和置顶 `{ cats: [{ id, name, tone, mods }], pinned }`；`ui.module_hidden` 隐藏的模块（搜索、柚子也照它）；`ui.module_look` 挑的贴纸和颜色 `{ [模块]: { mark?, tint? } }`（没写的用自己的，模块删了一起删）；`ui.desk` 首页便签位置；`ui.tabs` 开着的页；`ui.site_tab`、`bookmarks.at`、`canvas.*` 这类记上次停在哪。
- `appearance` `{ palette: blue|purple|kraft|yellow|mint, theme: system|light|dark }`；`site.folder` 网站文件夹（空 = 默认）。
- 通知：`notify.kinds` `{ todo, jobs, days, schedule }` 开关（没写算开）；`notify.times` 前三种每天几点（只写改过的）；`notify.at` 其余的默认（没有就 09:00）；`notify.sent` 每种上次哪天看过。
- 速记小窗：`capture.draft`（`due` 空 = 今天）、`capture.files` 草稿里的附件编号（清理附件时算在用）、`capture.pin`。

## 附件

- **attachment_files**：`stored` 是 `attachments/` 里的随机名，空 = 不在这台 Mac 上（比如从数据文件导入的）；`kind` `image` / `file`。
- **attachments**：`owner`（`note` / `task` / `goal` / `article`）、`record_id`、`file_id`。不设外键：清理掉的文件被撤销带回来时显示「不在这台 Mac 上」。见字如面的按名字写进正文，只挂正文里用到的（`articles.rs` 开头）。

## 摸鱼读读 · 好奇看看 · 玩物有志

- **books** / **films**：作者 / 导演多人用「 / 」隔开；`rating` 1～5 可空；`finished_year`。**book_rereads** / **film_rereads** 是第二次起的每一次。
- **games**：`finished_year` 是一周目；**game_replays** 是二周目起。周目 = 一周目（通关、填了年份或有后面的周目才算）+ 后面的个数。「搬到玩物有志」（`from_list`）的对法见 `requirements.md`「游戏「玩物有志」」。

## 随意画画 · 出门走走

- **drawing_lessons**：`code` 编号（如 `2B`，只显示）。
- **trips**：`template_id` 只作记录，模板删了出行还在；**trip_items** 建出行时从模板复制，之后各改各的。

## 一步一步

**todo_goals** 的 `status`：`active` / `paused` / `done`。**todo_tasks**：

| 字段 | 含义 |
|---|---|
| `goal_id` · `parent_id` | 目标可空；`parent_id` 空 = 顶层，子任务跟着顶层的分组和目标 |
| `from_note` | 转自哪条笔记（笔记删了变空） |
| `task_type` | `normal` / `repeat` 重复 / `checkin` 打卡 / `progress` 进度条 |
| `start_date` · `due_date` | 时间段（开始可空）；重复任务的 `due_date` 是「这一次」，按规则推算 |
| `plan_date` | 重复（完成后）从哪天开始 |
| `repeat_rule` · `repeat_total` · `done_before` | 重复 / 打卡的规则、共几次（空 = 不限）、用 Pomelo 前做过几次 |
| `target` · `unit` | 进度条的目标数量、单位 |
| `repeat_until` · `period` | 旧字段，不用（前者总是空，进度条的后者总是 `all`） |

**todo_logs**：`day`、`amount`（默认 1）；重复每做完一次、打卡每天、进度条每记一笔各一条。

**重复规则**：`daily`、`weekly:1,2,3,4,5`（周一 = 1）、`monthly:1,15`（没有这天用月底）、`yearly:12-31`（`/3` 每 3 年；平年 02-29 用 02-28）、`every:3d` / `every:2w`、`after:7d` · `2w` · `6m` · `1y`（完成后过多久）。打卡只能每天或每周几天。

- **重复**：从今天和开始日期里晚的那天起找第一次；做完一次记一条，挪到这一次和做完那天之后的下一次；次数做满就整个完成；「跳过这次」只挪日期。做过几次 = `done_before` + 记录数。
- **打卡**：没开始日期的从添加那天算；取消一天变回没完成；补打只在时间段里、今天以前。

## 钱来钱往

金额存「分」的整数（持仓单价除外）。币种 `CNY` / `SGD` / `HKD` / `USD` 从不相加，只有总资产按汇率折成人民币。

- **fin_accounts**：`kind` `bank` / `wallet` / `broker`；`currency` 记过余额或持仓后不能改；`closed` 停用。
- **fin_balances**：每账户每天一条（券商的就是总值）。**fin_rates**：1 单位合多少人民币。**fin_holdings**：只能挂券商账户，`price` 单价（元），保存时替换那天的全部持仓。
- **fin_entries**：`flow` `out` / `in`；`day` · `end_day` 时间段（一天的 `end_day` 空）；`fixed_id` 哪个固定支出记的（删了留着）；`is_refund` 退款（只能是一天的支出）；`refund_of` 退的哪笔（删了变空）。
- **fin_imports** 账单：`name` 文件名（「选原图」靠它认）；`source` 模型认的来源（`alipay` / `wechat` / `dbs` / `wise` / `icbc`，别的 `screenshot`）；不存原件。
- **fin_import_rows**：`source_json` 读到的原文，不再改；`draft_json` 核对稿（日期、金额、币种、算作 `out` / `in` / `refund` / `neutral`、分类名、备注、退的哪笔）；`state`（`pending` / `ready` / `posted` / `neutral` 不计收支 / `duplicate` / `ignored`）；`entry_id` 入账成哪笔（删了变空、状态留着，再导入不会又冒出来）；`resolution`（`new` 不是重复 / `linked` 关联到已有的）；`ai_json` Importer 做过什么。
- **fin_fixed**：`rule`（`monthly:15` / `yearly:03-01`）、`next_day` 下次哪天记、`stopped`。**fin_budgets**：每分类每币种每月一条。

- **总资产**：那天缺某币种的汇率就不算总数，并提示缺什么。
- **时间段**（旧的小额记录，不能新记）按天平摊，跨月按天数分到各月（四舍五入到分，加起来正好等于金额）。
- **退款**：合计、报表、预算、首页、柚子都从支出里减；关联了原支出的分类跟着原支出，退的总数不超过原支出。
- **账单入账**：不计收支的只留在账单里；关联到已有记录的不再记，几个来源共用一笔；固定支出记的那笔，备注写它的名称。

## 投石问路

- **job_statuses**：`stage`（`wish` 准备 / `applied` 等回音 / `active` 进行中 / `got` 拿到 / `closed` 结束）定规则，界面不显示也不改，新加的是 `active`。有投递正处在或时间线上有它的不能删；时间线上有它的不能改成准备；至少留一个。
- **jobs**：`resume` 旧的简历位置（不显示；`cv/` 里的已搬成 Seeker 的岗位简历）；`followed_on` 最近一次「已跟进」。
- **job_steps**（时间线）：`status_id` 不能是准备阶段，同一投递不重复；按状态列表的顺序。当前状态、投递日期、该跟进都不存，每次算（`jobs.rs` 开头）。

## 念念不忘

- **notes**：`created_at` 精确到毫秒、不重复，数据文件里靠它认。改置顶不更新修改时间；哪天记的按本机时间；置顶的只在没筛选时排最前。
- **note_tags**：`tag` 完整路径（如 `读书/摘抄`），每次保存从正文重新提取。**note_refs**：谁引用谁，任一边删了就没了。
- **note_tag_meta**：`pin_order` 置顶先后（只有第一级）；`icon`（`i:<键>` 是图标库的，别的是 emoji）；`sort_order` 同一层里拖出的位置（空 = 没拖过，排在拖过的后面、按拼音）。改名（拖到别的标签下也算）时跟着搬，合并、删标签时怎么改设置和正文见 `tags.rs`；标签和设置都空了删掉那行。

## 见字如面

标签规则和念念不忘共用 `modules/tags.rs`，表各管各的；列表、排序、废纸篓、加密的规则在 `articles.rs` 开头。

- **articles**：`title` 从正文算（第一行有字的，去掉记号）；`sealed` 密文（加密的那篇 `content` 空，标题和标签不加密）；`trashed_at` 空 = 没进废纸篓；`created_at` 精确到毫秒、不重复。
- **article_tags**：每次保存从正文重新提取（代码里的 `#` 不算），加密的留着加密前的。**article_tag_meta** 同 `note_tag_meta`。

## 柚子链接（跨模块联动）

不另存表：链接就是念念不忘和见字如面正文里的字（见字如面代码里的不算），谁链到这里每次从正文算。写法和目标见 `requirements.md`「跨模块联动「柚子链接」」，细则（同一分钟的笔记写到秒、毫秒，重名认先加的，Bear 的转义，导出时嵌进来的笔记变引用 `quote_embeds`）在 `modules/links.rs`。

## 来日方长

- **days**：`kind`（`day` 纪念日和倒数日 / `birthday` / `document` 证件）；`date` 不知道年份的生日写 `--10-17`；`repeat`（`none` / `year` / `month` / `week`；生日总是每年，证件总是不重复）；`remind` 提前几天（`30,7,0`，大的在前，最多 5 个，0 = 当天）；`pinned` 最多一条；`ideas` 礼物点子（只有生日）。**day_gifts**：送过的（只有生日）。

## 一网打尽

**bookmarks**（文件夹和网址同一张表）：`parent_id` 空 = 最外层，只放文件夹；`url` 只收 http / https；`on_home` 只有网址；`sort_order` 同一文件夹里文件夹和网址混排。网站图标不在库里，是数据目录 `icons/` 的缓存（`icons.rs`）。

## 五花八门 · 循序渐进

- **custom_modules**：`icon` 是 `ICONS` 24 个之一（挑了没对应图标名的贴纸时不变，贴纸和颜色在 `ui.module_look`）；`course_word` · `lesson_word` 两层的叫法（只循序渐进）。编号永远不重用，模块键 `list/编号`、`progress/编号`。
- **list_fields**（一个清单最多 20 个）：名字清单内不重复、不能叫「名称」；`type`：`text` / `longtext` / `number` / `year` / `select` / `multi` / `check` / `rating` / `link`；`options` JSON 最多 50 个。
- **list_items**：`data` `{"字段编号": 值}`，空的不存；单选存选项名，多选存选项名列表，勾选只存「是」，评分 1～5，年份存 `"2026"`（1900～2100）。
- **progress_lessons**：`kind_id` 的类型 `kinds.module` = `progress/编号`，空 = 未分类。

## 芝麻开门

数据库里只有密文（加密见 `architecture.md`「芝麻开门的安全」），不进数据文件；备份里是密文，恢复较早的备份后要用那时的主密码。

- **vault_meta**（一行，不进撤销）：Argon2id 参数、`wrapped_key` 锁着的密码库钥匙（改主密码只换锁）、`key_check`、`master_at` 上次输主密码、`touch_build` · `touch_account` Touch ID 那份由哪个版本存、在钥匙串哪项、`touch_locked` 要先输主密码。
- **vault_items**：`data` 名称、链接、用户名、账号、密码、备注合起来加密；`sort_order` 全 0 = 没拖过，按名称排；`category_id` 分类删了变空；`archived` 不改「修改于」。**vault_categories**：`data` 分类名也加密。

## 首页、月历、体检

没有表，每次打开现算（隐藏的模块不算），规则在 `home.rs`、`calendar.rs`、`health.rs` 开头。

## 柚子（youzi.db）

自己的升级脚本在 `migrations/youzi/`。不进撤销的除了 `architecture.md`「撤销」列的，还有提议和写文件。挂在岗位上的都记 `job_id` + `job_created_at`（按编号 + 创建时间认岗位）；`body` 都是 JSON。

**Seeker**（`body` 的细则在 `seeker.rs`、`seeker/` 各文件开头）：

- **seeker_settings**（一行，不进撤销）：`folder` 只记位置，导入预览时才读；`options` 放默认的模型预设、各功能单独选的、允许发云端、页面语言、公司文件夹的自定义名称。
- **seeker_draft**（每种语言一行）：草稿 `body` 的所有块编号不空、不重复；经历记着来自哪条素材的哪一版；`baseline` 是「修改差异」的底稿。
- **seeker_records**（资料，一条一小块）：`body.kind`（`material` 素材 / `profile` 基本信息 / `fact` 已确认事实和经历档案 / `rule` 规则 / `example` 豁免情况 / `application` · `application_line` 网申）、`body.lang`（空 = 中英共用）、`body.enabled`「用于选材 / 发给模型」；`source` 从 `transfer/` 导入的来源（`路径#标题:第几个`，唯一）；`revision` 每次保存加一、要和打开时的一样。**seeker_record_history**：每次改或删之前的样子。
- **seeker_exports**（不改、不进撤销）：只记导出的文件名、位置、用的素材编号，不存简历副本。
- **seeker_groups**：自带组的显示名（空 = 原名）和先后。
- **seeker_job_resumes**：岗位用过的简历；`current`「本次使用」每个岗位最多一份；文件不在了只是不显示。偏好 `seeker.jobResumesAdopted` 记着 `jobs.resume` 搬过没有。
- **seeker_job_companies**：给岗位手选的公司资料 `folder`（`knowledge/` 下的文件夹名，空 = 不用）；没这一行就按公司名自动对上。

**Rater**（`body` 的细则在 `rater.rs`、`rater/` 各文件开头）：

- **rater_questions**：一题一行；`revision`、`sort` 同 Seeker 资料；秒数不存，读时算。**rater_question_history** 同 `seeker_record_history`。
- **规则**存在 `seeker_records` 里（用途「题库维护」「卡片练习」「面试」「复盘」和三个题库 SKILL 的工作流）；程序自带的不存。
- **rater_rounds**（卡片练习）：每张卡抄下当时的问题和参考答案。没结束的最多一轮。每题的练习记录不存，读时从各轮算。
- **rater_interviews**：`kind` `prep` / `review` / `summary`，挂在岗位上。复盘早先的还带「对照」，不再新做。
- **rater_records**（复盘 · 记录；不进数据文件）：没记完的复盘，一条对话一行，删对话时一起删。它的对话私密、知识库打开，不进对话列表、⌘K 和贴纸簿的对话数；存成复盘时对话和这一行一起删（一步撤销）。

**preferences**（`key`、`value` JSON，不进撤销；API Key 只在钥匙串）：

| 键 | 内容 |
|---|---|
| `model.selection` | 柚子现在选的（`profile:<id>`；指着删掉的预设就算第一个） |
| `cloud.models` | 模型预设的「模型」（顺序即手册「预设」里的顺序）：`contextWindow` 最大输入；思考 `never` / `switch` / `always`（没写算 `switch`）；`efforts` 接口用的强度词（空 = 不支持）；`price`（每百万 token，币种跟接口；空 = 不计价）；`defaultEffort` 不再填；第一次打开放推荐的五个，删了不再加回 |
| `ai.profiles` | 模型预设（顺序即菜单顺序）：`model`（`cloud:<id>`；youzi 第 58 版删了 `local:<key>` 的，删空了下次读放回推荐的）、`thinking`、`effort`、`maxInput` · `maxOutput`（空 = 模型的）；第一次打开放推荐的六个 |
| `bill.limit` · `bill.fx` | 月度限额（美元，空 = 不限）、1 美元换多少人民币（默认 6.7） |
| `data.cloud` | 各模块能否发给云端（只存改过的）；钱来钱往分 `finance/flow` 收支、`finance/assets` 资产，旧键 `finance` 算资产 |
| `temp.side` · `temp.capture` | 右侧小窗、速记小窗的临时对话 |
| `memo.tidy` | 记忆本等着整理（整理完清掉） |
| `skills` · `skills.contact` | 各技能的「启用」「自动用」（只存改过的）；书单 / 影单检索的联系邮箱 |
| `assistant.worker` · `assist.write` · `assist.fill` · `brief.*` · `rater.options` · `assistant.importer` · `assistant.pub2md` · `assistant.translate` | 各处选的预设（`profile:<id>`，空 = 柚子现在选的；`assist.*` 没存过：写是 Sonnet 写作、填是柚子现在选的）和各助手上一次的设置；今日简报提示词改过的在 `prompt_overrides`（`brief.prompt`）；Pub2MD 的细则在 `pub2md/mod.rs` |
| `rater.word_folder` · `work.folder` | 「另存 Word」「保存为 Word」上次的文件夹（后者不在了用「文稿」） |
| `mcp.enabled` | 只读 MCP 的总开关（默认关）；读了什么记在数据目录的 `mcp.log`（留最近 200 行），不在库里 |
| `mcp.remote` · `mcp.remote.host` | Muse 的开关（默认关）和隧道用的域名；隧道进程号记在数据目录的 `mcp-tunnel.pid`（退出时删，上次没删的开时先停掉） |
| `mcp.remote.auth` | Muse 登录的 `{clients, grants}`：注册过的客户端（最多 20 个，没授权的先挤掉）、允许过的授权（刷新令牌只存 SHA-256，用一次换一次；`prev` 是上一枚的，再被用就作废整个授权；`used` 30 天前或 `at` 90 天前的过期）；时间是 unix 秒 |
| `mcp.remote.confirmed` | 打开 Muse 时我确认过会给的模块（键的数组）；之后多给了没确认过的，再打开时再问 |
| `mcp.allowed` | 各模块能否发给 MCP，和 `data.cloud` 同一种写法和默认值、没有呦呦漫游和 DevJanitor；2.1 升级时照抄了当时的 `data.cloud` |
| `ui.handbook` · `ui.handbook.chapters` · `ui.handbook.rail` | 手册上次看的章；左栏改过的章 `{order, names, icons}`（只存改过的，新版本加的章排在最后）；左栏收成图标条没有 |

DevJanitor 的偏好见「DevJanitor 的扫描结果」。

**bill**（月度账单，一次云端调用一行；不进撤销和数据文件，`bill.rs` 开头）：`cost` 当时的价算的（空 = 没定价），`usd` 当时的汇率折的，`estimated` 停下、断开时估的，`mock` 开发版模拟的。

### 对话

**sessions**：`kind`：`main` 主对话（只有一个、没有名字）/ `side` 子对话 / `temp` 小窗和速记的问柚子（各一个，偏好 `temp.<位置>` 记是哪个）/ `agent` Rater 复盘记录、DevJanitor 的 Agent / `work` 定时任务在后台跑的那次（结果并进主对话或它写到的子对话），或委派给 Worker、DevJanitor 的那次。`title_source`：`auto` 取第一个问题的第一行、最多 40 字 / `user`（改成空回到自动）。`active_root_id` 显示的路径从哪条开始；`tool_groups` 子对话勾的工具组（`tools/mod.rs` 的 `Group::key`）；`profile` 空 = 柚子现在选的；`scheduled` · `schedule_id` 定时任务跑的（任务删了也还是）。`updated_at` = 最后一次发消息，整理操作不碰。删对话连消息和调用记录一起删。只有 main、side 进 ⌘K 和贴纸簿的数。

**chat_queue**：主对话在写回复时我又发的，写完一起回；重启还在。

**prompt_overrides**：只存改过的提示词（键是 `prompts.rs` 的；人格是 `chat.persona`，内置技能的 SKILL.md 是 `skill.<键>`），`base` 存改的时候内置的那份，和现在的内置不一样就出点。**my_skills**：`name`（「/名字」，和内置的也不重名）、`skill` 整份 SKILL.md、`tools` 勾的工具。**side_templates**：子对话的模板，有和子对话一样的开关、工具组、预设，`libraries` 选的库（删了的跳过）。

**templates**：`title` 最多 60 字、`category` 最多 20 字（空 = 未分类）、`body` 里 `{{名称}}` 是待填处；`last_used_at` 只排「/」菜单，不进撤销。

### 消息和调用

**messages**：`parent_id` 上一条、`active_child_id` 显示的下一条；`reasoning` 思考过程不发回模型；`state`：`complete` / `streaming` / `cancelled` / `failed` / `interrupted`；`tag` 从别处并进主对话的（「定时 · 名称」「委派 · 名字」）；`mood` 主对话的回复最后一行给的心情（从正文里拿掉）。同一条的几个版本 = 同一个上一条下、角色相同的几条（主对话没有版本：改问题、重新生成只动最后一问，旧的删掉）。

**runs**（每次调用模型）：`kind`（`reply` / `reading` 分段阅读；`summary` 只剩旧数据）；`model` 是 `cloud:<id>`（2.1.1 以前的还有 `local:<key>`，照旧显示）；`skills` 这一问要先用的技能（重新生成、改问题时照抄）；`recall_note` 主对话这一问没能回想的原因。

**主对话的整理**（`tidy.rs`、`recall.rs` 开头）：**talk_segments** 一段（`state` `open` 还在长 / `closed` 等摘要 / `done`；`tries` 写失败的次数，三次就当做完、没有摘要；`digest_id` 合进了哪一周）；**talk_digests**（`level` `week` 的 `period` 是那周的周一 / `month` 是 `YYYY-MM`；`month_id` 周合进了哪个月）；**run_recalls** 一次回复想起的旧片段（照当时的样子抄下，`segment_id`、`message_id` 用来跳过去）。偏好 `tidy.model` 整理用的预设、`talk.raw_from`「最近的原文」从哪条开始。都不进撤销和导出，删了会重新整理。

**run_queries**（查了什么）：`state`：`ok` / `blocked` / `failed` / `unsupported`；`done` 是柚子自己做了的（界面放在回复下面），`records` 是做了的那条：定时任务 `youzi` · `schedule`、打开的页 kind `page`（`module` 是路径）、钱来钱往的月份 `finance` · `month`；缺字段没执行的不存。`result` 是交给模型的原文。当前页面也存一行（`call_id = page`、`position = -1`）。查数据的说法（`data.rs`）：「拖着」= 没截止日期、加了 14 天以上没做；「没动的目标」= 进行中、14 天里没完成任何东西；资产排名按期末汇率折成人民币比。

**run_sources**（出处）：`kind` `passage` / `record` / `web`；`content` 是当时给模型的文字。PDF 的一页：`pdf_page` 原文件的物理页码、`pdf_label` 页上印的页码、`pdf_rects` pdf_find 找到的字的框（JSON `[[x, y, 宽, 高], …]`，PDF 坐标：pt、左下原点、带 CropBox 偏移）。

**run_passages**：一次回复检索到的段落，抄当时的文字、标签和知识库的库名。**run_memories**：为这一句找回来的档案记忆（当时的文字和日期）。

**run_asks**（问我的卡片）：`questions` `{ question, kind: single / multi / judge, options }`、`answers` `{ picked, other }`；`state` `waiting` / `answered` / `cancelled`。

**delegations**（委派，`delegate.rs` 开头；对话的一部分，不进撤销和数据文件）：`agent`：`translate` / `pub2md` / `janitor` / `worker`；`run_id` 删了变空；`delivered` 接进主对话的那条问题（空 = 还没接，0 = 不接：退出 App 时停掉的）；`log` 最多 200 行。

**cards**（确认卡片，一条回复一张）与 **card_items**：`input` 是确认时交给模块的操作；`record_before` 改之前的指纹（记录不见了或变回原样就显示「已撤销」）。Rater 的题：`module` · `record_kind` 是 `rater`，`record_id` 是 `rater_questions` 的行号，`input` 是那道题（新题版本号 0）。往知识库加：`module` · `record_kind` 是 `kb`，`record_id` 是 `kb_sources` 的行号，`input` 是 `{library, folder}` 或 `{library, page: {url, title, text}}`。

### 附件、资料

**artifacts**（`youzi-files/` 里的副本；不进撤销）：`source_url` 是网页时副本是正文 Markdown；`source_path` 是点选、拖入的原文件（同样内容后加的换成它的位置）；`deleted_at` 副本删了，行留着；`old_table` 是旧办法分段的表格（行号从第一行数据起算），下次读到时从副本重新分一遍。**artifact_segments**：PDF、PowerPoint 每页一段，文本按 Markdown 标题分节。**message_attachments**：问题带的附件。**reading_notes**：分段阅读时每页 / 每节的要点，属于那次 `reading` 调用，停了也留着。

### 记忆本

规则见 `youzi/memory.rs` 开头。**memo_groups** 先放六组，只有我能加、改名、排序、删（空的才能删）。**memos**：`content` 1～80 字；`layer` `pinned` 常驻 / `archive` 档案；编号不重用（AUTOINCREMENT，历史跟着编号）。**memo_history** 不设外键：删了、被合并掉的也留着；`by` `youzi` / `me` / `tidy`。**memo_tidies**：`reason` `full` 常驻超过 80 / `asked` 叫了。**memo_uses**（记账，不进撤销）：常驻的某条最近一次和哪句话对上。

### 知识库、改文件

**kb_libraries**：`fixed` = `inbox` 是 Inbox，只有一个，不能改名、删、放文件夹，永远排第一。**kb_sources**：`kind` `folder` / `web` / `file`（一份文件副本，只在 Inbox）；`name` 我给副本起的名字（空 = 文件自己的）；`cloud` 默认能发；同一个库里文件夹、网页、文件不重复，文件夹不能互相套，不能是 Pomelo 的数据文件夹。**session_libraries**：对话选的库。删库连它的文件夹、网页和选它的记录一起删，原文件不动。

**message_edit_files**：旧问题用「改文件…」选的文件（不再新加）；改问题、重新生成时照抄。

**file_edits**（一条回复的卡片：改一个文件，或新建 Word、Excel；删对话时一起删，不进撤销）：`kind`：`markdown` / `text` / `word` / `excel` / `new-word` / `new-excel`（新建的内容在唯一一行，`path` 是要存到的文件夹，存好后是文件）；`sha256` 读时的指纹。`state` 多一个 `undone`（撤销过）。2.1.0 P6 起（`0057`）：`direct` 1 = 柚子回答结束时自己写；`held` 等我点的原因（`open` / `protected` / `dev` / `big`）；`after_sha256` 写后的指纹（撤销前比）；`snapshot` 改之前的副本在 `youzi-undo/` 里的相对路径（新建的没有）；`undone_at`。之前的卡片这几列是空的，没有撤销。改之前的副本在数据目录的 `youzi-undo/<run_id>/`（`before.<扩展名>`，照样撤销时多一份 `now.<扩展名>`），留 30 天，不进备份、导出、搜索。新建的文件允许存的文件夹在偏好 `work.folders`（JSON 数组）。**file_edit_items**：每段一行，`paragraph` 从 1 起，`after` 空 = 删掉；Word 的是带格式标记的文字，空一行是这段后面加的新段落；Excel 每处一行，`step` 是第几步，`payload` 是引擎结果 `items` 里的那一条（新建的表多一个 `preview`）；没有 `step` 的是换引擎之前的卡片，只显示、不能写。**file_edit_steps**：Excel 卡片的每一步：工具名和参数（不带 `file`），写入时照它从原文件重做。

### 定时、简报、年度总结

- **schedules**：`day` 每周 1～7，每月、每年 1～31（没有那天就是最后一天）；`model` 预设，空或删了 = 柚子现在选的；`builtin`（`weekly` / `monthly` / `yearly`；删了不再加回）；`keep_chat` 只年度总结用，默认关，关着时写成后删对话、`year_atlas.run_id` 变空；`since` 从哪一刻起算（新建、改时间、重新打开时设）；`target` 结果写进的子对话（空 = 主对话；那个子对话删了变回空）。**schedule_state**（不进撤销）：`last_slot` 上次跑到的时间。
- **briefs**（今日简报，每天一行；不进撤销和导出）：`mood`（`calm` / `busy` / `good` / `worry` / `plain`）从最后一行「心情：…」取出，正文不留；退出时还在写的下次重写（其余见 `brief.rs` 开头）。
- **month_summaries**（每月小结，只给年度总结）：`fingerprint` 读的记录和写法的指纹，没变就直接用。**run_month_notes**、**year_runs** 删对话时一起删。
- **year_atlas**（Atlas 的「呈现结果」，细则在 `youzi/atlas.rs` 开头）：`run_id` 删对话后变空、行留着；`until` 今年没过完时写到哪天（空 = 全年）；`snapshot` 当时能读的数字和记录（能引用的记录用 `note:12` 这样的键带原文）；`design` 照哪版设计（如 `tabloid@1.1.1`；空 = `tabloid@1.0.0`）。每运行一次多一行；只有 Atlas 的页能删（`atlas_delete`）。JSON 后来加的键旧行没有，读时当空，库的版本不变。

### 留着没用的

库里还在、不再读写（空着）：`projects`、`presets` 两张表和 `sessions` 的 `project_id`、`preset_id`。这两列带外键，SQLite 删不了，要删只能重建 `sessions`（二十来张表指着它），不值得；`run_passages.file_id` 一律写 0。

## 搜索索引（search.db）

从数据算出来的（`search/store.rs` 开头），不进备份、导出和撤销，版本不对就重建；芝麻开门不进来。

- **docs** · **docs_fts**：每条能搜的记录一行和按字找的全文索引。**vectors**：记录分段的向量（8 位整数）。**memory_vectors**、**talk_chunks**（主对话做完的段切成的块和向量）同理。
- **向量的空间**：每条向量都记 `model`（模型清单的 `id`，即 Hugging Face 的名字）、`dimension`（向量服务回报的维度，和清单对不上就报错不存）、`chunk_version`（那一类切块规则的版本：记录 `search/text.rs` `CHUNKS`、知识库 `youzi/index.rs` `CHUNKS`、主对话 `tidy.rs` `CHUNKS`、记忆 `memory.rs` `CHUNKS`，都从 1 起，改了切法加一）。只读三样都和现在对得上的，别的当没算过。知识库的记在 `kb_docs` 上（一个文件的分段一起算）。
- **kb_docs** · **kb_chunks**：知识库文件夹里每个能读的文件（网页算一个）和它的分段、向量。**待更新** = 文件变了，或不是现在的空间（模型、维度、切块版本）算的；读不了的记下原因，文件再变才重试。扫描件（PDF 的页都在等本机识别、或什么都没认出）也记在 `error`（`scans.rs` 的 `WAITING`、`NOTHING`），按扫描件算、不算读不了；`sha256` 是分段从什么来的：PDF 用了识别出的页时是「文件的 sha256+ocr页数」。本机识别的页，分段的 `label` 是「第 3 页 · 本机识别」。
- **meta**：`rules` 文字规则的版本、`model` 现在的空间（`模型|维度|切块版本`，变了就重建）、`rebuild` 正在重建。

## 知识库扫描件的识别结果（ocr.db）

从知识库文件夹里的 PDF 算出来的（`youzi/scans.rs` 开头），不进备份、导出和撤销，版本不对就删掉重建。**pages**：某份文件（按内容的 sha256）第几页识别出的字（空 = 没认出字）；文件改了内容就是另一份，旧的留着不碍事。**queue**：还要识别的知识库文件，识别完、文件不见了或改了就移出。

## DevJanitor 的扫描结果（janitor.db）

从磁盘算出来的（`youzi/assistants/janitor/store.rs` 开头），不进备份、导出和撤销，版本不对就删掉、下次扫描重建。

- **nodes**：文件夹树，只存够大能画的（`scan::KEEP`）；`path` 是 `/` 的是整块磁盘，`kind` `system` = 系统和其他。
- **items**：`listed` 0 一键清理的条目（`kind` 是类别）/ 1 只列出来的（`kind` 是哪一组）；`size` 硬链接、克隆共用的只算一次；.DS_Store、Office 的临时文件一类一条：`paths` 是个人文件夹，文件在 `extra.files`。
- **meta**：`summary` 扫描摘要；`envs` 开发环境（`janitor/env.rs` 的 `Env`）。
- **backup_seen**：每个任务上次备好时电脑上那个文件夹里有什么，用来分「电脑上刚删的」和「早就只在硬盘上的」；扫描不碰它，丢了只是少了这个对照。

DevJanitor 在 `youzi.db` 里的：

- 偏好（不进撤销）：`assistant.janitor`（不进一键清理的类别、很久没动的天数、Agent 的预设、给自带类别起的名字）；`janitor.chat` Agent 的对话（`sessions` 里 `kind` 为 `agent` 的一行）。改过的 SKILL 在 `prompt_overrides`（`janitor.skill`）。
- **janitor_rules**：我加进一键清理的 Agent 规则；`pattern` 里 `*` 是一个文件夹名里的任意字。
- **janitor_cards**（跟着 `runs` 删）：`kind` `trash` / `command` / `rule`；备份的 `move`，以前的 `drive_trash` / `task` 点了只说没有了（见 `backup/cards.rs` 开头）；`body` 见 `janitor/agent.rs` 开头，备份的带 `drive` 硬盘的 UUID。执行不进撤销，加规则进。
- 备份（不进撤销）：偏好 `assistant.janitor.backup` 记用哪块移动硬盘（卷的 UUID 和名字）、`picked` 清单里勾上的最上一层文件夹的名字、`pikpak`（登录的账号只为显示，登录本身在 rclone 的加密配置里；`folder` 空 = 硬盘的名字；`limit` 限速 MB/s，0 = 不限）；任务由清单算出来（勾上的 Downloads 文件夹各一个，`id` 同一个文件夹一直用同一个）。**backup_runs** 每次备份一行：`dest` `drive` / `pikpak`（PikPak 的只在传了、挪了或没成时留一行，`tasks` 是同步的文件夹，编号 0、只有名字）；App 关掉时还在跑的下次打开记成 `stopped`；`errors` 最多 200 条；「备份」页能删一行（不进撤销）。偏好 `assistant.janitor.backup.look`：柚子上次自动看一眼的记录。

## 数据文件（导出 / 导入）

JSON，格式版本是 `transfer.rs` 的 `FORMAT_VERSION`（各版本的变化见它开头）。旧格式都能读：缺的模块不动，缺的字段按默认（各模块 `serde` 的默认值，有测试）。数据文件格式变了，`FORMAT_VERSION` 加一，旧文件要能读。

| 部分 | 内容 |
|---|---|
| `format` · `formatVersion` · `exportedAt` · `appVersion` | `pomelo-export`、格式版本、导出时间、App 版本 |
| `kinds` | 各模块的类型名称，按顺序 |
| `modules` | 各模块的记录，子表套在父记录里（书影的 `rereads`、游戏的 `replays`、绘画的课程套课节、出门走走的模板和出行各套物品、一步一步的分组套目标和任务，任务套子任务和 `logs`、投石问路的投递套 `steps`、来日方长的生日套 `gifts`、一网打尽的文件夹套 `children`）；游戏的平台写平台名；转自笔记的任务带 `fromNote`；笔记的引用写成对方的 `createdAt`，`tags` 是标签设置；`custom` 每个建出来的模块一份（值按字段名存，课节的 `kind` 写类型名）；`articles` 加密的正文空，带 `sealed`（十六进制密文）和加密前的 `title`、`tags`，外层的 `tags` 是标签设置 |
| `youzi` | `persona`、`sideTemplates`、`templates`、`memoBook`（历史、用到不带）、`schedules`（不带写的对话）、`seeker`、`rater`（不带没记完的复盘）、`prompts`（改过的提示词，人格除外，带 `base`）、`mySkills` |

- 记录之间用**名称**关联，不用编号；顺序就是列表顺序；带创建、修改时间。笔记、任务、目标、文章的附件写成 `attachments: [{ name, sha256 }]`：导入时有同样内容的文件就挂上，没有就记成「不在这台 Mac 上」；文章挂上的文件名字不同时，正文里的名字跟着改。加密的文章导到别的芝麻开门里打不开。
- 导入时文件里有哪个模块就替换哪个（连同它的类型），没有的不动；有一条不合格就整个不导入。`custom` 整个替换，编号重新分配。
- 柚子：人格、子对话的模板、模板、记忆本、定时任务整个替换（定时任务按名称对上原来的，从导入那一刻起算，选的预设这里没有就改成跟柚子，原来写到哪个子对话照旧）；`prompts`、`mySkills` 旧文件里没有就两样都不动，对不上的提示词跳过；子对话模板的库按名字。Seeker、Rater 各自整个替换，文件里没有的那部分不动；文件位置只是文字，导入时不读、不建文件。投石问路导入后岗位编号会变，对不上的关联留着快照，要重新关联。
- 不在数据文件里：设置和偏好、芝麻开门、知识库、对话和附件（柚子自己导出）。
