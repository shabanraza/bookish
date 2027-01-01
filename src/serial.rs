use crate::batch::{LEVELS, REFUSE, WARN};
use crate::db::{Db, Item, Simple};
use crate::reports::{Filter, Link, Report, Table};
use crate::voucher::{Draft, Kind, VType};
use crate::{batch, e2s, money, Res};
use chrono::NaiveDate;
use rusqlite::params;
use std::collections::{BTreeMap, BTreeSet};

pub const SETTINGS: [(&str, &str, &str); 11] = [
    ("serial_alt_unit", "Maintain Alt. Unit detail", "N"),
    ("serial_warranty", "Warranty", "N"),
    ("serial_desc", "Description", "N"),
    ("serial_install", "Installation details", "N"),
    ("serial_price", "Sales Price", "N"),
    ("serial_mrp", "MRP", "N"),
    ("serial_image", "Serial No. Image", "N"),
    ("serial_full", "Enforce Full Qty Allocation in Serial Number", "Y"),
    ("serial_negative", "Sr.No. Adjustment W/O Sr. No. Stock", REFUSE),
    ("serial_mode", "Item - Serial No. Adjustment Mode", "Discrete"),
    ("serial_carry", "Carry Negative Serial Numbers to Next Financial Year", "N"),
];
pub const BUILT: [&str; 2] = ["serial_full", "serial_negative"];
pub const SHORT: &str = "Adjusted Serial No. is less than available quantity.";

pub fn setting(db: &Db, key: &str) -> String {
    let v = db.setting(key);
    if v.is_empty() || !BUILT.contains(&key) || key == "serial_negative" && !LEVELS.contains(&v.as_str()) {
        SETTINGS.iter().find(|s| s.0 == key).map_or("", |s| s.2).into()
    } else {
        v
    }
}

pub fn wanted(db: &Db, v: VType, item: &Item) -> bool {
    batch::takes(v) && item.serial() && db.option("serial")
}

pub fn units(main: i128) -> Option<i64> {
    let q = money::whole(main);
    (q % 1000 == 0).then_some(q / 1000)
}

pub fn same(a: &str, b: &str) -> bool {
    batch::same(a, b)
}

fn key(item: i64, no: &str) -> (i64, String) {
    (item, no.trim().to_ascii_lowercase())
}

pub fn kept(db: &Db, d: &Draft) -> Vec<Vec<String>> {
    let on = db.option("serial");
    d.lines
        .iter()
        .enumerate()
        .map(|(n, l)| {
            let list = d.serials.get(n).map_or(&[][..], Vec::as_slice);
            let keep = batch::takes(d.vtype) && (on || units(l.main()).is_some_and(|q| list.len() as i64 <= q));
            if keep { list.iter().map(|x| x.trim().to_string()).collect() } else { vec![] }
        })
        .collect()
}

#[derive(Clone)]
struct Event {
    voucher: i64,
    date: NaiveDate,
    qty: i64,
    vtype: VType,
    number: String,
}

