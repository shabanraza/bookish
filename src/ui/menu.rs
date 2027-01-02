use crate::db::Simple;
use crate::reports::{Master, Report};
use crate::voucher::VType;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Add,
    Modify,
    List,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Master(Master, Op),
    Voucher(VType, Op),
    Report(Report),
    Company,
    Companies,
    Options,
    InvoiceSetup,
    SlipSetup,
    BackupSetup,
    Alarms,
    Counter,
    UserAdd,
    UserModify,
    UserList,
    Pdc,
    Fifo(bool),
    FifoAge(bool),
    Backup,
    Keys,
    BulkTax,
    Import(bool),
    Planned,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub depth: usize,
    pub name: String,
    pub act: Option<Act>,
    pub flag: &'static str,
}

pub const SECTIONS: [(&str, &str); 6] = [
    ("Administration (Ctrl + Alt + A)", ADMIN),
    ("Transactions (Ctrl + Alt + T)", TRANS),
    ("Display (Ctrl + Alt + D)", DISPLAY),
    ("Printing (Ctrl + Alt + P)", PRINTING),
    ("Help (Ctrl + Alt + H)", HELP),
    ("Favourites (Ctrl + Alt + F)", ""),
];

const ADMIN: &str = "
Masters
 Account @m:account
 Account Group @m:group
 Std. Narration @m:narration
 -
 Item @m:item
 Item Group @m:itemgroup
 Unit @m:unit
 Unit Conversion
 Material Centre @m:godown ?godown
 Bill Sundry @m:sundry
 Bill of Material @m:bom
 -
 Sale Type
 Purchase Type
 Tax Category @m:taxcategory
 TDS Category @m:tdscategory ?tds
 -
 Misc. Masters
  Discount Structure
  State
  Country
 -
 Bulk Updation
  Check/Update Party GSTIN/State
  Expense GST Details
  Item HSN/Tax Category @x:bulktax
  GST Rates in Tax Category
  Multiple Account Creation/Modification
  Multiple Item Creation/Modification
Company
 Create / Open Company @x:companies
 Modify Company Details @x:company
 Backup Data @x:backup
Configuration
 Features / Options @x:options
 Voucher Series @m:series
 Voucher Configuration @x:vchsetup
 Masters
 Hardware
 User Dash Board
 Party Dash Board
 Email
 WhatsApp / SMS API
 Backup Configuration @x:backupsetup
 -
 Invoice / Document Printing @x:invoicesetup
 Accounting Voucher Printing @x:slipsetup
 Columnar Reports
 Letters Text
 Labels Printing
 Report Header Printing
 Final Results Configuration
 -
 Warning Alarms @x:alarms
 Maximum Entries in Voucher
 Ageing Analysis Time Slabs
 Interest Calculation Slabs
 -
 Party-wise Item Filter
 Tag Bill Sundries Voucher-wise
 Tag Bill Sundry Values Party-wise
 -
 List of Holidays
Users
 Add @x:useradd
 Modify @x:usermodify
 List @x:userlist
Mobile App
 Configuration & Data Sync
Utilities
 Data Freezing @x:company
 Reference Management
 Send Email
 Send SMS
 Send Notification
 Offline E-Mail/SMS
 Customization
 Block Account/Item
 De-Activate Masters
 Mapping of Masters
Bulk Updations
 Update Bal. Sheet Stock
 Masters Synchronization
 Update Master Print Name
 Merge Masters
 Delete Unused Masters
 -
 Update Item Tax Category/HSN Code @x:bulktax
 Update Item Critical Levels
 Update Item Price/Discount
 Update Item Discount Structure
 -
 Bulk Voucher Creation/Modification
 Auto Generate Production Vouchers
 Bulk Payments
 Bulk Receipts
 -
 Copy Vouchers (Sales to Purchase)
 Voucher Replication
 Set Voucher as Template
Data Export Import
 Import Masters from Excel @x:import
 Data Export (XML)
 Data Import (XML)
 Import Vouchers from Excel
 Import Bank Statement
 Import Opening References from Excel @x:importrefs
