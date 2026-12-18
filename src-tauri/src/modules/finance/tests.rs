use super::*;
use crate::db::tests::memory_db;
use crate::modules::kinds::tests::kind_id;
use serde_json::json;

fn ep(v: serde_json::Value) -> EntryPatch {
    serde_json::from_value(v).unwrap()
}
fn fp(v: serde_json::Value) -> FixedPatch {
    serde_json::from_value(v).unwrap()
}
fn ap(v: serde_json::Value) -> AccountPatch {
    serde_json::from_value(v).unwrap()
}
fn bal(id: i64, amount: i64) -> BalanceInput {
    BalanceInput { account_id: id, amount: Some(amount) }
}

#[test]
fn fixed_rules() {
    let m = FixedRule::parse("monthly:31").unwrap();
    assert_eq!(m.on_or_after("2026-02-10"), "2026-02-28");
    assert_eq!(m.after("2026-02-28"), "2026-03-31");
    assert_eq!(FixedRule::parse("monthly:15").unwrap().on_or_after("2026-10-15"), "2026-10-15");
    let y = FixedRule::parse("yearly:02-29").unwrap();
    assert_eq!(y.on_or_after("2026-10-02"), "2027-02-28");
    assert_eq!(y.after("2027-02-28"), "2028-02-29");
    assert_eq!(FixedRule::parse("yearly:12-01").unwrap().on_or_after("2026-12-02"), "2027-12-01");
    for bad in ["monthly:0", "monthly:32", "yearly:13-01", "yearly:02-30", "weekly:1", "monthly", ""] {
        assert!(FixedRule::parse(bad).is_err(), "{bad}");
    }
}

#[test]
fn accounts_and_currency_rules() {
    assert_eq!(serde_json::from_str::<Currency>("\"JPY\"").unwrap(), Currency::Jpy);
    assert_eq!(serde_json::to_string(&Currency::Jpy).unwrap(), "\"JPY\"");
    let c = memory_db();
    let sg = create_account(&c, ap(json!({"name": "DBS", "currency": "SGD"}))).unwrap();
    assert!(create_account(&c, ap(json!({"name": " DBS ", "currency": "CNY"}))).is_err());
    assert!(create_account(&c, ap(json!({"name": "x"}))).is_err()); // currency required
    let food = kind_id(&c, OUT_KINDS, "餐饮");
    // 分类 must match the flow; entries have no account
    assert!(create_entry(&c, ep(json!({"flow": "in", "amount": 1000, "currency": "SGD", "day": "2026-10-01", "kindId": food}))).is_err());
    assert!(create_entry(&c, ep(json!({"amount": 0, "currency": "SGD", "day": "2026-10-01"}))).is_err());
    assert!(serde_json::from_value::<EntryPatch>(json!({"accountId": sg.id})).is_err());
    let e = create_entry(&c, ep(json!({"amount": 1250, "currency": "SGD", "day": "2026-10-01", "kindId": food, "note": " 午饭 "}))).unwrap();
    assert_eq!((e.flow, e.note.as_deref(), e.end_day.as_deref()), (Flow::Out, Some("午饭"), None));
    // currency is free until the account has balances or holdings
    assert_eq!(update_account(&c, sg.id, ap(json!({"currency": "USD"}))).unwrap().currency, Currency::Usd);
    save_balances(&c, "2026-10-01", &[bal(sg.id, 100)], &[]).unwrap();
    assert!(update_account(&c, sg.id, ap(json!({"currency": "SGD"}))).unwrap_err().contains("不能改币种"));
    assert_eq!(update_account(&c, sg.id, ap(json!({"closed": true, "name": "DBS 储蓄"}))).unwrap().name, "DBS 储蓄");
    delete_account(&c, sg.id).unwrap();
    assert!(assets(&c).unwrap().balances.is_empty());
}

