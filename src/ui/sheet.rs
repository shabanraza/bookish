use super::series;
use crate::alarms::{Alarm, LEVELS};
use crate::batch::{Batch, Stock};
use crate::bank::Key as BankKey;
use crate::db::{category_key, BillRef, Db, OldCheque, Simple, STATES};
use crate::reports::Master;
use crate::voucher::{offered, VType, TAX_TYPES};
use crate::Res;
use chrono::NaiveDate;
use eframe::egui::{self, Align2, Color32, FontId, Label, Rect, RichText, Sense, Ui};
use std::collections::BTreeMap;

pub type Opt = (i64, String, String);

#[derive(Clone, Debug, PartialEq)]
pub enum Src {
    Account,
    Party,
    CashBank,
    Bank,
    Group,
    Item,
    Simple(Simple),
    Sundry,
    Bom,
    Series(VType),
    TaxCategory,
    TdsCategory,
    Transporter,
    Users,
    State,
    TaxType(bool),
    Fixed(Vec<Opt>),
    LineUnit,
}

impl Src {
    pub fn no_match(&self) -> &'static str {
        match self {
            Src::Fixed(_) | Src::State | Src::TaxType(_) | Src::LineUnit => "Nothing matches. Choose one from the list",
            _ => "Nothing matches. Press F3 to add a new one",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum K {
    Text,
    Upper,
    Money,
    Qty,
    Pct,
    Int,
    Date,
    YesNo,
    Password,
    Alarm,
    Button,
    Pick(Src),
    Show,
}

#[derive(Clone, Debug)]
pub struct Fld {
    pub key: &'static str,
    pub label: String,
    pub k: K,
    pub t: String,
    pub id: i64,
    pub off: bool,
    pub skip: bool,
    pub at: (f32, f32, f32, f32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub t: String,
    pub id: i64,
    pub off: bool,
}

pub const TAX_LINES: [(i64, &str); 3] = [(-101, "CGST"), (-102, "SGST"), (-103, "IGST")];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub c: Vec<Cell>,
    pub rate: i64,
    pub disc: i64,
    pub item_tax: i64,
    pub auto: bool,
    pub tax: bool,
    pub alt: Option<crate::voucher::Alt>,
    pub batches: Vec<Batch>,
    pub serials: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Manual,
    Append,
    Adjust,
}

#[derive(Clone, Debug)]
pub struct BatchBox {
    pub item: i64,
    pub date: NaiveDate,
    pub qty: i64,
    pub alt: Option<crate::voucher::Alt>,
    pub unit: String,
    pub inward: bool,
    pub mode: Mode,
    pub days: i64,
    pub mfg: bool,
    pub exp: bool,
    pub held: Vec<Stock>,
    pub till: Vec<Stock>,
    pub list: Vec<Stock>,
    pub zero: bool,
    pub hide_expired: bool,
}

#[derive(Clone, Debug, Default)]
pub struct SerialBox {
    pub item: i64,
    pub inward: bool,
    pub qty: i64,
    pub all: Vec<(String, Option<NaiveDate>)>,
    pub ticked: Vec<bool>,
    pub filter: String,
    pub loose: bool,
    pub last: String,
}

#[derive(Clone, Debug)]
pub struct Grid {
    pub title: &'static str,
    pub cols: Vec<(&'static str, f32, K)>,
    pub rows: Vec<Line>,
    pub show: usize,
    pub at: (f32, f32),
    pub foot: Vec<(usize, String)>,
    pub heads: Vec<String>,
    pub num: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pos {
    Head(usize),
    Cell(usize, usize, usize),
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Voucher(VType),
    Master(Master),
    BulkTax,
    Company { create: bool },
    Options,
    InvoiceSetup,
    SlipSetup,
    BackupSetup,
    Alarms,
    Counter,
    Transport,
    Transporter,
    Auth,
    User,
    UserPick,
    Pdc,
    PdcList,
    Login,
    Import(bool),
    Report(super::View),
    Price,
    Due,
    Bills(i64),
    Openings(i64),
    Pick(super::PickFor),
    Find,
    Clear(BankKey, NaiveDate),
    Cheques(i64),
    Levels(bool),
    Critical,
    CancelNote,
    Batch,
    BatchSetup,
    Serial,
    SerialSetup,
    SerialNumbering,
    SerialGen,
    Numbering,
    TdsCalc,
    TdsRefs,
    TdsParty,
    TdsExpense,
    Deposit,
}

#[derive(Clone, Debug)]
pub struct Sheet {
    pub what: What,
    pub tds: Vec<crate::tds::Ref>,
    pub tds_asked: Vec<(i64, i64)>,
    pub tds_seen: bool,
    pub tds_info: Vec<(&'static str, String)>,
    pub deposit: Option<crate::tds::Deposit>,
    pub transport: Option<crate::voucher::Transport>,
    pub transport_seen: bool,
    pub taxed: bool,
    pub untaxed_ok: bool,
    pub title: String,
    pub id: i64,
    pub head: Vec<Fld>,
    pub grids: Vec<Grid>,
    pub pos: Pos,
    pub edit: Option<String>,
    pub opts: Vec<Opt>,
    pub hl: usize,
    pub dirty: bool,
    pub nested: bool,
    pub note: String,
    pub day: String,
    pub next_no: String,
    pub info: Vec<(&'static str, String)>,
    pub adj: BTreeMap<i64, Vec<(i64, i64)>>,
    pub refs: BTreeMap<i64, Vec<BillRef>>,
    pub openings: Vec<BillRef>,
    pub cheques: Vec<OldCheque>,
    pub levels: Vec<crate::db::Level>,
    pub source: i64,
    pub before_tax: BTreeMap<i64, bool>,
    pub due: Option<NaiveDate>,
    pub ref_no: String,
    pub ref_date: Option<NaiveDate>,
    pub due_seen: bool,
    pub owed: bool,
    pub fresh: bool,
    pub warn: String,
    pub reprice: bool,
    pub alarm: Option<Alarm>,
    pub passed: bool,
    pub hsn_seen: bool,
    pub answered: usize,
    pub straight: bool,
    pub levels_unit: i64,
    pub cancelled: bool,
    pub number_seen: Option<(i64, String, String)>,
    pub batch: Option<Box<BatchBox>>,
    pub batch_seen: bool,
    pub serial: Option<Box<SerialBox>>,
    pub serial_seen: bool,
    pub settings: Vec<(&'static str, String)>,
}

pub const END: i64 = -1;
pub const NEW_REF: i64 = -2;

impl Fld {
    pub fn new(key: &'static str, label: &str, k: K) -> Fld {
        Fld { key, label: label.into(), k, t: String::new(), id: 0, off: false, skip: false, at: (0.0, 0.0, 0.0, 0.0) }
    }
    pub fn val(mut self, t: impl Into<String>) -> Fld {
        self.t = t.into();
        self
    }
    pub fn pick(mut self, id: i64, t: impl Into<String>) -> Fld {
        self.id = id;
        self.t = t.into();
        self
    }
    pub fn at(mut self, x: f32, y: f32, label: f32, w: f32) -> Fld {
        self.at = (x, y, label, w);
        self
    }
    pub fn skip(mut self) -> Fld {
        self.skip = true;
        self
    }
}

impl Grid {
    pub fn new(title: &'static str, at: (f32, f32), show: usize, cols: Vec<(&'static str, f32, K)>) -> Grid {
        let mut g = Grid { title, cols, rows: vec![], show, at, foot: vec![], heads: vec![], num: "S.N." };
        g.rows.push(g.blank());
        g
    }
    pub fn head(&self, col: usize) -> &str {
        self.heads.get(col).map_or(self.cols[col].0, String::as_str)
    }
    pub fn blank(&self) -> Line {
        Line { c: self.cols.iter().map(|c| Cell { off: c.2 == K::Pick(Src::LineUnit), ..Default::default() }).collect(), ..Default::default() }
    }
    pub fn open(&self, row: usize, col: usize) -> bool {
        self.cols[col].2 != K::Show && !self.rows[row].c[col].off
    }
    pub fn right(&self, col: usize) -> bool {
        let (name, _, kind) = &self.cols[col];
        match kind {
            K::Money | K::Qty | K::Pct => true,
            K::Show => !matches!(*name, "Item" | "Unit" | "Present Category" | "Category" | "Bank Name" | "PDC Date" | "Type" | "Vch No." | "Account"),
            _ => false,
        }
    }
    pub fn first(&self, row: usize) -> usize {
        (0..self.cols.len()).find(|c| self.open(row, *c)).unwrap_or(0)
    }
    pub fn lead(&self) -> f32 {
        if self.num == "S.N." { 36.0 } else { 52.0 }
    }
    pub fn width(&self) -> f32 {
        self.lead() + self.cols.iter().map(|c| c.1).sum::<f32>()
    }
    pub fn height(&self) -> f32 {
        ROW * (self.show as f32 + 1.0) + if self.title.is_empty() { 0.0 } else { ROW }
    }
}

impl Sheet {
    pub fn new(what: What, title: &str, head: Vec<Fld>, grids: Vec<Grid>) -> Sheet {
        let first = head.iter().position(|f| !f.off && !f.skip && f.k != K::Show);
        Sheet {
            what, title: title.into(), id: 0, head, grids, pos: first.map_or(Pos::Cell(0, 0, 0), Pos::Head), edit: None, opts: vec![], hl: 0, dirty: false,
            nested: false, note: String::new(), day: String::new(), next_no: String::new(), info: vec![], adj: BTreeMap::new(), refs: BTreeMap::new(), openings: vec![], cheques: vec![], levels: vec![], source: 0, before_tax: BTreeMap::new(), due: None, ref_no: String::new(), ref_date: None, due_seen: false, owed: false, fresh: false, warn: String::new(), reprice: false, alarm: None, passed: false, hsn_seen: false, answered: 0, straight: false, levels_unit: 0, cancelled: false, number_seen: None, batch: None, batch_seen: false, serial: None, serial_seen: false, settings: vec![], tds: vec![], tds_asked: vec![], tds_seen: false, tds_info: vec![], deposit: None, transport: None, transport_seen: false, taxed: false, untaxed_ok: false,
        }
    }
    pub fn f(&self, key: &str) -> Option<&Fld> {
        self.head.iter().find(|f| f.key == key)
    }
    pub fn text(&self, key: &str) -> &str {
        self.f(key).map_or("", |f| f.t.as_str())
    }
    pub fn pick_id(&self, key: &str) -> i64 {
        self.f(key).map_or(0, |f| f.id)
    }
    pub fn set(&mut self, key: &str, id: i64, t: impl Into<String>) {
        if let Some(f) = self.head.iter_mut().find(|f| f.key == key) {
            f.id = id;
            f.t = t.into();
        }
    }
    pub fn optional(&self) -> bool {
        matches!(self.pos, Pos::Head(i) if self.head.get(i).is_some_and(|f| [true, false].iter().any(|s| category_key(*s) == f.key)))
    }
    pub fn yes(&self, key: &str) -> bool {
        self.text(key) == "Y"
    }
    pub fn overlay(&self) -> bool {
        matches!(self.what, What::Price | What::Due | What::Bills(_) | What::Openings(_) | What::Pick(_) | What::Find | What::Clear(..) | What::Cheques(_) | What::Levels(_) | What::Critical | What::CancelNote | What::Batch | What::BatchSetup | What::Numbering | What::Serial | What::SerialSetup | What::SerialNumbering | What::SerialGen | What::TdsCalc | What::TdsRefs | What::TdsParty | What::TdsExpense | What::Deposit | What::Transport | What::Transporter | What::Login | What::UserPick)
    }
    pub fn kind(&self) -> K {
        match self.pos {
            Pos::Head(i) => self.head.get(i).map_or(K::Show, |f| f.k.clone()),
            Pos::Cell(g, _, c) => self.grids[g].cols[c].2.clone(),
        }
    }
    pub fn current(&self) -> (String, i64) {
        match self.pos {
            Pos::Head(i) => self.head.get(i).map_or_else(Default::default, |f| (f.t.clone(), f.id)),
            Pos::Cell(g, r, c) => {
                let x = &self.grids[g].rows[r].c[c];
                (x.t.clone(), x.id)
            }
        }
    }
    pub fn put(&mut self, id: i64, t: String) {
        match self.pos {
            Pos::Head(i) => {
                self.head[i].id = id;
                self.head[i].t = t;
            }
            Pos::Cell(g, r, c) => {
                let x = &mut self.grids[g].rows[r].c[c];
                x.id = id;
                x.t = t;
            }
        }
    }
    fn head_from(&self, from: usize) -> Option<usize> {
        (from..self.head.len()).find(|i| !self.head[*i].off && !self.head[*i].skip && self.head[*i].k != K::Show)
    }
    pub fn go_grid(&mut self, g: usize) -> bool {
        if g >= self.grids.len() {
            return false;
        }
        let grid = &mut self.grids[g];
        let row = grid.rows.iter().position(|r| r.c.iter().all(|c| c.t.is_empty())).unwrap_or(grid.rows.len());
        if row == grid.rows.len() {
            let b = grid.blank();
            grid.rows.push(b);
        }
        self.pos = Pos::Cell(g, row, grid.first(row));
        true
    }
    pub fn forward(&mut self) -> bool {
        match self.pos {
            Pos::Head(i) => match self.head_from(i + 1) {
                Some(n) => {
                    self.pos = Pos::Head(n);
                    true
                }
                None if !self.grids.is_empty() => {
                    self.pos = Pos::Cell(0, 0, self.grids[0].first(0));
                    true
                }
                None => false,
            },
            Pos::Cell(g, r, c) => {
                let grid = &mut self.grids[g];
                if let Some(n) = (c + 1..grid.cols.len()).find(|n| grid.open(r, *n)) {
                    self.pos = Pos::Cell(g, r, n);
                } else {
                    if r + 1 == grid.rows.len() {
                        let b = grid.blank();
                        grid.rows.push(b);
                    }
                    self.pos = Pos::Cell(g, r + 1, grid.first(r + 1));
                }
                true
            }
        }
    }
    fn back_stop(&self, i: usize) -> bool {
        let f = &self.head[i];
        !f.off && !f.skip && f.k != K::Show
    }
    pub fn nothing_typed(&self) -> bool {
        self.edit.as_ref().map_or_else(|| self.current().0.is_empty(), String::is_empty)
    }
    pub fn previous(&mut self) {
        let Pos::Cell(g, r, c) = self.pos else { return self.back() };
        let grid = &self.grids[g];
        let open = |r: usize, end: usize| (0..end).rev().find(|n| grid.open(r, *n)).map(|n| Pos::Cell(g, r, n));
        match open(r, c).or_else(|| if r > 0 { open(r - 1, grid.cols.len()) } else { None }) {
            Some(p) => self.pos = p,
            None => self.back(),
        }
    }
    pub fn back(&mut self) {
        match self.pos {
            Pos::Head(i) => {
                if let Some(n) = (0..i).rev().find(|i| self.back_stop(*i)) {
                    self.pos = Pos::Head(n);
                }
            }
            Pos::Cell(g, r, _) if r > 0 => self.pos = Pos::Cell(g, r - 1, self.grids[g].first(r - 1)),
            Pos::Cell(g, _, _) if g > 0 => {
                let r = self.grids[g - 1].rows.len() - 1;
                self.pos = Pos::Cell(g - 1, r, self.grids[g - 1].first(r));
            }
            Pos::Cell(..) => {
                if let Some(n) = (0..self.head.len()).rev().find(|i| self.back_stop(*i)) {
                    self.pos = Pos::Head(n);
                }
            }
        }
    }
    pub fn side(&mut self, step: isize) {
        if let Pos::Cell(g, r, c) = self.pos {
            let mut n = c as isize + step;
            while n >= 0 && (n as usize) < self.grids[g].cols.len() {
                if self.grids[g].open(r, n as usize) {
                    self.pos = Pos::Cell(g, r, n as usize);
                    return;
                }
                n += step;
            }
        } else if step < 0 {
            self.back()
        }
    }
    pub fn matches(&self) -> Vec<Opt> {
        let q = self.edit.as_deref().unwrap_or("").trim().to_lowercase();
        let mut a = vec![];
        let mut b = vec![];
        for o in &self.opts {
            let (n, x) = (o.1.to_lowercase(), o.2.to_lowercase());
            if n.starts_with(&q) {
                a.push(o.clone());
            } else if n.contains(&q) || (q.len() > 2 && x.contains(&q)) {
                b.push(o.clone());
            }
        }
        a.extend(b);
        a
    }
    pub fn start(&mut self, db: Option<&Db>, text: String) -> Res<()> {
        if let K::Pick(src) = self.kind() {
            self.opts = match (src, self.pos) {
                (Src::LineUnit, Pos::Cell(g, r, _)) => line_units(db.ok_or("Open a company first")?, self.grids[g].rows[r].c[0].id)?,
                (src, _) => options(db, &src)?,
            };
            if let Pos::Cell(g, _, 0) = self.pos {
                if self.current().0.is_empty() && text.is_empty() && !matches!(self.what, What::Bills(_)) || matches!(self.what, What::Bills(_)) && g == 0 {
                    self.opts.insert(0, (END, "End of List".into(), String::new()));
                }
            }
            self.hl = 0;
            if text.is_empty() {
                let cur = self.current().1;
                if cur != 0 {
                    self.hl = self.opts.iter().position(|o| o.0 == cur).unwrap_or(0);
                } else if let What::Bills(amount) = self.what {
                    let rows = &self.grids[0].rows;
                    let used: i64 = rows.iter().map(|r| crate::money::parse_money(&r.c[2].t).unwrap_or(0)).sum();
                    if used < amount {
                        self.hl = self.opts.iter().position(|o| o.0 != END && o.0 != NEW_REF && !rows.iter().any(|r| r.c[0].id == o.0)).unwrap_or(0);
                    }
                } else if let (What::Batch, Some(b)) = (&self.what, &self.batch) {
                    let rows = &self.grids[0].rows;
                    let used: i64 = rows.iter().filter(|r| !r.c[0].t.is_empty()).map(|r| crate::money::parse_qty(&r.c[1].t).unwrap_or(0)).sum();
                    if used < b.qty {
                        self.hl = self.opts.iter().position(|o| o.0 != END && !rows.iter().any(|r| r.c[0].id == o.0)).unwrap_or(0);
                    }
                }
            }
        }
        self.edit = Some(text);
        self.fresh = true;
        Ok(())
    }
}

fn line_units(db: &Db, item: i64) -> Res<Vec<Opt>> {
    let units = db.simple(Simple::Unit)?;
    let Some(i) = db.items()?.into_iter().find(|i| i.id == item) else { return Ok(vec![]) };
    Ok([Some(i.unit_id), i.alt.map(|a| a.unit_id)].into_iter().flatten().filter_map(|id| units.iter().find(|u| u.0 == id)).map(|u| (u.0, u.1.clone(), String::new())).collect())
}

pub fn options(db: Option<&Db>, src: &Src) -> Res<Vec<Opt>> {
    let state = |s: &(&str, &str)| (s.0.parse().unwrap_or(0), s.1.to_string(), s.0.to_string());
    match src {
        Src::State => {
            let mut v: Vec<Opt> = STATES.iter().map(state).collect();
            v.sort_by(|a, b| a.1.cmp(&b.1));
            return Ok(v);
        }
        Src::TaxType(sale) => return Ok(TAX_TYPES.iter().enumerate().filter(|(_, t)| offered(t, *sale)).map(|(i, t)| (i as i64 + 1, t.to_string(), String::new())).collect()),
        Src::Fixed(v) => return Ok(v.clone()),
        _ => {}
    }
    let db = db.ok_or("Open a company first")?;
    let groups: BTreeMap<i64, String> = db.groups()?.into_iter().map(|g| (g.id, g.name)).collect();
    let accounts = |keep: Option<Vec<i64>>| -> Res<Vec<Opt>> {
        Ok(db
            .accounts()?
            .into_iter()
            .filter(|a| keep.as_ref().is_none_or(|k| k.contains(&a.group_id)))
            .map(|a| (a.id, a.name, groups.get(&a.group_id).cloned().unwrap_or_default()))
            .collect())
    };
    Ok(match src {
        Src::Account => accounts(None)?,
        Src::CashBank => accounts(Some(db.cash_bank_groups()?))?,
        Src::Bank => accounts(Some(db.bank_groups()?))?,
        Src::Party => {
            let mut g = db.party_groups()?;
            g.extend(db.cash_bank_groups()?);
            accounts(Some(g))?
        }
        Src::Group => groups.into_iter().map(|(i, n)| (i, n, String::new())).collect::<Vec<_>>().sorted(),
        Src::Item => {
            let g: BTreeMap<i64, String> = db.simple(Simple::ItemGroup)?.into_iter().collect();
            db.items()?.into_iter().map(|i| (i.id, i.name, g.get(&i.group_id).cloned().unwrap_or_default())).collect()
        }
        Src::Simple(s) => db.simple(*s)?.into_iter().map(|x| (x.0, x.1, String::new())).collect::<Vec<_>>().sorted(),
        Src::Sundry => db.sundries()?.into_iter().map(|s| (s.id, s.name, if s.sign > 0 { "Additive" } else { "Subtractive" }.into()))
            .chain(TAX_LINES.iter().map(|(id, n)| (*id, n.to_string(), "Additive".into()))).collect(),
        Src::Bom => db.boms()?.into_iter().map(|b| (b.id, b.name, String::new())).collect(),
        Src::Series(v) => std::iter::once((0, "Main".to_string(), String::new())).chain(db.series(*v)?.into_iter().map(|s| (s.id, s.name, String::new()))).collect(),
        Src::TaxCategory => db.tax_categories()?.into_iter().map(|c| (c.id, c.name, crate::ui::forms::tax_kind(&c.kind).1.into())).collect(),
        Src::TdsCategory => crate::tds::categories(db)?.into_iter().map(|c| (c.id, c.name, c.section)).collect(),
        Src::Transporter => db.transporters()?,
        Src::Users => db.users()?.into_iter().map(|u| (u.id, u.name, if u.superuser { "Super User" } else { "" }.into())).collect(),
        _ => vec![],
    })
}

trait Sorted {
    fn sorted(self) -> Self;
}
impl Sorted for Vec<Opt> {
    fn sorted(mut self) -> Self {
        self.sort_by_key(|a| a.1.to_lowercase());
        self
    }
}

pub const ROW: f32 = 21.0;
pub const FIELD: f32 = 23.0;
pub const INK: Color32 = Color32::from_rgb(28, 32, 40);
pub const LABEL: Color32 = Color32::from_rgb(64, 70, 80);
pub const VALUE: Color32 = Color32::from_rgb(17, 70, 66);
pub const ACTIVE: Color32 = Color32::from_rgb(22, 52, 51);
pub const HILITE: Color32 = Color32::from_rgb(15, 118, 110);
pub const LINE: Color32 = Color32::from_rgb(205, 208, 214);
pub const BORDER: Color32 = Color32::from_rgb(130, 138, 152);
pub const LOCKED: Color32 = Color32::from_rgb(232, 234, 238);

pub fn text(ui: &mut Ui, r: Rect, s: &str, color: Color32, bold: bool, right: bool, sense: Sense) -> egui::Response {
    sized_text(ui, r, s, 14.0, color, bold, right, sense)
}

#[allow(clippy::too_many_arguments)]
pub fn sized_text(ui: &mut Ui, r: Rect, s: &str, size: f32, color: Color32, bold: bool, right: bool, sense: Sense) -> egui::Response {
    let t = RichText::new(s).color(color).size(size);
    let t = if bold { t.strong().color(color) } else { t };
    let layout = if right { egui::Layout::right_to_left(egui::Align::Center) } else { egui::Layout::left_to_right(egui::Align::Center) };
    let inner = r.shrink2(egui::vec2(4.0, 0.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    if !s.is_empty() {
        child.add(Label::new(t).selectable(false).extend());
    }
    ui.interact(r, ui.id().with(("cell", r.min.x as i32, r.min.y as i32)), sense)
}

pub fn input_box(ui: &Ui, r: Rect, k: &K, cur: bool) {
    let b = r.shrink2(egui::vec2(0.0, 0.5));
    let (fill, line) = match k {
        _ if cur => (Color32::from_rgb(232, 245, 243), HILITE),
        K::Show => (LOCKED, LINE),
        _ => (Color32::WHITE, BORDER),
    };
    ui.painter().rect(b, 2.0, fill, (if cur { 2.0 } else { 1.0 }, line), egui::StrokeKind::Inside);
    if matches!(k, K::Pick(_)) && r.width() > 60.0 {
        let c = egui::pos2(r.right() - 10.0, r.center().y);
        let v = |x: f32, y: f32| c + egui::vec2(x, y);
        ui.painter().add(egui::Shape::convex_polygon(vec![v(-4.0, -2.0), v(4.0, -2.0), v(0.0, 3.0)], if cur { HILITE } else { BORDER }, egui::Stroke::NONE));
    }
}

fn choices(ui: &mut Ui, r: Rect, now: &str, cur: bool) -> Option<usize> {
    input_box(ui, r, &K::Alarm, cur);
    let w = r.width() / LEVELS.len() as f32;
    let mut hit = None;
    for (n, name) in LEVELS.iter().enumerate() {
        let one = Rect::from_min_size(r.min + egui::vec2(w * n as f32, 0.0), egui::vec2(w, r.height()));
        let c = one.center();
        let resp = ui.interact(one, ui.id().with(("level", one.min.x as i32, one.min.y as i32)), Sense::click());
        ui.painter().circle(c, 6.0, Color32::WHITE, (1.5, if cur { HILITE } else { BORDER }));
        if now == *name {
            ui.painter().circle_filled(c, 3.5, INK);
        }
        hover(ui, &resp);
        if resp.clicked() {
            hit = Some(n);
        }
    }
    hit
}

pub fn hover(ui: &Ui, r: &egui::Response) {
    if r.is_pointer_button_down_on() {
        ui.painter().rect_filled(r.rect, 2.0, Color32::from_rgba_unmultiplied(15, 118, 110, 90));
    } else if r.hovered() {
        ui.painter().rect_filled(r.rect, 2.0, Color32::from_rgba_unmultiplied(15, 118, 110, 36));
    }
    if r.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

pub enum Click {
    At(Pos),
    Option(usize),
    Below(usize),
    Locked(String),
    Wheel(isize),
    Rows(isize),
    Level(usize, usize),
}

fn wheel(ui: &mut Ui) -> Option<isize> {
    let turned = ui.input_mut(|i| {
        let mut lines = 0.0;
        i.events.retain(|e| match e {
            egui::Event::MouseWheel { unit, delta, .. } => {
                lines -= if *unit == egui::MouseWheelUnit::Point { delta.y / ROW } else { delta.y * 3.0 };
                false
            }
            _ => true,
        });
        lines
    });
    (turned != 0.0).then(|| (turned.signum() * turned.abs().max(1.0)).round() as isize)
}

pub fn draw(ui: &mut Ui, s: &mut Sheet, origin: egui::Pos2, tall: f32, on: bool) -> Option<Click> {
    let mut click = None;
    let mut active = None;
    if s.what == What::Alarms {
        if let Some((x, _, lw, w)) = s.head.iter().find(|f| f.k == K::Alarm).map(|f| f.at) {
            for (n, name) in LEVELS.iter().enumerate() {
                let w = w / LEVELS.len() as f32;
                let r = Rect::from_min_size(origin + egui::vec2(x + lw + w * n as f32, 2.0), egui::vec2(w, FIELD));
                ui.put(r, Label::new(RichText::new(*name).color(INK).size(13.0).strong()).selectable(false));
            }
        }
    }
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(origin + egui::vec2(x, y * tall), egui::vec2(w, h * tall));
    let plain = s.what == What::Counter;
    for (i, f) in s.head.iter().enumerate().filter(|(_, f)| !f.off) {
        let (x, y, lw, w) = f.at;
        let label = match (plain, f.k == K::Show) {
            (false, _) => LABEL,
            (true, false) => series::MAROON,
            (true, true) => series::GREY,
        };
        text(ui, at(x, y, lw, FIELD), &f.label, label, false, false, Sense::hover());
        let r = at(x + lw, y, w, FIELD);
        let cur = on && s.pos == Pos::Head(i);
        if f.k == K::Alarm {
            if cur {
                active = Some(r);
            }
            if let Some(n) = choices(ui, r, &f.t, cur) {
                click = Some(Click::Level(i, n));
            }
            continue;
        }
        if !plain {
            input_box(ui, r, &f.k, cur);
        } else if cur && f.k != K::Show {
            ui.painter().rect_filled(r, 0.0, Color32::BLACK);
        }
        if cur {
            active = Some(r);
        }
        if f.k == K::Button {
            let resp = text(ui, r, &f.t, INK, true, false, Sense::click());
            if resp.clicked() {
                click = Some(Click::At(Pos::Head(i)));
            }
            hover(ui, &resp);
            continue;
        }
        if !(cur && s.edit.is_some()) {
            let stars = "\u{2022}".repeat(f.t.chars().count());
            let ink = if plain && cur && f.k != K::Show { Color32::WHITE } else { INK };
            let resp = text(ui, r, if f.k == K::Password { &stars } else { &f.t }, ink, true, matches!(f.k, K::Money | K::Qty | K::Pct), Sense::click());
            if resp.clicked() && !(plain && f.k == K::Show) {
                click = Some(if f.k == K::Show { Click::Locked(f.label.clone()) } else { Click::At(Pos::Head(i)) });
            }
            if f.k != K::Show && !cur {
                hover(ui, &resp);
            }
        }
    }
    for (g, grid) in s.grids.iter().enumerate() {
        let (x0, mut y) = grid.at;
        let w = grid.width();
        if !grid.title.is_empty() {
            text(ui, at(x0 + w / 2.0 - 70.0, y, 200.0, ROW), grid.title, INK, true, false, Sense::hover());
            y += ROW;
        }
        ui.painter().rect_filled(at(x0, y, w, ROW * (grid.show as f32 + 1.0)), 0.0, Color32::WHITE);
        ui.painter().rect_filled(at(x0, y, w, ROW), 0.0, Color32::from_rgb(226, 230, 236));
        let lead = grid.lead();
        text(ui, at(x0, y, lead, ROW), grid.num, INK, true, false, Sense::hover());
        let mut x = x0 + lead;
        for (n, c) in grid.cols.iter().enumerate() {
            text(ui, at(x, y, c.1, ROW), grid.head(n), INK, true, grid.right(n), Sense::hover());
            x += c.1;
        }
        let cur_row = if let Pos::Cell(cg, r, _) = s.pos { if cg == g { r } else { 0 } } else { 0 };
        let top = (cur_row + 1).saturating_sub(grid.show);
        for n in 0..grid.show {
            let row = top + n;
            let ry = y + ROW * (n as f32 + 1.0);
            if on && matches!(s.pos, Pos::Cell(cg, r, _) if cg == g && r == row) {
                ui.painter().rect_filled(at(x0, ry, w, ROW), 0.0, Color32::from_rgb(230, 243, 241));
            }
            ui.painter().hline(at(x0, ry, w, 0.0).x_range(), origin.y + ry * tall, (1.0, LINE));
            text(ui, at(x0, ry, lead, ROW), &(row + 1).to_string(), INK, false, false, Sense::hover());
            let mut x = x0 + lead;
            for (c, col) in grid.cols.iter().enumerate() {
                let r = at(x, ry, col.1, ROW);
                x += col.1;
                let p = Pos::Cell(g, row, c);
                let cur = on && s.pos == p;
                if cur {
                    input_box(ui, r, &col.2, true);
                    active = Some(r);
                } else if row >= grid.rows.len() && col.2 == K::Show || row < grid.rows.len() && !grid.open(row, c) {
                    ui.painter().rect_filled(r.shrink(0.5), 0.0, LOCKED);
                }
                let t = grid.rows.get(row).map_or("", |l| l.c[c].t.as_str());
                if !(cur && s.edit.is_some()) {
                    let resp = text(ui, r, t, if cur { INK } else { VALUE }, true, grid.right(c), Sense::click());
                    let open = row < grid.rows.len() && grid.open(row, c);
                    if resp.clicked() {
                        click = Some(if open { Click::At(p) } else if row >= grid.rows.len() { Click::Below(g) } else { Click::Locked(col.0.into()) });
                    }
                    if open && !cur {
                        hover(ui, &resp);
                    }
                }
            }
        }
        let mut x = x0 + lead;
        for c in &grid.cols {
            ui.painter().vline(origin.x + x, at(x, y, 0.0, ROW * (grid.show as f32 + 1.0)).y_range(), (1.0, LINE));
            x += c.1;
        }
        if on && matches!(s.what, What::Levels(_)) && ui.rect_contains_pointer(at(x0, y, w, ROW * (grid.show as f32 + 1.0))) {
            if let Some(n) = wheel(ui) {
                click = Some(Click::Rows(n));
            }
        }
        let fy = y + ROW * (grid.show as f32 + 1.0) + 2.0;
        for (c, t) in &grid.foot {
            let x = x0 + lead + grid.cols[..*c].iter().map(|c| c.1).sum::<f32>();
            text(ui, at(x, fy, grid.cols[*c].1, ROW), t, INK, true, true, Sense::hover());
        }
    }
    if let Some(r) = active {
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("active field"), r));
    }
    let (Some(r), Some(_)) = (active, s.edit.as_ref()) else { return click };
    let is_pick = matches!(s.kind(), K::Pick(_));
    let hidden = s.kind() == K::Password;
    let none = if let K::Pick(src) = s.kind() { src.no_match() } else { "" };
    let found = if is_pick { s.matches() } else { vec![] };
    if let Some(buf) = &mut s.edit {
        let id = ui.id().with("editor");
        let before = buf.clone();
        ui.scope(|ui| {
            ui.visuals_mut().override_text_color = Some(INK);
            ui.visuals_mut().extreme_bg_color = Color32::WHITE;
            ui.visuals_mut().text_cursor.stroke = egui::Stroke::new(2.0_f32, HILITE);
            let e = egui::TextEdit::singleline(buf).password(hidden).id(id).frame(false).font(FontId::proportional(14.0)).margin(egui::vec2(4.0, 2.0)).desired_width(r.width());
            let resp = ui.put(r, e);
            if !resp.has_focus() {
                resp.request_focus();
            }
        });
        if s.fresh {
            let mut st = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(buf.chars().count()))));
            st.store(ui.ctx(), id);
            s.fresh = false;
        }
        if *buf != before {
            s.hl = 0;
        }
    }
    if is_pick {
        let show = 10usize;
        let w = r.width().max(420.0);
        let under = found.get(s.hl).and_then(|o| o.2.split_once('\n')).map(|x| x.1.to_string());
        let h = ROW * (show.min(found.len().max(1)) + usize::from(under.is_some())) as f32 + 6.0;
        let screen = ui.ctx().screen_rect();
        let y = if r.bottom() + h > screen.bottom() - 60.0 { r.top() - h - 2.0 } else { r.bottom() + 1.0 };
        let x = r.left().min(screen.right() - w - 8.0);
        let area = egui::Area::new(ui.id().with("list")).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, y));
        area.show(ui.ctx(), |ui| {
            let r = Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h));
            ui.allocate_rect(r, Sense::hover());
            ui.painter().rect(r, 0.0, Color32::WHITE, (1.0, ACTIVE), egui::StrokeKind::Inside);
            let top = (s.hl + 1).saturating_sub(show);
            if found.is_empty() {
                ui.painter().text(r.left_center() + egui::vec2(6.0, 0.0), Align2::LEFT_CENTER, none, FontId::proportional(13.0), LABEL);
            }
            for (n, o) in found.iter().enumerate().skip(top).take(show) {
                let line = Rect::from_min_size(egui::pos2(x + 3.0, y + 3.0 + ROW * (n - top) as f32), egui::vec2(w - 6.0, ROW));
                let cur = n == s.hl;
                if cur {
                    ui.painter().rect_filled(line, 0.0, HILITE);
                }
                let c = if cur { Color32::WHITE } else { INK };
                text(ui, line, &o.1, c, true, false, Sense::hover());
                let resp = text(ui, line, o.2.split('\n').next().unwrap_or(""), c, false, true, Sense::click());
                if resp.clicked() {
                    click = Some(Click::Option(n));
                }
                if !cur {
                    hover(ui, &resp);
                }
            }
            if let Some(t) = &under {
                let line = Rect::from_min_size(egui::pos2(x + 3.0, r.bottom() - ROW - 3.0), egui::vec2(w - 6.0, ROW));
                ui.painter().hline(line.x_range(), line.top(), (1.0, LINE));
                text(ui, line, t, LABEL, false, false, Sense::hover());
            }
            if found.len() > show && ui.rect_contains_pointer(r) {
                if let Some(n) = wheel(ui) {
                    click = Some(Click::Wheel(n));
                }
            }
        });
    }
    click
}
