use crate::db::{audit, state_name, Account, BillRef, Db, Extra, Item, Simple, TaxCategory, STATES};
use crate::reports::{Link, Row, Table};
use crate::xlsx::{self, Page};
use crate::{e2s, money, Res};
use chrono::{Datelike, NaiveDate};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Accounts,
    Items,
    Bills,
}

struct Col {
    key: &'static str,
    title: &'static str,
    need: bool,
    help: &'static str,
    also: &'static str,
}

const fn col(key: &'static str, title: &'static str, need: bool, help: &'static str, also: &'static str) -> Col {
    Col { key, title, need, help, also }
}

const HELP: &str = "How to fill";
const DRCR: &str = "drcr dc debitcredit baltype balancetype";
const ACCOUNTS: &[Col] = &[
    col("name", "Name", true, "Ravi Traders", "accountname partyname account party ledgername ledger customername suppliername"),
    col("group", "Group", true, "Sundry Debtors for customers, Sundry Creditors for suppliers, or any other account group in this company", "groupname accountgroup parentgroup under undergroup parent"),
    col("alias", "Alias", false, "Short name for searching", ""),
    col("print", "Print Name", false, "Name printed on bills. Blank uses the Name", ""),
    col("op", "Opening Balance", false, "1500.00, with Dr or Cr in the next column", "openingbalance opbal opbalance opbalrs openingbal openingbalinbasecurrency"),
    col("opdr", "Opening Balance (Dr)", false, "", "opbaldr openingbaldr openingdr openingbalancedebit openingdebit"),
    col("opcr", "Opening Balance (Cr)", false, "", "opbalcr openingbalcr openingcr openingbalancecredit openingcredit"),
    col("dc", "Dr/Cr", false, "Dr if they owe you, Cr if you owe them", DRCR),
    col("address", "Address", false, "Full address in one cell", "address1 addressline1"),
    col("address2", "Address 2", false, "Second line of the address", "addressline2"),
    col("address3", "Address 3", false, "Third line of the address", "addressline3"),
    col("address4", "Address 4", false, "Fourth line of the address", "addressline4"),
    col("state", "State", false, "Uttar Pradesh or 09. Blank uses the GSTIN, or else your own state", "statename statepos placeofsupply pos statecode"),
    col("gstin", "GSTIN", false, "15 characters. Leave blank if the party has none", "gstinuin gstno gstnumber gstinno"),
    col("dealer", "Type of Dealer", false, "Regular, Composition, Un-Registered, Consumer or Unknown", "dealertype registrationtype gstregistrationtype"),
    col("mobile", "Mobile No.", false, "9876543210", "mobile mobilenumber phone phoneno contactno"),
    col("email", "E-Mail", false, "name@example.com", "email emailid"),
    col("limit", "Credit Limit", false, "50000", "creditlimitrs"),
    col("days", "Credit Days", false, "30", "creditperiod"),
];
const ITEMS: &[Col] = &[
    col("name", "Name", true, "Lux Soap 100g", "itemname item productname product description stockitem"),
    col("unit", "Unit", true, "Pcs. A new unit is added for you", "mainunit unitname uom units"),
    col("group", "Group", false, "Blank uses General. A new group is added for you", "itemgroup groupname stockgroup category parentgroup"),
    col("alias", "Alias", false, "Short name or item code for searching", "itemcode code"),
    col("print", "Print Name", false, "Name printed on bills. Blank uses the Name", ""),
    col("hsn", "HSN/SAC", false, "4, 6 or 8 digits", "hsn sac hsncode hsnsaccode"),
    col("tax", "GST %", false, "18, or a tax category such as GST 18% or Exempt", "gst gstrate taxrate tax taxcategory gstper igst igstrate"),
    col("sale", "Sales Price", false, "120.00", "saleprice sellingprice salesrate salerate rate price"),
    col("purc", "Purchase Price", false, "90.00", "purcprice purchaserate costprice"),
    col("mrp", "M.R.P.", false, "150.00", ""),
    col("min", "Min. Sales Price", false, "100.00", "minsaleprice minprice"),
    col("oq", "Opening Stock Qty", false, "25", "opstockqty openingqty openingquantity openingstock opstock opqty"),
    col("ov", "Opening Stock Value", false, "2250.00 for the whole quantity, not for one piece", "opstockvalue openingvalue opvalue"),
    col("reorder", "Critical Level", false, "10", "criticallevelqty reorderlevel minstock"),
];
const BILLS: &[Col] = &[
    col("name", "Party", true, "The party name exactly as in this company", "partyname account accountname name customername suppliername ledger ledgername"),
    col("no", "Bill No.", true, "S-101", "billrefno refno reference billnumber invoiceno invoicenumber voucherno vchno billref referenceno"),
    col("date", "Bill Date", true, "15-03-2026. It must be before the books start", "date refdate invoicedate voucherdate vchdate"),
    col("due", "Due Date", false, "14-04-2026", "duedate dueon"),
    col("amount", "Amount", true, "Only the amount still unpaid", "pendingamount pending balance amountrs billamount outstanding dueamount"),
    col("dc", "Dr/Cr", false, "Dr if they owe you, Cr if you owe them. Blank means Dr for a customer and Cr for a supplier", DRCR),
];

