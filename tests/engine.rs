use chrono::NaiveDate;
use bookish::{alarms, money};
use bookish::db::*;
use bookish::reports::{self, Filter, Report};
use bookish::voucher::*;
use bookish::ui::forms;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

static N: AtomicU32 = AtomicU32::new(0);

struct T { db: Db, dir: PathBuf, item: i64, cust: i64, supp: i64 }
impl Drop for T {
    fn drop(&mut self) {
        drop(std::mem::replace(&mut self.db.conn, rusqlite::Connection::open_in_memory().unwrap()));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate { NaiveDate::from_ymd_opt(y, m, d).unwrap() }

fn setup() -> T {
    let dir = std::env::temp_dir().join(format!("easyacc_{}_{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut db = Db::create(&dir.join("t.db"), &Company { name: "Test Co".into(), state: "09".into(), books_from: day(2025, 4, 1), ..Default::default() }).unwrap();
    let g = |db: &Db, n: &str| db.groups().unwrap().iter().find(|g| g.name == n).unwrap().id;
    let (dg, cg) = (g(&db, "Sundry Debtors"), g(&db, "Sundry Creditors"));
    let cust = db.save_account(&Account { name: "Ravi".into(), group_id: dg, state: "09".into(), ..Default::default() }).unwrap();
    let supp = db.save_account(&Account { name: "Mill".into(), group_id: cg, state: "07".into(), ..Default::default() }).unwrap();
    let item = db.save_item(&Item { name: "Soap".into(), group_id: 1, unit_id: 1, hsn: "3401".into(), tax: 1800, opening_qty: 10_000, opening_value: 100_000, ..Default::default() }).unwrap();
    T { db, dir, item, cust, supp }
}

fn bill(t: &T, v: VType, date: NaiveDate, qty: i64, rate: i64) -> Draft {
    let sale = v.is_sale();
    Draft { party_id: if sale { t.cust } else { t.supp }, place: if sale { "09" } else { "07" }.into(), godown_id: 1,
        stype: if sale { "Local-ItemWise" } else { "Central-ItemWise" }.into(),
        lines: vec![Line { item_id: t.item, qty: qty * 1000, rate: rate * 100, disc: 0, tax: 1800, alt: None }], ..Draft::new(v, date) }
}

fn cash(t: &T, v: VType, date: NaiveDate, party: i64, amt: i64, bills: Vec<(i64, i64)>) -> Draft {
    let s = if v == VType::Receipt { 1 } else { -1 };
    let e = |account_id, amount| Entry { account_id, amount, note: String::new() };
    Draft { entries: vec![e(t.db.sys_account("cash").unwrap(), s * amt), e(party, -s * amt)], bills, ..Draft::new(v, date) }
}

fn put(t: &mut T, f: impl Fn(&T) -> Draft) -> Result<i64, String> {
    let d = f(t);
    save(&mut t.db, &d)
}

fn balanced(t: &T, to: NaiveDate) {
    let p = reports::position(&t.db, to).unwrap();
    assert_eq!(p.assets, p.liabilities, "balance sheet on {to}");
    assert_eq!(p.trial.iter().map(|x| x.2).sum::<i64>(), 0, "trial balance on {to}");
}

#[test]
fn books_balance_across_years_with_known_profit() {
    let mut t = setup();
    put(&mut t, |t| bill(t, VType::Purchase, day(2025, 5, 1), 10, 200)).unwrap();
    let s = put(&mut t, |t| bill(t, VType::Sales, day(2025, 6, 1), 5, 300)).unwrap();
    let r = reports::results(&t.db, day(2025, 4, 1), day(2026, 3, 31)).unwrap();
    assert_eq!((r.opening_stock, r.closing_stock, r.net), (100_000, 225_000, 75_000));
    balanced(&t, day(2025, 5, 15));
    balanced(&t, day(2026, 3, 31));
    put(&mut t, |t| bill(t, VType::Sales, day(2026, 4, 2), 5, 300)).unwrap();
    let mut ret = convert(&t.db, s, VType::SalesReturn, day(2026, 4, 3)).unwrap();
    ret.lines[0].qty = 1000;
    save(&mut t.db, &ret).unwrap();
    balanced(&t, day(2026, 4, 30));
    let p = reports::position(&t.db, day(2026, 4, 30)).unwrap();
    assert_eq!(p.prior, 75_000);
    let r = reports::results(&t.db, day(2026, 4, 1), day(2026, 4, 30)).unwrap();
    assert_eq!(p.current, r.net);
    assert_eq!(r.net, 60_000);
}

#[test]
fn gst_splits_by_place_and_inclusive_adds_back() {
    let l = Line { item_id: 1, qty: 1000, rate: 11_800, disc: 0, tax: 1800, alt: None };
    let a = line_amounts(&l, true, false);
    assert_eq!((a.taxable, a.cgst, a.sgst, a.igst), (10_000, 900, 900, 0));
    let b = line_amounts(&l, false, true);
    assert_eq!((b.taxable, b.igst), (11_800, 2_124));
    for rate in 1..500 {
        let l = Line { rate, disc: 333, ..l.clone() };
        for inter in [true, false] {
            let a = line_amounts(&l, true, inter);
            assert_eq!(a.taxable + a.tax(), rate - bookish::money::mul_div(rate, 333, 10_000));
            assert_eq!(a.cgst, a.sgst);
        }
    }
}

#[test]
fn bills_settle_and_protect_their_dependents() {
    let mut t = setup();
    let s = put(&mut t, |t| bill(t, VType::Sales, day(2025, 6, 1), 1, 100)).unwrap();
    assert!(put(&mut t, |t| cash(t, VType::Receipt, day(2025, 6, 2), t.cust, 5_000, vec![(s, 6_000)])).is_err());
    let r = put(&mut t, |t| cash(t, VType::Receipt, day(2025, 6, 2), t.cust, 5_000, vec![(s, 5_000)])).unwrap();
    assert_eq!(pending_bills(&t.db, t.cust, VType::Sales, 0, day(2025, 6, 3)).unwrap()[0].pending, 6_800);
    assert!(delete(&mut t.db, s).is_err());
    let mut e = load(&t.db, s).unwrap();
    e.lines[0].rate = 1_000;
    assert!(save(&mut t.db, &e).unwrap_err().contains("already settled"));
    delete(&mut t.db, r).unwrap();
    delete(&mut t.db, s).unwrap();
    balanced(&t, day(2025, 6, 30));
}

#[test]
fn challan_moves_stock_once_and_invoice_books_it() {
    let mut t = setup();
    let c = put(&mut t, |t| bill(t, VType::SalesChallan, day(2025, 6, 1), 4, 100)).unwrap();
    let st = |t: &T| { let s = reports::stock(&t.db, day(2025, 6, 30)).unwrap(); (s[0].physical, s[0].book) };
    assert_eq!(st(&t), (6_000, 10_000));
    let d = convert(&t.db, c, VType::Sales, day(2025, 6, 2)).unwrap();
    save(&mut t.db, &d).unwrap();
    assert_eq!(st(&t), (6_000, 6_000));
    assert!(convert(&t.db, c, VType::Sales, day(2025, 6, 2)).is_err());
    assert!(save(&mut t.db, &d).is_err());
    balanced(&t, day(2025, 6, 30));
}

#[test]
fn transfers_move_between_centres_without_changing_value() {
    let mut t = setup();
    let g2 = t.db.save_simple(Simple::Godown, 0, "Shop").unwrap();
    let before = reports::stock_value(&t.db, day(2025, 6, 30)).unwrap();
    put(&mut t, |t| Draft { godown2_id: g2, ..bill(t, VType::StockTransfer, day(2025, 6, 1), 3, 0) }).unwrap();
    assert_eq!((stock_qty(&t.db, t.item, 1, 0).unwrap(), stock_qty(&t.db, t.item, g2, 0).unwrap()), (7_000, 3_000));
    assert_eq!(reports::stock_value(&t.db, day(2025, 6, 30)).unwrap(), before);
}

#[test]
fn bad_entries_are_refused() {
    let mut t = setup();
    let mut j = cash(&t, VType::Receipt, day(2025, 6, 2), t.cust, 5_000, vec![]);
    j.entries[0].amount = 4_000;
    assert!(save(&mut t.db, &j).unwrap_err().contains("differ"));
    assert!(put(&mut t, |t| cash(t, VType::Contra, day(2025, 6, 2), t.cust, 5_000, vec![])).is_err());
    assert!(put(&mut t, |t| bill(t, VType::Sales, day(2025, 3, 31), 1, 100)).unwrap_err().contains("books start"));
    let mut d = bill(&t, VType::Sales, day(2025, 6, 1), 1, 100);
    d.number = "A-1".into();
    let id = save(&mut t.db, &d).unwrap();
    assert!(save(&mut t.db, &d).unwrap_err().contains("already used"));
    let mut c = t.db.company().unwrap();
    c.freeze = Some(day(2025, 6, 30));
    t.db.save_company(&c).unwrap();
    assert!(delete(&mut t.db, id).unwrap_err().contains("frozen"));
    assert!(t.db.conn.execute("DELETE FROM audit", []).is_err());
    assert!(t.db.delete_account(t.cust).unwrap_err().contains("in use"));
}

fn stock_alarm(t: &mut T) {
    t.db.save_settings("Warning Alarms", &[("alarm_negstock".into(), "1".into())]).unwrap();
}

#[test]
fn numbers_restart_each_year_and_warnings_show() {
    let mut t = setup();
    let a = put(&mut t, |t| bill(t, VType::Sales, day(2025, 6, 1), 1, 100)).unwrap();
    let b = put(&mut t, |t| bill(t, VType::Sales, day(2026, 4, 1), 1, 100)).unwrap();
    let n = |t: &T, i| load(&t.db, i).unwrap().number;
    assert!(n(&t, a) == "1/2025-26" && n(&t, b) == "1/2026-27");
    assert!(n(&t, a).len() <= 16);
    let big = bill(&t, VType::Sales, day(2026, 4, 2), 50, 100);
    let i = item_of(&t, big.lines[0].item_id);
    assert!(warnings(&t.db, &big).unwrap().iter().all(|w| !w.contains("negative")) && alarms::stock(&t.db, &big, &i).unwrap().is_none(), "No Action says nothing");
    stock_alarm(&mut t);
    assert!(alarms::stock(&t.db, &big, &i).unwrap().unwrap().text.contains("negative"));
}

#[test]
fn every_report_and_print_runs_and_matches_width() {
    let mut t = setup();
    let mut c = t.db.accounts().unwrap().into_iter().find(|a| a.id == t.cust).unwrap();
    c.print_name = "<script>x</script>".into();
    t.db.save_account(&c).unwrap();
    let s = put(&mut t, |t| bill(t, VType::Sales, day(2025, 6, 1), 2, 100)).unwrap();
    put(&mut t, |t| bill(t, VType::Purchase, day(2025, 6, 1), 2, 50)).unwrap();
    put(&mut t, |t| bill(t, VType::SalesOrder, day(2025, 6, 1), 2, 50)).unwrap();
    let group_id = t.db.bank_groups().unwrap()[0];
    let bank = t.db.save_account(&Account { name: "Main Bank".into(), group_id, ..Default::default() }).unwrap();
    let f = Filter { from: day(2025, 4, 1), to: day(2026, 3, 31), account: t.cust, item: t.item, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() };
    for r in Report::ALL {
        let f = if r.bank() || *r == Report::CashBook { Filter { account: bank, ..f.clone() } } else { f.clone() };
        let x = reports::run(&t.db, *r, &f).unwrap_or_else(|e| panic!("{}: {e}", r.title()));
        assert!(x.rows.iter().all(|w| w.cells.len() == x.columns.len()), "{}", r.title());
        x.csv();
    }
    let l = reports::run(&t.db, Report::Ledger, &f).unwrap();
    assert_eq!(l.rows[1].cells[3..], ["Sales", "236.00", "", "236.00 Dr"]);
    let h = bookish::print::invoice(&t.db, s).unwrap();
    assert!(h.contains("236.00") && !h.contains("<script>"));
}

#[test]
fn backup_restores_as_a_new_company() {
    let mut t = setup();
    put(&mut t, |t| bill(t, VType::Sales, day(2025, 6, 1), 2, 100)).unwrap();
    let b = t.db.backup(&t.dir.join("bk")).unwrap();
    let r = Db::restore_copy(&b, &t.dir).unwrap();
    let db = Db::open(&r).unwrap();
    assert_eq!(db.conn.query_row("SELECT count(*) FROM voucher", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    let again = Db::restore_copy(&b, &t.dir).unwrap();
    assert_ne!(r, again);
    assert!(r.exists() && again.exists());
}

#[test]
fn gstin_check_digit() {
    assert!(check_gstin("27AAPFU0939F1ZV").is_ok());
    assert!(check_gstin("27AAPFU0939F1ZW").is_err());
    assert!(check_gstin("27AAPFU0939F1é").is_err());
}

#[test]
fn sample_bill_matches_the_reference_figures() {
    let mut t = setup();
    let mut d = bill(&t, VType::Sales, day(2025, 4, 1), 4, 150);
    d.lines[0].disc = 1000;
    let inv = save(&mut t.db, &d).unwrap();
    let total: i64 = t.db.conn.query_row("SELECT total FROM voucher WHERE id=?", [inv], |r| r.get(0)).unwrap();
    assert_eq!(total, 63_720);
    put(&mut t, |t| cash(t, VType::Receipt, day(2025, 4, 1), t.cust, 30_000, vec![(inv, 30_000)])).unwrap();
    let p = reports::position_with(&t.db, day(2025, 4, 1), false).unwrap();
    assert_eq!((p.current, p.assets, p.liabilities), (54_000, 63_720, 63_720));
    assert_eq!(reports::stock_value(&t.db, day(2025, 4, 1)).unwrap(), 60_000);
    assert_eq!(balance(&t.db, t.cust, 0).unwrap(), 33_720);
}

#[test]
fn tax_type_must_match_the_party_state() {
    let t = setup();
    let mut db = Db::open(&t.db.path).unwrap();
    let mut d = bill(&t, VType::Sales, day(2025, 6, 1), 1, 100);
    d.stype = "Central-ItemWise".into();
    assert!(save(&mut db, &d).unwrap_err().contains("Local"));
    d.stype = "Local-Exempt".into();
    assert!(save(&mut db, &d).unwrap_err().contains("does not match"));
    d.lines[0].tax = tax_rate(&d.stype, 1800);
    let off = db.sundries().unwrap().into_iter().find(|s| s.name == "Rounded Off (-)").unwrap();
    d.sundries = vec![(off.id, 50)];
    assert!(save(&mut db, &d).is_err());
    d.sundries = vec![(off.id, -50)];
    save(&mut db, &d).unwrap();
    balanced(&t, day(2025, 6, 30));
}

#[test]
fn stock_vouchers_move_the_right_stock() {
    let mut t = setup();
    let raw = t.db.save_item(&Item { name: "Oil".into(), group_id: 1, unit_id: 1, opening_qty: 20_000, opening_value: 40_000, ..Default::default() }).unwrap();
    let on = day(2025, 6, 1);
    let st = |t: &T, i: i64| { let s = reports::stock(&t.db, day(2025, 6, 30)).unwrap(); let r = s.iter().find(|s| s.id == i).unwrap(); (r.physical, r.book) };
    let ln = |item_id, qty, rate| Line { item_id, qty, rate, ..Default::default() };
    let one = Draft { godown_id: 1, lines: vec![ln(t.item, 5_000, 0)], ..Draft::new(VType::Production, on) };
    assert!(save(&mut t.db, &one).unwrap_err().contains("both"));
    let d = Draft { lines: vec![ln(t.item, 5_000, 2_000), ln(raw, -4_000, 0)], ..one.clone() };
    save(&mut t.db, &d).unwrap();
    assert_eq!((st(&t, t.item), st(&t, raw)), ((15_000, 15_000), (16_000, 16_000)));
    let d = Draft { vtype: VType::PhysicalStock, lines: vec![ln(raw, 0, 0), ln(t.item, 14_000, 0)], ..one.clone() };
    let p = save(&mut t.db, &d).unwrap();
    assert_eq!((st(&t, t.item), st(&t, raw)), ((14_000, 14_000), (0, 0)));
    let again = load(&t.db, p).unwrap();
    save(&mut t.db, &again).unwrap();
    assert_eq!(st(&t, t.item), (14_000, 14_000));
    let mut m = bill(&t, VType::MaterialIssued, on, 2, 0);
    m.vtype = VType::MaterialIssued;
    save(&mut t.db, &m).unwrap();
    assert_eq!(st(&t, t.item), (12_000, 14_000));
    let b = Bom { name: "Soap mix".into(), item_id: t.item, qty: 10_000, lines: vec![(raw, 4_000)], ..Default::default() };
    let id = t.db.save_bom(&b).unwrap();
    assert_eq!(t.db.boms().unwrap()[0], Bom { id, ..b.clone() });
    assert!(t.db.save_bom(&Bom { name: "Bad".into(), lines: vec![(t.item, 1)], ..b }).is_err());
    balanced(&t, day(2025, 6, 30));
}

#[test]
fn extra_details_and_options_are_kept() {
    let mut t = setup();
    let mut a = t.db.accounts().unwrap().into_iter().find(|a| a.id == t.cust).unwrap();
    a.extra.insert("IT PAN".into(), "ABCDE\t1234\nF".into());
    t.db.save_account(&a).unwrap();
    let b = t.db.accounts().unwrap().into_iter().find(|a| a.id == t.cust).unwrap();
    assert_eq!(b.extra["IT PAN"], "ABCDE 1234 F");
    t.db.set_options(&[("godown".into(), true)]).unwrap();
    assert!(t.db.option("godown") && !t.db.option("orders"));
}

#[test]
fn an_older_company_file_is_copied_then_upgraded_with_its_data() {
    let dir = std::env::temp_dir().join(format!("easyacc_up_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("old.db");
    let company = bookish::db::Company { name: "Old".into(), state: "09".into(), books_from: chrono::NaiveDate::from_ymd_opt(2026, 4, 1).unwrap(), ..Default::default() };
    let db = Db::create(&path, &company).unwrap();
    db.conn.execute_batch("INSERT INTO item(name,group_id,unit_id,tax,extra) VALUES('A',1,1,1200,''),('B',1,1,0,'Tax Category'||char(9)||'Exempt'),('C',1,1,1800,'Item Description'||char(9)||'Exempt');
        ALTER TABLE voucher DROP COLUMN series_id; DROP TABLE voucher_series; DROP TABLE clearing; DROP TABLE old_cheque; DROP TABLE ref_adj; DROP TABLE bill_ref; ALTER TABLE item DROP COLUMN tax_category_id; DROP TABLE tax_category; ALTER TABLE bill_sundry DROP COLUMN before_tax; ALTER TABLE sundry DROP COLUMN before_tax; ALTER TABLE item DROP COLUMN alt_unit_id; ALTER TABLE item DROP COLUMN factor; ALTER TABLE item DROP COLUMN con_type; ALTER TABLE item DROP COLUMN sale_on; ALTER TABLE item DROP COLUMN purc_on; ALTER TABLE item DROP COLUMN alt_sale; ALTER TABLE item DROP COLUMN alt_min; ALTER TABLE item DROP COLUMN alt_purc; ALTER TABLE item DROP COLUMN def_sale; ALTER TABLE item DROP COLUMN def_purc; ALTER TABLE voucher_item DROP COLUMN qty_x; ALTER TABLE voucher_item DROP COLUMN unit_id; ALTER TABLE voucher_item DROP COLUMN typed; ALTER TABLE voucher_item DROP COLUMN num; ALTER TABLE voucher_item DROP COLUMN den; ALTER TABLE stock DROP COLUMN physical_x; ALTER TABLE stock DROP COLUMN book_x; ALTER TABLE stock DROP COLUMN cost_x; ALTER TABLE item DROP COLUMN min_level; DROP TABLE price_level; PRAGMA user_version=1;").unwrap();
    drop(db);
    for _ in 0..2 {
        let db = Db::open(&path).unwrap();
        let mut q = db.conn.prepare("SELECT i.name||':'||t.kind||':'||t.rate||':'||t.name FROM item i JOIN tax_category t ON t.id=i.tax_category_id ORDER BY i.name").unwrap();
        let got: Vec<String> = q.query_map([], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
        assert_eq!(got, ["A:taxable:1200:GST 12%", "B:exempt:0:Exempt", "C:taxable:1800:GST 18%"]);
    }
    let copies: Vec<PathBuf> = std::fs::read_dir(dir.join("Backups")).unwrap().map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("old_before_upgrade_")).collect();
    assert_eq!(copies.len(), 1, "{copies:?}");
    let kept = rusqlite::Connection::open(&copies[0]).unwrap();
    assert_eq!(kept.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    drop(kept);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn series(t: &mut T, v: VType, name: &str, prefix: &str, suffix: &str, start: i64, digits: i64) -> Result<i64, String> {
    t.db.save_series(&Series { id: 0, vtype: v, name: name.into(), prefix: prefix.into(), suffix: suffix.into(), start, digits, rules: Rules::default() })
}

fn sold(t: &mut T, sid: i64, date: NaiveDate) -> (i64, String) {
    let id = put(t, |t| Draft { series_id: sid, ..bill(t, VType::Sales, date, 1, 100) }).unwrap();
    (id, load(&t.db, id).unwrap().number)
}

#[test]
fn each_series_numbers_on_its_own() {
    let mut t = setup();
    let ex = series(&mut t, VType::Sales, "Export", "EX/", "/{FY}", 5, 3).unwrap();
    let rt = series(&mut t, VType::Sales, "Retail", "R-", "", 1, 0).unwrap();
    let on = day(2025, 6, 1);
    assert_eq!(sold(&mut t, 0, on).1, "1/2025-26");
    assert_eq!(sold(&mut t, ex, on).1, "EX/005/2025-26");
    let (first, n) = sold(&mut t, ex, on);
    assert_eq!(n, "EX/006/2025-26");
    assert_eq!(load(&t.db, first).unwrap().series_id, ex);
    assert_eq!(sold(&mut t, rt, on).1, "R-1");
    assert_eq!(sold(&mut t, 0, on).1, "2/2025-26");
    assert_eq!(sold(&mut t, ex, day(2026, 4, 1)).1, "EX/001/2026-27");
    assert_eq!(sold(&mut t, 0, day(2026, 4, 1)).1, "1/2026-27");
    assert_eq!(sold(&mut t, rt, day(2026, 4, 1)).1, "R-2");
    assert_eq!(next_number(&t.db.conn, VType::Sales, on, ex).unwrap().1, "EX/007/2025-26");
}

#[test]
fn every_voucher_type_can_have_a_series() {
    let mut t = setup();
    for v in VType::ALL {
        let id = series(&mut t, *v, "Extra", "X/", "", 1, 0).unwrap();
        assert_eq!(next_number(&t.db.conn, *v, day(2025, 6, 1), id).unwrap().1, "X/1", "{}", v.title());
    }
    assert_eq!(t.db.all_series().unwrap().len(), VType::ALL.len());
    assert_eq!(t.db.series(VType::Sales).unwrap().len(), 1);
}

#[test]
fn series_patterns_and_names_are_checked() {
    let mut t = setup();
    let v = VType::Sales;
    let fails = |t: &mut T, name: &str, p: &str, s: &str, start: i64, digits: i64, why: &str| {
        let e = series(t, v, name, p, s, start, digits).unwrap_err();
        assert!(e.contains(why), "{name} {p} {s}: {e}");
    };
    fails(&mut t, " ", "A", "", 1, 0, "Enter the");
    fails(&mut t, "main", "A", "", 1, 0, "Main");
    fails(&mut t, "A", "A B", "", 1, 0, "prefix or suffix");
    fails(&mut t, "A", "", "{MM}", 1, 0, "prefix or suffix");
    fails(&mut t, "A", "A", "", 0, 0, "1 or more");
    fails(&mut t, "A", "A", "", 1, 9, "0 to 8");
    fails(&mut t, "A", "ABCDEFGH/", "/{FY}", 1, 0, "16 characters");
    fails(&mut t, "A", "ABCDEFGHI", "", 1, 8, "16 characters");
    fails(&mut t, "A", "", "/{FY}", 100, 3, "Main");
    series(&mut t, v, "A", "a/", "", 1, 0).unwrap();
    fails(&mut t, "a", "B/", "", 1, 0, "already exists");
    fails(&mut t, "B", "A/", "", 7, 3, "same numbers");
    series(&mut t, VType::Purchase, "A", "a/", "", 1, 0).unwrap();
    series(&mut t, v, "B", "ABCDEFGH/", "", 1, 7).unwrap();
}

#[test]
fn a_long_running_series_stops_at_sixteen_characters() {
    let mut t = setup();
    let id = series(&mut t, VType::Sales, "Long", "ABCDEFGHIJKLMNO", "", 9, 0).unwrap();
    assert_eq!(sold(&mut t, id, day(2025, 6, 1)).1, "ABCDEFGHIJKLMNO9");
    let e = put(&mut t, |t| Draft { series_id: id, ..bill(t, VType::Sales, day(2025, 6, 1), 1, 100) }).unwrap_err();
    assert!(e.contains("16 characters"), "{e}");
}

#[test]
fn a_saved_voucher_keeps_its_series_and_number() {
    let mut t = setup();
    let ex = series(&mut t, VType::Sales, "Export", "EX/", "", 1, 0).unwrap();
    let other = series(&mut t, VType::Purchase, "Other", "O/", "", 1, 0).unwrap();
    let (id, n) = sold(&mut t, ex, day(2025, 6, 1));
    t.db.save_series(&Series { id: ex, vtype: VType::Sales, name: "Export".into(), prefix: "OUT/".into(), suffix: String::new(), start: 1, digits: 0, rules: Rules::default() }).unwrap();
    let mut d = load(&t.db, id).unwrap();
    d.number.clear();
    save(&mut t.db, &d).unwrap();
    assert_eq!(load(&t.db, id).unwrap().number, n);
    assert_eq!(sold(&mut t, ex, day(2025, 6, 1)).1, "OUT/2");
    d.series_id = 0;
    let e = save(&mut t.db, &d).unwrap_err();
    assert!(e.contains("series of a saved voucher cannot be changed"), "{e}");
    let e = put(&mut t, |t| Draft { series_id: other, ..bill(t, VType::Sales, day(2025, 6, 1), 1, 100) }).unwrap_err();
    assert!(e.contains("Select the series"), "{e}");
    let order = put(&mut t, |t| bill(t, VType::SalesOrder, day(2025, 6, 1), 1, 100)).unwrap();
    assert_eq!(convert(&t.db, order, VType::Sales, day(2025, 6, 1)).unwrap().series_id, 0);
    assert_eq!(convert(&t.db, id, VType::SalesReturn, day(2025, 6, 1)).unwrap().series_id, 0);
}

#[test]
fn only_an_unused_series_can_be_deleted_or_moved() {
    let mut t = setup();
    let used = series(&mut t, VType::Sales, "Used", "U/", "", 1, 0).unwrap();
    let free = series(&mut t, VType::Sales, "Free", "F/", "", 1, 0).unwrap();
    sold(&mut t, used, day(2025, 6, 1));
    let e = t.db.delete_other("voucher_series", used).unwrap_err();
    assert!(e.contains("in use"), "{e}");
    let e = t.db.save_series(&Series { id: used, vtype: VType::Purchase, name: "Used".into(), prefix: "U/".into(), suffix: String::new(), start: 1, digits: 0, rules: Rules::default() }).unwrap_err();
    assert!(e.contains("voucher type cannot change"), "{e}");
    t.db.delete_other("voucher_series", free).unwrap();
    assert_eq!(t.db.series(VType::Sales).unwrap().len(), 1);
    let n: i64 = t.db.conn.query_row("SELECT count(*) FROM audit WHERE action='Delete' AND detail='Free'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);
}

fn category(db: &Db, name: &str) -> TaxCategory {
    db.tax_categories().unwrap().into_iter().find(|c| c.name == name).unwrap()
}

fn soap(t: &T) -> Item {
    t.db.items().unwrap().into_iter().find(|i| i.id == t.item).unwrap()
}

#[test]
fn tax_category_rates_are_checked_and_used_ones_stay() {
    let mut t = setup();
    let new = |kind: &str, rate| TaxCategory { id: 0, name: "X".into(), kind: kind.into(), rate };
    for bad in [new("taxable", 0), new("taxable", 10_001), new("exempt", 500), new("nil", 1), new("none", 1), new("other", 0)] {
        assert!(t.db.save_tax_category(&bad).is_err(), "{bad:?}");
    }
    assert!(t.db.save_tax_category(&TaxCategory { name: "exempt".into(), ..new("exempt", 0) }).unwrap_err().contains("already exists"));
    let nil = t.db.save_tax_category(&TaxCategory { name: "Nil".into(), ..new("nil", 0) }).unwrap();
    t.db.delete_other("tax_category", nil).unwrap();
    let used = category(&t.db, "GST 18%").id;
    assert_eq!(soap(&t).tax_category_id, used);
    assert!(t.db.delete_other("tax_category", used).unwrap_err().contains("in use"));
    let n: i64 = t.db.conn.query_row("SELECT count(*) FROM audit WHERE action='Delete' AND detail='Nil'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);
}

#[test]
fn an_item_takes_its_rate_from_its_tax_category() {
    let mut t = setup();
    let five = category(&t.db, "GST 5%").id;
    t.db.save_item(&Item { tax_category_id: five, tax: 4000, ..soap(&t) }).unwrap();
    assert_eq!((soap(&t).tax_category_id, soap(&t).tax), (five, 500));
    t.db.save_item(&Item { tax_category_id: 0, tax: 0, ..soap(&t) }).unwrap();
    assert_eq!(soap(&t).tax_category_id, category(&t.db, "None").id);
    let e = t.db.save_item(&Item { tax_category_id: 0, tax: 1200, ..soap(&t) }).unwrap_err();
    assert!(e.contains("12%"), "{e}");
    assert!(t.db.save_item(&Item { tax_category_id: 999, ..soap(&t) }).is_err());
}

#[test]
fn a_new_category_rate_reaches_items_but_not_saved_bills() {
    let mut t = setup();
    let s = put(&mut t, |t| bill(t, VType::Sales, day(2025, 6, 1), 1, 100)).unwrap();
    let c = category(&t.db, "GST 18%");
    t.db.save_tax_category(&TaxCategory { rate: 1200, ..c.clone() }).unwrap();
    assert_eq!(soap(&t).tax, 1200);
    assert_eq!(load(&t.db, s).unwrap().lines[0].tax, 1800);
    assert_eq!(forms::to_draft(&t.db, &forms::from_draft(&t.db, &load(&t.db, s).unwrap()).unwrap()).unwrap().lines[0].tax, 1800);

    let exempt = category(&t.db, "Exempt");
    t.db.save_item(&Item { tax_category_id: exempt.id, ..soap(&t) }).unwrap();
    let z = put(&mut t, |t| { let mut d = bill(t, VType::Sales, day(2025, 6, 2), 1, 100); d.lines[0].tax = 0; d }).unwrap();
    t.db.save_tax_category(&TaxCategory { kind: "taxable".into(), rate: 500, ..exempt }).unwrap();
    assert_eq!(soap(&t).tax, 500);
    let again = forms::to_draft(&t.db, &forms::from_draft(&t.db, &load(&t.db, z).unwrap()).unwrap()).unwrap();
    assert_eq!(again.lines[0].tax, 0);
}

#[test]
fn bulk_update_changes_only_edited_items_all_or_nothing() {
    let mut t = setup();
    let oil = t.db.save_item(&Item { name: "Oil".into(), group_id: 1, unit_id: 1, ..Default::default() }).unwrap();
    let (five, old) = (category(&t.db, "GST 5%").id, soap(&t));
    let none = category(&t.db, "None").id;
    let bad = [(t.item, five, "3401".to_string()), (oil, none, "12".to_string())];
    assert!(t.db.update_item_tax(&bad).unwrap_err().contains("Oil"));
    assert_eq!(soap(&t), old);
    let count = |t: &T| -> i64 { t.db.conn.query_row("SELECT count(*) FROM audit", [], |r| r.get(0)).unwrap() };
    let before = count(&t);
    assert_eq!(t.db.update_item_tax(&[(t.item, five, "3401".into()), (oil, none, String::new())]).unwrap(), 1);
    assert_eq!(count(&t), before + 1);
    assert_eq!((soap(&t).tax_category_id, soap(&t).tax), (five, 500));
}

#[test]
fn gst_summary_tells_exempt_from_nil_rated() {
    let mut t = setup();
    let nil = t.db.save_tax_category(&TaxCategory { id: 0, name: "Nil".into(), kind: "nil".into(), rate: 0 }).unwrap();
    let exempt = category(&t.db, "Exempt").id;
    let zero = |t: &mut T, category, qty| {
        t.db.save_item(&Item { tax_category_id: category, ..soap(t) }).unwrap();
        put(t, |t| { let mut d = bill(t, VType::Sales, day(2025, 6, 1), qty, 100); d.lines[0].tax = 0; d }).unwrap();
    };
    zero(&mut t, exempt, 1);
    let second = t.db.save_item(&Item { name: "Salt".into(), group_id: 1, unit_id: 1, tax_category_id: nil, ..Default::default() }).unwrap();
    put(&mut t, |t| { let mut d = bill(t, VType::Sales, day(2025, 6, 1), 2, 100); (d.lines[0].tax, d.lines[0].item_id) = (0, second); d }).unwrap();
    put(&mut t, |t| { let mut d = bill(t, VType::Sales, day(2025, 6, 1), 3, 100); (d.lines[0].tax, d.lines[0].item_id, d.stype) = (0, second, "Local-Exempt".into()); d }).unwrap();
    let f = Filter { from: day(2025, 4, 1), to: day(2025, 6, 30), account: 0, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() };
    let rows = reports::run(&t.db, Report::GstSummary, &f).unwrap().rows;
    let taxable = |n: &str| rows.iter().find(|r| r.cells[0] == n).map(|r| r.cells[1].clone());
    assert_eq!(taxable("Output tax on sales @ 0% (Exempt)").as_deref(), Some("400.00"));
    assert_eq!(taxable("Output tax on sales @ 0% (Nil Rated)").as_deref(), Some("200.00"));
    assert_eq!(taxable("Output tax on sales @ 0%"), None);
    assert!(rows.iter().any(|r| r.cells[0].contains("present tax category")));
}

#[test]
fn the_last_none_category_stays() {
    let c = bookish::db::Company { name: "T".into(), state: "09".into(), books_from: chrono::NaiveDate::from_ymd_opt(2026, 4, 1).unwrap(), ..Default::default() };
    let mut db = Db::create(std::path::Path::new(":memory:"), &c).unwrap();
    let id = db.tax_categories().unwrap().iter().find(|t| t.kind == "none").unwrap().id;
    assert!(db.delete_other("tax_category", id).is_err());
}

#[test]
fn restoring_never_changes_the_backup() {
    let t = setup();
    let bk = t.dir.join("Backups");
    let current = t.db.backup(&bk).unwrap();
    let old = bk.join("old.db");
    std::fs::copy(&current, &old).unwrap();
    let c = rusqlite::Connection::open(&old).unwrap();
    c.execute_batch("ALTER TABLE voucher DROP COLUMN series_id; DROP TABLE voucher_series; DROP TABLE clearing; DROP TABLE old_cheque; DROP TABLE ref_adj; DROP TABLE bill_ref; ALTER TABLE item DROP COLUMN tax_category_id; DROP TABLE tax_category; ALTER TABLE bill_sundry DROP COLUMN before_tax; ALTER TABLE sundry DROP COLUMN before_tax; ALTER TABLE item DROP COLUMN alt_unit_id; ALTER TABLE item DROP COLUMN factor; ALTER TABLE item DROP COLUMN con_type; ALTER TABLE item DROP COLUMN sale_on; ALTER TABLE item DROP COLUMN purc_on; ALTER TABLE item DROP COLUMN alt_sale; ALTER TABLE item DROP COLUMN alt_min; ALTER TABLE item DROP COLUMN alt_purc; ALTER TABLE item DROP COLUMN def_sale; ALTER TABLE item DROP COLUMN def_purc; ALTER TABLE voucher_item DROP COLUMN qty_x; ALTER TABLE voucher_item DROP COLUMN unit_id; ALTER TABLE voucher_item DROP COLUMN typed; ALTER TABLE voucher_item DROP COLUMN num; ALTER TABLE voucher_item DROP COLUMN den; ALTER TABLE stock DROP COLUMN physical_x; ALTER TABLE stock DROP COLUMN book_x; ALTER TABLE stock DROP COLUMN cost_x; ALTER TABLE item DROP COLUMN min_level; DROP TABLE price_level; PRAGMA user_version=1;").unwrap();
    drop(c);
    let before = std::fs::read(&old).unwrap();
    let e = Db::open(&old).err().unwrap();
    assert!(e.contains("Restore"), "{e}");
    assert_eq!(std::fs::read(&old).unwrap(), before);
    let to = Db::restore_copy(&old, &t.dir).unwrap();
    assert_eq!(std::fs::read(&old).unwrap(), before);
    assert_eq!(Db::open(&to).unwrap().tax_categories().unwrap().len(), 5);
    let count = std::fs::read_dir(&bk).unwrap().count();
    assert_eq!(count, 2, "restoring adds nothing to the backups");

    let odd = bk.join("odd.db");
    std::fs::copy(&current, &odd).unwrap();
    rusqlite::Connection::open(&odd).unwrap().execute_batch("PRAGMA user_version=15;").unwrap();
    let text = bk.join("text.db");
    std::fs::write(&text, "not a database").unwrap();
    for bad in [odd, text] {
        let before = std::fs::read(&bad).unwrap();
        assert!(Db::restore_copy(&bad, &t.dir).is_err());
        assert_eq!(std::fs::read(&bad).unwrap(), before);
        let stem = bad.file_stem().unwrap().to_string_lossy().to_string();
        assert!(std::fs::read_dir(&t.dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with(&format!("{stem}_restored"))), "{stem}");
    }
}

#[test]
fn changing_the_type_keeps_one_none_category() {
    let mut t = setup();
    let none = category(&t.db, "None");
    let e = t.db.save_tax_category(&TaxCategory { kind: "exempt".into(), ..none.clone() }).unwrap_err();
    assert_eq!(e, t.db.delete_other("tax_category", none.id).unwrap_err());
    assert_eq!(category(&t.db, "None").kind, "none");
    t.db.save_tax_category(&TaxCategory { name: "No tax".into(), ..none.clone() }).unwrap();
    t.db.save_tax_category(&TaxCategory { id: 0, name: "Other".into(), kind: "none".into(), rate: 0 }).unwrap();
    t.db.save_tax_category(&TaxCategory { kind: "exempt".into(), ..none }).unwrap();
}

#[test]
fn the_start_number_applies_once_and_only_fy_series_restart() {
    let mut t = setup();
    let plain = series(&mut t, VType::Sales, "Plain", "P-", "", 101, 0).unwrap();
    let yearly = series(&mut t, VType::Sales, "Yearly", "{FY}/", "", 50, 0).unwrap();
    let on = day(2025, 6, 1);
    let (first, n) = sold(&mut t, plain, on);
    assert_eq!(n, "P-101");
    assert_eq!(sold(&mut t, plain, on).1, "P-102");
    delete(&mut t.db, first).unwrap();
    assert_eq!(sold(&mut t, plain, day(2026, 4, 1)).1, "P-103");
    assert_eq!(sold(&mut t, plain, day(2027, 4, 1)).1, "P-104");
    assert_eq!(sold(&mut t, yearly, on).1, "2025-26/50");
    assert_eq!(sold(&mut t, yearly, on).1, "2025-26/51");
    assert_eq!(sold(&mut t, yearly, day(2026, 4, 1)).1, "2026-27/1");
    assert_eq!(sold(&mut t, yearly, day(2026, 4, 1)).1, "2026-27/2");
}

const PCS: i64 = 1;
const DOZEN: i64 = 4;

fn boxed(t: &mut T, name: &str, main: i64, alt: AltUnit, qty: i64, value: i64) -> i64 {
    t.db.set_options(&[("altunit".into(), true)]).unwrap();
    t.db.save_item(&Item { name: name.into(), group_id: 1, unit_id: main, tax: 1800, opening_qty: qty * 1000, opening_value: value * 100, alt: Some(alt), ..Default::default() }).unwrap()
}
fn dozens() -> AltUnit { AltUnit { unit_id: DOZEN, factor: 12_000, main_per_alt: true, sale_on: 2, sale_price: 11_000, ..Default::default() } }
fn pieces() -> AltUnit { AltUnit { unit_id: PCS, factor: 12_000, ..Default::default() } }
fn item_of(t: &T, id: i64) -> Item { t.db.items().unwrap().into_iter().find(|i| i.id == id).unwrap() }
fn sold_line(t: &T, item_id: i64, unit: i64, qty: i64, rate: i64) -> Line {
    Line { item_id, qty, rate, disc: 0, tax: 1800, alt: item_of(t, item_id).conversion(unit) }
}
fn of(t: &T, v: VType, d: u32, lines: Vec<Line>) -> Draft { Draft { lines, ..bill(t, v, day(2025, 6, d), 1, 1) } }
fn stocked(t: &T, item: i64) -> reports::StockRow { reports::stock(&t.db, day(2026, 3, 31)).unwrap().into_iter().find(|s| s.id == item).unwrap() }
fn status(t: &T, show: reports::Show, item: &str) -> Vec<String> {
    let f = Filter { from: day(2025, 4, 1), to: day(2026, 3, 31), account: 0, item: 0, stock: true, bank: Default::default(), show, prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() };
    reports::run(&t.db, Report::StockStatus, &f).unwrap().rows.into_iter().find(|r| r.cells[0] == item).unwrap().cells
}

#[test]
fn five_dozen_and_two_pieces_price_from_the_chosen_unit() {
    let mut t = setup();
    let pen = boxed(&mut t, "Pen", PCS, dozens(), 120, 960);
    let soap = boxed(&mut t, "Bar", PCS, AltUnit { sale_on: 1, sale_price: 9_600, ..dozens() }, 0, 0);
    let l = sold_line(&t, pen, DOZEN, 5_000, 11_000);
    let id = put(&mut t, |t| of(t, VType::Sales, 1, vec![l.clone()])).unwrap();
    let total: i64 = t.db.conn.query_row("SELECT total FROM voucher WHERE id=?", [id], |r| r.get(0)).unwrap();
    assert_eq!((line_amounts(&l, false, false).taxable, total, stocked(&t, pen).book), (55_000, 64_900, 60_000));
    assert_eq!(load(&t.db, id).unwrap().lines, [l]);
    let i = item_of(&t, soap);
    assert_eq!((i.price(PCS, true), i.price(DOZEN, true), i.sale_price), (800, 9_600, 800));
    assert_eq!(line_amounts(&sold_line(&t, soap, PCS, 2_000, i.price(PCS, true)), false, false).taxable, 1_600);
    let main = boxed(&mut t, "Cup", PCS, AltUnit { sale_on: 0, ..dozens() }, 0, 0);
    t.db.save_item(&Item { sale_price: 800, ..item_of(&t, main) }).unwrap();
    assert_eq!(item_of(&t, main).price(DOZEN, true), 9_600);
}

#[test]
fn loose_pieces_show_as_dozens_without_drift() {
    let mut t = setup();
    let pen = boxed(&mut t, "Pen", PCS, dozens(), 120, 960);
    put(&mut t, |t| of(t, VType::Purchase, 1, vec![sold_line(t, pen, PCS, 5_000, 800), sold_line(t, pen, PCS, 5_000, 800)])).unwrap();
    assert_eq!((stocked(&t, pen).book, stocked(&t, pen).value), (130_000, 104_000));
    assert_eq!(status(&t, reports::Show::Main, "Pen")[1..4], ["Pcs.", "130", "130"]);
    assert_eq!(status(&t, reports::Show::Alt, "Pen")[1..4], ["Dozen", "10.833", "10.833"]);
    assert_eq!(status(&t, reports::Show::Both, "Pen")[1..4], ["Pcs.", "130", "130"]);
    assert_eq!(status(&t, reports::Show::Both, "Pen")[6..9], ["Dozen", "10.833", "10.833"]);
    assert_eq!(status(&t, reports::Show::Compound, "Pen")[2], "10 Dozen + 10 Pcs.");
    assert_eq!(status(&t, reports::Show::Alt, "Soap")[1..3], ["Pcs.", "10"]);
    assert!(status(&t, reports::Show::Both, "Soap")[6..10].iter().all(String::is_empty));
    put(&mut t, |t| of(t, VType::Sales, 2, vec![sold_line(t, pen, PCS, 152_000, 800)])).unwrap();
    assert_eq!(status(&t, reports::Show::Compound, "Pen")[2], "-(1 Dozen + 10 Pcs.)");
}

#[test]
fn twelve_single_pieces_use_up_one_dozen_exactly() {
    let mut t = setup();
    let egg = boxed(&mut t, "Egg", DOZEN, pieces(), 1, 120);
    assert_eq!(item_of(&t, egg).conversion(PCS).map(|a| (a.num, a.den)), Some((1, 12)));
    stock_alarm(&mut t);
    let i = item_of(&t, egg);
    for n in 1..=12 {
        let id = put(&mut t, |t| of(t, VType::Sales, n, vec![sold_line(t, egg, PCS, 1_000, 1_000)])).unwrap();
        assert!(alarms::stock(&t.db, &load(&t.db, id).unwrap(), &i).unwrap().is_none(), "{n}");
    }
    let more = of(&t, VType::Sales, 13, vec![sold_line(&t, egg, PCS, 1_000, 1_000)]);
    assert!(alarms::stock(&t.db, &more, &i).unwrap().is_some());
    let s = stocked(&t, egg);
    assert_eq!((s.physical, s.book, s.value), (0, 0, 0));
    assert_eq!((stock_qty(&t.db, egg, 1, 0).unwrap(), status(&t, reports::Show::Compound, "Egg")[2].clone()), (0, "0 Pcs.".to_string()));
    put(&mut t, |_| Draft { lines: vec![Line { item_id: egg, qty: 2_000, ..Default::default() }], godown_id: 1, ..Draft::new(VType::PhysicalStock, day(2025, 7, 1)) }).unwrap();
    assert_eq!(stocked(&t, egg).book, 2_000);
    balanced(&t, day(2025, 7, 31));
}

#[test]
fn an_order_in_dozen_delivered_in_pieces_leaves_the_right_pending() {
    let mut t = setup();
    let pen = boxed(&mut t, "Pen", PCS, dozens(), 120, 960);
    let order = put(&mut t, |t| of(t, VType::SalesOrder, 1, vec![sold_line(t, pen, DOZEN, 2_000, 11_400)])).unwrap();
    let mut d = convert(&t.db, order, VType::SalesChallan, day(2025, 6, 2)).unwrap();
    assert_eq!((d.lines[0].qty, d.lines[0].alt.map(|a| a.unit_id)), (2_000, Some(DOZEN)));
    d.lines = vec![sold_line(&t, pen, PCS, 5_000, 950)];
    save(&mut t.db, &d).unwrap();
    let f = Filter { from: day(2025, 4, 1), to: day(2025, 6, 30), account: 0, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() };
    let pending = reports::run(&t.db, Report::PendingOrders, &f).unwrap();
    let row = &pending.rows.iter().find(|r| r.cells[1] == "Sales Order").unwrap().cells;
    assert_eq!(row[5..], ["24", "19", "Pcs."]);
    let rest = convert(&t.db, order, VType::Sales, day(2025, 6, 3)).unwrap();
    assert_eq!((rest.lines[0].qty, rest.lines[0].alt, rest.lines[0].rate), (19_000, None, 950));
    let egg = boxed(&mut t, "Egg", DOZEN, pieces(), 5, 600);
    let order = put(&mut t, |t| of(t, VType::SalesOrder, 4, vec![sold_line(t, egg, DOZEN, 1_000, 12_000)])).unwrap();
    let mut d = convert(&t.db, order, VType::SalesChallan, day(2025, 6, 5)).unwrap();
    d.lines = vec![sold_line(&t, egg, PCS, 1_000, 1_000)];
    save(&mut t.db, &d).unwrap();
    let rest = convert(&t.db, order, VType::Sales, day(2025, 6, 6)).unwrap();
    assert_eq!((rest.lines[0].qty, rest.lines[0].alt.map(|a| a.unit_id), rest.lines[0].rate), (11_000, Some(PCS), 1_000));
}

#[test]
fn returns_and_production_cost_pieces_of_a_dozen_item() {
    let mut t = setup();
    let egg = boxed(&mut t, "Egg", DOZEN, pieces(), 0, 0);
    let p = put(&mut t, |t| of(t, VType::Purchase, 1, vec![sold_line(t, egg, PCS, 24_000, 1_000)])).unwrap();
    assert_eq!((stocked(&t, egg).book, stocked(&t, egg).value), (2_000, 24_000));
    let mut back = convert(&t.db, p, VType::PurchaseReturn, day(2025, 6, 2)).unwrap();
    back.lines[0].qty = 6_000;
    save(&mut t.db, &back).unwrap();
    assert_eq!((stocked(&t, egg).book, stocked(&t, egg).value), (1_500, 18_000));
    let box_of = boxed(&mut t, "Tray", PCS, dozens(), 0, 0);
    let used = Line { qty: -6_000, rate: 0, ..sold_line(&t, egg, PCS, 6_000, 0) };
    let made = sold_line(&t, box_of, DOZEN, 1_000, 0);
    let id = put(&mut t, |_| Draft { godown_id: 1, lines: vec![made.clone(), used.clone()], ..Draft::new(VType::Production, day(2025, 6, 3)) }).unwrap();
    assert_eq!(load(&t.db, id).unwrap().lines[0].rate, 6_000);
    assert_eq!((stocked(&t, egg).book, stocked(&t, box_of).book, stocked(&t, box_of).value), (1_000, 12_000, 6_000));
}

#[test]
fn units_of_a_used_item_cannot_change() {
    let mut t = setup();
    let pen = boxed(&mut t, "Pen", PCS, dozens(), 120, 960);
    put(&mut t, |t| of(t, VType::Sales, 1, vec![sold_line(t, pen, DOZEN, 1_000, 11_000)])).unwrap();
    let old = item_of(&t, pen);
    for bad in [Item { alt: None, ..old.clone() }, Item { unit_id: 2, ..old.clone() }, Item { alt: Some(AltUnit { factor: 10_000, ..dozens() }), ..old.clone() }, Item { alt: Some(AltUnit { main_per_alt: false, ..dozens() }), ..old.clone() }, Item { alt: Some(AltUnit { unit_id: 2, ..dozens() }), ..old.clone() }] {
        assert!(t.db.save_item(&bad).unwrap_err().contains("used in vouchers"));
    }
    t.db.save_item(&Item { alt: Some(AltUnit { sale_price: 12_000, ..dozens() }), ..old }).unwrap();
    put(&mut t, |t| bill(t, VType::Sales, day(2025, 6, 2), 1, 100)).unwrap();
    let soap = item_of(&t, t.item);
    t.db.save_item(&Item { alt: Some(dozens()), ..soap.clone() }).unwrap();
    assert!(t.db.save_item(&Item { alt: Some(AltUnit { factor: 0, ..dozens() }), name: "Zero".into(), id: 0, ..soap }).is_err());
    assert!(t.db.delete_simple(Simple::Unit, DOZEN).is_err());
}

#[test]
fn a_version_four_company_keeps_its_figures() {
    let mut t = setup();
    put(&mut t, |t| bill(t, VType::Purchase, day(2025, 5, 1), 10, 200)).unwrap();
    let s = put(&mut t, |t| bill(t, VType::Sales, day(2025, 6, 1), 5, 300)).unwrap();
    let figures = |t: &T| {
        let r = reports::results(&t.db, day(2025, 4, 1), day(2026, 3, 31)).unwrap();
        let k = reports::stock(&t.db, day(2026, 3, 31)).unwrap().remove(0);
        (r.closing_stock, r.net, k.book, k.value, k.rate, load(&t.db, s).unwrap())
    };
    let before = figures(&t);
    t.db.conn.execute_batch("ALTER TABLE item DROP COLUMN alt_unit_id; ALTER TABLE item DROP COLUMN factor; ALTER TABLE item DROP COLUMN con_type; ALTER TABLE item DROP COLUMN sale_on; ALTER TABLE item DROP COLUMN purc_on; ALTER TABLE item DROP COLUMN alt_sale; ALTER TABLE item DROP COLUMN alt_min; ALTER TABLE item DROP COLUMN alt_purc; ALTER TABLE item DROP COLUMN def_sale; ALTER TABLE item DROP COLUMN def_purc; ALTER TABLE voucher_item DROP COLUMN qty_x; ALTER TABLE voucher_item DROP COLUMN unit_id; ALTER TABLE voucher_item DROP COLUMN typed; ALTER TABLE voucher_item DROP COLUMN num; ALTER TABLE voucher_item DROP COLUMN den; ALTER TABLE stock DROP COLUMN physical_x; ALTER TABLE stock DROP COLUMN book_x; ALTER TABLE stock DROP COLUMN cost_x; ALTER TABLE item DROP COLUMN min_level; DROP TABLE price_level; PRAGMA user_version=4;").unwrap();
    let path = t.db.path.clone();
    t.db = Db::open(&path).unwrap();
    assert_eq!(figures(&t), before);
    assert_eq!(t.db.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 14);
    assert_eq!(std::fs::read_dir(t.dir.join("Backups")).unwrap().count(), 1);
}

#[test]
fn counting_what_the_books_show_leaves_loose_pieces_exact() {
    let mut t = setup();
    let egg = boxed(&mut t, "Egg", DOZEN, pieces(), 1, 120);
    put(&mut t, |t| of(t, VType::Sales, 1, vec![sold_line(t, egg, PCS, 1_000, 1_000)])).unwrap();
    put(&mut t, |_| Draft { lines: vec![Line { item_id: egg, qty: 917, ..Default::default() }], godown_id: 1, ..Draft::new(VType::PhysicalStock, day(2025, 6, 2)) }).unwrap();
    assert_eq!(status(&t, reports::Show::Compound, "Egg")[2], "11 Pcs.");
}

#[test]
fn a_version_five_company_is_copied_then_gets_price_levels() {
    let mut t = setup();
    let s = put(&mut t, |t| bill(t, VType::Sales, day(2025, 6, 1), 5, 300)).unwrap();
    let before = load(&t.db, s).unwrap();
    t.db.conn.execute_batch("ALTER TABLE item DROP COLUMN min_level; DROP TABLE price_level; PRAGMA user_version=5;").unwrap();
    let path = t.db.path.clone();
    t.db = Db::open(&path).unwrap();
    assert_eq!(t.db.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 14);
    assert_eq!(load(&t.db, s).unwrap(), before);
    let mut i = item_of(&t, t.item);
    i.levels = vec![Level { sale: true, cat: "A".into(), price: 950, ..Default::default() }];
    t.db.save_item(&i).unwrap();
    assert_eq!(item_of(&t, t.item).levels, i.levels);
    let copy = std::fs::read_dir(t.dir.join("Backups")).unwrap().next().unwrap().unwrap().path();
    assert_eq!(rusqlite::Connection::open(copy).unwrap().query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 5);
}

#[test]
fn production_cost_moves_whole_into_what_was_made() {
    let mut t = setup();
    const GRAMS: i64 = 3;
    for (n, cost) in [4_500, 400, 4, 10_001].into_iter().enumerate() {
        let raw = t.db.save_item(&Item { name: format!("Raw{n}"), group_id: 1, unit_id: PCS, opening_qty: 1_000, opening_value: cost, ..Default::default() }).unwrap();
        let sugar = |unit| AltUnit { unit_id: unit, factor: 1_000_000, ..Default::default() };
        let (a, b) = (boxed(&mut t, &format!("Sugar{n}"), 2, sugar(GRAMS), 0, 0), boxed(&mut t, &format!("Salt{n}"), 2, sugar(GRAMS), 0, 0));
        let used = Line { qty: -1_000, ..sold_line(&t, raw, PCS, 0, 0) };
        let lines: Vec<Line> = [sold_line(&t, a, GRAMS, 1_000_000, 0), used, sold_line(&t, b, GRAMS, 2_000_000, 0)].map(|l| Line { tax: 0, ..l }).into();
        let id = put(&mut t, |_| Draft { godown_id: 1, lines: lines.clone(), ..Draft::new(VType::Production, day(2025, 6, 3)) }).unwrap();
        let worth = |t: &T| [a, b, raw].map(|i| stocked(t, i).value);
        let first = money::mul_div(cost, 1, 3);
        assert_eq!(worth(&t), [first, cost - first, 0]);
        let again = Draft { narration: "same".into(), ..load(&t.db, id).unwrap() };
        save(&mut t.db, &again).unwrap();
        assert_eq!(worth(&t), [first, cost - first, 0], "after saving again");
        let total: i64 = t.db.conn.query_row("SELECT total FROM voucher WHERE id=?", [id], |r| r.get(0)).unwrap();
        assert_eq!(total, t.db.conn.query_row("SELECT sum(taxable) FROM voucher_item WHERE voucher_id=?", [id], |r| r.get::<_, i64>(0)).unwrap());
    }
}

fn typed(t: &mut T, repeat: i64, blank: i64) -> i64 {
    t.db.save_series(&Series { id: 0, vtype: VType::Sales, name: "Typed".into(), prefix: String::new(), suffix: String::new(), start: 1, digits: 0, rules: Rules { kind: MANUAL, repeat, blank } }).unwrap()
}

#[test]
fn typed_numbers_repeat_only_when_the_series_lets_them() {
    let mut t = setup();
    let on = day(2025, 6, 1);
    let sid = typed(&mut t, 0, 0);
    let sell = |t: &mut T, n: &str, date| put(t, |t| Draft { series_id: sid, number: n.into(), ..bill(t, VType::Sales, date, 1, 100) });
    let first = sell(&mut t, "A-1", on).unwrap();
    sell(&mut t, "A-1", on).unwrap();
    sell(&mut t, "", on).unwrap();
    assert!(sell(&mut t, "A 1", on).unwrap_err().contains("16 letters"));
    let mut x = t.db.series(VType::Sales).unwrap().remove(0);
    x.rules = Rules { kind: MANUAL, repeat: 1, blank: 1 };
    t.db.save_series(&x).unwrap();
    assert!(sell(&mut t, "a-1", on).unwrap_err().contains("A-1"));
    assert!(sell(&mut t, " ", on).unwrap_err().contains("Blank"));
    sell(&mut t, "A-1", day(2026, 4, 1)).unwrap();
    let mut d = load(&t.db, first).unwrap();
    d.narration = "same number".into();
    save(&mut t.db, &d).unwrap();
    d.number = "A-9".into();
    save(&mut t.db, &d).unwrap();
    assert_eq!(load(&t.db, first).unwrap().number, "A-9");
    assert_eq!(sold(&mut t, 0, on).1, "1/2025-26");
    let e = put(&mut t, |t| Draft { number: "1/2025-26".into(), ..bill(t, VType::Sales, on, 1, 100) }).unwrap_err();
    assert!(e.contains("already used"), "{e}");
}

#[test]
fn a_series_goes_back_to_counting_from_its_start_after_typed_numbers() {
    let mut t = setup();
    let on = day(2025, 6, 1);
    let sid = typed(&mut t, 0, 0);
    put(&mut t, |t| Draft { series_id: sid, number: "A-1".into(), ..bill(t, VType::Sales, on, 1, 100) }).unwrap();
    let mut x = t.db.series(VType::Sales).unwrap().remove(0);
    (x.rules, x.prefix, x.start) = (Rules::default(), "T/".into(), 5);
    t.db.save_series(&x).unwrap();
    assert_eq!(sold(&mut t, sid, on).1, "T/5");
    let main = Series { id: -1, vtype: VType::Sales, name: "Main".into(), prefix: String::new(), suffix: String::new(), start: 1, digits: 0, rules: Rules { kind: MANUAL, repeat: 2, blank: 2 } };
    sold(&mut t, 0, on);
    t.db.save_series(&main).unwrap();
    assert_eq!((t.db.numbering(VType::Sales, 0).unwrap().kind, t.db.numbering(VType::Purchase, 0).unwrap().kind), (MANUAL, 0));
    assert_eq!(t.db.series(VType::Sales).unwrap().len(), 1, "Main stays built in");
    t.db.save_series(&Series { rules: Rules::default(), ..main }).unwrap();
    assert_eq!(sold(&mut t, 0, on).1, "2/2025-26");
}

#[test]
fn a_cancelled_voucher_gives_everything_back_and_keeps_its_number() {
    let mut t = setup();
    let on = day(2025, 6, 1);
    let order = put(&mut t, |t| bill(t, VType::SalesOrder, on, 5, 300)).unwrap();
    let id = put(&mut t, |t| Draft { source_id: order, ..bill(t, VType::Sales, on, 5, 300) }).unwrap();
    cancel(&mut t.db, id, " not needed ").unwrap();
    let d = load(&t.db, id).unwrap();
    assert!(d.cancelled && d.lines.is_empty() && d.sundries.is_empty() && d.entries.is_empty() && d.bills.is_empty());
    assert_eq!((d.number.as_str(), d.party_id, d.narration.as_str(), d.source_id), ("1/2025-26", t.cust, "not needed", 0));
    assert_eq!(stock_qty(&t.db, t.item, 1, 0).unwrap(), 10_000);
    assert_eq!(balance(&t.db, t.cust, 0).unwrap(), 0);
    assert!(!remaining(&t.db, order, 0).unwrap().values().any(|q| *q == 0), "the order is open again");
    balanced(&t, on);
    let f = Filter { from: day(2025, 4, 1), to: day(2026, 3, 31), account: 0, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() };
    for r in [Report::DayBook, Report::SalesRegister, Report::Receivable, Report::GstB2c, Report::GstHsn, Report::HighValue] {
        let shown = reports::run(&t.db, r, &f).unwrap();
        assert!(!shown.rows.iter().any(|x| x.link == reports::Link::Voucher(id)), "{r:?}");
    }
    assert_eq!(reports::run(&t.db, Report::VoucherStats, &f).unwrap().rows.len(), 1, "only the order is counted");
    assert_eq!(sold(&mut t, 0, on).1, "2/2025-26");
    let e = save(&mut t.db, &d).unwrap_err();
    assert!(e.contains("Alt + X"), "{e}");
    assert!(bookish::print::voucher(&t.db, id).unwrap().contains("CANCELLED"));
    let n: i64 = t.db.conn.query_row("SELECT count(*) FROM audit WHERE action='Cancel' AND detail LIKE '%not needed%'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);
}

#[test]
fn frozen_or_used_vouchers_are_not_cancelled() {
    let mut t = setup();
    let on = day(2025, 6, 1);
    let id = put(&mut t, |t| bill(t, VType::Sales, on, 1, 100)).unwrap();
    let cust = t.cust;
    let r = put(&mut t, |t| cash(t, VType::Receipt, on, cust, 5_000, vec![(id, 5_000)])).unwrap();
    assert!(cancel(&mut t.db, id, "").unwrap_err().contains("Other vouchers use this one"));
    cancel(&mut t.db, r, "").unwrap();
    assert_eq!(balance(&t.db, cust, 0).unwrap(), 11_800);
    let mut c = t.db.company().unwrap();
    c.freeze = Some(on);
    t.db.save_company(&c).unwrap();
    assert!(cancel(&mut t.db, id, "").unwrap_err().contains("frozen"));
}

#[test]
fn a_version_seven_company_keeps_every_line_when_numbers_may_repeat() {
    let mut t = setup();
    let on = day(2025, 6, 1);
    let ex = series(&mut t, VType::Sales, "Export", "EX/", "", 1, 0).unwrap();
    let s = put(&mut t, |t| Draft { series_id: ex, ..bill(t, VType::Sales, on, 5, 300) }).unwrap();
    let cust = t.cust;
    let r = put(&mut t, |t| cash(t, VType::Receipt, on, cust, 5_000, vec![(s, 5_000)])).unwrap();
    let ret = convert(&t.db, s, VType::SalesReturn, on).unwrap();
    save(&mut t.db, &ret).unwrap();
    let count = |t: &T| ["voucher", "voucher_item", "entry", "stock", "bill_adj"].map(|n| t.db.conn.query_row(&format!("SELECT count(*) FROM {n}"), [], |r| r.get::<_, i64>(0)).unwrap());
    let (before, had) = (load(&t.db, s).unwrap(), count(&t));
    t.db.conn.execute_batch("DROP TABLE voucher_numbering; ALTER TABLE voucher DROP COLUMN cancelled; CREATE UNIQUE INDEX one_number ON voucher(vtype,number); PRAGMA user_version=7;").unwrap();
    let path = t.db.path.clone();
    t.db = Db::open(&path).unwrap();
    assert_eq!((count(&t), load(&t.db, s).unwrap()), (had, before));
    let ask = |t: &T, q: &str| t.db.conn.query_row(q, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!((ask(&t, "PRAGMA foreign_keys"), ask(&t, "SELECT count(*) FROM pragma_foreign_key_check")), (1, 0));
    assert_eq!(ask(&t, "SELECT count(*) FROM pragma_index_list('voucher') WHERE \"unique\"=1"), 0);
    delete(&mut t.db, r).unwrap();
    assert!(delete(&mut t.db, s).unwrap_err().contains("Other vouchers"));
    t.db.conn.execute_batch("UPDATE voucher SET number='X'").unwrap();
    balanced(&t, on);
}

#[test]
fn passwords_are_stretched_the_standard_way_and_never_kept_as_typed() {
    let hex = |v: [u8; 32]| v.iter().map(|b| format!("{b:02x}")).collect::<String>();
    assert_eq!(hex(bookish::users::derive(b"password", b"salt", 1)), "120fb6cffcf8b32c43e7225256c4f837a86548c92ccc35480805987cb70be17b");
    assert_eq!(hex(bookish::users::derive(b"password", b"salt", 2)), "ae4d0c95af6b46d32d0adff928f06dd02a303f8ef3c251dfd6e2d85a95474c43");
    let mut t = setup();
    t.db.save_user(0, "Owner", Some("test-pass-1"), true, "").unwrap();
    let kept: Vec<u8> = t.db.conn.query_row("SELECT hash FROM app_user", [], |r| r.get(0)).unwrap();
    assert_eq!(kept.len(), 32);
    assert!(!std::fs::read(&t.db.path).unwrap().windows(11).any(|w| w == b"test-pass-1"));
    assert!(t.db.login("owner", "test-pass-1").unwrap().is_some_and(|u| u.superuser));
    assert!(t.db.login("owner", "test-pass-2").unwrap().is_none());
    assert!(t.db.login("nobody", "test-pass-1").unwrap().is_none());
}

#[test]
fn a_post_dated_cheque_settles_its_bill_only_when_regularized() {
    let mut t = setup();
    t.db.set_options(&[("pdc".into(), true)]).unwrap();
    let sale = put(&mut t, |t| bill(t, VType::Sales, day(2026, 4, 1), 1000, 10000)).unwrap();
    let group = t.db.groups().unwrap().iter().find(|g| g.name == "Bank Accounts").unwrap().id;
    let bank = t.db.save_account(&Account { name: "Main bank".into(), group_id: group, ..Default::default() }).unwrap();
    let pending = |t: &T| bookish::voucher::pending_bills(&t.db, t.cust, VType::Sales, 0, day(2026, 12, 31)).unwrap()[0].pending;
    let owed = pending(&t);
    let mut d = cash(&t, VType::Receipt, day(2026, 4, 2), t.cust, 5000, vec![(sale, 5000)]);
    d.entries[0].account_id = bank;
    d.pdc = Some(day(2026, 5, 15));
    let id = bookish::voucher::save(&mut t.db, &d).unwrap();
    assert_eq!(pending(&t), owed);
    let kept = bookish::voucher::load(&t.db, id).unwrap();
    assert_eq!((kept.pdc, kept.cancelled, kept.entries.len(), kept.bills.clone()), (Some(day(2026, 5, 15)), false, 2, vec![(sale, 5000)]));
    assert_eq!(bookish::voucher::save(&mut t.db, &kept).unwrap(), id);
    assert_eq!(bookish::pdc::waiting(&t.db).unwrap().len(), 1);
    let other = bookish::voucher::save(&mut t.db, &Draft { id: 0, number: String::new(), bills: vec![], ..kept.clone() }).unwrap();
    bookish::voucher::cancel(&mut t.db, other, "returned").unwrap();
    assert!(bookish::voucher::load(&t.db, other).unwrap().cancelled);
    assert_eq!(bookish::pdc::waiting(&t.db).unwrap().len(), 1);
    assert!(t.db.delete_account(bank).unwrap_err().contains("cannot be deleted"));
    bookish::pdc::regularize(&mut t.db, id, false).unwrap();
    assert_eq!(pending(&t), owed - 5000);
    assert_eq!(bookish::voucher::load(&t.db, id).unwrap().pdc, None);
}

#[test]
fn a_post_dated_payment_is_listed_as_issued_and_regularizes() {
    let mut t = setup();
    let group = t.db.groups().unwrap().iter().find(|g| g.name == "Bank Accounts").unwrap().id;
    let bank = t.db.save_account(&Account { name: "Main bank".into(), group_id: group, ..Default::default() }).unwrap();
    let mut d = cash(&t, VType::Payment, day(2026, 4, 2), t.supp, 5000, vec![]);
    d.entries[0].account_id = bank;
    d.pdc = Some(day(2026, 5, 15));
    let id = bookish::voucher::save(&mut t.db, &d).unwrap();
    let w = &bookish::pdc::waiting(&t.db).unwrap()[0];
    assert_eq!((w.vtype.as_str(), w.amount, w.account.as_str()), ("payment", -5000, "Mill"));
    bookish::pdc::regularize(&mut t.db, id, false).unwrap();
    assert!(bookish::pdc::waiting(&t.db).unwrap().is_empty());
    let paid: i64 = t.db.conn.query_row("SELECT sum(amount) FROM entry WHERE account_id=?", [bank], |r| r.get(0)).unwrap();
    assert_eq!(paid, -5000);
}
