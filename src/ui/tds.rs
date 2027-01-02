use super::sheet::*;
use super::Cmd;
use crate::db::{Account, Db};
use crate::tds::{self, Deposit, Offer, Ref, PAYEES, QUARTERS};
use crate::voucher::{Draft, VType};
use crate::{money, Res};
use chrono::{Datelike, NaiveDate};

fn m(t: &str) -> i64 {
    money::parse_money(t).unwrap_or(0)
}

fn hidden(key: &'static str, t: impl Into<String>) -> Fld {
    let mut f = Fld::new(key, "", K::Show).val(t);
    f.off = true;
    f
}

fn number(s: &Sheet, key: &str) -> i64 {
    s.text(key).parse().unwrap_or(0)
}

fn cell(t: impl Into<String>, id: i64, off: bool) -> Cell {
    Cell { t: t.into(), id, off }
}

fn shown(values: Vec<String>) -> Line {
    Line { c: values.into_iter().map(|v| cell(v, 0, true)).collect(), ..Default::default() }
}

fn fixed(names: &[&str]) -> K {
    K::Pick(Src::Fixed(names.iter().zip(1..).map(|(n, i)| (i, n.to_string(), String::new())).collect()))
}

fn listed(list: Vec<(i64, String)>) -> K {
    K::Pick(Src::Fixed(list.into_iter().map(|x| (x.0, x.1, String::new())).collect()))
}

struct Line3 {
    offer: Offer,
    category: i64,
    base: i64,
    gross: i64,
}

fn applied(s: &Sheet, party: i64) -> bool {
    s.tds.iter().any(|r| r.party_id == party && s.grids[0].rows.iter().any(|x| x.c[1].id == r.duty_id && m(&x.c[3].t) > 0))
}

fn line_moved(s: &Sheet, party: i64) -> bool {
    let refs: Vec<&Ref> = s.tds.iter().filter(|r| r.party_id == party).collect();
    let Some(first) = refs.first() else { return false };
    let net = first.gross - refs.iter().map(|r| r.total()).sum::<i64>();
    !applied(s, party) && s.grids[0].rows.iter().any(|x| x.c[1].id == party && m(&x.c[3].t) == net)
}

pub fn check_lines(s: &Sheet) -> Res<()> {
    if s.tds.iter().any(|r| line_moved(s, r.party_id)) {
        return Err("The TDS line was changed. Put the TDS account back, or remove that line with F9 and enter the full amount for the party".into());
    }
    Ok(())
}

pub fn skip(s: &mut Sheet, row: usize) {
    if let Some(l) = s.grids[0].rows.get(row) {
        s.tds_asked.push((l.c[1].id, m(&l.c[3].t)));
    }
}

fn line_offer(db: &Db, s: &Sheet, row: usize) -> Res<Option<Line3>> {
    if s.what != What::Voucher(VType::Journal) || !db.option("tds") {
        return Ok(None);
    }
    let Some(l) = s.grids[0].rows.get(row) else { return Ok(None) };
    let (party, gross) = (l.c[1].id, m(&l.c[3].t));
    if party == 0 || l.c[1].t.is_empty() || gross <= 0 || applied(s, party) || line_moved(s, party) {
        return Ok(None);
    }
    let accounts = db.accounts()?;
    let category_of = |id: i64| accounts.iter().find(|a| a.id == id).map_or(0, tds::expense_category);
    let debits: Vec<(i64, i64)> = s.grids[0].rows.iter().filter(|r| !r.c[1].t.is_empty() && m(&r.c[2].t) > 0).map(|r| (category_of(r.c[1].id), m(&r.c[2].t))).filter(|x| x.0 > 0).collect();
    let Some(&(category, _)) = debits.first() else { return Ok(None) };
    let spent: i64 = debits.iter().filter(|x| x.0 == category).map(|x| x.1).sum();
    let used: i64 = s.tds.iter().filter(|r| r.category_id == category && r.party_id != party && r.source_id == 0 && applied(s, r.party_id)).map(|r| r.amount).sum();
    let base = (spent - used).min(gross);
    if base <= 0 {
        return Ok(None);
    }
    let offer = tds::offer(db, party, category, base, money::parse_date(s.text("date"))?, s.id, false)?;
    Ok(offer.filter(|o| o.tax > 0).map(|offer| Line3 { offer, category, base, gross }))
}

