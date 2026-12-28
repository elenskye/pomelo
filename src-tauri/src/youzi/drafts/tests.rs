//! drafts.rs with the installed `engine` (`ENGINE_BIN` can point at another build).
//! Files in a temporary folder only; nothing opens Excel or Word (mock
//! mode, no recalc, no excel_calc / excel_pages / word_pages / word_update). A bench's file is held for a click (mock
//! mode's rule, outside its folders) unless `direct`: the card's own tests; the direct ones (2.1.0 P6) at the end.

use super::*;
use crate::youzi::chat::begin_run;
use crate::youzi::skills::enginekit;
use crate::youzi::store::tests::memory_db;
use crate::youzi::work::EditItem;
use engine_excel::Value as Data;
use std::io::Write as _;

/// A tool that writes no file isn't planned; one Pomelo knows nothing of either.
#[test]
fn only_write_tools_are_planned() {
    let cat = Catalog::from_manifest(None, &enginekit::built_in_manifest()).unwrap();
    let dir = crate::db::tests::temp_dir("drafts-not-a-write");
    let path = dir.join("合同.pdf");
    std::fs::write(&path, crate::youzi::pdf::tests::sample_pdf(&["x"])).unwrap();
    let conn = memory_db();
    let run = begin_run(&conn, None, "读 PDF", "local:x", "X").unwrap();
    let draft = Draft::new(run.run_id);
    let files = [Editable { name: "合同.pdf".into(), path: path.display().to_string(), from: "附件".into() }];
    for tool in ["pdf_read", "没有这个"] {
        assert_eq!(plan(&conn, &draft, &files, tool, &json!({ "file": "合同.pdf" }), &Place::test(&dir), &cat).unwrap_err(), "这个工具不改文件");
    }
    // a PDF tool never takes a workbook
    let xlsx = [Editable { name: "预算.xlsx".into(), path: dir.join("预算.xlsx").display().to_string(), from: "附件".into() }];
    assert!(plan(&conn, &draft, &xlsx, "pdf_edit", &json!({ "file": "预算.xlsx" }), &Place::test(&dir), &cat).is_err());
    assert!(work::edit_of(&conn, run.run_id).unwrap().is_none());
}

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

pub(super) fn who() -> Who {
    enginekit::app_and_ledger(crate::youzi::Mode::Mock)
}

pub(super) struct Bench {
    pub(super) c: Connection,
    pub(super) cat: Catalog,
    pub(super) dir: crate::db::tests::TempDir,
    pub(super) run: i64,
    pub(super) files: Vec<Editable>,
    pub(super) draft: Draft,
    pub(super) place: Place,
}

/// A reply (its run), the question's workbook 「预算.xlsx」 (`bytes`, as `name`) it may change.
pub(super) fn bench(tag: &str, name: &str, bytes: &[u8]) -> Option<Bench> {
    let cat = enginekit::carding_for_tests()?;
    let c = memory_db();
    let dir = crate::db::tests::temp_dir(&format!("drafts-{tag}"));
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    let b = begin_run(&c, None, "改一下表", "local:x", "X").unwrap();
    let files = vec![Editable { name: name.into(), path: path.display().to_string(), from: "附件".into() }];
    let place = Place::test(&dir).only_in(&[&dir.join("elsewhere")]);
    Some(Bench { c, cat, dir, run: b.run_id, files, draft: Draft::new(b.run_id), place })
}

/// A bench whose file 柚子 writes itself.
pub(super) fn direct(tag: &str, name: &str, bytes: &[u8]) -> Option<Bench> {
    let mut b = bench(tag, name, bytes)?;
    b.place = Place::test(&b.dir);
    Some(b)
}

impl Bench {
    /// One write call as chat.rs runs it: the text for the model, whether the card changed.
    pub(super) fn propose(&mut self, tool: &str, args: Value) -> Result<(String, bool), String> {
        let plan = plan(&self.c, &self.draft, &self.files, tool, &args, &self.place, &self.cat)?;
        // the question's files (what a new file is made from), this reply's draft over them
        let mut allowed: Vec<Allowed> = self.files.iter().map(|f| Allowed { id: f.name.clone(), path: PathBuf::from(&f.path), artifact: None, kb: None }).collect();
        self.draft.over(&mut allowed);
        match call(&self.cat, &plan, &allowed, who(), &|| false)? {
            Called::Done(out) => settle(&self.c, &mut self.draft, &plan, &allowed, &out, &self.cat),
            Called::Failed(e) => Err(e.message),
            Called::Quote { .. } => Err("quote".into()),
        }
    }

    pub(super) fn card(&self) -> FileEdit {
        work::edit_of(&self.c, self.run).unwrap().expect("a card")
    }

    /// Writes the card with these items ticked (new workbook: saved in the bench's folder).
    pub(super) fn write(&self, positions: &[i64]) -> Result<FileEdit, String> {
        let job = job(&self.c, self.run, positions)?.expect("an engine card");
        let made = replay(&self.cat, &job, who(), &|| false);
        let folder = self.dir.display().to_string();
        finish(&self.c, &self.place, &job, made, Some(&folder))
    }

    /// The reply's end.
    pub(super) fn land(&self) -> Option<FileEdit> {
        land(&self.c, &self.place, &self.draft).unwrap()
    }

    pub(super) fn undo(&self, force: bool) -> Result<fileundo::Undone, String> {
        let u = fileundo::undoable(&self.c, self.run)?;
        let done = self.place.undo(&u, force)?;
        if done == fileundo::Undone::Done {
            fileundo::undone(&self.c, self.run)?;
        }
        Ok(done)
    }

    pub(super) fn all(&self) -> Vec<i64> {
        self.card().items.iter().map(|i| i.position).collect()
    }

    pub(super) fn original(&self) -> Vec<u8> {
        std::fs::read(&self.files[0].path).unwrap()
    }
}

/// A sheet read back by engine-excel: (its values, its formulas) — the same sheet twice, as `value` and `formula` read it.
pub(super) fn sheet(bytes: &[u8], name: &str) -> (engine_excel::Sheet, engine_excel::Sheet) {
    let s = engine_excel::Book::open(bytes, &engine_excel::Open::new("x.xlsx")).unwrap().sheet(name).unwrap();
    (s.clone(), s)
}

pub(super) fn value(s: &engine_excel::Sheet, row: u32, col: u32) -> Data {
    s.cell(col, row).map_or(Data::Empty, |c| c.value.clone())
}

fn formula(s: &engine_excel::Sheet, row: u32, col: u32) -> String {
    s.cell(col, row).and_then(|c| c.formula.clone()).unwrap_or_default()
}

#[test]
fn a_cell_and_a_row_into_the_card_then_written() {
    let Some(mut b) = bench("one", "预算.xlsx", &sample_xlsx()) else { return };
    let before = b.original();
    let (text, carded) = b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "set_cell", "sheet": "预算 表", "cell": "B3", "value": "3200" }, { "action": "add_rows", "sheet": "预算 表", "after_row": 5, "data": [["电话", "50"]] }] })).unwrap();
    assert!(carded && text.contains("放进确认卡片") && text.contains("「预算.xlsx」") && !text.contains(&b.files[0].path), "{text}");
    // nothing written yet
    assert_eq!(b.original(), before);
    let card = b.card();
    assert_eq!((card.kind.as_str(), card.state.as_str(), card.total), ("excel", "pending", 1));
    assert!(card.items.iter().all(|i| i.step == Some(1) && !i.locked), "{:?}", card.items);
    assert!(card.items.iter().any(|i| i.op.as_deref() == Some("set_cell") && i.at.as_deref() == Some("B3") && i.after == "3200"));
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
    assert_eq!(value(&v, 3, 2), Data::Number(3200.0));
    assert_eq!(value(&v, 6, 1), Data::Text("电话".into()));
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
    b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "add_rows", "sheet": "预算 表", "after_row": 5, "data": [["电话", "50"]] }] })).unwrap();
    // row 6 is the new one after step 1
    let (text, carded) = b.propose("excel_format", json!({ "file": "预算.xlsx", "ops": [{ "action": "format_cells", "sheet": "预算 表", "range": "A6:B6", "bold": true }, { "action": "format_cells", "sheet": "预算 表", "range": "A7:B7", "italic": true }] })).unwrap();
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
    assert_eq!(value(&v, 6, 1), Data::Text("电话".into()));
    assert!(sheet1.contains("r=\"A6\""));
}

pub(super) fn unzip(bytes: &[u8], part: &str) -> Vec<u8> {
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
    let (text, carded) = b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "set_cell", "sheet": "没有这张表", "cell": "B3", "value": "1" }, { "action": "set_cell", "sheet": "预算 表", "cell": "B4", "value": "2" }] })).unwrap();
    assert!(!carded && !text.contains("放进确认卡片"), "{text}");
    assert!(work::edit_of(&b.c, b.run).unwrap().is_none());
    // a preview neither
    let (_, carded) = b.propose("excel_edit", json!({ "file": "预算.xlsx", "check_only": true, "ops": [{ "action": "set_cell", "sheet": "预算 表", "cell": "B4", "value": "2" }] })).unwrap();
    assert!(!carded && work::edit_of(&b.c, b.run).unwrap().is_none());
    // only the question's files; one file per reply
    assert!(b.propose("excel_edit", json!({ "file": "别的.xlsx", "ops": [{ "action": "set_cell", "cell": "B4", "value": "2" }] })).unwrap_err().contains("没有「别的.xlsx」"));
}

