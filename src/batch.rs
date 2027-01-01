use crate::db::{Db, Item, Simple};
use crate::profit::NameAs;
use crate::reports::{Filter, Link, Report, Table};
use crate::voucher::{self, Alt, Draft, Kind, VType};
use crate::{e2s, money, Res};
use chrono::{Duration, NaiveDate};
use rusqlite::params;

pub const ALLOW: &str = "Allow";
pub const WARN: &str = "Allow with Warning";
pub const REFUSE: &str = "Don't Allow";
pub const LEVELS: [&str; 3] = [ALLOW, WARN, REFUSE];

pub const SETTINGS: [(&str, &str, &str); 10] = [
    ("batch_mfg", "Mfg. Date Input", "Full Date"),
    ("batch_exp", "Expiry Date Input", "Full Date"),
    ("batch_expired", "Allow Issue of Expired Batches", WARN),
    ("batch_warn_days", "Warning Days before Expiry", "0"),
    ("batch_negative", "Allow Negative Stock", WARN),
    ("batch_duplicate", "Allow Duplicate Batches", WARN),
    ("batch_full", "Enforce Full Qty allocation to Batches", "Y"),
    ("batch_zero", "Show Zero Stock Batches in Append List", "N"),
    ("batch_till", "Show Pending Batches Till Voucher Date", "N"),
    ("batch_hide_expired", "Do not show Expired Batches for adjustment", "N"),
];

