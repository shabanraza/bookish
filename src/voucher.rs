use crate::batch::{self, Batch};
use crate::serial;
use crate::tds;
use crate::db::{audit, load_refs, save_refs, BillRef, Db, Item, Rules, Series, BLOCK, MANUAL, NO_ACTION};
use crate::{e2s, money, valuation, Res};
use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, BTreeSet};

macro_rules! vtypes {
    ($($v:ident $code:literal $title:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum VType { $($v),* }
        impl VType {
            pub const ALL: &'static [VType] = &[$(VType::$v),*];
            pub fn code(self) -> &'static str { match self { $(VType::$v => $code),* } }
            pub fn title(self) -> &'static str { match self { $(VType::$v => $title),* } }
        }
    };
}

vtypes! {
    Sales "sales" "Sales";
    Purchase "purchase" "Purchase";
    SalesReturn "sales_return" "Sales Return (Cr. Note)";
    PurchaseReturn "purchase_return" "Purchase Return (Dr. Note)";
    Payment "payment" "Payment";
    Receipt "receipt" "Receipt";
    Journal "journal" "Journal";
    Contra "contra" "Contra";
    DebitNote "debit_note" "Dr. Note (w/o Items)";
    CreditNote "credit_note" "Cr. Note (w/o Items)";
    StockTransfer "stock_transfer" "Stock Transfer";
    StockJournal "stock_journal" "Stock Journal";
    SalesQuotation "sales_quotation" "Sales Quotation";
    SalesOrder "sales_order" "Sales Order";
    SalesChallan "sales_challan" "Sales Challan";
    PurchaseOrder "purchase_order" "Purchase Order";
    PurchaseChallan "purchase_challan" "Purchase Challan";
    Production "production" "Production";
    Unassemble "unassemble" "Unassemble";
    MaterialIssued "material_issued" "Mat. Issued to Party";
    MaterialReceived "material_received" "Mat. Rcvd. from Party";
    PhysicalStock "physical_stock" "Physical Stock";
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Invoice,
    Document,
    Accounting,
    Stock,
}

impl VType {
    pub fn from_code(c: &str) -> Res<VType> {
        Self::ALL.iter().copied().find(|v| v.code() == c).ok_or_else(|| format!("Unknown voucher type {c}"))
    }
    pub fn kind(self) -> Kind {
        use VType::*;
        match self {
            Sales | Purchase | SalesReturn | PurchaseReturn => Kind::Invoice,
            SalesQuotation | SalesOrder | SalesChallan | PurchaseOrder | PurchaseChallan | MaterialIssued | MaterialReceived => Kind::Document,
            StockTransfer | StockJournal | Production | Unassemble | PhysicalStock => Kind::Stock,
            _ => Kind::Accounting,
        }
    }
    pub fn has_party(self) -> bool {
        matches!(self.kind(), Kind::Invoice | Kind::Document)
    }
    pub fn is_sale(self) -> bool {
        use VType::*;
        matches!(self, Sales | SalesReturn | SalesQuotation | SalesOrder | SalesChallan | MaterialIssued)
    }
    pub fn signed_lines(self) -> bool {
        matches!(self, VType::StockJournal | VType::Production | VType::Unassemble)
    }
    pub fn is_return(self) -> bool {
        matches!(self, VType::SalesReturn | VType::PurchaseReturn)
    }
    pub fn next(self) -> &'static [VType] {
        use VType::*;
        match self {
            SalesQuotation => &[SalesOrder, SalesChallan, Sales],
            SalesOrder => &[SalesChallan, Sales],
            SalesChallan => &[Sales],
            Sales => &[SalesReturn],
            PurchaseOrder => &[PurchaseChallan, Purchase],
            PurchaseChallan => &[Purchase],
            Purchase => &[PurchaseReturn],
            _ => &[],
        }
    }
}

pub fn offered(stype: &str, sale: bool) -> bool {
    if sale {
        !stype.starts_with("Import") && !stype.contains("RCM")
    } else {
        !stype.starts_with("Export") && stype != "SEZ-ZeroRated"
    }
}

pub const TAX_TYPES: [&str; 23] = [
    "Central-18%", "Central-40%", "Central-5%", "Central-Exempt", "Central-ItemWise", "Central-MultiRate", "Central-Nil Rated", "Central-TaxIncl.",
    "Export-Taxable", "Export-ZeroRated", "Import-Taxable", "Local-18%", "Local-40%", "Local-5%", "Local-Exempt", "Local-ItemWise", "Local-MultiRate", "Local-Nil Rated",
    "Local-RCM / UnReg", "Local-TaxIncl.", "Service Import-RCM", "SEZ-Taxable", "SEZ-ZeroRated",
];

pub fn tax_on_bill(stype: &str) -> bool {
    !stype.ends_with("ItemWise") && !stype.ends_with("TaxIncl.") && tax_rate(stype, 1800) > 0
}

pub fn tax_rate(stype: &str, item_rate: i64) -> i64 {
    match stype.split_once('-').map_or("", |x| x.1) {
        "18%" => 1800,
        "40%" => 4000,
        "5%" => 500,
        "Exempt" | "Nil Rated" | "ZeroRated" | "RCM" | "RCM / UnReg" => 0,
        _ => item_rate,
    }
}