#[test]
fn deleting_several_rows_ticks_each() {
    let Some(mut b) = bench("delete", "预算.xlsx", &sample_xlsx()) else { return };
    b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "delete_rows", "sheet": "预算 表", "row_numbers": [3, 4] }] })).unwrap();
    let card = b.card();
    let own: Vec<&EditItem> = card.items.iter().filter(|i| !i.follow).collect();
    assert_eq!(own.len(), 2);
    assert_eq!(own.iter().map(|i| i.index).collect::<Vec<_>>(), [Some(0), Some(1)]);
    // row 4 (水电) kept, row 3 deleted
    let keep: Vec<i64> = card.items.iter().filter(|i| !(i.index == Some(1) && i.op.as_deref() == Some("delete_rows"))).map(|i| i.position).collect();
    b.write(&keep).unwrap();
    let (v, _) = sheet(&b.original(), "预算 表");
    assert_eq!(value(&v, 3, 1), Data::Text("水电".into()));
}

#[test]
fn a_row_into_a_sheet_with_a_chart() {
    // a workbook with a chart, made by the engine
    let Some(cat) = enginekit::carding_for_tests() else { return };
    let tmp = crate::db::tests::temp_dir("drafts-chart-src");
    let made = enginekit::call_with(&cat, CREATE, &json!({ "name": "图", "sheets": [{ "name": "数据", "rows": [["月", "额"], ["一月", "10"], ["二月", "20"]] }] }), &[], &Keys::default(), who(), false, &|| false).unwrap();
    let Called::Done(out) = made else { panic!("create") };
    let base = tmp.join("图.xlsx");
    std::fs::copy(output(&out).unwrap().1, &base).unwrap();
    let all = [Allowed { id: "图.xlsx".into(), path: base.clone(), artifact: None, kb: None }];
    let charted = enginekit::call_with(&cat, "excel_chart", &json!({ "file": "图.xlsx", "edits": [{ "action": "add", "sheet": "数据", "at": "D2", "chart": { "type": "column", "data": "A1:B3" } }] }), &all, &Keys::default(), who(), false, &|| false).unwrap();
    let Called::Done(out) = charted else { panic!("chart") };
    let with_chart = std::fs::read(output(&out).expect("a chart added").1).unwrap();
    let Some(mut b) = bench("chart", "图.xlsx", &with_chart) else { return };
    let (text, carded) = b.propose("excel_edit", json!({ "file": "图.xlsx", "ops": [{ "action": "add_rows", "sheet": "数据", "after_row": 3, "data": [["三月", "30"]] }] })).unwrap();
    assert!(carded, "{text}");
    b.write(&b.all()).unwrap();
    let out = b.original();
    let (v, _) = sheet(&out, "数据");
    assert_eq!(value(&v, 4, 1), Data::Text("三月".into()));
    let z = zip::ZipArchive::new(std::io::Cursor::new(out.clone())).unwrap();
    assert!(z.file_names().any(|n| n.is_ok_and(|n| n.starts_with("xl/charts/chart"))), "the chart stays");
}

#[test]
fn a_csv_changes_one_cell_and_keeps_the_rest() {
    // UTF-8 with a BOM, CRLF, a quoted field
    let bom = |t: &str| [&[0xEF, 0xBB, 0xBF][..], t.as_bytes()].concat();
    let Some(mut b) = bench("csv", "账.csv", &bom("名字,金额\r\n\"房租, 押一付三\",3000\r\n水电,120\r\n")) else { return };
    let (text, carded) = b.propose("excel_edit", json!({ "file": "账.csv", "ops": [{ "action": "set_cell", "cell": "B3", "value": "130" }] })).unwrap();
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
    assert!(b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "set_cell", "cell": "B3", "value": "1" }] })).unwrap_err().contains("一条回答只做一件"));
    let (text, carded) = b.propose("excel_format", json!({ "file": "十一月.xlsx", "ops": [{ "action": "format_cells", "sheet": "支出", "range": "A1:B1", "bold": true }] })).unwrap();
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
    assert_eq!(value(&v, 2, 1), Data::Text("房租".into()));
    assert!(String::from_utf8_lossy(&unzip(&bytes, "xl/styles.xml")).contains("<b"));
}

#[test]
fn a_file_changed_in_between_is_not_written() {
    let Some(mut b) = bench("changed", "预算.xlsx", &sample_xlsx()) else { return };
    b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "set_cell", "sheet": "预算 表", "cell": "B3", "value": "3200" }] })).unwrap();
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
    let place = Place::test(&crate::db::tests::temp_dir("drafts-old"));
    assert!(work::write(&c, run).unwrap_err().contains("旧的卡片"));
    let _ = &place;
    let new = begin_run(&c, None, "新表", "local:x", "X").unwrap().run_id;
    c.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total) VALUES (?1, '/tmp', '新.xlsx', 'new-excel', '', 0)", [new]).unwrap();
    c.execute("INSERT INTO file_edit_items (run_id, position, paragraph, before, after, payload) VALUES (?1, 0, 0, '', '预览', '[]')", [new]).unwrap();
    assert!(work::create_old(&c, new).unwrap_err().contains("旧的卡片"));
    // Pomelo's own Word 工具箱's: a document's changes, a new document
    let doc = begin_run(&c, None, "改 Word", "local:x", "X").unwrap().run_id;
    c.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total) VALUES (?1, '/nowhere/简历.docx', '简历.docx', 'word', 'x', 1)", [doc]).unwrap();
    c.execute("INSERT INTO file_edit_items (run_id, position, paragraph, before, after) VALUES (?1, 0, 2, '旧的', '新的')", [doc]).unwrap();
    assert_eq!(job(&c, doc, &[0]).unwrap().map(|j| j.run_id), None);
    assert!(work::write(&c, doc).unwrap_err().contains("旧的卡片"));
    let new_doc = begin_run(&c, None, "新 Word", "local:x", "X").unwrap().run_id;
    c.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total) VALUES (?1, '/tmp', '新.docx', 'new-word', '', 0)", [new_doc]).unwrap();
    c.execute("INSERT INTO file_edit_items (run_id, position, paragraph, before, after) VALUES (?1, 0, 0, '', '# 新')", [new_doc]).unwrap();
    assert_eq!(work::edit_of(&c, new_doc).unwrap().unwrap().items[0].after, "# 新");
    assert!(work::create_old(&c, new_doc).unwrap_err().contains("旧的卡片"));
}

#[test]
fn mock_mode_never_borrows_excel() {
    let o = enginekit::Offer { real: false, cloud: true, writes: true, tables: true, docs: true, slides: false, images: false, audio: false, subtitles: false };
    for d in enginekit::offered(&[crate::youzi::skills::EXCEL, crate::youzi::skills::WORD], o) {
        let n = d["function"]["name"].as_str().unwrap();
        assert!(!enginekit::BORROWS.contains(&n), "{n}");
        assert!(d["function"]["parameters"]["properties"].get("recalc").is_none(), "{n}");
    }
    assert!(enginekit::adjust("excel_calc", json!({}), true, 4, false).is_err());
    assert!(enginekit::adjust("excel_pages", json!({}), true, 4, false).is_err());
    assert!(enginekit::adjust("excel_read", json!({ "recalc": true }), true, 4, false).unwrap().get("recalc").is_none());
    // a model that can't see images: no page images
    assert!(enginekit::adjust("excel_pages", json!({}), false, 4, true).is_err());
    assert_eq!(enginekit::adjust("excel_pages", json!({ "limit": 9 }), true, 2, true).unwrap()["limit"], 2);
    // Word's: never in mock mode; page images a cloud model's only
    for n in ["word_pages", "word_update"] {
        assert!(enginekit::adjust(n, json!({}), true, 4, false).unwrap_err().contains("借不了这台 Mac 的 Word"));
    }
    assert!(enginekit::adjust("word_pages", json!({}), false, 4, true).is_err());
    assert!(enginekit::adjust("word_pages", json!({}), true, 0, true).is_err());
    assert!(enginekit::adjust("word_pages", json!({}), true, 2, true).is_ok());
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
    let place = Place::test(&dir);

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
    let p = put(&place, &job, &made(b"after"), None).unwrap();
    assert_eq!(done(&c, &job, &p).unwrap().state, "written");
    drop(w);
    assert_eq!(std::fs::read(&path).unwrap(), b"after");
    assert!(finish(&c, &place, &job, Ok(made(b"again")), None).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"after");
    assert!(cancel(&c, job.run_id).is_err());
    assert_eq!(state(job.run_id), "written");

    // a new workbook saved once
    let mut job = card("三");
    job.original = None;
    let folder = dir.display().to_string();
    job.name = "新表.xlsx".into();
    let saved = finish(&c, &place, &job, Ok(made(b"new")), Some(&folder)).unwrap();
    assert_eq!(saved.state, "written");
    assert!(finish(&c, &place, &job, Ok(made(b"new")), Some(&folder)).is_err());
    assert!(dir.join("新表.xlsx").exists() && !dir.join("新表 (2).xlsx").exists());
}

/// Another program writes into a new file as soon as it is there: 撤销 compares with what 柚子 made, so it sees the change
/// and asks, instead of taking the other's work to the Trash. Never over a file; nothing else is left in the folder.
#[test]
fn a_new_files_undo_is_measured_from_what_was_made() {
    let dir = crate::db::tests::temp_dir("drafts-meddled");
    let (place, folder) = (Place::test(&dir), dir.join("文档"));
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("新表.csv"), "别人的").unwrap();
    let path = folder.join("新表 (2).csv");
    let Put::New(at, after) = save_new(&place, 1, folder.to_str().unwrap(), "新表.csv", &made(b"a,b\n").path, &[0]).unwrap() else { panic!("a new file") };
    std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all("别人写的".as_bytes()).unwrap();
    assert_eq!((Path::new(&at), after.as_str()), (path.as_path(), crate::youzi::pdf::sha256_hex(b"a,b\n").as_str()));
    let u = fileundo::Undoable { run_id: 1, path: at, name: "新表.csv".into(), new: true, after, snapshot: None };
    assert_eq!(place.undo(&u, false).unwrap(), fileundo::Undone::Changed);
    assert!(std::fs::read_to_string(&path).unwrap().ends_with("别人写的"));
    assert_eq!((std::fs::read_dir(&folder).unwrap().count(), std::fs::read_to_string(folder.join("新表.csv")).unwrap().as_str()), (2, "别人的"));
    said(1);
    // a folder that can't be written in: nothing noted, nothing left
    assert!(save_new(&place, 2, dir.join("没有").to_str().unwrap(), "新表.csv", &made(b"a").path, &[0]).is_err());
    assert!(!place.undo.join("2").exists() && unsaid(2).is_none());
}

