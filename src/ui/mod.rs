mod pdc;
mod users;
pub mod fonts;
pub mod forms;
pub mod icons;
pub mod menu;
pub mod pick;
pub mod series;
pub mod sheet;
pub mod tds;

use crate::alarms::{self, About};
use crate::backup::{self, Plan};
use crate::db::{price_list_option, state_name, BillRef, Db, Level, OldCheque, MANUAL};
use crate::import::{self, Import};
use crate::reports::{self, Filter, Link, Master, Report, Table};
use crate::voucher::{self, Kind, VType};
use crate::{bank, e2s, money, print, Res};
use chrono::{NaiveDate, NaiveDateTime};
use eframe::egui::{self, Color32, Event, FontId, Key, Modifiers, Rect, RichText, Sense, Ui};
use menu::{Act, Node, Op};
use sheet::*;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum View {
    Report(Report),
    List(VType, Op),
    Master(Master, Op),
    Companies,
    Backups,
    Import(import::Kind),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PickFor {
    Source,
    Type,
    Fifo(bool),
    FifoShown(bool),
    FifoAge(bool),
    FifoAgeFor(bool),
    AddVoucher,
    Parties,
    Items,
    AllVouchers,
    SaleVouchers,
    Ageing(Report),
    Batch(Report),
    BatchLevel(Report, i64),
    BatchWhen(Report, i64, i64),
    Serial,
    TdsCat,
    TdsRefs(bool),
    TdsWho(bool, bool),
}

pub struct Tab {
    pub view: View,
    pub filter: Filter,
    pub table: Table,
    pub paths: Vec<PathBuf>,
    pub sel: usize,
    pub moved: bool,
    pub stale: bool,
    pub need: Vec<f32>,
    pub slide: f32,
    pub right: bool,
    pub find: String,
    pub import: Option<Box<Import>>,
}

pub enum Screen {
    Sheet(Box<Sheet>),
    Tab(Box<Tab>),
    Series(Box<series::Picker>),
    Keys,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Do {
    Nothing,
    Pop,
    Commit,
    Party,
    Reprice(bool),
    Go,
    Price,
    Hsn,
    Answered(usize),
    Blank(VType),
    Paste,
    Import,
    Print(i64),
    CancelNote,
    Batches,
    Serials,
    Activate,
    TdsDefaults,
    Untaxed,
    TdsCalc(usize, bool),
    TdsSkip(usize, bool),
    DeleteVoucher(i64),
    DeleteMaster(Master, i64),
    DeleteUser(i64),
    Exit,
    Leave,
    Close(bool),
}

pub enum Held {
    Key(Key),
    Click(Click),
    Back,
}

pub struct Dialog {
    pub title: String,
    pub text: String,
    pub btns: Vec<(&'static str, Do)>,
    pub sel: usize,
}

pub enum Cmd {
    Pop,
    TdsPost(Vec<crate::tds::Ref>, usize, bool),
    TdsRefs(Vec<String>),
    TdsInfo(Vec<(&'static str, String)>),
    Deposit(Option<crate::tds::Deposit>),
    Push(Screen),
    Ask(Dialog),
    Msg(String),
    Note(String),
    Price(i64, i64),
    Due(Option<NaiveDate>, String, Option<NaiveDate>, Vec<(i64, i64)>),
    Openings(Vec<BillRef>),
    Bills(i64, Vec<(i64, i64)>, Vec<BillRef>),
    Picked(PickFor, i64, String),
    Find(String),
    Clear(bank::Key, Option<NaiveDate>, bool),
    Cheques(i64, Vec<OldCheque>),
    Levels(bool, Vec<Level>),
    Critical(String, String),
    Cancel(String),
    Transport(Option<crate::voucher::Transport>),
    Transporter(i64, String),
    Batches(Vec<crate::batch::Batch>),
    QuitBatch,
    FeatureSettings(Vec<(&'static str, String)>),
    Numbering,
    Serials(Vec<String>),
    QuitSerial,
    SerialNumbering,
    Generate(String, usize),
    Replace(Box<Sheet>),
    Save,
    Act(Act),
    OpenCompany(PathBuf),
}

pub struct App {
    pub dir: PathBuf,
    pub db: Option<Db>,
    pub user: Option<crate::users::User>,
    locked: Option<Db>,
    pub stack: Vec<Screen>,
    pub dlg: Option<Dialog>,
    held: Option<Held>,
    pub msg: String,
    pub today: NaiveDate,
    pub vdate: NaiveDate,
    pub quiet: bool,
    pub picked: Option<PathBuf>,
    pub last_file: PathBuf,
    menu_open: bool,
    menu_kept: bool,
    section: usize,
    nodes: Vec<Vec<Node>>,
    expanded: BTreeSet<(usize, usize)>,
    cur: usize,
    menu_moved: bool,
    peek: bool,
    bar: Rect,
    drop: Rect,
    last: HashMap<&'static str, Sheet>,
    clip: Option<Sheet>,
    exit: bool,
    next: Option<PathBuf>,
    wrong: String,
    good: String,
    toast: (String, f64),
    answered: Option<(f64, egui::Pos2)>,
}

const BAR: Color32 = Color32::from_rgb(18, 63, 61);
const SOFT: Color32 = Color32::from_rgb(112, 152, 148);
const MENU_W: f32 = 300.0;
const HEAD: f32 = 36.0;
const TABLE_WIDE: f32 = 880.0;
const GUTTER: f32 = 20.0;
const VOUCHER_WIDE: f32 = 1106.0;
const TAB_ROW: f32 = 25.0;
const CARD_LINE: Color32 = Color32::from_rgb(228, 228, 231);
const CARD_INK: Color32 = Color32::from_rgb(9, 9, 11);
const CARD_MUTED: Color32 = Color32::from_rgb(100, 100, 110);
const PALE: Color32 = Color32::from_rgb(230, 237, 238);
const SCREEN_FILE: &str = "Screen Settings.txt";
const WRONG: Color32 = Color32::from_rgb(170, 30, 20);
const TITLE: Color32 = Color32::from_rgb(15, 118, 110);
const PLANNED: Color32 = Color32::from_rgb(150, 152, 158);

fn tint(s: &Screen) -> Color32 {
    let c = Color32::from_rgb;
    match s {
        Screen::Series(_) => series::PAGE,
        Screen::Sheet(s) if s.what == What::Counter => series::PAGE,
        Screen::Sheet(s) => match s.what {
            What::Voucher(v) => match v.kind() {
                _ if v.has_party() && v.is_sale() => c(228, 238, 250),
                _ if v.has_party() => c(252, 240, 226),
                Kind::Accounting if forms::single_entry(v) => c(232, 245, 232),
                Kind::Accounting => c(241, 235, 249),
                _ => c(245, 243, 225),
            },
            _ => c(244, 245, 248),
        },
        _ => c(248, 248, 250),
    }
}

fn ask(title: &str, text: impl Into<String>, yes: Do, default_yes: bool) -> Dialog {
    Dialog { title: title.into(), text: text.into(), btns: vec![("Yes", yes), ("No", Do::Nothing)], sel: usize::from(!default_yes) }
}

fn tds_box(text: String, row: usize, enter: bool, crossed: bool) -> Dialog {
    Dialog { title: "TDS Calculation !".into(), text, btns: vec![("Yes", Do::TdsCalc(row, enter)), ("No", Do::TdsSkip(row, enter))], sel: usize::from(!crossed) }
}

fn alarm_box(text: &str, block: bool, yes: Do, no: Do) -> Dialog {
    if block {
        return Dialog { title: "Not allowed".into(), text: format!("{text}\nYou cannot continue with this."), btns: vec![("OK", no)], sel: 0 };
    }
    let mut d = ask("Warning", format!("{text}\nDo you want to continue ?"), yes, false);
    d.btns[1].1 = no;
    d
}

fn safe_name(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    t.trim().chars().take(60).collect()
}

impl App {
    pub fn new(dir: PathBuf, today: NaiveDate) -> Res<App> {
        std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot use {}: {e}", dir.display()))?;
        let nodes = menu::SECTIONS.iter().map(|s| menu::parse(s.1)).collect::<Res<Vec<_>>>()?;
        let kept = std::fs::read_to_string(dir.join(SCREEN_FILE)).map_or(true, |t| !t.contains("Menu=N"));
        let mut a = App {
            dir, db: None, user: None, locked: None, stack: vec![], dlg: None, held: None, msg: String::new(), good: String::new(), toast: Default::default(), today, vdate: today, quiet: false, picked: None, last_file: PathBuf::new(), menu_open: kept, menu_kept: kept, section: 1, nodes,
            expanded: BTreeSet::new(), cur: 0, menu_moved: false, peek: false, bar: Rect::NOTHING, drop: Rect::NOTHING, last: HashMap::new(), clip: None, exit: false, next: None, wrong: String::new(), answered: None,
        };
        a.run(vec![Cmd::Act(Act::Companies)]);
        Ok(a)
    }

    fn db(&self) -> Res<&Db> {
        self.db.as_ref().ok_or("No company is selected\nOpen or create a company first.".into())
    }

    fn period(&self) -> (NaiveDate, NaiveDate) {
        let books = self.db.as_ref().and_then(|d| d.company().ok()).map_or(self.today, |c| c.books_from);
        let from = money::fy_start(self.vdate).max(books);
        (from, self.vdate.max(self.today.min(money::fy_end(self.vdate))).max(from))
    }

    fn load_tab(&self, view: View, filter: Filter) -> Res<Tab> {
        let mut paths = vec![];
        let table = match view {
            View::Report(r) => reports::run(self.db()?, r, &filter)?,
            View::List(v, op) => {
                let db = self.db()?;
                let mut t = reports::voucher_list(db, &filter, Some(v))?;
                if op == Op::Modify {
                    pdc::add_waiting(db, &mut t, v, &filter)?;
                }
                t
            }
            View::Master(k, _) => self.master_list(k)?,
            View::Import(_) => return Err("Press F2 to check the file first".into()),
            View::Companies => {
                let mut t = Table::new("Select Company", &[("Company", false), ("State", false), ("GSTIN", false), ("File", false), ("Restored On", false)]);
                let mut files: Vec<PathBuf> = std::fs::read_dir(&self.dir).map_err(e2s)?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "db")).collect();
                files.sort();
                for p in files {
                    let file = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                    match Db::open(&p).and_then(|d| Ok((d.company()?, d.setting("restored")))) {
                        Ok((c, restored)) => t.add(Link::None, vec![c.name, state_name(&c.state).into(), c.gstin, file, restored]),
                        Err(e) => t.add(Link::None, vec![format!("(cannot be opened: {e})"), String::new(), String::new(), file, String::new()]),
                    }
                    paths.push(p);
                }
                t
            }
            View::Backups => {
                self.may("backup")?;
                let mut t = Table::new("Restore Backup", &[("Company", false), ("Backup Date and Time", false), ("Note", false), ("File", false), ("Folder", false)]);
                for (when, p) in self.backups() {
                    let file = p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
                    let note = if file.contains("_before_upgrade_") { "before upgrade" } else { "" };
                    let name = Db::peek(&p).unwrap_or_else(|_| "(cannot be read)".into());
                    t.add(Link::None, vec![name, when.format("%d-%m-%Y %H:%M").to_string(), note.into(), file, p.parent().map(|d| d.display().to_string()).unwrap_or_default()]);
                    paths.push(p);
                }
                t
            }
        };
        let sel = 0;
        Ok(Tab { view, filter, table, paths, sel, moved: true, stale: false, need: vec![], slide: 0.0, right: false, find: String::new(), import: None })
    }

    fn backups(&self) -> Vec<(NaiveDateTime, PathBuf)> {
        let mut all: Vec<(NaiveDateTime, PathBuf)> = backup::files(&self.dir).into_iter().map(|p| {
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let mut part = stem.rsplit('_').skip(1);
            let (time, date) = (part.next().unwrap_or(""), part.next().unwrap_or(""));
            let when = NaiveDateTime::parse_from_str(&format!("{date} {time}"), "%Y%m%d %H%M%S").unwrap_or_else(|_| {
                std::fs::metadata(&p).and_then(|m| m.modified()).map(|t| chrono::DateTime::<chrono::Local>::from(t).naive_local()).unwrap_or_default()
            });
            (when, p)
        }).collect();
        all.sort_by(|a, b| b.cmp(a));
        all
    }

    fn master_list(&self, k: Master) -> Res<Table> {
        let db = self.db()?;
        let title = format!("List of {} Masters", forms::master_title(k));
        let groups: HashMap<i64, String> = db.groups()?.into_iter().map(|g| (g.id, g.name)).collect();
        let link = |id| Link::Master(k, id);
        let items = db.items()?;
        let item = |id: i64| items.iter().find(|i| i.id == id).map_or(String::new(), |i| i.name.clone());
        Ok(match k {
            Master::Account => {
                let mut t = Table::new(&title, &[("Name", false), ("Group", false), ("GSTIN", false), ("Mobile", false), ("Op. Balance", true)]);
                for a in db.accounts()? {
                    t.add(link(a.id), vec![a.name, groups.get(&a.group_id).cloned().unwrap_or_default(), a.gstin, a.mobile, money::drcr(a.opening)]);
                }
                t
            }
            Master::AccountGroup => {
                let mut t = Table::new(&title, &[("Name", false), ("Under", false)]);
                for g in db.groups()? {
                    t.add(link(g.id), vec![g.name, g.parent.and_then(|p| groups.get(&p).cloned()).unwrap_or("(Primary)".into())]);
                }
                t
            }
            Master::Item => {
                let ig: HashMap<i64, String> = db.simple(crate::db::Simple::ItemGroup)?.into_iter().collect();
                let mut t = Table::new(&title, &[("Name", false), ("Group", false), ("HSN/SAC", false), ("GST %", true), ("Sales Price", true), ("Op. Stock", true)]);
                for i in &items {
                    t.add(link(i.id), vec![i.name.clone(), ig.get(&i.group_id).cloned().unwrap_or_default(), i.hsn.clone(), money::pct(i.tax), money::money(i.sale_price), money::qty(i.opening_qty)]);
                }
                t
            }
            Master::Sundry => {
                let acc = db.accounts()?;
                let mut t = Table::new(&title, &[("Name", false), ("Type", false), ("Account", false)]);
                for s in db.sundries()? {
                    t.add(link(s.id), vec![s.name, if s.sign > 0 { "Additive" } else { "Subtractive" }.into(), acc.iter().find(|a| a.id == s.account_id).map_or(String::new(), |a| a.name.clone())]);
                }
                t
            }
            Master::Bom => {
                let mut t = Table::new(&title, &[("Name", false), ("Item to Produce", false), ("Quantity", true), ("Raw Materials", false)]);
                for b in db.boms()? {
                    t.add(link(b.id), vec![b.name, item(b.item_id), money::qty(b.qty), b.lines.iter().map(|l| format!("{} {}", item(l.0), money::qty(l.1))).collect::<Vec<_>>().join(", ")]);
                }
                t
            }
            Master::Series => {
                let mut t = Table::new(&title, &[("Name", false), ("Voucher Type", false), ("Prefix", false), ("Suffix", false), ("Starting No.", true), ("Digits", true), ("Numbering", false)]);
                let all = db.all_series()?;
                for (n, v) in VType::ALL.iter().enumerate() {
                    for s in std::iter::once(forms::main_series(db, -(n as i64) - 1)?).chain(all.iter().filter(|s| s.vtype == *v).cloned()) {
                        let kind = if s.rules.kind == MANUAL { "Manual" } else { "Automatic" };
                        t.add(link(s.id), vec![s.name, v.title().into(), s.prefix, s.suffix, s.start.to_string(), s.digits.to_string(), kind.into()]);
                    }
                }
                t
            }
            Master::TaxCategory => {
                let mut t = Table::new(&title, &[("Name", false), ("Type", false), ("GST %", true)]);
                for c in db.tax_categories()? {
                    t.add(link(c.id), vec![c.name, forms::tax_kind(&c.kind).1.into(), money::pct(c.rate)]);
                }
                t
            }
            Master::TdsCategory => {
                let mut t = Table::new(&title, &[("Name", false), ("Section", false), ("Section Code", false), ("W.e.f", false)]);
                for c in crate::tds::categories(db)? {
                    let wef = if c.wef.is_empty() { String::new() } else { money::show_date(money::from_iso(&c.wef)) };
                    t.add(link(c.id), vec![c.name, c.section, c.code, wef]);
                }
                t
            }
            Master::Simple(s) => {
                let mut t = Table::new(&title, &[("Name", false)]);
                for (id, n) in db.simple(s)? {
                    t.add(link(id), vec![n]);
                }
                t
            }
        })
    }

    fn profit_sheet(&self, r: Report, group: bool) -> Res<Sheet> {
        let mut s = self.report_sheet(r)?;
        if group {
            forms::add_group(self.db()?, &mut s, r)?;
        }
        Ok(s)
    }

    fn report_sheet(&self, r: Report) -> Res<Sheet> {
        self.db()?;
        let (from, to) = self.period();
        let to = if r == Report::AuditLog { to.max(self.today) } else { to };
        let mut head = vec![];
        if r == Report::CashBook {
            head.push(Fld::new("account", "Account Name", K::Pick(Src::CashBank)));
        } else if r.needs_account() && !r.bank() {
            head.push(Fld::new("account", "Select Account", K::Pick(Src::Account)));
        }
        if r.needs_item() {
            head.push(Fld::new("item", "Select Item", K::Pick(Src::Item)));
        }
        if r.numbering() {
            head = forms::numbers_fields(self.db()?, r)?;
        }
        if !r.point() && !r.bank() {
            head.push(Fld::new("from", "Starting Date", K::Date).val(money::show_date(from)));
        }
        if r.bank() {
            head = forms::bank_fields(self.db()?, r, from, to);
        } else {
            head.push(Fld::new("to", if r.point() { "Report Date" } else { "Ending Date" }, K::Date).val(money::show_date(to)));
        }
        if r.uses_stock() {
            let last = if self.db()?.setting("bs_stock") == "N" { "N" } else { "Y" };
            head.push(Fld::new("stock", "Update Balance Sheet Stock ?", K::YesNo).val(last));
        }
        if r == Report::StockStatus && self.db()?.option("altunit") {
            head.extend(forms::units_fields());
        }
        if r == Report::PriceList {
            head = forms::price_list_fields(self.db()?, self.today);
        }
        if r.profit() {
            head = forms::profit_fields(self.db()?, r, from, to, self.vdate)?;
        }
        if let Some(form) = crate::analysis::form(r) {
            head = forms::analysis_fields(self.db()?, form, from, to)?;
        }
        if r.ageing() {
            head = forms::ageing_fields(self.db()?, r, from, to)?;
        }
        for (n, f) in head.iter_mut().filter(|f| f.key != "to" || !f.off).filter(|f| !f.off || matches!(f.key, "compound" | "cat")).enumerate() {
            f.at = (14.0, 8.0 + n as f32 * 26.0, 340.0, 300.0);
        }
        let mut s = Sheet::new(What::Report(View::Report(r)), r.title(), head, vec![]);
        if r.bank() {
            if let [b] = options(self.db.as_ref(), &Src::Bank)?.as_slice() {
                s.set("account", b.0, b.1.clone());
                if r == Report::BankUncleared {
                    forms::from_oldest(self.db()?, &mut s)?;
                }
            }
        }
        Ok(s)
    }

    fn fifo_sheet(&self, r: Report, one: bool) -> Res<Sheet> {
        let head = forms::fifo_fields(crate::fifo::latest_date(self.db()?)?, one);
        Ok(Sheet::new(What::Report(View::Report(r)), r.title(), head, vec![]))
    }

    fn batch_report(&self, r: Report, who: i64, detail: i64, range: bool) -> Res<Sheet> {
        let (from, to) = self.period();
        let head = forms::batch_fields(self.db()?, r, who, detail, range, from, to)?;
        Ok(Sheet::new(What::Report(View::Report(r)), r.title(), head, vec![]))
    }

    fn serial_report(&self, r: Report, who: i64) -> Res<Sheet> {
        let head = forms::serial_fields(self.db()?, r, who, self.period().1)?;
        Ok(Sheet::new(What::Report(View::Report(r)), r.title(), head, vec![]))
    }

    fn after_batches(&self, s: &Sheet) -> Res<Option<Sheet>> {
        let (Pos::Cell(0, r, _), Some(db)) = (s.pos, self.db.as_ref()) else { return Ok(None) };
        if forms::needs_serials(db, s)?.is_some() {
            return Ok(Some(forms::serial_sheet(db, s)?));
        }
        let l = &s.grids[0].rows[r];
        Ok(Some(forms::price_sheet(&l.c[0].t, l.rate, l.disc)))
    }

    fn act(&mut self, a: Act) -> Res<Vec<Cmd>> {
        let right = match a {
            Act::Voucher(_, Op::Add) => Some("add"),
            Act::Voucher(_, Op::Modify) => Some("modify"),
            Act::Master(_, Op::Add | Op::Modify) | Act::Import(_) => Some("masters"),
            Act::Voucher(..) | Act::Master(..) | Act::Report(_) => Some("reports"),
            Act::Company => Some("company"),
            Act::Options | Act::InvoiceSetup | Act::SlipSetup | Act::Alarms | Act::Counter | Act::BulkTax => Some("config"),
            Act::Backup | Act::BackupSetup => Some("backup"),
            Act::UserAdd | Act::UserModify | Act::UserList => Some("users"),
            Act::Pdc => Some("modify"),
            Act::Fifo(_) | Act::FifoAge(_) => Some("reports"),
            Act::Companies | Act::Keys | Act::Planned => None,
        };
        if let Some(r) = right {
            self.may(r)?;
        }
        let sheet = |s: Sheet| Ok(vec![Cmd::Push(Screen::Sheet(Box::new(s)))]);
        let (from, to) = self.period();
        let base = Filter { from, to, account: 0, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), profit: Default::default(), numbers: Default::default(), analysis: Default::default() };
        let tab = |t: Tab| Ok(vec![Cmd::Push(Screen::Tab(Box::new(t)))]);
        match a {
            Act::Master(k, Op::Add) => sheet(forms::master_sheet(self.db()?, k, 0)?),
            Act::Master(k, o) => tab(self.load_tab(View::Master(k, o), base)?),
            Act::Voucher(v, Op::Add) => {
                let mut s = forms::voucher_sheet(self.db()?, v, self.vdate)?;
                if let Some(l) = self.last.get(v.code()) {
                    s.set("stype", l.pick_id("stype"), l.text("stype"));
                    if self.db()?.series(v)?.iter().any(|x| x.id == l.pick_id("series")) {
                        s.set("series", l.pick_id("series"), l.text("series"));
                    }
                    forms::recalc(self.db()?, &mut s)?;
                }
                if v == VType::Sales {
                    forms::counter_start(self.db()?, &mut s, self.today)?;
                }
                sheet(s)
            }
            Act::Voucher(v, o) => tab(self.load_tab(View::List(v, o), base)?),
            Act::Report(Report::ProfitParties) => {
                self.db()?;
                sheet(pick_list(PickFor::Parties, "Profit Calculation report to be generated for", &["One Account", "Group of Accounts", "All Accounts"]))
            }
            Act::Report(Report::ProfitItems) => {
                self.db()?;
                sheet(pick_list(PickFor::Items, "Item-wise Profitability to be shown for", &["All Vouchers", "Only Sale Vouchers"]))
            }
            Act::Report(r) if r.ageing() => {
                self.db()?;
                sheet(pick_list(PickFor::Ageing(r), "Ageing Analysis for", &["One Account", "Group of Accounts", "All Accounts"]))
            }
            Act::Report(r) if r.batch() => {
                self.db()?;
                let title = if r == Report::BatchStock { "Batch-wise Stock for" } else { "Expiring Batches for" };
                sheet(pick_list(PickFor::Batch(r), title, &["One Item", "Group of Items", "All Items"]))
            }
            Act::Report(Report::SerialStock) => {
                self.db()?;
                sheet(pick_list(PickFor::Serial, "Report to be shown for", &["One Item", "Group of Items", "All Items"]))
            }
            Act::Report(Report::TdsDeductions) => {
                self.db()?;
                sheet(pick_list(PickFor::TdsCat, "TDS Categories to be shown", &["All TDS Category", "Selected Category"]))
            }
            Act::Report(Report::SerialHistory) => sheet(self.serial_report(Report::SerialHistory, 0)?),
            Act::Report(r) => sheet(self.report_sheet(r)?),
            Act::Company => sheet(forms::company_sheet(Some(&self.db()?.company()?), self.today)),
            Act::Companies => tab(self.load_tab(View::Companies, base)?),
            Act::Options => sheet(forms::options_sheet(self.db()?)),
            Act::BulkTax => sheet(forms::bulk_tax_sheet(self.db()?)?),
            Act::InvoiceSetup => sheet(forms::invoice_setup_sheet(self.db()?)),
            Act::SlipSetup => sheet(forms::slip_setup_sheet(self.db()?)),
            Act::BackupSetup => sheet(forms::backup_sheet(&Plan::load(&self.dir))),
            Act::Import(refs) => {
                self.db()?;
                sheet(forms::import_sheet(refs))
            }
            Act::Keys => Ok(vec![Cmd::Push(Screen::Keys)]),
            Act::Backup => {
                let m = Plan::load(&self.dir).make(self.db()?, &self.dir, backup::today())?;
                Ok(vec![Cmd::Note(format!("Backup saved and checked: {}{}", m.path.display(), m.problem.map_or(String::new(), |p| format!(". {p}"))))])
            }
            Act::Alarms => sheet(forms::alarms_sheet(self.db()?)),
            Act::Pdc => sheet(pdc::ask_sheet(self.db()?)?),
            Act::FifoAge(recv) => {
                self.db()?;
                sheet(pick_list(PickFor::FifoAge(recv), "Report to be shown", &["Party Wise", "Party Group Wise"]))
            }
            Act::Fifo(recv) => {
                self.db()?;
                sheet(pick_list(PickFor::Fifo(recv), "Generate Report for", &["All Parties", "One Party"]))
            }
            Act::Counter => Ok(vec![Cmd::Push(Screen::Series(Box::new(self.series_picker()?)))]),
            Act::UserAdd if self.db()?.users()?.is_empty() => Ok(vec![Cmd::Ask(Dialog { title: "Can't Add User !!".into(), text: "You are not allowed to Add User as 'User Authentication' has been disabled.".into(), btns: vec![("OK", Do::Nothing)], sel: 0 })]),
            Act::UserAdd => sheet(users::user_sheet(None)),
            Act::UserModify if self.db()?.users()?.is_empty() => sheet(users::auth_sheet(self.db()?)?),
            Act::UserModify => sheet(users::pick_sheet()),
            Act::UserList => {
                let list: Vec<String> = self.db()?.users()?.into_iter().map(|u| if u.superuser { format!("{} (Super User)", u.name) } else { u.name }).collect();
                let text = if list.is_empty() { "User Authentication is disabled, so there are no users.".into() } else { list.join("\n") };
                Ok(vec![Cmd::Ask(Dialog { title: "List of Users".into(), text, btns: vec![("OK", Do::Nothing)], sel: 0 })])
            }
            Act::Planned => Ok(vec![Cmd::Msg("This screen is not built yet. See CHECKLIST.md for what works today".into())]),
        }
    }

    pub fn run(&mut self, cmds: Vec<Cmd>) {
        for c in cmds {
            if let Err(e) = self.one(c) {
                self.msg = e;
            }
        }
        self.freshen();
        self.questions();
    }

    fn questions(&mut self) {
        if self.dlg.is_some() {
            return;
        }
        for s in &mut self.stack {
            if let Screen::Sheet(s) = s {
                if std::mem::take(&mut s.reprice) {
                    self.dlg = Some(ask("Price List", "Update prices of all items according to the new price category ?", Do::Reprice(true), true));
                    if let Some(d) = &mut self.dlg {
                        d.btns[1].1 = Do::Reprice(false);
                    }
                    return;
                }
                if let Some(a) = s.alarm.take() {
                    if a.about == About::Number {
                        self.dlg = Some(if a.block { Dialog { title: "Not allowed".into(), text: a.text, btns: vec![("OK", Do::Nothing)], sel: 0 } } else { ask("Warning", format!("{} Do you want to Continue ?", a.text), Do::Go, false) });
                        return;
                    }
                    let back = match a.about {
                        About::Party => {
                            self.held = None;
                            Do::Party
                        }
                        About::Price => Do::Price,
                        About::Stock | About::Number => Do::Nothing,
                    };
                    self.dlg = Some(alarm_box(&a.text, a.block, Do::Go, back));
                    return;
                }
                if !s.warn.is_empty() {
                    self.dlg = Some(ask("Warning", format!("{}\nDo you want to continue ?", std::mem::take(&mut s.warn)), Do::Nothing, false));
                    if let Some(d) = &mut self.dlg {
                        d.btns[1].1 = Do::Party;
                    }
                }
            }
        }
    }

    fn top_sheet(&mut self) -> Option<&mut Sheet> {
        match self.stack.last_mut() {
            Some(Screen::Sheet(s)) => Some(s),
            _ => None,
        }
    }

    fn with_top(&mut self, f: impl FnOnce(&Db, &mut Sheet) -> Res<()>) -> Res<()> {
        let (Some(Screen::Sheet(s)), Some(db)) = (self.stack.last_mut(), self.db.as_ref()) else { return Ok(()) };
        f(db, s)
    }

    fn one(&mut self, c: Cmd) -> Res<()> {
        match c {
            Cmd::Pop => {
                self.stack.pop();
                if self.stack.is_empty() {
                    self.menu_open = self.menu_kept;
                }
            }
            Cmd::Push(s) => {
                self.menu_open = false;
                self.stack.push(s);
            }
            Cmd::Ask(d) => self.dlg = Some(d),
            Cmd::Msg(m) => self.msg = m,
            Cmd::Note(m) => {
                self.good.clone_from(&m);
                self.msg = m;
            }
            Cmd::Act(a) => {
                let v = self.act(a)?;
                self.run(v);
            }
            Cmd::Price(rate, disc) => {
                self.stack.pop();
                self.with_top(|db, s| {
                    if let Pos::Cell(g, r, _) = s.pos {
                        let l = &mut s.grids[g].rows[r];
                        (l.rate, l.disc) = (rate, disc);
                        s.dirty = true;
                    }
                    forms::recalc(db, s)?;
                    s.alarm = forms::cell_alarm(db, s, false)?;
                    if s.alarm.is_none() {
                        s.forward();
                        forms::recalc(db, s)?;
                    }
                    Ok(())
                })?;
                self.held = Some(Held::Key(Key::Enter));
            }
            Cmd::Batches(list) => {
                self.stack.pop();
                self.with_top(|db, s| {
                    if let Pos::Cell(0, r, _) = s.pos {
                        s.grids[0].rows[r].batches = list;
                        s.dirty = true;
                        forms::recalc(db, s)?;
                    }
                    Ok(())
                })?;
                if let Some(Screen::Sheet(s)) = self.stack.last() {
                    if let Some(next) = self.after_batches(s)? {
                        return self.one(Cmd::Push(Screen::Sheet(Box::new(next))));
                    }
                }
            }
            Cmd::Serials(list) => {
                self.stack.pop();
                let mut price = None;
                self.with_top(|db, s| {
                    if let Pos::Cell(0, r, _) = s.pos {
                        s.grids[0].rows[r].serials = list;
                        s.dirty = true;
                        forms::recalc(db, s)?;
                        let l = &s.grids[0].rows[r];
                        price = Some(forms::price_sheet(&l.c[0].t, l.rate, l.disc));
                    }
                    Ok(())
                })?;
                if let Some(p) = price {
                    return self.one(Cmd::Push(Screen::Sheet(Box::new(p))));
                }
            }
            Cmd::QuitSerial => {
                self.stack.pop();
                self.with_top(forms::recalc)?;
            }
            Cmd::SerialNumbering => {
                self.stack.pop();
                if let Some(s) = self.top_sheet() {
                    s.serial_seen = true;
                }
                return self.one(Cmd::Save);
            }
            Cmd::Generate(start, count) => {
                let Some(Screen::Sheet(parent)) = self.stack.iter_mut().rev().nth(1) else { return Ok(()) };
                forms::serial_generate(parent, &start, count)?;
                self.stack.pop();
            }
            Cmd::QuitBatch => {
                self.stack.pop();
                self.with_top(|db, s| {
                    if let Pos::Cell(g, r, _) = s.pos {
                        s.pos = Pos::Cell(g, r, 1);
                    }
                    forms::recalc(db, s)
                })?;
            }
            Cmd::FeatureSettings(v) => {
                self.stack.pop();
                let mut done = false;
                if let Some(s) = self.top_sheet() {
                    for (key, value) in v {
                        if let Some(x) = s.settings.iter_mut().find(|x| x.0 == key && x.1 != value) {
                            x.1 = value;
                            s.dirty = true;
                        }
                    }
                    done = !s.forward();
                }
                if done {
                    return self.one(Cmd::Save);
                }
            }
            Cmd::Numbering => {
                self.stack.pop();
                if let Some(s) = self.top_sheet() {
                    s.batch_seen = true;
                }
                return self.one(Cmd::Save);
            }
            Cmd::Due(due, no, rdate, bills) => {
                self.stack.pop();
                if let Some(s) = self.top_sheet() {
                    (s.due, s.ref_no, s.ref_date, s.due_seen) = (due, no, rdate, true);
                    s.adj.clear();
                    if let Some(key) = forms::invoice_key(s) {
                        s.adj.insert(key, bills);
                    }
                }
                return self.one(Cmd::Save);
            }
            Cmd::TdsPost(refs, row, enter) => {
                self.stack.pop();
                self.with_top(|db, s| {
                    tds::post(db, s, refs, row)?;
                    forms::recalc(db, s)
                })?;
                if enter {
                    let cmds = self.sheet_key(Key::Enter);
                    self.run(cmds);
                }
            }
            Cmd::TdsRefs(list) => {
                self.stack.pop();
                if let Some(s) = self.top_sheet() {
                    for (r, no) in s.tds.iter_mut().zip(list) {
                        r.ref_no = no;
                    }
                    s.tds_seen = true;
                }
                return self.one(Cmd::Save);
            }
            Cmd::Deposit(found) => {
                self.stack.pop();
                if let Some(s) = self.top_sheet() {
                    (s.deposit, s.tds_seen) = (found, true);
                }
                return self.one(Cmd::Save);
            }
            Cmd::TdsInfo(set) => {
                self.stack.pop();
                if let Some(s) = self.top_sheet() {
                    (s.tds_info, s.tds_seen) = (set, true);
                }
                return self.one(Cmd::Save);
            }
            Cmd::Openings(v) => {
                self.stack.pop();
                if let Some(s) = self.top_sheet() {
                    (s.openings, s.dirty) = (v, true);
                    s.forward();
                }
            }
            Cmd::Bills(key, v, made) => {
                self.stack.pop();
                self.with_top(|db, s| {
                    s.adj.insert(key, v);
                    s.refs.insert(key, made);
                    s.forward();
                    forms::recalc(db, s)
                })?;
            }
            Cmd::Picked(what, id, _) => {
                if id == 0 {
                    return Err("Choose one from the list first".into());
                }
                let asked = match (what, id) {
                    (PickFor::Fifo(recv), 1) => Some(pick_list(PickFor::FifoShown(recv), "Report to be shown", &["Bill-Wise", "Summary Only"])),
                    (PickFor::Fifo(recv), _) => Some(self.fifo_sheet(if recv { Report::FifoReceivable } else { Report::FifoPayable }, true)?),
                    (PickFor::FifoShown(true), n) => Some(self.fifo_sheet(if n == 1 { Report::FifoReceivable } else { Report::FifoReceivableSummary }, false)?),
                    (PickFor::FifoShown(false), n) => Some(self.fifo_sheet(if n == 1 { Report::FifoPayable } else { Report::FifoPayableSummary }, false)?),
                    (PickFor::FifoAge(recv), 1) => Some(pick_list(PickFor::FifoAgeFor(recv), "Generate Report for", &["All Parties", "One Party"])),
                    (PickFor::FifoAge(recv), _) => {
                        let r = if recv { Report::FifoAgeReceivableGroups } else { Report::FifoAgePayableGroups };
                        let head = forms::fifo_group_fields(crate::fifo::latest_date(self.db()?)?);
                        Some(Sheet::new(What::Report(View::Report(r)), r.title(), head, vec![]))
                    }
                    (PickFor::FifoAgeFor(recv), n) => Some(self.fifo_sheet(if recv { Report::FifoAgeReceivable } else { Report::FifoAgePayable }, n == 2)?),
                    _ => None,
                };
                if let Some(s) = asked {
                    return self.one(Cmd::Push(Screen::Sheet(Box::new(s))));
                }
                self.stack.pop();
                let next = match (what, id) {
                    (PickFor::Batch(r), n) => Some(pick_list(PickFor::BatchLevel(r, n), "Level of details to be shown", &["Entry-wise Details", "Summary only"])),
                    (PickFor::BatchLevel(Report::BatchExpiring, who), n) => Some(pick_list(PickFor::BatchWhen(Report::BatchExpiring, who, n), "Expiring Batches to be shown", &["Till Date", "Date-Range"])),
                    (PickFor::BatchLevel(r, who), n) => Some(self.batch_report(r, who, n, false)?),
                    (PickFor::BatchWhen(r, who, detail), n) => Some(self.batch_report(r, who, detail, n == 2)?),
                    (PickFor::TdsCat, n) => Some(pick_list(PickFor::TdsRefs(n == 2), "References to be shown", &["All References", "Pending References"])),
                    (PickFor::TdsRefs(selected), n) => Some(pick_list(PickFor::TdsWho(selected, n == 2), "Deductees to be shown", &["All Deductee", "One Deductee"])),
                    (PickFor::TdsWho(selected, pending), n) => {
                        let (from, to) = self.period();
                        let head = tds::report_fields(pending, selected, n == 2, from, to);
                        Some(Sheet::new(What::Report(View::Report(Report::TdsDeductions)), Report::TdsDeductions.title(), head, vec![]))
                    }
                    (PickFor::Serial, n) => Some(self.serial_report(Report::SerialStock, n)?),
                    (PickFor::Ageing(r), n) => {
                        let mut s = self.report_sheet(r)?;
                        forms::add_who(self.db()?, &mut s, r, n)?;
                        Some(s)
                    }
                    (PickFor::Parties, 1) => Some(self.report_sheet(Report::ProfitParty)?),
                    (PickFor::Parties, n) => Some(self.profit_sheet(Report::ProfitParties, n == 2)?),
                    (PickFor::Items, 1) => Some(pick_list(PickFor::AllVouchers, "Item-wise Gross Profit to be shown for", &["All Items", "Group of Items"])),
                    (PickFor::Items, _) => Some(pick_list(PickFor::SaleVouchers, "Item-wise Profitability to be shown for", &["One Item", "Group of Items", "All Items"])),
                    (PickFor::AllVouchers, n) => Some(self.profit_sheet(Report::ProfitItems, n == 2)?),
                    (PickFor::SaleVouchers, 1) => Some(self.report_sheet(Report::ProfitItemBills)?),
                    (PickFor::SaleVouchers, n) => Some(self.profit_sheet(Report::ProfitSold, n == 2)?),
                    _ => None,
                };
                if let Some(s) = next {
                    return self.one(Cmd::Push(Screen::Sheet(Box::new(s))));
                }
                let v = if what == PickFor::Source { None } else { VType::ALL.get(id as usize - 1).copied() };
                match (what, v) {
                    (PickFor::AddVoucher, Some(v)) => return self.one(Cmd::Act(Act::Voucher(v, Op::Add))),
                    (PickFor::Type, Some(v)) => {
                        self.stack.pop();
                        return self.one(Cmd::Act(Act::Voucher(v, Op::Add)));
                    }
                    _ => {}
                }
                let date = self.vdate;
                self.with_top(|db, s| {
                    if let What::Voucher(v) = s.what {
                        let mut d = voucher::convert(db, id, v, forms::date_of(s).unwrap_or(date))?;
                        (d.id, d.series_id, d.number) = (s.id, s.pick_id("series"), s.text("no").into());
                        *s = forms::from_draft(db, &d)?;
                        s.dirty = true;
                    }
                    Ok(())
                })?;
            }
            Cmd::Find(t) => {
                self.stack.pop();
                if let Some(Screen::Tab(tab)) = self.stack.last_mut() {
                    tab.find = t.to_lowercase();
                    let n = tab.table.rows.len();
                    match (1..=n).map(|k| (tab.sel + k) % n).find(|i| tab.table.rows[*i].cells.iter().any(|c| c.to_lowercase().contains(&tab.find))) {
                        Some(i) => (tab.sel, tab.moved) = (i, true),
                        None => return Err(format!("\"{t}\" was not found")),
                    }
                }
            }
            Cmd::Cheques(side, list) => {
                self.stack.pop();
                if let Some(s) = self.top_sheet() {
                    let old: Vec<OldCheque> = s.cheques.iter().filter(|c| c.amount.signum() == side).cloned().collect();
                    if old != list {
                        s.cheques.retain(|c| c.amount.signum() != side);
                        s.cheques.extend(list);
                        s.dirty = true;
                    }
                    s.due_seen = side < 0;
                }
                if side < 0 {
                    return self.one(Cmd::Save);
                }
                let (Some(Screen::Sheet(s)), Some(db)) = (self.stack.last(), self.db.as_ref()) else { return Ok(()) };
                let next = forms::cheques_sheet(db, s, -1)?;
                return self.one(Cmd::Push(Screen::Sheet(Box::new(next))));
            }
            Cmd::Critical(min, reorder) => {
                self.stack.pop();
                if let Some(s) = self.top_sheet() {
                    s.dirty |= (s.text("minlevel"), s.text("reorder")) != (min.as_str(), reorder.as_str());
                    s.set("minlevel", 0, min);
                    s.set("reorder", 0, reorder);
                }
                return self.one(Cmd::Save);
            }
            Cmd::Transport(t) => {
                self.stack.pop();
                if let Some(s) = self.top_sheet() {
                    (s.transport, s.transport_seen) = (t, true);
                }
                return self.commit_top();
            }
            Cmd::Transporter(id, name) => {
                self.stack.pop();
                if let Some(s) = self.top_sheet() {
                    s.set("transporter", id, name);
                    s.edit = None;
                    s.dirty = true;
                    if let Some(n) = s.head.iter().position(|f| f.key == "grno") {
                        s.pos = Pos::Head(n);
                    }
                }
            }
            Cmd::Cancel(why) => {
                self.stack.pop();
                let Some(id) = self.top_sheet().map(|s| s.id) else { return Ok(()) };
                let db = self.db.as_mut().ok_or("Open a company first")?;
                voucher::cancel(db, id, &why)?;
                let d = voucher::load(db, id)?;
                self.one(Cmd::Pop)?;
                self.refresh();
                self.msg = format!("{} voucher {} cancelled", d.vtype.title(), d.number);
                self.good.clone_from(&self.msg);
            }
            Cmd::Levels(sale, list) => {
                self.stack.pop();
                let more = sale && self.db.as_ref().is_some_and(|db| db.option(price_list_option(false)));
                if let Some(s) = self.top_sheet() {
                    let old: Vec<Level> = s.levels.iter().filter(|l| l.sale == sale).cloned().collect();
                    if old != list {
                        s.levels.retain(|l| l.sale != sale);
                        s.levels.extend(list);
                        s.dirty = true;
                    }
                    s.due_seen = !more;
                }
                if !more {
                    return self.one(Cmd::Save);
                }
                let (Some(Screen::Sheet(s)), Some(db)) = (self.stack.last(), self.db.as_ref()) else { return Ok(()) };
                let next = forms::levels_sheet(db, s, false)?;
                return self.one(Cmd::Push(Screen::Sheet(Box::new(next))));
            }
            Cmd::Clear(key, on, whole) => {
                if on.is_some_and(|d| d > self.today) {
                    return Err(format!("The clearing date {} is after today", money::show_date(on.unwrap_or(self.today))));
                }
                bank::clear(self.db.as_mut().ok_or("Open a company first")?, key, on, whole)?;
                self.stack.pop();
                self.refresh();
                if let Some(Screen::Tab(t)) = self.stack.last_mut() {
                    if let Some(n) = t.table.rows.iter().position(|r| r.key == key) {
                        t.sel = n;
                    }
                }
                self.msg = on.map_or("Marked as not cleared".into(), |d| format!("Cleared on {}", money::show_date(d)));
                self.good.clone_from(&self.msg);
            }
            Cmd::Replace(s) => {
                self.stack.pop();
                self.stack.push(Screen::Sheet(s));
            }
            Cmd::OpenCompany(p) => {
                if self.unsaved() {
                    self.next = Some(p);
                    self.dlg = Some(ask("Open ?", "What you entered is not saved. Do you want to leave it and open the company ?", Do::Leave, false));
                } else {
                    self.close(Some(p))?;
                }
            }
            Cmd::Save => self.ask_save()?,
        }
        Ok(())
    }

    fn unsaved(&self) -> bool {
        self.stack.iter().any(|x| match x {
            Screen::Sheet(s) if matches!(s.what, What::Report(_) | What::Find | What::Pick(_) | What::Import(_)) => false,
            Screen::Sheet(s) => s.dirty || s.edit.as_ref().is_some_and(|e| !e.is_empty() && *e != s.current().0),
            _ => false,
        })
    }

    fn ask_exit(&self) -> Dialog {
        let lost = self.unsaved();
        ask("Exit ?", if lost { "What you entered is not saved. Do you want to exit Bookish ?" } else { "Do you want to exit Bookish ?" }, Do::Exit, !lost)
    }

    fn close(&mut self, next: Option<PathBuf>) -> Res<()> {
        let Some(db) = self.db.as_ref().filter(|d| next.as_ref() != Some(&d.path)) else { return self.closed(next) };
        let plan = Plan::load(&self.dir);
        if !plan.prompt {
            return self.closed(next);
        }
        self.next = next;
        if plan.enforce {
            return self.do_it(Do::Close(true));
        }
        let text = format!("Take a backup of {} before closing it ?\n\nIt will be saved in {}", db.company().map_or_else(|_| "this company".into(), |c| c.name), plan.place(&self.dir, backup::today()).display());
        self.dlg = Some(Dialog { title: "Backup ?".into(), text, btns: vec![("Yes", Do::Close(true)), ("No", Do::Close(false)), ("Cancel", Do::Nothing)], sel: 0 });
        Ok(())
    }

    fn close_with_backup(&mut self) -> Res<()> {
        let made = Plan::load(&self.dir).make(self.db()?, &self.dir, backup::today());
        self.dlg = Some(match made {
            Ok(m) => match m.problem {
                None => {
                    let next = self.next.take();
                    self.closed(next)?;
                    self.msg = format!("Backup saved. {}", self.msg);
                    self.good.clone_from(&self.msg);
                    return Ok(());
                }
                Some(p) => Dialog { title: "Backup saved in the Backups folder".into(), text: format!("{p}\n\nThe backup was saved here instead:\n{}", m.path.display()), btns: vec![("OK", Do::Close(false))], sel: 0 },
            },
            Err(e) => Dialog { title: "No backup was made".into(), text: format!("{e}\n\nYour company file is safe, but it has no new backup."), btns: vec![("Try Again", Do::Close(true)), ("Close Anyway", Do::Close(false)), ("Cancel", Do::Nothing)], sel: 0 },
        });
        Ok(())
    }

    fn closed(&mut self, next: Option<PathBuf>) -> Res<()> {
        let Some(p) = next else {
            self.exit = true;
            return Ok(());
        };
        let db = Db::open(&p)?;
        self.user = None;
        if !db.users()?.is_empty() {
            (self.db, self.locked) = (None, Some(db));
            self.stack.clear();
            self.menu_open = false;
            self.stack.push(Screen::Sheet(Box::new(users::login_sheet())));
            return Ok(());
        }
        self.enter(db)
    }

    fn may(&self, right: &str) -> Res<()> {
        match &self.user {
            Some(u) if !u.may(right) => Err(crate::users::REFUSED.into()),
            _ => Ok(()),
        }
    }

    fn login(&mut self, name: &str, password: &str) -> Res<()> {
        let found = self.locked.as_ref().ok_or("Open a company first")?.login(name, password)?;
        let Some(user) = found else {
            if let Some(s) = self.top_sheet() {
                s.set("password", 0, "");
            }
            return Err("Wrong User Name or Password".into());
        };
        let db = self.locked.take().ok_or("Open a company first")?;
        self.user = Some(user);
        self.enter(db)
    }

    fn enter(&mut self, db: Db) -> Res<()> {
        let c = db.company()?;
        self.vdate = self.today.max(c.books_from);
        self.db = Some(db);
        self.stack.clear();
        self.last.clear();
        self.clip = None;
        (self.menu_open, self.section, self.cur) = (self.menu_kept, 1, 0);
        self.msg = format!("{} is open", c.name);
        self.good.clone_from(&self.msg);
        Ok(())
    }

    fn ask_save(&mut self) -> Res<()> {
        let (Some(Screen::Sheet(s)), db) = (self.stack.last_mut(), self.db.as_ref()) else { return Ok(()) };
        if s.reprice || s.alarm.is_some() {
            return Ok(());
        }
        let mut text = String::new();
        match s.what {
            What::Voucher(v) => {
                let db = db.ok_or("Open a company first")?;
                if forms::number_missed(db, s)? {
                    self.held = Some(Held::Key(Key::F2));
                    return Ok(());
                }
                forms::no_item(s)?;
                forms::not_allowed(db, s)?;
                let mut d = forms::to_draft(db, s)?;
                let from = std::mem::take(&mut s.answered);
                if (d.party_id > 0 || !v.has_party()) && !s.due_seen {
                    if let Some((t, block)) = alarms::finishing(db, &d)?.get(from) {
                        self.dlg = Some(alarm_box(t, *block, Do::Answered(from + 1), Do::Nothing));
                        return Ok(());
                    }
                }
                if let (false, Some(text)) = (s.due_seen, forms::untaxed(s)) {
                    self.dlg = Some(ask("Invalid Tax Type !", text, Do::Untaxed, false));
                    return Ok(());
                }
                if v.kind() == Kind::Invoice && !s.due_seen && matches!(v, VType::Sales | VType::Purchase) {
                    if d.party_id == 0 || d.lines.is_empty() {
                        return Err("Select the party and enter at least one item".into());
                    }
                    let cash = forms::cash_party(db, s)?;
                    if cash {
                        s.due = None;
                    }
                    if !(cash && v == VType::Sales) {
                        let o = forms::due_sheet(db, s)?;
                        return self.one(Cmd::Push(Screen::Sheet(Box::new(o))));
                    }
                    d.due_date = s.due;
                }
                if v == VType::Journal {
                    tds::check_lines(s)?;
                }
                if !s.due_seen && v == VType::Journal {
                    for row in 0..s.grids[0].rows.len() {
                        if let Some((ask, crossed)) = tds::question(db, s, row)? {
                            self.dlg = Some(tds_box(ask, row, false, crossed));
                            return Ok(());
                        }
                    }
                    if !d.tds.is_empty() && !s.tds_seen {
                        let o = tds::refs_sheet(db, s)?;
                        return self.one(Cmd::Push(Screen::Sheet(Box::new(o))));
                    }
                }
                if v == VType::Payment && db.option("tds") && !s.tds_seen {
                    if let Some(o) = tds::deposit_sheet(db, s, &d)? {
                        return self.one(Cmd::Push(Screen::Sheet(Box::new(o))));
                    }
                }
                for w in voucher::warnings(db, &d)? {
                    text += &format!("Note: {w}\n");
                }
                text += "Save this voucher ?";
            }
            What::Master(k) => {
                if let (Master::Account, Some(db), false) = (k, db, s.tds_seen) {
                    if let Some(o) = tds::account_sheet(db, s)? {
                        return self.one(Cmd::Push(Screen::Sheet(Box::new(o))));
                    }
                }
                if let (Master::Account, Some(db), false) = (k, db, s.due_seen) {
                    if db.option("brs") && db.bank_groups()?.contains(&s.pick_id("group")) {
                        let o = forms::cheques_sheet(db, s, 1)?;
                        return self.one(Cmd::Push(Screen::Sheet(Box::new(o))));
                    }
                }
                if let (Master::Item, Some(db), false) = (k, db, s.due_seen || s.batch_seen || s.serial_seen || std::mem::take(&mut s.hsn_seen) || s.text("name").trim().is_empty() || !s.text("hsn").trim().is_empty()) {
                    if let Some(block) = alarms::blocks(db, "hsn") {
                        self.dlg = Some(alarm_box("You have not entered the HSN/SAC.", block, Do::Hsn, Do::Nothing));
                        return Ok(());
                    }
                }
                if k == Master::Item {
                    forms::settle_levels(s);
                }
                if let (Master::Item, Some(db), false) = (k, db, s.due_seen) {
                    let side = [true, false].into_iter().find(|sale| db.option(price_list_option(*sale)));
                    if let Some(sale) = side.filter(|_| !s.text("name").trim().is_empty()) {
                        let o = forms::levels_sheet(db, s, sale)?;
                        return self.one(Cmd::Push(Screen::Sheet(Box::new(o))));
                    }
                }
                if let (Master::Item, Some(db), false) = (k, db, s.batch_seen) {
                    if db.option("batch") && s.yes("batch") && !s.text("name").trim().is_empty() {
                        return self.one(Cmd::Push(Screen::Sheet(Box::new(forms::numbering_sheet()))));
                    }
                }
                if let (Master::Item, Some(db), false) = (k, db, s.serial_seen) {
                    if db.option("serial") && s.yes("serial") && !s.text("name").trim().is_empty() {
                        return self.one(Cmd::Push(Screen::Sheet(Box::new(forms::serial_numbering_sheet()))));
                    }
                }
                if let (Master::Account, Some(db)) = (k, db) {
                    for w in db.cheque_warnings(s.id, &s.cheques)? {
                        text += &format!("Note: {w}\n");
                    }
                }
                text += "Save this master ?";
            }
            What::Company { create } => text = if create { "Create this company ?" } else { "Save the company details ?" }.into(),
            What::Options => text = "Save these options ?".into(),
            What::Alarms => text = "Save the warning alarms ?".into(),
            What::Counter => text = "Save this configuration ?".into(),
            What::BulkTax => text = "Save these changes ?".into(),
            What::Login => {
                let (name, password) = (s.text("name").to_string(), s.text("password").to_string());
                return self.login(&name, &password);
            }
            What::Pdc => {
                let next = pdc::list_sheet(db.ok_or("Open a company first")?, s)?;
                return self.one(Cmd::Replace(Box::new(next)));
            }
            What::PdcList => {
                let (ids, retain) = (pdc::chosen(s), s.yes("retain"));
                if ids.is_empty() {
                    return Err("Select at least one cheque".into());
                }
                self.may("modify")?;
                let db = self.db.as_mut().ok_or("Open a company first")?;
                for id in ids {
                    crate::pdc::regularize(db, id, retain)?;
                }
                self.stack.pop();
                self.msg = "Vouchers regularized successfully".into();
                self.good.clone_from(&self.msg);
                return Ok(());
            }
            What::UserPick => {
                let db = db.ok_or("Open a company first")?;
                let u = db.users()?.into_iter().find(|u| u.id == s.pick_id("user")).ok_or("Select a user")?;
                let next = if u.superuser { users::auth_sheet(db)? } else { users::user_sheet(Some(&u)) };
                return self.one(Cmd::Replace(Box::new(next)));
            }
            What::Auth => {
                let (on, password) = (s.yes("auth"), users::password(s)?);
                if on && (s.text("name").trim().is_empty() || s.id == 0 && password.is_none()) {
                    return Err("Enter the User Name and Password".into());
                }
                if on && s.id == 0 {
                    text += "Note: If you forget this password, the company cannot be opened.\n";
                }
                if !on && s.id > 0 {
                    text += "Note: This will remove every user and their rights.\n";
                }
                text += "Save this configuration ?";
            }
            What::User => {
                users::password(s)?;
                text = "Save this user ?".into();
            }
            What::Transporter => {
                let (name, gstin) = (s.text("name").trim().to_string(), s.text("gstin").to_string());
                let id = self.db.as_mut().ok_or("Open a company first")?.add_transporter(&name, &gstin)?;
                return self.one(Cmd::Transporter(id, name));
            }
            What::InvoiceSetup | What::SlipSetup => {
                if s.yes("inv_qr") && !print::upi_ok(&db.ok_or("Open a company first")?.company()?.upi) {
                    text += "Note: No code will print until your UPI ID is filled in, for example name@bank. It is in Modify Company\n";
                }
                text += "Save the print settings ?";
            }
            What::BackupSetup => {
                for f in forms::backup_plan(s).missing() {
                    text += &format!("Note: {f} is not there now\n");
                }
                if let Some(b) = Plan::load(&self.dir).bad {
                    text += &format!("{b}. They will be replaced\n");
                }
                text += "Save the backup settings ?";
            }
            What::Import(_) => {
                let (kind, file) = (forms::import_kind(s), s.text("file").trim().trim_matches('"').to_string());
                if file.is_empty() {
                    return Err("Choose the file first. Press F4, or drop it on this window".into());
                }
                let t = self.check_import(import::open(kind, Path::new(&file))?)?;
                return self.one(Cmd::Push(Screen::Tab(Box::new(t))));
            }
            What::Report(v) => {
                let date = |k: &str| money::parse_date(s.text(k));
                let to = date("to")?;
                let from = if s.f("from").is_some() { date("from")? } else { to };
                let f = Filter { from, to, account: s.pick_id("account"), item: s.pick_id("item"), stock: s.f("stock").is_none() || s.yes("stock"), bank: forms::bank_options(s)?, show: forms::units_shown(s), prices: forms::prices_shown(s), profit: forms::profit_shown(s), numbers: if s.f("vtype").is_some() { forms::numbers_shown(s) } else { Default::default() }, analysis: crate::analysis::Options { ageing: forms::ageing_shown(s)?, batch: forms::batch_shown(s)?, serial: forms::serial_shown(s)?, tds: tds::report_shown(s)?, ..forms::analysis_shown(s) } };
                if s.f("snarr").is_some() {
                    self.db.as_ref().ok_or("Open a company first")?.remember("brs_narr", s.text("snarr"))?;
                }
                forms::remember_profit(self.db.as_ref().ok_or("Open a company first")?, s)?;
                if s.f("stock").is_some() {
                    self.db.as_ref().ok_or("Open a company first")?.remember("bs_stock", s.text("stock"))?;
                }
                let t = self.load_tab(v, f)?;
                return self.one(Cmd::Push(Screen::Tab(Box::new(t))));
            }
            What::Batch => {
                let db = db.ok_or("Open a company first")?;
                let list = forms::batch_list(s);
                let Some(Screen::Sheet(parent)) = self.stack.iter().rev().nth(1) else { return Ok(()) };
                let Some(Screen::Sheet(s)) = self.stack.last() else { return Ok(()) };
                let warn = forms::batch_check(db, parent, s)?;
                if warn.is_empty() {
                    return self.one(Cmd::Batches(list));
                }
                self.dlg = Some(ask("Warning", format!("{}\nDo you want to Continue ?", warn.join("\n")), Do::Batches, false));
                return Ok(());
            }
            What::Serial => {
                let db = db.ok_or("Open a company first")?;
                let list = forms::serial_list(s);
                let Some(Screen::Sheet(parent)) = self.stack.iter().rev().nth(1) else { return Ok(()) };
                let Some(Screen::Sheet(s)) = self.stack.last() else { return Ok(()) };
                match forms::serial_check(db, parent, s) {
                    Ok(warn) if warn.is_empty() => return self.one(Cmd::Serials(list)),
                    Ok(warn) => self.dlg = Some(ask("Warning", format!("{}\nDo you want to Continue ?", warn.join("\n")), Do::Serials, false)),
                    Err(e) if e.ends_with(crate::serial::SHORT) => self.dlg = Some(Dialog { title: "Invalid Data !".into(), text: crate::serial::SHORT.into(), btns: vec![("OK", Do::Nothing)], sel: 0 }),
                    Err(e) => return Err(e),
                }
                return Ok(());
            }
            _ => {
                let c = forms::overlay_result(s)?;
                return self.one(c);
            }
        }
        self.dlg = Some(ask("Save ?", text, Do::Commit, true));
        Ok(())
    }

    fn commit_top(&mut self) -> Res<()> {
        if let (Some(Screen::Sheet(s)), Some(db)) = (self.stack.last(), self.db.as_ref()) {
            if s.what == What::Voucher(VType::Sales) && !s.transport_seen && db.asks_transport(s.pick_id("series")) {
                let o = forms::transport_sheet(db, s)?;
                return self.one(Cmd::Push(Screen::Sheet(Box::new(o))));
            }
        }
        let Some(Screen::Sheet(mut s)) = self.stack.pop() else { return Ok(()) };
        if let Err(e) = self.commit_sheet(&mut s) {
            s.transport_seen = false;
            (s.due_seen, s.batch_seen, s.serial_seen, s.tds_seen) = (false, false, false, false);
            self.stack.push(Screen::Sheet(s));
            return Err(e);
        }
        self.refresh();
        if self.stack.is_empty() {
            self.menu_open = self.menu_kept;
        }
        Ok(())
    }

    fn commit_sheet(&mut self, s: &mut Sheet) -> Res<()> {
        if let What::Company { create } = s.what {
            let c = forms::company_of(s)?;
            if create {
                let p = self.dir.join(format!("{}.db", safe_name(&c.name)));
                Db::create(&p, &c)?;
                return self.one(Cmd::OpenCompany(p));
            }
            self.msg = "Company details saved".into();
            self.good.clone_from(&self.msg);
            return self.db.as_mut().ok_or("Open a company first")?.save_company(&c);
        }
        if s.what == What::BackupSetup {
            forms::backup_plan(s).save(&self.dir)?;
            self.msg = "Backup settings saved".into();
            self.good.clone_from(&self.msg);
            return Ok(());
        }
        match s.what {
            What::Voucher(_) => self.may(if s.id == 0 { "add" } else { "modify" })?,
            What::Master(_) => self.may("masters")?,
            _ => {}
        }
        let db = self.db.as_mut().ok_or("Open a company first")?;
        match s.what {
            What::Auth => {
                if s.yes("auth") {
                    let id = db.save_user(s.id, s.text("name"), users::password(s)?, true, "")?;
                    self.user = db.users()?.into_iter().find(|u| u.id == id);
                } else {
                    db.remove_users()?;
                    self.user = None;
                }
                self.msg = "User configuration saved".into();
                self.good.clone_from(&self.msg);
            }
            What::User => {
                db.save_user(s.id, s.text("name"), users::password(s)?, false, &users::rights(s))?;
                self.msg = format!("User {} saved", s.text("name"));
                self.good.clone_from(&self.msg);
            }
            What::Voucher(v) => {
                let d = forms::to_draft(db, s)?;
                let id = voucher::save(db, &d)?;
                self.vdate = d.date;
                self.msg = format!("{} voucher {} saved", v.title(), voucher::load(db, id)?.number);
                self.good.clone_from(&self.msg);
                self.last.insert(v.code(), s.clone());
                if s.id == 0 {
                    self.one(Cmd::Act(Act::Voucher(v, Op::Add)))?;
                }
                if v.has_party() {
                    self.dlg = Some(ask("Print", format!("Print {} voucher ?", v.title()), Do::Print(id), true));
                }
            }
            What::Master(k) => {
                let (id, name) = forms::save_master(db, s, k)?;
                self.msg = format!("{} {name} saved", forms::master_title(k));
                self.good.clone_from(&self.msg);
                if s.nested {
                    if let Some(p) = self.top_sheet() {
                        p.opts = vec![(id, name.clone(), String::new())];
                        p.edit = Some(name);
                        p.fresh = true;
                        p.hl = 0;
                        let v = self.sheet_key(Key::Enter);
                        self.run(v);
                    }
                } else if s.id == 0 {
                    let mut n = forms::master_sheet(self.db()?, k, 0)?;
                    if k == Master::Account {
                        n.pos = Pos::Head(3);
                        let g = (s.pick_id("group"), s.text("group").to_string());
                        forms::commit(self.db.as_ref(), &mut n, "", Some((g.0, g.1, String::new())))?;
                        n.pos = Pos::Head(0);
                        n.dirty = false;
                    }
                    if k == Master::Series {
                        n.set("vtype", s.pick_id("vtype"), s.text("vtype"));
                    }
                    self.stack.push(Screen::Sheet(Box::new(n)));
                }
            }
            What::Options => {
                let v: Vec<(String, bool)> = s.head.iter().filter(|f| f.k == K::YesNo).map(|f| (f.key.to_string(), f.t == "Y")).collect();
                db.set_options(&v)?;
                let batch: Vec<(String, String)> = s.settings.iter().filter(|x| crate::batch::SETTINGS.iter().any(|k| k.0 == x.0) && x.1 != crate::batch::setting(db, x.0)).map(|x| (x.0.to_string(), x.1.clone())).collect();
                if !batch.is_empty() {
                    db.save_settings("Batch-wise Detail Options", &batch)?;
                }
                let serial: Vec<(String, String)> = s.settings.iter().filter(|x| crate::serial::BUILT.contains(&x.0) && x.1 != crate::serial::setting(db, x.0)).map(|x| (x.0.to_string(), x.1.clone())).collect();
                if !serial.is_empty() {
                    db.save_settings("Serial No.-wise Detail Options", &serial)?;
                }
                self.msg = "Options saved".into();
                self.good.clone_from(&self.msg);
            }
            What::Counter if s.text("vtype") != VType::Sales.code() => {
                self.msg = "Voucher configuration saved".into();
                self.good.clone_from(&self.msg);
            }
            What::Counter => {
                db.set_counter(s.pick_id("series"), (s.text("pos") == "Y").then(|| s.pick_id("posparty")))?;
                db.set_asks_transport(s.pick_id("series"), s.text("transport") == "Y")?;
                self.msg = "Voucher configuration saved".into();
                self.good.clone_from(&self.msg);
            }
            What::Alarms => {
                let level = |f: &Fld| alarms::LEVELS.iter().position(|l| *l == f.t).map_or_else(|| f.t.clone(), |n| n.to_string());
                let v: Vec<(String, String)> = s.head.iter().filter(|f| f.k != K::Show).map(|f| (format!("alarm_{}", f.key), level(f))).collect();
                db.save_settings(&s.title, &v)?;
                self.msg = "Warning alarms saved".into();
                self.good.clone_from(&self.msg);
                self.stack.push(Screen::Sheet(Box::new(forms::alarms_sheet(self.db()?))));
            }
            What::BulkTax => {
                let n = forms::save_bulk_tax(db, s)?;
                self.msg = format!("{n} item{} updated", if n == 1 { "" } else { "s" });
                self.good.clone_from(&self.msg);
            }
            What::InvoiceSetup | What::SlipSetup => {
                if let Err((key, e)) = print::check_logo(s.yes("inv_logo"), s.text("inv_logo_path"), s.text("inv_logo_h"), s.text("inv_logo_w")) {
                    s.pos = s.head.iter().position(|f| f.key == key).map_or(s.pos, Pos::Head);
                    return Err(e);
                }
                let v: Vec<(String, String)> = s.head.iter().map(|f| (f.key.to_string(), f.t.clone())).collect();
                db.save_settings(&s.title, &v)?;
                self.msg = "Print settings saved".into();
                self.good.clone_from(&self.msg);
            }
            _ => {}
        }
        Ok(())
    }

    fn refresh(&mut self) {
        for s in &mut self.stack {
            if let Screen::Tab(t) = s {
                t.stale = !matches!(t.view, View::Import(_));
            }
        }
        self.freshen();
    }

    fn freshen(&mut self) {
        let Some(i) = self.stack.iter().rposition(|s| !matches!(s, Screen::Sheet(x) if x.overlay())) else { return };
        let Screen::Tab(t) = &mut self.stack[i] else { return };
        if !std::mem::take(&mut t.stale) {
            return;
        }
        let (view, filter, sel) = (t.view, t.filter.clone(), t.sel);
        match self.load_tab(view, filter) {
            Ok(mut n) => {
                n.sel = sel.min(n.table.rows.len().saturating_sub(1));
                n.moved = n.sel != sel;
                self.stack[i] = Screen::Tab(Box::new(n));
            }
            Err(e) => self.msg = e,
        }
    }

    fn do_it(&mut self, d: Do) -> Res<()> {
        if let (false, Some(s)) = (matches!(d, Do::Go), self.top_sheet()) {
            s.straight = false;
        }
        match d {
            Do::DeleteVoucher(_) | Do::CancelNote | Do::Activate => self.may("delete")?,
            Do::DeleteMaster(..) => self.may("mdelete")?,
            Do::DeleteUser(_) => self.may("users")?,
            _ => {}
        }
        match d {
            Do::Nothing => {
                if let Some(s) = self.top_sheet() {
                    (s.due_seen, s.hsn_seen, s.batch_seen, s.serial_seen, s.tds_seen) = (false, false, false, false, false);
                }
            }
            Do::Go => {
                if let (Some(h), Some(s)) = (self.held.take(), self.top_sheet()) {
                    s.passed = true;
                    let v = match h {
                        Held::Key(k) => self.sheet_key(k),
                        Held::Click(c) => self.clicked(c),
                        Held::Back => self.step_back(),
                    };
                    if let Some(s) = self.top_sheet() {
                        s.passed = false;
                    }
                    self.run(v);
                }
            }
            Do::Price => {
                let next = match self.top_sheet() {
                    Some(s) => match s.pos {
                        Pos::Cell(g, r, 3) => Some(&s.grids[g].rows[r]).map(|l| forms::price_sheet(&l.c[0].t, l.rate, l.disc)),
                        _ => None,
                    },
                    None => None,
                };
                if let Some(p) = next {
                    self.one(Cmd::Push(Screen::Sheet(Box::new(p))))?;
                }
            }
            Do::Hsn => {
                if let Some(s) = self.top_sheet() {
                    s.hsn_seen = true;
                }
                self.one(Cmd::Save)?;
            }
            Do::Answered(n) => {
                if let Some(s) = self.top_sheet() {
                    s.answered = n;
                }
                self.one(Cmd::Save)?;
            }
            Do::Untaxed => {
                if let Some(s) = self.top_sheet() {
                    s.untaxed_ok = true;
                }
                self.one(Cmd::Save)?;
            }
            Do::Blank(v) => {
                self.one(Cmd::Pop)?;
                self.one(Cmd::Act(Act::Voucher(v, Op::Add)))?;
            }
            Do::Pop => self.one(Cmd::Pop)?,
            Do::Commit => self.commit_top()?,
            Do::Party => {
                if let Some(s) = self.top_sheet() {
                    s.warn.clear();
                    s.pos = s.head.iter().position(|f| f.key == "party").map_or(s.pos, Pos::Head);
                }
            }
            Do::Reprice(yes) => self.with_top(|db, s| {
                if yes {
                    forms::reprice(db, s)?;
                }
                if matches!(s.pos, Pos::Head(i) if s.head[i].key == "party") {
                    s.forward();
                }
                forms::recalc(db, s)
            })?,
            Do::Paste => {
                let v = self.paste();
                self.run(v);
            }
            Do::Import => self.save_import()?,
            Do::Print(id) => {
                let db = self.db()?;
                let html = print::voucher(db, id)?;
                let bad = if voucher::load(db, id)?.vtype.has_party() { print::logo_problem(db) } else { None };
                self.write_open("Print", &format!("Voucher {id}"), "html", &html)?;
                if let Some(e) = bad {
                    self.msg = format!("Printed without the logo. {e}");
                }
            }
            Do::Batches => {
                if let Some(s) = self.top_sheet() {
                    let list = forms::batch_list(s);
                    self.one(Cmd::Batches(list))?;
                }
            }
            Do::TdsDefaults => {
                crate::tds::create_defaults(self.db.as_mut().ok_or("Open a company first")?)?;
                self.dlg = Some(Dialog { title: "TDS/TCS".into(), text: "Default TDS Categories have been created".into(), btns: vec![("OK", Do::Nothing)], sel: 0 });
            }
            Do::TdsCalc(row, enter) => {
                let Some(Screen::Sheet(s)) = self.stack.last() else { return Ok(()) };
                let o = tds::calc_sheet(self.db()?, s, row, enter)?;
                self.one(Cmd::Push(Screen::Sheet(Box::new(o))))?;
            }
            Do::TdsSkip(row, enter) => {
                if let Some(s) = self.top_sheet() {
                    tds::skip(s, row);
                }
                if enter {
                    let cmds = self.sheet_key(Key::Enter);
                    self.run(cmds);
                } else {
                    self.one(Cmd::Save)?;
                }
            }
            Do::Serials => {
                if let Some(s) = self.top_sheet() {
                    let list = forms::serial_list(s);
                    self.one(Cmd::Serials(list))?;
                }
            }
            Do::CancelNote => self.one(Cmd::Push(Screen::Sheet(Box::new(forms::cancel_sheet()))))?,
            Do::Activate => self.with_top(|db, s| {
                let d = voucher::Draft { cancelled: false, ..voucher::load(db, s.id)? };
                *s = forms::from_draft(db, &d)?;
                s.dirty = true;
                Ok(())
            })?,
            Do::DeleteUser(id) => {
                let db = self.db.as_mut().ok_or("Open a company first")?;
                let name = db.users()?.into_iter().find(|u| u.id == id).map(|u| u.name).unwrap_or_default();
                db.delete_user(id)?;
                self.stack.pop();
                self.msg = format!("User {name} deleted");
                self.good.clone_from(&self.msg);
            }
            Do::DeleteVoucher(id) => {
                voucher::delete(self.db.as_mut().ok_or("Open a company first")?, id)?;
                self.after_delete();
            }
            Do::DeleteMaster(k, id) => {
                forms::delete_master(self.db.as_mut().ok_or("Open a company first")?, k, id)?;
                self.after_delete();
            }
            Do::Exit => self.close(None)?,
            Do::Leave => {
                let next = self.next.take();
                self.close(next)?;
            }
            Do::Close(true) => self.close_with_backup()?,
            Do::Close(false) => {
                let next = self.next.take();
                self.closed(next)?;
            }
        }
        Ok(())
    }

    fn check_import(&mut self, im: Import) -> Res<Tab> {
        let o = import::run(self.db.as_mut().ok_or("Open a company first")?, &im, false)?;
        let filter = Filter { from: self.today, to: self.today, account: 0, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), profit: Default::default(), numbers: Default::default(), analysis: Default::default() };
        self.msg = if o.bad > 0 { "Nothing is saved. Correct the rows marked \"Correct this\"".into() } else { String::new() };
        Ok(Tab { view: View::Import(im.kind), filter, table: o.table, paths: vec![], sel: 0, moved: true, stale: false, need: vec![], slide: 0.0, right: false, find: String::new(), import: Some(Box::new(im)) })
    }

    fn recheck_import(&mut self) -> Res<()> {
        let Some(Screen::Tab(t)) = self.stack.last() else { return Ok(()) };
        let im = t.import.as_ref().ok_or("Choose the file first")?;
        let t = self.check_import(import::open(im.kind, &im.path)?)?;
        self.stack.pop();
        self.stack.push(Screen::Tab(Box::new(t)));
        Ok(())
    }

    fn ask_import(&mut self) -> Res<Vec<Cmd>> {
        if matches!(self.stack.last(), Some(Screen::Tab(t)) if t.import.as_ref().is_some_and(|i| i.changed())) {
            self.recheck_import()?;
            return Ok(vec![Cmd::Msg("The file has changed, so it was checked again. Look at the list, then press F2".into())]);
        }
        let (Some(db), Some(Screen::Tab(t))) = (&mut self.db, self.stack.last()) else { return Ok(vec![]) };
        let im = t.import.as_ref().ok_or("Choose the file first")?;
        let o = import::run(db, im, false)?;
        if o.bad > 0 {
            return Err("Nothing is saved. Correct the marked rows in the file, save it, then press R to check again".into());
        }
        if o.changes() == 0 {
            return Err("There is nothing new to add from this file".into());
        }
        let name = db.company()?.name;
        Ok(vec![Cmd::Ask(ask("Import ?", format!("{} {} {} {name} ?\nA backup is made first.", if o.filled > 0 { "Save" } else { "Add" }, o.count(im.kind), if o.filled > 0 { "in" } else { "to" }), Do::Import, true))])
    }

    fn save_import(&mut self) -> Res<()> {
        let to = self.dir.join("Backups");
        let (Some(db), Some(Screen::Tab(t))) = (&mut self.db, self.stack.last()) else { return Ok(()) };
        let im = t.import.as_ref().ok_or("Choose the file first")?;
        db.backup(&to).map_err(|e| format!("Nothing was imported because the backup failed: {e}"))?;
        let o = import::run(db, im, true)?;
        if o.bad > 0 || o.changes() == 0 {
            return Err("Nothing was imported. Press R to check the file again".into());
        }
        let done = format!("{} {}. A backup from before the import is in the Backups folder", o.count(im.kind), if o.filled > 0 { "saved" } else { "added" });
        self.stack.pop();
        if matches!(self.stack.last(), Some(Screen::Sheet(s)) if matches!(s.what, What::Import(_))) {
            self.stack.pop();
        }
        self.menu_open = self.stack.is_empty() && self.menu_kept;
        self.refresh();
        self.msg = done;
        self.good.clone_from(&self.msg);
        Ok(())
    }

    fn set_import_file(&mut self, p: &Path) {
        if self.menu_open || self.dlg.is_some() {
            return;
        }
        if let Some(Screen::Sheet(s)) = self.stack.last_mut() {
            if matches!(s.what, What::Import(_)) {
                s.edit = None;
                s.set("file", 0, p.to_string_lossy());
                self.msg = "File chosen. Press F2 to check it".into();
                self.good.clone_from(&self.msg);
            }
        }
    }

    fn after_delete(&mut self) {
        self.msg = "Deleted".into();
        self.good.clone_from(&self.msg);
        if matches!(self.stack.last(), Some(Screen::Sheet(_))) {
            self.run(vec![Cmd::Pop]);
        }
        self.refresh();
    }

    fn write_open(&mut self, sub: &str, name: &str, ext: &str, body: impl AsRef<[u8]>) -> Res<()> {
        let dir = self.dir.join(sub);
        std::fs::create_dir_all(&dir).map_err(e2s)?;
        let p = dir.join(format!("{}_{}.{ext}", safe_name(name), chrono::Local::now().format("%Y%m%d_%H%M%S")));
        std::fs::write(&p, body).map_err(e2s)?;
        self.msg = format!("Saved {}", p.display());
        self.good.clone_from(&self.msg);
        if !self.quiet {
            std::process::Command::new("rundll32").arg("url.dll,FileProtocolHandler").arg(&p).spawn().map_err(e2s)?;
        }
        self.last_file = p;
        Ok(())
    }

    fn global(&mut self, k: Key, m: Modifiers) -> Option<Vec<Cmd>> {
        let act = |a| Some(vec![Cmd::Act(a)]);
        if m.ctrl && m.alt {
            if k == Key::M {
                self.toggle_menu();
                return Some(vec![]);
            }
            let n = [Key::A, Key::T, Key::D, Key::P, Key::H, Key::F].iter().position(|x| *x == k)?;
            (self.section, self.cur, self.menu_open, self.peek) = (n, 0, true, false);
            return Some(vec![]);
        }
        if m.ctrl || m.alt {
            return match k {
                Key::F1 => act(Act::Master(Master::Account, Op::Add)),
                Key::F2 => act(Act::Master(Master::Item, Op::Add)),
                Key::F3 => Some(vec![Cmd::Push(pick_type(PickFor::AddVoucher, "Add Voucher"))]),
                Key::F5 => act(Act::Voucher(VType::Payment, Op::Add)),
                Key::F6 => act(Act::Voucher(VType::Receipt, Op::Add)),
                Key::F7 => act(Act::Voucher(VType::Journal, Op::Add)),
                Key::F8 => act(Act::Voucher(VType::Sales, Op::Add)),
                Key::F9 => act(Act::Voucher(VType::Purchase, Op::Add)),
                Key::A => act(Act::Report(Report::AccMonthly)),
                Key::B => act(Act::Report(Report::BalanceSheet)),
                Key::F => act(Act::Options),
                Key::D => act(Act::Report(Report::StockLedger)),
                Key::I => act(Act::Report(Report::ItemMonthly)),
                Key::L => act(Act::Report(Report::Ledger)),
                Key::S => act(Act::Report(Report::StockGrouped)),
                Key::T => act(Act::Report(Report::TrialGrouped)),
                Key::G if m.alt => act(Act::Report(Report::GstSummary)),
                _ => None,
            };
        }
        match k {
            Key::F1 => act(Act::Keys),
            Key::F10 => {
                let r = if self.quiet { Ok(()) } else { std::process::Command::new("calc").spawn().map(|_| ()).map_err(e2s) };
                Some(r.err().map(Cmd::Msg).into_iter().collect())
            }
            _ => None,
        }
    }

    pub fn toggle_menu(&mut self) {
        self.menu_open = !self.menu_open;
        self.menu_moved = true;
        self.peek = false;
        if self.stack.is_empty() {
            self.menu_kept = self.menu_open;
            let _ = std::fs::write(self.dir.join(SCREEN_FILE), if self.menu_kept { "Menu=Y\r\n" } else { "Menu=N\r\n" });
        }
    }

    pub fn menu_shown(&self) -> bool {
        self.menu_open
    }

    pub fn menu_rect(&self) -> Rect {
        self.drop
    }

    fn visible(&self) -> Vec<usize> {
        let nodes = &self.nodes[self.section];
        let mut hide: Option<usize> = None;
        let mut out = vec![];
        for (i, n) in nodes.iter().enumerate() {
            if hide.is_some_and(|d| n.depth > d) {
                continue;
            }
            hide = None;
            let on = n.flag.is_empty() || self.db.as_ref().is_some_and(|d| d.option(n.flag));
            if !on {
                hide = Some(n.depth);
                continue;
            }
            out.push(i);
            if !self.expanded.contains(&(self.section, i)) {
                hide = Some(n.depth);
            }
        }
        out
    }

    fn menu_key(&mut self, k: Key) -> Vec<Cmd> {
        let vis: Vec<usize> = self.visible().into_iter().filter(|i| !self.nodes[self.section][*i].name.is_empty()).collect();
        let at = vis.iter().position(|i| *i == self.cur).unwrap_or(0);
        let go = |n: usize| vis.get(n).copied().unwrap_or(0);
        self.menu_moved = true;
        match k {
            Key::ArrowDown => self.cur = go((at + 1).min(vis.len().saturating_sub(1))),
            Key::ArrowUp => self.cur = go(at.saturating_sub(1)),
            Key::Home => self.cur = go(0),
            Key::End => self.cur = go(vis.len().saturating_sub(1)),
            Key::Enter => return self.menu_enter(go(at)),
            Key::Escape if !self.stack.is_empty() => self.menu_open = false,
            Key::Escape => return vec![Cmd::Ask(self.ask_exit())],
            _ => {}
        }
        vec![]
    }

    fn menu_enter(&mut self, i: usize) -> Vec<Cmd> {
        self.cur = i;
        let Some(n) = self.nodes[self.section].get(i) else { return vec![] };
        if let Some(a) = n.act {
            return vec![Cmd::Act(a)];
        }
        let key = (self.section, i);
        if !self.expanded.remove(&key) {
            self.expanded.insert(key);
            self.cur = self.visible().into_iter().find(|v| *v > i && !self.nodes[self.section][*v].name.is_empty()).unwrap_or(i);
        }
        vec![]
    }

    pub fn sheet_key(&mut self, k: Key) -> Vec<Cmd> {
        let Some(Screen::Sheet(mut s)) = self.stack.pop() else { return vec![] };
        let r = self.sheet_key_inner(&mut s, k);
        self.stack.push(Screen::Sheet(s));
        r.unwrap_or_else(|e| self.refuse(e))
    }

    fn accept(&mut self, s: &mut Sheet, choice: Option<Opt>) -> Res<()> {
        let Some(t) = s.edit.clone() else { return Ok(()) };
        let pick = match (s.kind(), choice) {
            (K::Pick(_), Some(o)) => Some(o),
            (K::Pick(_), None) if t.trim().is_empty() && !s.current().0.is_empty() => {
                s.edit = None;
                return Ok(());
            }
            (K::Pick(_), None) => s.matches().get(s.hl).cloned(),
            _ => None,
        };
        forms::commit(self.db.as_ref(), s, &t, pick)?;
        s.edit = None;
        Ok(())
    }

    fn stops(&mut self, s: &mut Sheet, then: Held) -> Res<bool> {
        if std::mem::take(&mut s.passed) {
            forms::number_passed(s);
            return Ok(false);
        }
        let to_unit = match (&then, s.pos) {
            (Held::Key(k), _) => matches!(k, Key::Enter | Key::ArrowRight),
            (Held::Click(Click::At(Pos::Cell(g, r, 2))), Pos::Cell(h, q, _)) => (*g, *r) == (h, q),
            _ => false,
        };
        let Some(a) = self.db.as_ref().map_or(Ok(None), |db| forms::cell_alarm(db, s, !to_unit))? else {
            forms::number_passed(s);
            return Ok(false);
        };
        s.alarm = Some(a);
        self.held = Some(then);
        Ok(true)
    }

    fn step(&mut self, s: &mut Sheet) -> Res<Vec<Cmd>> {
        if s.reprice {
            return Ok(vec![]);
        }
        if forms::asks_bills(s) && !matches!(s.pos, Pos::Head(i) if s.head[i].key == "op") {
            s.owed = false;
        }
        if self.stops(s, Held::Key(Key::Enter))? {
            return Ok(vec![]);
        }
        let db = self.db.as_ref();
        if let (Pos::Head(i), Some(db), 0, None) = (s.pos, db, s.id, &s.alarm) {
            if s.head[i].key == "party" {
                s.alarm = forms::party_alarm(db, s)?;
            }
        }
        if let (What::Voucher(v), Some(db)) = (&s.what, db) {
            let v = *v;
            if v.kind() == Kind::Accounting {
                if let Pos::Cell(0, _, c) = s.pos {
                    let amount = if forms::single_entry(v) { c == 1 } else { c == 2 || c == 3 };
                    if v == VType::Journal && c == 3 {
                        if let Pos::Cell(0, row, _) = s.pos {
                            if let Some((ask, crossed)) = tds::question(db, s, row)? {
                                self.dlg = Some(tds_box(ask, row, true, crossed));
                                return Ok(vec![]);
                            }
                        }
                    }
                    if amount {
                        if let Some(b) = forms::bills_sheet(db, s)? {
                            return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(b)))]);
                        }
                    }
                }
            }
            if let Some(r) = forms::counter_pick(db, s)? {
                if !self.stops(s, Held::Key(Key::Enter))? {
                    let grid = &mut s.grids[0];
                    if r + 1 == grid.rows.len() {
                        let b = grid.blank();
                        grid.rows.push(b);
                    }
                    s.pos = Pos::Cell(0, r + 1, 0);
                }
                return Ok(vec![]);
            }
            let more = s.forward();
            forms::recalc(db, s)?;
            if let Pos::Cell(0, r, 3) = s.pos {
                if v.has_party() && s.grids[0].rows[r].c[0].id > 0 {
                    let next = if forms::needs_batches(db, s)?.is_some() { forms::batch_sheet(db, s)? } else if forms::needs_serials(db, s)?.is_some() { forms::serial_sheet(db, s)? } else {
                        let l = &s.grids[0].rows[r];
                        forms::price_sheet(&l.c[0].t, l.rate, l.disc)
                    };
                    return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(next)))]);
                }
            }
            return Ok(if more { vec![] } else { vec![Cmd::Save] });
        }
        if let (What::Master(Master::Account), Pos::Head(i), Some(db)) = (&s.what, s.pos, db) {
            if s.head[i].key == "dc" {
                if let Some(o) = forms::openings_sheet(db, s)? {
                    return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(o)))]);
                }
            }
        }
        if s.what == What::Serial {
            if matches!(s.pos, Pos::Head(i) if matches!(s.head[i].key, "find" | "paste")) {
                forms::serial_find(s)?;
                return Ok(vec![]);
            }
            if let Pos::Cell(0, r, 0..) = s.pos {
                if !forms::serial_inward(s) || s.current().0.is_empty() || r + 1 == s.grids[0].rows.len() {
                    return Ok(vec![Cmd::Save]);
                }
            }
            s.forward();
            return Ok(vec![]);
        }
        if forms::tds_button(s) {
            return Ok(vec![Cmd::Ask(ask("TDS/TCS", "Create Default TDS Categories ?", Do::TdsDefaults, true))]);
        }
        if s.what == What::TdsCalc {
            return Ok(vec![]);
        }
        if let (What::TdsRefs, Pos::Cell(0, r, _)) = (&s.what, s.pos) {
            if r + 1 == s.grids[0].rows.len() {
                return Ok(vec![Cmd::Save]);
            }
            s.pos = Pos::Cell(0, r + 1, 0);
            return Ok(vec![]);
        }
        if s.what == What::Deposit {
            let head = |s: &Sheet, key: &str| s.head.iter().position(|f| f.key == key).map_or(s.pos, Pos::Head);
            match s.pos {
                Pos::Head(i) if s.head[i].key == "quarter" && !s.grids[0].rows.is_empty() => s.pos = Pos::Cell(0, 0, 0),
                Pos::Head(i) if s.head[i].key == "bsr" => return Ok(vec![Cmd::Save]),
                Pos::Head(_) => {
                    s.forward();
                }
                Pos::Cell(_, r, _) if r + 1 < s.grids[0].rows.len() => s.pos = Pos::Cell(0, r + 1, 0),
                Pos::Cell(..) => s.pos = head(s, "interest"),
            }
            return Ok(vec![]);
        }
        if let Some(c) = forms::critical_sheet(s).or_else(|| forms::batch_setup(s)).or_else(|| forms::serial_setup(s)) {
            return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(c)))]);
        }
        if let (What::Batch, Pos::Cell(0, r, c)) = (&s.what, s.pos) {
            let grid = &s.grids[0];
            if c == 0 && s.current().0.is_empty() {
                return Ok(vec![Cmd::Save]);
            }
            let last = !(c + 1..grid.cols.len()).any(|n| grid.open(r, n));
            let used: i64 = forms::batch_list(s).iter().map(|b| b.qty).sum();
            if last && r + 1 == grid.rows.len() && s.batch.as_ref().is_some_and(|b| used >= b.qty) {
                return Ok(vec![Cmd::Save]);
            }
            s.forward();
            forms::batch_prefill(s);
            return Ok(vec![]);
        }
        if matches!((&s.what, s.pos), (What::Openings(_) | What::Cheques(_), Pos::Cell(0, _, 0))) && s.current().0.is_empty() {
            return Ok(vec![Cmd::Save]);
        }
        if matches!(s.what, What::Levels(_)) && s.pos == Pos::Cell(0, s.grids[0].rows.len() - 1, s.grids[0].cols.len() - 1) {
            return Ok(vec![Cmd::Save]);
        }
        if s.what == What::BulkTax && s.pos == Pos::Cell(0, s.grids[0].rows.len() - 1, 3) {
            return Ok(vec![Cmd::Save]);
        }
        Ok(if s.forward() { vec![] } else { vec![Cmd::Save] })
    }

    fn end_of_list(&mut self, s: &mut Sheet) -> Vec<Cmd> {
        s.edit = None;
        let Pos::Cell(g, ..) = s.pos else { return vec![] };
        if s.go_grid(g + 1) { vec![] } else { vec![Cmd::Save] }
    }

    fn choose(&mut self, s: &mut Sheet, o: Opt) -> Res<Vec<Cmd>> {
        if o.0 == END {
            return Ok(self.end_of_list(s));
        }
        self.accept(s, Some(o))?;
        self.step(s)
    }

    fn sheet_key_inner(&mut self, s: &mut Sheet, k: Key) -> Res<Vec<Cmd>> {
        let picking = s.edit.is_some() && matches!(s.kind(), K::Pick(_));
        let sheet = |x: Sheet| Ok(vec![Cmd::Push(Screen::Sheet(Box::new(x)))]);
        if s.cancelled && !matches!(k, Key::Escape | Key::F5 | Key::F6 | Key::F8 | Key::PageUp | Key::PageDown) {
            return Err(voucher::CANCELLED.into());
        }
        match k {
            Key::Enter | Key::Tab => {
                if picking && s.opts.is_empty() && s.edit.as_deref() == Some("") {
                    s.edit = None;
                    return self.step(s);
                }
                if picking {
                    let o = s.matches().get(s.hl).cloned().ok_or_else(|| if let K::Pick(src) = s.kind() { src.no_match() } else { "" })?;
                    return self.choose(s, o);
                }
                if s.edit.is_some() {
                    self.accept(s, None)?;
                } else if matches!(s.kind(), K::Pick(_)) && s.current().0.is_empty() && !s.optional() {
                    if let (What::Voucher(v), Pos::Cell(0, r, 0)) = (&s.what, s.pos) {
                        if v.kind() == Kind::Accounting && !forms::single_entry(*v) && r > 1 && s.grids[0].foot.len() == 2 && s.grids[0].foot[0].1 == s.grids[0].foot[1].1 {
                            return Ok(vec![Cmd::Save]);
                        }
                    }
                    s.start(self.db.as_ref(), String::new())?;
                    return Ok(vec![]);
                }
                self.step(s)
            }
            Key::ArrowDown if picking => {
                s.hl = (s.hl + 1).min(s.matches().len().saturating_sub(1));
                Ok(vec![])
            }
            Key::ArrowUp if picking => {
                s.hl = s.hl.saturating_sub(1);
                Ok(vec![])
            }
            Key::ArrowLeft | Key::ArrowRight if s.kind() == K::Alarm => {
                let now = alarms::LEVELS.iter().position(|l| *l == s.current().0).unwrap_or(0);
                s.put(0, alarms::LEVELS[now.saturating_add_signed(if k == Key::ArrowLeft { -1 } else { 1 }).min(alarms::LEVELS.len() - 1)].into());
                s.dirty = true;
                Ok(vec![])
            }
            Key::ArrowDown | Key::ArrowUp | Key::ArrowLeft | Key::ArrowRight => {
                let typed = s.edit.is_some();
                self.accept(s, None)?;
                if (typed || forms::number_open(s)) && self.stops(s, Held::Key(k))? {
                    return Ok(vec![]);
                }
                match (k, s.pos) {
                    (Key::ArrowLeft, _) => s.side(-1),
                    (Key::ArrowRight, Pos::Cell(..)) => s.side(1),
                    (Key::ArrowDown, Pos::Cell(g, r, c)) if r + 1 < s.grids[g].rows.len() && s.grids[g].open(r + 1, c) => s.pos = Pos::Cell(g, r + 1, c),
                    (Key::ArrowUp, Pos::Cell(g, r, c)) if r > 0 && s.grids[g].open(r - 1, c) => s.pos = Pos::Cell(g, r - 1, c),
                    (Key::ArrowUp, _) => s.back(),
                    (_, Pos::Head(_)) => {
                        s.forward();
                    }
                    _ => {}
                }
                if let Some(db) = &self.db {
                    forms::recalc(db, s)?;
                }
                Ok(vec![])
            }
            Key::Escape => {
                if s.edit.take().is_some() {
                    return Ok(vec![]);
                }
                if s.what == What::Batch {
                    return Ok(vec![Cmd::QuitBatch]);
                }
                if s.what == What::Serial {
                    return Ok(vec![Cmd::QuitSerial]);
                }
                if s.overlay() {
                    return Ok(vec![Cmd::Pop]);
                }
                if matches!(s.what, What::Report(_)) {
                    return Ok(vec![Cmd::Pop]);
                }
                let lines = s.grids.first().is_some_and(|g| g.rows.iter().any(|r| !r.c[0].t.is_empty()));
                let yes = !s.dirty || matches!(s.what, What::Voucher(_)) && (s.id > 0 || !lines);
                let quit = match s.what {
                    What::Voucher(v) if s.dirty && s.id == 0 => Do::Blank(v),
                    _ => Do::Pop,
                };
                Ok(vec![Cmd::Ask(ask("Quit ?", if s.dirty { "What you entered is not saved. Do you want to quit ?" } else { "Do you want to quit ?" }, quit, yes))])
            }
            Key::F2 => {
                if picking && s.edit.as_deref() == Some("") {
                    s.edit = None;
                }
                let typed = s.edit.is_some();
                self.accept(s, None)?;
                if (typed || forms::number_open(s)) && self.stops(s, Held::Key(k))? {
                    return Ok(vec![]);
                }
                let straight = std::mem::take(&mut s.straight);
                if let (What::Voucher(_), Pos::Cell(0, ..), false) = (&s.what, s.pos, straight) {
                    if s.grids.len() > 1 {
                        s.pos = Pos::Cell(1, 0, s.grids[1].first(0));
                        self.db.as_ref().map_or(Ok(()), |db| forms::recalc(db, s))?;
                        return Ok(vec![]);
                    }
                }
                Ok(vec![Cmd::Save])
            }
            Key::F3 => {
                let K::Pick(src) = s.kind() else { return Err("F3 adds a new master from a list field".into()) };
                let m = match src {
                    Src::Account | Src::Party | Src::CashBank | Src::Bank => Master::Account,
                    Src::Group => Master::AccountGroup,
                    Src::Item => Master::Item,
                    Src::Simple(x) => Master::Simple(x),
                    Src::Sundry => Master::Sundry,
                    Src::Bom => Master::Bom,
                    Src::Series(_) => Master::Series,
                    Src::TaxCategory => Master::TaxCategory,
                    Src::Transporter => {
                        let typed = s.edit.take().unwrap_or_default();
                        return sheet(forms::transporter_sheet(&typed));
                    }
                    _ => return Err("This list is fixed, so nothing can be added to it".into()),
                };
                let typed = s.edit.clone().unwrap_or_default();
                s.start(self.db.as_ref(), typed.clone())?;
                let mut n = forms::master_sheet(self.db()?, m, 0)?;
                n.nested = true;
                if let Src::Series(v) = src {
                    n.set("vtype", VType::ALL.iter().position(|x| *x == v).map_or(0, |i| i as i64 + 1), v.title());
                    n.head[0].k = K::Show;
                    n.pos = Pos::Head(1);
                }
                if !typed.is_empty() {
                    forms::commit(self.db.as_ref(), &mut n, &typed, None)?;
                }
                sheet(n)
            }
            Key::F4 if matches!(s.what, What::Import(_)) => {
                if self.quiet {
                    return Ok(vec![]);
                }
                if let Some(p) = pick::file("Choose the file to import", "Excel and CSV files\0*.xlsx;*.xlsm;*.xls;*.csv") {
                    s.edit = None;
                    s.set("file", 0, p.to_string_lossy());
                    return Ok(vec![Cmd::Note("File chosen. Press F2 to check it".into())]);
                }
                Ok(vec![])
            }
            Key::F4 if s.what == What::InvoiceSetup => {
                if !s.yes("inv_logo") {
                    return Err("Set Print Logo to Y first".into());
                }
                if !matches!(s.pos, Pos::Head(i) if s.head[i].key == "inv_logo_path") {
                    self.accept(s, None)?;
                }
                if let Some(p) = if self.quiet { self.picked.take() } else { pick::file("Choose the logo picture", "Pictures\0*.png;*.jpg;*.jpeg;*.gif;*.bmp") } {
                    s.edit = None;
                    s.set("inv_logo_path", 0, p.to_string_lossy());
                    s.dirty = true;
                }
                Ok(vec![])
            }
            Key::F4 | Key::F7 if s.what == What::BackupSetup => {
                let Pos::Head(at) = s.pos else { return Ok(vec![]) };
                if at >= backup::DAYS.len() {
                    return Err("Move to a day first".into());
                }
                if k == Key::F7 {
                    let t = s.current().0;
                    for d in &backup::DAYS[at + 1..] {
                        s.set(d, 0, &*t);
                    }
                    s.dirty = true;
                    return Ok(vec![Cmd::Note("Copied to the days below".into())]);
                }
                if let Some(p) = if self.quiet { None } else { pick::folder() } {
                    s.edit = None;
                    s.set(backup::DAYS[at], 0, p.to_string_lossy());
                    s.dirty = true;
                }
                Ok(vec![])
            }
            Key::F5 if matches!(s.what, What::Import(_)) => {
                let kind = forms::import_kind(s);
                self.write_open("Exports", &format!("Sample {}", kind.title()), "xlsx", kind.sample()?)?;
                Ok(vec![Cmd::Note(format!("{}. Fill it in, save it, then press F4 to choose it", self.msg))])
            }
            Key::F4 if matches!(s.what, What::Voucher(v) if forms::manual_tax(v, s.text("stype"))) && !matches!(s.pos, Pos::Head(i) if s.head[i].key == "narr") => {
                self.db.as_ref().map_or(Ok(()), |db| forms::apply_tax(db, s))?;
                Ok(vec![])
            }
            Key::F4 => {
                if !matches!(s.pos, Pos::Head(i) if s.head[i].key == "narr") {
                    return Err("F4 shows standard narrations in the Narration field".into());
                }
                let list = self.db()?.simple(crate::db::Simple::Narration)?;
                if list.is_empty() {
                    return Err("There are no standard narrations yet. Add them under Administration > Masters".into());
                }
                let typed = s.current().0;
                let i = list.iter().position(|n| n.1 == typed).map_or(0, |i| (i + 1) % list.len());
                s.put(0, list[i].1.clone());
                s.dirty = true;
                Ok(vec![Cmd::Note("F4 again shows the next narration".into())])
            }
            Key::F5 => match s.what {
                What::Voucher(v) => Ok(vec![Cmd::Act(Act::Voucher(v, Op::List))]),
                What::Master(m) => Ok(vec![Cmd::Act(Act::Master(m, Op::List))]),
                _ => Ok(vec![]),
            },
            Key::F6 => match s.what {
                What::Voucher(_) if s.dirty => Err("Save or quit this voucher before changing its type".into()),
                What::Voucher(_) => Ok(vec![Cmd::Push(pick_type(PickFor::Type, "Change Voucher Type"))]),
                _ => Ok(vec![]),
            },
            Key::F7 if s.what == What::Serial => {
                self.accept(s, None)?;
                forms::serial_key(s, false)?;
                Ok(vec![])
            }
            Key::F9 if s.what == What::Serial => {
                if let (true, None, Pos::Cell(0, r, _)) = (forms::serial_inward(s), &s.edit, s.pos) {
                    let grid = &mut s.grids[0];
                    grid.rows.remove(r);
                    grid.rows.push(grid.blank());
                    s.dirty = true;
                }
                Ok(vec![])
            }
            Key::F7 => {
                let What::Voucher(v) = s.what else { return Ok(vec![]) };
                let old = match s.pos {
                    Pos::Cell(g, r, c) if r > 0 => s.grids[g].rows[r - 1].c[c].clone(),
                    Pos::Cell(g, r, c) => self.last.get(v.code()).and_then(|l| l.grids[g].rows.get(r)).map(|x| x.c[c].clone()).unwrap_or_default(),
                    Pos::Head(i) => self.last.get(v.code()).map(|l| Cell { t: l.head[i].t.clone(), id: l.head[i].id, off: false }).unwrap_or_default(),
                };
                if old.t.is_empty() {
                    return Err("There is no earlier value to repeat".into());
                }
                s.edit = None;
                forms::commit(self.db.as_ref(), s, &old.t, Some((old.id, old.t.clone(), String::new())))?;
                self.step(s)
            }
            Key::F8 if s.id > 0 => match s.what {
                What::Voucher(_) => Ok(vec![Cmd::Ask(ask("Delete ?", "Delete this voucher ? This cannot be undone.", Do::DeleteVoucher(s.id), false))]),
                What::Master(m) => Ok(vec![Cmd::Ask(ask("Delete ?", "Delete this master ? This cannot be undone.", Do::DeleteMaster(m, s.id), false))]),
                What::User => Ok(vec![Cmd::Ask(ask("Delete ?", format!("Delete the user {} ?", s.text("name")), Do::DeleteUser(s.id), false))]),
                _ => Ok(vec![]),
            },
            Key::F9 if s.edit.is_none() => {
                if let (What::Levels(_), Pos::Cell(g, r, _)) = (&s.what, s.pos) {
                    s.grids[g].rows[r].c.iter_mut().skip(1).for_each(|c| c.t.clear());
                    s.dirty = true;
                } else if let Pos::Cell(g, r, _) = s.pos {
                    if s.grids[g].rows[r].tax {
                        s.taxed = false;
                    }
                    let grid = &mut s.grids[g];
                    if grid.rows.len() > 1 { grid.rows.remove(r); } else { grid.rows[0] = grid.blank(); }
                    let r = r.min(grid.rows.len() - 1);
                    s.pos = Pos::Cell(g, r, grid.first(r));
                    s.dirty = true;
                    match s.what {
                        What::Bills(a) => forms::bills_foot(s, a),
                        What::Openings(a) => forms::openings_foot(s, a),
                        What::Cheques(_) => forms::cheques_foot(s),
                        What::Batch => forms::batch_prefill(s),
                        _ => {}
                    }
                    if let (What::Voucher(v), Some(db)) = (&s.what, &self.db) {
                        if v.kind() == Kind::Accounting {
                            forms::drop_unused(s, *v);
                        }
                        forms::recalc(db, s)?;
                    }
                }
                Ok(vec![])
            }
            Key::F11 => {
                let What::Voucher(v) = s.what else { return Ok(vec![]) };
                if !picks_from_others(v) {
                    return Ok(vec![]);
                }
                let party = s.pick_id("party");
                if party == 0 {
                    return Err("Select the party first, then press F11 to pick its orders or challans".into());
                }
                let db = self.db()?;
                let mut list = vec![];
                for t in VType::ALL.iter().filter(|t| t.next().contains(&v)) {
                    let mut q = db.conn.prepare("SELECT id,number,date FROM voucher WHERE vtype=? AND party_id=? ORDER BY date DESC").map_err(e2s)?;
                    let rows: Vec<(i64, String, String)> = q.query_map(rusqlite::params![t.code(), party], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(e2s)?.collect::<Result<_, _>>().map_err(e2s)?;
                    for (id, n, d) in rows {
                        if voucher::remaining(db, id, 0)?.values().any(|q| money::whole(*q) > 0) {
                            list.push((id, format!("{} {n}", t.title()), money::show_date(money::from_iso(&d))));
                        }
                    }
                }
                if list.is_empty() {
                    return Err("This party has no pending documents to pick from".into());
                }
                sheet(pick_sheet(PickFor::Source, "Pick from Document", list))
            }
            Key::F12 => {
                self.clip = Some(s.clone());
                Ok(vec![Cmd::Note("Copied. Alt + F12 pastes it into a new entry of the same type".into())])
            }
            Key::PageUp | Key::PageDown => {
                let What::Voucher(v) = s.what else { return Ok(vec![]) };
                if s.dirty {
                    return Err("Save or quit this voucher first".into());
                }
                let db = self.db()?;
                match voucher::neighbour(db, v, s.id, k == Key::PageDown)? {
                    Some(id) => Ok(vec![Cmd::Replace(Box::new(forms::from_draft(db, &voucher::load(db, id)?)?))]),
                    None => Err("There are no more vouchers this way".into()),
                }
            }
            Key::Home | Key::End | Key::Backspace if s.edit.is_none() && !matches!(s.kind(), K::Show | K::YesNo | K::Alarm | K::Button) => {
                let t = if matches!(s.kind(), K::Pick(_)) { String::new() } else { s.current().0 };
                s.start(self.db.as_ref(), t)?;
                Ok(vec![])
            }
            Key::Delete if s.edit.is_none() && matches!(s.kind(), K::Text | K::Upper | K::Money | K::Qty | K::Pct | K::Int) => {
                forms::commit(self.db.as_ref(), s, "", None)?;
                Ok(vec![])
            }
            _ => Ok(vec![]),
        }
    }

    fn sheet_mod_key(&mut self, k: Key, m: Modifiers) -> Option<Vec<Cmd>> {
        let s = self.top_sheet()?;
        if let (What::Batch, true, Some(mode)) = (&s.what, m.alt, batch_key(k)) {
            forms::batch_mode(s, mode);
            return Some(vec![]);
        }
        if s.what == What::Serial && m.alt && k == Key::F7 {
            let done = forms::serial_key(s, true);
            return Some(done.err().map(Cmd::Msg).into_iter().collect());
        }
        match k {
            Key::R if m.alt => Some(self.sheet_key(Key::F7)),
            Key::X if m.alt && s.id > 0 && matches!(s.what, What::Voucher(_)) => {
                let (id, off) = (s.id, s.cancelled);
                if off {
                    return Some(vec![Cmd::Ask(ask("Voucher Activation !", "Do you want to Activate this Voucher?", Do::Activate, false))]);
                }
                if let Err(e) = self.db().and_then(|db| voucher::free(db, id)) {
                    return Some(vec![Cmd::Msg(e)]);
                }
                Some(vec![Cmd::Ask(ask("Voucher Cancellation !", "Do you want to Cancel this Voucher?\n\nWhat is entered on its lines is removed for good. It cannot be brought back, even if you activate the voucher later.", Do::CancelNote, false))])
            }
            Key::P if s.id > 0 && matches!(s.what, What::Voucher(_)) => {
                let id = s.id;
                Some(self.do_it(Do::Print(id)).err().map(Cmd::Msg).into_iter().collect())
            }
            Key::M => {
                let (id, K::Pick(src)) = (s.current().1, s.kind()) else { return None };
                let m = match src {
                    Src::Item => Master::Item,
                    Src::Account | Src::Party | Src::CashBank | Src::Bank => Master::Account,
                    Src::Sundry => Master::Sundry,
                    Src::TaxCategory => Master::TaxCategory,
                    _ => return None,
                };
                if id <= 0 {
                    return Some(vec![Cmd::Msg("Select a master first".into())]);
                }
                Some(match self.db().and_then(|d| forms::master_sheet(d, m, id)) {
                    Ok(x) => vec![Cmd::Push(Screen::Sheet(Box::new(x)))],
                    Err(e) => vec![Cmd::Msg(e)],
                })
            }
            Key::F12 if m.alt => {
                let typed = s.id == 0 && (s.dirty || s.edit.as_deref().is_some_and(|e| !e.is_empty()));
                let what = s.what.clone();
                let fits = matches!(what, What::Voucher(_)) && self.clip.as_ref().is_some_and(|c| c.what == what);
                Some(if typed && fits { vec![Cmd::Ask(ask("Paste ?", "Replace what you have entered with the copied voucher ?", Do::Paste, false))] } else { self.paste() })
            }
            _ => None,
        }
    }

    fn paste(&mut self) -> Vec<Cmd> {
        let Some(mut c) = self.clip.clone() else { return vec![Cmd::Msg("Nothing has been copied yet".into())] };
        let Some(s) = self.top_sheet() else { return vec![] };
        if s.id > 0 || s.what != c.what {
            return vec![Cmd::Msg("Paste works in a new entry of the same type".into())];
        }
        (c.id, c.source, c.dirty, c.due_seen, c.due, c.edit) = (0, 0, true, false, None, None);
        (c.cancelled, c.number_seen) = (false, None);
        c.grids.iter_mut().flat_map(|g| &mut g.rows).for_each(|r| r.serials.clear());
        c.adj.clear();
        c.refs.clear();
        tds::strip(&mut c);
        c.openings.clear();
        c.cheques.clear();
        c.title = s.title.clone();
        c.set("no", 0, "");
        if let What::Voucher(v) = c.what {
            c.set("date", 0, s.text("date"));
            let ready = self.db().and_then(|db| {
                let only_main = db.series(v)?.is_empty();
                c.head.iter_mut().filter(|f| f.key == "series").for_each(|f| f.skip = only_main);
                forms::recalc(db, &mut c)
            });
            if let Err(e) = ready {
                return vec![Cmd::Msg(e)];
            }
        }
        vec![Cmd::Replace(Box::new(c))]
    }

    fn step_back(&mut self) -> Vec<Cmd> {
        let Some(Screen::Sheet(mut s)) = self.stack.pop() else { return vec![] };
        if matches!(s.kind(), K::Pick(_)) && s.edit.as_deref() == Some("") {
            s.edit = None;
        }
        let typed = s.edit.is_some() || s.passed;
        let r = self.accept(&mut s, None).and_then(|_| {
            if (typed || forms::number_open(&s)) && self.stops(&mut s, Held::Back)? {
                return Ok(());
            }
            s.previous();
            self.db.as_ref().map_or(Ok(()), |db| forms::recalc(db, &mut s))
        });
        self.stack.push(Screen::Sheet(s));
        r.err().map(Cmd::Msg).into_iter().collect()
    }

    fn sheet_text(&mut self, t: &str) -> Vec<Cmd> {
        let Some(Screen::Sheet(s)) = self.stack.last_mut() else { return vec![] };
        if s.cancelled {
            return vec![Cmd::Msg(voucher::CANCELLED.into())];
        }
        if s.what == What::Serial {
            if t.contains(['\n', '\r']) {
                return forms::serial_paste(s, t).err().map(Cmd::Msg).into_iter().collect();
            }
            if let (false, " ", Pos::Cell(0, r, _)) = (forms::serial_inward(s), t, s.pos) {
                forms::serial_toggle(s, r);
                return vec![];
            }
        }
        let kind = s.kind();
        match (&mut s.edit, kind) {
            (Some(e), _) => {
                e.push_str(t);
                s.hl = 0;
                s.fresh = true;
            }
            (None, K::Show | K::Button) => {}
            (None, K::Alarm) => {
                if let Some(l) = alarms::LEVELS.iter().find(|l| l[..1].eq_ignore_ascii_case(t)) {
                    s.put(0, l.to_string());
                    s.dirty = true;
                }
            }
            (None, K::YesNo) => {
                if t.eq_ignore_ascii_case("y") || t.eq_ignore_ascii_case("n") {
                    s.put(0, t.to_uppercase());
                    s.dirty = true;
                    forms::clear_toggle(s);
                    forms::backup_toggle(s);
                    forms::logo_toggle(s);
                    forms::counter_toggle(s);
                    forms::level_toggle(s);
                    forms::batch_toggle(s);
                    forms::history_toggle(s);
                    if let Err(e) = forms::tds_changed(self.db.as_ref(), s) {
                        return vec![Cmd::Msg(e)];
                    }
                }
            }
            (None, _) => {
                if let Err(e) = s.start(self.db.as_ref(), t.trim_start().to_string()) {
                    return vec![Cmd::Msg(e)];
                }
            }
        }
        vec![]
    }

    fn tab_key(&mut self, k: Key, m: Modifiers) -> Vec<Cmd> {
        self.tab_key_inner(k, m).unwrap_or_else(|e| vec![Cmd::Msg(e)])
    }

    fn tab_key_inner(&mut self, k: Key, _m: Modifiers) -> Res<Vec<Cmd>> {
        let Some(Screen::Tab(t)) = self.stack.last_mut() else { return Ok(vec![]) };
        let last = t.table.rows.len().saturating_sub(1);
        t.moved = true;
        match k {
            Key::ArrowDown => t.sel = (t.sel + 1).min(last),
            Key::ArrowUp => t.sel = t.sel.saturating_sub(1),
            Key::PageDown => t.sel = (t.sel + 20).min(last),
            Key::PageUp => t.sel = t.sel.saturating_sub(20),
            Key::Home => t.sel = 0,
            Key::End => t.sel = last,
            Key::ArrowLeft => (t.right, t.slide) = (false, -160.0),
            Key::ArrowRight => (t.right, t.slide) = (true, 160.0),
            Key::Escape if t.view == View::Companies && self.db.is_none() => return Ok(vec![Cmd::Ask(self.ask_exit())]),
            Key::Escape => return Ok(vec![Cmd::Pop]),
            Key::F2 | Key::Enter if matches!(t.view, View::Import(_)) => return self.ask_import(),
            Key::R if matches!(t.view, View::Import(_)) => {
                self.recheck_import()?;
            }
            Key::F2 if matches!(t.view, View::Report(_)) => return Ok(vec![Cmd::Pop]),
            Key::Enter => return self.tab_enter(),
            Key::F3 => {
                let mut s = Sheet::new(What::Find, "Search", vec![Fld::new("find", "Text to find", K::Text).val(t.find.clone()).at(14.0, 14.0, 110.0, 280.0)], vec![]);
                s.dirty = false;
                return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(s)))]);
            }
            Key::F4 if matches!(t.view, View::Report(r) if r.bank_list()) => {
                let key = t.table.rows.get(t.sel).map_or(bank::Key::None, |r| r.key);
                if key == bank::Key::None {
                    return Err("Select an entry first, then press F4 to give its clearing date".into());
                }
                return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(forms::clear_sheet(self.db()?, key)?)))]);
            }
            Key::F8 => {
                let link = t.table.rows.get(t.sel).map_or(Link::None, |r| r.link);
                return Ok(match link {
                    Link::Voucher(id) => vec![Cmd::Ask(ask("Delete ?", "Delete this voucher ? This cannot be undone.", Do::DeleteVoucher(id), false))],
                    Link::Master(k, id) if !matches!(t.view, View::Report(_)) => vec![Cmd::Ask(ask("Delete ?", "Delete this master ? This cannot be undone.", Do::DeleteMaster(k, id), false))],
                    _ => vec![],
                });
            }
            Key::F9 if t.sel <= last && !t.table.rows.is_empty() && !matches!(t.view, View::Companies | View::Backups) => {
                t.table.rows.remove(t.sel);
                t.sel = t.sel.min(t.table.rows.len().saturating_sub(1));
                self.msg = "Row hidden. Press R to show everything again. Totals still include hidden rows".into();
                self.good.clone_from(&self.msg);
            }
            Key::N if t.view == View::Companies => return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(forms::company_sheet(None, self.today))))]),
            Key::B if t.view == View::Companies => {
                let note = Plan::load(&self.dir).not_searched();
                if self.backups().is_empty() {
                    return Err(note.unwrap_or_else(|| "There are no backups yet".into()));
                }
                let list = Filter { from: self.today, to: self.today, account: 0, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), profit: Default::default(), numbers: Default::default(), analysis: Default::default() };
                let mut cmds = vec![Cmd::Push(Screen::Tab(Box::new(self.load_tab(View::Backups, list)?)))];
                cmds.extend(note.map(Cmd::Msg));
                return Ok(cmds);
            }
            Key::R => {
                self.refresh();
                self.msg = "Refreshed".into();
                self.good.clone_from(&self.msg);
            }
            Key::E if !matches!(t.view, View::Companies | View::Backups) => {
                let (name, csv) = (t.table.title.clone(), t.table.csv());
                self.write_open("Exports", &name, "csv", &csv)?;
            }
            Key::P if !matches!(t.view, View::Companies | View::Backups) => {
                let table = t.table.clone();
                let html = print::report(&self.db()?.company()?.name, &table);
                self.write_open("Print", &table.title, "html", &html)?;
            }
            _ => {}
        }
        Ok(vec![])
    }

    fn tab_enter(&mut self) -> Res<Vec<Cmd>> {
        let Some(Screen::Tab(t)) = self.stack.last() else { return Ok(vec![]) };
        if t.view == View::Companies {
            return Ok(match t.paths.get(t.sel) {
                Some(p) => vec![Cmd::OpenCompany(p.clone())],
                None => vec![Cmd::Push(Screen::Sheet(Box::new(forms::company_sheet(None, self.today))))],
            });
        }
        if t.view == View::Backups {
            let Some(p) = t.paths.get(t.sel).cloned() else { return Ok(vec![]) };
            if Db::peek(&p).is_err() {
                return Err("This file cannot be read, so it cannot be restored".into());
            }
            let to = Db::restore_copy(&p, &self.dir)?;
            self.stack.pop();
            self.refresh();
            if let Some(Screen::Tab(t)) = self.stack.last_mut() {
                (t.sel, t.moved) = (t.paths.iter().position(|x| *x == to).unwrap_or(0), true);
            }
            return Ok(vec![Cmd::Note(format!("The backup was restored as a separate company file: {}", to.display()))]);
        }
        let Some(r) = t.table.rows.get(t.sel) else { return Ok(vec![]) };
        let link = if t.right && r.link2 != Link::None || r.link == Link::None { r.link2 } else { r.link };
        let drill = |report, account, item| {
            let mut f = Filter { account, item, ..t.filter.clone() };
            if let View::Report(r) = t.view {
                if r.point() {
                    f.from = money::fy_start(f.to).max(self.db()?.company()?.books_from);
                }
            }
            Ok(vec![Cmd::Push(Screen::Tab(Box::new(self.load_tab(View::Report(report), f)?)))])
        };
        match link {
            Link::Voucher(id) => {
                let db = self.db()?;
                Ok(vec![Cmd::Push(Screen::Sheet(Box::new(forms::from_draft(db, &voucher::load(db, id)?)?)))])
            }
            Link::Ledger(id) => drill(Report::Ledger, id, 0),
            Link::Item(id) => drill(Report::StockLedger, 0, id),
            Link::Party(id) => drill(Report::ProfitParty, id, 0),
            Link::Sold(id) => drill(Report::ProfitItemBills, 0, id),
            Link::Serial(row) => {
                let (item, no) = crate::serial::numbered(self.db()?, row)?;
                let mut f = Filter { item, ..t.filter.clone() };
                (f.analysis.serial.who, f.analysis.serial.no, f.analysis.serial.partial) = (crate::serial::Who::Item, no, false);
                Ok(vec![Cmd::Push(Screen::Tab(Box::new(self.load_tab(View::Report(Report::SerialHistory), f)?)))])
            }
            Link::Batches(id) => {
                let mut f = Filter { item: id, ..t.filter.clone() };
                f.analysis.batch.drill = true;
                Ok(vec![Cmd::Push(Screen::Tab(Box::new(self.load_tab(t.view, f)?)))])
            }
            Link::Pending(id, recv) => drill(if recv { Report::FifoReceivable } else { Report::FifoPayable }, id, 0),
            Link::Bills(id) => {
                let mut f = Filter { account: id, ..t.filter.clone() };
                f.analysis.ageing.detail = true;
                Ok(vec![Cmd::Push(Screen::Tab(Box::new(self.load_tab(t.view, f)?)))])
            }
            Link::Master(k, id) => Ok(vec![Cmd::Push(Screen::Sheet(Box::new(forms::master_sheet(self.db()?, k, id)?)))]),
            Link::Cheques(side, before) => {
                let mut f = t.filter.clone();
                f.bank = bank::Options { status: Some(f.to), narration: self.db()?.setting("brs_narr") == "Y", behind: Some((side, before)), ..Default::default() };
                Ok(vec![Cmd::Push(Screen::Tab(Box::new(self.load_tab(View::Report(Report::BankUncleared), f)?)))])
            }
            Link::None => Ok(vec![]),
        }
    }

    fn event(&mut self, e: Event) {
        match e {
            Event::Key { key, modifiers, .. } => {
                if let Some(d) = &mut self.dlg {
                    let n = d.btns.len();
                    match key {
                        Key::ArrowLeft | Key::ArrowUp => d.sel = (d.sel + n - 1) % n,
                        Key::ArrowRight | Key::ArrowDown | Key::Tab => d.sel = (d.sel + 1) % n,
                        Key::Enter => self.answer(None),
                        Key::Escape => self.answer(Some(n - 1)),
                        Key::Y => self.answer(Some(0)),
                        Key::N => {
                            let no = d.btns.iter().position(|b| b.0 == "No").unwrap_or(n - 1);
                            self.answer(Some(no));
                        }
                        _ => {}
                    }
                    return;
                }
                self.msg.clear();
                let cmds = if let (true, Some(v)) = (modifiers.ctrl || modifiers.alt, if self.menu_open { None } else { self.sheet_mod_key(key, modifiers) }) {
                    v
                } else if let Some(v) = self.global(key, modifiers) {
                    v
                } else if modifiers.ctrl || modifiers.alt {
                    vec![]
                } else if self.menu_open {
                    self.menu_key(key)
                } else {
                    match self.stack.last() {
                        Some(Screen::Sheet(s)) if key == Key::Tab && modifiers.shift || key == Key::Backspace && s.nothing_typed() => self.step_back(),
                        Some(Screen::Sheet(_)) => self.sheet_key(key),
                        Some(Screen::Tab(_)) => self.tab_key(key, modifiers),
                        Some(Screen::Keys) if key == Key::Escape => vec![Cmd::Pop],
                        Some(Screen::Series(_)) => self.series_key(key),
                        None if key == Key::Escape => vec![Cmd::Ask(self.ask_exit())],
                        None if matches!(key, Key::ArrowDown | Key::ArrowUp | Key::Enter | Key::Home | Key::End) => {
                            (self.menu_open, self.menu_moved, self.peek) = (true, true, false);
                            vec![]
                        }
                        _ => vec![],
                    }
                };
                self.run(cmds);
            }
            Event::Text(t) | Event::Paste(t) if self.dlg.is_none() && !self.menu_open => {
                let cmds = self.sheet_text(&t);
                self.run(cmds);
            }
            _ => {}
        }
    }

    fn refuse(&mut self, e: String) -> Vec<Cmd> {
        self.wrong.clone_from(&e);
        vec![Cmd::Msg(e)]
    }

    fn answer(&mut self, n: Option<usize>) {
        let Some(d) = self.dlg.take() else { return };
        let what = d.btns[n.unwrap_or(d.sel)].1;
        if let Err(e) = self.do_it(what) {
            self.wrong.clone_from(&e);
            self.msg = e;
        }
        self.freshen();
        self.questions();
    }

    fn take_events(&self, ctx: &egui::Context) -> Vec<Event> {
        let editing = self.dlg.is_none() && !self.menu_open && matches!(self.stack.last(), Some(Screen::Sheet(s)) if s.edit.is_some());
        let blank = matches!(self.stack.last(), Some(Screen::Sheet(s)) if s.nothing_typed());
        let numbers = self.dlg.is_none() && !self.menu_open && matches!(self.stack.last(), Some(Screen::Sheet(s)) if s.what == What::Serial);
        let ours = |k: Key, m: Modifiers| {
            let edit_key = !(k == Key::Backspace && blank) && matches!(k, Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End | Key::Backspace | Key::Delete);
            let clip = m.ctrl && !m.alt && matches!(k, Key::A | Key::C | Key::V | Key::X | Key::Z | Key::Y);
            let letter = !m.ctrl && !m.alt && k.name().len() == 1;
            !(k == Key::F4 && m.alt) && (!editing || !(edit_key || clip || letter || k == Key::Space || k == Key::Minus || k == Key::Period))
        };
        ctx.input_mut(|i| {
            let alt = i.modifiers.alt && !i.modifiers.ctrl;
            let any = i.events.iter().any(|e| matches!(e, Event::Key { key, pressed: true, modifiers, .. } if ours(*key, *modifiers)));
            let mut out = vec![];
            i.events.retain(|e| match e {
                Event::Key { key, pressed: true, modifiers, .. } if ours(*key, *modifiers) => {
                    out.push(e.clone());
                    false
                }
                Event::Text(_) if alt => false,
                Event::Paste(t) if numbers && t.contains(['\n', '\r']) => {
                    out.push(e.clone());
                    false
                }
                Event::Text(_) | Event::Paste(_) if !editing || any => {
                    out.push(e.clone());
                    false
                }
                _ => true,
            });
            out
        })
    }

    pub fn ui(&mut self, ctx: &egui::Context) {
        ctx.options_mut(|o| (o.input_options.max_click_dist, o.input_options.max_click_duration, o.input_options.max_double_click_delay) = (24.0, 5.0, 0.5));
        let asked = self.dlg.is_some();
        let events = self.take_events(ctx);
        if self.msg != self.good && events.iter().any(|e| matches!(e, Event::Key { pressed: true, .. })) {
            self.toast.0.clear();
        }
        for e in events {
            if asked && matches!(e, Event::Text(_)) {
                continue;
            }
            self.event(e);
        }
        if let Some(p) = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone())) {
            self.set_import_file(&p);
        }
        if ctx.input(|i| i.viewport().close_requested()) && !self.exit && (self.db.is_some() || self.unsaved()) {
            self.asked_to_close();
            if !self.exit {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
        }
        if self.exit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.bars(ctx);
        let mut cmds = vec![];
        let open = self.menu_open;
        let (mut left, mut head) = (0.0, None);
        let bar = egui::TopBottomPanel::top("menubar").exact_height(HEAD).show_separator_line(false).frame(egui::Frame::NONE.fill(Color32::WHITE)).show(ctx, |ui| {
            let r = ui.max_rect();
            ui.painter().hline(r.x_range(), r.bottom() - 0.5, (1.0, LINE));
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.horizontal_centered(|ui| {
                ui.add_space(6.0);
                for (i, (title, _)) in menu::SECTIONS.iter().enumerate() {
                    let (r, resp) = menu_head(ui, title, i == self.section && self.menu_open);
                    let moved = resp.hovered() && ui.input(|x| x.pointer.delta() != egui::Vec2::ZERO);
                    if self.dlg.is_none() && (resp.clicked() || moved) {
                        head = Some((i, resp.clicked()));
                    }
                    if i == self.section {
                        left = r.left();
                    }
                }
                if menu_head(ui, "Exit (Esc)", false).1.clicked() && self.dlg.is_none() {
                    cmds.push(Cmd::Ask(self.ask_exit()));
                }
            });
        });
        self.bar = bar.response.rect;
        if let Some((i, clicked)) = head {
            self.peek = !clicked && (self.peek || !self.menu_open);
            self.menu_open = true;
            if i != self.section {
                (self.section, self.cur) = (i, 0);
                ctx.request_repaint();
            }
        }
        let page = ctx.available_rect();
        let beside = ctx.input(|i| i.pointer.primary_clicked() && i.pointer.interact_pos().is_some_and(|p| page.contains(p) && !(open && self.drop.contains(p))));
        if beside && self.dlg.is_none() && !self.stack.is_empty() {
            self.menu_open = false;
        }
        let fill = self.stack.iter().rfind(|s| !matches!(s, Screen::Sheet(x) if x.overlay())).map_or(Color32::from_rgb(236, 238, 243), tint);
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(fill).inner_margin(if page.width() < 1280.0 { 6.0 } else { 12.0 })).show(ctx, |ui| self.draw_main(ui, &mut cmds));
        if self.menu_open {
            let x = left.min(page.right() - MENU_W).max(page.left());
            let shown = egui::Area::new("drop".into()).order(egui::Order::Middle).fixed_pos(egui::pos2(x, page.top())).constrain(false).show(ctx, |ui| {
                egui::Frame::NONE.fill(Color32::WHITE).stroke((1.0, BORDER)).shadow(egui::Shadow { offset: [2, 4], blur: 10, spread: 0, color: Color32::from_black_alpha(40) }).inner_margin(6.0).show(ui, |ui| {
                    ui.set_width(MENU_W - 14.0);
                    self.draw_menu(ui, page.height() - 24.0, &mut cmds);
                });
            });
            self.drop = shown.response.rect;
            let away = ctx.input(|i| i.pointer.hover_pos()).is_some_and(|p| !self.bar.contains(p) && !self.drop.expand(12.0).contains(p));
            if self.peek && away && (!self.stack.is_empty() || !self.menu_kept) {
                self.menu_open = false;
                ctx.request_repaint();
            }
        }
        self.draw_toast(ctx, page);
        self.draw_wrong(ctx);
        self.draw_dialog(ctx);
        self.run(cmds);
    }

    pub fn asked_to_close(&mut self) {
        if self.dlg.as_ref().is_some_and(|d| d.btns.iter().any(|b| matches!(b.1, Do::Close(_) | Do::Reprice(_)))) {
            return;
        }
        if self.unsaved() {
            self.dlg = Some(self.ask_exit());
        } else if let Err(e) = self.close(None) {
            self.msg = e;
        }
    }

    pub fn closing(&self) -> bool {
        self.exit
    }

    fn bars(&mut self, ctx: &egui::Context) {
        let white = |s: &str| RichText::new(s).color(Color32::WHITE).size(13.0);
        let mut press = None;
        egui::TopBottomPanel::top("top").exact_height(46.0).frame(egui::Frame::NONE.fill(BAR).inner_margin(4.0)).show(ctx, |ui| {
            ui.spacing_mut().button_padding = egui::vec2(16.0, 8.0);
            ui.horizontal_centered(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let keys: &[(&str, Key)] = match self.stack.last() {
                        _ if self.menu_open => &[],
                        Some(Screen::Sheet(s)) if s.id > 0 && s.cancelled => &[("List - F5", Key::F5), ("Print - Alt+P", Key::P), ("Next - PgDn", Key::PageDown), ("Previous - PgUp", Key::PageUp), ("Activate - [X]", Key::X)],
                        Some(Screen::Sheet(s)) if s.id > 0 && matches!(s.what, What::Voucher(_)) => &[("List - F5", Key::F5), ("Print - Alt+P", Key::P), ("Next - PgDn", Key::PageDown), ("Previous - PgUp", Key::PageUp), ("Cancel - [X]", Key::X)],
                        Some(Screen::Sheet(s)) if matches!(s.what, What::Voucher(_) | What::Master(_)) => &[("List - F5", Key::F5)],
                        Some(Screen::Sheet(s)) if matches!(s.what, What::Import(_)) => &[("Sample Sheet - F5", Key::F5), ("Choose File - F4", Key::F4)],
                        Some(Screen::Sheet(s)) if s.what == What::InvoiceSetup => &[("Choose Logo - F4", Key::F4)],
                        Some(Screen::Sheet(s)) if s.what == What::BackupSetup => &[("Same for Days Below - F7", Key::F7), ("Choose Folder - F4", Key::F4)],
                        Some(Screen::Tab(t)) if matches!(t.view, View::Import(_)) => &[("Search - F3", Key::F3), ("Export - [E]", Key::E), ("Check Again - [R]", Key::R), ("Save - F2", Key::F2)],
                        Some(Screen::Tab(t)) if t.view == View::Companies => &[("Restore Backup - [B]", Key::B), ("New Company - [N]", Key::N)],
                        Some(Screen::Tab(t)) if t.view == View::Backups => &[("Search - F3", Key::F3), ("Refresh - [R]", Key::R)],
                        Some(Screen::Tab(t)) if matches!(t.view, View::Report(r) if r.bank_list()) => &[("Search - F3", Key::F3), ("Export - [E]", Key::E), ("Refresh - [R]", Key::R), ("Print - [P]", Key::P), ("Clearing Date - F4", Key::F4)],
                        Some(Screen::Tab(_)) => &[("Search - F3", Key::F3), ("Export - [E]", Key::E), ("Refresh - [R]", Key::R), ("Print - [P]", Key::P)],
                        _ => &[],
                    };
                    let tax: &[(&str, Key)] = match self.stack.last() {
                        Some(Screen::Sheet(s)) if !self.menu_open && !s.cancelled && matches!(s.what, What::Voucher(v) if forms::manual_tax(v, s.text("stype"))) => &[("Apply Tax - F4", Key::F4)],
                        _ => &[],
                    };
                    for (n, k) in keys.iter().chain(tax) {
                        if button(ui, None, egui::Button::new(white(n)).fill(BAR).stroke((1.0, Color32::WHITE))) {
                            press = Some(*k);
                        }
                    }
                    let free = ui.available_rect_before_wrap();
                    let name = ui.painter().layout_no_wrap("Bookish".into(), egui::FontId::proportional(13.0), Color32::WHITE);
                    let (w, h) = (name.size().x, name.size().y);
                    let x = (ctx.screen_rect().center().x - w / 2.0).min(free.right() - 8.0 - w).max(free.left() + 8.0);
                    ui.painter().galley(egui::pos2(x, free.center().y - h / 2.0), name, Color32::WHITE);
                });
            });
        });
        let c = self.db.as_ref().and_then(|d| d.company().ok());
        egui::TopBottomPanel::bottom("status").frame(egui::Frame::NONE.fill(Color32::from_rgb(234, 236, 240)).inner_margin(6.0)).show(ctx, |ui| {
            ui.horizontal(|ui| match &c {
                Some(c) => {
                    ui.strong(&c.name);
                    for t in [format!("F.Y. : {}", money::fy_label(self.vdate)), format!("State : {}", state_name(&c.state)), format!("User : {}", self.user.as_ref().map_or("NA", |u| &u.name)), format!("GSTIN : {}", if c.gstin.is_empty() { "-" } else { &c.gstin }), self.today.format("%A %d-%m-%Y").to_string()] {
                        ui.separator();
                        ui.label(t);
                    }
                }
                None => {
                    ui.label("No company is open");
                }
            });
        });
        let hint = match self.stack.last() {
            _ if self.menu_open => "[ Up / Down - Move ]   [ Enter - Open ]   [ Esc - Quit ]   [ F1 - Shortcut Keys ]",
            Some(Screen::Sheet(s)) => match s.what {
                What::Voucher(v) => match (s.id > 0, picks_from_others(v)) {
                    (true, true) => "[ Esc - Quit ]  [ F2 - Done ]  [ F3 - New Master ]  [ F4 - Std. Nar. ]  [ F6 - Vch. Type ]  [ F7 - Repeat ]  [ F8 - Delete ]  [ F9 - Del. Line ]  [ F11 - Pick Order/Challan ]  [ F12 - Copy ]",
                    (true, false) => "[ Esc - Quit ]  [ F2 - Done ]  [ F3 - New Master ]  [ F4 - Std. Nar. ]  [ F6 - Vch. Type ]  [ F7 - Repeat ]  [ F8 - Delete ]  [ F9 - Del. Line ]  [ F12 - Copy ]",
                    (false, true) => "[ Esc - Quit ]  [ F2 - Done ]  [ F3 - New Master ]  [ F4 - Std. Nar. ]  [ F6 - Vch. Type ]  [ F7 - Repeat ]  [ F9 - Del. Line ]  [ F11 - Pick Order/Challan ]  [ F12 - Copy ]",
                    (false, false) => "[ Esc - Quit ]  [ F2 - Done ]  [ F3 - New Master ]  [ F4 - Std. Nar. ]  [ F6 - Vch. Type ]  [ F7 - Repeat ]  [ F9 - Del. Line ]  [ F12 - Copy ]",
                },
                What::Master(_) if s.id > 0 => "[ Esc - Quit ]  [ F2 - Done ]  [ F3 - New Master ]  [ F8 - Delete ]",
                What::Master(_) => "[ Esc - Quit ]  [ F2 - Done ]  [ F3 - New Master ]",
                What::User if s.id > 0 => "[ Esc - Quit ]  [ F2 - Done ]  [ F8 - Delete ]",
                What::InvoiceSetup => "[ Esc - Quit ]  [ F4 - Choose Logo ]  [ F2 - Done ]  [ Logo size 0 - 0.8 inch high ]",
                What::BackupSetup => "[ Esc - Quit ]  [ F4 - Choose Folder ]  [ F7 - Same for Days Below ]  [ F2 - Done ]",
                What::Import(_) => "[ Esc - Quit ]  [ F4 - Choose File ]  [ F5 - Sample Sheet ]  [ F2 - Check the File ]",
                _ => "[ Esc - Quit ]  [ F2 - Done ]",
            },
            Some(Screen::Series(_)) => "[ Esc - Quit ]   [ Up / Down - Move ]   [ Enter - Open ]",
            Some(Screen::Tab(t)) if t.view == View::Companies => "[ Enter - Open ]  [ N - New Company ]  [ B - Restore Backup ]  [ Esc - Quit ]",
            Some(Screen::Tab(t)) if matches!(t.view, View::Import(_)) => "[ Esc - Back ]  [ F2 - Save ]  [ R - Check Again ]  [ E - Export This List ]  [ F3 - Search ]",
            Some(Screen::Tab(t)) if t.view == View::Backups => "[ Esc - Back ]  [ Enter - Restore ]  [ F3 - Search ]",
            Some(Screen::Tab(t)) if matches!(t.view, View::Report(r) if r.bank_list()) => "[ Esc - Quit ]  [ F4 - Clearing Date ]  [ Enter - Details ]  [ F2 - Change Date ]  [ F3 - Search ]  [ F8 - Delete ]  [ F9 - Hide ]",
            Some(Screen::Tab(t)) if !matches!(t.view, View::Report(_)) => "[ Esc - Quit ]  [ Enter - Details ]  [ F3 - Search ]  [ F8 - Delete ]  [ F9 - Hide ]",
            Some(Screen::Tab(t)) if matches!(t.table.rows.get(t.sel).map(|r| r.link), Some(Link::Voucher(_))) => "[ Esc - Quit ]  [ Enter - Details ]  [ F2 - Change Date ]  [ F3 - Search ]  [ F8 - Delete ]  [ F9 - Hide ]",
            Some(Screen::Tab(_)) => "[ Esc - Quit ]  [ Enter - Details ]  [ F2 - Change Date ]  [ F3 - Search ]  [ F9 - Hide ]",
            _ => "[ Esc - Quit ]",
        };
        let asking = self.dlg.is_some();
        egui::TopBottomPanel::bottom("keys").exact_height(40.0).frame(egui::Frame::NONE.fill(PALE).inner_margin(3.0)).show(ctx, |ui| {
            let list: Vec<&str> = hint.split(['[', ']']).map(str::trim).filter(|t| !t.is_empty()).collect();
            let width = |ui: &Ui, size: f32| list.iter().map(|t| ui.painter().layout_no_wrap(t.to_string(), FontId::proportional(size), INK).size().x + 30.0).sum::<f32>();
            let size = [13.0, 12.0, 11.0].into_iter().find(|s| width(ui, *s) <= ui.available_width()).unwrap_or(10.0);
            let left = ((ui.available_width() - width(ui, size)) / 2.0).max(0.0);
            ui.spacing_mut().button_padding = egui::vec2(12.0, 7.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.horizontal_centered(|ui| {
                ui.add_space(left);
                for t in &list {
                    let label = RichText::new(*t).color(INK).size(size);
                    match key_of(t) {
                        Some(k) => {
                            if button(ui, None, egui::Button::new(label).fill(Color32::WHITE).stroke((1.0, SOFT))) && !asking {
                                press = Some(k);
                            }
                        }
                        None => {
                            ui.label(label);
                        }
                    }
                }
            });
        });
        if asking {
            return;
        }
        if let (Some(Key::F2), false, Some(Screen::Sheet(_))) = (press, self.menu_open, self.stack.last()) {
            let cmds = self.mouse_key(Key::F2);
            self.run(cmds);
        } else if let Some(k) = press {
            let paging = matches!(self.stack.last(), Some(Screen::Sheet(_))) && matches!(k, Key::P | Key::X);
            let modifiers = if paging { Modifiers::ALT } else { Modifiers::NONE };
            self.event(Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers });
        }
    }

    fn draw_menu(&mut self, ui: &mut Ui, h: f32, cmds: &mut Vec<Cmd>) {
        let vis = self.visible();
        if !vis.contains(&self.cur) {
            self.cur = vis.iter().copied().find(|v| !self.nodes[self.section][*v].name.is_empty()).unwrap_or(0);
        }
        let (free, i) = (self.dlg.is_none(), self.section);
            egui::ScrollArea::vertical().id_salt(("tree", i)).max_height(h).min_scrolled_height(h).auto_shrink([false, true]).show(ui, |ui| {
                if vis.is_empty() {
                    ui.label("Nothing here yet.");
                }
                for v in &vis {
                    let node = &self.nodes[i][*v];
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), if node.name.is_empty() { 11.0 } else { 30.0 }), Sense::click());
                    let cut = r.top() < ui.clip_rect().top() - 3.5 || r.bottom() > ui.clip_rect().bottom() + 3.5;
                    if cut {
                        if *v == self.cur && self.menu_moved {
                            ui.scroll_to_rect(r, None);
                        }
                        continue;
                    }
                    if node.name.is_empty() {
                        ui.painter().hline(r.shrink(6.0).x_range(), r.center().y, (1.0, LINE));
                        continue;
                    }
                    let cur = *v == self.cur;
                    let x = 4.0 + 18.0 * node.depth as f32;
                    if cur {
                        ui.painter().rect_filled(r, 6.0, if self.menu_open { ACTIVE } else { Color32::from_rgb(220, 236, 234) });
                        if self.menu_moved {
                            ui.scroll_to_rect(r, None);
                        }
                    }
                    let lit = cur && self.menu_open;
                    let c = if lit { Color32::WHITE } else if node.act == Some(Act::Planned) { PLANNED } else { INK };
                    let tone = if lit { Color32::WHITE } else if node.act == Some(Act::Planned) { PLANNED } else { TITLE };
                    icons::draw(ui, Rect::from_center_size(r.left_center() + egui::vec2(x + 15.0, 0.0), egui::vec2(16.0, 16.0)), icons::of(&node.name), tone);
                    if node.act.is_none() {
                        let mark = if self.expanded.contains(&(i, *v)) { icons::OPENED } else { icons::CLOSED };
                        icons::draw(ui, Rect::from_center_size(r.right_center() - egui::vec2(14.0, 0.0), egui::vec2(12.0, 12.0)), mark, c);
                    }
                    sheet::text(ui, Rect::from_min_max(r.min + egui::vec2(x + 26.0, 0.0), r.max - egui::vec2(22.0, 0.0)), &node.name, c, false, false, Sense::hover());
                    if !cur {
                        sheet::hover(ui, &resp);
                    }
                    if resp.clicked() && free {
                        cmds.push(Cmd::Msg(String::new()));
                        (self.cur, self.menu_open) = (*v, true);
                        let mut c = self.menu_enter(*v);
                        cmds.append(&mut c);
                    }
                }
            });
            self.menu_moved = false;
    }

    fn series_picker(&mut self) -> Res<series::Picker> {
        self.db()?;
        let mut off = None;
        let mut types = vec![];
        for n in &self.nodes[1] {
            if off.is_some_and(|d| n.depth > d) {
                continue;
            }
            off = (!n.flag.is_empty() && !self.db.as_ref().is_some_and(|d| d.option(n.flag))).then_some(n.depth);
            if let (None, Some(Act::Voucher(v, Op::Add))) = (off, n.act) {
                types.push(v);
            }
        }
        Ok(series::Picker { types, ..Default::default() })
    }

    fn series_rows(&mut self) {
        let Some(db) = &self.db else { return };
        let all = db.all_series().unwrap_or_default();
        for s in &mut self.stack {
            let Screen::Series(p) = s else { continue };
            p.rows.clear();
            for (kind, v) in p.types.iter().enumerate() {
                p.rows.push(series::Row { kind, series: None });
                if p.open.contains(&kind) {
                    let own = all.iter().filter(|s| s.vtype == *v).map(|s| (s.id, s.name.clone()));
                    p.rows.extend(std::iter::once((0, "Main".to_string())).chain(own).map(|s| series::Row { kind, series: Some(s) }));
                }
            }
            p.cur = p.cur.min(p.rows.len().saturating_sub(1));
        }
    }

    fn series_key(&mut self, k: Key) -> Vec<Cmd> {
        use series::Btn;
        self.series_rows();
        let Some(Screen::Series(p)) = self.stack.last_mut() else { return vec![] };
        let press = match k {
            Key::Escape | Key::Q => Btn::Quit,
            Key::A => Btn::Add,
            Key::M => Btn::Modify,
            Key::D => Btn::Delete,
            Key::N => Btn::Numbering,
            Key::C => Btn::Configure,
            Key::Enter if p.chosen().is_some() => Btn::Configure,
            _ => {
                match k {
                    Key::ArrowDown => p.cur = (p.cur + 1).min(p.rows.len().saturating_sub(1)),
                    Key::ArrowUp => p.cur = p.cur.saturating_sub(1),
                    Key::Enter => p.toggle(),
                    Key::ArrowRight if p.row().is_some_and(|r| !p.open.contains(&r.kind)) => p.toggle(),
                    Key::ArrowLeft if p.row().is_some_and(|r| p.open.contains(&r.kind)) => p.toggle(),
                    _ => {}
                }
                self.series_rows();
                return vec![];
            }
        };
        self.series_press(press)
    }

    fn series_press(&mut self, b: series::Btn) -> Vec<Cmd> {
        use series::Btn;
        let Some(Screen::Series(p)) = self.stack.last() else { return vec![] };
        if !p.allows(b) {
            return vec![];
        }
        let vtype = p.row().map(|r| p.types[r.kind]);
        let chosen = p.chosen();
        let place = |v: VType| VType::ALL.iter().position(|x| *x == v).unwrap_or(0) as i64;
        let made = (|| -> Res<Option<Sheet>> {
            Ok(match (b, chosen, vtype) {
                (Btn::Add, _, Some(v)) => {
                    let mut s = forms::master_sheet(self.db()?, Master::Series, 0)?;
                    s.set("vtype", place(v) + 1, v.title());
                    Some(s)
                }
                (Btn::Modify | Btn::Delete | Btn::Numbering, Some((v, id, _)), _) => {
                    let id = if id == 0 { -place(v) - 1 } else { id };
                    let mut s = forms::master_sheet(self.db()?, Master::Series, id)?;
                    if b == Btn::Numbering {
                        s.pos = s.head.iter().position(|f| f.key == "numbering").map_or(s.pos, Pos::Head);
                    }
                    Some(s)
                }
                (Btn::Configure, Some((v, id, name)), _) => Some(forms::counter_sheet(self.db()?, v, id, &name)?),
                _ => None,
            })
        })();
        match made {
            _ if b == Btn::Quit => vec![Cmd::Pop],
            Ok(Some(s)) => {
                self.stack.push(Screen::Sheet(Box::new(s)));
                if b == Btn::Delete {
                    self.event(Event::Key { key: Key::F8, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
                }
                vec![]
            }
            Ok(None) => vec![],
            Err(e) => vec![Cmd::Msg(e)],
        }
    }

    fn draw_main(&mut self, ui: &mut Ui, cmds: &mut Vec<Cmd>) {
        let area = ui.max_rect();
        let covered = self.menu_open || self.dlg.is_some();
        let base = self.stack.iter().rposition(|s| !matches!(s, Screen::Sheet(x) if x.overlay())).or((!self.stack.is_empty()).then_some(0));
        let Some(base) = base else {
            let company = self.db.is_some();
            ui.vertical_centered(|ui| {
                ui.add_space(area.height() * 0.16);
                ui.label(RichText::new("Bookish").size(34.0).color(BAR).strong());
                ui.label(RichText::new("Pick an entry from the menu, or press F1 for the shortcut keys").size(15.0));
                if !company {
                    return;
                }
                ui.add_space(28.0);
                let daily = [("Add Sales", "Alt + F8", VType::Sales), ("Add Purchase", "Alt + F9", VType::Purchase), ("Add Payment", "Alt + F5", VType::Payment), ("Add Receipt", "Alt + F6", VType::Receipt), ("Add Journal", "Alt + F7", VType::Journal)];
                for (name, key, v) in daily {
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(340.0, 44.0), Sense::click());
                    ui.painter().rect(r, 8.0, Color32::WHITE, (1.0, LINE), egui::StrokeKind::Inside);
                    ui.painter().text(r.left_center() + egui::vec2(18.0, 0.0), egui::Align2::LEFT_CENTER, name, FontId::proportional(15.0), INK);
                    ui.painter().text(r.right_center() - egui::vec2(18.0, 0.0), egui::Align2::RIGHT_CENTER, key, FontId::proportional(13.0), TITLE);
                    sheet::hover(ui, &resp);
                    if resp.clicked() && self.dlg.is_none() {
                        self.menu_open = false;
                        cmds.push(Cmd::Act(Act::Voucher(v, Op::Add)));
                    }
                    ui.add_space(4.0);
                }
            });
            return;
        };
        let top = self.stack.len() - 1;
        let mut click_series = None;
        self.series_rows();
        for i in base..=top {
            let on = i == top && !covered;
            let live = i == top && self.dlg.is_none();
            let sent = cmds.len();
            let mut click = None;
            match &mut self.stack[i] {
                Screen::Keys => draw_keys(ui),
                Screen::Series(p) => {
                    let hit = series::draw(ui, p);
                    match hit.filter(|_| live) {
                        Some(series::Hit::Row(n)) => {
                            self.menu_open = false;
                            p.cur = n;
                            p.toggle();
                        }
                        Some(series::Hit::Press(b)) => {
                            self.menu_open = false;
                            click_series = Some(b);
                        }
                        None => {}
                    }
                }
                Screen::Tab(t) => {
                    if let Some(double) = draw_tab(ui, t, live) {
                        self.menu_open = false;
                        self.msg.clear();
                        if double {
                            cmds.append(&mut self.tab_key(Key::Enter, Modifiers::NONE));
                        }
                    }
                }
                Screen::Sheet(s) if s.overlay() => {
                    let wide = s.grids.iter().map(|g| g.width() + 20.0).fold(530.0, f32::max);
                    let tall = s.head.iter().filter(|f| !f.off).map(|f| f.at.1 + 30.0 + ROW + 48.0).fold(200.0, f32::max);
                    let fields = s.head.iter().filter(|f| !f.off).map(|f| f.at.0 + f.at.2 + f.at.3 + 14.0).fold(440.0, f32::max);
                    let size = egui::vec2(if s.grids.is_empty() { fields } else { wide }, if s.what == What::Deposit { 490.0 } else if s.grids.is_empty() { tall } else { 330.0 });
                    let r = Rect::from_center_size(area.center(), size);
                    ui.painter().rect(r, 2.0, Color32::from_rgb(232, 245, 243), (2.0, TITLE), egui::StrokeKind::Outside);
                    let bar = Rect::from_min_size(r.min, egui::vec2(r.width(), 24.0));
                    ui.painter().rect_filled(bar, 0.0, TITLE);
                    sheet::text(ui, bar, &s.title, Color32::WHITE, true, false, Sense::hover());
                    click = sheet::draw(ui, s, r.min + egui::vec2(0.0, 30.0), 1.0, on);
                    let mut pressed = None;
                    let mut names = [("OK (F2)", Key::F2), ("Cancel (Esc)", Key::Escape)];
                    let mut mode = None;
                    let mut hint = false;
                    if s.what == What::Serial {
                        let inward = forms::serial_inward(s);
                        let buttons: &[(&str, f32)] = if inward { &[("Generate Continuous No.", 210.0), ("OK", 100.0), ("Quit", 100.0)] } else { &[("Select All", 110.0), ("Clear All", 110.0), ("Ok", 110.0), ("Quit", 110.0)] };
                        let mut x = r.center().x - (buttons.iter().map(|b| b.1 + 8.0).sum::<f32>() - 8.0) / 2.0;
                        let mut hit = None;
                        for (name, w) in buttons {
                            if put_button(ui, Rect::from_min_size(egui::pos2(x, r.bottom() - 38.0), egui::vec2(*w, 32.0)), name) && live {
                                hit = Some(*name);
                            }
                            x += w + 8.0;
                        }
                        if inward {
                            ui.painter().text(egui::pos2(r.center().x, r.bottom() - 54.0), egui::Align2::CENTER_CENTER, "[F9 - Del. Row] [F7 - Pick Last S.N.] [Alt+F7 - Gen. Next S.N.]", FontId::proportional(13.0), LABEL);
                        }
                        match hit {
                            Some("Select All") => forms::serial_all(s, true),
                            Some("Clear All") => forms::serial_all(s, false),
                            Some("Generate Continuous No.") => cmds.push(Cmd::Push(Screen::Sheet(Box::new(forms::serial_gen_sheet(s))))),
                            Some("Quit") => pressed = Some(Key::Escape),
                            Some(_) => pressed = Some(Key::F2),
                            None => {}
                        }
                    }
                    if s.what == What::SerialGen {
                        names = [("Ok", Key::F2), ("Quit", Key::Escape)];
                    }
                    if s.what == What::TdsCalc {
                        names = [("Post", Key::F2), ("Cancel", Key::Escape)];
                    }
                    if s.what == What::Deposit {
                        names = [("OK (F2)", Key::F2), ("Quit", Key::Escape)];
                    }
                    if s.what == What::Batch {
                        names = [("Ok", Key::F2), ("Quit", Key::Escape)];
                        hint = true;
                        for (n, (t, m)) in [("Alt+M Manual", Mode::Manual), ("Alt+P Append", Mode::Append), ("Alt+D Adjust", Mode::Adjust)].into_iter().enumerate() {
                            let b = Rect::from_min_size(egui::pos2(r.left() + 10.0 + n as f32 * 108.0, r.bottom() - 72.0), egui::vec2(104.0, 26.0));
                            if ui.put(b, egui::Button::new(t)).clicked() && live {
                                mode = Some(m);
                            }
                        }
                    }
                    let own = !matches!(self.stack.get(i), Some(Screen::Sheet(s)) if s.what == What::Serial);
                    for (n, (t, k)) in names.into_iter().enumerate().filter(|_| own) {
                        let b = Rect::from_min_size(egui::pos2(r.center().x - 114.0 + n as f32 * 118.0, r.bottom() - 38.0), egui::vec2(110.0, 32.0));
                        if put_button(ui, b, t) && live {
                            pressed = Some(k);
                        }
                    }
                    if hint {
                        ui.painter().text(egui::pos2(r.right() - 12.0, r.bottom() - 59.0), egui::Align2::RIGHT_CENTER, "Esc Quit   F2 Done", FontId::proportional(13.0), LABEL);
                    }
                    if let Some(m) = mode {
                        if let Some(s) = self.top_sheet() {
                            forms::batch_mode(s, m);
                        }
                    }
                    if let Some(k) = pressed {
                        cmds.append(&mut self.mouse_key(k));
                    }
                }
                Screen::Sheet(s) => {
                    let bottom = s.grids.iter().map(|g| g.at.1 + g.height() + 27.0).chain(s.head.iter().map(|f| f.at.1 + 40.0)).fold(0.0, f32::max);
                    let tall = (area.height() / (bottom + 64.0)).clamp(1.0, 1.2);
                    let content = s.grids.iter().map(|g| g.at.0 + g.width()).chain(s.head.iter().filter(|f| !f.off).map(|f| f.at.0 + f.at.2 + f.at.3)).fold(if s.info.is_empty() { 0.0 } else { VOUCHER_WIDE }, f32::max);
                    let start = area.left() + (area.width() - content).clamp(0.0, GUTTER);
                    let shown = s.head.iter().filter(|f| !f.off);
                    let across = s.grids.is_empty().then(|| {
                        let (left, right) = shown.fold((f32::MAX, 0.0f32), |(a, b), f| (a.min(f.at.0), b.max(f.at.0 + f.at.2 + f.at.3)));
                        start + (left.min(right) + right) / 2.0
                    });
                    let mid = Rect::from_center_size(egui::pos2(across.unwrap_or(start + 400.0).max(area.left() + 145.0), area.top() + 10.0), egui::vec2(290.0, 22.0));
                    ui.painter().rect_filled(mid, 2.0, if s.what == What::Counter { series::BADGE } else { TITLE });
                    ui.painter().text(mid.center(), egui::Align2::CENTER_CENTER, &s.title, FontId::proportional(14.0), Color32::WHITE);
                    let o = egui::pos2(start, area.top() + 28.0);
                    if matches!(s.what, What::Voucher(_)) {
                        for (x, y, w, t) in [(8.0, 43.0, 780.0, &s.note), (280.0, 0.0, 52.0, &s.day), (388.0, 0.0, 130.0, &s.next_no)] {
                            sheet::text(ui, Rect::from_min_size(o + egui::vec2(x, y * tall), egui::vec2(w, ROW * tall)), t, TITLE, false, false, Sense::hover());
                        }
                    }
                    if s.what == What::Counter {
                        ui.painter().text(egui::pos2(mid.center().x, o.y + 4.0), egui::Align2::CENTER_CENTER, &s.note, FontId::proportional(13.0), series::MAROON);
                    }
                    let mut y = o.y;
                    for (t, body) in &s.info {
                        let mono = *t == "Tax Summary";
                        let lines = body.lines().count().max(2) as f32;
                        let r = if mono { Rect::from_min_size(o + egui::vec2(8.0, 332.0 * tall), egui::vec2(290.0, 134.0 * tall)) } else {
                            let r = Rect::from_min_max(egui::pos2(start + 806.0, y), egui::pos2((area.right() - 4.0).min(start + VOUCHER_WIDE), y + 34.0 + (lines + 1.0) * 18.0));
                            y = r.bottom() + 10.0;
                            r
                        };
                        if r.width() < 60.0 {
                            continue;
                        }
                        ui.painter().rect_stroke(r, 2.0, (1.0, LINE), egui::StrokeKind::Inside);
                        ui.painter().text(r.min + egui::vec2(8.0, 4.0), egui::Align2::LEFT_TOP, t, FontId::proportional(13.0), TITLE);
                        let font = if mono { FontId::monospace(11.0) } else { FontId::proportional(13.0) };
                        let g = ui.painter().layout(body.clone(), font, INK, r.width() - 14.0);
                        ui.painter().with_clip_rect(r).galley(r.min + egui::vec2(8.0, 22.0), g, INK);
                    }
                    click = sheet::draw(ui, s, o, tall, on);
                    if let (true, Some(g)) = (s.cancelled, s.grids.first()) {
                        ui.painter().text(o + egui::vec2(g.at.0 + 4.0, (g.at.1 + g.height() + 6.0) * tall), egui::Align2::LEFT_TOP, "CANCELLED", FontId::proportional(26.0), WRONG);
                    }
                    let mut x = o.x + 550.0;
                    let mut pressed = None;
                    let mut btns = vec![("Save (F2)", Key::F2), ("Quit (Esc)", Key::Escape)];
                    if matches!(s.what, What::PdcList) {
                        btns[0].0 = "Regularize (F2)";
                    }
                    if matches!(s.what, What::Import(_)) {
                        btns[0].0 = "Check (F2)";
                    }
                    if matches!(s.what, What::Report(_)) {
                        btns[0].0 = "OK (F2)";
                    }
                    if let Some(c) = across {
                        x = (c - (btns.len() as f32 * 120.0 - 8.0) / 2.0).max(o.x);
                    }
                    for (n, k) in btns {
                        let at = if s.what == What::Counter { egui::pos2(x + 340.0, o.y + 505.0 * tall) } else { egui::pos2(x, o.y + bottom * tall) };
                        if put_button(ui, Rect::from_min_size(at, egui::vec2(112.0, 32.0)), n) && live {
                            pressed = Some(k);
                        }
                        x += 120.0;
                    }
                    if let Some(k) = pressed {
                        if let Some(s) = self.top_sheet() {
                            s.straight = k == Key::F2;
                        }
                        cmds.append(&mut self.mouse_key(k));
                        if let Some(s) = self.top_sheet().filter(|s| s.alarm.is_none()) {
                            s.straight = false;
                        }
                    }
                }
            }
            if let (Some(c), true) = (click, live) {
                self.menu_open = false;
                self.msg.clear();
                cmds.append(&mut self.clicked(c));
            }
            if cmds.len() > sent {
                self.menu_open = false;
            }
        }
        if let Some(b) = click_series {
            cmds.extend(self.series_press(b));
        }
    }

    fn clicked(&mut self, c: Click) -> Vec<Cmd> {
        if self.top_sheet().is_some_and(|s| s.cancelled) {
            return self.refuse(voucher::CANCELLED.into());
        }
        let Some(Screen::Sheet(mut s)) = self.stack.pop() else { return vec![] };
        let r = match c {
            Click::Option(n) => match s.matches().get(n).cloned() {
                Some(o) => self.choose(&mut s, o),
                None => Ok(vec![]),
            },
            Click::Level(i, n) => {
                s.pos = Pos::Head(i);
                s.put(0, alarms::LEVELS[n].into());
                s.dirty = true;
                Ok(vec![])
            }
            Click::At(p) => self.leaves(&mut s, Click::At(p)).and_then(|stop| {
                if stop {
                    return Ok(vec![]);
                }
                let to_side = matches!(p, Pos::Head(i) if s.head[i].key == "dc");
                if let (false, false, Some(c)) = (s.pos == p, to_side, self.owed(&mut s)?) {
                    return Ok(vec![c]);
                }
                let again = s.pos == p;
                let other = !matches!((s.pos, p), (Pos::Cell(g, r, _), Pos::Cell(h, q, _)) if (g, r) == (h, q));
                s.pos = p;
                if let (true, What::Voucher(_), Some(db)) = (other, &s.what, &self.db) {
                    forms::recalc(db, &mut s)?;
                }
                self.point(&mut s, again)
            }),
            Click::Below(g) => self.leaves(&mut s, Click::Below(g)).and_then(|stop| {
                if stop {
                    return Ok(vec![]);
                }
                if let Some(c) = self.owed(&mut s)? {
                    return Ok(vec![c]);
                }
                if matches!(s.what, What::Voucher(_) | What::Master(_) | What::Openings(_) | What::Cheques(_)) {
                    s.go_grid(g);
                    return self.point(&mut s, false);
                }
                Ok(vec![])
            }),
            Click::Locked(_) if s.what == What::Alarms => Ok(vec![Cmd::Msg("This alarm is not available yet".into())]),
            Click::Locked(_) if s.what == What::SerialSetup => Ok(vec![Cmd::Msg("This option is not built yet".into())]),
            Click::Locked(name) if name.starts_with("Price Category") => Ok(vec![Cmd::Msg("Switch on this price list in Features / Options first".into())]),
            Click::Locked(name) => Ok(vec![Cmd::Msg(format!("{} is filled in for you and cannot be typed here", name.trim_end_matches([' ', '?', ':'])))]),
            Click::Rows(n) => self.leave(&mut s).map(|()| {
                if let Pos::Cell(g, r, c) = s.pos {
                    let grid = &s.grids[g];
                    let from = if n > 0 { r.max(grid.show - 1) } else { r };
                    s.pos = Pos::Cell(g, from.saturating_add_signed(n).min(grid.rows.len() - 1), c);
                }
                vec![]
            }),
            Click::Wheel(n) => {
                s.hl = s.hl.saturating_add_signed(n).min(s.matches().len().saturating_sub(1));
                Ok(vec![])
            }
        };
        self.stack.push(Screen::Sheet(s));
        r.unwrap_or_else(|e| self.refuse(e))
    }

    fn owed(&mut self, s: &mut Sheet) -> Res<Option<Cmd>> {
        let Some(db) = self.db.as_ref().filter(|_| s.owed && forms::asks_bills(s)) else { return Ok(None) };
        s.owed = false;
        let next = if matches!(s.what, What::Voucher(_)) { forms::bills_sheet(db, s)? } else { forms::openings_sheet(db, s)? };
        if let (Some(_), Some(i)) = (&next, s.head.iter().position(|f| f.key == "dc")) {
            s.pos = Pos::Head(i);
        }
        Ok(next.map(|n| Cmd::Push(Screen::Sheet(Box::new(n)))))
    }

    fn mouse_key(&mut self, k: Key) -> Vec<Cmd> {
        self.msg.clear();
        if k == Key::F2 && matches!(self.stack.last(), Some(Screen::Sheet(s)) if s.owed || s.edit.is_some()) {
            let Some(Screen::Sheet(mut s)) = self.stack.pop() else { return vec![] };
            let r = self.leave(&mut s).and_then(|()| if self.stops(&mut s, Held::Key(k))? { Ok(Some(Cmd::Msg(String::new()))) } else { self.owed(&mut s) });
            self.stack.push(Screen::Sheet(s));
            match r {
                Ok(Some(c)) => return vec![c],
                Err(e) => return self.refuse(e),
                Ok(None) => {}
            }
        }
        self.sheet_key(k)
    }

    fn leaves(&mut self, s: &mut Sheet, to: Click) -> Res<bool> {
        let typed = s.edit.is_some() || s.passed;
        self.leave(s)?;
        Ok((typed || forms::number_open(s)) && !matches!(to, Click::At(p) if p == s.pos) && self.stops(s, Held::Click(to))?)
    }

    fn leave(&mut self, s: &mut Sheet) -> Res<()> {
        if matches!(s.kind(), K::Pick(_)) && (s.edit.as_deref().is_some_and(|e| e.trim().is_empty()) || s.matches().get(s.hl).is_some_and(|o| o.0 == END)) {
            s.edit = None;
        }
        let typed = s.edit.is_some();
        if typed && matches!(s.kind(), K::Pick(_)) && s.matches().is_empty() {
            return Err(if let K::Pick(src) = s.kind() { src.no_match() } else { "" }.into());
        }
        self.accept(s, None)?;
        match &self.db {
            Some(db) if typed => forms::recalc(db, s),
            _ => Ok(()),
        }
    }

    fn point(&mut self, s: &mut Sheet, again: bool) -> Res<Vec<Cmd>> {
        if s.reprice {
            return Ok(vec![]);
        }
        if let (What::Serial, Pos::Cell(0, r, _), false) = (&s.what, s.pos, forms::serial_inward(s)) {
            forms::serial_toggle(s, r);
            return Ok(vec![]);
        }
        if let (What::Voucher(v), Pos::Cell(0, r, 3), false) = (&s.what, s.pos, again) {
            let l = &s.grids[0].rows[r];
            if v.has_party() && l.c[0].id > 0 {
                if let Some(db) = self.db.as_ref() {
                    if forms::needs_batches(db, s)? == Some(true) {
                        return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(forms::batch_sheet(db, s)?)))]);
                    }
                    if forms::needs_serials(db, s)? == Some(true) {
                        return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(forms::serial_sheet(db, s)?)))]);
                    }
                }
                return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(forms::price_sheet(&l.c[0].t, l.rate, l.disc))))]);
            }
        }
        if let Some(c) = forms::critical_sheet(s) {
            return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(c)))]);
        }
        if forms::tds_button(s) {
            return Ok(vec![Cmd::Ask(ask("TDS/TCS", "Create Default TDS Categories ?", Do::TdsDefaults, true))]);
        }
        if matches!((&s.what, s.pos), (What::Transport, Pos::Head(i)) if s.head[i].key == "add") {
            return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(forms::transporter_sheet(""))))]);
        }
        match s.kind() {
            K::Pick(_) => s.start(self.db.as_ref(), String::new())?,
            K::YesNo if again => {
                let t = if s.current().0 == "Y" { "N" } else { "Y" };
                forms::commit(self.db.as_ref(), s, t, None)?;
                if let Some(c) = forms::batch_setup(s).or_else(|| forms::serial_setup(s)) {
                    return Ok(vec![Cmd::Push(Screen::Sheet(Box::new(c)))]);
                }
            }
            K::YesNo | K::Alarm | K::Button | K::Show => {}
            _ if again => {
                let t = s.current().0;
                s.start(self.db.as_ref(), t)?;
            }
            _ => {}
        }
        Ok(vec![])
    }

    fn draw_toast(&mut self, ctx: &egui::Context, page: Rect) {
        let now = ctx.input(|i| i.time);
        if self.msg != self.toast.0 {
            self.toast = (self.msg.clone(), now);
        }
        let popped = self.msg == self.wrong && !self.menu_open && self.dlg.is_none() && matches!(self.stack.last(), Some(Screen::Sheet(_))) && ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("active field"))).is_some();
        let good = self.msg == self.good;
        let left = 4.0 - (now - self.toast.1);
        if self.msg.is_empty() || popped || good && left <= 0.0 {
            return;
        }
        if good {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        let (title, what) = self.msg.split_once('\n').unwrap_or((if good { "Done" } else { "Please check" }, &self.msg));
        let accent = if good { TITLE } else { WRONG };
        let (slide, shade) = self.entrance(ctx);
        let at = egui::pos2(page.center().x, page.top() + 12.0 - slide);
        let mut close = false;
        egui::Area::new("toast".into()).order(egui::Order::Tooltip).fixed_pos(at).pivot(egui::Align2::CENTER_TOP).fade_in(false).constrain(true).show(ctx, |ui| {
            ui.set_opacity(shade);
            card().show(ui, |ui| {
                ui.set_width(340.0);
                ui.horizontal_top(|ui| {
                    mark(ui, accent, good);
                    ui.vertical(|ui| {
                        ui.set_width(270.0);
                        ui.spacing_mut().item_spacing.y = 3.0;
                        ui.add(egui::Label::new(RichText::new(title).size(14.0).strong().color(if good { CARD_INK } else { WRONG })).wrap());
                        ui.add(egui::Label::new(RichText::new(what).size(13.0).color(CARD_MUTED)).wrap());
                    });
                    close = cross(ui);
                });
            });
        });
        if close {
            self.msg.clear();
        }
    }
    fn entrance(&self, ctx: &egui::Context) -> (f32, f32) {
        let t = ((ctx.input(|i| i.time) - self.toast.1) / 0.2).clamp(0.0, 1.0) as f32;
        if t < 1.0 {
            ctx.request_repaint();
        }
        let eased = 1.0 - (1.0 - t).powi(3);
        ((1.0 - eased) * 14.0, 0.3 + 0.7 * eased)
    }

    fn draw_wrong(&mut self, ctx: &egui::Context) {
        if self.msg.is_empty() || self.msg != self.wrong || self.menu_open || self.dlg.is_some() {
            return;
        }
        let Some(Screen::Sheet(s)) = self.stack.last() else { return };
        let Some(r) = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("active field"))) else { return };
        let listing = s.edit.is_some() && matches!(s.kind(), K::Pick(_));
        let (at, side) = if listing { (r.left_top() - egui::vec2(0.0, 3.0), egui::Align2::LEFT_BOTTOM) } else { (r.left_bottom() + egui::vec2(0.0, 3.0), egui::Align2::LEFT_TOP) };
        let (slide, shade) = self.entrance(ctx);
        let mut close = false;
        egui::Area::new("wrong".into()).order(egui::Order::Foreground).fixed_pos(at + egui::vec2(0.0, slide / 2.0)).pivot(side).fade_in(false).constrain(true).show(ctx, |ui| {
            ui.set_opacity(shade);
            card().inner_margin(egui::Margin::symmetric(10, 8)).show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    mark(ui, WRONG, false);
                    ui.vertical(|ui| {
                        ui.set_max_width(380.0);
                        ui.add(egui::Label::new(RichText::new(&self.msg).size(13.0).color(CARD_INK)).wrap());
                    });
                    close = cross(ui);
                });
            });
        });
        if close {
            self.msg.clear();
        }
    }

    fn draw_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.dlg else { return };
        let mut hit = None;
        egui::Area::new("dialog".into()).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            egui::Frame::NONE.fill(Color32::from_rgb(232, 245, 243)).stroke((2.0, TITLE)).show(ui, |ui| {
                ui.set_width(380.0);
                egui::Frame::NONE.fill(TITLE).inner_margin(5.0).show(ui, |ui| {
                    ui.set_width(370.0);
                    ui.label(RichText::new(&d.title).color(Color32::WHITE).strong());
                });
                egui::Frame::NONE.inner_margin(14.0).show(ui, |ui| {
                    ui.label(RichText::new(&d.text).size(14.0).color(INK));
                    ui.add_space(12.0);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        for (n, b) in d.btns.iter().enumerate().rev() {
                            let cur = n == d.sel;
                            let t = RichText::new(b.0).color(if cur { Color32::WHITE } else { INK }).strong();
                            if button(ui, Some([(b.0.len() as f32 * 9.0).max(90.0), 32.0]), egui::Button::new(t).fill(if cur { ACTIVE } else { Color32::WHITE }).stroke((1.0, ACTIVE))) {
                                hit = Some(n);
                            }
                        }
                    });
                });
            });
        });
        if hit.is_some() {
            let now = ctx.input(|i| (i.time, i.pointer.interact_pos().unwrap_or_default()));
            let twice = self.answered.is_some_and(|(t, p)| now.0 - t < 0.5 && now.1.distance(p) < 24.0);
            self.answered = Some(now);
            if !twice {
                self.answer(hit);
            }
        }
    }
}