#[test]
fn day_totals_carry_balances_and_rates_forward() {
    let c = memory_db();
    let cn = create_account(&c, ap(json!({"name": "招行", "currency": "CNY"}))).unwrap().id;
    let sg = create_account(&c, ap(json!({"name": "DBS", "currency": "SGD"}))).unwrap().id;
    let usd = create_account(&c, ap(json!({"name": "嘉信", "currency": "USD", "kind": "broker"}))).unwrap().id;
    let sgd = |r: f64| RateInput { currency: Currency::Sgd, rate: Some(r) };
    save_balances(&c, "2026-09-03", &[bal(cn, 1_000_00), bal(sg, 200_00)], &[sgd(5.5)]).unwrap();
    save_balances(&c, "2026-09-10", &[bal(cn, 1_100_00)], &[]).unwrap(); // only one account that day
    save_balances(&c, "2026-09-20", &[bal(usd, 10_00)], &[]).unwrap(); // USD has no rate yet
    save_balances(&c, "2026-09-25", &[bal(sg, 300_00)], &[sgd(5.4), RateInput { currency: Currency::Usd, rate: Some(7.0) }]).unwrap();
    let t = assets(&c).unwrap().totals;
    let days: Vec<&str> = t.iter().map(|t| t.day.as_str()).collect();
    assert_eq!(days, ["2026-09-03", "2026-09-10", "2026-09-20", "2026-09-25"]); // only days with updates
    assert_eq!(t[0].total_cny, Some(1_000_00 + 1_100_00));
    assert_eq!(t[1].total_cny, Some(1_100_00 + 1_100_00)); // DBS and its rate carried forward
    assert_eq!((t[2].total_cny, t[2].missing.clone()), (None, vec![Currency::Usd]));
    assert_eq!(t[3].total_cny, Some(1_100_00 + 1_620_00 + 70_00));
    // a closed account stops counting after its last balance (09-20)
    update_account(&c, usd, ap(json!({"closed": true}))).unwrap();
    save_balances(&c, "2026-10-01", &[bal(cn, 900_00)], &[]).unwrap();
    let t = assets(&c).unwrap().totals;
    assert_eq!((t[2].total_cny, t[3].total_cny, t[4].total_cny), (None, Some(1_100_00 + 1_620_00), Some(900_00 + 1_620_00)));
    // clearing a balance; account shows its latest snapshot
    save_balances(&c, "2026-10-01", &[BalanceInput { account_id: cn, amount: None }], &[]).unwrap();
    assert_eq!(account(&c, cn).unwrap().last_day.as_deref(), Some("2026-09-10"));
    assert!(save_balances(&c, "2026-10", &[], &[]).is_err());
    assert!(save_balances(&c, "2026-10-02", &[], &[RateInput { currency: Currency::Usd, rate: Some(0.0) }]).is_err());
}

#[test]
fn fixed_posts_on_its_day() {
    let c = memory_db();
    let rent = kind_id(&c, OUT_KINDS, "住房");
    let f = create_fixed(&c, fp(json!({"name": "房租", "amount": 150000, "currency": "SGD", "kindId": rent, "rule": "monthly:1"})), "2026-10-02")
        .unwrap();
    assert_eq!(f.next_day, "2026-11-01"); // first day from today
    assert_eq!(post_due(&c, "2026-10-31").unwrap(), 0);
    assert_eq!(post_due(&c, "2026-12-05").unwrap(), 2); // 11-01 and 12-01, catching up
    let posted = entries_between(&c, "2026-12-01", "2026-12-31").unwrap();
    assert_eq!((posted[0].fixed_id, posted[0].note.as_deref(), posted[0].kind_id), (Some(f.id), Some("房租"), Some(rent)));
    assert_eq!(fixed(&c, f.id).unwrap().next_day, "2027-01-01");
    // a next day in the past posts right away; stopped ones don't post
    let phone = create_fixed(&c, fp(json!({"name": "话费", "amount": 3000, "currency": "CNY", "rule": "monthly:20", "nextDay": "2026-09-20"})), "2026-10-02")
        .unwrap();
    assert_eq!((phone.next_day.as_str(), entries_between(&c, "2026-09-01", "2026-09-30").unwrap().len()), ("2026-10-20", 1));
    update_fixed(&c, phone.id, fp(json!({"stopped": true})), "2026-10-02").unwrap();
    assert_eq!(post_due(&c, "2027-03-01").unwrap(), 3); // only 房租 (01-01 … 03-01)
    // changing the rule re-plans from today
    assert_eq!(update_fixed(&c, phone.id, fp(json!({"rule": "yearly:03-15"})), "2026-10-02").unwrap().next_day, "2027-03-15");
    assert!(create_fixed(&c, fp(json!({"name": "房租", "amount": 1, "currency": "SGD", "rule": "monthly:1"})), "2026-10-02").is_err());
    assert!(serde_json::from_value::<FixedPatch>(json!({"accountId": 1})).is_err());
    delete_fixed(&c, f.id).unwrap();
    assert_eq!(entries_between(&c, "2026-12-01", "2026-12-31").unwrap()[0].fixed_id, None);
}