/// Pomelo quitting in the middle of writing: what was half made goes, and the card waits as before.
#[test]
fn a_file_only_half_written_when_quitting_is_not_taken_for_written() {
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("drafts-half");
    let place = Place::test(&dir);
    let (path, staged, original) = (dir.join("新表.xlsx"), dir.join(".pomelo-1-1"), dir.join("表.xlsx"));
    let sha = crate::youzi::pdf::sha256_hex(b"made");
    let state = |run: i64| work::edit_of(&c, run).unwrap().unwrap().state;
    let new = Note { sha256: sha.clone(), kept: vec![0], staged: Some(staged.clone()), ..Default::default() };
    // while it is made; while it gets its name; its name taken by a file of someone's just then
    for (note, there) in [(new.clone(), None), (Note { path: path.display().to_string(), ..new.clone() }, Some("")), (Note { path: path.display().to_string(), ..new }, Some("别人的"))] {
        let job = waiting(&c, "新表.xlsx", &dir, None);
        std::fs::write(&staged, b"ma").unwrap();
        there.map(|t| std::fs::write(&path, t).unwrap());
        note.keep(&Note::at(&place.undo, job.run_id)).unwrap();
        recover(&c, &place.undo);
        assert_eq!((state(job.run_id).as_str(), staged.exists(), path.exists()), ("pending", false, there == Some("别人的")));
        assert!(!place.undo.join(job.run_id.to_string()).exists());
    }
    // a file about to be changed: as it was, or changed by another program, it isn't 柚子's
    for now in ["before", "别人改的"] {
        std::fs::write(&original, b"before").unwrap();
        let job = waiting(&c, "表.xlsx", &dir, Some(&original));
        Note { path: original.display().to_string(), sha256: sha.clone(), kept: vec![0], copy: Some("x".into()), ..Default::default() }.keep(&Note::at(&place.undo, job.run_id)).unwrap();
        std::fs::write(&original, now).unwrap();
        recover(&c, &place.undo);
        assert_eq!((state(job.run_id).as_str(), std::fs::read_to_string(&original).unwrap().as_str()), ("pending", now));
    }
    // written, its note not marked yet
    std::fs::write(&original, b"before").unwrap();
    let job = waiting(&c, "表.xlsx", &dir, Some(&original));
    Note { path: original.display().to_string(), sha256: sha, kept: vec![0], copy: Some("x".into()), ..Default::default() }.keep(&Note::at(&place.undo, job.run_id)).unwrap();
    std::fs::write(&original, b"made").unwrap();
    recover(&c, &place.undo);
    assert_eq!(state(job.run_id), "written");
}

/// A replay's result with these bytes, in a folder of its own (tests run side by side and each drops its folder).
fn made(bytes: &[u8]) -> Made {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let scratch = Scratch(crate::db::tests::temp_dir(&format!("drafts-made-{n}")).to_path_buf());
    std::fs::create_dir_all(&scratch.0).unwrap();
    std::fs::write(scratch.0.join("made"), bytes).unwrap();
    Made { path: scratch.0.join("made"), _dir: scratch }
}

/// A waiting card of one item for `original`, or for a new file `name` in `folder`.
fn waiting(c: &Connection, name: &str, folder: &Path, original: Option<&Path>) -> Job {
    let run = begin_run(c, None, "做", "local:x", "X").unwrap().run_id;
    let (path, sha) = original.map_or((folder.display().to_string(), String::new()), |o| (o.display().to_string(), crate::youzi::pdf::sha256_hex(&std::fs::read(o).unwrap())));
    c.execute("INSERT INTO file_edits (run_id, path, name, kind, sha256, total) VALUES (?1, ?2, ?3, ?4, ?5, 1)", params![run, path, name, kind_of(name, original.is_none()), sha]).unwrap();
    c.execute("INSERT INTO file_edit_items (run_id, position, paragraph, before, after, step) VALUES (?1, 0, 1, '', '新', 1)", [run]).unwrap();
    Job { run_id: run, name: name.into(), original: original.map(Path::to_path_buf), sha256: sha, steps: vec![], kept: vec![0] }
}

/// The same, and then Pomelo quits: the next run finds what was written and puts it on the card; no second file, 撤销
/// works, and sees what another program did to it since.
#[test]
fn a_file_written_whose_card_wasnt_told_before_quitting_is_told_at_the_next_start() {
    let dir = crate::db::tests::temp_dir("drafts-quit");
    let place = Place::test(&dir);
    let folder = dir.join("文档");
    std::fs::create_dir_all(&folder).unwrap();
    let open = || crate::AppState::init(crate::paths::DataPaths::new(dir.join("data")), &dir, crate::youzi::Mode::Mock);
    let files = || std::fs::read_dir(&folder).unwrap().flatten().count();
    let original = folder.join("表.xlsx");
    for (new, after) in [(true, ""), (true, "changed"), (true, "gone"), (false, ""), (false, "changed")] {
        if !new {
            std::fs::write(&original, b"before").unwrap();
        }
        let st = open();
        let job = st.youzi.with_db(|c| {
            let job = waiting(c, if new { "新表.xlsx" } else { "表.xlsx" }, &folder, (!new).then_some(original.as_path()));
            c.execute_batch("CREATE TEMP TRIGGER full BEFORE UPDATE ON file_edits BEGIN SELECT RAISE(ABORT, '满了'); END").map_err(err)?;
            assert_eq!(finish(c, &place, &job, Ok(made(b"made")), new.then_some(folder.to_str().unwrap())).unwrap().state, "written");
            Ok(job)
        }).unwrap();
        let path = if new { folder.join("新表.xlsx") } else { original.clone() };
        drop(st);
        unsaid_now().as_mut().unwrap().remove(&key(job.run_id));
        match after {
            "changed" => std::fs::write(&path, b"made, and more").unwrap(),
            "gone" => std::fs::remove_file(&path).unwrap(),
            _ => {}
        }
        let st = open();
        st.youzi.with_db(|c| {
            let state = |c: &Connection| c.query_row("SELECT state FROM file_edits WHERE run_id = ?1", [job.run_id], |r| r.get::<_, String>(0)).unwrap();
            if after == "gone" {
                assert_eq!(state(c), "pending");
                assert_eq!(finish(c, &place, &job, Ok(made(b"made")), folder.to_str()).unwrap().state, "written");
            } else {
                assert_eq!(state(c), "written", "{new} {after}");
                let e = work::edit_of(c, job.run_id)?.unwrap();
                assert!(e.items[0].checked && e.undoable && Path::new(&e.path) == path, "{e:?}");
            }
            assert_eq!(files(), 1);
            let u = fileundo::undoable(c, job.run_id)?;
            assert_eq!(place.undo(&u, false).unwrap(), if after == "changed" { fileundo::Undone::Changed } else { fileundo::Undone::Done });
            place.undo(&u, true).ok();
            assert!(!place.undo.join(job.run_id.to_string()).join(NOTE).exists());
            Ok(())
        }).unwrap();
        if new {
            assert_eq!(files(), 0);
        } else {
            assert_eq!(std::fs::read(&original).unwrap(), b"before");
            std::fs::remove_file(&original).unwrap();
        }
    }
}

/// The file is written and youzi.db can't take it (the disk full…): the card says written, a second click or 取消
/// writes nothing again, and 撤销 works once it can.
#[test]
fn a_file_written_whose_card_couldnt_be_updated_is_not_written_twice() {
    let c = memory_db();
    let dir = crate::db::tests::temp_dir("drafts-unsaid");
    let place = Place::test(&dir);
    let folder = dir.display().to_string();
    let original = dir.join("表.xlsx");
    std::fs::write(&original, b"before").unwrap();
    let card = |name: &str, new: bool| waiting(&c, name, &dir, (!new).then_some(original.as_path()));
    let full = |on: bool| c.execute_batch(if on { "CREATE TEMP TRIGGER full BEFORE UPDATE ON file_edits BEGIN SELECT RAISE(ABORT, '满了'); END" } else { "DROP TRIGGER full" }).unwrap();
    let state = |run: i64| c.query_row("SELECT state FROM file_edits WHERE run_id = ?1", [run], |r| r.get::<_, String>(0)).unwrap();
    let files = || std::fs::read_dir(&dir).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().starts_with("新表")).count();

    // a new file
    let job = card("新表.xlsx", true);
    full(true);
    let saved = finish(&c, &place, &job, Ok(made(b"new")), Some(&folder)).unwrap();
    assert!(saved.state == "written" && saved.error.is_none() && saved.undoable && saved.items[0].checked, "{saved:?}");
    assert_eq!((Path::new(&saved.path), state(job.run_id).as_str()), (dir.join("新表.xlsx").as_path(), "pending"));
    assert!(work::in_history(Some(&saved)).contains("已存好"));
    // again while it still can't, then when it can: the one file
    assert_eq!(finish(&c, &place, &job, Ok(made(b"new")), Some(&folder)).unwrap().state, "written");
    full(false);
    assert_eq!(finish(&c, &place, &job, Ok(made(b"new")), Some(&folder)).unwrap().path, saved.path);
    assert_eq!((state(job.run_id).as_str(), files()), ("written", 1));
    assert_eq!(place.undo(&fileundo::undoable(&c, job.run_id).unwrap(), false).unwrap(), fileundo::Undone::Done);
    assert_eq!(files(), 0);

    // 撤销 and 取消 come before any second click
    for click in ["undo", "cancel"] {
        let job = card("新表.xlsx", true);
        full(true);
        finish(&c, &place, &job, Ok(made(b"new")), Some(&folder)).unwrap();
        full(false);
        if click == "cancel" {
            assert_eq!(cancel(&c, job.run_id).unwrap().state, "written");
        }
        assert_eq!(place.undo(&fileundo::undoable(&c, job.run_id).unwrap(), false).unwrap(), fileundo::Undone::Done);
        assert_eq!(files(), 0);
    }

    // gone from the disk meanwhile: it can be saved again
    let job = card("新表.xlsx", true);
    full(true);
    finish(&c, &place, &job, Ok(made(b"new")), Some(&folder)).unwrap();
    full(false);
    std::fs::remove_file(dir.join("新表.xlsx")).unwrap();
    assert_eq!(work::edit_of(&c, job.run_id).unwrap().unwrap().state, "pending");
    assert_eq!(finish(&c, &place, &job, Ok(made(b"new")), Some(&folder)).unwrap().state, "written");
    assert_eq!(files(), 1);

    // a changed file: its copy from before goes with it
    let job = card("表.xlsx", false);
    full(true);
    assert_eq!(finish(&c, &place, &job, Ok(made(b"after")), None).unwrap().state, "written");
    full(false);
    assert_eq!(place.undo(&fileundo::undoable(&c, job.run_id).unwrap(), false).unwrap(), fileundo::Undone::Done);
    assert_eq!(std::fs::read(&original).unwrap(), b"before");
}