fn menu_head(ui: &mut Ui, title: &str, open: bool) -> (Rect, egui::Response) {
    let (name, key) = title.split_once(" (").unwrap_or((title, ""));
    let c = if open { Color32::WHITE } else { INK };
    let galley = ui.painter().layout_no_wrap(name.to_string(), FontId::proportional(14.0), c);
    let first = ui.painter().layout_no_wrap(name.chars().take(1).collect(), FontId::proportional(14.0), c).size().x;
    let (r, resp) = ui.allocate_exact_size(egui::vec2(galley.size().x + 28.0, HEAD - 6.0), Sense::click());
    if open {
        ui.painter().rect_filled(r, 4.0, TITLE);
    }
    let at = r.center() - galley.size() / 2.0;
    ui.painter().hline(at.x..=at.x + first, at.y + galley.size().y - 1.0, (1.0, c));
    ui.painter().galley(at, galley, c);
    sheet::hover(ui, &resp);
    (r, resp.on_hover_text(key.trim_end_matches(')')))
}

fn put_button(ui: &mut Ui, at: Rect, name: &str) -> bool {
    let main = !name.contains("Esc");
    let t = RichText::new(name).strong().color(if main { Color32::WHITE } else { INK });
    let r = ui.put(at, egui::Button::new(t).fill(if main { TITLE } else { Color32::WHITE }).stroke((1.0, if main { TITLE } else { BORDER })));
    sheet::hover(ui, &r);
    r.clicked()
}

