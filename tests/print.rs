use chrono::NaiveDate;
use bookish::db::*;
use bookish::{print, qr};
use bookish::voucher::*;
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
    let dir = std::env::temp_dir().join(format!("easyacc_print_{}_{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let company = Company {
        name: "Sharma & Sons Traders".into(), address: "14, Gandhi Market, Kanpur 208001".into(), state: "09".into(), gstin: "09AAACH7409R1ZZ".into(),
        mobile: "9839000000".into(), email: String::new(), books_from: day(2025, 4, 1), freeze: None, upi: "sharma@upi".into(),
    };
    let mut db = Db::create(&dir.join("t.db"), &company).unwrap();
    let g = |db: &Db, n: &str| db.groups().unwrap().iter().find(|g| g.name == n).unwrap().id;
    let (dg, cg) = (g(&db, "Sundry Debtors"), g(&db, "Sundry Creditors"));
    let cust = db.save_account(&Account {
        name: "Ravi".into(), print_name: "M/s Ravi Kumar Agarwal and Brothers Wholesale Kirana and General Merchants (Regd.)".into(), group_id: dg,
        state: "09".into(), address: "22 Station Road\nLucknow".into(), ..Default::default()
    }).unwrap();
    let supp = db.save_account(&Account { name: "Mill".into(), group_id: cg, state: "09".into(), ..Default::default() }).unwrap();
    let item = db.save_item(&Item { name: "Soap".into(), group_id: 1, unit_id: 1, hsn: "3401".into(), tax: 1800, opening_qty: 1_000_000, opening_value: 100_000, ..Default::default() }).unwrap();
    T { db, dir, item, cust, supp }
}

fn draft(t: &T, v: VType, lines: usize) -> Draft {
    let line = Line { item_id: t.item, qty: 2000, rate: 10_000, disc: 500, tax: 1800, alt: None };
    Draft {
        party_id: if v.is_sale() { t.cust } else { t.supp }, place: "09".into(), godown_id: 1, stype: "Local-ItemWise".into(),
        due_date: Some(day(2025, 6, 30)), narration: "Goods once sold".into(), lines: vec![line; lines], ..Draft::new(v, day(2025, 6, 1))
    }
}

fn set(t: &mut T, v: &[(&str, &str)]) {
    let v: Vec<(String, String)> = v.iter().map(|(k, x)| (k.to_string(), x.to_string())).collect();
    t.db.save_settings("Invoice / Document Printing", &v).unwrap();
}

fn bill(t: &mut T) -> (i64, String) {
    let d = draft(t, VType::Sales, 1);
    let id = save(&mut t.db, &d).unwrap();
    (id, print::invoice(&t.db, id).unwrap())
}

fn again(t: &T, id: i64) -> String {
    print::invoice(&t.db, id).unwrap()
}

const EVERYTHING: &[(&str, &str)] = &[
    ("inv_bal", "Y"), ("inv_bank", "Y"), ("inv_upi", "Y"), ("inv_bank_name", "State Bank of India, Civil Lines"), ("inv_bank_ac", "000111222333"), ("inv_ifsc", "SBIN0000001"),
    ("inv_term1", "Goods once sold will not be taken back."), ("inv_term2", "Interest at 18% a year after the due date."), ("inv_term3", "Subject to Kanpur jurisdiction."), ("inv_term4", "E. & O.E."),
    ("inv_decl", "We declare that this invoice shows the actual price of the goods described."), ("inv_footer", "Thank you for your business"),
];

#[test]
fn defaults_keep_todays_invoice() {
    let mut t = setup();
    let (_, h) = bill(&mut t);
    for want in ["Tax Invoice", "HSN/SAC", "Disc %", "<th>Unit", "class=taxes", "Rupees ", "Due: 30-06-2025", "Goods once sold", "Authorised signatory", "size:A4"] {
        assert!(h.contains(want), "{want}");
    }
    for no in ["ORIGINAL FOR", "Balance", "Bank", "UPI", "Terms", "Declaration", "<script", "http"] {
        assert!(!h.contains(no), "{no}");
    }
    assert_eq!(h.matches("class=copy").count(), 1);
    assert!(h.contains("224.20") && h.contains("17.10"));
}