fn plain(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase()
}

fn same(s: &str) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let cut = s.trim_end_matches('.').trim_end();
    if cut.is_empty() || cut == "-" { String::new() } else { cut.into() }
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Kind::Accounts => "Accounts",
            Kind::Items => "Items",
            Kind::Bills => "Opening Bills",
        }
    }
    fn one(self) -> &'static str {
        match self {
            Kind::Accounts => "account",
            Kind::Items => "item",
            Kind::Bills => "opening bill",
        }
    }
    pub fn count(self, n: usize) -> String {
        format!("{n} {}{}", self.one(), if n == 1 { "" } else { "s" })
    }
    fn cols(self) -> &'static [Col] {
        match self {
            Kind::Accounts => ACCOUNTS,
            Kind::Items => ITEMS,
            Kind::Bills => BILLS,
        }
    }
    fn shown(self) -> impl Iterator<Item = &'static Col> {
        self.cols().iter().filter(|c| !c.help.is_empty())
    }
    fn needed(self) -> String {
        self.cols().iter().filter(|c| c.need).map(|c| c.title).collect::<Vec<_>>().join(", ")
    }
    pub fn help(self) -> String {
        let more: Vec<&str> = self.shown().filter(|c| !c.need).map(|c| c.title).collect();
        let tip = match self {
            Kind::Accounts => "Customers go in Sundry Debtors and suppliers in Sundry Creditors.",
            Kind::Items => "New units and item groups are added for you.",
            Kind::Bills => "Import the accounts with their opening balances first.",
        };
        format!("Columns the sheet must have:\n{}\n\nColumns you can add:\n{}\n\n{tip}", self.needed(), wrap(&more, 44))
    }
    pub fn sample(self) -> Res<Vec<u8>> {
        let row = |no: usize, cells: Vec<&str>| xlsx::Row { no, cells: cells.into_iter().map(Into::into).collect() };
        let mut help = vec![row(1, vec!["Column", "Must be filled ?", "What to write"])];
        for (n, c) in self.shown().enumerate() {
            help.push(row(n + 2, vec![c.title, if c.need { "Yes" } else { "No" }, c.help]));
        }
        xlsx::write(&[
            Page { name: self.title().into(), rows: vec![row(1, self.shown().map(|c| c.title).collect())] },
            Page { name: HELP.into(), rows: help },
        ])
    }
}

fn wrap(words: &[&str], width: usize) -> String {
    let (mut out, mut len) = (String::new(), 0);
    for (n, w) in words.iter().enumerate() {
        if n > 0 {
            out.push(',');
            if len + w.len() > width {
                out.push('\n');
                len = 0;
            } else {
                out.push(' ');
            }
        }
        out.push_str(w);
        len += w.len() + 2;
    }
    out
}

pub struct Import {
    pub kind: Kind,
    pub path: PathBuf,
    stamp: Option<SystemTime>,
    at: Vec<Option<usize>>,
    rows: Vec<xlsx::Row>,
    unused: Vec<String>,
}

pub struct Outcome {
    pub table: Table,
    pub bad: usize,
    pub added: usize,
    pub filled: usize,
}

impl Outcome {
    pub fn changes(&self) -> usize {
        self.added + self.filled
    }
    pub fn count(&self, kind: Kind) -> String {
        let filled = format!("{} opening balance{}", self.filled, if self.filled == 1 { "" } else { "s" });
        match (self.added, self.filled) {
            (n, 0) => kind.count(n),
            (0, _) => filled,
            (n, _) => format!("{} and {filled}", kind.count(n)),
        }
    }
}