pub fn tax_type_help(stype: &str) -> String {
    let (region, mode) = stype.split_once('-').unwrap_or(("", ""));
    let place = match region {
        "Local" => "Within the state (CGST + SGST)",
        "Central" => "To or from another state (IGST)",
        "SEZ" => "To or from a SEZ unit (IGST)",
        "Import" | "Service Import" => "From outside India (IGST)",
        _ => "Outside India (IGST)",
    };
    let how = match mode {
        "ItemWise" => "Tax is worked out on each item line, at the item's own rate.",
        "MultiRate" | "Taxable" => "Press Apply Tax (F4) to add tax lines at the end of the bill, at each item's own rate.",
        "TaxIncl." => "Prices already include tax.",
        "Exempt" | "Nil Rated" | "ZeroRated" => "No tax is charged.",
        "RCM" | "RCM / UnReg" => "Reverse charge: the tax is not added to the bill. You pay it to the government yourself.",
        _ => "Every item is taxed at this one rate.",
    };
    format!("{place}\n{how}")
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub item_id: i64,
    pub qty: i64,
    pub rate: i64,
    pub disc: i64,
    pub tax: i64,
    pub alt: Option<Alt>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Alt {
    pub unit_id: i64,
    pub num: i64,
    pub den: i64,
}

pub fn in_main(qty: i64, alt: Option<Alt>) -> i128 {
    let (num, den) = alt.map_or((1, 1), |a| (a.num, a.den));
    money::ratio(money::fine(qty, 0), num as i128, den as i128)
}

pub fn in_unit(fine: i128, alt: Option<Alt>) -> i64 {
    let (num, den) = alt.map_or((1, 1), |a| (a.num, a.den));
    money::ratio(fine, den as i128, num as i128 * money::FINE as i128) as i64
}

impl Line {
    pub fn main(&self) -> i128 {
        in_main(self.qty, self.alt)
    }
}

fn split(fine: i128) -> (i64, i64) {
    let q = money::whole(fine);
    (q, (fine - money::fine(q, 0)) as i64)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub account_id: i64,
    pub amount: i64,
    pub note: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transport {
    pub transporter_id: i64,
    pub grno: String,
    pub grdate: Option<NaiveDate>,
    pub vehicle: String,
    pub station: String,
    pub pin: String,
}

impl Transport {
    pub fn is_blank(&self) -> bool {
        self.transporter_id <= 0 && [&self.grno, &self.vehicle, &self.station, &self.pin].iter().all(|t| t.trim().is_empty())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub id: i64,
    pub vtype: VType,
    pub number: String,
    pub date: NaiveDate,
    pub party_id: i64,
    pub place: String,
    pub stype: String,
    pub godown_id: i64,
    pub godown2_id: i64,
    pub narration: String,
    pub ref_no: String,
    pub ref_date: Option<NaiveDate>,
    pub due_date: Option<NaiveDate>,
    pub source_id: i64,
    pub series_id: i64,
    pub lines: Vec<Line>,
    pub sundries: Vec<(i64, i64)>,
    pub entries: Vec<Entry>,
    pub batches: Vec<Vec<Batch>>,
    pub serials: Vec<Vec<String>>,
    pub bills: Vec<(i64, i64)>,
    pub new_refs: Vec<BillRef>,
    pub before_tax: BTreeMap<i64, bool>,
    pub cancelled: bool,
    pub tds: Vec<tds::Ref>,
    pub deposit: Option<tds::Deposit>,
    pub transport: Option<Transport>,
    pub pdc: Option<NaiveDate>,
}

impl Draft {
    pub fn new(vtype: VType, date: NaiveDate) -> Draft {
        Draft {
            id: 0, vtype, number: String::new(), date, party_id: 0, place: String::new(), stype: String::new(), godown_id: 0,
            godown2_id: 0, narration: String::new(), ref_no: String::new(), ref_date: None, due_date: None, source_id: 0, series_id: 0,
            lines: vec![], sundries: vec![], entries: vec![], batches: vec![], serials: vec![], bills: vec![], new_refs: vec![], before_tax: BTreeMap::new(), cancelled: false, tds: vec![], deposit: None, transport: None, pdc: None,
        }
    }
    pub fn item_wise(&self) -> bool {
        self.stype.ends_with("ItemWise") || self.tax_incl()
    }
    pub fn pre_tax(&self, sundry: i64) -> bool {
        !self.item_wise() && self.before_tax.get(&sundry) == Some(&true)
    }
    pub fn tax_incl(&self) -> bool {
        self.stype.ends_with("TaxIncl.")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Amounts {
    pub taxable: i64,
    pub cgst: i64,
    pub sgst: i64,
    pub igst: i64,
}

impl Amounts {
    pub fn tax(self) -> i64 {
        self.cgst + self.sgst + self.igst
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Totals {
    pub lines: Vec<Amounts>,
    pub base: Vec<Amounts>,
    pub items: i64,
    pub before: i64,
    pub by_rate: BTreeMap<i64, Amounts>,
    pub taxable: i64,
    pub tax: i64,
    pub sundry: i64,
    pub total: i64,
}

pub fn line_amounts(l: &Line, incl: bool, inter: bool) -> Amounts {
    let gross = money::mul_div(l.qty, l.rate, 1000);
    let net = gross - money::mul_div(gross, l.disc, 10_000);
    if incl {
        let taxable = money::mul_div(net, 10_000, 10_000 + l.tax);
        let tax = net - taxable;
        if inter {
            Amounts { taxable, igst: tax, ..Default::default() }
        } else {
            let half = tax / 2;
            Amounts { taxable: net - 2 * half, cgst: half, sgst: half, igst: 0 }
        }
    } else {
        taxed(net, l.tax, inter)
    }
}

/// `net` x `rate` / 2, rounded to three decimals of a rupee and then to two.
fn tax_paise(net: i64, rate: i64) -> i64 {
    money::mul_div(money::mul_div(net, rate, 2_000), 1, 10)
}

fn spread(sum: i64, over: &[Amounts]) -> Vec<i64> {
    let all: i64 = over.iter().map(|a| a.taxable).sum();
    let (mut seen, mut done) = (0, 0);
    over.iter().enumerate().map(|(n, a)| {
        seen += a.taxable;
        let upto = match all {
            0 => if n + 1 == over.len() { sum } else { 0 },
            _ => sum.signum() * money::mul_div(sum.abs(), seen, all),
        };
        let share = upto - done;
        done = upto;
        share
    }).collect()
}

fn taxed(net: i64, rate: i64, inter: bool) -> Amounts {
    if inter {
        Amounts { taxable: net, igst: tax_paise(net, 2 * rate), ..Default::default() }
    } else {
        let half = tax_paise(net, rate);
        Amounts { taxable: net, cgst: half, sgst: half, igst: 0 }
    }
}

pub fn totals(d: &Draft, inter: bool) -> Totals {
    let mut t = Totals { base: d.lines.iter().map(|l| line_amounts(l, d.tax_incl(), inter)).collect(), ..Default::default() };
    t.items = t.base.iter().map(|a| a.taxable).sum();
    for (id, v) in &d.sundries {
        if d.pre_tax(*id) { t.before += v } else { t.sundry += v }
    }
    for ((l, base), share) in d.lines.iter().zip(&t.base).zip(spread(t.before, &t.base)) {
        let a = if share == 0 { *base } else { taxed(base.taxable + share, l.tax, inter) };
        t.taxable += a.taxable;
        t.tax += a.tax();
        let r = t.by_rate.entry(l.tax).or_default();
        r.taxable += a.taxable;
        r.cgst += a.cgst;
        r.sgst += a.sgst;
        r.igst += a.igst;
        t.lines.push(a);
    }
    t.total = t.taxable + t.tax + t.sundry;
    t
}

pub fn resolve(db: &Db, d: &Draft) -> Res<Draft> {
    let mut d = d.clone();
    let heads = db.sundries()?;
    for (id, _) in &d.sundries {
        d.before_tax.entry(*id).or_insert_with(|| heads.iter().any(|h| h.id == *id && h.before_tax));
    }
    Ok(d)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bill {
    pub id: i64,
    pub number: String,
    pub date: NaiveDate,
    pub due: NaiveDate,
    pub total: i64,
    pub pending: i64,
}

pub fn unfrozen(db: &Db, date: NaiveDate) -> Res<()> {
    let c = db.company()?;
    if date < c.books_from {
        return Err(format!("The books start on {}. Use a later date", money::show_date(c.books_from)));
    }
    match c.freeze {
        Some(f) if date <= f => Err(format!("Entries up to {} are frozen", money::show_date(f))),
        _ => Ok(()),
    }
}

pub fn interstate(db: &Db, d: &Draft) -> Res<bool> {
    if !d.stype.is_empty() {
        return Ok(!d.stype.starts_with("Local"));
    }
    let home = db.company()?.state;
    Ok(!d.place.is_empty() && d.place != home)
}

pub fn next_number(conn: &Connection, t: VType, date: NaiveDate, series_id: i64) -> Res<(i64, String)> {
    let fy = money::fy_label(date);
    let series = match series_id {
        0 => None,
        id => Some(
            conn.query_row("SELECT name,prefix,suffix,start,digits FROM voucher_series WHERE id=? AND vtype=?", params![id, t.code()], |r| {
                Ok(Series { id, vtype: t, name: r.get(0)?, prefix: r.get(1)?, suffix: r.get(2)?, start: r.get(3)?, digits: r.get(4)?, rules: Rules::default() })
            })
            .map_err(|_| "Select the series".to_string())?,
        ),
    };
    let (last, this_year): (Option<i64>, Option<i64>) = conn
        .query_row("SELECT max(seq),max(CASE WHEN fy=?2 THEN seq END) FROM voucher WHERE seq>0 AND vtype=?1 AND coalesce(series_id,0)=?3", params![t.code(), fy, series_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(e2s)?;
    let restarts = series.as_ref().is_none_or(Series::restarts);
    let mut seq = match last {
        None => series.as_ref().map_or(1, |s| s.start),
        Some(last) => if restarts { this_year.unwrap_or(0) + 1 } else { last + 1 },
    };
    loop {
        let n = series.as_ref().map_or_else(|| format!("{seq}/{fy}"), |s| s.number(seq, &fy));
        let used: bool = conn
            .query_row("SELECT EXISTS(SELECT 1 FROM voucher WHERE vtype=? AND number=?)", params![t.code(), n], |r| r.get(0))
            .map_err(e2s)?;
        if !used {
            return Ok((seq, n));
        }
        seq += 1;
    }
}

pub fn good_number(t: &str) -> Res<()> {
    if t.chars().count() > 16 || !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '/' || c == '-') {
        return Err("A voucher number can have up to 16 letters, digits, / or -".into());
    }
    Ok(())
}

pub fn number_problem(db: &Db, t: VType, series: i64, number: &str, date: NaiveDate, id: i64) -> Res<Option<(String, bool)>> {
    let rules = db.numbering(t, series)?;
    if rules.kind != MANUAL {
        return Ok(None);
    }
    if number.is_empty() {
        return Ok((rules.blank != NO_ACTION).then(|| if rules.blank == BLOCK { ("Voucher Number can't be Blank.".into(), true) } else { ("Voucher Number is Blank.".into(), false) }));
    }
    if rules.repeat == NO_ACTION {
        return Ok(None);
    }
    let same: Option<(String, String, String)> = db
        .conn
        .query_row(
            "SELECT v.number,v.date,coalesce(a.name,'') FROM voucher v LEFT JOIN account a ON a.id=v.party_id WHERE v.vtype=? AND v.fy=? AND v.number=? COLLATE NOCASE AND v.id<>? ORDER BY v.id LIMIT 1",
            params![t.code(), money::fy_label(date), number, id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(e2s)?;
    let Some((n, on, party)) = same else { return Ok(None) };
    let party = if party.is_empty() { party } else { format!(" with Party - {party}") };
    let mut text = format!("This Voucher No. - {n}, Dated - {}{party} already exist.", money::show_date(money::from_iso(&on)));
    if rules.repeat == BLOCK {
        let last: String = db
            .conn
            .query_row("SELECT number FROM voucher WHERE vtype=? AND coalesce(series_id,0)=? AND number<>'' ORDER BY id DESC LIMIT 1", params![t.code(), series], |r| r.get(0))
            .optional()
            .map_err(e2s)?
            .unwrap_or(n);
        text += &format!("\nLast Voucher No. used is : {last}");
    }
    Ok(Some((text, rules.repeat == BLOCK)))
}

pub const REF: i64 = 1 << 40;

pub const SETTLED: &str = "(coalesce((SELECT sum(b.amount) FROM bill_adj b JOIN voucher p ON p.id=b.voucher_id WHERE b.bill_id=v.id AND b.voucher_id<>?3 AND p.date<=?2),0)
  +coalesce((SELECT sum(b.amount) FROM bill_adj b WHERE b.voucher_id=v.id),0)+coalesce((SELECT sum(b.amount) FROM ref_adj b WHERE b.voucher_id=v.id),0))";

pub fn pending_bills(db: &Db, party: i64, bill_type: VType, except: i64, upto: NaiveDate) -> Res<Vec<Bill>> {
    let mut s = db
        .conn
        .prepare(&format!(
            "SELECT * FROM (SELECT v.id,v.number,v.date AS d,v.due_date,v.total,v.total-{SETTLED} AS pend
             FROM voucher v WHERE v.party_id=?1 AND v.vtype=?4 AND v.date<=?5
               AND NOT EXISTS(SELECT 1 FROM account a WHERE a.id=?1 AND a.group_id IN (SELECT value FROM json_each(?6)))
             UNION ALL SELECT r.id+{REF},r.number,r.date,r.due_date,r.amount,
               r.amount-coalesce((SELECT sum(x.amount) FROM ref_adj x WHERE x.ref_id=r.id AND x.voucher_id<>?3),0)
             FROM bill_ref r WHERE r.party_id=?1 AND r.side=?7 AND r.date<=?5 AND (r.voucher_id IS NULL OR r.voucher_id<>?3))
             WHERE pend>0 ORDER BY d,id"
        ))
        .map_err(e2s)?;
    let side = if bill_type == VType::Sales { 1 } else { -1 };
    let r = s
        .query_map(params![party, "9999-12-31", except, bill_type.code(), money::iso(upto), format!("{:?}", db.cash_bank_groups()?), side], |r| {
            let date = money::from_iso(&r.get::<_, String>(2)?);
            let due: String = r.get(3)?;
            Ok(Bill {
                id: r.get(0)?, number: r.get(1)?, date, due: if due.is_empty() { date } else { money::from_iso(&due) },
                total: r.get(4)?, pending: r.get(5)?,
            })
        })
        .map_err(e2s)?;
    r.collect::<Result<_, _>>().map_err(e2s)
}

pub struct BillInfo {
    pub number: String,
    pub date: NaiveDate,
    pub party_id: i64,
    pub side: i64,
}

pub fn bill_info(db: &Db, id: i64) -> Res<BillInfo> {
    let sql = if id > REF { "SELECT number,date,party_id,side FROM bill_ref WHERE id=?" } else {
        "SELECT number,date,party_id,CASE vtype WHEN 'sales' THEN 1 WHEN 'purchase' THEN -1 ELSE 0 END FROM voucher WHERE id=?"
    };
    let b = db
        .conn
        .query_row(sql, [if id > REF { id - REF } else { id }], |r| Ok(BillInfo { number: r.get(0)?, date: money::from_iso(&r.get::<_, String>(1)?), party_id: r.get::<_, Option<i64>>(2)?.unwrap_or(0), side: r.get(3)? }))
        .map_err(|_| "An adjusted bill was not found".to_string())?;
    if b.side == 0 { Err("Only sales and purchase bills can be adjusted".into()) } else { Ok(b) }
}

pub fn fifo(bills: &[Bill], mut amount: i64) -> Vec<(i64, i64)> {
    let mut out = vec![];
    for b in bills {
        let a = amount.min(b.pending);
        if a > 0 {
            out.push((b.id, a));
            amount -= a;
        }
    }
    out
}

pub fn stock_qty(db: &Db, item: i64, godown: i64, except: i64) -> Res<i64> {
    stock_qty_on(db, item, godown, except, NaiveDate::MAX)
}

pub fn stock_qty_on(db: &Db, item: i64, godown: i64, except: i64, upto: NaiveDate) -> Res<i64> {
    Ok(money::whole(stock_fine(db, item, godown, except, upto)?))
}

pub fn stock_fine(db: &Db, item: i64, godown: i64, except: i64, upto: NaiveDate) -> Res<i128> {
    let upto = if upto == NaiveDate::MAX { "9999-12-31".into() } else { money::iso(upto) };
    let main: i64 = db.conn.query_row("SELECT min(id) FROM godown", [], |r| r.get(0)).map_err(e2s)?;
    db.conn
        .query_row(
            "SELECT (SELECT CASE WHEN ?2=?4 THEN opening_qty ELSE 0 END FROM item WHERE id=?1)
              + coalesce(sum(s.physical),0),coalesce(sum(s.physical_x),0) FROM stock s JOIN voucher v ON v.id=s.voucher_id WHERE s.item_id=?1 AND s.godown_id=?2 AND s.voucher_id<>?3 AND v.date<=?5",
            params![item, godown, except, main, upto],
            |r| Ok(money::fine(r.get(0)?, r.get(1)?)),
        )
        .map_err(e2s)
}

pub fn stock_all(db: &Db, item: i64, except: i64) -> Res<i128> {
    db.conn
        .query_row(
            "SELECT (SELECT opening_qty FROM item WHERE id=?1)+coalesce(sum(physical),0),coalesce(sum(physical_x),0) FROM stock WHERE item_id=?1 AND voucher_id<>?2",
            params![item, except],
            |r| Ok(money::fine(r.get(0)?, r.get(1)?)),
        )
        .map_err(e2s)
}

pub fn stock_before(conn: &Connection, item: i64, godown: i64, date: NaiveDate, id: i64) -> Res<i128> {
    conn.query_row(
        "SELECT (SELECT CASE WHEN ?2=(SELECT min(id) FROM godown) THEN opening_qty ELSE 0 END FROM item WHERE id=?1)
          + coalesce(sum(s.physical),0),coalesce(sum(s.physical_x),0) FROM stock s JOIN voucher v ON v.id=s.voucher_id WHERE s.item_id=?1 AND s.godown_id=?2 AND (v.date<?3 OR (v.date=?3 AND v.id<?4))",
        params![item, godown, money::iso(date), id],
        |r| Ok(money::fine(r.get(0)?, r.get(1)?)),
    )
    .map_err(e2s)
}

pub fn recount(conn: &Connection, items: &BTreeSet<i64>) -> Res<()> {
    let mut s = conn
        .prepare("SELECT v.id,v.godown_id,v.date,i.qty FROM voucher_item i JOIN voucher v ON v.id=i.voucher_id WHERE v.vtype='physical_stock' AND i.item_id=? ORDER BY v.date,v.id")
        .map_err(e2s)?;
    for item in items {
        let counts: Vec<(i64, i64, String, i64)> =
            s.query_map([item], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).map_err(e2s)?.collect::<Result<_, _>>().map_err(e2s)?;
        for (id, godown, date, count) in counts {
            let before = stock_before(conn, *item, godown, money::from_iso(&date), id)?;
            let (diff, x) = if count == money::whole(before) { (0, 0) } else { split(money::fine(count, 0) - before) };
            conn.execute("UPDATE stock SET physical=?1,book=?1,physical_x=?4,book_x=?4 WHERE voucher_id=?2 AND item_id=?3", params![diff, id, item, x]).map_err(e2s)?;
        }
    }
    Ok(())
}

type Worth = Vec<Option<i64>>;

fn kept_worth(db: &Db, d: &Draft) -> Res<Worth> {
    if d.id == 0 {
        return Ok(vec![None; d.lines.len()]);
    }
    let mut s = db.conn.prepare("SELECT taxable FROM voucher_item WHERE voucher_id=? ORDER BY line").map_err(e2s)?;
    let worth: Vec<i64> = s.query_map([d.id], |r| r.get(0)).map_err(e2s)?.collect::<Result<_, _>>().map_err(e2s)?;
    let mut old: Vec<(Line, i64)> = load(db, d.id)?.lines.into_iter().zip(worth).filter(|(l, _)| l.qty > 0 && l.rate > 0).collect();
    Ok(d.lines.iter().map(|l| old.iter().position(|o| o.0 == *l).map(|n| old.remove(n).1)).collect())
}

fn costed(db: &Db, d: &Draft) -> Res<(Draft, Worth)> {
    let mut d = d.clone();
    if !d.vtype.signed_lines() {
        return Ok((d, vec![]));
    }
    let mut worth = kept_worth(db, &d)?;
    let (mut used, mut rated, mut unrated) = (0, 0, 0i128);
    for (l, kept) in d.lines.iter().zip(&worth) {
        if l.qty < 0 {
            used += valuation::on(&db.conn, l.item_id, d.date, d.id)?.average.cost(-l.main());
        } else if l.rate > 0 {
            rated += kept.unwrap_or_else(|| line_amounts(l, false, false).taxable);
        } else {
            unrated += l.main();
        }
    }
    if unrated > 0 {
        let left = (used - rated).max(0) as i128;
        let share = left * 1000 * money::FINE as i128;
        let (mut seen, mut done) = (0, 0);
        for (l, w) in d.lines.iter_mut().zip(&mut worth).filter(|(l, _)| l.qty > 0 && l.rate == 0) {
            let (num, den) = l.alt.map_or((1, 1), |a| (a.num, a.den));
            seen += l.main();
            let upto = money::ratio(left, seen, unrated) as i64;
            *w = Some(upto - done);
            done = upto;
            l.rate = money::ratio(share, num as i128, unrated * den as i128) as i64;
        }
    }
    Ok((d, worth))
}

fn returned_cost(conn: &Connection, source: i64, l: &Line) -> Res<Option<i64>> {
    let (qty, value): (i128, i64) = conn
        .query_row("SELECT coalesce(sum(cost_qty),0),coalesce(sum(cost_x),0),coalesce(sum(cost_value),0) FROM stock WHERE voucher_id=? AND item_id=?", params![source, l.item_id], |r| Ok((money::fine(r.get(0)?, r.get(1)?), r.get(2)?)))
        .map_err(e2s)?;
    Ok((qty > 0).then(|| money::ratio(value as i128, l.main(), qty) as i64))
}

pub fn balance(db: &Db, account: i64, except: i64) -> Res<i64> {
    db.conn
        .query_row(
            "SELECT (SELECT opening FROM account WHERE id=?1)+coalesce((SELECT sum(amount) FROM entry WHERE account_id=?1 AND voucher_id<>?2),0)",
            params![account, except],
            |r| r.get(0),
        )
        .map_err(e2s)
}

pub fn warnings(db: &Db, d: &Draft) -> Res<Vec<String>> {
    let mut w = vec![];
    if d.id > 0 && !crate::bank::cleared(&db.conn, d.id)?.is_empty() {
        let d = costed(db, &resolve(db, d)?)?.0;
        let new = posting(db, &d, &totals(&d, d.vtype.has_party() && interstate(db, &d)?))?;
        let (_, lost, renamed) = crate::bank::carry(db, d.id, d.vtype, &new, d.date)?;
        for (was, now, on) in renamed {
            let now = if now.is_empty() { "blank".into() } else { format!("\"{now}\"") };
            w.push(format!("The line \"{was}\", cleared in the bank on {}, is now {now} and stays cleared. If this is a different cheque, press F4 on it in Bank Reconciliation to remove the date", money::show_date(money::from_iso(&on))));
        }
        if !lost.is_empty() {
            let list: Vec<String> = lost.iter().map(|x| format!("{} on {}", money::drcr(x.1), money::show_date(money::from_iso(&x.2)))).collect();
            w.push(format!("Already cleared in the bank: {}. After this change it has to be cleared again", list.join(", ")));
        }
    }
    if d.vtype.has_party() && !d.vtype.is_return() {
        let d = resolve(db, d)?;
        if totals(&d, interstate(db, &d)?).tax > 0 {
            if d.vtype.is_sale() && db.company()?.gstin.is_empty() {
                w.push("Your company has no GSTIN, so it should not charge GST. Use an Exempt or Nil Rated type".to_string());
            }
            if d.vtype == VType::Purchase && db.accounts()?.iter().any(|a| a.id == d.party_id && a.gstin.is_empty()) {
                w.push("This supplier has no GSTIN, so input tax credit is not allowed. Use an Exempt or Nil Rated type".to_string());
            }
        }
    }
    if d.vtype == VType::Sales && d.party_id > 0 {
        if let Some(a) = db.accounts()?.into_iter().find(|a| a.id == d.party_id) {
            let after = balance(db, a.id, d.id)? + totals(&resolve(db, d)?, interstate(db, d)?).total;
            if a.credit_limit > 0 && after > a.credit_limit {
                w.push(format!("{} will owe {}, over the credit limit {}", a.name, money::money(after), money::money(a.credit_limit)));
            }
        }
    }
    if d.vtype == VType::Purchase && !d.ref_no.trim().is_empty() {
        let n: Option<String> = db
            .conn
            .query_row(
                "SELECT number FROM voucher WHERE vtype='purchase' AND cancelled=0 AND party_id=? AND ref_no=? COLLATE NOCASE AND id<>? LIMIT 1",
                params![d.party_id, d.ref_no.trim(), d.id],
                |r| r.get(0),
            )
            .optional()
            .map_err(e2s)?;
        if let Some(n) = n {
            w.push(format!("Supplier bill {} is already entered in {n}", d.ref_no.trim()));
        }
    }
    w.extend(batch::check(db, d)?);
    w.extend(serial::check(db, d, None)?);
    Ok(w)
}

pub fn going_out(db: &Db, d: &Draft, item: i64) -> Res<i128> {
    let from_challan = source_type(db, d.source_id)?.is_some_and(|t| matches!(t, VType::SalesChallan | VType::PurchaseChallan));
    let sign = stock_sign(d.vtype) as i128;
    let lines = d.lines.iter().filter(|l| l.item_id == item);
    Ok(match d.vtype {
        VType::PhysicalStock => 0,
        VType::StockTransfer => lines.map(Line::main).sum(),
        v if v.signed_lines() => -lines.map(Line::main).sum::<i128>(),
        _ if from_challan && !d.vtype.is_return() => 0,
        _ => -sign * lines.map(Line::main).sum::<i128>(),
    })
}

pub fn used_up(db: &Db, d: &Draft, item: i64) -> Res<i128> {
    Ok(match d.vtype {
        VType::StockTransfer => 0,
        v if v.signed_lines() => d.lines.iter().filter(|l| l.item_id == item && l.qty < 0).map(|l| -l.main()).sum(),
        _ => going_out(db, d, item)?,
    })
}

fn stock_sign(t: VType) -> i64 {
    use VType::*;
    match t {
        Purchase | SalesReturn | PurchaseChallan | MaterialReceived => 1,
        Sales | PurchaseReturn | SalesChallan | MaterialIssued => -1,
        _ => 0,
    }
}

fn source_type(db: &Db, id: i64) -> Res<Option<VType>> {
    if id == 0 {
        return Ok(None);
    }
    let c: String = db
        .conn
        .query_row("SELECT vtype FROM voucher WHERE id=?", [id], |r| r.get(0))
        .map_err(|_| "The linked voucher was not found".to_string())?;
    Ok(Some(VType::from_code(&c)?))
}

fn validate(db: &Db, d: &Draft) -> Res<()> {
    let accounts = db.accounts()?;
    let known = |id: i64| accounts.iter().find(|a| a.id == id);
    let cash_bank = db.cash_bank_groups()?;
    let is_cb = |id: i64| known(id).is_some_and(|a| cash_bank.contains(&a.group_id));
    unfrozen(db, d.date)?;
    if d.vtype.kind() == Kind::Accounting {
        if d.entries.len() < 2 {
            return Err("Enter at least one debit and one credit line".into());
        }
        for e in &d.entries {
            if known(e.account_id).is_none() {
                return Err("Select an account on every line".into());
            }
            if e.amount == 0 {
                return Err("Every line needs an amount".into());
            }
        }
        let sum: i64 = d.entries.iter().map(|e| e.amount).sum();
        if sum != 0 {
            return Err(format!("Debit and credit differ by {}", money::money(sum.abs())));
        }
        match d.vtype {
            VType::Contra if !d.entries.iter().all(|e| is_cb(e.account_id)) => {
                return Err("A contra voucher can use only cash and bank accounts".into())
            }
            VType::Payment if !d.entries.iter().any(|e| e.amount < 0 && is_cb(e.account_id)) => {
                return Err("A payment must credit a cash or bank account".into())
            }
            VType::Receipt if !d.entries.iter().any(|e| e.amount > 0 && is_cb(e.account_id)) => {
                return Err("A receipt must debit a cash or bank account".into())
            }
            _ => {}
        }
        return Ok(());
    }
    if d.lines.is_empty() {
        return Err("Enter at least one item".into());
    }
    let items = db.items()?;
    for (n, l) in d.lines.iter().enumerate() {
        let Some(i) = items.iter().find(|i| i.id == l.item_id) else {
            return Err(format!("Select an item on line {}", n + 1));
        };
        if l.alt.is_some_and(|a| d.vtype == VType::PhysicalStock || i.conversion(a.unit_id) != Some(a)) {
            return Err(format!("Choose the unit again on line {}", n + 1));
        }
        if l.main().unsigned_abs() > money::fine(1_000_000_000_000_000, 0) as u128 {
            return Err(format!("The quantity on line {} is too large", n + 1));
        }
        if (l.qty == 0 && d.vtype != VType::PhysicalStock) || (l.qty < 0 && !d.vtype.signed_lines()) {
            return Err(format!("Enter the quantity on line {}", n + 1));
        }
        if l.rate < 0 || !(0..=10_000).contains(&l.disc) || !(0..=10_000).contains(&l.tax) {
            return Err(format!("Check the price, discount and tax on line {}", n + 1));
        }
    }
    let godowns = db.simple(crate::db::Simple::Godown)?;
    if !godowns.iter().any(|g| g.0 == d.godown_id) {
        return Err("Select the material centre".into());
    }
    if d.vtype == VType::StockTransfer && (d.godown2_id == d.godown_id || !godowns.iter().any(|g| g.0 == d.godown2_id)) {
        return Err("Select a different material centre to transfer to".into());
    }
    if matches!(d.vtype, VType::Production | VType::Unassemble) && !(d.lines.iter().any(|l| l.qty > 0) && d.lines.iter().any(|l| l.qty < 0)) {
        return Err("Enter both the items generated and the items consumed".into());
    }
    if d.vtype == VType::PhysicalStock && (1..d.lines.len()).any(|n| d.lines[..n].iter().any(|l| l.item_id == d.lines[n].item_id)) {
        return Err("Enter each item only once in a physical stock voucher".into());
    }
    if d.vtype.has_party() {
        if !TAX_TYPES.contains(&d.stype.as_str()) {
            return Err(format!("Select the {} type", if d.vtype.is_sale() { "sale" } else { "purchase" }));
        }
        if known(d.party_id).is_none() {
            return Err("Select the party".into());
        }
        if crate::db::state_name(&d.place).is_empty() {
            return Err("Select the place of supply".into());
        }
        if d.stype.starts_with("Export") && known(d.party_id).is_some_and(|a| a.state != "96") {
            return Err("An Export type can be used only for a party whose state is Foreign Country".into());
        }
        let untaxed = tax_on_bill(&d.stype) && d.lines.iter().all(|l| l.tax == 0);
        if let Some(n) = d.lines.iter().position(|l| !untaxed && l.tax != tax_rate(&d.stype, l.tax)) {
            return Err(format!("The tax on line {} does not match {}", n + 1, d.stype));
        }
        let known_sundries = db.sundries()?;
        if d.sundries.iter().any(|s| s.1 == 0 || !known_sundries.iter().any(|k| k.id == s.0 && k.sign == s.1.signum())) {
            return Err("Every bill sundry needs a name and an amount".into());
        }
        if d.due_date.is_some_and(|x| x < d.date) {
            return Err("The due date is before the voucher date".into());
        }
        let t = totals(d, interstate(db, d)?);
        if t.items + t.before < 0 {
            return Err("The reduction before tax cannot be more than the value of the items".into());
        }
        if t.total < 0 {
            return Err("The voucher total cannot be negative".into());
        }
    }
    if let Some(st) = source_type(db, d.source_id)? {
        if !st.next().contains(&d.vtype) {
            return Err(format!("A {} cannot be made from a {}", d.vtype.title(), st.title()));
        }
        let (party, date): (i64, String) = db
            .conn
            .query_row("SELECT party_id,date FROM voucher WHERE id=?", [d.source_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(e2s)?;
        if party != d.party_id {
            return Err("The party must match the linked voucher".into());
        }
        if money::from_iso(&date) > d.date {
            return Err("The date is before the linked voucher".into());
        }
        let left = remaining(db, d.source_id, d.id)?;
        let mut want: BTreeMap<i64, i128> = BTreeMap::new();
        for l in &d.lines {
            *want.entry(l.item_id).or_default() += l.main();
        }
        if matches!(st, VType::SalesChallan | VType::PurchaseChallan) || d.vtype.is_return() {
            for (item, q) in want {
                let have = left.get(&item).copied().unwrap_or(0);
                if money::whole(q - have) > 0 {
                    let name = items.iter().find(|i| i.id == item).map_or("Item", |i| i.name.as_str());
                    return Err(format!("{name}: only {} is left on the linked voucher", money::qty(money::whole(have))));
                }
            }
        }
    }
    batch::check(db, d)?;
    serial::check(db, d, None)?;
    Ok(())
}

pub fn remaining(db: &Db, source: i64, except: i64) -> Res<BTreeMap<i64, i128>> {
    let mut m = BTreeMap::new();
    let mut s = db
        .conn
        .prepare(
            "SELECT item_id,sum(q),sum(x) FROM (SELECT item_id,qty AS q,qty_x AS x FROM voucher_item WHERE voucher_id=?1
             UNION ALL SELECT i.item_id,-i.qty,-i.qty_x FROM voucher_item i JOIN voucher v ON v.id=i.voucher_id WHERE v.source_id=?1 AND v.id<>?2)
             GROUP BY item_id",
        )
        .map_err(e2s)?;
    let rows = s.query_map([source, except], |r| Ok((r.get(0)?, money::fine(r.get(1)?, r.get(2)?)))).map_err(e2s)?;
    for r in rows {
        let (i, q): (i64, i128) = r.map_err(e2s)?;
        m.insert(i, q);
    }
    Ok(m)
}

fn split_sundries(db: &Db, d: &Draft) -> Res<(i64, Vec<(i64, i64)>)> {
    let goods = [db.sys_account("sales")?, db.sys_account("purchase")?];
    let heads = db.sundries()?;
    let (mut direct, mut other) = (0, vec![]);
    for (id, v) in &d.sundries {
        let account = heads.iter().find(|h| h.id == *id).ok_or("A bill sundry was not found")?.account_id;
        if goods.contains(&account) { direct += v } else { other.push((account, *v)) }
    }
    Ok((direct, other))
}

pub fn goods_values(db: &Db, d: &Draft, base: &[Amounts]) -> Res<Vec<i64>> {
    let direct = split_sundries(db, d)?.0;
    Ok(base.iter().zip(spread(direct, base)).map(|(a, x)| a.taxable + x).collect())
}

fn posting(db: &Db, d: &Draft, t: &Totals) -> Res<Vec<Entry>> {
    if d.vtype.kind() == Kind::Accounting {
        return Ok(d.entries.clone());
    }
    if d.vtype.kind() != Kind::Invoice {
        return Ok(vec![]);
    }
    let sale = d.vtype.is_sale();
    let sign = if matches!(d.vtype, VType::Sales | VType::PurchaseReturn) { 1 } else { -1 };
    let pre = if sale { "out" } else { "in" };
    let sum = |f: fn(&Amounts) -> i64| t.lines.iter().map(f).sum::<i64>();
    let mut out = vec![(d.party_id, sign * t.total)];
    let (direct, other) = split_sundries(db, d)?;
    out.push((db.sys_account(if sale { "sales" } else { "purchase" })?, -sign * (t.items + direct)));
    out.push((db.sys_account(&format!("{pre}_cgst"))?, -sign * sum(|a| a.cgst)));
    out.push((db.sys_account(&format!("{pre}_sgst"))?, -sign * sum(|a| a.sgst)));
    out.push((db.sys_account(&format!("{pre}_igst"))?, -sign * sum(|a| a.igst)));
    out.extend(other.into_iter().map(|(account, v)| (account, -sign * v)));
    let v: Vec<Entry> =
        out.into_iter().filter(|e| e.1 != 0).map(|(account_id, amount)| Entry { account_id, amount, note: String::new() }).collect();
    if v.iter().map(|e| e.amount).sum::<i64>() != 0 {
        return Err("Internal check failed: this voucher does not balance".into());
    }
    Ok(v)
}

fn check_bills(db: &Db, d: &Draft, posted: &[Entry], total: i64) -> Res<Vec<(i64, i64)>> {
    let mut used: BTreeMap<i64, i64> = BTreeMap::new();
    let mut take = |party: i64, side: i64, amt: i64| {
        let room: i64 = posted.iter().filter(|e| e.account_id == party && e.amount.signum() == side).map(|e| e.amount.abs()).sum();
        let u = used.entry(party * side).or_default();
        *u += amt;
        if *u > room { Err("Bill adjustments are more than the amount for this party".to_string()) } else { Ok(()) }
    };
    let mut bills = d.bills.clone();
    if d.vtype.is_return() && d.source_id > 0 {
        let bt = if d.vtype == VType::SalesReturn { VType::Sales } else { VType::Purchase };
        let open = pending_bills(db, d.party_id, bt, d.id, d.date)?;
        bills = open.iter().filter(|b| b.id == d.source_id).map(|b| (b.id, b.pending.min(total))).collect();
    }
    for (bill, amt) in &bills {
        if *amt <= 0 {
            return Err("A bill adjustment must be more than zero".into());
        }
        let info = bill_info(db, *bill)?;
        let open = pending_bills(db, info.party_id, if info.side > 0 { VType::Sales } else { VType::Purchase }, d.id, d.date)?;
        let b = open.iter().find(|b| b.id == *bill).ok_or_else(|| format!("{} has nothing pending on this date", info.number))?;
        if *amt > b.pending {
            return Err(format!("Bill {} has only {} pending", b.number, money::money(b.pending)));
        }
        take(info.party_id, -info.side, *amt)?;
    }
    if !d.new_refs.is_empty() {
        if d.vtype.kind() != Kind::Accounting {
            return Err("A new reference can only be made in an accounting voucher".into());
        }
        let parties = db.party_groups()?;
        let accounts = db.accounts()?;
        for r in &d.new_refs {
            if !accounts.iter().any(|a| a.id == r.party_id && parties.contains(&a.group_id)) {
                return Err("Only customers and suppliers can have a new reference".into());
            }
            take(r.party_id, r.side, r.amount)?;
        }
    }
    Ok(bills)
}

pub fn save(db: &mut Db, d: &Draft) -> Res<i64> {
    if d.cancelled {
        return Err(CANCELLED.into());
    }
    let d = &resolve(db, d)?;
    validate(db, d)?;
    tds::check(db, d)?;
    let (d, worth) = &costed(db, d)?;
    let inter = d.vtype.has_party() && interstate(db, d)?;
    let mut t = totals(d, inter);
    for (a, w) in t.lines.iter_mut().zip(worth) {
        if let Some(w) = w {
            t.taxable += w - a.taxable;
            t.total += w - a.taxable;
            a.taxable = *w;
        }
    }
    if d.vtype.kind() == Kind::Accounting {
        t.total = d.entries.iter().filter(|e| e.amount > 0).map(|e| e.amount).sum();
    }
    if t.lines.iter().map(|a| a.taxable).chain([t.total]).chain(d.lines.iter().map(|l| money::mul_div(l.qty, l.rate, 1000))).any(|v| v.unsigned_abs() >= money::TOO_LARGE as u64) {
        return Err("That number is too large. Check the quantity and price".into());
    }
    let posted = posting(db, d, &t)?;
    let bills = check_bills(db, d, &posted, t.total)?;
    crate::pdc::check(db, d)?;
    let from_challan = source_type(db, d.source_id)?.is_some_and(|x| matches!(x, VType::SalesChallan | VType::PurchaseChallan));
    let fy = money::fy_label(d.date);
    let typed = d.number.trim().to_string();
    let manual = db.numbering(d.vtype, d.series_id)?.kind == MANUAL;
    let mut old = String::new();
    let (mut seq, mut number) = next_number(&db.conn, d.vtype, d.date, d.series_id)?;
    if d.id > 0 {
        let (vt, oseq, ofy, onum, odate): (String, i64, String, String, String) = db
            .conn
            .query_row("SELECT vtype,seq,fy,number,date FROM voucher WHERE id=?", [d.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .map_err(|_| "This voucher was not found".to_string())?;
        if vt != d.vtype.code() {
            return Err("The voucher type cannot be changed after saving".into());
        }
        unfrozen(db, money::from_iso(&odate))?;
        let series: i64 = db.conn.query_row("SELECT coalesce(series_id,0) FROM voucher WHERE id=?", [d.id], |r| r.get(0)).map_err(e2s)?;
        if series != d.series_id {
            return Err("The series of a saved voucher cannot be changed".into());
        }
        if ofy != fy {
            return Err("This voucher belongs to another financial year. Make a new voucher instead".into());
        }
        old.clone_from(&onum);
        (seq, number) = (oseq, onum);
        let (adjusted, first): (i64, Option<String>) = db
            .conn
            .query_row(
                "SELECT coalesce(sum(b.amount),0),min(v.date) FROM bill_adj b JOIN voucher v ON v.id=b.voucher_id WHERE b.bill_id=?",
                [d.id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(e2s)?;
        let own: i64 = if matches!(d.vtype, VType::Sales | VType::Purchase) { bills.iter().map(|b| b.1).sum() } else { 0 };
        if adjusted + own > t.total {
            return Err(format!("{} is already settled against this bill, so its total cannot be lower", money::money(adjusted + own)));
        }
        if first.is_some_and(|f| money::from_iso(&f) < d.date) {
            return Err("A payment for this bill is dated before the new bill date".into());
        }
        let linked: i64 = db.conn.query_row("SELECT count(*) FROM voucher WHERE source_id=?", [d.id], |r| r.get(0)).map_err(e2s)?;
        if linked > 0 || adjusted > 0 {
            let old = load(db, d.id)?;
            let recosted = linked > 0 && d.vtype == VType::Purchase && (totals(&old, inter).lines != t.lines || old.sundries != d.sundries);
            if old.party_id != d.party_id || (linked > 0 && old.lines != d.lines) || recosted {
                return Err("Other vouchers use this one, so its party and items cannot be changed".into());
            }
        }
    }
    if manual || !typed.is_empty() {
        good_number(&typed)?;
        number = typed;
    }
    if manual {
        if d.id == 0 {
            seq = 0;
        }
        if d.id == 0 || number != old {
            if let Some((text, true)) = number_problem(db, d.vtype, d.series_id, &number, d.date, d.id)? {
                return Err(text.replace('\n', " "));
            }
        }
    } else if number != old && db.conn.query_row("SELECT EXISTS(SELECT 1 FROM voucher WHERE vtype=? AND number=? AND id<>?)", params![d.vtype.code(), number, d.id], |r| r.get(0)).map_err(e2s)? {
        return Err("This voucher number is already used".into());
    } else if d.id == 0 && number.len() > 16 {
        return Err(format!("The next number {number} has more than 16 characters. Shorten the series prefix or suffix"));
    }
    let main: i64 = db.conn.query_row("SELECT min(id) FROM godown", [], |r| r.get(0)).map_err(e2s)?;
    let godown = if d.godown_id > 0 { d.godown_id } else { main };
    let sign = stock_sign(d.vtype);
    let opt = |i: i64| (i > 0).then_some(i);
    let date_s = |x: Option<NaiveDate>| x.map(money::iso).unwrap_or_default();
    let before = if d.id > 0 { summary(&db.conn, d.id)? } else { String::new() };
    let mut touched: BTreeSet<i64> = d.lines.iter().map(|l| l.item_id).collect();
    if d.id > 0 {
        touched.extend(load(db, d.id)?.lines.iter().map(|l| l.item_id));
    }
    let cost = goods_values(db, d, &t.base)?;
    let db_batches = db.option("batch");
    let serials = serial::kept(db, d);
    let (clearing, lost, _) = crate::bank::carry(db, d.id, d.vtype, &posted, d.date)?;
    let tx = db.conn.transaction().map_err(e2s)?;
    let id = if d.id == 0 {
        tx.execute("INSERT INTO voucher(vtype,seq,fy,number,date,total) VALUES(?,?,?,?,?,0)", params![d.vtype.code(), seq, fy, number, money::iso(d.date)]).map_err(e2s)?;
        tx.last_insert_rowid()
    } else {
        clear_lines(&tx, d.id)?;
        d.id
    };
    tx.execute(
        "UPDATE voucher SET number=?2,date=?3,party_id=?4,place=?5,interstate=?6,stype=?7,godown_id=?8,godown2_id=?9,narration=?10,ref_no=?11,ref_date=?12,due_date=?13,total=?14,source_id=?15,series_id=?16,cancelled=0 WHERE id=?1",
        params![id, number, money::iso(d.date), opt(d.party_id), d.place, inter, d.stype, opt(godown), opt(d.godown2_id), d.narration.trim(), d.ref_no.trim(), date_s(d.ref_date), date_s(d.due_date), t.total, opt(d.source_id), opt(d.series_id)],
    ).map_err(e2s)?;
    for (n, l) in d.lines.iter().enumerate() {
        let a = t.lines[n];
        let main = l.main();
        let (q, x) = split(main);
        if batch::takes(d.vtype) {
            let list = d.batches.get(n).map_or(&[][..], Vec::as_slice);
            if db_batches || batch::total(list) <= l.qty {
                for (b, part) in list.iter().zip(batch::split(list, l.alt)) {
                    let (bq, bx) = split(part * sign as i128);
                    tx.execute("INSERT INTO batch(voucher_id,line,item_id,no,typed,qty,qty_x,mfg,exp,picked) VALUES(?,?,?,?,?,?,?,?,?,?)",
                        params![id, n as i64, l.item_id, b.no.trim(), b.qty, bq, bx, date_s(b.mfg), date_s(b.exp), b.picked]).map_err(e2s)?;
                }
            }
        }
        for no in &serials[n] {
            tx.execute("INSERT INTO serial(voucher_id,line,item_id,no,qty) VALUES(?,?,?,?,?)", params![id, n as i64, l.item_id, no, sign]).map_err(e2s)?;
        }
        let unit = l.alt.map_or((None, 0, 0, 0), |u| (Some(u.unit_id), l.qty, u.num, u.den));
        tx.execute("INSERT INTO voucher_item(voucher_id,line,item_id,qty,qty_x,unit_id,typed,num,den,rate,disc,taxable,tax,cgst,sgst,igst) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![id, n as i64, l.item_id, q, x, unit.0, unit.1, unit.2, unit.3, l.rate, l.disc, a.taxable, l.tax, a.cgst, a.sgst, a.igst]).map_err(e2s)?;
        let put = |g: i64, phys: i128, book: i128, cq: i128, cv: i64| {
            let ((p, px), (b, bx), (c, cx)) = (split(phys), split(book), split(cq));
            tx.execute("INSERT INTO stock(voucher_id,item_id,godown_id,physical,book,cost_qty,cost_value,physical_x,book_x,cost_x) VALUES(?,?,?,?,?,?,?,?,?,?)",
                params![id, l.item_id, g, p, b, c, cv, px, bx, cx]).map(|_| ()).map_err(e2s)
        };
        match d.vtype {
            VType::StockTransfer => {
                put(d.godown_id, -main, -main, 0, 0)?;
                put(d.godown2_id, main, main, 0, 0)?;
            }
            VType::PhysicalStock => put(godown, 0, 0, 0, 0)?,
            v if v.signed_lines() => {
                let c = if l.qty > 0 && (l.rate > 0 || a.taxable > 0) { (main, a.taxable) } else { (0, 0) };
                put(godown, main, main, c.0, c.1)?;
            }
            _ if sign != 0 => {
                let phys = if from_challan { 0 } else { sign as i128 * main };
                let book = if d.vtype.kind() == Kind::Invoice { sign as i128 * main } else { 0 };
                let c = match d.vtype {
                    VType::Purchase => (main, cost[n]),
                    VType::PurchaseReturn => (-main, -returned_cost(&tx, d.source_id, l)?.unwrap_or(cost[n])),
                    _ => (0, 0),
                };
                put(godown, phys, book, c.0, c.1)?;
            }
            _ => {}
        }
    }
    for (n, s) in d.sundries.iter().enumerate() {
        tx.execute("INSERT INTO sundry(voucher_id,line,sundry_id,amount,before_tax) VALUES(?,?,?,?,?)", params![id, n as i64, s.0, s.1, d.before_tax.get(&s.0) == Some(&true)]).map_err(e2s)?;
    }
    let mut ids = vec![];
    let now = if d.pdc.is_some() { &[][..] } else { &posted[..] };
    for (n, e) in now.iter().enumerate() {
        tx.execute("INSERT INTO entry(voucher_id,line,account_id,amount,note) VALUES(?,?,?,?,?)", params![id, n as i64, e.account_id, e.amount, e.note.trim()]).map_err(e2s)?;
        ids.push(tx.last_insert_rowid());
    }
    if d.pdc.is_none() {
        crate::bank::store(&tx, &ids, &clearing)?;
    }
    tds::store(&tx, id, d)?;
    if let Some(t) = d.transport.as_ref().filter(|t| !t.is_blank()) {
        tx.execute("INSERT INTO transport VALUES(?,?,?,?,?,?,?)", params![id, Some(t.transporter_id).filter(|i| *i > 0), t.grno.trim(), t.grdate.map_or(String::new(), money::iso), t.vehicle.trim(), t.station.trim(), t.pin.trim()]).map_err(e2s)?;
    }
    let refs: Vec<BillRef> = d.new_refs.iter().map(|r| BillRef { date: d.date, ..r.clone() }).collect();
    if let Some(on) = d.pdc {
        crate::pdc::hold(&tx, id, d, on, &posted, &bills)?;
    } else {
        save_refs(&tx, Some(id), 0, &refs)?;
    }
    for (bill, amt) in bills.iter().filter(|_| d.pdc.is_none()) {
        let (sql, bill) = if *bill > REF { ("INSERT INTO ref_adj VALUES(?,?,?)", bill - REF) } else { ("INSERT INTO bill_adj VALUES(?,?,?)", *bill) };
        tx.execute(sql, params![id, bill, amt]).map_err(|_| "A bill is listed twice".to_string())?;
    }
    recount(&tx, &touched)?;
    let after = summary(&tx, id)?;
    let mut detail = if before.is_empty() { after } else { format!("{before} => {after}") };
    detail += &unclear_note(&lost);
    audit(&tx, if d.id == 0 { "Add" } else { "Modify" }, d.vtype.title(), &detail)?;
    tx.commit().map_err(e2s)?;
    Ok(id)
}

fn unclear_note(lost: &[(i64, i64, String)]) -> String {
    lost.iter().map(|x| format!(" | bank clearing {} of {} removed", money::show_date(money::from_iso(&x.2)), money::drcr(x.1))).collect()
}

fn summary(conn: &Connection, id: i64) -> Res<String> {
    conn.query_row(
        "SELECT v.number,v.date,coalesce(a.name,''),v.total FROM voucher v LEFT JOIN account a ON a.id=v.party_id WHERE v.id=?",
        [id],
        |r| Ok(format!("{} | {} | {} | {}", r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, money::money(r.get(3)?))),
    )
    .map_err(e2s)
}

pub fn load(db: &Db, id: i64) -> Res<Draft> {
    let opt_date = |s: String| (!s.is_empty()).then(|| money::from_iso(&s));
    let (code, mut d) = db
        .conn
        .query_row(
            "SELECT vtype,number,date,coalesce(party_id,0),place,stype,coalesce(godown_id,0),coalesce(godown2_id,0),narration,ref_no,ref_date,due_date,coalesce(source_id,0),coalesce(series_id,0),cancelled FROM voucher WHERE id=?",
            [id],
            |r| {
                let mut d = Draft::new(VType::Sales, money::from_iso(&r.get::<_, String>(2)?));
                d.id = id;
                d.number = r.get(1)?;
                d.party_id = r.get(3)?;
                d.place = r.get(4)?;
                d.stype = r.get(5)?;
                d.godown_id = r.get(6)?;
                d.godown2_id = r.get(7)?;
                d.narration = r.get(8)?;
                d.ref_no = r.get(9)?;
                d.ref_date = opt_date(r.get(10)?);
                d.due_date = opt_date(r.get(11)?);
                d.source_id = r.get(12)?;
                d.series_id = r.get(13)?;
                d.cancelled = r.get::<_, i64>(14)? == 1;
                Ok((r.get::<_, String>(0)?, d))
            },
        )
        .map_err(|_| "This voucher was not found".to_string())?;
    d.vtype = VType::from_code(&code)?;
    let mut s = db.conn.prepare("SELECT item_id,CASE WHEN unit_id IS NULL THEN qty ELSE typed END,rate,disc,tax,unit_id,num,den FROM voucher_item WHERE voucher_id=? ORDER BY line").map_err(e2s)?;
    d.lines = s
        .query_map([id], |r| {
            let alt = match r.get::<_, Option<i64>>(5)? {
                Some(unit_id) => Some(Alt { unit_id, num: r.get(6)?, den: r.get(7)? }),
                None => None,
            };
            Ok(Line { item_id: r.get(0)?, qty: r.get(1)?, rate: r.get(2)?, disc: r.get(3)?, tax: r.get(4)?, alt })
        })
        .map_err(e2s)?
        .collect::<Result<_, _>>()
        .map_err(e2s)?;
    let mut s = db.conn.prepare("SELECT line,no,typed,mfg,exp,picked FROM batch WHERE voucher_id=? ORDER BY line,rowid").map_err(e2s)?;
    let lots: Vec<(usize, Batch)> = s
        .query_map([id], |r| Ok((r.get::<_, i64>(0)? as usize, Batch { no: r.get(1)?, qty: r.get(2)?, mfg: batch::date(r.get(3)?), exp: batch::date(r.get(4)?), picked: r.get(5)? })))
        .map_err(e2s)?
        .collect::<Result<_, _>>()
        .map_err(e2s)?;
    if !lots.is_empty() {
        d.batches = vec![vec![]; d.lines.len()];
        for (n, b) in lots {
            d.batches.get_mut(n).ok_or("A batch entry has no item line")?.push(b);
        }
    }
    let mut s = db.conn.prepare("SELECT line,no FROM serial WHERE voucher_id=? ORDER BY line,rowid").map_err(e2s)?;
    let numbers: Vec<(usize, String)> = s.query_map([id], |r| Ok((r.get::<_, i64>(0)? as usize, r.get(1)?))).map_err(e2s)?.collect::<Result<_, _>>().map_err(e2s)?;
    if !numbers.is_empty() {
        d.serials = vec![vec![]; d.lines.len()];
        for (n, no) in numbers {
            d.serials.get_mut(n).ok_or("A serial number entry has no item line")?.push(no);
        }
    }
    let pairs = |sql: &str| -> Res<Vec<(i64, i64)>> {
        let mut s = db.conn.prepare(sql).map_err(e2s)?;
        let r = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e2s)?;
        r.collect::<Result<_, _>>().map_err(e2s)
    };
    d.sundries = pairs("SELECT sundry_id,amount FROM sundry WHERE voucher_id=? ORDER BY line")?;
    d.before_tax = pairs("SELECT sundry_id,before_tax FROM sundry WHERE voucher_id=?")?.into_iter().map(|x| (x.0, x.1 == 1)).collect();
    d.bills = pairs(&format!("SELECT bill_id AS b,amount FROM bill_adj WHERE voucher_id=?1 UNION ALL SELECT ref_id+{REF},amount FROM ref_adj WHERE voucher_id=?1 ORDER BY b"))?;
    d.new_refs = load_refs(&db.conn, Some(id), 0)?;
    let mut s = db.conn.prepare("SELECT account_id,amount,note FROM entry WHERE voucher_id=? ORDER BY line").map_err(e2s)?;
    let entries: Vec<Entry> = s
        .query_map([id], |r| Ok(Entry { account_id: r.get(0)?, amount: r.get(1)?, note: r.get(2)? }))
        .map_err(e2s)?
        .collect::<Result<_, _>>()
        .map_err(e2s)?;
    if d.vtype.kind() == Kind::Accounting {
        d.entries = entries;
    }
    (d.tds, d.deposit) = tds::load(db, id)?;
    if db.conn.query_row("SELECT cancelled=?2 FROM voucher WHERE id=?1", [id, crate::pdc::WAITING], |r| r.get(0)).map_err(e2s)? {
        crate::pdc::read(db, &mut d)?;
    }
    let mut s = db.conn.prepare("SELECT coalesce(transporter_id,0),grno,grdate,vehicle,station,pin FROM transport WHERE voucher_id=?").map_err(e2s)?;
    d.transport = s
        .query_map([id], |r| Ok(Transport { transporter_id: r.get(0)?, grno: r.get(1)?, grdate: opt_date(r.get(2)?), vehicle: r.get(3)?, station: r.get(4)?, pin: r.get(5)? }))
        .map_err(e2s)?
        .next()
        .transpose()
        .map_err(e2s)?;
    Ok(d)
}

pub const CANCELLED: &str = "This voucher is cancelled. Press Alt + X to activate it first";

fn clear_lines(tx: &Connection, id: i64) -> Res<()> {
    for q in ["voucher_item", "sundry", "entry", "stock", "bill_adj", "ref_adj", "batch", "serial", "tds_ref", "tds_deposit", "transport", "pdc", "pdc_entry", "pdc_bill", "pdc_ref"] {
        tx.execute(&format!("DELETE FROM {q} WHERE voucher_id=?"), [id]).map_err(e2s)?;
    }
    Ok(())
}

pub fn free(db: &Db, id: i64) -> Res<Draft> {
    let d = load(db, id)?;
    unfrozen(db, d.date)?;
    let used: i64 = db
        .conn
        .query_row("SELECT (SELECT count(*) FROM voucher WHERE source_id=?1)+(SELECT count(*) FROM bill_adj WHERE bill_id=?1)+(SELECT count(*) FROM ref_adj a JOIN bill_ref r ON r.id=a.ref_id WHERE r.voucher_id=?1)", [id], |r| r.get(0))
        .map_err(e2s)?;
    if used > 0 {
        return Err("Other vouchers use this one. Delete or change them first".into());
    }
    Ok(d)
}

pub fn cancel(db: &mut Db, id: i64, why: &str) -> Res<()> {
    let d = free(db, id)?;
    serial::check_removal(db, id)?;
    tds::unlocked(db, id)?;
    let reason = if why.trim().is_empty() { String::new() } else { format!(" | {}", why.trim()) };
    let s = summary(&db.conn, id)? + &reason + &unclear_note(&crate::bank::cleared(&db.conn, id)?);
    let tx = db.conn.transaction().map_err(e2s)?;
    clear_lines(&tx, id)?;
    save_refs(&tx, Some(id), 0, &[])?;
    tx.execute("UPDATE voucher SET cancelled=1,total=0,source_id=NULL,due_date='',narration=? WHERE id=?", params![why.trim(), id]).map_err(e2s)?;
    recount(&tx, &d.lines.iter().map(|l| l.item_id).collect())?;
    audit(&tx, "Cancel", d.vtype.title(), &s)?;
    tx.commit().map_err(e2s)
}

pub fn delete(db: &mut Db, id: i64) -> Res<()> {
    let d = free(db, id)?;
    serial::check_removal(db, id)?;
    tds::unlocked(db, id)?;
    let s = summary(&db.conn, id)? + &unclear_note(&crate::bank::cleared(&db.conn, id)?);
    let tx = db.conn.transaction().map_err(e2s)?;
    tx.execute("DELETE FROM voucher WHERE id=?", [id]).map_err(e2s)?;
    recount(&tx, &d.lines.iter().map(|l| l.item_id).collect())?;
    audit(&tx, "Delete", d.vtype.title(), &s)?;
    tx.commit().map_err(e2s)
}

pub fn convert(db: &Db, id: i64, to: VType, date: NaiveDate) -> Res<Draft> {
    let src = load(db, id)?;
    if !src.vtype.next().contains(&to) {
        return Err(format!("A {} cannot be made from a {}", to.title(), src.vtype.title()));
    }
    let mut left = remaining(db, id, 0)?;
    let inter = interstate(db, &src)?;
    let whole = totals(&src, inter).items;
    let mut d = Draft { id: 0, vtype: to, number: String::new(), date: date.max(src.date), source_id: id, series_id: 0, due_date: None, ref_no: String::new(), ref_date: None, bills: vec![], new_refs: vec![], cancelled: false, tds: vec![], deposit: None, transport: None, pdc: None, ..src };
    let items = db.items()?;
    let used: std::collections::HashSet<i64> = left.iter().filter(|x| *x.1 < d.lines.iter().filter(|l| l.item_id == *x.0).map(Line::main).sum()).map(|x| *x.0).collect();
    d.batches.resize(d.lines.len(), vec![]);
    d.serials.resize(d.lines.len(), vec![]);
    let returned = serial::returned(db, id)?;
    for (l, list) in d.lines.iter().zip(&mut d.serials) {
        serial::suggest(db, to, l.item_id, list, &returned)?;
    }
    for (l, lots) in d.lines.iter_mut().zip(&mut d.batches) {
        let have = left.entry(l.item_id).or_default();
        if l.main() > (*have).max(0) {
            refit(l, (*have).max(0), items.iter().find(|i| i.id == l.item_id));
        }
        *have -= l.main();
        if used.contains(&l.item_id) || batch::total(lots) != l.qty {
            lots.clear();
        }
        lots.iter_mut().for_each(|b| b.picked = true);
    }
    let kept: Vec<bool> = d.lines.iter().map(|l| l.qty > 0).collect();
    let mut keep = kept.iter();
    d.batches.retain(|_| keep.next() == Some(&true));
    let mut keep = kept.iter();
    d.serials.retain(|_| keep.next() == Some(&true));
    d.lines.retain(|l| l.qty > 0);
    if d.lines.is_empty() {
        return Err("Everything on this voucher has already been used".into());
    }
    let part = totals(&d, inter).items;
    if whole > 0 && part != whole {
        let pre: Vec<i64> = d.sundries.iter().map(|s| s.0).filter(|s| d.pre_tax(*s)).collect();
        for s in d.sundries.iter_mut().filter(|s| pre.contains(&s.0)) {
            s.1 = s.1.signum() * money::mul_div(s.1.abs(), part, whole);
        }
        d.sundries.retain(|s| s.1 != 0);
    }
    Ok(d)
}

fn refit(l: &mut Line, left: i128, item: Option<&Item>) {
    let fits = |alt: Option<Alt>| {
        let q = in_unit(left, alt);
        ((in_main(q, alt) - left).abs() <= 1_000).then_some(q)
    };
    let other = match l.alt {
        Some(_) => Some(None),
        None => item.and_then(|i| i.alt.as_ref().and_then(|a| i.conversion(a.unit_id))).map(Some),
    };
    if let Some(q) = fits(l.alt) {
        l.qty = q;
    } else if let Some((alt, q)) = other.and_then(|alt| fits(alt).map(|q| (alt, q))) {
        let size = |a: Option<Alt>| a.map_or((1, 1), |a| (a.num, a.den));
        let (was, now) = (size(l.alt), size(alt));
        l.rate = money::ratio(l.rate as i128, now.0 as i128 * was.1 as i128, now.1 as i128 * was.0 as i128) as i64;
        (l.alt, l.qty) = (alt, q);
    } else {
        l.qty = in_unit(left, l.alt);
    }
}

pub fn neighbour(db: &Db, t: VType, id: i64, forward: bool) -> Res<Option<i64>> {
    let q = match (id, forward) {
        (0, true) => return Ok(None),
        (0, false) => "SELECT id FROM voucher WHERE vtype=?1 AND id>?2 ORDER BY id DESC LIMIT 1",
        (_, true) => "SELECT id FROM voucher WHERE vtype=?1 AND id>?2 ORDER BY id LIMIT 1",
        (_, false) => "SELECT id FROM voucher WHERE vtype=?1 AND id<?2 ORDER BY id DESC LIMIT 1",
    };
    db.conn.query_row(q, params![t.code(), id], |r| r.get(0)).optional().map_err(e2s)
}