/// The same at a reply's end.
#[test]
fn a_landing_the_card_couldnt_take_still_reads_as_written() {
    let Some(mut b) = direct("unsaid-landing", "预算.xlsx", &sample_xlsx()) else { return };
    std::fs::create_dir_all(&b.place.desktop).unwrap();
    b.propose(CREATE, json!({ "name": "十一月", "sheets": [{ "name": "支出", "rows": [["项目", "金额"], ["房租", "3000"]] }] })).unwrap();
    b.c.execute_batch("CREATE TEMP TRIGGER full BEFORE UPDATE ON file_edits BEGIN SELECT RAISE(ABORT, '满了'); END").unwrap();
    let saved = b.land().unwrap();
    assert!(saved.state == "written" && Path::new(&saved.path) == b.place.desktop.join("十一月.xlsx"), "{saved:?}");
    b.c.execute_batch("DROP TRIGGER full").unwrap();
    assert_eq!(b.undo(false).unwrap(), fileundo::Undone::Done);
    assert_eq!(b.card().state, "undone");
}

/// 写入文件 right after the app starts (nothing has read the engine's list yet): read then; and what is wrong with the
/// engine is what the card says.
#[test]
fn a_card_clicked_right_after_a_start_reads_the_engines_list() {
    let Some(mut b) = bench("cold", "预算.xlsx", &sample_xlsx()) else { return };
    b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "set_cell", "sheet": "预算 表", "cell": "B3", "value": "4500" }] })).unwrap();
    let job = job(&b.c, b.run, &b.all()).unwrap().unwrap();
    let cold = |cat: Catalog| {
        enginekit::COLD.set(Some(std::sync::Arc::new(cat)));
        assert!(enginekit::known().engine.is_none(), "nothing read yet");
        let made = replay_clicked(&job, who());
        enginekit::COLD.set(None);
        made
    };
    assert!(cold(b.cat).unwrap().path.is_file());
    assert_eq!(cold(Catalog { problem: Some("engine 1.6.0 太旧".into()), ..Default::default() }).unwrap_err(), "engine 1.6.0 太旧");
}

// Word 工具箱 (the engine's word_* write tools)

/// A document as the question's: a heading, a paragraph, a table (paragraphs 3–6), one more (7).
fn sample_docx() -> Vec<u8> {
    crate::youzi::word::markdown_to_docx("# 周报\n\n这周做完了知识库。\n\n| 项 | 状态 |\n|---|---|\n| A | 好 |\n\n下周做 Work。", &[]).unwrap()
}

fn paragraphs(bytes: &[u8]) -> Vec<String> {
    crate::youzi::word::text(bytes).unwrap().lines().map(String::from).collect()
}

fn document_xml(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&unzip(bytes, "word/document.xml")).to_string()
}

#[test]
fn a_word_paragraph_into_the_card_then_written_signed_by_youzi() {
    let Some(mut b) = bench("word-edit", "周报.docx", &sample_docx()) else { return };
    let before = b.original();
    // the model's own author is never used
    let (text, carded) = b.propose("word_edit", json!({ "file": "周报.docx", "track": true, "author": "Agent", "edits": [{ "para": 2, "starts_with": "这周", "text": "这周做完了知识库和搜索。" }] })).unwrap();
    assert!(carded && text.contains("放进确认卡片") && text.contains("「周报.docx」") && !text.contains(&b.files[0].path), "{text}");
    assert_eq!(b.original(), before);
    let card = b.card();
    assert_eq!((card.kind.as_str(), card.state.as_str(), card.total), ("word", "pending", 1));
    let item = &card.items[0];
    assert_eq!((item.op.as_deref(), item.index, item.label.as_deref(), item.before.as_str(), item.after.as_str()), (Some("edit"), Some(0), Some("第 2 段"), "这周做完了知识库。", "这周做完了知识库和搜索。"));
    let written = b.write(&b.all()).unwrap();
    assert_eq!(written.state, "written");
    let xml = document_xml(&b.original());
    assert!(xml.contains("w:author=\"柚子\"") && !xml.contains("w:author=\"Agent\""), "a tracked change by 柚子");
}

#[test]
fn a_word_table_row_then_a_comment_then_untick_the_last_steps_one() {
    let Some(mut b) = bench("word-steps", "周报.docx", &sample_docx()) else { return };
    let (text, carded) = b.propose("word_table", json!({ "file": "周报.docx", "ops": [{ "op": "insert_rows", "table": 1, "after_row": 2, "rows": [["B", "差"]] }] })).unwrap();
    assert!(carded, "{text}");
    // step 2 on step 1's document: the last paragraph (7 before) is 9 now
    let (text, carded) = b.propose("word_edit", json!({ "file": "周报.docx", "edits": [{ "para": 2, "starts_with": "这周", "text": "这周做完了知识库。很顺利。" }, { "para": 9, "starts_with": "下周", "text": "下周做 Work 和 Excel。" }] })).unwrap();
    assert!(carded, "{text}");
    let card = b.card();
    assert_eq!(card.total, 2);
    assert!(card.items.iter().filter(|i| i.step == Some(1)).all(|i| i.locked && i.op.as_deref() == Some("insert_rows")));
    let second: Vec<&EditItem> = card.items.iter().filter(|i| i.step == Some(2)).collect();
    assert_eq!(second.iter().map(|i| (i.index, i.locked)).collect::<Vec<_>>(), [(Some(0), false), (Some(1), false)]);
    // an earlier step's item can't be unticked
    let first: Vec<i64> = card.items.iter().filter(|i| i.step == Some(1)).map(|i| i.position).collect();
    assert_eq!(first.len(), 2, "the new row's two cells, one unit");
    assert_eq!(b.write(&b.all().into_iter().filter(|p| !first.contains(p)).collect::<Vec<_>>()).unwrap_err(), "只能取消最后一步的改动");
    // the second edit unticked: replayed without it
    let keep: Vec<i64> = b.all().into_iter().filter(|p| *p != second[1].position).collect();
    let written = b.write(&keep).unwrap();
    assert!(!written.items.iter().find(|i| i.position == second[1].position).unwrap().checked);
    let now = paragraphs(&b.original());
    assert!(now.iter().any(|p| p == "这周做完了知识库。很顺利。"), "{now:?}");
    assert!(now.iter().any(|p| p == "下周做 Work。") && !now.iter().any(|p| p.contains("Excel")), "{now:?}");
    assert!(now.iter().any(|p| p.contains("差")), "the row stays: {now:?}");
}

#[test]
fn a_word_comment_is_signed_and_a_rejected_one_never_reaches_the_card() {
    let Some(mut b) = bench("word-comment", "周报.docx", &sample_docx()) else { return };
    // one place not found: the engine (1.5.0) fails the whole batch, nothing reaches the card
    let e = b.propose("word_comment", json!({ "file": "周报.docx", "ops": [{ "op": "add", "para": 2, "starts_with": "这周", "text": "好" }, { "op": "add", "para": 7, "starts_with": "没有这句", "text": "x" }] })).unwrap_err();
    assert!(!e.is_empty(), "{e}");
    assert!(work::edit_of(&b.c, b.run).unwrap().is_none());
    let (text, carded) = b.propose("word_comment", json!({ "file": "周报.docx", "author": "别人", "ops": [{ "op": "add", "para": 2, "starts_with": "这周", "text": "好" }] })).unwrap();
    assert!(carded, "{text}");
    assert!(b.card().items.iter().any(|i| i.note.as_deref().is_some_and(|n| n.contains("批注"))), "{:?}", b.card().items);
    b.write(&b.all()).unwrap();
    let comments = String::from_utf8_lossy(&unzip(&b.original(), "word/comments.xml")).to_string();
    assert!(comments.contains("w:author=\"柚子\""), "{comments}");
    // an Excel tool never takes the document
    assert!(b.propose("excel_edit", json!({ "file": "周报.docx", "ops": [{ "action": "set_cell", "cell": "B3", "value": "1" }] })).is_err());
}