#[test]
fn each_switch_changes_only_its_own_part() {
    let mut t = setup();
    let (id, _) = bill(&mut t);
    for (key, mark) in [("inv_hsn", "HSN/SAC"), ("inv_disc", "Disc %"), ("inv_unit", "<th>Unit"), ("inv_tax", "class=taxes"), ("inv_words", "Rupees "), ("inv_due", "Due: "), ("inv_narr", "Goods once sold"), ("inv_sign", "Authorised signatory")] {
        set(&mut t, &[(key, "N")]);
        assert!(!again(&t, id).contains(mark), "{key}");
        set(&mut t, &[(key, "Y")]);
        assert!(again(&t, id).contains(mark), "{key}");
    }
    set(&mut t, &[("inv_bank_name", "State Bank"), ("inv_bank_ac", "000111"), ("inv_ifsc", "SBIN0000001")]);
    for (key, mark) in [("inv_bal", "Current balance: Rs. 224.20 Dr"), ("inv_bank", "A/c No.: 000111"), ("inv_upi", "UPI: sharma@upi")] {
        assert!(!again(&t, id).contains(mark), "{key}");
        set(&mut t, &[(key, "Y")]);
        assert!(again(&t, id).contains(mark), "{key}");
    }
}

#[test]
fn copies_are_labelled_one_to_a_page() {
    let mut t = setup();
    let (id, _) = bill(&mut t);
    set(&mut t, &[("inv_copies", "2"), ("inv_paper", "A5")]);
    let h = again(&t, id);
    assert!(h.contains("ORIGINAL FOR RECIPIENT") && h.contains("DUPLICATE FOR TRANSPORTER") && !h.contains("TRIPLICATE"));
    assert_eq!(h.matches("class=copy").count(), 2);
    assert!(h.contains("size:A5") && h.contains("break-before:page"));
    set(&mut t, &[("inv_copies", "3")]);
    let h = again(&t, id);
    assert!(h.contains("TRIPLICATE FOR SUPPLIER"));
    assert_eq!(h.matches("class=copy").count(), 3);
}

#[test]
fn a_purchase_bill_has_no_copies_bank_or_terms_of_ours() {
    let mut t = setup();
    set(&mut t, EVERYTHING);
    set(&mut t, &[("inv_copies", "3"), ("inv_title", "Retail Invoice")]);
    let d = draft(&t, VType::Purchase, 1);
    let id = save(&mut t.db, &d).unwrap();
    let h = again(&t, id);
    for no in ["ORIGINAL FOR", "A/c No.", "UPI:", "Terms", "Declaration", "Retail Invoice"] {
        assert!(!h.contains(no), "{no}");
    }
}

#[test]
fn title_override_and_typed_text_is_escaped() {
    let mut t = setup();
    let (id, _) = bill(&mut t);
    set(&mut t, &[("inv_title", "Retail <Invoice>"), ("inv_term2", "<script>alert(1)</script>"), ("inv_footer", "<script>f</script>"), ("inv_decl", "<b>d</b>"), ("inv_bank", "Y"), ("inv_bank_name", "<img src=x>")]);
    let h = again(&t, id);
    assert!(h.contains("Retail &lt;Invoice&gt;") && !h.contains("Tax Invoice"));
    assert!(!h.contains("<script") && !h.contains("<img") && !h.contains("<b>d</b>"));
    assert!(h.contains("&lt;script&gt;alert(1)"));
    let mut d = load(&t.db, id).unwrap();
    d.narration = "<script>n</script>".into();
    save(&mut t.db, &d).unwrap();
    assert!(!again(&t, id).contains("<script"));
}

fn money_entry(v: VType, amounts: &[(i64, i64)]) -> Draft {
    let entries = amounts.iter().map(|(account_id, amount)| Entry { account_id: *account_id, amount: *amount, note: "<script>s</script>".into() }).collect();
    Draft { entries, narration: "Being <script>x</script> paid".into(), ..Draft::new(v, day(2025, 6, 2)) }
}

