use crate::db::Db;
use crate::reports::{self, Filter, Link, Report, Table};
use crate::valuation::Averages;
use crate::voucher::{self, VType};
use crate::{e2s, money, Res};
use chrono::NaiveDate;
use rusqlite::params;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum NameAs {
    #[default]
    Name,
    Alias,
    Print,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub details: bool,
    pub returns: bool,
    pub qty: bool,
    pub group: bool,
    pub show: NameAs,
    pub items: NameAs,
    pub series: Option<i64>,
}

struct Sold {
    date: NaiveDate,
    kind: VType,
    voucher: i64,
    number: String,
    party: i64,
    item: i64,
    qty: i128,
    sales: i64,
    cost: i64,
}

fn sold(db: &Db, f: &Filter, returns: bool) -> Res<Vec<Sold>> {
    let back = if returns { VType::SalesReturn } else { VType::Sales };
    let mut s = db.conn.prepare("SELECT id FROM voucher WHERE vtype IN(?1,?2) AND date BETWEEN ?3 AND ?4 AND cancelled=0 ORDER BY date,id").map_err(e2s)?;
    let ids = s
        .query_map(params![VType::Sales.code(), back.code(), money::iso(f.from), money::iso(f.to)], |r| r.get::<_, i64>(0))
        .map_err(e2s)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(e2s)?;
    let mut all = vec![];
    let mut averages = Averages::default();
    for id in ids {
        let d = voucher::load(db, id)?;
        let sign: i64 = if d.vtype == VType::SalesReturn { -1 } else { 1 };
        let base = voucher::totals(&d, voucher::interstate(db, &d)?).base;
        let mut lines: Vec<(i64, i128, i64)> = vec![];
        for (l, value) in d.lines.iter().zip(voucher::goods_values(db, &d, &base)?) {
            match lines.iter_mut().find(|x| x.0 == l.item_id) {
                Some(x) => (x.1, x.2) = (x.1 + l.main(), x.2 + value),
                None => lines.push((l.item_id, l.main(), value)),
            }
        }
        for (item, qty, value) in lines {
            let cost = averages.on(&db.conn, item, d.date)?.cost(qty);
            all.push(Sold { date: d.date, kind: d.vtype, voucher: id, number: d.number.clone(), party: d.party_id, item, qty: qty * sign as i128, sales: value * sign, cost: cost * sign });
        }
    }
    Ok(all)
}

pub(crate) fn names(db: &Db, table: &str, show: NameAs) -> Res<BTreeMap<i64, String>> {
    let column = match show {
        NameAs::Name => "name",
        NameAs::Alias => "coalesce(nullif(alias,''),name)",
        NameAs::Print => "coalesce(nullif(print_name,''),name)",
    };
    let mut s = db.conn.prepare(&format!("SELECT id,{column} FROM {table}")).map_err(e2s)?;
    let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e2s)?;
    r.collect::<Result<_, _>>().map_err(e2s)
}

pub(crate) fn members(db: &Db, sql: &str, group: i64) -> Res<Vec<i64>> {
    let mut s = db.conn.prepare(sql).map_err(e2s)?;
    let r = s.query_map([group], |r| r.get(0)).map_err(e2s)?;
    r.collect::<Result<_, _>>().map_err(e2s)
}

pub(crate) const PARTIES: &str = "WITH RECURSIVE t(id) AS (SELECT ?1 UNION SELECT g.id FROM acc_group g JOIN t ON g.parent_id=t.id) SELECT id FROM account WHERE group_id IN t";
const OF_SERIES: &str = "SELECT v.id FROM voucher v LEFT JOIN voucher s ON s.id=v.source_id AND v.vtype='sales_return' WHERE CASE WHEN v.vtype='sales_return' THEN s.id IS NOT NULL AND coalesce(s.series_id,0)=?1 ELSE coalesce(v.series_id,0)=?1 END";
const ITEMS: &str = "SELECT id FROM item WHERE group_id=?1";

fn percent(part: i64, of: i64) -> String {
    money::money(money::ratio(part as i128, 10_000, of as i128) as i64)
}

fn average(t: &mut Table, profit: i64, sales: i64) {
    let at = t.columns.iter().position(|c| c.0 == "Account").unwrap_or(0);
    let mut cells = vec![String::new(); t.columns.len()];
    cells[at] = format!("Average GP Ratio : {} %", percent(profit, sales));
    t.total(cells);
}

