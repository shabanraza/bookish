use super::sheet::*;
use super::Cmd;
use crate::alarms::{self, About, Alarm};
use crate::batch::{self, Batch, Shown, Who as BatchWho};
use crate::serial;
use crate::tds;
use crate::analysis::{Form, Goods, List, Who};
use crate::import::Kind as Import;
use crate::bank::Key as BankKey;
use crate::backup::{Plan, DAYS};
use crate::db::{category_key, price_list_option, state_name, Account, AltUnit, BillRef, Bom, Company, Db, Item, Level, OldCheque, Rules, Series, Simple, Sundry, TaxCategory, ON_ALT, ON_BOTH, ON_MAIN, UNIT_ALT, MANUAL};
use crate::reports::{Master, Numbers, Report, Show};
use crate::voucher::{self, Draft, Entry, Kind, Transport, VType, TAX_TYPES};
use crate::{money, print, Res};
use chrono::{Datelike, NaiveDate};

pub const FEATURES: [(&str, &str); 12] =
    [("quotation", "Sales Quotation Required ?"), ("orders", "Order Processing Required ?"), ("challan", "Challan Required ?"), ("godown", "Maintain Multiple Material Centres ?"), ("brs", "Bank Reconciliation"), ("altunit", "Alternate Unit of Items"), ("batch", "Batch-wise Details"), ("serial", "Serial No.-wise Details"), ("tds", "Enable TDS Reporting"), ("pdc", "Post Dated Cheques (Payment/Receipt)"), ("pricelist_sale", "Multiple Price List for Items (Sales)"), ("pricelist_purc", "Multiple Price List for Items (Purchase)")];
const CATEGORIES: [(bool, &str); 2] = [(true, "Price Category for Sale (A - Z)"), (false, "Price Category for Purchase (A - Z)")];

const SALE_W: [f32; 5] = [330.0, 80.0, 70.0, 110.0, 130.0];

fn fixed(v: &[&str]) -> Src {
    Src::Fixed(v.iter().enumerate().map(|(i, s)| (i as i64 + 1, s.to_string(), String::new())).collect())
}

fn item_grid(title: &'static str, y: f32, show: usize) -> Grid {
    Grid::new(title, (8.0, y), show, vec![
        ("Item", SALE_W[0], K::Pick(Src::Item)), ("Qty.", SALE_W[1], K::Qty), ("Unit", SALE_W[2], K::Show), ("Price (Rs.)", SALE_W[3], K::Money), ("Amount (Rs.)", SALE_W[4], K::Show),
    ])
}

pub fn main_godown(db: &Db) -> Res<(i64, String)> {
    db.simple(Simple::Godown)?.into_iter().next().ok_or("No material centre".into())
}

pub fn single_entry(v: VType) -> bool {
    matches!(v, VType::Payment | VType::Receipt)
}

pub fn voucher_sheet(db: &Db, v: VType, date: NaiveDate) -> Res<Sheet> {
    let mut series = Fld::new("series", "Series", K::Pick(Src::Series(v))).pick(0, "Main").at(8.0, 0.0, 48.0, 96.0);
    series.skip = db.series(v)?.is_empty();
    let mut head = vec![series, Fld::new("date", "Date", K::Date).val(money::show_date(date)).at(156.0, 0.0, 36.0, 86.0), Fld::new("no", "Vch No.", K::Show).at(334.0, 0.0, 54.0, 130.0).skip()];
    let mut grids = vec![];
    match v.kind() {
        Kind::Invoice | Kind::Document => {
            let sale = v.is_sale();
            head.push(Fld::new("stype", if sale { "Sale Type" } else { "Purc. Type" }, K::Pick(Src::TaxType(sale))).pick(14, "Local-ItemWise").at(524.0, 0.0, 74.0, 190.0));
            head.push(Fld::new("party", "Party", K::Pick(Src::Party)).at(8.0, 24.0, 74.0, 380.0));
            grids.push(item_grid("", 94.0, 9));
            grids.push(Grid::new("", (308.0, 332.0), 5, vec![("Bill Sundry", 240.0, K::Pick(Src::Sundry)), ("@", 70.0, K::Pct), ("Amount (Rs.)", 110.0, K::Money)]));
        }
        Kind::Accounting if single_entry(v) => {
            if db.option("pdc") || crate::pdc::any(db) {
                head.push(Fld::new("pdctype", "Type", K::Pick(fixed(&["Regular", "PDC"]))).pick(1, "Regular").at(524.0, 0.0, 74.0, 100.0));
                let mut on = Fld::new("pdcdate", "PDC Date", K::Date).at(524.0, 24.0, 74.0, 100.0);
                on.skip = true;
                head.push(on);
            }
            head.push(Fld::new("mode", if v == VType::Receipt { "Receipt Mode" } else { "Payment Mode" }, K::Pick(Src::CashBank)).at(8.0, 24.0, 100.0, 300.0));
            grids.push(Grid::new("", (8.0, 94.0), 14, vec![("Account", 370.0, K::Pick(Src::Account)), ("Amount (Rs.)", 130.0, K::Money), ("Short Narration", 280.0, K::Text)]));
        }
        Kind::Accounting => {
            grids.push(Grid::new("", (8.0, 94.0), 14, vec![
                ("D/C", 40.0, K::Pick(fixed(&["D", "C"]))), ("Account", 300.0, K::Pick(Src::Account)), ("Debit (Rs.)", 115.0, K::Money), ("Credit (Rs.)", 115.0, K::Money), ("Short Narration", 210.0, K::Text),
            ]));
        }
        Kind::Stock if v == VType::PhysicalStock => {
            grids.push(Grid::new("", (8.0, 94.0), 14, vec![("Item", 380.0, K::Pick(Src::Item)), ("Physical Stock", 130.0, K::Qty), ("Book Stock", 130.0, K::Show), ("Difference", 130.0, K::Show)]));
        }
        Kind::Stock if v == VType::StockTransfer => grids.push(item_grid("", 94.0, 13)),
        Kind::Stock => {
            if v != VType::StockJournal {
                head.push(Fld::new("bom", "BOM Name", K::Pick(Src::Bom)).at(516.0, 0.0, 82.0, 200.0));
            }
            grids.push(item_grid("Items Generated", 92.0, 6));
            grids.push(item_grid("Items Consumed", 290.0, 6));
        }
    }
    if db.option("altunit") {
        for g in &mut grids {
            for c in g.cols.iter_mut().filter(|c| c.0 == "Unit") {
                c.2 = K::Pick(Src::LineUnit);
            }
        }
    }
    let g = main_godown(db)?;
    let multi = db.option("godown") || v == VType::StockTransfer;
    if multi && v.kind() != Kind::Accounting {
        head.push(Fld::new("godown", if v == VType::StockTransfer { "From Centre" } else { "Mat. Centre" }, K::Pick(Src::Simple(Simple::Godown))).pick(g.0, g.1).at(516.0, 24.0, 82.0, 190.0));
    }
    if v == VType::StockTransfer {
        head.push(Fld::new("godown2", "To Centre", K::Pick(Src::Simple(Simple::Godown))).at(516.0, 47.0, 82.0, 190.0));
    }
    head.push(Fld::new("narr", "Narration", K::Text).at(8.0, 68.0, 74.0, 640.0));
    let mut s = Sheet::new(What::Voucher(v), &format!("Add {} Voucher", v.title()), head, grids);
    recalc(db, &mut s)?;
    Ok(s)
}

fn cell_text(s: &Sheet, g: usize, r: usize, c: usize) -> &str {
    s.grids[g].rows.get(r).map_or("", |x| x.c[c].t.as_str())
}
fn m(t: &str) -> i64 {
    money::parse_money(t).unwrap_or(0)
}
fn q(t: &str) -> i64 {
    money::parse_qty(t).unwrap_or(0)
}

pub fn counter_start(db: &Db, s: &mut Sheet, today: NaiveDate) -> Res<()> {
    let Some(party) = db.counter(s.pick_id("series")) else { return Ok(()) };
    s.taxed = true;
    s.set("date", 0, money::show_date(today));
    let at = |s: &Sheet, key: &str| s.head.iter().position(|f| f.key == key).map(Pos::Head);
    if let (Some(a), Some(p)) = (db.accounts()?.into_iter().find(|a| a.id == party), at(s, "party")) {
        s.pos = p;
        commit(Some(db), s, "", Some((a.id, a.name, String::new())))?;
        for f in s.head.iter_mut().filter(|f| matches!(f.key, "party" | "narr")) {
            f.skip = true;
        }
    }
    s.pos = at(s, "stype").unwrap_or(s.pos);
    s.dirty = false;
    recalc(db, s)
}

pub fn counter_pick(db: &Db, s: &mut Sheet) -> Res<Option<usize>> {
    let (What::Voucher(VType::Sales), Pos::Cell(0, r, 0)) = (&s.what, s.pos) else { return Ok(None) };
    let row = &s.grids[0].rows[r];
    if row.c[0].id <= 0 || !row.c[1].t.is_empty() || db.counter(s.pick_id("series")).is_none() {
        return Ok(None);
    }
    s.grids[0].rows[r].c[1].t = "1".into();
    s.pos = Pos::Cell(0, r, 1);
    recalc(db, s)?;
    Ok((needs_batches(db, s)?.is_none() && needs_serials(db, s)?.is_none()).then_some(r))
}

pub fn date_of(s: &Sheet) -> Res<NaiveDate> {
    money::parse_date(s.text("date"))
}

fn item_lines(s: &Sheet, v: VType) -> Vec<voucher::Line> {
    let grids = s.grids.iter().take(if v.kind() == Kind::Stock { 2 } else { 1 }).enumerate();
    grids.flat_map(|(g, grid)| grid.rows.iter().filter(|r| !r.c[0].t.is_empty()).map(move |r| (g, r))).map(|(g, r)| voucher::Line {
        item_id: r.c[0].id,
        qty: if g == 1 { -q(&r.c[1].t) } else { q(&r.c[1].t) },
        rate: r.rate,
        disc: r.disc,
        tax: if v.has_party() && (s.taxed || !manual_tax(v, s.text("stype"))) { voucher::tax_rate(s.text("stype"), r.item_tax) } else { 0 },
        alt: r.alt,
    }).collect()
}

fn line_batches(s: &Sheet) -> Vec<Vec<Batch>> {
    let v: Vec<Vec<Batch>> = s.grids[0].rows.iter().filter(|r| !r.c[0].t.is_empty()).map(|r| r.batches.clone()).collect();
    if v.iter().all(Vec::is_empty) { vec![] } else { v }
}

fn line_serials(s: &Sheet) -> Vec<Vec<String>> {
    let v: Vec<Vec<String>> = s.grids[0].rows.iter().filter(|r| !r.c[0].t.is_empty()).map(|r| r.serials.clone()).collect();
    if v.iter().all(Vec::is_empty) { vec![] } else { v }
}

fn alarm_draft(db: &Db, s: &Sheet, v: VType) -> Res<Draft> {
    let mut d = Draft::new(v, date_of(s)?);
    (d.id, d.source_id, d.party_id, d.lines) = (s.id, s.source, s.pick_id("party"), item_lines(s, v));
    let godown = s.pick_id("godown");
    d.godown_id = if godown > 0 { godown } else { main_godown(db)?.0 };
    Ok(d)
}

fn at_number(s: &Sheet) -> bool {
    matches!((&s.what, s.pos), (What::Voucher(_), Pos::Head(i)) if s.head[i].key == "no" && s.head[i].k != K::Show)
}

fn number_alarm(db: &Db, s: &Sheet) -> Res<Option<Alarm>> {
    let What::Voucher(v) = s.what else { return Ok(None) };
    let number = s.text("no").trim();
    if s.id > 0 && voucher::load(db, s.id)?.number == number {
        return Ok(None);
    }
    Ok(voucher::number_problem(db, v, s.pick_id("series"), number, date_of(s)?, s.id)?.map(|(text, block)| Alarm { about: About::Number, text, block }))
}

fn number_now(s: &Sheet) -> Option<(i64, String, String)> {
    Some((s.pick_id("series"), s.text("no").trim().to_string(), money::fy_label(date_of(s).ok()?)))
}

pub fn number_open(s: &Sheet) -> bool {
    at_number(s) && s.number_seen != number_now(s)
}

pub fn number_passed(s: &mut Sheet) {
    if at_number(s) {
        s.number_seen = number_now(s);
    }
}

pub fn number_missed(db: &Db, s: &mut Sheet) -> Res<bool> {
    if s.number_seen == number_now(s) {
        return Ok(false);
    }
    s.alarm = number_alarm(db, s)?;
    if s.alarm.is_some() {
        s.pos = s.head.iter().position(|f| f.key == "no").map_or(s.pos, Pos::Head);
    }
    Ok(s.alarm.is_some())
}

fn number_field(db: &Db, s: &mut Sheet, v: VType) -> Res<()> {
    let typed = db.numbering(v, s.pick_id("series"))?.kind == MANUAL;
    let new = s.id == 0;
    if let Some(f) = s.head.iter_mut().find(|f| f.key == "no") {
        (f.k, f.skip) = (if typed { K::Text } else { K::Show }, !typed);
        if new && !typed {
            f.t.clear();
        }
    }
    s.next_no = if new && !typed { voucher::next_number(&db.conn, v, date_of(s)?, s.pick_id("series"))?.1 } else { String::new() };
    Ok(())
}

pub fn transport_sheet(db: &Db, s: &Sheet) -> Res<Sheet> {
    let t = s.transport.clone().unwrap_or_default();
    let name = db.transporters()?.into_iter().find(|x| x.0 == t.transporter_id).map_or(String::new(), |x| x.1);
    let date = t.grdate.map_or_else(|| s.text("date").to_string(), money::show_date);
    let mut add = Fld::new("add", "", K::Button).val("Add New").at(440.0, 4.0, 0.0, 90.0);
    add.skip = true;
    let head = vec![
        Fld::new("transporter", "Transport", K::Pick(Src::Transporter)).pick(t.transporter_id, name).at(10.0, 4.0, 110.0, 300.0),
        add,
        Fld::new("grno", "GR/RR No.", K::Upper).val(t.grno).at(10.0, 30.0, 110.0, 150.0),
        Fld::new("grdate", "GR/RR Date", K::Date).val(date).at(290.0, 30.0, 110.0, 130.0),
        Fld::new("vehicle", "Vehicle No.", K::Upper).val(t.vehicle).at(10.0, 56.0, 110.0, 150.0),
        Fld::new("station", "Station", K::Text).val(t.station).at(10.0, 82.0, 110.0, 150.0),
        Fld::new("pin", "PIN Code", K::Text).val(t.pin).at(290.0, 82.0, 110.0, 130.0),
    ];
    Ok(Sheet::new(What::Transport, "Transport Details", head, vec![]))
}

pub fn transporter_sheet(name: &str) -> Sheet {
    let head = vec![
        Fld::new("name", "Transporter Name", K::Text).val(name).at(10.0, 4.0, 170.0, 250.0),
        Fld::new("gstin", "Transporter ID/GSTIN", K::Upper).at(10.0, 30.0, 170.0, 250.0),
    ];
    Sheet::new(What::Transporter, "Transporter Details - Add", head, vec![])
}

pub fn cancel_sheet() -> Sheet {
    Sheet::new(What::CancelNote, "Cancellation Narration", vec![Fld::new("why", "Narration", K::Text).at(14.0, 14.0, 80.0, 330.0)], vec![])
}

pub fn cell_alarm(db: &Db, s: &Sheet, past_unit: bool) -> Res<Option<Alarm>> {
    if at_number(s) {
        return number_alarm(db, s);
    }
    let (What::Voucher(v), Pos::Cell(g, r, c)) = (&s.what, s.pos) else { return Ok(None) };
    let v = *v;
    if v.kind() == Kind::Accounting || g == 1 && v.kind() != Kind::Stock || !matches!(c, 1..=3) {
        return Ok(None);
    }
    let row = &s.grids[g].rows[r];
    if row.c[0].id == 0 {
        return Ok(None);
    }
    if c == 3 {
        if v != VType::Sales {
            return Ok(None);
        }
        let Some(i) = db.items()?.into_iter().find(|i| i.id == row.c[0].id) else { return Ok(None) };
        let l = voucher::Line { item_id: i.id, qty: 0, rate: row.rate, disc: row.disc, tax: 0, alt: row.alt };
        return Ok(alarms::price(db, v, &i, &l));
    }
    let asks_unit = s.grids[g].cols[2].2 == K::Pick(Src::LineUnit) && !row.c[2].off;
    if (if c == 2 { !asks_unit } else { asks_unit && !past_unit }) || alarms::blocks(db, "negstock").is_none() {
        return Ok(None);
    }
    let Some(i) = db.items()?.into_iter().find(|i| i.id == row.c[0].id) else { return Ok(None) };
    let mut a = alarms::stock(db, &alarm_draft(db, s, v)?, &i)?;
    if let (Some(a), true) = (&mut a, asks_unit) {
        a.text = format!("The stock of {} (in {}) is going negative.", i.name, row.c[2].t);
    }
    Ok(a)
}

pub fn party_alarm(db: &Db, s: &Sheet) -> Res<Option<Alarm>> {
    match s.what {
        What::Voucher(v) if v == VType::Sales => alarms::party(db, &alarm_draft(db, s, v)?),
        _ => Ok(None),
    }
}

pub fn not_allowed(db: &Db, s: &Sheet) -> Res<()> {
    let What::Voucher(v) = s.what else { return Ok(()) };
    if v.kind() == Kind::Accounting || alarms::eased(db) {
        return Ok(());
    }
    let d = alarm_draft(db, s, v)?;
    let items = db.items()?;
    let same_party = s.id > 0 && voucher::load(db, s.id).is_ok_and(|old| !old.cancelled && old.party_id == d.party_id && old.date == d.date);
    let mut all = vec![if same_party { None } else { alarms::party(db, &d)? }];
    for l in &d.lines {
        if let Some(i) = items.iter().find(|i| i.id == l.item_id) {
            all.push(alarms::price(db, v, i, l));
            all.push(alarms::stock(db, &d, i)?);
        }
    }
    match all.into_iter().flatten().find(|a| a.block) {
        Some(a) => Err(format!("{} The voucher cannot be saved like this", a.text.replace('\n', " "))),
        None => Ok(()),
    }
}

pub fn counter_sheet(db: &Db, v: VType, series: i64, name: &str) -> Res<Sheet> {
    let sales = v == VType::Sales;
    let invoice = format!("Print {} Invoice After Saving", if v.is_sale() { "Sales" } else { "Purchase" });
    let drive = format!("Save {} Invoice on Google Drive", if v.is_sale() { "Sales" } else { "Purchase" });
    let real = |key: &'static str, label: &str, k: K, val: &str| if sales { Fld::new(key, label, k).val(val) } else { Fld::new(key, label, K::Show) };
    let mut head = vec![
        real("transport", "Input Transport Details", K::YesNo, "Y").at(450.0, 24.0, 300.0, 30.0),
        real("pos", "Enable Advanced POS Data Entry", K::YesNo, "N").at(450.0, 497.0, 300.0, 30.0),
        Fld::new("posparty", "POS Default Party", K::Show).at(450.0, 521.0, 300.0, 170.0),
    ];
    let left: [(&str, &str, f32); 23] = [
        ("No. Of Optional Fields", "", 24.0), ("Add. Field With Item", "", 44.0), ("Name", "", 64.0),
        ("Item-wise Description", "", 91.0), ("Item-wise Discount", "Y", 111.0), ("Specify Discount Structure", "Simple Discount % of Amount", 131.0),
        ("Item-wise Markup", "", 151.0), ("Specify Markup Structure", "", 171.0), ("Separate Billing/Shipping Details", "", 193.0), ("Specify Key Field", "", 213.0),
        ("Input Item MRP", "", 235.0), ("Skip Item Quantity/Unit/Price", "N", 255.0), ("Items Sorting While Saving", "", 275.0), ("Set Default Date in Voucher as", "Last Vch. Date", 295.0),
        ("Enable Packing Details", "", 315.0), ("Package Weight Unit", "", 335.0), ("Zero Value Validation", "", 377.0),
        ("Filter value for Party dropdown", "", 404.0), ("Filter value for Item dropdown", "", 424.0),
        ("Prompt to 'Copy Voucher' after Saving", "", 477.0), ("Specify Target VchType", "", 497.0), ("Specify Series for Target VchType", "", 517.0),
        ("Grey settings are not available yet", "", 553.0),
    ];
    let right: [(&str, f32); 20] = [
        ("Auto Round off Final Amt.", 46.0), ("Print Accounts Voucher After Saving", 66.0), ("Print Inventory Voucher After Saving", 86.0),
        (&invoice, 106.0), ("Print Item Barcode After Saving", 126.0), ("Upload to BDEP After Saving", 146.0), ("Upload PDF to BDEP", 166.0),
        ("Select Format to upload PDF", 186.0), (&drive, 206.0), ("Select Format to upload", 226.0), ("Send SMS After Saving", 246.0),
        ("Send E-Mail After Saving", 266.0), ("Send Notification After Saving", 286.0), ("Enable Settlement Details", 332.0),
        ("Prompt for Image Saving in Database", 352.0), ("Vch. Image Folder", 372.0), ("Change Voucher Type Captions", 392.0),
        ("Long Name (to be shown during data entry)", 412.0), ("Short Name (to be shown in reports)", 432.0), ("Configure Standard POS Options", 545.0),
    ];
    head.extend(left.into_iter().map(|(label, val, y)| Fld::new("fixed", label, K::Show).val(val).at(10.0, y, 240.0, 200.0)));
    head.extend(right.into_iter().map(|(label, y)| Fld::new("fixed", label, K::Show).at(450.0, y, 300.0, 30.0)));
    for (key, id, text) in [("series", series, name), ("vtype", 0, v.code())] {
        let mut f = Fld::new(key, "", K::Show);
        (f.off, f.id, f.t) = (true, id, text.into());
        head.push(f);
    }
    for f in &mut head {
        f.at.1 *= 0.92;
    }
    let mut s = Sheet::new(What::Counter, "Voucher Series Configuration", head, vec![]);
    s.note = format!("Voucher Type - {}  :  Series - {name}", v.title());
    if sales {
        counter_load(db, &mut s)?;
    } else {
        s.pos = Pos::Head(0);
    }
    Ok(s)
}

fn counter_load(db: &Db, s: &mut Sheet) -> Res<()> {
    let saved = db.counter(s.pick_id("series"));
    let party = db.accounts()?.into_iter().find(|a| Some(a.id) == saved);
    s.set("pos", 0, if saved.is_some() { "Y" } else { "N" });
    s.set("transport", 0, if db.asks_transport(s.pick_id("series")) { "Y" } else { "N" });
    match party {
        Some(a) => s.set("posparty", a.id, a.name),
        None => s.set("posparty", 0, ""),
    }
    counter_toggle(s);
    Ok(())
}

pub fn counter_toggle(s: &mut Sheet) {
    if s.what != What::Counter {
        return;
    }
    let on = s.text("pos") == "Y";
    if let Some(f) = s.head.iter_mut().find(|f| f.key == "posparty") {
        f.k = if on { K::Pick(Src::Party) } else { K::Show };
    }
}

pub fn alarms_sheet(db: &Db) -> Sheet {
    let mut head: Vec<Fld> = vec![];
    let mut y = 28.0;
    for r in &alarms::ROWS {
        let f = match r.start {
            Some(_) => Fld::new(r.key, r.label, K::Alarm).val(alarms::LEVELS[alarms::setting(db, r.key)]),
            None => Fld::new(r.key, r.label, K::Show).val(alarms::NOT_YET),
        };
        head.push(f.at(10.0, y, 340.0, 360.0));
        y += 25.0;
    }
    y += 6.0;
    for (key, label, built) in alarms::TICKS {
        let f = if built { Fld::new(key, label, K::YesNo).val(if alarms::eased(db) { "Y" } else { "N" }) } else { Fld::new(key, label, K::Show).val(alarms::NOT_YET) };
        head.push(f.at(10.0, y, 400.0, if built { 40.0 } else { 300.0 }));
        y += 25.0;
    }
    let mut s = Sheet::new(What::Alarms, "Warning Alarms", head, vec![]);
    let how = "Click a circle, or use the Left and Right\nkeys. N, W and D also choose.\n\nNo Action asks nothing. Warning Only asks\nif you want to continue. Don't Allow stops\nthe entry.\n\nWhile the Superuser line is Y, Don't Allow\nonly warns. Put N there to really stop\nthe entry.\n\nGrey lines are not available yet.";
    s.info = vec![("How it works", how.into())];
    s
}