pub fn question(db: &Db, s: &mut Sheet, row: usize) -> Res<Option<(String, bool)>> {
    let Some(Line3 { offer: o, gross, .. }) = line_offer(db, s, row)? else { return Ok(None) };
    let key = (s.grids[0].rows[row].c[1].id, gross);
    if s.tds_asked.contains(&key) {
        return Ok(None);
    }
    let text = format!(
        "Threshold Limit for {} ( PAN - {} ) is Rs. {}\nExpense amount incurred with {} including this voucher is Rs. {}\nThreshold Limit is being crossed ? {}\n\nCalculate TDS for Current Voucher ?",
        o.party, o.pan, money::money(o.threshold), o.party, money::money(o.incurred), if o.crossed { "YES" } else { "NO" }
    );
    Ok(Some((text, o.crossed)))
}

pub fn calc_sheet(db: &Db, s: &Sheet, row: usize, enter: bool) -> Res<Sheet> {
    let Line3 { offer, category, base, gross } = line_offer(db, s, row)?.ok_or("There is no TDS to calculate on this line")?;
    let duty = offer.refs[0].duty_id;
    let list = tds::duty_accounts(db)?;
    let name = list.iter().find(|a| a.0 == duty).map_or(String::new(), |a| a.1.clone());
    let vch = if s.text("no").is_empty() { &s.next_no } else { s.text("no") };
    let line = |key, y| Fld::new(key, "", K::Show).at(10.0, y, 600.0, 0.0);
    let head = vec![
        Fld::new("acc", "TDS Account Name", listed(list)).pick(duty, name).at(10.0, 4.0, 260.0, 320.0),
        Fld::new("prev", "Include Previous Expense Vouchers Also", K::YesNo).val("N").at(10.0, 30.0, 260.0, 60.0),
        line("rate", 192.0), line("party_line", 214.0), line("duty_line", 236.0),
        hidden("party", s.grids[0].rows[row].c[1].id.to_string()), hidden("category", category.to_string()), hidden("base", base.to_string()), hidden("gross", gross.to_string()),
        hidden("date", s.text("date")), hidden("voucher", s.id.to_string()), hidden("vch", vch), hidden("row", row.to_string()), hidden("enter", if enter { "Y" } else { "N" }),
    ];
    let grid = Grid::new("", (10.0, 58.0), 5, vec![("Vch. No", 90.0, K::Show), ("Exp. Date", 100.0, K::Show), ("Vchtype", 90.0, K::Show), ("Expense Amt", 120.0, K::Show), ("TDS Amt", 110.0, K::Show), ("Sur Amt", 90.0, K::Show)]);
    let mut out = Sheet::new(What::TdsCalc, "TDS Calculation", head, vec![grid]);
    calc_refresh(db, &mut out)?;
    Ok(out)
}

pub fn calc_refresh(db: &Db, s: &mut Sheet) -> Res<()> {
    let date = money::parse_date(s.text("date"))?;
    let o = tds::offer(db, number(s, "party"), number(s, "category"), number(s, "base"), date, number(s, "voucher"), s.yes("prev"))?.ok_or("TDS does not apply to this party now")?;
    let duty = s.pick_id("acc");
    let mut refs = o.refs.clone();
    for r in &mut refs {
        r.duty_id = duty;
    }
    refs[0].gross = number(s, "gross");
    let current = (s.text("vch").to_string(), VType::Journal.title().to_string());
    s.grids[0].rows = refs.iter().zip(std::iter::once(&current).chain(&o.earlier)).map(|(r, v)| {
        shown(vec![v.0.clone(), money::show_date(r.on), v.1.clone(), money::money(r.amount), money::money(r.tds), money::money(r.sur)])
    }).collect();
    let lines = [
        ("rate", format!("TDS Rate - {} % ({})", money::pct(o.rate), o.note)),
        ("party_line", format!("{} A/c to be Credited for Rs. {}", o.party, money::money(number(s, "gross") - o.tax))),
        ("duty_line", format!("TDS Duty A/c to be Credited for Rs. {}", money::money(o.tax))),
    ];
    for (key, text) in lines {
        s.head.iter_mut().filter(|f| f.key == key).for_each(|f| f.label = text.clone());
    }
    s.tds = refs;
    Ok(())
}