#[test]
fn accounting_slip_shows_both_sides_and_totals() {
    let mut t = setup();
    let cash = t.db.sys_account("cash").unwrap();
    let d = money_entry(VType::Journal, &[(t.supp, 30_000), (cash, 20_050), (t.cust, -50_050)]);
    let id = save(&mut t.db, &d).unwrap();
    let h = print::voucher(&t.db, id).unwrap();
    for want in ["Journal Voucher", "Mill", "300.00", "200.50", "<tr class=b><td>Total (Rs.)<td class=r>500.50<td class=r>500.50", "Rupees Five Hundred and Fifty Paise Only", "Being &lt;script&gt;", "Prepared by", "Checked by", "Authorised signatory", "Receiver&#39;s signature"] {
        assert!(h.contains(want), "{want}");
    }
    assert!(!h.contains("<script"));
    assert_eq!(h.matches("class=slip").count(), 1);
}

#[test]
fn slip_settings_apply() {
    let mut t = setup();
    let cash = t.db.sys_account("cash").unwrap();
    let r = money_entry(VType::Receipt, &[(cash, 10_000), (t.cust, -10_000)]);
    let r = save(&mut t.db, &r).unwrap();
    let p = money_entry(VType::Payment, &[(cash, -10_000), (t.supp, 10_000)]);
    let p = save(&mut t.db, &p).unwrap();
    assert!(print::voucher(&t.db, r).unwrap().contains("Receipt Voucher"));
    set(&mut t, &[("slip_title", "Money <Receipt>"), ("slip_sign", "N"), ("slip_copies", "2")]);
    let h = print::voucher(&t.db, r).unwrap();
    assert!(h.contains("Money &lt;Receipt&gt;") && !h.contains("Receipt Voucher") && !h.contains("Prepared by"));
    assert_eq!(h.matches("class=slip").count(), 2);
    assert!(print::voucher(&t.db, p).unwrap().contains("Payment Voucher"));
}

#[test]
fn bills_go_to_the_invoice_and_stock_vouchers_are_refused_plainly() {
    let mut t = setup();
    let (id, h) = bill(&mut t);
    assert_eq!(print::voucher(&t.db, id).unwrap(), h);
    let mut d = Draft::new(VType::StockTransfer, day(2025, 6, 2));
    (d.godown_id, d.godown2_id) = (1, t.db.save_simple(Simple::Godown, 0, "Shop").unwrap());
    d.lines = vec![Line { item_id: t.item, qty: 1000, rate: 100, disc: 0, tax: 0, alt: None }];
    let id = save(&mut t.db, &d).unwrap();
    assert!(print::voucher(&t.db, id).unwrap_err().contains("not printable yet"));
}

#[test]
fn writes_the_samples() {
    let mut t = setup();
    set(&mut t, EVERYTHING);
    set(&mut t, &[("inv_copies", "3")]);
    let d = draft(&t, VType::Sales, 12);
    let id = save(&mut t.db, &d).unwrap();
    let cash = t.db.sys_account("cash").unwrap();
    let mut r = money_entry(VType::Receipt, &[(cash, 150_000), (t.cust, -150_000)]);
    r.narration = "Received against the June bill".into();
    r.entries.iter_mut().for_each(|e| e.note.clear());
    let r = save(&mut t.db, &r).unwrap();
    let out = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("samples");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join("invoice.html"), print::invoice(&t.db, id).unwrap()).unwrap();
    std::fs::write(out.join("receipt.html"), print::voucher(&t.db, r).unwrap()).unwrap();
}

#[test]
fn custom_title_replaces_only_tax_invoice() {
    let mut t = setup();
    set(&mut t, &[("inv_title", "Retail Invoice")]);
    assert!(bill(&mut t).1.contains("<h2>Retail Invoice</h2>"));
    let mut d = draft(&t, VType::Sales, 1);
    (d.lines[0].tax, d.stype) = (0, "Local-Exempt".into());
    let zero = save(&mut t.db, &d).unwrap();
    assert!(again(&t, zero).contains("<h2>Bill of Supply</h2>"));
    let mut c = t.db.company().unwrap();
    c.gstin.clear();
    t.db.save_company(&c).unwrap();
    assert!(bill(&mut t).1.contains("<h2>Bill of Sale</h2>"));
    assert!(print::INVOICE_SETTINGS.iter().any(|s| s.1 == "Tax Invoice Title (blank = auto)"));
}