pub fn pdc_toggle(s: &mut Sheet) {
    let Some(at) = s.head.iter().position(|f| f.key == "pdcdate") else { return };
    let on = s.pick_id("pdctype") == 2;
    s.head[at].skip = !on;
    if !on {
        s.head[at].t.clear();
    } else if s.head[at].t.is_empty() {
        s.head[at].t = s.text("date").to_string();
    }
}

pub fn to_draft(db: &Db, s: &Sheet) -> Res<Draft> {
    let What::Voucher(v) = s.what else { return Err("Not a voucher".into()) };
    let mut d = Draft::new(v, date_of(s)?);
    d.id = s.id;
    d.series_id = s.pick_id("series");
    d.transport = s.transport.clone().filter(|_| v == VType::Sales);
    if s.f("pdctype").is_some() && s.pick_id("pdctype") == 2 {
        d.pdc = Some(money::parse_date(s.text("pdcdate"))?);
    }
    d.number = s.text("no").into();
    d.narration = s.text("narr").into();
    d.source_id = s.source;
    d.due_date = s.due;
    d.ref_no = s.ref_no.clone();
    d.ref_date = s.ref_date;
    if s.id > 0 || s.source > 0 {
        d.before_tax = s.before_tax.clone();
    }
    let godown = s.pick_id("godown");
    d.godown_id = if godown > 0 { godown } else { main_godown(db)?.0 };
    d.godown2_id = s.pick_id("godown2");
    match v.kind() {
        Kind::Accounting => {
            let mut sum = 0;
            for r in &s.grids[0].rows {
                let (acc, amount, note) = if single_entry(v) {
                    let a = m(&r.c[1].t);
                    (&r.c[0], if v == VType::Receipt { -a } else { a }, &r.c[2].t)
                } else {
                    (&r.c[1], m(&r.c[2].t) - m(&r.c[3].t), &r.c[4].t)
                };
                if acc.t.is_empty() && amount == 0 {
                    continue;
                }
                sum += amount;
                d.entries.push(Entry { account_id: acc.id, amount, note: note.clone() });
            }
            if single_entry(v) {
                if s.pick_id("mode") == 0 {
                    return Err("Select the cash or bank account".into());
                }
                if !d.entries.is_empty() {
                    d.entries.insert(0, Entry { account_id: s.pick_id("mode"), amount: -sum, note: String::new() });
                }
            }
            d.tds = s.tds.iter().filter(|r| d.entries.iter().any(|e| e.account_id == r.duty_id && e.amount < 0)).cloned().collect();
            if s.deposit.is_some() {
                let duties = tds::duty_accounts(db)?;
                d.deposit = s.deposit.clone().filter(|_| d.entries.iter().any(|e| e.amount > 0 && duties.iter().any(|x| x.0 == e.account_id)));
            }
            d.bills = s.adj.values().flatten().copied().collect();
            d.new_refs = s.refs.values().flatten().cloned().collect();
        }
        kind => {
            d.bills = invoice_key(s).and_then(|k| s.adj.get(&k).cloned()).unwrap_or_default();
            d.lines = item_lines(s, v);
            if batch::takes(v) {
                d.batches = line_batches(s);
                d.serials = line_serials(s);
            }
            for (g, grid) in s.grids.iter().enumerate() {
                if g == 1 && kind != Kind::Stock {
                    for r in grid.rows.iter().filter(|r| !r.c[0].t.is_empty() && !r.tax && !(r.auto && r.c[2].t.is_empty())) {
                        let sign = db.sundries()?.into_iter().find(|x| x.id == r.c[0].id).map_or(1, |x| x.sign);
                        d.sundries.push((r.c[0].id, sign * m(&r.c[2].t)));
                    }
                }
            }
        }
    }
    if v.has_party() {
        d.stype = s.text("stype").into();
        d.party_id = s.pick_id("party");
        let home = db.company()?.state;
        let state = db.accounts()?.into_iter().find(|a| a.id == d.party_id).map_or(String::new(), |a| a.state);
        d.place = match d.stype.split('-').next() {
            Some("Export") => "96".into(),
            _ if state.is_empty() => home,
            _ => state,
        };
    }
    voucher::resolve(db, &d)
}

pub fn from_draft(db: &Db, d: &Draft) -> Res<Sheet> {
    let mut s = voucher_sheet(db, d.vtype, d.date)?;
    (s.id, s.cancelled) = (d.id, d.cancelled);
    if d.id > 0 {
        s.title = format!("Modify {} Voucher", d.vtype.title());
        s.transport = d.transport.clone();
    }
    s.set("no", 0, d.number.clone());
    if d.series_id > 0 {
        s.set("series", d.series_id, db.series(d.vtype)?.into_iter().find(|x| x.id == d.series_id).map_or(String::new(), |x| x.name));
    }
    if d.id > 0 {
        if let Some(i) = s.head.iter().position(|f| f.key == "series") {
            s.head[i].skip = true;
            if s.pos == Pos::Head(i) {
                s.forward();
            }
        }
    }
    s.set("narr", 0, d.narration.clone());
    if let Some(on) = d.pdc {
        s.set("pdctype", 2, "PDC");
        s.set("pdcdate", 0, money::show_date(on));
        pdc_toggle(&mut s);
    }
    (s.source, s.due, s.ref_no, s.ref_date) = (d.source_id, d.due_date, d.ref_no.clone(), d.ref_date);
    s.before_tax = d.before_tax.clone();
    let accounts = db.accounts()?;
    let items = db.items()?;
    let name = |id: i64| accounts.iter().find(|a| a.id == id).map_or(String::new(), |a| a.name.clone());
    let centres = db.simple(Simple::Godown)?;
    let centre = |id: i64| centres.iter().find(|g| g.0 == id).map_or(String::new(), |g| g.1.clone());
    s.set("godown", d.godown_id, centre(d.godown_id));
    s.set("godown2", d.godown2_id, centre(d.godown2_id));
    if d.vtype.has_party() {
        s.set("party", d.party_id, name(d.party_id));
        s.set("stype", TAX_TYPES.iter().position(|t| *t == d.stype).map_or(0, |i| i as i64 + 1), d.stype.clone());
    }
    let cell = |t: String, id: i64| Cell { t, id, off: false };
    if d.vtype.kind() == Kind::Accounting {
        let single = single_entry(d.vtype);
        if d.entries.is_empty() {
            s.pos = Pos::Head(s.head.iter().position(|f| f.key == "date").unwrap_or(0));
        } else if single {
            let cb = db.cash_bank_groups()?;
            let side = if d.vtype == VType::Receipt { 1 } else { -1 };
            let is = |e: &Entry| e.amount.signum() == side && accounts.iter().any(|a| a.id == e.account_id && cb.contains(&a.group_id));
            if d.entries.iter().filter(|e| e.amount.signum() == side).count() != 1 || !d.entries.iter().any(is) {
                return Err("This voucher has more than one cash or bank line, so it cannot be opened here".into());
            }
            if let Some(e) = d.entries.iter().find(|e| is(e)) {
                s.set("mode", e.account_id, name(e.account_id));
            }
            s.grids[0].rows = d.entries.iter().filter(|e| e.amount.signum() != side)
                .map(|e| Line { c: vec![cell(name(e.account_id), e.account_id), cell(money::money(e.amount.abs()), 0), cell(e.note.clone(), 0)], ..Default::default() }).collect();
        } else {
            s.grids[0].rows = d.entries.iter().map(|e| {
                let dr = e.amount > 0;
                let mut l = Line { c: vec![cell(if dr { "D" } else { "C" }.into(), if dr { 1 } else { 2 }), cell(name(e.account_id), e.account_id), cell(money::money_blank(e.amount.max(0)), 0), cell(money::money_blank((-e.amount).max(0)), 0), cell(e.note.clone(), 0)], ..Default::default() };
                l.c[if dr { 3 } else { 2 }].off = true;
                l
            }).collect();
        }
        if d.id > 0 {
            (s.tds, s.deposit) = (d.tds.clone(), d.deposit.clone());
            s.tds_asked = d.entries.iter().filter(|e| e.amount < 0).map(|e| (e.account_id, -e.amount)).collect();
        }
        for (bill, amt) in &d.bills {
            let b = voucher::bill_info(db, *bill)?;
            s.adj.entry(b.party_id * b.side).or_default().push((*bill, *amt));
        }
        for r in &d.new_refs {
            s.refs.entry(-r.party_id * r.side).or_default().push(r.clone());
        }
    } else {
        for g in &mut s.grids {
            g.rows.clear();
        }
        for (n, l) in d.lines.iter().enumerate() {
            let g = usize::from(d.vtype.signed_lines() && l.qty < 0);
            let mut r = s.grids[g].blank();
            let i = items.iter().find(|i| i.id == l.item_id).ok_or("Item not found")?;
            r.c[0] = cell(i.name.clone(), i.id);
            r.c[1].t = money::qty(l.qty.abs());
            r.alt = l.alt;
            r.batches = d.batches.get(n).cloned().unwrap_or_default();
            r.serials = d.serials.get(n).cloned().unwrap_or_default();
            let kept = d.vtype.has_party() && voucher::tax_rate(&d.stype, -1) < 0 && (!manual_tax(d.vtype, &d.stype) || d.lines.iter().any(|l| l.tax > 0));
            (r.rate, r.disc, r.item_tax) = (l.rate, l.disc, if l.tax > 0 || kept { l.tax } else { i.tax });
            s.grids[g].rows.push(r);
        }
        if d.vtype.has_party() {
            s.taxed = d.lines.iter().any(|l| l.tax > 0);
            let heads = db.sundries()?;
            for (id, v) in &d.sundries {
                let mut r = s.grids[1].blank();
                r.c[0] = cell(heads.iter().find(|h| h.id == *id).map_or(String::new(), |h| h.name.clone()), *id);
                r.c[2].t = money::money(v.abs());
                s.grids[1].rows.push(r);
            }
            mark_rounding(db, d, &heads, &mut s.grids[1])?;
            if let Some(key) = invoice_key(&s) {
                s.adj.insert(key, d.bills.clone());
            }
        }
        for g in &mut s.grids {
            if g.rows.is_empty() {
                let b = g.blank();
                g.rows.push(b);
            }
        }
    }
    recalc(db, &mut s)?;
    Ok(s)
}

pub fn recalc(db: &Db, s: &mut Sheet) -> Res<()> {
    let What::Voucher(v) = s.what else { return Ok(()) };
    s.info.clear();
    let items = db.items()?;
    let units = db.simple(Simple::Unit)?;
    let on = date_of(s)?;
    s.note.clear();
    s.day = on.format("(%a)").to_string();
    number_field(db, s, v)?;
    if v.kind() == Kind::Accounting {
        let (mut a, mut b) = (0, 0);
        for r in &s.grids[0].rows {
            if single_entry(v) { a += m(&r.c[1].t) } else {
                a += m(&r.c[2].t);
                b += m(&r.c[3].t);
            }
        }
        s.grids[0].foot = if single_entry(v) { vec![(1, money::money(a))] } else { vec![(2, money::money(a)), (3, money::money(b))] };
        if let Pos::Cell(_, r, _) = s.pos {
            let c = usize::from(!single_entry(v));
            let id = s.grids[0].rows[r].c[c].id;
            if id > 0 {
                s.info.push(("Account", format!("{}\nCur. Bal. : Rs. {}", cell_text(s, 0, r, c), money::drcr(voucher::balance(db, id, s.id)?))));
            }
        }
        if s.adj.values().any(|x| !x.is_empty()) || s.refs.values().any(|x| !x.is_empty()) {
            let mut t = String::new();
            for (bill, amt) in s.adj.values().flatten() {
                t += &format!("Adj. : {} ; Rs. {}\n", voucher::bill_info(db, *bill)?.number, money::money(*amt));
            }
            for r in s.refs.values().flatten() {
                t += &format!("New Ref. : {} ; Rs. {}\n", r.number, money::money(r.amount));
            }
            s.info.push(("Bill References", t));
        }
        return Ok(());
    }
    let cur = if let Pos::Cell(g, r, _) = s.pos { Some((g, r)) } else { None };
    let feature = db.option("altunit");
    let watch = feature || s.grids.iter().any(|g| g.rows.iter().any(|r| r.alt.is_some()));
    let godown = if s.pick_id("godown") > 0 { s.pick_id("godown") } else { main_godown(db)?.0 };
    if v.has_party() {
        let d = to_draft(db, s)?;
        let t = voucher::totals(&d, voucher::interstate(db, &d)?);
        let itemwise = d.item_wise();
        let heads = db.sundries()?;
        let mut k = 0;
        let mut qty = Sum::default();
        for r in s.grids[0].rows.iter_mut() {
            if r.c[0].t.is_empty() {
                r.c[2] = Cell { off: true, ..Default::default() };
                r.c[4].t.clear();
                continue;
            }
            let i = items.iter().find(|i| i.id == r.c[0].id);
            unit_cell(r, i, &units, feature);
            r.c[3].t = money::money(r.rate - money::mul_div(r.rate, r.disc, 10_000));
            let a = t.base[k];
            r.c[4].t = money::money(if itemwise { a.taxable + a.tax() } else { a.taxable });
            qty.add(d.lines[k].qty, r.c[2].id, watch);
            k += 1;
        }
        let gross: i64 = t.base.iter().map(|a| a.taxable + a.tax()).sum();
        let value = t.items;
        let mut t = t;
        for before in [true, false] {
            let mut sum = if before { value } else { t.taxable + t.tax };
            for r in s.grids[1].rows.iter_mut().filter(|r| !r.auto && !r.tax && !r.c[0].t.is_empty() && d.pre_tax(r.c[0].id) == before) {
                let p = money::parse_pct(&r.c[1].t).unwrap_or(0);
                if p > 0 {
                    let part = money::mul_div(sum, p, 10_000);
                    let rupees = heads.iter().any(|h| h.id == r.c[0].id && h.name == "Tax Collected at Source");
                    r.c[2].t = money::money(if rupees { (part + 99).div_euclid(100) * 100 } else { part });
                }
                sum += heads.iter().find(|h| h.id == r.c[0].id).map_or(1, |h| h.sign) * m(&r.c[2].t);
            }
            let d = to_draft(db, s)?;
            t = voucher::totals(&d, voucher::interstate(db, &d)?);
        }
        round_off(db, s)?;
        let d = to_draft(db, s)?;
        tax_lines(s, v, &voucher::totals(&d, voucher::interstate(db, &d)?));
        t = voucher::totals(&d, voucher::interstate(db, &d)?);
        s.grids[0].foot = vec![(1, qty.text()), (4, money::money(if itemwise { gross } else { t.items }))];
        s.grids[1].foot = vec![(0, "Total".into()), (2, money::money(t.total))];
        let inter = voucher::interstate(db, &d)?;
        let mut tax = if inter { format!("{:>7} {:>13} {:>12}\n", "Rate", "Taxable", "IGST") } else { format!("{:>7} {:>11} {:>9} {:>9}\n", "Rate", "Taxable", "CGST", "SGST") };
        for (r, a) in &t.by_rate {
            tax += &if inter { format!("{:>6}% {:>13} {:>12}\n", money::pct(*r), money::money(a.taxable), money::money(a.igst)) } else {
                format!("{:>6}% {:>11} {:>9} {:>9}\n", money::pct(*r), money::money(a.taxable), money::money(a.cgst), money::money(a.sgst))
            };
        }
        if !s.cancelled {
            s.info.push(("Tax Summary", tax));
        }
        s.info.push((if v.is_sale() { "Sale Type Description" } else { "Purchase Type Description" }, voucher::tax_type_help(&d.stype)));
        if d.party_id > 0 {
            if let Some(a) = db.accounts()?.into_iter().find(|a| a.id == d.party_id) {
                s.note += &format!("Cur. Bal. : Rs. {}     GSTIN/UIN : {}", money::drcr(voucher::balance(db, a.id, s.id)?), a.gstin);
                if inter == d.stype.starts_with("Local") {
                    s.note += &format!("     Party is in {}", state_name(&d.place));
                }
            }
        }
        if let Some((0, r)) = cur {
            if let Some(i) = items.iter().find(|i| i.id == s.grids[0].rows[r].c[0].id) {
                let l = &s.grids[0].rows[r];
                let (stock, line) = units_info(db, i, l, &units, godown, s.id, feature)?;
                let mut lots = batch_info(db, v, i, l, &units, s.id)?;
                if serial::wanted(db, v, i) {
                    lots += &serial::info(db, i.id, &l.serials, batch::inward(v), unit_name(&units, i.unit_id), s.id)?;
                }
                s.info.push(("Item Info", format!("Tax Rate: {}%\nHSN/SAC Code: {}\nCur. Stock: {stock}\nPrice: {}\nDiscount: {}%{line}{lots}", money::pct(voucher::tax_rate(&d.stype, l.item_tax)), i.hsn, money::money(l.rate), money::pct(l.disc))));
            }
        }
        return Ok(());
    }
    for g in 0..s.grids.len() {
        let (mut qty, mut sum) = (Sum::default(), 0);
        for r in s.grids[g].rows.iter_mut() {
            let Some(i) = items.iter().find(|i| i.id == r.c[0].id && !r.c[0].t.is_empty()) else {
                r.c.iter_mut().skip(1).for_each(|c| *c = Cell::default());
                if v != VType::PhysicalStock {
                    r.c[2].off = true;
                }
                continue;
            };
            let n = q(&r.c[1].t);
            if v == VType::PhysicalStock {
                qty.add(n, i.unit_id, watch);
                let book = money::whole(voucher::stock_before(&db.conn, i.id, godown, on, if s.id > 0 { s.id } else { i64::MAX })?);
                r.c[2].t = money::qty(book);
                r.c[3].t = if r.c[1].t.is_empty() { String::new() } else { money::qty(n - book) };
            } else {
                unit_cell(r, Some(i), &units, feature);
                qty.add(n, r.c[2].id, watch);
                let a = money::mul_div(n, r.rate, 1000);
                sum += a;
                r.c[3].t = money::money(r.rate);
                r.c[4].t = money::money(a);
            }
        }
        s.grids[g].foot = if v == VType::PhysicalStock { vec![(1, qty.text())] } else { vec![(1, qty.text()), (4, money::money(sum))] };
    }
    if let Some((g, r)) = cur.filter(|_| feature && v != VType::PhysicalStock) {
        let l = &s.grids[g].rows[r];
        if let Some(i) = items.iter().find(|i| i.id == l.c[0].id && i.alt.is_some()) {
            let (stock, line) = units_info(db, i, l, &units, godown, s.id, feature)?;
            s.info.push(("Item Info", format!("Cur. Stock: {stock}{line}")));
        }
    }
    Ok(())
}

#[derive(Default)]
struct Sum {
    qty: i64,
    unit: i64,
    mixed: bool,
}

impl Sum {
    fn add(&mut self, qty: i64, unit: i64, watch: bool) {
        self.mixed |= watch && self.unit != 0 && self.unit != unit;
        self.unit = unit;
        self.qty += qty;
    }
    fn text(&self) -> String {
        if self.mixed { String::new() } else { money::qty(self.qty) }
    }
}

fn unit_name(units: &[(i64, String)], id: i64) -> &str {
    units.iter().find(|u| u.0 == id).map_or("", |u| u.1.as_str())
}

fn unit_cell(r: &mut Line, i: Option<&Item>, units: &[(i64, String)], feature: bool) {
    let id = r.alt.map_or(i.map_or(0, |i| i.unit_id), |a| a.unit_id);
    r.c[2] = Cell { t: unit_name(units, id).into(), id, off: !(feature && i.is_some_and(|i| i.alt.is_some())) };
}

fn units_info(db: &Db, i: &Item, l: &Line, units: &[(i64, String)], godown: i64, except: i64, feature: bool) -> Res<(String, String)> {
    let fine = voucher::stock_fine(db, i.id, godown, except, NaiveDate::MAX)?;
    let stock = money::qty(money::whole(fine));
    let Some((a, alt)) = i.alt.as_ref().filter(|_| feature).and_then(|a| Some((a, i.conversion(a.unit_id)?))) else { return Ok((stock, String::new())) };
    let (main, other) = (unit_name(units, i.unit_id), unit_name(units, a.unit_id));
    let stock = format!("{stock} {main} = {} {other}", money::qty(voucher::in_unit(fine, Some(alt))));
    let typed = q(&l.c[1].t);
    let (there, name) = if l.alt.is_some() { (None, main) } else { (Some(alt), other) };
    let same = voucher::in_unit(voucher::in_main(typed, l.alt), there);
    let size = |a: Option<voucher::Alt>| a.map_or((1, 1), |a| (a.num, a.den));
    let (was, now) = (size(l.alt), size(there));
    let price = money::ratio(l.rate as i128, now.0 as i128 * was.1 as i128, now.1 as i128 * was.0 as i128) as i64;
    let line = format!("\n{} {} = {} {name}\nPrice per {name}: {}", money::qty(typed), unit_name(units, l.alt.map_or(i.unit_id, |a| a.unit_id)), money::qty(same), money::money(price));
    Ok((stock, line))
}

fn takes_amount(x: &Sundry) -> bool {
    x.pct == 0 && (is_rounding(x) || matches!(x.name.as_str(), "Freight & Forwarding Charges" | "Packing Charges"))
}

fn is_rounding(x: &Sundry) -> bool {
    x.name.starts_with("Rounded Off")
}

fn mark_rounding(db: &Db, d: &Draft, heads: &[Sundry], g: &mut Grid) -> Res<()> {
    let whole = d.id == 0 || voucher::totals(d, voucher::interstate(db, d)?).total % 100 == 0;
    for (r, (id, v)) in g.rows.iter_mut().zip(&d.sundries) {
        let nearest = if *v < 0 { -v < 50 } else { *v <= 50 };
        r.auto = whole && (d.id == 0 || nearest) && heads.iter().any(|h| h.id == *id && is_rounding(h));
    }
    Ok(())
}

pub fn manual_tax(v: VType, stype: &str) -> bool {
    v.kind() == Kind::Invoice && voucher::tax_on_bill(stype)
}

pub fn untaxed(s: &Sheet) -> Option<String> {
    let What::Voucher(v) = s.what else { return None };
    let stype = s.text("stype");
    if s.taxed || s.untaxed_ok || !manual_tax(v, stype) {
        return None;
    }
    let (n, r) = s.grids[0].rows.iter().enumerate().find(|(_, r)| !r.c[0].t.is_empty() && r.item_tax > 0)?;
    let rate = if stype.starts_with("Local") { r.item_tax / 2 } else { r.item_tax };
    Some(format!("No Tax has been charged for Item ({}) rated {}% at SrNo : {}\nWould you like to continue ?", r.c[0].t, money::pct(rate), n + 1))
}

fn tax_lines(s: &mut Sheet, v: VType, t: &voucher::Totals) {
    let stype = s.text("stype").to_string();
    let mut want = vec![];
    if s.taxed && manual_tax(v, &stype) {
        for (rate, a) in t.by_rate.iter().filter(|x| *x.0 > 0) {
            if stype.starts_with("Local") {
                want.push((TAX_LINES[0], rate / 2, a.cgst));
                want.push((TAX_LINES[1], rate / 2, a.sgst));
            } else {
                want.push((TAX_LINES[2], *rate, a.igst));
            }
        }
    }
    let g = &mut s.grids[1];
    let at = g.rows.iter().position(|r| r.tax).or_else(|| g.rows.iter().position(|r| r.c[0].t.is_empty())).unwrap_or(g.rows.len());
    if want.is_empty() && !g.rows.iter().any(|r| r.tax) {
        return;
    }
    let before = g.rows[..at].iter().filter(|r| !r.tax).count();
    g.rows.retain(|r| !r.tax);
    for (n, ((id, name), rate, amount)) in want.into_iter().enumerate() {
        let mut r = g.blank();
        r.c[0] = Cell { t: name.to_string(), id, off: false };
        (r.c[1].t, r.c[2].t) = (money::pct(rate), money::money(amount));
        (r.c[1].off, r.c[2].off, r.tax) = (true, true, true);
        g.rows.insert(before + n, r);
    }
    if !g.rows.iter().any(|r| r.c[0].t.is_empty()) {
        let blank = g.blank();
        g.rows.push(blank);
    }
}

