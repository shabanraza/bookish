use crate::db::{Db, Item, Simple};
use crate::voucher::{self, Draft, Line, VType};
use crate::{money, Res};

pub const LEVELS: [&str; 3] = ["No Action", "Warning Only", "Don't Allow"];
pub const NOT_YET: &str = "Not available yet";

pub struct Row {
    pub key: &'static str,
    pub label: &'static str,
    pub start: Option<usize>,
}

const fn row(key: &'static str, label: &'static str, start: Option<usize>) -> Row {
    Row { key, label, start }
}

pub const ROWS: [Row; 14] = [
    row("negcash", "Negative Cash", None),
    row("negstock", "Negative Stock", Some(0)),
    row("minlevel", "Minimum Level", Some(1)),
    row("reorder", "Reorder Level", Some(1)),
    row("maxlevel", "Maximum Level", None),
    row("minprice", "Minimum Sale Price (Exclusive of Taxes)", Some(0)),
    row("mrp", "Sale Price Greater than MRP", Some(1)),
    row("duebills", "Due Bills of Party While Invoicing", Some(0)),
    row("hsn", "Blank HSN in Item Master", Some(1)),
    row("taxrate", "Invalid Tax Rate in Vouchers", None),
    row("pan", "Large Transaction Without Party PAN", None),
    row("cashday", "Large Cash Transactions in One Day", None),
    row("vatgst", "VAT Entry in GST Date or GST Entry in VAT Date", None),
    row("deletion", "Deletion of Vouchers with Automatic Numbering", None),
];

pub const SUPER: &str = "super";
pub const TICKS: [(&str, &str, bool); 4] = [
    ("startcash", "Warning for Negative Cash at the Time of Startup", false),
    ("trial", "Warning for Difference in Opening/Closing Trial", false),
    ("backdate", "Warning for Back Date Entry in Automatic Numbering", false),
    (SUPER, "Treat \"Don't Allow\" as \"Warning Only\" for Superuser", true),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum About {
    Stock,
    Price,
    Party,
    Number,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Alarm {
    pub about: About,
    pub text: String,
    pub block: bool,
}

pub fn setting(db: &Db, key: &str) -> usize {
    let start = ROWS.iter().find(|r| r.key == key).and_then(|r| r.start).unwrap_or(0);
    db.setting(&format!("alarm_{key}")).parse().ok().filter(|n| *n < LEVELS.len()).unwrap_or(start)
}

pub fn eased(db: &Db) -> bool {
    db.setting(&format!("alarm_{SUPER}")) != "N"
}

pub fn blocks(db: &Db, key: &str) -> Option<bool> {
    match setting(db, key) {
        0 => None,
        1 => Some(false),
        _ => Some(!eased(db)),
    }
}

pub fn stock(db: &Db, d: &Draft, item: &Item) -> Res<Option<Alarm>> {
    let Some(block) = blocks(db, "negstock") else { return Ok(None) };
    let out = voucher::going_out(db, d, item.id)?;
    if out <= 0 || money::whole(voucher::stock_fine(db, item.id, d.godown_id, d.id, chrono::NaiveDate::MAX)? - out) >= 0 {
        return Ok(None);
    }
    Ok(Some(Alarm { about: About::Stock, text: format!("The stock of {} is going negative.", item.name), block }))
}

pub fn price(db: &Db, v: VType, item: &Item, l: &Line) -> Option<Alarm> {
    if v != VType::Sales {
        return None;
    }
    let net = l.rate - money::mul_div(l.rate, l.disc, 10_000);
    let (block, min) = (blocks(db, "minprice")?, item.below_min(l.alt, net)?);
    Some(Alarm { about: About::Price, text: format!("The price of {} is {}, below its minimum sale price {} (without taxes).", item.name, money::money(net), money::money(min)), block })
}

pub fn finishing(db: &Db, d: &Draft) -> Res<Vec<(String, bool)>> {
    let mut all = vec![];
    let items = db.items()?;
    let mut left: Vec<(&Item, i64)> = vec![];
    for i in d.lines.iter().filter_map(|l| items.iter().find(|i| i.id == l.item_id && (i.min_level > 0 || i.reorder > 0))) {
        if left.iter().any(|x| x.0.id == i.id) {
            continue;
        }
        let out = voucher::used_up(db, d, i.id)?;
        if out > 0 {
            left.push((i, money::whole(voucher::stock_all(db, i.id, d.id)? - out)));
        }
    }
    let units = db.simple(Simple::Unit)?;
    for (key, name) in [("minlevel", "Minimum Level"), ("reorder", "Reorder Level")] {
        let Some(block) = blocks(db, key) else { continue };
        for (i, left) in &left {
            let level = if key == "reorder" { i.reorder } else { i.min_level };
            if level > 0 && *left < level {
                let unit = units.iter().find(|u| u.0 == i.unit_id).map_or("", |u| u.1.as_str());
                all.push((format!("The stock of {} is going below its {name} of {} {unit}", i.name, money::qty(level)), block));
            }
        }
    }
    if let Some(block) = blocks(db, "mrp").filter(|_| d.vtype == VType::Sales) {
        for (n, l) in d.lines.iter().enumerate() {
            let Some(i) = items.iter().find(|i| i.id == l.item_id && i.mrp > 0) else { continue };
            let (num, den) = l.alt.map_or((1, 1), |a| (a.num, a.den));
            if l.rate as i128 * den as i128 > i.mrp as i128 * num as i128 {
                all.push((format!("The price of {} on line {} is {}, above its MRP {}.", i.name, n + 1, money::money(l.rate), money::money(money::mul_div(i.mrp, num, den))), block));
            }
        }
    }
    Ok(all)
}

pub fn party(db: &Db, d: &Draft) -> Res<Option<Alarm>> {
    let Some(block) = blocks(db, "duebills").filter(|_| d.vtype == VType::Sales && d.party_id > 0) else { return Ok(None) };
    let late = voucher::pending_bills(db, d.party_id, VType::Sales, d.id, d.date)?.into_iter().find(|b| b.due < d.date);
    Ok(late.map(|b| {
        let days = (d.date - b.due).num_days();
        let text = format!("Payment for bill {} dated {} is due from this party.\nPending: {}. Late by {days} day{}.", b.number, money::show_date(b.date), money::money(b.pending), if days == 1 { "" } else { "s" });
        Alarm { about: About::Party, text, block }
    }))
}