pub fn calc_result(s: &Sheet) -> Res<Cmd> {
    if s.tds.iter().map(Ref::total).sum::<i64>() >= number(s, "gross") {
        return Err("The TDS is not less than the amount of this voucher, so it cannot be posted".into());
    }
    Ok(Cmd::TdsPost(s.tds.clone(), number(s, "row") as usize, s.yes("enter")))
}

pub fn post(db: &Db, s: &mut Sheet, refs: Vec<Ref>, row: usize) -> Res<()> {
    let Some(first) = refs.first() else { return Ok(()) };
    let (party, duty, gross) = (first.party_id, first.duty_id, first.gross);
    let total: i64 = refs.iter().map(Ref::total).sum();
    let name = db.accounts()?.into_iter().find(|a| a.id == duty).map(|a| a.name).ok_or("Choose the TDS account")?;
    s.grids[0].rows[row].c[3].t = money::money(gross - total);
    let line = Line { c: vec![cell("C", 2, false), cell(name, duty, false), cell("", 0, true), cell(money::money(total), 0, false), cell("", 0, false)], ..Default::default() };
    s.grids[0].rows.insert(row + 1, line);
    s.tds.retain(|r| r.party_id != party);
    s.tds.extend(refs);
    s.dirty = true;
    Ok(())
}

pub fn strip(s: &mut Sheet) {
    let refs = std::mem::take(&mut s.tds);
    (s.deposit, s.tds_seen) = (None, false);
    s.tds_asked.clear();
    let mut done: Vec<i64> = vec![];
    for r in &refs {
        if done.contains(&r.party_id) {
            continue;
        }
        done.push(r.party_id);
        let total: i64 = refs.iter().filter(|x| x.party_id == r.party_id).map(Ref::total).sum();
        let rows = &mut s.grids[0].rows;
        let Some(duty) = rows.iter().position(|x| x.c[1].id == r.duty_id && m(&x.c[3].t) == total) else { continue };
        let Some(party) = rows.iter().position(|x| x.c[1].id == r.party_id && m(&x.c[3].t) > 0) else { continue };
        rows[party].c[3].t = money::money(m(&rows[party].c[3].t) + total);
        rows.remove(duty);
    }
}

pub fn refs_sheet(db: &Db, s: &Sheet) -> Res<Sheet> {
    let categories = tds::categories(db)?;
    let mut names: Vec<&str> = s.tds.iter().filter_map(|r| categories.iter().find(|c| c.id == r.category_id)).map(|c| c.name.as_str()).collect();
    names.dedup();
    let show = |key, label, value: String, y| Fld::new(key, label, K::Show).val(value).at(10.0, y, 170.0, 330.0);
    let head = vec![
        show("applicable", "TDS Applicable", "Y".into(), 4.0),
        show("lower", "Lower Rate Applicable", "N".into(), 28.0),
        show("category", "TDS Category", names.join(", "), 52.0),
    ];
    let mut g = Grid::new("", (10.0, 82.0), 5, vec![("Ref. No.", 100.0, K::Upper), ("Expense Amt", 110.0, K::Show), ("TDS Ded. On", 100.0, K::Show), ("Expense Date", 100.0, K::Show), ("TDS%", 60.0, K::Show), ("TDS Amt", 100.0, K::Show), ("Sur.%", 60.0, K::Show), ("Sur. Amt", 80.0, K::Show), ("Total Tax", 100.0, K::Show)]);
    let on = s.text("date").to_string();
    g.rows = s.tds.iter().map(|r| {
        let mut c = vec![cell(r.ref_no.clone(), 0, false)];
        c.extend([money::money(r.amount), on.clone(), money::show_date(r.on), money::pct(r.rate), money::money(r.tds), money::pct(r.sur_rate), money::money(r.sur), money::money(r.total())].map(|v| cell(v, 0, true)));
        Line { c, ..Default::default() }
    }).collect();
    let mut out = Sheet::new(What::TdsRefs, "TDS Deduction Details", head, vec![g]);
    out.pos = Pos::Cell(0, 0, 0);
    Ok(out)
}

