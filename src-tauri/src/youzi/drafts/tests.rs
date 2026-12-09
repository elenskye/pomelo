//! drafts.rs with the installed `engine` (`enginekit::carding_for_tests`: skipped, saying so, before agent-engine 1.2.0;
//! `ENGINE_BIN` points at a build to run them). Files in a temporary folder only; nothing opens Excel (mock mode, no
//! recalc, no excel_calc / excel_pages).

use super::*;
use crate::youzi::chat::begin_run;
use crate::youzi::skills::enginekit;
use crate::youzi::store::tests::memory_db;
use crate::youzi::work::EditItem;
use calamine::{Data, Reader as _};
use std::io::Write as _;

pub fn zipped(parts: &[(&str, &str)]) -> Vec<u8> {
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    for (name, text) in parts {
        w.start_file(*name, opts).unwrap();
        w.write_all(text.as_bytes()).unwrap();
    }
    w.finish().unwrap().into_inner()
}

/// A workbook shaped as Excel writes them: shared strings, styles (a date, a percent), a shared formula, a
/// merged title, a total, a second sheet and a defined name pointing at the first, a calc chain.
pub fn sample_xlsx() -> Vec<u8> {
    let sheet1 = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><dimension ref="A1:E6"/><sheetViews><sheetView workbookViewId="0"/></sheetViews><sheetFormatPr defaultRowHeight="15"/><cols><col min="1" max="1" width="12" customWidth="1"/></cols><sheetData><row r="1" spans="1:5" ht="20" customHeight="1"><c r="A1" s="1" t="s"><v>0</v></c><c r="B1" s="1"/></row><row r="2" spans="1:5"><c r="A2" t="s"><v>1</v></c><c r="B2" t="s"><v>2</v></c><c r="C2" t="s"><v>3</v></c><c r="D2" t="s"><v>4</v></c><c r="E2" t="s"><v>5</v></c></row><row r="3" spans="1:5"><c r="A3" t="s"><v>6</v></c><c r="B3"><v>3000</v></c><c r="C3" s="2"><v>46296</v></c><c r="D3"><f t="shared" ref="D3:D5" si="0">B3*2</f><v>6000</v></c><c r="E3" s="3"><v>0.125</v></c></row><row r="4" spans="1:5"><c r="A4" t="s"><v>7</v></c><c r="B4"><v>120.5</v></c><c r="C4" s="2"><v>46300</v></c><c r="D4"><f t="shared" si="0"/><v>241</v></c><c r="E4" t="s"><v>8</v></c></row><row r="5" spans="1:5"><c r="A5" t="s"><v>9</v></c><c r="B5"><v>80</v></c><c r="C5" s="2"><v>46301</v></c><c r="D5"><f t="shared" si="0"/><v>160</v></c></row><row r="6" spans="1:5"><c r="A6" t="s"><v>10</v></c><c r="B6"><f>SUM(B3:B5)</f><v>3200.5</v></c></row></sheetData><mergeCells count="1"><mergeCell ref="A1:B1"/></mergeCells><conditionalFormatting sqref="B3:B5"><cfRule type="expression" dxfId="0" priority="1"><formula>B3&gt;100</formula></cfRule></conditionalFormatting><pageMargins left="0.7" right="0.7" top="0.75" bottom="0.75" header="0.3" footer="0.3"/></worksheet>"#;
    let sheet2 = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1"><f>'预算 表'!B6*2</f><v>6401</v></c><c r="B1"><f>'预算 表'!B4</f><v>120.5</v></c><c r="C1"><v>7</v></c></row></sheetData></worksheet>"#;
    let strings = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="11" uniqueCount="11"><si><t>十月预算</t></si><si><t>项目</t></si><si><t>金额</t></si><si><t>日期</t></si><si><t>两倍</t></si><si><t>比例</t></si><si><t>房租</t></si><si><r><rPr><b/></rPr><t>水</t></r><r><t>电</t></r></si><si><t>007</t></si><si><t>网费</t></si><si><t>合计</t></si></sst>"#;
    let styles = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="yyyy&quot;年&quot;m&quot;月&quot;d&quot;日&quot;"/></numFmts><fonts count="1"><font><sz val="12"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"><alignment horizontal="center"/></xf><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="10" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/></cellXfs></styleSheet>"#;
    let workbook = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><bookViews><workbookView/></bookViews><sheets><sheet name="预算 表" sheetId="1" r:id="rId1"/><sheet name="引用" sheetId="2" r:id="rId2"/></sheets><definedNames><definedName name="合计格">'预算 表'!$B$6</definedName></definedNames><calcPr calcId="191029"/></workbook>"#;
    let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet2.xml"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId4" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/sharedStrings" Target="sharedStrings.xml"/><Relationship Id="rId5" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/calcChain" Target="calcChain.xml"/></Relationships>"#;
    let types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/><Override PartName="/xl/sharedStrings.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sharedStrings+xml"/><Override PartName="/xl/calcChain.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.calcChain+xml"/></Types>"#;
    let root = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;
    zipped(&[("[Content_Types].xml", types), ("_rels/.rels", root), ("xl/workbook.xml", workbook), ("xl/_rels/workbook.xml.rels", rels), ("xl/worksheets/sheet1.xml", sheet1), ("xl/worksheets/sheet2.xml", sheet2), ("xl/sharedStrings.xml", strings), ("xl/styles.xml", styles), ("xl/calcChain.xml", r#"<calcChain xmlns="x"><c r="B6" i="1"/></calcChain>"#)])
}

fn who() -> Who {
    ("Pomelo（测试）".into(), Some("off".into()))
}

struct Bench {
    c: Connection,
    cat: Catalog,
    dir: crate::db::tests::TempDir,
    run: i64,
    files: Vec<Editable>,
    draft: Draft,
}

/// A reply (its run), the question's workbook 「预算.xlsx」 (`bytes`, as `name`) it may change.
fn bench(tag: &str, name: &str, bytes: &[u8]) -> Option<Bench> {
    let cat = enginekit::carding_for_tests()?;
    let c = memory_db();
    let dir = crate::db::tests::temp_dir(&format!("drafts-{tag}"));
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    let b = begin_run(&c, None, "改一下表", "local:x", "X").unwrap();
    let files = vec![Editable { name: name.into(), path: path.display().to_string(), from: "附件".into() }];
    Some(Bench { c, cat, dir, run: b.run_id, files, draft: Draft::new(b.run_id) })
}

impl Bench {
    /// One write call as chat.rs runs it: the text for the model, whether the card changed.
    fn propose(&mut self, tool: &str, args: Value) -> Result<(String, bool), String> {
        let plan = plan(&self.c, &self.draft, &self.files, tool, &args)?;
        let mut allowed = vec![];
        self.draft.over(&mut allowed);
        match call(&self.cat, &plan, &allowed, who(), &|| false)? {
            Called::Done(out) => settle(&self.c, &mut self.draft, &plan, &allowed, &out),
            Called::Failed(e) => Err(e.message),
            Called::Quote { .. } => Err("quote".into()),
        }
    }

    fn card(&self) -> FileEdit {
        work::edit_of(&self.c, self.run).unwrap().expect("a card")
    }

    /// Writes the card with these items ticked (new workbook: saved in the bench's folder).
    fn write(&self, positions: &[i64]) -> Result<FileEdit, String> {
        let job = job(&self.c, self.run, positions)?.expect("an engine card");
        let made = replay(&self.cat, &job, who(), &|| false);
        let folder = self.dir.display().to_string();
        finish(&self.c, &job, made, Some((&folder, "")))
    }

    fn all(&self) -> Vec<i64> {
        self.card().items.iter().map(|i| i.position).collect()
    }

    fn original(&self) -> Vec<u8> {
        std::fs::read(&self.files[0].path).unwrap()
    }
}

fn sheet(bytes: &[u8], name: &str) -> (calamine::Range<Data>, calamine::Range<String>) {
    let mut wb = calamine::open_workbook_auto_from_rs(std::io::Cursor::new(bytes.to_vec())).unwrap();
    (wb.worksheet_range(name).unwrap(), wb.worksheet_formula(name).unwrap())
}

fn value(r: &calamine::Range<Data>, row: u32, col: u32) -> Data {
    r.get_value((row - 1, col - 1)).cloned().unwrap_or(Data::Empty)
}

fn formula(f: &calamine::Range<String>, row: u32, col: u32) -> String {
    f.get_value((row - 1, col - 1)).cloned().unwrap_or_default()
}

#[test]
fn a_cell_and_a_row_into_the_card_then_written() {
    let Some(mut b) = bench("one", "预算.xlsx", &sample_xlsx()) else { return };
    let before = b.original();
    let (text, carded) = b.propose("excel_edit", json!({ "file": "预算.xlsx", "changes": [{ "sheet": "预算 表", "cell": "B3", "value": "3200" }], "add_rows": [{ "sheet": "预算 表", "after": 5, "rows": [["电话", "50"]] }] })).unwrap();
    assert!(carded && text.contains("已放进确认卡片") && text.contains("「预算.xlsx」") && !text.contains(&b.files[0].path), "{text}");
    // nothing written yet
    assert_eq!(b.original(), before);
    let card = b.card();
    assert_eq!((card.kind.as_str(), card.state.as_str(), card.total), ("excel", "pending", 1));
    assert!(card.items.iter().all(|i| i.step == Some(1) && !i.locked), "{:?}", card.items);
    assert!(card.items.iter().any(|i| i.op.as_deref() == Some("changes") && i.at.as_deref() == Some("B3") && i.after == "3200"));
    let follow = card.items.iter().find(|i| i.follow).expect("the total's range follows the new row");
    assert_eq!(follow.op.as_deref(), Some("add_rows"));
    // the JSON the page gets: the old fields and the new ones
    let j = serde_json::to_value(&card).unwrap();
    assert!(j["items"][0]["step"] == 1 && j["items"][0]["position"].is_i64() && j["items"][0]["label"].is_string(), "{j}");
    // a read after it sees the card's version
    let mut allowed = vec![Allowed { id: "预算.xlsx".into(), path: PathBuf::from(&b.files[0].path), artifact: Some(1), kb: None }];
    b.draft.over(&mut allowed);
    assert_ne!(allowed[0].path, PathBuf::from(&b.files[0].path));
    assert_eq!(allowed[0].artifact, Some(1));
    let written = b.write(&b.all()).unwrap();
    assert_eq!(written.state, "written");
    let (v, f) = sheet(&b.original(), "预算 表");
    assert_eq!(value(&v, 3, 2), Data::Float(3200.0));
    assert_eq!(value(&v, 6, 1), Data::String("电话".into()));
    assert_eq!(formula(&f, 7, 2), "SUM(B3:B6)");
    // the draft folder goes with the reply
    let dir = b.draft.dir.clone();
    assert!(dir.is_dir());
    drop(b);
    assert!(!dir.exists());
}

#[test]
fn a_second_step_uses_the_first_steps_rows_and_only_the_last_can_be_unticked() {
    let Some(mut b) = bench("two", "预算.xlsx", &sample_xlsx()) else { return };
    b.propose("excel_edit", json!({ "file": "预算.xlsx", "add_rows": [{ "sheet": "预算 表", "after": 5, "rows": [["电话", "50"]] }] })).unwrap();
    // row 6 is the new one after step 1
    let (text, carded) = b.propose("excel_format", json!({ "file": "预算.xlsx", "cells": [{ "sheet": "预算 表", "range": "A6:B6", "bold": true }, { "sheet": "预算 表", "range": "A7:B7", "italic": true }] })).unwrap();
    assert!(carded, "{text}");
    let card = b.card();
    assert_eq!(card.total, 2);
    let first: Vec<i64> = card.items.iter().filter(|i| i.step == Some(1)).map(|i| i.position).collect();
    let second: Vec<&EditItem> = card.items.iter().filter(|i| i.step == Some(2)).collect();
    assert!(card.items.iter().filter(|i| i.step == Some(1)).all(|i| i.locked) && second.iter().all(|i| !i.locked));
    assert_eq!(second.len(), 2);
    // an earlier step's item can't be unticked
    let without_first: Vec<i64> = b.all().into_iter().filter(|p| *p != first[0]).collect();
    assert_eq!(b.write(&without_first).unwrap_err(), "只能取消最后一步的改动");
    // the last step's second item unticked
    let keep: Vec<i64> = b.all().into_iter().filter(|p| *p != second[1].position).collect();
    let written = b.write(&keep).unwrap();
    assert!(!written.items.iter().find(|i| i.position == second[1].position).unwrap().checked);
    let bytes = b.original();
    let styles = String::from_utf8_lossy(&unzip(&bytes, "xl/styles.xml")).to_string();
    let sheet1 = String::from_utf8_lossy(&unzip(&bytes, "xl/worksheets/sheet1.xml")).to_string();
    assert!(styles.contains("<b/>") || styles.contains("<b val=\"1\"/>"), "{styles}");
    assert!(!styles.contains("<i/>") && !styles.contains("<i val=\"1\"/>"), "{styles}");
    let (v, _) = sheet(&bytes, "预算 表");
    assert_eq!(value(&v, 6, 1), Data::String("电话".into()));
    assert!(sheet1.contains("r=\"A6\""));
}

fn unzip(bytes: &[u8], part: &str) -> Vec<u8> {
    use std::io::Read as _;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
    let mut f = z.by_name(part).unwrap();
    let mut out = vec![];
    f.read_to_end(&mut out).unwrap();
    out
}

#[test]
fn a_rejected_batch_never_reaches_the_card() {
    let Some(mut b) = bench("rejected", "预算.xlsx", &sample_xlsx()) else { return };
    let (text, carded) = b.propose("excel_edit", json!({ "file": "预算.xlsx", "changes": [{ "sheet": "没有这张表", "cell": "B3", "value": "1" }, { "sheet": "预算 表", "cell": "B4", "value": "2" }] })).unwrap();
    assert!(!carded && !text.contains("已放进确认卡片"), "{text}");
    assert!(work::edit_of(&b.c, b.run).unwrap().is_none());
    // a preview neither
    let (_, carded) = b.propose("excel_edit", json!({ "file": "预算.xlsx", "check_only": true, "changes": [{ "sheet": "预算 表", "cell": "B4", "value": "2" }] })).unwrap();
    assert!(!carded && work::edit_of(&b.c, b.run).unwrap().is_none());
    // only the question's files; one file per reply
    assert!(b.propose("excel_edit", json!({ "file": "别的.xlsx", "changes": [{ "cell": "B4", "value": "2" }] })).unwrap_err().contains("没有「别的.xlsx」"));
}

#[test]
fn deleting_several_rows_ticks_each() {
    let Some(mut b) = bench("delete", "预算.xlsx", &sample_xlsx()) else { return };
    b.propose("excel_edit", json!({ "file": "预算.xlsx", "delete_rows": [{ "sheet": "预算 表", "rows": [3, 4] }] })).unwrap();
    let card = b.card();
    let own: Vec<&EditItem> = card.items.iter().filter(|i| !i.follow).collect();
    assert_eq!(own.len(), 2);
    assert_eq!(own.iter().map(|i| i.index).collect::<Vec<_>>(), [Some(0), Some(1)]);
    // row 4 (水电) kept, row 3 deleted
    let keep: Vec<i64> = card.items.iter().filter(|i| !(i.index == Some(1) && i.op.as_deref() == Some("delete_rows"))).map(|i| i.position).collect();
    b.write(&keep).unwrap();
    let (v, _) = sheet(&b.original(), "预算 表");
    assert_eq!(value(&v, 3, 1), Data::String("水电".into()));
}

#[test]
fn a_row_into_a_sheet_with_a_chart() {
    // a workbook with a chart, made by the engine
    let Some(cat) = enginekit::carding_for_tests() else { return };
    let tmp = crate::db::tests::temp_dir("drafts-chart-src");
    let made = enginekit::call_with(&cat, CREATE, &json!({ "name": "图", "sheets": [{ "name": "数据", "rows": [["月", "额"], ["一月", "10"], ["二月", "20"]] }] }), &[], &Keys::default(), who(), false, &|| false).unwrap();
    let Called::Done(out) = made else { panic!("create") };
    let (_, bytes) = output(&out).unwrap();
    let base = tmp.join("图.xlsx");
    std::fs::write(&base, &bytes).unwrap();
    let all = [Allowed { id: "图.xlsx".into(), path: base.clone(), artifact: None, kb: None }];
    let charted = enginekit::call_with(&cat, "excel_chart", &json!({ "file": "图.xlsx", "add": [{ "sheet": "数据", "type": "column", "data": "A1:B3", "at": "D2" }] }), &all, &Keys::default(), who(), false, &|| false).unwrap();
    let Called::Done(out) = charted else { panic!("chart") };
    let (_, with_chart) = output(&out).expect("a chart added");
    let Some(mut b) = bench("chart", "图.xlsx", &with_chart) else { return };
    let (text, carded) = b.propose("excel_edit", json!({ "file": "图.xlsx", "add_rows": [{ "sheet": "数据", "after": 3, "rows": [["三月", "30"]] }] })).unwrap();
    assert!(carded, "{text}");
    b.write(&b.all()).unwrap();
    let out = b.original();
    let (v, _) = sheet(&out, "数据");
    assert_eq!(value(&v, 4, 1), Data::String("三月".into()));
    let z = zip::ZipArchive::new(std::io::Cursor::new(out.clone())).unwrap();
    assert!(z.file_names().any(|n| n.is_ok_and(|n| n.starts_with("xl/charts/chart"))), "the chart stays");
}

#[test]
fn a_csv_changes_one_cell_and_keeps_the_rest() {
    // UTF-8 with a BOM, CRLF, a quoted field
    let bom = |t: &str| [&[0xEF, 0xBB, 0xBF][..], t.as_bytes()].concat();
    let Some(mut b) = bench("csv", "账.csv", &bom("名字,金额\r\n\"房租, 押一付三\",3000\r\n水电,120\r\n")) else { return };
    let (text, carded) = b.propose("excel_edit", json!({ "file": "账.csv", "changes": [{ "cell": "B3", "value": "130" }] })).unwrap();
    assert!(carded, "{text}");
    b.write(&b.all()).unwrap();
    assert_eq!(String::from_utf8_lossy(&b.original()), String::from_utf8_lossy(&bom("名字,金额\r\n\"房租, 押一付三\",3000\r\n水电,130\r\n")));
}

#[test]
fn a_new_workbook_then_formatted_then_saved() {
    let Some(mut b) = bench("new", "预算.xlsx", &sample_xlsx()) else { return };
    let (text, carded) = b.propose(CREATE, json!({ "name": "十一月", "sheets": [{ "name": "支出", "rows": [["项目", "金额"], ["房租", "3000"]] }] })).unwrap();
    assert!(carded && text.contains("「十一月.xlsx」"), "{text}");
    // it is the file now; another file isn't
    assert!(b.propose("excel_edit", json!({ "file": "预算.xlsx", "changes": [{ "cell": "B3", "value": "1" }] })).unwrap_err().contains("一条回答只做一件"));
    let (text, carded) = b.propose("excel_format", json!({ "file": "十一月.xlsx", "cells": [{ "sheet": "支出", "range": "A1:B1", "bold": true }] })).unwrap();
    assert!(carded, "{text}");
    let card = b.card();
    assert_eq!(card.kind, "new-excel");
    assert!(card.items.iter().filter(|i| i.step == Some(1)).all(|i| i.locked));
    // the new sheet's rows show on the card
    assert_eq!(card.items[0].preview.as_deref(), Some("| 项目 | 金额 |\n| --- | --- |\n| 房租 | 3000 |"));
    // the create step can't be unticked
    let create: Vec<i64> = card.items.iter().filter(|i| i.step == Some(1)).map(|i| i.position).collect();
    let without: Vec<i64> = b.all().into_iter().filter(|p| !create.contains(p)).collect();
    assert!(b.write(&without).is_err());
    let saved = b.write(&b.all()).unwrap();
    assert!(saved.path.ends_with("十一月.xlsx") && saved.state == "written", "{saved:?}");
    let bytes = std::fs::read(&saved.path).unwrap();
    let (v, _) = sheet(&bytes, "支出");
    assert_eq!(value(&v, 2, 1), Data::String("房租".into()));
    assert!(String::from_utf8_lossy(&unzip(&bytes, "xl/styles.xml")).contains("<b"));
}

#[test]
fn a_file_changed_in_between_is_not_written() {
    let Some(mut b) = bench("changed", "预算.xlsx", &sample_xlsx()) else { return };
    b.propose("excel_edit", json!({ "file": "预算.xlsx", "changes": [{ "sheet": "预算 表", "cell": "B3", "value": "3200" }] })).unwrap();
    let mut changed = sample_xlsx();
    changed.push(0);
    std::fs::write(&b.files[0].path, &changed).unwrap();
    assert_eq!(b.write(&b.all()).unwrap_err(), "「预算.xlsx」在这之间被改过了，没写进去：让柚子重新改一次");
    assert_eq!(b.original(), changed);
}

#[test]
fn a_card_from_before_says_it_cant_be_written() {
    let c = memory_db();
    let run = begin_run(&c, None, "改表", "local:x", "X").unwrap().run_id;
    c.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total) VALUES (?1, '/nowhere/预算.xlsx', '预算.xlsx', 'excel', 'x', 1)", [run]).unwrap();
    c.execute("INSERT INTO file_edit_items (run_id, position, paragraph, label, before, after, payload) VALUES (?1, 0, 7, '表「预算」B3', '3000', '3200', '{\"Cell\":{}}')", [run]).unwrap();
    let card = work::edit_of(&c, run).unwrap().unwrap();
    assert_eq!(card.items[0].step, None);
    assert_eq!(job(&c, run, &[0]).unwrap().map(|j| j.run_id), None);
    assert!(work::write(&c, run, &[0]).unwrap_err().contains("旧的 Excel 卡片"));
    let new = begin_run(&c, None, "新表", "local:x", "X").unwrap().run_id;
    c.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total) VALUES (?1, '/tmp', '新.xlsx', 'new-excel', '', 0)", [new]).unwrap();
    c.execute("INSERT INTO file_edit_items (run_id, position, paragraph, before, after, payload) VALUES (?1, 0, 0, '', '预览', '[]')", [new]).unwrap();
    assert!(work::create_word(&c, new, "/tmp", "新").unwrap_err().contains("旧的 Excel 卡片"));
}

#[test]
fn mock_mode_never_borrows_excel() {
    let o = enginekit::Offer { real: false, cloud: true, writes: true, tables: true };
    for d in enginekit::offered(&[crate::youzi::skills::EXCEL], o) {
        let n = d["function"]["name"].as_str().unwrap();
        assert!(!enginekit::BORROWS.contains(&n), "{n}");
        assert!(d["function"]["parameters"]["properties"].get("recalc").is_none(), "{n}");
    }
    assert!(enginekit::adjust("excel_calc", json!({}), true, 4, false).is_err());
    assert!(enginekit::adjust("excel_pages", json!({}), true, 4, false).is_err());
    assert!(enginekit::adjust("excel_read", json!({ "recalc": true }), true, 4, false).unwrap().get("recalc").is_none());
    // a local model: no page images
    assert!(enginekit::adjust("excel_pages", json!({}), false, 4, true).is_err());
    assert_eq!(enginekit::adjust("excel_pages", json!({ "limit": 9 }), true, 2, true).unwrap()["limit"], 2);
}

#[test]
fn a_new_sheets_preview_is_its_first_rows() {
    assert_eq!(sheet_preview(&json!([])), None);
    assert_eq!(sheet_preview(&json!([["a|b", "c\nd"], ["1"]])).unwrap(), "| a\\|b | c d |\n| --- | --- |\n| 1 |  |");
    let many: Vec<Vec<String>> = (0..30).map(|i| (0..15).map(|j| format!("{i}-{j}")).collect()).collect();
    let md = sheet_preview(&json!(many)).unwrap();
    assert_eq!(md.lines().filter(|l| l.starts_with('|')).count(), PREVIEW_ROWS + 1);
    assert!(md.starts_with("| 0-0 | ") && md.lines().next().unwrap().ends_with("| 0-11 | … |") && md.ends_with("共 30 行"), "{md}");
}

/// 写入 / 保存 twice, or 取消 meanwhile (no engine needed: the card and the job made by hand).
#[test]
fn a_card_is_written_once_and_cancel_wins_during_the_replay() {
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("drafts-once");
    let path = dir.join("表.xlsx");
    std::fs::write(&path, b"before").unwrap();
    let card = |tag: &str| {
        let run = begin_run(&c, None, tag, "local:x", "X").unwrap().run_id;
        c.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total) VALUES (?1, ?2, '表.xlsx', 'excel', ?3, 1)", params![run, path.display().to_string(), crate::youzi::pdf::sha256_hex(b"before")]).unwrap();
        Job { run_id: run, name: "表.xlsx".into(), original: Some(path.clone()), sha256: crate::youzi::pdf::sha256_hex(b"before"), steps: vec![], kept: vec![] }
    };
    let state = |run: i64| work::edit_of(&c, run).unwrap().unwrap().state;

    // a second 写入 while the first replays: refused
    let job = card("一");
    let w = Writing::begin(job.run_id).unwrap();
    assert_eq!(Writing::begin(job.run_id).unwrap_err(), "正在写");
    // 取消 during the replay wins: nothing written
    assert_eq!(cancel(&c, job.run_id).unwrap().state, "cancelled");
    assert!(commit(&c, &w).is_err());
    drop(w);
    assert_eq!(std::fs::read(&path).unwrap(), b"before");
    assert!(Writing::begin(job.run_id).is_ok(), "free again once dropped");

    // past commit: 取消 refused until written; then a second time finds it done
    let job = card("二");
    let w = Writing::begin(job.run_id).unwrap();
    commit(&c, &w).unwrap();
    assert_eq!(cancel(&c, job.run_id).unwrap_err(), "正在写");
    let p = put(&job, b"after", None).unwrap();
    assert_eq!(done(&c, &job, p).unwrap().state, "written");
    drop(w);
    assert_eq!(std::fs::read(&path).unwrap(), b"after");
    assert!(finish(&c, &job, Ok(b"again".to_vec()), None).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"after");
    assert!(cancel(&c, job.run_id).is_err());
    assert_eq!(state(job.run_id), "written");

    // a new workbook saved once
    let mut job = card("三");
    job.original = None;
    let folder = dir.display().to_string();
    let saved = finish(&c, &job, Ok(b"new".to_vec()), Some((&folder, "新表"))).unwrap();
    assert_eq!(saved.state, "written");
    assert!(finish(&c, &job, Ok(b"new".to_vec()), Some((&folder, "新表"))).is_err());
    assert!(dir.join("新表.xlsx").exists() && !dir.join("新表 (2).xlsx").exists());
}
