//! 面板帮手 · 一句话填好: one sentence split into a new record's fields, every value checked here (rules: assist.rs).

use super::*;

// A new-record panel's top line: the model splits one sentence into fields; Rust checks every value
// (dates real, 分类 / 渠道 / 状态 / 模板 / 分组 / 目标 matched by name, 币种 known, amounts in cents)
// and the panel fills what came back. One thing per sentence.

pub const QUICK: &str = "用户用一句话说要新建的一条记录，你把它拆成各个字段。";
pub(super) const QUICK_FORMAT: &str = "只输出一个 JSON 对象，只写这句话里说到的、或能确定的字段，其他的不要写，不要编造。日期写成 YYYY-MM-DD，按下面的日历算。";

/// Today and the weeks around it written as the words people use (这周五 / 下周五 / 上周三…), so a
/// small model copies the date instead of counting.
pub fn calendar(today: &str) -> String {
    let monday = crate::modules::jobs::week_start(today);
    let week = |word: &str, start: &str| (0..7).map(|i| format!("{word}{} {}", common::WEEKDAYS[i as usize], common::add_days(start, i))).collect::<Vec<_>>().join("、");
    format!(
        "今天是 {today}（周{}），昨天 {}，明天 {}，后天 {}。{}。{}。{}。",
        common::WEEKDAYS[(common::weekday(today) as usize + 6) % 7],
        common::add_days(today, -1),
        common::add_days(today, 1),
        common::add_days(today, 2),
        week("这周", &monday),
        week("下周", &common::add_days(&monday, 7)),
        week("上周", &common::add_days(&monday, -7))
    )
}

/// The one date a sentence names, worked out from `today`: 今天 / 明天 / 后天 / 大后天 / 昨天 / 前天,
/// (这|本|下|下下|上)(个)?(周|星期|礼拜)X, X月X日 / X月X号, X号. None when there is none or more than one
/// (then the model's dates stand). Small models get 「下周五」 wrong; this doesn't.
pub fn date_in(sentence: &str, today: &str) -> Option<String> {
    let c: Vec<char> = sentence.chars().collect();
    let at = |i: usize, w: &str| w.chars().enumerate().all(|(k, x)| c.get(i + k) == Some(&x));
    let digits = |i: usize| -> (Option<u32>, usize) {
        let n: String = c[i..].iter().take_while(|x| x.is_ascii_digit()).take(2).collect();
        (n.parse().ok(), n.len())
    };
    let monday = crate::modules::jobs::week_start(today);
    let (y, m) = (&today[..4], &today[5..7]);
    let real = |d: String| common::check_date(&Some(d.clone()), "").is_ok().then_some(d);
    let mut found: Vec<String> = vec![];
    let mut i = 0;
    'scan: while i < c.len() {
        for (w, n) in [("大后天", 3), ("后天", 2), ("明天", 1), ("今天", 0), ("昨天", -1), ("前天", -2)] {
            if at(i, w) {
                found.push(common::add_days(today, n));
                i += w.chars().count();
                continue 'scan;
            }
        }
        let (shift, mut j) = [("下下", 14), ("这", 0), ("本", 0), ("下", 7), ("上", -7)].iter().find(|(p, _)| at(i, p)).map_or((0, i), |(p, n)| (*n, i + p.chars().count()));
        if at(j, "个") {
            j += 1;
        }
        if let Some(word) = ["星期", "礼拜", "周"].iter().find(|w| at(j, w)) {
            let k = j + word.chars().count();
            if let Some(wd) = c.get(k).and_then(|x| "一二三四五六日天".find(*x)).map(|b| (b / 3).min(6) as i64) {
                found.push(common::add_days(&monday, shift + wd));
                i = k + 1;
                continue;
            }
        }
        if let (Some(a), la) = digits(i) {
            let k = i + la;
            if at(k, "月") {
                if let (Some(b), lb) = digits(k + 1) {
                    if let Some(d) = real(format!("{y}-{a:02}-{b:02}")) {
                        found.push(d);
                    }
                    i = k + 1 + lb + usize::from(at(k + 1 + lb, "日") || at(k + 1 + lb, "号"));
                    continue;
                }
            } else if at(k, "号") || at(k, "日") {
                if let Some(d) = real(format!("{y}-{m}-{a:02}")) {
                    found.push(d);
                }
                i = k + 1;
                continue;
            }
            i = k;
            continue;
        }
        i += 1;
    }
    (found.len() == 1).then(|| found.remove(0))
}