pub fn apply_tax(db: &Db, s: &mut Sheet) -> Res<()> {
    let What::Voucher(v) = s.what else { return Ok(()) };
    if !manual_tax(v, s.text("stype")) {
        return Err("This bill type has no tax lines to apply".into());
    }
    s.taxed = true;
    s.dirty = true;
    recalc(db, s)
}

fn round_off(db: &Db, s: &mut Sheet) -> Res<()> {
    if !s.grids[1].rows.iter().any(|r| r.auto) {
        return Ok(());
    }
    s.grids[1].rows.iter_mut().filter(|r| r.auto).for_each(|r| r.c[2].t.clear());
    let d = to_draft(db, s)?;
    let paise = voucher::totals(&d, voucher::interstate(db, &d)?).total.rem_euclid(100);
    let heads = db.sundries()?;
    let Some(r) = s.grids[1].rows.iter_mut().find(|r| r.auto) else { return Ok(()) };
    if paise == 0 {
        return Ok(());
    }
    let sign = if paise < 50 { -1 } else { 1 };
    let now = heads.iter().find(|h| h.id == r.c[0].id).map_or(sign, |h| h.sign);
    let other = heads.iter().find(|h| now != sign && h.sign == sign && is_rounding(h));
    if let Some(h) = other {
        (r.c[0].id, r.c[0].t) = (h.id, h.name.clone());
    }
    r.c[2].t = money::money(if other.map_or(now, |h| h.sign) < 0 { paise } else { 100 - paise });
    Ok(())
}

fn check_state(db: &Db, s: &mut Sheet) -> Res<()> {
    let Some(a) = db.accounts()?.into_iter().find(|a| a.id == s.pick_id("party")) else { return Ok(()) };
    let home = db.company()?.state;
    let local = a.state.is_empty() || a.state == home;
    if local != s.text("stype").starts_with("Local") {
        s.warn = if local { "This party is in your own state, but the bill is not a Local type.".into() } else { format!("This party is in {}, but the bill is a Local type.", state_name(&a.state)) };
    }
    Ok(())
}

fn loose_date(t: &str, base: NaiveDate) -> Res<NaiveDate> {
    let parts: Vec<&str> = t.trim().split(['-', '/', '.', ' ']).filter(|p| !p.is_empty()).collect();
    let n = |i: usize| parts.get(i).and_then(|p| p.parse::<u32>().ok());
    let d = match (parts.len(), n(0), n(1), n(2)) {
        (1, Some(d), ..) if parts[0].len() <= 2 => NaiveDate::from_ymd_opt(base.year(), base.month(), d),
        (2, Some(d), Some(m), _) => {
            let start = money::fy_start(base).year();
            NaiveDate::from_ymd_opt(if m >= 4 { start } else { start + 1 }, m, d)
        }
        (3, Some(d), Some(m), Some(y)) if y < 100 => NaiveDate::from_ymd_opt(2000 + y as i32, m, d),
        _ => return money::parse_date(t),
    };
    d.ok_or_else(|| format!("\"{}\" is not a valid date. Use DD-MM-YYYY", t.trim()))
}

pub fn commit(db: Option<&Db>, s: &mut Sheet, raw: &str, pick: Option<Opt>) -> Res<()> {
    let t = raw.trim();
    let (id, out) = match s.kind() {
        K::Pick(_) => pick.map(|p| (p.0, p.1)).ok_or("Choose from the list")?,
        K::Money if t.is_empty() => (0, String::new()),
        K::Money => (0, money::money(money::parse_money(t)?)),
        K::Qty if t.is_empty() => (0, String::new()),
        K::Qty => (0, money::qty(money::parse_qty(t)?)),
        K::Pct if t.is_empty() => (0, String::new()),
        K::Pct => (0, money::pct(money::parse_pct(t)?)),
        K::Int if t.is_empty() => (0, String::new()),
        K::Int => (0, t.parse::<u32>().map_err(|_| "Enter a whole number")?.to_string()),
        K::Date if t.is_empty() && !matches!(s.what, What::Due | What::Bills(_) | What::Openings(_) | What::Cheques(_) | What::Deposit) && !matches!(s.what, What::Company { .. }) => return Err("Enter a date".into()),
        K::Date if t.is_empty() => (0, String::new()),
        K::Date => {
            let books = db.filter(|_| matches!(s.what, What::Openings(_) | What::Cheques(_))).map(|db| db.company()).transpose()?.map(|c| c.books_from - chrono::Duration::days(1));
            let base = money::parse_date(&s.current().0).ok().or(books).unwrap_or_else(|| chrono::Local::now().date_naive());
            let mut d = loose_date(t, base)?;
            if let (What::Clear(_, start), 2) = (&s.what, t.split(['-', '/', '.', ' ']).filter(|p| !p.is_empty()).count()) {
                d = (start.year()..start.year() + 9).filter_map(|y| d.with_year(y)).find(|x| x >= start).unwrap_or(d);
            }
            (0, money::show_date(d))
        }
        K::Upper => (0, t.to_uppercase()),
        K::Password => (0, raw.to_string()),
        K::Text => {
            let mut c = t.chars();
            (0, c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str()))
        }
        K::YesNo => (0, if t.eq_ignore_ascii_case("y") { "Y" } else { "N" }.into()),
        K::Show | K::Alarm | K::Button => return Ok(()),
    };
    if at_number(s) {
        voucher::good_number(&out)?;
    }
    let was = s.current().1;
    let same = was == id && s.current().0 == out;
    s.put(id, out.clone());
    s.dirty = true;
    s.owed |= !same && asks_bills(s);
    pdc_toggle(s);
    match s.what.clone() {
        What::Options | What::TdsParty | What::TdsExpense | What::TdsCalc | What::Deposit => tds_changed(db, s)?,
        What::Voucher(v) => voucher_commit(db.ok_or("Open a company first")?, s, v, was, same)?,
        What::Counter => counter_toggle(s),
        What::Master(k) => master_commit(db.ok_or("Open a company first")?, s, k, &out)?,
        What::Import(_) => {
            s.dirty = false;
            import_help(s);
        }
        What::Company { .. } => {
            if matches!(s.pos, Pos::Head(i) if s.head[i].key == "gstin") && out.len() == 15 {
                state_from_gstin(s, &out)?;
            }
        }
        What::Price => {
            let (r, d) = (m(s.text("price")), money::parse_pct(s.text("disc")).unwrap_or(0));
            let off = money::mul_div(r, d, 10_000);
            s.set("damt", 0, money::money(off));
            s.set("net", 0, money::money(r - off));
        }
        What::Bills(amount) => {
            if let Pos::Cell(0, r, 0) = s.pos {
                if !same {
                    take_bill(s, r, id, 2, amount)?;
                    let made = id == NEW_REF;
                    let number = if made { free_number(db.ok_or("Open a company first")?, s, r)? } else { String::new() };
                    let l = &mut s.grids[0].rows[r];
                    (l.c[1].off, l.c[3].off, l.c[1].t, l.c[3].t) = (!made, !made, number, String::new());
                }
            }
            bills_foot(s, amount);
        }
        What::Due => {
            if let Pos::Cell(0, r, 0) = s.pos {
                if !same {
                    let total = m(s.text("amt"));
                    take_bill(s, r, id, 1, total)?;
                }
            }
        }
        What::Openings(amount) => openings_commit(s, amount, same),
        What::Batch => batch_commit(s, same)?,
        What::Report(super::View::Report(Report::BatchStock)) if !same && matches!(s.pos, Pos::Head(i) if s.head[i].key == "to") => s.set("on", 0, out.as_str()),
        What::Cheques(_) => cheques_commit(s),
        What::Clear(..) => clear_toggle(s),
        What::BackupSetup => backup_toggle(s),
        What::InvoiceSetup => logo_toggle(s),
        What::Report(super::View::Report(Report::StockStatus)) => units_toggle(s),
        What::Report(super::View::Report(r)) if r.ageing() && !same && matches!(s.pos, Pos::Head(i) if s.head[i].key == "to") => s.set("status", 0, out.as_str()),
        What::Report(super::View::Report(r)) if r.numbering() && !same && matches!(s.pos, Pos::Head(i) if s.head[i].key == "vtype") => numbers_toggle(db.ok_or("Open a company first")?, s)?,
        What::Report(super::View::Report(Report::SerialHistory)) => history_toggle(s),
        What::Report(super::View::Report(Report::PriceList)) => price_list_toggle(db.ok_or("Open a company first")?, s),
        What::Report(super::View::Report(Report::BankUncleared)) if !same && matches!(s.pos, Pos::Head(i) if matches!(s.head[i].key, "account" | "status")) => from_oldest(db.ok_or("Open a company first")?, s)?,
        _ => {}
    }
    Ok(())
}

pub fn bills_foot(s: &mut Sheet, amount: i64) {
    let used: i64 = s.grids[0].rows.iter().map(|x| m(&x.c[2].t)).sum();
    s.grids[0].foot = vec![(0, format!("On Account : Rs. {}", money::money(amount - used))), (2, money::money(used))];
}

fn free_number(db: &Db, s: &Sheet, row: usize) -> Res<String> {
    let (base, side) = (s.text("vch"), if s.text("side") == "C" { -1 } else { 1 });
    if base.is_empty() {
        return Ok(String::new());
    }
    for n in 1.. {
        let t = if n == 1 { base.to_string() } else { format!("{base}-{n}") };
        let listed = s.grids[0].rows.iter().enumerate().any(|(i, x)| i != row && x.c[1].t.eq_ignore_ascii_case(&t));
        if !listed && !db.ref_used(s.pick_id("acc"), side, &t)? {
            return Ok(t);
        }
    }
    Ok(String::new())
}

fn take_bill(s: &mut Sheet, r: usize, id: i64, col: usize, amount: i64) -> Res<()> {
    let g = &mut s.grids[0];
    if id != NEW_REF && g.rows.iter().enumerate().any(|(n, x)| n != r && x.c[0].id == id) {
        g.rows[r] = g.blank();
        return Err("This bill is already listed".into());
    }
    let used: i64 = g.rows.iter().enumerate().filter(|(n, _)| *n != r).map(|(_, x)| m(&x.c[col].t)).sum();
    let mut left = (amount - used).max(0);
    if let (true, K::Pick(Src::Fixed(v))) = (id != NEW_REF, &g.cols[0].2) {
        left = left.min(v.iter().find(|o| o.0 == id).map_or(0, |o| m(o.2.split(' ').next().unwrap_or(""))));
    }
    g.rows[r].c[col].t = money::money(left);
    Ok(())
}

fn opening_value(r: &Line) -> i64 {
    m(&r.c[3].t) * if r.c[4].t == "C" { -1 } else { 1 }
}

pub fn openings_foot(s: &mut Sheet, amount: i64) {
    let used: i64 = s.grids[0].rows.iter().map(opening_value).sum();
    s.grids[0].foot = vec![(0, "On Account".into()), (1, money::drcr(amount - used)), (3, money::drcr(used))];
}

fn openings_commit(s: &mut Sheet, amount: i64, same: bool) {
    if let Pos::Cell(0, r, c) = s.pos {
        let days: i64 = s.text("days").parse().unwrap_or(0);
        let rest = amount - s.grids[0].rows.iter().enumerate().filter(|(n, _)| *n != r).map(|(_, x)| opening_value(x)).sum::<i64>();
        let l = &mut s.grids[0].rows[r];
        if c == 0 && l.c[0].t.is_empty() {
            l.c.iter_mut().for_each(|c| *c = Cell::default());
        } else if c == 0 && l.c[4].t.is_empty() {
            let credit = if rest == 0 { amount < 0 } else { rest < 0 };
            (l.c[4].id, l.c[4].t) = if credit { (2, "C".into()) } else { (1, "D".into()) };
            l.c[3].t = money::money_blank(rest.abs());
        }
        if c == 1 && !same {
            if let Ok(on) = money::parse_date(&l.c[1].t) {
                l.c[2].t = money::show_date(on + chrono::Duration::days(days));
            }
        }
    }
    openings_foot(s, amount);
}

pub fn openings_sheet(db: &Db, s: &Sheet) -> Res<Option<Sheet>> {
    let op = m(s.text("op")) * if s.text("dc") == "C" { -1 } else { 1 };
    if s.openings.is_empty() && (op == 0 || !db.party_groups()?.contains(&s.pick_id("group"))) {
        return Ok(None);
    }
    let cols = vec![("Bill / Ref. No.", 140.0, K::Upper), ("Date", 80.0, K::Date), ("Due Date", 80.0, K::Date), ("Amount (Rs.)", 110.0, K::Money), ("D/C", 40.0, K::Pick(fixed(&["D", "C"])))];
    let mut g = Grid::new("", (10.0, 52.0), 8, cols);
    let cell = |t: String, id: i64| Cell { t, id, off: false };
    if !s.openings.is_empty() {
        g.rows = s.openings.iter().map(|b| Line {
            c: vec![cell(b.number.clone(), 0), cell(money::show_date(b.date), 0), cell(b.due.map(money::show_date).unwrap_or_default(), 0), cell(money::money(b.amount), 0), if b.side > 0 { cell("D".into(), 1) } else { cell("C".into(), 2) }],
            ..Default::default()
        }).collect();
    }
    let mut out = Sheet::new(What::Openings(op), "Opening Bill References", vec![
        Fld::new("acc", "Account", K::Show).val(s.text("name")).at(10.0, 4.0, 110.0, 340.0),
        Fld::new("amt", "Opening Balance", K::Show).val(format!("Rs. {}", money::drcr(op))).at(10.0, 26.0, 110.0, 200.0),
        hidden("days", s.text("days")),
    ], vec![g]);
    openings_foot(&mut out, op);
    out.go_grid(0);
    Ok(Some(out))
}

fn level_text(v: i64) -> String {
    if v > 0 { money::qty(v) } else { String::new() }
}

pub fn critical_sheet(s: &Sheet) -> Option<Sheet> {
    if !matches!((&s.what, s.pos), (What::Master(Master::Item), Pos::Head(i)) if s.head[i].key == "levels") {
        return None;
    }
    let later = |key, label, y| Fld::new(key, label, K::Show).val(alarms::NOT_YET).at(14.0, y, 170.0, 150.0);
    Some(Sheet::new(What::Critical, "Define Critical Levels", vec![
        Fld::new("minlevel", "Minimum Level (Qty.)", K::Qty).val(s.text("minlevel")).at(14.0, 8.0, 170.0, 150.0),
        Fld::new("reorder", "Reorder Level (Qty.)", K::Qty).val(s.text("reorder")).at(14.0, 34.0, 170.0, 150.0),
        later("maxlevel", "Maximum Level (Qty.)", 60.0),
        later("mindays", "Minimum Level (Days)", 86.0),
        later("reorderdays", "Reorder Level (Days)", 112.0),
        later("maxdays", "Maximum Level (Days)", 138.0),
    ], vec![]))
}

pub fn level_toggle(s: &mut Sheet) {
    let on = s.yes("critical");
    for f in s.head.iter_mut().filter(|f| f.k == K::Button) {
        f.off = !on;
    }
}

fn hidden(key: &'static str, t: impl Into<String>) -> Fld {
    let mut f = Fld::new(key, "", K::Show).val(t);
    f.off = true;
    f
}

fn opening_list(s: &Sheet, amount: i64) -> Res<Vec<BillRef>> {
    let mut out = vec![];
    for r in s.grids[0].rows.iter().filter(|r| r.c.iter().any(|c| !c.t.is_empty())) {
        let number = r.c[0].t.trim().to_string();
        if number.is_empty() {
            return Err("Enter the bill number on every line".into());
        }
        if r.c[1].t.is_empty() {
            return Err(format!("Enter the date of bill {number}"));
        }
        if m(&r.c[3].t) <= 0 {
            return Err(format!("Enter the amount of bill {number}"));
        }
        let due = if r.c[2].t.is_empty() { None } else { Some(money::parse_date(&r.c[2].t)?) };
        out.push(BillRef { party_id: 0, side: if r.c[4].t == "C" { -1 } else { 1 }, number, date: money::parse_date(&r.c[1].t)?, due, amount: m(&r.c[3].t) });
    }
    let rest = amount - out.iter().map(|b| b.side * b.amount).sum::<i64>();
    if rest != 0 && rest.signum() != amount.signum() {
        return Err("The opening bills add up to more than the opening balance".into());
    }
    Ok(out)
}

fn cheque_total(s: &Sheet) -> i64 {
    s.grids[0].rows.iter().map(|r| m(&r.c[3].t)).sum()
}

pub fn cheques_foot(s: &mut Sheet) {
    let total = cheque_total(s);
    s.grids[0].foot = vec![(0, "Total".into()), (3, money::money(total))];
}

fn cheques_commit(s: &mut Sheet) {
    if let Pos::Cell(0, r, 0) = s.pos {
        let l = &mut s.grids[0].rows[r];
        if l.c[0].t.is_empty() {
            l.c.iter_mut().for_each(|c| *c = Cell::default());
            l.rate = 0;
        }
    }
    cheques_foot(s);
}

pub fn cheques_sheet(db: &Db, s: &Sheet, side: i64) -> Res<Sheet> {
    let cols = vec![("Date", 90.0, K::Date), ("Vch. No.", 110.0, K::Upper), ("Account", 260.0, K::Pick(Src::Account)), ("Amount (Rs.)", 110.0, K::Money), ("Short Narration", 220.0, K::Text)];
    let mut g = Grid::new("", (10.0, 30.0), 9, cols);
    let accounts = db.accounts()?;
    let cell = |t: String, id: i64| Cell { t, id, off: false };
    let rows: Vec<Line> = s.cheques.iter().filter(|c| c.amount.signum() == side).map(|c| {
        let other = accounts.iter().find(|a| a.id == c.other_id).map_or(String::new(), |a| a.name.clone());
        Line { c: vec![cell(money::show_date(c.date), 0), cell(c.number.clone(), 0), cell(other, c.other_id), cell(money::money(c.amount.abs()), 0), cell(c.note.clone(), 0)], rate: c.id, ..Default::default() }
    }).collect();
    if !rows.is_empty() {
        g.rows = rows;
    }
    let title = format!("Uncleared Entries - Cheques {}", if side > 0 { "Deposited" } else { "Issued" });
    let mut out = Sheet::new(What::Cheques(side), &title, vec![
        Fld::new("acc", "Account", K::Show).val(s.text("name")).at(10.0, 4.0, 80.0, 380.0),
        hidden("bank", s.id.to_string()),
        hidden("books", money::iso(db.company()?.books_from)),
    ], vec![g]);
    cheques_foot(&mut out);
    out.go_grid(0);
    Ok(out)
}

fn cheque_list(s: &Sheet, side: i64) -> Res<Vec<OldCheque>> {
    let (bank, books) = (s.text("bank").parse::<i64>().unwrap_or(0), money::from_iso(s.text("books")));
    let mut out = vec![];
    for r in s.grids[0].rows.iter().filter(|r| r.c.iter().any(|c| !c.t.is_empty())) {
        if r.c[0].t.is_empty() {
            return Err("Enter the date on every line".into());
        }
        let date = money::parse_date(&r.c[0].t)?;
        if date >= books {
            return Err(format!("{} must be before the books start on {}", money::show_date(date), money::show_date(books)));
        }
        if r.c[2].t.is_empty() || r.c[2].id <= 0 {
            return Err("Select the account on every line".into());
        }
        if r.c[2].id == bank {
            return Err("Choose an account other than the bank itself".into());
        }
        if m(&r.c[3].t) <= 0 {
            return Err("Enter an amount above zero on every line".into());
        }
        out.push(OldCheque { id: r.rate, date, number: r.c[1].t.trim().into(), other_id: r.c[2].id, amount: side * m(&r.c[3].t), note: r.c[4].t.trim().into() });
    }
    Ok(out)
}

pub fn invoice_key(s: &Sheet) -> Option<i64> {
    match s.what {
        What::Voucher(VType::Sales) => Some(-s.pick_id("party")),
        What::Voucher(VType::Purchase) => Some(s.pick_id("party")),
        _ => None,
    }
}

fn row_key(v: VType, r: &Line) -> i64 {
    if single_entry(v) {
        if v == VType::Receipt { r.c[0].id } else { -r.c[0].id }
    } else if r.c[0].t == "D" { -r.c[1].id } else { r.c[1].id }
}

pub fn drop_unused(s: &mut Sheet, v: VType) {
    let used: Vec<i64> = s.grids[0].rows.iter().map(|r| row_key(v, r)).collect();
    s.adj.retain(|k, _| used.contains(k));
    s.refs.retain(|k, _| used.contains(k));
}

fn state_from_gstin(s: &mut Sheet, g: &str) -> Res<()> {
    let g = crate::db::check_gstin(g)?;
    s.set("state", g[..2].parse().unwrap_or(0), state_name(&g[..2]));
    if s.text("IT PAN").is_empty() {
        s.set("IT PAN", 0, &g[2..12]);
    }
    Ok(())
}

fn voucher_commit(db: &Db, s: &mut Sheet, v: VType, was: i64, same: bool) -> Res<()> {
    if let Pos::Cell(g, r, c) = s.pos {
        let items_grid = v.kind() != Kind::Accounting && (g == 0 || v.kind() == Kind::Stock);
        let id = s.grids[g].rows[r].c[c].id;
        if items_grid && c == 0 && !same {
            let i = db.items()?.into_iter().find(|i| i.id == id).ok_or("Select an item")?;
            let cat = db.price_category(s.pick_id("party"), v.is_sale())?;
            let l = &mut s.grids[g].rows[r];
            let default = i.alt.as_ref().filter(|_| db.option("altunit") && v.kind() != Kind::Stock).filter(|a| UNIT_ALT == if v.is_sale() { a.default_sale } else { a.default_purc });
            l.alt = default.and_then(|a| i.conversion(a.unit_id));
            (l.rate, l.disc) = i.price_for(l.alt.map_or(i.unit_id, |a| a.unit_id), v.is_sale(), &cat);
            l.item_tax = i.tax;
            l.batches.clear();
            l.serials.clear();
        }
        if items_grid && c == 2 && !same && v != VType::PhysicalStock {
            let item = s.grids[g].rows[r].c[0].id;
            let i = db.items()?.into_iter().find(|i| i.id == item).ok_or("Select an item")?;
            let cat = db.price_category(s.pick_id("party"), v.is_sale())?;
            let l = &mut s.grids[g].rows[r];
            let alt = i.conversion(id);
            if alt.is_none() && id != i.unit_id {
                recalc(db, s)?;
                return Err("This item does not have that unit".into());
            }
            if l.alt != alt {
                l.alt = alt;
                l.batches.clear();
                l.serials.clear();
                (l.rate, l.disc) = i.price_for(id, v.is_sale(), &cat);
            }
        }
        if items_grid && c == 3 && v != VType::PhysicalStock {
            let l = &mut s.grids[g].rows[r];
            (l.rate, l.disc) = (m(&l.c[3].t), 0);
        }
        if items_grid && matches!(c, 1 | 2) && r == 0 && matches!((v, g), (VType::Production, 0) | (VType::Unassemble, 1)) {
            scale_bom(db, s, v)?;
        }
        if !items_grid && v.kind() != Kind::Accounting && TAX_LINES.iter().any(|t| t.0 == id) {
            if !s.grids[g].rows[r].tax {
                let local = s.text("stype").starts_with("Local");
                s.grids[g].rows[r] = s.grids[g].blank();
                if (id == TAX_LINES[2].0) == local {
                    return Err(if local { "This is a Local type bill, so it takes CGST and SGST" } else { "This type of bill takes IGST" }.into());
                }
                apply_tax(db, s)?;
            }
        } else if !items_grid && v.kind() != Kind::Accounting {
            if std::mem::take(&mut s.grids[g].rows[r].tax) {
                s.taxed = false;
                (s.grids[g].rows[r].c[1].off, s.grids[g].rows[r].c[2].off) = (false, false);
            }
            let x = db.sundries()?.into_iter().find(|x| x.id == s.grids[g].rows[r].c[0].id).ok_or("Select a bill sundry")?;
            if c == 0 && !same {
                s.grids[g].rows[r].c[1].t = if x.pct > 0 { money::pct(x.pct) } else { String::new() };
                s.grids[g].rows[r].c[2].t.clear();
                s.grids[g].rows[r].auto = x.pct == 0 && is_rounding(&x);
                s.grids[g].rows[r].c[1].off = takes_amount(&x);
            }
            if c > 0 {
                s.grids[g].rows[r].auto = is_rounding(&x) && s.grids[g].rows[r].c[c].t.is_empty();
            }
            if c == 2 {
                s.grids[g].rows[r].c[1].t.clear();
            }
        }
        if v.kind() == Kind::Accounting && !single_entry(v) {
            let left: i64 = s.grids[0].rows.iter().enumerate().filter(|(n, _)| *n != r).map(|(_, x)| m(&x.c[2].t) - m(&x.c[3].t)).sum();
            let l = &mut s.grids[0].rows[r];
            if matches!(c, 2 | 3) && !l.c[c].t.is_empty() {
                (l.c[0].id, l.c[0].t) = if c == 2 { (1, "D".into()) } else { (2, "C".into()) };
                (l.c[2].off, l.c[3].off) = (c == 3, c == 2);
                l.c[5 - c].t.clear();
            }
            if c == 0 {
                let dr = l.c[0].t == "D";
                (l.c[2].off, l.c[3].off) = (!dr, dr);
                l.c[if dr { 3 } else { 2 }].t.clear();
                let (k, need) = if dr { (2, -left) } else { (3, left) };
                if l.c[k].t.is_empty() && need > 0 {
                    l.c[k].t = money::money(need);
                }
            }
        }
        if v.kind() == Kind::Accounting {
            drop_unused(s, v);
        }
    } else if let Pos::Head(i) = s.pos {
        if s.head[i].key == "bom" && !same {
            fill_bom(db, s, v)?;
        }
        if s.head[i].key == "party" && !same && s.id == 0 && v.has_party() {
            check_state(db, s)?;
        }
        if s.head[i].key == "party" && !same && v == VType::Sales {
            s.alarm = party_alarm(db, s)?;
        }
        if s.head[i].key == "party" && !same && v.has_party() {
            let sale = v.is_sale();
            s.reprice = s.grids[0].rows.iter().any(|r| !r.c[0].t.is_empty()) && db.price_category(was, sale)? != db.price_category(s.pick_id("party"), sale)?;
        }
    }
    recalc(db, s)
}