fn bills(db: &Db, report: Report, f: &Filter) -> Res<Table> {
    let o = &f.profit;
    let (one, item) = (report == Report::ProfitParty, report == Report::ProfitItemBills);
    let details = o.details && !item;
    let kind = o.returns || item;
    let mut columns: Vec<(&'static str, bool)> = vec![("Date", false)];
    if kind {
        columns.push(("Type", false));
    }
    columns.push(("Vch No.", false));
    if !one {
        columns.push(("Account", false));
    }
    if details {
        columns.push(("Item", false));
    }
    if details || item {
        columns.extend([("Qty.", true), ("Unit", false)]);
    }
    columns.extend([("Sales Amt.", true), ("Cost Amt.", true), ("Profit/Loss", true), ("Profit %", true)]);
    let accounts = names(db, "account", o.show)?;
    let items = names(db, "item", o.items)?;
    let units: BTreeMap<i64, String> = reports::stock(db, f.to)?.into_iter().map(|r| (r.id, r.unit)).collect();
    let name = |all: &BTreeMap<i64, String>, id: i64| all.get(&id).cloned().unwrap_or_default();
    let mut title = report.title().to_string();
    if one {
        title += &format!(": {}", accounts.get(&f.account).ok_or("Select an account")?);
    }
    if item {
        title += &format!(": {}", items.get(&f.item).ok_or("Select an item")?);
    }
    let mut t = Table::new(&title, &columns);
    let mut rows: Vec<Sold> = sold(db, f, o.returns)?
        .into_iter()
        .filter(|s| (!one || s.party == f.account) && (!item || s.item == f.item))
        .collect();
    if report == Report::ProfitBills {
        let series = match o.series {
            None => "All".into(),
            Some(n) => db.series(VType::Sales)?.into_iter().find(|s| s.id == n).map_or("Main".into(), |s| s.name),
        };
        t.period = format!("Voucher Series : {series}");
        if let Some(n) = o.series {
            let mine = members(db, OF_SERIES, n)?;
            rows.retain(|s| mine.contains(&s.voucher));
        }
    }
    if !details && !item {
        rows.dedup_by(|next, first| {
            let same = next.voucher == first.voucher;
            if same {
                (first.sales, first.cost) = (first.sales + next.sales, first.cost + next.cost);
            }
            same
        });
    }
    let (mut sales, mut cost) = (0, 0);
    for s in &rows {
        (sales, cost) = (sales + s.sales, cost + s.cost);
        let mut c = vec![money::show_date(s.date)];
        if kind {
            c.push(if s.kind == VType::SalesReturn { "SlRt" } else { "Sale" }.into());
        }
        c.push(s.number.clone());
        if !one {
            c.push(name(&accounts, s.party));
        }
        if details {
            c.push(name(&items, s.item));
        }
        if details || item {
            c.extend([money::qty(money::whole(s.qty)), name(&units, s.item)]);
        }
        c.extend([money::money(s.sales), money::money(s.cost), money::money(s.sales - s.cost), percent(s.sales - s.cost, s.cost)]);
        t.add(Link::Voucher(s.voucher), c);
    }
    let mut c = vec![String::new(); columns.len()];
    c[0] = "Total".into();
    let at = columns.len() - 4;
    c[at..at + 3].clone_from_slice(&[money::money(sales), money::money(cost), money::money(sales - cost)]);
    t.total(c);
    average(&mut t, sales - cost, sales);
    Ok(t)
}

fn by_party(db: &Db, report: Report, f: &Filter) -> Res<Table> {
    let accounts = names(db, "account", f.profit.show)?;
    let chosen = if f.profit.group { Some(members(db, PARTIES, f.account)?) } else { None };
    let mut profit: BTreeMap<(String, i64), i64> = BTreeMap::new();
    for s in sold(db, f, f.profit.returns)? {
        if chosen.as_ref().is_none_or(|c| c.contains(&s.party)) {
            *profit.entry((accounts.get(&s.party).cloned().unwrap_or_default(), s.party)).or_default() += s.sales - s.cost;
        }
    }
    let mut t = Table::new(report.title(), &[("Account", false), ("Profit/Loss(Amt.)", true)]);
    for ((name, id), p) in &profit {
        t.add(Link::Party(*id), vec![name.clone(), money::money(*p)]);
    }
    t.total(vec!["Total".into(), money::money(profit.values().sum())]);
    Ok(t)
}

fn sold_items(db: &Db, report: Report, f: &Filter) -> Res<Table> {
    let items = names(db, "item", f.profit.items)?;
    let units: BTreeMap<i64, String> = reports::stock(db, f.to)?.into_iter().map(|r| (r.id, r.unit)).collect();
    let chosen = if f.profit.group { Some(members(db, ITEMS, f.account)?) } else { None };
    let mut profit: BTreeMap<(String, i64), i64> = BTreeMap::new();
    for s in sold(db, f, f.profit.returns)? {
        if chosen.as_ref().is_none_or(|c| c.contains(&s.item)) {
            *profit.entry((items.get(&s.item).cloned().unwrap_or_default(), s.item)).or_default() += s.sales - s.cost;
        }
    }
    let mut t = Table::new(report.title(), &[("Item Name", false), ("Unit", false), ("Profit/Loss(Amt.)", true)]);
    for ((name, id), p) in &profit {
        t.add(Link::Sold(*id), vec![name.clone(), units.get(id).cloned().unwrap_or_default(), money::money(*p)]);
    }
    t.total(vec!["Total".into(), String::new(), money::money(profit.values().sum())]);
    Ok(t)
}

#[derive(Default)]
struct Moved {
    opening: (i128, i64),
    inward: (i128, i64),
    outward: (i128, i64),
    closing: (i128, i64),
    entries: bool,
}

impl Moved {
    fn profit(&self) -> i64 {
        self.closing.1 + self.outward.1 - self.opening.1 - self.inward.1
    }
}

fn add(to: &mut (i128, i64), qty: i128, value: i64) {
    *to = (to.0 + qty, to.1 + value);
}

fn gross(db: &Db, report: Report, f: &Filter) -> Res<Table> {
    let mut all: BTreeMap<i64, Moved> = BTreeMap::new();
    for r in reports::stock(db, f.from.pred_opt().ok_or("The start date is too early")?)? {
        all.entry(r.id).or_default().opening = (r.book_fine, r.value);
    }
    for r in reports::stock(db, f.to)? {
        all.entry(r.id).or_default().closing = (r.book_fine, r.value);
    }
    for s in sold(db, f, true)? {
        let m = all.entry(s.item).or_default();
        m.entries = true;
        if s.kind == VType::SalesReturn {
            add(&mut m.inward, -s.qty, -s.sales);
        } else {
            add(&mut m.outward, s.qty, s.sales);
        }
    }
    let mut q = db
        .conn
        .prepare(
            "SELECT s.item_id,v.date,sum(s.book),sum(s.book_x),sum(s.cost_value),v.vtype IN(?6,?7) FROM stock s JOIN voucher v ON v.id=s.voucher_id
             WHERE v.date BETWEEN ?1 AND ?2 AND v.vtype NOT IN(?3,?4,?5) GROUP BY v.id,s.item_id,s.book<0 OR s.book_x<0",
        )
        .map_err(e2s)?;
    let moves = q
        .query_map(params![money::iso(f.from), money::iso(f.to), VType::Sales.code(), VType::SalesReturn.code(), VType::StockTransfer.code(), VType::Purchase.code(), VType::PurchaseReturn.code()], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, money::fine(r.get(2)?, r.get(3)?), r.get::<_, i64>(4)?, r.get::<_, bool>(5)?))
        })
        .map_err(e2s)?;
    let mut averages = Averages::default();
    for row in moves {
        let (item, date, book, paid, billed) = row.map_err(e2s)?;
        if book == 0 && paid == 0 {
            continue;
        }
        let priced = if paid != 0 || billed { paid.abs() } else { averages.on(&db.conn, item, money::from_iso(&date))?.cost(book.abs()) };
        let m = all.entry(item).or_default();
        m.entries = true;
        if paid > 0 || (paid == 0 && book > 0) {
            add(&mut m.inward, book, priced);
        } else {
            add(&mut m.outward, -book, priced);
        }
    }
    let items = names(db, "item", f.profit.items)?;
    let chosen = if f.profit.group { Some(members(db, ITEMS, f.account)?) } else { None };
    let mut shown: Vec<(&String, i64, &Moved)> = all
        .iter()
        .filter(|(id, m)| m.entries && chosen.as_ref().is_none_or(|c| c.contains(id)))
        .filter_map(|(id, m)| items.get(id).map(|n| (n, *id, m)))
        .collect();
    shown.sort_by(|a, b| a.0.cmp(b.0));
    let heads = [("Opening Qty.", "Opening Amt."), ("Qty. In", "Amt. In"), ("Qty. Out", "Amt. Out"), ("Closing Qty.", "Closing Amt")];
    let mut columns = vec![("Item Details", false)];
    for (qty, amount) in heads {
        if f.profit.qty {
            columns.push((qty, true));
        }
        columns.push((amount, true));
    }
    columns.extend([("Gross Profit", true), ("GP Ratio", true)]);
    let mut t = Table::new(report.title(), &columns);
    let mut total = Moved::default();
    for (name, id, m) in &shown {
        let mut c = vec![(*name).clone()];
        for (qty, value) in [m.opening, m.inward, m.outward, m.closing] {
            if f.profit.qty {
                c.push(money::qty(money::whole(qty)));
            }
            c.push(money::money(value));
        }
        c.extend([money::money(m.profit()), percent(m.profit(), m.outward.1)]);
        t.add(Link::Item(*id), c);
        add(&mut total.opening, 0, m.opening.1);
        add(&mut total.inward, 0, m.inward.1);
        add(&mut total.outward, 0, m.outward.1);
        add(&mut total.closing, 0, m.closing.1);
    }
    if !shown.is_empty() {
        let mut c = vec!["Total".to_string()];
        for (_, value) in [total.opening, total.inward, total.outward, total.closing] {
            if f.profit.qty {
                c.push(String::new());
            }
            c.push(money::money(value));
        }
        c.extend([money::money(total.profit()), String::new()]);
        t.total(c);
        average(&mut t, total.profit(), total.outward.1);
    }
    Ok(t)
}

pub fn run(db: &Db, report: Report, f: &Filter) -> Res<Table> {
    match report {
        Report::ProfitParties => by_party(db, report, f),
        Report::ProfitItems => gross(db, report, f),
        Report::ProfitSold => sold_items(db, report, f),
        _ => bills(db, report, f),
    }
}