#[test]
fn balance_prints_only_for_debtors_and_creditors() {
    let mut t = setup();
    set(&mut t, &[("inv_bal", "Y")]);
    assert!(bill(&mut t).1.contains("Current balance"));
    let g = |db: &Db, n: &str| db.groups().unwrap().iter().find(|g| g.name == n).unwrap().id;
    let under = t.db.add_group("Kanpur Buyers", g(&t.db, "Sundry Debtors")).unwrap();
    let bank = t.db.save_account(&Account { name: "Bank".into(), group_id: g(&t.db, "Bank Accounts"), ..Default::default() }).unwrap();
    let sub = t.db.save_account(&Account { name: "Sub".into(), group_id: under, ..Default::default() }).unwrap();
    for (party, shown) in [(t.db.sys_account("cash").unwrap(), false), (bank, false), (sub, true)] {
        let d = Draft { party_id: party, ..draft(&t, VType::Sales, 1) };
        let id = save(&mut t.db, &d).unwrap();
        assert_eq!(again(&t, id).contains("Current balance"), shown, "{party}");
    }
}

#[test]
fn challan_copies_carry_consignment_labels() {
    let mut t = setup();
    set(&mut t, &[("inv_copies", "3")]);
    for v in [VType::SalesChallan, VType::MaterialIssued] {
        let d = draft(&t, v, 1);
        let id = save(&mut t.db, &d).unwrap();
        let h = again(&t, id);
        assert_eq!(h.matches("class=copy").count(), 3, "{}", v.title());
        for label in ["ORIGINAL FOR CONSIGNEE", "DUPLICATE FOR TRANSPORTER", "TRIPLICATE FOR CONSIGNER"] {
            assert!(h.contains(label), "{label}");
        }
        assert!(!h.contains("RECIPIENT") && !h.contains("SUPPLIER"));
    }
}

#[test]
fn returns_name_the_bill_they_are_against() {
    let mut t = setup();
    let (sale, _) = bill(&mut t);
    let number = load(&t.db, sale).unwrap().number;
    let cn = convert(&t.db, sale, VType::SalesReturn, day(2025, 6, 2)).unwrap();
    let cn = save(&mut t.db, &cn).unwrap();
    assert!(again(&t, cn).contains(&format!("Against bill: {number} dated 01-06-2025")));
    let plain = draft(&t, VType::Purchase, 1);
    let plain = save(&mut t.db, &plain).unwrap();
    let supplier = Draft { ref_no: "MILL/77".into(), ref_date: Some(day(2025, 5, 28)), ..draft(&t, VType::Purchase, 1) };
    let supplier = save(&mut t.db, &supplier).unwrap();
    for (bill, want) in [(plain, format!("Against bill: {} dated 01-06-2025", load(&t.db, plain).unwrap().number)), (supplier, "Against bill: MILL/77 dated 28-05-2025".into())] {
        let dn = convert(&t.db, bill, VType::PurchaseReturn, day(2025, 6, 2)).unwrap();
        let dn = save(&mut t.db, &dn).unwrap();
        assert!(again(&t, dn).contains(&want), "{want}");
    }
    let loose = draft(&t, VType::SalesReturn, 1);
    let loose = save(&mut t.db, &loose).unwrap();
    assert!(!again(&t, loose).contains("Against bill"));
}

#[test]
fn slips_list_adjusted_bills_and_the_rest_on_account() {
    let mut t = setup();
    let cash = t.db.sys_account("cash").unwrap();
    let (sale, _) = bill(&mut t);
    let number = load(&t.db, sale).unwrap().number;
    let plain = money_entry(VType::Receipt, &[(cash, 30_000), (t.cust, -30_000)]);
    let id = save(&mut t.db, &plain).unwrap();
    let h = print::voucher(&t.db, id).unwrap();
    assert!(!h.contains("On account") && !h.contains("Adjusted against"));
    let r = Draft { bills: vec![(sale, 20_000)], ..money_entry(VType::Receipt, &[(cash, 30_000), (t.cust, -30_000)]) };
    let r = save(&mut t.db, &r).unwrap();
    let h = print::voucher(&t.db, r).unwrap();
    assert!(h.contains("Adjusted against"));
    assert!(h.contains(&format!("<tr><td>{number}<td>01-06-2025<td class=r>200.00</tr>")), "{h}");
    assert!(h.contains("<tr><td colspan=2>On account<td class=r>100.00</tr>"), "{h}");
    let full = Draft { bills: vec![(sale, 2_420)], ..money_entry(VType::Receipt, &[(cash, 2_420), (t.cust, -2_420)]) };
    let full = save(&mut t.db, &full).unwrap();
    let h = print::voucher(&t.db, full).unwrap();
    assert!(h.contains("Adjusted against") && !h.contains("On account"));
}

