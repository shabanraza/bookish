use crate::bank;
use crate::db::{state_name, Db};
use crate::voucher::{VType, SETTLED};
use crate::{e2s, money, profit, valuation, Res};
use chrono::{Datelike, NaiveDate};
use rusqlite::{params, types::FromSql};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Master {
    Account,
    AccountGroup,
    Item,
    Sundry,
    Bom,
    Series,
    TaxCategory,
    TdsCategory,
    Simple(crate::db::Simple),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Link {
    #[default]
    None,
    Voucher(i64),
    Ledger(i64),
    Item(i64),
    Master(Master, i64),
    Cheques(i64, bool),
    Party(i64),
    Sold(i64),
    Bills(i64),
    Pending(i64, bool),
    Batches(i64),
    Serial(i64),
}

#[derive(Clone, Debug, Default)]
pub struct Row {
    pub cells: Vec<String>,
    pub link: Link,
    pub link2: Link,
    pub bold: bool,
    pub key: bank::Key,
}

#[derive(Clone, Debug, Default)]
pub struct Table {
    pub title: String,
    pub period: String,
    pub columns: Vec<(&'static str, bool)>,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug)]
pub struct Filter {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub account: i64,
    pub item: i64,
    pub stock: bool,
    pub bank: bank::Options,
    pub show: Show,
    pub prices: (bool, String),
    pub numbers: Numbers,
    pub profit: profit::Options,
    pub analysis: crate::analysis::Options,
}

#[derive(Clone, Debug, Default)]
pub struct Numbers {
    pub vtype: Option<VType>,
    pub series: Option<i64>,
    pub prefix: String,
    pub suffix: String,
    pub across: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ageing {
    pub by_bill: bool,
    pub status: Option<NaiveDate>,
    pub group: Option<i64>,
    pub name: profit::NameAs,
    pub mobile: bool,
    pub detail: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Show {
    #[default]
    Main,
    Alt,
    Both,
    Compound,
}

macro_rules! reports {
    ($($v:ident $title:literal;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Report { $($v),* }
        impl Report {
            pub const ALL: &'static [Report] = &[$(Report::$v),*];
            pub fn title(self) -> &'static str { match self { $(Report::$v => $title),* } }
        }
    };
}

reports! {
    BalanceSheet "Balance Sheet";
    ProfitLoss "Profit & Loss A/c";
    TrialBalance "Trial Balance";
    DayBook "Day Book";
    Ledger "Account Ledger";
    CashBook "Cash/Bank Book";
    BankAll "Bank Reconciliation - All Bank Entries";
    BankUncleared "Bank Reconciliation - Uncleared Bank Entries";
    BankCleared "Bank Reconciliation - Cleared Bank Entries";
    BankStatement "Bank Reconciliation Statement";
    Receivable "Bills Receivable";
    Payable "Bills Payable";
    FifoReceivable "Bills Receivables (FIFO Basis)";
    FifoReceivableSummary "Bills Receivables (FIFO Basis)";
    FifoPayable "Bills Payables (FIFO Basis)";
    FifoPayableSummary "Bills Payables (FIFO Basis)";
    FifoAgeReceivable "Ageing Receivables (FIFO Basis)";
    FifoAgeReceivableGroups "Ageing Receivables (FIFO Basis)";
    FifoAgePayable "Ageing Payables (FIFO Basis)";
    FifoAgePayableGroups "Ageing Payables (FIFO Basis)";
    AgeingReceivable "Ageing Analysis ( Receivables )";
    AgeingPayable "Ageing Analysis ( Payables )";
    StockStatus "Stock Status";
    StockLedger "Stock Ledger";
    Reorder "Items Below Reorder Level";
    SalesRegister "Sales Register";
    PurchaseRegister "Purchase Register";
    SalesByItem "Sales Analysis (Item)";
    SalesByParty "Sales Analysis (Party)";
    PendingOrders "Pending Orders and Challans";
    GstSummary "GST Summary";
    GstB2b "GSTR-1 B2B";
    GstB2c "GSTR-1 B2C";
    GstExport "GSTR-1 Exports";
    GstNotes "GSTR-1 Credit Notes";
    GstHsn "HSN Summary";
    Gst3b "GSTR-3B";
    AuditLog "Audit Trail";
    TdsDeductions "TDS Deduction Details (Non-Salary)";
    BalanceSheetV "Balance Sheet (Vertical)";
    ProfitLossV "Profit & Loss A/c (Vertical)";
    TrialGrouped "Trial Balance (Grouped)";
    OpeningTrial "Opening Trial Balance";
    AccMonthly "Account Monthly Summary";
    AccSummary "Consolidated Summary (Accounts)";
    DailySummary "Daily Summary (Accounts)";
    UnmovedAccounts "Unmoved Accounts";
    AmountReceivable "Amount Receivable";
    AmountPayable "Amount Payable";
    HighValue "Highest Value Transactions";
    CashFlow "Cash Flow";
    Ratios "Ratio Analysis";
    MasterStats "Masters Statistics";
    VoucherStats "Vouchers Statistics";
    OpeningStock "Opening Stock";
    StockGrouped "Stock Status (Grouped)";
    StockHsn "Stock Status (HSN Code-Wise)";
    StockTax "Stock Status (Tax Rate-Wise)";
    ItemSummary "Consolidated Summary (Items)";
    ItemMonthly "Item Monthly Summary";
    ItemDayBook "Inventory Day Book";
    NegativeStock "Negative Stock";
    UnmovedItems "Unmoved Items";
    SalesByItemGroup "Sales Analysis (Item Group)";
    SalesByPartyGroup "Sales Analysis (Party Group)";
    SalesPartyItems "Sales Analysis (One Party - All Items)";
    SalesItemParties "Sales Analysis (One Item - All Parties)";
    PurcByItem "Purchase Analysis (Item)";
    PurcByParty "Purchase Analysis (Party)";
    PurcByItemGroup "Purchase Analysis (Item Group)";
    PurcByPartyGroup "Purchase Analysis (Party Group)";
    PurcPartyItems "Purchase Analysis (One Party - All Items)";
    PurcItemParties "Purchase Analysis (One Item - All Parties)";
    SalesOnePartyItemGroup "Sales Analysis (One Party - Group of Items)";
    SalesOnePartyItemGroups "Sales Analysis (One Party - All Item Groups)";
    SalesPartyGroupItems "Sales Analysis (One Party Group - All Items)";
    SalesPartyGroupItemGroup "Sales Analysis (One Party Group - Group of Items)";
    SalesOneItemPartyGroup "Sales Analysis (One Item - Group of Parties)";
    SalesOneItemPartyGroups "Sales Analysis (One Item - All Party Groups)";
    SalesItemGroupParties "Sales Analysis (One Item Group - All Parties)";
    SalesItemGroupPartyGroup "Sales Analysis (One Item Group - Group of Parties)";
    PurcOnePartyItemGroup "Purchase Analysis (One Party - Group of Items)";
    PurcOnePartyItemGroups "Purchase Analysis (One Party - All Item Groups)";
    PurcPartyGroupItems "Purchase Analysis (One Party Group - All Items)";
    PurcPartyGroupItemGroup "Purchase Analysis (One Party Group - Group of Items)";
    PurcOneItemPartyGroup "Purchase Analysis (One Item - Group of Parties)";
    PurcOneItemPartyGroups "Purchase Analysis (One Item - All Party Groups)";
    PurcItemGroupParties "Purchase Analysis (One Item Group - All Parties)";
    PurcItemGroupPartyGroup "Purchase Analysis (One Item Group - Group of Parties)";
    PriceList "Price List";
    BlankNos "Vouchers with Blank Voucher No.";
    DuplicateNos "Vouchers with Duplicate Voucher No.";
    MissingNos "Missing Voucher No.";
    UnsequencedNos "Vouchers with Unsequenced Voucher No.";
    CancelledNos "Cancelled Voucher Nos.";
    ProfitBills "Bill-wise Profitability";
    ProfitParties "Party-wise Profitability";
    ProfitParty "Profitability";
    ProfitItems "Item-wise Gross Profit";
    ProfitSold "Item-wise Profitability";
    ProfitItemBills "Item-wise Bills";
    BatchStock "Batch-wise Stock";
    BatchExpiring "Expiring Batches";
    SerialStock "Item - Serial No. Stock Status";
    SerialHistory "Item Serial No. History";
}

impl Report {
    pub fn bank_list(self) -> bool {
        matches!(self, Report::BankAll | Report::BankUncleared | Report::BankCleared)
    }
    pub fn bank(self) -> bool {
        self.bank_list() || self == Report::BankStatement
    }
    pub fn numbering(self) -> bool {
        use Report::*;
        matches!(self, BlankNos | DuplicateNos | MissingNos | UnsequencedNos | CancelledNos)
    }
    pub fn profit(self) -> bool {
        use Report::*;
        matches!(self, ProfitBills | ProfitParties | ProfitParty | ProfitItems | ProfitSold | ProfitItemBills)
    }
    pub fn batch(self) -> bool {
        matches!(self, Report::BatchStock | Report::BatchExpiring)
    }
    pub fn serial(self) -> bool {
        matches!(self, Report::SerialStock | Report::SerialHistory)
    }
    pub fn ageing(self) -> bool {
        matches!(self, Report::AgeingReceivable | Report::AgeingPayable)
    }
    pub fn needs_account(self) -> bool {
        self.bank() || matches!(self, Report::Ledger | Report::CashBook | Report::AccMonthly | Report::SalesPartyItems | Report::PurcPartyItems | Report::ProfitParty)
    }
    pub fn needs_item(self) -> bool {
        matches!(self, Report::StockLedger | Report::ItemMonthly | Report::SalesItemParties | Report::PurcItemParties | Report::ProfitItemBills)
    }
    pub fn fifo(self) -> bool {
        use Report::*;
        matches!(self, FifoReceivable | FifoReceivableSummary | FifoPayable | FifoPayableSummary | FifoAgeReceivable | FifoAgeReceivableGroups | FifoAgePayable | FifoAgePayableGroups)
    }
    pub fn point(self) -> bool {
        use Report::*;
        self.fifo() || matches!(
            self,
            BalanceSheet | BalanceSheetV | TrialBalance | TrialGrouped | Receivable | Payable | AmountReceivable | AmountPayable | StockStatus | StockGrouped
                | StockHsn | StockTax | Reorder | NegativeStock | PendingOrders | Ratios | OpeningTrial | OpeningStock | MasterStats
        )
    }
    pub fn uses_stock(self) -> bool {
        use Report::*;
        matches!(self, BalanceSheet | BalanceSheetV | ProfitLoss | ProfitLossV | TrialBalance | TrialGrouped | Ratios)
    }
}

impl Table {
    pub fn new(title: &str, columns: &[(&'static str, bool)]) -> Table {
        Table { title: title.into(), columns: columns.to_vec(), ..Default::default() }
    }
    pub fn add(&mut self, link: Link, cells: Vec<String>) {
        self.rows.push(Row { cells, link, ..Default::default() });
    }
    pub(crate) fn total(&mut self, cells: Vec<String>) {
        self.rows.push(Row { cells, bold: true, ..Default::default() });
    }
    pub fn csv(&self) -> String {
        let cell = |s: &str| {
            let risky = s.starts_with(['=', '@', '+', '\t', '\r']) || (s.starts_with('-') && s.replace(',', "").parse::<f64>().is_err());
            format!("\"{}{}\"", if risky { "'" } else { "" }, s.replace('"', "\"\""))
        };
        let line = |v: Vec<String>| v.join(",") + "\r\n";
        let mut out = String::from("\u{feff}");
        out += &line(self.columns.iter().map(|c| cell(c.0)).collect());
        for r in &self.rows {
            out += &line(
                r.cells
                    .iter()
                    .zip(&self.columns)
                    .map(|(s, c)| if c.1 { cell(&s.replace(',', "")) } else { cell(s) })
                    .collect(),
            );
        }
        out
    }
}

fn rows<T: FromSql>(db: &Db, sql: &str, p: impl rusqlite::Params, n: usize) -> Res<Vec<Vec<T>>> {
    let mut s = db.conn.prepare(sql).map_err(e2s)?;
    let r = s.query_map(p, |r| (0..n).map(|i| r.get(i)).collect()).map_err(e2s)?;
    r.collect::<Result<_, _>>().map_err(e2s)
}

type Val = rusqlite::types::Value;
fn txt(v: &Val) -> String {
    match v {
        Val::Text(s) => s.clone(),
        Val::Integer(i) => i.to_string(),
        _ => String::new(),
    }
}
fn num(v: &Val) -> i64 {
    if let Val::Integer(i) = v { *i } else { 0 }
}
fn day(v: &Val) -> String {
    money::show_date(money::from_iso(&txt(v)))
}
fn vt(v: &Val) -> String {
    VType::from_code(&txt(v)).map_or(txt(v), |t| t.title().into())
}

#[derive(Clone, Debug)]
pub struct StockRow {
    pub id: i64,
    pub name: String,
    pub unit: String,
    pub physical: i64,
    pub book: i64,
    pub rate: i64,
    pub value: i64,
    pub reorder: i64,
    pub physical_fine: i128,
    pub book_fine: i128,
    pub cost_fine: i128,
    pub cost_value: i64,
}

pub fn stock(db: &Db, upto: NaiveDate) -> Res<Vec<StockRow>> {
    let r = rows::<Val>(
        db,
        "SELECT i.id,i.name,u.name,i.opening_qty,i.opening_value,i.reorder,
           coalesce(sum(s.physical),0),coalesce(sum(s.book),0),
           coalesce(sum(s.physical_x),0),coalesce(sum(s.book_x),0)
         FROM item i JOIN unit u ON u.id=i.unit_id
         LEFT JOIN (SELECT s.* FROM stock s JOIN voucher v ON v.id=s.voucher_id WHERE v.date<=?1) s ON s.item_id=i.id
         GROUP BY i.id ORDER BY i.name",
        [money::iso(upto)],
        10,
    )?;
    r.iter()
        .map(|c| {
            let n = |i: usize| num(&c[i]);
            let physical_fine = money::fine(n(3) + n(6), n(8));
            let book_fine = money::fine(n(3) + n(7), n(9));
            let average = valuation::on(&db.conn, n(0), upto, 0)?.average;
            let value = if book_fine > 0 { average.cost(book_fine) } else { 0 };
            let rate = average.cost(money::fine(1000, 0));
            Ok(StockRow { id: n(0), name: txt(&c[1]), unit: txt(&c[2]), physical: money::whole(physical_fine), book: money::whole(book_fine), rate, value, reorder: n(5), physical_fine, book_fine, cost_fine: average.qty, cost_value: average.value })
        })
        .collect()
}

pub fn stock_value(db: &Db, upto: NaiveDate) -> Res<i64> {
    Ok(stock(db, upto)?.iter().map(|s| s.value).sum())
}

#[derive(Clone, Debug)]
struct Bal {
    id: i64,
    name: String,
    top: String,
    nature: String,
    gross: bool,
    amount: i64,
}

fn balances(db: &Db, from: Option<NaiveDate>, to: NaiveDate) -> Res<Vec<Bal>> {
    let start = from.map_or("0000-00-00".into(), money::iso);
    let r = rows::<Val>(
        db,
        "WITH RECURSIVE t(id,top) AS (SELECT id,name FROM acc_group WHERE parent_id IS NULL
           UNION ALL SELECT g.id,t.top FROM acc_group g JOIN t ON g.parent_id=t.id)
         SELECT a.id,a.name,t.top,g.nature,g.gross,
           (CASE WHEN ?1='0000-00-00' THEN a.opening ELSE 0 END)
           + coalesce((SELECT sum(e.amount) FROM entry e JOIN voucher v ON v.id=e.voucher_id WHERE e.account_id=a.id AND v.date BETWEEN ?1 AND ?2),0)
         FROM account a JOIN acc_group g ON g.id=a.group_id JOIN t ON t.id=g.id ORDER BY t.top,a.name",
        params![start, money::iso(to)],
        6,
    )?;
    Ok(r.iter()
        .map(|c| Bal { id: num(&c[0]), name: txt(&c[1]), top: txt(&c[2]), nature: txt(&c[3]), gross: num(&c[4]) == 1, amount: num(&c[5]) })
        .collect())
}

#[derive(Clone, Debug, Default)]
pub struct Results {
    pub opening_stock: i64,
    pub closing_stock: i64,
    pub gross: i64,
    pub net: i64,
    lines: Vec<(bool, bool, i64, String, i64)>,
}

fn is_expense_income(b: &Bal) -> bool {
    b.nature == "E" || b.nature == "I"
}

pub fn results(db: &Db, from: NaiveDate, to: NaiveDate) -> Res<Results> {
    results_with(db, from, to, true)
}

pub fn results_with(db: &Db, from: NaiveDate, to: NaiveDate, stock: bool) -> Res<Results> {
    let first = from <= db.company()?.books_from;
    let mut r = Results { closing_stock: if stock { stock_value(db, to)? } else { 0 }, ..Default::default() };
    r.opening_stock = if !stock { 0 } else if first { opening_stock(db)? } else { stock_value(db, from.pred_opt().unwrap_or(from))? };
    let mut gross = r.closing_stock - r.opening_stock;
    let mut other = 0;
    for b in balances(db, if first { None } else { Some(from) }, to)? {
        if is_expense_income(&b) && b.amount != 0 {
            if b.gross { gross -= b.amount } else { other -= b.amount }
            r.lines.push((b.gross, b.nature == "I", b.id, b.name, b.amount));
        }
    }
    r.gross = gross;
    r.net = gross + other;
    Ok(r)
}

fn opening_stock(db: &Db) -> Res<i64> {
    db.conn.query_row("SELECT coalesce(sum(opening_value),0) FROM item", [], |r| r.get(0)).map_err(e2s)
}

type SheetGroup = (bool, String, Vec<(i64, String, i64)>);

pub struct Position {
    pub trial: Vec<(i64, String, i64)>,
    pub assets: i64,
    pub liabilities: i64,
    pub difference: i64,
    pub prior: i64,
    pub current: i64,
    pub stock: i64,
    sheet: Vec<SheetGroup>,
}

pub fn position(db: &Db, to: NaiveDate) -> Res<Position> {
    position_with(db, to, true)
}

pub fn position_with(db: &Db, to: NaiveDate, stock: bool) -> Res<Position> {
    let books = db.company()?.books_from;
    let fy = money::fy_start(to).max(books);
    let cur = results_with(db, fy, to, stock)?;
    let prior = if fy > books { results_with(db, books, fy.pred_opt().unwrap_or(fy), stock)?.net } else { 0 };
    let openings: i64 = db.conn.query_row("SELECT coalesce(sum(opening),0) FROM account", [], |r| r.get(0)).map_err(e2s)?;
    let difference = -(openings + if stock { opening_stock(db)? } else { 0 });
    let mut trial = vec![];
    let mut sheet: Vec<SheetGroup> = vec![];
    for b in balances(db, None, to)? {
        if is_expense_income(&b) || b.amount == 0 {
            continue;
        }
        trial.push((b.id, b.name.clone(), b.amount));
        let asset = b.nature == "A";
        let v = if asset { b.amount } else { -b.amount };
        match sheet.iter_mut().find(|s| s.1 == b.top) {
            Some(s) => s.2.push((b.id, b.name, v)),
            None => sheet.push((asset, b.top, vec![(b.id, b.name, v)])),
        }
    }
    trial.extend(cur.lines.iter().map(|l| (l.2, l.3.clone(), l.4)));
    for (n, v) in [("Opening Stock", cur.opening_stock), ("Profit & Loss A/c (earlier years)", -prior), ("Difference in Opening Balances", difference)] {
        if v != 0 {
            trial.push((0, n.into(), v));
        }
    }
    let side = |a: bool| -> i64 { sheet.iter().filter(|s| s.0 == a).flat_map(|s| &s.2).map(|x| x.2).sum() };
    let mut assets = side(true) + cur.closing_stock;
    let mut liabilities = side(false) + prior + cur.net;
    if difference > 0 { assets += difference } else { liabilities -= difference }
    Ok(Position { trial, assets, liabilities, difference, prior, current: cur.net, stock: cur.closing_stock, sheet })
}

struct Half(String, String, Link, bool);

fn two_sided(t: &mut Table, left: Vec<Half>, right: Vec<Half>) {
    let n = left.len().max(right.len());
    let (mut l, mut r) = (left.into_iter(), right.into_iter());
    for _ in 0..n {
        let blank = || Half(String::new(), String::new(), Link::None, false);
        let (a, b) = (l.next().unwrap_or_else(blank), r.next().unwrap_or_else(blank));
        t.rows.push(Row { cells: vec![a.0, a.1, b.0, b.1], link: a.2, link2: b.2, bold: a.3 || b.3, ..Default::default() });
    }
}

fn balance_sheet(db: &Db, f: &Filter) -> Res<Table> {
    let p = position_with(db, f.to, f.stock)?;
    let mut t = Table::new("Balance Sheet", &[("Liabilities", false), ("Amount (Rs.)", true), ("Assets", false), ("Amount (Rs.)", true)]);
    let mut sides = [vec![], vec![]];
    for (asset, top, accs) in &p.sheet {
        let s = &mut sides[*asset as usize];
        s.push(Half(top.clone(), money::money(accs.iter().map(|a| a.2).sum()), Link::None, true));
        s.extend(accs.iter().map(|a| Half(format!("    {}", a.1), money::money(a.2), Link::Ledger(a.0), false)));
    }
    let [mut left, mut right] = sides;
    let put = |s: &mut Vec<Half>, n: &str, v: i64| {
        if v != 0 {
            s.push(Half(n.into(), money::money(v), Link::None, true));
        }
    };
    put(&mut left, "Profit & Loss A/c (earlier years)", p.prior);
    put(&mut left, "Profit & Loss A/c (this year)", p.current);
    put(&mut right, "Closing Stock", p.stock);
    put(if p.difference > 0 { &mut right } else { &mut left }, "Difference in Opening Balances", p.difference.abs());
    two_sided(&mut t, left, right);
    t.total(vec!["Total".into(), money::money(p.liabilities), "Total".into(), money::money(p.assets)]);
    Ok(t)
}

fn profit_loss(db: &Db, f: &Filter) -> Res<Table> {
    let r = results_with(db, f.from, f.to, f.stock)?;
    let mut t = Table::new("Profit & Loss A/c", &[("Expenses", false), ("Amount (Rs.)", true), ("Income", false), ("Amount (Rs.)", true)]);
    let pick = |gross: bool, income: bool| {
        r.lines.iter().filter(move |l| l.0 == gross && l.1 == income).map(move |l| {
            Half(l.3.clone(), money::money(if income { -l.4 } else { l.4 }), Link::Ledger(l.2), false)
        })
    };
    let sum = |gross: bool, income: bool| -> i64 {
        r.lines.iter().filter(|l| l.0 == gross && l.1 == income).map(|l| if income { -l.4 } else { l.4 }).sum()
    };
    let bold = |n: &str, v: i64| Half(n.into(), money::money(v), Link::None, true);
    let mut left = vec![bold("Opening Stock", r.opening_stock)];
    left.extend(pick(true, false));
    let mut right: Vec<Half> = pick(true, true).collect();
    right.push(bold("Closing Stock", r.closing_stock));
    if r.gross >= 0 { left.push(bold("Gross Profit c/d", r.gross)) } else { right.push(bold("Gross Loss c/d", -r.gross)) }
    two_sided(&mut t, left, right);
    let tot = (r.opening_stock + sum(true, false) + r.gross.max(0)).to_owned();
    t.total(vec!["Total".into(), money::money(tot), "Total".into(), money::money(sum(true, true) + r.closing_stock + (-r.gross).max(0))]);
    let (mut left, mut right) = (vec![], vec![]);
    if r.gross >= 0 { right.push(bold("Gross Profit b/d", r.gross)) } else { left.push(bold("Gross Loss b/d", -r.gross)) }
    left.extend(pick(false, false));
    right.extend(pick(false, true));
    if r.net >= 0 { left.push(bold("Net Profit", r.net)) } else { right.push(bold("Net Loss", -r.net)) }
    two_sided(&mut t, left, right);
    t.total(vec![
        "Total".into(), money::money((-r.gross).max(0) + sum(false, false) + r.net.max(0)),
        "Total".into(), money::money(r.gross.max(0) + sum(false, true) + (-r.net).max(0)),
    ]);
    Ok(t)
}

fn trial_balance(db: &Db, f: &Filter) -> Res<Table> {
    let p = position_with(db, f.to, f.stock)?;
    let mut t = Table::new("Trial Balance", &[("Account", false), ("Debit (Rs.)", true), ("Credit (Rs.)", true)]);
    let (mut d, mut c) = (0, 0);
    for (id, name, v) in p.trial {
        d += v.max(0);
        c += (-v).max(0);
        t.add(if id > 0 { Link::Ledger(id) } else { Link::None }, vec![name, money::money_blank(v.max(0)), money::money_blank((-v).max(0))]);
    }
    t.total(vec!["Total".into(), money::money(d), money::money(c)]);
    Ok(t)
}

fn day_book(db: &Db, f: &Filter) -> Res<Table> {
    let mut t = Table::new("Day Book", &[("Date", false), ("Type", false), ("Vch No.", false), ("Particulars", false), ("Debit (Rs.)", true), ("Credit (Rs.)", true)]);
    let r = rows::<Val>(
        db,
        "SELECT v.id,v.date,v.vtype,v.number,a.name,e.amount FROM entry e JOIN voucher v ON v.id=e.voucher_id JOIN account a ON a.id=e.account_id
         WHERE v.date BETWEEN ?1 AND ?2 ORDER BY v.date,v.id,e.line",
        params![money::iso(f.from), money::iso(f.to)],
        6,
    )?;
    let (mut last, mut d, mut c) = (0, 0, 0);
    for x in &r {
        let (id, v) = (num(&x[0]), num(&x[5]));
        let head = if id == last { vec![String::new(); 3] } else { vec![day(&x[1]), vt(&x[2]), txt(&x[3])] };
        last = id;
        d += v.max(0);
        c += (-v).max(0);
        let mut cells = head;
        cells.extend([txt(&x[4]), money::money_blank(v.max(0)), money::money_blank((-v).max(0))]);
        t.add(Link::Voucher(id), cells);
    }
    t.total(vec!["".into(), "".into(), "".into(), "Total".into(), money::money(d), money::money(c)]);
    Ok(t)
}

fn yearly(db: &Db, account: i64) -> Res<bool> {
    db.conn.query_row("SELECT g.nature IN('I','E') FROM account a JOIN acc_group g ON g.id=a.group_id WHERE a.id=?", [account], |r| r.get(0)).map_err(e2s)
}

fn year_start(db: &Db, date: NaiveDate) -> Res<String> {
    let fy = money::fy_start(date);
    Ok(if fy <= db.company()?.books_from { "0000-00-00".into() } else { money::iso(fy) })
}

fn opening_balance(db: &Db, account: i64, from: NaiveDate) -> Res<i64> {
    let start = if yearly(db, account)? { year_start(db, from)? } else { "0000-00-00".into() };
    db.conn
        .query_row(
            "SELECT (CASE WHEN ?3='0000-00-00' THEN opening ELSE 0 END)
               +coalesce((SELECT sum(e.amount) FROM entry e JOIN voucher v ON v.id=e.voucher_id WHERE e.account_id=?1 AND v.date<?2 AND v.date>=?3),0) FROM account WHERE id=?1",
            params![account, money::iso(from), start],
            |r| r.get(0),
        )
        .map_err(e2s)
}

fn ledger(db: &Db, f: &Filter) -> Res<Table> {
    let name: String = db.conn.query_row("SELECT name FROM account WHERE id=?", [f.account], |r| r.get(0)).map_err(|_| "Select an account".to_string())?;
    let mut t = Table::new(
        &format!("Account Ledger: {name}"),
        &[("Date", false), ("Type", false), ("Vch No.", false), ("Particulars", false), ("Debit (Rs.)", true), ("Credit (Rs.)", true), ("Balance (Rs.)", true)],
    );
    let mut bal = opening_balance(db, f.account, f.from)?;
    let (resets, mut year) = (yearly(db, f.account)?, money::fy_start(f.from));
    let blank = String::new;
    t.total(vec![blank(), blank(), blank(), "Opening Balance".into(), blank(), blank(), money::drcr(bal)]);
    let r = rows::<Val>(
        db,
        "SELECT v.id,v.date,v.vtype,v.number,e.amount,
           coalesce((SELECT a.name FROM entry o JOIN account a ON a.id=o.account_id WHERE o.voucher_id=v.id AND o.account_id<>e.account_id
             AND (o.amount>0)<>(e.amount>0) ORDER BY abs(o.amount) DESC LIMIT 1),''), CASE WHEN e.note<>'' THEN e.note ELSE v.narration END
         FROM entry e JOIN voucher v ON v.id=e.voucher_id WHERE e.account_id=?1 AND v.date BETWEEN ?2 AND ?3 ORDER BY v.date,v.id,e.line",
        params![f.account, money::iso(f.from), money::iso(f.to)],
        7,
    )?;
    let (mut d, mut c) = (0, 0);
    for x in &r {
        let v = num(&x[4]);
        let fy = money::fy_start(money::from_iso(&txt(&x[1])));
        if resets && fy > year {
            (bal, year) = (0, fy);
        }
        bal += v;
        d += v.max(0);
        c += (-v).max(0);
        let note = txt(&x[6]);
        let who = if note.is_empty() { txt(&x[5]) } else { format!("{} ({note})", txt(&x[5])) };
        t.add(Link::Voucher(num(&x[0])), vec![day(&x[1]), vt(&x[2]), txt(&x[3]), who, money::money_blank(v.max(0)), money::money_blank((-v).max(0)), money::drcr(bal)]);
    }
    if resets && money::fy_start(f.to) > year {
        bal = 0;
    }
    t.total(vec![blank(), blank(), blank(), "Closing Balance".into(), money::money(d), money::money(c), money::drcr(bal)]);
    Ok(t)
}

fn cash_book(db: &Db, f: &Filter) -> Res<Table> {
    let (name, group): (String, i64) = db.conn.query_row("SELECT name,group_id FROM account WHERE id=?", [f.account], |r| Ok((r.get(0)?, r.get(1)?))).map_err(|_| "Select an account".to_string())?;
    if !db.cash_bank_groups()?.contains(&group) {
        return Err("Select a cash or bank account".into());
    }
    let mut t = ledger(db, f)?;
    t.title = Report::CashBook.title().into();
    t.period = format!("Account : {name}");
    Ok(t)
}

fn bank_name(db: &Db, f: &Filter) -> Res<String> {
    if !db.is_bank(f.account)? {
        return Err("Select a bank account".into());
    }
    db.conn.query_row("SELECT name FROM account WHERE id=?", [f.account], |r| r.get(0)).map_err(e2s)
}

pub(crate) fn short_type(v: Option<VType>) -> &'static str {
    use VType::*;
    match v {
        None => "OpBl",
        Some(Receipt) => "Rcpt",
        Some(Payment) => "Pymt",
        Some(Journal) => "Jrnl",
        Some(Contra) => "Cntr",
        Some(Sales) => "Sale",
        Some(Purchase) => "Purc",
        Some(SalesReturn) => "SlRt",
        Some(PurchaseReturn) => "PrRt",
        Some(DebitNote) => "DrNt",
        Some(CreditNote) => "CrNt",
        Some(v) => v.title(),
    }
}

fn bank_list(db: &Db, f: &Filter, report: Report) -> Res<Table> {
    let name = bank_name(db, f)?;
    let o = f.bank;
    let mut columns = vec![("Date", false), ("Type", false), ("Vch/Bill No.", false), ("Account", false), ("Deposits (Rs.)", true), ("Withdrawals (Rs.)", true), ("Clr. Date", false), ("Bank Amt. (Rs.)", true)];
    if o.narration {
        columns.push(("Short Narration", false));
    }
    let mut t = Table::new(report.title(), &columns);
    let names: BTreeMap<i64, String> = db.accounts()?.into_iter().map(|a| {
        let other = match o.by { bank::By::Name => String::new(), bank::By::Alias => a.alias, bank::By::Print => a.print_name };
        (a.id, if other.trim().is_empty() { a.name } else { other })
    }).collect();
    let status = o.status.unwrap_or(f.to);
    let within = |d: NaiveDate| d >= f.from && d <= f.to;
    let shown = |i: &bank::Item| match o.behind {
        Some((side, before)) => i.amount.signum() == side && i.open(f.to) && i.behind(f.from, f.to, before),
        None => match report {
            Report::BankCleared => i.cleared.is_some_and(within),
            Report::BankUncleared => within(i.date) && i.open(status),
            _ => within(i.date),
        },
    };
    let (mut deposits, mut withdrawals, mut whole) = (0, 0, 0);
    let mut seen = BTreeSet::new();
    for i in bank::book(db, f.account)?.into_iter().filter(shown) {
        let first = match i.key {
            bank::Key::Part(entry, _) => seen.insert(entry),
            _ => true,
        };
        let head = |s: String| if first { s } else { String::new() };
        deposits += i.amount.max(0);
        withdrawals += (-i.amount).max(0);
        if first {
            whole += i.whole.abs();
        }
        let mut cells = vec![
            head(money::show_date(i.date)), head(short_type(i.vtype).into()), head(i.number.clone()), names.get(&i.other).cloned().unwrap_or_default(),
            money::money_blank(i.amount.max(0)), money::money_blank((-i.amount).max(0)), i.cleared.map(money::show_date).unwrap_or_default(), head(money::money_blank(i.whole.abs())),
        ];
        if o.narration {
            cells.push(i.note.clone());
        }
        let link = if i.vtype.is_some() { Link::Voucher(i.voucher) } else { Link::Master(Master::Account, i.account) };
        t.rows.push(Row { cells, link, key: i.key, ..Default::default() });
    }
    let mut total = vec![String::new(); columns.len()];
    (total[3], total[4], total[5], total[7]) = ("Total".into(), money::money(deposits), money::money(withdrawals), money::money(whole));
    t.total(total);
    t.period = format!("Bank : {name}");
    if let Some((side, before)) = o.behind {
        let kind = if side > 0 { "deposited" } else { "issued" };
        let when = if before { format!("before {}", money::show_date(f.from)) } else { "in this period".into() };
        t.period += &format!("      Only cheques {kind} {when}");
    }
    if report == Report::BankUncleared {
        t.period += &format!("      Entries Status as on : {}", money::show_date(status));
    }
    Ok(t)
}

fn bank_statement(db: &Db, f: &Filter) -> Res<Table> {
    let name = bank_name(db, f)?;
    let mut t = Table::new(Report::BankStatement.title(), &[("Details", false), ("Amount (Rs.)", true)]);
    let ledger: i64 = db
        .conn
        .query_row(
            "SELECT (SELECT opening FROM account WHERE id=?1)+coalesce((SELECT sum(e.amount) FROM entry e JOIN voucher v ON v.id=e.voucher_id WHERE e.account_id=?1 AND v.date<=?2),0)",
            params![f.account, money::iso(f.to)],
            |r| r.get(0),
        )
        .map_err(e2s)?;
    let open: Vec<bank::Item> = bank::book(db, f.account)?.into_iter().filter(|i| i.open(f.to)).collect();
    let (from, to) = (money::show_date(f.from), money::show_date(f.to));
    let mut actual = ledger;
    t.add(Link::None, vec![format!("Bank Balance as per ledger as on {to}"), money::drcr(ledger)]);
    t.add(Link::None, vec![String::new(); 2]);
    for (head, side, kind) in [("Less :", 1, "deposited"), ("Add :", -1, "issued")] {
        t.add(Link::None, vec![head.into(), String::new()]);
        for before in [true, false] {
            let sum: i64 = open.iter().filter(|i| i.amount.signum() == side && i.behind(f.from, f.to, before)).map(|i| i.amount).sum();
            actual -= sum;
            let when = if before { format!("before {from}") } else { format!("from {from} to {to}") };
            t.add(Link::Cheques(side, before), vec![format!("   Cheques {kind} {when} but not cleared"), money::money(sum.abs())]);
        }
    }
    t.add(Link::None, vec![String::new(); 2]);
    t.total(vec![format!("Actual Bank Balance as on {to}"), money::drcr(actual)]);
    t.period = format!("Bank : {name}");
    Ok(t)
}

fn open_bills(db: &Db, recv: bool, upto: NaiveDate) -> Res<Vec<Vec<Val>>> {
    let vt = if recv { VType::Sales } else { VType::Purchase };
    let sign = if recv { 1 } else { -1 };
    let (debtors, creditors) = (db.group_tree("Sundry Debtors")?, db.group_tree("Sundry Creditors")?);
    let (group, others) = if recv { (&debtors, &creditors) } else { (&creditors, &debtors) };
    rows::<Val>(
        db,
        &format!("SELECT * FROM (SELECT v.id,a.id AS aid,a.name AS an,v.number,v.date AS d,CASE WHEN v.due_date='' THEN v.date ELSE v.due_date END,v.total,v.total-{SETTLED} AS pend
         FROM voucher v JOIN account a ON a.id=v.party_id WHERE v.vtype=?1 AND v.date<=?2
           AND a.group_id NOT IN (SELECT value FROM json_each(?4))
         UNION ALL SELECT coalesce(r.voucher_id,0),a.id,a.name,r.number,r.date,CASE WHEN r.due_date='' THEN r.date ELSE r.due_date END,r.amount*r.side*?5,
           (r.amount-coalesce((SELECT sum(x.amount) FROM ref_adj x JOIN voucher p ON p.id=x.voucher_id WHERE x.ref_id=r.id AND x.voucher_id<>?3 AND p.date<=?2),0))*r.side*?5
         FROM bill_ref r JOIN account a ON a.id=r.party_id WHERE r.date<=?2 AND (a.group_id IN (SELECT value FROM json_each(?6))
           OR (r.side=?5 AND a.group_id NOT IN (SELECT value FROM json_each(?7))))) WHERE pend<>0 ORDER BY an COLLATE NOCASE,d"),
        params![vt.code(), money::iso(upto), 0, format!("{:?}", db.cash_bank_groups()?), sign, format!("{group:?}"), format!("{others:?}")],
        8,
    )
}

fn bills(db: &Db, f: &Filter, vt: VType) -> Res<Table> {
    let recv = vt == VType::Sales;
    let mut t = Table::new(
        if recv { "Bills Receivable" } else { "Bills Payable" },
        &[("Party", false), ("Bill No.", false), ("Date", false), ("Due Date", false), ("Bill Amount", true), ("Pending", true), ("Days Overdue", true), ("On Account", true)],
    );
    let sign = if recv { 1 } else { -1 };
    let group = db.group_tree(if recv { "Sundry Debtors" } else { "Sundry Creditors" })?;
    let r = open_bills(db, recv, f.to)?;
    let mut sum = 0;
    let mut advance = 0;
    let mut by: BTreeMap<i64, i64> = BTreeMap::new();
    let mut age = [0i64; 5];
    for x in &r {
        let due = money::from_iso(&txt(&x[5]));
        let p = num(&x[7]);
        let late = if p > 0 { (f.to - due).num_days().max(0) } else { 0 };
        sum += p;
        *by.entry(num(&x[1])).or_default() += p;
        let link = if num(&x[0]) > 0 { Link::Voucher(num(&x[0])) } else { Link::Master(Master::Account, num(&x[1])) };
        let number = if p < 0 { format!("{} (advance)", txt(&x[3])) } else { txt(&x[3]) };
        if p < 0 {
            advance += p;
        } else {
            age[if late == 0 { 0 } else { 1 + slab(late, 4) }] += p;
        }
        t.add(link, vec![txt(&x[2]), number, day(&x[4]), money::show_date(due), money::money(num(&x[6])), money::money(p), if late > 0 { late.to_string() } else { "".into() }, "".into()]);
    }
    let bal: BTreeMap<i64, i64> = balances(db, None, f.to)?.into_iter().map(|b| (b.id, b.amount * sign)).collect();
    let mut on_account = 0;
    for a in db.accounts()? {
        let billed = by.get(&a.id).copied();
        if billed.is_none() && !group.contains(&a.group_id) {
            continue;
        }
        let rest = bal.get(&a.id).copied().unwrap_or(0) - billed.unwrap_or(0);
        if rest != 0 {
            on_account += rest;
            t.add(Link::Ledger(a.id), vec![a.name, "On account / opening".into(), "".into(), "".into(), "".into(), "".into(), "".into(), money::money(rest)]);
        }
    }
    let foot = |n: &str, v: i64| vec![n.to_string(), "".into(), "".into(), "".into(), "".into(), money::money(v), "".into(), "".into()];
    let mut total = foot("Total", sum + on_account);
    total[7] = money::money(on_account);
    t.total(total);
    for (n, v) in ["Not yet due", "Overdue 1-30 days", "Overdue 31-60 days", "Overdue 61-90 days", "Overdue over 90 days"].iter().zip(age) {
        if v != 0 {
            t.total(foot(n, v));
        }
    }
    if advance != 0 {
        t.total(foot("Advances", advance));
    }
    if on_account != 0 {
        t.total(foot("On account / opening", on_account));
    }
    Ok(t)
}

pub(crate) fn slab(late: i64, slabs: usize) -> usize {
    (((late.max(1) - 1) / 30) as usize).min(slabs - 1)
}

const SLABS: [&str; 6] = ["( 0 - 30 ) Days", "( 31 - 60 ) Days", "( 61 - 90 ) Days", "( 91 - 120 ) Days", "( 121 - 150 ) Days", "(>=151) Days"];

pub fn oldest_bill(db: &Db, recv: bool) -> Res<Option<NaiveDate>> {
    let vt = if recv { VType::Sales } else { VType::Purchase };
    let r = rows::<Val>(db, "SELECT min(d) FROM (SELECT date AS d FROM voucher WHERE vtype=?1 AND cancelled=0 UNION ALL SELECT date FROM bill_ref)", params![vt.code()], 1)?;
    Ok(r.first().map(|x| txt(&x[0])).filter(|d| !d.is_empty()).map(|d| money::from_iso(&d)))
}

fn ageing(db: &Db, f: &Filter, report: Report) -> Res<Table> {
    let (o, recv) = (&f.analysis.ageing, report == Report::AgeingReceivable);
    let status = o.status.unwrap_or(f.to);
    let days = |x: &[Val]| (status - money::from_iso(&txt(&x[if o.by_bill { 4 } else { 5 }]))).num_days().max(0);
    let pending: Vec<Vec<Val>> = open_bills(db, recv, status)?.into_iter().filter(|x| num(&x[7]) > 0 && (f.from..=f.to).contains(&money::from_iso(&txt(&x[4])))).collect();
    let basis = format!("Bills Status as on : {}      Days counted from {}", money::show_date(status), if o.by_bill { "Bill Date" } else { "Due Date" });
    let names = crate::profit::names(db, "account", o.name)?;
    if o.detail {
        let mut t = Table::new(
            &format!("Pending Bills: {}", names.get(&f.account).cloned().unwrap_or_default()),
            &[("Bill No.", false), ("Date", false), ("Due Date", false), ("Pending", true), ("Days", true)],
        );
        let mut sum = 0;
        for x in pending.iter().filter(|x| num(&x[1]) == f.account) {
            sum += num(&x[7]);
            let link = if num(&x[0]) > 0 { Link::Voucher(num(&x[0])) } else { Link::Master(Master::Account, f.account) };
            t.add(link, vec![txt(&x[3]), day(&x[4]), day(&x[5]), money::money(num(&x[7])), days(x).to_string()]);
        }
        t.total(vec!["Total".into(), String::new(), String::new(), money::money(sum), String::new()]);
        t.period = basis;
        return Ok(t);
    }
    let mut by: BTreeMap<i64, [i64; 6]> = BTreeMap::new();
    for x in &pending {
        by.entry(num(&x[1])).or_default()[slab(days(x), SLABS.len())] += num(&x[7]);
    }
    let group = o.group.map(|g| crate::profit::members(db, crate::profit::PARTIES, g)).transpose()?;
    by.retain(|id, _| (f.account == 0 || *id == f.account) && group.as_ref().is_none_or(|g| g.contains(id)));
    let mut columns = vec![("Account", false)];
    if o.mobile {
        columns.push(("Mobile No.", false));
    }
    columns.extend(SLABS.map(|n| (n, true)));
    columns.push(("Total Amt.", true));
    let mut t = Table::new(report.title(), &columns);
    let mobiles: BTreeMap<i64, String> = db.accounts()?.into_iter().map(|a| (a.id, a.mobile)).collect();
    let mut parties: Vec<(String, i64, [i64; 6])> = by.into_iter().map(|(id, v)| (names.get(&id).cloned().unwrap_or_default(), id, v)).collect();
    parties.sort_by_key(|p| p.0.to_lowercase());
    let mut totals = [0i64; 6];
    let line = |name: String, mobile: String, v: &[i64; 6]| {
        let mut cells = vec![name];
        if o.mobile {
            cells.push(mobile);
        }
        cells.extend(v.map(money::money_blank));
        cells.push(money::money(v.iter().sum()));
        cells
    };
    for (name, id, v) in parties {
        totals.iter_mut().zip(v).for_each(|(a, b)| *a += b);
        t.add(Link::Bills(id), line(name, mobiles.get(&id).cloned().unwrap_or_default(), &v));
    }
    t.total(line("Total".into(), String::new(), &totals));
    t.period = basis;
    Ok(t)
}

fn compound(fine: i128, main: &str, alt: &str, num: i64, den: i64) -> String {
    let big_alt = num >= den;
    let (small, big) = if big_alt { (main, alt) } else { (alt, main) };
    let (p, q) = if big_alt { (num as i128, den as i128) } else { (den as i128, num as i128) };
    let total = if big_alt { money::whole(fine) } else { money::ratio(fine, den as i128, num as i128 * money::FINE as i128) as i64 };
    let left = total.unsigned_abs() as i128;
    let count = left * q / (p * 1000);
    let rest = (left - money::ratio(count * 1000, p, q)) as i64;
    let mut parts = vec![];
    if count > 0 {
        parts.push(format!("{count} {big}"));
    }
    if rest != 0 || count == 0 {
        parts.push(format!("{} {small}", money::qty(rest)));
    }
    let text = parts.join(" + ");
    match total < 0 {
        true if parts.len() > 1 => format!("-({text})"),
        true => format!("-{text}"),
        false => text,
    }
}

fn stock_status(db: &Db, f: &Filter, low: bool) -> Res<Table> {
    let show = if low { Show::Main } else { f.show };
    let mut columns = vec![("Item", false), ("Unit", false), ("Physical Qty", true), ("Book Qty", true), ("Reorder Level", true), ("Avg. Cost (Rs.)", true), ("Value (Rs.)", true)];
    match show {
        Show::Both => {
            columns.splice(6..6, [("Alt. Unit", false), ("Alt. Physical", true), ("Alt. Book", true), ("Alt. Cost (Rs.)", true)]);
        }
        Show::Compound => {
            columns.remove(1);
        }
        _ => {}
    }
    let mut t = Table::new(if low { "Items Below Reorder Level" } else { "Stock Status" }, &columns);
    let items = db.items()?;
    let units: BTreeMap<i64, String> = db.simple(crate::db::Simple::Unit)?.into_iter().collect();
    let mut sum = 0;
    for s in stock(db, f.to)? {
        if low && s.physical >= s.reorder {
            continue;
        }
        sum += s.value;
        let alt = items.iter().find(|i| i.id == s.id).and_then(|i| i.alt.as_ref()).map(|a| (units.get(&a.unit_id).cloned().unwrap_or_default(), a.ratio()));
        let other = alt.as_ref().map(|(unit, (num, den))| {
            let to = |fine: i128| money::qty(money::ratio(fine, *den as i128, *num as i128 * money::FINE as i128) as i64);
            let rate = if s.cost_fine > 0 { money::ratio(s.cost_value.max(0) as i128 * *num as i128, money::fine(1000, 0), s.cost_fine * *den as i128) as i64 } else { 0 };
            [unit.clone(), to(s.physical_fine), to(s.book_fine), to(money::fine(s.reorder, 0)), money::money(rate)]
        });
        let value = money::money(s.value);
        let mut cells = vec![s.name, s.unit.clone(), money::qty(s.physical), money::qty(s.book), money::qty(s.reorder), money::money(s.rate), value];
        match (show, other, alt) {
            (Show::Alt, Some(a), _) => cells.splice(1..6, a).for_each(drop),
            (Show::Both, a, _) => {
                let a = a.map_or_else(Default::default, |[unit, physical, book, _, rate]| [unit, physical, book, rate]);
                cells.splice(6..6, a).for_each(drop);
            }
            (Show::Compound, _, alt) => {
                if let Some((unit, (num, den))) = alt {
                    let to = |fine: i128| compound(fine, &s.unit, &unit, num, den);
                    (cells[2], cells[3], cells[4]) = (to(s.physical_fine), to(s.book_fine), to(money::fine(s.reorder, 0)));
                } else {
                    cells[2..5].iter_mut().for_each(|c| *c = format!("{c} {}", s.unit));
                }
                cells.remove(1);
            }
            _ => {}
        }
        t.add(Link::Item(s.id), cells);
    }
    let mut total = vec![String::new(); t.columns.len()];
    total[0] = "Total".into();
    total[t.columns.len() - 1] = money::money(sum);
    t.total(total);
    Ok(t)
}

fn price_list(db: &Db, f: &Filter) -> Res<Table> {
    let (purchase, cat) = (f.prices.0, f.prices.1.as_str());
    let mut columns = vec![("Item", false), ("Unit", false), ("Own Price (Rs.)", true)];
    if !cat.is_empty() {
        columns.extend([("Category Price (Rs.)", true), ("MRP (Rs.)", true), ("Discount (%)", true)]);
    }
    let mut t = Table::new("Price List", &columns);
    let units: BTreeMap<i64, String> = db.simple(crate::db::Simple::Unit)?.into_iter().collect();
    for i in db.items()? {
        let level = i.level(!purchase, cat).cloned().unwrap_or_default();
        for (n, unit) in [Some(i.unit_id), i.alt.as_ref().filter(|_| db.option("altunit")).map(|a| a.unit_id)].into_iter().flatten().enumerate() {
            let mut cells = vec![i.name.clone(), units.get(&unit).cloned().unwrap_or_default(), money::money(i.price(unit, !purchase))];
            if !cat.is_empty() {
                let (price, mrp) = if n == 0 { (level.price, level.mrp) } else if level.price > 0 || level.alt_price > 0 { (i.price_for(unit, !purchase, cat).0, 0) } else { (0, 0) };
                cells.extend([money::money_blank(price), money::money_blank(mrp), if level.disc > 0 { money::pct(level.disc) } else { String::new() }]);
            }
            t.add(Link::Master(Master::Item, i.id), cells);
        }
    }
    t.period = format!("{} prices{}", if purchase { "Purchase" } else { "Sales" }, if cat.is_empty() { String::new() } else { format!(", Price Category {cat}") });
    Ok(t)
}

fn opening_on(db: &Db, item: i64, from: NaiveDate) -> Res<i128> {
    db.conn
        .query_row(
            "SELECT i.opening_qty+coalesce(sum(s.physical),0),coalesce(sum(s.physical_x),0) FROM item i
             LEFT JOIN (stock s JOIN voucher v ON v.id=s.voucher_id AND v.date<?2) ON s.item_id=i.id WHERE i.id=?1 GROUP BY i.id",
            params![item, money::iso(from)],
            |r| Ok(money::fine(r.get(0)?, r.get(1)?)),
        )
        .map_err(e2s)
}

fn stock_ledger(db: &Db, f: &Filter) -> Res<Table> {
    let name: String = db.conn.query_row("SELECT name FROM item WHERE id=?", [f.item], |r| r.get(0)).map_err(|_| "Select an item".to_string())?;
    let mut t = Table::new(&format!("Stock Ledger: {name}"), &[("Date", false), ("Type", false), ("Vch No.", false), ("Party", false), ("Material Centre", false), ("In", true), ("Out", true), ("Balance", true)]);
    let mut bal = opening_on(db, f.item, f.from)?;
    let line = |n: &str, b: i128| vec!["".into(), "".into(), "".into(), n.to_string(), "".into(), "".into(), "".into(), money::qty(money::whole(b))];
    t.total(line("Opening Stock", bal));
    let r = rows::<Val>(
        db,
        "SELECT v.id,v.date,v.vtype,v.number,coalesce(a.name,''),g.name,s.physical,s.physical_x FROM stock s JOIN voucher v ON v.id=s.voucher_id
         JOIN godown g ON g.id=s.godown_id LEFT JOIN account a ON a.id=v.party_id
         WHERE s.item_id=?1 AND (s.physical<>0 OR s.physical_x<>0) AND v.date BETWEEN ?2 AND ?3 ORDER BY v.date,v.id,s.rowid",
        params![f.item, money::iso(f.from), money::iso(f.to)],
        8,
    )?;
    for x in &r {
        let q = num(&x[6]);
        bal += money::fine(q, num(&x[7]));
        let show = |v: i64| if v > 0 { money::qty(v) } else { String::new() };
        t.add(Link::Voucher(num(&x[0])), vec![day(&x[1]), vt(&x[2]), txt(&x[3]), txt(&x[4]), txt(&x[5]), show(q), show(-q), money::qty(money::whole(bal))]);
    }
    t.total(line("Closing Stock", bal));
    Ok(t)
}

const SIGNED: &str = "(CASE WHEN v.vtype IN('sales_return','purchase_return') THEN -1 ELSE 1 END)";

fn register(db: &Db, f: &Filter, sale: bool) -> Res<Table> {
    let mut t = Table::new(
        if sale { "Sales Register" } else { "Purchase Register" },
        &[("Date", false), ("Type", false), ("Vch No.", false), ("Party", false), ("GSTIN", false), ("Taxable", true), ("CGST", true), ("SGST", true), ("IGST", true), ("Other", true), ("Total (Rs.)", true)],
    );
    let (a, b) = if sale { ("sales", "sales_return") } else { ("purchase", "purchase_return") };
    let r = rows::<Val>(
        db,
        &format!("SELECT v.id,v.date,v.vtype,v.number,a.name,a.gstin,sum(i.taxable)*{SIGNED},sum(i.cgst)*{SIGNED},sum(i.sgst)*{SIGNED},sum(i.igst)*{SIGNED},v.total*{SIGNED}
          FROM voucher v JOIN account a ON a.id=v.party_id JOIN voucher_item i ON i.voucher_id=v.id
          WHERE v.vtype IN(?1,?2) AND v.date BETWEEN ?3 AND ?4 GROUP BY v.id ORDER BY v.date,v.id"),
        params![a, b, money::iso(f.from), money::iso(f.to)],
        11,
    )?;
    let mut s = [0i64; 6];
    for x in &r {
        let g: Vec<i64> = (6..11).map(|i| num(&x[i])).collect();
        let vals = [g[0], g[1], g[2], g[3], g[4] - g[0] - g[1] - g[2] - g[3], g[4]];
        let mut cells = vec![day(&x[1]), vt(&x[2]), txt(&x[3]), txt(&x[4]), txt(&x[5])];
        for (k, v) in vals.iter().enumerate() {
            s[k] += v;
            cells.push(money::money(*v));
        }
        t.add(Link::Voucher(num(&x[0])), cells);
    }
    let mut cells = vec!["Total".to_string(), "".into(), "".into(), "".into(), "".into()];
    cells.extend(s.iter().map(|v| money::money(*v)));
    t.total(cells);
    Ok(t)
}

fn analysis(db: &Db, f: &Filter, report: Report) -> Res<Table> {
    use Report::*;
    let sale = matches!(report, SalesByItem | SalesByParty | SalesByItemGroup | SalesByPartyGroup | SalesPartyItems | SalesItemParties);
    let (key, table, head) = match report {
        SalesByItem | PurcByItem | SalesPartyItems | PurcPartyItems => ("i.item_id", "item", "Item"),
        SalesByItemGroup | PurcByItemGroup => ("(SELECT group_id FROM item WHERE id=i.item_id)", "item_group", "Item Group"),
        SalesByPartyGroup | PurcByPartyGroup => ("(SELECT group_id FROM account WHERE id=v.party_id)", "acc_group", "Party Group"),
        _ => ("v.party_id", "account", "Party"),
    };
    let mut t = Table::new(report.title(), &[(head, false), ("Vouchers", true), ("Qty", true), ("Taxable (Rs.)", true), ("Tax (Rs.)", true)]);
    let name = |sql: &str, id: i64| db.conn.query_row(sql, [id], |r| r.get::<_, String>(0));
    let (mut party, mut item) = (0, 0);
    if report.needs_account() {
        party = f.account;
        t.title += &format!(": {}", name("SELECT name FROM account WHERE id=?", party).map_err(|_| "Select an account")?);
    }
    if report.needs_item() {
        item = f.item;
        t.title += &format!(": {}", name("SELECT name FROM item WHERE id=?", item).map_err(|_| "Select an item")?);
    }
    let (a, b) = if sale { ("sales", "sales_return") } else { ("purchase", "purchase_return") };
    let r = rows::<Val>(
        db,
        &format!("SELECT k.id,k.name,count(DISTINCT v.id),sum(i.qty*{SIGNED}),sum(i.taxable*{SIGNED}) AS s,sum((i.cgst+i.sgst+i.igst)*{SIGNED}),sum(i.qty_x*{SIGNED})
          FROM voucher v JOIN voucher_item i ON i.voucher_id=v.id JOIN {table} k ON k.id={key}
          WHERE v.vtype IN(?1,?2) AND v.date BETWEEN ?3 AND ?4 AND (?5=0 OR v.party_id=?5) AND (?6=0 OR i.item_id=?6) GROUP BY k.id ORDER BY s DESC"),
        params![a, b, money::iso(f.from), money::iso(f.to), party, item],
        7,
    )?;
    let (mut sum, mut tax) = (0, 0);
    for x in &r {
        sum += num(&x[4]);
        tax += num(&x[5]);
        let id = num(&x[0]);
        let link = match table { "item" => Link::Item(id), "account" => Link::Ledger(id), _ => Link::None };
        t.add(link, vec![txt(&x[1]), txt(&x[2]), money::qty(money::whole(money::fine(num(&x[3]), num(&x[6])))), money::money(num(&x[4])), money::money(num(&x[5]))]);
    }
    t.total(vec!["Total".into(), "".into(), "".into(), money::money(sum), money::money(tax)]);
    Ok(t)
}

fn vertical(t: Table) -> Table {
    let mut out = Table::new(&format!("{} (Vertical)", t.title), &[("Particulars", false), ("Amount (Rs.)", true)]);
    let mut from = 0;
    for end in 0..t.rows.len() {
        if t.rows[end].cells[0] != "Total" {
            continue;
        }
        for side in [0, 2] {
            out.total(vec![t.columns[side].0.to_uppercase(), String::new()]);
            for r in &t.rows[from..=end] {
                if !r.cells[side].is_empty() {
                    out.rows.push(Row { cells: r.cells[side..side + 2].to_vec(), link: if side == 0 { r.link } else { r.link2 }, bold: r.bold && !r.cells[side].starts_with(' '), ..Default::default() });
                }
            }
        }
        from = end + 1;
    }
    out
}

fn trial_grouped(db: &Db, f: &Filter) -> Res<Table> {
    let p = position_with(db, f.to, f.stock)?;
    let tops: BTreeMap<i64, String> = balances(db, None, f.to)?.into_iter().map(|b| (b.id, b.top)).collect();
    let mut t = Table::new("Trial Balance (Grouped)", &[("Group / Account", false), ("Debit (Rs.)", true), ("Credit (Rs.)", true)]);
    let mut by: BTreeMap<String, Vec<(i64, String, i64)>> = BTreeMap::new();
    for x in p.trial {
        by.entry(tops.get(&x.0).cloned().unwrap_or_else(|| x.1.clone())).or_default().push(x);
    }
    let (mut d, mut c) = (0, 0);
    for (g, v) in by {
        let (gd, gc) = v.iter().fold((0, 0), |s, x| (s.0 + x.2.max(0), s.1 + (-x.2).max(0)));
        d += gd;
        c += gc;
        t.total(vec![g, money::money_blank(gd), money::money_blank(gc)]);
        for x in v.into_iter().filter(|x| x.0 > 0) {
            t.add(Link::Ledger(x.0), vec![format!("    {}", x.1), money::money_blank(x.2.max(0)), money::money_blank((-x.2).max(0))]);
        }
    }
    t.total(vec!["Total".into(), money::money(d), money::money(c)]);
    Ok(t)
}

fn opening_trial(db: &Db) -> Res<Table> {
    let mut t = Table::new("Opening Trial Balance", &[("Account", false), ("Debit (Rs.)", true), ("Credit (Rs.)", true)]);
    let mut lines: Vec<(i64, String, i64)> = db.accounts()?.into_iter().map(|a| (a.id, a.name, a.opening)).collect();
    lines.push((0, "Opening Stock".into(), opening_stock(db)?));
    let gap: i64 = -lines.iter().map(|l| l.2).sum::<i64>();
    lines.push((0, "Difference in Opening Balances".into(), gap));
    let (mut d, mut c) = (0, 0);
    for (id, n, v) in lines.into_iter().filter(|l| l.2 != 0) {
        d += v.max(0);
        c += (-v).max(0);
        t.add(if id > 0 { Link::Ledger(id) } else { Link::None }, vec![n, money::money_blank(v.max(0)), money::money_blank((-v).max(0))]);
    }
    t.total(vec!["Total".into(), money::money(d), money::money(c)]);
    Ok(t)
}

fn month(v: &str) -> String {
    money::from_iso(&format!("{v}-01")).format("%B %Y").to_string()
}

fn movement(db: &Db, f: &Filter, report: Report) -> Res<Table> {
    let (one, key) = match report {
        Report::AccMonthly => ("AND e.account_id=?3", "substr(v.date,1,7)"),
        Report::DailySummary => ("AND ?3=?3", "v.date"),
        _ => ("AND e.account_id IN (SELECT id FROM account WHERE group_id IN (SELECT value FROM json_each(?3)))", "substr(v.date,1,7)"),
    };
    let mut t = Table::new(report.title(), &[(if report == Report::DailySummary { "Date" } else { "Month" }, false), ("Debit (Rs.)", true), ("Credit (Rs.)", true), ("Net / Balance", true)]);
    let cb = db.cash_bank_groups()?;
    let before = money::iso(f.from);
    let mut bal = 0i64;
    if report == Report::AccMonthly {
        let a = db.accounts()?.into_iter().find(|a| a.id == f.account).ok_or("Select an account")?;
        t.title = format!("Monthly Summary: {}", a.name);
        bal = opening_balance(db, a.id, f.from)?;
    } else if report == Report::CashFlow {
        for a in db.accounts()?.iter().filter(|a| cb.contains(&a.group_id)) {
            bal += a.opening + db.conn.query_row("SELECT coalesce(sum(e.amount),0) FROM entry e JOIN voucher v ON v.id=e.voucher_id WHERE e.account_id=? AND v.date<?", params![a.id, before], |r| r.get::<_, i64>(0)).map_err(e2s)?;
        }
    }
    let third = if report == Report::CashFlow { format!("{cb:?}") } else { f.account.to_string() };
    let r = rows::<Val>(
        db,
        &format!("SELECT {key} AS k,sum(max(e.amount,0)),sum(max(-e.amount,0)) FROM entry e JOIN voucher v ON v.id=e.voucher_id WHERE v.date BETWEEN ?1 AND ?2 {one} GROUP BY k ORDER BY k"),
        params![before, money::iso(f.to), third],
        3,
    )?;
    if report != Report::DailySummary {
        t.total(vec!["Opening Balance".into(), "".into(), "".into(), money::drcr(bal)]);
    }
    let (mut d, mut c) = (0, 0);
    let resets = report == Report::AccMonthly && yearly(db, f.account)?;
    let mut year = money::fy_start(f.from);
    for x in &r {
        let (a, b) = (num(&x[1]), num(&x[2]));
        d += a;
        c += b;
        let k = txt(&x[0]);
        if resets {
            let fy = money::fy_start(money::from_iso(&format!("{k}-01")));
            if fy > year {
                (bal, year) = (0, fy);
            }
        }
        bal += a - b;
        t.add(if report == Report::AccMonthly { Link::Ledger(f.account) } else { Link::None }, vec![if k.len() == 7 { month(&k) } else { money::show_date(money::from_iso(&k)) }, money::money(a), money::money(b), money::drcr(bal)]);
    }
    if resets && money::fy_start(f.to) > year {
        bal = 0;
    }
    t.total(vec!["Total".into(), money::money(d), money::money(c), money::drcr(bal)]);
    Ok(t)
}

fn acc_summary(db: &Db, f: &Filter, unmoved: bool) -> Res<Table> {
    let mut t = Table::new(if unmoved { "Unmoved Accounts" } else { "Consolidated Summary (Accounts)" }, &[("Account", false), ("Opening", true), ("Debit (Rs.)", true), ("Credit (Rs.)", true), ("Closing", true)]);
    let r = rows::<Val>(
        db,
        "SELECT a.id,a.name,
           (CASE WHEN g.nature IN('I','E') AND ?3<>'0000-00-00' THEN 0 ELSE a.opening END)
             +coalesce(sum(CASE WHEN v.date<?1 AND (g.nature NOT IN('I','E') OR v.date>=?3) THEN e.amount END),0),
           coalesce(sum(CASE WHEN v.date>=?1 AND e.amount>0 THEN e.amount END),0),
           coalesce(sum(CASE WHEN v.date>=?1 AND e.amount<0 THEN -e.amount END),0),count(CASE WHEN v.date>=?1 THEN 1 END),
           (CASE WHEN g.nature IN('I','E') AND ?4<>'0000-00-00' THEN 0 ELSE a.opening END)
             +coalesce(sum(CASE WHEN g.nature NOT IN('I','E') OR v.date>=?4 THEN e.amount END),0)
         FROM account a JOIN acc_group g ON g.id=a.group_id LEFT JOIN (entry e JOIN voucher v ON v.id=e.voucher_id AND v.date<=?2) ON e.account_id=a.id GROUP BY a.id ORDER BY a.name",
        params![money::iso(f.from), money::iso(f.to), year_start(db, f.from)?, year_start(db, f.to)?],
        7,
    )?;
    let (mut d, mut c) = (0, 0);
    for x in &r {
        let (o, a, b, n) = (num(&x[2]), num(&x[3]), num(&x[4]), num(&x[5]));
        if (n == 0) != unmoved && !(n == 0 && o != 0) {
            continue;
        }
        d += a;
        c += b;
        t.add(Link::Ledger(num(&x[0])), vec![txt(&x[1]), money::drcr(o), money::money_blank(a), money::money_blank(b), money::drcr(num(&x[6]))]);
    }
    t.total(vec!["Total".into(), "".into(), money::money(d), money::money(c), "".into()]);
    Ok(t)
}

fn amounts(db: &Db, f: &Filter, recv: bool) -> Res<Table> {
    let mut t = Table::new(if recv { "Amount Receivable" } else { "Amount Payable" }, &[("Party", false), ("Mobile", false), ("Amount (Rs.)", true)]);
    let group = db.group_tree(if recv { "Sundry Debtors" } else { "Sundry Creditors" })?;
    let bal: BTreeMap<i64, i64> = balances(db, None, f.to)?.into_iter().map(|b| (b.id, if recv { b.amount } else { -b.amount })).collect();
    let mut sum = 0;
    for a in db.accounts()? {
        let v = bal.get(&a.id).copied().unwrap_or(0);
        if group.contains(&a.group_id) && v > 0 {
            sum += v;
            t.add(Link::Ledger(a.id), vec![a.name, a.mobile, money::money(v)]);
        }
    }
    t.total(vec!["Total".into(), "".into(), money::money(sum)]);
    Ok(t)
}

fn stock_by(db: &Db, f: &Filter, report: Report) -> Res<Table> {
    let groups: BTreeMap<i64, String> = db.simple(crate::db::Simple::ItemGroup)?.into_iter().collect();
    let keys: BTreeMap<i64, String> = db
        .items()?
        .into_iter()
        .map(|i| {
            let k = match report {
                Report::StockHsn => if i.hsn.is_empty() { "(HSN missing)".into() } else { i.hsn },
                Report::StockTax => format!("GST {}%", money::pct(i.tax)),
                _ => groups.get(&i.group_id).cloned().unwrap_or_default(),
            };
            (i.id, k)
        })
        .collect();
    let mut by: BTreeMap<String, Vec<StockRow>> = BTreeMap::new();
    for s in stock(db, f.to)? {
        by.entry(keys.get(&s.id).cloned().unwrap_or_default()).or_default().push(s);
    }
    let mut t = Table::new(report.title(), &[("Item Details", false), ("Qty", true), ("Unit", false), ("Price", true), ("Amount (Rs.)", true)]);
    let mut sum = 0;
    for (k, v) in by {
        let g: i64 = v.iter().map(|s| s.value).sum();
        sum += g;
        t.total(vec![k, "".into(), "".into(), "".into(), money::money(g)]);
        for s in v {
            t.add(Link::Item(s.id), vec![format!("    {}", s.name), money::qty(s.physical), s.unit, money::money(s.rate), money::money(s.value)]);
        }
    }
    t.total(vec!["Total".into(), "".into(), "".into(), "".into(), money::money(sum)]);
    Ok(t)
}

fn item_summary(db: &Db, f: &Filter, report: Report) -> Res<Table> {
    let mut t = Table::new(report.title(), &[("Item", false), ("Unit", false), ("Opening", true), ("In", true), ("Out", true), ("Closing", true)]);
    let r = rows::<Val>(
        db,
        "SELECT i.id,i.name,u.name,i.opening_qty+coalesce(sum(CASE WHEN v.date<?1 THEN s.physical END),0),coalesce(sum(CASE WHEN v.date>=?1 AND s.physical>0 THEN s.physical END),0),
           coalesce(sum(CASE WHEN v.date>=?1 AND s.physical<0 THEN -s.physical END),0),
           coalesce(sum(CASE WHEN v.date<?1 THEN s.physical_x END),0),coalesce(sum(CASE WHEN v.date>=?1 AND s.physical>0 THEN s.physical_x END),0),
           coalesce(sum(CASE WHEN v.date>=?1 AND s.physical<0 THEN -s.physical_x END),0)
         FROM item i JOIN unit u ON u.id=i.unit_id LEFT JOIN (stock s JOIN voucher v ON v.id=s.voucher_id AND v.date<=?2) ON s.item_id=i.id GROUP BY i.id ORDER BY i.name",
        params![money::iso(f.from), money::iso(f.to)],
        9,
    )?;
    for x in &r {
        let (o, a, b) = (money::fine(num(&x[3]), num(&x[6])), money::fine(num(&x[4]), num(&x[7])), money::fine(num(&x[5]), num(&x[8])));
        let keep = match report {
            Report::NegativeStock => money::whole(o + a - b) < 0,
            Report::UnmovedItems => a == 0 && b == 0,
            _ => true,
        };
        if keep {
            t.add(Link::Item(num(&x[0])), vec![txt(&x[1]), txt(&x[2]), money::qty(money::whole(o)), money::qty(money::whole(a)), money::qty(money::whole(b)), money::qty(money::whole(o + a - b))]);
        }
    }
    Ok(t)
}

fn item_monthly(db: &Db, f: &Filter) -> Res<Table> {
    let i = db.items()?.into_iter().find(|i| i.id == f.item).ok_or("Select an item")?;
    let mut t = Table::new(&format!("Monthly Summary: {}", i.name), &[("Month", false), ("In", true), ("Out", true), ("Balance", true)]);
    let mut bal = opening_on(db, i.id, f.from)?;
    t.total(vec!["Opening Stock".into(), "".into(), "".into(), money::qty(money::whole(bal))]);
    let r = rows::<Val>(
        db,
        "SELECT substr(v.date,1,7) AS k,sum(max(s.physical,0)),sum(max(-s.physical,0)),sum(CASE WHEN s.physical>0 OR (s.physical=0 AND s.physical_x>0) THEN s.physical_x ELSE 0 END),sum(CASE WHEN s.physical<0 OR (s.physical=0 AND s.physical_x<0) THEN -s.physical_x ELSE 0 END) FROM stock s JOIN voucher v ON v.id=s.voucher_id WHERE s.item_id=?1 AND v.date BETWEEN ?2 AND ?3 GROUP BY k ORDER BY k",
        params![i.id, money::iso(f.from), money::iso(f.to)],
        5,
    )?;
    for x in &r {
        let (made, gone) = (money::fine(num(&x[1]), num(&x[3])), money::fine(num(&x[2]), num(&x[4])));
        bal += made - gone;
        t.add(Link::Item(i.id), vec![month(&txt(&x[0])), money::qty(money::whole(made)), money::qty(money::whole(gone)), money::qty(money::whole(bal))]);
    }
    Ok(t)
}

fn item_day_book(db: &Db, f: &Filter) -> Res<Table> {
    let mut t = Table::new("Inventory Day Book", &[("Date", false), ("Type", false), ("Vch No.", false), ("Party", false), ("Item", false), ("In", true), ("Out", true)]);
    let r = rows::<Val>(
        db,
        "SELECT v.id,v.date,v.vtype,v.number,coalesce(a.name,''),i.name,s.physical FROM stock s JOIN voucher v ON v.id=s.voucher_id JOIN item i ON i.id=s.item_id
         LEFT JOIN account a ON a.id=v.party_id WHERE (s.physical<>0 OR s.physical_x<>0) AND v.date BETWEEN ?1 AND ?2 ORDER BY v.date,v.id,s.rowid",
        params![money::iso(f.from), money::iso(f.to)],
        7,
    )?;
    for x in &r {
        let q = num(&x[6]);
        let show = |v: i64| if v > 0 { money::qty(v) } else { String::new() };
        t.add(Link::Voucher(num(&x[0])), vec![day(&x[1]), vt(&x[2]), txt(&x[3]), txt(&x[4]), txt(&x[5]), show(q), show(-q)]);
    }
    Ok(t)
}

pub fn voucher_list(db: &Db, f: &Filter, kind: Option<VType>) -> Res<Table> {
    let title = kind.map_or("Highest Value Transactions".into(), |k| format!("List of {} Vouchers", k.title()));
    let mut t = Table::new(&title, &[("Date", false), ("Type", false), ("Vch No.", false), ("Particulars", false), ("Amount (Rs.)", true), ("Narration", false)]);
    let r = rows::<Val>(
        db,
        &format!("SELECT v.id,v.date,v.vtype,v.number,coalesce((SELECT name FROM account WHERE id=v.party_id),
             (SELECT a.name FROM entry e JOIN account a ON a.id=e.account_id WHERE e.voucher_id=v.id AND a.sys IS NOT 'cash' ORDER BY e.line DESC LIMIT 1),
             (SELECT i.name FROM voucher_item l JOIN item i ON i.id=l.item_id WHERE l.voucher_id=v.id ORDER BY l.line LIMIT 1),''),v.total,v.narration
         FROM voucher v WHERE v.cancelled=0 AND (?1='' OR v.vtype=?1) AND v.date BETWEEN ?2 AND ?3 ORDER BY {}", if kind.is_some() { "v.date,v.id" } else { "v.total DESC,v.id LIMIT 50" }),
        params![kind.map_or("", |k| k.code()), money::iso(f.from), money::iso(f.to)],
        7,
    )?;
    let mut sum = 0;
    for x in &r {
        sum += num(&x[5]);
        t.add(Link::Voucher(num(&x[0])), vec![day(&x[1]), vt(&x[2]), txt(&x[3]), txt(&x[4]), money::money(num(&x[5])), txt(&x[6])]);
    }
    if kind.is_some() {
        t.total(vec!["".into(), "".into(), "".into(), format!("Total ({} vouchers)", r.len()), money::money(sum), "".into()]);
        t.period = format!("{} to {}", money::show_date(f.from), money::show_date(f.to));
    }
    Ok(t)
}

fn cancelled_numbers(db: &Db, f: &Filter) -> Res<Table> {
    let mut t = Table::new(Report::CancelledNos.title(), &[("Date", false), ("Voucher Number", false), ("Voucher Series", false), ("Party", false)]);
    let r = rows::<Val>(
        db,
        "SELECT v.id,v.date,v.number,coalesce(s.name,'Main'),coalesce(a.name,'') FROM voucher v LEFT JOIN voucher_series s ON s.id=v.series_id LEFT JOIN account a ON a.id=v.party_id
         WHERE v.cancelled=1 AND (?1='' OR v.vtype=?1) AND (?2 IS NULL OR coalesce(v.series_id,0)=?2) AND v.date BETWEEN ?3 AND ?4 ORDER BY v.date,v.id",
        params![f.numbers.vtype.map_or("", |v| v.code()), f.numbers.series, money::iso(f.from), money::iso(f.to)],
        5,
    )?;
    for x in &r {
        t.add(Link::Voucher(num(&x[0])), vec![day(&x[1]), txt(&x[2]), txt(&x[3]), txt(&x[4])]);
    }
    t.period = f.numbers.vtype.map_or(String::new(), |v| format!("Voucher Type : {}", v.title()));
    Ok(t)
}

struct Numbered {
    id: i64,
    date: String,
    number: String,
    series: i64,
    name: String,
    party: String,
    fy: String,
    cancelled: bool,
}

impl Numbered {
    fn parts(&self) -> Option<(&str, &str, &str)> {
        let body = if self.fy.is_empty() { self.number.clone() } else { self.number.replace(&self.fy, &"#".repeat(self.fy.len())) };
        let end = body.rfind(|c: char| c.is_ascii_digit())? + 1;
        let start = body[..end].trim_end_matches(|c: char| c.is_ascii_digit()).len();
        Some((&self.number[..start], &self.number[start..end], &self.number[end..]))
    }
}

type Run = (i64, String, String, String);

fn numbering(db: &Db, report: Report, f: &Filter) -> Res<Table> {
    let n = &f.numbers;
    let mut s = db
        .conn
        .prepare(
            "SELECT v.id,v.date,v.number,coalesce(v.series_id,0),coalesce(s.name,'Main'),coalesce(a.name,''),v.fy,v.cancelled=1 FROM voucher v
             LEFT JOIN voucher_series s ON s.id=v.series_id LEFT JOIN account a ON a.id=v.party_id WHERE ?1='' OR v.vtype=?1 ORDER BY v.date,v.id",
        )
        .map_err(e2s)?;
    let all: Vec<Numbered> = s
        .query_map([n.vtype.map_or("", |v| v.code())], |r| Ok(Numbered { id: r.get(0)?, date: r.get(1)?, number: r.get(2)?, series: r.get(3)?, name: r.get(4)?, party: r.get(5)?, fy: r.get(6)?, cancelled: r.get(7)? }))
        .map_err(e2s)?
        .collect::<Result<_, _>>()
        .map_err(e2s)?;
    let carried: BTreeSet<i64> = rows::<Val>(db, "SELECT id FROM voucher_series WHERE instr(prefix,'{FY}')=0 AND instr(suffix,'{FY}')=0", [], 1)?.iter().map(|x| num(&x[0])).collect();
    let (from, to) = (money::iso(f.from), money::iso(f.to));
    let shown = |v: &Numbered| v.date >= from && v.date <= to && n.series.is_none_or(|s| s == v.series);
    let run_of = |v: &Numbered| -> Option<(Run, i64)> {
        let (pre, digits, suf) = v.parts()?;
        let fits = |typed: &str, own: &str| typed.is_empty() || typed.eq_ignore_ascii_case(own);
        (fits(&n.prefix, pre) && fits(&n.suffix, suf)).then_some(())?;
        let year = if carried.contains(&v.series) { String::new() } else { v.fy.clone() };
        Some(((v.series, year, pre.to_uppercase(), suf.to_uppercase()), digits.parse().ok()?))
    };
    let shown_date = |v: &Numbered| money::show_date(money::from_iso(&v.date));
    let mut t;
    match report {
        Report::BlankNos => {
            t = Table::new(report.title(), &[("Voucher Series", false), ("Date", false), ("Party", false)]);
            for v in all.iter().filter(|v| shown(v) && !v.cancelled && v.number.is_empty()) {
                t.add(Link::Voucher(v.id), vec![v.name.clone(), shown_date(v), v.party.clone()]);
            }
        }
        Report::DuplicateNos => {
            t = Table::new("Vouchers with Repeated Voucher No.", &[("Voucher Series", false), ("Voucher Number", false), ("Reason", false)]);
            let mut same: BTreeMap<(String, String, Option<i64>), Vec<&Numbered>> = BTreeMap::new();
            for v in all.iter().filter(|v| !v.number.is_empty()) {
                same.entry((v.fy.clone(), v.number.to_uppercase(), (!n.across).then_some(v.series))).or_default().push(v);
            }
            for group in same.values().filter(|g| g.len() > 1) {
                for v in group.iter().filter(|v| shown(v)) {
                    let off = if v.cancelled { " (this one is cancelled)" } else { "" };
                    t.add(Link::Voucher(v.id), vec![v.name.clone(), v.number.clone(), format!("Same number on {} vouchers{off}", group.len())]);
                }
            }
        }
        Report::MissingNos => {
            t = Table::new(report.title(), &[("Voucher Series", false), ("Missing Voucher Number", false), ("Reason", false)]);
            let mut runs: BTreeMap<Run, BTreeMap<i64, (&Numbered, bool)>> = BTreeMap::new();
            for v in &all {
                if let Some((run, seq)) = run_of(v) {
                    runs.entry(run).or_default().entry(seq).or_insert((v, false)).1 |= shown(v);
                }
            }
            for used in runs.values() {
                let (Some(low), Some(high)) = (used.iter().find(|x| x.1 .1).map(|x| *x.0), used.iter().rev().find(|x| x.1 .1).map(|x| *x.0)) else { continue };
                let low = used.range(..low).rev().find(|x| x.1 .0.date < from).map_or(low, |x| *x.0);
                let mut last: Option<(i64, &Numbered)> = None;
                for (&seq, &(v, _)) in used.range(low..=high) {
                    if let Some((before, b)) = last.filter(|x| x.0 + 1 < seq) {
                        let Some((pre, digits, suf)) = b.parts() else { continue };
                        let width = if digits.starts_with('0') { digits.len() } else { 0 };
                        let no = |i: i64| format!("{pre}{i:0width$}{suf}");
                        let reason = format!("Not used between {} and {}", b.number, v.number);
                        if seq - before > LONG_GAP {
                            t.add(Link::None, vec![b.name.clone(), format!("{} to {}", no(before + 1), no(seq - 1)), reason]);
                        } else {
                            for i in before + 1..seq {
                                t.add(Link::None, vec![b.name.clone(), no(i), reason.clone()]);
                            }
                        }
                    }
                    last = Some((seq, v));
                }
            }
        }
        _ => {
            t = Table::new(report.title(), &[("Voucher Series", false), ("Date", false), ("Voucher Number", false), ("Reason", false)]);
            let mut highest: BTreeMap<Run, (i64, &Numbered)> = BTreeMap::new();
            for day in all.chunk_by(|a, b| a.date == b.date) {
                let live = || day.iter().filter(|v| !v.cancelled).filter_map(|v| run_of(v).map(|x| (v, x)));
                for (v, (run, seq)) in live().filter(|x| shown(x.0)) {
                    if let Some((_, h)) = highest.get(&run).filter(|h| h.0 > seq) {
                        t.add(Link::Voucher(v.id), vec![v.name.clone(), shown_date(v), v.number.clone(), format!("Lower than {} dated {}", h.number, shown_date(h))]);
                    }
                }
                for (v, (run, seq)) in live() {
                    let top = highest.entry(run).or_insert((seq, v));
                    if seq > top.0 {
                        *top = (seq, v);
                    }
                }
            }
        }
    }
    if let Some(v) = n.vtype {
        let series = match n.series {
            None => "All".into(),
            Some(0) => "Main".into(),
            Some(id) => db.series(v)?.into_iter().find(|x| x.id == id).map_or_else(String::new, |x| x.name),
        };
        t.period = format!("Voucher Type : {} ; Series : {series}", v.title());
    }
    Ok(t)
}

const LONG_GAP: i64 = 100;

fn statistics(db: &Db, f: &Filter, vouchers: bool) -> Res<Table> {
    let mut t = Table::new(if vouchers { "Vouchers Statistics" } else { "Masters Statistics" }, if vouchers { &[("Voucher Type", false), ("Count", true), ("Amount (Rs.)", true)] } else { &[("Master", false), ("Count", true)] });
    if vouchers {
        let r = rows::<Val>(db, "SELECT vtype,count(*),sum(total) FROM voucher WHERE cancelled=0 AND date BETWEEN ?1 AND ?2 GROUP BY vtype", params![money::iso(f.from), money::iso(f.to)], 3)?;
        for x in &r {
            t.add(Link::None, vec![vt(&x[0]), txt(&x[1]), money::money(num(&x[2]))]);
        }
    } else {
        for (n, table) in [("Accounts", "account"), ("Account Groups", "acc_group"), ("Items", "item"), ("Item Groups", "item_group"), ("Units", "unit"), ("Material Centres", "godown"), ("Bill Sundries", "bill_sundry"), ("Bills of Material", "bom"), ("Std. Narrations", "narration"), ("Voucher Series", "voucher_series")] {
            let c: i64 = db.conn.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).map_err(e2s)?;
            t.add(Link::None, vec![n.into(), c.to_string()]);
        }
    }
    Ok(t)
}

fn ratios(db: &Db, f: &Filter) -> Res<Table> {
    let p = position_with(db, f.to, f.stock)?;
    let r = results_with(db, money::fy_start(f.to).max(db.company()?.books_from), f.to, f.stock)?;
    let top = |n: &str| -> i64 { p.sheet.iter().filter(|s| s.1 == n).flat_map(|s| &s.2).map(|x| x.2).sum() };
    let sales: i64 = -r.lines.iter().filter(|l| l.0 && l.1).map(|l| l.4).sum::<i64>();
    let (ca, cl) = (top("Current Assets") + p.stock, top("Current Liabilities"));
    let own = top("Capital Account") + p.prior + p.current;
    let mut t = Table::new("Ratio Analysis", &[("Particulars", false), ("Value", true)]);
    let ratio = |a: i64, b: i64| if b > 0 { format!("{:.2} : 1", a as f64 / b as f64) } else { "-".into() };
    let pct = |a: i64| if sales > 0 { format!("{:.2} %", a as f64 * 100.0 / sales as f64) } else { "-".into() };
    for (n, v) in [
        ("Working Capital (Rs.)", money::money(ca - cl)), ("Current Ratio", ratio(ca, cl)), ("Quick Ratio", ratio(ca - p.stock, cl)),
        ("Debt / Equity Ratio", ratio(top("Loans (Liability)"), own)), ("Sales and Direct Income (Rs.)", money::money(sales)),
        ("Gross Profit (Rs.)", money::money(r.gross)), ("Gross Profit %", pct(r.gross)), ("Net Profit (Rs.)", money::money(r.net)), ("Net Profit %", pct(r.net)),
    ] {
        t.add(Link::None, vec![n.into(), v]);
    }
    Ok(t)
}

fn opening_stock_list(db: &Db) -> Res<Table> {
    let mut t = Table::new("Opening Stock", &[("Item Details", false), ("Qty", true), ("Amount (Rs.)", true)]);
    for i in db.items()?.into_iter().filter(|i| i.opening_qty != 0) {
        t.add(Link::Item(i.id), vec![i.name, money::qty(i.opening_qty), money::money(i.opening_value)]);
    }
    t.total(vec!["Total".into(), "".into(), money::money(opening_stock(db)?)]);
    Ok(t)
}

fn pending(db: &Db, f: &Filter) -> Res<Table> {
    let units = db.option("altunit");
    let mut columns = vec![("Date", false), ("Type", false), ("Vch No.", false), ("Party", false), ("Item", false), ("Qty", true), ("Pending", true)];
    if units {
        columns.push(("Unit", false));
    }
    let mut t = Table::new("Pending Orders and Challans", &columns);
    let used = |col: &str| format!("coalesce((SELECT sum(j.{col}) FROM voucher_item j JOIN voucher w ON w.id=j.voucher_id WHERE w.source_id=v.id AND w.date<=?1 AND j.item_id=i.item_id),0)");
    let r = rows::<Val>(
        db,
        &format!("SELECT v.id AS vid,v.date AS d,v.vtype,v.number,a.name,k.name,sum(i.qty),sum(i.qty_x),{},{},u.name
          FROM voucher v JOIN account a ON a.id=v.party_id JOIN voucher_item i ON i.voucher_id=v.id JOIN item k ON k.id=i.item_id JOIN unit u ON u.id=k.unit_id
          WHERE v.vtype IN('sales_order','sales_challan','purchase_order','purchase_challan') AND v.date<=?1 GROUP BY v.id,i.item_id ORDER BY d,vid", used("qty"), used("qty_x")),
        [money::iso(f.to)],
        11,
    )?;
    for x in &r {
        let all = money::fine(num(&x[6]), num(&x[7]));
        let left = money::whole(all - money::fine(num(&x[8]), num(&x[9])));
        if left <= 0 {
            continue;
        }
        let mut cells = vec![day(&x[1]), vt(&x[2]), txt(&x[3]), txt(&x[4]), txt(&x[5]), money::qty(money::whole(all)), money::qty(left)];
        if units {
            cells.push(txt(&x[10]));
        }
        t.add(Link::Voucher(num(&x[0])), cells);
    }
    Ok(t)
}

pub fn gst_heads(db: &Db, f: &Filter, sale: bool) -> Res<BTreeMap<i64, [i64; 4]>> {
    let (a, b) = if sale { ("sales", "sales_return") } else { ("purchase", "purchase_return") };
    let r = rows::<i64>(
        db,
        &format!("SELECT i.tax,sum(i.taxable*{SIGNED}),sum(i.cgst*{SIGNED}),sum(i.sgst*{SIGNED}),sum(i.igst*{SIGNED}) FROM voucher v JOIN voucher_item i ON i.voucher_id=v.id
          WHERE v.vtype IN(?1,?2) AND v.date BETWEEN ?3 AND ?4 GROUP BY i.tax"),
        params![a, b, money::iso(f.from), money::iso(f.to)],
        5,
    )?;
    Ok(r.into_iter().map(|x| (x[0], [x[1], x[2], x[3], x[4]])).collect())
}

fn zero_rated(db: &Db, f: &Filter, sale: bool) -> Res<Vec<(&'static str, [i64; 4])>> {
    let (a, b) = if sale { ("sales", "sales_return") } else { ("purchase", "purchase_return") };
    let r = rows::<i64>(
        db,
        &format!("SELECT CASE WHEN v.stype LIKE '%-Exempt' THEN 1 WHEN v.stype LIKE '%-Nil Rated' THEN 2 WHEN c.kind='exempt' THEN 1 WHEN c.kind='nil' THEN 2 ELSE 0 END AS k,
          sum(i.taxable*{SIGNED}),sum(i.cgst*{SIGNED}),sum(i.sgst*{SIGNED}),sum(i.igst*{SIGNED}) FROM voucher v JOIN voucher_item i ON i.voucher_id=v.id
          JOIN item m ON m.id=i.item_id LEFT JOIN tax_category c ON c.id=m.tax_category_id
          WHERE v.vtype IN(?1,?2) AND v.date BETWEEN ?3 AND ?4 AND i.tax=0 GROUP BY k ORDER BY k"),
        params![a, b, money::iso(f.from), money::iso(f.to)],
        5,
    )?;
    Ok(r.into_iter().map(|x| (["", " (Exempt)", " (Nil Rated)"][x[0] as usize], [x[1], x[2], x[3], x[4]])).collect())
}

fn gst_summary(db: &Db, f: &Filter) -> Res<Table> {
    let mut t = Table::new("GST Summary", &[("Particulars", false), ("Taxable", true), ("CGST", true), ("SGST", true), ("IGST", true), ("Total Tax", true)]);
    let mut tot = [[0i64; 4]; 2];
    let line = |n: String, v: &[i64; 4]| {
        let mut c = vec![n];
        c.extend(v.iter().map(|x| money::money(*x)));
        c.push(money::money(v[1] + v[2] + v[3]));
        c
    };
    let mut split = false;
    for (k, (name, sale)) in [("Output tax on sales", true), ("Input tax on purchases", false)].into_iter().enumerate() {
        for (rate, v) in gst_heads(db, f, sale)? {
            for i in 0..4 {
                tot[k][i] += v[i];
            }
            if rate == 0 {
                for (kind, v) in zero_rated(db, f, sale)? {
                    split |= !kind.is_empty();
                    t.add(Link::None, line(format!("{name} @ 0%{kind}"), &v));
                }
            } else {
                t.add(Link::None, line(format!("{name} @ {}%", money::pct(rate)), &v));
            }
        }
        let mut other = [0i64; 4];
        for (i, head) in ["cgst", "sgst", "igst"].into_iter().enumerate() {
            let account = db.sys_account(&format!("{}_{head}", if sale { "out" } else { "in" }))?;
            let sum: i64 = db
                .conn
                .query_row(
                    "SELECT coalesce(sum(e.amount),0) FROM entry e JOIN voucher v ON v.id=e.voucher_id
                     WHERE e.account_id=?1 AND v.date BETWEEN ?2 AND ?3 AND v.vtype NOT IN('sales','purchase','sales_return','purchase_return')",
                    params![account, money::iso(f.from), money::iso(f.to)],
                    |r| r.get(0),
                )
                .map_err(e2s)?;
            other[i + 1] = if sale { -sum } else { sum };
            tot[k][i + 1] += other[i + 1];
        }
        if other != [0; 4] {
            let mut c = line(format!("{}: Other entries (journal etc.)", if sale { "Output tax" } else { "Input tax" }), &other);
            c[1] = String::new();
            t.add(Link::None, c);
        }
        t.total(line(format!("{name}: total"), &tot[k]));
    }
    let mut net = [0; 4];
    for i in 1..4 {
        net[i] = tot[0][i] - tot[1][i];
    }
    let mut c = line("Output less input (before set-off)".into(), &net);
    c[1] = String::new();
    t.total(c);
    if split {
        let mut note = vec![String::new(); 6];
        note[0] = "Exempt and nil rated follow each item's present tax category".into();
        t.add(Link::None, note);
    }
    Ok(t)
}

fn gst_list(db: &Db, f: &Filter, kind: Report) -> Res<Table> {
    let (title, cond) = match kind {
        Report::GstB2b => ("GSTR-1 B2B", "v.vtype='sales' AND a.gstin<>'' AND v.place<>'96'"),
        Report::GstExport => ("GSTR-1 Exports", "v.vtype='sales' AND v.place='96'"),
        Report::GstNotes => ("GSTR-1 Credit Notes", "v.vtype='sales_return' AND (a.gstin<>'' OR v.place='96')"),
        _ => ("GSTR-1 B2C", "v.vtype IN('sales','sales_return') AND a.gstin='' AND v.place<>'96'"),
    };
    let mut t = Table::new(title, &[("GSTIN", false), ("Party", false), ("Vch No.", false), ("Date", false), ("Invoice Value", true), ("Place of Supply", false), ("Rate %", true), ("Taxable", true), ("CGST", true), ("SGST", true), ("IGST", true)]);
    let sign = if kind == Report::GstNotes { "1" } else { SIGNED };
    let r = rows::<Val>(
        db,
        &format!("SELECT v.id,a.gstin,a.name,v.number,v.date,v.total*{sign},v.place,i.tax,sum(i.taxable*{sign}),sum(i.cgst*{sign}),sum(i.sgst*{sign}),sum(i.igst*{sign})
          FROM voucher v JOIN account a ON a.id=v.party_id JOIN voucher_item i ON i.voucher_id=v.id
          WHERE {cond} AND v.date BETWEEN ?1 AND ?2 GROUP BY v.id,i.tax ORDER BY v.date,v.id,i.tax"),
        params![money::iso(f.from), money::iso(f.to)],
        12,
    )?;
    let mut s = [0i64; 4];
    for x in &r {
        let place = txt(&x[6]);
        let mut c = vec![txt(&x[1]), txt(&x[2]), txt(&x[3]), day(&x[4]), money::money(num(&x[5])), format!("{place}-{}", state_name(&place)), money::pct(num(&x[7]))];
        for k in 0..4 {
            s[k] += num(&x[8 + k]);
            c.push(money::money(num(&x[8 + k])));
        }
        t.add(Link::Voucher(num(&x[0])), c);
    }
    let mut c = vec!["Total".to_string()];
    c.extend(vec![String::new(); 6]);
    c.extend(s.iter().map(|v| money::money(*v)));
    t.total(c);
    Ok(t)
}

fn hsn(db: &Db, f: &Filter) -> Res<Table> {
    let mut t = Table::new("HSN Summary", &[("Supply", false), ("HSN/SAC", false), ("Unit", false), ("Rate %", true), ("Qty", true), ("Taxable", true), ("CGST", true), ("SGST", true), ("IGST", true)]);
    let r = rows::<Val>(
        db,
        &format!("SELECT CASE WHEN a.gstin<>'' THEN 'B2B' ELSE 'B2C' END AS b,k.hsn,u.name,i.tax,sum(i.qty*{SIGNED}),sum(i.taxable*{SIGNED}),sum(i.cgst*{SIGNED}),sum(i.sgst*{SIGNED}),sum(i.igst*{SIGNED}),sum(i.qty_x*{SIGNED})
          FROM voucher v JOIN account a ON a.id=v.party_id JOIN voucher_item i ON i.voucher_id=v.id JOIN item k ON k.id=i.item_id JOIN unit u ON u.id=k.unit_id
          WHERE v.vtype IN('sales','sales_return') AND v.date BETWEEN ?1 AND ?2 GROUP BY b,k.hsn,u.id,i.tax ORDER BY b,k.hsn,i.tax"),
        params![money::iso(f.from), money::iso(f.to)],
        10,
    )?;
    for x in &r {
        let h = txt(&x[1]);
        let mut c = vec![txt(&x[0]), if h.is_empty() { "(HSN missing)".into() } else { h }, txt(&x[2]), money::pct(num(&x[3])), money::qty(money::whole(money::fine(num(&x[4]), num(&x[9]))))];
        c.extend((5..9).map(|i| money::money(num(&x[i]))));
        t.add(Link::None, c);
    }
    Ok(t)
}

fn plus(a: &mut [i64; 4], b: [i64; 4]) {
    a.iter_mut().zip(b).for_each(|(a, b)| *a += b);
}

pub struct SetOff {
    pub payable: [i64; 3],
    pub credit: [i64; 3],
    pub cash: [i64; 3],
    pub left: [i64; 3],
}

pub fn set_off(tax: [i64; 3], itc: [i64; 3]) -> SetOff {
    let payable: [i64; 3] = std::array::from_fn(|i| tax[i].max(0) + (-itc[i]).max(0));
    let mut left = itc.map(|x| x.max(0));
    let mut cash = payable;
    let mut spend = |from: usize, to: usize, most: i64| {
        let x = left[from].min(cash[to]).min(most);
        left[from] -= x;
        cash[to] -= x;
    };
    spend(0, 0, i64::MAX);
    for i in [1, 2] {
        spend(0, i, (payable[i] - itc[i].max(0)).max(0));
    }
    for (from, to) in [(0, 1), (0, 2), (1, 1), (2, 2), (1, 0), (2, 0)] {
        spend(from, to, i64::MAX);
    }
    SetOff { payable, credit: std::array::from_fn(|i| payable[i] - cash[i]), cash, left }
}

fn whole_period(f: &Filter) -> bool {
    let next = f.to + chrono::Duration::days(1);
    let months = (next.year() - f.from.year()) * 12 + next.month() as i32 - f.from.month() as i32;
    f.from.day() == 1 && next.day() == 1 && (months == 1 || (months == 3 && f.from.month() % 3 == 1))
}

fn gstr3b(db: &Db, f: &Filter) -> Res<Table> {
    let mut t = Table::new("GSTR-3B", &[("Particulars", false), ("Taxable Value", true), ("IGST", true), ("CGST", true), ("SGST", true)]);
    let r = rows::<Val>(
        db,
        &format!("SELECT v.vtype IN('sales','sales_return') AS sale,v.party_id,v.place,v.interstate,i.tax>0 AS taxed,
            CASE WHEN v.stype LIKE '%-Exempt' OR v.stype LIKE '%-Nil Rated' OR c.kind IN('exempt','nil') THEN 1 ELSE 0 END AS free,CASE WHEN k.hsn LIKE '99%' THEN 1 WHEN k.hsn='' THEN 2 ELSE 0 END AS service,
            sum(i.taxable*{SIGNED}),sum(i.igst*{SIGNED}),sum(i.cgst*{SIGNED}),sum(i.sgst*{SIGNED}),
            CASE WHEN v.stype LIKE 'SEZ-%' THEN 1 WHEN v.stype LIKE '%-RCM%' THEN 2 ELSE 0 END AS kind
          FROM voucher v JOIN voucher_item i ON i.voucher_id=v.id JOIN item k ON k.id=i.item_id LEFT JOIN tax_category c ON c.id=k.tax_category_id
          WHERE v.vtype IN('sales','sales_return','purchase','purchase_return') AND v.date BETWEEN ?1 AND ?2 GROUP BY sale,v.party_id,v.place,v.interstate,taxed,free,service,kind"),
        params![money::iso(f.from), money::iso(f.to)],
        12,
    )?;
    let parties: BTreeMap<i64, (bool, bool)> =
        db.accounts()?.into_iter().map(|a| (a.id, (!a.gstin.is_empty(), a.extra.get("Type of Dealer").is_some_and(|d| d == "Composition")))).collect();
    let zero = [0i64; 4];
    let (mut taxable, mut export, mut free, mut unsorted) = (zero, zero, zero, zero);
    let (mut goods, mut services, mut other, mut refused, mut in_unsorted) = (zero, zero, zero, zero, zero);
    let (mut goods_free, mut services_free, mut no_code, mut reverse) = (zero, zero, zero, zero);
    let mut inward = [zero; 2];
    let mut far: [BTreeMap<String, [i64; 4]>; 2] = Default::default();
    for x in &r {
        let v = [num(&x[7]), num(&x[8]), num(&x[9]), num(&x[10])];
        let (registered, composition) = parties.get(&num(&x[1])).copied().unwrap_or_default();
        let (place, inter, taxed, exempt, service) = (txt(&x[2]), num(&x[3]) == 1, num(&x[4]) == 1, num(&x[5]) == 1, num(&x[6]) == 1);
        let abroad = place == "96";
        if num(&x[0]) == 0 && abroad && num(&x[6]) == 2 {
            plus(&mut no_code, v);
        }
        let sale = num(&x[0]) == 1;
        let to = match (sale, abroad || (sale && num(&x[11]) == 1), taxed) {
            _ if !sale && num(&x[11]) == 2 => &mut reverse,
            (true, true, _) => &mut export,
            (true, false, true) => {
                if inter && (!registered || composition) {
                    plus(far[usize::from(registered)].entry(place).or_default(), v);
                }
                &mut taxable
            }
            (true, false, false) => if exempt { &mut free } else { &mut unsorted },
            (false, true, true) => if service { &mut services } else { &mut goods },
            (false, true, false) => if service { &mut services_free } else { &mut goods_free },
            (false, false, true) => if registered && !composition { &mut other } else { &mut refused },
            (false, false, false) => if exempt || composition { &mut inward[usize::from(!inter)] } else { &mut in_unsorted },
        };
        plus(to, v);
    }
    let line = |n: &str, v: [i64; 4]| {
        let mut c = vec![n.to_string()];
        c.extend(v.iter().map(|x| money::money(*x)));
        c
    };
    let only = |n: &str, value: bool, v: [i64; 4]| {
        let mut c = line(n, v);
        c.iter_mut().skip(1).enumerate().filter(|(i, _)| (*i == 0) != value).for_each(|(_, c)| c.clear());
        c
    };
    let head = |n: &str| only(n, true, zero).into_iter().enumerate().map(|(i, c)| if i == 0 { c } else { String::new() }).collect::<Vec<_>>();

    t.total(head("3.1  Outward supplies and inward supplies on reverse charge"));
    t.add(Link::None, line("(a) Outward taxable supplies (other than zero rated, nil rated and exempted)", taxable));
    t.add(Link::None, line("(b) Outward taxable supplies (zero rated)", export));
    t.add(Link::None, only("(c) Other outward supplies (nil rated, exempted)", true, free));
    t.add(Link::None, line("(d) Inward supplies (liable to reverse charge)", services));
    t.add(Link::None, only("(e) Non-GST outward supplies", true, zero));

    t.total(head("3.2  Inter-state supplies included in 3.1(a), by place of supply"));
    for (name, list) in ["Unregistered persons", "Composition taxable persons"].iter().zip(&far) {
        if list.is_empty() {
            t.add(Link::None, head(&format!("{name}: none")));
        }
        for (place, v) in list {
            let mut c = line(&format!("{name}: {place}-{}", state_name(place)), *v);
            c[3].clear();
            c[4].clear();
            t.add(Link::None, c);
        }
    }

    let mut itc = zero;
    [goods, services, other].into_iter().for_each(|v| plus(&mut itc, v));
    t.total(head("4  Eligible ITC"));
    for (n, v) in [("(A)(1) Import of goods", goods), ("(A)(2) Import of services", services), ("(A)(3) Inward supplies liable to reverse charge (other than 1 and 2)", zero), ("(A)(4) Inward supplies from ISD", zero), ("(A)(5) All other ITC", other), ("(B) ITC reversed", zero)] {
        t.add(Link::None, only(n, false, v));
    }
    t.total(only("(C) Net ITC available (A) - (B)", false, itc));

    t.total(head("5  Exempt, nil rated and non-GST inward supplies"));
    t.add(Link::None, only("From composition suppliers, exempt and nil rated: inter-state", true, inward[0]));
    t.add(Link::None, only("From composition suppliers, exempt and nil rated: intra-state", true, inward[1]));
    t.add(Link::None, only("Non-GST supply", true, zero));

    let due: [i64; 3] = std::array::from_fn(|i| taxable[i + 1] + export[i + 1]);
    let s = set_off(due, std::array::from_fn(|i| itc[i + 1]));
    let four = |v: [i64; 3]| [0, v[0], v[1], v[2]];
    t.total(head("6.1  Payment of tax (this period only, before any credit brought forward)"));
    t.add(Link::None, only("Tax payable", false, four(s.payable)));
    t.add(Link::None, only("Paid through ITC", false, four(s.credit)));
    t.add(Link::None, only("Reverse charge tax, payable in cash", false, services));
    t.total(only("To be paid in cash", false, four(std::array::from_fn(|i| s.cash[i] + services[i + 1].max(0)))));
    t.add(Link::None, only("ITC left to carry forward", false, four(s.left)));

    let below: [i64; 4] = std::array::from_fn(|i| if i == 0 { 0 } else { due[i - 1].min(0) + services[i].min(0) });
    let charges: i64 = db
        .conn
        .query_row(
            &format!("SELECT coalesce(sum(s.amount*{SIGNED}),0) FROM sundry s JOIN voucher v ON v.id=s.voucher_id JOIN bill_sundry b ON b.id=s.sundry_id JOIN account a ON a.id=b.account_id
              WHERE v.vtype IN('sales','sales_return') AND v.date BETWEEN ?1 AND ?2 AND s.amount>0 AND coalesce(a.sys,'') NOT IN('round','tcs')
                AND (s.before_tax=0 OR v.stype LIKE '%ItemWise' OR v.stype LIKE '%TaxIncl.')"),
            params![money::iso(f.from), money::iso(f.to)],
            |r| r.get(0),
        )
        .map_err(e2s)?;
    let mut notes: Vec<(String, [i64; 4])> = vec![];
    if db.company()?.gstin.is_empty() {
        notes.push(("Your company has no GSTIN, so this return does not apply until one is entered".into(), zero));
    }
    if !whole_period(f) {
        notes.push(("These dates are not one full month or quarter, so do not file from them".into(), zero));
    }
    for (n, v) in [
        ("Not included: 0% sales of items not marked Exempt or Nil Rated. Set the tax category, or add them to 3.1(e) if non-GST", unsorted),
        ("Not included: 0% purchases of items not marked Exempt or Nil Rated. Set the tax category, or add them to 5 if non-GST", in_unsorted),
        ("Not included: GST on purchases from suppliers without GSTIN or under composition. No ITC is allowed on it", refused),
        ("Not included: reverse charge purchases. Work out the tax, add it to 3.1(d) and 4(A), and pay it in cash", reverse),
        ("Not included: goods imported without IGST on the bill. Add the IGST paid at customs to 4(A)(1)", goods_free),
        ("Not included: services imported without IGST on the bill. Work out the IGST, add it to 3.1(d) and 4(A)(2), and pay it in cash", services_free),
        ("Taken as imported goods because the item has no HSN/SAC. If it is a service, enter its code starting with 99", no_code),
        ("Not included: freight and other charges added after tax on sales. These are normally taxable, so a MultiRate type may be needed", [charges, 0, 0, 0]),
        ("Below zero after returns, so not in 6.1. Carry this forward to the next return", below),
    ] {
        if v != zero {
            notes.push((n.into(), v));
        }
    }
    let mut hand = zero;
    for (i, h) in ["igst", "cgst", "sgst"].into_iter().enumerate() {
        let sum = "SELECT coalesce(sum(abs(e.amount)),0) FROM entry e JOIN voucher v ON v.id=e.voucher_id JOIN account a ON a.id=e.account_id
            WHERE a.sys IN(?1,?2) AND v.date BETWEEN ?3 AND ?4 AND v.vtype NOT IN('sales','purchase','sales_return','purchase_return')
              AND NOT (v.vtype='payment' AND a.sys=?1)";
        hand[i + 1] = db.conn.query_row(sum, params![format!("out_{h}"), format!("in_{h}"), money::iso(f.from), money::iso(f.to)], |r| r.get(0)).map_err(e2s)?;
    }
    if hand != zero {
        notes.push(("Not included: entries made by hand in GST accounts (journal, payment, credit or debit note). Ignore set-off entries".into(), hand));
    }
    if free[0] != 0 && itc != zero {
        notes.push(("You have exempt or nil rated sales, so part of the ITC may have to be reversed in 4(B)".into(), zero));
    }
    notes.push(("Add by hand if you have any: reverse charge purchases, cess, ITC reversed, interest and late fee".into(), zero));
    t.rows.insert(0, Row { cells: head(&format!("Read \"Check before filing\" at the end of this report: {} point(s)", notes.len())), bold: true, ..Default::default() });
    t.total(head("Check before filing"));
    for (n, v) in notes {
        let mut c = line(&n, v);
        c.iter_mut().skip(1).zip(v).filter(|(_, v)| *v == 0).for_each(|(c, _)| c.clear());
        t.add(Link::None, c);
    }
    Ok(t)
}

fn audit(db: &Db, f: &Filter) -> Res<Table> {
    let mut t = Table::new("Audit Trail", &[("When", false), ("Action", false), ("What", false), ("Detail", false)]);
    let r = rows::<Val>(db, "SELECT at,action,what,detail FROM audit WHERE substr(at,1,10) BETWEEN ?1 AND ?2 ORDER BY id DESC", [money::iso(f.from), money::iso(f.to)], 4)?;
    for x in &r {
        let mut cells: Vec<String> = x.iter().map(txt).collect();
        if let Some((day, time)) = cells[0].clone().split_once(' ') {
            cells[0] = format!("{} {time}", money::show_date(money::from_iso(day)));
        }
        t.add(Link::None, cells);
    }
    Ok(t)
}

pub fn run(db: &Db, report: Report, f: &Filter) -> Res<Table> {
    use Report::*;
    if f.from > f.to {
        return Err("The start date is after the end date".into());
    }
    let mut t = match report {
        BalanceSheet => balance_sheet(db, f),
        BalanceSheetV => balance_sheet(db, f).map(vertical),
        ProfitLossV => profit_loss(db, f).map(vertical),
        TrialGrouped => trial_grouped(db, f),
        OpeningTrial => opening_trial(db),
        AccMonthly | DailySummary | CashFlow => movement(db, f, report),
        AccSummary | UnmovedAccounts => acc_summary(db, f, report == UnmovedAccounts),
        AmountReceivable | AmountPayable => amounts(db, f, report == AmountReceivable),
        HighValue => voucher_list(db, f, None),
        Ratios => ratios(db, f),
        MasterStats | VoucherStats => statistics(db, f, report == VoucherStats),
        OpeningStock => opening_stock_list(db),
        StockGrouped | StockHsn | StockTax => stock_by(db, f, report),
        ItemSummary | NegativeStock | UnmovedItems => item_summary(db, f, report),
        ItemMonthly => item_monthly(db, f),
        ItemDayBook => item_day_book(db, f),
        ProfitLoss => profit_loss(db, f),
        TrialBalance => trial_balance(db, f),
        DayBook => day_book(db, f),
        Ledger => ledger(db, f),
        CashBook => cash_book(db, f),
        AgeingReceivable | AgeingPayable => ageing(db, f, report),
        BankAll | BankUncleared | BankCleared => bank_list(db, f, report),
        BankStatement => bank_statement(db, f),
        FifoReceivable | FifoReceivableSummary | FifoPayable | FifoPayableSummary => crate::fifo::run(db, f, report),
        FifoAgeReceivable | FifoAgeReceivableGroups | FifoAgePayable | FifoAgePayableGroups => crate::fifo::ageing(db, f, report),
        Receivable => bills(db, f, VType::Sales),
        Payable => bills(db, f, VType::Purchase),
        StockStatus => stock_status(db, f, false),
        StockLedger => stock_ledger(db, f),
        Reorder => stock_status(db, f, true),
        SalesRegister => register(db, f, true),
        PurchaseRegister => register(db, f, false),
        PendingOrders => pending(db, f),
        GstSummary => gst_summary(db, f),
        GstB2b | GstB2c | GstExport | GstNotes => gst_list(db, f, report),
        GstHsn => hsn(db, f),
        PriceList => price_list(db, f),
        CancelledNos => cancelled_numbers(db, f),
        BlankNos | DuplicateNos | MissingNos | UnsequencedNos => numbering(db, report, f),
        Gst3b => gstr3b(db, f),
        BatchStock | BatchExpiring => crate::batch::run(db, report, f),
        SerialStock | SerialHistory => crate::serial::run(db, report, f),
        AuditLog => audit(db, f),
        TdsDeductions => crate::tds::report(db, f),
        ProfitBills | ProfitParties | ProfitParty | ProfitItems | ProfitSold | ProfitItemBills => profit::run(db, report, f),
        _ => match crate::analysis::form(report) {
            Some(form) => crate::analysis::run(db, report, form, f),
            None => analysis(db, f, report),
        },
    }?;
    if report == PriceList || report.batch() || report.serial() || report.fifo() {
        return Ok(t);
    }
    let more = std::mem::take(&mut t.period);
    t.period = if report.point() { format!("As on {}", money::show_date(f.to)) } else { format!("{} to {}", money::show_date(f.from), money::show_date(f.to)) };
    if !more.is_empty() {
        t.period += &format!("      {more}");
    }
    Ok(t)
}