fn stamp(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Import {
    pub fn changed(&self) -> bool {
        self.stamp != stamp(&self.path)
    }
}

pub fn open(kind: Kind, path: &Path) -> Res<Import> {
    let when = stamp(path);
    let mut found_in: Vec<(String, Import)> = vec![];
    let (mut empty, mut other) = (None, vec![]);
    let cols = kind.cols();
    let mut close: Option<(usize, String)> = None;
    for page in xlsx::read(path)? {
        let mut read = false;
        for (n, r) in page.rows.iter().enumerate().take(30) {
            let mut at = vec![None; cols.len()];
            let mut unused = vec![];
            let mut twice = None;
            for (i, h) in r.cells.iter().enumerate().filter(|h| !h.1.is_empty() && *h.1 != xlsx::MERGED) {
                let key = plain(h);
                match cols.iter().position(|c| plain(c.title) == key || c.also.split(' ').any(|a| !key.is_empty() && a == key)) {
                    Some(c) if at[c].is_some() => twice = Some(format!("The sheet \"{}\" has two columns for {}. Keep one of them", page.name, cols[c].title)),
                    Some(c) => at[c] = Some(i),
                    None => unused.push(h.clone()),
                }
            }
            let missing: Vec<&str> = cols.iter().zip(&at).filter(|(c, a)| c.need && a.is_none()).map(|(c, _)| c.title).collect();
            let found = at.iter().flatten().count();
            if missing.is_empty() {
                if let Some(e) = twice {
                    return Err(e);
                }
                let rows = page.rows[n + 1..].to_vec();
                read = true;
                if rows.is_empty() {
                    empty = Some(format!("The sheet \"{}\" has headings but no rows under them", page.name));
                } else {
                    found_in.push((page.name.clone(), Import { kind, path: path.into(), stamp: when, at, rows, unused }));
                }
                break;
            }
            if found > close.as_ref().map_or(0, |c| c.0) {
                close = Some((found, missing.join(", ")));
            }
        }
        if !read && !page.rows.is_empty() && page.name != HELP {
            other.push(format!("sheet \"{}\"", page.name));
        }
    }
    if found_in.len() > 1 {
        let names: Vec<String> = found_in.iter().map(|f| format!("\"{}\"", f.0)).collect();
        return Err(format!("These sheets can all be imported: {}. Put the rows in one sheet, or save each sheet as its own file", names.join(", ")));
    }
    if let Some((_, mut im)) = found_in.pop() {
        im.unused.extend(other);
        return Ok(im);
    }
    if let Some(e) = empty {
        return Err(e);
    }
    Err(match close {
        Some((_, m)) => format!("This sheet has no column named: {m}. Press F5 for a sample sheet with the right headings"),
        None => format!("No headings were found. The first row must have at least: {}", kind.needed()),
    })
}

struct Line<'a> {
    cols: &'static [Col],
    at: &'a [Option<usize>],
    row: &'a xlsx::Row,
}