fn events(db: &Db, item: i64, no: &str) -> Res<Vec<Event>> {
    let mut s = db
        .conn
        .prepare_cached("SELECT v.id,v.date,s.qty,v.vtype,v.number FROM serial s JOIN voucher v ON v.id=s.voucher_id WHERE s.item_id=?1 AND s.no=?2 ORDER BY v.date,v.id,s.rowid")
        .map_err(e2s)?;
    let rows = s
        .query_map(params![item, no.trim()], |r| Ok((r.get(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get::<_, String>(3)?, r.get(4)?)))
        .map_err(e2s)?;
    rows.map(|r| {
        let (voucher, date, qty, code, number) = r.map_err(e2s)?;
        Ok(Event { voucher, date: money::from_iso(&date), qty, vtype: VType::from_code(&code)?, number })
    })
    .collect()
}

fn broken(before: &[Event], after: &[Event]) -> (bool, bool) {
    let mut days: BTreeMap<NaiveDate, (i64, i64)> = BTreeMap::new();
    for e in before {
        days.entry(e.date).or_default().0 += e.qty;
    }
    for e in after {
        days.entry(e.date).or_default().1 += e.qty;
    }
    let (mut was, mut now, mut over, mut under) = (0, 0, false, false);
    for (b, a) in days.values() {
        (was, now) = (was + b, now + a);
        over |= now > was.max(1);
        under |= now < was.min(0);
    }
    (over, under)
}

fn verify(db: &Db, id: i64, date: NaiveDate, vtype: VType, new: &[(i64, String, i64)]) -> Res<Vec<String>> {
    let mut touched: BTreeMap<(i64, String), String> = new.iter().map(|x| (key(x.0, &x.1), x.1.clone())).collect();
    let mut s = db.conn.prepare("SELECT item_id,no FROM serial WHERE voucher_id=?").map_err(e2s)?;
    for row in s.query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))).map_err(e2s)? {
        let (item, no) = row.map_err(e2s)?;
        touched.entry(key(item, &no)).or_insert(no);
    }
    let mut moved: BTreeMap<(i64, String), Vec<i64>> = BTreeMap::new();
    for x in new {
        moved.entry(key(x.0, &x.1)).or_default().push(x.2);
    }
    let items = db.items()?;
    let mut warn = vec![];
    for (k, no) in &touched {
        let name = items.iter().find(|i| i.id == k.0).map_or("Item", |i| i.name.as_str());
        let before = events(db, k.0, no)?;
        let mut after: Vec<Event> = before.iter().filter(|e| e.voucher != id).cloned().collect();
        let mine = moved.get(k).map_or(&[][..], Vec::as_slice);
        after.extend(mine.iter().map(|qty| Event { voucher: id, date, qty: *qty, vtype, number: String::new() }));
        after.sort_by_key(|e| e.date);
        let (over, under) = broken(&before, &after);
        let other = |into: bool| {
            let broken = |upto: NaiveDate| {
                let held: i64 = after.iter().filter(|e| e.date <= upto).map(|e| e.qty).sum();
                if into { held > 1 } else { held < 0 }
            };
            let on = after.iter().map(|e| e.date).find(|d| broken(*d))?;
            after.iter().rev().find(|e| e.voucher != id && e.date <= on && (e.qty > 0) == into).map(|e| format!("{} voucher {} dated {}", e.vtype.title(), e.number, money::show_date(e.date)))
        };
        if over {
            return Err(match other(true) {
                Some(o) if !mine.iter().any(|q| *q > 0) => format!("Serial No. {no} of {name} was received again in {o}. Change or delete that voucher first"),
                _ => format!("Serial No. {no} of {name} is already in stock"),
            });
        }
        if under {
            if mine.iter().any(|q| *q < 0) {
                let text = format!("Serial No. {no} of {name} is not in stock");
                match setting(db, "serial_negative").as_str() {
                    REFUSE => return Err(text),
                    WARN => warn.push(text),
                    _ => {}
                }
            } else {
                let o = other(false).unwrap_or_else(|| "another voucher".into());
                return Err(format!("Serial No. {no} of {name} has already been issued in {o}. Change or delete that voucher first"));
            }
        }
    }
    Ok(warn)
}

pub fn check(db: &Db, d: &Draft, only: Option<usize>) -> Res<Vec<String>> {
    if d.vtype.kind() != Kind::Invoice || !batch::takes(d.vtype) {
        return Ok(vec![]);
    }
    let items = db.items()?;
    let (on, full) = (db.option("serial"), setting(db, "serial_full") == "Y");
    let lists = kept(db, d);
    let sign = if batch::inward(d.vtype) { 1 } else { -1 };
    let mut new: Vec<(i64, String, i64)> = vec![];
    let mut seen = BTreeSet::new();
    for (n, (l, list)) in d.lines.iter().zip(&lists).enumerate() {
        let Some(i) = items.iter().find(|i| i.id == l.item_id) else { continue };
        if on && i.serial() && only.is_none_or(|k| k == n) {
            let line = n + 1;
            let Some(qty) = units(l.main()) else {
                return Err(format!("{}: the quantity on line {line} must be a whole number, one Serial No. for each unit", i.name));
            };
            if list.len() as i64 > qty {
                return Err(format!("{}: line {line} has more than one Serial No. for each unit", i.name));
            }
            if (list.len() as i64) < qty && full {
                return Err(format!("{}: line {line}: {SHORT}", i.name));
            }
        }
        for no in list {
            if no.is_empty() {
                return Err(format!("Enter the Serial No. on line {}", n + 1));
            }
            if !seen.insert(key(i.id, no)) {
                return Err(format!("Serial No. {no} of {} is entered twice", i.name));
            }
            new.push((i.id, no.clone(), sign));
        }
    }
    verify(db, d.id, d.date, d.vtype, &new)
}

pub fn check_removal(db: &Db, id: i64) -> Res<()> {
    verify(db, id, NaiveDate::MIN, VType::Sales, &[]).map(|_| ())
}