fn button(ui: &mut Ui, size: Option<[f32; 2]>, b: egui::Button) -> bool {
    let r = match size {
        Some(s) => ui.add_sized(s, b),
        None => ui.add(b),
    };
    sheet::hover(ui, &r);
    r.clicked()
}

fn key_of(hint: &str) -> Option<Key> {
    match hint.split_once(" - ")?.0 {
        "Esc" => Some(Key::Escape),
        k => Key::from_name(k),
    }
}

fn pick_sheet(p: PickFor, title: &str, list: Vec<Opt>) -> Sheet {
    let mut s = Sheet::new(What::Pick(p), title, vec![Fld::new("pick", "Select", K::Pick(Src::Fixed(list))).at(14.0, 14.0, 70.0, 330.0)], vec![]);
    let _ = s.start(None, String::new());
    s
}

fn picks_from_others(v: VType) -> bool {
    VType::ALL.iter().any(|t| t.next().contains(&v))
}

fn batch_key(k: Key) -> Option<Mode> {
    match k {
        Key::M => Some(Mode::Manual),
        Key::P => Some(Mode::Append),
        Key::D => Some(Mode::Adjust),
        _ => None,
    }
}

fn pick_list(p: PickFor, title: &str, names: &[&str]) -> Sheet {
    let mut s = pick_sheet(p, title, names.iter().enumerate().map(|(i, n)| (i as i64 + 1, n.to_string(), String::new())).collect());
    if let Some(first) = names.first() {
        s.set("pick", 1, *first);
        let _ = s.start(None, String::new());
    }
    s
}