pub fn reprice(db: &Db, s: &mut Sheet) -> Res<()> {
    let What::Voucher(v) = s.what else { return Ok(()) };
    let cat = db.price_category(s.pick_id("party"), v.is_sale())?;
    let items = db.items()?;
    for r in s.grids[0].rows.iter_mut().filter(|r| !r.c[0].t.is_empty()) {
        let Some(i) = items.iter().find(|i| i.id == r.c[0].id) else { continue };
        if let Some(found) = i.reprice(r.alt.map_or(i.unit_id, |a| a.unit_id), v.is_sale(), &cat) {
            (r.rate, r.disc) = found;
            s.dirty = true;
        }
    }
    recalc(db, s)
}

pub fn settle_levels(s: &mut Sheet) {
    if s.f("altunit").is_none() {
        return;
    }
    let unit = typed_alt(s).map_or(0, |a| a.unit_id);
    if unit != s.levels_unit {
        s.levels.iter_mut().for_each(|l| l.alt_price = 0);
        s.levels_unit = unit;
    }
}

pub fn levels_sheet(db: &Db, s: &Sheet, sale: bool) -> Res<Sheet> {
    let units = db.simple(Simple::Unit)?;
    let alt = if s.f("altunit").is_some() { typed_alt(s) } else { db.items()?.into_iter().find(|i| i.id == s.id).and_then(|i| i.alt) };
    let alt = alt.filter(|a| (if sale { a.sale_on } else { a.purc_on }) != ON_MAIN);
    let named = |text: &str, id: i64| match unit_name(&units, id) {
        "" => text.to_string(),
        unit => format!("{text} ({unit})"),
    };
    let main = s.pick_id("unit");
    let mut cols = vec![("Category", 70.0, K::Show), ("Price", 110.0, K::Money), ("MRP", 110.0, K::Money), ("Discount (%)", 100.0, K::Pct)];
    let mut heads = vec!["Category".to_string(), named("Price", main), named("MRP", main), "Discount (%)".to_string()];
    if let Some(a) = &alt {
        cols.insert(2, ("Alt. Price", 110.0, K::Money));
        heads.insert(2, named("Price", a.unit_id));
    }
    let mut g = Grid::new("", (10.0, 30.0), 9, cols);
    g.heads = heads;
    g.foot = vec![(1, "Scroll for more".into())];
    let cell = |t: String| Cell { t, id: 0, off: false };
    g.rows = ('A'..='Z').map(|c| {
        let l = s.levels.iter().find(|l| l.sale == sale && l.cat == c.to_string()).cloned().unwrap_or_default();
        let mut row = vec![cell(c.to_string()), cell(money::money_blank(l.price))];
        if alt.is_some() {
            row.push(cell(money::money_blank(l.alt_price)));
        }
        row.extend([cell(money::money_blank(l.mrp)), cell(if l.disc > 0 { money::pct(l.disc) } else { String::new() })]);
        Line { c: row, ..Default::default() }
    }).collect();
    let title = format!("{} Price Levels", if sale { "Sales" } else { "Purchase" });
    let mut out = Sheet::new(What::Levels(sale), &title, vec![Fld::new("item", "Item", K::Show).val(s.text("name")).at(10.0, 4.0, 60.0, 440.0)], vec![g]);
    out.pos = Pos::Cell(0, 0, 1);
    Ok(out)
}

fn level_list(s: &Sheet, sale: bool) -> Res<Vec<Level>> {
    let g = &s.grids[0];
    let alt = usize::from(g.cols.len() == 5);
    let mut out = vec![];
    for r in &g.rows {
        let l = Level {
            sale, cat: r.c[0].t.clone(), price: m(&r.c[1].t), alt_price: if alt == 1 { m(&r.c[2].t) } else { 0 },
            mrp: m(&r.c[2 + alt].t), disc: money::parse_pct(&r.c[3 + alt].t).unwrap_or(0),
        };
        if [l.price, l.alt_price, l.mrp].iter().any(|v| *v < 0) {
            return Err(format!("Category {}: prices cannot be negative", l.cat));
        }
        if !l.blank() {
            out.push(l);
        }
    }
    Ok(out)
}

fn fill_bom(db: &Db, s: &mut Sheet, v: VType) -> Res<()> {
    let b = db.boms()?.into_iter().find(|b| b.id == s.pick_id("bom")).ok_or("Select a bill of material")?;
    let items = db.items()?;
    let made = usize::from(v == VType::Unassemble);
    for (g, lines) in [(made, vec![(b.item_id, b.qty)]), (1 - made, b.lines)] {
        let blank = s.grids[g].blank();
        s.grids[g].rows = lines.iter().map(|(id, n)| {
            let mut l = blank.clone();
            if let Some(i) = items.iter().find(|i| i.id == *id) {
                (l.c[0].id, l.c[0].t, l.c[1].t, l.rate) = (i.id, i.name.clone(), money::qty(*n), i.price(i.unit_id, false));
            }
            l
        }).collect();
    }
    Ok(())
}

fn scale_bom(db: &Db, s: &mut Sheet, v: VType) -> Res<()> {
    let made = usize::from(v == VType::Unassemble);
    let Some(b) = db.boms()?.into_iter().find(|b| b.id == s.pick_id("bom") && b.item_id == s.grids[made].rows[0].c[0].id) else { return Ok(()) };
    let first = &s.grids[made].rows[0];
    let n = voucher::in_main(q(&first.c[1].t), first.alt);
    let items = db.items()?;
    for (id, per) in b.lines {
        if let Some(r) = s.grids[1 - made].rows.iter_mut().find(|r| r.c[0].id == id) {
            r.c[1].t = money::qty(money::ratio(per as i128, n, b.qty as i128 * money::FINE as i128) as i64);
            if r.alt.take().is_some() {
                r.rate = items.iter().find(|i| i.id == id).map_or(0, |i| i.price(i.unit_id, false));
            }
        }
    }
    Ok(())
}

pub fn price_sheet(item: &str, rate: i64, disc: i64) -> Sheet {
    let off = money::mul_div(rate, disc, 10_000);
    Sheet::new(What::Price, "Item Price & Discount", vec![
        Fld::new("item", "Item", K::Show).val(item).at(14.0, 8.0, 130.0, 260.0),
        Fld::new("price", "Price", K::Money).val(money::money_blank(rate)).at(14.0, 34.0, 130.0, 120.0),
        Fld::new("disc", "Discount %", K::Pct).val(if disc > 0 { money::pct(disc) } else { String::new() }).at(14.0, 60.0, 130.0, 120.0),
        Fld::new("damt", "Discount Amount", K::Show).val(money::money(off)).at(14.0, 86.0, 130.0, 120.0),
        Fld::new("net", "Effective Price", K::Show).val(money::money(rate - off)).at(14.0, 112.0, 130.0, 120.0),
    ], vec![])
}

pub fn cash_party(db: &Db, s: &Sheet) -> Res<bool> {
    let cash = db.cash_bank_groups()?;
    Ok(db.accounts()?.iter().any(|a| a.id == s.pick_id("party") && cash.contains(&a.group_id)))
}

pub fn due_sheet(db: &Db, s: &Sheet) -> Res<Sheet> {
    let What::Voucher(v) = s.what else { return Err("Not a voucher".into()) };
    let on = date_of(s)?;
    let days = db.accounts()?.into_iter().find(|a| a.id == s.pick_id("party")).map_or(0, |a| a.credit_days);
    let due = s.due.unwrap_or(on + chrono::Duration::days(days));
    let total = s.grids[1].foot.last().map_or(String::new(), |f| f.1.clone());
    let mut head = vec![
        Fld::new("acc", "Account", K::Show).val(s.text("party")).at(14.0, 8.0, 150.0, 260.0),
        Fld::new("amt", "Amount (Rs.)", K::Show).val(total).at(14.0, 34.0, 150.0, 140.0),
    ];
    if !cash_party(db, s)? {
        head.push(Fld::new("due", "Due Date", K::Date).val(money::show_date(due)).at(14.0, 60.0, 150.0, 120.0));
    }
    if !v.is_sale() {
        head.push(Fld::new("ref", "Purchase Bill No.", K::Upper).val(s.ref_no.clone()).at(14.0, 86.0, 150.0, 180.0));
        head.push(Fld::new("rdate", "Purchase Bill Date", K::Date).val(s.ref_date.map(money::show_date).unwrap_or_default()).at(14.0, 112.0, 150.0, 120.0));
    }
    let mut grids = vec![];
    if let (false, Some(key)) = (cash_party(db, s)?, invoice_key(s)) {
        let open = voucher::pending_bills(db, key.abs(), if v.is_sale() { VType::Purchase } else { VType::Sales }, s.id, on)?;
        let old = s.adj.get(&key).cloned().unwrap_or_default();
        if !open.is_empty() || !old.is_empty() {
            let mut g = Grid::new("", (10.0, if v.is_sale() { 90.0 } else { 142.0 }), 5, vec![("Adjust advance / reference", 330.0, K::Pick(Src::Fixed(bill_options(&open)))), ("Amount (Rs.)", 130.0, K::Money)]);
            if !old.is_empty() {
                g.rows = old.iter().map(|(id, a)| Ok(Line { c: vec![Cell { t: voucher::bill_info(db, *id)?.number, id: *id, off: false }, Cell { t: money::money(*a), ..Default::default() }], ..Default::default() })).collect::<Res<_>>()?;
            }
            grids.push(g);
        }
    }
    Ok(Sheet::new(What::Due, "Bill Reference", head, grids))
}

fn bill_options(open: &[voucher::Bill]) -> Vec<Opt> {
    open.iter().map(|b| (b.id, b.number.clone(), format!("{} pending, due {}", money::money(b.pending), money::show_date(b.due)))).collect()
}

pub fn asks_bills(s: &Sheet) -> bool {
    match (&s.what, s.pos) {
        (What::Voucher(v), Pos::Cell(0, _, c)) if v.kind() == Kind::Accounting => if single_entry(*v) { c == 1 } else { c == 2 || c == 3 },
        (What::Master(Master::Account), Pos::Head(i)) => matches!(s.head[i].key, "op" | "dc"),
        _ => false,
    }
}

pub fn no_item(s: &Sheet) -> Res<()> {
    let What::Voucher(v) = s.what else { return Ok(()) };
    if v.kind() == Kind::Accounting {
        return Ok(());
    }
    for grid in s.grids.iter().take(if v.kind() == Kind::Stock { 2 } else { 1 }) {
        if let Some(n) = grid.rows.iter().position(|r| r.c[0].t.is_empty() && !r.c[1].t.is_empty()) {
            return Err(format!("Line {} has a quantity but no item. Choose the item, or remove the line with F9", n + 1));
        }
    }
    Ok(())
}

pub fn bills_sheet(db: &Db, s: &Sheet) -> Res<Option<Sheet>> {
    let (What::Voucher(v), Pos::Cell(0, r, _)) = (s.what.clone(), s.pos) else { return Ok(None) };
    let row = &s.grids[0].rows[r];
    let (party, amount, credit) = if single_entry(v) { (&row.c[0], m(&row.c[1].t), v == VType::Receipt) } else if m(&row.c[2].t) > 0 { (&row.c[1], m(&row.c[2].t), false) } else { (&row.c[1], m(&row.c[3].t), true) };
    if party.id == 0 || amount == 0 {
        return Ok(None);
    }
    let open = voucher::pending_bills(db, party.id, if credit { VType::Sales } else { VType::Purchase }, s.id, date_of(s)?)?;
    let key = row_key(v, row);
    let amount = s.grids[0].rows.iter().filter(|r| row_key(v, r) == key).map(|r| if single_entry(v) { m(&r.c[1].t) } else { m(&r.c[2].t) + m(&r.c[3].t) }).sum();
    let groups = db.party_groups()?;
    let can_make = db.accounts()?.iter().any(|a| a.id == party.id && groups.contains(&a.group_id));
    if open.is_empty() && !can_make {
        return Ok(None);
    }
    let mut list = bill_options(&open);
    if can_make {
        list.push((NEW_REF, "New Ref.".into(), "advance or new bill".into()));
    }
    let mut g = Grid::new("", (10.0, 52.0), 8, vec![("Adjust against bill", 190.0, K::Pick(Src::Fixed(list))), ("New Ref. No.", 105.0, K::Upper), ("Amount (Rs.)", 100.0, K::Money), ("Due Date", 80.0, K::Date)]);
    let cell = |t: String, id: i64, off: bool| Cell { t, id, off };
    let old = s.adj.get(&key).into_iter().flatten().map(|(id, a)| Ok(vec![
        cell(voucher::bill_info(db, *id)?.number, *id, false), cell(String::new(), 0, true), cell(money::money(*a), 0, false), cell(String::new(), 0, true),
    ]));
    let made = s.refs.get(&key).into_iter().flatten().map(|r| Ok(vec![
        cell("New Ref.".into(), NEW_REF, false), cell(r.number.clone(), 0, false), cell(money::money(r.amount), 0, false), cell(r.due.map(money::show_date).unwrap_or_default(), 0, false),
    ]));
    let rows: Vec<Line> = old.chain(made).map(|c: Res<_>| Ok(Line { c: c?, ..Default::default() })).collect::<Res<_>>()?;
    if !rows.is_empty() {
        g.rows = rows;
    }
    let vch = if s.text("no").is_empty() { &s.next_no } else { s.text("no") };
    let mut out = Sheet::new(What::Bills(amount), "Bill-by-bill Adjustment of Amount", vec![
        Fld::new("acc", "Account", K::Show).pick(party.id, party.t.clone()).at(10.0, 4.0, 80.0, 380.0),
        Fld::new("amt", "Amount", K::Show).val(format!("Rs. {} {}", money::money(amount), if credit { "Cr" } else { "Dr" })).at(10.0, 26.0, 80.0, 200.0),
        hidden("vch", vch), hidden("vdate", s.text("date")), hidden("side", if credit { "C" } else { "D" }),
    ], vec![g]);
    bills_foot(&mut out, amount);
    out.go_grid(0);
    Ok(Some(out))
}

pub fn from_oldest(db: &Db, s: &mut Sheet) -> Res<()> {
    let moved = matches!(s.pos, Pos::Head(i) if s.head[i].key == "status");
    let (bank, normal) = (s.pick_id("account"), money::parse_date(s.text(if moved { "from" } else { "normal" }))?);
    let status = money::parse_date(s.text("status"))?;
    let oldest = crate::bank::book(db, bank)?.into_iter().filter(|i| i.open(status)).map(|i| i.date).min();
    s.set("from", 0, money::show_date(oldest.map_or(normal, |d| d.min(normal))));
    Ok(())
}

pub fn units_fields() -> [Fld; 2] {
    let mut compound = Fld::new("compound", "Treat Main/Alt. Unit as Compound Unit ?", K::YesNo).val("N");
    compound.off = true;
    [Fld::new("units", "Report to be shown in", K::Pick(fixed(&["Main Unit", "Alt. Unit", "Both Units"]))).pick(1, "Main Unit"), compound]
}

fn units_toggle(s: &mut Sheet) {
    let both = s.pick_id("units") == 3;
    for f in s.head.iter_mut().filter(|f| f.key == "compound") {
        f.off = !both;
    }
}

pub fn price_list_fields(db: &Db, today: NaiveDate) -> Vec<Fld> {
    let purchase = !db.option(price_list_option(true)) && db.option(price_list_option(false));
    let mut cat = Fld::new("cat", "Price Category", K::Pick(fixed(&LETTERS))).pick(1, "A");
    cat.off = !db.option(price_list_option(!purchase));
    let side = Fld::new("side", "Prices for", K::Pick(fixed(&["Sales", "Purchase"]))).pick(if purchase { 2 } else { 1 }, if purchase { "Purchase" } else { "Sales" });
    vec![side, cat, hidden("to", money::show_date(today))]
}

pub fn numbers_fields(db: &Db, r: Report) -> Res<Vec<Fld>> {
    let types: Vec<&str> = VType::ALL.iter().map(|v| v.title()).collect();
    let mut head = vec![
        Fld::new("vtype", "Voucher Type", K::Pick(fixed(&types))).pick(vtype_id(VType::Sales), VType::Sales.title()),
        Fld::new("series", "Voucher Series", K::Pick(series_choice(db, VType::Sales)?)).pick(ALL_SERIES, "ALL"),
    ];
    if r == Report::DuplicateNos {
        head.push(Fld::new("across", "Consider Duplicate Vch No. across all series ?", K::YesNo).val("N"));
    }
    if matches!(r, Report::MissingNos | Report::UnsequencedNos) {
        head.push(Fld::new("prefix", "Prefix for Vch No", K::Upper));
        head.push(Fld::new("suffix", "Suffix for Vch No", K::Upper));
    }
    Ok(head)
}

const ALL_SERIES: i64 = -1;

fn series_choice(db: &Db, v: VType) -> Res<Src> {
    let own = db.series(v)?.into_iter().map(|x| (x.id, x.name, String::new()));
    Ok(Src::Fixed([(ALL_SERIES, "ALL".into(), String::new()), (0, "Main".into(), String::new())].into_iter().chain(own).collect()))
}

pub fn numbers_shown(s: &Sheet) -> Numbers {
    let vtype = usize::try_from(s.pick_id("vtype") - 1).ok().and_then(|i| VType::ALL.get(i).copied());
    let series = Some(s.pick_id("series")).filter(|n| vtype.is_some() && *n != ALL_SERIES);
    let typed = |k: &str| if s.f(k).is_some() { s.text(k).trim().to_string() } else { String::new() };
    Numbers { vtype, series, prefix: typed("prefix"), suffix: typed("suffix"), across: s.f("across").is_some() && s.yes("across") }
}

fn numbers_toggle(db: &Db, s: &mut Sheet) -> Res<()> {
    let kind = K::Pick(series_choice(db, numbers_shown(s).vtype.ok_or("Select the voucher type")?)?);
    if let Some(f) = s.head.iter_mut().find(|f| f.key == "series") {
        f.k = kind;
    }
    s.set("series", ALL_SERIES, "ALL");
    Ok(())
}

fn price_list_toggle(db: &Db, s: &mut Sheet) {
    let off = !db.option(price_list_option(s.pick_id("side") != 2));
    for f in s.head.iter_mut().filter(|f| f.key == "cat") {
        f.off = off;
    }
}

pub fn prices_shown(s: &Sheet) -> (bool, String) {
    (s.pick_id("side") == 2, if s.f("cat").is_some_and(|f| !f.off) { s.text("cat").into() } else { String::new() })
}

pub fn units_shown(s: &Sheet) -> Show {
    match s.pick_id("units") {
        2 => Show::Alt,
        3 if s.yes("compound") => Show::Compound,
        3 => Show::Both,
        _ => Show::Main,
    }
}

pub fn bank_fields(db: &Db, r: Report, from: NaiveDate, to: NaiveDate) -> Vec<Fld> {
    let mut head = vec![Fld::new("account", "Select Bank", K::Pick(Src::Bank))];
    head.push(Fld::new("from", "Starting Date", K::Date).val(money::show_date(from)));
    head.push(Fld::new("to", "Ending Date", K::Date).val(money::show_date(to)));
    if r == Report::BankUncleared {
        head.push(Fld::new("status", "Entries Status as on", K::Date).val(money::show_date(to)));
        head.push(hidden("normal", money::show_date(from)));
    }
    if r.bank_list() {
        head.push(Fld::new("by", "Account to be shown by", K::Pick(fixed(&["Name", "Alias", "Print Name"]))).pick(1, "Name"));
        head.push(Fld::new("snarr", "Show Short Narration ?", K::YesNo).val(if db.setting("brs_narr") == "Y" { "Y" } else { "N" }));
    }
    head
}

pub fn bank_options(s: &Sheet) -> Res<crate::bank::Options> {
    use crate::bank::By;
    Ok(crate::bank::Options {
        status: s.f("status").map(|f| money::parse_date(&f.t)).transpose()?,
        by: match s.pick_id("by") { 2 => By::Alias, 3 => By::Print, _ => By::Name },
        narration: s.yes("snarr"),
        behind: None,
    })
}

pub fn clear_sheet(db: &Db, key: BankKey) -> Res<Sheet> {
    let (i, same) = crate::bank::find(db, key)?;
    let start = if i.vtype.is_some() { i.date } else { db.company()?.books_from };
    let mut head = vec![
        Fld::new("vch", "Voucher", K::Show).val(format!("{} of {}", i.number, money::show_date(i.date))),
        Fld::new("amt", "Amount (Rs.)", K::Show).val(money::drcr(i.amount)),
    ];
    if i.cleared.is_some() {
        head.push(Fld::new("clear", "Clear Entry ?", K::YesNo).val("Y"));
    }
    head.push(Fld::new("date", "Clearing Date", K::Date).val(money::show_date(i.cleared.unwrap_or(start))));
    if same.len() > 1 {
        let mut f = Fld::new("whole", if i.cleared.is_some() { "Unclear Full Voucher ?" } else { "Clear Full Voucher ?" }, K::YesNo).val("N");
        f.off = i.cleared.is_some();
        head.push(f);
    }
    for (n, f) in head.iter_mut().enumerate() {
        f.at = (14.0, 8.0 + n as f32 * 26.0, 170.0, 220.0);
    }
    head.push(Fld::new("tip", "", K::Show).val(if same.len() > 1 { "Use the bank statement date. Lines already cleared keep theirs" } else { "Use the date on the bank statement" }).at(14.0, 8.0 + head.len() as f32 * 26.0, 0.0, 410.0));
    Ok(Sheet::new(What::Clear(key, start), "Enter Clearing Date", head, vec![]))
}

pub fn clear_toggle(s: &mut Sheet) {
    if !matches!(s.what, What::Clear(..)) || s.f("clear").is_none() {
        return;
    }
    let keep = s.yes("clear");
    for f in s.head.iter_mut() {
        match f.key {
            "date" => f.k = if keep { K::Date } else { K::Show },
            "whole" => f.off = keep,
            _ => {}
        }
    }
}