/// The date fields take the sentence's own date when Rust can read one.
pub fn fix_dates(module: &str, f: &mut QuickFill, sentence: &str, today: &str) {
    let Some(d) = date_in(sentence, today) else { return };
    match module {
        "finance" => f.day = Some(d),
        "todo" if f.start_date.is_none() => f.due_date = Some(d),
        "jobs" if f.status_id.is_some() => f.day = Some(d),
        "packing" => f.depart_on = Some(d),
        _ => {}
    }
}

/// What a sentence filled in (only the fields of its module; ids checked against the database).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuickFill {
    // 收支
    pub flow: Option<String>,
    /// Cents.
    pub amount: Option<i64>,
    pub currency: Option<String>,
    pub day: Option<String>,
    pub kind_id: Option<i64>,
    /// 收支 / 投递 / 书影 / 出行的备注, a task's 内容 (改好: the whole new text).
    pub note: Option<String>,
    /// 退款 (冲减支出).
    pub refund: Option<bool>,
    // 任务
    pub title: Option<String>,
    pub start_date: Option<String>,
    pub due_date: Option<String>,
    pub group_id: Option<i64>,
    pub goal_id: Option<i64>,
    /// normal | repeat | checkin | progress
    pub task_type: Option<String>,
    /// todo.rs `Rule` (checked; a check-in's only daily / weekly).
    pub rule: Option<String>,
    /// 一共几次 (重复).
    pub repeat_total: Option<i64>,
    /// 进度条: 目标数量 and 单位.
    pub target: Option<i64>,
    pub unit: Option<String>,
    /// A task's 链接, an application's JD 链接: only one written in the sentence.
    pub link: Option<String>,
    // 投递
    pub company: Option<String>,
    pub position: Option<String>,
    pub location: Option<String>,
    pub status_id: Option<i64>,
    // 书影 (title, kind_id above)
    pub creator: Option<String>,
    pub country: Option<String>,
    /// unmarked | todo | doing | done
    pub status: Option<String>,
    pub rating: Option<i64>,
    pub finished_year: Option<String>,
    // 新出行
    pub name: Option<String>,
    pub depart_on: Option<String>,
    pub template_id: Option<i64>,
    /// 一句话改好: the fields the sentence empties (keys as in the prompt: note, link, due_date, …).
    pub clear: Vec<String>,
}

/// Which fields 改好 may empty, by module (the prompt's keys).
pub(super) fn clearable(module: &str) -> &'static [&'static str] {
    match module {
        "finance" => &["note", "kind"],
        "todo" => &["note", "link", "due_date", "times", "unit"],
        "jobs" => &["position", "location", "channel", "link", "note"],
        "books" | "films" => &["creator", "country", "kind", "rating", "year", "note"],
        "packing" => &["depart_on", "note"],
        _ => &[],
    }
}

/// The keys of `"clear"` this module allows.
pub(super) fn cleared(v: &Value, module: &str) -> Vec<String> {
    let ok = clearable(module);
    let mut out: Vec<String> = v.get("clear").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).filter(|k| ok.contains(k)).map(String::from).collect();
    out.dedup();
    out
}

/// A link the model wrote, only when the sentence has it (with or without its https://).
pub(super) fn said_link(v: &Value, said: &str) -> Option<String> {
    field(v, "link", 1000).filter(|l| {
        let bare = l.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/');
        !bare.is_empty() && said.contains(bare)
    })
}

