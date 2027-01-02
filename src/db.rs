use crate::voucher::VType;
use crate::{e2s, money, Res};
use chrono::NaiveDate;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Transaction};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const STATES: [(&str, &str); 38] = [
    ("01", "Jammu and Kashmir"), ("02", "Himachal Pradesh"), ("03", "Punjab"), ("04", "Chandigarh"),
    ("05", "Uttarakhand"), ("06", "Haryana"), ("07", "Delhi"), ("08", "Rajasthan"), ("09", "Uttar Pradesh"),
    ("10", "Bihar"), ("11", "Sikkim"), ("12", "Arunachal Pradesh"), ("13", "Nagaland"), ("14", "Manipur"),
    ("15", "Mizoram"), ("16", "Tripura"), ("17", "Meghalaya"), ("18", "Assam"), ("19", "West Bengal"),
    ("20", "Jharkhand"), ("21", "Odisha"), ("22", "Chhattisgarh"), ("23", "Madhya Pradesh"), ("24", "Gujarat"),
    ("26", "Dadra and Nagar Haveli and Daman and Diu"), ("27", "Maharashtra"), ("29", "Karnataka"),
    ("30", "Goa"), ("31", "Lakshadweep"), ("32", "Kerala"), ("33", "Tamil Nadu"), ("34", "Puducherry"),
    ("35", "Andaman and Nicobar Islands"), ("36", "Telangana"), ("37", "Andhra Pradesh"), ("38", "Ladakh"),
    ("96", "Foreign Country"), ("97", "Other Territory"),
];

const SCHEMA: &str = "
CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE acc_group(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  parent_id INTEGER REFERENCES acc_group(id), nature TEXT NOT NULL CHECK(nature IN('A','L','I','E')),
  gross INTEGER NOT NULL DEFAULT 0, sys TEXT UNIQUE);
CREATE TABLE account(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, alias TEXT NOT NULL DEFAULT '',
  print_name TEXT NOT NULL DEFAULT '', group_id INTEGER NOT NULL REFERENCES acc_group(id),
  opening INTEGER NOT NULL DEFAULT 0, address TEXT NOT NULL DEFAULT '', state TEXT NOT NULL DEFAULT '',
  gstin TEXT NOT NULL DEFAULT '', mobile TEXT NOT NULL DEFAULT '', email TEXT NOT NULL DEFAULT '',
  credit_limit INTEGER NOT NULL DEFAULT 0, credit_days INTEGER NOT NULL DEFAULT 0, sys TEXT UNIQUE, extra TEXT NOT NULL DEFAULT '');
