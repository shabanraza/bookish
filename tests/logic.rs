use chrono::NaiveDate;
use bookish::db::*;
use bookish::reports::{self, Filter, Report};
use bookish::ui::forms;
use bookish::voucher::*;
use bookish::{alarms, analysis, bank, money, print};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

static N: AtomicU32 = AtomicU32::new(0);

struct T { db: Db, dir: PathBuf }
impl Drop for T {
    fn drop(&mut self) {
        drop(std::mem::replace(&mut self.db.conn, rusqlite::Connection::open_in_memory().unwrap()));
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn day(y: i32, m: u32, d: u32) -> NaiveDate { NaiveDate::from_ymd_opt(y, m, d).unwrap() }

fn setup_with(gstin: &str) -> T {
    let dir = std::env::temp_dir().join(format!("easyacc_logic_{}_{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::create(&dir.join("t.db"), &Company { name: "Test Co".into(), state: "09".into(), gstin: gstin.into(), books_from: day(2026, 4, 1), ..Default::default() }).unwrap();
    T { db, dir }
}

fn setup() -> T { setup_with("09AAACH7409R1ZZ") }

impl T {
    fn account(&mut self, name: &str, group: &str, state: &str, gstin: &str) -> i64 {
        let group_id = self.db.groups().unwrap().iter().find(|g| g.name == group).unwrap().id;
        self.db.save_account(&Account { name: name.into(), group_id, state: state.into(), gstin: gstin.into(), ..Default::default() }).unwrap()
    }
    fn customer(&mut self) -> i64 { self.account("Ravi", "Sundry Debtors", "09", "") }
    fn supplier(&mut self) -> i64 { self.account("Mill", "Sundry Creditors", "09", "") }
    fn item(&mut self, name: &str, qty: i64, value: i64) -> i64 {
        self.db.save_item(&Item { name: name.into(), group_id: 1, unit_id: 1, tax: 1800, opening_qty: qty * 1000, opening_value: value * 100, ..Default::default() }).unwrap()
    }
    fn save(&mut self, d: &Draft) -> i64 { save(&mut self.db, d).unwrap_or_else(|e| panic!("{e}")) }
    fn sys(&self, s: &str) -> i64 { self.db.sys_account(s).unwrap() }
    fn sundry(&self, name: &str) -> Sundry { self.db.sundries().unwrap().into_iter().find(|s| s.name == name).unwrap() }
    fn table(&self, r: Report, from: NaiveDate, to: NaiveDate, account: i64) -> Vec<Vec<String>> {
        reports::run(&self.db, r, &Filter { from, to, account, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() }).unwrap().rows.into_iter().map(|r| r.cells).collect()
    }
    fn april(&self, r: Report) -> Vec<Vec<String>> { self.table(r, day(2026, 4, 1), day(2026, 4, 30), 0) }
    fn value_and_profit(&self) -> (i64, i64) {
        let r = reports::results(&self.db, day(2026, 4, 1), day(2026, 4, 30)).unwrap();
        (r.closing_stock, r.net)
    }
    fn balance(&self, account: i64) -> i64 { balance(&self.db, account, 0).unwrap() }
}

fn line(item_id: i64, qty: i64, rate: i64) -> Line { Line { item_id, qty: qty * 1000, rate: rate * 100, disc: 0, tax: 1800, alt: None } }
fn bill(v: VType, d: u32, party: i64, lines: Vec<Line>) -> Draft {
    Draft { party_id: party, place: "09".into(), stype: "Local-ItemWise".into(), godown_id: 1, lines, ..Draft::new(v, day(2026, 4, d)) }
}
fn multi(v: VType, d: u32, party: i64, lines: Vec<Line>) -> Draft { Draft { stype: "Local-MultiRate".into(), ..bill(v, d, party, lines) } }
fn stock_draft(v: VType, d: u32, lines: Vec<Line>) -> Draft { Draft { godown_id: 1, lines, ..Draft::new(v, day(2026, 4, d)) } }
fn moved(item_id: i64, qty: i64, rate: i64) -> Line { Line { item_id, qty: qty * 1000, rate: rate * 100, ..Default::default() } }
fn acct(v: VType, date: NaiveDate, e: &[(i64, i64)]) -> Draft {
    Draft { entries: e.iter().map(|x| Entry { account_id: x.0, amount: x.1 * 100, note: String::new() }).collect(), ..Draft::new(v, date) }
}
fn row<'a>(rows: &'a [Vec<String>], first: &str) -> &'a Vec<String> {
    rows.iter().find(|r| r[0] == first).unwrap_or_else(|| panic!("no row {first}: {rows:?}"))
}

#[test]
fn a_purchase_return_leaves_at_the_average_cost() {
    for with_source in [true, false] {
        let mut t = setup();
        let (s, a) = (t.supplier(), t.item("Soap", 0, 0));
        t.save(&bill(VType::Purchase, 2, s, vec![line(a, 10, 100)]));
        let second = t.save(&bill(VType::Purchase, 3, s, vec![line(a, 10, 200)]));
        let ret = if with_source { convert(&t.db, second, VType::PurchaseReturn, day(2026, 4, 4)).unwrap() } else { bill(VType::PurchaseReturn, 4, s, vec![line(a, 10, 200)]) };
        t.save(&ret);
        assert_eq!(t.value_and_profit(), (150_000, 50_000), "source {with_source}");
    }
}

#[test]
fn a_dear_purchase_return_does_not_change_the_average() {
    let mut t = setup();
    let (c, s, a) = (t.customer(), t.supplier(), t.item("Soap", 10, 1000));
    t.save(&bill(VType::Sales, 1, c, vec![line(a, 9, 135)]));
    t.save(&bill(VType::Purchase, 5, s, vec![line(a, 10, 200)]));
    t.save(&bill(VType::Purchase, 10, s, vec![line(a, 12, 250)]));
    t.save(&bill(VType::SalesReturn, 10, c, vec![line(a, 1, 100)]));
    t.save(&bill(VType::PurchaseReturn, 11, s, vec![line(a, 10, 300)]));
    assert_eq!(reports::stock_value(&t.db, day(2026, 4, 30)).unwrap(), 310_435);
}

#[test]
fn a_purchase_with_a_return_keeps_its_cost() {
    let mut t = setup();
    let (s, a) = (t.supplier(), t.item("Soap", 0, 0));
    let p = t.save(&bill(VType::Purchase, 2, s, vec![line(a, 10, 100)]));
    let ret = convert(&t.db, p, VType::PurchaseReturn, day(2026, 4, 4)).unwrap();
    t.save(&ret);
    let mut d = load(&t.db, p).unwrap();
    d.sundries = vec![(t.sundry("Freight & Forwarding Charges").id, 10_000)];
    assert!(save(&mut t.db, &d).unwrap_err().contains("Other vouchers use this one"));
}

#[test]
fn made_items_take_the_cost_of_what_was_used() {
    for v in [VType::Production, VType::Unassemble, VType::StockJournal] {
        let mut t = setup();
        let (raw, fin) = (t.item("Raw", 10, 1000), t.item("Finished", 0, 0));
        let id = t.save(&stock_draft(v, 2, vec![moved(fin, 5, 0), moved(raw, -10, 0)]));
        assert_eq!(t.value_and_profit(), (100_000, 0), "{}", v.title());
        assert_eq!(load(&t.db, id).unwrap().lines[0].rate, 20_000);
        let again = forms::to_draft(&t.db, &forms::from_draft(&t.db, &load(&t.db, id).unwrap()).unwrap()).unwrap();
        assert_eq!(again.lines[0].rate, 20_000);
        t.save(&again);
        assert_eq!((load(&t.db, id).unwrap().lines[0].rate, t.value_and_profit()), (20_000, (100_000, 0)));
    }
}

#[test]
fn rated_made_items_come_off_the_cost_first() {
    let mut t = setup();
    let (raw, a, b, c) = (t.item("Raw", 10, 1000), t.item("A", 0, 0), t.item("B", 0, 0), t.item("C", 0, 0));
    let id = t.save(&stock_draft(VType::Production, 2, vec![moved(a, 1, 400), moved(b, 2, 0), moved(c, 4, 0), moved(raw, -10, 0)]));
    let rates: Vec<i64> = load(&t.db, id).unwrap().lines.iter().map(|l| l.rate).collect();
    assert_eq!(rates, [40_000, 10_000, 10_000, 0]);
    assert_eq!(t.value_and_profit(), (100_000, 0));
    let id = t.save(&stock_draft(VType::Production, 3, vec![moved(a, 1, 900), moved(b, 2, 0), moved(raw, -1, 0)]));
    assert_eq!(load(&t.db, id).unwrap().lines[1].rate, 0);
}

#[test]
fn cash_and_bank_bills_are_never_pending() {
    let mut t = setup();
    let a = t.item("Soap", 10, 1000);
    let bank = t.account("Bank", "Bank Accounts", "", "");
    let cash = t.sys("cash");
    for party in [cash, bank] {
        t.save(&bill(VType::Sales, 2, party, vec![line(a, 1, 100)]));
        t.save(&bill(VType::Purchase, 2, party, vec![line(a, 1, 100)]));
        assert!(pending_bills(&t.db, party, VType::Sales, 0, day(2026, 4, 30)).unwrap().is_empty());
    }
    for r in [Report::Receivable, Report::Payable] {
        let rows = t.table(r, day(2026, 4, 1), day(2026, 9, 30), 0);
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0][5], "0.00");
    }
}

#[test]
fn gst_summary_shows_tax_posted_without_items() {
    let mut t = setup();
    let (s, a) = (t.supplier(), t.item("Soap", 0, 0));
    let cash = t.sys("cash");
    t.save(&bill(VType::Purchase, 2, s, vec![line(a, 10, 165)]));
    t.save(&acct(VType::Journal, day(2026, 4, 5), &[(t.sys("rent"), 1000), (t.sys("in_cgst"), 90), (t.sys("in_sgst"), 90), (cash, -1180)]));
    t.save(&acct(VType::CreditNote, day(2026, 4, 6), &[(t.sys("sales"), 100), (t.sys("out_igst"), 18), (cash, -118)]));
    t.save(&acct(VType::Journal, day(2026, 4, 7), &[(cash, 59), (t.sys("sales"), -50), (t.sys("out_cgst"), -9)]));
    let rows = t.april(Report::GstSummary);
    assert_eq!(row(&rows, "Input tax: Other entries (journal etc.)")[1..], ["", "90.00", "90.00", "0.00", "180.00"]);
    assert_eq!(row(&rows, "Output tax: Other entries (journal etc.)")[1..], ["", "9.00", "0.00", "-18.00", "-9.00"]);
    assert_eq!(row(&rows, "Input tax on purchases: total")[1..], ["1,650.00", "238.50", "238.50", "0.00", "477.00"]);
    assert_eq!(row(&rows, "Output tax on sales: total")[2..], ["9.00", "0.00", "-18.00", "-9.00"]);
    assert_eq!(t.balance(t.sys("in_cgst")), 23_850);
}

fn posted(t: &T, id: i64) -> Vec<(i64, i64)> {
    let mut s = t.db.conn.prepare("SELECT account_id,amount FROM entry WHERE voucher_id=? ORDER BY line").unwrap();
    let r = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(|x| x.unwrap()).collect();
    r
}

fn taxed(t: &T, id: i64) -> (i64, i64, i64, i64) {
    t.db.conn.query_row("SELECT sum(taxable),sum(cgst),sum(sgst),(SELECT total FROM voucher WHERE id=?1) FROM voucher_item WHERE voucher_id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).unwrap()
}

#[test]
fn sundries_before_tax_change_the_taxable_value() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 100, 1000));
    let (disc, freight) = (t.sundry("Discount"), t.sundry("Freight & Forwarding Charges"));
    assert!(disc.before_tax && freight.before_tax && t.sundry("Packing Charges").before_tax);
    assert!(!t.sundry("Rounded Off (-)").before_tax && !t.sundry("Tax Collected at Source").before_tax);
    let mut d = multi(VType::Sales, 2, c, vec![line(a, 1, 1000)]);
    d.sundries = vec![(disc.id, -10_000)];
    let id = t.save(&d);
    assert_eq!(taxed(&t, id), (90_000, 8_100, 8_100, 106_200));
    let mut got = posted(&t, id);
    got.sort();
    let mut want = vec![(c, 106_200), (t.sys("sales"), -90_000), (t.sys("out_cgst"), -8_100), (t.sys("out_sgst"), -8_100)];
    want.sort();
    assert_eq!(got, want);
    let mut f = multi(VType::Sales, 3, c, vec![line(a, 1, 1000)]);
    f.sundries = vec![(freight.id, 10_000)];
    let fid = t.save(&f);
    assert_eq!(taxed(&t, fid), (110_000, 9_900, 9_900, 129_800));
    d.sundries = vec![(disc.id, -100_100)];
    assert!(save(&mut t.db, &d).unwrap_err().contains("before tax"));
    let gst = t.april(Report::GstSummary);
    assert_eq!(row(&gst, "Output tax on sales: total")[1], "2,000.00");
    assert_eq!(t.april(Report::GstHsn)[0][5], "2,000.00");

    let h = print::invoice(&t.db, id).unwrap();
    println!("{}", &h[h.find("<table class=totals>").unwrap()..h.find("<table class=taxes>").unwrap()]);
    let at = |s: &str| h.find(s).unwrap_or_else(|| panic!("{s}"));
    assert!(at("<td>Item value<td class=r>1,000.00") < at("<td>Discount<td class=r>-100.00"));
    assert!(at("<td>Discount<td class=r>-100.00") < at("<td>Taxable value<td class=r>900.00"));
    assert!(at("<td>Taxable value") < at("<td>CGST<td class=r>81.00"));
    assert!(h.contains("1,062.00"));

    t.db.save_sundry(&Sundry { before_tax: false, ..disc.clone() }).unwrap();
    let s = forms::from_draft(&t.db, &load(&t.db, id).unwrap()).unwrap();
    assert_eq!(s.grids[1].foot.last().unwrap().1, "1,062.00");
    assert!(s.info.iter().any(|i| i.0 == "Tax Summary" && i.1.contains("900.00") && i.1.contains("81.00")));
    t.save(&forms::to_draft(&t.db, &s).unwrap());
    assert_eq!(taxed(&t, id), (90_000, 8_100, 8_100, 106_200));
    let new = t.save(&Draft { sundries: vec![(disc.id, -10_000)], ..multi(VType::Sales, 4, c, vec![line(a, 1, 1000)]) });
    assert_eq!(taxed(&t, new), (100_000, 9_000, 9_000, 108_000));
}

#[test]
fn a_sundry_before_tax_is_spread_by_value_to_the_paisa() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 100, 1000));
    let disc = t.sundry("Discount");
    let mut d = multi(VType::Sales, 2, c, vec![line(a, 1, 100), line(a, 1, 100), line(a, 1, 100)]);
    d.sundries = vec![(disc.id, -10_000)];
    let id = t.save(&d);
    let mut s = t.db.conn.prepare("SELECT taxable FROM voucher_item WHERE voucher_id=? ORDER BY line").unwrap();
    let got: Vec<i64> = s.query_map([id], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
    assert_eq!((got.iter().sum::<i64>(), got), (20_000, vec![6_667, 6_666, 6_667]));
}

#[test]
fn item_wise_types_take_sundries_after_tax() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 100, 1000));
    let disc = t.sundry("Discount");
    for (n, stype, price) in [(2, "Local-TaxIncl.", 1180), (3, "Local-ItemWise", 1000)] {
        let id = t.save(&Draft { stype: stype.into(), sundries: vec![(disc.id, -11_800)], ..bill(VType::Sales, n, c, vec![line(a, 1, price)]) });
        assert_eq!(taxed(&t, id), (100_000, 9_000, 9_000, 106_200));
        assert!(posted(&t, id).contains(&(t.sys("sales"), -88_200)));
    }
}

#[test]
fn tax_is_rounded_to_three_decimals_then_two_on_each_line() {
    for (rate, half) in [(105, 10), (102, 9), (103, 9), (10_083, 908)] {
        let l = Line { item_id: 1, qty: 1000, rate, tax: 1800, disc: 0, alt: None };
        let a = line_amounts(&l, false, false);
        assert_eq!((a.cgst, a.sgst), (half, half), "{rate}");
    }
}

#[test]
fn percent_sundries_follow_the_running_total() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 100, 1000));
    let (disc, freight) = (t.sundry("Discount"), t.sundry("Freight & Forwarding Charges"));
    let price = |rate| Line { item_id: a, qty: 1000, rate, tax: 1800, disc: 0, alt: None };
    let four = [105, 102, 103, 10_083].map(price).to_vec();
    for (stype, lines, extra, cut, total, taxable) in [("Local-ItemWise", four, 1000, "12.27", "120.38", "103.93"), ("Local-MultiRate", vec![price(10_000)], 2000, "10.00", "129.80", "110.00")] {
        let d = Draft { stype: stype.into(), sundries: vec![(disc.id, -1), (freight.id, extra)], ..bill(VType::Sales, 2, c, lines) };
        let mut s = forms::from_draft(&t.db, &resolve(&t.db, &d).unwrap()).unwrap();
        s.grids[1].rows[0].c[1].t = "10".into();
        forms::recalc(&t.db, &mut s).unwrap();
        assert_eq!((s.grids[1].rows[0].c[2].t.as_str(), s.grids[1].foot.last().unwrap().1.as_str()), (cut, total));
        assert!(s.info.iter().any(|i| i.0 == "Tax Summary" && i.1.contains(taxable)));
    }
}

#[test]
fn a_purchase_discount_after_tax_lowers_the_cost_and_the_purchase_account() {
    let mut t = setup();
    let (s, a) = (t.supplier(), t.item("Soap", 0, 0));
    let (disc, freight) = (t.sundry("Discount"), t.sundry("Freight & Forwarding Charges"));
    let d = Draft { sundries: vec![(disc.id, -10_000), (freight.id, 5_000)], ..bill(VType::Purchase, 2, s, vec![line(a, 10, 100)]) };
    let id = t.save(&d);
    assert_eq!(taxed(&t, id), (100_000, 9_000, 9_000, 113_000));
    assert!(posted(&t, id).contains(&(t.sys("purchase"), 90_000)));
    assert_eq!(t.value_and_profit(), (90_000, -5_000));
    t.save(&convert(&t.db, id, VType::PurchaseReturn, day(2026, 4, 4)).unwrap());
    assert_eq!(reports::stock_value(&t.db, day(2026, 4, 30)).unwrap(), 0);
}

#[test]
fn purchase_cost_and_returns_follow_the_sundry() {
    let mut t = setup();
    let (s, a) = (t.supplier(), t.item("Soap", 0, 0));
    let disc = t.sundry("Discount");
    let d = Draft { sundries: vec![(disc.id, -10_000)], ..multi(VType::Purchase, 2, s, vec![line(a, 10, 100)]) };
    let id = t.save(&d);
    assert_eq!(reports::stock_value(&t.db, day(2026, 4, 30)).unwrap(), 90_000);
    let mut ret = convert(&t.db, id, VType::PurchaseReturn, day(2026, 4, 3)).unwrap();
    (ret.lines[0].qty, ret.sundries[0].1) = (5_000, -5_000);
    let r = t.save(&ret);
    assert_eq!(taxed(&t, r), (45_000, 4_050, 4_050, 53_100));
    assert_eq!(reports::stock_value(&t.db, day(2026, 4, 30)).unwrap(), 45_000);
    let rest = convert(&t.db, id, VType::PurchaseReturn, day(2026, 4, 4)).unwrap();
    assert_eq!(rest.sundries, [(disc.id, -5_000)]);
    let r = t.save(&rest);
    assert_eq!(taxed(&t, r), (45_000, 4_050, 4_050, 53_100));
    assert_eq!(reports::stock_value(&t.db, day(2026, 4, 30)).unwrap(), 0);
}

#[test]
fn a_percent_sundry_on_screen_works_on_the_item_value() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 100, 1000));
    let disc = t.sundry("Discount");
    let d = Draft { sundries: vec![(disc.id, -1)], ..multi(VType::Sales, 2, c, vec![line(a, 1, 1000)]) };
    let mut s = forms::from_draft(&t.db, &resolve(&t.db, &d).unwrap()).unwrap();
    s.grids[1].rows[0].c[1].t = "10".into();
    forms::recalc(&t.db, &mut s).unwrap();
    assert_eq!(s.grids[1].rows[0].c[2].t, "100.00");
    assert_eq!(s.grids[1].foot.last().unwrap().1, "1,062.00");
    assert_eq!(s.grids[0].rows[0].c[4].t, "1,000.00");
}

#[test]
fn an_upgraded_file_keeps_old_bills_after_tax() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 100, 1000));
    let disc = t.sundry("Discount");
    let id = t.save(&Draft { sundries: vec![(disc.id, -10_000)], ..multi(VType::Sales, 2, c, vec![line(a, 1, 1000)]) });
    let path = t.db.path.clone();
    t.db.conn.execute_batch("ALTER TABLE voucher DROP COLUMN series_id; DROP TABLE voucher_series; DROP TABLE clearing; DROP TABLE old_cheque; DROP TABLE ref_adj; DROP TABLE bill_ref; ALTER TABLE item DROP COLUMN tax_category_id; DROP TABLE tax_category;
        ALTER TABLE bill_sundry DROP COLUMN before_tax; ALTER TABLE sundry DROP COLUMN before_tax; ALTER TABLE item DROP COLUMN alt_unit_id; ALTER TABLE item DROP COLUMN factor; ALTER TABLE item DROP COLUMN con_type; ALTER TABLE item DROP COLUMN sale_on; ALTER TABLE item DROP COLUMN purc_on; ALTER TABLE item DROP COLUMN alt_sale; ALTER TABLE item DROP COLUMN alt_min; ALTER TABLE item DROP COLUMN alt_purc; ALTER TABLE item DROP COLUMN def_sale; ALTER TABLE item DROP COLUMN def_purc; ALTER TABLE voucher_item DROP COLUMN qty_x; ALTER TABLE voucher_item DROP COLUMN unit_id; ALTER TABLE voucher_item DROP COLUMN typed; ALTER TABLE voucher_item DROP COLUMN num; ALTER TABLE voucher_item DROP COLUMN den; ALTER TABLE stock DROP COLUMN physical_x; ALTER TABLE stock DROP COLUMN book_x; ALTER TABLE stock DROP COLUMN cost_x;
        UPDATE voucher_item SET taxable=100000,cgst=9000,sgst=9000; UPDATE voucher SET total=108000; ALTER TABLE item DROP COLUMN min_level; DROP TABLE price_level; PRAGMA user_version=1;").unwrap();
    t.db = Db::open(&path).unwrap();
    assert!(t.sundry("Discount").before_tax && !t.sundry("Rounded Off (+)").before_tax);
    let d = load(&t.db, id).unwrap();
    t.save(&d);
    assert_eq!(taxed(&t, id), (100_000, 9_000, 9_000, 108_000));
}