/// A whole number in [min, max] (a numeral string too).
pub(super) fn int(v: &Value, k: &str, max: i64) -> Option<i64> {
    v.get(k).and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f.round() as i64)).or_else(|| x.as_str().and_then(|s| s.trim().parse().ok()))).filter(|n| (1..=max).contains(n))
}

/// 一步一步's 分组 and the 进行中 目标 (with their 分组), for the prompt and to read names back.
pub(crate) struct TaskPlaces {
    groups: Vec<(i64, String)>,
    goals: Vec<(i64, String, i64)>,
}

impl TaskPlaces {
    pub(crate) fn of(c: &rusqlite::Connection) -> Result<Self, String> {
        Ok(Self {
            groups: todo::groups(c)?.into_iter().map(|g| (g.id, g.name)).collect(),
            goals: todo::goals(c)?.into_iter().filter(|g| g.status == todo::GoalStatus::Active).map(|g| (g.id, g.name, g.group_id)).collect(),
        })
    }

    fn goal_names(&self) -> Vec<(i64, String)> {
        self.goals.iter().map(|(id, n, _)| (*id, n.clone())).collect()
    }

    /// The task card's fields for a prompt (`editing`: what can be emptied too).
    pub(super) fn fields(&self, editing: bool) -> String {
        let goals = self.goals.iter().map(|(_, n, g)| format!("{n}（{}）", self.groups.iter().find(|x| x.0 == *g).map_or("", |x| x.1.as_str()))).collect::<Vec<_>>().join("、");
        let mut s = format!(
            "{{\"title\": \"任务标题（简短，去掉时间词）\", \"note\": \"内容：标题之外的细节、要点、步骤（有才写，照原意，不要编）\", \"type\": \"类型之一：普通 / 重复 / 打卡 / 进度条（按时重复做的事是重复；说了打卡、每天坚持是打卡；有要完成的总数量（读 300 页、跑 100 公里）是进度条；其他都是普通，没提到就不写）\", \"rule\": \"重复和打卡的规则：daily（每天）、weekly:1,3,5（每周哪几天，周一是 1、周日是 7）、monthly:1,15（每月几号）、yearly:03-08（每年几月几号）、every:3d（每隔 3 天）、every:2w（每隔 2 周）、after:1w（做完后隔多久再做一次，单位 d 天、w 周、m 月、y 年）；打卡只能用 daily 或 weekly\", \"times\": 重复一共几次（说了才写，整数）, \"target\": 进度条的目标数量（整数）, \"unit\": \"进度条的单位（页、公里……，10 字以内）\", \"start_date\": \"开始日期（说了从哪天到哪天才写）\", \"due_date\": \"截止日期或要做的那天（只说了一天就写这里；打卡、进度条是到哪天为止）\", \"link\": \"链接（句子里有网址才写，照抄）\", \"group\": \"分组之一：{}（说到了才写）\", \"goal\": \"进行中的目标之一：{goals}（说到了才写）\"}}",
            joined(&self.groups)
        );
        if editing {
            s.push_str("；能清空的：note、link、due_date（不设时间）、times、unit");
        }
        s
    }