pub fn refs_result(s: &Sheet) -> Res<Cmd> {
    let list: Vec<String> = s.grids[0].rows.iter().filter(|r| !r.c[1].t.is_empty()).map(|r| r.c[0].t.trim().to_string()).collect();
    if list.iter().any(String::is_empty) {
        return Err(tds::NO_REF.into());
    }
    Ok(Cmd::TdsRefs(list))
}

fn quarter(d: NaiveDate) -> i64 {
    ((d.month() as i64 + 8) % 12) / 3 + 1
}

pub fn deposit_sheet(db: &Db, s: &Sheet, d: &Draft) -> Res<Option<Sheet>> {
    if d.vtype != VType::Payment {
        return Ok(None);
    }
    let duties = tds::duty_accounts(db)?;
    let Some(duty) = d.entries.iter().find(|e| e.amount > 0 && duties.iter().any(|x| x.0 == e.account_id)).map(|e| e.account_id) else { return Ok(None) };
    let open = tds::pending(db, duty, d.date, d.id)?;
    let old = s.deposit.clone();
    if open.is_empty() {
        return Ok(None);
    }
    let categories: Vec<(i64, String)> = tds::categories(db)?.into_iter().filter(|c| open.iter().any(|r| r.category_id == c.id)).map(|c| (c.id, c.name)).collect();
    let chosen = old.as_ref().map(|p| p.category_id).filter(|id| categories.iter().any(|c| c.0 == *id)).or_else(|| categories.iter().map(|c| c.0).find(|id| open.iter().any(|r| r.category_id == *id && r.duty_id == duty))).unwrap_or(0);
    let name = categories.iter().find(|c| c.0 == chosen).map_or(String::new(), |c| c.1.clone());
    let p = old.unwrap_or_else(|| Deposit { quarter: quarter(open[0].on), on: d.date, ..Default::default() });
    let bank = db.accounts()?.into_iter().find(|a| a.id == p.bank_id).map_or(String::new(), |a| a.name);
    let q = (p.quarter - 1).clamp(0, 3);
    let blank = |v: i64| money::money_blank(v);
    let field = |key, label, k, x: f32, y: f32, w: f32| Fld::new(key, label, k).at(x, y, 190.0, w);
    let head = vec![
        field("cat", "TDS Category", listed(categories), 10.0, 4.0, 330.0).pick(chosen, name),
        field("quarter", "Payment for the Quarter Ended", fixed(&QUARTERS), 10.0, 30.0, 80.0).pick(q + 1, QUARTERS[q as usize]),
        field("interest", "Interest", K::Money, 10.0, 216.0, 120.0).val(blank(p.interest)),
        field("penalty", "Penalty", K::Money, 10.0, 242.0, 120.0).val(blank(p.penalty)),
        field("ondate", "Date of Tax Deposited", K::Date, 10.0, 268.0, 120.0).val(money::show_date(p.on)),
        field("challan", "Challan No.", K::Text, 10.0, 294.0, 200.0).val(p.challan.clone()),
        field("cheque", "Cheque No.", K::Text, 10.0, 320.0, 200.0).val(p.cheque.clone()),
        field("dated", "Dated", K::Date, 10.0, 346.0, 120.0).val(p.cheque_date.map(money::show_date).unwrap_or_default()),
        field("bank", "Bank Where Tax Deposited", K::Pick(Src::Bank), 10.0, 372.0, 330.0).pick(p.bank_id, bank),
        field("bsr", "BSR Code", K::Text, 10.0, 398.0, 200.0).val(p.bsr.clone()),
        field("nett", "Nett Amount", K::Show, 10.0, 424.0, 140.0),
        hidden("duty", duty.to_string()), hidden("upto", money::show_date(d.date)), hidden("voucher", d.id.to_string()),
    ];
    let grid = Grid::new("", (10.0, 60.0), 6, vec![("Tick", 50.0, K::YesNo), ("Ref No", 100.0, K::Show), ("Amt. Credited", 130.0, K::Show), ("Credit On", 100.0, K::Show), ("TDS Amt", 100.0, K::Show), ("Sur. Amt", 80.0, K::Show), ("Total Amt", 110.0, K::Show)]);
    let mut out = Sheet::new(What::Deposit, "Adjust TDS References", head, vec![grid]);
    deposit_rows(db, &mut out, &p.refs)?;
    Ok(Some(out))
}