#[test]
fn income_and_expense_accounts_open_at_zero_each_year() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 100, 1000));
    t.save(&bill(VType::Sales, 2, c, vec![line(a, 1, 2340)]));
    t.save(&Draft { date: day(2027, 4, 5), ..bill(VType::Sales, 2, c, vec![line(a, 1, 150)]) });
    let sales = t.sys("sales");
    let (from, to) = (day(2027, 4, 1), day(2027, 4, 30));
    let l = t.table(Report::Ledger, from, to, sales);
    assert_eq!((l[0][6].as_str(), l.last().unwrap()[6].as_str()), ("0.00", "150.00 Cr"));
    let tb = t.table(Report::TrialBalance, from, to, 0);
    assert_eq!(row(&tb, "Sales")[2], "150.00");
    let m = t.table(Report::AccMonthly, from, to, sales);
    assert_eq!((m[0][3].as_str(), m.last().unwrap()[3].as_str()), ("0.00", "150.00 Cr"));
    let sum = t.table(Report::AccSummary, from, to, 0);
    assert_eq!((row(&sum, "Sales")[1].as_str(), row(&sum, "Sales")[4].as_str()), ("0.00", "150.00 Cr"));
    assert_eq!((row(&sum, "Ravi")[1].as_str(), row(&sum, "Ravi")[4].as_str()), ("2,761.20 Dr", "2,938.20 Dr"));
    let span = day(2026, 4, 1);
    let l = t.table(Report::Ledger, span, to, sales);
    assert_eq!(l.last().unwrap()[6], "150.00 Cr");
    assert_eq!(t.table(Report::AccMonthly, span, to, sales).last().unwrap()[3], "150.00 Cr");
    assert_eq!(row(&t.table(Report::AccSummary, span, to, 0), "Sales")[4], "150.00 Cr");
    assert_eq!(t.table(Report::Ledger, span, day(2027, 4, 2), sales).last().unwrap()[6], "0.00");
    assert_eq!(t.table(Report::Ledger, from, to, c)[0][6], "2,761.20 Dr");
}

#[test]
fn a_count_stays_the_stock_on_its_date() {
    let mut t = setup();
    let (s, a, b) = (t.supplier(), t.item("Soap", 20, 2000), t.item("Oil", 0, 0));
    let on = |t: &T, d: u32| stock_qty_on(&t.db, a, 1, 0, day(2026, 4, d)).unwrap();
    let count = t.save(&stock_draft(VType::PhysicalStock, 20, vec![moved(a, 8, 0)]));
    let p = t.save(&bill(VType::Purchase, 10, s, vec![line(a, 5, 100)]));
    assert_eq!((on(&t, 10), on(&t, 20)), (25_000, 8_000));
    let later = t.save(&stock_draft(VType::PhysicalStock, 25, vec![moved(a, 3, 0)]));
    let mut d = load(&t.db, p).unwrap();
    d.lines[0].qty = 9_000;
    t.save(&d);
    assert_eq!((on(&t, 20), on(&t, 25)), (8_000, 3_000));
    d.lines[0].item_id = b;
    t.save(&d);
    assert_eq!((on(&t, 10), on(&t, 20), on(&t, 25)), (20_000, 8_000, 3_000));
    let back = t.save(&bill(VType::Purchase, 22, s, vec![line(a, 4, 100)]));
    assert_eq!((on(&t, 22), on(&t, 25)), (12_000, 3_000));
    delete(&mut t.db, back).unwrap();
    t.save(&bill(VType::Purchase, 20, s, vec![line(a, 2, 100)]));
    assert_eq!((on(&t, 20), on(&t, 25)), (10_000, 3_000));
    let again = load(&t.db, count).unwrap();
    t.save(&again);
    assert_eq!((on(&t, 20), on(&t, 25)), (10_000, 3_000));
    let sheet = forms::from_draft(&t.db, &again).unwrap();
    assert_eq!(sheet.grids[0].rows[0].c[2].t, money::qty(20_000));
    delete(&mut t.db, later).unwrap();
    delete(&mut t.db, count).unwrap();
    assert_eq!(on(&t, 25), 22_000);
}

#[test]
fn a_new_opening_stock_keeps_the_count() {
    let mut t = setup();
    let a = t.item("Soap", 20, 2000);
    t.save(&stock_draft(VType::PhysicalStock, 20, vec![moved(a, 8, 0)]));
    let item = t.db.items().unwrap().remove(0);
    t.db.save_item(&Item { opening_qty: 50_000, ..item }).unwrap();
    assert_eq!(stock_qty(&t.db, a, 1, 0).unwrap(), 8_000);
}

#[test]
fn gstr_lists_add_up_to_the_summary() {
    let mut t = setup();
    let a = t.item("Soap", 100, 1000);
    let u = t.customer();
    let r = t.account("Reg", "Sundry Debtors", "09", "09AAACH7409R1ZZ");
    let f = t.account("Foreign", "Sundry Debtors", "96", "");
    let export = |v, d| Draft { place: "96".into(), stype: "Export-Taxable".into(), ..bill(v, d, f, vec![line(a, 1, 500)]) };
    t.save(&bill(VType::Sales, 2, u, vec![line(a, 3, 100)]));
    t.save(&bill(VType::Sales, 2, r, vec![line(a, 2, 100)]));
    t.save(&export(VType::Sales, 3));
    t.save(&bill(VType::SalesReturn, 4, u, vec![line(a, 1, 100)]));
    t.save(&bill(VType::SalesReturn, 4, r, vec![line(a, 1, 40)]));
    let total = |k| t.april(k).last().unwrap()[7].clone();
    assert_eq!((total(Report::GstB2b), total(Report::GstB2c), total(Report::GstExport), total(Report::GstNotes)), ("200.00".into(), "200.00".into(), "500.00".into(), "40.00".into()));
    assert_eq!(row(&t.april(Report::GstSummary), "Output tax on sales: total")[1], "860.00");
    let wrong = Draft { place: "96".into(), ..export(VType::Sales, 5) };
    let e = save(&mut t.db, &Draft { party_id: u, ..wrong }).unwrap_err();
    assert_eq!(e, "An Export type can be used only for a party whose state is Foreign Country");
}

#[test]
fn ageing_adds_up_with_on_account_credit() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 100, 1000));
    t.save(&bill(VType::Sales, 2, c, vec![line(a, 1, 1000)]));
    t.save(&acct(VType::Receipt, day(2026, 4, 3), &[(t.sys("cash"), 300), (c, -300)]));
    let t_ = reports::run(&t.db, Report::Receivable, &Filter { from: day(2026, 4, 1), to: day(2026, 4, 30), account: 0, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() }).unwrap();
    let col = t_.columns.iter().position(|c| c.0 == "On Account").unwrap();
    let rows: Vec<Vec<String>> = t_.rows.into_iter().map(|r| r.cells).collect();
    assert_eq!(rows[1][col], "-300.00");
    assert_eq!(row(&rows, "Total")[5], "880.00");
    assert_eq!(row(&rows, "Total")[col], "-300.00");
    let ageing: i64 = rows.iter().skip_while(|r| r[0] != "Total").skip(1).map(|r| money::parse_money(&r[5]).unwrap()).sum();
    assert_eq!(ageing, 88_000);
}

#[test]
fn missing_gstin_is_warned_about_not_refused() {
    let mut t = setup_with("");
    let (c, s, a) = (t.customer(), t.supplier(), t.item("Soap", 100, 1000));
    let ours = "Your company has no GSTIN, so it should not charge GST. Use an Exempt or Nil Rated type";
    let theirs = "This supplier has no GSTIN, so input tax credit is not allowed. Use an Exempt or Nil Rated type";
    let sale = bill(VType::Sales, 2, c, vec![line(a, 1, 100)]);
    let purchase = bill(VType::Purchase, 2, s, vec![line(a, 1, 100)]);
    assert!(warnings(&t.db, &sale).unwrap().contains(&ours.to_string()));
    assert!(warnings(&t.db, &purchase).unwrap().contains(&theirs.to_string()));
    let free = Draft { stype: "Local-Exempt".into(), lines: vec![Line { tax: 0, ..line(a, 1, 100) }], ..sale.clone() };
    assert!(warnings(&t.db, &free).unwrap().is_empty());
    t.save(&sale);
    t.save(&purchase);
}

fn opening(number: &str, side: i64, amount: i64) -> BillRef {
    BillRef { party_id: 0, side, number: number.into(), date: day(2026, 3, 10), due: Some(day(2026, 4, 10)), amount: amount * 100 }
}
fn open(t: &T, party: i64, v: VType) -> Vec<(String, i64)> {
    pending_bills(&t.db, party, v, 0, day(2026, 4, 30)).unwrap().into_iter().map(|b| (b.number, b.pending / 100)).collect()
}
fn bill_id(t: &T, party: i64, v: VType, number: &str) -> i64 {
    pending_bills(&t.db, party, v, 0, day(2026, 4, 30)).unwrap().into_iter().find(|b| b.number == number).unwrap().id
}
fn with_opening(t: &mut T, group: &str, amount: i64, bills: &[BillRef]) -> Result<i64, String> {
    let group_id = t.db.groups().unwrap().iter().find(|g| g.name == group).unwrap().id;
    t.db.save_account_with(&Account { name: "Ravi".into(), group_id, state: "09".into(), opening: amount * 100, ..Default::default() }, bills)
}
fn receipt(t: &T, d: u32, party: i64, amount: i64) -> Draft {
    acct(VType::Receipt, day(2026, 4, d), &[(t.sys("cash"), amount), (party, -amount)])
}
fn advance(party_id: i64, side: i64, number: &str, amount: i64) -> BillRef {
    BillRef { party_id, side, number: number.into(), date: day(2026, 4, 1), due: None, amount: amount * 100 }
}

#[test]
fn opening_bills_are_settled_like_other_bills() {
    let mut t = setup();
    let c = with_opening(&mut t, "Sundry Debtors", 1500, &[opening("OLD/1", 1, 1000), opening("OLD/2", 1, 300)]).unwrap();
    assert_eq!(open(&t, c, VType::Sales), [("OLD/1".to_string(), 1000), ("OLD/2".into(), 300)]);
    let rows = t.april(Report::Receivable);
    assert_eq!((row(&rows, "Total")[5].as_str(), row(&rows, "Total")[7].as_str()), ("1,500.00", "200.00"));
    let old = bill_id(&t, c, VType::Sales, "OLD/1");
    let r = t.save(&Draft { bills: vec![(old, 40_000)], ..receipt(&t, 5, c, 400) });
    assert_eq!(open(&t, c, VType::Sales)[0].1, 600);
    assert_eq!(load(&t.db, r).unwrap().bills, [(old, 40_000)]);
    let a = t.db.accounts().unwrap().into_iter().find(|a| a.id == c).unwrap();
    let mut bills = t.db.opening_bills(c).unwrap();
    bills[0].amount = 30_000;
    assert!(t.db.save_account_with(&a, &bills).unwrap_err().contains("already adjusted"));
    assert!(t.db.save_account_with(&a, &bills[1..]).unwrap_err().contains("already adjusted"));
    assert!(t.db.delete_account(c).is_err());
    t.db.save_account(&a).unwrap();
    assert_eq!(t.db.opening_bills(c).unwrap().len(), 2);
    delete(&mut t.db, r).unwrap();
    assert_eq!(open(&t, c, VType::Sales)[0].1, 1000);
    t.db.delete_account(c).unwrap();
}

#[test]
fn opening_bills_must_fit_the_opening_balance_and_the_books() {
    let mut t = setup();
    assert!(with_opening(&mut t, "Sundry Debtors", 500, &[opening("A", 1, 600)]).unwrap_err().contains("more than the opening balance"));
    assert!(with_opening(&mut t, "Cash-in-hand", 500, &[opening("A", 1, 500)]).unwrap_err().contains("customers and suppliers"));
    let late = BillRef { date: day(2026, 4, 1), ..opening("A", 1, 500) };
    assert!(with_opening(&mut t, "Sundry Debtors", 500, &[late]).unwrap_err().contains("before the books start"));
    assert!(with_opening(&mut t, "Sundry Debtors", 500, &[opening("A", 1, 100), opening("a", 1, 100)]).unwrap_err().contains("twice"));
    let c = with_opening(&mut t, "Sundry Debtors", 500, &[opening("A", 1, 700), opening("ADV", -1, 200)]).unwrap();
    let rows = t.april(Report::Receivable);
    assert_eq!((row(&rows, "Total")[5].as_str(), row(&rows, "Advances")[5].as_str()), ("500.00", "-200.00"));
    assert_eq!(open(&t, c, VType::Purchase), [("ADV".to_string(), 200)]);
}

#[test]
fn an_advance_is_used_up_by_a_later_bill() {
    let mut t = setup();
    let (c, i) = (t.customer(), t.item("Soap", 100, 1000));
    let r = t.save(&Draft { new_refs: vec![advance(c, -1, "ADV-1", 700)], ..receipt(&t, 2, c, 1000) });
    assert_eq!(open(&t, c, VType::Purchase), [("ADV-1".to_string(), 700)]);
    let adv = bill_id(&t, c, VType::Purchase, "ADV-1");
    let d = Draft { bills: vec![(adv, 50_000)], ..bill(VType::Sales, 5, c, vec![line(i, 1, 1000)]) };
    let s = t.save(&d);
    assert_eq!((open(&t, c, VType::Sales)[0].1, open(&t, c, VType::Purchase)[0].1), (680, 200));
    let rows = t.april(Report::Receivable);
    assert_eq!((row(&rows, "Total")[5].as_str(), row(&rows, "Advances")[5].as_str(), row(&rows, "Total")[7].as_str()), ("180.00", "-200.00", "-300.00"));
    let before = Draft { bills: vec![(adv, 100)], ..bill(VType::Sales, 1, c, vec![line(i, 1, 1000)]) };
    assert!(save(&mut t.db, &before).unwrap_err().contains("nothing pending"));
    assert!(delete(&mut t.db, r).unwrap_err().contains("Other vouchers"));
    let mut e = load(&t.db, r).unwrap();
    e.new_refs[0].amount = 40_000;
    assert!(save(&mut t.db, &e).unwrap_err().contains("already adjusted"));
    e.new_refs[0].amount = 60_000;
    save(&mut t.db, &e).unwrap();
    assert_eq!(open(&t, c, VType::Purchase)[0].1, 100);
    let mut e = load(&t.db, r).unwrap();
    e.date = day(2026, 4, 9);
    assert!(save(&mut t.db, &e).unwrap_err().contains("dated before"));
    t.save(&Draft { bills: vec![(s, 68_000)], ..receipt(&t, 6, c, 680) });
    assert!(open(&t, c, VType::Sales).is_empty());
    let mut e = load(&t.db, s).unwrap();
    e.lines[0].rate = 90_000;
    assert!(save(&mut t.db, &e).unwrap_err().contains("already settled"));
}

#[test]
fn a_supplier_advance_shows_in_payables() {
    let mut t = setup();
    let (s, i) = (t.supplier(), t.item("Soap", 0, 0));
    let pay = acct(VType::Payment, day(2026, 4, 2), &[(s, 500), (t.sys("cash"), -500)]);
    t.save(&Draft { new_refs: vec![advance(s, 1, "P-1", 500)], ..pay });
    let rows = t.april(Report::Payable);
    assert_eq!((row(&rows, "Mill")[1].as_str(), row(&rows, "Total")[5].as_str()), ("P-1 (advance)", "-500.00"));
    assert!(t.april(Report::Receivable).iter().all(|r| r[0] != "Mill"));
    let adv = bill_id(&t, s, VType::Sales, "P-1");
    t.save(&Draft { bills: vec![(adv, 50_000)], ..bill(VType::Purchase, 3, s, vec![line(i, 1, 1000)]) });
    assert_eq!(open(&t, s, VType::Purchase)[0].1, 680);
}

#[test]
fn a_new_reference_cannot_be_more_than_the_amount() {
    let mut t = setup();
    let c = t.customer();
    let d = Draft { new_refs: vec![advance(c, -1, "A", 1001)], ..receipt(&t, 2, c, 1000) };
    assert!(save(&mut t.db, &d).unwrap_err().contains("more than the amount"));
    let d = Draft { new_refs: vec![advance(c, 1, "A", 10)], ..receipt(&t, 2, c, 1000) };
    assert!(save(&mut t.db, &d).unwrap_err().contains("more than the amount"));
    t.save(&Draft { new_refs: vec![advance(c, -1, "A", 100)], ..receipt(&t, 2, c, 1000) });
    let d = Draft { new_refs: vec![advance(c, -1, "a", 100)], ..receipt(&t, 3, c, 1000) };
    assert!(save(&mut t.db, &d).unwrap_err().contains("already used"));
}

#[test]
fn an_earlier_dated_receipt_cannot_settle_a_paid_bill_again() {
    let mut t = setup();
    let (c, i) = (t.customer(), t.item("Soap", 100, 1000));
    let s = t.save(&bill(VType::Sales, 2, c, vec![line(i, 1, 1000)]));
    t.save(&Draft { bills: vec![(s, 118_000)], ..receipt(&t, 20, c, 1180) });
    let d = Draft { bills: vec![(s, 118_000)], ..receipt(&t, 10, c, 1180) };
    assert!(save(&mut t.db, &d).unwrap_err().contains("nothing pending"));
}

#[test]
fn deleting_vouchers_gives_back_or_removes_references() {
    let mut t = setup();
    let (c, i) = (t.customer(), t.item("Soap", 100, 1000));
    let r = t.save(&Draft { new_refs: vec![advance(c, -1, "ADV", 700)], ..receipt(&t, 2, c, 1000) });
    let adv = bill_id(&t, c, VType::Purchase, "ADV");
    let s = t.save(&Draft { bills: vec![(adv, 50_000)], ..bill(VType::Sales, 5, c, vec![line(i, 1, 1000)]) });
    delete(&mut t.db, s).unwrap();
    assert_eq!(open(&t, c, VType::Purchase)[0].1, 700);
    delete(&mut t.db, r).unwrap();
    assert!(open(&t, c, VType::Purchase).is_empty());
}

#[test]
fn a_refused_opening_bill_changes_nothing_and_books_cannot_start_before_it() {
    let mut t = setup();
    let c = with_opening(&mut t, "Sundry Debtors", 500, &[opening("A", 1, 500)]).unwrap();
    let a = t.db.accounts().unwrap().into_iter().find(|a| a.id == c).unwrap();
    let bad = BillRef { due: Some(day(2026, 1, 1)), ..opening("B", 1, 900) };
    assert!(t.db.save_account_with(&Account { name: "Changed".into(), opening: 90_000, ..a }, &[bad]).unwrap_err().contains("due date"));
    let a = t.db.accounts().unwrap().into_iter().find(|a| a.id == c).unwrap();
    assert_eq!((a.name.as_str(), a.opening, open(&t, c, VType::Sales)), ("Ravi", 50_000, vec![("A".to_string(), 500)]));
    let co = Company { books_from: day(2026, 3, 1), ..t.db.company().unwrap() };
    assert!(t.db.save_company(&co).unwrap_err().contains("opening bill"));
}

#[test]
fn outstanding_totals_match_the_ledger_with_mixed_openings() {
    for (group, report, sign) in [("Sundry Debtors", Report::Receivable, 1), ("Sundry Creditors", Report::Payable, -1)] {
        let mut t = setup();
        let c = with_opening(&mut t, group, 600 * sign, &[opening("A", sign, 700), opening("B", -sign, 250)]).unwrap();
        t.save(&Draft { new_refs: vec![advance(c, -1, "N", 100)], ..receipt(&t, 3, c, 150) });
        let rows = t.april(report);
        assert_eq!(row(&rows, "Total")[5], money::money(t.balance(c) * sign), "{group}");
    }
}

#[test]
fn a_slip_lists_a_new_reference_and_the_rest() {
    let mut t = setup();
    let c = t.customer();
    let r = t.save(&Draft { new_refs: vec![advance(c, -1, "ADV", 700)], ..receipt(&t, 2, c, 1000) });
    let html = print::voucher(&t.db, r).unwrap();
    assert!(html.contains("New Ref. ADV") && html.contains("On account<td class=r>300.00"));
}

#[test]
fn set_off_uses_igst_credit_first_and_never_mixes_cgst_with_sgst() {
    for (tax, itc, cash, left) in [
        ([100, 50, 50], [180, 0, 0], [0, 0, 20], [0, 0, 0]),
        ([0, 100, 100], [60, 100, 40], [0, 0, 0], [0, 0, 0]),
        ([0, 100, 100], [0, 150, 40], [0, 0, 60], [0, 50, 0]),
        ([90, 10, 10], [0, 60, 40], [10, 0, 0], [0, 0, 0]),
        ([0, 100, 100], [120, 100, 100], [0, 0, 0], [0, 100, 20]),
        ([50, 0, 0], [-20, 0, 0], [70, 0, 0], [0, 0, 0]),
        ([-50, 10, 10], [0, 0, 0], [0, 10, 10], [0, 0, 0]),
    ] {
        let s = reports::set_off(tax, itc);
        assert_eq!((s.cash, s.left), (cash, left), "{tax:?} {itc:?}");
    }
}

fn cells<'a>(rows: &'a [Vec<String>], start: &str) -> Vec<&'a str> {
    rows.iter().find(|r| r[0].starts_with(start)).unwrap_or_else(|| panic!("no row {start}: {rows:?}"))[1..].iter().map(String::as_str).collect()
}