    /// One task card the model wrote, every value checked. `named`: a 分组 / 目标 only when `said` names it
    /// (一句话填好: the panel keeps where it was opened), else the model's pick (柚子转为待办).
    pub(super) fn read(&self, v: &Value, said: &str, named: bool, editing: bool) -> QuickFill {
        let goal_names = self.goal_names();
        let keep = |id: Option<i64>, list: &[(i64, String)]| id.filter(|id| !named || list.iter().any(|(x, n)| x == id && mentions(said, n)));
        let goal_id = keep(pick(field(v, "goal", 60), &goal_names), &goal_names);
        let group_id = goal_id.and_then(|g| self.goals.iter().find(|x| x.0 == g).map(|x| x.2)).or_else(|| keep(pick(field(v, "group", 60), &self.groups), &self.groups));
        let (start, due) = match (date(v, "start_date"), date(v, "due_date")) {
            (Some(s), None) => (None, Some(s)), // one day said: that's the day it's due
            (s, d) => (s.filter(|s| d.as_ref().is_some_and(|d| s < d)), d), // a start only before an end
        };
        let rule = field(v, "rule", 40).map(|r| r.to_lowercase().replace(' ', "")).filter(|r| todo::Rule::parse(r).is_ok());
        let task_type = field(v, "type", 10).and_then(|t| match t.as_str() {
            "normal" | "普通" => Some("normal"),
            "repeat" | "重复" => Some("repeat"),
            "checkin" | "打卡" => Some("checkin"),
            "progress" | "进度条" | "进度" => Some("progress"),
            _ => None,
        });
        // a rule alone is a 重复 one (a new task; an edit keeps its type)
        let task_type = task_type.or_else(|| (rule.is_some() && !editing).then_some("repeat"));
        let rule = rule.filter(|r| task_type != Some("checkin") || r == "daily" || r.starts_with("weekly:"));
        QuickFill {
            title: field(v, "title", 200),
            note: field(v, "note", 5000),
            task_type: task_type.map(String::from),
            rule,
            repeat_total: int(v, "times", 10000),
            target: int(v, "target", 100000),
            unit: field(v, "unit", 10),
            link: said_link(v, said),
            start_date: start,
            due_date: due,
            group_id,
            goal_id,
            clear: if editing { cleared(v, "todo") } else { vec![] },
            ..Default::default()
        }
    }
}

/// By name: exact, else the one name that contains it (or it contains).
pub(crate) fn pick(name: Option<String>, list: &[(i64, String)]) -> Option<i64> {
    let n = name?.trim().to_lowercase();
    if n.is_empty() {
        return None;
    }
    if let Some((id, _)) = list.iter().find(|(_, x)| x.to_lowercase() == n) {
        return Some(*id);
    }
    let near: Vec<i64> = list.iter().filter(|(_, x)| { let x = x.to_lowercase(); x.contains(&n) || n.contains(&x) }).map(|(id, _)| *id).collect();
    (near.len() == 1).then(|| near[0])
}

pub(crate) fn date(v: &Value, k: &str) -> Option<String> {
    field(v, k, 10).filter(|d| common::check_date(&Some(d.clone()), "").is_ok())
}

pub(super) fn currency_code(s: &str) -> Option<&'static str> {
    let s = s.trim().to_uppercase();
    Some(match s.as_str() {
        "CNY" | "RMB" | "人民币" | "元" | "块" | "¥" => "CNY",
        "SGD" | "新币" | "新加坡元" | "S$" | "新元" => "SGD",
        "HKD" | "港币" | "港元" | "HK$" => "HKD",
        "USD" | "美元" | "美金" | "刀" | "US$" | "$" => "USD",
        "JPY" | "日元" | "日币" | "円" | "YEN" | "JP¥" => "JPY",
        _ => return None,
    })
}

/// Whether a sentence names a 分组 / 目标: two characters in a row of its name (emoji, spaces left out).
pub(super) fn mentions(sentence: &str, name: &str) -> bool {
    let core: Vec<char> = name.chars().filter(|c| c.is_alphanumeric()).collect();
    match core.len() {
        0 => false,
        1 => sentence.contains(core[0]),
        _ => core.windows(2).any(|w| sentence.contains(&w.iter().collect::<String>())),
    }
}

pub(super) fn names(list: impl IntoIterator<Item = (i64, String)>) -> Vec<(i64, String)> {
    list.into_iter().collect()
}

pub(super) fn joined(list: &[(i64, String)]) -> String {
    if list.is_empty() { "（没有）".into() } else { list.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join("、") }
}