impl Line<'_> {
    fn raw(&self, key: &str) -> &str {
        let i = self.cols.iter().position(|c| c.key == key).and_then(|c| self.at[c]);
        i.and_then(|i| self.row.cells.get(i)).map_or("", |s| s.as_str())
    }
    fn title(&self, key: &str) -> &'static str {
        self.cols.iter().find(|c| c.key == key).map_or("", |c| c.title)
    }
    fn text(&self, key: &str) -> Res<String> {
        let t = self.raw(key);
        if matches!(t, "#N/A" | "#REF!" | "#NAME?" | "#VALUE!" | "#DIV/0!" | "#NUM!" | "#NULL!") {
            return Err(format!("{} has the Excel error {t}", self.title(key)));
        }
        match t {
            xlsx::MERGED => Err(format!("{} is merged with other cells. Unmerge them in Excel and fill in every row", self.title(key))),
            xlsx::UNSOLVED => Err(format!("{} has a formula without a result. Open the file in Excel, save it and try again", self.title(key))),
            _ => Ok(t.split_whitespace().collect::<Vec<_>>().join(" ")),
        }
    }
    fn code(&self, key: &str) -> Res<String> {
        let t = self.text(key)?;
        let short = t.to_uppercase().split_once("E+").is_some_and(|(a, b)| a.contains('.') && a.parse::<f64>().is_ok() && b.parse::<u32>().is_ok());
        if short {
            return Err(format!("{} was shortened by Excel to {t}. Set that column to Text and type it again", self.title(key)));
        }
        Ok(t)
    }
    fn amount(&self, key: &str) -> Res<i64> {
        money::parse_money(&bare(&self.text(key)?)).and_then(positive).map_err(|e| format!("{}: {e}", self.title(key)))
    }
    fn qty(&self, key: &str) -> Res<i64> {
        money::parse_qty(no_unit(&bare(&self.text(key)?))).and_then(positive).map_err(|e| format!("{}: {e}", self.title(key)))
    }
    fn signed(&self, key: &str, usual: i64) -> Res<i64> {
        let t = self.text(key)?;
        let (t, own) = side_at_end(&t);
        let v = money::parse_money(&bare(t)).map_err(|e| format!("{}: {e}", self.title(key)))?;
        let said = match plain(&self.text("dc")?).as_str() {
            "" => 0,
            "d" | "dr" | "debit" => 1,
            "c" | "cr" | "credit" => -1,
            _ => return Err(format!("Dr/Cr must be Dr or Cr, not \"{}\"", self.raw("dc"))),
        };
        if v == 0 {
            return Ok(0);
        }
        if v < 0 {
            return Err(format!("{} has a minus sign. Remove it and write Dr or Cr", self.title(key)));
        }
        if own * said < 0 {
            return Err(format!("{} says one side and the Dr/Cr column says the other", self.title(key)));
        }
        match if own != 0 { own } else if said != 0 { said } else { usual } {
            0 => Err(format!("Write Dr or Cr for the {}", self.title(key).to_lowercase())),
            s => Ok(s * v),
        }
    }
    fn opening(&self) -> Res<i64> {
        let (one, dr, cr) = (self.signed("op", 0)?, self.amount("opdr")?, self.amount("opcr")?);
        if [one, dr, cr].iter().filter(|v| **v != 0).count() > 1 {
            return Err("The opening balance is written in both columns. Keep only one of them".into());
        }
        Ok(one + dr - cr)
    }
    fn is_total(&self) -> bool {
        self.raw("name").is_empty() && self.row.cells.iter().any(|c| matches!(plain(c).as_str(), "total" | "grandtotal"))
    }
    fn date(&self, key: &str) -> Res<Option<NaiveDate>> {
        let t = self.text(key)?;
        if t.is_empty() {
            return Ok(None);
        }
        let named = t.replace(['/', '.', ' '], "-");
        money::parse_date(&t)
            .or_else(|e| ["%d-%b-%y", "%d-%b-%Y", "%Y-%m-%d"].iter().find_map(|f| NaiveDate::parse_from_str(&named, f).ok()).filter(|d| (1990..2100).contains(&d.year())).ok_or(e))
            .map(Some)
            .map_err(|e| format!("{}: {e}", self.title(key)))
    }
}

fn no_unit(t: &str) -> &str {
    let end = t.trim_end_matches(|c: char| c.is_alphabetic() || c == '.');
    if end.ends_with(' ') && end.trim_end().ends_with(|c: char| c.is_ascii_digit()) { end.trim_end() } else { t }
}

fn positive(v: i64) -> Res<i64> {
    if v < 0 { Err("it cannot be negative".into()) } else { Ok(v) }
}

fn bare(t: &str) -> String {
    let t = t.trim().trim_start_matches('\u{20b9}').trim();
    let low = t.to_lowercase();
    let cut = ["rs.", "rs", "inr"].iter().find(|p| low.starts_with(**p)).map_or(0, |p| p.len());
    let t = t.get(cut..).unwrap_or(t).trim();
    if t == "-" { String::new() } else { t.into() }
}

fn side_at_end(t: &str) -> (&str, i64) {
    let low = t.to_ascii_lowercase();
    for (end, side) in [("dr.", 1), ("dr", 1), ("cr.", -1), ("cr", -1), ("d", 1), ("c", -1)] {
        if low.ends_with(end) {
            return (t[..t.len() - end.len()].trim(), side);
        }
    }
    (t, 0)
}

fn state_of(t: &str) -> Res<String> {
    let digits: String = t.chars().filter(char::is_ascii_digit).collect();
    if let Ok(n) = digits.parse::<u32>() {
        let code = format!("{n:02}");
        if !state_name(&code).is_empty() {
            return Ok(code);
        }
    }
    let same = |s: &str| plain(&s.replace('&', "and"));
    let want = match same(t).as_str() {
        "orissa" => "odisha".into(),
        "pondicherry" => "puducherry".into(),
        "uttaranchal" => "uttarakhand".into(),
        "newdelhi" => "delhi".into(),
        w => w.to_string(),
    };
    STATES.iter().find(|s| same(s.1) == want).map(|s| s.0.into()).ok_or_else(|| format!("State \"{t}\" was not found. Write the full name or its GST code"))
}