pub fn available(db: &Db, item: i64, except: i64, on: NaiveDate) -> Res<Vec<(String, NaiveDate)>> {
    let on = if on == NaiveDate::MAX { "9999-12-31".into() } else { money::iso(on) };
    let mut s = db
        .conn
        .prepare("SELECT s.no,s.qty,v.date,v.date<=?3 FROM serial s JOIN voucher v ON v.id=s.voucher_id WHERE s.item_id=?1 AND s.voucher_id<>?2 ORDER BY v.date,v.id,s.rowid")
        .map_err(e2s)?;
    let rows = s
        .query_map(params![item, except, on], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, bool>(3)?)))
        .map_err(e2s)?;
    let mut held: Vec<(String, i64, i64, NaiveDate)> = vec![];
    let mut at: BTreeMap<(i64, String), usize> = BTreeMap::new();
    for row in rows {
        let (no, qty, date, by_then) = row.map_err(e2s)?;
        let n = *at.entry(key(item, &no)).or_insert_with(|| {
            held.push((no.clone(), 0, 0, NaiveDate::MIN));
            held.len() - 1
        });
        let x = &mut held[n];
        x.1 += qty;
        if by_then {
            x.2 += qty;
            if qty > 0 {
                x.3 = money::from_iso(&date);
            }
        }
    }
    let mut out: Vec<(String, NaiveDate)> = held.into_iter().filter(|x| x.1 > 0 && x.2 > 0).map(|x| (x.0, x.3)).collect();
    out.sort_by_key(|x| (x.1, x.0.to_ascii_lowercase()));
    Ok(out)
}

pub fn balance(db: &Db, item: i64, no: &str, except: i64) -> Res<i64> {
    Ok(events(db, item, no)?.iter().filter(|e| e.voucher != except).map(|e| e.qty).sum())
}

pub fn last(db: &Db, item: i64) -> Res<Option<String>> {
    use rusqlite::OptionalExtension;
    db.conn
        .query_row("SELECT no FROM serial WHERE item_id=? AND qty>0 ORDER BY rowid DESC LIMIT 1", [item], |r| r.get(0))
        .optional()
        .map_err(e2s)
}

pub fn next(no: &str) -> String {
    let stem = no.trim_end_matches(|c: char| c.is_ascii_digit());
    let mut digits: Vec<u8> = no[stem.len()..].bytes().collect();
    for d in digits.iter_mut().rev() {
        if *d < b'9' {
            *d += 1;
            return format!("{stem}{}", String::from_utf8_lossy(&digits));
        }
        *d = b'0';
    }
    format!("{stem}1{}", String::from_utf8_lossy(&digits))
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Who {
    #[default]
    All,
    Item,
    Group,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub who: Who,
    pub zero: bool,
    pub values: bool,
    pub partial: bool,
    pub no: String,
}

struct Move {
    item: i64,
    no: String,
    id: i64,
    vtype: VType,
    number: String,
    dated: NaiveDate,
    row: i64,
    party: String,
    qty: i64,
    rowid: i64,
}

fn moves(db: &Db, upto: NaiveDate) -> Res<Vec<Move>> {
    let mut s = db
        .conn
        .prepare("SELECT s.item_id,s.no,v.id,v.vtype,v.number,v.date,s.line,coalesce(a.name,''),s.qty,s.rowid FROM serial s JOIN voucher v ON v.id=s.voucher_id LEFT JOIN account a ON a.id=v.party_id WHERE v.date<=? ORDER BY v.date,v.id,s.rowid")
        .map_err(e2s)?;
    let rows = s
        .query_map([money::iso(upto)], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?, r.get(4)?, r.get::<_, String>(5)?, r.get::<_, i64>(6)?, r.get(7)?, r.get(8)?, r.get(9)?))
        })
        .map_err(e2s)?;
    rows.map(|r| {
        let (item, no, id, code, number, date, line, party, qty, rowid) = r.map_err(e2s)?;
        Ok(Move { item, no, id, vtype: VType::from_code(&code)?, number, dated: money::from_iso(&date), row: line + 1, party, qty, rowid })
    })
    .collect()
}

const TOTALS: &str = "****** Totals ******";

type Held = BTreeMap<(String, i64), BTreeMap<String, (String, i64, i64)>>;