#[test]
fn budgets_and_totals() {
    let c = memory_db();
    let food = kind_id(&c, OUT_KINDS, "餐饮");
    let pay = kind_id(&c, IN_KINDS, "津贴");
    save_budgets(&c, Currency::Sgd, &[BudgetInput { kind_id: food, amount: Some(60000) }]).unwrap();
    assert!(save_budgets(&c, Currency::Sgd, &[BudgetInput { kind_id: pay, amount: Some(1) }]).is_err());
    assert_eq!(budgets(&c).unwrap(), [Budget { kind_id: food, currency: Currency::Sgd, amount: 60000 }]);
    for p in [
        json!({"amount": 32000, "currency": "SGD", "day": "2026-10-04", "kindId": food}),
        json!({"amount": 8000, "currency": "SGD", "day": "2026-10-11", "kindId": food}),
        json!({"flow": "in", "amount": 200000, "currency": "SGD", "day": "2026-10-01", "kindId": pay}),
    ] {
        create_entry(&c, ep(p)).unwrap();
    }
    assert!(create_entry(&c, ep(json!({"amount": 1, "currency": "SGD", "day": "bad"}))).is_err());
    let t = totals(&c).unwrap();
    let food_total = t.iter().find(|x| x.kind_id == Some(food)).unwrap();
    assert_eq!((food_total.amount, food_total.count, food_total.month.as_str()), (40000, 2, "2026-10"));
    save_budgets(&c, Currency::Sgd, &[BudgetInput { kind_id: food, amount: None }]).unwrap();
    assert!(budgets(&c).unwrap().is_empty());
}

#[test]
fn periods_spread_over_their_days() {
    assert_eq!(spread(7000, "2026-09-28", "2026-10-04"), [("2026-09".to_string(), 3000), ("2026-10".to_string(), 4000)]);
    assert_eq!(spread(100, "2026-09-30", "2026-10-02"), [("2026-09".to_string(), 33), ("2026-10".to_string(), 67)]); // adds up
    assert_eq!(spread(100, "2026-12-31", "2027-02-01").iter().map(|x| x.1).sum::<i64>(), 100);
    assert_eq!(spread(5, "2026-10-03", "2026-10-03"), [("2026-10".to_string(), 5)]);

    let c = memory_db();
    let food = kind_id(&c, OUT_KINDS, "餐饮");
    let e = create_entry(&c, ep(json!({"amount": 7000, "currency": "SGD", "day": "2026-09-28", "endDay": "2026-10-04", "kindId": food}))).unwrap();
    assert_eq!(e.end_day.as_deref(), Some("2026-10-04"));
    // listed in both months, summed by share
    assert_eq!((entries_between(&c, "2026-09-01", "2026-09-30").unwrap().len(), entries_between(&c, "2026-10-01", "2026-10-31").unwrap().len(), entries_between(&c, "2026-11-01", "2026-11-30").unwrap().len()), (1, 1, 0));
    let t = totals(&c).unwrap();
    assert_eq!(t.iter().map(|x| (x.month.as_str(), x.amount)).collect::<Vec<_>>(), [("2026-09", 3000), ("2026-10", 4000)]);
    // end = start → a single day; end before start → error
    assert_eq!(update_entry(&c, e.id, ep(json!({"endDay": "2026-09-28"}))).unwrap().end_day, None);
    assert!(update_entry(&c, e.id, ep(json!({"endDay": "2026-09-01"}))).unwrap_err().contains("结束日期"));
}