fn deposit_rows(db: &Db, s: &mut Sheet, ticked: &[i64]) -> Res<()> {
    let open = tds::pending(db, number(s, "duty"), money::parse_date(s.text("upto"))?, number(s, "voucher"))?;
    let category = s.pick_id("cat");
    let mut rows = vec![];
    for r in open.iter().filter(|r| r.category_id == category) {
        let mut c = vec![cell(if ticked.contains(&r.id) { "Y" } else { "N" }, 0, false), cell(r.ref_no.clone(), r.id, true)];
        c.extend([money::money(r.amount), money::show_date(tds::deducted_on(db, r.id)?), money::money(r.tds), money::money(r.sur), money::money(r.total())].map(|v| cell(v, 0, true)));
        rows.push(Line { c, ..Default::default() });
    }
    s.grids[0].rows = rows;
    deposit_total(s);
    Ok(())
}

fn ticked(s: &Sheet) -> impl Iterator<Item = &Line> {
    s.grids[0].rows.iter().filter(|r| r.c[1].id > 0 && r.c[0].t == "Y")
}

fn deposit_total(s: &mut Sheet) {
    let total = ticked(s).map(|r| m(&r.c[6].t)).sum::<i64>() + m(s.text("interest")) + m(s.text("penalty"));
    s.set("nett", 0, money::money(total));
}

pub fn deposit_changed(db: &Db, s: &mut Sheet) -> Res<()> {
    match s.pos {
        Pos::Head(i) if s.head[i].key == "cat" => deposit_rows(db, s, &[])?,
        Pos::Head(i) if s.head[i].key == "bank" => {
            let alias = db.accounts()?.into_iter().find(|a| a.id == s.pick_id("bank")).map_or(String::new(), |a| a.alias);
            s.set("bsr", 0, alias);
        }
        _ => {}
    }
    deposit_total(s);
    Ok(())
}

pub fn deposit_result(s: &Sheet) -> Res<Cmd> {
    let refs: Vec<i64> = ticked(s).map(|r| r.c[1].id).collect();
    if refs.is_empty() {
        return Ok(Cmd::Deposit(None));
    }
    if s.pick_id("bank") == 0 {
        return Err(tds::NO_BANK.into());
    }
    let dated = s.text("dated");
    Ok(Cmd::Deposit(Some(Deposit {
        category_id: s.pick_id("cat"), quarter: s.pick_id("quarter"), interest: m(s.text("interest")), penalty: m(s.text("penalty")), on: money::parse_date(s.text("ondate"))?,
        challan: s.text("challan").into(), cheque: s.text("cheque").into(), cheque_date: if dated.is_empty() { None } else { Some(money::parse_date(dated)?) },
        bank_id: s.pick_id("bank"), bsr: s.text("bsr").into(), refs,
    })))
}

