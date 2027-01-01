use crate::db::{audit, Db};
use crate::voucher::{unfrozen, Entry, Kind, VType};
use crate::{e2s, money, Res};
use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Key {
    #[default]
    None,
    Part(i64, i64),
    Old(i64),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum By {
    #[default]
    Name,
    Alias,
    Print,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Options {
    pub status: Option<NaiveDate>,
    pub by: By,
    pub narration: bool,
    pub behind: Option<(i64, bool)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub of: usize,
    pub line: Option<usize>,
    pub account: i64,
    pub amount: i64,
    pub note: String,
}

pub fn parts(vtype: VType, all: &[Entry], of: usize) -> Vec<Part> {
    let bank = &all[of];
    let against: Vec<usize> = (0..all.len()).filter(|&i| all[i].account_id != bank.account_id && all[i].amount.signum() == -bank.amount.signum()).collect();
    if vtype.kind() == Kind::Accounting && !against.is_empty() && against.iter().map(|&i| all[i].amount).sum::<i64>() == -bank.amount {
        return against.into_iter().map(|i| Part { of, line: Some(i), account: all[i].account_id, amount: -all[i].amount, note: all[i].note.clone() }).collect();
    }
    let largest = against.into_iter().rev().max_by_key(|&i| all[i].amount.abs());
    vec![Part { of, line: None, account: largest.map_or(0, |i| all[i].account_id), amount: bank.amount, note: bank.note.clone() }]
}

#[derive(Clone, Debug)]
pub struct Item {
    pub key: Key,
    pub voucher: i64,
    pub account: i64,
    pub date: NaiveDate,
    pub number: String,
    pub vtype: Option<VType>,
    pub other: i64,
    pub amount: i64,
    pub whole: i64,
    pub note: String,
    pub cleared: Option<NaiveDate>,
}

impl Item {
    pub fn open(&self, on: NaiveDate) -> bool {
        self.cleared.is_none_or(|c| c > on)
    }
    pub fn behind(&self, from: NaiveDate, to: NaiveDate, before: bool) -> bool {
        let old = self.vtype.is_none();
        if before { old || self.date < from } else { !old && self.date >= from && self.date <= to }
    }
}

fn date_of(s: &str) -> Option<NaiveDate> {
    (!s.is_empty()).then(|| money::from_iso(s))
}

struct Posted {
    vtype: VType,
    ids: Vec<i64>,
    entries: Vec<Entry>,
}

impl Posted {
    fn key(&self, p: &Part) -> (i64, i64) {
        (self.ids[p.of], p.line.map_or(0, |i| self.ids[i]))
    }
}

fn posted(conn: &Connection, voucher: i64) -> Res<Posted> {
    let code: String = conn.prepare_cached("SELECT vtype FROM voucher WHERE id=?").map_err(e2s)?.query_row([voucher], |r| r.get(0)).optional().map_err(e2s)?.unwrap_or_default();
    let mut s = conn.prepare_cached("SELECT id,account_id,amount,note FROM entry WHERE voucher_id=? ORDER BY line").map_err(e2s)?;
    let r = s.query_map([voucher], |r| Ok((r.get(0)?, Entry { account_id: r.get(1)?, amount: r.get(2)?, note: r.get(3)? }))).map_err(e2s)?;
    let (ids, entries) = r.collect::<Result<Vec<(i64, Entry)>, _>>().map_err(e2s)?.into_iter().unzip();
    Ok(Posted { vtype: if voucher == 0 { VType::Journal } else { VType::from_code(&code)? }, ids, entries })
}

fn dates(conn: &Connection, filter: &str, id: i64) -> Res<HashMap<(i64, i64), String>> {
    let mut s = conn.prepare(&format!("SELECT c.entry_id,coalesce(c.other_id,0),c.cleared FROM clearing c JOIN entry e ON e.id=c.entry_id WHERE e.{filter}=?")).map_err(e2s)?;
    let r = s.query_map([id], |r| Ok(((r.get(0)?, r.get(1)?), r.get(2)?))).map_err(e2s)?;
    r.collect::<Result<_, _>>().map_err(e2s)
}

pub fn book(db: &Db, account: i64) -> Res<Vec<Item>> {
    let _read = if db.conn.is_autocommit() { Some(db.conn.unchecked_transaction().map_err(e2s)?) } else { None };
    let mut s = db.conn.prepare("SELECT id,date,number,other_id,amount,note,cleared FROM old_cheque WHERE account_id=? ORDER BY date,id").map_err(e2s)?;
    let r = s
        .query_map([account], |r| {
            Ok(Item {
                key: Key::Old(r.get(0)?), voucher: 0, account, date: money::from_iso(&r.get::<_, String>(1)?), number: r.get(2)?, vtype: None,
                other: r.get(3)?, amount: r.get(4)?, whole: 0, note: r.get(5)?, cleared: date_of(&r.get::<_, String>(6)?),
            })
        })
        .map_err(e2s)?;
    let mut out: Vec<Item> = r.collect::<Result<_, _>>().map_err(e2s)?;
    let cleared = dates(&db.conn, "account_id", account)?;
    let mut s = db.conn.prepare("SELECT id,date,number FROM voucher WHERE id IN (SELECT voucher_id FROM entry WHERE account_id=?) ORDER BY date,id").map_err(e2s)?;
    let r = s.query_map([account], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e2s)?;
    for v in r.collect::<Result<Vec<(i64, String, String)>, _>>().map_err(e2s)? {
        let (voucher, date, number) = v;
        let p = posted(&db.conn, voucher)?;
        for of in (0..p.entries.len()).filter(|&i| p.entries[i].account_id == account) {
            for part in parts(p.vtype, &p.entries, of) {
                let (entry, line) = p.key(&part);
                out.push(Item {
                    key: Key::Part(entry, line), voucher, account, date: money::from_iso(&date), number: number.clone(), vtype: Some(p.vtype),
                    other: part.account, amount: part.amount, whole: p.entries[of].amount, note: part.note, cleared: cleared.get(&(entry, line)).and_then(|d| date_of(d)),
                });
            }
        }
    }
    out.sort_by_key(|i| i.date);
    Ok(out)
}

pub fn find(db: &Db, key: Key) -> Res<(Item, Vec<Item>)> {
    let gone = || "This entry has changed. Press R to refresh the list".to_string();
    let (sql, id) = match key {
        Key::Part(entry, _) => ("SELECT account_id FROM entry WHERE id=?", entry),
        Key::Old(id) => ("SELECT account_id FROM old_cheque WHERE id=?", id),
        Key::None => return Err(gone()),
    };
    let account: i64 = db.conn.query_row(sql, [id], |r| r.get(0)).optional().map_err(e2s)?.ok_or_else(gone)?;
    if !db.is_bank(account)? {
        let name: String = db.conn.query_row("SELECT name FROM account WHERE id=?", [account], |r| r.get(0)).map_err(e2s)?;
        return Err(format!("{name} is not a bank account"));
    }
    let all = book(db, account)?;
    let item = all.iter().find(|i| i.key == key).cloned().ok_or_else(gone)?;
    let same = all.into_iter().filter(|i| if item.voucher > 0 { i.voucher == item.voucher } else { i.key == key }).collect();
    Ok((item, same))
}

pub fn clear(db: &mut Db, key: Key, on: Option<NaiveDate>, whole: bool) -> Res<()> {
    let (item, same) = find(db, key)?;
    if let Some(d) = on.filter(|d| item.vtype.is_some() && *d < item.date) {
        return Err(format!("The clearing date {} cannot be before the voucher date {}", money::show_date(d), money::show_date(item.date)));
    }
    let bank: String = db.conn.query_row("SELECT name FROM account WHERE id=?", [item.account], |r| r.get(0)).map_err(e2s)?;
    let tx = db.conn.unchecked_transaction().map_err(e2s)?;
    let new = on.map(money::iso).unwrap_or_default();
    let shown = |d: Option<NaiveDate>| d.map_or("not cleared".into(), money::show_date);
    for i in same.into_iter().filter(|i| (i.key == key || (whole && (on.is_none() || i.cleared.is_none()))) && i.cleared != on) {
        for d in [i.cleared, on].into_iter().flatten() {
            unfrozen(db, d)?;
        }
        match i.key {
            Key::Old(id) => {
                tx.execute("UPDATE old_cheque SET cleared=? WHERE id=?", params![new, id]).map_err(e2s)?;
            }
            Key::Part(entry, line) => {
                tx.execute("DELETE FROM clearing WHERE entry_id=? AND coalesce(other_id,0)=?", [entry, line]).map_err(e2s)?;
                if on.is_some() {
                    tx.execute("INSERT INTO clearing VALUES(?,nullif(?,0),?)", params![entry, line, new]).map_err(e2s)?;
                }
            }
            Key::None => {}
        }
        audit(&tx, "Clear", "Bank Reconciliation", &format!("{bank} | {} | {} | {} => {}", i.number, money::drcr(i.amount), shown(i.cleared), shown(on)))?;
    }
    tx.commit().map_err(e2s)
}

type Cleared = (i64, i64, String);

type Held = Vec<(Part, String)>;

type Renamed = Vec<(String, String, String)>;

fn held(conn: &Connection, voucher: i64, banks: &BTreeSet<i64>) -> Res<(Vec<Entry>, Held)> {
    let p = posted(conn, voucher)?;
    let cleared = dates(conn, "voucher_id", voucher)?;
    let mut out = vec![];
    for of in 0..p.entries.len() {
        if !banks.contains(&p.entries[of].account_id) && !cleared.keys().any(|k| k.0 == p.ids[of]) {
            continue;
        }
        for part in parts(p.vtype, &p.entries, of) {
            let date = cleared.get(&p.key(&part)).cloned().unwrap_or_default();
            out.push((part, date));
        }
    }
    Ok((p.entries, out))
}

pub fn cleared(conn: &Connection, voucher: i64) -> Res<Vec<Cleared>> {
    let (entries, list) = held(conn, voucher, &BTreeSet::new())?;
    Ok(list.into_iter().filter(|x| !x.1.is_empty()).map(|(p, on)| (entries[p.of].account_id, p.amount, on)).collect())
}

fn bank_accounts(db: &Db) -> Res<BTreeSet<i64>> {
    let groups = db.bank_groups()?;
    Ok(db.accounts()?.into_iter().filter(|a| groups.contains(&a.group_id)).map(|a| a.id).collect())
}

pub fn carry(db: &Db, voucher: i64, vtype: VType, new: &[Entry], date: NaiveDate) -> Res<(Held, Vec<Cleared>, Renamed)> {
    let mut banks = bank_accounts(db)?;
    let (entries, old) = held(&db.conn, voucher, &banks)?;
    banks.extend(old.iter().filter(|x| !x.1.is_empty()).map(|x| entries[x.0.of].account_id));
    let now: Vec<Part> = (0..new.len()).filter(|&i| banks.contains(&new[i].account_id)).flat_map(|i| parts(vtype, new, i)).collect();
    let day = money::iso(date);
    let mut renamed = vec![];
    let mut from: Vec<Option<usize>> = vec![None; now.len()];
    let mut used = vec![false; old.len()];
    for by_note in [true, false] {
        for n in 0..now.len() {
            let want = (new[now[n].of].account_id, now[n].account, now[n].amount);
            let note = |p: &Part| by_note.then(|| p.note.trim().to_string());
            let same = |e: &[Entry], p: &Part, to: &Part| (e[p.of].account_id, p.account, p.amount) == want && note(p) == note(to);
            let olds: Vec<usize> = (0..old.len()).filter(|&i| !used[i] && same(&entries, &old[i].0, &now[n])).collect();
            let news: Vec<usize> = (0..now.len()).filter(|&i| from[i].is_none() && same(new, &now[i], &now[n])).collect();
            if olds.len() == news.len() || olds.windows(2).all(|w| old[w[0]].1 == old[w[1]].1) {
                for (o, n) in olds.into_iter().zip(news) {
                    (from[n], used[o]) = (Some(o), true);
                    let (a, b) = (old[o].0.note.trim(), now[n].note.trim());
                    if a != b && !a.is_empty() && old[o].1 >= day {
                        renamed.push((a.to_string(), b.to_string(), old[o].1.clone()));
                    }
                }
            }
        }
    }
    let keep = |i: usize| old[i].1 >= day;
    let lost = (0..old.len()).filter(|&i| !old[i].1.is_empty() && !(used[i] && keep(i))).map(|i| (entries[old[i].0.of].account_id, old[i].0.amount, old[i].1.clone())).collect();
    let dated = now.into_iter().zip(from).map(|(p, f)| (p, f.filter(|&i| keep(i)).map_or(String::new(), |i| old[i].1.clone()))).collect();
    Ok((dated, lost, renamed))
}

pub fn store(conn: &Connection, ids: &[i64], list: &[(Part, String)]) -> Res<()> {
    for (p, on) in list.iter().filter(|x| !x.1.is_empty()) {
        conn.execute("INSERT INTO clearing VALUES(?,?,?)", params![ids[p.of], p.line.map(|i| ids[i]), on]).map_err(e2s)?;
    }
    Ok(())
}

pub fn split_old_dates(conn: &Connection) -> Res<()> {
    let mut s = conn.prepare("SELECT id,voucher_id,cleared FROM entry WHERE cleared<>'' ORDER BY id").map_err(e2s)?;
    let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e2s)?;
    for (entry, voucher, on) in r.collect::<Result<Vec<(i64, i64, String)>, _>>().map_err(e2s)? {
        let p = posted(conn, voucher)?;
        let of = p.ids.iter().position(|i| *i == entry).ok_or("An entry was not found")?;
        let list: Held = parts(p.vtype, &p.entries, of).into_iter().map(|part| (part, on.clone())).collect();
        store(conn, &p.ids, &list)?;
    }
    Ok(())
}