#[test]
fn gstr3b_puts_every_supply_in_its_table() {
    let mut t = setup();
    let i = t.item("Soap", 1000, 1000);
    let ravi = t.customer();
    let delhi = t.account("Delhi buyer", "Sundry Debtors", "07", "");
    let abroad = t.account("Dubai buyer", "Sundry Debtors", "96", "");
    let mill = t.account("Reg mill", "Sundry Creditors", "09", "09AAACH7409R1ZZ");
    let small = t.supplier();
    let far = |v, d, p, place: &str, stype: &str, n| Draft { place: place.into(), stype: stype.into(), ..bill(v, d, p, vec![Line { tax: tax_rate(stype, 1800), ..line(i, n, 1000) }]) };
    let s = t.save(&far(VType::Sales, 2, ravi, "09", "Local-ItemWise", 2));
    t.save(&far(VType::Sales, 3, delhi, "07", "Central-ItemWise", 3));
    t.save(&far(VType::Sales, 4, abroad, "96", "Export-Taxable", 1));
    t.save(&far(VType::Sales, 5, ravi, "09", "Local-Exempt", 5));
    let back = Draft { lines: vec![line(i, 1, 1000)], ..convert(&t.db, s, VType::SalesReturn, day(2026, 4, 6)).unwrap() };
    t.save(&back);
    t.save(&far(VType::Purchase, 7, mill, "09", "Local-ItemWise", 4));
    t.save(&far(VType::Purchase, 8, small, "09", "Local-ItemWise", 1));
    t.save(&far(VType::Purchase, 9, mill, "09", "Local-Nil Rated", 6));
    let g = t.april(Report::Gst3b);
    assert_eq!(cells(&g, "(a) Outward"), ["4,000.00", "540.00", "90.00", "90.00"]);
    assert_eq!(cells(&g, "(b) Outward"), ["1,000.00", "180.00", "0.00", "0.00"]);
    assert_eq!(cells(&g, "(c) Other"), ["5,000.00", "", "", ""]);
    assert_eq!(cells(&g, "Unregistered persons: 07-Delhi"), ["3,000.00", "540.00", "", ""]);
    assert_eq!(cells(&g, "(A)(5)"), ["", "0.00", "360.00", "360.00"]);
    assert_eq!(cells(&g, "Not included: GST on purchases"), ["1,000.00", "", "90.00", "90.00"]);
    assert_eq!(cells(&g, "From composition suppliers, exempt and nil rated: intra"), ["6,000.00", "", "", ""]);
    assert_eq!(cells(&g, "Tax payable"), ["", "720.00", "90.00", "90.00"]);
    assert_eq!(cells(&g, "To be paid in cash"), ["", "180.00", "0.00", "0.00"]);
    assert_eq!(cells(&g, "ITC left"), ["", "0.00", "0.00", "0.00"]);
    assert_eq!(cells(&g, "You have exempt"), ["", "", "", ""]);
    let sum = t.april(Report::GstSummary);
    assert_eq!(row(&sum, "Output tax on sales: total")[2..5], ["90.00", "90.00", "720.00"]);
    let part = t.table(Report::Gst3b, day(2026, 4, 1), day(2026, 4, 10), 0);
    assert!(part.iter().any(|r| r[0].starts_with("These dates")) && !g.iter().any(|r| r[0].starts_with("These dates")));
}

#[test]
fn gstr3b_names_what_it_leaves_out() {
    let mut t = setup();
    let c = t.customer();
    let (cash, gst) = (t.sys("cash"), t.sys("out_cgst"));
    t.save(&acct(VType::Payment, day(2026, 4, 5), &[(gst, 990), (cash, -990)]));
    t.save(&acct(VType::Journal, day(2026, 4, 5), &[(c, 250), (gst, -250)]));
    let none = t.db.tax_categories().unwrap().into_iter().find(|c| c.kind == "none").unwrap().id;
    let i = t.item("Loose", 10, 100);
    let hsn = t.db.items().unwrap().into_iter().find(|x| x.id == i).unwrap().hsn;
    t.db.update_item_tax(&[(i, none, hsn)]).unwrap();
    t.save(&bill(VType::Sales, 6, c, vec![Line { tax: 0, ..line(i, 1, 300) }]));
    let comp = t.account("Small shop", "Sundry Debtors", "07", "07AAACH7409R1Z3");
    let g = t.april(Report::Gst3b);
    assert_eq!(cells(&g, "Not included: entries made by hand"), ["", "", "250.00", ""]);
    assert_eq!(cells(&g, "Not included: 0% sales"), ["300.00", "", "", ""]);
    assert_eq!(cells(&g, "(a) Outward")[0], "0.00");
    let mut a = t.db.accounts().unwrap().into_iter().find(|a| a.id == comp).unwrap();
    a.extra.insert("Type of Dealer".into(), "Composition".into());
    t.db.save_account(&a).unwrap();
    let soap = t.item("Soap", 100, 1000);
    t.save(&Draft { place: "07".into(), stype: "Central-ItemWise".into(), ..bill(VType::Sales, 7, comp, vec![line(soap, 1, 1000)]) });
    assert_eq!(cells(&t.april(Report::Gst3b), "Composition taxable persons: 07-Delhi"), ["1,000.00", "180.00", "", ""]);
}

#[test]
fn gstr3b_warns_about_imports_charges_and_negative_tax() {
    let mut t = setup();
    let from = t.account("Dubai seller", "Sundry Creditors", "96", "");
    let ravi = t.customer();
    let mut coded = |name: &str, code: &str| {
        let i = t.item(name, 100, 1000);
        let cat = t.db.items().unwrap().into_iter().find(|x| x.id == i).unwrap().tax_category_id;
        t.db.update_item_tax(&[(i, cat, code.into())]).unwrap();
        i
    };
    let (advice, blank, soap) = (coded("Advice", "9983"), coded("No code", ""), coded("Soap", "3401"));
    let import = |d, i, stype: &str| Draft { place: "96".into(), stype: stype.into(), ..bill(VType::Purchase, d, from, vec![Line { tax: tax_rate(stype, 1800), ..line(i, 1, 1000) }]) };
    t.save(&import(2, advice, "Export-Taxable"));
    t.save(&import(3, blank, "Export-Taxable"));
    t.save(&import(4, advice, "Central-Exempt"));
    t.save(&import(5, soap, "Central-Exempt"));
    let freight = t.sundry("Freight & Forwarding Charges").id;
    let round = t.sundry("Rounded Off (+)").id;
    let s = t.save(&Draft { sundries: vec![(freight, 50_000), (round, 30)], ..bill(VType::Sales, 6, ravi, vec![line(soap, 1, 1000)]) });
    let g = t.april(Report::Gst3b);
    assert_eq!(cells(&g, "(d) Inward"), ["1,000.00", "180.00", "0.00", "0.00"]);
    assert_eq!((cells(&g, "(A)(1)")[1], cells(&g, "(A)(2)")[1]), ("180.00", "180.00"));
    assert_eq!(cells(&g, "Reverse charge tax")[1], "180.00");
    assert_eq!(cells(&g, "To be paid in cash"), ["", "180.00", "0.00", "0.00"]);
    assert_eq!(cells(&g, "Taken as imported goods"), ["1,000.00", "180.00", "", ""]);
    assert_eq!(cells(&g, "Not included: services imported")[0], "1,000.00");
    assert_eq!(cells(&g, "Not included: goods imported")[0], "1,000.00");
    assert_eq!(cells(&g, "Not included: freight")[0], "500.00");
    let back = convert(&t.db, s, VType::SalesReturn, day(2026, 5, 2)).unwrap();
    t.save(&back);
    let may = t.table(Report::Gst3b, day(2026, 5, 1), day(2026, 5, 31), 0);
    assert_eq!(cells(&may, "(a) Outward")[2], "-90.00");
    assert_eq!(cells(&may, "Below zero"), ["", "", "-90.00", "-90.00"]);
    assert!(may[0][0].starts_with("Read"));
}

fn run(t: &T, r: Report, bank: i64, from: NaiveDate, to: NaiveDate, opts: bank::Options) -> reports::Table {
    reports::run(&t.db, r, &Filter { from, to, account: bank, item: 0, stock: true, bank: opts, show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() }).unwrap()
}
fn recon(t: &T, r: Report, bank: i64, from: NaiveDate, to: NaiveDate) -> Vec<Vec<String>> {
    run(t, r, bank, from, to, Default::default()).rows.into_iter().map(|r| r.cells).collect()
}
fn part(t: &T, bank: i64, amount: i64) -> bank::Key {
    bank::book(&t.db, bank).unwrap().into_iter().find(|i| i.amount == amount).unwrap_or_else(|| panic!("no part of {amount}")).key
}
fn cleared_on(t: &T, voucher: i64) -> Vec<String> {
    bank::cleared(&t.db.conn, voucher).unwrap().into_iter().map(|x| x.2).collect()
}
fn owned(v: &[&str]) -> Vec<String> { v.iter().map(|x| x.to_string()).collect() }

fn recorded() -> (T, i64, i64) {
    let mut t = setup();
    let (c, s) = (t.customer(), t.supplier());
    let b = t.account("Main Bank", "Bank Accounts", "", "");
    let old = |d: u32, number: &str, other_id: i64, amount: i64| OldCheque { id: 0, date: day(2026, 3, d), number: number.into(), other_id, amount, note: String::new() };
    let a = t.db.accounts().unwrap().into_iter().find(|a| a.id == b).unwrap();
    t.db.save_account_all(&a, &[], &[old(28, "OLD/1", c, 5_000), old(30, "OLD/2", s, -2_000)]).unwrap();
    let mut d = acct(VType::Receipt, day(2026, 4, 1), &[(b, 140), (c, -100), (s, -40)]);
    (d.entries[1].note, d.entries[2].note) = ("Chq 111".into(), "Chq 222".into());
    let got = t.save(&d);
    let mut d = acct(VType::Payment, day(2026, 4, 1), &[(s, 30), (b, -30)]);
    d.entries[0].note = "Chq 333".into();
    t.save(&d);
    let k = part(&t, b, 10_000);
    bank::clear(&mut t.db, k, Some(day(2026, 4, 5)), false).unwrap();
    (t, b, got)
}

#[test]
fn the_recorded_statement_and_lists_come_out() {
    let (t, b, _) = recorded();
    let (from, to) = (day(2026, 4, 1), day(2026, 4, 30));
    let st = |to: NaiveDate| recon(&t, Report::BankStatement, b, from, to);
    let amounts = |r: &[Vec<String>]| [0, 3, 4, 6, 7, 9].map(|n| r[n][1].clone());
    let april = st(to);
    assert_eq!(amounts(&april), ["110.00 Dr", "50.00", "40.00", "20.00", "30.00", "70.00 Dr"]);
    assert_eq!(april.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), [
        "Bank Balance as per ledger as on 30-04-2026", "", "Less :", "   Cheques deposited before 01-04-2026 but not cleared",
        "   Cheques deposited from 01-04-2026 to 30-04-2026 but not cleared", "Add :", "   Cheques issued before 01-04-2026 but not cleared",
        "   Cheques issued from 01-04-2026 to 30-04-2026 but not cleared", "", "Actual Bank Balance as on 30-04-2026"]);
    let third = st(day(2026, 4, 3));
    assert_eq!((third[4][1].as_str(), third[9][1].as_str()), ("140.00", "30.00 Cr"));

    let all = recon(&t, Report::BankAll, b, from, to);
    assert_eq!(all.len(), 4, "{all:?}");
    assert_eq!(all[0], owned(&["01-04-2026", "Rcpt", &all[0][2], "Ravi", "100.00", "", "05-04-2026", "140.00"]));
    assert_eq!(all[1], owned(&["", "", "", "Mill", "40.00", "", "", ""]));
    assert_eq!(all[2], owned(&["01-04-2026", "Pymt", &all[2][2], "Mill", "", "30.00", "", "30.00"]));
    assert_eq!(all[3], owned(&["", "", "", "Total", "140.00", "30.00", "", "170.00"]));

    let status = bank::Options { status: Some(day(2026, 4, 1)), narration: true, ..Default::default() };
    let open = run(&t, Report::BankUncleared, b, day(2026, 3, 28), to, status);
    assert!(open.period.contains("Main Bank") && open.period.contains("Entries Status as on : 01-04-2026"), "{}", open.period);
    let open: Vec<_> = open.rows.into_iter().map(|r| r.cells).collect();
    assert_eq!(open.len(), 6, "{open:?}");
    assert_eq!(open[0], owned(&["28-03-2026", "OpBl", "OLD/1", "Ravi", "50.00", "", "", "", ""]));
    assert_eq!((open[2][6].as_str(), open[2][8].as_str()), ("05-04-2026", "Chq 111"));
    assert_eq!(open[5], owned(&["", "", "", "Total", "190.00", "50.00", "", "170.00", ""]));

    let done = recon(&t, Report::BankCleared, b, day(2026, 4, 2), to);
    assert_eq!(done.len(), 2, "{done:?}");
    assert_eq!(done[0], owned(&["01-04-2026", "Rcpt", &done[0][2], "Ravi", "100.00", "", "05-04-2026", "140.00"]));
    let f = Filter { from, to, account: t.sys("cash"), item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() };
    assert!(reports::run(&t.db, Report::BankAll, &f).err().unwrap().contains("bank account"));
}

#[test]
fn accounts_show_by_the_chosen_name() {
    let (mut t, b, _) = recorded();
    let mut a = t.db.accounts().unwrap().into_iter().find(|a| a.name == "Ravi").unwrap();
    (a.alias, a.print_name) = ("RV".into(), "Ravi & Sons".into());
    t.db.save_account(&a).unwrap();
    let shown = |t: &T, by| run(t, Report::BankAll, b, day(2026, 4, 1), day(2026, 4, 30), bank::Options { by, ..Default::default() }).rows.iter().map(|r| r.cells[3].clone()).collect::<Vec<_>>();
    assert_eq!(shown(&t, bank::By::Alias)[..2], ["RV", "Mill"]);
    assert_eq!(shown(&t, bank::By::Print)[..2], ["Ravi & Sons", "Mill"]);
}

#[test]
fn a_contra_between_two_banks_clears_separately_and_an_odd_entry_stays_whole() {
    let mut t = setup();
    let c = t.customer();
    let a = t.account("Main Bank", "Bank Accounts", "", "");
    let b = t.account("Other Bank", "Bank Accounts", "", "");
    let id = t.save(&acct(VType::Contra, day(2026, 4, 3), &[(a, 100), (b, -100)]));
    let k = part(&t, a, 10_000);
    bank::clear(&mut t.db, k, Some(day(2026, 4, 4)), false).unwrap();
    assert_eq!(bank::cleared(&t.db.conn, id).unwrap(), [(a, 10_000, "2026-04-04".to_string())]);
    let k = part(&t, b, -10_000);
    bank::clear(&mut t.db, k, Some(day(2026, 4, 6)), false).unwrap();
    assert_eq!(cleared_on(&t, id), ["2026-04-04", "2026-04-06"]);
    let charges = t.sys("bankchg");
    t.save(&acct(VType::Journal, day(2026, 4, 7), &[(a, 98), (charges, 2), (c, -100)]));
    let whole: Vec<_> = bank::book(&t.db, a).unwrap().into_iter().filter(|i| i.date == day(2026, 4, 7)).collect();
    assert_eq!((whole.len(), whole[0].amount, whole[0].other), (1, 9_800, c));
    assert!(matches!(whole[0].key, bank::Key::Part(_, 0)));
    let k = whole[0].key;
    bank::clear(&mut t.db, k, Some(day(2026, 4, 8)), false).unwrap();
    bank::clear(&mut t.db, k, Some(day(2026, 4, 9)), false).unwrap();
    assert_eq!(t.db.conn.query_row("SELECT count(*) FROM clearing", [], |r| r.get::<_, i64>(0)).unwrap(), 3);
}

