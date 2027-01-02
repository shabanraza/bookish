use crate::db::{state_name, Db};
use crate::reports::Table;
use crate::voucher::{balance, bill_info, interstate, load, pending_bills, totals, Draft, Kind, VType};
use crate::{money, qr, Res};
use std::fmt::Write;

pub fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;").replace('\n', "<br>")
}

const CSS: &str = "body{font:13px 'Segoe UI',Arial,sans-serif;margin:24px;color:#111}h1{font-size:20px;margin:0}h2{font-size:15px;margin:4px 0 12px}
table{border-collapse:collapse;width:100%;margin:10px 0}td,th{border:1px solid #888;padding:4px 7px;text-align:left}.r{text-align:right}th{background:#eef2f0}
.b{font-weight:600}.top{display:flex;justify-content:space-between;gap:24px}@media print{body{margin:0}thead{display:table-header-group}tr{break-inside:avoid}}";

fn page(title: &str, body: &str) -> String {
    format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>{}</title><style>{CSS}</style><body>{body}</body></html>", esc(title))
}

pub fn report(company: &str, t: &Table) -> String {
    let mut b = format!("<h1>{}</h1><h2>{} &middot; {}</h2><table><thead><tr>", esc(company), esc(&t.title), esc(&t.period));
    let class = |r: bool| if r { " class=r" } else { "" };
    for c in &t.columns {
        let _ = write!(b, "<th{}>{}</th>", class(c.1), esc(c.0));
    }
    b += "</tr></thead>";
    for r in &t.rows {
        b += if r.bold { "<tr class=b>" } else { "<tr>" };
        for (v, c) in r.cells.iter().zip(&t.columns) {
            let _ = write!(b, "<td{}>{}</td>", class(c.1), esc(v));
        }
        b += "</tr>";
    }
    page(&t.title, &(b + "</table>"))
}

pub type Setting = (&'static str, &'static str, &'static str);

pub const INVOICE_SETTINGS: [Setting; 30] = [
    ("inv_title", "Tax Invoice Title (blank = auto)", ""), ("inv_copies", "Copies (1 to 3)", "1"), ("inv_paper", "Paper Size", "A4"),
    ("inv_hsn", "Show HSN/SAC Column ?", "Y"), ("inv_disc", "Show Discount Column ?", "Y"), ("inv_unit", "Show Unit Column ?", "Y"), ("inv_tax", "Show Tax Summary ?", "Y"),
    ("inv_words", "Show Amount in Words ?", "Y"), ("inv_due", "Show Due Date ?", "Y"), ("inv_bal", "Show Party's Balance ?", "N"), ("inv_bank", "Show Bank Details ?", "N"),
    ("inv_upi", "Show UPI Payment Line ?", "N"), ("inv_narr", "Show Narration ?", "Y"), ("inv_sign", "Show Signature Box ?", "Y"),
    ("inv_bank_name", "Bank Name", ""), ("inv_bank_ac", "Bank A/C No.", ""), ("inv_ifsc", "IFSC Code", ""),
    ("inv_term1", "Terms & Conditions 1", ""), ("inv_term2", "Terms & Conditions 2", ""), ("inv_term3", "Terms & Conditions 3", ""), ("inv_term4", "Terms & Conditions 4", ""),
    ("inv_decl", "Declaration", ""), ("inv_footer", "Footer Text", ""), ("inv_qr", "Print B2C QR Code ?", "N"),
    ("inv_logo", "Print Logo ?", "N"), ("inv_logo_path", "Logo Image Path", ""), ("inv_logo_pos", "Logo Position", "Top Left"), ("inv_logo_type", "Logo Print Type", "Superimpose"),
    ("inv_logo_h", "Height (inches)", "0.00"), ("inv_logo_w", "Width (inches)", "0.00"),
];
pub const LOGO_PLACES: [&str; 3] = ["Top Left", "Top Right", "Top Centre"];
pub const LOGO_TYPES: [&str; 2] = ["Superimpose", "Create Space"];
const LOGO_BYTES: u64 = 5 << 20;
const LOGO_HEIGHT: &str = "0.80in";

pub const SLIP_SETTINGS: [Setting; 3] = [("slip_title", "Receipt Title (blank = auto)", ""), ("slip_sign", "Show Signature Line ?", "Y"), ("slip_copies", "Copies per Page (1 or 2)", "1")];

pub fn setting(db: &Db, s: &Setting) -> String {
    let v = db.setting(s.0);
    if v.is_empty() { s.2.into() } else { v }
}

fn chosen(db: &Db, key: &str) -> String {
    INVOICE_SETTINGS.iter().chain(&SLIP_SETTINGS).find(|s| s.0 == key).map_or_else(String::new, |s| setting(db, s))
}

const DOC_CSS: &str = "*{box-sizing:border-box}body{font:12px 'Segoe UI',Arial,sans-serif;margin:0 auto;padding:16px;color:#111}
h1{font-size:20px;margin:0}h2{font-size:14px;margin:8px 0;text-align:center;text-transform:uppercase;letter-spacing:1px}.head{text-align:center;border-bottom:2px solid #222;padding-bottom:6px}
.label{text-align:right;font-size:10px;font-weight:600}.boxes{display:flex;gap:8px}.box{flex:1;border:1px solid #777;padding:6px 8px;overflow-wrap:anywhere}.cap{display:block;font-size:10px;color:#555;text-transform:uppercase}
table{border-collapse:collapse;width:100%;margin:8px 0}td,th{border:1px solid #777;padding:3px 6px;text-align:left;vertical-align:top}th{background:#eee}.r{text-align:right;white-space:nowrap}.b{font-weight:600}
.items th:nth-child(2){width:32%}
.totals{width:48%;margin-left:auto;break-inside:avoid}.words{font-weight:600}.foot{display:flex;gap:16px;align-items:flex-end;margin-top:12px;break-inside:avoid}.left{flex:1;overflow-wrap:anywhere}.left p{margin:4px 0}
.sign{margin-left:auto;border:1px solid #777;padding:6px 10px;text-align:right;min-width:210px}.sign div{height:48px}.note{text-align:center;border-top:1px solid #999;padding-top:4px}
.qr{width:35mm;text-align:center;font-size:10px;break-inside:avoid}.qr svg{display:block;width:100%}.copy{position:relative;isolation:isolate}
.logo{position:absolute;top:0;z-index:-1;max-width:100%}.logo.left{left:0}.logo.right{right:0}.logo.centre{left:50%;transform:translateX(-50%)}
.copy+.copy{break-before:page;margin-top:32px}.slip{break-inside:avoid;margin-bottom:12px}.slip+.slip{border-top:1px dashed #555;padding-top:12px}
.meta{display:flex;justify-content:space-between}.signs{display:flex;justify-content:space-between;gap:12px;margin-top:40px}.signs span{flex:1;border-top:1px solid #555;text-align:center;padding-top:3px}
thead{display:table-header-group}tr{break-inside:avoid}@media print{body{padding:0}.copy+.copy{margin-top:0}th{-webkit-print-color-adjust:exact;print-color-adjust:exact}}";

fn document(title: &str, paper: &str, body: &str) -> String {
    let (size, extra) = if paper == "A5" { ("size:A5;margin:7mm", "body{font-size:10px;max-width:148mm}h1{font-size:16px}td,th{padding:2px 3px}") } else { ("size:A4;margin:10mm", "body{max-width:210mm}") };
    format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>{}</title><style>@page{{{size}}}{DOC_CSS}{extra}</style><body>{body}</body></html>", esc(title))
}

pub fn picture(path: &str) -> Res<(&'static str, Vec<u8>)> {
    let path = path.trim().trim_matches('"');
    if path.is_empty() {
        return Err("Choose the logo picture first. Press F4".into());
    }
    let size = std::fs::metadata(path).ok().filter(|m| m.is_file()).ok_or_else(|| format!("The logo file {path} cannot be opened"))?.len();
    if size > LOGO_BYTES {
        return Err(format!("The logo file {path} is bigger than 5 MB. Choose a smaller picture"));
    }
    let b = std::fs::read(path).map_err(|_| format!("The logo file {path} cannot be opened"))?;
    let kind = [(&b"\x89PNG\r\n\x1a\n"[..], "png"), (b"\xff\xd8\xff", "jpeg"), (b"GIF8", "gif"), (b"BM", "bmp")].iter().find(|k| b.starts_with(k.0)).map(|k| k.1);
    Ok((kind.ok_or_else(|| format!("{path} is not a picture. Use a PNG, JPG, GIF or BMP file"))?, b))
}

pub fn check_logo(on: bool, path: &str, h: &str, w: &str) -> Result<(), (&'static str, String)> {
    if !on {
        return Ok(());
    }
    picture(path).map_err(|e| ("inv_logo_path", e))?;
    for (key, name, t, most, shown) in [("inv_logo_h", "height", h, 1000, "10 inches. 0 prints it 0.8 inch high"), ("inv_logo_w", "width", w, 750, "7.5 inches. 0 keeps the picture's shape")] {
        if !money::parse_money(t).is_ok_and(|v| (0..=most).contains(&v)) {
            return Err((key, format!("The logo {name} can be 0 to {shown}")));
        }
    }
    Ok(())
}

pub fn logo_problem(db: &Db) -> Option<String> {
    (chosen(db, "inv_logo") == "Y").then(|| picture(&chosen(db, "inv_logo_path")).err()).flatten()
}

fn base64(b: &[u8]) -> String {
    const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(b.len().div_ceil(3) * 4);
    for c in b.chunks(3) {
        let n = (0..3).fold(0usize, |n, i| n << 8 | c.get(i).copied().unwrap_or(0) as usize);
        (0..4).for_each(|i| out.push(if i <= c.len() { SET[n >> (18 - 6 * i) & 63] as char } else { '=' }));
    }
    out
}

fn logo(db: &Db) -> (String, String) {
    if chosen(db, "inv_logo") != "Y" {
        return Default::default();
    }
    let Ok((kind, bytes)) = picture(&chosen(db, "inv_logo_path")) else { return Default::default() };
    let inches = |key: &str| money::parse_money(&chosen(db, key)).ok().filter(|v| *v > 0).map(|v| format!("{}in", money::money(v)));
    let (w, h) = (inches("inv_logo_w"), inches("inv_logo_h"));
    let stretch = w.is_some() && h.is_some();
    let h = h.unwrap_or_else(|| LOGO_HEIGHT.into());
    let place = chosen(db, "inv_logo_pos");
    let side = match LOGO_PLACES.iter().position(|p| *p == place) { Some(1) => "right", Some(2) => "centre", _ => "left" };
    let keep = if stretch { String::new() } else { format!(";object-fit:contain;object-position:{} top", if side == "centre" { "center" } else { side }) };
    let style = format!("{}height:{h}{keep}", w.map_or_else(String::new, |w| format!("width:{w};")));
    let space = if chosen(db, "inv_logo_type") == LOGO_TYPES[1] { format!(" style=\"padding-top:{h}\"") } else { String::new() };
    (space, format!("<img class=\"logo {side}\" style=\"{style}\" alt=\"\" src=\"data:image/{kind};base64,{}\">", base64(&bytes)))
}

pub fn upi_ok(t: &str) -> bool {
    t.split_once('@').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty() && !b.contains('@')) && !t.contains(char::is_whitespace)
}

fn web(t: &str) -> String {
    t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~@".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn pay_link(db: &Db, d: &Draft) -> Res<Option<(String, i64)>> {
    let c = db.company()?;
    let (group, registered) = db.accounts()?.iter().find(|a| a.id == d.party_id).map_or((0, false), |a| (a.group_id, !a.gstin.is_empty()));
    let due = if d.id > 0 && !db.cash_bank_groups()?.contains(&group) {
        pending_bills(db, d.party_id, VType::Sales, 0, d.date)?.iter().find(|b| b.id == d.id).map_or(0, |b| b.pending)
    } else {
        totals(d, interstate(db, d)?).total - d.bills.iter().map(|b| b.1).sum::<i64>()
    };
    if d.vtype != VType::Sales || registered || due <= 0 || !upi_ok(&c.upi) {
        return Ok(None);
    }
    let name: String = c.name.chars().take(50).collect();
    let link = format!("upi://pay?pa={}&pn={}&am={}.{:02}&cu=INR&tn={}", web(&c.upi), web(&name), due / 100, due % 100, web(&format!("Bill {}", d.number)));
    Ok(Some((link, due)))
}

pub fn voucher(db: &Db, id: i64) -> Res<String> {
    let d = load(db, id)?;
    match d.vtype.kind() {
        Kind::Stock => Err("Stock vouchers are not printable yet".into()),
        _ if d.cancelled => stamped(db, &d),
        Kind::Accounting => slip(db, &d),
        _ => invoice(db, id),
    }
}

fn stamped(db: &Db, d: &Draft) -> Res<String> {
    let c = db.company()?;
    let custom = chosen(db, if d.vtype == VType::Sales { "inv_title" } else { "slip_title" });
    let title = match d.vtype {
        VType::Sales if c.gstin.is_empty() => "Bill of Sale".into(),
        VType::Sales | VType::Receipt if !custom.is_empty() => custom,
        VType::Sales => "Tax Invoice".into(),
        VType::SalesReturn | VType::CreditNote => "Credit Note".into(),
        VType::PurchaseReturn | VType::DebitNote => "Debit Note".into(),
        v if v.kind() == Kind::Accounting => format!("{} Voucher", v.title()),
        v => v.title().into(),
    };
    let party = db.accounts()?.into_iter().find(|a| d.vtype.has_party() && a.id == d.party_id);
    let mut b = format!(
        "<div class=head><h1>{}</h1>{}</div><h2>{}</h2><div class=meta><span>No.: <b>{}</b></span><span>Date: {}</span></div>",
        esc(&c.name), esc(&c.address), esc(&title), esc(&d.number), money::show_date(d.date),
    );
    if let Some(p) = party {
        let _ = write!(b, "<p>Party: <b>{}</b></p>", esc(if p.print_name.is_empty() { &p.name } else { &p.print_name }));
    }
    b += "<p style=\"margin:40px 0;text-align:center;font-size:56px;font-weight:bold;letter-spacing:8px;color:#b00;border:6px solid #b00\">CANCELLED</p>";
    if !d.narration.is_empty() {
        let _ = write!(b, "<p>Reason: {}</p>", esc(&d.narration));
    }
    Ok(document(&format!("{title} {}", d.number), "A4", &b))
}

fn slip(db: &Db, d: &Draft) -> Res<String> {
    let c = db.company()?;
    let accounts = db.accounts()?;
    let custom = chosen(db, "slip_title");
    let title = match d.vtype {
        VType::Receipt if !custom.is_empty() => custom,
        VType::DebitNote => "Debit Note".into(),
        VType::CreditNote => "Credit Note".into(),
        v => format!("{} Voucher", v.title()),
    };
    let mut b = format!(
        "<section class=slip><div class=head><h1>{}</h1>{}</div><h2>{}</h2><div class=meta><span>No.: <b>{}</b></span><span>Date: {}</span></div><table><thead><tr><th>Account<th class=r>Debit (Rs.)<th class=r>Credit (Rs.)</tr></thead>",
        esc(&c.name), esc(&c.address), esc(&title), esc(&d.number), money::show_date(d.date),
    );
    let (mut dr, mut cr) = (0, 0);
    for e in &d.entries {
        let a = accounts.iter().find(|a| a.id == e.account_id).ok_or("Account not found")?;
        let name = if a.print_name.is_empty() { &a.name } else { &a.print_name };
        let note = if e.note.is_empty() { String::new() } else { format!("<br><small>{}</small>", esc(&e.note)) };
        dr += e.amount.max(0);
        cr += (-e.amount).max(0);
        let _ = write!(b, "<tr><td>{}{note}<td class=r>{}<td class=r>{}</tr>", esc(name), money::money_blank(e.amount.max(0)), money::money_blank((-e.amount).max(0)));
    }
    let _ = write!(b, "<tr class=b><td>Total (Rs.)<td class=r>{}<td class=r>{}</tr></table>", money::money(dr), money::money(cr));
    if matches!(d.vtype, VType::Receipt | VType::Payment) && !(d.bills.is_empty() && d.new_refs.is_empty()) {
        b += "<table><thead><tr><th>Adjusted against bill<th>Date<th class=r>Amount (Rs.)</tr></thead>";
        let (mut adjusted, mut billed) = (0, vec![]);
        for (id, amount) in &d.bills {
            let bill = bill_info(db, *id)?;
            adjusted += amount;
            billed.push(bill.party_id);
            let _ = write!(b, "<tr><td>{}<td>{}<td class=r>{}</tr>", esc(&bill.number), money::show_date(bill.date), money::money(*amount));
        }
        for r in &d.new_refs {
            adjusted += r.amount;
            billed.push(r.party_id);
            let _ = write!(b, "<tr><td>New Ref. {}<td>{}<td class=r>{}</tr>", esc(&r.number), money::show_date(d.date), money::money(r.amount));
        }
        let side = if d.vtype == VType::Receipt { -1 } else { 1 };
        let groups = db.party_groups()?;
        let is_party = |id: i64| billed.contains(&id) || accounts.iter().any(|a| a.id == id && groups.contains(&a.group_id));
        let paid: i64 = d.entries.iter().filter(|e| e.amount.signum() == side && is_party(e.account_id)).map(|e| e.amount.abs()).sum();
        if paid > adjusted {
            let _ = write!(b, "<tr><td colspan=2>On account<td class=r>{}</tr>", money::money(paid - adjusted));
        }
        b += "</table>";
    }
    if !d.narration.is_empty() {
        let _ = write!(b, "<p>Narration: {}</p>", esc(&d.narration));
    }
    let _ = write!(b, "<p class=words>{}</p>", money::in_words(dr));
    if chosen(db, "slip_sign") == "Y" {
        b += "<div class=signs><span>Prepared by</span><span>Checked by</span><span>Authorised signatory</span><span>Receiver&#39;s signature</span></div>";
    }
    b += "</section>";
    let copies = if chosen(db, "slip_copies") == "2" { 2 } else { 1 };
    Ok(document(&format!("{title} {}", d.number), "A4", &b.repeat(copies)))
}

pub fn invoice(db: &Db, id: i64) -> Res<String> {
    let d = load(db, id)?;
    if !d.vtype.has_party() {
        return Err("Only bills, orders and challans can be printed this way".into());
    }
    if d.cancelled {
        return stamped(db, &d);
    }
    let c = db.company()?;
    let accounts = db.accounts()?;
    let items = db.items()?;
    let heads = db.sundries()?;
    let units = db.simple(crate::db::Simple::Unit)?;
    let party = accounts.iter().find(|a| a.id == d.party_id).ok_or("Party not found")?;
    let inter = interstate(db, &d)?;
    let t = totals(&d, inter);
    let on = |key: &str| chosen(db, key) == "Y";
    let custom = chosen(db, "inv_title");
    let title = match d.vtype {
        VType::Sales if c.gstin.is_empty() => "Bill of Sale",
        VType::Sales if t.tax == 0 => "Bill of Supply",
        VType::Sales if !custom.is_empty() => custom.as_str(),
        VType::Sales => "Tax Invoice",
        VType::SalesReturn => "Credit Note",
        VType::PurchaseReturn => "Debit Note",
        v => v.title(),
    };
    let ours = d.vtype.is_sale() && !d.vtype.is_return();
    let gst = |g: &str| if g.is_empty() { String::new() } else { format!("<br>GSTIN: {}", esc(g)) };
    let (hsn, unit, disc) = (on("inv_hsn"), on("inv_unit") || d.lines.iter().any(|l| l.alt.is_some()), on("inv_disc"));
    let col = |show: bool, cell: String| if show { cell } else { String::new() };

    let mut b = format!(
        "<div class=head><h1>{}</h1>{}<br>State: {}-{}{}{}</div><h2>{}</h2><div class=boxes><div class=box><span class=cap>{}</span><b>{}</b><br>{}{}",
        esc(&c.name), esc(&c.address), esc(&c.state), state_name(&c.state), if c.mobile.is_empty() { String::new() } else { format!("<br>Mobile: {}", esc(&c.mobile)) }, gst(&c.gstin), esc(title),
        if d.vtype.is_sale() { "Billed to" } else { "Supplier" }, esc(&party.print_name), esc(&party.address), gst(&party.gstin),
    );
    if on("inv_bal") && db.party_groups()?.contains(&party.group_id) {
        let _ = write!(b, "<br>Current balance: Rs. {}", money::drcr(balance(db, party.id, 0)?));
    }
    let _ = write!(b, "</div><div class=box>No.: <b>{}</b><br>Date: {}<br>Place of supply: {}-{}", esc(&d.number), money::show_date(d.date), esc(&d.place), state_name(&d.place));
    if let Some(due) = d.due_date.filter(|_| on("inv_due")) {
        let _ = write!(b, "<br>Due: {}", money::show_date(due));
    }
    if d.vtype.is_return() && d.source_id > 0 {
        let src = load(db, d.source_id)?;
        let (no, date) = if d.vtype == VType::PurchaseReturn && !src.ref_no.is_empty() {
            (src.ref_no, src.ref_date.unwrap_or(src.date))
        } else {
            (src.number, src.date)
        };
        let _ = write!(b, "<br>Against bill: {} dated {}", esc(&no), money::show_date(date));
    }
    if let Some(t) = &d.transport {
        if let Some((_, name, gstin)) = db.transporters()?.into_iter().find(|x| x.0 == t.transporter_id) {
            let _ = write!(b, "<br>Transport: <b>{}</b>", esc(&name));
            if !gstin.is_empty() {
                let _ = write!(b, "<br>Transporter ID/GSTIN: {}", esc(&gstin));
            }
        }
        if !t.grno.is_empty() {
            let _ = write!(b, "<br>GR/RR No.: {}{}", esc(&t.grno), t.grdate.map_or(String::new(), |d| format!(" dated {}", money::show_date(d))));
        }
        if !t.vehicle.is_empty() {
            let _ = write!(b, "<br>Vehicle No.: {}", esc(&t.vehicle));
        }
        let place = [&t.station, &t.pin].into_iter().filter(|x| !x.is_empty()).map(|x| esc(x)).collect::<Vec<_>>().join(" - ");
        if !place.is_empty() {
            let _ = write!(b, "<br>Station: {place}");
        }
    }
    let _ = write!(b, "</div></div><table class=items><thead><tr><th>S.N.<th>Item{}<th class=r>Qty{}<th class=r>Price{}<th class=r>Taxable<th class=r>GST %<th class=r>Amount</tr></thead>",
        col(hsn, "<th>HSN/SAC".into()), col(unit, "<th>Unit".into()), col(disc, "<th class=r>Disc %".into()));
    if t.before != 0 {
        b = b.replace("<th class=r>Taxable<th class=r>GST %<th class=r>Amount</tr>", "<th class=r>Value<th class=r>GST %</tr>");
    }
    let early = t.before != 0;
    for (n, (l, a)) in d.lines.iter().zip(&t.base).enumerate() {
        let i = items.iter().find(|i| i.id == l.item_id).ok_or("Item not found")?;
        let u = units.iter().find(|u| u.0 == l.alt.map_or(i.unit_id, |a| a.unit_id)).map_or("", |u| u.1.as_str());
        let _ = write!(b, "<tr><td>{}<td>{}{}<td class=r>{}{}<td class=r>{}{}<td class=r>{}<td class=r>{}{}</tr>",
            n + 1, esc(&i.print_name), col(hsn, format!("<td>{}", esc(&i.hsn))), money::qty(l.qty), col(unit, format!("<td>{}", esc(u))), money::money(l.rate),
            col(disc, format!("<td class=r>{}", money::pct(l.disc))), money::money(a.taxable), money::pct(l.tax), col(!early, format!("<td class=r>{}", money::money(a.taxable + a.tax()))));
    }
    b += "</table><table class=totals>";
    let mut foot = |n: &str, v: i64, bold: bool| {
        let _ = write!(b, "<tr{}><td>{}<td class=r>{}</tr>", if bold { " class=b" } else { "" }, esc(n), money::money(v));
    };
    let sundries = |foot: &mut dyn FnMut(&str, i64, bool), before: bool| {
        for (a, v) in d.sundries.iter().filter(|s| d.pre_tax(s.0) == before) {
            foot(heads.iter().find(|x| x.id == *a).map_or("", |x| x.name.as_str()), *v, false);
        }
    };
    if early {
        foot("Item value", t.items, false);
        sundries(&mut foot, true);
    }
    foot("Taxable value", t.taxable, false);
    for (n, v) in [("CGST", t.by_rate.values().map(|a| a.cgst).sum::<i64>()), ("SGST", t.by_rate.values().map(|a| a.sgst).sum()), ("IGST", t.by_rate.values().map(|a| a.igst).sum())] {
        if v != 0 {
            foot(n, v, false);
        }
    }
    sundries(&mut foot, false);
    foot("Total (Rs.)", t.total, true);
    if d.vtype == VType::Sales && !d.bills.is_empty() {
        for (id, v) in &d.bills {
            foot(&format!("Less: adjusted {}", bill_info(db, *id)?.number), -v, false);
        }
        foot("Balance due (Rs.)", t.total - d.bills.iter().map(|x| x.1).sum::<i64>(), true);
    }
    b += "</table>";
    if t.tax != 0 && on("inv_tax") {
        b += "<table class=taxes><thead><tr><th class=r>GST %<th class=r>Taxable<th class=r>CGST<th class=r>SGST<th class=r>IGST</tr></thead>";
        for (r, a) in &t.by_rate {
            let _ = write!(b, "<tr><td class=r>{}<td class=r>{}<td class=r>{}<td class=r>{}<td class=r>{}</tr>", money::pct(*r), money::money(a.taxable), money::money(a.cgst), money::money(a.sgst), money::money(a.igst));
        }
        b += "</table>";
    }
    if on("inv_words") {
        let _ = write!(b, "<p class=words>{}</p>", money::in_words(t.total));
    }
    if !d.narration.is_empty() && on("inv_narr") {
        let _ = write!(b, "<p>{}</p>", esc(&d.narration));
    }
    b += "<div class=foot><div class=left>";
    if ours && on("inv_bank") {
        let bank: String = [("Bank", "inv_bank_name"), ("A/c No.", "inv_bank_ac"), ("IFSC", "inv_ifsc")].iter()
            .map(|(n, k)| (n, chosen(db, k))).filter(|x| !x.1.is_empty()).map(|(n, v)| format!("<br>{n}: {}", esc(&v))).collect();
        if !bank.is_empty() {
            let _ = write!(b, "<p><b>Bank details</b>{bank}</p>");
        }
    }
    if ours && on("inv_upi") && !c.upi.is_empty() {
        let _ = write!(b, "<p>UPI: {}</p>", esc(&c.upi));
    }
    if d.vtype.is_sale() {
        let terms: String = ["inv_term1", "inv_term2", "inv_term3", "inv_term4"].iter().map(|k| chosen(db, k)).filter(|v| !v.is_empty()).map(|v| format!("<br>{}", esc(&v))).collect();
        if !terms.is_empty() {
            let _ = write!(b, "<p><b>Terms &amp; Conditions</b>{terms}</p>");
        }
        let decl = chosen(db, "inv_decl");
        if !decl.is_empty() {
            let _ = write!(b, "<p><b>Declaration</b><br>{}</p>", esc(&decl));
        }
    }
    b += "</div>";
    if on("inv_qr") {
        if let Some((code, due)) = pay_link(db, &d)?.and_then(|(l, due)| Some((qr::encode(&l)?, due))) {
            let _ = write!(b, "<div class=qr><b>Scan to pay</b>{}Rs. {}</div>", code.svg(), money::money(due));
        }
    }
    if on("inv_sign") {
        let _ = write!(b, "<div class=sign>For {}<div></div>Authorised signatory</div>", esc(&c.name));
    }
    b += "</div>";
    let footer = chosen(db, "inv_footer");
    if !footer.is_empty() {
        let _ = write!(b, "<p class=note>{}</p>", esc(&footer));
    }

    let asked = || chosen(db, "inv_copies").parse().unwrap_or(1).clamp(1, 3);
    let (labels, copies) = match d.vtype {
        VType::Sales | VType::SalesReturn | VType::PurchaseReturn => (["ORIGINAL FOR RECIPIENT", "DUPLICATE FOR TRANSPORTER", "TRIPLICATE FOR SUPPLIER"], asked()),
        VType::SalesChallan | VType::MaterialIssued => (["ORIGINAL FOR CONSIGNEE", "DUPLICATE FOR TRANSPORTER", "TRIPLICATE FOR CONSIGNER"], asked()),
        _ => ([""; 3], 1),
    };
    let (space, logo) = logo(db);
    let pages: String = labels.iter().take(copies)
        .map(|l| format!("<section class=copy{space}>{logo}{}{b}</section>", col(copies > 1, format!("<div class=label>{l}</div>")))).collect();
    Ok(document(&format!("{title} {}", d.number), &chosen(db, "inv_paper"), &pages))
}