pub fn overlay_result(s: &Sheet) -> Res<Cmd> {
    let date = |k: &str| -> Res<Option<NaiveDate>> { if s.text(k).is_empty() { Ok(None) } else { money::parse_date(s.text(k)).map(Some) } };
    Ok(match &s.what {
        What::SerialSetup => Cmd::FeatureSettings(s.head.iter().filter(|f| serial::BUILT.contains(&f.key)).map(|f| (f.key, f.t.clone())).collect()),
        What::SerialNumbering if s.pick_id("numbering") != 1 => return Err("Automatic Numbering is not built yet. Choose Manual Numbering".into()),
        What::SerialNumbering => Cmd::SerialNumbering,
        What::SerialGen => {
            let count = s.text("count").parse().unwrap_or(0);
            if s.text("start").trim().is_empty() || count == 0 {
                return Err("Enter the Starting Serial No. and the No. of Serial Numbers".into());
            }
            Cmd::Generate(s.text("start").trim().to_string(), count)
        }
        What::TdsCalc => super::tds::calc_result(s)?,
        What::TdsRefs => super::tds::refs_result(s)?,
        What::Deposit => super::tds::deposit_result(s)?,
        What::TdsParty | What::TdsExpense => super::tds::account_result(s)?,
        What::Price => Cmd::Price(money::parse_money(s.text("price"))?, money::parse_pct(s.text("disc"))?),
        What::Due => {
            let v: Vec<(i64, i64)> = s.grids.iter().flat_map(|g| &g.rows).filter(|r| r.c[0].id > 0 && m(&r.c[1].t) > 0).map(|r| (r.c[0].id, m(&r.c[1].t))).collect();
            if v.iter().map(|x| x.1).sum::<i64>() > m(s.text("amt")) {
                return Err("The adjustments add up to more than the bill amount".into());
            }
            Cmd::Due(date("due")?, s.text("ref").into(), date("rdate")?, v)
        }
        What::Bills(amount) => {
            let (party, side, on) = (s.pick_id("acc"), if s.text("side") == "C" { -1 } else { 1 }, money::parse_date(s.text("vdate"))?);
            let (mut v, mut made, mut sum) = (vec![], vec![], 0);
            for r in s.grids[0].rows.iter().filter(|r| r.c[0].id != 0 && m(&r.c[2].t) > 0) {
                sum += m(&r.c[2].t);
                if r.c[0].id != NEW_REF {
                    v.push((r.c[0].id, m(&r.c[2].t)));
                    continue;
                }
                if r.c[1].t.trim().is_empty() {
                    return Err("Enter a number for the new reference".into());
                }
                if made.iter().any(|x: &BillRef| x.number.eq_ignore_ascii_case(r.c[1].t.trim())) {
                    return Err(format!("{} is listed twice", r.c[1].t.trim()));
                }
                let due = if r.c[3].t.is_empty() { None } else { Some(money::parse_date(&r.c[3].t)?) };
                made.push(BillRef { party_id: party, side, number: r.c[1].t.trim().into(), date: on, due, amount: m(&r.c[2].t) });
            }
            if sum > *amount {
                return Err("The bills add up to more than the amount".into());
            }
            Cmd::Bills(-party * side, v, made)
        }
        What::Openings(amount) => Cmd::Openings(opening_list(s, *amount)?),
        What::Pick(p) => Cmd::Picked(*p, s.pick_id("pick"), s.text("pick").into()),
        What::Clear(key, _) => {
            let on = if s.f("clear").is_some() && !s.yes("clear") { None } else { Some(date("date")?.ok_or("Enter the clearing date")?) };
            Cmd::Clear(*key, on, s.f("whole").is_some_and(|f| !f.off && f.t == "Y"))
        }
        What::Cheques(side) => Cmd::Cheques(*side, cheque_list(s, *side)?),
        What::Levels(sale) => Cmd::Levels(*sale, level_list(s, *sale)?),
        What::Critical => Cmd::Critical(s.text("minlevel").into(), s.text("reorder").into()),
        What::CancelNote => Cmd::Cancel(s.text("why").into()),
        What::Transport => {
            let t = Transport { transporter_id: s.pick_id("transporter"), grno: s.text("grno").into(), grdate: date("grdate")?, vehicle: s.text("vehicle").into(), station: s.text("station").into(), pin: s.text("pin").into() };
            Cmd::Transport(Some(t).filter(|t| !t.is_blank()))
        }
        What::BatchSetup => Cmd::FeatureSettings(s.head.iter().map(|f| (f.key, f.t.clone())).collect()),
        What::Numbering => Cmd::Numbering,
        What::Find => Cmd::Find(s.text("find").into()),
        _ => return Err("Nothing to accept".into()),
    })
}

const PARTY: &[(&str, &str)] = &[
    ("Country", "Country"), ("Type of Dealer", "Type of Dealer"), ("gstin", "GSTIN / UIN"), ("Aadhaar No.", "Aadhaar No."), ("IT PAN", "IT PAN"), ("email", "E-Mail"),
    ("mobile", "Mobile No."), ("WhatsApp No.", "WhatsApp No."), ("Tel. No.", "Tel. No."), ("Fax", "Fax"), ("Contact Person", "Contact Person"), ("Transport", "Transport"),
    ("Station", "Station"), ("PIN Code", "PIN Code"), ("Distance (KM)", "Distance (KM)"), ("days", "Credit Days"), ("limit", "Credit Limit (Rs.)"),
];
const BANK: &[&str] = &["Bank Name", "Bank A/C No.", "IFSC Code"];
const LETTERS: [&str; 26] = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z"];
const DEALERS: [&str; 5] = ["Regular", "Composition", "Un-Registered", "Consumer", "Unknown"];
const APPLIED: [&str; 3] = ["Main Unit", "Alternate Unit", "Both Unit"];
const DEFAULTS: [&str; 3] = ["Not Req.", "Main Unit", "Alt. Unit"];
const KINDS: [(&str, &str); 4] = [("taxable", "Taxable"), ("exempt", "Exempt"), ("nil", "Nil Rated"), ("none", "None")];

pub fn tax_kind(kind: &str) -> (i64, &'static str) {
    KINDS.iter().position(|k| k.0 == kind).map_or((0, ""), |n| (n as i64 + 1, KINDS[n].1))
}

pub fn bulk_tax_sheet(db: &Db) -> Res<Sheet> {
    let categories = db.tax_categories()?;
    let mut g = Grid::new("", (8.0, 4.0), 18, vec![("Item", 340.0, K::Show), ("Present Category", 180.0, K::Show), ("New Category", 180.0, K::Pick(Src::TaxCategory)), ("HSN/SAC", 110.0, K::Upper)]);
    let cell = |t: String, id: i64| Cell { t, id, off: false };
    g.rows = db.items()?.into_iter().map(|i| {
        let now = categories.iter().find(|c| c.id == i.tax_category_id).map_or(String::new(), |c| c.name.clone());
        Line { c: vec![cell(i.name, i.id), cell(now.clone(), 0), cell(now, i.tax_category_id), cell(i.hsn, 0)], ..Default::default() }
    }).collect();
    if g.rows.is_empty() {
        return Err("There are no items yet. Add an item first".into());
    }
    let mut s = Sheet::new(What::BulkTax, "Update Item Tax Category/HSN Code", vec![], vec![g]);
    s.pos = Pos::Cell(0, 0, 2);
    Ok(s)
}

pub fn save_bulk_tax(db: &mut Db, s: &Sheet) -> Res<usize> {
    let rows: Vec<(i64, i64, String)> = s.grids[0].rows.iter().filter(|r| r.c[0].id > 0).map(|r| (r.c[0].id, r.c[2].id, r.c[3].t.clone())).collect();
    db.update_item_tax(&rows)
}

fn columns(head: &mut [Fld], per: usize, label: f32, width: f32) {
    let step = if head.iter().filter(|f| !f.off).count().min(per) > 16 { 24.0 } else { 28.0 };
    for (n, f) in head.iter_mut().filter(|f| !f.off && f.k != K::Button).enumerate() {
        f.at = (10.0 + (n / per) as f32 * (label + width + 30.0), 4.0 + (n % per) as f32 * step, label, width);
    }
}

pub fn master_title(k: Master) -> &'static str {
    match k {
        Master::Account => "Account",
        Master::AccountGroup => "Account Group",
        Master::Item => "Item",
        Master::Sundry => "Bill Sundry",
        Master::Bom => "Bill of Material",
        Master::Series => "Voucher Series",
        Master::TaxCategory => "Tax Category",
        Master::TdsCategory => "TDS Category",
        Master::Simple(s) => s.title(),
    }
}

pub fn master_sheet(db: &Db, k: Master, id: i64) -> Res<Sheet> {
    let mut head = vec![Fld::new("name", "Name", K::Text)];
    let mut grids = vec![];
    match k {
        Master::Account => {
            head.push(Fld::new("alias", "(Alias)", K::Text));
            head.push(Fld::new("print", "Print Name", K::Text));
            head.push(Fld::new("group", "Group", K::Pick(Src::Group)));
            head.push(Fld::new("op", "Op. Bal. (Rs.)", K::Money));
            head.push(Fld::new("dc", "Dr/Cr", K::Pick(fixed(&["D", "C"]))).pick(1, "D"));
            for a in ["Address 1", "Address 2", "Address 3", "Address 4"] {
                head.push(Fld::new(a, a, K::Text));
            }
            head.push(Fld::new("state", "State / POS", K::Pick(Src::State)));
            for (key, label) in PARTY {
                let kind = match *key {
                    "Type of Dealer" => K::Pick(fixed(&DEALERS)),
                    "gstin" | "IT PAN" => K::Upper,
                    "days" => K::Int,
                    "limit" => K::Money,
                    _ => K::Text,
                };
                head.push(Fld::new(key, label, kind));
            }
            head.extend(BANK.iter().map(|b| Fld::new(b, b, K::Text)));
            if CATEGORIES.iter().any(|c| db.option(price_list_option(c.0))) {
                head.extend(CATEGORIES.map(|(sale, label)| Fld::new(category_key(sale), label, K::Show)));
            }
        }
        Master::AccountGroup => head.push(Fld::new("under", "Under Group", K::Pick(Src::Group))),
        Master::Item => {
            head.push(Fld::new("alias", "(Alias)", K::Text));
            head.push(Fld::new("print", "Print Name", K::Text));
            head.push(Fld::new("group", "Group", K::Pick(Src::Simple(Simple::ItemGroup))).pick(1, "General"));
            head.push(Fld::new("unit", "Unit", K::Pick(Src::Simple(Simple::Unit))));
            for (key, label, kind) in [("oq", "Op. Stock (Qty.)", K::Qty), ("ov", "Op. Stock (Value)", K::Money)] {
                head.push(Fld::new(key, label, kind));
            }
            let alt = db.option("altunit");
            if alt {
                head.push(Fld::new("altunit", "Alternate Unit", K::Pick(Src::Simple(Simple::Unit))));
                head.push(Fld::new("factor", "Con. Factor", K::Qty).val("1.000"));
                head.push(Fld::new("ctype", "Con. Type", K::Pick(fixed(&[]))).pick(1, ""));
                head.push(Fld::new("altoq", "Alt. Op. Stock (Qty.)", K::Show));
                head.push(hidden("wasunit", ""));
            }
            let none = db.tax_categories()?.into_iter().find(|c| c.kind == "none").map_or((0, String::new()), |c| (c.id, c.name));
            head.push(Fld::new("tax", "Tax Category", K::Pick(Src::TaxCategory)).pick(none.0, none.1));
            head.push(Fld::new("hsn", "HSN/SAC Code", K::Upper));
            if alt {
                for (key, label) in [("sale_on", "Sales Price applied on"), ("purc_on", "Purc. Price applied on")] {
                    head.push(Fld::new(key, label, K::Pick(fixed(&APPLIED))).pick(1, APPLIED[0]));
                }
            }
            for (key, label, kind) in [
                ("sale", "Sales Price", K::Money), ("altsale", "", K::Money), ("purc", "Purc. Price", K::Money), ("altpurc", "", K::Money), ("mrp", "M.R.P.", K::Money),
                ("min", "Min. Sales Price", K::Money), ("altmin", "", K::Money), ("def_sale", "Default Unit for Sales", K::Pick(fixed(&DEFAULTS))), ("def_purc", "Default Unit for Purc.", K::Pick(fixed(&DEFAULTS))),
                ("Item Description", "Item Description", K::Text), ("critical", "Set Critical Level (Y/N)", K::YesNo),
            ] {
                if alt || !(key.starts_with("alt") || key.starts_with("def_")) {
                    let f = Fld::new(key, label, kind);
                    head.push(if key.starts_with("def_") { f.pick(1, DEFAULTS[0]) } else if key == "critical" { f.val("Y") } else { f });
                }
            }
            if db.option("batch") {
                if let Some(at) = head.iter().position(|f| f.key == "Item Description") {
                    head.splice(at..at, [
                        Fld::new("batch", "Batch-wise Details", K::YesNo).val("Y"),
                        Fld::new("batch_dates", "Exp./Mfg. Date Required", K::Pick(fixed(&BATCH_DATES))).pick(1, BATCH_DATES[0]),
                        Fld::new("batch_days", "Expiry Days", K::Int).val("0"),
                    ]);
                }
            }
            if db.option("serial") {
                if let Some(at) = head.iter().position(|f| f.key == "Item Description") {
                    head.insert(at, Fld::new("serial", "Serial No.-wise Details", K::YesNo).val("Y"));
                }
            }
            head.push(Fld::new("levels", "", K::Button).val("..."));
            head.push(hidden("minlevel", ""));
            head.push(hidden("reorder", ""));
        }
        Master::Sundry => {
            head.push(Fld::new("sign", "Bill Sundry Type", K::Pick(fixed(&["Additive", "Subtractive"]))).pick(1, "Additive"));
            head.push(Fld::new("acc", "Account Head to Post", K::Pick(Src::Account)));
            head.push(Fld::new("pct", "Default Value (%)", K::Pct));
            head.push(Fld::new("pre", "Apply before tax ?", K::YesNo).val("N"));
        }
        Master::Bom => {
            head.push(Fld::new("item", "Item to Produce", K::Pick(Src::Item)));
            head.push(Fld::new("qty", "Quantity", K::Qty).val("1"));
            grids.push(Grid::new("Raw Material Consumed", (10.0, 84.0), 14, vec![("Item", 380.0, K::Pick(Src::Item)), ("Qty.", 110.0, K::Qty), ("Unit", 90.0, K::Show)]));
        }
        Master::Series => {
            let types: Vec<&str> = VType::ALL.iter().map(|v| v.title()).collect();
            head.insert(0, Fld::new("vtype", "Voucher Type", K::Pick(fixed(&types))).pick(1, VType::Sales.title()));
            head.push(Fld::new("numbering", "Numbering Type", K::Pick(fixed(&KINDS_OF_NUMBER))).pick(1, KINDS_OF_NUMBER[0]));
            head.push(Fld::new("repeat", "Duplicate Voucher Number", K::Pick(fixed(&NUMBER_RULES))).pick(1, NUMBER_RULES[0]));
            head.push(Fld::new("blank", "Blank Voucher Number", K::Pick(fixed(&NUMBER_RULES))).pick(1, NUMBER_RULES[0]));
            head.push(Fld::new("prefix", "Prefix", K::Upper));
            head.push(Fld::new("suffix", "Suffix", K::Upper));
            head.push(Fld::new("start", "Starting No.", K::Int).val("1"));
            head.push(Fld::new("digits", "No. of Digits", K::Int).val("0"));
            head.push(Fld::new("sample", "Sample Number", K::Show));
            head.push(Fld::new("restart", "Numbering", K::Show));
        }
        Master::TaxCategory => {
            head.push(Fld::new("kind", "Type", K::Pick(fixed(&KINDS.map(|k| k.1)))).pick(1, "Taxable"));
            head.push(Fld::new("rate", "GST Rate %", K::Pct));
        }
        Master::TdsCategory => {
            head[0].label = "TDS Category Name".into();
            head.push(Fld::new("section", "Section", K::Text));
            head.push(Fld::new("code", "Section Code", K::Upper));
            head.push(Fld::new("wef", "Date (w.e.f)", K::Date).val(money::show_date(db.company()?.books_from)));
            let mut g = Grid::new("", (10.0, 124.0), 12, vec![("Payee Category", 210.0, K::Show), ("Threshold Limit", 130.0, K::Money), ("TDS (With PAN) %", 140.0, K::Pct), ("TDS (Without PAN) %", 160.0, K::Pct), ("Surcharge %", 100.0, K::Pct)]);
            g.rows = tds::PAYEES.iter().map(|p| Line { c: [*p, "", "", "", ""].map(|t| Cell { t: t.into(), ..Default::default() }).to_vec(), ..Default::default() }).collect();
            grids.push(g);
        }
        Master::Simple(_) => {}
    }
    let mut s = Sheet::new(What::Master(k), &format!("{} {}", if id == 0 { "Add" } else { "Modify" }, master_title(k)), head, grids);
    s.id = id;
    if id != 0 {
        fill_master(db, &mut s, k, id)?;
    }
    arrange(db, &mut s)?;
    Ok(s)
}

fn fill_master(db: &Db, s: &mut Sheet, k: Master, id: i64) -> Res<()> {
    let gone = || "This record was not found".to_string();
    let named = |v: Vec<(i64, String)>, id: i64| v.into_iter().find(|x| x.0 == id).map_or(String::new(), |x| x.1);
    let item_name = |id: i64| -> Res<String> { Ok(db.items()?.into_iter().find(|i| i.id == id).map_or(String::new(), |i| i.name)) };
    match k {
        Master::Account => {
            let a = db.accounts()?.into_iter().find(|a| a.id == id).ok_or_else(gone)?;
            let g = db.groups()?.into_iter().map(|g| (g.id, g.name)).collect();
            s.set("name", 0, a.name);
            s.set("alias", 0, a.alias);
            s.set("print", 0, a.print_name);
            s.set("group", a.group_id, named(g, a.group_id));
            s.set("op", 0, money::money_blank(a.opening.abs()));
            s.openings = db.opening_bills(id)?;
            s.cheques = db.old_cheques(id)?;
            s.set("dc", if a.opening < 0 { 2 } else { 1 }, if a.opening < 0 { "C" } else { "D" });
            for (n, line) in a.address.lines().enumerate().take(4) {
                s.set(["Address 1", "Address 2", "Address 3", "Address 4"][n], 0, line);
            }
            s.set("state", a.state.parse().unwrap_or(0), state_name(&a.state));
            for (key, v) in [("gstin", a.gstin), ("mobile", a.mobile), ("email", a.email), ("limit", money::money_blank(a.credit_limit)), ("days", if a.credit_days > 0 { a.credit_days.to_string() } else { String::new() })] {
                s.set(key, 0, v);
            }
            for f in s.head.iter_mut() {
                if let Some(v) = a.extra.get(f.key) {
                    f.t = v.clone();
                    if CATEGORIES.iter().any(|c| category_key(c.0) == f.key) {
                        f.id = v.bytes().next().map_or(0, |b| i64::from(b) - i64::from(b'A') + 1);
                    }
                }
            }
        }
        Master::AccountGroup => {
            let all = db.groups()?;
            let g = all.iter().find(|g| g.id == id).ok_or_else(gone)?;
            s.set("name", 0, g.name.clone());
            let p = g.parent.unwrap_or(0);
            s.set("under", p, all.iter().find(|x| x.id == p).map_or(String::new(), |x| x.name.clone()));
            s.head[1].k = K::Show;
        }
        Master::Item => {
            let i = db.items()?.into_iter().find(|i| i.id == id).ok_or_else(gone)?;
            s.levels = i.levels.clone();
            s.levels_unit = i.alt.as_ref().map_or(0, |a| a.unit_id);
            s.set("group", i.group_id, named(db.simple(Simple::ItemGroup)?, i.group_id));
            s.set("unit", i.unit_id, named(db.simple(Simple::Unit)?, i.unit_id));
            s.set("tax", i.tax_category_id, db.tax_categories()?.into_iter().find(|c| c.id == i.tax_category_id).map_or(String::new(), |c| c.name));
            if s.f("serial").is_some() {
                s.set("serial", 0, if i.serial() { "Y" } else { "N" });
            }
            if s.f("batch").is_some() {
                s.set("batch", 0, if i.batch() { "Y" } else { "N" });
                let dates = BATCH_DATES.iter().position(|d| i.extra.get("batch_dates").is_some_and(|v| v == d)).unwrap_or(0);
                s.set("batch_dates", dates as i64 + 1, BATCH_DATES[dates]);
                s.set("batch_days", 0, i.extra.get("batch_days").cloned().unwrap_or_else(|| "0".into()));
            }
            for (key, v) in [
                ("name", i.name), ("alias", i.alias), ("print", i.print_name), ("hsn", i.hsn), ("oq", if i.opening_qty > 0 { money::qty(i.opening_qty) } else { String::new() }),
                ("ov", money::money_blank(i.opening_value)), ("sale", money::money_blank(i.sale_price)), ("purc", money::money_blank(i.purchase_price)), ("mrp", money::money_blank(i.mrp)),
                ("min", money::money_blank(i.min_price)), ("minlevel", level_text(i.min_level)), ("reorder", level_text(i.reorder)), ("critical", if i.min_level > 0 || i.reorder > 0 { "Y" } else { "N" }.into()), ("Item Description", i.extra.get("Item Description").cloned().unwrap_or_default()),
            ] {
                s.set(key, 0, v);
            }
            if s.f("altunit").is_some() {
                let units = db.simple(Simple::Unit)?;
                let a = i.alt.clone().unwrap_or_else(|| AltUnit { unit_id: i.unit_id, factor: 1000, ..Default::default() });
                s.set("altunit", a.unit_id, named(units, a.unit_id));
                s.set("wasunit", i.unit_id, "");
                s.set("factor", 0, factor_text(a.factor));
                s.set("ctype", 1 + i64::from(a.main_per_alt), "");
                for (key, on) in [("sale_on", a.sale_on), ("purc_on", a.purc_on)] {
                    s.set(key, on + 1, APPLIED[(on as usize).min(2)]);
                }
                for (key, unit) in [("def_sale", a.default_sale), ("def_purc", a.default_purc)] {
                    s.set(key, unit + 1, DEFAULTS[(unit as usize).min(2)]);
                }
                for (key, v) in [("altsale", a.sale_price), ("altmin", a.min_price), ("altpurc", a.purchase_price)] {
                    s.set(key, 0, money::money_blank(v));
                }
            }
        }
        Master::Sundry => {
            let x = db.sundries()?.into_iter().find(|x| x.id == id).ok_or_else(gone)?;
            s.set("name", 0, x.name);
            s.set("sign", if x.sign > 0 { 1 } else { 2 }, if x.sign > 0 { "Additive" } else { "Subtractive" });
            s.set("acc", x.account_id, db.accounts()?.into_iter().find(|a| a.id == x.account_id).map_or(String::new(), |a| a.name));
            s.set("pct", 0, if x.pct > 0 { money::pct(x.pct) } else { String::new() });
            s.set("pre", 0, if x.before_tax { "Y" } else { "N" });
        }
        Master::Bom => {
            let b = db.boms()?.into_iter().find(|b| b.id == id).ok_or_else(gone)?;
            s.set("name", 0, b.name);
            s.set("item", b.item_id, item_name(b.item_id)?);
            s.set("qty", 0, money::qty(b.qty));
            s.grids[0].rows = b.lines.iter().map(|l| Ok(Line { c: vec![Cell { t: item_name(l.0)?, id: l.0, off: false }, Cell { t: money::qty(l.1), ..Default::default() }, Cell::default()], ..Default::default() })).collect::<Res<_>>()?;
        }
        Master::Series => {
            let x = if id < 0 { main_series(db, id)? } else { db.all_series()?.into_iter().find(|x| x.id == id).ok_or_else(gone)? };
            for (key, n, names) in [("numbering", x.rules.kind, &KINDS_OF_NUMBER[..]), ("repeat", x.rules.repeat, &NUMBER_RULES[..]), ("blank", x.rules.blank, &NUMBER_RULES[..])] {
                s.set(key, n + 1, names.get(n as usize).copied().unwrap_or_default());
            }
            s.set("vtype", vtype_id(x.vtype), x.vtype.title());
            for (key, v) in [("name", x.name), ("prefix", x.prefix), ("suffix", x.suffix), ("start", x.start.to_string()), ("digits", x.digits.to_string())] {
                s.set(key, 0, v);
            }
        }
        Master::TaxCategory => {
            let c = db.tax_categories()?.into_iter().find(|c| c.id == id).ok_or_else(gone)?;
            s.set("name", 0, c.name);
            let kind = tax_kind(&c.kind);
            s.set("kind", kind.0, kind.1);
            s.set("rate", 0, if c.rate > 0 { money::pct(c.rate) } else { String::new() });
        }
        Master::Simple(t) => s.set("name", 0, named(db.simple(t)?, id)),
        Master::TdsCategory => {
            let c = tds::categories(db)?.into_iter().find(|c| c.id == id).ok_or_else(gone)?;
            s.set("name", 0, c.name);
            s.set("section", 0, c.section);
            s.set("code", 0, c.code);
            if !c.wef.is_empty() {
                s.set("wef", 0, money::show_date(money::from_iso(&c.wef)));
            }
            for r in &c.rates {
                if let Some(l) = s.grids[0].rows.get_mut(r.payee as usize) {
                    l.c[1].t = money::money_blank(r.threshold);
                    for (n, v) in [(2, r.with_pan), (3, r.without_pan), (4, r.surcharge)] {
                        l.c[n].t = money::pct(v);
                    }
                }
            }
        }
    }
    Ok(())
}