#[test]
fn editing_a_voucher_keeps_each_part_with_its_date_and_delete_is_noted() {
    let (mut t, b, id) = recorded();
    let k = part(&t, b, 4_000);
    bank::clear(&mut t.db, k, Some(day(2026, 4, 7)), false).unwrap();
    let mut d = load(&t.db, id).unwrap();
    d.entries.swap(1, 2);
    d.narration = "swapped".into();
    assert!(warnings(&t.db, &d).unwrap().is_empty());
    t.save(&d);
    let parts = |t: &T| bank::book(&t.db, b).unwrap().into_iter().filter(|i| i.voucher == id).map(|i| (i.amount, i.cleared)).collect::<Vec<_>>();
    assert_eq!(parts(&t), [(4_000, Some(day(2026, 4, 7))), (10_000, Some(day(2026, 4, 5)))]);
    d.date = day(2026, 4, 6);
    let w = warnings(&t.db, &d).unwrap();
    assert!(w[0].contains("100.00 Dr on 05-04-2026") && !w[0].contains("07-04-2026"), "{w:?}");
    t.save(&d);
    assert_eq!(parts(&t), [(4_000, Some(day(2026, 4, 7))), (10_000, None)]);
    delete(&mut t.db, id).unwrap();
    let log: String = t.db.conn.query_row("SELECT detail FROM audit ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!(log.contains("bank clearing 07-04-2026 of 40.00 Dr removed"), "{log}");
    assert_eq!(t.db.conn.query_row("SELECT count(*) FROM clearing", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn old_cheques_are_checked_kept_and_protect_their_accounts() {
    let (mut t, b, _) = recorded();
    let before = t.db.old_cheques(b).unwrap();
    assert_eq!(before.len(), 2);
    assert_eq!(t.balance(b), 11_000, "old cheques never change the balance");
    let k = bank::Key::Old(before[0].id);
    assert!(bank::clear(&mut t.db, k, Some(day(2026, 3, 31)), false).unwrap_err().contains("books start"));
    bank::clear(&mut t.db, k, Some(day(2026, 4, 2)), false).unwrap();
    let dates = |t: &T| bank::book(&t.db, b).unwrap().into_iter().filter(|i| matches!(i.key, bank::Key::Old(_))).map(|i| i.cleared).collect::<Vec<_>>();
    let a = t.db.accounts().unwrap().into_iter().find(|a| a.id == b).unwrap();
    t.db.save_account(&a).unwrap();
    assert_eq!(dates(&t), [Some(day(2026, 4, 2)), None]);
    let mut list = t.db.old_cheques(b).unwrap();
    t.db.save_account_all(&a, &[], &list).unwrap();
    assert_eq!(dates(&t), [Some(day(2026, 4, 2)), None]);
    assert!(t.db.cheque_warnings(b, &list).unwrap().is_empty());
    list[0].amount = 6_000;
    assert_eq!(t.db.cheque_warnings(b, &list).unwrap(), ["Old cheque OLD/1 50.00 Dr was cleared on 02-04-2026. That date will be removed"]);
    t.db.save_account_all(&a, &[], &list).unwrap();
    assert_eq!(dates(&t), [None, None]);
    let log: String = t.db.conn.query_row("SELECT detail FROM audit ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!(log.contains("OLD/1 60.00 Dr") && log.contains("bank clearing 02-04-2026"), "{log}");
    for (change, why) in [(OldCheque { date: day(2026, 4, 1), ..list[0].clone() }, "before the books start"), (OldCheque { amount: 0, ..list[0].clone() }, "amount"),
        (OldCheque { other_id: b, ..list[0].clone() }, "other than"), (OldCheque { other_id: 0, ..list[0].clone() }, "account")] {
        let e = t.db.save_account_all(&a, &[], &[change]).unwrap_err();
        assert!(e.contains(why), "{e}");
    }
    let mut moved = a.clone();
    moved.group_id = t.db.groups().unwrap().iter().find(|g| g.name == "Sundry Debtors").unwrap().id;
    assert!(t.db.save_account(&moved).unwrap_err().contains("bank"));
    let spare = t.account("Spare", "Sundry Debtors", "09", "");
    list[1].other_id = spare;
    t.db.save_account_all(&a, &[], &list).unwrap();
    assert!(t.db.delete_account(spare).unwrap_err().contains("Main Bank"));
    let mut co = t.db.company().unwrap();
    co.books_from = day(2026, 3, 1);
    assert!(t.db.save_company(&co).unwrap_err().contains("uncleared"));
    let lone = t.account("Lone Bank", "Bank Accounts", "", "");
    let a = t.db.accounts().unwrap().into_iter().find(|a| a.id == lone).unwrap();
    t.db.save_account_all(&a, &[], &[OldCheque { id: 0, ..list[1].clone() }]).unwrap();
    t.db.delete_account(lone).unwrap();
    assert!(t.db.old_cheques(lone).unwrap().is_empty());
    let log: String = t.db.conn.query_row("SELECT detail FROM audit ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!(log.contains("Lone Bank") && log.contains("OLD/2 20.00 Cr"), "{log}");
}

#[test]
fn clearing_dates_follow_their_voucher_and_respect_frozen_periods() {
    let mut t = setup();
    let c = t.customer();
    let b = t.account("Main Bank", "Bank Accounts", "", "");
    let id = t.save(&acct(VType::Receipt, day(2026, 4, 3), &[(b, 500), (b, 200), (c, -700)]));
    let e = part(&t, b, 50_000);
    assert!(bank::clear(&mut t.db, e, Some(day(2026, 4, 2)), false).unwrap_err().contains("before the voucher date"));
    bank::clear(&mut t.db, e, Some(day(2026, 4, 6)), false).unwrap();
    assert_eq!(cleared_on(&t, id).len(), 1);
    bank::clear(&mut t.db, e, Some(day(2026, 4, 6)), true).unwrap();
    assert_eq!(cleared_on(&t, id), ["2026-04-06", "2026-04-06"]);
    let other = part(&t, b, 20_000);
    bank::clear(&mut t.db, other, None, false).unwrap();
    bank::clear(&mut t.db, other, Some(day(2026, 4, 20)), true).unwrap();
    assert_eq!(cleared_on(&t, id), ["2026-04-06", "2026-04-20"], "a date already entered is kept");
    bank::clear(&mut t.db, e, None, true).unwrap();
    assert!(cleared_on(&t, id).is_empty());
    bank::clear(&mut t.db, e, Some(day(2026, 4, 6)), true).unwrap();
    let mut d = load(&t.db, id).unwrap();
    d.narration = "deposit".into();
    d.date = day(2026, 4, 5);
    assert!(warnings(&t.db, &d).unwrap().is_empty());
    t.save(&d);
    assert_eq!(cleared_on(&t, id).len(), 2);
    let mut d = load(&t.db, id).unwrap();
    (d.entries[1].amount, d.entries[2].amount) = (30_000, -80_000);
    assert!(warnings(&t.db, &d).unwrap()[0].contains("06-04-2026"));
    t.save(&d);
    assert_eq!(bank::cleared(&t.db.conn, id).unwrap(), [(b, 50_000, "2026-04-06".to_string())]);
    let log: String = t.db.conn.query_row("SELECT detail FROM audit ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!(log.contains("bank clearing 06-04-2026 of 200.00 Dr removed"), "{log}");
    assert!(bank::clear(&mut t.db, bank::Key::Part(999, 0), None, false).unwrap_err().contains("refresh"));
    let mut co = t.db.company().unwrap();
    co.freeze = Some(day(2026, 4, 5));
    t.db.save_company(&co).unwrap();
    let e = part(&t, b, 50_000);
    assert!(bank::clear(&mut t.db, e, Some(day(2026, 4, 5)), true).unwrap_err().contains("frozen"));
    assert_eq!(cleared_on(&t, id), ["2026-04-06"], "nothing changes when one line is refused");
    bank::clear(&mut t.db, e, None, false).unwrap();
    bank::clear(&mut t.db, e, Some(day(2026, 4, 9)), false).unwrap();
    co.freeze = Some(day(2026, 4, 9));
    t.db.save_company(&co).unwrap();
    assert!(bank::clear(&mut t.db, e, None, false).unwrap_err().contains("frozen"));
}

#[test]
fn a_bill_paid_into_the_bank_keeps_its_clearing_date() {
    let mut t = setup();
    let a = t.item("Soap", 100, 1000);
    let b = t.account("Main Bank", "Bank Accounts", "09", "");
    let id = t.save(&bill(VType::Sales, 2, b, vec![line(a, 1, 100)]));
    let k = bank::book(&t.db, b).unwrap()[0].key;
    bank::clear(&mut t.db, k, Some(day(2026, 4, 4)), true).unwrap();
    let one = bank::book(&t.db, b).unwrap();
    assert_eq!((one.len(), one[0].amount, one[0].whole, one[0].other), (1, 11_800, 11_800, t.sys("sales")));
    let n = cleared_on(&t, id).len();
    assert!(n > 0);
    let mut d = load(&t.db, id).unwrap();
    d.narration = "UPI".into();
    assert!(!warnings(&t.db, &d).unwrap().iter().any(|w| w.contains("cleared")));
    t.save(&d);
    assert_eq!(cleared_on(&t, id), vec!["2026-04-04"; n]);
    d.lines[0].rate = 20_000;
    assert!(warnings(&t.db, &d).unwrap().iter().any(|w| w.contains("cleared")));
}

#[test]
fn older_files_move_their_clearing_dates_onto_every_part() {
    for from in [1, 2, 3] {
        let mut t = setup();
        let (c, s) = (t.customer(), t.supplier());
        let b = t.account("Main Bank", "Bank Accounts", "", "");
        let id = t.save(&acct(VType::Receipt, day(2026, 4, 3), &[(b, 140), (c, -100), (s, -40)]));
        let path = t.db.path.clone();
        t.db.conn.execute_batch("ALTER TABLE item DROP COLUMN min_level; DROP TABLE price_level; DROP TABLE clearing; DROP TABLE old_cheque; ALTER TABLE item DROP COLUMN alt_unit_id; ALTER TABLE item DROP COLUMN factor; ALTER TABLE item DROP COLUMN con_type; ALTER TABLE item DROP COLUMN sale_on; ALTER TABLE item DROP COLUMN purc_on; ALTER TABLE item DROP COLUMN alt_sale; ALTER TABLE item DROP COLUMN alt_min; ALTER TABLE item DROP COLUMN alt_purc; ALTER TABLE item DROP COLUMN def_sale; ALTER TABLE item DROP COLUMN def_purc; ALTER TABLE voucher_item DROP COLUMN qty_x; ALTER TABLE voucher_item DROP COLUMN unit_id; ALTER TABLE voucher_item DROP COLUMN typed; ALTER TABLE voucher_item DROP COLUMN num; ALTER TABLE voucher_item DROP COLUMN den; ALTER TABLE stock DROP COLUMN physical_x; ALTER TABLE stock DROP COLUMN book_x; ALTER TABLE stock DROP COLUMN cost_x;").unwrap();
        if from == 3 {
            t.db.conn.execute_batch(&format!("ALTER TABLE entry ADD COLUMN cleared TEXT NOT NULL DEFAULT ''; UPDATE entry SET cleared='2026-04-05' WHERE account_id={b};")).unwrap();
        }
        if from == 1 {
            t.db.conn.execute_batch("ALTER TABLE voucher DROP COLUMN series_id; DROP TABLE voucher_series; DROP TABLE ref_adj; DROP TABLE bill_ref; ALTER TABLE item DROP COLUMN tax_category_id; DROP TABLE tax_category; ALTER TABLE bill_sundry DROP COLUMN before_tax; ALTER TABLE sundry DROP COLUMN before_tax;").unwrap();
        }
        t.db.conn.pragma_update(None, "user_version", from).unwrap();
        t.db = Db::open(&path).unwrap();
        assert_eq!(load(&t.db, id).unwrap().entries.len(), 3);
        assert_eq!(cleared_on(&t, id), if from == 3 { vec!["2026-04-05"; 2] } else { vec![] }, "from {from}");
        assert!(t.db.conn.prepare("SELECT cleared FROM entry").is_err() && t.db.old_cheques(b).unwrap().is_empty());
        let copies = std::fs::read_dir(t.dir.join("Backups")).unwrap().count();
        assert_eq!(copies, 1);
    }
}

#[test]
fn a_failed_upgrade_changes_nothing() {
    let mut t = setup();
    let path = t.db.path.clone();
    t.db.conn.execute_batch("DROP TABLE clearing; ALTER TABLE entry ADD COLUMN cleared TEXT NOT NULL DEFAULT ''; PRAGMA user_version=3;").unwrap();
    assert!(Db::open(&path).is_err());
    t.db = Db { conn: rusqlite::Connection::open(&path).unwrap(), path };
    assert_eq!(t.db.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 3);
    assert!(t.db.conn.prepare("SELECT cleared FROM entry").is_ok() && t.db.conn.prepare("SELECT 1 FROM clearing").is_err());
}

#[test]
fn clearing_dates_stay_with_their_own_cheque() {
    let mut t = setup();
    let c = t.customer();
    let b = t.account("Main Bank", "Bank Accounts", "", "");
    let mut d = acct(VType::Receipt, day(2026, 4, 3), &[(b, 500), (b, 500), (c, -1000)]);
    (d.entries[0].note, d.entries[1].note) = ("Chq 111".into(), "Chq 222".into());
    let id = t.save(&d);
    let dates = |t: &T| -> Vec<(String, String)> {
        bank::book(&t.db, b).unwrap().into_iter().map(|i| (i.note, i.cleared.map_or(String::new(), money::iso))).collect()
    };
    let second = bank::book(&t.db, b).unwrap()[1].key;
    bank::clear(&mut t.db, second, Some(day(2026, 4, 6)), false).unwrap();
    let p = |a: &str, b: &str| (a.to_string(), b.to_string());
    let mut d = load(&t.db, id).unwrap();
    d.narration = "two cheques".into();
    t.save(&d);
    assert_eq!(dates(&t), [p("Chq 111", ""), p("Chq 222", "2026-04-06")]);
    let mut d = load(&t.db, id).unwrap();
    d.entries[1].note = "Chq 223".into();
    let w = warnings(&t.db, &d).unwrap();
    assert!(w.len() == 1 && w[0].contains("Chq 222") && w[0].contains("06-04-2026") && w[0].contains("Chq 223"), "{w:?}");
    d.entries.swap(0, 1);
    t.save(&d);
    assert_eq!(dates(&t), [p("Chq 223", "2026-04-06"), p("Chq 111", "")]);
    let mut d = load(&t.db, id).unwrap();
    d.entries.remove(0);
    d.entries[1].amount = -50_000;
    assert!(warnings(&t.db, &d).unwrap()[0].contains("500.00 Dr on 06-04-2026"));
    t.save(&d);
    assert!(cleared_on(&t, id).is_empty());
}

#[test]
fn a_date_is_dropped_when_the_cheque_cannot_be_told_apart() {
    let mut t = setup();
    let c = t.customer();
    let b = t.account("Main Bank", "Bank Accounts", "", "");
    let id = t.save(&acct(VType::Receipt, day(2026, 4, 3), &[(b, 500), (b, 500), (c, -1000)]));
    let e = bank::book(&t.db, b).unwrap()[0].key;
    bank::clear(&mut t.db, e, Some(day(2026, 4, 6)), false).unwrap();
    let mut d = load(&t.db, id).unwrap();
    d.entries.remove(0);
    d.entries[1].amount = -50_000;
    assert_eq!(warnings(&t.db, &d).unwrap().len(), 1);
    t.save(&d);
    assert!(cleared_on(&t, id).is_empty());
}

fn level(sale: bool, cat: &str, price: i64, alt_price: i64) -> Level { Level { sale, cat: cat.into(), price, alt_price, ..Default::default() } }

impl T {
    fn pen(&mut self, sale_on: i64) -> Item {
        let alt = AltUnit { unit_id: 4, factor: 12_000, main_per_alt: true, sale_on, sale_price: 11_500, ..Default::default() };
        let levels = vec![level(true, "A", 950, 11_000), level(true, "B", 900, 0), Level { disc: 1000, mrp: 1100, ..level(true, "D", 0, 0) }];
        let id = self.db.save_item(&Item { name: "Pen".into(), group_id: 1, unit_id: 1, tax: 1800, sale_price: 1000, purchase_price: 800, alt: Some(alt), levels, ..Default::default() }).unwrap();
        self.db.items().unwrap().into_iter().find(|i| i.id == id).unwrap()
    }
    fn lists_on(&mut self) {
        self.db.set_options(&[("pricelist_sale".into(), true), ("pricelist_purc".into(), true)]).unwrap();
    }
    fn in_category(&mut self, id: i64, sale: &str) {
        let mut a = self.db.accounts().unwrap().into_iter().find(|a| a.id == id).unwrap();
        a.extra.insert("sale_cat".into(), sale.into());
        self.db.save_account(&a).unwrap();
    }
}

#[test]
fn a_new_line_takes_the_list_price_and_discount() {
    let mut t = setup();
    let pen = t.pen(2);
    let rates = |cat: &str| (pen.price_for(1, true, cat), pen.price_for(4, true, cat));
    assert_eq!(rates(""), ((1000, 0), (11_500, 0)));
    assert_eq!(rates("A"), ((950, 0), (11_000, 0)));
    assert_eq!(rates("B"), ((900, 0), (10_800, 0)), "a blank dozen price is twelve of the list's pieces");
    assert_eq!(rates("C"), ((1000, 0), (11_500, 0)));
    assert_eq!(rates("D"), ((1000, 1000), (11_500, 1000)));
    assert_eq!(pen.price_for(1, false, "A"), (800, 0));
    let mut main_only = pen.clone();
    main_only.alt.as_mut().unwrap().sale_on = ON_MAIN;
    assert_eq!((main_only.price_for(4, true, "B"), main_only.reprice(4, true, "B")), ((10_800, 0), Some((10_800, 0))));
}

#[test]
fn a_partys_category_counts_only_while_its_side_is_on() {
    let mut t = setup();
    let c = t.customer();
    t.in_category(c, "B");
    assert_eq!(t.db.price_category(c, true).unwrap(), "");
    t.db.set_options(&[("pricelist_purc".into(), true)]).unwrap();
    assert_eq!((t.db.price_category(c, true).unwrap(), t.db.price_category(c, false).unwrap()), ("".into(), "".into()));
    t.lists_on();
    assert_eq!(t.db.price_category(c, true).unwrap(), "B");
    for bad in ["AB", "1", "a"] {
        let mut a = t.db.accounts().unwrap().into_iter().find(|a| a.id == c).unwrap();
        a.extra.insert("sale_cat".into(), bad.into());
        assert!(t.db.save_account(&a).unwrap_err().contains("Price Category"), "{bad}");
    }
}

#[test]
fn price_levels_are_kept_audited_and_deleted_with_their_item() {
    let mut t = setup();
    let mut pen = t.pen(2);
    assert_eq!(pen.levels.len(), 3);
    pen.levels[0].price = 975;
    t.db.save_item(&pen).unwrap();
    assert_eq!(t.db.items().unwrap()[0].levels[0].price, 975);
    let last: String = t.db.conn.query_row("SELECT detail FROM audit ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!(last.contains("Sales A 9.75") && last.contains("110.00"), "{last}");
    pen.levels[0].price = -1;
    assert!(t.db.save_item(&pen).unwrap_err().contains("negative"));
    pen.levels[0] = Level { disc: 10_001, ..level(true, "A", 1, 0) };
    assert!(t.db.save_item(&pen).is_err());
    pen.levels = vec![level(true, "a", 1, 0)];
    assert!(t.db.save_item(&pen).is_err());
    t.db.delete_item(pen.id).unwrap();
    assert_eq!(t.db.conn.query_row("SELECT count(*) FROM price_level", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
}

#[test]
fn a_levels_mrp_is_stored_but_does_not_change_a_bill() {
    let mut t = setup();
    let pen = t.pen(2);
    assert_eq!(pen.level(true, "D").map(|l| (l.mrp, l.disc)), Some((1100, 1000)));
    let c = t.customer();
    t.in_category(c, "D");
    t.lists_on();
    let d = bill(VType::Sales, 2, c, vec![Line { rate: 1200, ..line(pen.id, 1, 0) }]);
    assert!(alarms::price(&t.db, VType::Sales, &pen, &d.lines[0]).is_none());
}

#[test]
fn a_minimum_for_the_main_unit_is_not_applied_to_the_other_unit() {
    let mut t = setup();
    let mut pen = t.pen(1);
    (pen.min_price, pen.mrp) = (5_000, 6_000);
    pen.alt.as_mut().unwrap().sale_on = ON_MAIN;
    t.db.save_settings("Warning Alarms", &[("alarm_minprice".into(), "1".into())]).unwrap();
    t.db.save_item(&pen).unwrap();
    let main = Line { rate: 4_000, ..line(pen.id, 1, 0) };
    let ask = |l: &Line| alarms::price(&t.db, VType::Sales, &pen, l).map(|a| a.text);
    assert!(ask(&main).unwrap().contains("minimum"));
    let dear = bill(VType::Sales, 2, 1, vec![main.clone(), Line { rate: 7_000, ..main.clone() }]);
    let all = alarms::finishing(&t.db, &dear).unwrap();
    assert!(all.len() == 1 && all[0].0.contains("line 2") && !all[0].1, "{all:?}");
    assert!(ask(&Line { rate: 7_000, ..main.clone() }).is_none());
    let alt = pen.conversion(pen.alt.as_ref().unwrap().unit_id);
    assert!(ask(&Line { alt, rate: 1, ..main }).is_none());
}

#[test]
fn a_new_party_list_reprices_only_the_items_it_has_a_price_for() {
    let mut t = setup();
    let pen = t.pen(2);
    assert_eq!(pen.reprice(1, true, "A"), Some((950, 0)));
    assert_eq!(pen.reprice(4, true, "B"), Some((11_500, 0)), "on a party change a blank dozen price is the item's own");
    assert_eq!(pen.reprice(1, true, "B"), Some((900, 0)));
    assert_eq!((pen.reprice(1, true, "D"), pen.reprice(4, true, "D")), (Some((1000, 1000)), Some((11_500, 1000))));
    assert_eq!((pen.reprice(1, true, ""), pen.reprice(4, true, "")), (Some((1000, 0)), Some((11_500, 0))), "a party without a category gets the item's price");
    assert_eq!(pen.reprice(1, true, "C"), None);
    assert_eq!(pen.reprice(1, false, "A"), None);
}

#[test]
fn the_price_list_shows_own_prices_beside_one_category() {
    let mut t = setup();
    t.pen(2);
    let run = |t: &T, purchase: bool, cat: &str| {
        let f = Filter { from: day(2026, 4, 1), to: day(2026, 4, 1), account: 0, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: (purchase, cat.into()), numbers: Default::default(), profit: Default::default(), analysis: Default::default() };
        reports::run(&t.db, Report::PriceList, &f).unwrap()
    };
    assert_eq!(run(&t, false, "B").rows.len(), 1, "no dozen row while alternate units are off");
    t.db.set_options(&[("altunit".into(), true)]).unwrap();
    let list = |purchase: bool, cat: &str| {
        let table = run(&t, purchase, cat);
        (table.columns.iter().map(|c| c.0).collect::<Vec<_>>(), table.rows.into_iter().map(|r| r.cells.join("|")).collect::<Vec<_>>(), table.period)
    };
    let (columns, rows, period) = list(false, "B");
    assert_eq!(columns, ["Item", "Unit", "Own Price (Rs.)", "Category Price (Rs.)", "MRP (Rs.)", "Discount (%)"]);
    assert_eq!(rows, ["Pen|Pcs.|10.00|9.00||", "Pen|Dozen|115.00|108.00||"], "the dozen price a new bill line takes");
    assert_eq!(period, "Sales prices, Price Category B");
    let ten = money::pct(1000);
    assert_eq!(list(false, "D").1, [format!("Pen|Pcs.|10.00||11.00|{ten}"), format!("Pen|Dozen|115.00|||{ten}")]);
    let (columns, rows, period) = list(true, "");
    assert_eq!(columns, ["Item", "Unit", "Own Price (Rs.)"]);
    assert_eq!(rows, ["Pen|Pcs.|8.00", "Pen|Dozen|96.00"]);
    assert_eq!(period, "Purchase prices");
}

#[test]
fn stock_levels_count_all_godowns_dozens_and_the_bill_being_changed() {
    let mut t = setup();
    let c = t.customer();
    let mut pen = t.pen(1);
    pen.opening_qty = 100_000;
    t.db.save_item(&pen).unwrap();
    let left = |t: &T| money::whole(stock_all(&t.db, pen.id, 0).unwrap());
    let have = left(&t);
    let shop = t.db.save_simple(bookish::db::Simple::Godown, 0, "Shop").unwrap();
    let mut mv = bill(VType::StockTransfer, 2, 0, vec![line(pen.id, 5, 0)]);
    mv.godown2_id = shop;
    t.save(&mv);
    assert_eq!(left(&t), have, "a move between godowns changes nothing");
    pen.reorder = have - 11_000;
    pen.min_level = have - 13_000;
    t.db.save_item(&pen).unwrap();
    let dozen = pen.conversion(pen.alt.as_ref().unwrap().unit_id);
    let d = bill(VType::Sales, 2, c, vec![Line { alt: dozen, ..line(pen.id, 1, 0) }]);
    let asked = |t: &T, d: &Draft| alarms::finishing(&t.db, d).unwrap().into_iter().map(|a| a.0).collect::<Vec<_>>();
    assert!(matches!(&asked(&t, &d)[..], [one] if one.contains("Reorder")), "{:?}", asked(&t, &d));
    let id = t.save(&d);
    let saved = load(&t.db, id).unwrap();
    assert_eq!(asked(&t, &saved).len(), 1, "its own quantity is not counted twice");
    let more = bill(VType::Sales, 2, c, vec![line(pen.id, 2, 0)]);
    assert_eq!(asked(&t, &more).len(), 2);
    assert!(asked(&t, &bill(VType::Purchase, 2, c, vec![line(pen.id, 2, 0)])).is_empty());
    assert_eq!(asked(&t, &stock_draft(VType::StockJournal, 2, vec![moved(pen.id, 2, 0), moved(pen.id, -2, 0)])).len(), 2, "what is made again is not taken off");
    assert!(asked(&t, &stock_draft(VType::StockJournal, 2, vec![moved(pen.id, 2, 0)])).is_empty());
    let mut mv = stock_draft(VType::StockTransfer, 2, vec![line(pen.id, 2, 0)]);
    mv.godown2_id = shop;
    assert!(asked(&t, &mv).is_empty(), "a move between godowns takes nothing out");
}

#[test]
fn a_version_six_file_gets_a_blank_minimum_level_and_keeps_its_reorder_level() {
    let mut t = setup();
    let mut pen = t.pen(1);
    pen.reorder = 7_000;
    t.db.save_item(&pen).unwrap();
    let path = t.db.path.clone();
    t.db.conn.execute_batch("ALTER TABLE item DROP COLUMN min_level; PRAGMA user_version=6;").unwrap();
    t.db = Db::open(&path).unwrap();
    let i = t.db.items().unwrap().into_iter().find(|i| i.id == pen.id).unwrap();
    assert_eq!((i.min_level, i.reorder), (0, 7_000));
    assert!(!i.levels.is_empty(), "price levels are kept");
}

#[test]
fn stock_is_valued_at_the_average_as_it_stood_on_each_day() {
    let mut t = setup();
    let (c, s, a) = (t.customer(), t.supplier(), t.item("Soap", 10, 1000));
    let on = |t: &T, d| reports::stock_value(&t.db, day(2026, 4, d)).unwrap();
    t.save(&bill(VType::Sales, 1, c, vec![line(a, 9, 135)]));
    assert_eq!(on(&t, 1), 10_000, "nine leave at 100 each");
    t.save(&bill(VType::Purchase, 5, s, vec![line(a, 10, 200)]));
    assert_eq!(on(&t, 5), 210_000, "a later purchase does not change what the sale cost");
    t.save(&bill(VType::SalesReturn, 10, c, vec![line(a, 1, 135)]));
    assert_eq!(on(&t, 10), 229_091, "goods come back at that day's average");
    t.save(&bill(VType::Purchase, 10, s, vec![line(a, 12, 250)]));
    assert_eq!(on(&t, 10), 532_174, "the day's purchases count first, whenever they were typed");
    assert_eq!((on(&t, 1), on(&t, 5)), (10_000, 210_000));
    let row = reports::stock(&t.db, day(2026, 4, 10)).unwrap().remove(0);
    assert_eq!((row.book, row.rate), (24_000, 22_174));
}

fn traded() -> (T, i64, i64) {
    let mut t = setup();
    let (c, s, a) = (t.customer(), t.supplier(), t.item("Soap", 10, 1000));
    t.save(&bill(VType::Sales, 1, c, vec![line(a, 9, 135)]));
    t.save(&bill(VType::Purchase, 5, s, vec![line(a, 10, 200)]));
    t.save(&bill(VType::SalesReturn, 10, c, vec![line(a, 1, 135)]));
    t.save(&bill(VType::Purchase, 10, s, vec![line(a, 12, 250)]));
    (t, c, a)
}

fn profit(t: &T, r: Report, account: i64, item: i64, o: bookish::profit::Options) -> reports::Table {
    reports::run(&t.db, r, &Filter { from: day(2026, 4, 1), to: day(2026, 4, 30), account, item, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: o, analysis: Default::default() }).unwrap()
}

fn lines_of(t: &reports::Table) -> Vec<String> { t.rows.iter().map(|r| r.cells.join("|")).collect() }

fn heads(t: &reports::Table) -> String { t.columns.iter().map(|c| c.0).collect::<Vec<_>>().join("|") }

#[test]
fn bill_wise_profit_takes_each_sale_at_that_days_average() {
    let (t, c, _) = traded();
    let plain = profit(&t, Report::ProfitBills, 0, 0, Default::default());
    assert_eq!(heads(&plain), "Date|Vch No.|Account|Sales Amt.|Cost Amt.|Profit/Loss|Profit %");
    assert_eq!(lines_of(&plain), ["01-04-2026|1/2026-27|Ravi|1,215.00|900.00|315.00|35.00", "Total|||1,215.00|900.00|315.00|", "||Average GP Ratio : 25.93 %||||"]);
    assert!(plain.period.contains("Voucher Series : All"), "{}", plain.period);
    let all = profit(&t, Report::ProfitBills, 0, 0, bookish::profit::Options { returns: true, details: true, ..Default::default() });
    assert_eq!(heads(&all), "Date|Type|Vch No.|Account|Item|Qty.|Unit|Sales Amt.|Cost Amt.|Profit/Loss|Profit %");
    let rows = lines_of(&all);
    assert!(rows[0].starts_with("01-04-2026|Sale|1/2026-27|Ravi|Soap|9|") && rows[0].ends_with("|1,215.00|900.00|315.00|35.00"), "{rows:?}");
    assert!(rows[1].starts_with("10-04-2026|SlRt|1/2026-27|Ravi|Soap|-1|") && rows[1].contains("|-135.00|-221.74|86.74|"), "{rows:?}");
    assert_eq!(rows[2], "Total|||||||1,080.00|678.26|401.74|");
    assert!(matches!(all.rows[0].link, reports::Link::Voucher(_)));
    let one = profit(&t, Report::ProfitParty, c, 0, Default::default());
    assert_eq!(heads(&one), "Date|Vch No.|Sales Amt.|Cost Amt.|Profit/Loss|Profit %");
    assert_eq!(lines_of(&one)[0], "01-04-2026|1/2026-27|1,215.00|900.00|315.00|35.00");
    assert!(one.title.ends_with(": Ravi"), "{}", one.title);
}

#[test]
fn an_item_twice_on_a_bill_is_one_row_and_only_cost_changing_sundries_move_sales() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 10, 1000));
    let mut d = bill(VType::Sales, 1, c, vec![line(a, 2, 150), line(a, 3, 150)]);
    d.sundries = vec![(t.sundry("Discount").id, -5_000), (t.sundry("Freight & Forwarding Charges").id, 2_000)];
    t.save(&d);
    let r = profit(&t, Report::ProfitBills, 0, 0, bookish::profit::Options { details: true, ..Default::default() });
    assert!(lines_of(&r)[0].contains("|Soap|5|") && lines_of(&r)[0].ends_with("|700.00|500.00|200.00|40.00"), "{:?}", lines_of(&r));
    assert_eq!(lines_of(&r).len(), 3);
}

#[test]
fn party_wise_and_item_wise_profit_agree_with_the_bills() {
    let (mut t, c, a) = traded();
    t.account("Idle", "Sundry Debtors", "09", "");
    let with = bookish::profit::Options { returns: true, ..Default::default() };
    let parties = profit(&t, Report::ProfitParties, 0, 0, with.clone());
    assert_eq!((heads(&parties).as_str(), lines_of(&parties)), ("Account|Profit/Loss(Amt.)", vec!["Ravi|401.74".into(), "Total|401.74".into()]));
    assert_eq!(parties.rows[0].link, reports::Link::Party(c));
    let items = profit(&t, Report::ProfitItems, 0, 0, Default::default());
    assert_eq!(heads(&items), "Item Details|Opening Amt.|Amt. In|Amt. Out|Closing Amt|Gross Profit|GP Ratio");
    assert_eq!(lines_of(&items), ["Soap|1,000.00|5,135.00|1,215.00|5,321.74|401.74|33.07", "Total|1,000.00|5,135.00|1,215.00|5,321.74|401.74|", "Average GP Ratio : 33.07 %||||||"]);
    assert_eq!(items.rows[0].link, reports::Link::Item(a));
    let q = profit(&t, Report::ProfitItems, 0, 0, bookish::profit::Options { qty: true, ..Default::default() });
    assert_eq!(heads(&q), "Item Details|Opening Qty.|Opening Amt.|Qty. In|Amt. In|Qty. Out|Amt. Out|Closing Qty.|Closing Amt|Gross Profit|GP Ratio");
    assert!(lines_of(&q)[0].starts_with("Soap|10|1,000.00|23|5,135.00|9|1,215.00|24|5,321.74|401.74"), "{:?}", lines_of(&q));
    let plain = profit(&t, Report::ProfitSold, 0, 0, Default::default());
    assert!(lines_of(&plain)[0].ends_with("|315.00"), "returns are left out unless asked: {:?}", lines_of(&plain));
    assert_eq!(lines_of(&profit(&t, Report::ProfitItemBills, 0, a, Default::default())).len(), 3);
    let sold = profit(&t, Report::ProfitSold, 0, 0, with.clone());
    assert_eq!(heads(&sold), "Item Name|Unit|Profit/Loss(Amt.)");
    assert!(lines_of(&sold)[0].starts_with("Soap|") && lines_of(&sold)[0].ends_with("|401.74"), "{:?}", lines_of(&sold));
    assert_eq!(sold.rows[0].link, reports::Link::Sold(a));
    let bills = profit(&t, Report::ProfitItemBills, 0, a, with.clone());
    assert_eq!(heads(&bills), "Date|Type|Vch No.|Account|Qty.|Unit|Sales Amt.|Cost Amt.|Profit/Loss|Profit %");
    assert_eq!(lines_of(&bills).len(), 4);
}

#[test]
fn profit_can_be_kept_to_one_group_and_made_goods_add_no_profit() {
    let (mut t, _, _) = traded();
    let group = |t: &T, n: &str| t.db.groups().unwrap().iter().find(|g| g.name == n).unwrap().id;
    let grouped = bookish::profit::Options { group: true, ..Default::default() };
    assert_eq!(profit(&t, Report::ProfitParties, group(&t, "Sundry Debtors"), 0, grouped.clone()).rows[0].cells[0], "Ravi");
    assert!(profit(&t, Report::ProfitParties, group(&t, "Sundry Creditors"), 0, grouped.clone()).rows.iter().all(|r| r.cells[0] != "Ravi"));
    assert_eq!(profit(&t, Report::ProfitSold, 1, 0, grouped.clone()).rows[0].cells[0], "Soap");
    assert_eq!(profit(&t, Report::ProfitItems, 999, 0, grouped).rows.len(), 0);
    let fin = t.item("Finished", 0, 0);
    let raw = t.item("Raw", 10, 1000);
    t.save(&stock_draft(VType::Production, 20, vec![moved(fin, 5, 0), moved(raw, -10, 0)]));
    let made = profit(&t, Report::ProfitItems, 0, 0, Default::default());
    assert_eq!(row(&made.rows.iter().map(|r| r.cells.clone()).collect::<Vec<_>>(), "Raw")[5], "0.00");
    assert_eq!(row(&made.rows.iter().map(|r| r.cells.clone()).collect::<Vec<_>>(), "Finished")[5], "0.00");
}

fn gross(t: &T) -> Vec<String> {
    lines_of(&profit(t, Report::ProfitItems, 0, 0, Default::default()))
}

#[test]
fn free_goods_and_a_journal_on_one_item_make_no_profit_or_loss() {
    let mut t = setup();
    let (s, a) = (t.supplier(), t.item("Soap", 10, 1000));
    t.save(&bill(VType::Purchase, 2, s, vec![line(a, 10, 0)]));
    assert_eq!(gross(&t)[0], "Soap|1,000.00|0.00|0.00|1,000.00|0.00|0.00");
    let mut t = setup();
    let a = t.item("Soap", 10, 1000);
    t.save(&stock_draft(VType::StockJournal, 2, vec![moved(a, 10, 0), moved(a, -10, 0)]));
    assert_eq!(gross(&t)[0], "Soap|1,000.00|1,000.00|1,000.00|1,000.00|0.00|0.00");
}

#[test]
fn an_inter_state_bill_with_tax_inside_the_price_keeps_its_own_taxable_value() {
    let mut t = setup();
    let c = t.account("Far", "Sundry Debtors", "27", "");
    let a = t.item("Soap", 10, 100);
    let mut d = bill(VType::Sales, 1, c, vec![line(a, 1, 100)]);
    (d.stype, d.place) = ("Central-TaxIncl.".into(), "27".into());
    t.save(&d);
    assert_eq!(t.balance(t.sys("sales")), -8_475);
    let r = profit(&t, Report::ProfitBills, 0, 0, Default::default());
    assert!(lines_of(&r)[0].contains("|84.75|"), "{:?}", lines_of(&r));
}

#[test]
fn a_return_counts_under_the_series_of_the_bill_it_came_from() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 10, 1000));
    let retail = t.db.save_series(&Series { id: 0, vtype: VType::Sales, name: "Retail".into(), prefix: "R".into(), suffix: String::new(), start: 1, digits: 0, rules: Default::default() }).unwrap();
    let mut d = bill(VType::Sales, 1, c, vec![line(a, 4, 150)]);
    d.series_id = retail;
    let sale = t.save(&d);
    let back = convert(&t.db, sale, VType::SalesReturn, day(2026, 4, 3)).unwrap();
    t.save(&back);
    let of = |t: &T, series| lines_of(&profit(t, Report::ProfitBills, 0, 0, bookish::profit::Options { returns: true, series: Some(series), ..Default::default() })).len();
    assert_eq!((of(&t, retail), of(&t, 0)), (4, 2));
}

#[test]
fn a_return_dearer_than_the_stock_held_does_not_wipe_its_value() {
    let mut t = setup();
    let (c, s, a) = (t.customer(), t.supplier(), t.item("Soap", 0, 0));
    t.save(&bill(VType::Purchase, 1, s, vec![line(a, 10, 100)]));
    let dear = t.save(&bill(VType::Purchase, 2, s, vec![line(a, 10, 300)]));
    t.save(&bill(VType::Sales, 3, c, vec![line(a, 10, 500)]));
    let mut back = convert(&t.db, dear, VType::PurchaseReturn, day(2026, 4, 4)).unwrap();
    back.lines[0].qty = 8_000;
    t.save(&back);
    assert_eq!(reports::stock_value(&t.db, day(2026, 4, 4)).unwrap(), 40_000);
    assert_eq!(gross(&t)[0], "Soap|0.00|4,000.00|7,400.00|400.00|3,800.00|51.35");
}

#[test]
fn a_deleted_unit_is_recorded_by_its_name() {
    let mut t = setup();
    t.db.save_simple(Simple::Unit, 0, "Crate").unwrap();
    let id = t.db.simple(Simple::Unit).unwrap().into_iter().find(|u| u.1 == "Crate").unwrap().0;
    t.db.delete_simple(Simple::Unit, id).unwrap();
    let rows = t.table(Report::AuditLog, day(2026, 4, 1), day(2099, 1, 1), 0);
    assert_eq!(rows[0][1..], ["Delete".to_string(), "Unit".into(), "Crate".into()]);
    assert_eq!(rows[0][0][2..3], *"-", "{}", rows[0][0]);
}

#[test]
fn the_audit_trail_stops_at_the_ending_date() {
    let mut t = setup();
    t.item("Soap", 0, 0);
    assert!(t.table(Report::AuditLog, day(2020, 4, 1), day(2020, 4, 1), 0).is_empty());
    assert!(!t.table(Report::AuditLog, day(2020, 4, 1), day(2099, 1, 1), 0).is_empty());
}

#[test]
fn an_impossibly_large_bill_is_refused() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 10, 1000));
    for (qty, rate) in [(100_000_000, 1_000_000_000), (999_999_999_999, 999_999_999_999)] {
        let d = bill(VType::Sales, 2, c, vec![line(a, qty, rate), line(a, qty, rate)]);
        assert!(save(&mut t.db, &d).unwrap_err().contains("too large"));
    }
}

struct Trade { t: T, ravi: i64, asha: i64, mill: i64, debtors: i64, city: i64, rice: i64, grocery: i64 }

fn analysed() -> Trade {
    let mut t = setup();
    let grocery = t.db.save_simple(Simple::ItemGroup, 0, "Grocery").unwrap();
    let debtors = t.db.groups().unwrap().iter().find(|g| g.name == "Sundry Debtors").unwrap().id;
    let city = t.db.add_group("City Debtors", debtors).unwrap();
    let ravi = t.customer();
    let asha = t.account("Asha", "City Debtors", "09", "09AAACH7409R1ZZ");
    t.account("Zed", "Sundry Debtors", "09", "");
    let mill = t.supplier();
    let item = |t: &mut T, name: &str, group_id: i64| {
        t.db.save_item(&Item { name: name.into(), group_id, unit_id: 1, tax: 1800, opening_qty: 100_000, opening_value: 100_000, print_name: format!("{name} print"), ..Default::default() }).unwrap()
    };
    let soap = item(&mut t, "Soap", 1);
    let rice = item(&mut t, "Rice", grocery);
    let oil = item(&mut t, "Oil", grocery);
    item(&mut t, "Salt", grocery);
    t.save(&bill(VType::Purchase, 1, mill, vec![line(rice, 20, 30), line(oil, 5, 100)]));
    t.save(&bill(VType::Sales, 2, ravi, vec![line(soap, 4, 100), line(rice, 2, 50)]));
    t.save(&bill(VType::SalesReturn, 3, ravi, vec![line(rice, 2, 50)]));
    t.save(&bill(VType::Sales, 4, asha, vec![line(rice, 5, 60), line(oil, 1, 200)]));
    t.save(&bill(VType::SalesReturn, 5, asha, vec![line(rice, 1, 60)]));
    t.save(&bill(VType::PurchaseReturn, 6, mill, vec![line(rice, 3, 30)]));
    Trade { t, ravi, asha, mill, debtors, city, rice, grocery }
}

fn analysis_of(t: &T, r: Report, account: i64, item: i64, o: analysis::Options) -> reports::Table {
    reports::run(&t.db, r, &Filter { from: day(2026, 4, 1), to: day(2026, 4, 30), account, item, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: o }).unwrap()
}

fn titles(t: &reports::Table) -> Vec<&str> { t.columns.iter().map(|c| c.0).collect() }

fn all_asked() -> analysis::Options { analysis::Options { values: true, gst: true, vouchers: true, ..Default::default() } }

#[test]
fn a_group_of_items_for_one_party_agrees_with_all_its_items() {
    let d = analysed();
    let x = analysis_of(&d.t, Report::SalesOnePartyItemGroup, d.ravi, d.grocery, Default::default());
    assert_eq!(x.title, "Sales Analysis (One Party - Group of Items)");
    assert_eq!(x.period, "01-04-2026 to 30-04-2026      Item Group : Grocery      Party : Ravi");
    assert_eq!(titles(&x), ["Item Details", "Unit", "Nett Sale Qty."]);
    assert_eq!(lines_of(&x), ["Rice|Pcs.|0", "Total|Pcs.|0"]);
    let x = analysis_of(&d.t, Report::SalesOnePartyItemGroup, d.asha, d.grocery, all_asked());
    assert_eq!(titles(&x), ["Item Details", "Unit", "Nett Sale Qty.", "Nett Sale Amt.", "Avg. Price", "GST Amt.", "No. of Vchs."]);
    assert_eq!(lines_of(&x), ["Oil|Pcs.|1|200.00|200.00|36.00|1", "Rice|Pcs.|4|240.00|60.00|43.20|2", "Total|Pcs.|5|440.00|88.00|79.20|"]);
    let all = d.t.table(Report::SalesPartyItems, day(2026, 4, 1), day(2026, 4, 30), d.asha);
    for row in &x.rows[..2] {
        let c = &row.cells;
        let old = all.iter().find(|r| r[0] == c[0]).unwrap();
        assert_eq!([&c[6], &c[2], &c[3], &c[5]], [&old[1], &old[2], &old[3], &old[4]]);
    }
}

#[test]
fn party_group_and_item_group_forms_add_up_the_same_lines() {
    let d = analysed();
    let x = analysis_of(&d.t, Report::SalesPartyGroupItems, d.debtors, 0, Default::default());
    assert_eq!(x.period, "01-04-2026 to 30-04-2026      Party Group : Sundry Debtors");
    assert_eq!(lines_of(&x), ["Oil|Pcs.|1", "Rice|Pcs.|4", "Soap|Pcs.|4", "Total|Pcs.|9"]);
    let x = analysis_of(&d.t, Report::SalesPartyGroupItemGroup, d.city, d.grocery, Default::default());
    assert_eq!(x.period, "01-04-2026 to 30-04-2026      Item Group : Grocery      Party Group : City Debtors");
    assert_eq!(lines_of(&x), ["Oil|Pcs.|1", "Rice|Pcs.|4", "Total|Pcs.|5"]);
    let x = analysis_of(&d.t, Report::SalesOnePartyItemGroups, d.ravi, 0, Default::default());
    assert_eq!(titles(&x), ["Item Group Name", "Unit", "Nett Sale Qty."]);
    assert_eq!(lines_of(&x), ["General|Units|4", "Grocery|Units|0", "Total|Units|4"]);
}

#[test]
fn one_item_by_parties_and_party_groups() {
    let d = analysed();
    let o = analysis::Options { values: true, ..Default::default() };
    let x = analysis_of(&d.t, Report::SalesOneItemPartyGroup, d.debtors, d.rice, o.clone());
    assert_eq!(x.period, "01-04-2026 to 30-04-2026      Item : Rice      Party Group : Sundry Debtors");
    assert_eq!(titles(&x), ["Account Name", "Nett Sale Qty.", "Unit", "Nett Sale Amt.", "Avg. Price"]);
    assert_eq!(lines_of(&x), ["Asha|4|Pcs.|240.00|60.00", "Ravi||Pcs.||", "Total|4|Pcs.|240.00|60.00", "Total Avg. Price : 60.00||||"]);
    let x = analysis_of(&d.t, Report::SalesOneItemPartyGroups, 0, d.rice, o);
    assert_eq!(titles(&x)[0], "Party Group Name");
    assert_eq!(lines_of(&x), ["City Debtors|4|Pcs.|240.00|60.00", "Sundry Debtors||Pcs.||", "Total|4|Pcs.|240.00|60.00", "Total Avg. Price : 60.00||||"]);
}

#[test]
fn an_item_group_by_parties_agrees_with_party_wise() {
    let d = analysed();
    let o = analysis::Options { values: true, gst: true, caption: "Nos".into(), address: true, gstin: true, ..Default::default() };
    let x = analysis_of(&d.t, Report::SalesItemGroupParties, 0, d.grocery, o.clone());
    assert_eq!(titles(&x), ["Account Name", "Address", "GSTIN", "Nett Sale Qty.", "Unit", "Nett Sale Amt.", "Avg. Price", "GST Amt."]);
    assert_eq!(lines_of(&x), ["Asha||09AAACH7409R1ZZ|5|Nos|440.00|88.00|79.20", "Ravi||||Nos|||", "Total|||5|Nos|440.00|88.00|79.20", "Total Avg. Price : 88.00|||||||"]);
    let x = analysis_of(&d.t, Report::SalesItemGroupPartyGroup, d.city, d.grocery, Default::default());
    assert_eq!(lines_of(&x), ["Asha|5|", "Total|5|"]);
    let mut total = 0;
    for group in [1, d.grocery] {
        let x = analysis_of(&d.t, Report::SalesItemGroupParties, 0, group, o.clone());
        total += x.rows.iter().filter(|r| r.cells[0] == "Ravi").map(|r| money::parse_money(&r.cells[5]).unwrap_or(0)).sum::<i64>();
    }
    let old = d.t.april(Report::SalesByParty);
    assert_eq!(money::money(total), row(&old, "Ravi")[3]);
}

#[test]
fn analysis_columns_unmoved_rows_and_names_follow_the_answers() {
    let d = analysed();
    let column = |column| analysis::Options { column, ..Default::default() };
    let run = |o| analysis_of(&d.t, Report::SalesOnePartyItemGroup, d.asha, d.grocery, o);
    let x = run(column(analysis::Column::Both));
    assert_eq!(titles(&x), ["Item Details", "Unit", "Sale Qty.", "Sale Return Qty.", "Nett Sale Qty."]);
    assert_eq!(lines_of(&x), ["Oil|Pcs.|1|0|1", "Rice|Pcs.|5|1|4", "Total|Pcs.|6|1|5"]);
    let x = run(column(analysis::Column::Gross));
    assert_eq!((titles(&x)[2], lines_of(&x)), ("Sale Qty.", vec!["Oil|Pcs.|1".to_string(), "Rice|Pcs.|5".into(), "Total|Pcs.|6".into()]));
    let x = run(column(analysis::Column::Returns));
    assert_eq!((titles(&x)[2], lines_of(&x)), ("Sale Return Qty.", vec!["Rice|Pcs.|1".to_string(), "Total|Pcs.|1".into()]));
    let x = run(analysis::Options { unmoved: true, items: bookish::profit::NameAs::Print, ..Default::default() });
    assert_eq!(lines_of(&x), ["Oil print|Pcs.|1", "Rice print|Pcs.|4", "Salt print|Pcs.|0", "Total|Pcs.|5"]);
    let x = analysis_of(&d.t, Report::SalesItemGroupParties, 0, d.grocery, analysis::Options { unmoved: true, ..Default::default() });
    assert_eq!(x.rows.iter().map(|r| r.cells[0].as_str()).collect::<Vec<_>>(), ["Asha", "Mill", "Ravi", "Zed", "Total"]);
    let x = analysis_of(&d.t, Report::SalesOnePartyItemGroups, d.asha, 0, analysis::Options { unmoved: true, ..Default::default() });
    assert_eq!(lines_of(&x), ["General|Units|0", "Grocery|Units|5", "Total|Units|5"]);
}

#[test]
fn purchase_analysis_mirrors_sales_with_purchase_figures() {
    let d = analysed();
    let x = analysis_of(&d.t, Report::PurcOnePartyItemGroup, d.mill, d.grocery, Default::default());
    assert_eq!(x.title, "Purchase Analysis (One Party - Group of Items)");
    assert_eq!(titles(&x), ["Item Details", "Unit", "Nett Purchase Qty."]);
    assert_eq!(lines_of(&x), ["Oil|Pcs.|5", "Rice|Pcs.|17", "Total|Pcs.|22"]);
    let o = analysis::Options { column: analysis::Column::Both, values: true, ..Default::default() };
    let x = analysis_of(&d.t, Report::PurcItemGroupParties, 0, d.grocery, o);
    assert_eq!(titles(&x), ["Account Name", "Purchase Qty.", "Purchase Return Qty.", "Nett Purchase Qty.", "Unit", "Purchase Amt.", "Purchase Return Amt.", "Nett Purchase Amt.", "Avg. Price"]);
    assert_eq!(x.rows[0].cells.join("|"), "Mill|25|3|22||1,100.00|90.00|1,010.00|45.91");
}

#[test]
fn analysis_shows_the_alternate_unit() {
    let mut t = setup();
    t.db.set_options(&[("altunit".into(), true)]).unwrap();
    let dozen = t.db.save_simple(Simple::Unit, 0, "Carton").unwrap();
    let c = t.customer();
    let pen = t.db.save_item(&Item { name: "Pen".into(), group_id: 1, unit_id: 1, tax: 1800, opening_qty: 100_000, alt: Some(AltUnit { unit_id: dozen, factor: 12_000, main_per_alt: true, ..Default::default() }), ..Default::default() }).unwrap();
    t.save(&bill(VType::Sales, 2, c, vec![line(pen, 24, 10)]));
    let run = |show| {
        reports::run(&t.db, Report::SalesOnePartyItemGroup, &Filter { from: day(2026, 4, 1), to: day(2026, 4, 30), account: c, item: 1, stock: true, bank: Default::default(), show, prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() }).unwrap()
    };
    assert_eq!(lines_of(&run(reports::Show::Alt))[0], "Pen|Carton|2");
    let x = run(reports::Show::Both);
    assert_eq!(titles(&x), ["Item Details", "Unit", "Nett Sale Qty.", "Alt. Unit", "Alt. Qty."]);
    assert_eq!(lines_of(&x)[0], "Pen|Pcs.|24|Carton|2");
}

fn numbering(t: &T, r: Report, numbers: reports::Numbers) -> Vec<Vec<String>> {
    reports::run(&t.db, r, &Filter { from: day(2026, 4, 1), to: day(2026, 4, 30), account: 0, item: 0, stock: true, analysis: Default::default(), bank: Default::default(), show: Default::default(), prices: Default::default(), numbers, profit: Default::default() }).unwrap().rows.into_iter().map(|r| r.cells).collect()
}
fn sales(series: Option<i64>) -> reports::Numbers { reports::Numbers { vtype: Some(VType::Sales), series, ..Default::default() } }
fn typed(t: &mut T, name: &str) -> i64 {
    t.db.save_series(&Series { id: 0, vtype: VType::Sales, name: name.into(), prefix: String::new(), suffix: String::new(), start: 1, digits: 0, rules: Rules { kind: MANUAL, repeat: 0, blank: 0 } }).unwrap()
}
fn nos(t: &mut T, series: i64, d: u32, number: &str) -> i64 {
    let (c, a) = (t.db.accounts().unwrap().into_iter().find(|a| a.name == "Ravi").map(|a| a.id), t.db.items().unwrap()[0].id);
    let c = c.unwrap_or_else(|| t.customer());
    t.save(&Draft { series_id: series, number: number.into(), ..bill(VType::Sales, d, c, vec![line(a, 1, 10)]) })
}
fn rows_of(v: &[&[&str]]) -> Vec<Vec<String>> { v.iter().map(|r| r.iter().map(|s| s.to_string()).collect()).collect() }

#[test]
fn a_gap_left_by_a_deleted_bill_is_missing_but_a_cancelled_number_is_not() {
    let mut t = setup();
    t.item("Soap", 100, 1000);
    let ids: Vec<i64> = [2, 3, 4, 5].iter().map(|&d| nos(&mut t, 0, d, "")).collect();
    delete(&mut t.db, ids[1]).unwrap();
    cancel(&mut t.db, ids[2], "").unwrap();
    assert_eq!(numbering(&t, Report::MissingNos, sales(None)), rows_of(&[&["Main", "2/2026-27", "Not used between 1/2026-27 and 3/2026-27"]]));
    assert!(numbering(&t, Report::UnsequencedNos, sales(None)).is_empty());
    assert!(numbering(&t, Report::BlankNos, sales(None)).is_empty());
    assert!(numbering(&t, Report::DuplicateNos, sales(None)).is_empty());
}

#[test]
fn a_missing_number_keeps_its_zeros_and_a_long_gap_is_one_line() {
    let mut t = setup();
    t.item("Soap", 100, 1000);
    let s = typed(&mut t, "Typed");
    for (d, n) in [(2, "EX/008"), (3, "EX/010"), (4, "B-1"), (5, "B-900"), (6, "NIL")] {
        nos(&mut t, s, d, n);
    }
    let list = numbering(&t, Report::MissingNos, sales(None));
    assert_eq!(list.iter().map(|r| r[1].as_str()).collect::<Vec<_>>(), ["B-2 to B-899", "EX/009"]);
    let only = reports::Numbers { prefix: "ex/".into(), ..sales(None) };
    assert_eq!(numbering(&t, Report::MissingNos, only).len(), 1);
}

#[test]
fn a_number_used_outside_the_period_is_not_missing() {
    let mut t = setup();
    t.item("Soap", 100, 1000);
    let s = typed(&mut t, "Typed");
    nos(&mut t, s, 2, "1");
    nos(&mut t, s, 3, "3");
    let (c, a) = (t.db.accounts().unwrap().into_iter().find(|a| a.name == "Ravi").unwrap().id, t.db.items().unwrap()[0].id);
    t.save(&Draft { series_id: s, number: "2".into(), date: day(2026, 5, 1), ..bill(VType::Sales, 1, c, vec![line(a, 1, 10)]) });
    assert!(numbering(&t, Report::MissingNos, sales(None)).is_empty());
}

#[test]
fn duplicates_count_within_a_series_unless_asked_across_all() {
    let mut t = setup();
    t.item("Soap", 100, 1000);
    let (a, b) = (typed(&mut t, "Alpha"), typed(&mut t, "Beta"));
    nos(&mut t, a, 2, "7");
    nos(&mut t, b, 3, "7");
    assert!(numbering(&t, Report::DuplicateNos, sales(None)).is_empty());
    let across = reports::Numbers { across: true, ..sales(None) };
    assert_eq!(numbering(&t, Report::DuplicateNos, across.clone()), rows_of(&[&["Alpha", "7", "Same number on 2 vouchers"], &["Beta", "7", "Same number on 2 vouchers"]]));
    assert_eq!(numbering(&t, Report::DuplicateNos, reports::Numbers { series: Some(b), ..across }), rows_of(&[&["Beta", "7", "Same number on 2 vouchers"]]));
    assert_eq!(numbering(&t, Report::MissingNos, sales(None)).len(), 0);
}

#[test]
fn a_number_is_unsequenced_only_against_earlier_dates_of_its_own_series() {
    let mut t = setup();
    t.item("Soap", 100, 1000);
    let (a, b) = (typed(&mut t, "Alpha"), typed(&mut t, "Beta"));
    nos(&mut t, a, 2, "9");
    nos(&mut t, b, 3, "2");
    nos(&mut t, a, 2, "4");
    nos(&mut t, a, 5, "10");
    assert!(numbering(&t, Report::UnsequencedNos, sales(None)).is_empty());
    nos(&mut t, a, 6, "8");
    assert_eq!(numbering(&t, Report::UnsequencedNos, sales(None)), rows_of(&[&["Alpha", "06-04-2026", "8", "Lower than 10 dated 05-04-2026"]]));
    assert!(numbering(&t, Report::UnsequencedNos, sales(Some(b))).is_empty());
}

fn numbered_over(t: &T, r: Report, from: NaiveDate, to: NaiveDate, numbers: reports::Numbers) -> Vec<String> {
    reports::run(&t.db, r, &Filter { from, to, account: 0, item: 0, stock: true, analysis: Default::default(), bank: Default::default(), show: Default::default(), prices: Default::default(), numbers, profit: Default::default() }).unwrap().rows.into_iter().map(|r| r.cells[1].clone()).collect()
}

#[test]
fn a_year_written_after_the_number_is_not_read_as_the_number() {
    let mut t = setup();
    t.item("Soap", 100, 1000);
    let series = t.db.save_series(&Series { id: 0, vtype: VType::Sales, name: "Retail".into(), prefix: "S-".into(), suffix: "-{FY}".into(), start: 1, digits: 4, rules: Rules::default() }).unwrap();
    let ids: Vec<i64> = [2, 3, 4].iter().map(|&d| nos(&mut t, series, d, "")).collect();
    delete(&mut t.db, ids[1]).unwrap();
    assert_eq!(numbered_over(&t, Report::MissingNos, day(2026, 4, 1), day(2026, 4, 30), sales(Some(series))), ["S-0002-2026-27"]);
}

#[test]
fn a_gap_before_the_period_and_across_a_year_end_is_still_missing() {
    let mut t = setup();
    t.item("Soap", 100, 1000);
    let series = typed(&mut t, "Book");
    nos(&mut t, series, 2, "5");
    nos(&mut t, series, 20, "8");
    assert_eq!(numbered_over(&t, Report::MissingNos, day(2026, 4, 10), day(2026, 4, 30), sales(Some(series))), ["6", "7"]);
    let (c, a) = (t.customer_named("Next"), t.db.items().unwrap()[0].id);
    for (date, no) in [(day(2027, 3, 31), "10"), (day(2027, 4, 1), "12")] {
        t.save(&Draft { series_id: series, number: no.into(), date, ..bill(VType::Sales, 2, c, vec![line(a, 1, 10)]) });
    }
    assert_eq!(numbered_over(&t, Report::MissingNos, day(2027, 3, 1), day(2027, 4, 30), sales(Some(series))), ["9", "11"]);
}

#[test]
fn an_unmoved_item_keeps_the_alternate_unit_so_the_total_stays() {
    let mut t = setup();
    t.db.set_options(&[("altunit".into(), true)]).unwrap();
    let carton = t.db.save_simple(Simple::Unit, 0, "Carton").unwrap();
    let c = t.customer();
    let item = |t: &mut T, name: &str| t.db.save_item(&Item { name: name.into(), group_id: 1, unit_id: 1, tax: 1800, opening_qty: 100_000, alt: Some(AltUnit { unit_id: carton, factor: 12_000, main_per_alt: true, ..Default::default() }), ..Default::default() }).unwrap();
    let pen = item(&mut t, "Pen");
    item(&mut t, "Ink");
    t.save(&bill(VType::Sales, 2, c, vec![line(pen, 24, 10)]));
    let table = reports::run(&t.db, Report::SalesOnePartyItemGroup, &Filter { from: day(2026, 4, 1), to: day(2026, 4, 30), account: c, item: 1, stock: true, bank: Default::default(), show: reports::Show::Alt, prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: analysis::Options { unmoved: true, ..Default::default() } }).unwrap();
    assert_eq!(lines_of(&table), ["Ink|Carton|0", "Pen|Carton|2", "Total|Carton|2"]);
}

#[test]
fn an_impossibly_large_bill_is_refused_even_after_a_discount() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 10, 1000));
    let d = bill(VType::Sales, 2, c, vec![Line { disc: 5_000, ..line(a, 100_000, 200_000_000) }]);
    assert!(save(&mut t.db, &d).unwrap_err().contains("too large"));
}