pub fn account_sheet(db: &Db, s: &Sheet) -> Res<Option<Sheet>> {
    if !db.option("tds") {
        return Ok(None);
    }
    let group = s.pick_id("group");
    let under = |name: &str| -> Res<bool> { Ok(db.group_tree(name)?.contains(&group)) };
    let old = db.accounts()?.into_iter().find(|a| a.id == s.id).map_or_else(Default::default, |a: Account| a.extra);
    let value = |key: &str| s.tds_info.iter().find(|x| x.0 == key).map(|x| x.1.clone()).or_else(|| old.get(key).cloned()).unwrap_or_default();
    let yes = |key: &str| if value(key) == "Y" { "Y" } else { "N" };
    let field = |key, label, k, y: f32, w: f32| Fld::new(key, label, k).at(14.0, y, 250.0, w);
    let name = {
        let t = s.text("name").trim();
        t.to_string()
    };
    if under("Sundry Creditors")? {
        let payee = value("tds_payee").parse::<usize>().ok().filter(|n| *n < PAYEES.len());
        let mut kind = field("tds_payee", "Payee Category", fixed(&PAYEES), 34.0, 220.0);
        if let Some(n) = payee {
            kind = kind.pick(n as i64 + 1, PAYEES[n]);
        }
        kind.off = yes("tds_booking") != "Y";
        let head = vec![
            field("tds_booking", "TDS on Expense Booking", K::YesNo, 8.0, 40.0).val(yes("tds_booking")),
            kind,
            field("tds_noreturn", "Income Tax Return Not Filed", K::YesNo, 60.0, 40.0).val(yes("tds_noreturn")),
            field("tds_115bac", "Taxation applicable u/s 115BAC", K::YesNo, 86.0, 40.0).val(yes("tds_115bac")),
        ];
        return Ok(Some(Sheet::new(What::TdsParty, &format!("TDS/TCS Info. for Acc. - {name}"), head, vec![])));
    }
    if under("Expenses (Direct/Mfg.)")? || under("Expenses (Indirect/Admn.)")? {
        let id: i64 = value("tds_cat").parse().unwrap_or(0);
        let chosen = tds::categories(db)?.into_iter().find(|c| c.id == id);
        let on = chosen.is_some();
        let mut category = field("tds_cat", "TDS Category", K::Pick(Src::TdsCategory), 34.0, 320.0);
        if let Some(c) = chosen {
            category = category.pick(c.id, c.name);
        }
        category.off = !on;
        let head = vec![field("tds_on", "TDS on Expense", K::YesNo, 8.0, 40.0).val(if on { "Y" } else { "N" }), category];
        return Ok(Some(Sheet::new(What::TdsExpense, &format!("TDS Information for Account - {name}"), head, vec![])));
    }
    Ok(None)
}

pub fn account_toggle(s: &mut Sheet) {
    let (switch, field) = if s.what == What::TdsParty { ("tds_booking", "tds_payee") } else { ("tds_on", "tds_cat") };
    let off = !s.yes(switch);
    s.head.iter_mut().filter(|f| f.key == field).for_each(|f| f.off = off);
}

pub fn account_result(s: &Sheet) -> Res<Cmd> {
    let text = |key: &str| s.text(key).to_string();
    if s.what == What::TdsExpense {
        if !s.yes("tds_on") {
            return Ok(Cmd::TdsInfo(vec![("tds_cat", String::new())]));
        }
        if s.pick_id("tds_cat") == 0 {
            return Err("Choose the TDS Category".into());
        }
        return Ok(Cmd::TdsInfo(vec![("tds_cat", s.pick_id("tds_cat").to_string())]));
    }
    let mut payee = String::new();
    if s.yes("tds_booking") {
        if s.pick_id("tds_payee") == 0 {
            return Err("Choose the Payee Category".into());
        }
        payee = (s.pick_id("tds_payee") - 1).to_string();
    }
    Ok(Cmd::TdsInfo(vec![("tds_booking", text("tds_booking")), ("tds_payee", payee), ("tds_noreturn", text("tds_noreturn")), ("tds_115bac", text("tds_115bac"))]))
}

pub fn report_fields(pending: bool, selected: bool, one: bool, from: NaiveDate, to: NaiveDate) -> Vec<Fld> {
    let mut head = vec![];
    if selected {
        head.push(Fld::new("category", "TDS Category", K::Pick(Src::TdsCategory)));
    }
    if one {
        head.push(Fld::new("account", "Deductee", K::Pick(Src::Party)));
    }
    head.push(Fld::new("from", "Starting Date", K::Date).val(money::show_date(from)));
    head.push(Fld::new("to", "Ending Date", K::Date).val(money::show_date(to)));
    head.push(Fld::new("status", "Status as on", K::Date).val(money::show_date(to)));
    for (n, f) in head.iter_mut().enumerate() {
        f.at = (14.0, 8.0 + n as f32 * 26.0, 200.0, 320.0);
    }
    head.push(hidden("pending", if pending { "Y" } else { "N" }));
    head
}

pub fn report_shown(s: &Sheet) -> Res<tds::Shown> {
    if s.f("status").is_none() {
        return Ok(Default::default());
    }
    for (key, what) in [("category", "TDS Category"), ("account", "Deductee")] {
        if s.f(key).is_some() && s.pick_id(key) == 0 {
            return Err(format!("Choose the {what}"));
        }
    }
    Ok(tds::Shown { category: s.pick_id("category"), deductee: s.pick_id("account"), pending: s.yes("pending"), status: Some(money::parse_date(s.text("status"))?) })
}