struct Lists {
    names: HashSet<String>,
    seen: HashMap<String, usize>,
    groups: HashMap<String, i64>,
    units: HashMap<String, i64>,
    taxes: Vec<TaxCategory>,
    party: HashSet<i64>,
    accounts: HashMap<String, Account>,
    suppliers: HashSet<i64>,
    home: String,
    books: NaiveDate,
}

impl Lists {
    fn load(db: &Db, kind: Kind) -> Res<Lists> {
        let c = db.company()?;
        let accounts = if kind == Kind::Items { vec![] } else { db.accounts()? };
        let ids = |v: Vec<(i64, String)>| v.into_iter().map(|(id, n)| (same(&n), id)).collect::<HashMap<_, _>>();
        Ok(Lists {
            names: match kind {
                Kind::Accounts => accounts.iter().map(|a| a.name.to_ascii_lowercase()).collect(),
                Kind::Items => db.items()?.into_iter().map(|i| i.name.to_ascii_lowercase()).collect(),
                Kind::Bills => HashSet::new(),
            },
            seen: HashMap::new(),
            groups: ids(if kind == Kind::Items { db.simple(Simple::ItemGroup)? } else { db.groups()?.into_iter().map(|g| (g.id, g.name)).collect() }),
            units: ids(db.simple(Simple::Unit)?),
            taxes: db.tax_categories()?,
            party: db.party_groups()?.into_iter().collect(),
            suppliers: db.group_tree("Sundry Creditors")?.into_iter().collect(),
            accounts: if kind != Kind::Items { accounts.into_iter().map(|a| (a.name.to_ascii_lowercase(), a)).collect() } else { HashMap::new() },
            home: c.state,
            books: c.books_from,
        })
    }
    fn first_time(&mut self, key: String, no: usize) -> Res<()> {
        match self.seen.insert(key, no) {
            Some(n) => Err(format!("Listed twice. It is also on row {n}")),
            None => Ok(()),
        }
    }
}

enum Done {
    Added(String, String),
    Kept(String, String),
    Filled(String, String),
    Total,
}

fn name_of(l: &Line) -> Res<String> {
    let n = l.text("name")?;
    if n.is_empty() {
        return Err(format!("The {} is blank", l.title("name").to_lowercase()));
    }
    if matches!(plain(&n).as_str(), "total" | "grandtotal" | "totals" | "subtotal") {
        return Err("This looks like a total line. Delete it from the sheet".into());
    }
    if n.chars().count() > 120 {
        return Err("The name is longer than 120 characters".into());
    }
    Ok(n)
}