Miscellaneous Data Entry
 Update Daily Message
 Transport Details
 Purchase Bill No./Date
 Regularize PDC @x:pdc
 Billing/Shipping Details
 Settlement Details
 Voucher Optional Fields
 HSN/SAC Description
 Opening Information";

const TRANS: &str = "
Sales Quotation @v:sales_quotation ?quotation
Sales Order @v:sales_order ?orders
Purchase Order @v:purchase_order ?orders
Sales Challan @v:sales_challan ?challan
Purchase Challan @v:purchase_challan ?challan
Sales @v:sales
Purchase @v:purchase
Sales Return (Cr. Note) @v:sales_return
Purchase Return (Dr. Note) @v:purchase_return
-
Payment @v:payment
Receipt @v:receipt
Journal @v:journal
Contra @v:contra
Dr. Note (w/o Items) @v:debit_note
Cr. Note (w/o Items) @v:credit_note
-
Production @v:production
Unassemble @v:unassemble
Stock Transfer @v:stock_transfer ?godown
Stock Journal @v:stock_journal
-
Mat. Issued to Party @v:material_issued
Mat. Rcvd. from Party @v:material_received
-
Physical Stock @v:physical_stock
-
GST Misc. Utilities";

const DISPLAY: &str = "
Final Results
 Balance Sheet
  Horizontal (Standard) @r:BalanceSheet
  Vertical (Standard) @r:BalanceSheetV
  Vertical (Configurable)
  Annexure Summary
 Profit & Loss A/c
  Horizontal (Standard) @r:ProfitLoss
  Vertical (Standard) @r:ProfitLossV
 Payment & Receipt A/c
 Income & Expenditure A/c
Trial Balance
 Closing Trial - Alphabetical @r:TrialBalance
 Closing Trial - Grouped @r:TrialGrouped
 Closing Trial - Hierarchical
 Opening Trial - Alphabetical @r:OpeningTrial
 Opening Trial - Grouped
 Opening Trial - Hierarchical
 -
 Opening Trial Mismatch from Prev. Year
Account Books
 Day Book @r:DayBook
 Account Ledger
  Account-Wise @r:Ledger
  Merged Accounts
 Cash/Bank Book
  Single Column @r:CashBook
  Multiple Column
  Bank Book (As per Clr. Date)
 Account Registers (Standard)
  Sales Register @r:SalesRegister
  Purchase Register @r:PurchaseRegister
  Sales Return Register @l:sales_return
  Purchase Return Register @l:purchase_return
  Payment Register @l:payment
  Receipt Register @l:receipt
  Journal Register @l:journal
  Contra Register @l:contra
  Dr. Note Register @l:debit_note
  Cr. Note Register @l:credit_note
 Account Registers (Columnar)
 Account Activity Report
 Party Day Book
Account Summary
 Daily Balances
 Daily Summary @r:DailySummary
 Monthly Summary @r:AccMonthly
 Consolidated Summary @r:AccSummary
 Transaction Summary @r:VoucherStats
 Min./Max. Cash/Bank Balances
 Account Ledger Comparison
 Settlement Summary
 Settlement Details
 Ledger Abstract
 Unmoved Accounts @r:UnmovedAccounts
 UnBilled Parties
 Highest Value Transactions @r:HighValue
 -
 Parties with Invalid PAN
 Party Turnover Details
 Cash/Credit Sales Summary
 Cash/Credit Purchase Summary
 Party Cash Summary
 Cash Against Invoices
Outstanding Analysis
 Amount Receivable @r:AmountReceivable
 Bills Receivable @r:Receivable
 Bills Receivable (FIFO Basis) @x:fifor
 Ageing (Receivables) @r:AgeingReceivable
 Ageing Receivables (FIFO Basis) @x:ager
 -
 Amount Payable @r:AmountPayable
 Bills Payable @r:Payable
 Bills Payable (FIFO Basis) @x:fifop
 Ageing (Payables) @r:AgeingPayable
 Ageing Payables (FIFO Basis) @x:agep
 -
 Bills Summary
 Bill-wise Statement
 Bill Reference Details
 On Account Entries