/// The module's fields for the prompt, and how to read the answer back (with the sentence). `editing`
/// (一句话改好): nothing defaults (no today, no usual currency), and `"clear"` empties fields.
pub(crate) fn quick_fields(c: &rusqlite::Connection, module: &str, today: &str, editing: bool) -> Result<(String, Box<dyn Fn(&Value, &str) -> QuickFill + Send + Sync>), String> {
    let text = |v: &Value, k: &str, n: usize| field(v, k, n);
    let clears = move |v: &Value, m: &str| if editing { cleared(v, m) } else { vec![] };
    let can_clear = |m: &str| if editing { format!("；能清空的：{}", clearable(m).join("、")) } else { String::new() };
    match module {
        "finance" => {
            let outs = names(kinds::list(c, crate::modules::finance::OUT_KINDS)?.into_iter().map(|k| (k.id, k.name)));
            let ins = names(kinds::list(c, crate::modules::finance::IN_KINDS)?.into_iter().map(|k| (k.id, k.name)));
            // no currency said: the one used most lately
            let usual: Option<String> = c
                .query_row("SELECT currency FROM fin_entries WHERE day >= date(?1, '-60 days') GROUP BY currency ORDER BY count(*) DESC LIMIT 1", [today], |r| r.get(0))
                .ok();
            let fields = format!(
                "字段：{{\"flow\": \"out（支出）或 in（收入）\", \"amount\": 金额数字（单位元）, \"currency\": \"CNY / SGD / HKD / USD / JPY（人民币、新币、港币、美元、日元；没说就不写）\", \"day\": \"日期{}\", \"kind\": \"支出分类之一：{}；或收入分类之一：{}\", \"refund\": true（是退款、退回来的钱才写，冲减支出）, \"note\": \"备注（吃了什么、买了什么、在哪，简短）\"}}{}",
                if editing { "" } else { "（没说就是今天）" },
                joined(&outs),
                joined(&ins),
                can_clear("finance")
            );
            let today = today.to_string();
            Ok((
                fields,
                Box::new(move |v, _| {
                    let kind = text(v, "kind", 20);
                    let out_kind = pick(kind.clone(), &outs);
                    let in_kind = pick(kind, &ins);
                    let refund = v.get("refund").and_then(Value::as_bool).filter(|r| *r);
                    // said, else what its 分类 is, else (new) a 支出
                    let flow = match text(v, "flow", 10).as_deref() {
                        _ if refund.is_some() => Some("out"),
                        Some("in" | "收入") => Some("in"),
                        Some("out" | "支出") => Some("out"),
                        _ if in_kind.is_some() && out_kind.is_none() => Some("in"),
                        _ if out_kind.is_some() || !editing => Some("out"),
                        _ => None,
                    };
                    let amount = v.get("amount").and_then(|a| a.as_f64().or_else(|| a.as_str().and_then(|s| s.trim().trim_start_matches(['¥', '$']).parse().ok())));
                    QuickFill {
                        flow: flow.map(String::from),
                        amount: amount.filter(|a| a.is_finite() && *a > 0.0 && *a < 1e10).map(|a| (a * 100.0).round() as i64),
                        currency: text(v, "currency", 10).and_then(|s| currency_code(&s).map(String::from)).or_else(|| (!editing).then(|| usual.clone()).flatten()),
                        day: date(v, "day").or_else(|| (!editing).then(|| today.clone())),
                        kind_id: if flow == Some("in") { in_kind } else { out_kind },
                        note: text(v, "note", 1000),
                        refund,
                        clear: clears(v, "finance"),
                        ..Default::default()
                    }
                }),
            ))
        }
        "todo" => {
            let places = TaskPlaces::of(c)?;
            let fields = format!("字段：{}", places.fields(editing));
            // a 分组 / 目标 only when the sentence names it (else the panel keeps where it was opened)
            Ok((fields, Box::new(move |v, said| places.read(v, said, true, editing))))
        }
        "jobs" => {
            let channels = names(kinds::list(c, crate::modules::jobs::CHANNELS)?.into_iter().map(|k| (k.id, k.name)));
            let statuses = names(crate::modules::jobs::statuses(c)?.into_iter().filter(|s| s.stage != crate::modules::jobs::Stage::Wish).map(|s| (s.id, s.name)));
            let fields = format!(
                "字段：{{\"company\": \"公司\", \"position\": \"岗位\", \"location\": \"城市\", \"channel\": \"渠道之一：{}（说了才写）\", \"status\": \"走到了哪一步，状态之一：{}（说投了就是第一个；只是想投就不写）\", \"day\": \"那一步的日期（没说就是今天）\", \"link\": \"JD 链接（句子里有网址才写，照抄）\", \"note\": \"备注（JD 要点、联系人、要准备的，有才写）\"}}{}",
                joined(&channels),
                joined(&statuses),
                can_clear("jobs")
            );
            let today = today.to_string();
            Ok((
                fields,
                Box::new(move |v, said| {
                    let status_id = pick(text(v, "status", 20), &statuses);
                    QuickFill {
                        company: text(v, "company", 100),
                        position: text(v, "position", 100),
                        location: text(v, "location", 50),
                        kind_id: pick(text(v, "channel", 20), &channels),
                        status_id,
                        day: status_id.map(|_| date(v, "day").unwrap_or_else(|| today.clone())),
                        link: said_link(v, said),
                        note: text(v, "note", 5000),
                        clear: clears(v, "jobs"),
                        ..Default::default()
                    }
                }),
            ))
        }
        "books" | "films" => {
            let kinds_list = names(kinds::list(c, module)?.into_iter().map(|k| (k.id, k.name)));
            let (verb, who) = if module == "books" { ("读", "作者") } else { ("看", "导演") };
            let fields = format!(
                "字段：{{\"title\": \"名称（不要书名号）\", \"creator\": \"{who}（你确定才写，常见中文译名）\", \"country\": \"国家（你确定才写，中文）\", \"kind\": \"类型之一：{}\", \"status\": \"todo（想{verb}）/ doing（在{verb}）/ done（{verb}完了）\", \"rating\": 星级 1～5 的整数（说了几星、几分才写）, \"year\": \"{verb}完的年份（{verb}完了没说哪年就是今年）\", \"note\": \"备注（感想、谁推荐的，有才写）\"}}{}",
                joined(&kinds_list),
                can_clear(module)
            );
            let year = today[..4].to_string();
            let module = module.to_string();
            Ok((
                fields,
                Box::new(move |v, _| {
                    let status = text(v, "status", 10).and_then(|s| match s.as_str() {
                        "todo" | "想读" | "想看" => Some("todo"),
                        "doing" | "在读" | "在看" => Some("doing"),
                        "done" | "已读" | "已看" | "读完" | "看完" => Some("done"),
                        _ => None,
                    });
                    let finished = field(v, "year", 4).filter(|y| y.len() == 4 && y.chars().all(|c| c.is_ascii_digit()) && ("1900".."2101").contains(&y.as_str()));
                    QuickFill {
                        title: text(v, "title", 200).map(|t| t.trim_matches(|c| c == '《' || c == '》').to_string()),
                        creator: text(v, "creator", 100),
                        country: text(v, "country", 30),
                        kind_id: pick(text(v, "kind", 20), &kinds_list),
                        status: status.map(String::from),
                        rating: v.get("rating").and_then(|r| r.as_i64().or_else(|| r.as_f64().map(|f| f.round() as i64))).filter(|r| (1..=5).contains(r)),
                        finished_year: if matches!(status, Some("todo" | "doing")) { None } else { finished.or_else(|| (status == Some("done")).then(|| year.clone())) },
                        note: text(v, "note", 5000),
                        clear: clears(v, &module),
                        ..Default::default()
                    }
                }),
            ))
        }
        "packing" => {
            let templates = names(packing::templates(c)?.into_iter().map(|t| (t.id, t.name)));
            let template = if editing { String::new() } else { format!(", \"template\": \"最合适的场景模板之一：{}（都不合适就不写）\"", joined(&templates)) };
            let fields = format!("字段：{{\"name\": \"出行名称（目的地加天数，比如 东京五天）\", \"depart_on\": \"出发日期\"{template}, \"note\": \"备注（同行的人、住哪、要办的事，有才写）\"}}{}", can_clear("packing"));
            Ok((
                fields,
                Box::new(move |v, _| QuickFill {
                    name: text(v, "name", 100),
                    depart_on: date(v, "depart_on"),
                    template_id: if editing { None } else { pick(text(v, "template", 60), &templates) },
                    note: text(v, "note", 2000),
                    clear: clears(v, "packing"),
                    ..Default::default()
                }),
            ))
        }
        _ => Err(format!("这里不能一句话填好：{module}")),
    }
}

