use crate::db::{Account, Db};
use crate::profit::NameAs;
use crate::reports::{self, Filter, Link, Master, Report, Table};
use crate::{e2s, money, Res};
use chrono::NaiveDate;
use rusqlite::params;
use std::collections::BTreeMap;

struct Bill {
    date: NaiveDate,
    voucher: i64,
    kind: &'static str,
    number: String,
    amount: i64,
}

fn name(a: &Account, by: NameAs) -> &str {
    let other = match by { NameAs::Name => "", NameAs::Alias => &a.alias, NameAs::Print => &a.print_name };
    if other.trim().is_empty() { &a.name } else { other }
}

pub fn latest_date(db: &Db) -> Res<NaiveDate> {
    let last: Option<String> = db.conn.query_row("SELECT max(date) FROM voucher WHERE cancelled=0", [], |r| r.get(0)).map_err(e2s)?;
    match last {
        Some(d) => Ok(money::from_iso(&d)),
        None => Ok(db.company()?.books_from),
    }
}

fn entries(db: &Db, a: &Account, upto: NaiveDate, books: NaiveDate) -> Res<Vec<Bill>> {
    let mut out = vec![];
    if a.opening != 0 && books <= upto {
        out.push(Bill { date: books, voucher: 0, kind: "OpBl", number: String::new(), amount: a.opening });
    }
    let mut s = db.conn.prepare_cached("SELECT v.id,v.date,v.vtype,v.number,v.ref_no,sum(e.amount) FROM entry e JOIN voucher v ON v.id=e.voucher_id WHERE e.account_id=?1 AND v.date<=?2 AND v.cancelled=0 GROUP BY v.id ORDER BY v.date,v.id").map_err(e2s)?;
    let r = s
        .query_map(params![a.id, money::iso(upto)], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, i64>(5)?)))
        .map_err(e2s)?;
    for x in r {
        let (voucher, date, vtype, number, ref_no, amount) = x.map_err(e2s)?;
        let kind = reports::short_type(crate::voucher::VType::from_code(&vtype).ok());
        let number = match kind {
            "Sale" => number,
            "Purc" if ref_no.trim().is_empty() => number,
            "Purc" => ref_no,
            _ => String::new(),
        };
        out.push(Bill { date: money::from_iso(&date), voucher, kind, number, amount });
    }
    Ok(out)
}

fn pending(mut all: Vec<Bill>, sign: i64) -> Vec<(Bill, i64)> {
    if all.iter().map(|b| b.amount).sum::<i64>() * sign <= 0 {
        return vec![];
    }
    let mut paid: i64 = all.iter().map(|b| (-b.amount * sign).max(0)).sum();
    all.retain(|b| b.amount * sign > 0);
    all.into_iter()
        .filter_map(|b| {
            let full = b.amount.abs();
            let used = paid.min(full);
            paid -= used;
            (full > used).then_some((b, full - used))
        })
        .collect()
}

fn parties(db: &Db, only: i64, by: NameAs) -> Res<Vec<Account>> {
    let mut groups = db.group_tree("Sundry Debtors")?;
    groups.extend(db.group_tree("Sundry Creditors")?);
    let mut accounts: Vec<Account> = db.accounts()?.into_iter().filter(|a| if only != 0 { a.id == only } else { groups.contains(&a.group_id) }).collect();
    accounts.sort_by_key(|a| name(a, by).to_lowercase());
    Ok(accounts)
}

const AGES: [&str; 6] = ["( 0 - 30 ) Days", "( 31 - 60 ) Days", "( 61 - 90 ) Days", "( 91 - 120 ) Days", "( 121 - 150 ) Days", "(>= 151) Days"];

