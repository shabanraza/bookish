use super::sheet::*;
use crate::db::Db;
use crate::reports::{Filter, Link, Table};
use crate::voucher::VType;
use crate::{money, pdc, Res};

pub fn ask_sheet(db: &Db) -> Res<Sheet> {
    let all = pdc::waiting(db)?;
    let from = db.company()?.books_from;
    let to = all.iter().map(|w| w.on).max().unwrap_or(from);
    let head = vec![
        Fld::new("bank", "Bank (blank for all)", K::Pick(Src::Bank)).at(10.0, 4.0, 160.0, 280.0),
        Fld::new("from", "PDC Start Date", K::Date).val(money::show_date(from)).at(10.0, 30.0, 160.0, 90.0),
        Fld::new("to", "PDC End Date", K::Date).val(money::show_date(to)).at(10.0, 56.0, 160.0, 90.0),
    ];
    Ok(Sheet::new(What::Pdc, "PDC Details", head, vec![]))
}

pub fn list_sheet(db: &Db, s: &Sheet) -> Res<Sheet> {
    let (from, to, bank) = (money::parse_date(s.text("from"))?, money::parse_date(s.text("to"))?, if s.text("bank").is_empty() { 0 } else { s.pick_id("bank") });
    let cols = vec![("Select", 55.0, K::YesNo), ("Bank Name", 170.0, K::Show), ("PDC Date", 90.0, K::Show), ("Type", 70.0, K::Show), ("Vch No.", 80.0, K::Show), ("Account", 220.0, K::Show), ("PDC Issued", 110.0, K::Show), ("PDC Receipt", 110.0, K::Show)];
    let mut g = Grid::new("", (8.0, 34.0), 16, cols);
    let cell = |t: String, id: i64| Cell { t, id, off: false };
    let rows: Vec<Line> = pdc::waiting(db)?
        .into_iter()
        .filter(|w| w.on >= from && w.on <= to && (bank == 0 || w.bank_id == bank))
        .map(|w| {
            let issued = w.vtype == VType::Payment.code();
            let sum = money::money(w.amount.abs());
            let kind = VType::from_code(&w.vtype).map_or_else(|_| w.vtype.clone(), |v| v.title().to_string());
            Line {
                c: vec![cell("N".into(), 0), cell(w.bank, w.id), cell(money::show_date(w.on), 0), cell(kind, 0), cell(w.number, 0), cell(w.account, 0), cell(if issued { sum.clone() } else { String::new() }, 0), cell(if issued { String::new() } else { sum }, 0)],
                ..Default::default()
            }
        })
        .collect();
    if rows.is_empty() {
        return Err("No post dated cheques between these dates".into());
    }
    g.rows = rows;
    let head = vec![Fld::new("retain", "Retain Voucher Date", K::YesNo).val("N").at(10.0, 4.0, 160.0, 40.0)];
    let mut out = Sheet::new(What::PdcList, "PDC Details", head, vec![g]);
    out.pos = Pos::Cell(0, 0, 0);
    Ok(out)
}

pub fn add_waiting(db: &Db, t: &mut Table, v: VType, f: &Filter) -> Res<()> {
    let total = t.rows.pop();
    for w in pdc::waiting(db)?.into_iter().filter(|w| w.vtype == v.code() && w.date >= f.from && w.date <= f.to) {
        let who = format!("PDC {}  {}", money::show_date(w.on), w.account);
        t.add(Link::Voucher(w.id), vec![money::show_date(w.date), v.title().to_string(), w.number, who, money::money(w.amount.abs()), w.narration]);
    }
    t.rows.extend(total);
    Ok(())
}

pub fn chosen(s: &Sheet) -> Vec<i64> {
    s.grids[0].rows.iter().filter(|r| r.c[0].t == "Y" && r.c[1].id > 0).map(|r| r.c[1].id).collect()
}
