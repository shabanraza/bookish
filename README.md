# Bookish `only 10 MB`

Offline billing, accounting, GST and stock for Windows. Open source, written in Rust.

Keyboard-first offline software, made for fast entry without reaching for the mouse. It is early: see [Not there yet](#not-there-yet) for what it cannot do.

**[Download for Windows](https://github.com/shabanraza/bookish/releases/latest)**

Bookish is an early version. It is not a complete ERP: read [Not there yet](#not-there-yet) before relying on it, keep backups, and have an accountant check GST figures before filing.

![Sales voucher](docs/sales.png)

## What it does

- Sales, purchase and return bills with GST, plus payments, receipts, journals, contra and debit or credit notes.
- Items and stock with units, groups, material centres, batches and expiry, serial numbers, price lists and bills of material.
- Orders, challans and quotations.
- Ledgers, trial balance, balance sheet, outstanding and stock reports, GST summaries and GSTR-3B figures.
- TDS on expenses (non-salary): categories and rates, deduction from journals, deposit with challan details and a deduction report. Switch it on in Features / Options.
- Counter billing for sales: switch it on in Administration, Configuration, Voucher Configuration. A new bill then starts with the party filled in, and each item goes in at quantity 1 with the cursor on the next line.
- A cancelled bill or voucher can still be printed (Alt+P): it carries a large CANCELLED stamp, the number, date, party and reason, with no items or amounts.
- Bills Receivable and Payable (FIFO): payments are counted against the oldest bills first.
- Ageing of receivables and payables (FIFO), in 30 day columns, party wise or group wise.
- Post-dated cheques: mark a payment or receipt as PDC; it stays out of the accounts until you regularize it. Switch it on under Features / Options.
- Users and passwords: a super user, other users with their own rights, and a login when the company is opened. This controls what is done inside the app; the company file itself is not encrypted.
- Transport details on a sales bill: after you answer Yes to saving, enter the transporter, GR/RR number and date, vehicle number, station and PIN code; they print on the bill. Press F2 to leave them blank, or switch the window off in Administration, Configuration, Voucher Configuration.
- Bank reconciliation, Excel import of accounts, items and opening bills, printed bills with QR code and logo, and backups.
- Keyboard-first: menus and shortcut keys for fast entry, with mouse support.

Your data stays on your computer.

![Menu](docs/menu.png)

## Small and quick

- One program file of about 10 MB, with no installer.
- The window appears in under a quarter of a second, and the app uses about 160 MB of memory just after starting.

Measured on version 0.1.0 with no company open, over 7 starts on a laptop with an Intel Core i5-1155G7 and 8 GB of RAM. Your computer may differ.

## Install

1. Open the [latest release](https://github.com/shabanraza/bookish/releases/latest) and download `Bookish.exe`.
2. Double-click it. There is no installer and nothing else to install.
3. The program is not code-signed, so Windows may show "Windows protected your PC". Choose **More info**, then **Run anyway**, only if you downloaded it from this page.

First start: press **N**, enter the company name, state and GSTIN, then **F2**. After that, Alt+F1 adds an account, Alt+F2 an item and Alt+F8 a sales bill. **F1** lists every shortcut.

## Where your data is

`Documents\Bookish`, one `.db` file per company. Nothing is sent anywhere. Set `BOOKISH_DIR` to use another folder. If you used the app while it was called Easy Accounting, your companies stay in `Documents\Easy Accounting` and are found there.

- `Backups`: checked copies made from Administration > Company > Backup Data, and when you close a company or the app. Press **B** on the company list to choose one. Restoring makes a separate company file, so it never overwrites the current one.
- Administration > Configuration > Backup Configuration sets a folder for each weekday (for example a USB drive) and whether to ask when closing. If a folder cannot be used that day, the backup goes to `Backups` and the app says so. Old backups are never deleted, and folders you used earlier are still searched when you restore. On a new computer, copy a backup file into `Backups` to restore it.
- Administration > Configuration > Warning Alarms sets what happens for negative stock, stock below an item's Minimum or Reorder Level, a price below the minimum or above MRP, late bills and a blank HSN: No Action, Warning Only or Don't Allow. Don't Allow only warns until the Superuser line is N.
- `Print` and `Exports`: printed bills and reports (open in the browser, then print or save as PDF) and CSV files.

## Not there yet

Menu entries that are not built yet say so when you open them. Gaps inside screens that do work:

- No users or passwords.
- TDS covers non-salary deduction only: no TCS, e-TDS details, lower deduction certificates, Form 140 or audit reports.
- Serial numbers cannot be entered as opening stock, or on challans, stock journals, production or stock transfers. Serial ageing and on-account reports are not built.
- Only some batch-wise reports are built.
- A voucher that other vouchers use (a bill with a receipt against it, an order with a bill) cannot be cancelled until those are changed. A cancelled voucher cannot be printed.
- Names in Hindi and other Indian scripts use a Windows font (Nirmala UI or Mangal). Screens may show joined letters and vowel signs imperfectly, while printed bills are right.
- A line can use only the item's main unit or its alternate unit. There are no packaging units, and the unit of an item without an alternate unit cannot be changed on a line.
- On ItemWise and Tax Inclusive bills, Discount and Freight come after tax and do not change GST. Use a MultiRate type when a discount or freight should change the taxable value. A sundry cannot have its own GST rate or HSN code.
- A partial return keeps the bill sundry amounts it started with when you change the quantity afterwards. Check them before saving.
- The cost of a made item is worked out when the voucher is saved. Entering earlier purchases later does not change it; clear the price and save again.
- Purchase returns saved by an older version do not reduce stock cost until opened and saved again.
- GST Summary "Other entries" includes every journal or payment posted to a GST account, so paying GST to the government shows there too.
- Credit and debit notes without items do not work out GST and are not in the GSTR-1 lists. Tax posted by hand to a GST account shows in GST Summary only.
- Tax is rounded on each item line, first to three decimals and then to two.
- Voucher numbers are automatic, or typed when the series has Numbering Type Manual. The type Not Required is not built. A typed number can have up to 16 letters, digits, / or -, and a repeated number is looked for within the same voucher type and financial year.
- Item-wise tax shows in the side panel. There is no per-line tax box.
- An advance is used up from the sales or purchase bill, or in a journal. A sales or purchase return can only settle its own original bill, not an opening bill.
- Excel import adds new accounts, items and opening bills. It never changes ones already in the company, except that it fills the opening balance of a built-in account such as Cash while that is still zero. Account groups must exist first; new units and item groups are added.
- Excel import reads .xlsx and .csv files. An old .xls file has to be saved as .xlsx first. Dates typed as text must be day first, such as 15-03-2026.
- Vouchers and bank statements cannot be imported from Excel yet.
- Bank Reconciliation: cheques from before the books start that the bank has not cleared yet are entered while saving the bank account. They do not change its opening balance.
- GST lists use the party's present GSTIN, not the one on the day of the bill.
- GST Summary splits 0% supplies into exempt and nil rated by the sale type, or else by the item's present tax category. Saved bills do not keep the category, so changing it moves older bills between these lines.
- GSTR-3B shows the figures to type into the portal for one period. It starts with no credit brought forward, has no cess, reverse charge purchases or ITC reversal, and names anything it left out under "Check before filing". An imported item whose code starts with 99 is taken as a service.
- GST screens are working lists, not files for the GST portal. Have an accountant check returns before filing.
- Payroll, e-invoice, e-way bill, the mobile app and add-ons are not started.

## Alternate units

Tick "Alternate Unit of Items" in Features / Options. Each item can then have a second unit and a conversion factor, and each voucher line can be entered in either. Stock is always kept in the main unit, and Stock Status can also show it in the alternate unit, in both, or as for example 10 Dozen + 10 Pcs.

- When a price is entered for one unit only, the price of the other is worked out and rounded to paise. At 115.00 a dozen a piece is 9.58, so 12 pieces make 114.96. Choose Both Unit to type both prices.
- Prefer the Con. Type that makes the factor a whole number (12 Pcs./Dozen). 0.083 Dozen/Pcs. is not exactly one twelfth.
- Once an item with an alternate unit is used in a voucher, its units, factor and Con. Type cannot be changed.
- Opening stock, critical levels, physical stock, bills of material and the other stock reports use the main unit.
- When an order or challan is picked up and what is left does not fit its unit (one dozen less one piece), the line comes in the other unit.
- Switching the feature off keeps the units on saved bills.
- A company file opened by this version cannot be opened by an older one. A copy from before the upgrade is kept in `Backups`.

## Serial numbers

Set "Serial No.-wise Details" to Y in Features / Options and set the item to Serial No.-wise Details. Purchase and sales return lines then ask for one serial number for each unit, sales and purchase return lines ask you to tick the numbers going out, and Display > Sr. No.-wise Reports lists the numbers in stock and the history of one number.

- One serial number is one of the item's main unit, so the quantity has to be whole. A line in the alternate unit needs as many numbers as its main quantity.
- A number already in stock cannot be received again. An edit, delete or cancel that would leave a sold number without its purchase is refused.
- Of the settings, only Enforce Full Qty Allocation and Sr.No. Adjustment W/O Sr. No. Stock work. Warranty, description, installation, sales price, MRP, image, alternate unit detail, adjustment mode, carrying negative numbers forward and Automatic Numbering are not built.
- Opening stock has no serial numbers, so it cannot be sold by number. Serial numbers are not printed on bills.
- Stock journal, production, unassemble, stock transfer, material issued and received, challans and physical stock do not ask for serial numbers, so serial stock can differ from item stock after them.
- Serial stock is for the whole company, not for each material centre.

## Batch-wise details

Tick "Batch-wise Details" in Features / Options and set the item to Batch-wise Details. Purchase, sales and return lines of that item then ask for the batch number and the manufacturing and expiry dates, and Display > Batch-wise Reports lists batch stock and expiring batches.

- Stock journal, production, unassemble, stock transfer, material issued and received, challans and physical stock do not ask for batches, so batch stock can differ from item stock after them.
- Opening stock has no batches. Selling it means typing a batch number, which warns that the batch is going negative.
- Items added by Excel import are not batch-wise until you switch it on for them.
- Deleting or reducing a purchase whose batch has been sold is not warned about.
- Batch stock is for the whole company, not for each material centre.

## Price lists

Tick "Multiple Price List for Items (Sales)" or "(Purchase)" in Features / Options. Saving an item then asks for its prices in the categories A to Z, and each customer or supplier can be given a sale and a purchase category at the end of the account form.

- A new line takes the party's category price for its unit. If that is blank, it takes the item's own price.
- When you change the party on a bill and the category differs, the app asks "Update prices of all items according to the new price category ?" Yes is selected; Esc keeps the prices. With Yes, a party without a category gets the item's own price, and a line stays as it is when the new category has no price for that item.
- Saved bills are not priced again.
- The Discount (%) of a category goes on the bill line by itself. A category with only a discount gives it on the item's own price. MRP of a category is stored and shown, but bills do not use it.
- A new line in the second unit uses the category's price for that unit. If that is blank it is worked out from the category's main price (9.00 a piece is 108.00 a dozen). When the party is changed with Yes, a blank one uses the item's own price for that unit instead.
- Menu > Printing > Print Utilities > Price List shows each item's own price beside one category.

## For developers

`bash dev.sh test`, `bash dev.sh clippy --all-targets`, `bash dev.sh run -- --checklist` (rewrites `CHECKLIST.md`).

## Build from source

You need [Rust](https://rustup.rs) and a C compiler (SQLite is built from source). Releases are built on Windows with the `x86_64-pc-windows-gnu` toolchain.

```
cargo build --release
```

The program is `target/release/Bookish.exe`.

Run the tests with:

```
cargo test
```

## Contributing

Bug reports and pull requests are welcome. Add a test that fails without your change. For screen changes, write it in `tests/ui.rs`, which clicks by the visible text.

## License

[MIT](LICENSE). Licences of the libraries and fonts built into the program are in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). Bookish is not affiliated with any other accounting product.