#[test]
fn a_bill_shows_the_unit_quantity_and_price_as_entered() {
    let mut t = setup();
    t.db.set_options(&[("altunit".into(), true)]).unwrap();
    let alt = AltUnit { unit_id: 4, factor: 12_000, main_per_alt: true, sale_on: 2, sale_price: 11_000, ..Default::default() };
    let pen = t.db.save_item(&Item { name: "Pen".into(), group_id: 1, unit_id: 1, tax: 1800, alt: Some(alt), ..Default::default() }).unwrap();
    let conv = t.db.items().unwrap().into_iter().find(|i| i.id == pen).unwrap().conversion(4);
    let mut d = draft(&t, VType::Sales, 1);
    d.lines = vec![Line { item_id: pen, qty: 5_000, rate: 11_000, disc: 0, tax: 1800, alt: conv }];
    let id = save(&mut t.db, &d).unwrap();
    let h = print::invoice(&t.db, id).unwrap();
    assert!(h.contains("<td class=r>5<td>Dozen<td class=r>110.00") && h.contains("649.00"), "{h}");
    set(&mut t, &[("inv_unit", "N")]);
    assert!(again(&t, id).contains("<td class=r>5<td>Dozen<td class=r>110.00"), "a dozen is never printed without its unit");
}

const PAY: &str = "upi://pay?pa=sharma@upi&pn=Sharma%20%26%20Sons%20Traders&am=224.20&cu=INR&tn=Bill%201";

#[test]
fn qr_codes_match_another_encoder_dot_for_dot() {
    let long = format!("upi://pay?pa=sharma@upi&pn={}", "Ab9%20".repeat(400));
    let mut sizes = std::collections::BTreeSet::new();
    for (n, line) in include_str!("qr.txt").lines().enumerate() {
        let v: Vec<&str> = line.split(' ').collect();
        let text = match n { 0 => "A", 1 => PAY, _ => &long[..v[0].parse().unwrap()] };
        let c = qr::with_mask(text, v[2].parse().unwrap()).unwrap();
        let hash = c.dark.iter().fold(0xcbf29ce484222325u64, |h, d| (h ^ u64::from(*d)).wrapping_mul(0x100000001b3));
        assert_eq!((c.size, format!("{hash:x}")), (v[1].parse().unwrap(), v[3].to_string()), "{} letters", text.len());
        sizes.insert(c.size);
    }
    assert_eq!((sizes.len(), sizes.last()), (40, Some(&177)));
    assert!(qr::encode(&"x".repeat(2332)).is_none());
    let best = qr::encode(PAY).unwrap();
    assert!((0..8).any(|m| qr::with_mask(PAY, m).unwrap().dark == best.dark));
}

