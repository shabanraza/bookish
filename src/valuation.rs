use crate::{e2s, money, voucher::VType, Res};
use chrono::NaiveDate;
use rusqlite::{params, Connection};
use std::collections::hash_map::{Entry, HashMap};

#[derive(Clone, Copy, Debug, Default)]
pub struct Average {
    pub qty: i128,
    pub value: i64,
}

impl Average {
    pub fn cost(&self, qty: i128) -> i64 {
        if self.qty > 0 { money::ratio(self.value.max(0) as i128, qty, self.qty) as i64 } else { 0 }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Day {
    pub date: NaiveDate,
    pub average: Average,
    pub held: i128,
}

pub fn days(conn: &Connection, item: i64, upto: NaiveDate, except: i64) -> Res<(Day, Vec<Day>)> {
    let (qty, value): (i64, i64) = conn.query_row("SELECT opening_qty,opening_value FROM item WHERE id=?", [item], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e2s)?;
    let qty = money::fine(qty, 0);
    let opening = Day { date: NaiveDate::MIN, average: Average { qty, value }, held: qty };
    let mut s = conn
        .prepare_cached(
            "SELECT v.date,sum(s.book),sum(s.book_x),sum(s.cost_qty*(v.vtype<>?4)),sum(s.cost_x*(v.vtype<>?4)),sum(s.cost_value*(v.vtype<>?4)) FROM stock s JOIN voucher v ON v.id=s.voucher_id
             WHERE s.item_id=?1 AND v.date<=?2 AND v.id<>?3 GROUP BY v.date ORDER BY v.date",
        )
        .map_err(e2s)?;
    let moved = s
        .query_map(params![item, if upto == NaiveDate::MAX { "9999-12-31".into() } else { money::iso(upto) }, except, VType::PurchaseReturn.code()], |r| Ok((r.get::<_, String>(0)?, money::fine(r.get(1)?, r.get(2)?), money::fine(r.get(3)?, r.get(4)?), r.get::<_, i64>(5)?)))
        .map_err(e2s)?;
    let mut last = opening;
    let mut all = vec![];
    for row in moved {
        let (date, book, bought, paid) = row.map_err(e2s)?;
        if bought != 0 || paid != 0 {
            let (qty, value) = if last.held > 0 { (last.held, last.average.cost(last.held)) } else { (0, 0) };
            if qty + bought > 0 {
                last.average = Average { qty: qty + bought, value: value + paid };
            }
        }
        (last.date, last.held) = (money::from_iso(&date), last.held + book);
        all.push(last);
    }
    Ok((opening, all))
}

pub fn on(conn: &Connection, item: i64, date: NaiveDate, except: i64) -> Res<Day> {
    let (opening, all) = days(conn, item, date, except)?;
    Ok(all.last().copied().unwrap_or(opening))
}

#[derive(Default)]
pub struct Averages(HashMap<i64, (Day, Vec<Day>)>);

impl Averages {
    pub fn on(&mut self, conn: &Connection, item: i64, date: NaiveDate) -> Res<Average> {
        let (opening, all) = match self.0.entry(item) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => e.insert(days(conn, item, NaiveDate::MAX, 0)?),
        };
        let upto = all.partition_point(|d| d.date <= date);
        Ok(upto.checked_sub(1).map_or(opening.average, |n| all[n].average))
    }
}