impl T {
    fn customer_named(&mut self, name: &str) -> i64 { self.account(name, "Sundry Debtors", "09", "09AAACH7409R1ZZ") }
}

fn aged(t: &T, r: Report, account: i64, ageing: reports::Ageing) -> reports::Table {
    let analysis = analysis::Options { ageing, ..Default::default() };
    reports::run(&t.db, r, &Filter { from: day(2025, 4, 1), to: day(2026, 4, 30), account, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis }).unwrap()
}
fn plain(t: reports::Table) -> Vec<Vec<String>> { t.rows.into_iter().map(|r| r.cells).collect() }
fn dated(number: &str, side: i64, y: i32, m: u32, d: u32, amount: i64) -> BillRef {
    BillRef { party_id: 0, side, number: number.into(), date: day(y, m, d), due: None, amount: amount * 100 }
}

#[test]
fn ageing_slabs_split_pending_bills_at_every_boundary() {
    let mut t = setup();
    let days = [(2026, 3, 31), (2026, 3, 30), (2026, 3, 1), (2026, 2, 28), (2026, 1, 30), (2026, 1, 29), (2025, 12, 31), (2025, 12, 30), (2025, 12, 1), (2025, 11, 30)];
    let bills: Vec<BillRef> = days.iter().enumerate().map(|(n, d)| dated(&format!("B{n}"), 1, d.0, d.1, d.2, 1 << n)).collect();
    with_opening(&mut t, "Sundry Debtors", 1023, &bills).unwrap();
    for by_bill in [true, false] {
        let rows = plain(aged(&t, Report::AgeingReceivable, 0, reports::Ageing { by_bill, ..Default::default() }));
        let want = ["Ravi", "1.00", "6.00", "24.00", "96.00", "384.00", "512.00", "1,023.00"];
        assert_eq!(rows[0], want, "by bill date {by_bill}");
        assert_eq!(rows[1][0], "Total");
        assert_eq!(rows[1][1..], want[1..]);
    }
}