fn pick_type(p: PickFor, title: &str) -> Screen {
    let list = VType::ALL.iter().enumerate().map(|(i, v)| (i as i64 + 1, v.title().to_string(), String::new())).collect();
    Screen::Sheet(Box::new(pick_sheet(p, title, list)))
}

fn draw_tab(ui: &mut Ui, t: &mut Tab, on: bool) -> Option<bool> {
    let area = ui.max_rect();
    let mid = Rect::from_center_size(egui::pos2(area.left() + GUTTER + TABLE_WIDE.min(area.width() - GUTTER * 2.0) / 2.0, area.top() + 11.0), egui::vec2(420.0, 22.0));
    ui.painter().rect_filled(mid, 2.0, TITLE);
    ui.painter().text(mid.center(), egui::Align2::CENTER_CENTER, &t.table.title, FontId::proportional(14.0), Color32::WHITE);
    ui.painter().text(area.min + egui::vec2(GUTTER + 2.0, 28.0), egui::Align2::LEFT_TOP, &t.table.period, FontId::proportional(13.0), INK);
    if t.need.is_empty() {
        let long = |s: &str| ui.fonts(|f| s.chars().map(|c| f.glyph_width(&FontId::proportional(14.0), c)).sum::<f32>()) * 1.02 + 11.0;
        t.need = t.table.columns.iter().enumerate().map(|(n, c)| t.table.rows.iter().filter_map(|r| r.cells.get(n)).map(|c| long(c)).fold(long(c.0), f32::max)).collect();
    }
    let wide: f32 = t.need.iter().sum();
    let side = if area.width() > TABLE_WIDE + GUTTER * 2.0 { GUTTER } else { 4.0 };
    let wide_as = (wide + 14.0).max(TABLE_WIDE).min(area.width() - side * 2.0);
    let body = Rect::from_min_size(area.min + egui::vec2(side, 48.0), egui::vec2(wide_as, area.height() - 52.0));
    let nums = t.table.columns.iter().filter(|c| c.1).count() as f32;
    let texts = t.table.columns.len() as f32 - nums;
    let total = body.width() - 14.0;
    let num_w = (total * 0.62 / nums.max(1.0)).min(135.0);
    let txt_w = (total - num_w * nums) / texts.max(1.0);
    let listed = matches!(t.view, View::Report(r) if r.bank_list());
    let short = |n: &str| matches!(n, "Date" | "Vch No." | "Due Date" | "Vch/Bill No." | "Clr. Date" | "Unit" | "S.N." | "Rate %" | "Row" | "Result") || listed && n == "Type";
    let shorts = t.table.columns.iter().filter(|c| !c.1 && short(c.0)).count() as f32;
    let short_w = 96f32.min(txt_w);
    let long_w = if texts > shorts { (total - num_w * nums - short_w * shorts) / (texts - shorts) } else { txt_w };
    let mut w: Vec<f32> = t.table.columns.iter().map(|c| if c.1 { num_w } else if short(c.0) { short_w } else { long_w }).collect();
    let scrolls = wide > total;
    if scrolls {
        w.clone_from(&t.need);
    } else {
        for (w, n) in w.iter_mut().zip(&t.need) {
            *w = w.max(*n);
        }
        let (over, spare) = (w.iter().sum::<f32>() - total, w.iter().sum::<f32>() - wide);
        if over > 0.0 && spare > 0.0 {
            for (w, n) in w.iter_mut().zip(&t.need) {
                *w -= (*w - n) * over / spare;
            }
        }
    }
    let total = total.max(wide);
    ui.painter().rect_filled(body, 0.0, Color32::WHITE);
    ui.painter().rect_filled(Rect::from_min_size(body.min, egui::vec2(body.width(), TAB_ROW)), 0.0, Color32::from_rgb(226, 230, 236));
    let mut hit = None;
    let list = Rect::from_min_max(body.min + egui::vec2(0.0, TAB_ROW), body.max);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list));
    child.set_clip_rect(list.intersect(ui.clip_rect()));
    child.spacing_mut().item_spacing.y = 0.0;
    if t.table.rows.is_empty() {
        child.label(if t.view == View::Companies { "  There are no companies yet. Press N to create one." } else { "  Nothing to show for this period." });
    }
    let mut scroll = egui::ScrollArea::new([scrolls, true]).id_salt(("tab", &t.table.title)).auto_shrink([false, false]);
    let slide = std::mem::take(&mut t.slide);
    let across = egui::Id::new(("across", &t.table.title));
    if scrolls && slide != 0.0 {
        let now = ui.ctx().data(|d| d.get_temp::<f32>(across)).unwrap_or(0.0);
        scroll = scroll.horizontal_scroll_offset((now + slide).clamp(0.0, (total - list.width() + 14.0).max(0.0)));
    }
    if t.moved {
        let fit = (list.height() / TAB_ROW).floor() as usize;
        scroll = scroll.vertical_scroll_offset((t.sel + 2).saturating_sub(fit) as f32 * TAB_ROW);
        t.moved = false;
    }
    let columns = &t.table.columns;
    let rows = &t.table.rows;
    let mut sel = t.sel;
    let shown = scroll.show_rows(&mut child, TAB_ROW, rows.len(), |ui, range| {
        ui.set_min_width(total);
        for i in range {
            let (r, _) = ui.allocate_exact_size(egui::vec2(total, TAB_ROW), Sense::hover());
            let cur = i == sel;
            if cur {
                ui.painter().rect_filled(r, 0.0, HILITE);
            } else if on && ui.rect_contains_pointer(r) {
                ui.painter().rect_filled(r, 0.0, Color32::from_rgb(228, 242, 240));
            }
            if !cur && (rows[i].bold || i % 2 == 1) && !(on && ui.rect_contains_pointer(r)) {
                ui.painter().rect_filled(r, 0.0, if rows[i].bold { PALE } else { Color32::from_rgb(247, 249, 250) });
            }
            if rows[i].bold {
                ui.painter().hline(r.x_range(), r.top(), (1.0, TITLE));
            }
            ui.painter().hline(r.x_range(), r.bottom(), (1.0, Color32::from_rgb(232, 234, 238)));
            let mut x = r.left();
            for (n, (c, w)) in rows[i].cells.iter().zip(&w).enumerate() {
                let minus = columns[n].1 && (c.starts_with('-') || c.ends_with(" Cr"));
                let color = if cur { Color32::WHITE } else if minus { WRONG } else if rows[i].bold { VALUE } else { INK };
                let resp = sheet::text(ui, Rect::from_min_size(egui::pos2(x, r.top()), egui::vec2(*w, TAB_ROW)), c, color, rows[i].bold, columns[n].1, Sense::click());
                if !cur && on && resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if resp.clicked() && on {
                    sel = i;
                    hit = Some(resp.double_clicked());
                    t.right = n >= 2;
                }
                x += w;
            }
        }
    });
    let moved = if scrolls { shown.state.offset.x } else { 0.0 };
    ui.ctx().data_mut(|d| d.insert_temp(across, moved));
    let mut head = ui.new_child(egui::UiBuilder::new().max_rect(body));
    head.set_clip_rect(Rect::from_min_size(body.min, egui::vec2(body.width(), TAB_ROW)).intersect(ui.clip_rect()));
    let mut x = body.left() - moved;
    for (c, w) in t.table.columns.iter().zip(&w) {
        sheet::text(&mut head, Rect::from_min_size(egui::pos2(x, body.top()), egui::vec2(*w, TAB_ROW)), c.0, INK, true, c.1, Sense::hover());
        x += w;
    }
    t.sel = sel;
    hit
}