/// The kind of record each 一句话填好 module's edit panel shows (data.rs `record_text`).
pub(super) fn record_kind(module: &str) -> Option<&'static str> {
    Some(match module {
        "finance" => "entry",
        "todo" => "task",
        "jobs" => "job",
        "books" => "book",
        "films" => "film",
        "packing" => "trip",
        _ => return None,
    })
}

/// 一句话改好's prompt head: change only what the sentence says.
pub const QUICK_EDIT: &str = "用户用一句话说要怎么改一条已有的记录（最后是它现在的样子），你写出要改的字段。";
pub(super) const QUICK_EDIT_FORMAT: &str = "只输出一个 JSON 对象，只写这句话要改的字段，没提到的不要写，不要编造；要清空的字段把字段名放进 \"clear\" 数组（比如 {\"clear\": [\"link\"]}）；改内容、备注这类长文字时写改好后的全文。日期写成 YYYY-MM-DD，按下面的日历算。";

/// 一句话填好's (`edit` false) or 改好's instructions: `part` (mine or `QUICK` / `QUICK_EDIT`) and the JSON it answers in.
pub fn quick_prompt(part: &str, edit: bool) -> String {
    format!("{part}{}", if edit { QUICK_EDIT_FORMAT } else { QUICK_FORMAT })
}