#[test]
fn ageing_counts_from_the_due_date_or_the_bill_date_as_on_the_status_date() {
    let mut t = setup();
    let later = BillRef { due: Some(day(2026, 5, 20)), ..dated("LATER", 1, 2026, 1, 1, 500) };
    let c = with_opening(&mut t, "Sundry Debtors", 500, &[later]).unwrap();
    let bill = bill_id(&t, c, VType::Sales, "LATER");
    t.save(&Draft { bills: vec![(bill, 10_000)], ..receipt(&t, 20, c, 100) });
    t.save(&receipt(&t, 21, c, 50));
    let pick = |o: reports::Ageing| plain(aged(&t, Report::AgeingReceivable, 0, o))[0].clone();
    assert_eq!(pick(Default::default()), ["Ravi", "400.00", "", "", "", "", "", "400.00"], "not yet due is in the first slab");
    assert_eq!(pick(reports::Ageing { by_bill: true, ..Default::default() }), ["Ravi", "", "", "", "400.00", "", "", "400.00"]);
    assert_eq!(pick(reports::Ageing { status: Some(day(2026, 4, 10)), ..Default::default() })[7], "500.00", "a later receipt does not count yet");
    let all = t.april(Report::Receivable);
    assert_eq!(all.iter().find(|r| r[1] == "LATER").unwrap()[5], "400.00");
}

#[test]
fn ageing_total_of_each_party_equals_its_pending_bills() {
    let mut t = setup();
    let sub = { let g = t.db.groups().unwrap().into_iter().find(|g| g.name == "Sundry Debtors").unwrap().id; t.db.add_group("Local Buyers", g).unwrap() };
    let c = t.customer();
    let asha = t.db.save_account(&Account { name: "Asha".into(), alias: "Zed".into(), group_id: sub, mobile: "98".into(), ..Default::default() }).unwrap();
    let a = t.item("Soap", 100, 1000);
    t.save(&bill(VType::Sales, 2, c, vec![line(a, 1, 1000)]));
    t.save(&bill(VType::Sales, 3, c, vec![line(a, 2, 1000)]));
    t.save(&bill(VType::Sales, 4, asha, vec![line(a, 1, 100)]));
    t.save(&receipt(&t, 5, c, 300));
    t.save(&Draft { new_refs: vec![advance(c, -1, "ADV", 50)], ..receipt(&t, 6, c, 50) });
    let bills = t.april(Report::Receivable);
    let rows = plain(aged(&t, Report::AgeingReceivable, 0, Default::default()));
    for name in ["Ravi", "Asha"] {
        let sum: i64 = bills.iter().filter(|r| r[0] == name && !r[5].is_empty() && !r[5].starts_with('-')).map(|r| money::parse_money(&r[5]).unwrap()).sum();
        assert_eq!(row(&rows, name)[7], money::money(sum), "{name}");
    }
    assert_eq!(rows.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["Asha", "Ravi", "Total"]);
    let one = plain(aged(&t, Report::AgeingReceivable, c, Default::default()));
    assert_eq!(one.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["Ravi", "Total"]);
    let named = reports::Ageing { group: Some(sub), name: bookish::profit::NameAs::Alias, mobile: true, ..Default::default() };
    let grouped = plain(aged(&t, Report::AgeingReceivable, 0, named));
    assert_eq!(grouped.iter().map(|r| r[0].as_str()).collect::<Vec<_>>(), ["Zed", "Total"]);
    assert_eq!((grouped[0][1].as_str(), grouped[0][2].as_str()), ("98", "118.00"));
    let detail = aged(&t, Report::AgeingReceivable, c, reports::Ageing { detail: true, ..Default::default() });
    assert_eq!(detail.title, "Pending Bills: Ravi");
    assert_eq!(detail.rows.last().unwrap().cells[3], row(&rows, "Ravi")[7]);
}

#[test]
fn ageing_payables_and_the_starting_date() {
    let mut t = setup();
    with_opening(&mut t, "Sundry Creditors", -300, &[dated("OLD", -1, 2025, 1, 1, 100), dated("NEW", -1, 2026, 3, 30, 200)]).unwrap();
    let table = aged(&t, Report::AgeingPayable, 0, reports::Ageing { by_bill: true, ..Default::default() });
    assert_eq!(table.title, "Ageing Analysis ( Payables )");
    assert_eq!(plain(table)[0], ["Ravi", "", "200.00", "", "", "", "", "200.00"], "bills dated before the starting date are left out");
    assert!(plain(aged(&t, Report::AgeingReceivable, 0, Default::default())).iter().all(|r| r[0] != "Ravi"));
    assert_eq!(reports::oldest_bill(&t.db, false).unwrap(), Some(day(2025, 1, 1)));
}

#[test]
fn the_cash_book_takes_only_cash_and_bank_and_shows_the_ledger_figures() {
    let mut t = setup();
    let c = t.customer();
    let sub = { let g = t.db.groups().unwrap().into_iter().find(|g| g.name == "Bank Accounts").unwrap().id; t.db.add_group("Current Banks", g).unwrap() };
    let bank = t.db.save_account(&Account { name: "Main Bank".into(), group_id: sub, ..Default::default() }).unwrap();
    t.save(&acct(VType::Receipt, day(2026, 4, 3), &[(bank, 300), (c, -300)]));
    assert_eq!(t.table(Report::CashBook, day(2026, 4, 1), day(2026, 4, 30), bank), t.table(Report::Ledger, day(2026, 4, 1), day(2026, 4, 30), bank));
    let f = Filter { from: day(2026, 4, 1), to: day(2026, 4, 30), account: c, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() };
    assert!(reports::run(&t.db, Report::CashBook, &f).unwrap_err().contains("cash or bank"));
}

#[test]
fn a_bill_paid_by_the_status_date_is_not_aged_even_after_the_ending_date() {
    let mut t = setup();
    let c = with_opening(&mut t, "Sundry Debtors", 1000, &[dated("OLD", 1, 2026, 1, 15, 1000)]).unwrap();
    let bill = bill_id(&t, c, VType::Sales, "OLD");
    t.save(&Draft { bills: vec![(bill, 100_000)], ..receipt(&t, 15, c, 1000) });
    let ageing = reports::Ageing { status: Some(day(2026, 4, 30)), ..Default::default() };
    let analysis = analysis::Options { ageing, ..Default::default() };
    let f = Filter { from: day(2025, 4, 1), to: day(2026, 3, 31), account: 0, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis };
    assert!(reports::run(&t.db, Report::AgeingReceivable, &f).unwrap().rows.iter().all(|r| r.cells[0] != "Ravi"));
    assert_eq!(reports::oldest_bill(&t.db, true).unwrap(), Some(day(2026, 1, 15)), "a paid bill still sets how far back an earlier ending date reaches");
}

use bookish::batch::{self, Batch};

fn lot(no: &str, qty: i64, mfg: u32, exp: Option<NaiveDate>) -> Batch {
    Batch { no: no.into(), qty: qty * 1000, mfg: Some(day(2026, 4, mfg)), exp: exp.or(Some(day(2026, 12, 31))), picked: false }
}
fn picked(no: &str, qty: i64) -> Batch { Batch { picked: true, ..lot(no, qty, 1, None) } }
fn in_lots(v: VType, d: u32, party: i64, item: i64, lots: Vec<Batch>) -> Draft {
    let qty = lots.iter().map(|b| b.qty).sum::<i64>() / 1000;
    Draft { batches: vec![lots], ..bill(v, d, party, vec![line(item, qty, 100)]) }
}
fn batch_books() -> (T, i64, i64, i64) {
    let mut t = setup();
    t.db.set_options(&[("batch".into(), true)]).unwrap();
    let (c, s) = (t.customer(), t.supplier());
    let mut i = Item { name: "Syrup".into(), group_id: 1, unit_id: 1, tax: 1800, ..Default::default() };
    i.extra.insert("batch".into(), "Y".into());
    let item = t.db.save_item(&i).unwrap();
    (t, c, s, item)
}
fn held(t: &T, item: i64) -> Vec<(String, i64)> {
    batch::stock(&t.db, item, 0, NaiveDate::MAX).unwrap().into_iter().map(|b| (b.no, money::whole(b.fine) / 1000)).collect()
}
fn setting(t: &mut T, key: &str, v: &str) { t.db.save_settings("Batch-wise Detail Options", &[(key.into(), v.into())]).unwrap(); }