pub const KEYS: [&[(&str, &str)]; 3] = [
    &[
        ("F1", "Shortcut Keys"), ("Alt/Ctrl + F1", "Add Account"), ("Alt/Ctrl + F2", "Add Item"), ("Alt/Ctrl + F3", "Add Voucher (choose type)"), ("Alt/Ctrl + F5", "Add Payment Voucher"),
        ("Alt/Ctrl + F6", "Add Receipt Voucher"), ("Alt/Ctrl + F7", "Add Journal Voucher"), ("Alt/Ctrl + F8", "Add Sales Voucher"), ("Alt/Ctrl + F9", "Add Purchase Voucher"), ("F10", "Calculator"),
        ("Alt/Ctrl + A", "Account Monthly Summary"), ("Alt/Ctrl + B", "Balance Sheet"), ("Alt/Ctrl + D", "Item Ledger"), ("Alt/Ctrl + F", "Features / Options"), ("Alt/Ctrl + I", "Item Monthly Summary"),
        ("Alt/Ctrl + L", "Account Ledger"), ("Alt/Ctrl + S", "Stock Status (Grouped)"), ("Alt/Ctrl + T", "Trial Balance (Grouped)"), ("Alt + G", "GST Summary"), ("Ctrl+Alt+A T D P H F", "Open a menu section"), ("Ctrl + Alt + M", "Open or hide the menu"),
    ],
    &[
        ("Enter / Tab", "Next field"), ("Shift + Tab", "Back one field"), ("Backspace", "Back one field when empty"), ("Arrow keys", "Move between fields"), ("Home / End / Backspace", "Edit the field"),
        ("Delete", "Clear the field"), ("Y / N", "Answer Yes or No"), ("Esc", "Quit / Go back"), ("F2", "Save Master / Voucher"), ("F3", "Add New Master from a list field"), ("F4", "Std. Narration"),
        ("F5", "List of Records"), ("F6", "Change Voucher Type"), ("F7 / Alt + R", "Repeat Last Value"), ("F8", "Delete Master / Voucher"), ("F9", "Delete Selected Row"), ("F11", "Pick from Orders/Challans"),
        ("Alt/Ctrl + M", "Modify Master"), ("Alt/Ctrl + P", "Print Voucher"), ("Alt + X", "Cancel / Activate Voucher"), ("Page Up / Page Down", "Previous / Next Record"), ("F12", "Copy Voucher / Master"), ("Alt + F12", "Paste Voucher / Master"),
    ],
    &[
        ("In reports and lists", ""), ("Up / Down", "Move"), ("Page Up / Down", "Move 20 rows"), ("Home / End", "First / Last row"), ("Left / Right", "Choose what Enter opens"), ("Enter", "Details"),
        ("F2", "Change Date"), ("F3", "Search"), ("F4", "Clearing Date (Bank Reconciliation)"), ("F8", "Delete"), ("F9", "Hide Row"), ("R", "Refresh"), ("E", "Export"), ("P", "Print"), ("Esc", "Quit / Go back"),
        ("On the company list", ""), ("Enter", "Open Company"), ("N", "New Company"), ("B", "Restore Backup"),
    ],
];