pub fn ageing(db: &Db, f: &Filter, report: Report) -> Res<Table> {
    let recv = matches!(report, Report::FifoAgeReceivable | Report::FifoAgeReceivableGroups);
    let grouped = matches!(report, Report::FifoAgeReceivableGroups | Report::FifoAgePayableGroups);
    let one = f.account != 0 && !grouped;
    let mut columns = vec![(if grouped { "Group" } else { "Party Details" }, false), ("Closing Amt", true)];
    columns.extend(AGES.map(|n| (n, true)));
    let mut t = Table::new(report.title(), &columns[usize::from(one)..]);
    let by = f.analysis.accounts;
    let books = db.company()?.books_from;
    let groups: BTreeMap<i64, String> = db.groups()?.into_iter().map(|g| (g.id, g.name)).collect();
    let mut rows: Vec<(String, Link, [i64; 6])> = vec![];
    for a in parties(db, if grouped { 0 } else { f.account }, by)? {
        let open = pending(entries(db, &a, f.to, books)?, if recv { 1 } else { -1 });
        if open.is_empty() {
            continue;
        }
        let mut ages = [0; 6];
        for (b, due) in open {
            ages[reports::slab((f.to - b.date).num_days(), AGES.len())] += due;
        }
        if !grouped {
            rows.push((name(&a, by).to_string(), Link::Pending(a.id, recv), ages));
            continue;
        }
        let group = groups.get(&a.group_id).cloned().unwrap_or_default();
        match rows.iter_mut().find(|r| r.0 == group) {
            Some(r) => r.2.iter_mut().zip(ages).for_each(|(x, y)| *x += y),
            None => rows.push((group, Link::default(), ages)),
        }
    }
    if grouped {
        rows.sort_by_key(|r| r.0.to_lowercase());
    }
    let mut all = [0; 6];
    let mut names = vec![];
    for (who, link, ages) in rows {
        all.iter_mut().zip(ages).for_each(|(x, y)| *x += y);
        names.push(who.clone());
        let mut row = vec![who, money::money(ages.iter().sum())];
        row.extend(ages.map(money::money_blank));
        t.add(link, row[usize::from(one)..].to_vec());
    }
    let mut foot = vec![String::new(), money::money(all.iter().sum())];
    foot.extend(all.map(money::money));
    t.total(foot[usize::from(one)..].to_vec());
    let who = match (one, grouped) {
        (true, _) => format!("Account : {}", names.first().cloned().unwrap_or_default()),
        (false, true) => "All Account Groups".into(),
        (false, false) => "All Accounts".into(),
    };
    t.period = format!("{who}      Account Status as on : {}", money::show_date(f.to));
    Ok(t)
}

pub fn run(db: &Db, f: &Filter, report: Report) -> Res<Table> {
    let recv = matches!(report, Report::FifoReceivable | Report::FifoReceivableSummary);
    let summary = matches!(report, Report::FifoReceivableSummary | Report::FifoPayableSummary);
    let one = f.account != 0 && !summary;
    let columns: &[(&'static str, bool)] = if summary {
        &[("Account", false), ("Pending Amt", true)]
    } else {
        &[("Account", false), ("Date", false), ("Type", false), ("Bill No.", false), ("Bill Amt.", true), ("Pending Amt", true), ("Days", true)]
    };
    let mut t = Table::new(report.title(), &columns[usize::from(one)..]);
    let by = f.analysis.accounts;
    let accounts = parties(db, f.account, by)?;
    t.period = format!("Status as On : {}", money::show_date(f.to));
    if one {
        if let Some(a) = accounts.first() {
            t.period = format!("Account : {}   {}", name(a, by), t.period);
        }
    }
    let books = db.company()?.books_from;
    let cell = |v: i64| money::money_blank(v);
    let (mut bills, mut total) = (0, 0);
    for a in &accounts {
        let open = pending(entries(db, a, f.to, books)?, if recv { 1 } else { -1 });
        if open.is_empty() {
            continue;
        }
        let sum: i64 = open.iter().map(|x| x.1).sum();
        total += sum;
        if summary {
            t.add(Link::Ledger(a.id), vec![name(a, by).into(), money::money(sum)]);
            continue;
        }
        if !one && !t.rows.is_empty() {
            t.add(Link::default(), vec![String::new(); 7]);
        }
        let mut billed = 0;
        for (n, (b, due)) in open.into_iter().enumerate() {
            let amount = if b.voucher == 0 { 0 } else { b.amount.abs() };
            billed += amount;
            let days = (f.to - b.date).num_days();
            let who = if n == 0 { name(a, by).to_string() } else { String::new() };
            let row = [who, money::show_date(b.date), b.kind.into(), b.number, cell(amount), money::money(due), if days > 0 { days.to_string() } else { String::new() }];
            let link = if b.voucher > 0 { Link::Voucher(b.voucher) } else { Link::Master(Master::Account, a.id) };
            t.add(link, row[usize::from(one)..].to_vec());
        }
        bills += billed;
        if !one {
            t.total(vec![String::new(), String::new(), String::new(), "Total".into(), cell(billed), money::money(sum), String::new()]);
        }
    }
    let foot: &[String] = &if summary { [String::new(), money::money(total)].to_vec() } else { [String::new(), String::new(), String::new(), String::new(), cell(bills), money::money(total), String::new()].to_vec() };
    t.total(foot[usize::from(one)..].to_vec());
    Ok(t)
}