#[test]
fn the_payment_code_asks_for_what_is_still_due() {
    let mut t = setup();
    let (id, h) = bill(&mut t);
    assert!(!h.contains("class=qr"));
    set(&mut t, &[("inv_qr", "Y")]);
    let link = print::pay_link(&t.db, &load(&t.db, id).unwrap()).unwrap().unwrap().0;
    assert_eq!(link, format!("upi://pay?pa=sharma@upi&pn=Sharma%20%26%20Sons%20Traders&am=224.20&cu=INR&tn=Bill%20{}", load(&t.db, id).unwrap().number.replace('/', "%2F")));
    let h = again(&t, id);
    assert!(h.contains("class=qr") && h.contains("<svg") && h.contains("Scan to pay") && h.contains("Rs. 224.20") && !h.contains("http"));
    set(&mut t, &[("inv_copies", "2")]);
    assert_eq!(again(&t, id).matches("<svg").count(), 2);

    let advance = BillRef { party_id: t.cust, side: -1, number: "ADV".into(), date: day(2025, 5, 1), due: None, amount: 10_000 };
    let cash = t.db.accounts().unwrap().into_iter().find(|a| a.name == "Cash").unwrap().id;
    let entry = |account_id, amount| Entry { account_id, amount, note: String::new() };
    let paid = save(&mut t.db, &Draft { entries: vec![entry(cash, 10_000), entry(t.cust, -10_000)], new_refs: vec![advance], ..Draft::new(VType::Receipt, day(2025, 5, 1)) }).unwrap();
    let mut d = draft(&t, VType::Sales, 1);
    d.bills = pending_bills(&t.db, t.cust, VType::Purchase, 0, day(2025, 6, 1)).unwrap().iter().filter(|b| b.number == "ADV").map(|b| (b.id, 10_000)).collect();
    assert_eq!(d.bills.len(), 1, "{paid}");
    let id = save(&mut t.db, &d).unwrap();
    let asks = |t: &T, id| print::pay_link(&t.db, &load(&t.db, id).unwrap()).unwrap().map(|l| l.0);
    assert!(asks(&t, id).unwrap().contains("am=124.20&"));
    for (n, (amount, want)) in [(4_420, Some("am=80.00&")), (8_000, None)].into_iter().enumerate() {
        let d = Draft { entries: vec![entry(cash, amount), entry(t.cust, -amount)], bills: vec![(id, amount)], ..Draft::new(VType::Receipt, day(2025, 6, 10 + n as u32)) };
        save(&mut t.db, &d).unwrap();
        assert_eq!(asks(&t, id).is_some(), want.is_some());
        assert!(want.is_none_or(|w| asks(&t, id).unwrap().contains(w) && again(&t, id).contains("Rs. 80.00")), "a later receipt lowers it");
    }
    assert!(!again(&t, id).contains("class=qr"), "a paid bill asks for nothing");
    let counter = Draft { party_id: cash, due_date: None, ..draft(&t, VType::Sales, 1) };
    let id = save(&mut t.db, &counter).unwrap();
    assert!(asks(&t, id).unwrap().contains("am=224.20&"), "a counter sale can be paid by scanning");
}

#[test]
fn no_payment_code_where_it_makes_no_sense() {
    let mut t = setup();
    set(&mut t, &[("inv_qr", "Y")]);
    let (id, h) = bill(&mut t);
    assert!(h.contains("class=qr"));
    for v in [VType::Purchase, VType::SalesOrder] {
        let d = draft(&t, v, 1);
        let id = save(&mut t.db, &d).unwrap();
        assert!(!again(&t, id).contains("class=qr"), "{v:?}");
    }
    let mut c = t.db.company().unwrap();
    for bad in ["", "sharma", "sharma@", "@upi", "sha rma@upi", "a@b@c"] {
        c.upi = bad.into();
        t.db.save_company(&c).unwrap();
        assert!(!again(&t, id).contains("class=qr"), "{bad}");
    }
    c.upi = "sharma@upi".into();
    t.db.save_company(&c).unwrap();
    assert!(again(&t, id).contains("class=qr"));
    let mut a = t.db.accounts().unwrap().into_iter().find(|a| a.id == t.cust).unwrap();
    a.gstin = "09AAACH7409R1ZZ".into();
    t.db.save_account(&a).unwrap();
    assert!(!again(&t, id).contains("class=qr"), "a buyer with a GST number gets no B2C code");
}

const DOT: &[u8] = &[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0];