pub fn setting(db: &Db, key: &str) -> String {
    let v = db.setting(key);
    if v.is_empty() { SETTINGS.iter().find(|s| s.0 == key).map_or("", |s| s.2).into() } else { v }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batch {
    pub no: String,
    pub qty: i64,
    pub mfg: Option<NaiveDate>,
    pub exp: Option<NaiveDate>,
    pub picked: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stock {
    pub no: String,
    pub mfg: Option<NaiveDate>,
    pub exp: Option<NaiveDate>,
    pub fine: i128,
    pub received: bool,
}

pub fn takes(v: VType) -> bool {
    matches!(v, VType::Sales | VType::Purchase | VType::SalesReturn | VType::PurchaseReturn)
}

pub fn inward(v: VType) -> bool {
    matches!(v, VType::Purchase | VType::SalesReturn)
}

pub fn wanted(db: &Db, v: VType, item: &Item) -> bool {
    takes(v) && item.batch() && db.option("batch")
}

pub(crate) fn date(t: Option<String>) -> Option<NaiveDate> {
    t.filter(|t| !t.is_empty()).map(|t| money::from_iso(&t))
}

pub fn stock(db: &Db, item: i64, except: i64, upto: NaiveDate) -> Res<Vec<Stock>> {
    let upto = if upto == NaiveDate::MAX { "9999-12-31".into() } else { money::iso(upto) };
    let mut s = db
        .conn
        .prepare("SELECT b.no,b.qty,b.qty_x,b.mfg,b.exp FROM batch b JOIN voucher v ON v.id=b.voucher_id WHERE b.item_id=?1 AND b.voucher_id<>?2 AND v.date<=?3 ORDER BY b.qty<0,b.picked,v.date,v.id,b.rowid")
        .map_err(e2s)?;
    let rows = s
        .query_map(params![item, except, upto], |r| {
            let fine = money::fine(r.get(1)?, r.get(2)?);
            Ok(Stock { no: r.get(0)?, fine, mfg: date(r.get(3)?), exp: date(r.get(4)?), received: fine > 0 })
        })
        .map_err(e2s)?;
    let mut out: Vec<Stock> = vec![];
    for row in rows {
        let row = row.map_err(e2s)?;
        match out.iter_mut().find(|x| same(&x.no, &row.no)) {
            Some(x) => (x.fine, x.received) = (x.fine + row.fine, x.received || row.received),
            None => out.push(row),
        }
    }
    out.sort_by_key(|x| x.no.to_lowercase());
    Ok(out)
}

pub fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

pub fn total(list: &[Batch]) -> i64 {
    list.iter().map(|b| b.qty).sum()
}

pub fn split(list: &[Batch], alt: Option<Alt>) -> Vec<i128> {
    let (mut seen, mut done) = (0, 0);
    list.iter()
        .map(|b| {
            seen += b.qty;
            let upto = voucher::in_main(seen, alt);
            let part = upto - done;
            done = upto;
            part
        })
        .collect()
}

fn judge(level: &str, text: String, warn: &mut Vec<String>) -> Res<()> {
    match level {
        REFUSE => Err(text),
        WARN => {
            warn.push(text);
            Ok(())
        }
        _ => Ok(()),
    }
}

pub fn check_line(db: &Db, d: &Draft, n: usize, item: &Item) -> Res<Vec<String>> {
    let line = &d.lines[n];
    let list = d.batches.get(n).map_or(&[][..], Vec::as_slice);
    let sum = total(list);
    if sum > line.qty || sum < line.qty && setting(db, "batch_full") == "Y" {
        let unit = db.simple(Simple::Unit)?.into_iter().find(|u| u.0 == line.alt.map_or(item.unit_id, |a| a.unit_id)).map_or(String::new(), |u| u.1);
        return Err(format!("{}: the batches on line {} must add up to {} {unit}, not {}", item.name, n + 1, money::qty(line.qty), money::qty(sum)));
    }
    let mut warn = vec![];
    let held = stock(db, item.id, d.id, NaiveDate::MAX)?;
    let days = Duration::days(setting(db, "batch_warn_days").parse().unwrap_or(0).clamp(0, 36_500));
    let parts = split(list, line.alt);
    for (row, (b, part)) in list.iter().zip(&parts).enumerate() {
        if b.no.trim().is_empty() || b.qty <= 0 {
            return Err(format!("Enter the Batch No. and quantity at S.No - {}", row + 1));
        }
        if b.mfg.is_some_and(|m| m > d.date) {
            return Err(format!("Mfr. Date can not be greater than voucher date at S.No - {}", row + 1));
        }
        let old = held.iter().find(|x| same(&x.no, &b.no));
        let before: i128 = d.lines.iter().enumerate().take(n + 1).filter(|(_, l)| l.item_id == item.id).flat_map(|(k, l)| {
            let list = d.batches.get(k).map_or(&[][..], Vec::as_slice);
            let upto = if k == n { row } else { list.len() };
            list.iter().zip(split(list, l.alt)).take(upto).filter(|x| same(&x.0.no, &b.no)).map(|x| x.1)
        }).sum();
        if inward(d.vtype) {
            if !b.picked && (old.is_some_and(|x| x.received) || before > 0) {
                judge(&setting(db, "batch_duplicate"), format!("Batch {} of {} already exists.", b.no, item.name), &mut warn)?;
            }
            continue;
        }
        if let Some(exp) = old.and_then(|x| x.exp).or(b.exp) {
            let on = money::show_date(exp);
            if exp < d.date {
                judge(&setting(db, "batch_expired"), format!("Batch {} has expired (Exp. Date {on}).", b.no), &mut warn)?;
            } else if exp - days < d.date {
                judge(&setting(db, "batch_expired"), format!("Batch {} expires on {on}.", b.no), &mut warn)?;
            }
        }
        if old.map_or(0, |x| x.fine) - before - part < 0 {
            judge(&setting(db, "batch_negative"), format!("The stock of batch {} of {} is going negative.", b.no, item.name), &mut warn)?;
        }
    }
    Ok(warn)
}

pub fn check(db: &Db, d: &Draft) -> Res<Vec<String>> {
    let mut warn = vec![];
    if d.vtype.kind() != Kind::Invoice || !takes(d.vtype) || !db.option("batch") {
        return Ok(warn);
    }
    let items = db.items()?;
    for (n, l) in d.lines.iter().enumerate() {
        if let Some(i) = items.iter().find(|i| i.id == l.item_id && i.batch()) {
            warn.extend(check_line(db, d, n, i)?);
        }
    }
    Ok(warn)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub who: Who,
    pub detail: bool,
    pub drill: bool,
    pub range: bool,
    pub full: bool,
    pub values: bool,
    pub all: bool,
    pub name: NameAs,
    pub on: Option<NaiveDate>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Who {
    #[default]
    All,
    Item,
    Group,
}

struct Lot {
    item: i64,
    no: String,
    party: String,
    mfg: Option<NaiveDate>,
    exp: Option<NaiveDate>,
    vtype: VType,
    dated: NaiveDate,
    id: i64,
    entries: Vec<Move>,
}

struct Move {
    party: String,
    vtype: VType,
    dated: NaiveDate,
    id: i64,
    fine: i128,
}

impl Lot {
    fn moved(&self, into: bool) -> i128 {
        self.entries.iter().filter(|e| (e.fine > 0) == into).map(|e| e.fine.abs()).sum()
    }
    fn pending(&self) -> i128 {
        self.entries.iter().map(|e| e.fine).sum()
    }
}

fn lots(db: &Db, upto: NaiveDate) -> Res<Vec<Lot>> {
    let mut s = db
        .conn
        .prepare("SELECT b.item_id,b.no,b.mfg,b.exp,coalesce(a.name,''),v.vtype,v.date,v.id,b.qty,b.qty_x FROM batch b JOIN voucher v ON v.id=b.voucher_id LEFT JOIN account a ON a.id=v.party_id WHERE v.date<=? ORDER BY b.qty<0,b.picked,v.date,v.id,b.rowid")
        .map_err(e2s)?;
    let rows = s
        .query_map([money::iso(upto)], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, date(r.get(2)?), date(r.get(3)?), r.get::<_, String>(4)?, r.get::<_, String>(5)?, r.get::<_, String>(6)?, r.get::<_, i64>(7)?, money::fine(r.get(8)?, r.get(9)?)))
        })
        .map_err(e2s)?;
    let mut out: Vec<Lot> = vec![];
    for row in rows {
        let (item, no, mfg, exp, party, code, on, id, fine) = row.map_err(e2s)?;
        let (vtype, dated) = (VType::from_code(&code)?, money::from_iso(&on));
        let entry = Move { party: party.clone(), vtype, dated, id, fine };
        match out.iter_mut().find(|x| x.item == item && same(&x.no, &no)) {
            Some(x) => x.entries.push(entry),
            None => out.push(Lot { item, no, party, mfg, exp, vtype, dated, id, entries: vec![entry] }),
        }
    }
    for x in &mut out {
        x.entries.sort_by_key(|e| (e.dated, e.id));
    }
    out.sort_by_key(|x| (x.item, x.exp, x.no.to_lowercase()));
    Ok(out)
}