#[test]
fn batch_stock_follows_edits_deletes_and_cancelling() {
    let (mut t, c, s, a) = batch_books();
    t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, None), lot("B2", 5, 1, None)]));
    let sale = t.save(&in_lots(VType::Sales, 3, c, a, vec![picked("B1", 4)]));
    assert_eq!(held(&t, a), [("B1".to_string(), 6), ("B2".to_string(), 5)]);
    let mut d = load(&t.db, sale).unwrap();
    assert_eq!((d.batches[0][0].no.as_str(), d.batches[0][0].qty, d.batches[0][0].picked), ("B1", 4_000, true));
    (d.lines[0].qty, d.batches[0]) = (3_000, vec![picked("B2", 3)]);
    t.save(&d);
    assert_eq!(held(&t, a), [("B1".to_string(), 10), ("B2".to_string(), 2)]);
    cancel(&mut t.db, sale, "").unwrap();
    assert_eq!(held(&t, a), [("B1".to_string(), 10), ("B2".to_string(), 5)]);
    let again = t.save(&in_lots(VType::Sales, 4, c, a, vec![picked("B1", 1)]));
    delete(&mut t.db, again).unwrap();
    assert_eq!(held(&t, a), [("B1".to_string(), 10), ("B2".to_string(), 5)]);
}

#[test]
fn returns_move_batch_stock_the_other_way_and_a_picked_up_sale_brings_its_batches() {
    let (mut t, c, s, a) = batch_books();
    let bought = t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, None)]));
    let sale = t.save(&in_lots(VType::Sales, 3, c, a, vec![picked("B1", 4)]));
    let back = convert(&t.db, sale, VType::SalesReturn, day(2026, 4, 4)).unwrap();
    assert_eq!((back.batches[0][0].no.as_str(), back.batches[0][0].picked), ("B1", true));
    t.save(&back);
    assert_eq!(held(&t, a), [("B1".to_string(), 10)]);
    let mut gone = convert(&t.db, bought, VType::PurchaseReturn, day(2026, 4, 5)).unwrap();
    (gone.lines[0].qty, gone.batches[0][0].qty) = (2_000, 2_000);
    t.save(&gone);
    assert_eq!(held(&t, a), [("B1".to_string(), 8)]);
}

#[test]
fn the_whole_quantity_goes_to_batches_unless_that_is_switched_off() {
    let (mut t, _, s, a) = batch_books();
    let mut d = in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, None)]);
    d.lines[0].qty = 12_000;
    let e = save(&mut t.db, &d).unwrap_err();
    assert!(e.contains("line 1") && e.contains("12"), "{e}");
    let none = Draft { batches: vec![], ..d.clone() };
    assert!(save(&mut t.db, &none).is_err());
    setting(&mut t, "batch_full", "N");
    t.save(&d);
    d.lines[0].qty = 5_000;
    assert!(save(&mut t.db, &d).is_err(), "more than the line is never right");
}

#[test]
fn a_manufacturing_date_after_the_voucher_is_refused() {
    let (mut t, _, s, a) = batch_books();
    let d = in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 1, 1, None), lot("B2", 1, 3, None)]);
    assert_eq!(save(&mut t.db, &d).unwrap_err(), "Mfr. Date can not be greater than voucher date at S.No - 2");
}

#[test]
fn expired_negative_and_duplicate_batches_warn_or_are_refused() {
    let (mut t, c, s, a) = batch_books();
    t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, Some(day(2026, 4, 5)))]));
    let late = in_lots(VType::Sales, 6, c, a, vec![picked("B1", 1)]);
    let mut late_lot = late.clone();
    late_lot.batches[0][0].exp = Some(day(2026, 4, 5));
    let over = in_lots(VType::Sales, 3, c, a, vec![picked("B1", 11)]);
    let twice = in_lots(VType::Purchase, 3, s, a, vec![lot("b1", 1, 1, None)]);
    assert!(warnings(&t.db, &in_lots(VType::Sales, 3, c, a, vec![picked("B1", 1)])).unwrap().is_empty());
    for (d, word, key) in [(&late_lot, "expired", "batch_expired"), (&over, "negative", "batch_negative"), (&twice, "already", "batch_duplicate")] {
        let w = warnings(&t.db, d).unwrap();
        assert!(w.iter().any(|x| x.contains(word)), "{word}: {w:?}");
        setting(&mut t, key, "Don't Allow");
        assert!(save(&mut t.db, d).unwrap_err().contains(word), "{word}");
        setting(&mut t, key, "Allow");
        assert!(!warnings(&t.db, d).unwrap().iter().any(|x| x.contains(word)), "{word}");
        setting(&mut t, key, "Allow with Warning");
    }
    let soon = in_lots(VType::Sales, 3, c, a, vec![Batch { exp: Some(day(2026, 4, 5)), ..picked("B1", 1) }]);
    setting(&mut t, "batch_warn_days", "5");
    assert!(warnings(&t.db, &soon).unwrap().iter().any(|x| x.contains("expire")));
}

#[test]
fn a_batch_item_with_batch_entries_cannot_stop_being_one() {
    let (mut t, _, s, a) = batch_books();
    t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, None)]));
    let mut i = t.db.items().unwrap().into_iter().find(|i| i.id == a).unwrap();
    i.extra.insert("batch".into(), "N".into());
    assert!(t.db.save_item(&i).unwrap_err().contains("batch"));
}

#[test]
fn batch_stock_and_expiring_batches_are_listed() {
    let (mut t, c, s, a) = batch_books();
    t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, Some(day(2026, 4, 5))), lot("B2", 5, 2, None)]));
    t.save(&in_lots(VType::Sales, 3, c, a, vec![picked("B1", 4)]));
    let run = |t: &T, r: Report, item: i64, shown: batch::Shown| {
        let analysis = analysis::Options { batch: shown, ..Default::default() };
        let x = reports::run(&t.db, r, &Filter { from: day(2026, 4, 1), to: day(2026, 4, 30), account: 0, item, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis }).unwrap();
        (x.columns.iter().map(|c| c.0).collect::<Vec<_>>(), x.rows.into_iter().map(|r| r.cells).collect::<Vec<_>>(), x.period)
    };
    let (cols, rows, _) = run(&t, Report::BatchStock, 0, batch::Shown::default());
    assert_eq!((cols, rows), (vec!["Item Details", "Pending Qty.", "Unit"], vec![vec!["Syrup".to_string(), "11".into(), "Pcs.".into()], vec!["Total".into(), "11".into(), String::new()]]));
    let (cols, rows, _) = run(&t, Report::BatchStock, a, batch::Shown { detail: true, drill: true, who: batch::Who::Item, ..Default::default() });
    assert_eq!(cols, ["Party Name", "Batch No.", "Mfg. Date", "Expiry Date", "Type", "Dated", "Total In", "Total Out", "Pending"]);
    assert_eq!(rows[0], ["Mill", "B1", "01-04-2026", "05-04-2026", "Purchase", "02-04-2026", "10", "4", "6"]);
    assert_eq!(rows[2][6..], ["15".to_string(), "4".into(), "11".into()]);
    let (cols, rows, period) = run(&t, Report::BatchExpiring, 0, batch::Shown { detail: true, ..Default::default() });
    assert_eq!(cols, ["Item Name", "Unit", "Party Name", "Batch No.", "Mfg. Date", "Expiry Date", "Type", "Dated", "Total Qty. In", "Total Qty. Out", "ExpiredQty."]);
    assert_eq!(rows[0], ["Syrup", "Pcs.", "Mill", "B1", "01-04-2026", "05-04-2026", "Purchase", "02-04-2026", "10", "4", "6"]);
    assert_eq!((rows.len(), period.as_str()), (2, "Expired batches till Date : 30-04-2026"));
    let (_, rows, _) = run(&t, Report::BatchExpiring, 0, batch::Shown { range: true, ..Default::default() });
    assert_eq!(rows[0], ["Syrup", "Pcs.", "6"]);
}

#[test]
fn a_version_eight_company_gains_batches_and_keeps_cancelled_bills() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 10, 1000));
    let id = t.save(&bill(VType::Sales, 1, c, vec![line(a, 1, 100)]));
    cancel(&mut t.db, id, "").unwrap();
    let path = t.db.path.clone();
    t.db.conn.execute_batch("DROP TABLE batch; PRAGMA user_version=8;").unwrap();
    t.db = Db::open(&path).unwrap();
    assert!(load(&t.db, id).unwrap().cancelled);
    assert!(t.db.conn.prepare("SELECT 1 FROM batch").is_ok());
}

#[test]
fn saving_a_purchase_again_after_its_batch_was_sold_is_not_a_duplicate() {
    let (mut t, c, s, a) = batch_books();
    let bought = t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, None)]));
    t.save(&in_lots(VType::Sales, 3, c, a, vec![picked("B1", 4)]));
    let w = warnings(&t.db, &load(&t.db, bought).unwrap()).unwrap();
    assert!(!w.iter().any(|x| x.contains("already")), "{w:?}");
}

fn second_batch_item(t: &mut T) -> i64 {
    let mut i = Item { name: "Tablet".into(), group_id: 1, unit_id: 1, tax: 1800, ..Default::default() };
    i.extra.insert("batch".into(), "Y".into());
    t.db.save_item(&i).unwrap()
}
fn batch_rows(t: &T, item: i64, from: NaiveDate, shown: batch::Shown) -> Vec<Vec<String>> {
    let analysis = analysis::Options { batch: shown, ..Default::default() };
    let f = Filter { from, to: day(2026, 4, 30), account: 0, item, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis };
    reports::run(&t.db, Report::BatchStock, &f).unwrap().rows.into_iter().map(|r| r.cells).collect()
}

#[test]
fn opening_one_item_from_batch_stock_shows_only_its_batches() {
    let (mut t, _, s, a) = batch_books();
    let b = second_batch_item(&mut t);
    t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, None)]));
    t.save(&in_lots(VType::Purchase, 2, s, b, vec![lot("T1", 3, 1, None)]));
    for who in [batch::Who::All, batch::Who::Group] {
        let rows = batch_rows(&t, a, day(2026, 4, 1), batch::Shown { who, detail: true, drill: true, ..Default::default() });
        assert_eq!(rows.iter().map(|r| r[1].as_str()).collect::<Vec<_>>(), ["B1", ""], "{who:?}");
    }
}

#[test]
fn pending_batches_received_before_the_starting_date_are_still_in_stock() {
    let (mut t, c, s, a) = batch_books();
    t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, None), lot("B2", 5, 1, None)]));
    t.save(&in_lots(VType::Sales, 3, c, a, vec![picked("B2", 5)]));
    let rows = batch_rows(&t, 0, day(2026, 4, 10), batch::Shown::default());
    assert_eq!(rows[0], ["Syrup", "10", "Pcs."]);
    let all = batch_rows(&t, a, day(2026, 4, 10), batch::Shown { all: true, detail: true, drill: true, ..Default::default() });
    assert_eq!(all.iter().map(|r| r[1].as_str()).collect::<Vec<_>>(), ["B1", ""], "a used up batch from before the period stays out");
}

#[test]
fn a_typed_batch_keeps_the_expiry_it_was_received_with() {
    let (mut t, c, s, a) = batch_books();
    t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, Some(day(2026, 4, 5)))]));
    setting(&mut t, "batch_expired", "Don't Allow");
    let typed = in_lots(VType::Sales, 6, c, a, vec![Batch { exp: Some(day(2026, 4, 6)), ..lot("B1", 1, 1, None) }]);
    assert!(save(&mut t.db, &typed).unwrap_err().contains("expired"));
}

#[test]
fn a_second_return_does_not_suggest_the_batch_already_returned() {
    let (mut t, c, s, a) = batch_books();
    t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 5, 1, None), lot("B2", 5, 1, None)]));
    let mut d = in_lots(VType::Sales, 3, c, a, vec![picked("B1", 5)]);
    d.lines.push(line(a, 5, 100));
    d.batches.push(vec![picked("B2", 5)]);
    let sale = t.save(&d);
    let first = convert(&t.db, sale, VType::SalesReturn, day(2026, 4, 4)).unwrap();
    assert_eq!(first.batches.len(), 2);
    let mut one = first.clone();
    one.lines.truncate(1);
    one.batches.truncate(1);
    t.save(&one);
    let second = convert(&t.db, sale, VType::SalesReturn, day(2026, 4, 5)).unwrap();
    assert!(second.batches.iter().all(Vec::is_empty), "{:?}", second.batches);
}

#[test]
fn batch_stock_is_headed_by_the_period_and_by_the_item_when_opened() {
    let (mut t, _, s, a) = batch_books();
    t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, None)]));
    let head = |drill: bool| {
        let analysis = analysis::Options { batch: batch::Shown { detail: drill, drill, ..Default::default() }, ..Default::default() };
        let f = Filter { from: day(2026, 4, 1), to: day(2026, 4, 30), account: 0, item: a, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis };
        reports::run(&t.db, Report::BatchStock, &f).unwrap().period
    };
    assert_eq!(head(false), "From 01-04-2026 to 30-04-2026    Batches Status as on : 30-04-2026");
    assert_eq!(head(true), "Item : Syrup    From 01-04-2026 to 30-04-2026    Batches Status as on : 30-04-2026");
}

use bookish::serial;

fn texts_of(v: &[&str]) -> Vec<String> { v.iter().map(|s| s.to_string()).collect() }
fn numbered(v: VType, d: u32, party: i64, item: i64, list: &[&str]) -> Draft {
    Draft { serials: vec![texts_of(list)], ..bill(v, d, party, vec![line(item, list.len() as i64, 100)]) }
}
fn serial_item(t: &mut T, name: &str) -> i64 {
    let mut i = Item { name: name.into(), group_id: 1, unit_id: 1, tax: 1800, ..Default::default() };
    i.extra.insert("serial".into(), "Y".into());
    t.db.save_item(&i).unwrap()
}
fn serial_books() -> (T, i64, i64, i64) {
    let mut t = setup();
    t.db.set_options(&[("serial".into(), true)]).unwrap();
    let (c, s) = (t.customer(), t.supplier());
    let item = serial_item(&mut t, "Phone");
    (t, c, s, item)
}
fn in_stock(t: &T, item: i64) -> Vec<String> {
    serial::available(&t.db, item, 0, NaiveDate::MAX).unwrap().into_iter().map(|x| x.0).collect()
}
fn serial_setting(t: &mut T, key: &str, v: &str) { t.db.save_settings("Serial No.-wise Detail Options", &[(key.into(), v.into())]).unwrap(); }
fn refused(t: &mut T, d: &Draft) -> String { save(&mut t.db, d).unwrap_err() }

#[test]
fn a_serial_is_received_once_and_issued_only_from_stock() {
    let (mut t, c, s, a) = serial_books();
    t.save(&numbered(VType::Purchase, 2, s, a, &["IMEI101", "IMEI102"]));
    assert_eq!(in_stock(&t, a), texts_of(&["IMEI101", "IMEI102"]));
    let e = refused(&mut t, &numbered(VType::Purchase, 3, s, a, &["imei101"]));
    assert!(e.contains("already in stock"), "{e}");
    let e = refused(&mut t, &numbered(VType::Purchase, 3, s, a, &["X1", " x1 "]));
    assert!(e.contains("twice"), "{e}");
    let e = refused(&mut t, &numbered(VType::Sales, 3, c, a, &["IMEI999"]));
    assert!(e.contains("not in stock"), "{e}");
    let e = refused(&mut t, &numbered(VType::Sales, 1, c, a, &["IMEI101"]));
    assert!(e.contains("not in stock"), "issued before it came in: {e}");
    t.save(&numbered(VType::Sales, 3, c, a, &["imei101"]));
    assert_eq!(in_stock(&t, a), texts_of(&["IMEI102"]));
    let e = refused(&mut t, &numbered(VType::Sales, 4, c, a, &["IMEI101"]));
    assert!(e.contains("not in stock"), "{e}");
}

#[test]
fn a_serial_is_one_unit_of_the_main_quantity() {
    let (mut t, _, s, a) = serial_books();
    let mut d = numbered(VType::Purchase, 2, s, a, &["A1"]);
    d.lines[0].qty = 1_500;
    let e = refused(&mut t, &d);
    assert!(e.contains("whole"), "{e}");
    d.lines[0].qty = 2_000;
    let e = refused(&mut t, &d);
    assert!(e.contains("Adjusted Serial No. is less than available quantity."), "{e}");
    d.serials = vec![texts_of(&["A1", "A2", "A3"])];
    assert!(refused(&mut t, &d).contains("more"));
    d.serials = vec![texts_of(&["A1"])];
    serial_setting(&mut t, "serial_full", "N");
    t.save(&d);
    serial_setting(&mut t, "serial_full", "Y");
    let dozen = serial_item(&mut t, "Cover");
    let mut i = t.db.items().unwrap().into_iter().find(|i| i.id == dozen).unwrap();
    i.alt = Some(AltUnit { unit_id: 4, factor: 12_000, main_per_alt: true, ..Default::default() });
    t.db.save_item(&i).unwrap();
    let alt = t.db.items().unwrap().into_iter().find(|i| i.id == dozen).unwrap().conversion(4);
    let mut d = numbered(VType::Purchase, 2, s, dozen, &["C1"]);
    d.lines[0].alt = alt;
    let e = refused(&mut t, &d);
    assert!(e.contains("less than"), "one Dozen needs twelve serials: {e}");
}

#[test]
fn serial_stock_follows_edits_deletes_and_cancelling() {
    let (mut t, c, s, a) = serial_books();
    let bought = t.save(&numbered(VType::Purchase, 2, s, a, &["S1", "S2", "S3"]));
    let sale = t.save(&numbered(VType::Sales, 3, c, a, &["S1"]));
    let mut d = load(&t.db, sale).unwrap();
    assert_eq!(d.serials, vec![texts_of(&["S1"])]);
    t.save(&d);
    d.serials = vec![texts_of(&["S2"])];
    t.save(&d);
    assert_eq!(in_stock(&t, a), texts_of(&["S1", "S3"]));
    for e in [delete(&mut t.db, bought).unwrap_err(), cancel(&mut t.db, bought, "").unwrap_err()] {
        assert!(e.contains("S2") && e.contains("already been issued") && e.contains("Sales"), "{e}");
    }
    let mut less = load(&t.db, bought).unwrap();
    (less.lines[0].qty, less.serials) = (2_000, vec![texts_of(&["S1", "S3"])]);
    assert!(refused(&mut t, &less).contains("already been issued"));
    less.serials = vec![texts_of(&["S2", "S3"])];
    t.save(&less);
    let mut later = load(&t.db, bought).unwrap();
    later.date = day(2026, 4, 4);
    assert!(refused(&mut t, &later).contains("already been issued"), "moved after the sale");
    serial_setting(&mut t, "serial_negative", "Allow");
    assert!(delete(&mut t.db, bought).unwrap_err().contains("already been issued"), "a sold receipt stays whatever the setting");
    serial_setting(&mut t, "serial_negative", "Don't Allow");
    cancel(&mut t.db, sale, "").unwrap();
    assert_eq!(in_stock(&t, a), texts_of(&["S2", "S3"]));
    delete(&mut t.db, bought).unwrap();
    assert!(in_stock(&t, a).is_empty());
}

#[test]
fn a_sale_cannot_be_deleted_once_its_serial_came_back_in() {
    let (mut t, c, s, a) = serial_books();
    t.save(&numbered(VType::Purchase, 2, s, a, &["S1"]));
    let sale = t.save(&numbered(VType::Sales, 3, c, a, &["S1"]));
    t.save(&numbered(VType::SalesReturn, 4, c, a, &["S1"]));
    let e = delete(&mut t.db, sale).unwrap_err();
    assert!(e.contains("S1") && e.contains("received again"), "{e}");
    assert!(refused(&mut t, &numbered(VType::SalesReturn, 5, c, a, &["S1"])).contains("already in stock"));
}

#[test]
fn issuing_without_stock_follows_its_setting() {
    let (mut t, c, _, a) = serial_books();
    let d = numbered(VType::Sales, 3, c, a, &["GHOST"]);
    assert!(save(&mut t.db, &d).is_err());
    serial_setting(&mut t, "serial_negative", "Allow with Warning");
    assert!(warnings(&t.db, &d).unwrap().iter().any(|w| w.contains("not in stock")));
    serial_setting(&mut t, "serial_negative", "Allow");
    assert!(warnings(&t.db, &d).unwrap().is_empty());
    t.save(&d);
}

#[test]
fn converting_a_bill_suggests_only_serials_not_yet_returned() {
    let (mut t, c, s, a) = serial_books();
    let bought = t.save(&numbered(VType::Purchase, 2, s, a, &["S1", "S2", "S3", "S4"]));
    let sale = t.save(&numbered(VType::Sales, 3, c, a, &["S1", "S2"]));
    let mut first = convert(&t.db, sale, VType::SalesReturn, day(2026, 4, 4)).unwrap();
    assert_eq!(first.serials, vec![texts_of(&["S1", "S2"])]);
    (first.lines[0].qty, first.serials) = (1_000, vec![texts_of(&["S1"])]);
    t.save(&first);
    let second = convert(&t.db, sale, VType::SalesReturn, day(2026, 4, 5)).unwrap();
    assert_eq!(second.serials, vec![texts_of(&["S2"])]);
    let back = convert(&t.db, bought, VType::PurchaseReturn, day(2026, 4, 6)).unwrap();
    assert_eq!(back.serials, vec![texts_of(&["S1", "S3", "S4"])], "S2 is still with the customer");
}

#[test]
fn serials_are_kept_while_the_option_is_off_and_the_item_cannot_lose_the_flag() {
    let (mut t, _, s, a) = serial_books();
    let bought = t.save(&numbered(VType::Purchase, 2, s, a, &["S1"]));
    let mut i = t.db.items().unwrap().into_iter().find(|i| i.id == a).unwrap();
    i.extra.insert("serial".into(), "N".into());
    assert!(t.db.save_item(&i).unwrap_err().contains("serial"));
    t.db.set_options(&[("serial".into(), false)]).unwrap();
    let d = load(&t.db, bought).unwrap();
    t.save(&d);
    assert_eq!(in_stock(&t, a), texts_of(&["S1"]));
}