pub fn run(db: &Db, report: Report, f: &Filter) -> Res<Table> {
    let o = &f.analysis.serial;
    let items = db.items()?;
    let groups = db.simple(Simple::ItemGroup)?;
    let all = moves(db, f.to)?;
    let named = |i: i64| items.iter().find(|x| x.id == i).map_or(String::new(), |x| x.name.clone());
    let wanted = |i: i64| match o.who {
        Who::All => true,
        Who::Item => i == f.item,
        Who::Group => items.iter().any(|x| x.id == i && x.group_id == f.item),
    };
    let heading = match o.who {
        Who::All => "All Items".to_string(),
        Who::Item => format!("Item : {}", named(f.item)),
        Who::Group => format!("Group : {}", groups.iter().find(|g| g.0 == f.item).map_or("", |g| g.1.as_str())),
    };
    let mut averages = crate::valuation::Averages::default();
    let mut value = |item: i64, qty: i64| -> Res<i64> { Ok(averages.on(&db.conn, item, f.to)?.cost(money::fine(qty * 1000, 0))) };
    let num = |n: i64| money::qty(n * 1000);
    let on = money::show_date(f.to);
    let history = report == Report::SerialHistory;
    let mut columns: Vec<(&'static str, bool)> = if history {
        vec![("Item Name", false), ("Dated", false), ("VchType", false), ("VchNo.", false), ("Row No.", true), ("Particulars", false), ("Qty. In", true), ("Qty. Out", true)]
    } else {
        vec![("Item", false), ("Serial No.", false), ("Qty.", true), ("Total Qty.", true)]
    };
    if o.values {
        columns.push(("Value (Rs.)", true));
    }
    let mut t = Table::new(report.title(), &columns);
    let mut total = vec![String::new(); columns.len()];
    total[0] = TOTALS.into();
    let mut worth = 0;
    if history {
        let sought = o.no.trim().to_lowercase();
        let (mut into, mut out) = (0, 0);
        for m in all.iter().filter(|m| !sought.is_empty() && wanted(m.item) && if o.partial { m.no.to_lowercase().contains(&sought) } else { same(&m.no, &sought) }) {
            (into, out) = (into + m.qty.max(0), out - m.qty.min(0));
            let mut cells = vec![named(m.item), money::show_date(m.dated), m.vtype.title().into(), m.number.clone(), m.row.to_string(), m.party.clone(), if m.qty > 0 { num(m.qty) } else { String::new() }, if m.qty < 0 { num(-m.qty) } else { String::new() }];
            if o.values {
                let v = value(m.item, 1)?;
                worth += v * m.qty;
                cells.push(money::money(v));
            }
            t.add(Link::Voucher(m.id), cells);
        }
        (total[6], total[7]) = (num(into), num(out));
        let name = if o.who == Who::Item { named(f.item) } else { heading };
        let kind = if o.partial { "Partial Match" } else { "Exact Match" };
        t.period = format!("{name} ; Serial No. : {}    Serial No. Status as on : {on}    Search Type: {kind}", o.no.trim());
    } else {
        let mut held: Held = BTreeMap::new();
        for m in all.iter().filter(|m| wanted(m.item)) {
            let x = held.entry((named(m.item).to_lowercase(), m.item)).or_default().entry(key(m.item, &m.no).1).or_insert((m.no.clone(), 0, m.rowid));
            x.1 += m.qty;
        }
        let mut sum = 0;
        for ((_, item), list) in held {
            let list: Vec<(String, i64, i64)> = list.into_values().filter(|x| x.1 != 0 || o.zero).collect();
            let of_item: i64 = list.iter().map(|x| x.1).sum();
            sum += of_item;
            for (n, (no, qty, row)) in list.into_iter().enumerate() {
                let mut cells = vec![if n == 0 { named(item) } else { String::new() }, no, num(qty), if n == 0 { num(of_item) } else { String::new() }];
                if o.values {
                    let v = value(item, qty)?;
                    worth += v;
                    cells.push(money::money(v));
                }
                t.add(Link::Serial(row), cells);
            }
        }
        (total[2], total[3]) = (num(sum), num(sum));
        t.period = format!("( Item Sr.No. Stock Status as on : {on} )    {heading}");
    }
    if o.values {
        total[columns.len() - 1] = money::money(worth);
    }
    t.total(total);
    Ok(t)
}

pub fn numbered(db: &Db, row: i64) -> Res<(i64, String)> {
    db.conn.query_row("SELECT item_id,no FROM serial WHERE rowid=?", [row], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|_| "This Serial No. was not found".to_string())
}

pub fn returned(db: &Db, source: i64) -> Res<Vec<(i64, String)>> {
    let mut s = db.conn.prepare("SELECT s.item_id,s.no FROM serial s JOIN voucher v ON v.id=s.voucher_id WHERE v.source_id=?").map_err(e2s)?;
    let rows = s.query_map([source], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e2s)?;
    rows.collect::<Result<_, _>>().map_err(e2s)
}

pub fn suggest(db: &Db, to: VType, item: i64, list: &mut Vec<String>, used: &[(i64, String)]) -> Res<()> {
    let mut out = vec![];
    for no in list.drain(..) {
        let held = balance(db, item, &no, 0)? > 0;
        let fits = match to {
            VType::SalesReturn => !held,
            VType::PurchaseReturn => held,
            _ => true,
        };
        if fits && !used.iter().any(|x| x.0 == item && same(&x.1, &no)) {
            out.push(no);
        }
    }
    *list = out;
    Ok(())
}

pub fn info(db: &Db, item: i64, list: &[String], into: bool, unit: &str, except: i64) -> Res<String> {
    if list.is_empty() {
        return Ok(String::new());
    }
    let mut t = "\nSerial No. Details:".to_string();
    for no in list {
        let after = balance(db, item, no, except)? + if into { 1 } else { -1 };
        t += &format!("\n{no};1.00 {unit};{after}.00 {unit}");
    }
    Ok(t)
}