Interest Calculation
 Product Basis
 Mahajani
 Bills Receivable
 Bills Payable
Depreciation Chart
 As per Income Tax Act
Bank Reconciliation ?brs
 Show All Entries @r:BankAll
 Show Uncleared Entries @r:BankUncleared
 Show Cleared Entries @r:BankCleared
 Reconciliation Statement @r:BankStatement
-
My Dash Board
-
Stock Status
 Closing Stock - Alphabetical @r:StockStatus
 Closing Stock - Grouped @r:StockGrouped
 Closing Stock - Hierarchical
 Opening Stock - Alphabetical @r:OpeningStock
 Opening Stock - Grouped
 Opening Stock - Hierarchical
 -
 Stock Status (HSN Code-Wise) @r:StockHsn
 Stock Status (Tax Rate-Wise) @r:StockTax
Inventory Books
 Day Book @r:ItemDayBook
 Stock Ledger @r:StockLedger
 Inventory Registers (Standard)
  Production Register @l:production
  Unassemble Register @l:unassemble
  Stock Journal Register @l:stock_journal
  Mat. Issued Register @l:material_issued
  Mat. Received Register @l:material_received
  Physical Stock Register @l:physical_stock
 Inventory Registers (Columnar)
 Bill Sundry Ledger
 Item Day Book
Inventory Summary
 Daily Balances
 Daily Summary
 Monthly Summary @r:ItemMonthly
 Consolidated Summary @r:ItemSummary
 Transaction Summary
 Min./Max. Balances
 Check Negative Stock @r:NegativeStock
 Unmoved Items @r:UnmovedItems
 Item-wise Discount
 Item Critical Level @r:Reorder
 Stock Ageing (FIFO)
 Vendor Stock Details
 Pending Orders and Challans @r:PendingOrders
Batch-wise Reports ?batch
 Batch-wise Stock @r:BatchStock
 Expiring Batches @r:BatchExpiring
 Batch Reference Details
 Batch Ageing
 On Account Batch Entries
Sr. No.-wise Reports ?serial
 Item Serial No. Stock @r:SerialStock
 Item Serial No. History @r:SerialHistory
 Item Serial No. Ageing
 On Account Serial No. Entries
-
TDS Reports ?tds
 TDS Deduction Details (Non-Salary) @r:TdsDeductions
GST Reports
 GST Summary @r:GstSummary
 GST Returns
  GSTR-1 B2B @r:GstB2b
  GSTR-1 B2C @r:GstB2c
  GSTR-1 Exports @r:GstExport
  GSTR-1 Credit Notes @r:GstNotes
  GSTR-1 HSN Summary @r:GstHsn
  GSTR-2A/2B Matching
  GSTR-3B @r:Gst3b
 -
 GSTR-1 Dashboard
 GSTR-9 Dashboard
 -
 GST Registers
  GST Sales Register @r:SalesRegister
  GST Purchase Register @r:PurchaseRegister
 GST Other Reports
 GST Audit Reports
 -
 State GST Reports
-
MIS Reports
 Cash Flow @r:CashFlow
 Funds Flow
 Ratio Analysis @r:Ratios
 Profitability Reports
  Bill-wise @r:ProfitBills
  Party-wise @r:ProfitParties
  Item-wise @r:ProfitItems
  Reconcile Item-wise Gross Profit
 Multi Company Results
 Party Abstract
 Day End Report
Check List
 Masters Statistics @r:MasterStats
 Vouchers Statistics @r:VoucherStats
 Audit Trail @r:AuditLog
 List of Blocked Masters
 List of De-Activated Masters
 Voucher Numbering Reports
  Blank Voucher Nos. @r:BlankNos
  Duplicate Voucher Nos. @r:DuplicateNos
  Missing Voucher Nos. @r:MissingNos
  Unsequenced Voucher Nos. @r:UnsequencedNos
  Cancelled Voucher Nos. @r:CancelledNos
 Transactions on Holidays
