use crate::db::{save_refs, Db};
use crate::voucher::{self, Draft, Entry};
use crate::{e2s, money, Res};
use chrono::NaiveDate;
use rusqlite::{params, Connection};

pub const WAITING: i64 = 2;

pub const NO_BANK: &str = "Bank Account is missing in this PDC voucher.";

#[derive(Clone, Debug)]
pub struct Waiting {
    pub id: i64,
    pub bank_id: i64,
    pub bank: String,
    pub on: NaiveDate,
    pub date: NaiveDate,
    pub vtype: String,
    pub number: String,
    pub account: String,
    pub amount: i64,
    pub narration: String,
}

pub fn check(db: &Db, d: &Draft) -> Res<()> {
    let Some(on) = d.pdc else { return Ok(()) };
    if !d.tds.is_empty() || d.deposit.is_some() {
        return Err("TDS cannot be entered on a post dated cheque".into());
    }
    let mut bank = false;
    for e in &d.entries {
        bank |= db.is_bank(e.account_id)?;
    }
    if !bank {
        return Err(NO_BANK.into());
    }
    if on < d.date {
        return Err("The PDC Date cannot be before the voucher date".into());
    }
    Ok(())
}

pub fn hold(tx: &Connection, id: i64, d: &Draft, on: NaiveDate, entries: &[Entry], bills: &[(i64, i64)]) -> Res<()> {
    save_refs(tx, Some(id), 0, &[])?;
    tx.execute("UPDATE voucher SET cancelled=? WHERE id=?", params![WAITING, id]).map_err(e2s)?;
    tx.execute("INSERT INTO pdc(voucher_id,date) VALUES(?,?)", params![id, money::iso(on)]).map_err(e2s)?;
    for (n, e) in entries.iter().enumerate() {
        tx.execute("INSERT INTO pdc_entry(voucher_id,line,account_id,amount,note) VALUES(?,?,?,?,?)", params![id, n as i64, e.account_id, e.amount, e.note.trim()]).map_err(e2s)?;
    }
    for (bill, amount) in bills {
        tx.execute("INSERT INTO pdc_bill(voucher_id,bill_id,amount) VALUES(?,?,?)", params![id, bill, amount]).map_err(e2s)?;
    }
    for r in &d.new_refs {
        tx.execute("INSERT INTO pdc_ref(voucher_id,party_id,side,number,due,amount) VALUES(?,?,?,?,?,?)", params![id, r.party_id, r.side, r.number, r.due.map(money::iso).unwrap_or_default(), r.amount]).map_err(e2s)?;
    }
    Ok(())
}

pub fn read(db: &Db, d: &mut Draft) -> Res<()> {
    let on: String = db.conn.query_row("SELECT date FROM pdc WHERE voucher_id=?", [d.id], |r| r.get(0)).map_err(e2s)?;
    d.pdc = Some(money::from_iso(&on));
    let mut s = db.conn.prepare("SELECT account_id,amount,note FROM pdc_entry WHERE voucher_id=? ORDER BY line").map_err(e2s)?;
    let r = s.query_map([d.id], |r| Ok(Entry { account_id: r.get(0)?, amount: r.get(1)?, note: r.get(2)? })).map_err(e2s)?;
    d.entries = r.collect::<Result<_, _>>().map_err(e2s)?;
    let mut s = db.conn.prepare("SELECT bill_id,amount FROM pdc_bill WHERE voucher_id=? ORDER BY rowid").map_err(e2s)?;
    let r = s.query_map([d.id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e2s)?;
    d.bills = r.collect::<Result<_, _>>().map_err(e2s)?;
    let mut s = db.conn.prepare("SELECT party_id,side,number,due,amount FROM pdc_ref WHERE voucher_id=? ORDER BY rowid").map_err(e2s)?;
    let date = d.date;
    let r = s
        .query_map([d.id], |r| {
            let due: String = r.get(3)?;
            Ok(crate::db::BillRef { party_id: r.get(0)?, side: r.get(1)?, number: r.get(2)?, date, due: (!due.is_empty()).then(|| money::from_iso(&due)), amount: r.get(4)? })
        })
        .map_err(e2s)?;
    d.new_refs = r.collect::<Result<_, _>>().map_err(e2s)?;
    Ok(())
}

pub fn any(db: &Db) -> bool {
    db.conn.query_row("SELECT EXISTS(SELECT 1 FROM pdc)", [], |r| r.get(0)).unwrap_or(false)
}

pub fn waiting(db: &Db) -> Res<Vec<Waiting>> {
    let mut s = db.conn.prepare("SELECT v.id,v.vtype,v.number,v.date,p.date,v.narration FROM pdc p JOIN voucher v ON v.id=p.voucher_id ORDER BY p.date,v.id").map_err(e2s)?;
    let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get(5)?))).map_err(e2s)?;
    let heads: Vec<(i64, String, String, String, String, String)> = r.collect::<Result<_, _>>().map_err(e2s)?;
    let accounts = db.accounts()?;
    let name = |id: i64| accounts.iter().find(|a| a.id == id).map_or(String::new(), |a| a.name.clone());
    let mut out = vec![];
    for (id, vtype, number, date, on, narration) in heads {
        let mut s = db.conn.prepare_cached("SELECT account_id,amount FROM pdc_entry WHERE voucher_id=? ORDER BY line").map_err(e2s)?;
        let r = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e2s)?;
        let lines: Vec<(i64, i64)> = r.collect::<Result<_, _>>().map_err(e2s)?;
        let mut bank = None;
        for l in &lines {
            if bank.is_none() && db.is_bank(l.0)? {
                bank = Some(*l);
            }
        }
        let bank = bank.ok_or(NO_BANK)?;
        let other = lines.iter().find(|l| l.0 != bank.0).map_or(0, |l| l.0);
        out.push(Waiting { id, bank_id: bank.0, bank: name(bank.0), on: money::from_iso(&on), date: money::from_iso(&date), vtype, number, account: name(other), amount: bank.1, narration });
    }
    Ok(out)
}

pub fn regularize(db: &mut Db, id: i64, retain: bool) -> Res<()> {
    let mut d = voucher::load(db, id)?;
    let on = d.pdc.take().ok_or("This cheque is no longer waiting")?;
    if !retain {
        d.date = on;
    }
    voucher::save(db, &d)?;
    Ok(())
}