#[test]
fn batch_edit_and_delete() {
    let c = memory_db();
    let food = kind_id(&c, OUT_KINDS, "餐饮");
    let fun = kind_id(&c, OUT_KINDS, "娱乐");
    let pay = kind_id(&c, IN_KINDS, "津贴");
    let a = create_entry(&c, ep(json!({"amount": 100, "currency": "SGD", "day": "2026-10-01", "kindId": food}))).unwrap().id;
    let b = create_entry(&c, ep(json!({"amount": 200, "currency": "SGD", "day": "2026-10-02"}))).unwrap().id;
    let i = create_entry(&c, ep(json!({"flow": "in", "amount": 300, "currency": "SGD", "day": "2026-10-03", "kindId": pay}))).unwrap().id;
    assert_eq!(update_entries(&c, &[a, b], ep(json!({"kindId": fun}))).unwrap(), 2);
    assert_eq!((entry(&c, a).unwrap().kind_id, entry(&c, b).unwrap().kind_id), (Some(fun), Some(fun)));
    // an out 分类 on an income: nothing changes
    assert!(update_entries(&c, &[a, i], ep(json!({"kindId": food}))).is_err());
    assert_eq!(entry(&c, a).unwrap().kind_id, Some(fun));
    update_entries(&c, &[a, i], ep(json!({"currency": "CNY"}))).unwrap();
    assert_eq!((entry(&c, a).unwrap().currency, entry(&c, i).unwrap().amount), (Currency::Cny, 300));
    assert!(delete_entries(&c, &[a, 999]).is_err()); // all or nothing
    assert_eq!(delete_entries(&c, &[a, b]).unwrap(), 2);
    assert_eq!(entries_between(&c, "2026-10-01", "2026-10-31").unwrap().len(), 1);
    assert!(update_entries(&c, &[], ep(json!({"currency": "CNY"}))).is_err());
}

#[test]
fn a_range_by_note_counts_only_what_it_shows() {
    let c = memory_db();
    for (amount, note) in [(100, "给妈妈 Netto 买菜"), (200, "妈妈话费"), (400, "午饭")] {
        create_entry(&c, ep(json!({"amount": amount, "currency": "CNY", "day": "2026-10-01", "note": note}))).unwrap();
    }
    create_entry(&c, ep(json!({"amount": 800, "currency": "CNY", "day": "2026-10-02"}))).unwrap();
    let by = |q: &str| range(&c, "2026-10-01", "2026-10-31", None, None, None, Some(q)).map(|r| (r.entries.len(), r.totals.iter().map(|t| t.amount).sum::<i64>())).unwrap();
    assert_eq!(by("妈妈"), (2, 300));
    assert_eq!(by("  netto 妈妈 "), (1, 100)); // every word, case ignored
    assert_eq!(by("晚饭"), (0, 0));
    assert_eq!(by(" "), (4, 1500));
}

#[test]
fn holdings_only_for_brokers() {
    let c = memory_db();
    let bank = create_account(&c, ap(json!({"name": "DBS", "currency": "SGD"}))).unwrap().id;
    let ib = create_account(&c, ap(json!({"name": "嘉信", "currency": "USD", "kind": "broker"}))).unwrap().id;
    let rows = vec![HoldingInput { name: "VOO".into(), quantity: 3.5, price: 512.5 }];
    assert!(save_holdings(&c, bank, "2026-10-07", &rows).is_err());
    save_holdings(&c, ib, "2026-10-07", &rows).unwrap();
    save_holdings(&c, ib, "2026-10-07", &rows).unwrap(); // replaces, not appends
    let h = holdings(&c).unwrap();
    assert_eq!((h.len(), h[0].value, h[0].day.as_str()), (1, 179375, "2026-10-07")); // 3.5 × 512.5
    for bad in [(0.0, 1.0), (1.0, -1.0), (f64::NAN, 1.0)] {
        assert!(save_holdings(&c, ib, "2026-10-08", &[HoldingInput { name: "x".into(), quantity: bad.0, price: bad.1 }]).is_err());
    }
    assert!(update_account(&c, ib, ap(json!({"kind": "bank"}))).is_err());
}