#[test]
fn a_new_word_document_then_changed_then_saved() {
    let Some(mut b) = bench("word-new", "周报.docx", &sample_docx()) else { return };
    let (text, carded) = b.propose(WORD_CREATE, json!({ "name": "东京", "markdown": "# 东京三天\n\n第一天：浅草。\n\n第二天：上野。" })).unwrap();
    assert!(carded && text.contains("「东京.docx」"), "{text}");
    assert!(b.propose("word_edit", json!({ "file": "周报.docx", "edits": [{ "para": 2, "starts_with": "这周", "text": "x" }] })).unwrap_err().contains("一条回答只做一件"));
    let (text, carded) = b.propose("word_edit", json!({ "file": "东京", "edits": [{ "para": 3, "starts_with": "第二天", "text": "第二天：上野、谷中。" }] })).unwrap();
    assert!(carded, "{text}");
    let card = b.card();
    assert_eq!((card.kind.as_str(), card.name.as_str()), ("new-word", "东京.docx"));
    // the create step is one locked row showing the Markdown
    let create: Vec<&EditItem> = card.items.iter().filter(|i| i.step == Some(1)).collect();
    assert_eq!(create.len(), 1);
    assert!(create[0].locked && create[0].preview.as_deref() == Some("# 东京三天\n\n第一天：浅草。\n\n第二天：上野。") && create[0].label.as_deref() == Some("3 段"), "{create:?}");
    let saved = b.write(&b.all()).unwrap();
    assert!(saved.path.ends_with("东京.docx") && saved.state == "written", "{saved:?}");
    assert_eq!(paragraphs(&std::fs::read(&saved.path).unwrap()), ["# 东京三天", "第一天：浅草。", "第二天：上野、谷中。"]);
}

#[test]
fn a_word_file_changed_in_between_is_not_written() {
    let Some(mut b) = bench("word-changed", "周报.docx", &sample_docx()) else { return };
    b.propose("word_edit", json!({ "file": "周报.docx", "edits": [{ "para": 2, "starts_with": "这周", "text": "改了" }] })).unwrap();
    let changed = crate::youzi::word::markdown_to_docx("# 别人改过", &[]).unwrap();
    std::fs::write(&b.files[0].path, &changed).unwrap();
    assert_eq!(b.write(&b.all()).unwrap_err(), "「周报.docx」在这之间被改过了，没写进去：让柚子重新改一次");
    assert_eq!(b.original(), changed);
}

#[test]
fn two_entries_on_one_table_each_keep_their_own_tick() {
    let Some(mut b) = bench("word-table-two", "周报.docx", &sample_docx()) else { return };
    let (text, carded) = b.propose("word_table", json!({ "file": "周报.docx", "ops": [
        { "op": "insert_rows", "table": 1, "after_row": 2, "rows": [["B", "差"]] },
        { "op": "set_cells", "table": 1, "cells": [{ "row": 1, "col": 2, "text": "进度", "was": "状态" }] },
    ] })).unwrap();
    assert!(carded, "{text}");
    let card = b.card();
    let of = |op: &str| card.items.iter().filter(|i| i.op.as_deref() == Some(op)).collect::<Vec<_>>();
    let (row, cell) = (of("insert_rows"), of("set_cells"));
    assert!(!row.is_empty() && !cell.is_empty(), "{:?}", card.items);
    assert!(row.iter().all(|i| i.index == Some(0)) && cell.iter().all(|i| i.index == Some(1)), "{:?}", card.items);
    assert!(card.items.iter().all(|i| i.unit.is_none()), "nothing shared: {:?}", card.items);
    // the cell unticked: the row goes in, the header stays
    let off: Vec<i64> = cell.iter().map(|i| i.position).collect();
    b.write(&b.all().into_iter().filter(|p| !off.contains(p)).collect::<Vec<_>>()).unwrap();
    let now = paragraphs(&b.original());
    assert!(now.iter().any(|p| p.contains("差")) && now.iter().any(|p| p.contains("状态")) && !now.iter().any(|p| p.contains("进度")), "{now:?}");
}

#[test]
fn entries_that_share_an_item_are_one_unit() {
    let item = |position: i64, op: &str, index: i64, shared: &[(&str, i64)]| EditItem {
        position,
        step: Some(1),
        op: Some(op.into()),
        index: Some(index),
        shared: shared.iter().map(|(o, i)| (o.to_string(), *i)).collect(),
        ..Default::default()
    };
    // 0 and 1 share an item, 1 and 2 another: all three are one unit; 3 stands alone
    let mut items = vec![
        item(1, "accept", 0, &[("accept", 0), ("reject", 0)]),
        item(2, "reject", 0, &[]),
        item(3, "reject", 0, &[("reject", 0), ("accept", 1)]),
        item(4, "accept", 2, &[]),
    ];
    link_units(&mut items);
    assert_eq!(items.iter().map(|i| i.unit.as_deref()).collect::<Vec<_>>(), [Some("accept|0"), Some("accept|0"), Some("accept|0"), None]);
    // the same entry in another step is another unit
    let mut other = item(5, "accept", 0, &[]);
    other.step = Some(2);
    let mut items = vec![items.remove(0), other];
    link_units(&mut items);
    assert_eq!(items[1].unit, None);
}

#[test]
fn a_moved_paragraph_and_a_changed_one_untick_apart() {
    for untick in ["move", "edit"] {
        let Some(mut b) = bench("word-move", "周报.docx", &sample_docx()) else { return };
        let (text, carded) = b.propose("word_edit", json!({ "file": "周报.docx", "edits": [{ "para": 7, "starts_with": "下周", "text": "下周做 Excel。" }], "moves": [{ "para": 2, "starts_with": "这周", "after": 7, "target_starts_with": "下周" }] })).unwrap();
        assert!(carded, "{text}");
        let card = b.card();
        let mut units: Vec<(Option<&str>, Option<i64>, bool)> = card.items.iter().map(|i| (i.op.as_deref(), i.index, i.locked)).collect();
        units.sort();
        assert_eq!(units, [(Some("edit"), Some(0), false), (Some("move"), Some(0), false)]);
        let keep: Vec<i64> = card.items.iter().filter(|i| i.op.as_deref() != Some(untick)).map(|i| i.position).collect();
        b.write(&keep).unwrap();
        let now = paragraphs(&b.original());
        let at = |t: &str| now.iter().position(|p| p == t);
        if untick == "move" {
            assert!(at("这周做完了知识库。") < at("下周做 Excel。") && at("这周做完了知识库。").is_some(), "{now:?}");
        } else {
            assert!(at("这周做完了知识库。") > at("下周做 Work。") && at("下周做 Work。").is_some(), "{now:?}");
        }
    }
}

#[test]
fn word_revise_unticks_by_its_own_list() {
    let mut args = json!({ "accept": [1, 2], "reject": [3], "all": "accept" });
    drop_entry("word_revise", &mut args, "accept", 1).unwrap();
    drop_entry("word_revise", &mut args, "all", 0).unwrap();
    assert_eq!(args, json!({ "accept": [1], "reject": [3] }));
    let mut args = json!({ "edits": [1, 2] });
    drop_entry("word_edit", &mut args, "edit", 0).unwrap();
    assert_eq!(args, json!({ "edits": [2] }));
    let mut args = json!({ "ops": [{ "op": "add" }, { "op": "reply" }] });
    drop_entry("word_comment", &mut args, "reply", 1).unwrap();
    assert_eq!(args, json!({ "ops": [{ "op": "add" }] }));
}

// Writing without a click (2.1.0 P6, fileundo.rs)

#[test]
fn a_direct_workbook_lands_once_at_the_end_and_undoes_byte_for_byte() {
    let Some(mut b) = direct("direct", "预算.xlsx", &sample_xlsx()) else { return };
    let before = b.original();
    let (text, carded) = b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "set_cell", "sheet": "预算 表", "cell": "B3", "value": "3200" }] })).unwrap();
    assert!(carded && text.contains("改好了") && text.contains("一键撤销") && !text.contains("确认卡片"), "{text}");
    let (text, carded) = b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "add_rows", "sheet": "预算 表", "after_row": 5, "data": [["电话", "50"]] }] })).unwrap();
    assert!(carded, "{text}");
    // nothing written until the reply ends
    assert_eq!(b.original(), before);
    let card = b.card();
    assert!(card.direct && card.held.is_none() && card.state == "pending" && !card.undoable, "{card:?}");
    let landed = b.land().unwrap();
    assert!(landed.state == "written" && landed.undoable && landed.items.iter().all(|i| i.checked), "{landed:?}");
    let (v, _) = sheet(&b.original(), "预算 表");
    assert_eq!((value(&v, 3, 2), value(&v, 6, 1)), (Data::Number(3200.0), Data::Text("电话".into())));
    // two steps, one copy: the file before the reply
    let copies: Vec<_> = std::fs::read_dir(b.place.undo.join(b.run.to_string())).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
    assert_eq!(copies, ["before.xlsx"]);
    assert_eq!(std::fs::read(b.place.undo.join(b.run.to_string()).join("before.xlsx")).unwrap(), before);
    // landing twice writes nothing more
    assert!(b.land().is_none());
    assert_eq!(b.undo(false).unwrap(), fileundo::Undone::Done);
    assert_eq!(b.original(), before);
    assert_eq!(b.card().state, "undone");
    assert!(!b.card().undoable && b.undo(false).is_err());
}

#[test]
fn a_direct_file_changed_meanwhile_is_not_written_and_waits() {
    let Some(mut b) = direct("direct-changed", "预算.xlsx", &sample_xlsx()) else { return };
    b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "set_cell", "sheet": "预算 表", "cell": "B3", "value": "3200" }] })).unwrap();
    let mut changed = sample_xlsx();
    changed.push(0);
    std::fs::write(&b.files[0].path, &changed).unwrap();
    let card = b.land().unwrap();
    assert!(card.state == "pending" && !card.direct && card.error.as_deref().is_some_and(|e| e.contains("被改过")), "{card:?}");
    assert_eq!(b.original(), changed);
    assert!(!b.place.undo.join(b.run.to_string()).exists(), "no copy for what wasn't written");
}