pub fn run(db: &Db, report: Report, f: &Filter) -> Res<Table> {
    let o = &f.analysis.batch;
    let expiring = report == Report::BatchExpiring;
    let upto = if expiring { f.to } else { o.on.unwrap_or(f.to) };
    let items = db.items()?;
    let units = db.simple(Simple::Unit)?;
    let names = crate::profit::names(db, "item", o.name)?;
    let name = |i: &Item| names.get(&i.id).cloned().unwrap_or_else(|| i.name.clone());
    let unit = |i: &Item| units.iter().find(|u| u.0 == i.unit_id).map_or(String::new(), |u| u.1.clone());
    let wanted = |i: &Item| match if o.drill { Who::Item } else { o.who } {
        Who::All => true,
        Who::Item => i.id == f.item,
        Who::Group => i.group_id == f.item,
    };
    let mut held = lots(db, if expiring { NaiveDate::from_ymd_opt(9999, 12, 31).unwrap_or(f.to) } else { upto })?;
    held.retain(|x| {
        if expiring {
            x.pending() > 0 && x.exp.is_some_and(|e| e <= f.to && (!o.range || e >= f.from))
        } else {
            x.dated <= f.to && (x.pending() != 0 || o.all && x.dated >= f.from)
        }
    });
    let mut chosen: Vec<&Item> = items.iter().filter(|i| wanted(i) && held.iter().any(|x| x.item == i.id)).collect();
    chosen.sort_by_key(|i| name(i).to_lowercase());
    let averages = |i: &Item, fine: i128| -> Res<i64> { Ok(crate::valuation::on(&db.conn, i.id, upto, 0)?.average.cost(fine)) };
    let qty = |fine: i128| money::qty(money::whole(fine));
    let (on_date, to) = (money::show_date(upto), money::show_date(f.to));
    let period = match expiring {
        true if o.range => format!("Batches expiring from {} to {to}", money::show_date(f.from)),
        true => format!("Expired batches till Date : {to}"),
        false => {
            let item = items.iter().find(|i| o.drill && i.id == f.item).map_or(String::new(), |i| format!("Item : {}    ", name(i)));
            format!("{item}From {} to {to}    Batches Status as on : {on_date}", money::show_date(f.from))
        }
    };
    let pending = if expiring { "ExpiredQty." } else { "Pending Qty." };
    let single = !expiring && o.drill;
    let mut columns: Vec<(&'static str, bool)> = match (expiring, single) {
        (false, true) => vec![("Party Name", false), ("Batch No.", false), ("Mfg. Date", false), ("Expiry Date", false), ("Type", false), ("Dated", false), ("Total In", true), ("Total Out", true), ("Pending", true)],
        (true, _) if o.detail => vec![("Item Name", false), ("Unit", false), ("Party Name", false), ("Batch No.", false), ("Mfg. Date", false), ("Expiry Date", false), ("Type", false), ("Dated", false), ("Total Qty. In", true), ("Total Qty. Out", true), (pending, true)],
        (true, _) => vec![("Item Name", false), ("Unit", false), (pending, true)],
        (false, false) => vec![("Item Details", false), (pending, true), ("Unit", false)],
    };
    if o.values {
        columns.push(("Value (Rs.)", true));
    }
    let mut t = Table::new(if single { "Batch-wise Details of Item" } else { report.title() }, &columns);
    let (mut all_in, mut all_out, mut all_left, mut all_value) = (0, 0, 0, 0);
    let mut mixed = None;
    let day = |d: Option<NaiveDate>| d.map_or(String::new(), money::show_date);
    for i in chosen {
        let mine: Vec<&Lot> = held.iter().filter(|x| x.item == i.id).collect();
        mixed = match mixed {
            None => Some(Some(unit(i))),
            Some(u) => Some(u.filter(|u| *u == unit(i))),
        };
        if if expiring { !o.detail } else { !o.drill } {
            let left: i128 = mine.iter().map(|x| x.pending()).sum();
            let value = averages(i, left)?;
            all_left += left;
            all_value += value;
            let mut cells = if expiring { vec![name(i), unit(i), qty(left)] } else { vec![name(i), qty(left), unit(i)] };
            if o.values {
                cells.push(money::money(value));
            }
            t.add(if o.detail && !expiring { Link::Batches(i.id) } else { Link::None }, cells);
            continue;
        }
        for x in mine {
            let (into, out, left) = (x.moved(true), x.moved(false), x.pending());
            let value = averages(i, left)?;
            (all_in, all_out, all_left, all_value) = (all_in + into, all_out + out, all_left + left, all_value + value);
            let mut cells = vec![x.party.clone(), x.no.clone(), day(x.mfg), day(x.exp), x.vtype.title().into(), money::show_date(x.dated), qty(into), qty(out), qty(left)];
            if expiring {
                cells.splice(0..0, [name(i), unit(i)]);
            }
            if o.values {
                cells.push(money::money(value));
            }
            t.add(Link::Voucher(x.id), cells);
            for e in x.entries.iter().filter(|_| expiring && o.full) {
                let mut cells = vec![String::new(); columns.len()];
                (cells[2], cells[6], cells[7]) = (e.party.clone(), e.vtype.title().into(), money::show_date(e.dated));
                cells[if e.fine > 0 { 8 } else { 9 }] = qty(e.fine.abs());
                t.add(Link::Voucher(e.id), cells);
            }
        }
    }
    let shared = mixed.flatten();
    let sum = |fine: i128| if shared.is_some() { qty(fine) } else { String::new() };
    let mut total = vec![String::new(); columns.len()];
    total[0] = "Total".into();
    for (n, c) in columns.iter().enumerate() {
        total[n] = match c.0 {
            "Total In" | "Total Qty. In" => sum(all_in),
            "Total Out" | "Total Qty. Out" => sum(all_out),
            "Pending" | "Pending Qty." | "ExpiredQty." => sum(all_left),
            "Value (Rs.)" => money::money(all_value),
            _ => std::mem::take(&mut total[n]),
        };
    }
    t.total(total);
    t.period = period;
    Ok(t)
}