#[test]
fn the_logo_is_kept_inside_the_page_where_it_was_asked_for() {
    let mut t = setup();
    let (id, plain) = bill(&mut t);
    let file = t.dir.join("my logo.png");
    std::fs::write(&file, DOT).unwrap();
    let path = file.display().to_string();
    set(&mut t, &[("inv_logo_path", &path)]);
    assert_eq!(again(&t, id), plain, "nothing changes until Print Logo is Y");
    set(&mut t, &[("inv_logo", "Y")]);
    let h = again(&t, id);
    assert!(h.contains("<img class=\"logo left\"") && h.contains("src=\"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAA=\""), "{h}");
    assert!(!h.contains("my logo") && h.contains("<section class=copy><img") && h.contains("style=\"height:0.80in;object-fit:contain;object-position:left top\""));
    for (pos, class) in [("Top Right", "logo right"), ("Top Centre", "logo centre"), ("Top Left", "logo left")] {
        set(&mut t, &[("inv_logo_pos", pos)]);
        assert!(again(&t, id).contains(class), "{pos}");
    }
    set(&mut t, &[("inv_logo_type", "Create Space")]);
    assert!(again(&t, id).contains("<section class=copy style=\"padding-top:0.80in\">"), "size 0 makes room too");
    set(&mut t, &[("inv_logo_w", "3.00")]);
    assert!(again(&t, id).contains("style=\"width:3.00in;height:0.80in;object-fit:contain;object-position:left top\""), "a width alone never stretches it");
    set(&mut t, &[("inv_logo_type", "Superimpose"), ("inv_logo_w", "0.00"), ("inv_logo_h", "1.25")]);
    assert!(again(&t, id).contains("style=\"height:1.25in;object-fit:contain;object-position:left top\""), "one size keeps the shape");
    set(&mut t, &[("inv_logo_w", "2.00")]);
    let h = again(&t, id);
    assert!(h.contains("style=\"width:2.00in;height:1.25in\"") && !h.contains("padding-top:1.25in"));
    set(&mut t, &[("inv_logo_type", "Create Space"), ("inv_copies", "2")]);
    assert_eq!(again(&t, id).matches("<section class=copy style=\"padding-top:1.25in\">").count(), 2);
    std::fs::remove_file(&file).unwrap();
    let h = again(&t, id);
    assert!(!h.contains("<img") && !h.contains("padding-top:1.25in") && h.contains("224.20"), "the bill still prints");
    assert!(print::logo_problem(&t.db).unwrap().contains(&path));
}

#[test]
fn only_a_real_picture_is_accepted_as_a_logo() {
    let t = setup();
    let f = t.dir.join("x");
    let with = |b: &[u8]| { std::fs::write(&f, b).unwrap(); print::picture(&f.display().to_string()).map(|p| p.0) };
    assert_eq!(with(DOT).unwrap(), "png");
    assert_eq!(with(&[0xff, 0xd8, 0xff, 0xe0]).unwrap(), "jpeg");
    assert_eq!(with(b"GIF89a..").unwrap(), "gif");
    assert_eq!(with(b"BM123456").unwrap(), "bmp");
    for bad in [&b""[..], b"hello", b"<svg></svg>", b"PK\x03\x04"] {
        assert!(with(bad).is_err());
    }
    assert!(with(&[DOT, &vec![0; 5 << 20][..]].concat()).unwrap_err().contains("5 MB"));
    for bad in ["", "C:\\not there.png", &t.dir.display().to_string()] {
        assert!(print::picture(bad).is_err(), "{bad}");
    }
}

#[test]
fn a_cancelled_bill_prints_with_a_stamp_and_no_amounts() {
    let mut t = setup();
    let d = draft(&t, VType::Sales, 1);
    let id = save(&mut t.db, &d).unwrap();
    let number = load(&t.db, id).unwrap().number;
    assert!(!print::voucher(&t.db, id).unwrap().contains("CANCELLED"));
    cancel(&mut t.db, id, "Wrong <party>").unwrap();
    for html in [print::voucher(&t.db, id).unwrap(), print::invoice(&t.db, id).unwrap()] {
        for want in ["CANCELLED", "Sharma &amp; Sons Traders", "Tax Invoice", &number, "01-06-2025", "M/s Ravi Kumar", "Reason: Wrong &lt;party&gt;"] {
            assert!(html.contains(want), "{want}: {html}");
        }
        for gone in ["Soap", "Total", "upi://", "<table"] {
            assert!(!html.contains(gone), "{gone}: {html}");
        }
    }
}

#[test]
fn a_cancelled_receipt_prints_with_a_stamp() {
    let mut t = setup();
    let mut d = Draft::new(VType::Receipt, day(2025, 6, 1));
    d.entries = vec![Entry { account_id: 1, amount: 5_000, note: String::new() }, Entry { account_id: t.cust, amount: -5_000, note: String::new() }];
    let id = save(&mut t.db, &d).unwrap();
    cancel(&mut t.db, id, "").unwrap();
    let html = print::voucher(&t.db, id).unwrap();
    assert!(html.contains("CANCELLED") && html.contains("Receipt Voucher"), "{html}");
    assert!(!html.contains("50.00") && !html.contains("Reason:"), "{html}");
}