#[test]
fn an_open_workbook_waits_for_a_click_and_is_refused_while_still_open() {
    let Some(mut b) = direct("open", "预算.xlsx", &sample_xlsx()) else { return };
    let lock = b.dir.join("~$预算.xlsx");
    std::fs::write(&lock, b"lock").unwrap();
    b.place = b.place.clone().running(&["com.microsoft.Excel"]);
    let (text, carded) = b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "set_cell", "sheet": "预算 表", "cell": "B3", "value": "3200" }, { "action": "add_rows", "sheet": "预算 表", "after_row": 5, "data": [["电话", "50"]] }] })).unwrap();
    assert!(carded && text.contains("开着") && text.contains("放进确认卡片"), "{text}");
    let card = b.card();
    assert!(!card.direct && card.held.as_deref() == Some(fileundo::OPEN), "{card:?}");
    // the reply's end doesn't write it
    assert!(b.land().is_none());
    // a tick off still works; while open, 写入文件 is refused
    let off: Vec<i64> = card.items.iter().filter(|i| i.op.as_deref() == Some("add_rows")).map(|i| i.position).collect();
    let keep: Vec<i64> = b.all().into_iter().filter(|p| !off.contains(p)).collect();
    let before = b.original();
    assert_eq!(b.write(&keep).unwrap_err(), "先关 Excel");
    assert_eq!(b.original(), before);
    // closed: written, with 撤销
    std::fs::remove_file(&lock).unwrap();
    let written = b.write(&keep).unwrap();
    assert!(written.undoable, "{written:?}");
    let (v, _) = sheet(&b.original(), "预算 表");
    assert_eq!((value(&v, 3, 2), value(&v, 6, 1)), (Data::Number(3200.0), Data::Text("合计".into())));
    assert_eq!(b.undo(false).unwrap(), fileundo::Undone::Done);
    assert_eq!(b.original(), before);
}

#[test]
fn a_new_workbook_lands_on_the_desktop_and_undo_puts_it_in_the_trash() {
    let Some(mut b) = direct("new-desktop", "预算.xlsx", &sample_xlsx()) else { return };
    std::fs::create_dir_all(&b.place.desktop).unwrap();
    std::fs::write(b.place.desktop.join("十一月.xlsx"), b"someone else's").unwrap();
    let (text, carded) = b.propose(CREATE, json!({ "name": "十一月", "sheets": [{ "name": "支出", "rows": [["项目", "金额"], ["房租", "3000"]] }] })).unwrap();
    assert!(carded && text.contains("新建好了") && text.contains("「十一月.xlsx」"), "{text}");
    let saved = b.land().unwrap();
    assert!(saved.state == "written" && saved.undoable, "{saved:?}");
    assert_eq!(Path::new(&saved.path), b.place.desktop.join("十一月 (2).xlsx"));
    assert_eq!(std::fs::read(b.place.desktop.join("十一月.xlsx")).unwrap(), b"someone else's");
    assert_eq!(b.undo(false).unwrap(), fileundo::Undone::Done);
    assert!(!Path::new(&saved.path).exists());
    assert!(b.dir.join("Trash").join("十一月 (2).xlsx").exists(), "into the (pretend) Trash");
}

#[test]
fn a_new_document_goes_into_the_folder_it_was_given() {
    let Some(mut b) = direct("new-folder", "周报.docx", &sample_docx()) else { return };
    let folder = b.dir.join("报告");
    std::fs::create_dir_all(&folder).unwrap();
    let (text, carded) = b.propose(WORD_CREATE, json!({ "name": "东京", "folder": folder.display().to_string(), "markdown": "# 东京三天\n\n第一天：浅草。" })).unwrap();
    assert!(carded && text.contains("报告"), "{text}");
    let saved = b.land().unwrap();
    assert_eq!(Path::new(&saved.path), folder.join("东京.docx"));
    assert_eq!(paragraphs(&std::fs::read(&saved.path).unwrap()), ["# 东京三天", "第一天：浅草。"]);
}

#[test]
fn a_protected_or_outside_file_only_gets_a_card() {
    // Seeker's folder (in the bench's pretend home)
    let Some(b) = direct("protected", "预算.xlsx", &sample_xlsx()) else { return };
    let seeker = b.dir.join("home/Documents/Seeker");
    std::fs::create_dir_all(&seeker).unwrap();
    let path = seeker.join("预算.xlsx");
    std::fs::write(&path, sample_xlsx()).unwrap();
    let mut b = Bench { files: vec![Editable { name: "预算.xlsx".into(), path: path.display().to_string(), from: "知识库 · 测试".into() }], ..b };
    let (text, _) = b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "set_cell", "sheet": "预算 表", "cell": "B3", "value": "3200" }] })).unwrap();
    assert!(text.contains("受保护") && text.contains("放进确认卡片"), "{text}");
    assert_eq!(b.card().held.as_deref(), Some(fileundo::PROTECTED));
    assert!(b.land().is_none());
    assert_eq!(std::fs::read(&path).unwrap(), sample_xlsx());
    // mock mode, outside its folders (the bench's default)
    let Some(mut b) = bench("outside", "预算.xlsx", &sample_xlsx()) else { return };
    b.propose("excel_edit", json!({ "file": "预算.xlsx", "ops": [{ "action": "set_cell", "sheet": "预算 表", "cell": "B3", "value": "3200" }] })).unwrap();
    assert_eq!(b.card().held.as_deref(), Some(fileundo::DEV));
    assert!(b.land().is_none());
    assert_eq!(b.original(), sample_xlsx());
}

// 文本工具箱 (txt_edit), the other Word tools, PDF 工具箱: the installed engine's, by the list's facts

/// A file next to the bench's, also the question's.
pub(super) fn also(b: &mut Bench, name: &str, bytes: &[u8]) -> PathBuf {
    let p = b.dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    b.files.push(Editable { name: name.into(), path: p.display().to_string(), from: "附件".into() });
    p
}

#[test]
fn a_text_file_one_row_a_change_written_in_its_own_encoding_and_undone() {
    // GBK, CRLF: 「你好，世界。」 a few times, then 「再见。」
    let line: &[u8] = b"\xC4\xE3\xBA\xC3\xA3\xAC\xCA\xC0\xBD\xE7\xA1\xA3\r\n";
    let mut gbk: Vec<u8> = line.repeat(3);
    gbk.extend_from_slice(b"\xD4\xD9\xBC\xFB\xA1\xA3\r\n");
    let Some(mut b) = direct("txt-gbk", "旧信.txt", &gbk) else { return };
    let (text, carded) = b.propose("txt_edit", json!({ "file": "旧信.txt", "edits": [{ "old": "世界", "new": "中国", "all": true }, { "old": "再见", "new": "回见" }] })).unwrap();
    assert!(carded && text.contains("改好了"), "{text}");
    let card = b.card();
    assert_eq!((card.kind.as_str(), card.items.len()), (work::TEXT, 4), "{card:?}");
    assert!(card.items.iter().all(|i| i.step == Some(1) && i.op.as_deref() == Some("edits") && !i.locked), "{:?}", card.items);
    assert_eq!((card.items[0].before.as_str(), card.items[0].after.as_str(), card.items[3].after.as_str()), ("世界", "中国", "回见"));
    assert_eq!(b.original(), gbk, "nothing until the reply ends");
    let landed = b.land().unwrap();
    assert!(landed.state == "written" && landed.undoable, "{landed:?}");
    let mut want: Vec<u8> = b"\xC4\xE3\xBA\xC3\xA3\xAC\xD6\xD0\xB9\xFA\xA1\xA3\r\n".repeat(3);
    want.extend_from_slice(b"\xBB\xD8\xBC\xFB\xA1\xA3\r\n");
    assert_eq!(b.original(), want);
    assert_eq!(b.undo(false).unwrap(), fileundo::Undone::Done);
    assert_eq!(b.original(), gbk);
}

#[test]
fn a_held_text_card_drops_an_unticked_change_and_a_failed_batch_makes_none() {
    let Some(mut b) = bench("txt-held", "周报.md", "# 周报\n\n这周做完了知识库。\n\n下周做 Work。\n".as_bytes()) else { return };
    // one not found: the whole batch fails, no card, file as it was
    let e = b.propose("txt_edit", json!({ "file": "周报.md", "edits": [{ "old": "知识库", "new": "搜索" }, { "old": "没有这句", "new": "x" }] }));
    assert!(e.as_ref().is_err_and(|e| !e.is_empty()) || e.as_ref().is_ok_and(|(t, c)| !c && t.contains("这次调用里的改动都没做")), "{e:?}");
    assert!(work::edit_of(&b.c, b.run).unwrap().is_none());
    let (_, carded) = b.propose("txt_edit", json!({ "file": "周报.md", "edits": [{ "old": "知识库", "new": "搜索" }, { "old": "Work", "new": "Excel" }] })).unwrap();
    assert!(carded && b.card().held.as_deref() == Some(fileundo::DEV));
    assert!(b.land().is_none());
    let second = b.card().items.iter().find(|i| i.after == "Excel").unwrap().position;
    let keep: Vec<i64> = b.all().into_iter().filter(|p| *p != second).collect();
    b.write(&keep).unwrap();
    assert_eq!(String::from_utf8(b.original()).unwrap(), "# 周报\n\n这周做完了搜索。\n\n下周做 Work。\n");
}