fn account(db: &mut Db, x: &mut Lists, l: &Line) -> Res<Done> {
    let name = name_of(l)?;
    let low = name.to_ascii_lowercase();
    x.first_time(low.clone(), l.row.no)?;
    let g = l.text("group")?;
    let key = match same(&g).as_str() {
        k if x.groups.contains_key(k) => k.to_string(),
        "customer" | "customers" | "debtor" | "debtors" => "sundry debtors".into(),
        "supplier" | "suppliers" | "vendor" | "creditor" | "creditors" => "sundry creditors".into(),
        "profit & loss" => "reserves & surplus".into(),
        k => k.to_string(),
    };
    let opening = l.opening()?;
    if x.names.contains(&low) {
        let old = &x.accounts[&low];
        if opening != 0 && old.opening == 0 && !old.sys.is_empty() {
            db.save_account(&Account { opening, ..old.clone() })?;
            return Ok(Done::Filled(name, format!("Built-in account. Its opening balance is set to {}", money::drcr(opening))));
        }
        let note = if opening == 0 {
            "Already in this company, so it is left as it is".into()
        } else if opening == old.opening {
            format!("Already in this company with the opening {}", money::drcr(opening))
        } else if old.opening == 0 {
            format!("Already in this company, so it is left as it is. The opening {} is not used", money::drcr(opening))
        } else {
            format!("Already in this company, so it is left as it is. It stays at {}, not {}", money::drcr(old.opening), money::drcr(opening))
        };
        return Ok(Done::Kept(name, note));
    }
    let group_id = match x.groups.get(&key) {
        _ if same(&g).is_empty() => return Err("The group is blank".into()),
        Some(id) => *id,
        None => return Err(format!("The account group \"{g}\" is not in this company. Add it first or correct the name")),
    };
    let party = x.party.contains(&group_id);
    let gstin = l.code("gstin")?.to_uppercase();
    let state = match l.text("state")? {
        t if t.is_empty() && gstin.is_empty() && party => x.home.clone(),
        t if t.is_empty() => String::new(),
        t => state_of(&t)?,
    };
    let mut extra = Extra::new();
    let dealer = l.text("dealer")?;
    let dealer = match plain(&dealer).as_str() {
        "" if gstin.is_empty() => "Un-Registered",
        "" | "regular" | "registered" => "Regular",
        "composition" => "Composition",
        "unregistered" | "unregisteredconsumer" => "Un-Registered",
        "consumer" => "Consumer",
        "unknown" => "Unknown",
        _ => return Err(format!("Type of Dealer \"{dealer}\" is not one of Regular, Composition, Un-Registered, Consumer, Unknown")),
    };
    if dealer == "Regular" && gstin.is_empty() && party {
        return Err("Type of Dealer is Regular but the GSTIN is blank".into());
    }
    if party {
        extra.insert("Type of Dealer".into(), dealer.into());
        extra.insert("Country".into(), if state == "96" { "" } else { "India" }.into());
    }
    for k in ["address", "address2", "address3", "address4"] {
        l.text(k)?;
    }
    let mut lines: Vec<String> = ["address", "address2", "address3", "address4"].iter().flat_map(|k| l.raw(k).lines()).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
    if lines.len() > 4 {
        let rest = lines.split_off(3).join(", ");
        lines.push(rest);
    }
    let days = l.text("days")?;
    let a = Account {
        name: name.clone(), alias: l.code("alias")?, print_name: l.text("print")?, group_id, opening, address: lines.join("\n"), state, gstin,
        mobile: l.code("mobile")?, email: l.text("email")?, credit_limit: l.amount("limit")?,
        credit_days: if days.is_empty() { 0 } else { days.parse().map_err(|_| format!("Credit Days \"{days}\" is not a whole number"))? },
        extra, ..Default::default()
    };
    db.save_account(&a)?;
    let g = if key == "reserves & surplus" && same(&g) != key { format!("{g} is kept under Reserves & Surplus") } else { g };
    Ok(Done::Added(name, [g, if opening == 0 { String::new() } else { format!("Opening {}", money::drcr(opening)) }, a.gstin].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")))
}

fn tax_of(x: &Lists, t: &str) -> Res<TaxCategory> {
    let named = |t: &str| x.taxes.iter().find(|c| c.name.eq_ignore_ascii_case(t)).cloned();
    if let Some(c) = named(t) {
        return Ok(c);
    }
    let low = t.to_lowercase();
    let Ok(rate) = money::parse_pct(low.trim_start_matches("gst").trim().trim_start_matches('@')) else {
        return Err(format!("The tax category \"{t}\" is not in this company. Add it under Administration > Masters > Tax Category"));
    };
    x.taxes.iter().find(|c| c.rate == rate && c.kind == if rate == 0 { "none" } else { "taxable" }).cloned().ok_or_else(|| {
        let hint = if (1..100).contains(&rate) { ". Write 18 for 18%, not 0.18" } else { ". Add it under Administration > Masters > Tax Category" };
        format!("There is no tax category for {}%{hint}", money::pct(rate))
    })
}

fn item(db: &mut Db, x: &mut Lists, l: &Line) -> Res<Done> {
    let name = name_of(l)?;
    let low = name.to_ascii_lowercase();
    x.first_time(low.clone(), l.row.no)?;
    if x.names.contains(&low) {
        let q = l.qty("oq")?;
        let note = if q == 0 { "Already in this company, so it is left as it is".into() } else { format!("Already in this company, so it is left as it is. The opening stock {} is not used", money::qty(q)) };
        return Ok(Done::Kept(name, note));
    }
    let (unit, group) = (l.text("unit")?, l.text("group")?);
    if same(&unit).is_empty() {
        return Err("The unit is blank".into());
    }
    let mut hsn = l.code("hsn")?.replace(' ', "");
    if matches!(hsn.len(), 3 | 5 | 7) && hsn.chars().all(|c| c.is_ascii_digit()) {
        hsn.insert(0, '0');
    }
    let tax = tax_of(x, &l.text("tax")?)?;
    let mut i = Item {
        name: name.clone(), alias: l.code("alias")?, print_name: l.text("print")?, hsn, tax_category_id: tax.id,
        sale_price: l.amount("sale")?, purchase_price: l.amount("purc")?, mrp: l.amount("mrp")?, min_price: l.amount("min")?,
        opening_qty: l.qty("oq")?, opening_value: l.amount("ov")?, reorder: l.qty("reorder")?, ..Default::default()
    };
    let mut notes = vec![];
    i.unit_id = match x.units.get(&same(&unit)) {
        Some(id) => *id,
        None => {
            notes.push(format!("new unit {unit}"));
            db.save_simple(Simple::Unit, 0, &unit)?
        }
    };
    i.group_id = match x.groups.get(&same(&group)) {
        Some(id) => *id,
        None if same(&group).is_empty() => db.simple(Simple::ItemGroup)?.first().ok_or("Add an item group first")?.0,
        None => {
            notes.push(format!("new group {group}"));
            db.save_simple(Simple::ItemGroup, 0, &group)?
        }
    };
    x.units.insert(same(&unit), i.unit_id);
    if !same(&group).is_empty() {
        x.groups.insert(same(&group), i.group_id);
    }
    if tax.kind == "none" {
        notes.push("no GST rate".into());
    } else if i.hsn.is_empty() {
        notes.push("no HSN/SAC".into());
    }
    if i.opening_qty > 0 {
        notes.push(format!("opening {} {unit} worth {}", money::qty(i.opening_qty), money::money(i.opening_value)));
    }
    db.save_item(&i)?;
    if tax.kind != "none" {
        notes.insert(0, tax.name);
    }
    Ok(Done::Added(name, notes.join(", ")))
}

fn bill(x: &mut Lists, l: &Line, old: &mut HashMap<i64, Vec<BillRef>>, new: &mut HashMap<i64, Vec<(usize, BillRef)>>, db: &Db) -> Res<Done> {
    let name = name_of(l)?;
    let a = x.accounts.get(&name.to_ascii_lowercase()).ok_or_else(|| format!("The party \"{name}\" is not in this company. Import the accounts first"))?;
    if !x.party.contains(&a.group_id) {
        return Err(format!("{name} is not a customer or supplier, so it cannot have opening bills"));
    }
    let (id, usual) = (a.id, if x.suppliers.contains(&a.group_id) { -1 } else { 1 });
    let number = l.code("no")?.to_uppercase();
    if number.is_empty() {
        return Err("The bill number is blank".into());
    }
    let date = l.date("date")?.ok_or("The bill date is blank")?;
    if date >= x.books {
        return Err(format!("The bill date {} must be before the books start on {}", money::show_date(date), money::show_date(x.books)));
    }
    let due = l.date("due")?;
    let v = l.signed("amount", usual)?;
    if v == 0 {
        return Err("The amount is blank or zero".into());
    }
    let b = BillRef { party_id: id, side: v.signum(), number, date, due, amount: v.abs() };
    let shown = format!("{name}, {}", b.number);
    x.first_time(format!("{id} {} {}", b.side, b.number.to_ascii_lowercase()), l.row.no)?;
    if let std::collections::hash_map::Entry::Vacant(e) = old.entry(id) {
        e.insert(db.opening_bills(id)?);
    }
    if let Some(o) = old[&id].iter().find(|o| o.side == b.side && o.number.eq_ignore_ascii_case(&b.number)) {
        let note = if o.amount == b.amount { String::new() } else { format!(". It stays at {}, not {}", money::money(o.amount), money::money(b.amount)) };
        return Ok(Done::Kept(shown, format!("Already in this company, so it is left as it is{note}")));
    }
    let text = format!("{} {}{}", money::show_date(b.date), money::drcr(v), b.due.map_or(String::new(), |d| format!(", due {}", money::show_date(d))));
    new.entry(id).or_default().push((l.row.no, b));
    Ok(Done::Added(shown, text))
}

fn rows(db: &mut Db, im: &Import) -> Res<Vec<(usize, Res<Done>)>> {
    let mut x = Lists::load(db, im.kind)?;
    let (mut old, mut new) = (HashMap::new(), HashMap::new());
    let mut out = vec![];
    for row in &im.rows {
        let l = Line { cols: im.kind.cols(), at: &im.at, row };
        if !im.at.iter().flatten().any(|i| row.cells.get(*i).is_some_and(|c| !c.is_empty())) {
            continue;
        }
        if l.is_total() {
            out.push((row.no, Ok(Done::Total)));
            continue;
        }
        out.push((row.no, match im.kind {
            Kind::Accounts => account(db, &mut x, &l),
            Kind::Items => item(db, &mut x, &l),
            Kind::Bills => bill(&mut x, &l, &mut old, &mut new, db),
        }));
    }
    for a in x.accounts.values() {
        let Some(add) = new.remove(&a.id) else { continue };
        let mut all = old.remove(&a.id).unwrap_or_default();
        all.extend(add.iter().map(|b| b.1.clone()));
        if let Err(e) = db.save_account_with(a, &all) {
            let sum: i64 = all.iter().map(|b| b.side * b.amount).sum();
            let e = if e.contains("add up to more") {
                format!("{}: its opening bills come to {} but its opening balance is {}. Correct one of them", a.name, money::drcr(sum), money::drcr(a.opening))
            } else {
                format!("{}: {e}", a.name)
            };
            let last = add.last().map_or(0, |b| b.0);
            if let Some(r) = out.iter_mut().find(|r| r.0 == last) {
                r.1 = Err(e);
            }
        }
    }
    Ok(out)
}

pub fn run(db: &mut Db, im: &Import, save: bool) -> Res<Outcome> {
    db.conn.execute_batch("BEGIN IMMEDIATE").map_err(e2s)?;
    let made = rows(db, im).map(|r| outcome(im, r));
    let keep = save && made.as_ref().is_ok_and(|o| o.bad == 0 && o.changes() > 0);
    let file = im.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    let logged = if keep { audit(&db.conn, "Import", im.kind.title(), &format!("{} from {file}", made.as_ref().map_or(String::new(), |o| o.count(im.kind)))) } else { Ok(()) };
    let end = if keep && logged.is_ok() { db.conn.execute_batch("COMMIT").map_err(e2s) } else { db.conn.execute_batch("ROLLBACK").map_err(e2s) };
    if end.is_err() && !db.conn.is_autocommit() {
        let _ = db.conn.execute_batch("ROLLBACK");
    }
    logged?;
    end?;
    made
}

fn outcome(im: &Import, rows: Vec<(usize, Res<Done>)>) -> Outcome {
    let bad = rows.iter().filter(|r| r.1.is_err()).count();
    let added = rows.iter().filter(|r| matches!(r.1, Ok(Done::Added(..)))).count();
    let filled = rows.iter().filter(|r| matches!(r.1, Ok(Done::Filled(..)))).count();
    let kept = rows.iter().filter(|r| matches!(r.1, Ok(Done::Kept(..)))).count();
    let ready = Outcome { table: Table::default(), bad, added, filled };
    let mut t = Table::new(&format!("Import {}", im.kind.title()), &[("Row", false), ("Result", false), ("Name", false), ("Details", false)]);
    let file = im.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
    t.period = if bad > 0 {
        format!("{file}: {bad} row{} to correct. Nothing is saved yet. Correct the file, save it, then press R to check again", if bad == 1 { "" } else { "s" })
    } else if added + filled == 0 {
        format!("{file}: there is nothing new to add")
    } else {
        format!("{file}: {} ready to {}{}. Nothing is saved yet. Press F2 to save", ready.count(im.kind), if filled > 0 { "save" } else { "add" }, if kept > 0 { format!(", {kept} already here") } else { String::new() })
    };
    let name = |no: usize| im.rows.iter().find(|r| r.no == no).and_then(|r| im.at[0].and_then(|i| r.cells.get(i))).cloned().unwrap_or_default();
    let (wrong, fine): (Vec<_>, Vec<_>) = rows.into_iter().partition(|r| r.1.is_err());
    let unused = (!im.unused.is_empty()).then(|| Row { cells: vec![String::new(), "Not used".into(), "Columns or sheets not used".into(), im.unused.join(", ")], ..Default::default() });
    let (kept_rows, new_rows): (Vec<_>, Vec<_>) = fine.into_iter().partition(|r| matches!(r.1, Ok(Done::Kept(..) | Done::Total)));
    for (no, r) in wrong.into_iter().chain(kept_rows).chain(new_rows) {
        let bold = r.is_err();
        let [what, who, more] = match r {
            Err(e) => ["Correct this".into(), name(no), e],
            Ok(Done::Kept(n, m)) => ["Skipped".into(), n, m],
            Ok(Done::Total) => ["Skipped".into(), "Total".into(), "This is a total line, so it is not added".into()],
            Ok(Done::Filled(n, m)) => ["Opening".into(), n, m],
            Ok(Done::Added(n, m)) => ["New".into(), n, m],
        };
        t.rows.push(Row { cells: vec![no.to_string(), what, who, more], bold, link: Link::None, ..Default::default() });
    }
    if let Some(r) = unused {
        t.rows.insert(bad, r);
    }
    Outcome { table: t, ..ready }
}