fn card() -> egui::Frame {
    egui::Frame::NONE.fill(Color32::WHITE).stroke((1.0, CARD_LINE)).corner_radius(8.0).inner_margin(egui::Margin::symmetric(16, 14)).shadow(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(40) })
}

fn mark(ui: &mut Ui, colour: Color32, good: bool) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), Sense::hover());
    let (p, c) = (ui.painter(), r.center());
    p.circle_filled(c, 9.0, colour);
    let line = egui::Stroke::new(2.0_f32, Color32::WHITE);
    if good {
        p.line_segment([c + egui::vec2(-4.0, 0.0), c + egui::vec2(-1.0, 3.0)], line);
        p.line_segment([c + egui::vec2(-1.0, 3.0), c + egui::vec2(4.5, -3.0)], line);
    } else {
        p.line_segment([c + egui::vec2(0.0, -5.0), c + egui::vec2(0.0, 1.0)], line);
        p.circle_filled(c + egui::vec2(0.0, 4.5), 1.4, Color32::WHITE);
    }
}

fn cross(ui: &mut Ui) -> bool {
    let button = egui::Button::new(RichText::new("\u{d7}").size(18.0).color(CARD_MUTED)).frame(false).min_size(egui::vec2(24.0, 24.0));
    let r = ui.add(button);
    sheet::hover(ui, &r);
    r.on_hover_text("Close this message").clicked()
}