#[test]
fn word_format_style_and_clean_are_one_locked_row_each() {
    let Some(mut b) = direct("word-whole", "周报.docx", &sample_docx()) else { return };
    let (text, carded) = b.propose("word_style", json!({ "file": "周报.docx", "styles": [{ "style": "Normal", "size_pt": 12 }] })).unwrap();
    assert!(carded, "{text}");
    // nothing to clean: no new file, the card as it was
    let (text, cleaned) = b.propose("word_clean", json!({ "file": "周报.docx" })).unwrap();
    assert!(cleaned || text.contains("干净"), "{text}");
    let (text, carded) = b.propose("word_format", json!({ "file": "周报.docx", "spec": { "name": "测试", "body": { "size_pt": 12 } } })).unwrap();
    assert!(carded, "{text}");
    let card = b.card();
    assert_eq!((card.kind.as_str(), card.total), (work::WORD, if cleaned { 3 } else { 2 }));
    assert!(card.items.iter().all(|i| i.locked), "whole-call items can't be unticked: {:?}", card.items);
    // unticking one is refused
    let some: Vec<i64> = b.all().into_iter().skip(1).collect();
    if !some.is_empty() && some.len() < b.all().len() {
        assert!(b.write(&some).is_err());
    }
    let landed = b.land().unwrap();
    assert!(landed.state == "written", "{landed:?}");
    assert!(document_xml(&b.original()).contains("知识库"));
}

#[test]
fn word_compare_makes_a_new_document_from_two() {
    let Some(mut b) = direct("word-compare", "旧稿.docx", &sample_docx()) else { return };
    let new = crate::youzi::word::markdown_to_docx("# 周报\n\n这周做完了知识库和搜索。\n\n| 项 | 状态 |\n|---|---|\n| A | 好 |\n\n下周做 Work。", &[]).unwrap();
    also(&mut b, "新稿.docx", &new);
    let before = b.original();
    let (text, carded) = b.propose("word_compare", json!({ "old": "旧稿.docx", "new": "新稿.docx", "name": "对比" })).unwrap();
    assert!(carded && text.contains("新建好了") && text.contains("「对比.docx」"), "{text}");
    let card = b.card();
    assert_eq!(card.kind, work::NEW_WORD);
    assert!(card.items.iter().all(|i| i.locked), "{:?}", card.items);
    // kept: the two it read as their real paths
    let args: Value = serde_json::from_str(&b.c.query_row("SELECT args FROM file_edit_steps WHERE run_id = ?1", [b.run], |r| r.get::<_, String>(0)).unwrap()).unwrap();
    assert_eq!(args["old"], json!(b.files[0].path));
    let saved = b.land().unwrap();
    assert_eq!(Path::new(&saved.path), b.place.desktop.join("对比.docx"));
    assert!(document_xml(&std::fs::read(&saved.path).unwrap()).contains("w:ins"), "a tracked change");
    assert_eq!(b.original(), before);
}

#[test]
fn a_pdf_edited_in_place_then_undone() {
    let pdf = crate::youzi::pdf::tests::sample_pdf(&["One", "Two", "Three"]);
    let Some(mut b) = direct("pdf-edit", "合同.pdf", &pdf) else { return };
    let (text, carded) = b.propose("pdf_edit", json!({ "file": "合同.pdf", "pages": [{ "source": 0, "page": 1 }, { "source": 0, "page": 3, "rotate": 90 }] })).unwrap();
    assert!(carded && text.contains("改好了"), "{text}");
    let card = b.card();
    assert_eq!((card.kind.as_str(), card.items.len()), (work::PDF, 1));
    assert!(card.items[0].locked && card.items[0].label.as_deref().is_some_and(|l| l.contains("2 页")), "{:?}", card.items);
    assert_eq!(b.original(), pdf);
    let landed = b.land().unwrap();
    assert!(landed.state == "written" && landed.undoable, "{landed:?}");
    assert_eq!(crate::youzi::pdf::page_count(&b.original()).unwrap(), 2);
    assert_eq!(b.undo(false).unwrap(), fileundo::Undone::Done);
    assert_eq!(b.original(), pdf);
}

#[test]
fn pdf_redact_always_waits_for_a_click() {
    let pdf = crate::youzi::pdf::tests::sample_pdf(&["Secret"]);
    // a file 柚子 could write itself: still a card
    let Some(mut b) = direct("pdf-redact", "合同.pdf", &pdf) else { return };
    let r = b.propose("pdf_redact", json!({ "file": "合同.pdf", "areas": [{ "page": 1, "rects": [{ "x": 0, "y": 0, "width": 200, "height": 200 }] }] }));
    let (text, carded) = match r {
        Ok(x) => x,
        // an engine without PDFium can't redact: nothing in the card, nothing written
        Err(e) => {
            assert!(work::edit_of(&b.c, b.run).unwrap().is_none(), "{e}");
            return;
        }
    };
    assert!(carded && text.contains("每次都要 Elen 先确认") && !text.contains("改好了："), "{text}");
    assert_eq!(b.card().held.as_deref(), Some(fileundo::CONFIRM));
    assert!(b.land().is_none());
    assert_eq!(b.original(), pdf);
    // 写入文件: replayed (with yes), written, with 撤销
    let written = b.write(&b.all()).unwrap();
    assert!(written.state == "written" && written.undoable, "{written:?}");
    assert_ne!(b.original(), pdf);
}

#[test]
fn pdf_split_and_assemble_make_new_files() {
    let pdf = crate::youzi::pdf::tests::sample_pdf(&["One", "Two", "Three"]);
    let Some(mut b) = direct("pdf-split", "合同.pdf", &pdf) else { return };
    let (text, carded) = b.propose("pdf_split", json!({ "file": "合同.pdf", "pages": [2, 3] })).unwrap();
    assert!(carded && text.contains("新建好了"), "{text}");
    let card = b.card();
    assert_eq!((card.kind.as_str(), card.items.len()), ("new-pdf", 1));
    let saved = b.land().unwrap();
    assert!(saved.state == "written" && Path::new(&saved.path).starts_with(&b.place.desktop), "{saved:?}");
    assert_eq!(crate::youzi::pdf::page_count(&std::fs::read(&saved.path).unwrap()).unwrap(), 2);
    assert_eq!(b.original(), pdf);
    // assemble two of the question's
    let Some(mut b) = direct("pdf-assemble", "甲.pdf", &pdf) else { return };
    also(&mut b, "乙.pdf", &crate::youzi::pdf::tests::sample_pdf(&["Four"]));
    let (text, carded) = b.propose("pdf_assemble", json!({ "files": ["甲.pdf", "乙.pdf"] })).unwrap();
    assert!(carded, "{text}");
    let saved = b.land().unwrap();
    assert_eq!(crate::youzi::pdf::page_count(&std::fs::read(&saved.path).unwrap()).unwrap(), 4);
    let args: Value = serde_json::from_str(&b.c.query_row("SELECT args FROM file_edit_steps WHERE run_id = ?1", [b.run], |r| r.get::<_, String>(0)).unwrap()).unwrap();
    assert_eq!(args["files"], json!([b.files[0].path, b.files[1].path]));
}

#[test]
fn an_open_or_protected_pdf_or_text_file_gets_a_card() {
    // PDF and text files have no lock file: only a protected place (or mock mode outside) holds them
    let Some(b) = direct("pdf-protected", "合同.pdf", &crate::youzi::pdf::tests::sample_pdf(&["One", "Two"])) else { return };
    let seeker = b.dir.join("home/Documents/Seeker");
    std::fs::create_dir_all(&seeker).unwrap();
    let path = seeker.join("合同.pdf");
    std::fs::write(&path, crate::youzi::pdf::tests::sample_pdf(&["One", "Two"])).unwrap();
    let mut b = Bench { files: vec![Editable { name: "合同.pdf".into(), path: path.display().to_string(), from: "附件".into() }], ..b };
    let (text, _) = b.propose("pdf_edit", json!({ "file": "合同.pdf", "pages": [{ "source": 0, "page": 2 }] })).unwrap();
    assert!(text.contains("受保护"), "{text}");
    assert_eq!(b.card().held.as_deref(), Some(fileundo::PROTECTED));
    assert!(b.land().is_none());
    let Some(mut b) = bench("txt-outside", "a.md", b"# a\n\nb\n") else { return };
    b.propose("txt_edit", json!({ "file": "a.md", "edits": [{ "old": "b", "new": "c" }] })).unwrap();
    assert_eq!(b.card().held.as_deref(), Some(fileundo::DEV));
    assert!(b.land().is_none());
}

// ---------- pictures and recordings: only new files ----------