fn arrange(db: &Db, s: &mut Sheet) -> Res<()> {
    if let What::Master(Master::Account) = s.what {
        let g = s.pick_id("group");
        let party = db.party_groups()?.contains(&g);
        let bank = db.group_tree("Bank Accounts")?.contains(&g) || db.group_tree("Bank O/D Account")?.contains(&g);
        for f in s.head.iter_mut() {
            if PARTY.iter().any(|p| p.0 == f.key) || f.key == "state" || f.key.starts_with("Address") {
                f.off = !(party || (bank && f.key.starts_with("Address")));
            }
            if BANK.contains(&f.key) {
                f.off = !(party || bank);
            }
            if let Some((sale, _)) = CATEGORIES.iter().find(|c| category_key(c.0) == f.key) {
                f.off = !party;
                f.k = if db.option(price_list_option(*sale)) { K::Pick(categories()) } else { K::Show };
            }
        }
    }
    if let What::Master(Master::Series) = s.what {
        let (manual, main) = (s.pick_id("numbering") == MANUAL + 1, s.id < 0);
        for f in s.head.iter_mut() {
            f.k = match f.key {
                "vtype" | "name" if main => K::Show,
                "repeat" | "blank" => if manual { K::Pick(fixed(&NUMBER_RULES)) } else { K::Show },
                "prefix" | "suffix" => if manual || main { K::Show } else { K::Upper },
                "start" | "digits" => if manual || main { K::Show } else { K::Int },
                _ => continue,
            };
        }
        if main {
            s.pos = Pos::Head(s.head.iter().position(|f| f.key == "numbering").unwrap_or(0));
        }
        show_sample(s);
    }
    if let What::Master(Master::TaxCategory) = s.what {
        let off = s.pick_id("kind") != 1;
        for f in s.head.iter_mut().filter(|f| f.key == "rate") {
            f.off = off;
        }
    }
    if let What::Master(Master::Item) = s.what {
        arrange_units(db, s)?;
        level_toggle(s);
        batch_toggle(s);
    }
    let label = if s.what == What::Master(Master::Series) { 190.0 } else { 160.0 };
    columns(&mut s.head, 20, label, 290.0);
    if let Some((x, y, w, _)) = s.f("critical").map(|f| f.at) {
        for f in s.head.iter_mut().filter(|f| matches!(f.key, "critical" | "levels")) {
            f.at = if f.key == "critical" { (x, y, w, 40.0) } else { (x + w + 48.0, y, 0.0, 34.0) };
        }
    }
    for f in s.head.iter_mut().filter(|f| CATEGORIES.iter().any(|c| category_key(c.0) == f.key)) {
        (f.at.2, f.at.3) = (240.0, label + 290.0 - 240.0);
    }
    Ok(())
}

fn categories() -> Src {
    Src::Fixed(std::iter::once((0, String::new(), "No category".to_string())).chain(('A'..='Z').zip(1..).map(|(c, n)| (n, c.to_string(), String::new()))).collect())
}

fn factor_text(v: i64) -> String {
    format!("{}.{:03}", v / 1000, v % 1000)
}

fn typed_alt(s: &Sheet) -> Option<AltUnit> {
    let (main, unit_id) = (s.pick_id("unit"), s.pick_id("altunit"));
    if main == 0 || unit_id == 0 || unit_id == main {
        return None;
    }
    let on = |key: &str| (s.pick_id(key) - 1).clamp(ON_MAIN, ON_BOTH);
    Some(AltUnit {
        unit_id, factor: q(s.text("factor")), main_per_alt: s.pick_id("ctype") == 2, sale_on: on("sale_on"), purc_on: on("purc_on"),
        sale_price: m(s.text("altsale")), min_price: m(s.text("altmin")), purchase_price: m(s.text("altpurc")), default_sale: on("def_sale"), default_purc: on("def_purc"),
    })
}

fn arrange_units(db: &Db, s: &mut Sheet) -> Res<()> {
    if s.f("altunit").is_none() {
        return Ok(());
    }
    let units = db.simple(Simple::Unit)?;
    let alt = typed_alt(s);
    let main = unit_name(&units, s.pick_id("unit")).to_string();
    let other = alt.as_ref().map(|a| unit_name(&units, a.unit_id).to_string());
    let kinds = other.as_ref().map(|o| [format!("{o}/{main}"), format!("{main}/{o}")]);
    let at = usize::from(s.pick_id("ctype") == 2);
    s.set("ctype", at as i64 + 1, kinds.as_ref().map_or(String::new(), |k| k[at].clone()));
    let stock = alt.as_ref().filter(|a| a.factor > 0 && !s.text("oq").is_empty()).map(|a| {
        let (num, den) = a.ratio();
        money::qty(voucher::in_unit(voucher::in_main(q(s.text("oq")), None), Some(voucher::Alt { unit_id: a.unit_id, num, den })))
    });
    s.set("altoq", 0, stock.unwrap_or_default());
    let on = |a: &Option<AltUnit>, sale: bool| a.as_ref().map(|a| if sale { a.sale_on } else { a.purc_on });
    let (sale_on, purc_on) = (on(&alt, true), on(&alt, false));
    for f in s.head.iter_mut() {
        let (kind, open) = match f.key {
            "factor" => (K::Qty, alt.is_some()),
            "ctype" => (K::Pick(fixed(&kinds.as_ref().map_or_else(Vec::new, |k| k.iter().map(String::as_str).collect()))), alt.is_some()),
            "sale_on" | "purc_on" => (K::Pick(fixed(&APPLIED)), alt.is_some()),
            "def_sale" | "def_purc" => (K::Pick(fixed(&DEFAULTS)), alt.is_some()),
            "sale" | "min" => (K::Money, sale_on != Some(ON_ALT)),
            "altsale" | "altmin" => (K::Money, sale_on.is_some_and(|x| x != ON_MAIN)),
            "purc" => (K::Money, purc_on != Some(ON_ALT)),
            "altpurc" => (K::Money, purc_on.is_some_and(|x| x != ON_MAIN)),
            _ => continue,
        };
        f.k = if open { kind } else { K::Show };
        let (name, alternate) = match f.key {
            "sale" => ("Sales Price", false),
            "altsale" => ("Sales Price", true),
            "purc" => ("Purc. Price", false),
            "altpurc" => ("Purc. Price", true),
            "min" => ("Min. Sales Price", false),
            "altmin" => ("Min. Sales Price", true),
            _ => continue,
        };
        f.label = match &other {
            Some(o) => format!("{name} ({})", if alternate { o } else { &main }),
            None if alternate => format!("{name} (Alt.)"),
            None => name.into(),
        };
    }
    Ok(())
}

fn master_commit(db: &Db, s: &mut Sheet, k: Master, out: &str) -> Res<()> {
    let key = if let Pos::Head(i) = s.pos { s.head[i].key } else { "" };
    if key == "name" && s.text("print").is_empty() {
        s.set("print", 0, out);
    }
    if key == "gstin" && out.len() == 15 {
        state_from_gstin(s, out)?;
        s.set("Type of Dealer", 1, "Regular");
    }
    if k == Master::Account && key == "group" {
        let g = db.groups()?.into_iter().find(|g| g.id == s.pick_id("group")).ok_or("Select the account group")?;
        let cr = matches!(g.nature.as_str(), "L" | "I");
        if s.text("op").is_empty() {
            s.set("dc", if cr { 2 } else { 1 }, if cr { "C" } else { "D" });
        }
        let home = db.company()?.state;
        if s.text("state").is_empty() {
            s.set("state", home.parse().unwrap_or(0), state_name(&home));
            s.set("Country", 0, "India");
            s.set("Type of Dealer", 3, "Un-Registered");
        }
        arrange(db, s)?;
    }
    if k == Master::Item && s.f("altunit").is_some() {
        if key == "unit" {
            let main = s.pick_id("unit");
            if s.pick_id("altunit") == 0 || s.pick_id("altunit") == s.pick_id("wasunit") {
                s.set("altunit", main, out);
            }
            s.set("wasunit", main, "");
        }
        if key == "factor" {
            s.set("factor", 0, factor_text(q(out)));
        }
        arrange(db, s)?;
    }
    if key == "critical" {
        level_toggle(s);
    }
    if key == "batch" {
        batch_toggle(s);
    }
    if k == Master::Series {
        let at = s.pos;
        arrange(db, s)?;
        s.pos = at;
    }
    if k == Master::TaxCategory && key == "kind" {
        arrange(db, s)?;
    }
    if k == Master::Bom {
        let (items, units) = (db.items()?, db.simple(Simple::Unit)?);
        for r in &mut s.grids[0].rows {
            r.c[2].t = items.iter().find(|i| i.id == r.c[0].id).and_then(|i| units.iter().find(|u| u.0 == i.unit_id)).map_or(String::new(), |u| u.1.clone());
        }
    }
    Ok(())
}

fn vtype_id(v: VType) -> i64 {
    VType::ALL.iter().position(|x| *x == v).map_or(0, |i| i as i64 + 1)
}

fn series_of(s: &Sheet) -> Res<Series> {
    let vtype = usize::try_from(s.pick_id("vtype") - 1).ok().and_then(|i| VType::ALL.get(i).copied()).ok_or("Select the voucher type")?;
    let start = s.text("start").parse().map_err(|_| "Enter the starting number")?;
    let digits = s.text("digits").parse().unwrap_or(0);
    Ok(Series { id: s.id, vtype, name: s.text("name").trim().into(), prefix: s.text("prefix").into(), suffix: s.text("suffix").into(), start, digits, rules: Rules { kind: (s.pick_id("numbering") - 1).max(0), repeat: (s.pick_id("repeat") - 1).max(0), blank: (s.pick_id("blank") - 1).max(0) } })
}

const KINDS_OF_NUMBER: [&str; 2] = ["Automatic", "Manual"];
const NUMBER_RULES: [&str; 3] = ["Warning Only", "Don't Allow", "No Action"];

pub fn main_series(db: &Db, id: i64) -> Res<Series> {
    let vtype = usize::try_from(-id - 1).ok().and_then(|i| VType::ALL.get(i).copied()).ok_or("Select the voucher type")?;
    Ok(Series { id, vtype, name: "Main".into(), prefix: String::new(), suffix: "/{FY}".into(), start: 1, digits: 0, rules: db.numbering(vtype, 0)? })
}

fn show_sample(s: &mut Sheet) {
    if s.pick_id("numbering") == MANUAL + 1 {
        s.set("sample", 0, "You type it");
        s.set("restart", 0, "");
        return;
    }
    let fy = money::fy_label(chrono::Local::now().date_naive());
    let (n, note) = series_of(s).map_or_else(|_| Default::default(), |x| (x.number(x.start, &fy), if x.restarts() { "Restarts at 1 every 1 April" } else { "Carries on every year" }));
    s.set("sample", 0, n);
    s.set("restart", 0, note);
}

pub fn save_master(db: &mut Db, s: &Sheet, k: Master) -> Res<(i64, String)> {
    let name = s.text("name").trim().to_string();
    let id = match k {
        Master::Account => {
            let mut a = db.accounts()?.into_iter().find(|a| a.id == s.id).unwrap_or_else(|| Account { id: 0, ..Default::default() });
            let op = m(s.text("op"));
            a.name = name.clone();
            a.alias = s.text("alias").into();
            a.print_name = s.text("print").into();
            a.group_id = s.pick_id("group");
            a.opening = if s.text("dc") == "C" { -op } else { op };
            let shown = s.f("state").is_some_and(|f| !f.off);
            a.address = ["Address 1", "Address 2", "Address 3", "Address 4"].map(|k| s.text(k).trim()).join("\n").trim_end().into();
            a.state = if shown && s.pick_id("state") > 0 { format!("{:02}", s.pick_id("state")) } else { String::new() };
            a.gstin = if shown { s.text("gstin").into() } else { String::new() };
            a.mobile = s.text("mobile").into();
            a.email = s.text("email").into();
            a.credit_days = s.text("days").parse().unwrap_or(0);
            a.credit_limit = m(s.text("limit"));
            if s.text("Type of Dealer") == "Regular" && shown && a.gstin.is_empty() {
                return Err("Enter the GSTIN, or set Type of Dealer to Un-Registered".into());
            }
            for f in s.head.iter().filter(|f| !f.off && (BANK.contains(&f.key) || PARTY.iter().any(|p| p.0 == f.key && p.1 == f.key))) {
                a.extra.insert(f.key.into(), f.t.clone());
            }
            for f in s.head.iter().filter(|f| !f.off && CATEGORIES.iter().any(|c| category_key(c.0) == f.key)) {
                a.extra.insert(f.key.into(), f.t.clone());
            }
            for (key, value) in &s.tds_info {
                a.extra.insert((*key).into(), value.clone());
            }
            db.save_account_all(&a, &s.openings, &s.cheques)?
        }
        Master::AccountGroup if s.id > 0 => {
            db.rename_group(s.id, &name)?;
            s.id
        }
        Master::AccountGroup => db.add_group(&name, s.pick_id("under"))?,
        Master::Item => {
            let mut i = db.items()?.into_iter().find(|i| i.id == s.id).unwrap_or_else(|| Item { id: 0, ..Default::default() });
            i.levels = s.levels.clone();
            i.name = name.clone();
            i.alias = s.text("alias").into();
            i.print_name = s.text("print").into();
            (i.group_id, i.unit_id) = (s.pick_id("group"), s.pick_id("unit"));
            i.hsn = s.text("hsn").into();
            i.tax_category_id = s.pick_id("tax");
            if s.f("altunit").is_some() {
                i.alt = typed_alt(s);
            } else if let Some(a) = i.alt.as_mut() {
                if a.sale_on == ON_ALT && (m(s.text("sale")) != i.sale_price || m(s.text("min")) != i.min_price) {
                    a.sale_on = ON_BOTH;
                }
                if a.purc_on == ON_ALT && m(s.text("purc")) != i.purchase_price {
                    a.purc_on = ON_BOTH;
                }
            }
            (i.sale_price, i.purchase_price, i.mrp, i.min_price) = (m(s.text("sale")), m(s.text("purc")), m(s.text("mrp")), m(s.text("min")));
            (i.opening_qty, i.opening_value) = (q(s.text("oq")), m(s.text("ov")));
            (i.min_level, i.reorder) = if s.yes("critical") { (q(s.text("minlevel")), q(s.text("reorder"))) } else { (0, 0) };
            if s.f("batch").is_some() {
                for key in ["batch", "batch_dates", "batch_days"] {
                    i.extra.insert(key.into(), s.text(key).into());
                }
            }
            if s.f("serial").is_some() {
                i.extra.insert("serial".into(), s.text("serial").into());
            }
            i.extra.remove("Tax Category");
            i.extra.insert("Item Description".into(), s.text("Item Description").into());
            db.save_item(&i)?
        }
        Master::Sundry => db.save_sundry(&Sundry { id: s.id, name: name.clone(), sign: if s.pick_id("sign") == 2 { -1 } else { 1 }, account_id: s.pick_id("acc"), pct: money::parse_pct(s.text("pct"))?, before_tax: s.yes("pre") })?,
        Master::Bom => {
            let lines = s.grids[0].rows.iter().filter(|r| !r.c[0].t.is_empty()).map(|r| (r.c[0].id, q(&r.c[1].t))).collect();
            db.save_bom(&Bom { id: s.id, name: name.clone(), item_id: s.pick_id("item"), qty: q(s.text("qty")), lines })?
        }
        Master::Series => db.save_series(&series_of(s)?)?,
        Master::TaxCategory => {
            let kind = KINDS.get((s.pick_id("kind") - 1).max(0) as usize).map_or("", |k| k.0);
            let rate = if kind == "taxable" { money::parse_pct(s.text("rate"))? } else { 0 };
            db.save_tax_category(&TaxCategory { id: s.id, name: name.clone(), kind: kind.into(), rate })?
        }
        Master::Simple(t) => db.save_simple(t, s.id, &name)?,
        Master::TdsCategory => {
            let pct = |t: &str| if t.is_empty() { Ok(0) } else { money::parse_pct(t) };
            let mut rates = vec![];
            for (payee, r) in s.grids[0].rows.iter().take(tds::PAYEES.len()).enumerate() {
                if r.c[1..].iter().any(|c| !c.t.is_empty()) {
                    rates.push(tds::Rate { payee: payee as i64, threshold: m(&r.c[1].t), with_pan: pct(&r.c[2].t)?, without_pan: pct(&r.c[3].t)?, surcharge: pct(&r.c[4].t)? });
                }
            }
            let account_id = tds::categories(db)?.iter().find(|c| c.id == s.id).map_or(0, |c| c.account_id);
            let wef = money::iso(money::parse_date(s.text("wef"))?);
            tds::save_category(db, &tds::Category { id: s.id, name: name.clone(), section: s.text("section").into(), code: s.text("code").into(), wef, account_id, rates })?
        }
    };
    Ok((id, name))
}

pub fn delete_master(db: &mut Db, k: Master, id: i64) -> Res<()> {
    match k {
        Master::Account => db.delete_account(id),
        Master::AccountGroup => db.delete_group(id),
        Master::Item => db.delete_item(id),
        Master::Sundry => db.delete_other("bill_sundry", id),
        Master::Bom => db.delete_other("bom", id),
        Master::Series if id < 0 => Err("Main is the built-in series, so it cannot be deleted".into()),
        Master::Series => db.delete_other("voucher_series", id),
        Master::TaxCategory => db.delete_other("tax_category", id),
        Master::Simple(s) => db.delete_simple(s, id),
        Master::TdsCategory => tds::delete_category(db, id),
    }
}

pub fn company_sheet(c: Option<&Company>, today: NaiveDate) -> Sheet {
    let blank = Company { books_from: money::fy_start(today), ..Default::default() };
    let v = c.unwrap_or(&blank);
    let mut head = vec![
        Fld::new("name", "Company Name", K::Text).val(v.name.clone()),
        Fld::new("address", "Address", K::Text).val(v.address.clone()),
        Fld::new("state", "State", K::Pick(Src::State)).pick(v.state.parse().unwrap_or(0), state_name(&v.state)),
        Fld::new("gstin", "GSTIN (blank if none)", K::Upper).val(v.gstin.clone()),
        Fld::new("mobile", "Mobile No.", K::Text).val(v.mobile.clone()),
        Fld::new("email", "E-Mail", K::Text).val(v.email.clone()),
        Fld::new("from", "Books Start From", K::Date).val(money::show_date(v.books_from)),
        Fld::new("upi", "UPI ID", K::Text).val(v.upi.clone()),
        Fld::new("freeze", "Freeze Entries Up To", K::Date).val(v.freeze.map(money::show_date).unwrap_or_default()),
    ];
    columns(&mut head, 20, 170.0, 380.0);
    let mut s = Sheet::new(What::Company { create: c.is_none() }, if c.is_none() { "Create Company" } else { "Modify Company" }, head, vec![]);
    s.id = i64::from(c.is_some());
    s
}

pub fn company_of(s: &Sheet) -> Res<Company> {
    let freeze = s.text("freeze");
    Ok(Company {
        name: s.text("name").into(), address: s.text("address").into(), state: if s.pick_id("state") > 0 { format!("{:02}", s.pick_id("state")) } else { String::new() },
        gstin: s.text("gstin").into(), mobile: s.text("mobile").into(), email: s.text("email").into(), books_from: money::parse_date(s.text("from"))?,
        freeze: if freeze.is_empty() { None } else { Some(money::parse_date(freeze)?) }, upi: s.text("upi").into(),
    })
}

pub fn import_sheet(refs: bool) -> Sheet {
    let mut head = vec![];
    if !refs {
        head.push(Fld::new("kind", "What to import", K::Pick(fixed(&[Import::Accounts.title(), Import::Items.title()]))).pick(1, Import::Accounts.title()));
    }
    head.push(Fld::new("file", "Excel or CSV file", K::Text));
    columns(&mut head, 14, 130.0, 560.0);
    let mut s = Sheet::new(What::Import(refs), if refs { "Import Opening References from Excel" } else { "Import Masters from Excel" }, head, vec![]);
    s.pos = Pos::Head(s.head.len() - 1);
    import_help(&mut s);
    s
}

pub fn import_kind(s: &Sheet) -> Import {
    match s.what {
        What::Import(true) => Import::Bills,
        _ if s.pick_id("kind") == 2 => Import::Items,
        _ => Import::Accounts,
    }
}

pub fn import_help(s: &mut Sheet) {
    let how = "F4 to choose a file, or drop it on this window\nF5 for an empty sample sheet to fill in\nF2 to check the file. Nothing is saved until\nyou have seen the result and agreed";
    s.info = vec![("How it works", how.into()), (import_kind(s).title(), import_kind(s).help())];
}

pub fn backup_sheet(p: &Plan) -> Sheet {
    let yn = |b| if b { "Y" } else { "N" };
    let mut head: Vec<Fld> = DAYS.iter().zip(&p.days).map(|(d, f)| Fld::new(d, d, K::Text).val(f.clone())).collect();
    columns(&mut head, 20, 110.0, 560.0);
    for (n, (k, l, v)) in [("prompt", "Prompt for backup at the time of closing the company ?", p.prompt), ("enforce", "Enforce backup at the time of closing the company ?", p.enforce)].into_iter().enumerate() {
        head.push(Fld::new(k, l, K::YesNo).val(yn(v)).at(10.0, 212.0 + n as f32 * 28.0, 400.0, 40.0));
    }
    let mut s = Sheet::new(What::BackupSetup, "Backup Configuration", head, vec![]);
    let how = "Choose a folder for each day, for example\non a USB drive. F4 opens the folder list.\nF7 copies this folder to the days below.\n\nA blank day, or a folder that cannot be\nused, goes to the Backups folder next to\nyour company files.\n\nEnforce makes the backup without asking.\nOld backups are never deleted.";
    s.info = vec![("How it works", how.into())];
    backup_toggle(&mut s);
    s
}

pub fn backup_toggle(s: &mut Sheet) {
    if s.what != What::BackupSetup {
        return;
    }
    let ask = s.yes("prompt");
    if !ask {
        s.set("enforce", 0, "N");
    }
    if let Some(f) = s.head.iter_mut().find(|f| f.key == "enforce") {
        f.k = if ask { K::YesNo } else { K::Show };
    }
}

pub fn backup_plan(s: &Sheet) -> Plan {
    Plan { days: DAYS.map(|d| s.text(d).to_string()), prompt: s.yes("prompt"), enforce: s.yes("enforce"), ..Plan::default() }
}

pub const TDS_DEFAULTS: &str = "Create Default TDS Categories";

pub fn tds_button(s: &Sheet) -> bool {
    s.what == What::Options && matches!(s.pos, Pos::Head(i) if s.head[i].key == "tds_defaults")
}

pub fn tds_changed(db: Option<&Db>, s: &mut Sheet) -> Res<()> {
    match s.what {
        What::Options => {
            let off = !s.yes("tds");
            s.head.iter_mut().filter(|f| f.key == "tds_defaults").for_each(|f| f.off = off);
        }
        What::TdsParty | What::TdsExpense => super::tds::account_toggle(s),
        What::TdsCalc => super::tds::calc_refresh(db.ok_or("Open a company first")?, s)?,
        What::Deposit => super::tds::deposit_changed(db.ok_or("Open a company first")?, s)?,
        _ => {}
    }
    Ok(())
}