Sales Analysis
 Item-wise @r:SalesByItem
 Party-wise @r:SalesByParty
 Item Group-wise @r:SalesByItemGroup
 Party Group-wise @r:SalesByPartyGroup
 -
 One Party - All Items @r:SalesPartyItems
 One Party - Group of Items @r:SalesOnePartyItemGroup
 One Party - All Item Groups @r:SalesOnePartyItemGroups
 One Party Group - All Items @r:SalesPartyGroupItems
 One Party Group - Group of Items @r:SalesPartyGroupItemGroup
 One Item - All Parties @r:SalesItemParties
 One Item - Group of Parties @r:SalesOneItemPartyGroup
 One Item - All Party Groups @r:SalesOneItemPartyGroups
 One Item Group - All Parties @r:SalesItemGroupParties
 One Item Group - Group of Parties @r:SalesItemGroupPartyGroup
Purchase Analysis
 Item-wise @r:PurcByItem
 Party-wise @r:PurcByParty
 Item Group-wise @r:PurcByItemGroup
 Party Group-wise @r:PurcByPartyGroup
 -
 One Party - All Items @r:PurcPartyItems
 One Party - Group of Items @r:PurcOnePartyItemGroup
 One Party - All Item Groups @r:PurcOnePartyItemGroups
 One Party Group - All Items @r:PurcPartyGroupItems
 One Party Group - Group of Items @r:PurcPartyGroupItemGroup
 One Item - All Parties @r:PurcItemParties
 One Item - Group of Parties @r:PurcOneItemPartyGroup
 One Item - All Party Groups @r:PurcOneItemPartyGroups
 One Item Group - All Parties @r:PurcItemGroupParties
 One Item Group - Group of Parties @r:PurcItemGroupPartyGroup
Issue-Receipt Analysis
 Item-wise
 Item Group-wise
Consumption Analysis
 Item-wise
 Item Group-wise
Item Receivable/Issuable
 Items Receivable
 Items Issuable
 Item Party Ledger
Production Reports
 Production Planning
 Production Variance
 Bill of Material Details @m1:bom
Query System
 Search Party @m1:account
 Query on Masters
 Query on Transactions
 Query on Items Balances
 Query on Accounts Balances
 Query on Bill Reference
 Query on Item Price
 Query on GSTIN
 Query on HSN/SAC Code";

const PRINTING: &str = "
Final Results
 Balance Sheet @r:BalanceSheet
 Profit & Loss A/c @r:ProfitLoss
Trial Balance @r:TrialBalance
Account Books
 Day Book @r:DayBook
 Account Ledger @r:Ledger
Outstanding Analysis
 Bills Receivable @r:Receivable
 Bills Payable @r:Payable
Stock Status @r:StockStatus
Inventory Books
 Stock Ledger @r:StockLedger
GST Reports
 GST Summary @r:GstSummary
-
Print Utilities
 Invoice / Documents @l:sales
 Inventory Vouchers
 Accounts Vouchers
 Items Label
 Accounts Label
 Price List @r:PriceList
 Deposit Slip
 RCM Tax Invoice";

const HELP: &str = "
Shortcut Keys @x:keys
System Information
Help Contents for GST
Training / Help Videos";

fn master(code: &str) -> Option<Master> {
    Some(match code {
        "account" => Master::Account,
        "group" => Master::AccountGroup,
        "item" => Master::Item,
        "sundry" => Master::Sundry,
        "bom" => Master::Bom,
        "series" => Master::Series,
        "taxcategory" => Master::TaxCategory,
        "tdscategory" => Master::TdsCategory,
        "narration" => Master::Simple(Simple::Narration),
        "itemgroup" => Master::Simple(Simple::ItemGroup),
        "unit" => Master::Simple(Simple::Unit),
        "godown" => Master::Simple(Simple::Godown),
        _ => return None,
    })
}