#[test]
fn a_picture_prepared_or_drawn_is_a_new_file() {
    let samples = engine_image::samples::generate();
    let of = |name: &str| samples.iter().find(|(n, _)| n == name).unwrap().1.clone();
    let Some(mut b) = direct("image-prep", "照片.jpg", &of("oriented-6.jpg")) else { return };
    let before = b.original();
    let (text, carded) = b.propose("image_prep", json!({ "file": "照片.jpg", "format": "png", "crop": { "x": 10, "y": 10, "w": 200, "h": 100 } })).unwrap();
    assert!(carded && text.contains("新建好了") && text.contains(".png」"), "{text}");
    let card = b.card();
    assert_eq!((card.kind.as_str(), card.items.len(), card.direct), ("new-image", 1, true));
    assert!(card.items[0].locked && card.items[0].label.as_deref().is_some_and(|l| l.contains("200 × 100")), "{:?}", card.items);
    let saved = b.land().unwrap();
    let path = PathBuf::from(&saved.path);
    assert!(saved.state == "written" && path.starts_with(&b.place.desktop) && path.extension().is_some_and(|e| e == "png"), "{saved:?}");
    assert!(std::fs::read(&path).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(b.original(), before, "the picture itself stays");
    assert_eq!(b.undo(false).unwrap(), fileundo::Undone::Done);
    assert!(!path.exists());
    // an SVG drawn, into a folder I named
    let Some(mut b) = direct("image-svg", "图.svg", &of("diagram.svg")) else { return };
    let folder = b.dir.join("插图");
    std::fs::create_dir_all(&folder).unwrap();
    let (_, carded) = b.propose("image_render_svg", json!({ "file": "图.svg", "width": 640, "folder": folder.display().to_string() })).unwrap();
    assert!(carded);
    let saved = b.land().unwrap();
    assert!(Path::new(&saved.path).starts_with(&folder) && std::fs::read(&saved.path).unwrap().starts_with(b"\x89PNG"), "{saved:?}");
}

#[test]
fn a_recording_cut_is_a_new_file() {
    let dir = crate::db::tests::temp_dir("drafts-audio-sample");
    let wav = dir.join("a.wav");
    engine_audio::samples::wav(&wav, 16000, 1, &engine_audio::samples::beeps(16000, 1, &[1000, 3250, 6000, 9000])).unwrap();
    let Some(mut b) = direct("audio-prep", "周会.wav", &std::fs::read(&wav).unwrap()) else { return };
    let before = b.original();
    let (text, carded) = b.propose("audio_prep", json!({ "file": "周会.wav", "start": "1", "end": "3", "format": "m4a" })).unwrap();
    assert!(carded && text.contains("新建好了") && text.contains(".m4a」"), "{text}");
    let card = b.card();
    assert_eq!((card.kind.as_str(), card.items.len()), ("new-audio", 1));
    assert!(card.items[0].label.as_deref().is_some_and(|l| l.contains("0:02")), "{:?}", card.items);
    let saved = b.land().unwrap();
    let path = PathBuf::from(&saved.path);
    assert!(path.starts_with(&b.place.desktop) && path.extension().is_some_and(|e| e == "m4a") && std::fs::metadata(&path).unwrap().len() > 500, "{saved:?}");
    assert_eq!(b.original(), before);
    assert_eq!(b.undo(false).unwrap(), fileundo::Undone::Done);
    assert!(!path.exists());
}

/// The first page of a comparison makes the document and says how to see the rest; the next page only reads.
#[test]
fn a_comparisons_next_page_makes_no_file() {
    let Some(mut b) = direct("word-compare-next", "旧稿.docx", &sample_docx()) else { return };
    let new = crate::youzi::word::markdown_to_docx("# 周报\n\n这周做完了知识库和搜索。\n\n| 项 | 状态 |\n|---|---|\n| A | 好 |\n\n下周做 Work。\n\n再下周休息。", &[]).unwrap();
    also(&mut b, "新稿.docx", &new);
    let args = json!({ "old": "旧稿.docx", "new": "新稿.docx", "limit": 1 });
    assert!(!b.cat.continues("word_compare", &args));
    let (text, carded) = b.propose("word_compare", args.clone()).unwrap();
    let after = text.find("\"after\":").map(|i| &text[i + 8..]).and_then(|t| serde_json::Deserializer::from_str(t).into_iter::<Value>().next()).and_then(Result::ok).unwrap_or_else(|| panic!("{text}"));
    assert!(carded && after["files"].is_string() && after["offset"].is_number(), "{text}");
    let mut more = args;
    more["after"] = after;
    assert!(b.cat.continues("word_compare", &more));
    let allowed: Vec<Allowed> = b.files.iter().map(|f| Allowed { id: f.name.clone(), path: PathBuf::from(&f.path), artifact: None, kb: None }).collect();
    let Ok(Called::Done(out)) = enginekit::call_with(&b.cat, "word_compare", &more, &allowed, &enginekit::Keys::default(), who(), false, &|| false) else { panic!("the next page") };
    assert!(out.attachments.is_empty() && !out.text.is_empty());
    assert_eq!(b.card().items.len(), 1);
}

/// What a draft was made from in the 知识库 stays with it, step after step (chat/gate.rs: a source closed since).
#[test]
fn a_draft_keeps_the_sources_it_holds() {
    let samples = engine_image::samples::generate();
    let photo = &samples.iter().find(|(n, _)| n == "oriented-6.jpg").unwrap().1;
    let Some(mut b) = direct("draft-sources", "空.txt", b"x") else { return };
    b.files.clear();
    let at = b.dir.join("图.jpg");
    std::fs::write(&at, photo).unwrap();
    let kb = crate::youzi::knowledge::KbRef { source: 7, path: "图.jpg".into(), library: "生活".into() };
    let allowed = [Allowed { id: "生活/图.jpg".into(), path: at, artifact: None, kb: Some(kb) }];
    let mut step = |tool: &str, args: Value| {
        let mut allowed = allowed.to_vec();
        b.draft.over(&mut allowed);
        let p = plan(&b.c, &b.draft, &[], tool, &args, &b.place, &b.cat).unwrap();
        let out = match call(&b.cat, &p, &allowed, who(), &|| false).unwrap() {
            Called::Done(out) => out,
            other => panic!("{tool}: {other:?}"),
        };
        settle(&b.c, &mut b.draft, &p, &allowed, &out, &b.cat).map(|_| b.draft.staged.clone().unwrap().kb)
    };
    assert!(step("ppt_create", json!({ "name": "vault", "pages": [{ "layout": "仅标题", "fill": [{ "slot": "标题", "text": "x" }] }] })).is_err());
    assert_eq!(step("ppt_create", json!({ "name": "相册", "pages": [{ "layout": "仅标题", "fill": [{ "slot": "标题", "text": "照片" }] }] })).unwrap(), Vec::<i64>::new());
    assert_eq!(step("ppt_object", json!({ "file": "相册.pptx", "edits": [{ "action": "add", "page": 1, "object": { "box": [10, 25, 50, 60], "picture": { "src": "生活/图.jpg", "alt": "照片" } } }] })).unwrap(), [7]);
    assert_eq!(step("ppt_edit", json!({ "file": "相册.pptx", "edits": [{ "action": "set_notes", "page": 1, "text": "备注" }] })).unwrap(), [7]);
}

/// A new file made from an attachment is named after it, not after Pomelo's copy.
#[test]
fn a_new_file_takes_the_attachments_name() {
    let a = |id: &str, path: &str, artifact| Allowed { id: id.into(), path: PathBuf::from(path), artifact, kb: None };
    let list = [a("门牌.png", "/x/youzi-files/e98bddaaa9222aab489d8cb6.png", Some(1)), a("口述.m4a", "/x/youzi-files/edc9aa0bcf974565c3ab5d3b.m4a", Some(2)), a("生活/图.png", "/y/图.png", None)];
    assert_eq!(as_named("e98bddaaa9222aab489d8cb6.png", &list), "门牌.png");
    assert_eq!(as_named("edc9aa0bcf974565c3ab5d3b-0-2000.wav", &list), "口述-0-2000.wav");
    assert_eq!(as_named("图.png", &list), "图.png");
    assert_eq!(as_named("新合同-对比.docx", &list), "新合同-对比.docx");
}

#[test]
fn ppt_create_then_chart_and_object_land_together() {
    let Some(mut b) = direct("ppt-new", "空.txt", b"x") else { return };
    b.files.clear();
    assert!(b.propose("ppt_create", json!({ "name": "趋势", "pages": [{ "layout": "仅标题", "fill": [{ "slot": "标题", "text": "月度变化" }] }] })).unwrap().1);
    assert!(b.propose("ppt_chart", json!({ "file": "趋势", "edits": [{ "action": "add", "page": 1, "box": [5, 25, 50, 65], "chart": { "type": "column", "data": [["", "销量"], ["三月", "12"], ["四月", "18"]] } }] })).unwrap().1);
    assert!(b.propose("ppt_object", json!({ "file": "趋势.pptx", "edits": [{ "action": "add", "page": 1, "object": { "box": [60, 25, 35, 30], "shape": "rect", "text": "销量上升" } }] })).unwrap().1);
    let card = b.land().unwrap();
    assert_eq!((card.kind.as_str(), card.state.as_str()), ("new-ppt", "written"));
    assert_eq!(Path::new(&card.path), b.place.desktop.join("趋势.pptx"));
    let saved = std::fs::read(&card.path).unwrap();
    let slide = String::from_utf8(unzip(&saved, "ppt/slides/slide1.xml")).unwrap();
    assert!(slide.contains("月度变化") && slide.contains("销量上升") && slide.contains("c:chart"), "{slide}");
    assert_eq!(b.undo(false).unwrap(), fileundo::Undone::Done);
}

#[test]
fn ppt_attachment_writes_and_undoes_but_open_waits() {
    let (_, deck) = engine_ppt::samples::all().into_iter().find(|(n, _)| *n == "report.pptx").unwrap();
    let args = json!({ "file": "年度报告.pptx", "edits": [{ "action": "set_text", "page": 4, "id": "2", "expect": "潮滩过程", "text": "潮滩过程与沉积" }] });
    let Some(mut b) = direct("ppt-change", "年度报告.pptx", &deck) else { return };
    assert!(b.propose("ppt_edit", args.clone()).unwrap().1);
    assert_eq!(b.original(), deck);
    let card = b.land().unwrap();
    assert_eq!((card.kind.as_str(), card.state.as_str()), ("ppt", "written"));
    assert!(crate::youzi::office::pptx_slides(&b.original()).unwrap()[3].contains("潮滩过程与沉积"));
    assert_eq!(b.undo(false).unwrap(), fileundo::Undone::Done);
    assert_eq!(b.original(), deck);

    let mut b = direct("ppt-open", "年度报告.pptx", &deck).unwrap();
    std::fs::write(b.dir.join("~$年度报告.pptx"), b"lock").unwrap();
    b.place = b.place.clone().running(&["com.microsoft.Powerpoint"]);
    assert!(b.propose("ppt_edit", args).unwrap().1);
    assert_eq!(b.card().held.as_deref(), Some(fileundo::OPEN));
    assert!(b.land().is_none());
    assert_eq!(b.write(&b.all()).unwrap_err(), "先关 PowerPoint");
    assert_eq!(b.original(), deck);
}