fn serial_report(t: &T, r: Report, item: i64, on: u32, shown: serial::Shown) -> (String, Vec<&'static str>, Vec<Vec<String>>, String) {
    let analysis = analysis::Options { serial: shown, ..Default::default() };
    let f = Filter { from: day(2026, 4, on), to: day(2026, 4, on), account: 0, item, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis };
    let x = reports::run(&t.db, r, &f).unwrap();
    (x.title, x.columns.iter().map(|c| c.0).collect(), x.rows.into_iter().map(|r| r.cells).collect(), x.period)
}

#[test]
fn item_serial_stock_lists_the_serials_held_on_a_date() {
    let (mut t, c, s, a) = serial_books();
    let b = serial_item(&mut t, "Tablet");
    t.save(&numbered(VType::Purchase, 2, s, a, &["IMEI101", "IMEI102", "IMEI103"]));
    t.save(&numbered(VType::Purchase, 2, s, b, &["T1"]));
    t.save(&numbered(VType::Sales, 5, c, a, &["IMEI102"]));
    let (title, cols, rows, period) = serial_report(&t, Report::SerialStock, 0, 10, serial::Shown::default());
    assert_eq!((title.as_str(), period.as_str()), ("Item - Serial No. Stock Status", "( Item Sr.No. Stock Status as on : 10-04-2026 )    All Items"));
    assert_eq!(cols, ["Item", "Serial No.", "Qty.", "Total Qty."]);
    let row = |v: [&str; 4]| texts_of(&v);
    assert_eq!(rows, [row(["Phone", "IMEI101", "1", "2"]), row(["", "IMEI103", "1", ""]), row(["Tablet", "T1", "1", "1"]), row(["****** Totals ******", "", "3", "3"])]);
    let (_, _, rows, _) = serial_report(&t, Report::SerialStock, 0, 4, serial::Shown::default());
    assert_eq!(rows.len(), 5, "before the sale all were in stock");
    let (_, cols, rows, period) = serial_report(&t, Report::SerialStock, a, 10, serial::Shown { who: serial::Who::Item, zero: true, values: true, ..Default::default() });
    assert_eq!(cols, ["Item", "Serial No.", "Qty.", "Total Qty.", "Value (Rs.)"]);
    assert!(period.ends_with("Item : Phone"), "{period}");
    assert_eq!(rows.iter().map(|r| (r[1].as_str(), r[2].as_str())).collect::<Vec<_>>(), [("IMEI101", "1"), ("IMEI102", "0"), ("IMEI103", "1"), ("", "2")]);
    let (_, _, rows, period) = serial_report(&t, Report::SerialStock, 1, 10, serial::Shown { who: serial::Who::Group, ..Default::default() });
    assert!(period.ends_with("Group : General"), "{period}");
    assert_eq!(rows.len(), 4);
}

#[test]
fn item_serial_history_follows_one_number() {
    let (mut t, c, s, a) = serial_books();
    let b = serial_item(&mut t, "Tablet");
    t.save(&numbered(VType::Purchase, 2, s, a, &["IMEI101", "IMEI1012"]));
    t.save(&numbered(VType::Purchase, 2, s, b, &["IMEI101"]));
    t.save(&numbered(VType::Sales, 5, c, a, &["IMEI101"]));
    let ask = |no: &str, partial: bool, single: bool| serial::Shown { no: no.into(), partial, who: if single { serial::Who::Item } else { serial::Who::All }, ..Default::default() };
    let (title, cols, rows, period) = serial_report(&t, Report::SerialHistory, 0, 10, ask("imei101", false, false));
    assert_eq!(title, "Item Serial No. History");
    assert_eq!(period, "All Items ; Serial No. : imei101    Serial No. Status as on : 10-04-2026    Search Type: Exact Match");
    assert_eq!(cols, ["Item Name", "Dated", "VchType", "VchNo.", "Row No.", "Particulars", "Qty. In", "Qty. Out"]);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0][..3], texts_of(&["Phone", "02-04-2026", "Purchase"])[..]);
    assert_eq!(rows[0][4..], texts_of(&["1", "Mill", "1", ""])[..]);
    assert_eq!(rows[3][6..], texts_of(&["2", "1"])[..]);
    let (_, _, rows, period) = serial_report(&t, Report::SerialHistory, a, 10, ask("101", true, true));
    assert!(period.starts_with("Phone ; Serial No. : 101") && period.ends_with("Search Type: Partial Match"), "{period}");
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|r| r[0] != "Tablet"));
    let (_, _, rows, _) = serial_report(&t, Report::SerialHistory, 0, 4, ask("IMEI101", false, false));
    assert_eq!(rows.len(), 3, "nothing after the status date");
}

#[test]
fn a_version_nine_company_gains_serials_and_keeps_its_batches() {
    let (mut t, _, s, a) = batch_books();
    t.save(&in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 10, 1, None)]));
    let path = t.db.path.clone();
    t.db.conn.execute_batch("DROP TABLE serial; PRAGMA user_version=9;").unwrap();
    t.db = Db::open(&path).unwrap();
    assert_eq!(held(&t, a), [("B1".to_string(), 10)]);
    assert!(t.db.conn.prepare("SELECT 1 FROM serial").is_ok());
}

#[test]
fn a_refusal_names_the_voucher_that_depends_on_the_change() {
    let (mut t, c, s, a) = serial_books();
    t.save(&numbered(VType::Purchase, 2, s, a, &["S1"]));
    t.save(&numbered(VType::Sales, 3, c, a, &["S1"]));
    let again = t.save(&numbered(VType::Purchase, 4, s, a, &["S1"]));
    let last = t.save(&numbered(VType::Sales, 5, c, a, &["S1"]));
    let e = delete(&mut t.db, again).unwrap_err();
    assert!(e.contains("already been issued in Sales voucher") && e.contains("05-04-2026"), "{e}");
    delete(&mut t.db, last).unwrap();
    let sold = t.db.conn.query_row("SELECT id FROM voucher WHERE vtype='sales'", [], |r| r.get(0)).unwrap();
    let e = delete(&mut t.db, sold).unwrap_err();
    assert!(e.contains("received again in Purchase voucher") && e.contains("04-04-2026"), "{e}");
}

#[test]
fn an_old_sale_without_stock_does_not_let_a_serial_be_sold_when_none_is_left() {
    let (mut t, c, s, a) = serial_books();
    serial_setting(&mut t, "serial_negative", "Allow");
    t.save(&numbered(VType::Sales, 1, c, a, &["S1"]));
    t.save(&numbered(VType::Purchase, 5, s, a, &["S1"]));
    serial_setting(&mut t, "serial_negative", "Don't Allow");
    let again = numbered(VType::Sales, 8, c, a, &["S1"]);
    assert_eq!(refused(&mut t, &again), "Serial No. S1 of Phone is not in stock");
}

#[test]
fn partly_numbered_lines_survive_a_resave_with_the_options_off() {
    let (mut t, _, s, a) = serial_books();
    serial_setting(&mut t, "serial_full", "N");
    let mut d = numbered(VType::Purchase, 2, s, a, &["S1", "S2"]);
    d.lines[0].qty = 3_000;
    let id = t.save(&d);
    t.db.set_options(&[("serial".into(), false)]).unwrap();
    let mut again = load(&t.db, id).unwrap();
    again.narration = "checked".into();
    save(&mut t.db, &again).unwrap();
    assert_eq!(load(&t.db, id).unwrap().serials, vec![texts_of(&["S1", "S2"])]);

    let (mut t, _, s, a) = batch_books();
    setting(&mut t, "batch_full", "N");
    let mut d = in_lots(VType::Purchase, 2, s, a, vec![lot("B1", 2, 1, None)]);
    d.lines[0].qty = 3_000;
    let id = t.save(&d);
    t.db.set_options(&[("batch".into(), false)]).unwrap();
    let again = load(&t.db, id).unwrap();
    save(&mut t.db, &again).unwrap();
    assert_eq!(load(&t.db, id).unwrap().batches[0].len(), 1);
}

use bookish::tds;

fn tds_setup() -> (T, i64, i64) {
    let mut t = setup();
    tds::create_defaults(&mut t.db).unwrap();
    let party = t.account("Acme", "Sundry Creditors", "09", "");
    tds_extra(&mut t, party, &[("tds_booking", "Y"), ("tds_payee", "2")]);
    let expense = t.account("Legal Fees", "Expenses (Indirect/Admn.)", "", "");
    let cat = tds_cat(&t, "Fees For Professional Services").id.to_string();
    tds_extra(&mut t, expense, &[("tds_cat", &cat)]);
    (t, party, expense)
}
fn tds_extra(t: &mut T, id: i64, set: &[(&str, &str)]) {
    let mut a = t.db.accounts().unwrap().into_iter().find(|a| a.id == id).unwrap();
    for (k, v) in set {
        a.extra.insert((*k).into(), (*v).into());
    }
    t.db.save_account(&a).unwrap();
}
fn tds_cat(t: &T, name: &str) -> tds::Category { tds::categories(&t.db).unwrap().into_iter().find(|c| c.name == name).unwrap() }
fn offer(t: &T, party: i64, rupees: i64, d: u32, previous: bool) -> tds::Offer {
    tds::offer(&t.db, party, tds_cat(t, "Fees For Professional Services").id, rupees * 100, day(2026, 4, d), 0, previous).unwrap().unwrap()
}
fn journal(d: u32, party: i64, expense: i64, rupees: i64) -> Draft {
    acct_on(VType::Journal, d, &[(expense, rupees), (party, -rupees)])
}
fn acct_on(v: VType, d: u32, rows: &[(i64, i64)]) -> Draft {
    Draft { entries: rows.iter().map(|(a, r)| Entry { account_id: *a, amount: r * 100, note: String::new() }).collect(), ..Draft::new(v, day(2026, 4, d)) }
}
fn deducted(t: &T, party: i64, expense: i64, rupees: i64, d: u32, previous: bool, no: &str) -> Draft {
    let o = offer(t, party, rupees, d, previous);
    let duty = o.refs[0].duty_id;
    let mut j = journal(d, party, expense, rupees);
    j.entries[1].amount += o.tax;
    j.entries.push(Entry { account_id: duty, amount: -o.tax, note: String::new() });
    j.tds = o.refs.iter().enumerate().map(|(n, r)| tds::Ref { ref_no: format!("{no}{n}"), ..r.clone() }).collect();
    j
}
fn deposit_of(t: &mut T, duty: i64, ids: Vec<i64>, rupees: i64, d: u32) -> Draft {
    let bank = t.account("City Bank", "Bank Accounts", "", "");
    let mut p = acct_on(VType::Payment, d, &[(bank, -rupees), (duty, rupees)]);
    p.deposit = Some(tds::Deposit { category_id: tds_cat(t, "Fees For Professional Services").id, quarter: 1, on: day(2026, 4, d), bank_id: bank, challan: "C1".into(), refs: ids, ..Default::default() });
    p
}
fn tds_report(t: &T, pending: bool, status: u32) -> Vec<Vec<String>> {
    let shown = tds::Shown { pending, status: Some(day(2026, 4, status)), ..Default::default() };
    reports::run(&t.db, Report::TdsDeductions, &Filter { from: day(2026, 4, 1), to: day(2026, 4, 30), account: 0, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: analysis::Options { tds: shown, ..Default::default() } }).unwrap().rows.into_iter().map(|r| r.cells).collect()
}

#[test]
fn default_tds_categories_are_made_once_with_their_duty_accounts() {
    let mut t = setup();
    assert_eq!(tds::create_defaults(&mut t.db).unwrap(), 14);
    let accounts = t.db.accounts().unwrap().len();
    assert_eq!(tds::create_defaults(&mut t.db).unwrap(), 0);
    assert_eq!((tds::categories(&t.db).unwrap().len(), t.db.accounts().unwrap().len()), (14, accounts));
    let c = tds_cat(&t, "Contracts to Transporter");
    assert_eq!((c.code.as_str(), c.section.as_str(), c.wef.as_str()), ("1023", "393(1) Table S1.No. 7", "2026-04-01"));
    let pct = |p: i64| c.rates.iter().find(|r| r.payee == p).map(|r| (r.threshold, r.with_pan, r.without_pan)).unwrap();
    assert_eq!((pct(2), pct(0), pct(9), c.rates.len()), ((3_000_000, 100, 2000), (3_000_000, 200, 2000), (3_000_000, 100, 2000), 12));
    assert_eq!(tds_cat(&t, "Gross Pymt./Purc.").rates[0].with_pan, 10);
    assert_eq!(tds_cat(&t, "Payment by Firm to Partners").rates.iter().map(|r| r.payee).collect::<Vec<_>>(), [2]);
    let names: Vec<String> = t.db.accounts().unwrap().into_iter().map(|a| a.name).collect();
    for n in ["TDS (Commission or Brokerage)", "TDS (Contracts to Individuals/HUF)", "TDS (Contracts to Others)", "TDS (Contracts to Transporter)", "TDS (Professionals Services)", "TDS (Interest from a Banking Co)", "TDS (Interest from a NonBanking Co)", "TDS (Rent of Land)"] {
        assert!(names.iter().any(|x| x == n), "{n}: {names:?}");
    }
}

#[test]
fn tds_rate_follows_pan_return_filing_and_the_threshold() {
    let (mut t, party, expense) = tds_setup();
    let o = offer(&t, party, 60_000, 2, false);
    assert_eq!((o.threshold, o.incurred, o.crossed, o.rate, o.tax, o.pan.as_str()), (5_000_000, 6_000_000, true, 2000, 1_200_000, ""));
    assert!(!offer(&t, party, 30_000, 2, false).crossed);
    assert!(!offer(&t, party, 50_000, 2, false).crossed);
    tds_extra(&mut t, party, &[("IT PAN", "ABCDE1234F")]);
    assert_eq!((offer(&t, party, 60_000, 2, false).rate, offer(&t, party, 60_000, 2, false).tax), (1000, 600_000));
    tds_extra(&mut t, party, &[("tds_noreturn", "Y")]);
    assert_eq!(offer(&t, party, 60_000, 2, false).rate, 2000);
    let c = tds_cat(&t, "Commission or Brokerage").id;
    assert_eq!(tds::offer(&t.db, party, c, 100_000, day(2026, 4, 2), 0, false).unwrap().unwrap().rate, 500);
    tds_extra(&mut t, party, &[("tds_booking", "N")]);
    assert!(tds::offer(&t.db, party, c, 100_000, day(2026, 4, 2), 0, false).unwrap().is_none());
    assert_eq!(t.balance(expense), 0);
}

#[test]
fn earlier_bills_without_tds_are_counted_and_can_be_included() {
    let (mut t, party, expense) = tds_setup();
    let first = t.save(&journal(2, party, expense, 30_000));
    let o = offer(&t, party, 30_000, 5, false);
    assert_eq!((o.incurred, o.crossed, o.tax, o.refs.len()), (6_000_000, true, 600_000, 1));
    let both = offer(&t, party, 30_000, 5, true);
    assert_eq!((both.tax, both.refs.len(), both.refs[1].source_id), (1_200_000, 2, first));
    let j = deducted(&t, party, expense, 30_000, 5, true, "R");
    let id = t.save(&j);
    assert_eq!(t.balance(party), -4_800_000);
    assert_eq!(offer(&t, party, 1_000, 6, true).refs.len(), 1);
    assert!(delete(&mut t.db, first).unwrap_err().contains("later voucher"));
    let source = load(&t.db, first).unwrap();
    let e = save(&mut t.db, &source).unwrap_err();
    assert!(e.contains("later voucher"), "{e}");
    delete(&mut t.db, id).unwrap();
    assert_eq!(offer(&t, party, 1_000, 6, true).refs.len(), 2);
    delete(&mut t.db, first).unwrap();
}

#[test]
fn tds_records_stay_with_their_voucher() {
    let (mut t, party, expense) = tds_setup();
    let j = deducted(&t, party, expense, 60_000, 2, false, "R");
    let id = t.save(&j);
    let back = load(&t.db, id).unwrap();
    assert_eq!((back.tds.len(), back.tds[0].ref_no.as_str(), back.tds[0].tds), (1, "R0", 1_200_000));
    t.save(&back);
    assert_eq!(tds_report(&t, false, 30).len(), 2);
    let mut changed = load(&t.db, id).unwrap();
    changed.entries[1].amount = -6_000_000;
    changed.entries.truncate(2);
    changed.entries[0].amount = 6_000_000;
    let e = save(&mut t.db, &Draft { tds: back.tds.clone(), ..changed.clone() }).unwrap_err();
    assert!(e.contains("TDS"), "{e}");
    let mut blank = load(&t.db, id).unwrap();
    blank.tds[0].ref_no.clear();
    assert_eq!(save(&mut t.db, &blank).unwrap_err(), "Ref. No. is blank.");
    cancel(&mut t.db, id, "").unwrap();
    assert!(tds_report(&t, false, 30).is_empty());
}

#[test]
fn a_deposit_clears_references_and_locks_the_journal() {
    let (mut t, party, expense) = tds_setup();
    let j = deducted(&t, party, expense, 60_000, 2, false, "R");
    let duty = j.tds[0].duty_id;
    let id = t.save(&j);
    let open = tds::pending(&t.db, duty, day(2026, 4, 30), 0).unwrap();
    assert_eq!((open.len(), open[0].total()), (1, 1_200_000));
    let short = deposit_of(&mut t, duty, vec![open[0].id], 11_000, 7);
    assert!(save(&mut t.db, &short).unwrap_err().contains("more than"));
    let bank = short.deposit.as_ref().unwrap().bank_id;
    let mut p = acct_on(VType::Payment, 7, &[(bank, -12_000), (duty, 12_000)]);
    p.deposit = short.deposit.clone();
    let mut nobank = p.clone();
    nobank.deposit.as_mut().unwrap().bank_id = 0;
    assert_eq!(save(&mut t.db, &nobank).unwrap_err(), "Please Select Bank in which Tax is to be Deposited");
    let paid = t.save(&p);
    assert!(tds::pending(&t.db, duty, day(2026, 4, 30), 0).unwrap().is_empty());
    assert_eq!(load(&t.db, paid).unwrap().deposit, p.deposit);
    let held = load(&t.db, id).unwrap();
    for e in [delete(&mut t.db, id).unwrap_err(), cancel(&mut t.db, id, "").unwrap_err(), save(&mut t.db, &held).unwrap_err()] {
        assert!(e.contains("deposited"), "{e}");
    }
    let rows = tds_report(&t, false, 30);
    assert_eq!(rows[0], ["Fees For Professional Services", "393(1) Table S1.No. 6.(ii).D(b)", "R0", "Acme", "60,000.00", "02-04-2026", "20", "12,000.00", "", "", "12,000.00", "02-04-2026", "12,000.00", "07-04-2026"]);
    assert_eq!((rows[1][4].as_str(), rows[1][10].as_str()), ("60,000.00", "12,000.00"));
    assert!(tds_report(&t, true, 30).is_empty());
    assert_eq!(tds_report(&t, true, 5)[0][12], "");
    let again = load(&t.db, paid).unwrap();
    t.save(&again);
    assert!(tds::pending(&t.db, duty, day(2026, 4, 30), 0).unwrap().is_empty());
    delete(&mut t.db, paid).unwrap();
    assert_eq!(tds::pending(&t.db, duty, day(2026, 4, 30), 0).unwrap().len(), 1);
    delete(&mut t.db, id).unwrap();
}

#[test]
fn a_file_from_before_tds_upgrades_and_behaves_as_before() {
    let mut t = setup();
    let (c, a) = (t.customer(), t.item("Soap", 100, 1000));
    let id = t.save(&bill(VType::Sales, 2, c, vec![line(a, 1, 1000)]));
    let path = t.db.path.clone();
    t.db.conn.execute_batch("DROP TABLE tds_ref; DROP TABLE tds_deposit; DROP TABLE tds_rate; DROP TABLE tds_category; PRAGMA user_version=10;").unwrap();
    t.db = Db::open(&path).unwrap();
    assert!(!t.db.option("tds") && tds::categories(&t.db).unwrap().is_empty());
    assert_eq!(t.db.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 14);
    let d = load(&t.db, id).unwrap();
    assert!(d.tds.is_empty() && d.deposit.is_none());
    t.save(&d);
}

#[test]
fn the_chosen_type_decides_the_tax_whatever_the_party_state() {
    let mut t = setup();
    let a = t.item("Soap", 100, 1000);
    let far = t.account("Delhi shop", "Sundry Debtors", "07", "");
    let near = t.customer();
    t.save(&Draft { place: "07".into(), ..bill(VType::Sales, 2, far, vec![line(a, 1, 1000)]) });
    t.save(&Draft { stype: "Central-ItemWise".into(), ..bill(VType::Sales, 3, near, vec![line(a, 1, 500)]) });
    let g = t.april(Report::GstSummary);
    assert_eq!(row(&g, "Output tax on sales: total")[2..5], ["90.00", "90.00", "90.00"]);
}

#[test]
fn sez_zero_rated_and_reverse_charge_types_reach_gstr3b() {
    let mut t = setup();
    let a = t.item("Soap", 100, 1000);
    let unit = t.account("SEZ unit", "Sundry Debtors", "09", "09AAACH7409R1ZZ");
    let seller = t.supplier();
    let typed = |v, d, party, stype: &str, qty_rate| Draft { stype: stype.into(), ..bill(v, d, party, vec![Line { tax: tax_rate(stype, 1800), ..line(a, 1, qty_rate) }]) };
    t.save(&typed(VType::Sales, 2, unit, "SEZ-Taxable", 1000));
    t.save(&typed(VType::Sales, 3, unit, "SEZ-ZeroRated", 300));
    let bought = t.save(&typed(VType::Purchase, 4, seller, "Local-RCM / UnReg", 700));
    assert_eq!(load(&t.db, bought).unwrap().lines[0].tax, 0);
    let g = t.april(Report::Gst3b);
    assert_eq!(cells(&g, "(a) Outward")[0], "0.00");
    assert_eq!(cells(&g, "(b) Outward"), ["1,300.00", "180.00", "0.00", "0.00"]);
    assert_eq!(cells(&g, "Not included: reverse charge purchases"), ["700.00", "", "", ""]);
}
