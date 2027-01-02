use crate::db::{Db, Simple};
use crate::profit::{members, names, NameAs, PARTIES};
use crate::reports::{Filter, Link, Report, Show, Table};
use crate::voucher::VType;
use crate::{e2s, money, Res};
use rusqlite::params;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Column {
    #[default]
    Nett,
    Both,
    Gross,
    Returns,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub column: Column,
    pub items: NameAs,
    pub accounts: NameAs,
    pub unmoved: bool,
    pub values: bool,
    pub gst: bool,
    pub vouchers: bool,
    pub address: bool,
    pub gstin: bool,
    pub caption: String,
    pub ageing: crate::reports::Ageing,
    pub batch: crate::batch::Shown,
    pub serial: crate::serial::Shown,
    pub tds: crate::tds::Shown,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who { One, Group, Any }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goods { Item, Group, Any }

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum List { Items, ItemGroups, Parties, PartyGroups }

impl List {
    pub fn parties(self) -> bool {
        matches!(self, List::Parties | List::PartyGroups)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Form {
    pub sale: bool,
    pub who: Who,
    pub goods: Goods,
    pub list: List,
}

pub fn form(r: Report) -> Option<Form> {
    use Report::*;
    let (sale, who, goods, list) = match r {
        SalesOnePartyItemGroup => (true, Who::One, Goods::Group, List::Items),
        SalesOnePartyItemGroups => (true, Who::One, Goods::Any, List::ItemGroups),
        SalesPartyGroupItems => (true, Who::Group, Goods::Any, List::Items),
        SalesPartyGroupItemGroup => (true, Who::Group, Goods::Group, List::Items),
        SalesOneItemPartyGroup => (true, Who::Group, Goods::Item, List::Parties),
        SalesOneItemPartyGroups => (true, Who::Any, Goods::Item, List::PartyGroups),
        SalesItemGroupParties => (true, Who::Any, Goods::Group, List::Parties),
        SalesItemGroupPartyGroup => (true, Who::Group, Goods::Group, List::Parties),
        PurcOnePartyItemGroup => (false, Who::One, Goods::Group, List::Items),
        PurcOnePartyItemGroups => (false, Who::One, Goods::Any, List::ItemGroups),
        PurcPartyGroupItems => (false, Who::Group, Goods::Any, List::Items),
        PurcPartyGroupItemGroup => (false, Who::Group, Goods::Group, List::Items),
        PurcOneItemPartyGroup => (false, Who::Group, Goods::Item, List::Parties),
        PurcOneItemPartyGroups => (false, Who::Any, Goods::Item, List::PartyGroups),
        PurcItemGroupParties => (false, Who::Any, Goods::Group, List::Parties),
        PurcItemGroupPartyGroup => (false, Who::Group, Goods::Group, List::Parties),
        _ => return None,
    };
    Some(Form { sale, who, goods, list })
}

const HEADS: [[[&str; 3]; 2]; 2] = [
    [["Sale Qty.", "Sale Return Qty.", "Nett Sale Qty."], ["Sale Amt.", "Sale Return Amt.", "Nett Sale Amt."]],
    [["Purchase Qty.", "Purchase Return Qty.", "Nett Purchase Qty."], ["Purchase Amt.", "Purchase Return Amt.", "Nett Purchase Amt."]],
];

#[derive(Default)]
struct Sum {
    qty: [i128; 2],
    alt: [i128; 2],
    amount: [i64; 2],
    tax: [i64; 2],
    vouchers: BTreeSet<i64>,
    units: BTreeSet<String>,
    alts: BTreeSet<String>,
}

fn part<T: Copy + std::ops::Sub<Output = T>>(v: [T; 2], which: usize) -> T {
    match which {
        2 => v[0] - v[1],
        n => v[n],
    }
}

fn one_of(all: &BTreeSet<String>) -> String {
    match all.len() {
        0 => String::new(),
        1 => all.first().cloned().unwrap_or_default(),
        _ => "Units".into(),
    }
}

pub fn run(db: &Db, report: Report, form: Form, f: &Filter) -> Res<Table> {
    let o = &f.analysis;
    let items: BTreeMap<i64, _> = db.items()?.into_iter().map(|i| (i.id, i)).collect();
    let accounts: BTreeMap<i64, _> = db.accounts()?.into_iter().map(|a| (a.id, a)).collect();
    let item_groups: BTreeMap<i64, String> = db.simple(Simple::ItemGroup)?.into_iter().collect();
    let groups: BTreeMap<i64, String> = db.groups()?.into_iter().map(|g| (g.id, g.name)).collect();
    let units: BTreeMap<i64, String> = db.simple(Simple::Unit)?.into_iter().collect();
    let unit = |id: i64| units.get(&id).cloned().unwrap_or_default();

    let mut asked = vec![];
    let goods: Option<Vec<i64>> = match form.goods {
        Goods::Item => {
            asked.push(format!("Item : {}", items.get(&f.item).ok_or("Select an item")?.name));
            Some(vec![f.item])
        }
        Goods::Group => {
            asked.push(format!("Item Group : {}", item_groups.get(&f.item).ok_or("Select an item group")?));
            Some(items.values().filter(|i| i.group_id == f.item).map(|i| i.id).collect())
        }
        Goods::Any => None,
    };
    let who: Option<Vec<i64>> = match form.who {
        Who::One => {
            asked.push(format!("Party : {}", accounts.get(&f.account).ok_or("Select an account")?.name));
            Some(vec![f.account])
        }
        Who::Group => {
            asked.push(format!("Party Group : {}", groups.get(&f.account).ok_or("Select a party group")?));
            Some(members(db, PARTIES, f.account)?)
        }
        Who::Any => None,
    };

    let (bought, back) = if form.sale { (VType::Sales, VType::SalesReturn) } else { (VType::Purchase, VType::PurchaseReturn) };
    let mut q = db
        .conn
        .prepare("SELECT v.party_id,i.item_id,v.id,v.vtype=?2,i.qty,i.qty_x,i.taxable,i.cgst+i.sgst+i.igst FROM voucher v JOIN voucher_item i ON i.voucher_id=v.id WHERE v.vtype IN(?1,?2) AND v.date BETWEEN ?3 AND ?4")
        .map_err(e2s)?;
    let lines = q
        .query_map(params![bought.code(), back.code(), money::iso(f.from), money::iso(f.to)], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, bool>(3)?, money::fine(r.get(4)?, r.get(5)?), r.get::<_, i64>(6)?, r.get::<_, i64>(7)?))
        })
        .map_err(e2s)?;
    let mut sums: BTreeMap<i64, Sum> = BTreeMap::new();
    for line in lines {
        let (party, item, voucher, returned, qty, amount, tax) = line.map_err(e2s)?;
        let left_out = match o.column { Column::Gross => returned, Column::Returns => !returned, _ => false };
        if left_out || who.as_ref().is_some_and(|w| !w.contains(&party)) || goods.as_ref().is_some_and(|g| !g.contains(&item)) {
            continue;
        }
        let (Some(i), Some(a)) = (items.get(&item), accounts.get(&party)) else { continue };
        let key = match form.list { List::Items => item, List::ItemGroups => i.group_id, List::Parties => party, List::PartyGroups => a.group_id };
        let s = sums.entry(key).or_default();
        let at = returned as usize;
        let alt = i.alt.as_ref().map(|x| {
            let (num, den) = x.ratio();
            (unit(x.unit_id), money::ratio(qty, den as i128, num as i128))
        });
        match (f.show, alt) {
            (Show::Alt, Some((name, alt))) => {
                s.qty[at] += alt;
                s.units.insert(name);
            }
            (show, alt) => {
                s.qty[at] += qty;
                s.units.insert(unit(i.unit_id));
                if let Some((name, alt)) = alt.filter(|_| show != Show::Main) {
                    s.alt[at] += alt;
                    s.alts.insert(name);
                }
            }
        }
        s.amount[at] += amount;
        s.tax[at] += tax;
        s.vouchers.insert(voucher);
    }

    if o.unmoved {
        let all: Vec<i64> = match form.list {
            List::Items => goods.clone().unwrap_or_else(|| items.keys().copied().collect()),
            List::ItemGroups => item_groups.keys().copied().collect(),
            List::Parties => match &who {
                Some(w) => w.clone(),
                None => {
                    let party = db.party_groups()?;
                    accounts.values().filter(|a| party.contains(&a.group_id)).map(|a| a.id).collect()
                }
            },
            List::PartyGroups => db.party_groups()?,
        };
        for id in all {
            let s = sums.entry(id).or_default();
            if s.units.is_empty() {
                s.units.extend(items.get(&id).filter(|_| form.list == List::Items).map(|i| unit(i.alt.as_ref().filter(|_| f.show == Show::Alt).map_or(i.unit_id, |a| a.unit_id))));
            }
        }
    }

    let shown = match form.list {
        List::Items => names(db, "item", o.items)?,
        List::Parties => names(db, "account", o.accounts)?,
        List::ItemGroups => item_groups.clone(),
        List::PartyGroups => groups.clone(),
    };
    let item_unit = (form.goods == Goods::Item).then(|| {
        let i = &items[&f.item];
        unit(i.alt.as_ref().filter(|_| f.show == Show::Alt).map_or(i.unit_id, |a| a.unit_id))
    });
    let unit_of = |s: &Sum| match (form.list, form.goods) {
        (List::Items, _) => one_of(&s.units),
        (_, Goods::Item) => item_unit.clone().unwrap_or_default(),
        (List::ItemGroups, _) => "Units".into(),
        _ => o.caption.clone(),
    };

    let parts: &[usize] = match o.column { Column::Nett => &[2], Column::Both => &[0, 1, 2], Column::Gross => &[0], Column::Returns => &[1] };
    let last = parts[parts.len() - 1];
    let [qty_heads, amount_heads] = HEADS[!form.sale as usize];
    let both = !matches!(f.show, Show::Main | Show::Alt);
    let parties = form.list.parties();

    let first = match form.list { List::Items => "Item Details", List::ItemGroups => "Item Group Name", List::Parties => "Account Name", List::PartyGroups => "Party Group Name" };
    let address = o.address && form.list == List::Parties;
    let gstin = o.gstin && form.list == List::Parties;
    let mut columns = vec![(first, false)];
    if address {
        columns.push(("Address", false));
    }
    if gstin {
        columns.push(("GSTIN", false));
    }
    if !parties {
        columns.push(("Unit", false));
    }
    columns.extend(parts.iter().map(|p| (qty_heads[*p], true)));
    if parties {
        columns.push(("Unit", false));
    }
    if both {
        columns.extend([("Alt. Unit", false), ("Alt. Qty.", true)]);
    }
    if o.values {
        columns.extend(parts.iter().map(|p| (amount_heads[*p], true)));
        columns.push(("Avg. Price", true));
    }
    if o.gst {
        columns.push(("GST Amt.", true));
    }
    if o.vouchers {
        columns.push(("No. of Vchs.", true));
    }

    let cells = |name: String, account: Option<i64>, unit: String, s: &Sum, total: bool| {
        let blank = parties && !total;
        let qty = |v: i128| if blank && v == 0 { String::new() } else { money::qty(money::whole(v)) };
        let rupees = |v: i64| if blank && v == 0 { String::new() } else { money::money(v) };
        let account = account.and_then(|id| accounts.get(&id));
        let mut c = vec![name];
        if address {
            c.push(account.map_or_else(String::new, |a| a.address.clone()));
        }
        if gstin {
            c.push(account.map_or_else(String::new, |a| a.gstin.clone()));
        }
        if !parties {
            c.push(unit.clone());
        }
        let mixed = form.list == List::Items && total && unit.is_empty();
        c.extend(parts.iter().map(|p| if mixed { String::new() } else { qty(part(s.qty, *p)) }));
        if parties {
            c.push(unit);
        }
        if both {
            let none = s.alts.is_empty() || total && form.list == List::Items && s.alts.len() > 1;
            c.extend([one_of(&s.alts), if none { String::new() } else { qty(part(s.alt, last)) }]);
        }
        if o.values {
            c.extend(parts.iter().map(|p| rupees(part(s.amount, *p))));
            c.push(if mixed { String::new() } else { rupees(average(s, last)) });
        }
        if o.gst {
            c.push(rupees(part(s.tax, last)));
        }
        if o.vouchers {
            c.push(if total { String::new() } else { s.vouchers.len().to_string() });
        }
        c
    };

    let mut t = Table::new(report.title(), &columns);
    t.period = asked.join("      ");
    let mut rows: Vec<(&str, i64, &Sum)> = sums.iter().map(|(id, s)| (shown.get(id).map_or("", String::as_str), *id, s)).collect();
    rows.sort_by_key(|r| (r.0.to_lowercase(), r.1));
    let mut total = Sum::default();
    let mut all_units = BTreeSet::new();
    for (name, id, s) in rows {
        let link = match form.list { List::Items => Link::Item(id), List::Parties => Link::Ledger(id), _ => Link::None };
        t.add(link, cells(name.into(), (form.list == List::Parties).then_some(id), unit_of(s), s, false));
        for at in 0..2 {
            total.qty[at] += s.qty[at];
            total.alt[at] += s.alt[at];
            total.amount[at] += s.amount[at];
            total.tax[at] += s.tax[at];
        }
        total.alts.extend(s.alts.iter().cloned());
        all_units.insert(unit_of(s));
    }
    let unit = match form.list {
        List::Items if all_units.len() > 1 => String::new(),
        List::Items => all_units.first().cloned().unwrap_or_default(),
        _ => unit_of(&total),
    };
    let price = average(&total, last);
    t.total(cells("Total".into(), None, unit, &total, true));
    if o.values && parties {
        let mut c = vec![String::new(); columns.len()];
        c[0] = format!("Total Avg. Price : {}", money::money(price));
        t.total(c);
    }
    Ok(t)
}

fn average(s: &Sum, which: usize) -> i64 {
    money::ratio(part(s.amount, which) as i128, 1000, money::whole(part(s.qty, which)) as i128) as i64
}