fn draw_keys(ui: &mut Ui) {
    let long = |s: &str| ui.fonts(|f| s.chars().map(|c| f.glyph_width(&FontId::proportional(13.0), c)).sum::<f32>()) + 11.0;
    let need = KEYS.map(|l| (l.iter().map(|x| if x.1.is_empty() { 0.0 } else { long(x.0) }).fold(0.0, f32::max), l.iter().map(|x| long(x.1)).fold(0.0, f32::max)));
    let wide: f32 = need.iter().map(|n| n.0 + n.1).sum();
    let gap = ((ui.available_width() - wide - 24.0) / 3.0).max(4.0);
    egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
        let o = ui.cursor().min;
        ui.allocate_space(egui::vec2(wide + gap * 2.0 + 12.0, 24.0 * ROW));
        let mut x = o.x + 6.0;
        for ((title, list), (k_w, what_w)) in ["General Hot Keys", "Hot Keys During Entry", "Other Screens"].iter().zip(KEYS).zip(need) {
            let cell = |dx: f32, n: usize, w: f32| Rect::from_min_size(egui::pos2(x + dx, o.y + 4.0 + n as f32 * ROW), egui::vec2(w, ROW));
            sheet::sized_text(ui, cell(0.0, 0, k_w + what_w), title, 13.0, BAR, true, false, Sense::hover());
            for (n, (k, what)) in list.iter().enumerate() {
                sheet::sized_text(ui, cell(0.0, n + 1, if what.is_empty() { k_w + what_w } else { k_w }), k, 13.0, LABEL, true, false, Sense::hover());
                sheet::sized_text(ui, cell(k_w, n + 1, what_w), what, 13.0, INK, false, false, Sense::hover());
            }
            x += k_w + what_w + gap;
        }
    });
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().maximized == Some(false) && i.viewport().minimized != Some(true)) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        self.ui(ctx);
    }
}

pub fn window() -> egui::ViewportBuilder {
    egui::ViewportBuilder::default().with_title("Bookish").with_min_inner_size([1000.0, 660.0]).with_maximized(true)
}

pub fn data_dir() -> PathBuf {
    match std::env::var_os("BOOKISH_DIR") {
        Some(d) => PathBuf::from(d),
        None => data_dir_in(Path::new(&std::env::var_os("USERPROFILE").unwrap_or_default())),
    }
}

pub fn data_dir_in(home: &Path) -> PathBuf {
    let docs = home.join("Documents");
    let (now, before) = (docs.join("Bookish"), docs.join("Easy Accounting"));
    if !now.exists() && before.exists() { before } else { now }
}