#[test]
fn records_roundtrip() {
    let c = memory_db();
    let rec: FinanceRecord = serde_json::from_value(json!({
        "accounts": [
            {"name": "日本账户", "currency": "JPY", "balances": [{"day": "2026-09-30", "amount": 120000}]},
            {"name": "招行", "currency": "CNY", "balances": [{"day": "2026-09-30", "amount": 100000}]},
            {"name": "嘉信", "kind": "broker", "currency": "USD", "balances": [{"day": "2026-09-30", "amount": 500000}],
             "holdings": [{"day": "2026-09-30", "name": "VOO", "quantity": 1.5, "price": 2666.67}]}
        ],
        "rates": [{"day": "2026-09-30", "currency": "USD", "rate": 7.1}, {"day": "2026-09-30", "currency": "JPY", "rate": 0.047}],
        "fixed": [{"name": "话费", "amount": 3000, "currency": "CNY", "category": "通讯", "rule": "monthly:20", "nextDay": "2026-10-20"}],
        "entries": [
            {"amount": 120000, "currency": "JPY", "day": "2026-09-21"},
            {"amount": 3000, "currency": "CNY", "day": "2026-09-20", "category": "通讯", "fixed": "话费", "note": "话费"},
            {"flow": "in", "amount": 200000, "currency": "CNY", "day": "2026-09-01", "category": "家里"},
            {"amount": 999, "currency": "SGD", "day": "2026-09-02", "endDay": "2026-09-08", "category": "新分类"}
        ],
        "budgets": [{"category": "餐饮", "currency": "CNY", "amount": 100000}]
    }))
    .unwrap();
    assert_eq!(replace_all(&c, &rec).unwrap(), 3 + 1 + 4 + 1);
    let out = export(&c).unwrap();
    let a = serde_json::to_value(&out).unwrap();
    let c2 = memory_db();
    replace_all(&c2, &out).unwrap();
    assert_eq!(a, serde_json::to_value(export(&c2).unwrap()).unwrap());
    assert_eq!(out.entries.iter().find(|e| e.day == "2026-09-20").unwrap().fixed.as_deref(), Some("话费"));
    assert_eq!(a["entries"][1]["endDay"], "2026-09-08");
    assert!(a["entries"][0].get("account").is_none());
    assert!(kinds::list(&c, OUT_KINDS).unwrap().iter().any(|k| k.name == "新分类")); // created on import
    assert_eq!(assets(&c).unwrap().totals[0].total_cny, Some(100000 + 3550000 + 5640));
    assert!(totals(&c).unwrap().iter().any(|t| t.currency == Currency::Jpy && t.amount == 120000));

    let bad = |v: serde_json::Value| validate_records(&serde_json::from_value(v).unwrap()).is_err();
    assert!(bad(json!({"accounts": [{"name": "a", "currency": "SGD", "holdings": [{"day": "2026-09-01", "name": "x", "quantity": 1, "price": 1}]}]})));
    assert!(bad(json!({"accounts": [{"name": "a", "kind": "broker", "currency": "SGD", "holdings": [{"day": "2026-09-01", "name": "x", "price": 1}]}]})));
    assert!(bad(json!({"fixed": [{"name": "f", "amount": 1, "currency": "CNY", "rule": "weekly:1", "nextDay": "2026-09-01"}]})));
    assert!(bad(json!({"entries": [{"amount": 1, "currency": "CNY", "day": "2026-09-01", "fixed": "无"}]})));
    assert!(bad(json!({"entries": [{"amount": 1, "currency": "CNY", "day": "2026-09-05", "endDay": "2026-09-01"}]})));
}

#[test]
fn reads_v7_records() {
    // monthly snapshots, holdings by value, entries / 固定支出 with an account
    let rec: FinanceRecord = serde_json::from_value(json!({
        "accounts": [
            {"name": "招行", "currency": "CNY", "balances": [{"month": "2026-02", "amount": 100000}]},
            {"name": "嘉信", "kind": "broker", "currency": "USD",
             "holdings": [{"month": "2026-09", "name": "VOO", "quantity": 4, "value": 200000}, {"month": "2026-09", "name": "现金", "value": 12345}]}
        ],
        "rates": [{"month": "2026-02", "currency": "USD", "rate": 7.1}],
        "fixed": [{"name": "话费", "amount": 3000, "currency": "CNY", "account": "招行", "rule": "monthly:20", "nextDay": "2026-10-20"}],
        "entries": [{"amount": 3000, "currency": "CNY", "day": "2026-09-20", "account": "招行", "fixed": "话费"}]
    }))
    .unwrap();
    let c = memory_db();
    replace_all(&c, &rec).unwrap();
    let a = assets(&c).unwrap();
    assert_eq!((a.balances[0].day.as_str(), a.rates[0].day.as_str()), ("2026-02-28", "2026-02-28"));
    let h = holdings(&c).unwrap();
    assert_eq!(h.iter().map(|h| (h.day.as_str(), h.quantity, h.price, h.value)).collect::<Vec<_>>(), [("2026-09-30", 4.0, 500.0, 200000), ("2026-09-30", 1.0, 123.45, 12345)]);
    assert_eq!(entries_between(&c, "2026-09-01", "2026-09-30").unwrap()[0].fixed_id, Some(fixed_list(&c).unwrap()[0].id));
}