CREATE TABLE item_group(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE unit(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE godown(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE item(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, alias TEXT NOT NULL DEFAULT '',
  print_name TEXT NOT NULL DEFAULT '', group_id INTEGER NOT NULL REFERENCES item_group(id),
  unit_id INTEGER NOT NULL REFERENCES unit(id), hsn TEXT NOT NULL DEFAULT '', tax INTEGER NOT NULL DEFAULT 0,
  sale_price INTEGER NOT NULL DEFAULT 0, purchase_price INTEGER NOT NULL DEFAULT 0, mrp INTEGER NOT NULL DEFAULT 0,
  min_price INTEGER NOT NULL DEFAULT 0, opening_qty INTEGER NOT NULL DEFAULT 0,
  opening_value INTEGER NOT NULL DEFAULT 0, reorder INTEGER NOT NULL DEFAULT 0, extra TEXT NOT NULL DEFAULT '');
CREATE TABLE bill_sundry(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, sign INTEGER NOT NULL CHECK(sign IN(-1,1)),
  account_id INTEGER NOT NULL REFERENCES account(id), pct INTEGER NOT NULL DEFAULT 0);
CREATE TABLE bom(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, item_id INTEGER NOT NULL REFERENCES item(id), qty INTEGER NOT NULL CHECK(qty>0));
CREATE TABLE bom_line(bom_id INTEGER NOT NULL REFERENCES bom(id) ON DELETE CASCADE, line INTEGER NOT NULL,
  item_id INTEGER NOT NULL REFERENCES item(id), qty INTEGER NOT NULL CHECK(qty>0));
CREATE TABLE narration(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE);
CREATE TABLE voucher(id INTEGER PRIMARY KEY, vtype TEXT NOT NULL, seq INTEGER NOT NULL, fy TEXT NOT NULL,
  number TEXT NOT NULL, date TEXT NOT NULL, party_id INTEGER REFERENCES account(id),
  place TEXT NOT NULL DEFAULT '', stype TEXT NOT NULL DEFAULT '', interstate INTEGER NOT NULL DEFAULT 0,
  godown_id INTEGER REFERENCES godown(id), godown2_id INTEGER REFERENCES godown(id),
  narration TEXT NOT NULL DEFAULT '', ref_no TEXT NOT NULL DEFAULT '', ref_date TEXT NOT NULL DEFAULT '',
  due_date TEXT NOT NULL DEFAULT '', total INTEGER NOT NULL, source_id INTEGER REFERENCES voucher(id),
  UNIQUE(vtype, number));
CREATE INDEX voucher_date ON voucher(date);
CREATE TABLE voucher_item(id INTEGER PRIMARY KEY, voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE,
  line INTEGER NOT NULL, item_id INTEGER NOT NULL REFERENCES item(id), qty INTEGER NOT NULL, rate INTEGER NOT NULL,
  disc INTEGER NOT NULL, taxable INTEGER NOT NULL, tax INTEGER NOT NULL, cgst INTEGER NOT NULL,
  sgst INTEGER NOT NULL, igst INTEGER NOT NULL);
CREATE INDEX voucher_item_v ON voucher_item(voucher_id);
CREATE TABLE sundry(voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE, line INTEGER NOT NULL,
  sundry_id INTEGER NOT NULL REFERENCES bill_sundry(id), amount INTEGER NOT NULL);
CREATE TABLE entry(id INTEGER PRIMARY KEY, voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE,
  line INTEGER NOT NULL, account_id INTEGER NOT NULL REFERENCES account(id), amount INTEGER NOT NULL,
  note TEXT NOT NULL DEFAULT '');
CREATE INDEX entry_a ON entry(account_id);
CREATE INDEX entry_v ON entry(voucher_id);
CREATE TABLE stock(voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE,
  item_id INTEGER NOT NULL REFERENCES item(id), godown_id INTEGER NOT NULL REFERENCES godown(id),
  physical INTEGER NOT NULL, book INTEGER NOT NULL, cost_qty INTEGER NOT NULL, cost_value INTEGER NOT NULL);
CREATE INDEX stock_i ON stock(item_id);
CREATE INDEX stock_v ON stock(voucher_id);
CREATE TABLE bill_adj(voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE,
  bill_id INTEGER NOT NULL REFERENCES voucher(id), amount INTEGER NOT NULL CHECK(amount > 0),
  PRIMARY KEY(voucher_id, bill_id));
CREATE INDEX bill_adj_b ON bill_adj(bill_id);
CREATE TABLE audit(id INTEGER PRIMARY KEY, at TEXT NOT NULL, action TEXT NOT NULL, what TEXT NOT NULL, detail TEXT NOT NULL);
CREATE TRIGGER audit_keep_u BEFORE UPDATE ON audit BEGIN SELECT RAISE(ABORT,'The audit trail cannot be changed'); END;
CREATE TRIGGER audit_keep_d BEFORE DELETE ON audit BEGIN SELECT RAISE(ABORT,'The audit trail cannot be changed'); END;
";

const VERSION: i64 = 14;

const UPGRADE_14: &str = "
CREATE TABLE IF NOT EXISTS pdc(voucher_id INTEGER PRIMARY KEY REFERENCES voucher(id) ON DELETE CASCADE, date TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pdc_entry(voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE, line INTEGER NOT NULL, account_id INTEGER NOT NULL REFERENCES account(id), amount INTEGER NOT NULL, note TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS pdc_bill(voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE, bill_id INTEGER NOT NULL, amount INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS pdc_ref(voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE, party_id INTEGER NOT NULL REFERENCES account(id), side INTEGER NOT NULL, number TEXT NOT NULL, due TEXT NOT NULL, amount INTEGER NOT NULL);
";

const UPGRADE_13: &str = "
CREATE TABLE IF NOT EXISTS app_user(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, salt BLOB NOT NULL, hash BLOB NOT NULL, rounds INTEGER NOT NULL, superuser INTEGER NOT NULL, rights TEXT NOT NULL);
";

const UPGRADE_12: &str = "
CREATE TABLE IF NOT EXISTS transporter(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, gstin TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS transport(voucher_id INTEGER PRIMARY KEY REFERENCES voucher(id) ON DELETE CASCADE, transporter_id INTEGER REFERENCES transporter(id), grno TEXT NOT NULL, grdate TEXT NOT NULL, vehicle TEXT NOT NULL, station TEXT NOT NULL, pin TEXT NOT NULL);
";

const UPGRADE_10: &str = "
CREATE TABLE IF NOT EXISTS serial(voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE, line INTEGER NOT NULL,
  item_id INTEGER NOT NULL REFERENCES item(id), no TEXT NOT NULL COLLATE NOCASE, qty INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS serial_i ON serial(item_id, no);
CREATE INDEX IF NOT EXISTS serial_v ON serial(voucher_id);
";

const UPGRADE_11: &str = "
CREATE TABLE IF NOT EXISTS tds_category(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE, section TEXT NOT NULL DEFAULT '', code TEXT NOT NULL DEFAULT '', wef TEXT NOT NULL DEFAULT '', account_id INTEGER REFERENCES account(id));
CREATE TABLE IF NOT EXISTS tds_rate(category_id INTEGER NOT NULL REFERENCES tds_category(id) ON DELETE CASCADE, payee INTEGER NOT NULL, threshold INTEGER NOT NULL, with_pan INTEGER NOT NULL, without_pan INTEGER NOT NULL, surcharge INTEGER NOT NULL, PRIMARY KEY(category_id,payee));
CREATE TABLE IF NOT EXISTS tds_deposit(voucher_id INTEGER PRIMARY KEY REFERENCES voucher(id) ON DELETE CASCADE, category_id INTEGER REFERENCES tds_category(id), quarter INTEGER NOT NULL, interest INTEGER NOT NULL, penalty INTEGER NOT NULL, on_date TEXT NOT NULL, challan TEXT NOT NULL, cheque TEXT NOT NULL, cheque_date TEXT NOT NULL, bank_id INTEGER NOT NULL REFERENCES account(id), bsr TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS tds_ref(id INTEGER PRIMARY KEY, voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE, source_id INTEGER REFERENCES voucher(id), category_id INTEGER NOT NULL REFERENCES tds_category(id), party_id INTEGER NOT NULL REFERENCES account(id), duty_id INTEGER NOT NULL REFERENCES account(id), ref TEXT NOT NULL, amount INTEGER NOT NULL, gross INTEGER NOT NULL, on_date TEXT NOT NULL, rate INTEGER NOT NULL, tds INTEGER NOT NULL, sur_rate INTEGER NOT NULL, sur INTEGER NOT NULL, deposit_id INTEGER REFERENCES tds_deposit(voucher_id) ON DELETE SET NULL);
CREATE INDEX IF NOT EXISTS tds_ref_voucher ON tds_ref(voucher_id);
";
const UPGRADE_9: &str = "
CREATE TABLE IF NOT EXISTS batch(voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE, line INTEGER NOT NULL,
  item_id INTEGER NOT NULL REFERENCES item(id), no TEXT NOT NULL COLLATE NOCASE, typed INTEGER NOT NULL, qty INTEGER NOT NULL,
  qty_x INTEGER NOT NULL DEFAULT 0, mfg TEXT NOT NULL DEFAULT '', exp TEXT NOT NULL DEFAULT '', picked INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS batch_i ON batch(item_id);
CREATE INDEX IF NOT EXISTS batch_v ON batch(voucher_id);
";

const UPGRADE_8: &str = "
CREATE TABLE voucher_new(id INTEGER PRIMARY KEY, vtype TEXT NOT NULL, seq INTEGER NOT NULL, fy TEXT NOT NULL,
  number TEXT NOT NULL, date TEXT NOT NULL, party_id INTEGER REFERENCES account(id),
  place TEXT NOT NULL DEFAULT '', stype TEXT NOT NULL DEFAULT '', interstate INTEGER NOT NULL DEFAULT 0,
  godown_id INTEGER REFERENCES godown(id), godown2_id INTEGER REFERENCES godown(id),
  narration TEXT NOT NULL DEFAULT '', ref_no TEXT NOT NULL DEFAULT '', ref_date TEXT NOT NULL DEFAULT '',
  due_date TEXT NOT NULL DEFAULT '', total INTEGER NOT NULL, source_id INTEGER REFERENCES voucher(id),
  series_id INTEGER REFERENCES voucher_series(id), cancelled INTEGER NOT NULL DEFAULT 0);
INSERT INTO voucher_new(id,vtype,seq,fy,number,date,party_id,place,stype,interstate,godown_id,godown2_id,narration,ref_no,ref_date,due_date,total,source_id,series_id)
  SELECT id,vtype,seq,fy,number,date,party_id,place,stype,interstate,godown_id,godown2_id,narration,ref_no,ref_date,due_date,total,source_id,series_id FROM voucher;
DROP TABLE voucher;
ALTER TABLE voucher_new RENAME TO voucher;
CREATE INDEX voucher_date ON voucher(date);
CREATE INDEX voucher_number ON voucher(vtype, number);
CREATE TABLE IF NOT EXISTS voucher_numbering(vtype TEXT NOT NULL, series_id INTEGER NOT NULL, kind INTEGER NOT NULL CHECK(kind IN(0,1)),
  repeat INTEGER NOT NULL CHECK(repeat BETWEEN 0 AND 2), blank INTEGER NOT NULL CHECK(blank BETWEEN 0 AND 2), PRIMARY KEY(vtype, series_id));
";

const UPGRADE_7: &str = "ALTER TABLE item ADD COLUMN min_level INTEGER NOT NULL DEFAULT 0;";

const UPGRADE_6: &str = "
CREATE TABLE price_level(item_id INTEGER NOT NULL REFERENCES item(id) ON DELETE CASCADE, sale INTEGER NOT NULL,
  category TEXT NOT NULL CHECK(length(category)=1 AND category BETWEEN 'A' AND 'Z'), price INTEGER NOT NULL DEFAULT 0,
  alt_price INTEGER NOT NULL DEFAULT 0, mrp INTEGER NOT NULL DEFAULT 0, disc INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(item_id, sale, category));
";

const UPGRADE_5: &str = "
ALTER TABLE item ADD COLUMN alt_unit_id INTEGER REFERENCES unit(id);
ALTER TABLE item ADD COLUMN factor INTEGER NOT NULL DEFAULT 1000;
ALTER TABLE item ADD COLUMN con_type INTEGER NOT NULL DEFAULT 0;
ALTER TABLE item ADD COLUMN sale_on INTEGER NOT NULL DEFAULT 0;
ALTER TABLE item ADD COLUMN purc_on INTEGER NOT NULL DEFAULT 0;
ALTER TABLE item ADD COLUMN alt_sale INTEGER NOT NULL DEFAULT 0;
ALTER TABLE item ADD COLUMN alt_min INTEGER NOT NULL DEFAULT 0;
ALTER TABLE item ADD COLUMN alt_purc INTEGER NOT NULL DEFAULT 0;
ALTER TABLE item ADD COLUMN def_sale INTEGER NOT NULL DEFAULT 0;
ALTER TABLE item ADD COLUMN def_purc INTEGER NOT NULL DEFAULT 0;
ALTER TABLE voucher_item ADD COLUMN qty_x INTEGER NOT NULL DEFAULT 0;
ALTER TABLE voucher_item ADD COLUMN unit_id INTEGER REFERENCES unit(id);
ALTER TABLE voucher_item ADD COLUMN typed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE voucher_item ADD COLUMN num INTEGER NOT NULL DEFAULT 0;
ALTER TABLE voucher_item ADD COLUMN den INTEGER NOT NULL DEFAULT 0;
ALTER TABLE stock ADD COLUMN physical_x INTEGER NOT NULL DEFAULT 0;
ALTER TABLE stock ADD COLUMN book_x INTEGER NOT NULL DEFAULT 0;
ALTER TABLE stock ADD COLUMN cost_x INTEGER NOT NULL DEFAULT 0;
";

const UPGRADE_4: &str = "
CREATE TABLE clearing(entry_id INTEGER NOT NULL REFERENCES entry(id) ON DELETE CASCADE,
  other_id INTEGER REFERENCES entry(id) ON DELETE CASCADE, cleared TEXT NOT NULL);
CREATE UNIQUE INDEX clearing_part ON clearing(entry_id, coalesce(other_id,0));
CREATE INDEX clearing_other ON clearing(other_id);
CREATE TABLE old_cheque(id INTEGER PRIMARY KEY, account_id INTEGER NOT NULL REFERENCES account(id), date TEXT NOT NULL,
  number TEXT NOT NULL DEFAULT '', other_id INTEGER NOT NULL REFERENCES account(id), amount INTEGER NOT NULL CHECK(amount<>0),
  note TEXT NOT NULL DEFAULT '', cleared TEXT NOT NULL DEFAULT '');
CREATE INDEX old_cheque_a ON old_cheque(account_id);
";

fn version_four(tx: &Connection) -> Res<()> {
    tx.execute_batch(UPGRADE_4).map_err(e2s)?;
    crate::bank::split_old_dates(tx)?;
    tx.execute_batch("ALTER TABLE entry DROP COLUMN cleared;").map_err(e2s)
}

const UPGRADE_3: &str = "ALTER TABLE entry ADD COLUMN cleared TEXT NOT NULL DEFAULT '';";

const UPGRADE_2: &str = "
CREATE TABLE voucher_series(id INTEGER PRIMARY KEY, vtype TEXT NOT NULL, name TEXT NOT NULL COLLATE NOCASE,
  prefix TEXT NOT NULL DEFAULT '', suffix TEXT NOT NULL DEFAULT '', start INTEGER NOT NULL DEFAULT 1 CHECK(start > 0),
  digits INTEGER NOT NULL DEFAULT 0 CHECK(digits BETWEEN 0 AND 8), UNIQUE(vtype, name));
ALTER TABLE voucher ADD COLUMN series_id INTEGER REFERENCES voucher_series(id);
CREATE TABLE tax_category(id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE COLLATE NOCASE,
  kind TEXT NOT NULL CHECK(kind IN('none','exempt','nil','taxable')), rate INTEGER NOT NULL DEFAULT 0 CHECK(rate BETWEEN 0 AND 10000));
INSERT INTO tax_category(name,kind,rate) VALUES('None','none',0),('Exempt','exempt',0),('GST 5%','taxable',500),('GST 18%','taxable',1800),('GST 40%','taxable',4000);
INSERT INTO tax_category(name,kind,rate) SELECT DISTINCT 'GST '||printf('%g',tax/100.0)||'%','taxable',tax FROM item WHERE tax>0 AND tax NOT IN(SELECT rate FROM tax_category);
ALTER TABLE item ADD COLUMN tax_category_id INTEGER REFERENCES tax_category(id);
UPDATE item SET tax_category_id=CASE WHEN tax>0 THEN (SELECT id FROM tax_category WHERE kind='taxable' AND rate=item.tax)
  WHEN extra LIKE '%Tax Category'||char(9)||'Exempt%' THEN (SELECT id FROM tax_category WHERE kind='exempt') ELSE (SELECT id FROM tax_category WHERE kind='none') END;
ALTER TABLE bill_sundry ADD COLUMN before_tax INTEGER NOT NULL DEFAULT 0;
UPDATE bill_sundry SET before_tax=1 WHERE name IN('Discount','Freight & Forwarding Charges','Packing Charges');
ALTER TABLE sundry ADD COLUMN before_tax INTEGER NOT NULL DEFAULT 0;
CREATE TABLE bill_ref(id INTEGER PRIMARY KEY, party_id INTEGER NOT NULL REFERENCES account(id),
  voucher_id INTEGER REFERENCES voucher(id) ON DELETE CASCADE, side INTEGER NOT NULL CHECK(side IN(-1,1)),
  number TEXT NOT NULL COLLATE NOCASE, date TEXT NOT NULL, due_date TEXT NOT NULL DEFAULT '',
  amount INTEGER NOT NULL CHECK(amount > 0), UNIQUE(party_id, side, number));
CREATE INDEX bill_ref_v ON bill_ref(voucher_id);
CREATE TABLE ref_adj(voucher_id INTEGER NOT NULL REFERENCES voucher(id) ON DELETE CASCADE,
  ref_id INTEGER NOT NULL REFERENCES bill_ref(id), amount INTEGER NOT NULL CHECK(amount > 0), PRIMARY KEY(voucher_id, ref_id));
CREATE INDEX ref_adj_r ON ref_adj(ref_id);
";

const GROUPS: &[(&str, &str, &str, i32)] = &[
    ("Capital Account", "", "L", 0), ("Reserves & Surplus", "Capital Account", "L", 0),
    ("Loans (Liability)", "", "L", 0), ("Secured Loans", "Loans (Liability)", "L", 0),
    ("Unsecured Loans", "Loans (Liability)", "L", 0), ("Bank O/D Account", "Loans (Liability)", "L", 0),
    ("Current Liabilities", "", "L", 0), ("Duties & Taxes", "Current Liabilities", "L", 0),
    ("Provisions/Expenses Payable", "Current Liabilities", "L", 0), ("Sundry Creditors", "Current Liabilities", "L", 0),
    ("Fixed Assets", "", "A", 0), ("Investments", "", "A", 0), ("Pre-Operative Expenses", "", "A", 0),
    ("Current Assets", "", "A", 0), ("Bank Accounts", "Current Assets", "A", 0), ("Cash-in-hand", "Current Assets", "A", 0),
    ("Loans & Advances (Asset)", "Current Assets", "A", 0), ("Securities & Deposits (Asset)", "Current Assets", "A", 0),
    ("Stock-in-hand", "Current Assets", "A", 0), ("Sundry Debtors", "Current Assets", "A", 0),
    ("Suspense Account", "", "L", 0), ("Sale", "", "I", 1), ("Income (Direct/Opr.)", "", "I", 1), ("Income (Indirect)", "", "I", 0),
    ("Purchase", "", "E", 1), ("Expenses (Direct/Mfg.)", "", "E", 1), ("Expenses (Indirect/Admn.)", "", "E", 0),
];

const ACCOUNTS: &[(&str, &str, &str)] = &[
    ("Cash", "Cash-in-hand", "cash"), ("Sales", "Sale", "sales"), ("Purchase", "Purchase", "purchase"),
    ("CGST Output", "Duties & Taxes", "out_cgst"), ("SGST Output", "Duties & Taxes", "out_sgst"), ("IGST Output", "Duties & Taxes", "out_igst"),
    ("CGST Input", "Duties & Taxes", "in_cgst"), ("SGST Input", "Duties & Taxes", "in_sgst"), ("IGST Input", "Duties & Taxes", "in_igst"),
    ("TDS Payable", "Duties & Taxes", "tds"), ("TCS Payable", "Duties & Taxes", "tcs"),
    ("Rounded Off", "Expenses (Indirect/Admn.)", "round"), ("Discount", "Expenses (Indirect/Admn.)", "disc"),
    ("Freight & Forwarding", "Expenses (Direct/Mfg.)", "freight"), ("Packing Charges", "Expenses (Direct/Mfg.)", "packing"),
    ("Bank Charges", "Expenses (Indirect/Admn.)", "bankchg"), ("Salary", "Expenses (Indirect/Admn.)", "salary"),
    ("Rent", "Expenses (Indirect/Admn.)", "rent"), ("Capital", "Capital Account", "capital"),
];

const SUNDRIES: &[(&str, i32, &str)] = &[
    ("Discount", -1, "sales"), ("Freight & Forwarding Charges", 1, "freight"), ("Packing Charges", 1, "packing"),
    ("Rounded Off (-)", -1, "round"), ("Rounded Off (+)", 1, "round"), ("Tax Collected at Source", 1, "tcs"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Company {
    pub name: String,
    pub address: String,
    pub state: String,
    pub gstin: String,
    pub mobile: String,
    pub email: String,
    pub books_from: NaiveDate,
    pub freeze: Option<NaiveDate>,
    pub upi: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Account {
    pub id: i64,
    pub name: String,
    pub alias: String,
    pub print_name: String,
    pub group_id: i64,
    pub opening: i64,
    pub address: String,
    pub state: String,
    pub gstin: String,
    pub mobile: String,
    pub email: String,
    pub credit_limit: i64,
    pub credit_days: i64,
    pub sys: String,
    pub extra: Extra,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub parent: Option<i64>,
    pub nature: String,
    pub gross: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: i64,
    pub name: String,
    pub alias: String,
    pub print_name: String,
    pub group_id: i64,
    pub unit_id: i64,
    pub hsn: String,
    pub tax: i64,
    pub tax_category_id: i64,
    pub sale_price: i64,
    pub purchase_price: i64,
    pub mrp: i64,
    pub min_price: i64,
    pub opening_qty: i64,
    pub opening_value: i64,
    pub min_level: i64,
    pub reorder: i64,
    pub extra: Extra,
    pub alt: Option<AltUnit>,
    pub levels: Vec<Level>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Level {
    pub sale: bool,
    pub cat: String,
    pub price: i64,
    pub alt_price: i64,
    pub mrp: i64,
    pub disc: i64,
}

impl Level {
    pub fn blank(&self) -> bool {
        [self.price, self.alt_price, self.mrp, self.disc] == [0; 4]
    }
    fn words(&self) -> String {
        let price = |v: i64| if v > 0 { money::money(v) } else { "-".into() };
        let mut t = format!(", {} {} {} {}", if self.sale { "Sales" } else { "Purchase" }, self.cat, price(self.price), price(self.alt_price));
        if self.mrp > 0 {
            t += &format!(" MRP {}", money::money(self.mrp));
        }
        if self.disc > 0 {
            t += &format!(" discount {}%", money::pct(self.disc));
        }
        t
    }
}

pub fn price_list_option(sale: bool) -> &'static str {
    if sale { "pricelist_sale" } else { "pricelist_purc" }
}

pub fn category_key(sale: bool) -> &'static str {
    if sale { "sale_cat" } else { "purc_cat" }
}

fn is_category(s: &str) -> bool {
    matches!(s.as_bytes(), [b'A'..=b'Z'])
}

pub const ON_MAIN: i64 = 0;
pub const ON_ALT: i64 = 1;
pub const ON_BOTH: i64 = 2;
pub const UNIT_ALT: i64 = 2;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AltUnit {
    pub unit_id: i64,
    pub factor: i64,
    pub main_per_alt: bool,
    pub sale_on: i64,
    pub purc_on: i64,
    pub sale_price: i64,
    pub min_price: i64,
    pub purchase_price: i64,
    pub default_sale: i64,
    pub default_purc: i64,
}

impl AltUnit {
    pub fn ratio(&self) -> (i64, i64) {
        let (num, den) = if self.main_per_alt { (self.factor, 1000) } else { (1000, self.factor) };
        let (mut a, mut b) = (num, den);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        (num / a.max(1), den / a.max(1))
    }
}

impl Item {
    pub fn batch(&self) -> bool {
        self.extra.get("batch").is_some_and(|v| v == "Y")
    }

    pub fn serial(&self) -> bool {
        self.extra.get("serial").is_some_and(|v| v == "Y")
    }

    pub fn conversion(&self, unit: i64) -> Option<crate::voucher::Alt> {
        let a = self.alt.as_ref().filter(|a| a.unit_id == unit)?;
        let (num, den) = a.ratio();
        Some(crate::voucher::Alt { unit_id: unit, num, den })
    }

    pub fn price(&self, unit: i64, sale: bool) -> i64 {
        let main = if sale { self.sale_price } else { self.purchase_price };
        let Some(a) = self.alt.as_ref().filter(|a| a.unit_id == unit) else { return main };
        let (on, own) = if sale { (a.sale_on, a.sale_price) } else { (a.purc_on, a.purchase_price) };
        let (num, den) = a.ratio();
        if on == ON_MAIN { money::mul_div(main, num, den) } else { own }
    }

    pub fn level(&self, sale: bool, cat: &str) -> Option<&Level> {
        self.levels.iter().find(|l| l.sale == sale && l.cat == cat)
    }

    fn listed(&self, unit: i64, l: &Level, convert: bool) -> Option<i64> {
        let price = match self.alt.as_ref().filter(|a| a.unit_id == unit) {
            Some(a) if l.alt_price == 0 => {
                let (num, den) = a.ratio();
                let own = (if l.sale { a.sale_on } else { a.purc_on }) != ON_MAIN;
                if own && !convert { 0 } else { money::mul_div(l.price, num, den) }
            }
            Some(_) => l.alt_price,
            None => l.price,
        };
        (price > 0).then_some(price)
    }

    pub fn price_for(&self, unit: i64, sale: bool, cat: &str) -> (i64, i64) {
        let l = self.level(sale, cat);
        (l.and_then(|l| self.listed(unit, l, true)).unwrap_or_else(|| self.price(unit, sale)), l.map_or(0, |l| l.disc))
    }

    pub fn reprice(&self, unit: i64, sale: bool, cat: &str) -> Option<(i64, i64)> {
        if cat.is_empty() {
            return Some((self.price(unit, sale), 0));
        }
        let l = self.level(sale, cat).filter(|l| l.price > 0 || l.alt_price > 0 || l.disc > 0)?;
        Some((self.listed(unit, l, false).unwrap_or_else(|| self.price(unit, sale)), l.disc))
    }

    pub fn below_min(&self, alt: Option<crate::voucher::Alt>, net: i64) -> Option<i64> {
        let (min, num, den) = match (alt, &self.alt) {
            (Some(_), Some(a)) if a.sale_on != ON_MAIN => (a.min_price, 1, 1),
            (Some(_), _) => (0, 1, 1),
            (None, Some(a)) if a.sale_on == ON_ALT => (a.min_price, a.ratio().1, a.ratio().0),
            _ => (self.min_price, 1, 1),
        };
        (min > 0 && (net as i128 * den as i128) < min as i128 * num as i128).then(|| money::mul_div(min, num, den))
    }

    fn settle_alt(&mut self) -> Res<()> {
        let unit = self.unit_id;
        let Some(a) = self.alt.as_mut() else { return Ok(()) };
        if a.unit_id == 0 || a.unit_id == unit {
            self.alt = None;
            return Ok(());
        }
        if !(1..=1_000_000_000).contains(&a.factor) {
            return Err("Con. Factor must be above zero".into());
        }
        if [a.sale_price, a.min_price, a.purchase_price].iter().any(|v| !(0..=1_000_000_000_000_000).contains(v)) {
            return Err("Prices cannot be negative".into());
        }
        let (num, den) = a.ratio();
        if a.sale_on == ON_ALT {
            (self.sale_price, self.min_price) = (money::mul_div(a.sale_price, den, num), money::mul_div(a.min_price, den, num));
        } else if a.sale_on == ON_MAIN {
            (a.sale_price, a.min_price) = (0, 0);
        }
        if a.purc_on == ON_ALT {
            self.purchase_price = money::mul_div(a.purchase_price, den, num);
        } else if a.purc_on == ON_MAIN {
            a.purchase_price = 0;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TaxCategory {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub rate: i64,
}

pub type Extra = BTreeMap<String, String>;

fn pack(e: &Extra) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ").trim().to_string();
    e.iter().filter(|(_, v)| !v.trim().is_empty()).map(|(k, v)| format!("{}\t{}\n", clean(k), clean(v))).collect()
}

fn unpack(s: &str) -> Extra {
    s.lines().filter_map(|l| l.split_once('\t')).map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sundry {
    pub id: i64,
    pub name: String,
    pub sign: i64,
    pub account_id: i64,
    pub pct: i64,
    pub before_tax: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bom {
    pub id: i64,
    pub name: String,
    pub item_id: i64,
    pub qty: i64,
    pub lines: Vec<(i64, i64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub id: i64,
    pub vtype: VType,
    pub name: String,
    pub prefix: String,
    pub suffix: String,
    pub start: i64,
    pub digits: i64,
    pub rules: Rules,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rules {
    pub kind: i64,
    pub repeat: i64,
    pub blank: i64,
}

pub const MANUAL: i64 = 1;
pub const BLOCK: i64 = 1;
pub const NO_ACTION: i64 = 2;

impl Series {
    pub fn restarts(&self) -> bool {
        [&self.prefix, &self.suffix].iter().any(|p| p.contains("{FY}"))
    }
    pub fn number(&self, seq: i64, fy: &str) -> String {
        format!("{}{seq:0w$}{}", self.prefix.replace("{FY}", fy), self.suffix.replace("{FY}", fy), w = self.digits.clamp(0, 8) as usize)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Simple {
    ItemGroup,
    Unit,
    Godown,
    Narration,
}

impl Simple {
    pub fn table(self) -> &'static str {
        match self {
            Simple::ItemGroup => "item_group",
            Simple::Unit => "unit",
            Simple::Godown => "godown",
            Simple::Narration => "narration",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Simple::ItemGroup => "Item Group",
            Simple::Unit => "Unit",
            Simple::Godown => "Material Centre",
            Simple::Narration => "Standard Narration",
        }
    }
}

pub struct Db {
    pub conn: Connection,
    pub path: PathBuf,
}

pub fn state_name(code: &str) -> &'static str {
    STATES.iter().find(|s| s.0 == code).map_or("", |s| s.1)
}

pub fn check_gstin(raw: &str) -> Res<String> {
    let g = raw.trim().to_uppercase();
    if g.is_empty() {
        return Ok(g);
    }
    const SET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let bad = |why: &str| Err(format!("GSTIN {g} is not valid: {why}"));
    if g.chars().count() != 15 {
        return bad("it must have 15 characters");
    }
    let mut vals = Vec::new();
    for c in g.chars() {
        match SET.find(c) {
            Some(v) => vals.push(v),
            None => return bad("use only letters and digits"),
        }
    }
    if state_name(&g[..2]).is_empty() {
        return bad("the first two digits are not a state code");
    }
    let sum: usize = vals[..14]
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let p = v * (1 + i % 2);
            p / 36 + p % 36
        })
        .sum();
    if (36 - sum % 36) % 36 != vals[14] {
        return bad("the last character does not match, so there is a typing mistake");
    }
    Ok(g)
}

#[derive(Clone, Debug, PartialEq)]
pub struct OldCheque {
    pub id: i64,
    pub date: NaiveDate,
    pub number: String,
    pub other_id: i64,
    pub amount: i64,
    pub note: String,
}

fn load_cheques(conn: &Connection, account: i64) -> Res<Vec<(OldCheque, String)>> {
    let mut s = conn.prepare("SELECT id,date,number,other_id,amount,note,cleared FROM old_cheque WHERE account_id=? ORDER BY date,id").map_err(e2s)?;
    let r = s
        .query_map([account], |r| {
            Ok((OldCheque { id: r.get(0)?, date: money::from_iso(&r.get::<_, String>(1)?), number: r.get(2)?, other_id: r.get(3)?, amount: r.get(4)?, note: r.get(5)? }, r.get(6)?))
        })
        .map_err(e2s)?;
    r.collect::<Result<_, _>>().map_err(e2s)
}

fn save_cheques(db: &Db, tx: &Connection, account: i64, list: &[OldCheque]) -> Res<String> {
    let mut lost = String::new();
    let mut drop_date = |c: &OldCheque, on: &str| -> Res<()> {
        if !on.is_empty() {
            let on = money::from_iso(on);
            crate::voucher::unfrozen(db, on)?;
            lost += &format!(" | bank clearing {} of {} removed", money::show_date(on), money::drcr(c.amount));
        }
        Ok(())
    };
    let before = load_cheques(tx, account)?;
    for (c, on) in before.iter().filter(|b| !list.iter().any(|x| x.id == b.0.id)) {
        drop_date(c, on)?;
        tx.execute("DELETE FROM old_cheque WHERE id=?", [c.id]).map_err(e2s)?;
    }
    for x in list {
        let v = params![account, money::iso(x.date), x.number.trim(), x.other_id, x.amount, x.note.trim()];
        match before.iter().find(|b| b.0.id == x.id) {
            Some((c, _)) if c == x => {}
            Some((c, on)) => {
                drop_date(c, on)?;
                tx.execute("UPDATE old_cheque SET account_id=?1,date=?2,number=?3,other_id=?4,amount=?5,note=?6,cleared='' WHERE id=?7",
                    params![account, money::iso(x.date), x.number.trim(), x.other_id, x.amount, x.note.trim(), x.id]).map_err(e2s)?;
            }
            None => {
                tx.execute("INSERT INTO old_cheque(account_id,date,number,other_id,amount,note) VALUES(?,?,?,?,?,?)", v).map_err(e2s)?;
            }
        }
    }
    let listed: String = list.iter().map(|x| format!(", {} {}", x.number, money::drcr(x.amount))).collect();
    Ok(listed + &lost)
}

#[derive(Clone, Debug, PartialEq)]
pub struct BillRef {
    pub party_id: i64,
    pub side: i64,
    pub number: String,
    pub date: NaiveDate,
    pub due: Option<NaiveDate>,
    pub amount: i64,
}

pub fn load_refs(conn: &Connection, voucher: Option<i64>, party: i64) -> Res<Vec<BillRef>> {
    let mut s = conn
        .prepare("SELECT party_id,side,number,date,due_date,amount FROM bill_ref WHERE voucher_id IS ?1 AND (?1 IS NOT NULL OR party_id=?2) ORDER BY date,id")
        .map_err(e2s)?;
    let r = s
        .query_map(params![voucher, party], |r| {
            let due: String = r.get(4)?;
            Ok(BillRef { party_id: r.get(0)?, side: r.get(1)?, number: r.get(2)?, date: money::from_iso(&r.get::<_, String>(3)?), due: (!due.is_empty()).then(|| money::from_iso(&due)), amount: r.get(5)? })
        })
        .map_err(e2s)?;
    r.collect::<Result<_, _>>().map_err(e2s)
}

pub fn save_refs(tx: &Connection, voucher: Option<i64>, party: i64, list: &[BillRef]) -> Res<()> {
    let same = |a: &BillRef, b: &BillRef| a.party_id == b.party_id && a.side == b.side && a.number.eq_ignore_ascii_case(&b.number);
    for (n, r) in list.iter().enumerate() {
        if r.number.trim().is_empty() || r.number.chars().count() > 30 {
            return Err("Every bill reference needs a number of up to 30 characters".into());
        }
        if r.amount <= 0 {
            return Err(format!("Enter an amount for {}", r.number));
        }
        if r.due.is_some_and(|d| d < r.date) {
            return Err(format!("The due date of {} is before its date", r.number));
        }
        if list[..n].iter().any(|x| same(x, r)) {
            return Err(format!("{} is listed twice", r.number));
        }
    }
    for old in load_refs(tx, voucher, party)? {
        let (id, used, first): (i64, i64, Option<String>) = tx
            .query_row(
                "SELECT r.id,coalesce(sum(a.amount),0),min(v.date) FROM bill_ref r LEFT JOIN ref_adj a ON a.ref_id=r.id LEFT JOIN voucher v ON v.id=a.voucher_id
                 WHERE r.party_id=? AND r.side=? AND r.number=? GROUP BY r.id",
                params![old.party_id, old.side, old.number],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(e2s)?;
        let Some(new) = list.iter().find(|x| same(x, &old)) else {
            if used > 0 {
                return Err(format!("{} is already adjusted in other vouchers, so it cannot be removed or renamed", old.number));
            }
            tx.execute("DELETE FROM bill_ref WHERE id=?", [id]).map_err(e2s)?;
            continue;
        };
        if new.amount < used {
            return Err(format!("{} of {} is already adjusted, so it cannot be lower", money::money(used), old.number));
        }
        if first.is_some_and(|f| money::from_iso(&f) < new.date) {
            return Err(format!("{} is adjusted in a voucher dated before the new date", old.number));
        }
        tx.execute("UPDATE bill_ref SET date=?2,due_date=?3,amount=?4 WHERE id=?1", params![id, money::iso(new.date), new.due.map(money::iso).unwrap_or_default(), new.amount]).map_err(e2s)?;
    }
    for r in list {
        tx.execute(
            "INSERT INTO bill_ref(party_id,voucher_id,side,number,date,due_date,amount) SELECT ?1,?2,?3,?4,?5,?6,?7
             WHERE NOT EXISTS(SELECT 1 FROM bill_ref WHERE party_id=?1 AND side=?3 AND number=?4 AND voucher_id IS ?2)",
            params![r.party_id, voucher, r.side, r.number.trim(), money::iso(r.date), r.due.map(money::iso).unwrap_or_default(), r.amount],
        )
        .map_err(|e| if e.to_string().contains("UNIQUE") { format!("{} is already used as a reference for this party", r.number) } else { e2s(e) })?;
    }
    Ok(())
}

struct Step<'a> {
    conn: &'a Connection,
    nested: bool,
    done: bool,
}

impl<'a> Step<'a> {
    fn begin(conn: &'a Connection) -> Res<Step<'a>> {
        let nested = !conn.is_autocommit();
        conn.execute_batch(if nested { "SAVEPOINT step" } else { "BEGIN" }).map_err(e2s)?;
        Ok(Step { conn, nested, done: false })
    }
    fn commit(mut self) -> Res<()> {
        self.conn.execute_batch(if self.nested { "RELEASE step" } else { "COMMIT" }).map_err(e2s)?;
        self.done = true;
        Ok(())
    }
}

impl std::ops::Deref for Step<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.conn
    }
}

impl Drop for Step<'_> {
    fn drop(&mut self) {
        if !self.done && !self.conn.is_autocommit() {
            let _ = self.conn.execute_batch(if self.nested { "ROLLBACK TO step; RELEASE step" } else { "ROLLBACK" });
        }
    }
}

fn friendly(err: rusqlite::Error, what: &str) -> String {
    let s = err.to_string();
    if s.contains("UNIQUE") {
        format!("This {what} name already exists")
    } else if s.contains("FOREIGN KEY") {
        format!("This {what} is in use, so it cannot be deleted")
    } else {
        s
    }
}

pub fn audit(tx: &Connection, action: &str, what: &str, detail: &str) -> Res<()> {
    let at = chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string();
    tx.execute("INSERT INTO audit(at,action,what,detail) VALUES(?,?,?,?)", params![at, action, what, detail])
        .map_err(e2s)?;
    Ok(())
}

fn need_name(name: &str, what: &str) -> Res<String> {
    let n = name.trim();
    if n.is_empty() {
        Err(format!("Enter the {what} name"))
    } else {
        Ok(n.to_string())
    }
}

fn check_hsn(hsn: &str) -> Res<()> {
    if !hsn.is_empty() && !(matches!(hsn.len(), 4 | 6 | 8) && hsn.chars().all(|c| c.is_ascii_digit())) {
        return Err("HSN/SAC must have 4, 6 or 8 digits".into());
    }
    Ok(())
}

fn category_of(tx: &Connection, id: i64, rate: i64) -> Res<(i64, String, i64)> {
    let row = |r: &rusqlite::Row| Ok((r.get(0)?, r.get(1)?, r.get(2)?));
    if id != 0 {
        return tx.query_row("SELECT id,name,rate FROM tax_category WHERE id=?", [id], row).optional().map_err(e2s)?.ok_or_else(|| "Select the tax category".into());
    }
    let kind = if rate == 0 { "none" } else { "taxable" };
    tx.query_row("SELECT id,name,rate FROM tax_category WHERE kind=?1 AND rate=?2 ORDER BY id LIMIT 1", params![kind, rate], row)
        .optional()
        .map_err(e2s)?
        .ok_or_else(|| format!("There is no tax category for {}%. Add it under Administration > Masters > Tax Category", money::pct(rate)))
}

fn check_state(company_or_party: &str, gstin: &str, state: &str) -> Res<()> {
    if !gstin.is_empty() && gstin[..2] != *state {
        return Err(format!("The {company_or_party} state does not match its GSTIN"));
    }
    Ok(())
}

impl Db {
    fn setup(conn: Connection, path: PathBuf) -> Res<Db> {
        conn.execute_batch("PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000; PRAGMA synchronous=FULL;").map_err(e2s)?;
        Ok(Db { conn, path })
    }

    pub fn create(path: &Path, c: &Company) -> Res<Db> {
        let c = Self::valid_company(c)?;
        if path.exists() {
            return Err("A company file with this name already exists".into());
        }
        let made = Self::create_inner(path, &c);
        if made.is_err() && path.to_string_lossy() != ":memory:" {
            let _ = std::fs::remove_file(path);
        }
        made
    }

    fn create_inner(path: &Path, c: &Company) -> Res<Db> {
        let mut db = Self::setup(Connection::open(path).map_err(e2s)?, path.into())?;
        let tx = db.conn.transaction().map_err(e2s)?;
        tx.execute_batch(SCHEMA).map_err(e2s)?;
        tx.execute_batch(UPGRADE_2).map_err(e2s)?;
        tx.execute_batch(UPGRADE_3).map_err(e2s)?;
        version_four(&tx)?;
        tx.execute_batch(UPGRADE_5).map_err(e2s)?;
        tx.execute_batch(UPGRADE_6).map_err(e2s)?;
        tx.execute_batch(UPGRADE_7).map_err(e2s)?;
        tx.execute_batch(UPGRADE_8).map_err(e2s)?;
        tx.execute_batch(UPGRADE_9).map_err(e2s)?;
        tx.execute_batch(UPGRADE_10).map_err(e2s)?;
        tx.execute_batch(UPGRADE_11).map_err(e2s)?;
        tx.execute_batch(UPGRADE_12).map_err(e2s)?;
        tx.execute_batch(UPGRADE_13).map_err(e2s)?;
        tx.execute_batch(UPGRADE_14).map_err(e2s)?;
        tx.pragma_update(None, "user_version", VERSION).map_err(e2s)?;
        for (name, parent, nature, gross) in GROUPS {
            tx.execute(
                "INSERT INTO acc_group(name,parent_id,nature,gross,sys) VALUES(?1,(SELECT id FROM acc_group WHERE name=?2),?3,?4,?1)",
                params![name, parent, nature, gross],
            ).map_err(e2s)?;
        }
        for (name, group, sys) in ACCOUNTS {
            tx.execute(
                "INSERT INTO account(name,print_name,group_id,sys) VALUES(?1,?1,(SELECT id FROM acc_group WHERE name=?2),?3)",
                params![name, group, sys],
            ).map_err(e2s)?;
        }
        for (name, sign, sys) in SUNDRIES {
            tx.execute("INSERT INTO bill_sundry(name,sign,account_id,before_tax) VALUES(?1,?2,(SELECT id FROM account WHERE sys=?3),?1 IN('Discount','Freight & Forwarding Charges','Packing Charges'))", params![name, sign, sys]).map_err(e2s)?;
        }
        tx.execute_batch(
            "INSERT INTO item_group(name) VALUES('General'); INSERT INTO godown(name) VALUES('Main Store');
             INSERT INTO unit(name) VALUES('Pcs.'),('Kgs.'),('Gms.'),('Dozen'),('Metre'),('Box'),('N.A.');",
        ).map_err(e2s)?;
        Self::write_company(&tx, c)?;
        audit(&tx, "Create", "Company", &c.name)?;
        tx.commit().map_err(e2s)?;
        Ok(db)
    }

    pub fn open(path: &Path) -> Res<Db> {
        Self::open_as(path, true)
    }

    fn open_as(path: &Path, keep_copy: bool) -> Res<Db> {
        if !path.exists() {
            return Err("The company file was not found".into());
        }
        let mut db = Self::setup(Connection::open(path).map_err(e2s)?, path.into())?;
        let v: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(|_| "This is not a Bookish company file".to_string())?;
        match v {
            VERSION => {}
            1..VERSION => db.upgrade(v, keep_copy)?,
            _ => return Err("This file was not made by this version of Bookish".into()),
        }
        db.company()?;
        Ok(db)
    }

    fn stamped(&self, tag: &str) -> String {
        let stem = self.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        format!("{stem}{tag}_{}.db", chrono::Local::now().format("%Y%m%d_%H%M%S_%3f"))
    }

    fn upgrade(&mut self, from: i64, keep_copy: bool) -> Res<()> {
        if keep_copy {
            let dir = self.path.parent().unwrap_or(Path::new("."));
            if dir.ends_with("Backups") {
                return Err("This backup was made by an older version. Restore it first to use it".into());
            }
            let copy = dir.join("Backups").join(self.stamped("_before_upgrade"));
            std::fs::create_dir_all(dir.join("Backups")).map_err(e2s)?;
            self.conn.execute("VACUUM INTO ?", [copy.to_string_lossy()]).map_err(e2s)?;
        }
        self.conn.execute_batch("PRAGMA foreign_keys=OFF").map_err(e2s)?;
        let done = self.upgrade_steps(from);
        self.conn.execute_batch("PRAGMA foreign_keys=ON").map_err(e2s)?;
        done
    }

    fn upgrade_steps(&mut self, from: i64) -> Res<()> {
        let tx = self.conn.transaction().map_err(e2s)?;
        let broken = |tx: &Transaction| tx.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |r| r.get::<_, i64>(0)).map_err(e2s);
        let before = broken(&tx)?;
        if from < 2 {
            tx.execute_batch(UPGRADE_2).map_err(e2s)?;
        }
        if from < 3 {
            tx.execute_batch(UPGRADE_3).map_err(e2s)?;
        }
        if from < 4 {
            version_four(&tx)?;
        }
        if from < 5 {
            tx.execute_batch(UPGRADE_5).map_err(e2s)?;
        }
        if from < 6 {
            tx.execute_batch(UPGRADE_6).map_err(e2s)?;
        }
        if from < 7 {
            tx.execute_batch(UPGRADE_7).map_err(e2s)?;
        }
        if from < 8 {
            tx.execute_batch(UPGRADE_8).map_err(e2s)?;
        }
        if from < 9 {
            tx.execute_batch(UPGRADE_9).map_err(e2s)?;
        }
        if from < 10 {
            tx.execute_batch(UPGRADE_10).map_err(e2s)?;
        }
        if from < 11 {
            tx.execute_batch(UPGRADE_11).map_err(e2s)?;
        }
        if from < 12 {
            tx.execute_batch(UPGRADE_12).map_err(e2s)?;
        }
        tx.execute_batch(UPGRADE_13).map_err(e2s)?;
        tx.execute_batch(UPGRADE_14).map_err(e2s)?;
        if broken(&tx)? > before {
            return Err("The company file could not be upgraded. Nothing in it was changed".into());
        }
        tx.pragma_update(None, "user_version", VERSION).map_err(e2s)?;
        audit(&tx, "Upgrade", "Company file", &format!("version {VERSION}"))?;
        tx.commit().map_err(e2s)
    }

    pub fn setting(&self, key: &str) -> String {
        self.conn.query_row("SELECT value FROM meta WHERE key=?", [format!("set_{key}")], |r| r.get(0)).unwrap_or_default()
    }

    pub fn remember(&self, key: &str, v: &str) -> Res<()> {
        self.conn.execute("INSERT INTO meta VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![format!("set_{key}"), v]).map(|_| ()).map_err(e2s)
    }

    pub fn save_settings(&mut self, what: &str, v: &[(String, String)]) -> Res<()> {
        let tx = self.conn.transaction().map_err(e2s)?;
        for (k, v) in v {
            tx.execute("INSERT INTO meta VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![format!("set_{k}"), v.trim()]).map_err(e2s)?;
        }
        audit(&tx, "Modify", what, "")?;
        tx.commit().map_err(e2s)
    }

    fn valid_company(c: &Company) -> Res<Company> {
        let mut c = c.clone();
        c.name = need_name(&c.name, "company")?;
        c.gstin = check_gstin(&c.gstin)?;
        if state_name(&c.state).is_empty() {
            return Err("Select the company state".into());
        }
        check_state("company", &c.gstin, &c.state)?;
        Ok(c)
    }

    fn write_company(tx: &Transaction, c: &Company) -> Res<()> {
        let freeze = c.freeze.map(money::iso).unwrap_or_default();
        let from = money::iso(c.books_from);
        for (k, v) in [
            ("name", &c.name), ("address", &c.address), ("state", &c.state), ("gstin", &c.gstin),
            ("mobile", &c.mobile), ("email", &c.email), ("books_from", &from), ("freeze", &freeze), ("upi", &c.upi),
        ] {
            tx.execute("INSERT INTO meta VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![k, v]).map_err(e2s)?;
        }
        Ok(())
    }

    pub fn save_company(&mut self, c: &Company) -> Res<()> {
        let c = Self::valid_company(c)?;
        let early: i64 = self
            .conn
            .query_row("SELECT count(*) FROM voucher WHERE date<?", [money::iso(c.books_from)], |r| r.get(0))
            .map_err(e2s)?;
        if early > 0 {
            return Err(format!("{early} voucher(s) are dated before the new books start date"));
        }
        let late: i64 = self.conn.query_row("SELECT count(*) FROM bill_ref WHERE voucher_id IS NULL AND date>=?", [money::iso(c.books_from)], |r| r.get(0)).map_err(e2s)?;
        if late > 0 {
            return Err(format!("{late} opening bill(s) are dated on or after the new books start date"));
        }
        let late: i64 = self.conn.query_row("SELECT count(*) FROM old_cheque WHERE date>=?", [money::iso(c.books_from)], |r| r.get(0)).map_err(e2s)?;
        if late > 0 {
            return Err(format!("{late} uncleared bank entries from before the books are dated on or after the new books start date"));
        }
        let tx = self.conn.transaction().map_err(e2s)?;
        Self::write_company(&tx, &c)?;
        audit(&tx, "Modify", "Company", &c.name)?;
        tx.commit().map_err(e2s)
    }

    pub fn company(&self) -> Res<Company> {
        let get = |k: &str| -> Res<String> {
            Ok(self
                .conn
                .query_row("SELECT value FROM meta WHERE key=?", [k], |r| r.get(0))
                .optional()
                .map_err(e2s)?
                .unwrap_or_default())
        };
        let name = get("name")?;
        if name.is_empty() {
            return Err("This company file is incomplete".into());
        }
        let freeze = get("freeze")?;
        Ok(Company {
            name, address: get("address")?, state: get("state")?, gstin: get("gstin")?, mobile: get("mobile")?,
            email: get("email")?, books_from: money::from_iso(&get("books_from")?),
            freeze: (!freeze.is_empty()).then(|| money::from_iso(&freeze)), upi: get("upi")?,
        })
    }

    pub fn groups(&self) -> Res<Vec<Group>> {
        let mut s = self.conn.prepare("SELECT id,name,parent_id,nature,gross FROM acc_group ORDER BY name").map_err(e2s)?;
        let r = s
            .query_map([], |r| Ok(Group { id: r.get(0)?, name: r.get(1)?, parent: r.get(2)?, nature: r.get(3)?, gross: r.get(4)? }))
            .map_err(e2s)?;
        r.collect::<Result<_, _>>().map_err(e2s)
    }

    pub fn add_group(&mut self, name: &str, parent: i64) -> Res<i64> {
        let name = need_name(name, "group")?;
        let tx = self.conn.transaction().map_err(e2s)?;
        let n = tx
            .execute("INSERT INTO acc_group(name,parent_id,nature,gross) SELECT ?1,id,nature,gross FROM acc_group WHERE id=?2", params![name, parent])
            .map_err(|e| friendly(e, "group"))?;
        if n == 0 {
            return Err("Select the parent group".into());
        }
        let id = tx.last_insert_rowid();
        audit(&tx, "Add", "Account Group", &name)?;
        tx.commit().map_err(e2s)?;
        Ok(id)
    }

    pub fn delete_group(&mut self, id: i64) -> Res<()> {
        let tx = self.conn.transaction().map_err(e2s)?;
        let name: String = tx.query_row("SELECT name FROM acc_group WHERE id=?", [id], |r| r.get(0)).map_err(e2s)?;
        let n = tx.execute("DELETE FROM acc_group WHERE id=? AND sys IS NULL", [id]).map_err(|e| friendly(e, "group"))?;
        if n == 0 {
            return Err("Built-in groups cannot be deleted".into());
        }
        audit(&tx, "Delete", "Account Group", &name)?;
        tx.commit().map_err(e2s)
    }

    pub fn group_tree(&self, sys: &str) -> Res<Vec<i64>> {
        let mut s = self
            .conn
            .prepare("WITH RECURSIVE t(id) AS (SELECT id FROM acc_group WHERE sys=?1 UNION SELECT g.id FROM acc_group g JOIN t ON g.parent_id=t.id) SELECT id FROM t")
            .map_err(e2s)?;
        let r = s.query_map([sys], |r| r.get(0)).map_err(e2s)?;
        r.collect::<Result<_, _>>().map_err(e2s)
    }

    pub fn party_groups(&self) -> Res<Vec<i64>> {
        let mut v = self.group_tree("Sundry Debtors")?;
        v.extend(self.group_tree("Sundry Creditors")?);
        Ok(v)
    }

    pub fn cash_bank_groups(&self) -> Res<Vec<i64>> {
        let mut v = self.group_tree("Cash-in-hand")?;
        v.extend(self.bank_groups()?);
        Ok(v)
    }

    pub fn bank_groups(&self) -> Res<Vec<i64>> {
        let mut v = self.group_tree("Bank Accounts")?;
        v.extend(self.group_tree("Bank O/D Account")?);
        Ok(v)
    }

    pub fn is_bank(&self, account: i64) -> Res<bool> {
        let group: i64 = self.conn.query_row("SELECT group_id FROM account WHERE id=?", [account], |r| r.get(0)).map_err(|_| "Select a bank account".to_string())?;
        Ok(self.bank_groups()?.contains(&group))
    }

    pub fn accounts(&self) -> Res<Vec<Account>> {
        let mut s = self
            .conn
            .prepare("SELECT id,name,alias,print_name,group_id,opening,address,state,gstin,mobile,email,credit_limit,credit_days,coalesce(sys,''),extra FROM account ORDER BY name")
            .map_err(e2s)?;
        let r = s
            .query_map([], |r| {
                Ok(Account {
                    id: r.get(0)?, name: r.get(1)?, alias: r.get(2)?, print_name: r.get(3)?, group_id: r.get(4)?,
                    opening: r.get(5)?, address: r.get(6)?, state: r.get(7)?, gstin: r.get(8)?, mobile: r.get(9)?,
                    email: r.get(10)?, credit_limit: r.get(11)?, credit_days: r.get(12)?, sys: r.get(13)?, extra: unpack(&r.get::<_, String>(14)?),
                })
            })
            .map_err(e2s)?;
        r.collect::<Result<_, _>>().map_err(e2s)
    }

    pub fn opening_bills(&self, account: i64) -> Res<Vec<BillRef>> {
        load_refs(&self.conn, None, account)
    }

    pub fn ref_used(&self, party: i64, side: i64, number: &str) -> Res<bool> {
        self.conn.query_row("SELECT EXISTS(SELECT 1 FROM bill_ref WHERE party_id=? AND side=? AND number=?)", params![party, side, number], |r| r.get(0)).map_err(e2s)
    }

    pub fn save_account(&mut self, a: &Account) -> Res<i64> {
        let bills = self.opening_bills(a.id)?;
        self.save_account_with(a, &bills)
    }

    pub fn old_cheques(&self, account: i64) -> Res<Vec<OldCheque>> {
        Ok(load_cheques(&self.conn, account)?.into_iter().map(|x| x.0).collect())
    }

    pub fn cheque_warnings(&self, account: i64, list: &[OldCheque]) -> Res<Vec<String>> {
        Ok(load_cheques(&self.conn, account)?.into_iter().filter(|(c, on)| !on.is_empty() && !list.contains(c)).map(|(c, on)| {
            format!("Old cheque {} {} was cleared on {}. That date will be removed", c.number, money::drcr(c.amount), money::show_date(money::from_iso(&on)))
        }).collect())
    }

    pub fn save_account_with(&mut self, a: &Account, bills: &[BillRef]) -> Res<i64> {
        let cheques = self.old_cheques(a.id)?;
        self.save_account_all(a, bills, &cheques)
    }

    pub fn save_account_all(&mut self, a: &Account, bills: &[BillRef], cheques: &[OldCheque]) -> Res<i64> {
        let books = self.company()?.books_from;
        if !bills.is_empty() && !self.party_groups()?.contains(&a.group_id) {
            return Err("Only customers and suppliers can have opening bills. Remove the bills first".into());
        }
        if let Some(b) = bills.iter().find(|b| b.date >= books) {
            return Err(format!("Opening bill {} must be dated before the books start on {}", b.number, money::show_date(books)));
        }
        let rest = a.opening - bills.iter().map(|b| b.side * b.amount).sum::<i64>();
        if rest != 0 && rest.signum() != a.opening.signum() {
            return Err("The opening bills add up to more than the opening balance".into());
        }
        if !cheques.is_empty() && !self.bank_groups()?.contains(&a.group_id) {
            return Err("This account has uncleared entries from before the books, so it must stay in a bank group. Put it back in a bank group, switch on Bank Reconciliation in Features / Options, then save the account and remove those entries first".into());
        }
        for c in cheques {
            if c.date >= books {
                return Err(format!("Uncleared entry {} must be dated before the books start on {}", c.number, money::show_date(books)));
            }
            if c.amount == 0 {
                return Err("Enter the amount of every uncleared entry".into());
            }
            if c.other_id == a.id && a.id != 0 {
                return Err("In an uncleared entry, choose an account other than the bank itself".into());
            }
            let known: bool = self.conn.query_row("SELECT EXISTS(SELECT 1 FROM account WHERE id=?)", [c.other_id], |r| r.get(0)).map_err(e2s)?;
            if !known {
                return Err("Choose the account of every uncleared entry".into());
            }
        }
        let mut a = a.clone();
        a.name = need_name(&a.name, "account")?;
        a.gstin = check_gstin(&a.gstin)?;
        if a.print_name.trim().is_empty() {
            a.print_name = a.name.clone();
        }
        if !a.gstin.is_empty() && a.state.is_empty() {
            a.state = a.gstin[..2].into();
        }
        check_state("party", &a.gstin, &a.state)?;
        if [true, false].iter().any(|sale| a.extra.get(category_key(*sale)).is_some_and(|c| !c.is_empty() && !is_category(c))) {
            return Err("A Price Category is one letter from A to Z, or blank".into());
        }
        if a.credit_limit < 0 || !(0..=3650).contains(&a.credit_days) {
            return Err("Credit limit and credit days cannot be negative".into());
        }
        let tx = Step::begin(&self.conn)?;
        if a.group_id == 0 {
            return Err("Select the account group".into());
        }
        let vals = params![a.id, a.name, a.alias, a.print_name, a.group_id, a.opening, a.address, a.state, a.gstin, a.mobile, a.email, a.credit_limit, a.credit_days, pack(&a.extra)];
        let action = if a.id == 0 {
            tx.execute("INSERT INTO account(id,name,alias,print_name,group_id,opening,address,state,gstin,mobile,email,credit_limit,credit_days,extra) VALUES(nullif(?1,0),?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)", vals)
                .map_err(|e| friendly(e, "account"))?;
            a.id = tx.last_insert_rowid();
            "Add"
        } else {
            let moved: i64 = tx
                .query_row("SELECT count(*) FROM account WHERE id=? AND sys IS NOT NULL AND group_id<>?", params![a.id, a.group_id], |r| r.get(0))
                .map_err(e2s)?;
            if moved > 0 {
                return Err("A built-in account must stay in its own group".into());
            }
            tx.execute("UPDATE account SET name=?2,alias=?3,print_name=?4,group_id=?5,opening=?6,address=?7,state=?8,gstin=?9,mobile=?10,email=?11,credit_limit=?12,credit_days=?13,extra=?14 WHERE id=?1", vals)
                .map_err(|e| friendly(e, "account"))?;
            "Modify"
        };
        let bills: Vec<BillRef> = bills.iter().map(|b| BillRef { party_id: a.id, ..b.clone() }).collect();
        save_refs(&tx, None, a.id, &bills)?;
        let mut listed: String = bills.iter().map(|b| format!(", {} {}", b.number, money::drcr(b.side * b.amount))).collect();
        listed += &save_cheques(self, &tx, a.id, cheques)?;
        for (sale, side) in [(true, "sales"), (false, "purchase")] {
            if let Some(c) = a.extra.get(category_key(sale)).filter(|c| !c.is_empty()) {
                listed += &format!(", {side} price category {c}");
            }
        }
        audit(&tx, action, "Account", &format!("{} (opening {}{listed})", a.name, money::drcr(a.opening)))?;
        tx.commit().map_err(e2s)?;
        Ok(a.id)
    }

    pub fn delete_account(&mut self, id: i64) -> Res<()> {
        let tx = Step::begin(&self.conn)?;
        let name: String = tx.query_row("SELECT name FROM account WHERE id=?", [id], |r| r.get(0)).map_err(e2s)?;
        let bank: Option<String> = tx
            .query_row("SELECT a.name FROM old_cheque o JOIN account a ON a.id=o.account_id WHERE o.other_id=?1 AND o.account_id<>?1 LIMIT 1", [id], |r| r.get(0))
            .optional()
            .map_err(e2s)?;
        if let Some(bank) = bank {
            return Err(format!("{name} is used in the uncleared entries of {bank} from before the books, so it cannot be deleted"));
        }
        let old: String = load_cheques(&tx, id)?.iter().map(|(c, _)| format!(", uncleared entry {} {}", c.number, money::drcr(c.amount))).collect();
        let old = old + &save_cheques(self, &tx, id, &[])?;
        tx.execute("DELETE FROM bill_ref WHERE party_id=? AND voucher_id IS NULL", [id]).map_err(|e| friendly(e, "account"))?;
        let n = tx.execute("DELETE FROM account WHERE id=? AND sys IS NULL", [id]).map_err(|e| friendly(e, "account"))?;
        if n == 0 {
            return Err("Built-in accounts cannot be deleted".into());
        }
        audit(&tx, "Delete", "Account", &(name + &old))?;
        tx.commit().map_err(e2s)
    }

    pub fn sys_account(&self, sys: &str) -> Res<i64> {
        self.conn.query_row("SELECT id FROM account WHERE sys=?", [sys], |r| r.get(0)).map_err(e2s)
    }

    pub fn price_category(&self, party: i64, sale: bool) -> Res<String> {
        if party == 0 || !self.option(price_list_option(sale)) {
            return Ok(String::new());
        }
        let extra: Option<String> = self.conn.query_row("SELECT extra FROM account WHERE id=?", [party], |r| r.get(0)).optional().map_err(e2s)?;
        Ok(extra.and_then(|e| unpack(&e).remove(category_key(sale))).unwrap_or_default())
    }

    fn levels(&self) -> Res<BTreeMap<i64, Vec<Level>>> {
        let mut s = self.conn.prepare("SELECT item_id,sale,category,price,alt_price,mrp,disc FROM price_level ORDER BY item_id,sale DESC,category").map_err(e2s)?;
        let rows = s.query_map([], |r| Ok((r.get::<_, i64>(0)?, Level { sale: r.get(1)?, cat: r.get(2)?, price: r.get(3)?, alt_price: r.get(4)?, mrp: r.get(5)?, disc: r.get(6)? }))).map_err(e2s)?;
        let mut all: BTreeMap<i64, Vec<Level>> = BTreeMap::new();
        for row in rows {
            let (item, level) = row.map_err(e2s)?;
            all.entry(item).or_default().push(level);
        }
        Ok(all)
    }

    pub fn items(&self) -> Res<Vec<Item>> {
        let mut s = self
            .conn
            .prepare("SELECT id,name,alias,print_name,group_id,unit_id,hsn,tax,sale_price,purchase_price,mrp,min_price,opening_qty,opening_value,reorder,extra,coalesce(tax_category_id,0),coalesce(alt_unit_id,0),factor,con_type,sale_on,purc_on,alt_sale,alt_min,alt_purc,def_sale,def_purc,min_level FROM item ORDER BY name")
            .map_err(e2s)?;
        let r = s
            .query_map([], |r| {
                Ok(Item {
                    id: r.get(0)?, name: r.get(1)?, alias: r.get(2)?, print_name: r.get(3)?, group_id: r.get(4)?,
                    unit_id: r.get(5)?, hsn: r.get(6)?, tax: r.get(7)?, sale_price: r.get(8)?, purchase_price: r.get(9)?,
                    mrp: r.get(10)?, min_price: r.get(11)?, opening_qty: r.get(12)?, opening_value: r.get(13)?, reorder: r.get(14)?, min_level: r.get(27)?, extra: unpack(&r.get::<_, String>(15)?), tax_category_id: r.get(16)?,
                    alt: match r.get::<_, i64>(17)? {
                        0 => None,
                        unit_id => Some(AltUnit {
                            unit_id, factor: r.get(18)?, main_per_alt: r.get::<_, i64>(19)? == 1, sale_on: r.get(20)?, purc_on: r.get(21)?,
                            sale_price: r.get(22)?, min_price: r.get(23)?, purchase_price: r.get(24)?, default_sale: r.get(25)?, default_purc: r.get(26)?,
                        }),
                    },
                    levels: vec![],
                })
            })
            .map_err(e2s)?;
        let mut items: Vec<Item> = r.collect::<Result<_, _>>().map_err(e2s)?;
        let mut levels = self.levels()?;
        for i in &mut items {
            i.levels = levels.remove(&i.id).unwrap_or_default();
        }
        Ok(items)
    }

    pub fn save_item(&mut self, i: &Item) -> Res<i64> {
        let mut i = i.clone();
        i.name = need_name(&i.name, "item")?;
        if i.print_name.trim().is_empty() {
            i.print_name = i.name.clone();
        }
        if i.group_id == 0 || i.unit_id == 0 {
            return Err("Select the item group and unit".into());
        }
        check_hsn(&i.hsn)?;
        if [i.sale_price, i.purchase_price, i.mrp, i.min_price, i.opening_qty, i.opening_value, i.min_level, i.reorder].iter().any(|v| *v < 0) {
            return Err("Prices, opening stock and stock levels cannot be negative".into());
        }
        if i.opening_value > 0 && i.opening_qty == 0 {
            return Err("Enter the opening quantity for this opening value".into());
        }
        i.settle_alt()?;
        let own = [false, true].map(|sale| i.alt.as_ref().is_some_and(|a| (if sale { a.sale_on } else { a.purc_on }) != ON_MAIN));
        for l in &mut i.levels {
            if !own[usize::from(l.sale)] {
                l.alt_price = 0;
            }
            if !is_category(&l.cat) {
                return Err("A Price Category is one letter from A to Z".into());
            }
            if [l.price, l.alt_price, l.mrp].iter().any(|v| !(0..=1_000_000_000_000_000).contains(v)) {
                return Err("Prices cannot be negative".into());
            }
            if !(0..=10_000).contains(&l.disc) {
                return Err("A percentage must be between 0 and 100".into());
            }
        }
        i.levels.retain(|l| !l.blank());
        i.levels.sort_by(|a, b| b.sale.cmp(&a.sale).then_with(|| a.cat.cmp(&b.cat)));
        self.keep_units(&i)?;
        if !i.batch() && self.conn.query_row("SELECT EXISTS(SELECT 1 FROM batch WHERE item_id=?)", [i.id], |r| r.get(0)).map_err(e2s)? {
            return Err("This item has batch entries in vouchers, so Batch-wise Details cannot be switched off".into());
        }
        if !i.serial() && self.conn.query_row("SELECT EXISTS(SELECT 1 FROM serial WHERE item_id=?)", [i.id], |r| r.get(0)).map_err(e2s)? {
            return Err("This item has serial number entries in vouchers, so Serial No.-wise Details cannot be switched off".into());
        }
        let listed = self.items()?.into_iter().find(|x| x.id == i.id).map_or_else(Vec::new, |x| x.levels);
        let tx = Step::begin(&self.conn)?;
        let c = category_of(&tx, i.tax_category_id, i.tax)?;
        (i.tax_category_id, i.tax) = (c.0, c.2);
        let vals = params![i.id, i.name, i.alias, i.print_name, i.group_id, i.unit_id, i.hsn, i.tax, i.sale_price, i.purchase_price, i.mrp, i.min_price, i.opening_qty, i.opening_value, i.reorder, pack(&i.extra), i.tax_category_id];
        let action = if i.id == 0 {
            tx.execute("INSERT INTO item(id,name,alias,print_name,group_id,unit_id,hsn,tax,sale_price,purchase_price,mrp,min_price,opening_qty,opening_value,reorder,extra,tax_category_id) VALUES(nullif(?1,0),?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)", vals)
                .map_err(|e| friendly(e, "item"))?;
            i.id = tx.last_insert_rowid();
            "Add"
        } else {
            tx.execute("UPDATE item SET name=?2,alias=?3,print_name=?4,group_id=?5,unit_id=?6,hsn=?7,tax=?8,sale_price=?9,purchase_price=?10,mrp=?11,min_price=?12,opening_qty=?13,opening_value=?14,reorder=?15,extra=?16,tax_category_id=?17 WHERE id=?1", vals)
                .map_err(|e| friendly(e, "item"))?;
            "Modify"
        };
        let a = i.alt.clone().unwrap_or_else(|| AltUnit { factor: 1000, ..Default::default() });
        tx.execute(
            "UPDATE item SET alt_unit_id=nullif(?2,0),factor=?3,con_type=?4,sale_on=?5,purc_on=?6,alt_sale=?7,alt_min=?8,alt_purc=?9,def_sale=?10,def_purc=?11,min_level=?12 WHERE id=?1",
            params![i.id, a.unit_id, a.factor, a.main_per_alt, a.sale_on, a.purc_on, a.sale_price, a.min_price, a.purchase_price, a.default_sale, a.default_purc, i.min_level],
        ).map_err(|e| friendly(e, "item"))?;
        let mut detail = i.name.clone();
        if listed != i.levels {
            tx.execute("DELETE FROM price_level WHERE item_id=?", [i.id]).map_err(e2s)?;
            for l in &i.levels {
                tx.execute("INSERT INTO price_level VALUES(?,?,?,?,?,?,?)", params![i.id, l.sale, l.cat, l.price, l.alt_price, l.mrp, l.disc]).map_err(|e| friendly(e, "price category"))?;
            }
            detail += &if i.levels.is_empty() { " (price levels removed)".into() } else { format!(" (price levels{})", i.levels.iter().map(Level::words).collect::<String>()) };
        }
        crate::voucher::recount(&tx, &[i.id].into())?;
        audit(&tx, action, "Item", &detail)?;
        tx.commit().map_err(e2s)?;
        Ok(i.id)
    }

    fn keep_units(&self, i: &Item) -> Res<()> {
        let Some(old) = self.items()?.into_iter().find(|x| x.id == i.id) else { return Ok(()) };
        let key = |x: &Item| x.alt.as_ref().map(|a| (a.unit_id, a.factor, a.main_per_alt));
        let changed = match &old.alt {
            Some(_) => old.unit_id != i.unit_id || key(&old) != key(i),
            None => old.unit_id != i.unit_id && self.option("altunit"),
        };
        if changed && self.conn.query_row("SELECT EXISTS(SELECT 1 FROM voucher_item WHERE item_id=?)", [i.id], |r| r.get(0)).map_err(e2s)? {
            return Err("This item is used in vouchers, so its units, Con. Factor and Con. Type cannot change".into());
        }
        Ok(())
    }

    pub fn delete_item(&mut self, id: i64) -> Res<()> {
        let tx = self.conn.transaction().map_err(e2s)?;
        let name: String = tx.query_row("SELECT name FROM item WHERE id=?", [id], |r| r.get(0)).map_err(e2s)?;
        tx.execute("DELETE FROM item WHERE id=?", [id]).map_err(|e| friendly(e, "item"))?;
        audit(&tx, "Delete", "Item", &name)?;
        tx.commit().map_err(e2s)
    }

    pub fn update_item_tax(&mut self, rows: &[(i64, i64, String)]) -> Res<usize> {
        let tx = self.conn.transaction().map_err(e2s)?;
        let mut changed = 0;
        for (id, category, hsn) in rows {
            let (name, old, was): (String, i64, String) = tx
                .query_row("SELECT name,coalesce(tax_category_id,0),hsn FROM item WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .map_err(e2s)?;
            if (old, was.as_str()) == (*category, hsn.as_str()) {
                continue;
            }
            check_hsn(hsn).map_err(|e| format!("{name}: {e}"))?;
            if *category == 0 {
                return Err(format!("{name}: Select the tax category"));
            }
            let c = category_of(&tx, *category, 0)?;
            tx.execute("UPDATE item SET tax_category_id=?2,tax=?3,hsn=?4 WHERE id=?1", params![id, c.0, c.2, hsn]).map_err(e2s)?;
            audit(&tx, "Modify", "Item", &format!("{name} (Tax Category {}, HSN/SAC {hsn})", c.1))?;
            changed += 1;
        }
        tx.commit().map_err(e2s)?;
        Ok(changed)
    }

    pub fn tax_categories(&self) -> Res<Vec<TaxCategory>> {
        let mut s = self.conn.prepare("SELECT id,name,kind,rate FROM tax_category ORDER BY id").map_err(e2s)?;
        let r = s.query_map([], |r| Ok(TaxCategory { id: r.get(0)?, name: r.get(1)?, kind: r.get(2)?, rate: r.get(3)? })).map_err(e2s)?;
        r.collect::<Result<_, _>>().map_err(e2s)
    }

    pub fn save_tax_category(&mut self, x: &TaxCategory) -> Res<i64> {
        let name = need_name(&x.name, "tax category")?;
        match x.kind.as_str() {
            "taxable" if !(1..=10_000).contains(&x.rate) => return Err("Enter a GST rate above 0 and up to 100%".into()),
            "taxable" => {}
            "none" | "exempt" | "nil" if x.rate != 0 => return Err("Only a taxable category can have a GST rate".into()),
            "none" | "exempt" | "nil" => {}
            _ => return Err("Select the tax category type".into()),
        }
        if x.kind != "none" {
            self.keep_a_none(x.id)?;
        }
        let tx = self.conn.transaction().map_err(e2s)?;
        tx.execute(
            "INSERT INTO tax_category(id,name,kind,rate) VALUES(nullif(?1,0),?2,?3,?4) ON CONFLICT(id) DO UPDATE SET name=?2,kind=?3,rate=?4",
            params![x.id, name, x.kind, x.rate],
        ).map_err(|e| friendly(e, "tax category"))?;
        let id = if x.id == 0 { tx.last_insert_rowid() } else { x.id };
        tx.execute("UPDATE item SET tax=?2 WHERE tax_category_id=?1", params![id, x.rate]).map_err(e2s)?;
        audit(&tx, "Save", "Tax Category", &format!("{name} ({}%)", money::pct(x.rate)))?;
        tx.commit().map_err(e2s)?;
        Ok(id)
    }

    fn keep_a_none(&self, leaving: i64) -> Res<()> {
        let last: bool = self
            .conn
            .query_row("SELECT EXISTS(SELECT 1 FROM tax_category WHERE id=? AND kind='none') AND (SELECT count(*) FROM tax_category WHERE kind='none')=1", [leaving], |r| r.get(0))
            .map_err(e2s)?;
        if last {
            return Err("Keep at least one category of type None. New items start with it".into());
        }
        Ok(())
    }

    pub fn simple(&self, k: Simple) -> Res<Vec<(i64, String)>> {
        let mut s = self.conn.prepare(&format!("SELECT id,name FROM {} ORDER BY id", k.table())).map_err(e2s)?;
        let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e2s)?;
        r.collect::<Result<_, _>>().map_err(e2s)
    }

    pub fn save_simple(&mut self, k: Simple, id: i64, name: &str) -> Res<i64> {
        let name = need_name(name, k.title())?;
        let tx = Step::begin(&self.conn)?;
        let id = if id == 0 {
            tx.execute(&format!("INSERT INTO {}(name) VALUES(?)", k.table()), [&name]).map_err(|e| friendly(e, k.title()))?;
            tx.last_insert_rowid()
        } else {
            tx.execute(&format!("UPDATE {} SET name=? WHERE id=?", k.table()), params![name, id]).map_err(|e| friendly(e, k.title()))?;
            id
        };
        audit(&tx, "Save", k.title(), &name)?;
        tx.commit().map_err(e2s)?;
        Ok(id)
    }

    pub fn delete_simple(&mut self, k: Simple, id: i64) -> Res<()> {
        if k == Simple::Godown && self.simple(k)?.first().is_some_and(|g| g.0 == id) {
            return Err("The first material centre holds opening stock, so it cannot be deleted".into());
        }
        let tx = self.conn.transaction().map_err(e2s)?;
        let name: Option<String> = tx.query_row(&format!("SELECT name FROM {} WHERE id=?", k.table()), [id], |r| r.get(0)).optional().map_err(e2s)?;
        tx.execute(&format!("DELETE FROM {} WHERE id=?", k.table()), [id]).map_err(|e| friendly(e, k.title()))?;
        audit(&tx, "Delete", k.title(), &name.unwrap_or_default())?;
        tx.commit().map_err(e2s)
    }

    pub fn option(&self, key: &str) -> bool {
        self.conn.query_row("SELECT value FROM meta WHERE key=?", [format!("opt_{key}")], |r| r.get::<_, String>(0)).is_ok_and(|v| v == "Y")
    }

    pub fn counter(&self, series: i64) -> Option<i64> {
        self.conn.query_row("SELECT value FROM meta WHERE key=?", [format!("pos_{series}")], |r| r.get::<_, String>(0)).ok().and_then(|v| v.parse().ok())
    }

    pub fn set_counter(&mut self, series: i64, party: Option<i64>) -> Res<()> {
        let key = format!("pos_{series}");
        match party {
            Some(p) => self.conn.execute("INSERT INTO meta VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![key, p.to_string()]),
            None => self.conn.execute("DELETE FROM meta WHERE key=?", [key]),
        }.map_err(e2s)?;
        Ok(())
    }

    pub fn asks_transport(&self, series: i64) -> bool {
        !self.conn.query_row("SELECT value FROM meta WHERE key=?", [format!("transport_{series}")], |r| r.get::<_, String>(0)).is_ok_and(|v| v == "N")
    }

    pub fn set_asks_transport(&mut self, series: i64, on: bool) -> Res<()> {
        self.conn.execute("INSERT INTO meta VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![format!("transport_{series}"), if on { "Y" } else { "N" }]).map_err(e2s)?;
        Ok(())
    }

    pub fn transporters(&self) -> Res<Vec<(i64, String, String)>> {
        let mut s = self.conn.prepare("SELECT id,name,gstin FROM transporter ORDER BY name").map_err(e2s)?;
        let r = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e2s)?;
        r.collect::<Result<_, _>>().map_err(e2s)
    }

    pub fn add_transporter(&mut self, name: &str, gstin: &str) -> Res<i64> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter the Transporter Name".into());
        }
        if self.transporters()?.iter().any(|t| t.1.eq_ignore_ascii_case(name)) {
            return Err("A transporter with this name already exists".into());
        }
        self.conn.execute("INSERT INTO transporter(name,gstin) VALUES(?,?)", params![name, gstin.trim()]).map_err(e2s)?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn set_options(&mut self, opts: &[(String, bool)]) -> Res<()> {
        let tx = self.conn.transaction().map_err(e2s)?;
        for (k, v) in opts {
            tx.execute("INSERT INTO meta VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=?2", params![format!("opt_{k}"), if *v { "Y" } else { "N" }]).map_err(e2s)?;
        }
        audit(&tx, "Modify", "Features / Options", "")?;
        tx.commit().map_err(e2s)
    }

    pub fn sundries(&self) -> Res<Vec<Sundry>> {
        let mut s = self.conn.prepare("SELECT id,name,sign,account_id,pct,before_tax FROM bill_sundry ORDER BY name").map_err(e2s)?;
        let r = s.query_map([], |r| Ok(Sundry { id: r.get(0)?, name: r.get(1)?, sign: r.get(2)?, account_id: r.get(3)?, pct: r.get(4)?, before_tax: r.get(5)? })).map_err(e2s)?;
        r.collect::<Result<_, _>>().map_err(e2s)
    }

    pub fn save_sundry(&mut self, x: &Sundry) -> Res<i64> {
        let name = need_name(&x.name, "bill sundry")?;
        if x.account_id == 0 {
            return Err("Select the account to post this bill sundry to".into());
        }
        let used: i64 = self
            .conn
            .query_row("SELECT count(*) FROM sundry s JOIN bill_sundry b ON b.id=s.sundry_id WHERE b.id=? AND (b.sign<>? OR b.account_id<>?)", params![x.id, x.sign, x.account_id], |r| r.get(0))
            .map_err(e2s)?;
        if used > 0 {
            return Err("This bill sundry is used in vouchers, so its type and account cannot change".into());
        }
        let tx = self.conn.transaction().map_err(e2s)?;
        tx.execute(
            "INSERT INTO bill_sundry(id,name,sign,account_id,pct,before_tax) VALUES(nullif(?1,0),?2,?3,?4,?5,?6) ON CONFLICT(id) DO UPDATE SET name=?2,sign=?3,account_id=?4,pct=?5,before_tax=?6",
            params![x.id, name, x.sign, x.account_id, x.pct, x.before_tax],
        ).map_err(|e| friendly(e, "bill sundry"))?;
        let id = if x.id == 0 { tx.last_insert_rowid() } else { x.id };
        audit(&tx, "Save", "Bill Sundry", &name)?;
        tx.commit().map_err(e2s)?;
        Ok(id)
    }

    pub fn boms(&self) -> Res<Vec<Bom>> {
        let mut s = self.conn.prepare("SELECT id,name,item_id,qty FROM bom ORDER BY name").map_err(e2s)?;
        let r = s.query_map([], |r| Ok(Bom { id: r.get(0)?, name: r.get(1)?, item_id: r.get(2)?, qty: r.get(3)?, lines: vec![] })).map_err(e2s)?;
        let mut all: Vec<Bom> = r.collect::<Result<_, _>>().map_err(e2s)?;
        let mut s = self.conn.prepare("SELECT item_id,qty FROM bom_line WHERE bom_id=? ORDER BY line").map_err(e2s)?;
        for b in &mut all {
            b.lines = s.query_map([b.id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(e2s)?.collect::<Result<_, _>>().map_err(e2s)?;
        }
        Ok(all)
    }

    pub fn save_bom(&mut self, b: &Bom) -> Res<i64> {
        let name = need_name(&b.name, "bill of material")?;
        if b.item_id == 0 || b.qty <= 0 {
            return Err("Select the item to produce and its quantity".into());
        }
        if b.lines.is_empty() || b.lines.iter().any(|l| l.0 == 0 || l.1 <= 0) {
            return Err("Every raw material needs an item and a quantity".into());
        }
        if b.lines.iter().any(|l| l.0 == b.item_id) {
            return Err("The item to produce cannot also be a raw material".into());
        }
        let tx = self.conn.transaction().map_err(e2s)?;
        tx.execute("INSERT INTO bom(id,name,item_id,qty) VALUES(nullif(?1,0),?2,?3,?4) ON CONFLICT(id) DO UPDATE SET name=?2,item_id=?3,qty=?4", params![b.id, name, b.item_id, b.qty])
            .map_err(|e| friendly(e, "bill of material"))?;
        let id = if b.id == 0 { tx.last_insert_rowid() } else { b.id };
        tx.execute("DELETE FROM bom_line WHERE bom_id=?", [id]).map_err(e2s)?;
        for (n, l) in b.lines.iter().enumerate() {
            tx.execute("INSERT INTO bom_line VALUES(?,?,?,?)", params![id, n as i64, l.0, l.1]).map_err(e2s)?;
        }
        audit(&tx, "Save", "Bill of Material", &name)?;
        tx.commit().map_err(e2s)?;
        Ok(id)
    }

    pub fn all_series(&self) -> Res<Vec<Series>> {
        let mut s = self.conn.prepare("SELECT s.id,s.vtype,name,prefix,suffix,start,digits,coalesce(kind,0),coalesce(repeat,0),coalesce(blank,0) FROM voucher_series s LEFT JOIN voucher_numbering n ON n.vtype=s.vtype AND n.series_id=s.id ORDER BY s.vtype,name").map_err(e2s)?;
        let rows: Vec<(String, Series)> = s
            .query_map([], |r| Ok((r.get(1)?, Series { id: r.get(0)?, vtype: VType::Sales, name: r.get(2)?, prefix: r.get(3)?, suffix: r.get(4)?, start: r.get(5)?, digits: r.get(6)?, rules: Rules { kind: r.get(7)?, repeat: r.get(8)?, blank: r.get(9)? } })))
            .map_err(e2s)?
            .collect::<Result<_, _>>()
            .map_err(e2s)?;
        rows.into_iter().map(|(code, x)| Ok(Series { vtype: VType::from_code(&code)?, ..x })).collect()
    }

    pub fn series(&self, vtype: VType) -> Res<Vec<Series>> {
        Ok(self.all_series()?.into_iter().filter(|s| s.vtype == vtype).collect())
    }

    pub fn numbering(&self, vtype: VType, series: i64) -> Res<Rules> {
        self.conn
            .query_row("SELECT kind,repeat,blank FROM voucher_numbering WHERE vtype=? AND series_id=?", params![vtype.code(), series], |r| Ok(Rules { kind: r.get(0)?, repeat: r.get(1)?, blank: r.get(2)? }))
            .optional()
            .map_err(e2s)
            .map(Option::unwrap_or_default)
    }

    pub fn save_series(&mut self, x: &Series) -> Res<i64> {
        let keep = |tx: &Transaction, id: i64| {
            tx.execute("DELETE FROM voucher_numbering WHERE series_id=?1 AND (?1>0 OR vtype=?2)", params![id, x.vtype.code()]).map_err(e2s)?;
            tx.execute("INSERT INTO voucher_numbering VALUES(?,?,?,?,?)", params![x.vtype.code(), id, x.rules.kind, x.rules.repeat, x.rules.blank]).map_err(e2s)
        };
        if x.id < 0 {
            let tx = self.conn.transaction().map_err(e2s)?;
            keep(&tx, 0)?;
            audit(&tx, "Save", "Voucher Series", &format!("Main ({})", x.vtype.title()))?;
            tx.commit().map_err(e2s)?;
            return Ok(x.id);
        }
        let name = need_name(&x.name, "voucher series")?;
        if name.eq_ignore_ascii_case("main") {
            return Err("Main is the built-in series, so use another name".into());
        }
        if [&x.prefix, &x.suffix].iter().any(|p| !p.replace("{FY}", "").chars().all(|c| c.is_ascii_alphanumeric() || c == '/' || c == '-')) {
            return Err("A prefix or suffix can have letters, digits, / or - and {FY} for the financial year".into());
        }
        if x.start < 1 {
            return Err("The starting number must be 1 or more".into());
        }
        if !(0..=8).contains(&x.digits) {
            return Err("The number of digits can be 0 to 8".into());
        }
        let sample = x.number(x.start, "2026-27");
        let counted = x.rules.kind != MANUAL;
        if counted && sample.len() > 16 {
            return Err(format!("{sample} has more than 16 characters. Shorten the prefix or suffix"));
        }
        let pattern = |p: &str, s: &str| (p.to_uppercase(), s.to_uppercase());
        let mine = pattern(&x.prefix, &x.suffix);
        if counted && mine == pattern("", "/{FY}") {
            return Err("This gives the same numbers as the Main series. Change the prefix or suffix".into());
        }
        if let Some(o) = self.series(x.vtype)?.iter().find(|o| counted && o.rules.kind != MANUAL && o.id != x.id && !o.name.eq_ignore_ascii_case(&name) && pattern(&o.prefix, &o.suffix) == mine) {
            return Err(format!("The series {} already gives the same numbers. Change the prefix or suffix", o.name));
        }
        let moved: bool = self
            .conn
            .query_row("SELECT EXISTS(SELECT 1 FROM voucher WHERE series_id=? AND vtype<>?)", params![x.id, x.vtype.code()], |r| r.get(0))
            .map_err(e2s)?;
        if moved {
            return Err("This series is used in vouchers, so its voucher type cannot change".into());
        }
        let tx = self.conn.transaction().map_err(e2s)?;
        tx.execute(
            "INSERT INTO voucher_series(id,vtype,name,prefix,suffix,start,digits) VALUES(nullif(?1,0),?2,?3,?4,?5,?6,?7) ON CONFLICT(id) DO UPDATE SET vtype=?2,name=?3,prefix=?4,suffix=?5,start=?6,digits=?7",
            params![x.id, x.vtype.code(), name, x.prefix, x.suffix, x.start, x.digits],
        ).map_err(|e| friendly(e, "voucher series"))?;
        let id = if x.id == 0 { tx.last_insert_rowid() } else { x.id };
        keep(&tx, id)?;
        audit(&tx, "Save", "Voucher Series", &name)?;
        tx.commit().map_err(e2s)?;
        Ok(id)
    }

    pub fn delete_other(&mut self, table: &str, id: i64) -> Res<()> {
        let what = match table {
            "bill_sundry" => "bill sundry",
            "bom" => "bill of material",
            "voucher_series" => "voucher series",
            "tax_category" => "tax category",
            "tds_category" => "TDS Category",
            _ => return Err("This cannot be deleted".into()),
        };
        if table == "tax_category" {
            self.keep_a_none(id)?;
        }
        let tx = self.conn.transaction().map_err(e2s)?;
        let name: String = tx.query_row(&format!("SELECT name FROM {table} WHERE id=?"), [id], |r| r.get(0)).map_err(e2s)?;
        tx.execute(&format!("DELETE FROM {table} WHERE id=?"), [id]).map_err(|e| friendly(e, what))?;
        if table == "voucher_series" {
            tx.execute("DELETE FROM voucher_numbering WHERE series_id=?", [id]).map_err(e2s)?;
        }
        audit(&tx, "Delete", what, &name)?;
        tx.commit().map_err(e2s)
    }

    pub fn rename_group(&mut self, id: i64, name: &str) -> Res<()> {
        let name = need_name(name, "group")?;
        let tx = self.conn.transaction().map_err(e2s)?;
        let n = tx.execute("UPDATE acc_group SET name=? WHERE id=? AND sys IS NULL", params![name, id]).map_err(|e| friendly(e, "group"))?;
        if n == 0 {
            return Err("Built-in groups cannot be changed".into());
        }
        audit(&tx, "Modify", "Account Group", &name)?;
        tx.commit().map_err(e2s)
    }

    pub fn backup(&self, dir: &Path) -> Res<PathBuf> {
        std::fs::create_dir_all(dir).map_err(e2s)?;
        let to = dir.join(self.stamped(""));
        if to.exists() {
            return Err("A backup with this name is already there. Try again".into());
        }
        let part = to.with_extension("db.part");
        if part.exists() {
            return Err("Another backup is being made. Try again".into());
        }
        let made = self.copy_and_check(&part).and_then(|()| std::fs::rename(&part, &to).map_err(e2s));
        if made.is_err() {
            let _ = std::fs::remove_file(&part);
        }
        made.map(|()| to)
    }

    fn copy_and_check(&self, to: &Path) -> Res<()> {
        self.conn.execute("VACUUM INTO ?", [to.to_string_lossy()]).map_err(e2s)?;
        let check = Db::open(to)?;
        let ok: String = check.conn.query_row("PRAGMA integrity_check", [], |r| r.get(0)).map_err(e2s)?;
        if ok != "ok" {
            return Err("The backup did not pass its check. Try again".into());
        }
        Ok(())
    }

    pub fn peek(path: &Path) -> Res<String> {
        let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(e2s)?;
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(e2s)?;
        if !(1..=VERSION).contains(&v) {
            return Err("This file was not made by this version of Bookish".into());
        }
        c.query_row("SELECT value FROM meta WHERE key='name'", [], |r| r.get(0)).map_err(e2s)
    }

    pub fn restore_copy(backup: &Path, dir: &Path) -> Res<PathBuf> {
        let stem = backup.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let name = format!("{stem}_restored_{}", chrono::Local::now().format("%Y%m%d_%H%M%S_%3f"));
        let mut to = dir.join(format!("{name}.db"));
        let mut n = 1;
        while to.exists() {
            n += 1;
            to = dir.join(format!("{name}_{n}.db"));
        }
        let made = Self::copy_and_open(backup, &to);
        if made.is_err() {
            let _ = std::fs::remove_file(&to);
        }
        made.map(|()| to)
    }

    fn copy_and_open(backup: &Path, to: &Path) -> Res<()> {
        let bad = |e: rusqlite::Error| format!("The backup could not be copied: {e}");
        let src = Connection::open_with_flags(backup, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(bad)?;
        src.execute("VACUUM INTO ?", [to.to_string_lossy()]).map_err(bad)?;
        Self::open_as(to, false)?.remember("restored", &chrono::Local::now().format("%d-%m-%Y %H:%M").to_string())
    }
}
