//! Reading what the model wrote in a write tool's arguments: text, dates (and the date words of the
//! question), names matched to existing records, currencies. `make.rs` builds the proposals from these.

use crate::modules::common;
use crate::modules::jobs::week_start;
use serde_json::Value;

/// A text argument, trimmed, at most `max` characters (empty, 无, 未知: none).
pub(super) fn text(v: &Value, k: &str, max: usize) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(|s| s.trim().chars().take(max).collect::<String>()).filter(|s| !s.is_empty() && s != "无" && s != "未知")
}

/// Today and the weeks around it written as the words people use (这周五 / 下周五 / 上周三…), so a
/// small model copies the date instead of counting.
pub fn calendar(today: &str) -> String {
    let monday = week_start(today);
    let week = |word: &str, start: &str| (0..7).map(|i| format!("{word}{} {}", common::WEEKDAYS[i as usize], common::add_days(start, i))).collect::<Vec<_>>().join("、");
    format!(
        "今天是 {today}（周{}），昨天 {}，明天 {}，后天 {}\n- {}\n- {}\n- {}",
        common::WEEKDAYS[(common::weekday(today) as usize + 6) % 7],
        common::add_days(today, -1),
        common::add_days(today, 1),
        common::add_days(today, 2),
        week("这周", &monday),
        week("下周", &common::add_days(&monday, 7)),
        week("上周", &common::add_days(&monday, -7))
    )
}

/// The one date a question names, worked out from `today`: 今天 / 明天 / 后天 / 大后天 / 昨天 / 前天,
/// (这|本|下|下下|上)(个)?(周|星期|礼拜)X, X月X日 / X月X号, X号. None when there is none or more than one
/// (then the model's dates stand). Small models get 「下周五」 wrong; this doesn't.
pub fn date_in(question: &str, today: &str) -> Option<String> {
    let c: Vec<char> = question.chars().collect();
    let at = |i: usize, w: &str| w.chars().enumerate().all(|(k, x)| c.get(i + k) == Some(&x));
    let digits = |i: usize| -> (Option<u32>, usize) {
        let n: String = c[i..].iter().take_while(|x| x.is_ascii_digit()).take(2).collect();
        (n.parse().ok(), n.len())
    };
    let monday = week_start(today);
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

/// A real YYYY-MM-DD.
pub(crate) fn date(v: &Value, k: &str) -> Option<String> {
    text(v, k, 10).filter(|d| common::check_date(&Some(d.clone()), "").is_ok())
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

/// A currency by its code or as people say it.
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

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: &str = "2026-10-12";

    #[test]
    fn date_words_are_read_from_today() {
        let d = |s: &str| date_in(s, TODAY);
        assert_eq!(d("下周五前交开题报告").as_deref(), Some("2026-10-23"));
        assert_eq!(d("这周五交").as_deref(), Some("2026-10-16"));
        assert_eq!(d("周日去爬山").as_deref(), Some("2026-10-18"));
        assert_eq!(d("上周三面试了").as_deref(), Some("2026-10-07"));
        assert_eq!(d("下个星期一开会").as_deref(), Some("2026-10-19"));
        assert_eq!(d("下下周二").as_deref(), Some("2026-10-27"));
        assert_eq!(d("大后天出发").as_deref(), Some("2026-10-15"));
        assert_eq!(d("昨天打车 28").as_deref(), Some("2026-10-11"));
        assert_eq!(d("11月3日去东京").as_deref(), Some("2026-11-03"));
        assert_eq!(d("20号交房租").as_deref(), Some("2026-10-20"));
        assert_eq!(d("午饭 35 新币"), None); // a number isn't a date
        assert_eq!(d("从明天到下周五"), None); // two dates: the model decides
        assert_eq!(d("2月30号"), None);
    }

    #[test]
    fn the_calendar_names_the_days() {
        let cal = calendar(TODAY);
        assert!(cal.starts_with("今天是 2026-10-12（周一），昨天 2026-10-11，明天 2026-10-13，后天 2026-10-14\n- 这周一 2026-10-12、"), "{cal}");
        assert!(cal.contains("下周一 2026-10-19、下周二 2026-10-20、下周三 2026-10-21、下周四 2026-10-22、下周五 2026-10-23、下周六 2026-10-24、下周日 2026-10-25\n- 上周一 "), "{cal}");
        assert!(cal.contains("上周三 2026-10-07"), "{cal}");
    }

    #[test]
    fn names_and_currencies_are_matched() {
        assert_eq!(pick(Some("餐".into()), &[(1, "餐饮".into()), (2, "交通".into())]), Some(1));
        assert_eq!(pick(Some("其".into()), &[(1, "其他".into()), (2, "其它".into())]), None); // ambiguous
        for alias in ["日元", "日币", "円", "JPY", "yen"] {
            assert_eq!(currency_code(alias), Some("JPY"));
        }
        assert_eq!((currency_code("港币"), currency_code("比特币")), (Some("HKD"), None));
        assert_eq!(date(&serde_json::json!({ "day": "2026-02-30" }), "day"), None);
        assert_eq!(text(&serde_json::json!({ "note": " 未知 " }), "note", 10), None);
    }
}