pub fn options_sheet(db: &Db) -> Sheet {
    let mut head: Vec<Fld> = FEATURES.iter().map(|(k, l)| Fld::new(k, l, K::YesNo).val(if db.option(k) { "Y" } else { "N" })).collect();
    columns(&mut head, 20, 280.0, 40.0);
    if let Some((x, y)) = head.iter().find(|f| f.key == "tds").map(|f| (f.at.0, f.at.1)) {
        let mut b = Fld::new("tds_defaults", "", K::Button).val(TDS_DEFAULTS).at(x + 340.0, y, 0.0, 300.0);
        b.off = !db.option("tds");
        let at = head.iter().position(|f| f.key == "tds").map_or(head.len(), |i| i + 1);
        head.insert(at, b);
    }
    let mut s = Sheet::new(What::Options, "Features / Options", head, vec![]);
    s.settings = batch::SETTINGS.iter().map(|x| (x.0, batch::setting(db, x.0))).chain(serial::SETTINGS.iter().map(|x| (x.0, serial::setting(db, x.0)))).collect();
    s
}

fn setup_sheet(db: &Db, what: What, title: &str, settings: &[print::Setting]) -> Sheet {
    let mut head: Vec<Fld> = settings.iter().map(|x| {
        let v = print::setting(db, x);
        let choices: &[&str] = match x.0 {
            "inv_copies" => &["1", "2", "3"],
            "slip_copies" => &["1", "2"],
            "inv_paper" => &["A4", "A5"],
            "inv_logo_pos" => &print::LOGO_PLACES,
            "inv_logo_type" => &print::LOGO_TYPES,
            _ => &[],
        };
        if !choices.is_empty() {
            let id = choices.iter().position(|c| *c == v).map_or(1, |i| i as i64 + 1);
            return Fld::new(x.0, x.1, K::Pick(fixed(choices))).pick(id, v);
        }
        let kind = match x.0 {
            "inv_ifsc" => K::Upper,
            "inv_logo_h" | "inv_logo_w" => K::Money,
            _ if matches!(x.2, "Y" | "N") => K::YesNo,
            _ => K::Text,
        };
        Fld::new(x.0, x.1, kind).val(v)
    }).collect();
    columns(&mut head, 14, 200.0, 280.0);
    Sheet::new(what, title, head, vec![])
}

pub fn invoice_setup_sheet(db: &Db) -> Sheet {
    let mut s = setup_sheet(db, What::InvoiceSetup, "Invoice / Document Printing", &print::INVOICE_SETTINGS);
    for (key, line, x, label, w) in [("inv_logo_pos", 12.0, 520.0, 200.0, 120.0), ("inv_logo_h", 12.0, 845.0, 100.0, 50.0), ("inv_logo_type", 13.0, 520.0, 200.0, 120.0), ("inv_logo_w", 13.0, 845.0, 100.0, 50.0)] {
        if let Some(f) = s.head.iter_mut().find(|f| f.key == key) {
            f.at = (x, 4.0 + line * 28.0, label, w);
        }
    }
    logo_toggle(&mut s);
    s
}

pub fn logo_toggle(s: &mut Sheet) {
    if s.what != What::InvoiceSetup {
        return;
    }
    let on = s.yes("inv_logo");
    for f in &mut s.head {
        let kind = match f.key {
            "inv_logo_path" => K::Text,
            "inv_logo_pos" => K::Pick(fixed(&print::LOGO_PLACES)),
            "inv_logo_type" => K::Pick(fixed(&print::LOGO_TYPES)),
            "inv_logo_h" | "inv_logo_w" => K::Money,
            _ => continue,
        };
        f.k = if on { kind } else { K::Show };
    }
}

pub fn slip_setup_sheet(db: &Db) -> Sheet {
    setup_sheet(db, What::SlipSetup, "Accounting Voucher Printing", &print::SLIP_SETTINGS)
}
const SHOWN_AS: [&str; 3] = ["Name", "Alias", "Print Name"];

const ALL_BOOKS: i64 = -1;

pub fn profit_fields(db: &Db, r: Report, from: NaiveDate, to: NaiveDate, current: NaiveDate) -> Res<Vec<Fld>> {
    use Report::*;
    let kept = |key: &str| if db.setting(&format!("profit_{key}")) == "Y" { "Y" } else { "N" };
    let yes = |key: &'static str, label: &str| Fld::new(key, label, K::YesNo).val(kept(key));
    let named = |key: &'static str, label: &str| {
        let at = SHOWN_AS.iter().position(|n| *n == db.setting(&format!("profit_{key}"))).unwrap_or(0);
        Fld::new(key, label, K::Pick(fixed(&SHOWN_AS))).pick(at as i64 + 1, SHOWN_AS[at])
    };
    let mut head = vec![];
    match r {
        ProfitBills => {
            let own = db.series(VType::Sales)?.into_iter().map(|x| (x.id, x.name, String::new()));
            let books = [(ALL_BOOKS, "<<-ALL->>".into(), String::new()), (0, "Main".into(), String::new())].into_iter().chain(own).collect();
            head.push(Fld::new("series", "Voucher Series", K::Pick(Src::Fixed(books))).pick(ALL_BOOKS, "<<-ALL->>"));
            head.push(named("show", "Account to be shown by"));
        }
        ProfitParties => head.push(named("show", "Account to be shown by")),
        ProfitParty => head.push(Fld::new("account", "Select Account", K::Pick(Src::Account))),
        ProfitItemBills => head.push(Fld::new("item", "Select Item", K::Pick(Src::Item))),
        ProfitSold => head.extend([named("show", "Account to be shown by"), named("itemshow", "Item to be shown by")]),
        _ => head.push(named("itemshow", "Item to be shown by")),
    }
    let start = if matches!(r, ProfitItems | ProfitSold | ProfitItemBills) { current } else { from };
    head.push(Fld::new("from", "Starting Date", K::Date).val(money::show_date(start)));
    head.push(Fld::new("to", "Ending Date", K::Date).val(money::show_date(to)));
    if matches!(r, ProfitBills | ProfitParty) {
        head.push(yes("details", "Show Item Details ?"));
    }
    if r != ProfitItems {
        head.push(yes("returns", "Show Sales Return ?"));
    }
    if r == ProfitItems {
        head.push(yes("qty", "Show Qty. also ?"));
    } else {
        head.push(Fld::new("basis", "Item's Cost Price Basis", K::Pick(fixed(&["Weighted Average"]))).pick(1, "Weighted Average"));
    }
    Ok(head)
}

const COLUMNS: [[&str; 4]; 2] = [["Nett Sale", "Sales And Sales Return", "Sales Only", "Sales Return Only"], ["Nett Purchase", "Purchase And Purchase Return", "Purchase Only", "Purchase Return Only"]];

pub fn analysis_fields(db: &Db, form: Form, from: NaiveDate, to: NaiveDate) -> Res<Vec<Fld>> {
    let yes = |key: &'static str, label: &str| Fld::new(key, label, K::YesNo).val("N");
    let named = |key: &'static str, label: &str| Fld::new(key, label, K::Pick(fixed(&SHOWN_AS))).pick(1, SHOWN_AS[0]);
    let parties = form.list.parties();
    let mut head = vec![];
    match form.goods {
        Goods::Item => head.push(Fld::new("item", "Select Item", K::Pick(Src::Item))),
        Goods::Group => {
            let (id, name) = db.simple(Simple::ItemGroup)?.into_iter().next().ok_or("No item group")?;
            head.push(Fld::new("item", "Select Item Group", K::Pick(Src::Simple(Simple::ItemGroup))).pick(id, name));
        }
        Goods::Any => {}
    }
    match form.who {
        Who::One => head.push(Fld::new("account", "Select Party", K::Pick(Src::Account))),
        Who::Group => {
            let usual = if form.sale { "Sundry Debtors" } else { "Sundry Creditors" };
            let root = db.group_tree(usual)?.first().copied();
            let g = db.groups()?.into_iter().find(|g| Some(g.id) == root).ok_or("The usual party group was not found")?;
            let label = if parties { "Select Group of Parties" } else { "Select Party Group" };
            head.push(Fld::new("account", label, K::Pick(Src::Group)).pick(g.id, g.name));
        }
        Who::Any => {}
    }
    let choices = &COLUMNS[!form.sale as usize];
    let column = Fld::new("column", "Column to be Shown as", K::Pick(fixed(choices))).pick(1, choices[0]);
    let vouchers = yes("vouchers", "Show No. of Vouchers ?");
    let period = [Fld::new("from", "Starting Date", K::Date).val(money::show_date(from)), Fld::new("to", "Ending Date", K::Date).val(money::show_date(to))];
    let units = db.option("altunit").then(|| units_fields().into_iter().next()).flatten();
    let values = yes("values", "Show Value of Items ?").val(if parties { "Y" } else { "N" });
    let gst = yes("gst", "Show GST Amt. ?");
    match form.list {
        List::Items => {
            head.extend(period);
            head.push(column);
            head.extend(units);
            head.extend([named("itemshow", "Item to be shown by"), yes("unmoved", "Show Unmoved Items ?"), values, gst, vouchers]);
        }
        List::ItemGroups => {
            head.extend(period);
            head.extend(units);
            head.extend([values, yes("unmoved", "Show Unmoved Groups ?"), gst, column, vouchers]);
        }
        List::Parties => {
            head.extend([column, vouchers]);
            head.extend(period);
            head.push(named("show", "Account to be shown by"));
            head.extend(units);
            if form.goods == Goods::Group {
                head.push(Fld::new("caption", "Caption for Qty. Unit", K::Text).val("Units"));
            }
            head.extend([yes("address", "Show Address of Parties/Accounts ?"), yes("gstin", "Show Party GSTIN ?"), yes("unmoved", "Show Unmoved Parties ?"), values, gst]);
        }
        List::PartyGroups => {
            head.extend([column, vouchers]);
            head.extend(period);
            head.extend(units);
            head.extend([yes("unmoved", "Show Unmoved Groups ?"), values, gst]);
        }
    }
    Ok(head)
}

pub fn fifo_fields(upto: NaiveDate, one: bool) -> Vec<Fld> {
    let on = Fld::new("to", "Party Status as on", K::Date).val(money::show_date(upto));
    let mut head = if one {
        vec![Fld::new("account", "Select Party", K::Pick(Src::Party)), on]
    } else {
        vec![on, Fld::new("show", "Account to be shown by", K::Pick(fixed(&SHOWN_AS))).pick(1, SHOWN_AS[0])]
    };
    for (n, f) in head.iter_mut().enumerate() {
        f.at = (14.0, 8.0 + n as f32 * 26.0, 340.0, 300.0);
    }
    head
}

pub fn fifo_group_fields(upto: NaiveDate) -> Vec<Fld> {
    let mut on = Fld::new("to", "Party Group Status as on", K::Date).val(money::show_date(upto));
    on.at = (14.0, 8.0, 340.0, 300.0);
    vec![on]
}

pub fn ageing_fields(db: &Db, r: Report, from: NaiveDate, to: NaiveDate) -> Res<Vec<Fld>> {
    let oldest = crate::reports::oldest_bill(db, r == Report::AgeingReceivable)?;
    let date = |key: &'static str, label: &str, d: NaiveDate| Fld::new(key, label, K::Date).val(money::show_date(d));
    Ok(vec![
        Fld::new("ageby", "Ageing Basis - Due Date / Bill Date (D/B)", K::Upper).val("D"),
        date("from", "Starting Date", oldest.map_or(from, |d| d.min(from))),
        date("to", "Ending Date", to),
        date("status", "Bills Status as on", to),
        Fld::new("show", "Account to be shown by", K::Pick(fixed(&SHOWN_AS))).pick(1, SHOWN_AS[0]),
        Fld::new("mobile", "Show Mobile No. ?", K::YesNo).val("N"),
    ])
}

pub fn add_who(db: &Db, s: &mut Sheet, r: Report, choice: i64) -> Res<()> {
    let field = match choice {
        1 => Fld::new("account", "Account Name", K::Pick(Src::Account)),
        2 => {
            let usual = if r == Report::AgeingReceivable { "Sundry Debtors" } else { "Sundry Creditors" };
            let g = db.groups()?.into_iter().find(|g| g.name == usual).ok_or("The usual party group was not found")?;
            Fld::new("group", "Group Name", K::Pick(Src::Group)).pick(g.id, g.name)
        }
        _ => return Ok(()),
    };
    s.head.insert(0, field);
    for (n, f) in s.head.iter_mut().enumerate() {
        f.at = (14.0, 8.0 + n as f32 * 26.0, 340.0, 300.0);
    }
    s.start(Some(db), String::new())
}

pub fn ageing_shown(s: &Sheet) -> Res<crate::reports::Ageing> {
    if s.f("ageby").is_none() {
        return Ok(Default::default());
    }
    let by_bill = match s.text("ageby") {
        "D" => false,
        "B" => true,
        _ => return Err("Type D for Due Date or B for Bill Date in Ageing Basis".into()),
    };
    if s.f("account").is_some() && s.pick_id("account") == 0 {
        return Err("Select an account".into());
    }
    let group = s.f("group").map(|g| g.id);
    Ok(crate::reports::Ageing { by_bill, status: Some(money::parse_date(s.text("status"))?), group, name: name_as(s, "show"), mobile: s.yes("mobile"), detail: false })
}

pub fn analysis_shown(s: &Sheet) -> crate::analysis::Options {
    use crate::analysis::Column;
    let yes = |k: &str| s.f(k).is_some() && s.yes(k);
    let column = match s.pick_id("column") { 2 => Column::Both, 3 => Column::Gross, 4 => Column::Returns, _ => Column::Nett };
    crate::analysis::Options {
        column, items: name_as(s, "itemshow"), accounts: name_as(s, "show"), unmoved: yes("unmoved"), values: yes("values"), gst: yes("gst"),
        vouchers: yes("vouchers"), address: yes("address"), gstin: yes("gstin"), caption: s.text("caption").into(), ..Default::default()
    }
}

fn name_as(s: &Sheet, key: &str) -> crate::profit::NameAs {
    use crate::profit::NameAs;
    match s.pick_id(key) {
        2 => NameAs::Alias,
        3 => NameAs::Print,
        _ => NameAs::Name,
    }
}

pub fn add_group(db: &Db, s: &mut Sheet, r: Report) -> Res<()> {
    let (src, first) = if r == Report::ProfitParties {
        let g = db.groups()?.into_iter().find(|g| g.name == "Sundry Debtors").ok_or("The Sundry Debtors group was not found")?;
        (Src::Group, (g.id, g.name))
    } else {
        (Src::Simple(Simple::ItemGroup), (1, "General".to_string()))
    };
    if r == Report::ProfitSold {
        s.head.retain(|f| f.key != "show");
    }
    s.head.insert(0, Fld::new("account", "Select Group", K::Pick(src)).pick(first.0, first.1));
    s.head.push(hidden("group", "Y"));
    for (n, f) in s.head.iter_mut().filter(|f| !f.off).enumerate() {
        f.at = (14.0, 8.0 + n as f32 * 26.0, 340.0, 300.0);
    }
    s.start(Some(db), String::new())
}

pub fn profit_shown(s: &Sheet) -> crate::profit::Options {
    let yes = |k: &str| s.f(k).is_some() && s.yes(k);
    let series = s.f("series").map(|_| s.pick_id("series")).filter(|n| *n != ALL_BOOKS);
    crate::profit::Options { details: yes("details"), returns: yes("returns"), qty: yes("qty"), group: s.f("group").is_some(), show: name_as(s, "show"), items: name_as(s, "itemshow"), series }
}

pub fn remember_profit(db: &Db, s: &Sheet) -> Res<()> {
    if s.f("basis").is_none() && s.f("qty").is_none() {
        return Ok(());
    }
    for key in ["details", "returns", "qty", "show", "itemshow"] {
        if s.f(key).is_some() {
            db.remember(&format!("profit_{key}"), s.text(key))?;
        }
    }
    Ok(())
}

const BATCH_DATES: [&str; 4] = ["Both", "Mfg. Date", "Exp. Date", "None"];
const MODES: [(Mode, &str); 3] = [(Mode::Manual, "Batch No. (Manual Mode)"), (Mode::Append, "Batch No. (Append Mode)"), (Mode::Adjust, "Batch No. (Adjust Mode)")];

pub fn batch_toggle(s: &mut Sheet) {
    if s.f("batch").is_none() {
        return;
    }
    let on = s.yes("batch");
    for f in s.head.iter_mut() {
        match f.key {
            "batch_dates" => f.k = if on { K::Pick(fixed(&BATCH_DATES)) } else { K::Show },
            "batch_days" => f.k = if on { K::Int } else { K::Show },
            _ => {}
        }
    }
}

pub fn batch_setup(s: &Sheet) -> Option<Sheet> {
    if !matches!((&s.what, s.pos), (What::Options, Pos::Head(i)) if s.head[i].key == "batch" && s.head[i].t == "Y") {
        return None;
    }
    let head = batch::SETTINGS.iter().enumerate().map(|(n, (key, label, _))| {
        let value = s.settings.iter().find(|x| x.0 == *key).map_or_else(String::new, |x| x.1.clone());
        let choices: &[&str] = match *key {
            "batch_mfg" | "batch_exp" => &["Full Date"],
            "batch_expired" | "batch_negative" | "batch_duplicate" => &batch::LEVELS,
            _ => &[],
        };
        let f = if !choices.is_empty() {
            let id = choices.iter().position(|c| *c == value).map_or(1, |i| i as i64 + 1);
            Fld::new(key, label, K::Pick(fixed(choices))).pick(id, value)
        } else {
            Fld::new(key, label, if *key == "batch_warn_days" { K::Int } else { K::YesNo }).val(value)
        };
        f.at(14.0, 8.0 + n as f32 * 26.0, 290.0, 180.0)
    }).collect();
    Some(Sheet::new(What::BatchSetup, "Batch-wise Detail Options", head, vec![]))
}

pub fn numbering_sheet() -> Sheet {
    let f = Fld::new("numbering", "Numbering Type", K::Pick(fixed(&["Manual Numbering"]))).pick(1, "Manual Numbering").at(14.0, 14.0, 130.0, 240.0);
    Sheet::new(What::Numbering, "Item - Batch Numbering Type Details", vec![f], vec![])
}

fn batch_row(s: &Sheet) -> Option<usize> {
    match s.pos {
        Pos::Cell(0, r, _) if !s.grids[0].rows[r].c[0].t.is_empty() && q(&s.grids[0].rows[r].c[1].t) > 0 => Some(r),
        _ => None,
    }
}

pub fn needs_batches(db: &Db, s: &Sheet) -> Res<Option<bool>> {
    let (What::Voucher(v), Some(r)) = (&s.what, batch_row(s)) else { return Ok(None) };
    let row = &s.grids[0].rows[r];
    let Some(i) = db.items()?.into_iter().find(|i| i.id == row.c[0].id) else { return Ok(None) };
    Ok(batch::wanted(db, *v, &i).then(|| batch::total(&row.batches) != q(&row.c[1].t)))
}

pub fn batch_sheet(db: &Db, s: &Sheet) -> Res<Sheet> {
    let (What::Voucher(v), Some(r)) = (&s.what, batch_row(s)) else { return Err("Select an item and quantity first".into()) };
    let v = *v;
    let row = &s.grids[0].rows[r];
    let i = db.items()?.into_iter().find(|i| i.id == row.c[0].id).ok_or("Select an item")?;
    let date = date_of(s)?;
    let qty = q(&row.c[1].t);
    let units = db.simple(Simple::Unit)?;
    let unit = unit_name(&units, row.alt.map_or(i.unit_id, |a| a.unit_id)).to_string();
    let dates = i.extra.get("batch_dates").map_or(BATCH_DATES[0], String::as_str);
    let till = if batch::setting(db, "batch_till") == "Y" { date } else { NaiveDate::MAX };
    let b = BatchBox {
        item: i.id, date, qty, alt: row.alt, unit: unit.clone(), inward: batch::inward(v), mode: if batch::inward(v) { Mode::Manual } else { Mode::Adjust },
        days: i.extra.get("batch_days").and_then(|d| d.parse().ok()).unwrap_or(0).clamp(0, 36_500),
        mfg: matches!(dates, "Both" | "Mfg. Date"), exp: matches!(dates, "Both" | "Exp. Date"),
        held: batch::stock(db, i.id, s.id, NaiveDate::MAX)?, till: batch::stock(db, i.id, s.id, till)?, list: vec![],
        zero: batch::setting(db, "batch_zero") == "Y", hide_expired: batch::setting(db, "batch_hide_expired") == "Y",
    };
    let mut g = Grid::new("", (10.0, 58.0), 5, vec![("Batch No.", 200.0, K::Upper), ("Qty.", 140.0, K::Qty), ("Mfg.Date", 90.0, K::Date), ("Exp.Date", 90.0, K::Date)]);
    g.heads = vec![MODES[0].1.into(), format!("Qty. ({unit})"), "Mfg.Date".into(), "Exp.Date".into()];
    if !row.batches.is_empty() {
        let cell = |t: String| Cell { t, id: 0, off: false };
        let day = |d: Option<NaiveDate>| d.map_or(String::new(), money::show_date);
        g.rows = row.batches.iter().map(|x| Line { c: vec![cell(x.no.clone()), cell(money::qty(x.qty)), cell(day(x.mfg)), cell(day(x.exp))], auto: x.picked, ..Default::default() }).collect();
    }
    let head = vec![
        Fld::new("item", "", K::Show).val(format!("Item : {}", i.name)).at(10.0, 2.0, 0.0, 520.0),
        Fld::new("qty", "", K::Show).val(format!("Qty. {} : {} {unit}", if batch::inward(v) { "In" } else { "Out" }, money::qty(qty))).at(10.0, 28.0, 0.0, 520.0),
    ];
    let mut out = Sheet::new(What::Batch, &format!("Item Batch Details ({} Voucher)", v.title()), head, vec![g]);
    let mode = b.mode;
    out.batch = Some(Box::new(b));
    out.pos = Pos::Cell(0, 0, 0);
    batch_mode(&mut out, mode);
    Ok(out)
}

fn left(s: &Sheet, except: Option<usize>) -> i64 {
    let used: i64 = s.grids[0].rows.iter().enumerate().filter(|(n, r)| Some(*n) != except && !r.c[0].t.is_empty()).map(|(_, r)| q(&r.c[1].t)).sum();
    s.batch.as_ref().map_or(0, |b| b.qty - used)
}

pub fn batch_mode(s: &mut Sheet, mode: Mode) {
    let Some(b) = s.batch.as_mut() else { return };
    b.mode = mode;
    b.list = match mode {
        Mode::Manual => vec![],
        Mode::Adjust => b.till.iter().filter(|x| x.fine > 0 && !(b.hide_expired && x.exp.is_some_and(|e| e < b.date))).cloned().collect(),
        Mode::Append => b.held.iter().filter(|x| x.fine != 0 || b.zero).cloned().collect(),
    };
    let opts: Vec<Opt> = b.list.iter().enumerate().map(|(n, x)| {
        let mut t = format!("{} {}", money::qty(voucher::in_unit(x.fine, b.alt)), b.unit);
        if let Some(e) = x.exp {
            t += &format!("   Exp.: {}", money::show_date(e));
        }
        if let Some(m) = x.mfg {
            t += &format!("\nMfg. Date : {}", money::show_date(m));
        }
        (n as i64 + 1, x.no.clone(), t)
    }).collect();
    let list = b.list.clone();
    let g = &mut s.grids[0];
    g.cols[0].2 = if mode == Mode::Manual { K::Upper } else { K::Pick(Src::Fixed(opts)) };
    g.heads[0] = MODES.iter().find(|m| m.0 == mode).map_or("", |m| m.1).into();
    for r in &mut g.rows {
        r.c[0].id = list.iter().position(|x| batch::same(&x.no, &r.c[0].t)).map_or(0, |n| n as i64 + 1);
        if r.c[0].t.is_empty() {
            r.c.iter_mut().for_each(|c| c.t.clear());
            r.auto = false;
        }
    }
    s.edit = None;
    batch_prefill(s);
}

pub fn batch_prefill(s: &mut Sheet) {
    let rest = left(s, None);
    let Some(b) = s.batch.as_ref() else { return };
    let (manual, date, days, mfg, exp) = (b.mode == Mode::Manual, b.date, b.days, b.mfg, b.exp);
    let at = match s.pos {
        Pos::Cell(0, r, _) => r,
        _ => 0,
    };
    for (n, r) in s.grids[0].rows.iter_mut().enumerate() {
        (r.c[2].off, r.c[3].off) = (r.auto || !manual || !mfg, r.auto || !manual || !exp);
        if n == at && manual && r.c[0].t.is_empty() {
            r.c[1].t = if rest > 0 { money::qty(rest) } else { String::new() };
            r.c[2].t = if mfg { money::show_date(date) } else { String::new() };
            r.c[3].t = if exp { money::show_date(date + chrono::Duration::days(days)) } else { String::new() };
        }
    }
    batch_foot(s);
}

