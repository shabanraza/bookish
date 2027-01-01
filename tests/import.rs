use chrono::NaiveDate;
use bookish::db::*;
use bookish::import::{self, Kind, Outcome};
use bookish::xlsx::{self, Page, Row};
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

fn setup() -> T {
    let dir = std::env::temp_dir().join(format!("easyacc_import_{}_{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let from = NaiveDate::from_ymd_opt(2026, 4, 1).unwrap();
    let db = Db::create(&dir.join("t.db"), &Company { name: "Test Co".into(), state: "09".into(), books_from: from, ..Default::default() }).unwrap();
    T { db, dir }
}

impl T {
    fn file(&self, rows: &[&[&str]]) -> PathBuf {
        let rows = rows.iter().enumerate().map(|(n, r)| Row { no: n + 1, cells: r.iter().map(|c| c.to_string()).collect() }).collect();
        let p = self.dir.join("in.xlsx");
        std::fs::write(&p, xlsx::write(&[Page { name: "Sheet1".into(), rows }]).unwrap()).unwrap();
        p
    }
    fn go(&mut self, k: Kind, rows: &[&[&str]], save: bool) -> Outcome {
        let im = import::open(k, &self.file(rows)).unwrap();
        import::run(&mut self.db, &im, save).unwrap()
    }
    fn acc(&self, name: &str) -> Account { self.db.accounts().unwrap().into_iter().find(|a| a.name == name).unwrap_or_else(|| panic!("no {name}")) }
    fn audits(&self) -> i64 { self.db.conn.query_row("SELECT count(*) FROM audit", [], |r| r.get(0)).unwrap() }
}

fn why(o: &Outcome, row: &str) -> String { o.table.rows.iter().find(|r| r.cells[0] == row).unwrap_or_else(|| panic!("no row {row}")).cells[3].clone() }

#[test]
fn accounts_come_in_with_every_field() {
    let mut t = setup();
    let rows: &[&[&str]] = &[
        &["List of Accounts"],
        &["Account Name", "Under", "Op. Bal. (Rs.)", "Dr/Cr", "Address 1", "Address 2", "State", "GSTIN No", "Mobile No.", "Credit Days", "Credit Limit", "Colour"],
        &["Ravi  Traders", "sundry debtors", "1,500.50", "Dr", "1 Road", "Delhi", "", "07AAACH7409R1Z3", "9876543210", "30", "50000", "red"],
        &["Mill", "Supplier", "₹ 900.00 Cr", "", "", "", "Tamil Nadu"],
        &["Walk In", "Customers"],
        &["Cash", "Cash-in-hand", "250", "D"],
        &["Shop Rent", "Expenses (Indirect/Admn.)"],
    ];
    let before = t.audits();
    let o = t.go(Kind::Accounts, rows, false);
    assert_eq!((o.bad, o.added), (0, 4), "{:?}", o.table.rows);
    assert_eq!((t.db.accounts().unwrap().iter().any(|a| a.name == "Mill"), t.audits()), (false, before));
    assert_eq!(o.table.rows[0].cells[3], "Colour");
    assert!(o.filled == 1 && why(&o, "6").contains("set to 250.00 Dr"));
    assert!(o.table.period.contains("4 accounts and 1 opening balance ready to save"), "{}", o.table.period);
    assert_eq!(t.acc("Cash").opening, 0);
    t.go(Kind::Accounts, rows, true);
    let a = t.acc("Ravi Traders");
    assert_eq!((a.opening, a.address.as_str(), a.state.as_str(), a.gstin.as_str(), a.mobile.as_str(), a.credit_days, a.credit_limit), (150_050, "1 Road\nDelhi", "07", "07AAACH7409R1Z3", "9876543210", 30, 5_000_000));
    assert_eq!(a.extra["Type of Dealer"], "Regular");
    let m = t.acc("Mill");
    assert_eq!((m.opening, m.state.as_str(), m.extra["Type of Dealer"].as_str()), (-90_000, "33", "Un-Registered"));
    assert_eq!((t.acc("Walk In").state.as_str(), t.acc("Shop Rent").state.as_str(), t.acc("Cash").opening), ("09", "", 25_000));
    let again = t.go(Kind::Accounts, rows, true);
    assert_eq!((again.bad, again.added), (0, 0));
}

#[test]
fn one_wrong_row_saves_nothing_and_each_problem_is_named() {
    let mut t = setup();
    let rows: &[&[&str]] = &[
        &["Name", "Group", "Opening Balance", "Dr/Cr", "State", "GSTIN", "Mobile"],
        &["Good", "Sundry Debtors"],
        &["No side", "Sundry Debtors", "100"],
        &["Minus", "Sundry Debtors", "-100", "Dr"],
        &["Clash", "Sundry Debtors", "100 Dr", "Cr"],
        &["Group", "Nowhere"],
        &["Place", "Sundry Debtors", "", "", "Atlantis"],
        &["Tax", "Sundry Debtors", "", "", "", "07AAACH7409R1Z4"],
        &["good", "Sundry Debtors"],
        &["Phone", "Sundry Debtors", "", "", "", "", "9.87654E+09"],
        &["Total", "", "300"],
        &["Err", "Sundry Debtors", "#REF!"],
        &["Paise", "Sundry Debtors", "1.005", "Dr"],
    ];
    let before = (t.db.accounts().unwrap().len(), t.audits());
    let o = t.go(Kind::Accounts, rows, true);
    assert_eq!((o.bad, o.added), (11, 1), "{:?}", o.table.rows);
    assert_eq!((t.db.accounts().unwrap().len(), t.audits()), before);
    for (row, part) in [("3", "Write Dr or Cr"), ("4", "minus sign"), ("5", "other"), ("6", "Nowhere"), ("7", "Atlantis"), ("8", "GSTIN"), ("9", "row 2"), ("10", "shortened"), ("11", "total line"), ("12", "#REF!"), ("13", "2 decimal")] {
        assert!(why(&o, row).contains(part), "{row}: {}", why(&o, row));
    }
    assert_eq!(o.table.rows[0].cells[..3], ["3", "Correct this", "No side"]);
    t.db.save_simple(Simple::Unit, 0, "Bag").unwrap();
}

#[test]
fn items_bring_units_groups_tax_and_opening_stock() {
    let mut t = setup();
    let rows: &[&[&str]] = &[
        &["Item Name", "UOM", "Item Group", "HSN Code", "GST Rate", "Sale Price", "Opening Stock", "Op. Stock (Value)"],
        &["Soap", "pcs", "Bath", "3401", "18%", "45.50", "10", "300"],
        &["Milk", "Litre", "", "401", "GST 5%", "60"],
        &["Oil", "litre", "bath", "", "Exempt"],
        &["Loose", "Kgs."],
    ];
    let o = t.go(Kind::Items, rows, true);
    assert_eq!((o.bad, o.added), (0, 4), "{:?}", o.table.rows);
    assert!(why(&o, "3").contains("new unit Litre") && !why(&o, "4").contains("new unit") && why(&o, "5").contains("no GST rate"));
    let all = t.db.items().unwrap();
    let get = |n: &str| all.iter().find(|i| i.name == n).unwrap();
    let (s, m) = (get("Soap"), get("Milk"));
    assert_eq!((s.unit_id, s.tax, s.sale_price, s.opening_qty, s.opening_value, s.hsn.as_str()), (1, 1800, 4550, 10_000, 30_000, "3401"));
    assert_eq!((m.hsn.as_str(), m.tax, m.group_id, get("Oil").unit_id, get("Oil").group_id), ("0401", 500, 1, m.unit_id, s.group_id));
    let bad = t.go(Kind::Items, &[&["Name", "Unit", "GST %", "HSN", "Opening Stock Value"], &["A", "Pcs", "12"], &["B", "Pcs", "0.18"], &["C", "Pcs", "18", "34"], &["D", ""], &["E", "Tin", "", "", "50"]], true);
    assert_eq!((bad.bad, bad.added), (5, 0), "{:?}", bad.table.rows);
    assert!(why(&bad, "2").contains("12%") && why(&bad, "3").contains("Write 18 for 18%"));
    assert!(!t.db.simple(Simple::Unit).unwrap().iter().any(|u| u.1 == "Tin"));
}

#[test]
fn opening_bills_must_fit_the_opening_balance() {
    let mut t = setup();
    let acc: &[&[&str]] = &[&["Name", "Group", "Opening Balance"], &["Ravi", "Customer", "1000 Dr"], &["Mill", "Supplier", "500 Cr"], &["Rent Due", "Provisions/Expenses Payable", "5 Cr"]];
    t.go(Kind::Accounts, acc, true);
    let head: &[&str] = &["Party Name", "Ref No", "Date", "Due Date", "Pending Amount", "Dr/Cr"];
    let bad = t.go(Kind::Bills, &[head,
        &["Ravi", "S1", "01-03-2026", "", "700"], &["Ravi", "S2", "02-03-2026", "", "700"],
        &["Mill", "P1", "01-04-2026", "", "100"], &["Who", "X", "01-03-2026", "", "1"], &["Rent Due", "R", "01-03-2026", "", "5"], &["Mill", "P2", "03-15-2026", "", "1"], &["Mill", "P3", "15-03-2026", "01-03-2026", "1"],
    ], true);
    assert_eq!((bad.bad, bad.added), (6, 1), "{:?}", bad.table.rows);
    assert!(why(&bad, "3").contains("1,400.00 Dr") && why(&bad, "4").contains("before the books start") && why(&bad, "8").contains("due date"));
    let good: &[&[&str]] = &[head,
        &["ravi", "s1", "01/03/2026", "31-03-2026", "700"], &["Ravi", "S2", "5-Mar-26", "", "400"], &["Ravi", "ADV", "2026-03-06", "", "100", "Cr"],
        &["Mill", "P1", "01-03-2026", "", "200"],
    ];
    let o = t.go(Kind::Bills, good, true);
    assert_eq!((o.bad, o.added), (0, 4), "{:?}", o.table.rows);
    let r = t.db.opening_bills(t.acc("Ravi").id).unwrap();
    assert_eq!(r.iter().map(|b| (b.number.as_str(), b.side, b.amount)).collect::<Vec<_>>(), [("S1", 1, 70_000), ("S2", 1, 40_000), ("ADV", -1, 10_000)]);
    assert_eq!(r[0].due, NaiveDate::from_ymd_opt(2026, 3, 31));
    let more = t.go(Kind::Bills, &[head, &["Ravi", "S1", "01-03-2026", "", "650"], &["Mill", "P9", "02-03-2026", "", "300"]], true);
    assert_eq!((more.bad, more.added), (0, 1));
    assert!(why(&more, "2").contains("stays at 700.00"));
    assert_eq!((t.db.opening_bills(t.acc("Mill").id).unwrap().len(), t.db.opening_bills(t.acc("Ravi").id).unwrap().len()), (2, 3));
}

#[test]
fn samples_headings_and_wrong_files_are_explained() {
    let t = setup();
    let p = t.dir.join("x.xlsx");
    for k in [Kind::Accounts, Kind::Items, Kind::Bills] {
        std::fs::write(&p, k.sample().unwrap()).unwrap();
        let pages = xlsx::read(&p).unwrap();
        assert_eq!(pages.len(), 2);
        assert!(import::open(k, &p).err().unwrap().contains("no rows"));
    }
    let err = |rows: &[&[&str]]| import::open(Kind::Accounts, &t.file(rows)).err().unwrap();
    assert!(err(&[&["Name", "Mobile"], &["A", "1"]]).contains("no column named: Group"));
    assert!(err(&[&["hello"]]).contains("No headings"));
    assert!(err(&[&["Name", "Group", "Under"], &["A", "B", "C"]]).contains("two columns for Group"));
    std::fs::write(&p, [0xD0, 0xCF, 0x11, 0xE0, 0]).unwrap();
    assert!(import::open(Kind::Items, &p).err().unwrap().contains("Save As"));
    assert!(import::open(Kind::Items, &t.dir.join("none.xlsx")).err().unwrap().contains("not found"));
}

#[test]
fn five_thousand_rows_are_quick() {
    let mut t = setup();
    let mut csv = String::from("Name,Unit,GST %,Opening Stock Qty,Opening Stock Value\n");
    for n in 0..5000 {
        csv += &format!("Item {n},Pcs,18,5,100\n");
    }
    let p = t.dir.join("big.csv");
    std::fs::write(&p, csv).unwrap();
    let at = std::time::Instant::now();
    let im = import::open(Kind::Items, &p).unwrap();
    let o = import::run(&mut t.db, &im, true).unwrap();
    assert_eq!((o.bad, o.added, t.db.items().unwrap().len()), (0, 5000, 5000));
    println!("took {:?}", at.elapsed());
}

#[test]
fn close_names_stay_apart_and_dashes_count_as_blank() {
    let mut t = setup();
    let o = t.go(Kind::Items, &[&["Name", "Unit", "Group", "Opening Stock"], &["A", "Box-1.5", "1/2 Inch", "3 Pcs"], &["B", "Box-15", "12 Inch"], &["C", "Pcs", "-"], &["D", "PCS.", "-"]], true);
    assert_eq!((o.bad, o.added), (0, 4), "{:?}", o.table.rows);
    let all = t.db.items().unwrap();
    assert!(all[0].unit_id != all[1].unit_id && all[0].group_id != all[1].group_id && all[0].opening_qty == 3000);
    assert_eq!((all[2].group_id, all[3].group_id, all[2].unit_id), (1, 1, all[3].unit_id));
}

#[test]
fn a_second_sheet_is_never_ignored_silently() {
    let mut t = setup();
    let page = |name: &str, rows: &[&[&str]]| Page { name: name.into(), rows: rows.iter().enumerate().map(|(n, r)| Row { no: n + 1, cells: r.iter().map(|c| c.to_string()).collect() }).collect() };
    let p = t.dir.join("two.xlsx");
    let (a, b) = (page("Customers", &[&["Name", "Group"], &["A", "Customer"]]), page("Suppliers", &[&["Name", "Group"], &["B", "Supplier"]]));
    std::fs::write(&p, xlsx::write(&[a.clone(), b]).unwrap()).unwrap();
    assert!(import::open(Kind::Accounts, &p).err().unwrap().contains("\"Customers\", \"Suppliers\""));
    std::fs::write(&p, xlsx::write(&[page("Notes", &[&["hello"]]), a]).unwrap()).unwrap();
    let im = import::open(Kind::Accounts, &p).unwrap();
    assert!(import::run(&mut t.db, &im, false).unwrap().table.rows[0].cells[3].contains("Notes"));
}

#[test]
fn a_locked_file_never_makes_a_later_save_vanish() {
    let mut t = setup();
    t.db.conn.execute_batch("PRAGMA busy_timeout=50").unwrap();
    let other = rusqlite::Connection::open(t.dir.join("t.db")).unwrap();
    other.execute_batch("BEGIN").unwrap();
    let _: i64 = other.query_row("SELECT count(*) FROM unit", [], |r| r.get(0)).unwrap();
    assert!(t.db.save_simple(Simple::Unit, 0, "Lost").is_err());
    assert!(t.db.conn.is_autocommit());
    other.execute_batch("COMMIT").unwrap();
    t.db.save_simple(Simple::Unit, 0, "Kept").unwrap();
    let names: Vec<String> = Db::open(&t.dir.join("t.db")).unwrap().simple(Simple::Unit).unwrap().into_iter().map(|u| u.1).collect();
    assert!(names.contains(&"Kept".into()) && !names.contains(&"Lost".into()));
}

#[test]
fn lists_exported_as_csv_reports_come_in_as_they_are() {
    let mut t = setup();
    let mut go = |k: Kind, text: &str, save: bool| {
        let p = t.dir.join("list.csv");
        std::fs::write(&p, text.replace('\n', "\r\n")).unwrap();
        import::run(&mut t.db, &import::open(k, &p).unwrap(), save).unwrap()
    };
    let top = "Demo\nList of Accounts\nName,Alias,Parent Group,Op. Bal.(Dr),Op. Bal.(Cr),Type of Dealer,GSTIN,Filing Frequency\n";
    let good = format!("{top}\"Ravi\",,Sundry Debtors,1500.50,,Un-Registered,,\n\"Mill\",,Sundry Creditors,0.00,900.00,Un-Registered,,\n\"Plain\",,Sundry Debtors,,,Un-Registered,,\n\"Past Profit\",,Profit & Loss,,600.50,,,\n,,Total,1500.50,1500.50,,,\n");
    let o = go(Kind::Accounts, &good, true);
    assert_eq!((o.bad, o.added), (0, 4), "{:?}", o.table.rows);
    assert!(why(&o, "7").contains("Reserves & Surplus") && why(&o, "8").contains("total line") && !o.table.period.contains("already here"));
    assert!(o.table.rows.iter().any(|r| r.cells[1] == "Not used" && r.cells[3] == "Filing Frequency"));
    let bad = go(Kind::Accounts, &format!("{top}\"Both\",,Sundry Debtors,5.00,6.00,,,\n\"Less\",,Sundry Debtors,-5.00,,,,\n,,Sundry Debtors,5.00,,,,\n"), true);
    assert_eq!((bad.bad, bad.added), (3, 0), "{:?}", bad.table.rows);
    assert!(why(&bad, "4").contains("both") && why(&bad, "5").contains("negative") && why(&bad, "6").contains("blank"));
    let base = "Demo\nList of Accounts\nName,Alias,Group Name,Opening Bal.in Base Currency,Prev. Bal\nZed,,Sundry Debtors,,\nYam,,Sundry Debtors,40.00,\n";
    let unsure = go(Kind::Accounts, base, true);
    assert_eq!((unsure.bad, unsure.added), (1, 1), "{:?}", unsure.table.rows);
    assert!(why(&unsure, "5").contains("Write Dr or Cr"));
    let items = go(Kind::Items, "Demo\nList of Items\nName,Alias,Parent Group,Op. Stock,Unit,Tax Category\n\"Soap\",,General,10.00,Pcs.,GST 18%\n,,Total,10.00,,\n", true);
    assert_eq!((items.bad, items.added), (0, 1), "{:?}", items.table.rows);
    assert_eq!((t.acc("Ravi").opening, t.acc("Mill").opening, t.acc("Plain").opening, t.db.items().unwrap()[0].opening_qty), (150_050, -90_000, 0, 10_000));
}

#[test]
fn only_empty_openings_of_built_in_accounts_are_filled() {
    let mut t = setup();
    let cash = t.acc("Cash");
    t.db.save_account(&Account { mobile: "98765".into(), ..cash.clone() }).unwrap();
    t.go(Kind::Accounts, &[&["Name", "Group"], &["Ravi", "Customer"]], true);
    let head: &[&str] = &["Name", "Group", "Op. Bal.(Dr)", "Op. Bal.(Cr)"];
    let bad = t.go(Kind::Accounts, &[head, &["Cash", "Cash-in-hand", "250"], &["X", "Nowhere"]], true);
    assert_eq!((bad.bad, bad.filled, t.acc("Cash").opening), (1, 1, 0));
    let rows: &[&[&str]] = &[head, &["cash", "Cash-in-hand", "250"], &["Capital", "Capital Account", "", "900"], &["Ravi", "Customer", "70"]];
    let o = t.go(Kind::Accounts, rows, true);
    assert_eq!((o.bad, o.added, o.filled), (0, 0, 2), "{:?}", o.table.rows);
    assert!(why(&o, "4").contains("70.00 Dr is not used"));
    let now = t.acc("Cash");
    assert_eq!((now.opening, now.mobile.as_str(), now.group_id, now.sys.as_str()), (25_000, "98765", cash.group_id, "cash"));
    assert_eq!((t.acc("Capital").opening, t.acc("Ravi").opening), (-90_000, 0));
    let again = t.go(Kind::Accounts, rows, true);
    assert_eq!((again.changes(), again.bad), (0, 0));
    assert!(why(&again, "2").contains("with the opening 250.00 Dr"));
    let other = t.go(Kind::Accounts, &[head, &["Cash", "Cash-in-hand", "999"]], true);
    assert!(other.changes() == 0 && why(&other, "2").contains("stays at 250.00 Dr, not 999.00 Dr"));
    assert_eq!(t.acc("Cash").opening, 25_000);
}

#[test]
fn an_import_leaves_old_uncleared_cheques_in_place() {
    let mut t = setup();
    let group_id = t.db.bank_groups().unwrap()[0];
    let bank = Account { name: "Main Bank".into(), group_id, ..Default::default() };
    let other = t.db.sys_account("capital").unwrap();
    let cheque = OldCheque { id: 0, date: NaiveDate::from_ymd_opt(2026, 3, 28).unwrap(), number: "OLD/1".into(), other_id: other, amount: 5_000, note: String::new() };
    let id = t.db.save_account_all(&bank, &[], &[cheque]).unwrap();
    let before = t.db.old_cheques(id).unwrap();
    let o = t.go(Kind::Accounts, &[&["Name", "Group", "Opening Balance"], &["Main Bank", "Bank Accounts", "900 Dr"], &["Capital", "Capital Account", "500 Cr"]], true);
    assert_eq!((o.bad, o.filled), (0, 1), "{:?}", o.table.rows);
    assert_eq!(t.db.old_cheques(id).unwrap(), before);
}
