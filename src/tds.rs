use crate::db::{audit, Account, Db};
use crate::reports::{Filter, Link, Table};
use crate::voucher::{Draft, VType};
use crate::{e2s, money, Res};
use chrono::NaiveDate;
use rusqlite::{params, Connection};
use std::collections::BTreeMap;

pub const PAYEES: [&str; 12] = ["Domestic Company", "Partnership Firm", "Individual - Residents", "Individual - Non Resident", "Co-operative Society", "Govt. Body", "Foreign Company", "Body of Individuals", "Association of Persons", "Hindu Undivided Family", "Trust", "Others"];
pub const QUARTERS: [&str; 4] = ["Ist", "IInd", "IIIrd", "IVth"];
pub const NO_REF: &str = "Ref. No. is blank.";
pub const NO_BANK: &str = "Please Select Bank in which Tax is to be Deposited";
const CHANGED: &str = "The lines no longer agree with the TDS on this voucher. Remove the TDS account line with F9, put the full amount back on the party line, then calculate TDS again";
const DEPOSITED: &str = "TDS from this voucher has been deposited, so it cannot be changed. Delete the deposit payment first";
const USED: &str = "TDS on this voucher was deducted in a later voucher. Delete that later voucher first";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rate {
    pub payee: i64,
    pub threshold: i64,
    pub with_pan: i64,
    pub without_pan: i64,
    pub surcharge: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Category {
    pub id: i64,
    pub name: String,
    pub section: String,
    pub code: String,
    pub wef: String,
    pub account_id: i64,
    pub rates: Vec<Rate>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ref {
    pub id: i64,
    pub source_id: i64,
    pub category_id: i64,
    pub party_id: i64,
    pub duty_id: i64,
    pub ref_no: String,
    pub amount: i64,
    pub gross: i64,
    pub on: NaiveDate,
    pub rate: i64,
    pub tds: i64,
    pub sur_rate: i64,
    pub sur: i64,
}

impl Ref {
    pub fn total(&self) -> i64 {
        self.tds + self.sur
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub party: String,
    pub pan: String,
    pub threshold: i64,
    pub incurred: i64,
    pub crossed: bool,
    pub rate: i64,
    pub note: &'static str,
    pub tax: i64,
    pub refs: Vec<Ref>,
    pub earlier: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deposit {
    pub category_id: i64,
    pub quarter: i64,
    pub interest: i64,
    pub penalty: i64,
    pub on: NaiveDate,
    pub challan: String,
    pub cheque: String,
    pub cheque_date: Option<NaiveDate>,
    pub bank_id: i64,
    pub bsr: String,
    pub refs: Vec<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub category: i64,
    pub deductee: i64,
    pub pending: bool,
    pub status: Option<NaiveDate>,
}

const INDIVIDUALS: [i64; 3] = [2, 3, 9];
const DEFAULTS: [(&str, &str, &str, i64, i64, i64, &str); 14] = [
    ("Commission or Brokerage", "393(1) Table: S1.No 1.(ii)", "1006", 20_000, 200, 2000, "Commission or Brokerage"),
    ("Contracts to Individuals/HUF", "393(1) Table S1.No. 6.(i).D(a)", "1023", 30_000, 100, 2000, "Contracts to Individuals/HUF"),
    ("Contracts to Others", "393(1) Table S1.No. 6.(i).D(b)", "1024", 30_000, 200, 2000, "Contracts to Others"),
    ("Contracts to Transporter", "393(1) Table S1.No. 7", "1023", 30_000, 200, 2000, "Contracts to Transporter"),
    ("Fees For Professional or Tech. services", "393(1) Table S1.No. 6.(ii).D(a)", "1026", 50_000, 200, 2000, "Prof. or Tech. Services"),
    ("Fees For Professional Services", "393(1) Table S1.No. 6.(ii).D(b)", "1027", 50_000, 1000, 2000, "Professionals Services"),
    ("Fees For Technical Services", "393(1) Table S1.No. 6.(ii).D(a)", "1026", 50_000, 200, 2000, "Technical Services"),
    ("Gross Pymt./Purc.", "393(1) Table S1.No. 8.(ii)", "1031", 5_000_000, 10, 500, "Gross Pymt./Purc."),
    ("Interest from a Banking Company", "393(1) Table S1.No 5.(ii). D(b)", "1021", 50_000, 1000, 2000, "Interest from a Banking Co"),
    ("Interest Other Than From A Banking Co.", "393(1) Table S1.No 5.(iii)", "1022", 10_000, 1000, 2000, "Interest from a NonBanking Co"),
    ("Payment by Firm to Partners", "393(3) Table S1.No. 7", "1067", 20_000, 1000, 2000, "Payment to Partners"),
    ("Rent of Land,Building, Furniture etc.", "393(1) Table: S1.No 2.(i)", "1009", 50_000, 200, 2000, "Rent of Land"),
    ("Rent of Plant & Machinery", "393(1) Table: S1.No 2.(ii).D(a)", "1008", 50_000, 200, 2000, "Rent of Plant & Machinery"),
    ("Rent Other than Machinery etc.", "393(1) Table: S1.No 2.(ii).D(b)", "1009", 50_000, 200, 2000, "Rent Other than Machinery"),
];

pub fn categories(db: &Db) -> Res<Vec<Category>> {
    let mut s = db.conn.prepare("SELECT id,name,section,code,wef,coalesce(account_id,0) FROM tds_category ORDER BY name COLLATE NOCASE").map_err(e2s)?;
    let mut out: Vec<Category> = s.query_map([], |r| Ok(Category { id: r.get(0)?, name: r.get(1)?, section: r.get(2)?, code: r.get(3)?, wef: r.get(4)?, account_id: r.get(5)?, rates: vec![] })).map_err(e2s)?.collect::<Result<_, _>>().map_err(e2s)?;
    let mut s = db.conn.prepare("SELECT category_id,payee,threshold,with_pan,without_pan,surcharge FROM tds_rate ORDER BY payee").map_err(e2s)?;
    let rates: Vec<(i64, Rate)> = s.query_map([], |r| Ok((r.get(0)?, Rate { payee: r.get(1)?, threshold: r.get(2)?, with_pan: r.get(3)?, without_pan: r.get(4)?, surcharge: r.get(5)? }))).map_err(e2s)?.collect::<Result<_, _>>().map_err(e2s)?;
    for c in &mut out {
        c.rates = rates.iter().filter(|r| r.0 == c.id).map(|r| r.1).collect();
    }
    Ok(out)
}

fn duty_account(db: &mut Db, name: &str) -> Res<i64> {
    if let Some(a) = db.accounts()?.into_iter().find(|a| a.name.eq_ignore_ascii_case(name)) {
        return Ok(a.id);
    }
    let group_id = db.groups()?.into_iter().find(|g| g.name == "Duties & Taxes").ok_or("The Duties & Taxes group is missing")?.id;
    db.save_account(&Account { name: name.into(), group_id, ..Default::default() })
}

pub fn save_category(db: &mut Db, c: &Category) -> Res<i64> {
    let name = c.name.trim();
    if name.is_empty() {
        return Err("Enter the TDS Category name".into());
    }
    if categories(db)?.iter().any(|x| x.id != c.id && x.name.eq_ignore_ascii_case(name)) {
        return Err("This TDS Category name already exists".into());
    }
    let account = if c.account_id > 0 { c.account_id } else { duty_account(db, &format!("TDS ({name})"))? };
    let tx = db.conn.transaction().map_err(e2s)?;
    let values = params![name, c.section.trim(), c.code.trim(), c.wef, account];
    let id = if c.id == 0 {
        tx.execute("INSERT INTO tds_category(name,section,code,wef,account_id) VALUES(?,?,?,?,?)", values).map_err(e2s)?;
        tx.last_insert_rowid()
    } else {
        tx.execute("UPDATE tds_category SET name=?,section=?,code=?,wef=?,account_id=? WHERE id=?", params![name, c.section.trim(), c.code.trim(), c.wef, account, c.id]).map_err(e2s)?;
        c.id
    };
    tx.execute("DELETE FROM tds_rate WHERE category_id=?", [id]).map_err(e2s)?;
    for r in &c.rates {
        tx.execute("INSERT INTO tds_rate VALUES(?,?,?,?,?,?)", params![id, r.payee, r.threshold, r.with_pan, r.without_pan, r.surcharge]).map_err(e2s)?;
    }
    audit(&tx, if c.id == 0 { "Add" } else { "Modify" }, "TDS Category", name)?;
    tx.commit().map_err(e2s)?;
    Ok(id)
}

pub fn delete_category(db: &mut Db, id: i64) -> Res<()> {
    let wanted = id.to_string();
    let used: bool = db.conn.query_row("SELECT EXISTS(SELECT 1 FROM tds_ref WHERE category_id=?)", [id], |r| r.get(0)).map_err(e2s)?;
    if used || db.accounts()?.iter().any(|a| a.extra.get("tds_cat") == Some(&wanted)) {
        return Err("This TDS Category is in use, so it cannot be deleted".into());
    }
    db.delete_other("tds_category", id)
}

pub fn create_defaults(db: &mut Db) -> Res<usize> {
    let mut made = 0;
    for (name, section, code, threshold, with_pan, without_pan, duty) in DEFAULTS {
        if categories(db)?.iter().any(|c| c.name.eq_ignore_ascii_case(name)) {
            continue;
        }
        let payees: Vec<i64> = if name == "Payment by Firm to Partners" { vec![2] } else { (0..PAYEES.len() as i64).collect() };
        let rates = payees.into_iter().map(|payee| Rate { payee, threshold: threshold * 100, with_pan: if name == "Contracts to Transporter" && INDIVIDUALS.contains(&payee) { 100 } else { with_pan }, without_pan, surcharge: 0 }).collect();
        let account_id = duty_account(db, &format!("TDS ({duty})"))?;
        save_category(db, &Category { id: 0, name: name.into(), section: section.into(), code: code.into(), wef: "2026-04-01".into(), account_id, rates })?;
        made += 1;
    }
    Ok(made)
}

pub fn duty_accounts(db: &Db) -> Res<Vec<(i64, String)>> {
    let linked: Vec<i64> = categories(db)?.iter().map(|c| c.account_id).collect();
    Ok(db.accounts()?.into_iter().filter(|a| a.sys == "tds" || linked.contains(&a.id)).map(|a| (a.id, a.name)).collect())
}

pub fn expense_category(a: &Account) -> i64 {
    a.extra.get("tds_cat").and_then(|v| v.parse().ok()).unwrap_or(0)
}

pub fn books_tds(a: &Account) -> bool {
    a.extra.get("tds_booking").is_some_and(|v| v == "Y")
}

struct Entries {
    id: i64,
    number: String,
    date: NaiveDate,
    lines: Vec<(i64, i64)>,
}

fn earlier_journals(db: &Db, party: i64, date: NaiveDate, except: i64) -> Res<Vec<Entries>> {
    let mut s = db.conn.prepare("SELECT v.id,v.number,v.date FROM voucher v WHERE v.vtype=?1 AND v.cancelled=0 AND v.date>=?2 AND v.date<=?3 AND v.id<>?4 AND EXISTS(SELECT 1 FROM entry e WHERE e.voucher_id=v.id AND e.account_id=?5 AND e.amount<0) ORDER BY v.date,v.id").map_err(e2s)?;
    let found: Vec<(i64, String, String)> = s.query_map(params![VType::Journal.code(), money::iso(money::fy_start(date)), money::iso(date), except, party], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e2s)?.collect::<Result<_, _>>().map_err(e2s)?;
    let mut s = db.conn.prepare("SELECT account_id,amount FROM entry WHERE voucher_id=? ORDER BY line").map_err(e2s)?;
    found.into_iter().map(|(id, number, date)| {
        let lines = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e2s)?.collect::<Result<_, _>>().map_err(e2s)?;
        Ok(Entries { id, number, date: money::from_iso(&date), lines })
    }).collect()
}

fn deducted_in(db: &Db, voucher: i64, party: i64) -> Res<i64> {
    db.conn.query_row("SELECT coalesce(sum(tds+sur),0) FROM tds_ref WHERE voucher_id=? AND party_id=?", params![voucher, party], |r| r.get(0)).map_err(e2s)
}

fn taken(db: &Db, source: i64, party: i64, except: i64) -> Res<bool> {
    db.conn.query_row("SELECT EXISTS(SELECT 1 FROM tds_ref WHERE coalesce(source_id,voucher_id)=?1 AND party_id=?2 AND voucher_id<>?3)", params![source, party, except], |r| r.get(0)).map_err(e2s)
}

pub fn offer(db: &Db, party: i64, category: i64, amount: i64, date: NaiveDate, voucher: i64, previous: bool) -> Res<Option<Offer>> {
    let accounts = db.accounts()?;
    let Some(a) = accounts.iter().find(|a| a.id == party && books_tds(a)) else { return Ok(None) };
    let Some(c) = categories(db)?.into_iter().find(|c| c.id == category) else { return Ok(None) };
    let payee = a.extra.get("tds_payee").and_then(|v| v.parse::<i64>().ok()).unwrap_or(-1);
    let Some(r) = c.rates.iter().find(|r| r.payee == payee).copied() else { return Ok(None) };
    let pan = a.extra.get("IT PAN").map_or("", |p| p.trim()).to_string();
    let mut rate = if pan.is_empty() { r.without_pan } else { r.with_pan };
    let mut note = if pan.is_empty() { "PAN not available" } else { "PAN available" };
    if a.extra.get("tds_noreturn").is_some_and(|v| v == "Y") {
        rate = rate.max((2 * r.with_pan).max(500));
        note = "Income Tax Return Not Filed";
    }
    let expense: BTreeMap<i64, i64> = accounts.iter().map(|a| (a.id, expense_category(a))).collect();
    let line = |source_id: i64, amount: i64, gross: i64, on: NaiveDate| {
        let tds = money::mul_div(amount, rate, 10_000);
        Ref { source_id, category_id: category, party_id: party, duty_id: c.account_id, amount, gross, on, rate, tds, sur_rate: r.surcharge, sur: money::mul_div(tds, r.surcharge, 10_000), ..Default::default() }
    };
    let mut incurred = amount;
    let mut refs = vec![line(0, amount, amount, date)];
    let mut earlier = vec![];
    for v in earlier_journals(db, party, date, voucher)? {
        let spent: i64 = v.lines.iter().filter(|e| e.1 > 0 && expense.get(&e.0) == Some(&category)).map(|e| e.1).sum();
        let credited: i64 = -v.lines.iter().filter(|e| e.0 == party).map(|e| e.1).sum::<i64>();
        let base = spent.min(credited + deducted_in(db, v.id, party)?);
        if base <= 0 {
            continue;
        }
        incurred += base;
        if previous && !taken(db, v.id, party, voucher)? {
            refs.push(line(v.id, base, 0, v.date));
            earlier.push((v.number, VType::Journal.title().to_string()));
        }
    }
    let tax = refs.iter().map(Ref::total).sum();
    Ok(Some(Offer { party: a.name.clone(), pan, threshold: r.threshold, incurred, crossed: incurred > r.threshold, rate, note, tax, refs, earlier }))
}

pub fn unlocked(db: &Db, voucher: i64) -> Res<()> {
    let count = |sql: &str| -> Res<bool> { db.conn.query_row(sql, [voucher], |r| r.get(0)).map_err(e2s) };
    if count("SELECT EXISTS(SELECT 1 FROM tds_ref WHERE voucher_id=? AND deposit_id IS NOT NULL)")? {
        return Err(DEPOSITED.into());
    }
    if count("SELECT EXISTS(SELECT 1 FROM tds_ref WHERE source_id=?1 AND voucher_id<>?1)")? {
        return Err(USED.into());
    }
    Ok(())
}

pub fn check(db: &Db, d: &Draft) -> Res<()> {
    if d.id > 0 {
        unlocked(db, d.id)?;
    }
    let moved = |account: i64| d.entries.iter().filter(|e| e.account_id == account).map(|e| e.amount).sum::<i64>();
    if !d.tds.is_empty() {
        if d.vtype != VType::Journal {
            return Err("TDS can be deducted only in a journal voucher".into());
        }
        if d.tds.iter().any(|r| r.ref_no.trim().is_empty()) {
            return Err(NO_REF.into());
        }
        let accounts = db.accounts()?;
        let (mut duty, mut party, mut spent) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
        for r in &d.tds {
            *duty.entry(r.duty_id).or_insert(0) += r.total();
            *party.entry(r.party_id).or_insert(0) += r.gross - r.total();
            *spent.entry(r.category_id).or_insert(0) += if r.source_id == 0 { r.amount } else { 0 };
            if r.source_id > 0 && taken(db, r.source_id, r.party_id, d.id)? {
                return Err("TDS is already deducted on one of the earlier bills. Calculate TDS again".into());
            }
        }
        let expense = |category: i64| d.entries.iter().filter(|e| e.amount > 0 && accounts.iter().any(|a| a.id == e.account_id && expense_category(a) == category)).map(|e| e.amount).sum::<i64>();
        if duty.iter().any(|(a, t)| -moved(*a) != *t) || party.iter().any(|(a, t)| -moved(*a) != *t) || spent.iter().any(|(c, t)| expense(*c) < *t) {
            return Err(CHANGED.into());
        }
    }
    let Some(p) = &d.deposit else { return Ok(()) };
    if d.vtype != VType::Payment {
        return Err("TDS is deposited with a payment voucher".into());
    }
    if p.bank_id == 0 {
        return Err(NO_BANK.into());
    }
    let mut ticked: BTreeMap<i64, i64> = BTreeMap::new();
    for id in &p.refs {
        let (duty, total, by): (i64, i64, i64) = db.conn.query_row("SELECT duty_id,tds+sur,coalesce(deposit_id,0) FROM tds_ref WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(|_| "A TDS reference is no longer there".to_string())?;
        if by != 0 && by != d.id {
            return Err("A TDS reference is already deposited".into());
        }
        *ticked.entry(duty).or_insert(0) += total;
    }
    if ticked.iter().any(|(a, t)| *t > moved(*a)) {
        return Err("The ticked references add up to more than the amount paid to the TDS account".into());
    }
    Ok(())
}

fn day(x: Option<NaiveDate>) -> String {
    x.map(money::iso).unwrap_or_default()
}

pub fn store(tx: &Connection, id: i64, d: &Draft) -> Res<()> {
    for r in &d.tds {
        tx.execute("INSERT INTO tds_ref(voucher_id,source_id,category_id,party_id,duty_id,ref,amount,gross,on_date,rate,tds,sur_rate,sur) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![id, (r.source_id > 0).then_some(r.source_id), r.category_id, r.party_id, r.duty_id, r.ref_no.trim(), r.amount, r.gross, money::iso(r.on), r.rate, r.tds, r.sur_rate, r.sur]).map_err(e2s)?;
    }
    if let Some(p) = &d.deposit {
        tx.execute("INSERT INTO tds_deposit(voucher_id,category_id,quarter,interest,penalty,on_date,challan,cheque,cheque_date,bank_id,bsr) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
            params![id, (p.category_id > 0).then_some(p.category_id), p.quarter, p.interest, p.penalty, money::iso(p.on), p.challan.trim(), p.cheque.trim(), day(p.cheque_date), p.bank_id, p.bsr.trim()]).map_err(e2s)?;
        for r in &p.refs {
            tx.execute("UPDATE tds_ref SET deposit_id=? WHERE id=?", [id, *r]).map_err(e2s)?;
        }
    }
    Ok(())
}

const COLUMNS: &str = "id,coalesce(source_id,0),category_id,party_id,duty_id,ref,amount,gross,on_date,rate,tds,sur_rate,sur";

fn read(db: &Db, filter: &str, values: impl rusqlite::Params) -> Res<Vec<Ref>> {
    let mut s = db.conn.prepare(&format!("SELECT {COLUMNS} FROM tds_ref WHERE {filter} ORDER BY on_date,id")).map_err(e2s)?;
    let found = s.query_map(values, |r| Ok(Ref { id: r.get(0)?, source_id: r.get(1)?, category_id: r.get(2)?, party_id: r.get(3)?, duty_id: r.get(4)?, ref_no: r.get(5)?, amount: r.get(6)?, gross: r.get(7)?, on: money::from_iso(&r.get::<_, String>(8)?), rate: r.get(9)?, tds: r.get(10)?, sur_rate: r.get(11)?, sur: r.get(12)? })).map_err(e2s)?.collect::<Result<_, _>>().map_err(e2s);
    found
}

pub fn load(db: &Db, voucher: i64) -> Res<(Vec<Ref>, Option<Deposit>)> {
    let refs = read(db, "voucher_id=?", [voucher])?;
    let mut s = db.conn.prepare("SELECT coalesce(category_id,0),quarter,interest,penalty,on_date,challan,cheque,cheque_date,bank_id,bsr FROM tds_deposit WHERE voucher_id=?").map_err(e2s)?;
    let mut deposit = s.query_map([voucher], |r| {
        let dated: String = r.get(7)?;
        Ok(Deposit { category_id: r.get(0)?, quarter: r.get(1)?, interest: r.get(2)?, penalty: r.get(3)?, on: money::from_iso(&r.get::<_, String>(4)?), challan: r.get(5)?, cheque: r.get(6)?, cheque_date: (!dated.is_empty()).then(|| money::from_iso(&dated)), bank_id: r.get(8)?, bsr: r.get(9)?, refs: vec![] })
    }).map_err(e2s)?.next().transpose().map_err(e2s)?;
    if let Some(p) = &mut deposit {
        p.refs = read(db, "deposit_id=?", [voucher])?.iter().map(|r| r.id).collect();
    }
    Ok((refs, deposit))
}

pub fn pending(db: &Db, duty: i64, upto: NaiveDate, voucher: i64) -> Res<Vec<Ref>> {
    read(db, "duty_id=?1 AND (deposit_id IS NULL OR deposit_id=?3) AND voucher_id IN (SELECT id FROM voucher WHERE date<=?2)", params![duty, money::iso(upto), voucher])
}

pub fn deducted_on(db: &Db, id: i64) -> Res<NaiveDate> {
    db.conn.query_row("SELECT v.date FROM voucher v JOIN tds_ref r ON r.voucher_id=v.id WHERE r.id=?", [id], |r| r.get::<_, String>(0)).map(|d| money::from_iso(&d)).map_err(e2s)
}

pub fn report(db: &Db, f: &Filter) -> Res<Table> {
    let shown = &f.analysis.tds;
    let status = shown.status.unwrap_or(f.to);
    let categories = categories(db)?;
    let accounts = db.accounts()?;
    let columns = [("TDS Category", false), ("Section", false), ("Ref.No.", false), ("Deductee Name", false), ("Payment Amt.", true), ("Payment On", false), ("TDS %", true), ("TDS Amount", true), ("Surcharge %", true), ("Surcharge Amt.", true), ("Total Deducted", true), ("Tax Deducted On", false), ("Tax Deposited", true), ("Date of deposit", false)];
    let mut t = Table::new("TDS Deduction Details (Non-Salary)", &columns);
    let mut s = db.conn.prepare("SELECT r.id,v.id,v.date,coalesce(d.on_date,'') FROM tds_ref r JOIN voucher v ON v.id=r.voucher_id LEFT JOIN tds_deposit d ON d.voucher_id=r.deposit_id WHERE v.date>=? AND v.date<=? ORDER BY v.date,r.id").map_err(e2s)?;
    let found: Vec<(i64, i64, String, String)> = s.query_map([money::iso(f.from), money::iso(f.to)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(e2s)?.collect::<Result<_, _>>().map_err(e2s)?;
    let (mut amount, mut tds, mut sur, mut paid) = (0, 0, 0, 0);
    for (id, voucher, date, deposited) in found {
        let Some(r) = read(db, "id=?", [id])?.pop() else { continue };
        let deposited = (!deposited.is_empty()).then(|| money::from_iso(&deposited)).filter(|d| *d <= status);
        if shown.category != 0 && r.category_id != shown.category || shown.deductee != 0 && r.party_id != shown.deductee || shown.pending && deposited.is_some() {
            continue;
        }
        let c = categories.iter().find(|c| c.id == r.category_id);
        let name = |id: i64| accounts.iter().find(|a| a.id == id).map_or(String::new(), |a| a.name.clone());
        let pct = |v: i64| if v == 0 { String::new() } else { money::pct(v) };
        let given = if deposited.is_some() { r.total() } else { 0 };
        (amount, tds, sur, paid) = (amount + r.amount, tds + r.tds, sur + r.sur, paid + given);
        t.add(Link::Voucher(voucher), vec![
            c.map_or(String::new(), |c| c.name.clone()), c.map_or(String::new(), |c| c.section.clone()), r.ref_no.clone(), name(r.party_id), money::money(r.amount), money::show_date(r.on), money::pct(r.rate), money::money(r.tds), pct(r.sur_rate), money::money_blank(r.sur), money::money(r.total()), money::show_date(money::from_iso(&date)), money::money_blank(given), deposited.map(money::show_date).unwrap_or_default(),
        ]);
    }
    if !t.rows.is_empty() {
        let mut cells = vec![String::new(); columns.len()];
        cells[0] = "Total".into();
        for (n, v) in [(4, amount), (7, tds), (9, sur), (10, tds + sur), (12, paid)] {
            cells[n] = money::money_blank(v);
        }
        t.total(cells);
    }
    t.period = format!("Status as on {}", money::show_date(status));
    Ok(t)
}