pub fn batch_foot(s: &mut Sheet) {
    let rest = left(s, None);
    let Some(b) = s.batch.as_ref() else { return };
    let rows = &s.grids[0].rows;
    let named = |r: &&Line| !r.c[0].t.is_empty();
    let row = match s.pos {
        Pos::Cell(0, r, _) => rows.get(r).filter(named).or_else(|| rows.iter().rev().find(named)),
        _ => None,
    };
    let stock = row.map_or(0, |r| {
        let held = b.held.iter().find(|x| batch::same(&x.no, &r.c[0].t)).map_or(0, |x| voucher::in_unit(x.fine, b.alt));
        held + if b.inward { q(&r.c[1].t) } else { -q(&r.c[1].t) }
    });
    let mut foot = vec![(0, format!("Batch Stock : {} {}", money::qty(stock), b.unit))];
    if b.mode != Mode::Manual && rest > 0 {
        foot.push((1, format!("( On Account : {} )", money::qty(rest))));
    }
    s.grids[0].foot = foot;
}

fn batch_commit(s: &mut Sheet, same: bool) -> Res<()> {
    let Pos::Cell(0, r, c) = s.pos else { return Ok(()) };
    let rest = left(s, Some(r)).max(0);
    let Some(b) = s.batch.as_ref() else { return Ok(()) };
    let (mode, alt, days, mfg, exp) = (b.mode, b.alt, b.days, b.mfg, b.exp);
    let id = s.grids[0].rows[r].c[0].id;
    let picked = b.list.get((id - 1).max(0) as usize).filter(|_| id > 0).cloned();
    let g = &mut s.grids[0];
    if c == 0 && !same {
        if let Some(x) = picked {
            if g.rows.iter().enumerate().any(|(n, o)| n != r && batch::same(&o.c[0].t, &x.no)) {
                g.rows[r] = g.blank();
                return Err("This batch is already listed".into());
            }
            let l = &mut g.rows[r];
            let held = voucher::in_unit(x.fine, alt);
            let take = if mode == Mode::Adjust && held > 0 { held.min(rest) } else { rest };
            l.c[1].t = money::qty(take);
            l.c[2].t = x.mfg.map_or(String::new(), money::show_date);
            l.c[3].t = x.exp.map_or(String::new(), money::show_date);
            l.auto = true;
            (l.c[2].off, l.c[3].off) = (true, true);
        } else {
            let l = &mut g.rows[r];
            l.auto = false;
            (l.c[2].off, l.c[3].off) = (!mfg, !exp);
        }
    }
    if c == 2 && !same && days > 0 && exp {
        if let Ok(on) = money::parse_date(&g.rows[r].c[2].t) {
            g.rows[r].c[3].t = money::show_date(on + chrono::Duration::days(days));
        }
    }
    batch_foot(s);
    Ok(())
}

pub fn batch_list(s: &Sheet) -> Vec<Batch> {
    let day = |t: &str| money::parse_date(t).ok();
    s.grids[0].rows.iter().filter(|r| !r.c[0].t.is_empty()).map(|r| Batch { no: r.c[0].t.clone(), qty: q(&r.c[1].t), mfg: day(&r.c[2].t), exp: day(&r.c[3].t), picked: r.auto }).collect()
}

pub fn batch_check(db: &Db, parent: &Sheet, s: &Sheet) -> Res<Vec<String>> {
    let Some(r) = batch_row(parent) else { return Err("Select an item and quantity first".into()) };
    let list = batch_list(s);
    let b = s.batch.as_ref().ok_or("Open the batch details again")?;
    for (n, x) in list.iter().enumerate() {
        if b.mfg && x.mfg.is_none() && !x.picked {
            return Err(format!("Enter the Mfg. Date at S.No - {}", n + 1));
        }
        if b.exp && x.exp.is_none() && !x.picked {
            return Err(format!("Enter the Exp. Date at S.No - {}", n + 1));
        }
    }
    let mut d = to_draft(db, parent)?;
    let k = parent.grids[0].rows.iter().take(r).filter(|r| !r.c[0].t.is_empty()).count();
    d.batches.resize(d.lines.len(), vec![]);
    d.batches[k] = list;
    let item = db.items()?.into_iter().find(|i| i.id == b.item).ok_or("Select an item")?;
    batch::check_line(db, &d, k, &item)
}

fn batch_info(db: &Db, v: VType, i: &Item, l: &Line, units: &[(i64, String)], except: i64) -> Res<String> {
    if !batch::wanted(db, v, i) || l.batches.is_empty() {
        return Ok(String::new());
    }
    let held = batch::stock(db, i.id, except, NaiveDate::MAX)?;
    let unit = unit_name(units, l.alt.map_or(i.unit_id, |a| a.unit_id));
    let mut t = "\nBatch No. Details:".to_string();
    for x in &l.batches {
        let before = held.iter().find(|h| batch::same(&h.no, &x.no)).map_or(0, |h| voucher::in_unit(h.fine, l.alt));
        let after = before + if batch::inward(v) { x.qty } else { -x.qty };
        t += &format!("\n{};{} {unit};{} {unit}", x.no, money::qty(x.qty), money::qty(after));
    }
    Ok(t)
}

pub fn serial_setup(s: &Sheet) -> Option<Sheet> {
    if !matches!((&s.what, s.pos), (What::Options, Pos::Head(i)) if s.head[i].key == "serial" && s.head[i].t == "Y") {
        return None;
    }
    let head = serial::SETTINGS.iter().enumerate().map(|(n, (key, label, default))| {
        let value = s.settings.iter().find(|x| x.0 == *key).map_or_else(|| default.to_string(), |x| x.1.clone());
        let f = match *key {
            "serial_full" => Fld::new(key, label, K::YesNo).val(value),
            "serial_negative" => {
                let id = batch::LEVELS.iter().position(|c| *c == value).map_or(1, |i| i as i64 + 1);
                Fld::new(key, label, K::Pick(fixed(&batch::LEVELS))).pick(id, value)
            }
            _ => Fld::new(key, label, K::Show).val(value),
        };
        f.at(14.0, 8.0 + n as f32 * 25.0, 345.0, 180.0)
    }).collect();
    Some(Sheet::new(What::SerialSetup, "Item Serial Number Detail Options", head, vec![]))
}

pub fn serial_numbering_sheet() -> Sheet {
    let f = Fld::new("numbering", "Numbering Type", K::Pick(fixed(&["Manual Numbering", "Automatic Numbering"]))).pick(1, "Manual Numbering").at(14.0, 14.0, 130.0, 240.0);
    Sheet::new(What::SerialNumbering, "Item - Serial Numbering Type Details", vec![f], vec![])
}

pub fn needs_serials(db: &Db, s: &Sheet) -> Res<Option<bool>> {
    let (What::Voucher(v), Some(r)) = (&s.what, batch_row(s)) else { return Ok(None) };
    let row = &s.grids[0].rows[r];
    let Some(i) = db.items()?.into_iter().find(|i| i.id == row.c[0].id) else { return Ok(None) };
    let main = voucher::Line { qty: q(&row.c[1].t), alt: row.alt, ..Default::default() }.main();
    Ok(serial::wanted(db, *v, &i).then(|| serial::units(main) != Some(row.serials.len() as i64)))
}

pub fn serial_sheet(db: &Db, s: &Sheet) -> Res<Sheet> {
    let (What::Voucher(v), Some(r)) = (&s.what, batch_row(s)) else { return Err("Select an item and quantity first".into()) };
    let row = &s.grids[0].rows[r];
    let i = db.items()?.into_iter().find(|i| i.id == row.c[0].id).ok_or("Select an item")?;
    let units = db.simple(Simple::Unit)?;
    let unit = unit_name(&units, i.unit_id);
    let main = voucher::Line { qty: q(&row.c[1].t), alt: row.alt, ..Default::default() }.main();
    let Some(qty) = serial::units(main) else {
        return Err(format!("{}: {} {unit} is not a whole number, and each unit needs its own Serial No.", i.name, money::qty(money::whole(main))));
    };
    if qty > 10_000 {
        return Err("One line can take up to 10,000 Serial Nos. Split the quantity over more lines".into());
    }
    let n = s.grids[0].rows.iter().take(r).filter(|r| !r.c[0].t.is_empty()).count() + 1;
    let inward = batch::inward(*v);
    let mut b = SerialBox { item: i.id, inward, qty, last: serial::last(db, i.id)?.unwrap_or_default(), loose: serial::setting(db, "serial_negative") != batch::REFUSE, ..Default::default() };
    let line = |key, text: String, y: f32| Fld::new(key, "", K::Show).val(text).at(10.0, y, 0.0, 505.0);
    let mut head = vec![line("item", format!("Sr. No.: {n} ; Item : {}", i.name), 0.0), line("qty", format!("Main Qty. : {qty}.00 {unit}"), 23.0)];
    let (title, mut g) = if inward {
        head.push(Fld::new("barcode", "Enable Barcode Reading", K::YesNo).val("N").at(10.0, 46.0, 180.0, 30.0));
        head.push(line("note", "(To paste data from Excel, above option should be disabled)".into(), 69.0));
        let mut g = Grid::new("", (10.0, 94.0), 5, vec![("Item Serial Number", 430.0, K::Upper)]);
        g.rows = (0..row.serials.len().max(qty as usize)).map(|n| {
            let mut l = g.blank();
            l.c[0].t = row.serials.get(n).cloned().unwrap_or_default();
            l
        }).collect();
        ("Input Serial Number - wise Detail", g)
    } else {
        head.push(Fld::new("find", "Item Serial Number", K::Upper).at(10.0, 46.0, 290.0, 215.0));
        head.push(Fld::new("paste", "Paste from Excel/Clipboard (multiple lines)", K::Upper).at(10.0, 70.0, 290.0, 215.0));
        head.push(Fld::new("available", "", K::Show).at(10.0, 202.0, 0.0, 250.0));
        head.push(Fld::new("selected", "", K::Show).at(265.0, 202.0, 0.0, 250.0));
        let others: Vec<&String> = s.grids[0].rows.iter().enumerate().filter(|(k, x)| *k != r && x.c[0].id == i.id).flat_map(|(_, x)| &x.serials).collect();
        b.all = serial::available(db, i.id, s.id, date_of(s)?)?.into_iter().filter(|x| !others.iter().any(|o| serial::same(o, &x.0))).map(|x| (x.0, Some(x.1))).collect();
        b.ticked = vec![false; b.all.len()];
        for no in &row.serials {
            match b.all.iter().position(|x| serial::same(&x.0, no)) {
                Some(k) => b.ticked[k] = true,
                None => {
                    b.all.push((no.clone(), None));
                    b.ticked.push(true);
                }
            }
        }
        let g = Grid::new("", (10.0, 96.0), 4, vec![("", 40.0, K::Button), ("Item Serial Number", 300.0, K::Button), ("Date", 100.0, K::Button)]);
        ("Adjust Item - Serial Numbers", g)
    };
    g.num = "Sr.No.";
    let first = g.rows.iter().position(|r| r.c[0].t.is_empty()).unwrap_or(0);
    let mut out = Sheet::new(What::Serial, title, head, vec![g]);
    out.serial = Some(Box::new(b));
    if inward {
        out.pos = Pos::Cell(0, first, 0);
    } else {
        serial_rows(&mut out);
    }
    Ok(out)
}

fn serial_rows(s: &mut Sheet) {
    let Some(b) = s.serial.as_ref() else { return };
    let sought = b.filter.to_lowercase();
    let cell = |t: String, id: i64| Cell { t, id, off: false };
    let mut rows: Vec<Line> = b.all.iter().enumerate().filter(|(_, x)| x.0.to_lowercase().contains(&sought)).map(|(n, x)| {
        let tick = if b.ticked[n] { "Y" } else { "" };
        Line { c: vec![cell(tick.into(), 0), cell(x.0.clone(), n as i64), cell(x.1.map_or(String::new(), money::show_date), 0)], ..Default::default() }
    }).collect();
    if rows.is_empty() {
        rows.push(s.grids[0].blank());
    }
    let (available, selected) = (b.all.iter().filter(|x| x.1.is_some()).count(), b.ticked.iter().filter(|t| **t).count());
    if let Pos::Cell(g, r, c) = s.pos {
        s.pos = Pos::Cell(g, r.min(rows.len() - 1), c);
    }
    s.grids[0].rows = rows;
    s.set("available", 0, format!("Available Sr.No. - {available}"));
    s.set("selected", 0, format!("Selected Sr.No. - {selected}"));
}

pub fn serial_inward(s: &Sheet) -> bool {
    s.serial.as_ref().is_some_and(|b| b.inward)
}

pub fn serial_toggle(s: &mut Sheet, r: usize) {
    let Some(row) = s.grids[0].rows.get(r).filter(|x| !x.c[1].t.is_empty()) else { return };
    let n = row.c[1].id as usize;
    if let Some(t) = s.serial.as_mut().and_then(|b| b.ticked.get_mut(n)) {
        *t = !*t;
        s.dirty = true;
    }
    serial_rows(s);
}

pub fn serial_all(s: &mut Sheet, on: bool) {
    if let Some(b) = s.serial.as_mut() {
        b.ticked.iter_mut().zip(&b.all).for_each(|(t, x)| *t = on && x.1.is_some());
        b.filter.clear();
        s.edit = None;
    }
    serial_rows(s);
}

fn serial_tick(b: &mut SerialBox, no: &str) -> bool {
    let found = b.all.iter().position(|x| serial::same(&x.0, no));
    match found {
        Some(n) => b.ticked[n] = true,
        None if b.loose => {
            b.all.push((no.trim().to_string(), None));
            b.ticked.push(true);
        }
        None => return false,
    }
    true
}

pub fn serial_find(s: &mut Sheet) -> Res<()> {
    let Pos::Head(at) = s.pos else { return Ok(()) };
    let t = std::mem::take(&mut s.head[at].t);
    let Some(b) = s.serial.as_mut() else { return Ok(()) };
    let sought = t.trim().to_lowercase();
    b.filter.clear();
    let like: Vec<usize> = (0..b.all.len()).filter(|n| b.all[*n].0.to_lowercase().contains(&sought)).collect();
    let exact = b.all.iter().any(|x| serial::same(&x.0, &t));
    let mut to_list = sought.is_empty();
    let mut missing = false;
    if !sought.is_empty() {
        if !exact && !like.is_empty() {
            (b.filter, to_list) = (sought, true);
        } else {
            missing = !serial_tick(b, &t);
        }
    }
    if to_list {
        s.pos = Pos::Cell(0, 0, 1);
    }
    serial_rows(s);
    if missing {
        return Err(format!("Serial No. {} is not in stock", t.trim()));
    }
    Ok(())
}

pub fn serial_paste(s: &mut Sheet, t: &str) -> Res<()> {
    let lines: Vec<String> = t.split(['\n', '\r', '\t']).map(str::trim).filter(|x| !x.is_empty()).map(str::to_uppercase).collect();
    s.edit = None;
    s.dirty = true;
    if serial_inward(s) {
        if s.yes("barcode") {
            return Err("Set Enable Barcode Reading to N to paste from Excel".into());
        }
        let from = if let Pos::Cell(_, r, _) = s.pos { r } else { 0 };
        let rows = &mut s.grids[0].rows;
        let room = rows.len().saturating_sub(from);
        for (row, no) in rows.iter_mut().skip(from).zip(&lines) {
            row.c[0].t.clone_from(no);
        }
        if lines.len() > room {
            return Err(format!("Only {room} of the {} pasted numbers fit in the quantity", lines.len()));
        }
        return Ok(());
    }
    let Some(b) = s.serial.as_mut() else { return Ok(()) };
    let missing: Vec<&str> = lines.iter().filter(|no| !serial_tick(b, no)).map(String::as_str).collect();
    b.filter.clear();
    serial_rows(s);
    if !missing.is_empty() {
        return Err(format!("Not in stock, so not selected: {}", missing.join(", ")));
    }
    Ok(())
}

pub fn serial_key(s: &mut Sheet, next: bool) -> Res<()> {
    let (Pos::Cell(g, r, c), Some(b)) = (s.pos, s.serial.as_ref()) else { return Err("Move to a Serial No. row first".into()) };
    if !b.inward {
        return Ok(());
    }
    let before = if r > 0 { s.grids[g].rows[r - 1].c[c].t.clone() } else { b.last.clone() };
    if before.is_empty() {
        return Err("There is no earlier Serial No. for this item".into());
    }
    s.grids[g].rows[r].c[c].t = if next { serial::next(&before) } else { before };
    s.dirty = true;
    Ok(())
}

pub fn serial_gen_sheet(s: &Sheet) -> Sheet {
    let item = s.text("item").split_once("Item : ").map_or("", |x| x.1).to_string();
    let qty = s.serial.as_ref().map_or(0, |b| b.qty);
    let mut head = vec![
        Fld::new("item", "Item", K::Show).val(item),
        Fld::new("main", "Main Qty.", K::Show).val(s.text("qty").trim_start_matches("Main Qty. : ")),
        Fld::new("start", "Starting Serial No.", K::Upper),
        Fld::new("count", "No. of Serial Numbers", K::Int).val(qty.to_string()),
    ];
    for (n, f) in head.iter_mut().enumerate() {
        f.at = (14.0, 8.0 + n as f32 * 26.0, 180.0, 240.0);
    }
    Sheet::new(What::SerialGen, "Generate Auto Item Serial Numbers", head, vec![])
}

pub fn serial_generate(s: &mut Sheet, start: &str, count: usize) -> Res<()> {
    let rows = &mut s.grids[0].rows;
    if count > rows.len() {
        return Err(format!("No. of Serial Numbers cannot be more than {}", rows.len()));
    }
    let mut no = start.to_string();
    for row in rows.iter_mut().take(count) {
        row.c[0].t.clone_from(&no);
        no = serial::next(&no);
    }
    s.dirty = true;
    Ok(())
}

pub fn serial_list(s: &Sheet) -> Vec<String> {
    match s.serial.as_ref() {
        Some(b) if b.inward => s.grids[0].rows.iter().map(|r| r.c[0].t.trim().to_string()).filter(|t| !t.is_empty()).collect(),
        Some(b) => b.all.iter().zip(&b.ticked).filter(|x| *x.1).map(|x| x.0.0.clone()).collect(),
        None => vec![],
    }
}

pub fn serial_check(db: &Db, parent: &Sheet, s: &Sheet) -> Res<Vec<String>> {
    let Some(r) = batch_row(parent) else { return Err("Select an item and quantity first".into()) };
    let mut d = to_draft(db, parent)?;
    let k = parent.grids[0].rows.iter().take(r).filter(|r| !r.c[0].t.is_empty()).count();
    d.serials.resize(d.lines.len(), vec![]);
    d.serials[k] = serial_list(s);
    serial::check(db, &d, Some(k))
}

pub fn serial_fields(db: &Db, r: Report, who: i64, to: NaiveDate) -> Res<Vec<Fld>> {
    let yes = |key: &'static str, label: &str| Fld::new(key, label, K::YesNo).val("N");
    let date = |label: &str| Fld::new("to", label, K::Date).val(money::show_date(to));
    let mut head = vec![];
    if r == Report::SerialStock {
        match who {
            1 => head.push(Fld::new("item", "Select Item", K::Pick(Src::Item))),
            2 => {
                let (id, name) = db.simple(Simple::ItemGroup)?.into_iter().next().ok_or("No item group")?;
                head.push(Fld::new("item", "Select Item Group", K::Pick(Src::Simple(Simple::ItemGroup))).pick(id, name));
            }
            _ => {}
        }
        head.extend([date("Item - Sr.No. Stock Status as on"), yes("zero", "Show Zero Stock Item Serial No. ?"), yes("values", "Show Value of Item Serial No. ?"), hidden("swho", who.to_string())]);
    } else {
        head.extend([
            yes("single", "Generate Report for Single Item"),
            Fld::new("search", "Search Type", K::Pick(fixed(&SEARCHES))).pick(1, SEARCHES[0]),
            Fld::new("sno", "Item - Serial No.", K::Upper),
            date("Serial No. Status as on"), yes("values", "Show Value of Item Serial No. ?"),
        ]);
    }
    place(&mut head);
    Ok(head)
}

const SEARCHES: [&str; 2] = ["Exact Match", "Partial Match"];

fn place(head: &mut [Fld]) {
    for (n, f) in head.iter_mut().filter(|f| !f.off).enumerate() {
        f.at = (14.0, 8.0 + n as f32 * 26.0, 280.0, 300.0);
    }
}

pub fn history_toggle(s: &mut Sheet) {
    if s.f("single").is_none() {
        return;
    }
    match (s.yes("single"), s.head.iter().position(|f| f.key == "item")) {
        (true, None) => s.head.insert(1, Fld::new("item", "Select Item", K::Pick(Src::Item))),
        (false, Some(n)) => {
            s.head.remove(n);
        }
        _ => return,
    }
    place(&mut s.head);
}

pub fn serial_shown(s: &Sheet) -> Res<serial::Shown> {
    let who = match (s.f("swho"), s.f("single")) {
        (None, None) => return Ok(Default::default()),
        (None, _) if s.yes("single") => serial::Who::Item,
        _ => match s.text("swho") {
            "1" => serial::Who::Item,
            "2" => serial::Who::Group,
            _ => serial::Who::All,
        },
    };
    if who != serial::Who::All && s.pick_id("item") == 0 {
        return Err("Select the item".into());
    }
    Ok(serial::Shown { who, zero: s.yes("zero"), values: s.yes("values"), partial: s.text("search") == SEARCHES[1], no: s.text("sno").into() })
}

pub fn batch_fields(db: &Db, r: Report, who: i64, detail: i64, range: bool, from: NaiveDate, to: NaiveDate) -> Res<Vec<Fld>> {
    let mut head = vec![];
    match who {
        1 => head.push(Fld::new("item", "Select Item", K::Pick(Src::Item))),
        2 => {
            let (id, name) = db.simple(Simple::ItemGroup)?.into_iter().next().ok_or("No item group")?;
            head.push(Fld::new("item", "Select Item Group", K::Pick(Src::Simple(Simple::ItemGroup))).pick(id, name));
        }
        _ => {}
    }
    let date = |key: &'static str, label: &str, d: NaiveDate| Fld::new(key, label, K::Date).val(money::show_date(d));
    let one = |key: &'static str, label: &str, choices: &[&str]| Fld::new(key, label, K::Pick(fixed(choices))).pick(1, choices[0]);
    if r == Report::BatchStock {
        head.extend([date("from", "Starting Date", from), date("to", "Ending Date", to), date("on", "Batches Status as on", to), one("lots", "Batch Stock Status to be Shown for", &["--ALL--"]), one("entries", "Type of Entries to be Considered", &["Pending", "All"])]);
    } else if range {
        head.extend([date("from", "Starting Date", from), date("to", "Ending Date", to)]);
    } else {
        head.push(date("to", "Expiring Batches till Date", to));
    }
    if r == Report::BatchExpiring {
        head.push(Fld::new("full", "Show Full Details also", K::YesNo).val("N"));
    }
    head.extend([one("itemshow", "Item to be shown by", &SHOWN_AS), one("unit", "Report to be shown in", &["Main Unit"]), Fld::new("values", "Show Value of Batches", K::YesNo).val("N")]);
    head.extend([hidden("who", who.to_string()), hidden("detail", if detail == 1 { "Y" } else { "N" }), hidden("range", if range { "Y" } else { "N" })]);
    for (n, f) in head.iter_mut().filter(|f| !f.off).enumerate() {
        f.at = (14.0, 8.0 + n as f32 * 26.0, 340.0, 300.0);
    }
    Ok(head)
}

pub fn batch_shown(s: &Sheet) -> Res<Shown> {
    if s.f("who").is_none() {
        return Ok(Shown::default());
    }
    let who = match s.text("who") {
        "1" => BatchWho::Item,
        "2" => BatchWho::Group,
        _ => BatchWho::All,
    };
    if who == BatchWho::Item && s.pick_id("item") == 0 {
        return Err("Select the item".into());
    }
    let on = s.f("on").map(|f| money::parse_date(&f.t)).transpose()?;
    Ok(Shown { who, detail: s.yes("detail"), drill: false, range: s.yes("range"), full: s.yes("full"), values: s.yes("values"), all: s.text("entries") == "All", name: name_as(s, "itemshow"), on })
}