/// 一句话填好 (`record` None: a new one) or 改好 (the record the panel edits).
#[tauri::command]
pub async fn youzi_quick_fill(app: AppHandle, module: String, sentence: String, record: Option<i64>) -> Result<QuickFill, String> {
    let (app, module, sentence) = (&app, module.as_str(), sentence.as_str());
    let sentence = sentence.trim();
    if sentence.is_empty() {
        return Err("先写一句话".into());
    }
    let p = &app.state::<AppState>().youzi;
    let route = route(p, Helper::Fill).await?;
    check(p, &route, module)?;
    let editing = record.is_some();
    let head = quick_prompt(&part(p, if editing { QUICK_EDIT_KEY } else { QUICK_KEY }), editing);
    let (system, read, today) = app.state::<AppState>().with_db(|c| {
        let today = todo::today(c)?;
        let (fields, read) = quick_fields(c, module, &today, editing)?;
        let system = match record {
            None => format!("{head}\n{}\n{fields}", calendar(&today)),
            Some(id) => {
                let kind = record_kind(module).ok_or_else(|| format!("这里不能一句话改好：{module}"))?;
                let (_, now, _) = data::record_text(c, &today, &data::PageRef { kind: kind.into(), id })?;
                format!("{head}\n{}\n{fields}\n\n现在的样子：\n{now}", calendar(&today))
            }
        };
        Ok((system, read, today))
    })?;
    let reply = ask(&route, &route.level, &system, &sentence.chars().take(300).collect::<String>(), 1024).await?;
    let v = json_in(&reply).filter(Value::is_object).ok_or("没看懂这句话，换个说法试试")?;
    let mut f = read(&v, sentence);
    fix_dates(module, &mut f, sentence, &today);
    // 书影 (new): the creator / country / 类型 from 书单 / 影单检索 (when on and found)
    if let (true, false, Some(title)) = (module == "books" || module == "films", editing, f.title.clone()) {
        if let Some(w) = super::super::skills::work(app, module, &title, f.creator.as_deref()).await {
            let names: Vec<(i64, String)> = app.state::<AppState>().with_db(|c| Ok(kinds::list(c, module)?.into_iter().map(|k| (k.id, k.name)).collect()))?;
            f.creator = w.creator.or(f.creator);
            f.country = w.country.or(f.country);
            f.kind_id = super::super::skills::works::kind_id(&names, w.kind.as_deref()).or(f.kind_id);
        }
    }
    Ok(f)
}