pub fn parse(text: &'static str) -> Result<Vec<Node>, String> {
    let lines: Vec<&'static str> = text.lines().filter(|l| !l.is_empty()).collect();
    let depth = |l: &str| l.len() - l.trim_start().len();
    let mut out = vec![];
    for (n, l) in lines.iter().enumerate() {
        let d = depth(l);
        let (body, flag) = l.trim().split_once(" ?").unwrap_or((l.trim(), ""));
        let (name, code) = body.split_once(" @").unwrap_or((body, ""));
        let bad = || format!("Unknown menu code {code}");
        let parent = lines.get(n + 1).is_some_and(|x| depth(x) > d);
        let mut node = Node { depth: d, name: if name == "-" { String::new() } else { name.into() }, act: None, flag };
        let kids: Vec<(Op, Act)> = match code.split_once(':') {
            Some(("m", c)) => {
                let m = master(c).ok_or_else(bad)?;
                [Op::Add, Op::Modify, Op::List].map(|o| (o, Act::Master(m, o))).to_vec()
            }
            Some(("v", c)) => {
                let v = VType::from_code(c)?;
                [Op::Add, Op::Modify, Op::List].map(|o| (o, Act::Voucher(v, o))).to_vec()
            }
            Some((k, c)) => {
                node.act = Some(match (k, c) {
                    ("m1", c) => Act::Master(master(c).ok_or_else(bad)?, Op::List),
                    ("l", c) => Act::Voucher(VType::from_code(c)?, Op::List),
                    ("r", c) => Act::Report(*Report::ALL.iter().find(|r| format!("{r:?}") == c).ok_or_else(bad)?),
                    ("x", "company") => Act::Company,
                    ("x", "companies") => Act::Companies,
                    ("x", "options") => Act::Options,
                    ("x", "invoicesetup") => Act::InvoiceSetup,
                    ("x", "slipsetup") => Act::SlipSetup,
                    ("x", "backup") => Act::Backup,
                    ("x", "backupsetup") => Act::BackupSetup,
                    ("x", "alarms") => Act::Alarms,
                    ("x", "vchsetup") => Act::Counter,
                    ("x", "useradd") => Act::UserAdd,
                    ("x", "usermodify") => Act::UserModify,
                    ("x", "userlist") => Act::UserList,
                    ("x", "pdc") => Act::Pdc,
                    ("x", "fifor") => Act::Fifo(true),
                    ("x", "fifop") => Act::Fifo(false),
                    ("x", "ager") => Act::FifoAge(true),
                    ("x", "agep") => Act::FifoAge(false),
                    ("x", "keys") => Act::Keys,
                    ("x", "bulktax") => Act::BulkTax,
                    ("x", "import") => Act::Import(false),
                    ("x", "importrefs") => Act::Import(true),
                    _ => return Err(bad()),
                });
                vec![]
            }
            None => {
                if !parent && !node.name.is_empty() {
                    node.act = Some(Act::Planned);
                }
                vec![]
            }
        };
        out.push(node);
        for (o, a) in kids {
            out.push(Node { depth: d + 1, name: format!("{o:?}"), act: Some(a), flag: "" });
        }
    }
    Ok(out)
}

pub fn checklist() -> Result<String, String> {
    let (mut body, mut done, mut left) = (String::new(), 0, 0);
    for (title, text) in SECTIONS.iter().filter(|s| !s.1.is_empty()) {
        body += &format!("\n## {}\n\n", title.split(" (").next().unwrap_or(title));
        for n in parse(text)? {
            if n.name.is_empty() {
                continue;
            }
            let mark = match n.act {
                None => "",
                Some(Act::Planned) => {
                    left += 1;
                    "[ ] "
                }
                Some(_) => {
                    done += 1;
                    "[x] "
                }
            };
            body += &format!("{}- {mark}{}{}\n", "  ".repeat(n.depth), n.name, if n.flag.is_empty() { "" } else { " (turn on in Features / Options)" });
        }
    }
    Ok(format!(
        "# Feature checklist\n\nMade from the app's own menu by `cargo run -- --checklist`. A tick means the menu entry opens a working screen. It does not mean every field or option of the reference product is there; see README.md for those gaps.\n\nWorking menu entries: {done}. Not built yet: {left}.\n{body}"
    ))
}
