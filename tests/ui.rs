use bookish::db::{Account, AltUnit, Db, Item, Level};
use bookish::reports::Master;
use bookish::ui::{menu::{Act, Op}, Cmd};
use bookish::reports::{self, Filter, Report};
use bookish::ui::{forms, sheet::*, App, Screen};
use bookish::voucher::{self, VType};
use eframe::egui::{self, Event, Key, Modifiers, RawInput};

struct Drive {
    app: App,
    ctx: egui::Context,
    dir: std::path::PathBuf,
    size: egui::Vec2,
}

impl Drop for Drive {
    fn drop(&mut self) {
        self.app.stack.clear();
        self.app.db = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Drive {
    fn new() -> Drive {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("bookish-ui-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = App::new(dir.clone(), chrono::NaiveDate::from_ymd_opt(2026, 4, 1).unwrap()).unwrap();
        app.quiet = true;
        let mut d = Drive { app, ctx: egui::Context::default(), dir, size: egui::vec2(1366.0, 768.0) };
        d.frame(vec![], Modifiers::NONE);
        d
    }
    fn frame(&mut self, events: Vec<Event>, modifiers: Modifiers) {
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)), events, modifiers, focused: true, ..Default::default() };
        let app = &mut self.app;
        let _ = self.ctx.run(input, |c| app.ui(c));
    }
    fn press(&mut self, key: Key, m: Modifiers) {
        for pressed in [true, false] {
            self.frame(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers: m }], m);
        }
    }
    fn key(&mut self, k: Key) {
        self.press(k, Modifiers::NONE);
    }
    fn done(&mut self) {
        let listed = |a: &App| matches!(a.stack.last(), Some(Screen::Sheet(s)) if matches!((&s.what, s.pos), (What::Voucher(_), Pos::Cell(0, ..)) if s.grids.len() > 1));
        if self.app.dlg.is_none() && listed(&self.app) {
            self.key(Key::F2);
        }
        self.key(Key::F2);
    }
    fn text(&mut self, t: &str) {
        for c in t.chars() {
            let mut ev = vec![];
            if let Some(key) = Key::from_name(&c.to_ascii_uppercase().to_string()) {
                ev.push(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
            }
            ev.push(Event::Text(c.to_string()));
            self.frame(ev, Modifiers::NONE);
        }
    }
    /// Types each value and presses Enter; an empty value is a bare Enter.
    fn fill(&mut self, v: &[&str]) {
        for t in v {
            self.text(t);
            self.key(Key::Enter);
        }
    }
    fn sheet(&self) -> &Sheet {
        match self.app.stack.last() {
            Some(Screen::Sheet(s)) => s,
            _ => panic!("no entry screen on top; message: {}", self.app.msg),
        }
    }
    fn at(&self) -> String {
        let s = self.sheet();
        match s.pos {
            Pos::Head(i) => s.head[i].key.into(),
            Pos::Cell(g, r, c) => format!("{g}:{r}:{c}"),
        }
    }
    fn dialog(&self) -> String {
        self.app.dlg.as_ref().map_or(format!("none; message: {}", self.app.msg), |d| d.text.clone())
    }
    fn company() -> Drive {
        let mut d = Drive::new();
        d.key(Key::N);
        d.fill(&["test traders", "1 main road", "uttar p"]);
        assert_eq!(d.at(), "gstin");
        d.key(Key::F2);
        assert_eq!(d.dialog(), "Create this company ?");
        d.key(Key::Enter);
        assert!(d.app.db.is_some(), "{}", d.app.msg);
        for series in 0..20 {
            d.app.db.as_mut().unwrap().set_asks_transport(series, false).unwrap();
        }
        d
    }
    fn party(&mut self, name: &str, group: &str) {
        self.press(Key::F1, Modifiers::ALT);
        self.fill(&[name, "", "", group]);
        self.key(Key::F2);
        self.key(Key::Enter);
        assert!(self.app.msg.ends_with("saved"), "{}", self.app.msg);
        self.key(Key::Escape);
        self.key(Key::Enter);
        assert!(self.app.stack.is_empty());
    }
    fn item(&mut self) {
        self.press(Key::F2, Modifiers::ALT);
        self.fill(&["sample item", "", "", "", "pcs", "10", "1000", "gst 18"]);
        assert_eq!(self.at(), "hsn", "{}", self.app.msg);
        self.fill(&["8471", "150", "100"]);
        self.key(Key::F2);
        self.key(Key::Enter);
        assert!(self.app.msg.ends_with("saved"), "{}", self.app.msg);
        self.key(Key::Escape);
        self.key(Key::Enter);
    }
    fn sale(&mut self) {
        self.press(Key::F8, Modifiers::ALT);
        assert_eq!(self.at(), "date");
        self.fill(&["", "", "sample c", "", "sample i"]);
        assert_eq!(self.at(), "0:0:1", "{}", self.app.msg);
        self.fill(&["4"]);
        assert_eq!(self.sheet().what, What::Price, "{}", self.app.msg);
        self.fill(&["", "10"]);
        assert_eq!(self.at(), "0:1:0", "{}", self.app.msg);
    }
}

#[test]
fn a_bill_a_receipt_and_reports_by_keyboard_alone() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    let s = d.sheet();
    assert_eq!(s.grids[0].rows[0].c[3].t, "135.00");
    assert_eq!(s.grids[1].foot[1].1, "637.20");
    d.done();
    assert_eq!(d.sheet().what, What::Due, "{}", d.app.msg);
    d.done();
    assert!(d.dialog().contains("Save this voucher ?"), "{}", d.dialog());
    d.key(Key::Enter);
    assert_eq!(d.dialog(), "Print Sales voucher ?");
    d.key(Key::Enter);
    let html = std::fs::read_to_string(&d.app.last_file).unwrap();
    assert!(html.contains("637.20"));
    assert_eq!((d.at(), d.sheet().id), ("date".into(), 0));
    d.key(Key::Escape);
    d.key(Key::Enter);

    d.press(Key::F6, Modifiers::ALT);
    d.fill(&["", "cash", "", "sample c", "300"]);
    assert!(matches!(d.sheet().what, What::Bills(30000)), "{}", d.app.msg);
    d.key(Key::Enter);
    d.key(Key::Enter);
    d.done();
    assert_eq!(d.at(), "0:0:2", "{}", d.app.msg);
    d.done();
    d.key(Key::Enter);
    assert!(d.app.msg.contains("saved"), "{}", d.app.msg);
    d.key(Key::Escape);
    d.key(Key::Enter);

    let db = d.app.db.as_ref().unwrap();
    let party = db.accounts().unwrap().into_iter().find(|a| a.name == "Sample customer").unwrap();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 4, 1).unwrap();
    let open = voucher::pending_bills(db, party.id, VType::Sales, 0, day).unwrap();
    assert_eq!(open[0].pending, 33720);

    d.press(Key::B, Modifiers::ALT);
    d.done();
    assert!(matches!(d.app.stack.last(), Some(Screen::Tab(t)) if !t.table.rows.is_empty()), "{}", d.app.msg);
    d.key(Key::E);
    assert!(d.app.last_file.extension().is_some_and(|e| e == "csv"), "{}", d.app.msg);
    d.key(Key::Escape);
    assert!(matches!(d.sheet().what, What::Report(_)));
}

#[test]
fn a_new_party_can_be_added_from_inside_a_bill() {
    let mut d = Drive::company();
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", ""]);
    assert_eq!(d.at(), "party");
    d.text("walk in");
    d.key(Key::F3);
    assert_eq!((d.sheet().text("name"), d.at().as_str()), ("Walk in", "name"));
    d.fill(&["", "", "", "sundry d"]);
    d.key(Key::F2);
    d.key(Key::Enter);
    assert_eq!(d.sheet().text("party"), "Walk in", "{}", d.app.msg);
    assert_eq!(d.at(), "narr");
}

#[test]
fn journal_balances_itself_and_saves_on_enter() {
    let mut d = Drive::company();
    d.party("landlord", "sundry c");
    d.press(Key::F1, Modifiers::ALT);
    d.fill(&["rent", "", "", "expenses (ind"]);
    d.key(Key::F2);
    d.key(Key::Enter);
    d.key(Key::Escape);
    d.key(Key::Enter);
    d.press(Key::F7, Modifiers::ALT);
    d.fill(&["", "", "d", "rent", "500", ""]);
    assert_eq!(d.at(), "0:1:0", "{}", d.app.msg);
    d.fill(&["c", "landlord"]);
    assert_eq!(d.sheet().grids[0].rows[1].c[3].t, "500.00");
    d.fill(&["", "", "", ""]);
    d.key(Key::Enter);
    assert!(d.dialog().contains("Save this voucher ?"), "{} at {}", d.dialog(), d.at());
    d.key(Key::Enter);
    assert!(d.app.msg.contains("Journal voucher"), "{}", d.app.msg);
}

#[test]
fn leaving_a_changed_bill_asks_with_no_selected() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.key(Key::Escape);
    assert_eq!(d.app.dlg.as_ref().unwrap().sel, 0);
    d.key(Key::N);
    d.fill(&["", "", "sample c", "", "sample i"]);
    d.key(Key::Escape);
    assert_eq!(d.app.dlg.as_ref().unwrap().sel, 1);
    d.key(Key::Enter);
    assert_eq!(d.sheet().text("party"), "Sample customer");
}

#[test]
fn a_saved_bill_opens_for_change_and_deletes_only_on_yes() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    d.done();
    d.done();
    d.key(Key::Enter);
    d.key(Key::N);
    d.key(Key::F5);
    d.key(Key::Enter);
    assert!(d.sheet().id > 0, "{}", d.app.msg);
    assert_eq!(d.sheet().grids[1].foot[1].1, "637.20");
    d.key(Key::F8);
    assert!(d.dialog().starts_with("Delete"));
    d.key(Key::Enter);
    assert!(d.sheet().id > 0);
    d.key(Key::F8);
    d.key(Key::Y);
    assert_eq!(d.app.msg, "Deleted");
}

#[test]
fn every_menu_entry_opens_without_an_error() {
    use bookish::ui::menu::{self, Act};
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.party("main bank", "bank acc");
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.key(Key::Escape);
    d.key(Key::Enter);
    let mut n = 0;
    for (_, body) in menu::SECTIONS {
        for node in menu::parse(body).unwrap() {
            let Some(a) = node.act else { continue };
            if matches!(a, Act::Planned | Act::Backup | Act::UserAdd | Act::UserList) {
                continue;
            }
            d.app.msg.clear();
            d.app.stack.clear();
            d.app.run(vec![bookish::ui::Cmd::Act(a)]);
            d.frame(vec![], Modifiers::NONE);
            assert!(!d.app.stack.is_empty() && d.app.msg.is_empty(), "{}: {}", node.name, d.app.msg);
            if matches!(a, Act::Report(_)) {
                while matches!(d.app.stack.last(), Some(Screen::Sheet(s)) if matches!(s.what, What::Pick(_))) {
                    d.key(Key::F2);
                }
                for f in ["account", "item"] {
                    if d.sheet().f(f).is_some_and(|x| x.id == 0) {
                        while d.at() != f {
                            d.key(Key::Enter);
                        }
                        d.fill(&[if a == Act::Report(Report::CashBook) { "cas" } else { "sample" }]);
                    }
                }
                d.key(Key::F2);
                assert!(matches!(d.app.stack.last(), Some(Screen::Tab(_))), "{}: {}", node.name, d.app.msg);
            }
            n += 1;
        }
    }
    assert!(n > 100, "only {n} entries work");
}

#[test]
fn balance_sheet_agrees_after_keyboard_entries() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    d.key(Key::F2);
    d.key(Key::F2);
    d.key(Key::Enter);
    let db = d.app.db.as_ref().unwrap();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 4, 1).unwrap();
    let f = Filter { from: day, to: day, account: 0, item: 0, stock: true, bank: Default::default(), show: Default::default(), prices: Default::default(), numbers: Default::default(), profit: Default::default(), analysis: Default::default() };
    let t = reports::run(db, Report::BalanceSheet, &f).unwrap();
    let last = t.rows.last().unwrap();
    let nums: Vec<&String> = last.cells.iter().filter(|c| c.contains('.')).collect();
    assert_eq!(nums[0], nums[1], "{:?}", last.cells);
}

#[test]
fn the_menu_never_opens_an_entry_that_is_switched_off() {
    let mut d = Drive::company();
    d.press(Key::T, Modifiers { alt: true, ctrl: true, command: true, ..Default::default() });
    d.key(Key::Enter);
    d.key(Key::Enter);
    assert_eq!(d.sheet().what, What::Voucher(VType::Sales));
    assert_eq!(d.sheet().next_no, "1/2026-27");
}

#[test]
fn a_voucher_series_is_made_and_used_by_keyboard() {
    use bookish::reports::Master;
    use bookish::ui::{menu::{Act, Op}, Cmd};
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.app.run(vec![Cmd::Act(Act::Master(Master::Series, Op::Add))]);
    assert_eq!(d.at(), "vtype");
    d.fill(&["", "export", "", "ex/", "/{fy}", "5"]);
    d.text("3");
    d.key(Key::Enter);
    assert!(d.sheet().text("sample").starts_with("EX/005/"), "{}", d.sheet().text("sample"));
    assert_eq!(d.sheet().text("restart"), "Restarts at 1 every 1 April");
    assert_eq!(d.dialog(), "Save this master ?");
    d.key(Key::Enter);
    assert!(d.app.msg.ends_with("saved"), "{}", d.app.msg);
    d.key(Key::Escape);
    d.key(Key::Enter);

    d.press(Key::F8, Modifiers::ALT);
    assert_eq!((d.at(), d.sheet().text("series")), ("series".into(), "Main"));
    assert_eq!(d.sheet().next_no, "1/2026-27");
    d.fill(&["exp"]);
    assert_eq!((d.at().as_str(), d.sheet().next_no.as_str()), ("date", "EX/005/2026-27"), "{}", d.app.msg);
    d.fill(&["", "", "sample c", "", "sample i", "4", "", ""]);
    d.done();
    d.done();
    d.key(Key::Enter);
    assert!(d.app.msg.contains("EX/005/2026-27"), "{}", d.app.msg);
    d.key(Key::N);
    assert_eq!((d.at(), d.sheet().text("series")), ("series".into(), "Export"));
    assert_eq!(d.sheet().next_no, "EX/006/2026-27");
    d.fill(&[""]);
    assert_eq!(d.at(), "date");
    d.key(Key::ArrowUp);
    d.text("shop");
    d.key(Key::F3);
    assert_eq!((d.at().as_str(), d.sheet().text("vtype"), d.sheet().text("name")), ("name", "Sales", "Shop"), "{}", d.app.msg);
    assert_eq!(d.sheet().f("vtype").unwrap().k, K::Show);
    d.key(Key::ArrowUp);
    assert_eq!(d.at(), "name");
    d.fill(&["", "", "s/"]);
    assert_eq!(d.sheet().text("restart"), "Carries on every year");
    d.done();
    d.key(Key::Enter);
    assert_eq!((d.sheet().text("series"), d.sheet().next_no.as_str()), ("Shop", "S/1"), "{}", d.app.msg);

    d.key(Key::Escape);
    d.key(Key::Enter);
    d.press(Key::F8, Modifiers::ALT);
    assert_eq!(d.sheet().text("series"), "Export");
    d.key(Key::PageUp);
    assert_eq!((d.at().as_str(), d.sheet().text("series"), d.sheet().text("no")), ("date", "Export", "EX/005/2026-27"), "{}", d.app.msg);
}

#[test]
fn tax_categories_are_added_from_an_item_and_changed_in_bulk() {
    use bookish::ui::{menu::Act, Cmd};
    let mut d = Drive::company();
    d.press(Key::F2, Modifiers::ALT);
    d.fill(&["sample item", "", "", "", "pcs", "10", "1000"]);
    assert_eq!((d.at(), d.sheet().text("tax")), ("tax".into(), "None"));
    d.text("gst 12");
    d.key(Key::F3);
    assert_eq!((d.sheet().text("name"), d.at().as_str()), ("Gst 12", "name"), "{}", d.app.msg);
    d.fill(&["", "exempt"]);
    assert!(d.sheet().f("rate").unwrap().off);
    assert_eq!(d.dialog(), "Save this master ?");
    d.key(Key::N);
    d.fill(&["taxable", "12"]);
    assert_eq!(d.dialog(), "Save this master ?");
    d.key(Key::Enter);
    assert_eq!((d.at(), d.sheet().text("tax")), ("hsn".into(), "Gst 12"), "{}", d.app.msg);
    d.fill(&["8471", "150", "100"]);
    d.key(Key::F2);
    d.key(Key::Enter);
    assert!(d.app.msg.ends_with("saved"), "{}", d.app.msg);
    assert_eq!(d.app.db.as_ref().unwrap().items().unwrap()[0].tax, 1200);
    d.app.stack.clear();

    d.app.run(vec![Cmd::Act(Act::BulkTax)]);
    d.frame(vec![], Modifiers::NONE);
    assert_eq!(d.at(), "0:0:2", "{}", d.app.msg);
    assert_eq!(d.sheet().grids[0].rows[0].c[1].t, "Gst 12");
    d.fill(&["gst 5"]);
    assert_eq!(d.at(), "0:0:3", "{}", d.app.msg);
    d.fill(&["8472"]);
    assert_eq!(d.dialog(), "Save these changes ?");
    d.key(Key::Enter);
    assert_eq!(d.app.msg, "1 item updated");
    assert!(d.app.stack.is_empty());
    let i = d.app.db.as_ref().unwrap().items().unwrap().remove(0);
    assert_eq!((i.tax, i.hsn.as_str()), (500, "8472"));
}

#[test]
fn a_print_setting_changed_by_keyboard_shows_on_the_printed_bill() {
    use bookish::ui::menu::Act;
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    let db = d.app.db.as_mut().unwrap();
    let mut c = db.company().unwrap();
    c.gstin = "09AAACH7409R1ZZ".into();
    db.save_company(&c).unwrap();
    d.app.run(vec![bookish::ui::Cmd::Act(Act::InvoiceSetup)]);
    d.frame(vec![], Modifiers::NONE);
    assert_eq!((d.sheet().what.clone(), d.at().as_str()), (What::InvoiceSetup, "inv_title"));
    d.fill(&["retail invoice", "2"]);
    d.done();
    assert_eq!(d.dialog(), "Save the print settings ?");
    d.key(Key::Enter);
    assert_eq!(d.app.msg, "Print settings saved");
    d.sale();
    d.done();
    d.done();
    d.key(Key::Enter);
    d.key(Key::Enter);
    let html = std::fs::read_to_string(&d.app.last_file).unwrap();
    assert!(html.contains("Retail invoice") && html.contains("DUPLICATE FOR TRANSPORTER") && html.contains("637.20"));
}

#[test]
fn a_saved_receipt_prints_a_slip_with_alt_p_and_asks_nothing_on_save() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.press(Key::F6, Modifiers::ALT);
    d.fill(&["", "cash", "", "sample c", "300", "", "", ""]);
    d.key(Key::F2);
    d.key(Key::Enter);
    assert!(d.app.msg.contains("saved") && d.app.dlg.is_none(), "{}", d.app.msg);
    d.key(Key::F5);
    d.key(Key::Enter);
    assert!(d.sheet().id > 0, "{}", d.app.msg);
    d.press(Key::P, Modifiers::ALT);
    let html = std::fs::read_to_string(&d.app.last_file).unwrap();
    assert!(html.contains("Receipt Voucher") && html.contains("300.00"), "{}", d.app.msg);
}

#[test]
fn pasting_a_saved_voucher_shows_the_series_and_next_number() {
    use bookish::db::{Rules, Series};
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    let db = d.app.db.as_mut().unwrap();
    let id = db.save_series(&Series { id: 0, vtype: VType::Sales, name: "Shop".into(), prefix: "S/".into(), suffix: String::new(), start: 1, digits: 0, rules: Rules::default() }).unwrap();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["shop", "", "", "sample c", "", "sample i", "4", "", ""]);
    d.done();
    d.done();
    d.key(Key::Enter);
    d.key(Key::N);
    d.key(Key::PageUp);
    assert_eq!((d.sheet().pick_id("series"), d.sheet().f("series").unwrap().skip), (id, true), "{}", d.app.msg);
    d.key(Key::F12);
    d.key(Key::Escape);
    d.key(Key::Enter);
    d.press(Key::F8, Modifiers::ALT);
    d.press(Key::F12, Modifiers::ALT);
    let s = d.sheet();
    assert_eq!((s.id, s.text("series"), s.f("series").unwrap().skip, s.next_no.as_str()), (0, "Shop", false, "S/2"), "{}", d.app.msg);
}

#[test]
fn only_numeric_show_columns_are_right_aligned() {
    let mut d = Drive::company();
    d.item();
    let db = d.app.db.as_ref().unwrap();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 4, 1).unwrap();
    let right = |s: Sheet| -> Vec<(&'static str, bool)> {
        let g = &s.grids[0];
        g.cols.iter().enumerate().map(|(n, c)| (c.0, g.right(n))).collect()
    };
    assert_eq!(right(forms::bulk_tax_sheet(db).unwrap()), [("Item", false), ("Present Category", false), ("New Category", false), ("HSN/SAC", false)]);
    assert_eq!(right(forms::voucher_sheet(db, VType::Sales, day).unwrap()), [("Item", false), ("Qty.", true), ("Unit", false), ("Price (Rs.)", true), ("Amount (Rs.)", true)]);
    assert_eq!(right(forms::voucher_sheet(db, VType::PhysicalStock, day).unwrap()), [("Item", false), ("Physical Stock", true), ("Book Stock", true), ("Difference", true)]);
}

#[test]
fn a_copied_bill_cannot_be_pasted_into_another_company() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    d.key(Key::F12);
    let path = std::fs::read_dir(&d.dir).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "db")).unwrap();
    d.app.run(vec![bookish::ui::Cmd::OpenCompany(path)]);
    assert!(d.dialog().contains("not saved"), "{}", d.dialog());
    d.key(Key::N);
    assert!(!d.app.stack.is_empty());
    let path = d.app.db.as_ref().unwrap().path.clone();
    d.app.run(vec![bookish::ui::Cmd::OpenCompany(path)]);
    d.key(Key::Y);
    d.press(Key::F8, Modifiers::ALT);
    d.press(Key::F12, Modifiers::ALT);
    assert_eq!(d.app.msg, "Nothing has been copied yet");
}

impl Drive {
    fn shift_tab(&mut self) {
        self.press(Key::Tab, Modifiers::SHIFT);
    }
    fn leave(&mut self) {
        self.key(Key::Escape);
        self.key(Key::Y);
        if !self.app.stack.is_empty() {
            assert!(!self.sheet().dirty, "a filled voucher leaves a blank one");
            self.key(Key::Escape);
            self.key(Key::Y);
        }
        assert!(self.app.stack.is_empty(), "{}", self.app.msg);
    }
    fn party_state(&mut self, state: &str) {
        let db = self.app.db.as_mut().unwrap();
        let mut a = db.accounts().unwrap().into_iter().find(|a| a.name == "Sample customer").unwrap();
        a.state = state.into();
        db.save_account(&a).unwrap();
    }
    fn rounded(&self) -> (String, String, String) {
        let s = self.sheet();
        let r = &s.grids[1].rows[0];
        (r.c[0].t.clone(), r.c[2].t.clone(), s.grids[1].foot[1].1.clone())
    }
    fn bill_with_rounding(&mut self) {
        self.press(Key::F8, Modifiers::ALT);
        self.fill(&["", "", "sample c", "", "sample i", "3", "100.30", "", "", "", "rounded off (-)"]);
        assert_eq!(self.at(), "1:0:2", "{}", self.app.msg);
    }
    fn requantify(&mut self, qty: &str, price: &str) {
        while self.at().starts_with("1:") {
            self.key(Key::ArrowUp);
        }
        self.key(Key::ArrowUp);
        self.key(Key::ArrowRight);
        assert_eq!(self.at(), "0:0:1");
        self.fill(&[qty]);
        assert_eq!(self.sheet().what, What::Price, "{}", self.app.msg);
        self.fill(&[price]);
        self.key(Key::F2);
    }
    fn down_to_sundry(&mut self) {
        self.fill(&["", ""]);
        assert!(self.at().starts_with("1:"), "{}", self.at());
    }
}

fn row(a: &str, b: &str, c: &str) -> (String, String, String) {
    (a.into(), b.into(), c.into())
}

#[test]
fn a_filled_in_rounding_follows_the_bill_until_typed_over() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.bill_with_rounding();
    assert_eq!(d.rounded(), row("Rounded Off (-)", "0.06", "355.00"));
    d.requantify("2", "100.30");
    assert_eq!(d.rounded(), row("Rounded Off (+)", "0.30", "237.00"));
    d.down_to_sundry();
    d.requantify("1", "100");
    assert_eq!(d.rounded(), row("Rounded Off (-)", "", "118.00"));
    d.down_to_sundry();
    d.requantify("3", "100.30");
    assert_eq!(d.rounded(), row("Rounded Off (-)", "0.06", "355.00"));
    d.done();
    d.done();
    d.key(Key::Enter);
    assert!(d.app.msg.contains("saved"), "{}", d.app.msg);
    d.key(Key::N);
    d.key(Key::F5);
    d.key(Key::Enter);
    assert!(d.sheet().id > 0, "{}", d.app.msg);
    d.fill(&["", "", "", ""]);
    d.key(Key::ArrowRight);
    assert_eq!(d.at(), "0:0:1");
    d.fill(&["2", ""]);
    d.done();
    assert_eq!(d.rounded(), row("Rounded Off (+)", "0.30", "237.00"), "{}", d.app.msg);
    d.app.stack.clear();

    d.bill_with_rounding();
    assert_eq!(d.at(), "1:0:2");
    d.fill(&["0.50"]);
    d.requantify("2", "100.30");
    assert_eq!(d.rounded(), row("Rounded Off (-)", "0.50", "236.20"));
}

#[test]
fn a_bill_with_no_rounding_needed_still_saves() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c", "", "sample i", "1", "100", "", "", "", "rounded off (-)"]);
    assert_eq!(d.rounded(), row("Rounded Off (-)", "", "118.00"));
    d.key(Key::F2);
    d.key(Key::F2);
    assert!(d.dialog().contains("Save this voucher ?"), "{}", d.dialog());
    d.key(Key::Enter);
    assert!(d.app.msg.contains("saved"), "{}", d.app.msg);
}

#[test]
fn restore_lists_backups_and_restores_the_chosen_one_more_than_once() {
    use bookish::ui::{menu::Act, Cmd, View};
    let mut d = Drive::company();
    let list = |d: &Drive| match d.app.stack.last() {
        Some(Screen::Tab(t)) => (t.view, t.table.rows.iter().map(|r| r.cells.clone()).collect::<Vec<_>>()),
        _ => panic!("no list; message: {}", d.app.msg),
    };
    d.app.run(vec![Cmd::Act(Act::Companies)]);
    d.key(Key::B);
    assert_eq!(d.app.msg, "There are no backups yet");
    d.app.run(vec![Cmd::Act(Act::Backup)]);
    let bk = d.dir.join("Backups");
    let made = std::fs::read_dir(&bk).unwrap().next().unwrap().unwrap().path();
    std::fs::copy(&made, bk.join("old_before_upgrade_20200101_101500_000.db")).unwrap();
    std::fs::write(bk.join("junk_20190101_000000_000.db"), "not a database").unwrap();
    d.key(Key::B);
    let (view, rows) = list(&d);
    assert_eq!((view, rows.len()), (View::Backups, 3), "{rows:?}");
    assert_eq!(rows[0][0], "Test traders", "{rows:?}");
    assert_eq!((rows[1][1].as_str(), rows[1][2].as_str()), ("01-01-2020 10:15", "before upgrade"), "{rows:?}");
    assert!(rows[2][0].contains("cannot be read"), "{rows:?}");
    d.key(Key::End);
    d.key(Key::Enter);
    assert!(d.app.msg.contains("cannot be restored"), "{}", d.app.msg);
    assert_eq!(list(&d).0, View::Backups);
    d.key(Key::Escape);
    assert_eq!(list(&d).0, View::Companies);
    for n in [2, 3] {
        d.key(Key::B);
        d.key(Key::Enter);
        let (view, rows) = list(&d);
        assert_eq!((view, rows.len()), (View::Companies, n), "{} {rows:?}", d.app.msg);
        assert!(d.app.msg.contains("restored"), "{}", d.app.msg);
    }
    let (_, rows) = list(&d);
    assert!(rows.iter().all(|r| r[0] == "Test traders"), "{rows:?}");
    assert_eq!(rows.iter().filter(|r| r[4].len() == 16).count(), 2, "{rows:?}");
}

#[test]
fn an_indian_script_font_is_added_after_the_usual_fonts_and_a_bad_one_is_ignored() {
    use bookish::ui::fonts;
    use eframe::egui::{FontDefinitions, FontFamily, FontId};
    let dir = std::env::temp_dir().join(format!("bookish-fonts-{}", std::process::id()));
    assert_eq!(fonts::definitions(&dir), FontDefinitions::default());
    std::fs::create_dir_all(dir.join("Fonts")).unwrap();
    std::fs::write(dir.join("Fonts/Nirmala.ttc"), "not a font").unwrap();
    std::fs::write(dir.join("Fonts/mangal.ttf"), [0u8; 64]).unwrap();
    assert_eq!(fonts::definitions(&dir), FontDefinitions::default());
    std::fs::remove_dir_all(&dir).unwrap();
    let windir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap_or_default());
    if !["Nirmala.ttc", "Nirmala.ttf", "mangal.ttf"].iter().any(|f| windir.join("Fonts").join(f).exists()) {
        return;
    }
    let (found, usual) = (fonts::definitions(&windir), FontDefinitions::default());
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        let (a, b) = (&found.families[&family], &usual.families[&family]);
        let a: Vec<_> = a.iter().filter(|n| *n != "clear").cloned().collect();
        assert_eq!((a.len(), &a[..b.len()]), (b.len() + 1, &b[..]));
    }
    let ctx = eframe::egui::Context::default();
    fonts::install(&ctx);
    let _ = ctx.run(Default::default(), |_| {});
    assert!(ctx.fonts(|f| f.has_glyphs(&FontId::proportional(13.0), "राम")));
    assert!(ctx.fonts(|f| f.has_glyphs(&FontId::monospace(11.0), "राम")));
}

#[test]
fn pasting_over_a_typed_voucher_asks_and_keeps_the_screen_date() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    d.key(Key::F12);
    d.leave();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["5-4-2026", "", "sample c"]);
    d.press(Key::F12, Modifiers::ALT);
    assert_eq!(d.dialog(), "Replace what you have entered with the copied voucher ?");
    assert_eq!(d.app.dlg.as_ref().unwrap().sel, 1);
    d.key(Key::Enter);
    assert_eq!(d.sheet().grids[0].rows[0].c[0].t, "");
    d.press(Key::F12, Modifiers::ALT);
    d.text("y");
    assert_eq!((d.sheet().text("date"), d.sheet().grids[0].rows[0].c[0].t.as_str()), ("05-04-2026", "Sample item"), "{}", d.app.msg);
    d.leave();
    d.press(Key::F8, Modifiers::ALT);
    d.press(Key::F12, Modifiers::ALT);
    assert!(d.app.dlg.is_none());
    assert_eq!(d.sheet().text("date"), "01-04-2026");
}

#[test]
fn a_fixed_list_says_to_choose_from_it() {
    let mut d = Drive::company();
    d.press(Key::F7, Modifiers::ALT);
    d.fill(&["", ""]);
    assert_eq!(d.at(), "0:0:0");
    d.fill(&["x"]);
    assert_eq!(d.app.msg, "Nothing matches. Choose one from the list");
    d.app.stack.clear();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "zzz"]);
    assert_eq!(d.app.msg, "Nothing matches. Choose one from the list");
    d.key(Key::Escape);
    d.key(Key::Enter);
    d.fill(&["zzz"]);
    assert_eq!(d.app.msg, "Nothing matches. Press F3 to add a new one");
}

#[test]
fn a_cash_party_is_not_asked_for_a_due_date() {
    let mut d = Drive::company();
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "cash", "", "sample i", "1", "", ""]);
    d.done();
    assert!(d.dialog().contains("Save this voucher ?"), "{}", d.dialog());
    assert_eq!(d.sheet().due, None);
    d.key(Key::Enter);
    d.key(Key::N);
    assert!(d.app.msg.contains("saved") || d.app.dlg.is_none(), "{}", d.app.msg);
    d.app.stack.clear();
    d.press(Key::F9, Modifiers::ALT);
    d.fill(&["", "", "cash", "", "sample i", "1", "", ""]);
    d.done();
    assert_eq!(d.sheet().what, What::Due, "{}", d.app.msg);
    assert!(d.sheet().f("due").is_none());
    assert_eq!(d.at(), "ref");
    d.fill(&["b-7", "1-4-2026"]);
    assert!(d.dialog().contains("Save this voucher ?"), "{}", d.dialog());
    d.key(Key::Enter);
    let db = d.app.db.as_ref().unwrap();
    let got: (String, String) = db.conn.query_row("SELECT ref_no,due_date FROM voucher WHERE vtype='purchase'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(got, ("B-7".into(), String::new()));
}

#[test]
fn going_back_skips_the_automatic_voucher_number() {
    let mut d = Drive::company();
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&[""]);
    assert_eq!(d.at(), "stype");
    d.key(Key::ArrowUp);
    assert_eq!((d.at().as_str(), d.sheet().next_no.as_str()), ("date", "1/2026-27"));
    d.fill(&["", ""]);
    assert_eq!(d.at(), "party");
    d.key(Key::Backspace);
    assert_eq!(d.at(), "stype");
    d.fill(&["", "ca"]);
    assert_eq!(d.at(), "narr");
    d.key(Key::Backspace);
    assert_eq!((d.at().as_str(), d.sheet().text("party")), ("party", "Cash"));
    d.shift_tab();
    d.shift_tab();
    assert_eq!(d.at(), "date");
    d.shift_tab();
    assert_eq!(d.at(), "date");
    d.fill(&["", "", "cash", "", "sample i"]);
    assert_eq!(d.at(), "0:0:1");
    d.shift_tab();
    assert_eq!(d.at(), "0:0:0");
    d.shift_tab();
    assert_eq!(d.at(), "narr");
    d.fill(&["", "", "1", "", ""]);
    assert_eq!(d.at(), "0:1:0");
    d.shift_tab();
    assert_eq!(d.at(), "0:0:3");
    d.done();
    d.key(Key::Enter);
    d.key(Key::N);
    d.key(Key::F5);
    d.key(Key::Enter);
    assert!(d.sheet().id > 0, "{}", d.app.msg);
    d.key(Key::ArrowUp);
    assert_eq!(d.at(), "date");
    d.shift_tab();
    assert_eq!(d.at(), "date");
}

#[test]
fn a_party_from_another_state_is_warned_about_on_a_new_voucher_only() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    d.done();
    d.done();
    d.key(Key::Enter);
    d.key(Key::N);
    d.leave();
    d.party_state("27");
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c"]);
    assert_eq!(d.dialog(), "This party is in Maharashtra, but the bill is a Local type.\nDo you want to continue ?");
    d.key(Key::Enter);
    assert_eq!((d.at().as_str(), d.sheet().text("stype")), ("party", "Local-ItemWise"));
    d.fill(&["sample c"]);
    d.key(Key::Y);
    assert_eq!(d.at(), "narr");
    d.app.stack.clear();
    d.press(Key::F8, Modifiers::ALT);
    d.key(Key::F5);
    d.key(Key::Enter);
    assert!(d.sheet().id > 0, "{}", d.app.msg);
    assert_eq!(d.sheet().text("stype"), "Local-ItemWise");
    assert!(d.app.dlg.is_none());
    d.app.stack.clear();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "central-i", "cash"]);
    assert!(d.dialog().starts_with("This party is in your own state"), "{}", d.dialog());
}

#[test]
fn the_balance_sheet_stock_answer_is_remembered_without_an_audit_entry() {
    let mut d = Drive::company();
    let audits = |d: &Drive| d.app.db.as_ref().unwrap().conn.query_row("SELECT count(*) FROM audit", [], |r| r.get::<_, i64>(0)).unwrap();
    let before = audits(&d);
    d.press(Key::B, Modifiers::ALT);
    assert_eq!(d.sheet().text("stock"), "Y");
    d.fill(&[""]);
    d.text("n");
    d.key(Key::F2);
    assert!(matches!(d.app.stack.last(), Some(Screen::Tab(_))), "{}", d.app.msg);
    d.app.stack.clear();
    d.press(Key::B, Modifiers::ALT);
    assert_eq!(d.sheet().text("stock"), "N");
    assert_eq!(audits(&d), before);
}

#[test]
fn the_shortcut_screen_lists_every_working_key() {
    let keys: Vec<&str> = bookish::ui::KEYS.iter().flat_map(|c| c.iter().map(|k| k.0)).collect();
    for k in ["Enter / Tab", "Shift + Tab", "Arrow keys", "Esc", "Home / End / Backspace", "Delete", "Y / N", "F4", "Alt + F12", "Backspace", "N", "B", "R", "E", "P", "F2", "F3", "F9", "Left / Right"] {
        assert!(keys.contains(&k), "{k} is missing from {keys:?}");
    }
}

#[test]
fn rounding_follows_a_discount() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c", "", "sample i", "3"]);
    d.fill(&["100.30", ""]);
    d.down_to_sundry();
    assert_eq!(d.at(), "1:0:0", "{}", d.app.msg);
    d.fill(&["rounded off (-", "", ""]);
    assert_eq!(d.sheet().grids[1].foot[1].1, "355.00", "{}", d.app.msg);
    d.fill(&["discount", "10", ""]);
    let s = d.sheet();
    assert_eq!(s.grids[1].rows[1].c[2].t, "35.51");
    assert_eq!(s.grids[1].rows[0].c[2].t, "0.45", "{:?}", s.grids[1].rows);
    assert_eq!(s.grids[1].foot[1].1, "320.00");
    d.key(Key::F2);
    d.key(Key::F2);
    d.key(Key::Enter);
    d.key(Key::N);
    d.key(Key::PageUp);
    assert_eq!(d.sheet().grids[1].foot[1].1, "320.00", "{}", d.app.msg);
}

#[test]
fn opening_bills_and_an_advance_by_keyboard() {
    let mut d = Drive::company();
    d.item();
    d.press(Key::F1, Modifiers::ALT);
    d.fill(&["sample customer", "", "", "sundry d", "1500", "d"]);
    assert_eq!(d.sheet().what, What::Openings(150_000), "{}", d.app.msg);
    d.fill(&["old/1", "10-3", ""]);
    assert_eq!(d.sheet().grids[0].rows[0].c[1].t, "10-03-2026");
    d.fill(&["1000", ""]);
    assert_eq!(d.at(), "0:1:0", "{}", d.app.msg);
    d.key(Key::Enter);
    assert_eq!(d.at(), "Address 1", "{}", d.app.msg);
    d.done();
    d.key(Key::Enter);
    assert!(d.app.msg.ends_with("saved"), "{}", d.app.msg);
    d.key(Key::Escape);
    d.key(Key::Enter);

    d.press(Key::F6, Modifiers::ALT);
    d.fill(&["", "cash", "", "sample c", "500"]);
    d.fill(&["new", "adv-1", "200", ""]);
    assert_eq!(d.at(), "0:1:0", "{}", d.app.msg);
    d.fill(&["old", ""]);
    assert_eq!(d.sheet().grids[0].rows[1].c[2].t, "300.00");
    d.done();
    assert_eq!(d.at(), "0:0:2", "{}", d.app.msg);
    d.done();
    d.key(Key::Enter);
    assert!(d.app.msg.contains("saved"), "{}", d.app.msg);
    d.key(Key::Escape);
    d.key(Key::Enter);

    d.sale();
    d.done();
    assert_eq!(d.sheet().what, What::Due);
    d.key(Key::Enter);
    d.fill(&["adv", ""]);
    assert_eq!(d.sheet().grids[0].rows[0].c[1].t, "200.00");
    d.done();
    d.key(Key::Enter);
    d.key(Key::Enter);
    let html = std::fs::read_to_string(&d.app.last_file).unwrap();
    let foot = html.find("class=totals").map_or("", |i| &html[i..]);
    assert!(foot.contains("Less: adjusted ADV-1") && foot.contains("437.20"), "{} {foot}", d.app.msg);
    let db = d.app.db.as_ref().unwrap();
    let party = db.accounts().unwrap().into_iter().find(|a| a.name == "Sample customer").unwrap();
    let day = chrono::NaiveDate::from_ymd_opt(2026, 4, 1).unwrap();
    let open: Vec<i64> = voucher::pending_bills(db, party.id, VType::Sales, 0, day).unwrap().iter().map(|b| b.pending).collect();
    assert_eq!(open, [70_000, 43_720]);
    assert!(voucher::pending_bills(db, party.id, VType::Purchase, 0, day).unwrap().is_empty());
    for v in [VType::Sales, VType::Receipt] {
        let id: i64 = db.conn.query_row("SELECT id FROM voucher WHERE vtype=?", [v.code()], |r| r.get(0)).unwrap();
        let saved = voucher::load(db, id).unwrap();
        let again = forms::to_draft(db, &forms::from_draft(db, &saved).unwrap()).unwrap();
        assert_eq!((again.bills, again.new_refs), (saved.bills, saved.new_refs));
    }
}

#[test]
fn two_lines_for_one_party_share_the_bill_box() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.press(Key::F6, Modifiers::ALT);
    d.fill(&["", "cash", "", "sample c", "600", "new", "", "600", ""]);
    d.key(Key::F2);
    assert_eq!(d.at(), "0:0:2", "{}", d.app.msg);
    d.fill(&["", "sample c", "400"]);
    assert_eq!(d.sheet().what, What::Bills(100_000));
    d.fill(&["new"]);
    d.fill(&["", "", ""]);
    let c = &d.sheet().grids[0].rows[1].c;
    assert_eq!((c[1].t.as_str(), c[2].t.as_str(), c[3].t.as_str()), ("1/2026-27-2", "400.00", ""));
    d.key(Key::F2);
    d.key(Key::ArrowUp);
    d.key(Key::F2);
    d.key(Key::Enter);
    assert!(d.app.msg.contains("saved"), "{}", d.app.msg);
    let db = d.app.db.as_ref().unwrap();
    let id: i64 = db.conn.query_row("SELECT id FROM voucher", [], |r| r.get(0)).unwrap();
    let mut v = voucher::load(db, id).unwrap();
    assert_eq!(v.new_refs.iter().map(|r| r.amount).collect::<Vec<_>>(), [60_000, 40_000]);
    v.date = chrono::NaiveDate::from_ymd_opt(2026, 4, 9).unwrap();
    voucher::save(d.app.db.as_mut().unwrap(), &v).unwrap();
}

#[test]
fn an_adjusted_advance_stays_on_the_bill_when_its_date_moves() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    let db = d.app.db.as_mut().unwrap();
    let party = db.accounts().unwrap().into_iter().find(|a| a.name == "Sample customer").unwrap().id;
    let cash = db.sys_account("cash").unwrap();
    let on = |n| chrono::NaiveDate::from_ymd_opt(2026, 4, n).unwrap();
    let e = |account_id, amount| voucher::Entry { account_id, amount, note: String::new() };
    let adv = bookish::db::BillRef { party_id: party, side: -1, number: "ADV".into(), date: on(5), due: None, amount: 20_000 };
    voucher::save(db, &voucher::Draft { entries: vec![e(cash, 20_000), e(party, -20_000)], new_refs: vec![adv], ..voucher::Draft::new(VType::Receipt, on(5)) }).unwrap();
    let id = voucher::pending_bills(db, party, VType::Purchase, 0, on(6)).unwrap()[0].id;
    let mut s = d.sheet().clone();
    s.adj.insert(-party, vec![(id, 20_000)]);
    let due = forms::due_sheet(d.app.db.as_ref().unwrap(), &s).unwrap();
    assert_eq!((due.grids[0].rows[0].c[0].t.as_str(), due.grids[0].rows[0].c[1].t.as_str()), ("ADV", "200.00"));
    let bill = forms::to_draft(d.app.db.as_ref().unwrap(), &s).unwrap();
    assert!(voucher::save(d.app.db.as_mut().unwrap(), &bill).unwrap_err().contains("ADV has nothing pending"));
}

#[test]
fn import_checks_the_file_then_saves_after_a_backup() {
    let mut d = Drive::company();
    let p = d.dir.join("parties.csv");
    std::fs::write(&p, "Name,Group,Opening Balance\nRavi,Sundry Debtors,100\nMill,Sundry Creditors,50 Cr\n").unwrap();
    d.app.run(vec![bookish::ui::Cmd::Act(bookish::ui::menu::Act::Import(false))]);
    assert_eq!(d.at(), "file");
    d.key(Key::F2);
    assert!(d.app.msg.contains("Choose the file first"), "{}", d.app.msg);
    d.key(Key::F5);
    assert!(d.app.last_file.to_string_lossy().ends_with(".xlsx") && d.app.last_file.exists());
    let drop = egui::DroppedFile { path: Some(p.clone()), ..Default::default() };
    let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1366.0, 768.0))), dropped_files: vec![drop], focused: true, ..Default::default() };
    let app = &mut d.app;
    let _ = d.ctx.run(input, |c| app.ui(c));
    assert_eq!(d.sheet().text("file"), p.to_string_lossy());
    d.key(Key::F2);
    assert!(matches!(d.app.stack.last(), Some(Screen::Tab(t)) if t.table.rows[0].cells[1] == "Correct this"), "{}", d.app.msg);
    d.key(Key::F2);
    assert!(d.app.dlg.is_none() && d.app.msg.contains("Nothing is saved"), "{}", d.app.msg);
    std::fs::write(&p, "Name,Group,Opening Balance\nRavi,Sundry Debtors,100 Dr\nMill,Sundry Creditors,50 Cr\n").unwrap();
    d.key(Key::F2);
    assert!(d.app.dlg.is_none() && d.app.msg.contains("checked again"), "{}", d.app.msg);
    let q = d.dir.join("other.csv");
    std::fs::write(&q, "Name,Group\nOther,Sundry Debtors\n").unwrap();
    d.app.run(vec![bookish::ui::Cmd::Act(bookish::ui::menu::Act::Import(false))]);
    d.text(&q.to_string_lossy());
    d.key(Key::F2);
    assert!(matches!(d.app.stack.last(), Some(Screen::Tab(t)) if t.table.rows[0].cells[2] == "Other"), "{}", d.app.msg);
    d.key(Key::Escape);
    d.key(Key::Escape);
    d.key(Key::Enter);
    d.key(Key::F2);
    assert!(d.dialog().starts_with("Add 2 accounts to "), "{}", d.dialog());
    d.key(Key::Enter);
    assert!(d.app.msg.starts_with("2 accounts added"), "{}", d.app.msg);
    assert!(d.app.stack.is_empty());
    assert_eq!(d.app.db.as_ref().unwrap().accounts().unwrap().iter().filter(|a| a.opening != 0).count(), 2);
    assert_eq!(std::fs::read_dir(d.dir.join("Backups")).unwrap().count(), 1);
}

fn april(n: u32) -> chrono::NaiveDate {
    chrono::NaiveDate::from_ymd_opt(2026, 4, n).unwrap()
}

impl Drive {
    fn banking() -> Drive {
        let mut d = Drive::company();
        d.app.today = april(30);
        d.party("sample customer", "sundry d");
        d.app.db.as_mut().unwrap().set_options(&[("brs".into(), true)]).unwrap();
        d.press(Key::F1, Modifiers::ALT);
        d.fill(&["main bank", "", "", "bank acc"]);
        d.key(Key::F2);
        assert_eq!(d.sheet().title, "Uncleared Entries - Cheques Deposited", "{}", d.app.msg);
        d
    }
    fn banked() -> Drive {
        let mut d = Drive::banking();
        d.fill(&["28-3", "old/1", "sample c", "50", "", ""]);
        d.fill(&["30-3", "old/2", "sample c", "20", "", ""]);
        d.key(Key::Enter);
        assert!(d.app.msg.ends_with("saved"), "{}", d.app.msg);
        d.key(Key::Escape);
        d.key(Key::Enter);
        let (bank, party) = (d.account("Main bank"), d.account("Sample customer"));
        let db = d.app.db.as_mut().unwrap();
        let e = |account_id, amount, note: &str| voucher::Entry { account_id, amount, note: note.into() };
        for (v, list) in [
            (VType::Receipt, vec![e(bank, 14_000, ""), e(party, -10_000, "Chq 111"), e(party, -4_000, "Chq 222")]),
            (VType::Payment, vec![e(party, 3_000, "Chq 333"), e(bank, -3_000, "")]),
        ] {
            voucher::save(db, &voucher::Draft { entries: list, ..voucher::Draft::new(v, april(1)) }).unwrap();
        }
        d
    }
    fn account(&self, name: &str) -> i64 {
        self.app.db.as_ref().unwrap().accounts().unwrap().into_iter().find(|a| a.name == name).unwrap().id
    }
    fn open(&mut self, r: Report) {
        self.app.stack.clear();
        self.app.run(vec![bookish::ui::Cmd::Act(bookish::ui::menu::Act::Report(r))]);
    }
    fn tab(&self) -> &bookish::ui::Tab {
        match self.app.stack.last() {
            Some(Screen::Tab(t)) => t,
            _ => panic!("no list on top; message: {}", self.app.msg),
        }
    }
    fn column(&self, n: usize) -> Vec<String> {
        self.tab().table.rows.iter().map(|r| r.cells[n].clone()).collect()
    }
    fn on(&mut self, row: usize) {
        self.key(Key::Home);
        for _ in 0..row {
            self.key(Key::ArrowDown);
        }
    }
    fn labels(&self) -> Vec<String> {
        self.sheet().head.iter().filter(|f| !f.off && !f.label.is_empty()).map(|f| f.label.clone()).collect()
    }
}

#[test]
fn old_cheques_are_entered_in_two_boxes_before_a_bank_is_saved() {
    let mut d = Drive::banking();
    d.key(Key::Escape);
    assert_eq!(d.sheet().title, "Add Account", "{}", d.app.msg);
    assert!(d.app.db.as_ref().unwrap().accounts().unwrap().iter().all(|a| a.name != "Main bank"));
    d.key(Key::F2);
    d.fill(&["2-4-2026", "old/1", "sample c", "50", ""]);
    d.key(Key::F2);
    assert!(d.app.msg.contains("before the books start"), "{}", d.app.msg);
    d.key(Key::Escape);
    d.key(Key::F2);
    d.fill(&["28-3", "old/1", "sample c", "50", "first", ""]);
    assert_eq!(d.sheet().title, "Uncleared Entries - Cheques Issued", "{}", d.app.msg);
    d.fill(&["30-3", "old/2", "sample c", "20", ""]);
    assert_eq!(d.sheet().grids[0].foot[1].1, "20.00");
    d.key(Key::F2);
    assert_eq!(d.dialog(), "Save this master ?");
    d.key(Key::N);
    d.key(Key::F2);
    assert_eq!((d.sheet().title.as_str(), d.sheet().grids[0].rows[0].c[1].t.as_str()), ("Uncleared Entries - Cheques Deposited", "OLD/1"));
    d.key(Key::F2);
    d.key(Key::F2);
    d.key(Key::Enter);
    assert!(d.app.msg.ends_with("saved"), "{}", d.app.msg);
    let bank = d.account("Main bank");
    let db = d.app.db.as_mut().unwrap();
    assert_eq!(db.old_cheques(bank).unwrap().iter().map(|c| (c.number.clone(), c.amount, c.note.clone())).collect::<Vec<_>>(), [("OLD/1".into(), 5_000, "First".into()), ("OLD/2".into(), -2_000, String::new())]);
    assert_eq!(voucher::balance(db, bank, 0).unwrap(), 0);
    d.key(Key::Escape);
    d.key(Key::Enter);
    let key = bookish::bank::Key::Old(d.app.db.as_ref().unwrap().old_cheques(bank).unwrap()[0].id);
    bookish::bank::clear(d.app.db.as_mut().unwrap(), key, Some(april(2)), false).unwrap();
    d.app.run(vec![bookish::ui::Cmd::Push(Screen::Sheet(Box::new(forms::master_sheet(d.app.db.as_ref().unwrap(), bookish::reports::Master::Account, bank).unwrap())))]);
    d.key(Key::F12);
    d.key(Key::F2);
    d.key(Key::F2);
    d.key(Key::F2);
    d.key(Key::Enter);
    assert!(bookish::bank::book(d.app.db.as_ref().unwrap(), bank).unwrap().iter().any(|i| i.cleared == Some(april(2))), "{}", d.app.msg);
    d.app.stack.clear();
    d.press(Key::F1, Modifiers::ALT);
    d.press(Key::F12, Modifiers::ALT);
    assert!(d.sheet().text("name") == "Main bank" && d.sheet().cheques.is_empty(), "{}", d.app.msg);
}

#[test]
fn the_bank_menu_sits_under_display_in_order() {
    let nodes = bookish::ui::menu::parse(bookish::ui::menu::SECTIONS[2].1).unwrap();
    let at = nodes.iter().position(|n| n.name == "Bank Reconciliation").unwrap();
    assert_eq!((nodes[at].depth, nodes[at].flag, nodes[at - 1].name.as_str(), nodes[at - 2].name.as_str()), (0, "brs", "As per Income Tax Act", "Depreciation Chart"));
    let names: Vec<&str> = nodes[at + 1..at + 7].iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["Show All Entries", "Show Uncleared Entries", "Show Cleared Entries", "Reconciliation Statement", "", "My Dash Board"]);
    assert_eq!(nodes.iter().filter(|n| n.name.contains("Bank Reconciliation")).count(), 1);
    assert!(forms::FEATURES.contains(&("brs", "Bank Reconciliation")));
}

#[test]
fn bank_lists_ask_their_options_and_show_their_columns() {
    let mut d = Drive::banked();
    d.open(Report::BankUncleared);
    assert_eq!(d.labels(), ["Select Bank", "Starting Date", "Ending Date", "Entries Status as on", "Account to be shown by", "Show Short Narration ?"]);
    assert_eq!((d.sheet().text("account"), d.sheet().text("from"), d.sheet().text("snarr")), ("Main bank", "28-03-2026", "N"));
    d.app.db.as_mut().unwrap().remember("brs_narr", "Y").unwrap();
    d.open(Report::BankAll);
    assert_eq!(d.labels(), ["Select Bank", "Starting Date", "Ending Date", "Account to be shown by", "Show Short Narration ?"]);
    assert_eq!((d.sheet().text("from"), d.sheet().text("snarr")), ("01-04-2026", "Y"));
    d.key(Key::F2);
    assert_eq!(d.tab().table.title, "Bank Reconciliation - All Bank Entries");
    assert_eq!(d.tab().table.columns.iter().map(|c| c.0).collect::<Vec<_>>(), ["Date", "Type", "Vch/Bill No.", "Account", "Deposits (Rs.)", "Withdrawals (Rs.)", "Clr. Date", "Bank Amt. (Rs.)", "Short Narration"]);
    assert_eq!(d.column(8), ["Chq 111", "Chq 222", "Chq 333", ""]);
    assert_eq!(d.column(7), ["140.00", "", "30.00", "170.00"]);
    d.open(Report::BankCleared);
    d.key(Key::F2);
    assert_eq!(d.column(3), ["Total"]);
    d.open(Report::BankStatement);
    assert_eq!(d.labels(), ["Select Bank", "Starting Date", "Ending Date"]);
}

#[test]
fn choosing_a_bank_moves_the_uncleared_list_back_to_its_oldest_entry() {
    let mut d = Drive::banked();
    d.party("other bank", "cash-in");
    let db = d.app.db.as_mut().unwrap();
    let group_id = db.bank_groups().unwrap()[0];
    db.save_account(&bookish::db::Account { name: "Second bank".into(), group_id, ..Default::default() }).unwrap();
    d.open(Report::BankUncleared);
    assert_eq!((d.sheet().text("account"), d.sheet().text("from")), ("", "01-04-2026"));
    d.fill(&["main"]);
    assert_eq!(d.sheet().text("from"), "28-03-2026", "{}", d.app.msg);
    d.key(Key::ArrowUp);
    d.fill(&["second"]);
    assert_eq!(d.sheet().text("from"), "01-04-2026", "{}", d.app.msg);
}

#[test]
fn an_earlier_status_date_brings_back_the_oldest_entry_then_open() {
    let mut d = Drive::banked();
    let db = d.app.db.as_mut().unwrap();
    let main = db.accounts().unwrap().into_iter().find(|a| a.name == "Main bank").unwrap().id;
    let old: Vec<_> = bookish::bank::book(db, main).unwrap().into_iter().filter(|i| i.vtype.is_none()).map(|i| i.key).collect();
    for k in old {
        bookish::bank::clear(db, k, Some(april(10)), false).unwrap();
    }
    d.open(Report::BankUncleared);
    assert_eq!(d.sheet().text("from"), "01-04-2026");
    d.fill(&["", "", "", "05-04-2026"]);
    assert_eq!((d.sheet().text("status"), d.sheet().text("from")), ("05-04-2026", "28-03-2026"), "{}", d.app.msg);
}

#[test]
fn f4_clears_one_part_and_the_cursor_stays() {
    let mut d = Drive::banked();
    d.open(Report::BankUncleared);
    d.key(Key::F2);
    assert_eq!(d.column(4), ["50.00", "", "100.00", "40.00", "", "190.00"]);
    d.on(5);
    d.key(Key::F4);
    assert!(d.app.msg.contains("Select an entry first"), "{}", d.app.msg);
    d.key(Key::Enter);
    d.tab();
    d.on(0);
    d.key(Key::F8);
    assert!(d.app.dlg.is_none());
    d.key(Key::F4);
    assert_eq!((d.sheet().title.as_str(), d.sheet().text("date"), d.at().as_str()), ("Enter Clearing Date", "01-04-2026", "date"));
    assert_eq!(d.labels(), ["Voucher", "Amount (Rs.)", "Clearing Date"]);
    d.key(Key::Escape);
    d.on(3);
    d.key(Key::F4);
    assert_eq!(d.labels(), ["Voucher", "Amount (Rs.)", "Clearing Date", "Clear Full Voucher ?"]);
    assert_eq!((d.sheet().text("date"), d.sheet().text("whole")), ("01-04-2026", "N"));
    d.text("31-03-2026");
    d.key(Key::F2);
    assert!(d.app.msg.contains("cannot be before the voucher date"), "{}", d.app.msg);
    d.key(Key::Escape);
    d.key(Key::F4);
    d.text("31-05-2026");
    d.key(Key::F2);
    assert!(d.app.msg.contains("after today"), "{}", d.app.msg);
    d.key(Key::Escape);
    d.key(Key::F4);
    d.fill(&["6", ""]);
    assert_eq!((d.tab().sel, d.column(4)), (3, vec!["50.00".into(), "".into(), "100.00".into(), "".into(), "150.00".into()]), "{}", d.app.msg);
    d.on(2);
    d.key(Key::F4);
    assert!(d.sheet().f("whole").is_some());
    d.fill(&["7", "y"]);
    assert_eq!((d.tab().sel, d.column(3).len()), (2, 4), "{}", d.app.msg);

    d.open(Report::BankAll);
    d.key(Key::F2);
    assert_eq!(d.column(6), ["07-04-2026", "06-04-2026", "", ""]);
    d.on(1);
    d.key(Key::F4);
    assert_eq!(d.labels(), ["Voucher", "Amount (Rs.)", "Clear Entry ?", "Clearing Date"]);
    assert_eq!((d.at().as_str(), d.sheet().text("clear"), d.sheet().text("date")), ("clear", "Y", "06-04-2026"));
    d.fill(&[""]);
    d.fill(&["8"]);
    assert_eq!((d.tab().sel, d.column(6)[1].as_str()), (1, "08-04-2026"), "{}", d.app.msg);
    d.key(Key::F4);
    d.text("n");
    assert_eq!(d.labels(), ["Voucher", "Amount (Rs.)", "Clear Entry ?", "Clearing Date", "Unclear Full Voucher ?"]);
    assert_eq!(d.sheet().f("date").unwrap().k, K::Show);
    d.key(Key::Enter);
    assert_eq!(d.at(), "whole");
    d.key(Key::Enter);
    assert_eq!((d.tab().sel, d.column(6)), (1, vec!["07-04-2026".into(), "".into(), "".into(), "".into()]), "{}", d.app.msg);
    d.key(Key::F4);
    assert_eq!(d.at(), "date");
    d.fill(&["9", ""]);
    d.on(0);
    d.key(Key::F4);
    d.text("n");
    d.fill(&["", "y"]);
    assert_eq!(d.column(6), ["", "", "", ""], "{}", d.app.msg);
    let log: i64 = d.app.db.as_ref().unwrap().conn.query_row("SELECT count(*) FROM audit WHERE action='Clear'", [], |r| r.get(0)).unwrap();
    assert!(log >= 6, "{log}");
}

#[test]
fn enter_on_the_statement_lists_the_cheques_behind_a_line() {
    let mut d = Drive::banked();
    d.open(Report::BankStatement);
    d.key(Key::F2);
    assert_eq!(d.column(1), ["110.00 Dr", "", "", "50.00", "140.00", "", "20.00", "30.00", "", "30.00 Cr"]);
    d.on(1);
    d.key(Key::F4);
    d.key(Key::Enter);
    assert_eq!(d.app.stack.len(), 2);
    d.on(3);
    d.key(Key::Enter);
    assert_eq!((d.tab().table.title.as_str(), d.column(2)), ("Bank Reconciliation - Uncleared Bank Entries", vec!["OLD/1".into(), "".into()]));
    d.key(Key::Enter);
    assert_eq!(d.sheet().title, "Modify Account", "{}", d.app.msg);
    d.key(Key::Escape);
    d.key(Key::Enter);
    d.key(Key::F4);
    d.fill(&["2"]);
    assert_eq!(d.column(4), ["0.00"], "{}", d.app.msg);
    d.key(Key::Escape);
    assert_eq!(d.column(1)[3..], ["0.00", "140.00", "", "20.00", "30.00", "", "20.00 Dr"]);
    assert_eq!(d.tab().sel, 3);
    d.on(4);
    d.key(Key::Enter);
    assert_eq!(d.column(4), ["100.00", "40.00", "140.00"]);
    d.key(Key::Enter);
    assert!(matches!(d.sheet().what, What::Voucher(VType::Receipt)), "{}", d.app.msg);
    d.key(Key::Escape);
    d.key(Key::Enter);
    d.key(Key::Escape);
    d.on(6);
    d.key(Key::Enter);
    assert_eq!(d.column(2), ["OLD/2", ""]);
    d.key(Key::Escape);
    d.on(7);
    d.key(Key::Enter);
    assert_eq!(d.column(5), ["30.00", "30.00"]);
}

impl Drive {
    fn backups_in(&self, f: &str) -> usize {
        std::fs::read_dir(self.dir.join(f)).map_or(0, |x| x.count())
    }
    fn plan(&self, change: impl Fn(&mut bookish::backup::Plan)) {
        let mut p = bookish::backup::Plan::default();
        change(&mut p);
        p.save(&self.dir).unwrap();
    }
    fn every_day(&self, f: &str) {
        let f = self.dir.join(f).display().to_string();
        self.plan(|p| p.days = std::array::from_fn(|_| f.clone()));
    }
    fn exit(&mut self) {
        self.app.stack.clear();
        self.app.run(vec![bookish::ui::Cmd::Ask(bookish::ui::Dialog { title: "Exit ?".into(), text: String::new(), btns: vec![("Yes", bookish::ui::Do::Exit)], sel: 0 })]);
        self.key(Key::Y);
    }
}

#[test]
fn closing_asks_for_a_backup_and_every_answer_works() {
    let mut d = Drive::company();
    d.exit();
    assert!(d.dialog().contains("Take a backup of Test traders") && d.dialog().contains("Backups"), "{}", d.dialog());
    d.key(Key::Escape);
    assert_eq!((d.app.closing(), d.backups_in("Backups")), (false, 0), "Esc stays in the company");
    d.exit();
    d.key(Key::N);
    assert_eq!((d.app.closing(), d.backups_in("Backups")), (true, 0));
    let mut d = Drive::company();
    d.exit();
    d.key(Key::Enter);
    assert_eq!((d.app.closing(), d.backups_in("Backups")), (true, 1), "{}", d.app.msg);
    let mut d = Drive::company();
    d.plan(|p| p.enforce = true);
    d.exit();
    assert_eq!((d.app.closing(), d.backups_in("Backups")), (true, 1), "no question when it is enforced");
    let mut d = Drive::company();
    d.plan(|p| p.prompt = false);
    d.exit();
    assert_eq!((d.app.closing(), d.backups_in("Backups")), (true, 0));
}

#[test]
fn the_window_cross_warns_about_unsaved_work_then_asks_for_a_backup() {
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    d.fill(&["half done"]);
    d.app.asked_to_close();
    assert!(d.dialog().contains("not saved"), "{}", d.dialog());
    d.key(Key::Enter);
    assert!(!d.app.closing() && d.sheet().text("name") == "Half done");
    d.app.asked_to_close();
    d.key(Key::Y);
    assert!(d.dialog().contains("Take a backup"), "{}", d.dialog());
    d.app.asked_to_close();
    assert!(d.dialog().contains("Take a backup"), "a second click changes nothing");
    d.key(Key::Escape);
    assert_eq!(d.sheet().text("name"), "Half done");
}

#[test]
fn opening_another_company_backs_up_the_one_being_closed() {
    let mut d = Drive::company();
    let first = d.app.db.as_ref().unwrap().path.clone();
    let c = bookish::db::Company { name: "Second co".into(), state: "09".into(), books_from: april(1), ..Default::default() };
    let second = d.dir.join("Second co.db");
    drop(Db::create(&second, &c).unwrap());
    d.app.run(vec![bookish::ui::Cmd::OpenCompany(first.clone())]);
    assert!(d.app.dlg.is_none(), "opening the same company again asks nothing");
    d.app.run(vec![bookish::ui::Cmd::OpenCompany(second.clone())]);
    d.key(Key::Escape);
    assert_eq!(d.app.db.as_ref().unwrap().path, first);
    d.app.run(vec![bookish::ui::Cmd::OpenCompany(second.clone())]);
    d.key(Key::Y);
    assert_eq!(d.app.db.as_ref().unwrap().path, second);
    assert_eq!(d.app.msg, "Backup saved. Second co is open");
    let made = std::fs::read_dir(d.dir.join("Backups")).unwrap().next().unwrap().unwrap().path();
    assert_eq!(Db::peek(&made).unwrap(), "Test traders");
    assert!(!d.app.closing());
}

#[test]
fn a_folder_that_cannot_be_used_falls_back_and_says_so() {
    let mut d = Drive::company();
    d.every_day("usb");
    d.exit();
    d.key(Key::Y);
    assert_eq!((d.app.closing(), d.backups_in("usb"), d.backups_in("Backups")), (true, 1, 0));
    let mut d = Drive::company();
    d.every_day("usb");
    std::fs::write(d.dir.join("usb"), "a file is in the way").unwrap();
    d.exit();
    d.key(Key::Y);
    assert!(d.dialog().contains("could not be used") && d.dialog().contains("saved here instead"), "{}", d.dialog());
    assert_eq!((d.app.closing(), d.backups_in("Backups")), (false, 1));
    d.key(Key::Enter);
    assert!(d.app.closing());
    let mut d = Drive::company();
    std::fs::write(d.dir.join("Backups"), "a file is in the way").unwrap();
    d.exit();
    d.key(Key::Y);
    assert!(d.dialog().contains("has no new backup") && !d.app.closing(), "{}", d.dialog());
    std::fs::remove_file(d.dir.join("Backups")).unwrap();
    d.key(Key::Enter);
    assert_eq!((d.app.closing(), d.backups_in("Backups")), (true, 1), "Try Again works");
}

#[test]
fn backup_settings_are_kept_and_their_folders_are_offered_for_restore() {
    use bookish::{backup::{Plan, DAYS}, ui::{menu::Act, Cmd, View}};
    let mut d = Drive::company();
    let usb = d.dir.join("usb").display().to_string();
    d.app.run(vec![Cmd::Act(Act::BackupSetup)]);
    d.frame(vec![], Modifiers::NONE);
    assert_eq!((d.sheet().text("prompt"), d.sheet().text("enforce")), ("Y", "N"));
    d.fill(&["", "somewhere"]);
    d.key(Key::F2);
    assert!(d.dialog().contains("Somewhere is not there now"), "{}", d.dialog());
    d.key(Key::Enter);
    assert!(d.app.msg.contains("Tuesday") && d.app.msg.contains("not a full folder path"), "{}", d.app.msg);
    d.key(Key::ArrowUp);
    while d.at() != "Tuesday" {
        d.key(Key::ArrowUp);
    }
    d.fill(&[&usb]);
    d.key(Key::ArrowUp);
    d.key(Key::F7);
    while d.at() != "prompt" {
        d.key(Key::Enter);
    }
    d.fill(&["n"]);
    assert_eq!((d.sheet().text("enforce"), d.sheet().f("enforce").unwrap().k.clone()), ("N", K::Show));
    assert!(d.dialog().ends_with("Save the backup settings ?"), "{}", d.dialog());
    d.key(Key::N);
    d.key(Key::ArrowUp);
    while d.at() != "prompt" {
        d.key(Key::ArrowDown);
    }
    d.fill(&["y", "y"]);
    if d.app.dlg.is_none() {
        d.key(Key::F2);
    }
    d.key(Key::Enter);
    assert_eq!(d.app.msg, "Backup settings saved");
    let p = Plan::load(&d.dir);
    assert_eq!((p.prompt, p.enforce, p.days[0].as_str()), (true, true, ""));
    assert!(p.days[1..].iter().all(|x| x.eq_ignore_ascii_case(&usb)), "{:?}", p.days);
    d.every_day("usb");
    d.app.run(vec![Cmd::Act(Act::Backup)]);
    assert_eq!(d.backups_in("usb"), 1, "{}", d.app.msg);
    std::fs::write(d.dir.join("usb").join("other.db"), "something else").unwrap();
    d.app.run(vec![Cmd::Act(Act::Companies)]);
    d.key(Key::B);
    let Some(Screen::Tab(t)) = d.app.stack.last() else { panic!("{}", d.app.msg) };
    assert_eq!((t.view, t.table.rows.len()), (View::Backups, 1));
    assert!(t.table.rows[0].cells[4].ends_with("usb"));
    d.key(Key::Enter);
    assert!(d.app.msg.contains("restored"), "{}", d.app.msg);
    let bad = d.dir.display().to_string();
    let mut p = Plan { days: std::array::from_fn(|n| if n == 0 { bad.clone() } else { String::new() }), ..Plan::default() };
    assert!(p.save(&d.dir).unwrap_err().starts_with(DAYS[0]));
}

#[test]
fn closing_warns_about_half_typed_text_and_a_first_company_but_not_about_reports() {
    use bookish::ui::{menu::Act, Cmd};
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    d.text("long name");
    d.app.asked_to_close();
    assert!(d.dialog().contains("not saved"), "{}", d.dialog());
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    d.app.asked_to_close();
    assert!(d.dialog().contains("Take a backup"), "nothing typed yet: {}", d.dialog());
    let mut d = Drive::company();
    d.app.run(vec![Cmd::Act(Act::Report(Report::Ledger))]);
    d.frame(vec![], Modifiers::NONE);
    d.fill(&["cash"]);
    d.key(Key::F2);
    assert!(matches!(d.app.stack.last(), Some(Screen::Tab(_))), "{}", d.app.msg);
    d.app.asked_to_close();
    assert!(d.dialog().contains("Take a backup"), "{}", d.dialog());
    let mut d = Drive::new();
    d.key(Key::N);
    d.text("first co");
    d.app.asked_to_close();
    assert!(d.dialog().contains("not saved") && !d.app.closing(), "{}", d.dialog());
    d.key(Key::Y);
    assert!(d.app.closing());
}

#[test]
fn the_restore_list_names_folders_it_could_not_open_and_remembers_old_ones() {
    use bookish::ui::{menu::Act, Cmd};
    let mut d = Drive::company();
    d.every_day("usb");
    d.app.run(vec![Cmd::Act(Act::Backup)]);
    d.every_day("new");
    d.app.run(vec![Cmd::Act(Act::Companies)]);
    d.key(Key::B);
    let Some(Screen::Tab(t)) = d.app.stack.last() else { panic!("{}", d.app.msg) };
    assert_eq!(t.table.rows.len(), 1, "the earlier folder is still searched");
    assert!(d.app.msg.contains("cannot be opened now") && d.app.msg.contains("new"), "{}", d.app.msg);
    d.key(Key::Escape);
    std::fs::rename(d.dir.join("usb"), d.dir.join("unplugged")).unwrap();
    d.key(Key::B);
    assert!(d.app.msg.contains("usb") && !d.app.msg.contains("no backups yet"), "{}", d.app.msg);
}

#[test]
fn unreadable_backup_settings_are_reported_and_the_backup_is_still_made() {
    let mut d = Drive::company();
    std::fs::write(d.dir.join("Backup Settings.txt"), b"Monday=D:\\\xe9\xff\r\n").unwrap();
    d.exit();
    d.key(Key::Y);
    assert!(d.dialog().contains("settings could not be read"), "{}", d.dialog());
    assert_eq!((d.app.closing(), d.backups_in("Backups")), (false, 1));
    d.key(Key::Enter);
    assert!(d.app.closing());
}

impl Drive {
    fn alternate_units(&mut self) {
        self.app.db.as_mut().unwrap().set_options(&[("altunit".into(), true)]).unwrap();
    }
    fn greyed(&self, key: &str) -> bool {
        self.sheet().f(key).unwrap().k == K::Show
    }
    fn pen(&mut self) {
        self.press(Key::F2, Modifiers::ALT);
        self.fill(&["pen", "", "", "", "pcs", "120", "960"]);
        assert_eq!((self.at().as_str(), self.sheet().text("altunit")), ("altunit", "Pcs."));
        assert!(["factor", "ctype", "sale_on", "purc_on", "def_sale", "def_purc", "altsale"].iter().all(|k| self.greyed(k)));
        self.fill(&["dozen"]);
        assert_eq!((self.at().as_str(), self.sheet().text("factor"), self.sheet().text("ctype")), ("factor", "1.000", "Dozen/Pcs."));
        self.fill(&["12", "pcs./"]);
        assert_eq!((self.at().as_str(), self.sheet().text("altoq")), ("tax", "10"), "{}", self.app.msg);
        self.fill(&["gst 18", "8471", "both", ""]);
        assert_eq!(self.sheet().f("altsale").unwrap().label, "Sales Price (Dozen)");
        self.fill(&["10", "115", "8"]);
        assert_eq!(self.at(), "mrp", "{}", self.app.msg);
        self.key(Key::F2);
        self.key(Key::Enter);
        assert!(self.app.msg.ends_with("saved"), "{}", self.app.msg);
        self.key(Key::Escape);
        self.key(Key::Enter);
    }
    fn info(&self, title: &str) -> String {
        self.sheet().info.iter().find(|i| i.0 == title).map_or(String::new(), |i| i.1.clone())
    }
}

#[test]
fn a_dozen_is_sold_by_choosing_the_unit_on_the_line() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.alternate_units();
    d.pen();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c", "", "pen", "5"]);
    assert_eq!((d.at().as_str(), d.sheet().grids[0].rows[0].c[2].t.as_str()), ("0:0:2", "Pcs."), "{}", d.app.msg);
    d.text("o");
    assert_eq!(d.sheet().matches().iter().map(|o| o.1.clone()).collect::<Vec<_>>(), ["Dozen"]);
    d.key(Key::Enter);
    assert_eq!((d.sheet().what.clone(), d.sheet().text("price")), (What::Price, "115.00"), "{}", d.app.msg);
    d.fill(&["110", ""]);
    let row = &d.sheet().grids[0].rows[0];
    assert_eq!([&row.c[2].t, &row.c[3].t, &row.c[4].t], ["Dozen", "110.00", "649.00"]);
    d.fill(&["sample i", "1"]);
    assert_eq!(d.sheet().what, What::Price, "an item without an alternate unit skips Unit");
    d.fill(&["", ""]);
    assert_eq!((d.at().as_str(), d.sheet().grids[0].foot[0].1.as_str()), ("0:2:0", ""));
    d.key(Key::ArrowUp);
    d.key(Key::ArrowUp);
    assert_eq!(d.at(), "0:0:0");
    let info = d.info("Item Info");
    assert!(info.contains("Cur. Stock: 120 Pcs. = 10 Dozen") && info.contains("5 Dozen = 60 Pcs."), "{info}");
    d.key(Key::F2);
    d.key(Key::F2);
    d.key(Key::Enter);
    d.key(Key::Enter);
    assert!(d.app.msg.contains("saved") || !d.app.last_file.as_os_str().is_empty(), "{}", d.app.msg);
    let db = d.app.db.as_mut().unwrap();
    db.set_options(&[("altunit".into(), false)]).unwrap();
    let id = db.conn.query_row("SELECT id FROM voucher", [], |r| r.get(0)).unwrap();
    let old = forms::from_draft(db, &voucher::load(db, id).unwrap()).unwrap();
    assert_eq!((old.grids[0].rows[0].c[2].t.as_str(), old.grids[0].rows[0].c[2].off, old.grids[0].foot[0].1.as_str()), ("Dozen", true, ""));
    let got: (i64, i64) = db.conn.query_row("SELECT qty,typed FROM voucher_item ORDER BY line LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(got, (60_000, 5_000));
}

#[test]
fn nothing_changes_while_alternate_units_are_off() {
    let mut d = Drive::company();
    d.press(Key::F2, Modifiers::ALT);
    assert!(d.sheet().f("altunit").is_none() && d.sheet().f("def_sale").is_none());
    d.key(Key::Escape);
    d.key(Key::Enter);
    d.press(Key::F8, Modifiers::ALT);
    assert_eq!(d.sheet().grids[0].cols[2].2, K::Show);
    d.key(Key::Escape);
    d.key(Key::Enter);
    d.app.run(vec![bookish::ui::Cmd::Act(bookish::ui::menu::Act::Report(Report::StockStatus))]);
    assert!(d.sheet().f("units").is_none());
}

#[test]
fn stock_status_can_be_shown_as_dozens_and_pieces() {
    let mut d = Drive::company();
    d.alternate_units();
    d.pen();
    d.app.run(vec![bookish::ui::Cmd::Act(bookish::ui::menu::Act::Report(Report::StockStatus))]);
    d.frame(vec![], Modifiers::NONE);
    assert!(d.sheet().f("compound").unwrap().off);
    d.fill(&["", "both", "y"]);
    let Some(Screen::Tab(t)) = d.app.stack.last() else { panic!("{}", d.app.msg) };
    assert_eq!(t.table.rows[0].cells[2], "10 Dozen");
}


impl Drive {
    fn click(&mut self, x: f32, y: f32) {
        let p = egui::pos2(x, y);
        self.frame(vec![Event::PointerMoved(p)], Modifiers::NONE);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE }], Modifiers::NONE);
        }
        self.frame(vec![], Modifiers::NONE);
    }
    fn click_cell(&mut self, row: usize, col: usize) {
        let g = &self.sheet().grids[0];
        let (num, x) = (g.num, 36.0 + g.cols[..col].iter().map(|c| c.1).sum::<f32>() + 20.0);
        let head = self.rect_of_first(num);
        let first = self.texts().into_iter().filter(|t| t.0 == "1" && (t.1.left() - head.left()).abs() < 3.0 && t.1.top() > head.bottom()).map(|t| t.1.center().y).fold(f32::MAX, f32::min);
        let pitch = first - head.center().y;
        self.click(head.left() - 4.0 + x, first + pitch * row as f32);
    }
    fn rect_of_first(&mut self, name: &str) -> egui::Rect {
        self.texts().into_iter().find(|t| t.0 == name).unwrap_or_else(|| panic!("{name} is not on the screen")).1
    }
}

#[test]
fn every_click_on_a_voucher_does_something() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.frame(vec![], Modifiers::NONE);
    d.click_cell(5, 0);
    assert_eq!(d.at(), "0:0:0", "a row further down goes to the first empty row");
    assert!(d.sheet().edit.is_some(), "a list field opens its list");
    d.text("sample");
    d.click_cell(0, 1);
    assert_eq!((d.at().as_str(), d.sheet().grids[0].rows[0].c[0].t.as_str()), ("0:0:1", "Sample item"), "typed text is kept: {}", d.app.msg);
    d.text("2");
    d.click_cell(0, 3);
    assert_eq!(d.sheet().title, "Item Price & Discount", "a click on the price asks for price and discount, as Enter does");
    d.text("100");
    d.tap("OK (F2)");
    d.click_cell(0, 1);
    let row = &d.sheet().grids[0].rows[0];
    assert_eq!((row.c[1].t.as_str(), row.c[3].t.as_str(), row.c[4].t.as_str()), ("2", "100.00", "236.00"), "the amount follows");
    d.click_cell(0, 1);
    assert_eq!(d.sheet().edit.as_deref(), Some("2"), "a second click edits the value");
    d.click_cell(0, 4);
    assert!(d.app.msg.contains("Amount") && d.app.msg.contains("filled in for you"), "{}", d.app.msg);
    d.click_cell(0, 0);
    d.text("nothing like this");
    d.click_cell(0, 1);
    assert!(d.at() == "0:0:0" && !d.app.msg.is_empty(), "{}", d.app.msg);
}

#[test]
fn a_click_on_the_page_closes_the_menu_and_counts() {
    let mut d = Drive::company();
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.frame(vec![], Modifiers::NONE);
    d.click(130.0, 19.0);
    d.click_cell(0, 0);
    assert_eq!((d.at().as_str(), d.sheet().edit.is_some()), ("0:0:0", true), "{}", d.app.msg);
    d.text("sam");
    assert_eq!(d.sheet().edit.as_deref(), Some("sam"), "typing goes to the field, not the menu");
}

#[test]
fn yes_no_fields_change_with_a_second_click_and_shaky_clicks_count() {
    use bookish::ui::{menu::Act, Cmd};
    let mut d = Drive::company();
    d.app.run(vec![Cmd::Act(Act::Options)]);
    d.frame(vec![], Modifiers::NONE);
    let f = d.sheet().head[1].clone();
    let label = d.rect_of(&f.label);
    let p = egui::pos2(label.left() - 4.0 + f.at.2 + 10.0, label.center().y);
    d.click(p.x, p.y);
    assert_eq!((d.at().as_str(), d.sheet().text(f.key)), (f.key, "N"));
    d.click(p.x, p.y);
    assert_eq!(d.sheet().text(f.key), "Y");
    d.frame(vec![Event::PointerMoved(p)], Modifiers::NONE);
    let b = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    d.frame(vec![b(p, true)], Modifiers::NONE);
    let q = p + egui::vec2(9.0, 2.0);
    d.frame(vec![Event::PointerMoved(q)], Modifiers::NONE);
    d.frame(vec![b(q, false)], Modifiers::NONE);
    assert_eq!(d.sheet().text(f.key), "N", "a hand that moves a little still clicks");
}

#[test]
fn the_keys_at_the_bottom_can_be_clicked_and_errors_show_at_the_field() {
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    d.frame(vec![], Modifiers::NONE);
    d.key(Key::F2);
    d.key(Key::Enter);
    assert!(!d.app.msg.is_empty() && d.app.dlg.is_none(), "an empty name is refused: {}", d.dialog());
    let shown = |d: &Drive| {
        let m = d.app.msg.clone();
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1366.0, 768.0))), ..Default::default() };
        (m, input)
    };
    let (m, input) = shown(&d);
    let mut seen = vec![];
    let app = &mut d.app;
    let out = d.ctx.run(input, |c| app.ui(c));
    for s in &out.shapes {
        if let egui::Shape::Text(t) = &s.shape {
            seen.push((t.galley.text().to_string(), t.pos));
        }
    }
    assert_eq!(seen.iter().filter(|x| x.0 == m).count(), 1, "at the field, and nowhere else: {seen:?}");
    let esc = seen.iter().find(|x| x.0 == "Esc - Quit").unwrap().1;
    d.click(esc.x + 5.0, esc.y + 5.0);
    assert!(d.dialog().contains("quit"), "{}", d.dialog());
}

#[test]
fn the_menu_slides_over_the_page_and_its_state_is_remembered() {
    let both = Modifiers { ctrl: true, alt: true, command: true, ..Modifiers::NONE };
    let mut d = Drive::company();
    assert!(d.app.menu_shown());
    d.tap("Menu");
    assert!(!d.app.menu_shown(), "the button hides it");
    let again = App::new(d.dir.clone(), april(1)).unwrap();
    drop(again);
    d.press(Key::F8, Modifiers::ALT);
    d.press(Key::M, both);
    assert!(d.app.menu_shown() && !d.app.stack.is_empty(), "the key opens it over an entry");
    d.click(900.0, 600.0);
    assert!(!d.app.menu_shown(), "a click beside it hides it");
    d.press(Key::M, both);
    d.key(Key::Escape);
    assert!(!d.app.menu_shown() && d.app.dlg.is_none(), "so does Esc, without leaving the entry");
    d.key(Key::Escape);
    d.key(Key::Y);
    assert!(d.app.stack.is_empty() && !d.app.menu_shown(), "it stays hidden, as it was left");
    d.key(Key::ArrowDown);
    assert!(d.app.menu_shown(), "arrow keys still bring it up");
    d.press(Key::M, both);
    d.press(Key::M, both);
    assert!(d.app.menu_shown());
    assert!(std::fs::read_to_string(d.dir.join("Screen Settings.txt")).unwrap().contains("Menu=Y"));
}

impl Drive {
    fn shown(&mut self) -> Vec<(String, egui::Pos2)> {
        self.texts().into_iter().map(|x| (x.0, x.1.center())).collect()
    }
    fn texts(&mut self) -> Vec<(String, egui::Rect, egui::Rect)> {
        fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Rect, egui::Rect)>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
                egui::Shape::Text(t) => out.push((t.galley.text().trim().to_string(), t.visual_bounding_rect(), clip)),
                _ => {}
            }
        }
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)), focused: true, ..Default::default() };
        let app = &mut self.app;
        let mut out = vec![];
        for s in self.ctx.run(input, |c| app.ui(c)).shapes {
            walk(&s.shape, s.clip_rect, &mut out);
        }
        out
    }
    fn spot(&mut self, name: &str) -> egui::Pos2 {
        let all = self.shown();
        all.iter().rev().find(|x| x.0 == name).unwrap_or_else(|| panic!("{name} is not on the screen: {:?}", all.iter().map(|x| &x.0).collect::<Vec<_>>())).1
    }
    fn scrolled_to(&mut self, name: &str) -> bool {
        let reachable = |d: &mut Drive| d.texts().iter().any(|t| t.0 == name && t.2.contains(t.1.center()));
        let wheel = |d: &mut Drive, by: f32| {
            d.frame(vec![Event::PointerMoved(d.app.menu_rect().center())], Modifiers::NONE);
            d.frame(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: egui::vec2(0.0, by), modifiers: Modifiers::NONE }], Modifiers::NONE);
            for _ in 0..20 {
                d.frame(vec![], Modifiers::NONE);
            }
        };
        if reachable(self) {
            return true;
        }
        wheel(self, 5000.0);
        for _ in 0..80 {
            if reachable(self) {
                return true;
            }
            wheel(self, -150.0);
        }
        false
    }
    fn tap(&mut self, name: &str) {
        if name == "Menu" && !self.sees("Menu") {
            return self.press(Key::M, Modifiers::CTRL | Modifiers::ALT);
        }
        if self.app.menu_shown() {
            self.scrolled_to(name);
        }
        let p = self.spot(name);
        self.click(p.x, p.y);
    }
    fn pending(&self, name: &str) -> Vec<i64> {
        voucher::pending_bills(self.app.db.as_ref().unwrap(), self.account(name), VType::Sales, 0, april(1)).unwrap().iter().map(|b| b.pending).collect()
    }
}

#[test]
fn every_menu_section_opens_from_every_other_by_click() {
    const NAMES: [&str; 6] = ["Administration", "Transactions", "Display", "Printing", "Help", "Favourites"];
    let mut d = Drive::company();
    for from in NAMES {
        for to in NAMES {
            d.tap(from);
            d.tap(to);
            assert!(d.app.menu_shown() && d.app.dlg.is_none(), "{from} to {to}");
        }
    }
}

#[test]
fn a_quantity_without_an_item_is_not_dropped_silently() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c", "", "sample i", "2", ""]);
    d.key(Key::F2);
    d.click_cell(1, 1);
    d.text("3");
    d.tap("Save (F2)");
    assert!(d.app.msg.contains("Line 2 has a quantity but no item"), "{}", d.dialog());
}

#[test]
fn a_receipt_by_mouse_asks_which_bills_it_settles() {
    for button in ["Save (F2)", "F2 - Done"] {
        let mut d = Drive::company();
        d.party("sample customer", "sundry d");
        d.item();
        d.sale();
        d.done();
        d.done();
        d.key(Key::Enter);
        d.key(Key::N);
        d.key(Key::Escape);
        if d.app.dlg.is_some() {
            d.key(Key::Y);
        }
        let before = d.pending("Sample customer");
        assert_eq!(before.len(), 1, "{}", d.app.msg);
        d.press(Key::F6, Modifiers::ALT);
        d.fill(&["", "", "cash", ""]);
        d.click_cell(0, 0);
        d.text("sample c");
        d.click_cell(0, 1);
        d.text("300");
        d.tap(button);
        assert_eq!(d.sheet().title, "Bill-by-bill Adjustment of Amount", "{button}: {}", d.dialog());
        d.key(Key::Escape);
        if d.app.dlg.is_some() {
            d.key(Key::Y);
        }
        d.tap(button);
        assert!(d.dialog().ends_with("Save this voucher ?"), "it asks once, not for ever: {}", d.dialog());
        d.tap("No");
        d.click_cell(0, 1);
        d.key(Key::Enter);
        assert_eq!(d.sheet().title, "Bill-by-bill Adjustment of Amount");
        d.fill(&["1/"]);
        d.tap("OK (F2)");
        d.tap(button);
        d.tap("Yes");
        assert_eq!(d.pending("Sample customer")[0], before[0] - 30_000, "{}", d.app.msg);
    }
}

#[test]
fn an_opening_balance_by_mouse_asks_for_its_bills() {
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    d.fill(&["old debtor", "", "", "sundry d"]);
    d.text("5000");
    d.tap("Save (F2)");
    assert_eq!(d.sheet().title, "Opening Bill References", "{}", d.dialog());
    d.key(Key::Escape);
    if d.app.dlg.is_some() {
        d.key(Key::Y);
    }
    d.tap("Save (F2)");
    assert_eq!(d.dialog(), "Save this master ?");
}

#[test]
fn a_journal_line_is_debit_or_credit_never_both() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.press(Key::F7, Modifiers::ALT);
    d.frame(vec![], Modifiers::NONE);
    d.click_cell(0, 1);
    d.text("cash");
    d.click_cell(0, 2);
    d.text("500");
    d.click_cell(0, 3);
    d.text("200");
    d.click_cell(0, 4);
    let c = &d.sheet().grids[0].rows[0].c;
    assert_eq!((c[0].t.as_str(), c[2].t.as_str(), c[3].t.as_str()), ("C", "", "200.00"), "{}", d.app.msg);
}

#[test]
fn nothing_behind_a_question_can_be_clicked() {
    let mut d = Drive::company();
    d.press(Key::F2, Modifiers::ALT);
    d.text("pen");
    d.key(Key::Enter);
    d.press(Key::M, Modifiers { ctrl: true, alt: true, command: true, ..Modifiers::NONE });
    d.tap("Exit");
    let asked = d.dialog();
    assert!(d.app.dlg.is_some());
    d.tap("Display");
    assert!(!d.shown().iter().any(|x| x.0 == "Trial Balance"), "the menu behind the question stays as it was");
    d.tap("Menu");
    assert_eq!((d.app.stack.len(), d.dialog()), (1, asked));
}

#[test]
fn a_double_click_on_yes_answers_one_question() {
    let mut d = Drive::company();
    d.press(Key::F4, Modifiers::NONE);
    d.tap("Exit");
    let p = d.spot("No");
    d.click(p.x, p.y);
    d.tap("Exit");
    d.click(p.x, p.y);
    assert!(d.app.dlg.is_some(), "a second click at the same place straight after is the tail of a double click");
    for _ in 0..40 {
        d.frame(vec![], Modifiers::NONE);
    }
    d.click(p.x, p.y);
    assert!(d.app.dlg.is_none());
}

#[test]
fn a_report_under_other_screens_is_up_to_date_when_you_come_back() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.open(Report::TrialGrouped);
    d.key(Key::F2);
    let before = d.tab().table.csv();
    d.press(Key::F5, Modifiers::ALT);
    d.fill(&["", "", "cash", "", "sample c", "100"]);
    while d.app.dlg.is_none() {
        d.key(Key::F2);
    }
    d.key(Key::Y);
    assert!(d.app.msg.contains("saved"), "{}", d.app.msg);
    d.key(Key::Escape);
    if d.app.dlg.is_some() {
        d.key(Key::Y);
    }
    assert_ne!(d.tab().table.csv(), before);
}

impl Drive {
    fn cut(&mut self) -> std::collections::BTreeSet<String> {
        for _ in 0..3 {
            self.frame(vec![], Modifiers::NONE);
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, self.size);
        let part = |r: egui::Rect, clip: egui::Rect| r.left() < clip.left() - 1.0 || r.right() > clip.right() + 1.0;
        let all = self.texts();
        let whole: std::collections::BTreeSet<_> = all.iter().filter(|x| !part(x.1, x.2.intersect(screen))).map(|x| (x.0.clone(), x.1.top() as i32)).collect();
        all.iter().filter(|x| !x.0.is_empty() && x.2.y_range().contains(x.1.center().y) && !whole.contains(&(x.0.clone(), x.1.top() as i32))).map(|x| x.0.clone()).collect()
    }
}

#[test]
fn no_text_is_cut_in_the_smallest_window() {
    no_text_is_cut(1.0, egui::vec2(1000.0, 660.0));
}

#[test]
fn no_text_is_cut_under_the_menu_bar() {
    no_text_is_cut(1.0, egui::vec2(1366.0, 768.0));
    no_text_is_cut(1.0, egui::vec2(1280.0, 720.0));
}

#[test]
fn no_text_is_cut_when_windows_makes_everything_larger() {
    no_text_is_cut(1.25, egui::vec2(1000.0, 660.0));
}

fn no_text_is_cut(scale: f32, size: egui::Vec2) {
    use bookish::ui::{menu::{self, Act}, Cmd};
    let mut d = Drive::company();
    d.party("shree ganesh traders and suppliers meerut", "sundry d");
    d.party("main supplier", "sundry c");
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "shree", "", "sample i", "9999", "98765", ""]);
    for k in [Key::F2, Key::F2, Key::F2, Key::Y, Key::N] {
        d.key(k);
    }
    assert!(d.app.msg.contains("saved"), "{}", d.dialog());
    d.app.db.as_mut().unwrap().set_options(&["quotation", "orders", "challan", "godown", "brs", "altunit", "pricelist_sale", "pricelist_purc"].map(|k| (k.to_string(), true))).unwrap();
    bookish::ui::fonts::install(&d.ctx);
    d.size = size;
    d.ctx.set_pixels_per_point(scale);
    let mut seen = vec![];
    let mut bad = vec![];
    for act in menu::SECTIONS.iter().flat_map(|s| menu::parse(s.1).unwrap()).filter_map(|n| n.act) {
        if matches!(act, Act::Planned | Act::Backup) || seen.contains(&act) {
            continue;
        }
        seen.push(act);
        d.app.stack.clear();
        d.app.dlg = None;
        d.app.run(vec![Cmd::Act(act)]);
        d.app.msg.clear();
        d.app.dlg = None;
        let mut found = d.cut();
        if let Act::Report(_) = act {
            for (k, t) in [("account", "shree"), ("item", "sample")] {
                let Some(Screen::Sheet(s)) = d.app.stack.last_mut() else { continue };
                if let Some(i) = s.head.iter().position(|f| f.key == k && f.id == 0) {
                    s.pos = Pos::Head(i);
                    d.fill(&[t]);
                }
            }
            if let Some(Screen::Sheet(s)) = d.app.stack.last_mut() {
                s.head.iter_mut().filter(|f| f.key == "compound").for_each(|f| f.off = false);
                found.append(&mut d.cut());
                d.done();
            }
            let mut left = d.cut();
            for _ in 0..12 {
                d.key(Key::ArrowRight);
                let now = d.cut();
                left.retain(|x| now.contains(x));
            }
            found.append(&mut left);
        }
        if !found.is_empty() {
            bad.push(format!("{act:?}: {found:?}"));
        }
    }
    d.app.dlg = None;
    d.modify(Master::Item, "Sample item");
    d.done();
    assert!(matches!(d.sheet().what, What::Levels(true)), "{}", d.app.msg);
    let found = d.cut();
    if !found.is_empty() {
        bad.push(format!("price levels: {found:?}"));
    }
    d.modify(Master::Account, "Main supplier");
    assert!(d.spot("Price Category for Purchase (A - Z)").x > 0.0);
    let found = d.cut();
    if !found.is_empty() {
        bad.push(format!("party: {found:?}"));
    }
    d.app.stack.clear();
    d.app.run(vec![Cmd::Act(Act::Voucher(VType::Sales, menu::Op::Add))]);
    let Some(Screen::Sheet(s)) = d.app.stack.last_mut() else { panic!() };
    s.reprice = true;
    d.app.run(vec![]);
    assert_eq!(d.dialog(), ASK);
    let found = d.cut();
    if !found.is_empty() {
        bad.push(format!("price question: {found:?}"));
    }
    assert!(seen.len() > 60 && bad.is_empty(), "{} screens looked at\n{}", seen.len(), bad.join("\n"));
}

#[test]
fn the_window_is_always_full_size() {
    let w = bookish::ui::window();
    assert_eq!(w.inner_size, None, "a starting size wins over full screen when the app opens");
    assert_eq!(w.maximized, Some(true));
    assert_ne!(w.maximize_button, Some(false), "without its button Windows stretches the full-size window under the taskbar");
    assert_ne!(w.minimize_button, Some(false), "it can still be put away to the taskbar");
}

const ASK: &str = "Update prices of all items according to the new price category ?";

impl Drive {
    fn switch_on(&mut self, keys: &[&str]) {
        self.app.db.as_mut().unwrap().set_options(&keys.iter().map(|k| (k.to_string(), true)).collect::<Vec<_>>()).unwrap();
    }
    fn options_off(&mut self, keys: &[&str]) {
        self.app.db.as_mut().unwrap().set_options(&keys.iter().map(|k| (k.to_string(), false)).collect::<Vec<_>>()).unwrap();
    }
    fn modify(&mut self, k: Master, name: &str) {
        let db = self.app.db.as_ref().unwrap();
        let id = match k {
            Master::Item => db.items().unwrap().into_iter().find(|i| i.name == name).unwrap().id,
            _ => db.accounts().unwrap().into_iter().find(|a| a.name == name).unwrap().id,
        };
        self.app.stack.clear();
        self.app.dlg = None;
        let s = forms::master_sheet(self.app.db.as_ref().unwrap(), k, id).unwrap();
        self.app.run(vec![Cmd::Push(Screen::Sheet(Box::new(s)))]);
        self.frame(vec![], Modifiers::NONE);
    }
    fn levels(&self, sale: bool) -> Vec<(String, i64, i64, i64, i64)> {
        self.app.db.as_ref().unwrap().items().unwrap()[0].levels.iter().filter(|l| l.sale == sale).map(|l| (l.cat.clone(), l.price, l.alt_price, l.mrp, l.disc)).collect()
    }
    fn heads(&self) -> Vec<String> {
        let g = &self.sheet().grids[0];
        (0..g.cols.len()).map(|n| g.head(n).to_string()).collect()
    }
    fn wheel(&mut self, lines: f32) {
        let p = self.spot("Category") + egui::vec2(40.0, 60.0);
        self.frame(vec![Event::PointerMoved(p)], Modifiers::NONE);
        self.frame(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, lines), modifiers: Modifiers::NONE }], Modifiers::NONE);
        self.frame(vec![], Modifiers::NONE);
    }
}

#[test]
fn saving_an_item_asks_for_its_sales_then_purchase_price_levels() {
    let mut d = Drive::company();
    d.switch_on(&["pricelist_sale", "pricelist_purc"]);
    d.alarms(&[("hsn", "0")]);
    d.press(Key::F2, Modifiers::ALT);
    d.fill(&["pen", "", "", "", "pcs"]);
    d.key(Key::F2);
    assert_eq!((d.sheet().what.clone(), d.sheet().title.as_str(), d.sheet().text("item")), (What::Levels(true), "Sales Price Levels", "Pen"), "{}", d.dialog());
    assert_eq!(d.heads(), ["Category", "Price (Pcs.)", "MRP (Pcs.)", "Discount (%)"]);
    let rows = &d.sheet().grids[0].rows;
    assert_eq!((rows.len(), rows[0].c[0].t.as_str(), rows[25].c[0].t.as_str()), (26, "A", "Z"));
    assert_eq!(d.at(), "0:0:1");
    d.key(Key::Escape);
    assert_eq!(d.sheet().text("name"), "Pen");
    assert!(d.app.db.as_ref().unwrap().items().unwrap().is_empty());
    d.key(Key::F2);
    d.fill(&["9.5", "12", "5"]);
    assert_eq!(d.at(), "0:1:1");
    d.tap("OK (F2)");
    assert_eq!((d.sheet().what.clone(), d.sheet().title.as_str()), (What::Levels(false), "Purchase Price Levels"), "{}", d.dialog());
    d.fill(&["8"]);
    d.key(Key::F2);
    assert_eq!(d.dialog(), "Save this master ?");
    d.tap("No");
    d.key(Key::F2);
    assert_eq!((d.sheet().what.clone(), d.sheet().grids[0].rows[0].c[1].t.as_str()), (What::Levels(true), "9.50"), "it asks again on the next save");
    d.key(Key::F2);
    d.key(Key::F2);
    d.key(Key::Enter);
    assert!(d.app.msg.ends_with("saved"), "{}", d.app.msg);
    assert_eq!(d.levels(true), [("A".into(), 950, 0, 1200, 500)]);
    assert_eq!(d.levels(false), [("A".into(), 800, 0, 0, 0)]);
    assert!(d.sheet().levels.is_empty(), "the next new item starts blank");
}

#[test]
fn price_levels_of_a_dozen_item_work_by_mouse_and_are_shown_again() {
    let mut d = Drive::company();
    d.alternate_units();
    d.pen();
    d.switch_on(&["pricelist_sale"]);
    d.modify(Master::Item, "Pen");
    d.tap("Save (F2)");
    assert_eq!(d.sheet().what, What::Levels(true), "{}", d.dialog());
    assert_eq!(d.heads(), ["Category", "Price (Pcs.)", "Price (Dozen)", "MRP (Pcs.)", "Discount (%)"]);
    d.click_level(1, 1);
    d.text("9");
    d.click_level(0, 2);
    d.text("110");
    d.tap("A");
    assert!(d.app.msg.contains("Category is filled in"), "{}", d.app.msg);
    for _ in 0..12 {
        d.wheel(-3.0);
    }
    assert_eq!(d.at().split(':').nth(1), Some("25"));
    d.tap("Z");
    d.click_level(8, 1);
    d.text("7");
    d.key(Key::Enter);
    for _ in 0..12 {
        d.wheel(3.0);
    }
    assert_eq!(d.at().split(':').nth(1), Some("0"));
    d.key(Key::F9);
    assert_eq!((d.sheet().grids[0].rows.len(), d.sheet().grids[0].rows[0].c[0].t.as_str(), d.sheet().grids[0].rows[0].c[2].t.as_str()), (26, "A", ""));
    d.click_level(0, 2);
    d.text("110");
    d.tap("OK (F2)");
    assert_eq!(d.dialog(), "Save this master ?");
    d.tap("Yes");
    assert_eq!(d.levels(true), [("A".into(), 0, 11_000, 0, 0), ("B".into(), 900, 0, 0, 0), ("Z".into(), 700, 0, 0, 0)], "{}", d.app.msg);
    d.modify(Master::Item, "Pen");
    d.press(Key::F12, Modifiers::NONE);
    d.press(Key::F2, Modifiers::ALT);
    d.press(Key::F12, Modifiers::ALT);
    assert_eq!(d.sheet().levels.len(), 3, "a copy carries the levels like the rest of the item: {}", d.app.msg);
    d.modify(Master::Item, "Pen");
    d.key(Key::F2);
    assert_eq!(d.sheet().grids[0].rows[0].c[2].t, "110.00");
    d.key(Key::Escape);
    d.options_off(&["pricelist_sale"]);
    d.key(Key::F2);
    assert_eq!(d.dialog(), "Save this master ?");
    d.key(Key::Enter);
    assert_eq!(d.levels(true).len(), 3, "switching the option off keeps what was entered");
}

#[test]
fn the_last_level_cell_accepts_the_list() {
    let mut d = Drive::company();
    d.switch_on(&["pricelist_purc"]);
    d.alarms(&[("hsn", "0")]);
    d.press(Key::F2, Modifiers::ALT);
    d.fill(&["pen", "", "", "", "pcs"]);
    d.key(Key::F2);
    assert_eq!(d.sheet().what, What::Levels(false), "only the side that is switched on is asked");
    for _ in 0..26 * 3 {
        d.key(Key::Enter);
    }
    assert_eq!(d.dialog(), "Save this master ?");
}

#[test]
fn party_accounts_get_a_price_category_for_each_side_at_the_end() {
    let mut d = Drive::company();
    d.switch_on(&["pricelist_sale"]);
    d.press(Key::F1, Modifiers::ALT);
    d.fill(&["anand", "", "", "sundry d"]);
    let s = d.sheet();
    let last: Vec<_> = s.head.iter().rev().take(2).rev().map(|f| (f.key, f.label.as_str(), f.k == K::Show, f.off)).collect();
    assert_eq!(last, [("sale_cat", "Price Category for Sale (A - Z)", false, false), ("purc_cat", "Price Category for Purchase (A - Z)", true, false)]);
    for _ in 0..40 {
        if d.at() != "sale_cat" {
            d.key(Key::Enter);
        }
    }
    assert_eq!(d.at(), "sale_cat", "{}", d.app.msg);
    d.key(Key::Enter);
    assert_eq!((d.dialog().as_str(), d.sheet().text("sale_cat")), ("Save this master ?", ""), "a blank category is passed with one Enter");
    d.key(Key::Escape);
    d.text("b");
    d.key(Key::Enter);
    assert_eq!(d.sheet().text("sale_cat"), "B");
    d.tap("No");
    d.key(Key::F2);
    d.key(Key::Enter);
    assert!(d.app.msg.ends_with("saved"), "{}", d.app.msg);
    d.modify(Master::Account, "Anand");
    assert_eq!(d.sheet().text("sale_cat"), "B");
    d.tap("B");
    d.tap("No category");
    assert_eq!(d.sheet().text("sale_cat"), "");
    d.modify(Master::Account, "Anand");
    d.tap("B");
    d.key(Key::Enter);
    assert_eq!(d.sheet().text("sale_cat"), "B", "opening the list keeps the letter that was there");
    d.options_off(&["pricelist_sale"]);
    d.switch_on(&["pricelist_purc"]);
    d.modify(Master::Account, "Anand");
    let s = d.sheet();
    assert_eq!((s.f("sale_cat").unwrap().k == K::Show, s.f("purc_cat").unwrap().k == K::Show), (true, false));
    d.key(Key::F2);
    d.key(Key::Enter);
    let a = d.app.db.as_ref().unwrap().accounts().unwrap().into_iter().find(|a| a.name == "Anand").unwrap();
    assert_eq!(a.extra.get("sale_cat").map(String::as_str), Some("B"), "a greyed category is kept");
    d.press(Key::F1, Modifiers::ALT);
    d.fill(&["rent", "", "", "expenses (ind"]);
    assert!(d.sheet().f("sale_cat").unwrap().off && d.sheet().f("purc_cat").unwrap().off);
}

#[test]
fn nothing_changes_while_price_lists_are_off() {
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    assert!(d.sheet().f("sale_cat").is_none() && d.sheet().f("purc_cat").is_none());
    d.app.run(vec![Cmd::Act(Act::Options)]);
    let last: Vec<_> = d.sheet().head.iter().rev().take(2).rev().map(|f| (f.label.clone(), f.t.clone())).collect();
    assert_eq!(last, [("Multiple Price List for Items (Sales)".to_string(), "N".to_string()), ("Multiple Price List for Items (Purchase)".into(), "N".into())]);
}

impl Drive {
    fn click_level(&mut self, row: usize, col: usize) {
        let s = self.sheet();
        let cur = if let Pos::Cell(_, r, _) = s.pos { r } else { 0 };
        let top = (cur + 1).saturating_sub(s.grids[0].show);
        let cat = s.grids[0].rows[top + row].c[0].t.clone();
        let y = self.spot(&cat).y;
        let head = self.sheet().grids[0].head(col).to_string();
        let right = self.texts().into_iter().find(|t| t.0 == head).unwrap().1.right();
        self.click(right - 10.0, y);
    }
    fn price_lists(&mut self) {
        self.alternate_units();
        self.switch_on(&["pricelist_sale"]);
        let level = |cat: &str, price, alt_price, disc| Level { sale: true, cat: cat.into(), price, alt_price, disc, ..Default::default() };
        let db = self.app.db.as_mut().unwrap();
        let alt = AltUnit { unit_id: 4, factor: 12_000, main_per_alt: true, sale_on: 2, sale_price: 11_500, ..Default::default() };
        let levels = vec![level("A", 950, 11_000, 0), level("B", 900, 0, 0), level("D", 0, 0, 1000)];
        db.save_item(&Item { name: "Pen".into(), group_id: 1, unit_id: 1, tax: 1800, sale_price: 1000, purchase_price: 800, alt: Some(alt), levels, ..Default::default() }).unwrap();
        let group_id = db.groups().unwrap().iter().find(|g| g.name == "Sundry Debtors").unwrap().id;
        for (name, cat) in [("Anand", "A"), ("Arun", "A"), ("Bala", "B"), ("Chand", "C"), ("Deepak", "D"), ("Gopal", "")] {
            let extra = [("sale_cat".to_string(), cat.to_string())].into();
            db.save_account(&Account { name: name.into(), group_id, state: "09".into(), extra, ..Default::default() }).unwrap();
        }
    }
    fn bill_for(&mut self, party: &str) {
        self.app.stack.clear();
        self.press(Key::F8, Modifiers::ALT);
        self.fill(&["", "", party, ""]);
    }
    fn repick(&mut self, party: &str) {
        let now = self.sheet().text("party").to_string();
        self.tap(&now);
        self.text(party);
        self.key(Key::Enter);
    }
    fn prices(&self) -> Vec<String> {
        self.sheet().grids[0].rows.iter().filter(|r| !r.c[0].t.is_empty()).map(|r| format!("{} {}", r.c[3].t, r.c[4].t)).collect()
    }
    fn total(&self) -> String {
        self.sheet().grids[1].foot[1].1.clone()
    }
}

#[test]
fn a_bill_takes_the_partys_price_list_and_asks_before_changing_it() {
    let mut d = Drive::company();
    d.price_lists();
    d.bill_for("anand");
    d.fill(&["pen", "5", "dozen"]);
    assert_eq!(d.sheet().text("price"), "110.00", "{}", d.app.msg);
    d.fill(&["", "", "pen", "2", ""]);
    assert_eq!(d.sheet().text("price"), "9.50", "{}", d.app.msg);
    d.fill(&["", ""]);
    assert_eq!(d.prices(), ["110.00 649.00", "9.50 22.42"]);
    assert!(!d.sheet().note.contains("Category") && d.info("Item Info").is_empty());

    let listed = ["110.00 649.00", "9.50 22.42"];
    let b_prices = ["115.00 678.50", "9.00 21.24"];
    d.repick("bala");
    assert_eq!((d.dialog().as_str(), d.app.dlg.as_ref().unwrap().sel, d.at().as_str()), (ASK, 0, "party"), "Yes is preselected and the cursor waits on Party");
    d.key(Key::Escape);
    assert_eq!((d.prices(), d.sheet().text("party"), d.at().as_str()), (listed.map(String::from).to_vec(), "Bala", "narr"), "Esc is No");
    d.repick("bala");
    assert!(d.app.dlg.is_none(), "the same party is not asked about");
    d.repick("anand");
    d.key(Key::N);
    assert_eq!((d.prices(), d.at().as_str()), (listed.map(String::from).to_vec(), "narr"));
    d.repick("arun");
    assert!(d.app.dlg.is_none(), "the same category is not asked about");
    let now = d.sheet().text("party").to_string();
    d.tap(&now);
    d.tap("Bala");
    assert_eq!((d.dialog().as_str(), d.at().as_str()), (ASK, "party"));
    d.key(Key::Enter);
    assert_eq!((d.prices(), d.total(), d.at()), (b_prices.map(String::from).to_vec(), "699.74".to_string(), "narr".to_string()), "Enter is Yes");
    d.repick("chand");
    d.key(Key::Y);
    assert_eq!(d.prices(), b_prices, "a list without a price for the item leaves the line");
    d.repick("gopal");
    d.tap("Yes");
    assert_eq!(d.prices(), ["115.00 678.50", "10.00 23.60"], "a party without a category gets the item's price");
    d.repick("cash");
    assert!(d.app.dlg.is_none(), "neither has a category");
    d.repick("anand");
    d.key(Key::Y);
    assert_eq!(d.prices(), listed);
    d.repick("deepak");
    d.key(Key::Y);
    assert_eq!(d.prices(), ["103.50 610.66", "9.00 21.24"], "the item's price less the list's discount");
    d.repick("anand");
    d.key(Key::Y);
    assert_eq!(d.prices(), listed, "a list without a discount clears it");

    d.click_cell(0, 3);
    d.fill(&["100", ""]);
    d.repick("bala");
    d.key(Key::Y);
    assert_eq!(d.prices(), b_prices, "a typed price is replaced too");
}

#[test]
fn a_new_line_takes_the_list_price_or_the_items_own() {
    let mut d = Drive::company();
    d.price_lists();
    for (party, unit, price, disc) in [("chand", "", "10.00", ""), ("chand", "dozen", "115.00", ""), ("gopal", "", "10.00", ""), ("bala", "dozen", "108.00", ""), ("deepak", "", "10.00", "10"), ("deepak", "dozen", "115.00", "10")] {
        d.bill_for(party);
        d.fill(&["pen", "1", unit]);
        assert_eq!((d.sheet().what.clone(), d.sheet().text("price"), d.sheet().text("disc").trim_end_matches(".00")), (What::Price, price, disc), "{party} {unit} {}", d.app.msg);
    }
    d.bill_for("anand");
    d.fill(&["pen", "1", "dozen", "", ""]);
    d.click_cell(0, 2);
    d.text("pcs");
    d.key(Key::Enter);
    assert_eq!((d.sheet().what.clone(), d.sheet().text("price")), (What::Price, "9.50"), "changing the unit prices the line again");
    d.bill_for("anand");
    d.repick("bala");
    assert!(d.app.dlg.is_none(), "nothing to ask without item lines");
    d.app.stack.clear();
    d.press(Key::F9, Modifiers::ALT);
    d.fill(&["", "", "anand", "", "pen", "1", "", "", ""]);
    assert_eq!(d.sheet().grids[0].rows[0].rate, 800, "the purchase list is off: {}", d.app.msg);
}

#[test]
fn a_saved_or_picked_up_bill_keeps_its_prices() {
    let mut d = Drive::company();
    d.price_lists();
    d.switch_on(&["orders"]);
    let day = april(1);
    let db = d.app.db.as_mut().unwrap();
    let party = db.accounts().unwrap().into_iter().find(|a| a.name == "Anand").unwrap().id;
    let item = db.items().unwrap()[0].id;
    let order = voucher::Draft { party_id: party, place: "09".into(), stype: "Local-ItemWise".into(), godown_id: 1, lines: vec![voucher::Line { item_id: item, qty: 2000, rate: 777, disc: 0, tax: 1800, alt: None }], ..voucher::Draft::new(VType::SalesOrder, day) };
    voucher::save(db, &order).unwrap();
    d.bill_for("anand");
    d.press(Key::F11, Modifiers::NONE);
    d.key(Key::Enter);
    assert!(d.app.dlg.is_none(), "{}", d.dialog());
    assert_eq!(d.prices(), ["7.77 18.34"]);
    d.key(Key::F2);
    d.key(Key::F2);
    d.key(Key::Enter);
    d.key(Key::N);
    d.app.stack.clear();
    d.app.dlg = None;
    d.options_off(&["pricelist_sale"]);
    d.switch_on(&["pricelist_sale"]);
    let db = d.app.db.as_ref().unwrap();
    let id = db.conn.query_row("SELECT id FROM voucher WHERE vtype='sales'", [], |r| r.get(0)).unwrap();
    let s = forms::from_draft(db, &voucher::load(db, id).unwrap()).unwrap();
    d.app.run(vec![Cmd::Push(Screen::Sheet(Box::new(s)))]);
    assert!(d.app.dlg.is_none());
    assert_eq!(d.prices(), ["7.77 18.34"]);
    d.repick("bala");
    assert_eq!(d.dialog(), ASK, "a real change of party is asked about");
}

#[test]
fn the_price_list_opens_from_the_printing_menu() {
    let mut d = Drive::company();
    d.price_lists();
    d.press(Key::M, Modifiers { ctrl: true, alt: true, command: true, ..Modifiers::NONE });
    if !d.app.menu_shown() {
        d.app.toggle_menu();
    }
    d.tap("Printing");
    d.tap("Print Utilities");
    let over = d.spot("Stock Status");
    d.frame(vec![Event::PointerMoved(over)], Modifiers::NONE);
    d.frame(vec![Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: egui::vec2(0.0, -20.0), modifiers: Modifiers::NONE }], Modifiers::NONE);
    for _ in 0..30 {
        d.frame(vec![], Modifiers::NONE);
    }
    d.tap("Price List");
    assert_eq!((d.sheet().title.as_str(), d.sheet().text("side"), d.sheet().text("cat"), d.sheet().f("cat").unwrap().off), ("Price List", "Sales", "A", false), "{}", d.app.msg);
    d.fill(&["", "b"]);
    assert_eq!(d.tab().table.rows[0].cells[3], "9.00", "{}", d.app.msg);
    d.key(Key::F2);
    d.tap("Sales");
    d.tap("Purchase");
    assert_eq!(d.tab().table.columns.len(), 3, "the purchase list is off, so there is no category to choose: {}", d.app.msg);
    d.key(Key::F2);
    assert!(d.sheet().f("cat").unwrap().off);
    d.app.stack.clear();
    d.options_off(&["pricelist_sale"]);
    d.app.run(vec![Cmd::Act(Act::Report(Report::PriceList))]);
    assert!(d.sheet().f("cat").unwrap().off);
    d.key(Key::F2);
    assert_eq!(d.tab().table.columns.len(), 3, "{}", d.app.msg);
}

#[test]
fn a_bom_for_loose_pieces_uses_exactly_their_share() {
    use bookish::db::{AltUnit, Bom, Item};
    let mut d = Drive::company();
    d.alternate_units();
    let db = d.app.db.as_mut().unwrap();
    let raw = db.save_item(&Item { name: "Raw".into(), group_id: 1, unit_id: 2, opening_qty: 100_000, opening_value: 1_000_000, ..Default::default() }).unwrap();
    for (name, factor, per) in [("Tray", 12_000, 12_000), ("Drum", 10_000_000, 10_000_000)] {
        let made = db.save_item(&Item { name: name.into(), group_id: 1, unit_id: 4, alt: Some(AltUnit { unit_id: 1, factor, ..Default::default() }), ..Default::default() }).unwrap();
        let bom = db.save_bom(&Bom { id: 0, name: name.into(), item_id: made, qty: 1_000, lines: vec![(raw, per)] }).unwrap();
        for n in ["1", "4", "12"] {
            let mut s = forms::voucher_sheet(db, VType::Production, chrono::NaiveDate::from_ymd_opt(2026, 4, 1).unwrap()).unwrap();
            s.pos = Pos::Head(s.head.iter().position(|f| f.key == "bom").unwrap());
            forms::commit(Some(db), &mut s, name, Some((bom, name.into(), String::new()))).unwrap();
            s.pos = Pos::Cell(0, 0, 2);
            forms::commit(Some(db), &mut s, "Pcs.", Some((1, "Pcs.".into(), String::new()))).unwrap();
            s.pos = Pos::Cell(0, 0, 1);
            forms::commit(Some(db), &mut s, n, None).unwrap();
            assert_eq!(s.grids[1].rows[0].c[1].t, n, "{name}");
        }
    }
}

#[test]
fn a_new_piece_price_keeps_the_dozen_prices_while_alternate_units_are_off() {
    use bookish::{db::{AltUnit, Item, ON_BOTH}, reports::Master};
    let mut d = Drive::company();
    d.alternate_units();
    let db = d.app.db.as_mut().unwrap();
    let alt = AltUnit { unit_id: 4, factor: 12_000, main_per_alt: true, sale_on: ON_BOTH, purc_on: ON_BOTH, sale_price: 11_500, min_price: 11_000, purchase_price: 9_000, ..Default::default() };
    let id = db.save_item(&Item { name: "Pen".into(), group_id: 1, unit_id: 1, sale_price: 1_000, min_price: 950, purchase_price: 800, alt: Some(alt.clone()), ..Default::default() }).unwrap();
    db.set_options(&[("altunit".into(), false)]).unwrap();
    let mut s = forms::master_sheet(db, Master::Item, id).unwrap();
    for (key, v) in [("sale", "10.50"), ("min", "9.75"), ("purc", "8.25")] {
        s.head.iter_mut().find(|f| f.key == key).unwrap().t = v.into();
    }
    forms::save_master(db, &s, Master::Item).unwrap();
    let i = db.items().unwrap().into_iter().find(|i| i.id == id).unwrap();
    assert_eq!((i.sale_price, i.min_price, i.purchase_price, i.alt), (1_050, 975, 825, Some(alt)));
}

impl Drive {
    fn both_sides(&mut self, sale_on: i64) {
        self.alarms(&[("hsn", "0")]);
        self.alternate_units();
        self.switch_on(&["pricelist_sale"]);
        let alt = AltUnit { unit_id: 4, factor: 12_000, main_per_alt: true, sale_on, sale_price: 11_500, purc_on: 2, purchase_price: 9_000, ..Default::default() };
        let level = |sale, price, alt_price| Level { sale, cat: "A".into(), price, alt_price, ..Default::default() };
        self.app.db.as_mut().unwrap().save_item(&Item { name: "Pen".into(), group_id: 1, unit_id: 1, sale_price: 1000, purchase_price: 800, alt: Some(alt), levels: vec![level(true, 950, 11_000), level(false, 700, 8_000)], ..Default::default() }).unwrap();
    }
    fn set_head(&mut self, key: &str, v: &str) {
        let Some(Screen::Sheet(s)) = self.app.stack.last_mut() else { panic!("no form") };
        s.pos = Pos::Head(s.head.iter().position(|f| f.key == key).unwrap());
        self.frame(vec![], Modifiers::NONE);
        self.fill(&[v]);
    }
}

#[test]
fn category_prices_of_a_dozen_do_not_become_prices_of_a_box() {
    let mut d = Drive::company();
    d.both_sides(2);
    d.modify(Master::Item, "Pen");
    d.set_head("altunit", "box");
    d.key(Key::F2);
    assert_eq!((d.heads()[2].as_str(), d.sheet().grids[0].rows[0].c[2].t.as_str()), ("Price (Box)", ""), "{}", d.app.msg);
    d.key(Key::Escape);
    d.set_head("altunit", "dozen");
    d.set_head("altunit", "box");
    d.key(Key::F2);
    d.click_level(0, 2);
    d.text("105");
    d.key(Key::F2);
    d.key(Key::N);
    d.key(Key::F2);
    assert_eq!(d.sheet().grids[0].rows[0].c[2].t, "105.00", "what was typed for the box stays");
    d.key(Key::F2);
    d.key(Key::Enter);
    assert_eq!((d.levels(true), d.levels(false)), (vec![("A".into(), 950, 10_500, 0, 0)], vec![("A".into(), 700, 0, 0, 0)]), "{}", d.app.msg);
}

#[test]
fn trying_another_unit_and_going_back_keeps_the_category_prices() {
    let mut d = Drive::company();
    d.both_sides(2);
    d.modify(Master::Item, "Pen");
    d.set_head("altunit", "box");
    d.set_head("altunit", "dozen");
    d.key(Key::F2);
    d.key(Key::F2);
    d.key(Key::Enter);
    assert_eq!((d.levels(true), d.levels(false)), (vec![("A".into(), 950, 11_000, 0, 0)], vec![("A".into(), 700, 8_000, 0, 0)]), "{}", d.app.msg);
}

#[test]
fn a_new_piece_price_keeps_dozen_prices_of_an_item_priced_by_the_dozen() {
    let mut d = Drive::company();
    d.both_sides(1);
    d.options_off(&["altunit"]);
    d.modify(Master::Item, "Pen");
    d.set_head("sale", "10.50");
    d.key(Key::F2);
    d.key(Key::F2);
    d.key(Key::Enter);
    let i = d.app.db.as_ref().unwrap().items().unwrap().remove(0);
    assert_eq!((i.price(1, true), i.price(4, true), i.price_for(4, true, "A")), (1_050, 11_500, (11_000, 0)), "{}", d.app.msg);
}

#[test]
fn closing_the_window_waits_for_the_price_question() {
    let mut d = Drive::company();
    d.price_lists();
    d.bill_for("anand");
    d.fill(&["pen", "2", "", "", ""]);
    d.repick("bala");
    d.app.asked_to_close();
    assert_eq!((d.dialog().as_str(), d.app.closing()), (ASK, false));
    d.key(Key::Enter);
    d.app.asked_to_close();
    assert!(!d.dialog().is_empty() && d.dialog() != ASK, "closing asks as usual once it is answered");
}

impl Drive {
    fn alarms(&mut self, v: &[(&str, &str)]) {
        let v: Vec<(String, String)> = v.iter().map(|(k, v)| (format!("alarm_{k}"), v.to_string())).collect();
        self.app.db.as_mut().unwrap().save_settings("Warning Alarms", &v).unwrap();
    }
    fn bill_of(&mut self, item: &str, qty: &str) {
        self.press(Key::F8, Modifiers::ALT);
        self.fill(&["", "", "sample c", "", item, qty]);
    }
    fn asked(&self) -> (String, usize) {
        let Some(d) = self.app.dlg.as_ref() else { panic!("no question; message: {}", self.app.msg) };
        (d.text.clone(), d.sel)
    }
    fn choose_alarm(&mut self, row: &str, column: &str) {
        let (r, c) = (self.spot(row), self.spot(column));
        self.click(c.x + 5.0, r.y + 5.0);
    }
}

#[test]
fn warning_alarms_open_by_click_and_are_saved_for_the_company() {
    let mut d = Drive::company();
    d.size = egui::vec2(1366.0, 1100.0);
    d.frame(vec![], Modifiers::NONE);
    d.tap("Administration");
    d.tap("Configuration");
    d.tap("Warning Alarms");
    assert_eq!(d.sheet().title, "Warning Alarms", "{}", d.app.msg);
    assert_eq!(["negstock", "minprice", "mrp", "duebills", "hsn"].map(|k| d.sheet().text(k).to_string()), ["No Action", "No Action", "Warning Only", "No Action", "Warning Only"]);
    d.choose_alarm("Negative Stock", "Don't Allow");
    d.choose_alarm("Due Bills of Party While Invoicing", "Warning Only");
    d.choose_alarm("Blank HSN in Item Master", "No Action");
    assert_eq!(["negstock", "duebills", "hsn"].map(|k| d.sheet().text(k).to_string()), ["Don't Allow", "Warning Only", "No Action"]);
    d.tap("Not available yet");
    assert!(d.app.msg.contains("not available yet"), "{}", d.app.msg);
    d.key(Key::F2);
    assert_eq!(d.asked(), ("Save the warning alarms ?".into(), 0));
    d.key(Key::Enter);
    d.app.stack.clear();
    d.app.run(vec![Cmd::Act(Act::Alarms)]);
    assert_eq!(["negstock", "duebills", "hsn", "mrp"].map(|k| d.sheet().text(k).to_string()), ["Don't Allow", "Warning Only", "No Action", "Warning Only"]);
}

#[test]
fn an_alarm_is_changed_with_the_keyboard() {
    let mut d = Drive::company();
    d.app.run(vec![Cmd::Act(Act::Alarms)]);
    assert_eq!(d.at(), "negstock");
    d.key(Key::ArrowRight);
    assert_eq!(d.sheet().text("negstock"), "Warning Only");
    d.key(Key::ArrowRight);
    d.key(Key::ArrowRight);
    assert_eq!((d.at().as_str(), d.sheet().text("negstock")), ("negstock", "Don't Allow"));
    d.key(Key::ArrowLeft);
    assert_eq!(d.sheet().text("negstock"), "Warning Only");
    d.text("n");
    assert_eq!(d.sheet().text("negstock"), "No Action");
    for next in ["minlevel", "reorder", "minprice"] {
        d.key(Key::Enter);
        assert_eq!(d.at(), next);
    }
}

#[test]
fn negative_stock_is_asked_on_the_quantity_and_counts_every_line() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.bill_of("sample i", "11");
    assert_eq!(d.sheet().what, What::Price, "No Action asks nothing: {}", d.dialog());
    d.app.stack.clear();
    d.alarms(&[("negstock", "1")]);
    d.bill_of("sample i", "11");
    let (text, sel) = d.asked();
    assert!(text.contains("Sample item") && text.contains("negative") && sel == 1, "{text}");
    d.tap("No");
    assert_eq!(d.at(), "0:0:1");
    d.key(Key::Enter);
    d.tap("Yes");
    assert_eq!(d.sheet().what, What::Price, "{}", d.app.msg);
    d.fill(&["", ""]);
    d.app.stack.clear();
    d.bill_of("sample i", "6");
    d.fill(&["", "", "sample i", "5"]);
    assert!(d.asked().0.contains("negative"), "6 and 5 are more than the 10 in stock");
    d.tap("No");
    d.fill(&["4"]);
    assert_eq!(d.sheet().what, What::Price, "exactly the stock is fine: {}", d.dialog());
}

#[test]
fn an_item_in_dozens_is_asked_about_after_its_unit() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.alternate_units();
    d.pen();
    d.alarms(&[("negstock", "1")]);
    d.bill_of("pen", "11");
    assert_eq!(d.at(), "0:0:2", "{}", d.dialog());
    d.fill(&["doz"]);
    assert!(d.asked().0.contains("Dozen"), "{}", d.dialog());
    d.tap("No");
    assert_eq!(d.at(), "0:0:2");
}

#[test]
fn negative_stock_that_is_not_allowed_cannot_be_passed() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.alarms(&[("negstock", "2")]);
    d.bill_of("sample i", "11");
    assert_eq!(d.app.dlg.as_ref().unwrap().btns.len(), 2, "treated as a warning until the tick is removed");
    d.app.dlg = None;
    d.app.stack.clear();
    d.alarms(&[("super", "N")]);
    d.bill_of("sample i", "11");
    assert_eq!(d.app.dlg.as_ref().unwrap().btns.len(), 1);
    d.tap("OK");
    assert_eq!(d.at(), "0:0:1");
    d.frame(vec![], Modifiers::NONE);
    d.click_cell(0, 0);
    d.key(Key::Escape);
    d.done();
    assert!(d.app.dlg.is_none() && d.app.msg.contains("negative"), "{}", d.dialog());
}

#[test]
fn stock_is_asked_about_when_the_quantity_is_left_by_mouse_or_f2() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.alarms(&[("negstock", "1")]);
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c", "", "sample i"]);
    d.text("11");
    d.click_cell(0, 3);
    assert!(d.asked().0.contains("negative"));
    d.tap("Yes");
    assert_eq!(d.sheet().what, What::Price, "Yes goes where the click pointed");
    d.key(Key::Escape);
    d.click_cell(0, 1);
    d.text("12");
    d.key(Key::F2);
    assert!(d.asked().0.contains("negative"));
    d.key(Key::Y);
    assert_eq!(d.at(), "1:0:0");
    d.key(Key::F2);
    assert_eq!(d.sheet().title, "Bill Reference", "{}", d.dialog());
}

#[test]
fn a_low_price_is_asked_about_after_the_price() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    let db = d.app.db.as_mut().unwrap();
    let mut i = db.items().unwrap().remove(0);
    (i.min_price, i.mrp) = (9_000, 12_000);
    db.save_item(&i).unwrap();
    d.alarms(&[("minprice", "1")]);
    d.bill_of("sample i", "1");
    d.fill(&["80", ""]);
    let (text, sel) = d.asked();
    assert!(text.contains("80.00") && text.contains("90.00") && sel == 1, "{text}");
    d.tap("No");
    assert_eq!((d.sheet().what.clone(), d.sheet().text("price")), (What::Price, "80.00"));
    d.fill(&["130", ""]);
    assert_eq!(d.at(), "0:1:0", "{}", d.dialog());
    d.alarms(&[("minprice", "0"), ("mrp", "0")]);
    d.fill(&["sample i", "1", "10", ""]);
    assert_eq!(d.at(), "0:2:0", "{}", d.dialog());
}

#[test]
fn overdue_bills_are_asked_about_when_the_party_is_chosen() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    d.done();
    d.done();
    d.key(Key::Enter);
    assert!(d.app.msg.contains("saved"), "{}", d.app.msg);
    d.app.dlg = None;
    d.app.stack.clear();
    d.alarms(&[("duebills", "1")]);
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c"]);
    assert!(d.app.dlg.is_none(), "a bill of the same day is not late: {}", d.dialog());
    d.app.stack.clear();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["10-04-2026", "", "sample c"]);
    let (text, sel) = d.asked();
    assert!(text.contains("01-04-2026") && text.contains("9 days") && sel == 1, "{text}");
    d.tap("No");
    assert_eq!(d.at(), "party");
    d.key(Key::Enter);
    d.key(Key::Y);
    d.fill(&["", "sample i"]);
    assert_eq!(d.at(), "0:0:1", "{}", d.dialog());
}

#[test]
fn a_blank_hsn_is_asked_about_before_the_item_is_saved() {
    let mut d = Drive::company();
    d.press(Key::F2, Modifiers::ALT);
    d.fill(&["pen", "", "", "", "pcs"]);
    d.key(Key::F2);
    let (text, sel) = d.asked();
    assert!(text.contains("HSN") && sel == 1, "{text}");
    d.tap("No");
    assert_eq!(d.sheet().text("name"), "Pen");
    d.key(Key::F2);
    d.tap("Yes");
    assert_eq!(d.dialog(), "Save this master ?");
    d.key(Key::Enter);
    assert!(d.app.msg.ends_with("saved"), "{}", d.app.msg);
    d.alarms(&[("hsn", "2"), ("super", "N")]);
    d.fill(&["pencil", "", "", "", "pcs"]);
    d.key(Key::F2);
    assert_eq!(d.app.dlg.as_ref().unwrap().btns.len(), 1);
    d.tap("OK");
    d.alarms(&[("hsn", "0")]);
    d.key(Key::F2);
    assert_eq!(d.dialog(), "Save this master ?");
}

#[test]
fn quitting_a_filled_voucher_shows_a_blank_one_and_quitting_that_closes_it() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c"]);
    d.tap("Esc - Quit");
    assert_eq!(d.asked().1, 0);
    d.tap("Yes");
    assert_eq!((d.sheet().what.clone(), d.sheet().text("party"), d.sheet().dirty, d.at().as_str()), (What::Voucher(VType::Sales), "", false, "date"));
    assert_eq!(d.app.stack.len(), 1);
    d.key(Key::Escape);
    assert_eq!(d.asked().1, 0);
    d.key(Key::Enter);
    assert!(d.app.stack.is_empty());
}

#[test]
fn quitting_a_saved_voucher_goes_back_without_a_blank_one() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    d.done();
    d.done();
    d.key(Key::Enter);
    d.app.dlg = None;
    d.app.stack.clear();
    let db = d.app.db.as_ref().unwrap();
    let id = db.conn.query_row("SELECT id FROM voucher", [], |r| r.get(0)).unwrap();
    let mut s = forms::from_draft(db, &voucher::load(db, id).unwrap()).unwrap();
    s.dirty = true;
    d.app.run(vec![Cmd::Push(Screen::Sheet(Box::new(s)))]);
    d.key(Key::Escape);
    assert_eq!(d.asked().1, 0);
    d.tap("Yes");
    assert!(d.app.stack.is_empty(), "{}", d.app.msg);
}

impl Drive {
    fn reach_party(&mut self) {
        for _ in 0..12 {
            if self.at() == "party" {
                return;
            }
            self.key(if matches!(self.sheet().pos, Pos::Head(_)) && self.at() != "narr" { Key::ArrowDown } else { Key::ArrowUp });
        }
        panic!("the party was not reached from {}", self.at());
    }
    fn overdue_customer(&mut self) {
        self.party("sample customer", "sundry d");
        self.party("other buyer", "sundry d");
        self.item();
        self.sale();
        self.done();
        self.done();
        self.key(Key::Enter);
        assert!(self.app.msg.contains("saved"), "{}", self.app.msg);
        self.app.dlg = None;
        self.app.stack.clear();
    }
}

#[test]
fn yes_to_one_question_never_skips_the_next() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.alarms(&[("negstock", "1")]);
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c", "", "sample i"]);
    d.text("11");
    d.key(Key::F2);
    d.key(Key::Y);
    d.key(Key::F2);
    assert_eq!(d.sheet().title, "Bill Reference", "{}", d.dialog());
    d.key(Key::Escape);
    d.click_cell(0, 1);
    d.fill(&["12"]);
    assert!(d.asked().0.contains("negative"));
}

#[test]
fn a_saved_bill_cannot_be_moved_to_a_party_with_overdue_bills() {
    let mut d = Drive::company();
    d.overdue_customer();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["10-04-2026", "", "other b", "", "sample i", "1", "", ""]);
    d.done();
    d.done();
    d.key(Key::Enter);
    d.app.dlg = None;
    d.app.stack.clear();
    d.alarms(&[("duebills", "2"), ("super", "N")]);
    let db = d.app.db.as_ref().unwrap();
    let id = db.conn.query_row("SELECT max(id) FROM voucher", [], |r| r.get(0)).unwrap();
    let s = forms::from_draft(db, &voucher::load(db, id).unwrap()).unwrap();
    d.app.run(vec![Cmd::Push(Screen::Sheet(Box::new(s)))]);
    d.done();
    assert_eq!(d.sheet().title, "Bill Reference", "an unchanged party is fine: {}", d.app.msg);
    d.key(Key::Escape);
    d.reach_party();
    d.fill(&["sample c"]);
    d.tap("OK");
    d.done();
    assert!(d.app.msg.contains("cannot be saved"), "{} {}", d.sheet().title, d.dialog());
}

#[test]
fn f2_on_a_new_party_asks_before_the_bill_reference_box() {
    let mut d = Drive::company();
    d.overdue_customer();
    d.alarms(&[("duebills", "1")]);
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["10-04-2026", "", "other b", "", "sample i", "1", "", ""]);
    d.reach_party();
    d.text("sample c");
    d.key(Key::F2);
    assert!(d.asked().0.contains("due from this party"));
    d.tap("No");
    assert_eq!(d.at(), "party");
}

#[test]
fn a_dozen_items_quantity_cannot_be_changed_past_the_question() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.alternate_units();
    d.pen();
    d.alarms(&[("negstock", "1")]);
    d.bill_of("pen", "1");
    d.fill(&["", "", ""]);
    assert_eq!(d.at(), "0:1:0", "{}", d.dialog());
    d.frame(vec![], Modifiers::NONE);
    d.click_cell(0, 1);
    d.text("1000");
    d.key(Key::ArrowDown);
    assert!(d.asked().0.contains("negative"));
    d.tap("No");
    d.click_cell(0, 1);
    d.text("1000");
    d.click_cell(0, 2);
    assert!(d.app.dlg.is_none() && d.at() == "0:0:2", "the unit still has to be chosen: {}", d.dialog());
}

#[test]
fn going_back_from_a_typed_quantity_asks_too() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.alarms(&[("negstock", "1")]);
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c", "", "sample i"]);
    d.text("11");
    d.shift_tab();
    assert!(d.asked().0.contains("negative"));
    d.tap("Yes");
    assert_eq!(d.at(), "0:0:0");
}

#[test]
fn a_blank_hsn_is_asked_about_again_after_leaving_the_price_levels() {
    let mut d = Drive::company();
    d.switch_on(&["pricelist_sale"]);
    d.press(Key::F2, Modifiers::ALT);
    d.fill(&["pen", "", "", "", "pcs"]);
    d.key(Key::F2);
    d.key(Key::Y);
    assert_eq!(d.sheet().what, What::Levels(true), "{}", d.dialog());
    d.key(Key::Escape);
    d.key(Key::F2);
    assert!(d.asked().0.contains("HSN"));
    d.key(Key::Y);
    d.key(Key::F2);
    assert_eq!(d.dialog(), "Save this master ?");
}

#[test]
fn the_alarms_page_stays_open_after_saving() {
    let mut d = Drive::company();
    d.app.run(vec![Cmd::Act(Act::Alarms)]);
    d.text("w");
    d.key(Key::F2);
    d.key(Key::Enter);
    assert!(d.app.msg.contains("saved"), "{}", d.app.msg);
    assert_eq!((d.sheet().title.as_str(), d.sheet().text("negstock"), d.sheet().dirty), ("Warning Alarms", "Warning Only", false));
}

impl Drive {
    fn priced(&mut self, min: i64, mrp: i64) {
        let db = self.app.db.as_mut().unwrap();
        let mut i = db.items().unwrap().remove(0);
        (i.min_price, i.mrp) = (min, mrp);
        db.save_item(&i).unwrap();
    }
    fn dear_bill(&mut self) {
        self.party("sample customer", "sundry d");
        self.item();
        self.priced(0, 12_000);
        self.press(Key::F8, Modifiers::ALT);
        self.fill(&["", "", "sample c", "", "sample i", "1", "110", "", "sample i", "1", "130", ""]);
        assert_eq!(self.at(), "0:2:0", "nothing is asked on the price: {}", self.dialog());
    }
}

#[test]
fn a_price_above_mrp_is_asked_about_when_the_bill_is_finished() {
    let mut d = Drive::company();
    d.dear_bill();
    d.key(Key::F2);
    assert_eq!(d.at(), "1:0:0");
    d.tap("F2 - Done");
    let (text, sel) = d.asked();
    assert!(text.contains("MRP") && text.contains("130.00") && text.contains("120.00") && text.contains("line 2") && sel == 1, "{text}");
    d.tap("No");
    assert_eq!((d.at().as_str(), d.app.stack.len()), ("1:0:0", 1));
    d.key(Key::F2);
    assert!(d.asked().0.contains("MRP"), "asked again: {}", d.dialog());
    d.key(Key::Y);
    assert_eq!(d.sheet().what, What::Due, "{}", d.dialog());
    d.key(Key::F2);
    assert!(d.dialog().contains("Save this voucher ?"), "{}", d.dialog());
    d.key(Key::N);
    d.key(Key::F2);
    assert!(d.asked().0.contains("MRP"), "asked again after leaving the save question: {}", d.dialog());
}

#[test]
fn every_line_above_mrp_is_asked_about_one_after_another() {
    let mut d = Drive::company();
    d.dear_bill();
    d.fill(&["sample i", "1", "140", ""]);
    d.key(Key::F2);
    d.key(Key::F2);
    assert!(d.asked().0.contains("line 2"), "{}", d.dialog());
    d.key(Key::Y);
    assert!(d.asked().0.contains("line 3"), "{}", d.dialog());
    d.key(Key::Y);
    assert_eq!(d.sheet().what, What::Due, "{}", d.dialog());
}

#[test]
fn a_price_above_mrp_that_is_not_allowed_stops_the_bill() {
    let mut d = Drive::company();
    d.dear_bill();
    let db = d.app.db.as_mut().unwrap();
    db.save_settings("Warning Alarms", &[("alarm_mrp".into(), "2".into()), ("alarm_super".into(), "N".into())]).unwrap();
    d.key(Key::F2);
    d.key(Key::F2);
    assert_eq!(d.app.dlg.as_ref().unwrap().btns.len(), 1, "{}", d.dialog());
    d.tap("OK");
    assert_eq!((d.at().as_str(), d.app.stack.len()), ("1:0:0", 1));
    d.app.db.as_mut().unwrap().save_settings("Warning Alarms", &[("alarm_mrp".into(), "0".into())]).unwrap();
    d.key(Key::F2);
    assert_eq!(d.sheet().what, What::Due, "{}", d.dialog());
}

#[test]
fn f2_in_the_item_list_goes_to_the_bill_sundry_first_and_the_save_button_does_not() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    d.tap("F2 - Done");
    assert_eq!((d.at().as_str(), d.app.stack.len()), ("1:0:0", 1));
    d.key(Key::F2);
    assert_eq!(d.sheet().what, What::Due, "{}", d.dialog());
    d.key(Key::Escape);
    d.click_cell(0, 1);
    d.tap("Save (F2)");
    assert_eq!(d.sheet().what, What::Due, "{}", d.dialog());
}

#[test]
fn an_overdue_party_is_asked_about_each_time_it_is_left_with_enter() {
    let mut d = Drive::company();
    d.overdue_customer();
    d.alarms(&[("duebills", "2"), ("super", "N")]);
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["10-04-2026", "", "sample c"]);
    d.tap("OK");
    d.key(Key::Enter);
    assert!(d.asked().0.contains("due from this party"));
    d.key(Key::Enter);
    assert_eq!(d.at(), "party");
}

#[test]
fn quit_starts_on_yes_unless_a_new_voucher_has_lines() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c"]);
    d.key(Key::Escape);
    assert_eq!(d.asked().1, 0, "only a party is filled");
    d.key(Key::N);
    d.fill(&["", "sample i"]);
    d.key(Key::Escape);
    assert_eq!(d.asked().1, 1, "an item is filled");
}

#[test]
fn a_cash_bill_above_mrp_is_asked_about_before_the_save_question() {
    let mut d = Drive::company();
    d.item();
    d.priced(0, 12_000);
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "cash", "", "sample i", "1", "130", ""]);
    d.key(Key::F2);
    d.key(Key::F2);
    assert!(d.asked().0.contains("MRP"), "{}", d.dialog());
    d.key(Key::Y);
    assert!(d.dialog().contains("Save this voucher ?"), "{}", d.dialog());
    d.key(Key::Y);
    assert!(d.app.msg.contains("saved"), "{}", d.app.msg);
}

#[test]
fn mrp_is_compared_for_the_unit_the_price_is_in() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.alternate_units();
    d.pen();
    let db = d.app.db.as_mut().unwrap();
    let mut i = db.items().unwrap().into_iter().find(|i| i.name == "Pen").unwrap();
    i.mrp = 1_000;
    db.save_item(&i).unwrap();
    for (price, over) in [("119", false), ("121", true)] {
        d.app.stack.clear();
        d.bill_of("pen", "1");
        d.fill(&["doz"]);
        assert_eq!(d.sheet().what, What::Price, "{}", d.dialog());
        d.fill(&[price, ""]);
        d.done();
        assert_eq!(d.app.dlg.is_some(), over, "{price}: {}", d.dialog());
        d.app.dlg = None;
    }
}

impl Drive {
    fn stock_levels(&mut self, name: &str, min: i64, reorder: i64) {
        let db = self.app.db.as_mut().unwrap();
        let mut i = db.items().unwrap().into_iter().find(|i| i.name == name).unwrap();
        (i.min_level, i.reorder) = (min * 1000, reorder * 1000);
        db.save_item(&i).unwrap();
    }
    fn click_beside(&mut self, label: &str) {
        let r = self.texts().into_iter().find(|t| t.0 == label).unwrap_or_else(|| panic!("{label} is not on the screen")).1;
        self.click(r.left() + 175.0, r.center().y);
    }
    fn idle(&mut self) {
        for _ in 0..40 {
            self.frame(vec![], Modifiers::NONE);
        }
    }
    fn open_new(&mut self, v: VType) {
        self.app.stack.clear();
        self.app.dlg = None;
        self.app.run(vec![Cmd::Act(Act::Voucher(v, Op::Add))]);
        self.frame(vec![], Modifiers::NONE);
        for _ in 0..12 {
            if self.at() == "0:0:0" {
                return;
            }
            let t = match self.at().as_str() {
                "party" => "sample c",
                _ => "",
            };
            self.fill(&[t]);
            if self.app.dlg.is_some() {
                self.key(Key::Y);
            }
        }
        panic!("{v:?} stopped at {}: {}", self.at(), self.app.msg);
    }
    fn open_item(&mut self, name: &str) {
        let db = self.app.db.as_ref().unwrap();
        let id = db.items().unwrap().into_iter().find(|i| i.name == name).unwrap().id;
        let s = forms::master_sheet(db, Master::Item, id).unwrap();
        self.app.run(vec![Cmd::Push(Screen::Sheet(Box::new(s)))]);
    }
}

#[test]
fn critical_levels_are_filled_in_their_own_box_by_keyboard() {
    let mut d = Drive::company();
    d.press(Key::F2, Modifiers::ALT);
    d.fill(&["sample item", "", "", "", "pcs", "10", "1000", "gst 18", "8471", "150", "100", "", ""]);
    assert_eq!(d.at(), "Item Description", "the description comes before the levels");
    d.fill(&["blue"]);
    assert_eq!((d.at().as_str(), d.sheet().text("critical")), ("critical", "Y"));
    d.key(Key::Enter);
    assert_eq!((d.at().as_str(), d.app.stack.len()), ("levels", 1), "Enter on Y moves to the small button");
    d.text("x");
    assert_eq!(d.at(), "levels");
    d.key(Key::Enter);
    assert_eq!((d.sheet().title.as_str(), d.at().as_str()), ("Define Critical Levels", "minlevel"));
    d.fill(&["2"]);
    assert_eq!(d.at(), "reorder");
    d.fill(&["4"]);
    assert_eq!(d.dialog(), "Save this master ?");
    d.key(Key::Enter);
    assert!(d.app.msg.ends_with("saved"), "{}", d.app.msg);
    let i = d.app.db.as_ref().unwrap().items().unwrap().remove(0);
    assert_eq!((i.min_level, i.reorder), (2_000, 4_000));
    d.app.stack.clear();
    d.open_item("Sample item");
    assert_eq!((d.sheet().text("critical"), d.sheet().text("Item Description")), ("Y", "Blue"));
    while d.at() != "critical" {
        d.key(Key::Enter);
    }
    d.fill(&["n"]);
    assert_eq!(d.dialog(), "Save this master ?");
    assert!(d.sheet().f("levels").unwrap().off, "N hides the small button");
    d.key(Key::Enter);
    let i = d.app.db.as_ref().unwrap().items().unwrap().remove(0);
    assert_eq!((i.min_level, i.reorder), (0, 0), "N clears the levels");
}

#[test]
fn critical_levels_open_and_save_by_mouse() {
    let mut d = Drive::company();
    d.item();
    d.stock_levels("Sample item", 2, 4);
    d.open_item("Sample item");
    d.frame(vec![], Modifiers::NONE);
    d.click_beside("Set Critical Level (Y/N)");
    assert_eq!((d.at().as_str(), d.app.stack.len()), ("critical", 1), "a click on Y opens nothing");
    d.tap("...");
    assert_eq!((d.sheet().title.as_str(), d.sheet().text("minlevel"), d.sheet().text("reorder")), ("Define Critical Levels", "2", "4"));
    d.text("3");
    d.tap("Cancel (Esc)");
    if d.sheet().title == "Define Critical Levels" {
        d.key(Key::Escape);
    }
    assert_eq!((d.at().as_str(), d.sheet().text("minlevel")), ("levels", "2"));
    d.click_beside("Set Critical Level (Y/N)");
    d.idle();
    d.click_beside("Set Critical Level (Y/N)");
    assert_eq!(d.sheet().text("critical"), "N");
    d.frame(vec![], Modifiers::NONE);
    assert!(!d.texts().iter().any(|t| t.0 == "..."), "N hides the small button");
    d.idle();
    d.click_beside("Set Critical Level (Y/N)");
    assert_eq!((d.sheet().text("critical"), d.app.stack.len()), ("Y", 1));
    d.frame(vec![], Modifiers::NONE);
    d.tap("...");
    assert_eq!((d.sheet().title.as_str(), d.sheet().text("minlevel")), ("Define Critical Levels", "2"), "going to N and back keeps the numbers");
    d.text("3");
    d.frame(vec![], Modifiers::NONE);
    d.tap("OK (F2)");
    assert_eq!(d.dialog(), "Save this master ?");
    assert_eq!((d.sheet().text("minlevel"), d.sheet().dirty), ("3", true));
}

#[test]
fn every_voucher_that_takes_stock_out_asks_about_the_levels() {
    use VType::*;
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.stock_levels("Sample item", 2, 4);
    for v in [SalesChallan, MaterialIssued, PurchaseReturn] {
        d.open_new(v);
        d.fill(&["sample i", "9", "", ""]);
        d.done();
        for word in ["Minimum", "Reorder"] {
            assert!(d.asked().0.contains(word), "{v:?}: {}", d.dialog());
            d.tap("Yes");
            d.idle();
        }
        assert!(!d.dialog().contains("Level"), "{v:?}: {}", d.dialog());
    }
    for v in [Purchase, SalesReturn, SalesOrder, PurchaseChallan, MaterialReceived] {
        d.open_new(v);
        d.fill(&["sample i", "9", "", ""]);
        d.done();
        assert!(!d.dialog().contains("Level"), "{v:?}: {}", d.dialog());
    }
}

#[test]
fn a_stock_journal_asks_about_what_is_consumed_even_when_it_is_made_again() {
    let mut d = Drive::company();
    d.item();
    d.stock_levels("Sample item", 2, 4);
    d.open_new(VType::StockJournal);
    d.fill(&["sample i", "9"]);
    d.key(Key::F2);
    assert_eq!((d.at().as_str(), d.app.dlg.is_none()), ("1:0:0", true), "F2 moves down to Items Consumed first");
    d.fill(&["sample i", "9"]);
    d.key(Key::F2);
    let (text, sel) = d.asked();
    assert!(text.contains("Minimum Level") && sel == 1, "{text}");
    d.tap("No");
    assert!(d.at().starts_with("1:") && d.app.stack.len() == 1);
    d.key(Key::F2);
    d.tap("Yes");
    assert!(d.asked().0.contains("Reorder Level"));
    d.idle();
    d.tap("Yes");
    assert_eq!(d.dialog().lines().last(), Some("Save this voucher ?"));
    d.app.dlg = None;
    d.alarms(&[("minlevel", "2"), ("super", "N")]);
    d.key(Key::F2);
    assert_eq!(d.app.dlg.as_ref().unwrap().btns.len(), 1);
    d.tap("OK");
    assert!(d.at().starts_with("1:") && d.app.stack.len() == 1);
}

#[test]
fn stock_levels_are_asked_about_when_the_bill_is_finished_and_before_mrp() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.priced(0, 12_000);
    d.stock_levels("Sample item", 2, 4);
    d.bill_of("sample i", "4");
    d.fill(&["130", "", "sample i", "6", "130", ""]);
    assert_eq!(d.at(), "0:2:0", "nothing is asked on the lines: {}", d.dialog());
    d.key(Key::F2);
    d.tap("F2 - Done");
    let (text, sel) = d.asked();
    assert!(text.contains("Sample item") && text.contains("Minimum Level") && text.contains("2 Pcs.") && sel == 1, "{text}");
    d.tap("No");
    assert_eq!((d.at().as_str(), d.app.stack.len()), ("1:0:0", 1));
    d.key(Key::F2);
    d.key(Key::Y);
    let (text, sel) = d.asked();
    assert!(text.contains("Reorder Level") && text.contains("4 Pcs.") && sel == 1, "{text}");
    d.key(Key::Y);
    assert!(d.asked().0.contains("line 1") && d.asked().0.contains("MRP"), "{}", d.dialog());
    d.key(Key::Y);
    assert!(d.asked().0.contains("line 2"), "{}", d.dialog());
    d.key(Key::Y);
    assert_eq!(d.sheet().what, What::Due, "{}", d.dialog());
    d.key(Key::F2);
    d.key(Key::Y);
    assert!(d.app.msg.contains("saved") || d.dialog().contains("Print"), "{}", d.dialog());
}

#[test]
fn stock_left_exactly_at_a_level_is_not_asked_about() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.stock_levels("Sample item", 2, 4);
    for (qty, asked) in [("6", vec![]), ("7", vec!["Reorder"]), ("8", vec!["Reorder"]), ("9", vec!["Minimum", "Reorder"])] {
        d.app.stack.clear();
        d.bill_of("sample i", qty);
        d.fill(&["", ""]);
        d.done();
        for word in asked {
            assert!(d.asked().0.contains(word), "{qty}: {}", d.dialog());
            d.key(Key::Y);
        }
        assert_eq!(d.sheet().what, What::Due, "{qty}: {}", d.dialog());
    }
}

#[test]
fn stock_levels_follow_their_alarm_settings() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.stock_levels("Sample item", 2, 4);
    d.alarms(&[("minlevel", "0"), ("reorder", "2"), ("super", "N")]);
    d.bill_of("sample i", "9");
    d.fill(&["", ""]);
    d.done();
    let q = d.app.dlg.as_ref().unwrap();
    assert!(q.text.contains("Reorder Level") && q.btns.len() == 1, "{}", q.text);
    d.tap("OK");
    assert_eq!((d.at().as_str(), d.app.stack.len()), ("1:0:0", 1));
    d.alarms(&[("reorder", "0")]);
    d.key(Key::F2);
    assert_eq!(d.sheet().what, What::Due, "{}", d.dialog());
}

#[test]
fn the_stock_level_rows_can_be_chosen_on_the_alarms_page() {
    let mut d = Drive::company();
    d.size = egui::vec2(1366.0, 1100.0);
    d.app.run(vec![Cmd::Act(Act::Alarms)]);
    d.frame(vec![], Modifiers::NONE);
    assert_eq!((d.sheet().text("minlevel"), d.sheet().text("reorder")), ("Warning Only", "Warning Only"));
    d.choose_alarm("Minimum Level", "No Action");
    d.choose_alarm("Reorder Level", "Don't Allow");
    assert_eq!((d.sheet().text("minlevel"), d.sheet().text("reorder")), ("No Action", "Don't Allow"));
}

impl Drive {
    fn typed_series(&mut self, repeat: &str, blank: &str) {
        self.app.stack.clear();
        self.app.run(vec![Cmd::Act(Act::Master(Master::Series, Op::Add))]);
        self.fill(&["", "typed", "manual", repeat, blank]);
        assert_eq!(self.dialog(), "Save this master ?", "{} at {}", self.app.msg, self.at());
        self.key(Key::Y);
        assert!(self.app.msg.ends_with("saved"), "{}", self.app.msg);
        self.app.stack.clear();
    }
    fn at_number(&mut self) {
        self.app.stack.clear();
        self.app.dlg = None;
        self.press(Key::F8, Modifiers::ALT);
        assert_eq!(self.at(), "series");
        self.fill(&["typed", ""]);
        assert_eq!(self.at(), "no", "{}", self.app.msg);
    }
    fn finish_bill(&mut self) {
        assert_eq!(self.at(), "stype", "{}", self.dialog());
        self.fill(&["", "sample c", "", "sample i", "4", "", ""]);
        self.done();
        self.done();
        self.key(Key::Y);
        assert!(self.app.msg.contains("saved"), "{}", self.app.msg);
        self.key(Key::N);
    }
    fn saved_bill(&mut self) -> i64 {
        self.sale();
        self.done();
        self.done();
        self.key(Key::Y);
        self.key(Key::N);
        self.app.stack.clear();
        self.query("SELECT max(id) FROM voucher")
    }
    fn query(&self, sql: &str) -> i64 {
        self.app.db.as_ref().unwrap().conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }
    fn listed(&mut self) {
        self.app.stack.clear();
        self.app.run(vec![Cmd::Act(Act::Voucher(VType::Sales, Op::Modify))]);
        self.frame(vec![], Modifiers::NONE);
    }
    fn first_line(&self) -> Vec<String> {
        match self.app.stack.last() {
            Some(Screen::Tab(t)) => t.table.rows.first().map(|r| r.cells.clone()).unwrap_or_default(),
            _ => panic!("no list on top: {}", self.app.msg),
        }
    }
    fn sees(&mut self, name: &str) -> bool {
        self.shown().iter().any(|x| x.0 == name)
    }
    fn cancelled_list(&mut self) {
        self.app.stack.clear();
        self.app.run(vec![Cmd::Act(Act::Report(Report::CancelledNos))]);
        self.frame(vec![], Modifiers::NONE);
        self.tap("OK (F2)");
    }
    fn cancel_bill(&mut self, why: &str) {
        self.listed();
        self.key(Key::Enter);
        self.press(Key::X, Modifiers::ALT);
        self.key(Key::Y);
        assert_eq!(self.sheet().what, What::CancelNote, "{}", self.dialog());
        self.text(why);
        self.key(Key::F2);
    }
}

#[test]
fn a_series_is_set_to_typed_numbers_by_mouse() {
    let mut d = Drive::company();
    d.app.run(vec![Cmd::Act(Act::Master(Master::Series, Op::Add))]);
    d.fill(&["", "typed"]);
    assert_eq!((d.at().as_str(), d.sheet().text("numbering")), ("numbering", "Automatic"));
    assert_eq!((d.sheet().f("repeat").unwrap().k.clone(), d.sheet().f("blank").unwrap().k.clone()), (K::Show, K::Show));
    d.frame(vec![], Modifiers::NONE);
    d.tap("Automatic");
    d.tap("Manual");
    let s = d.sheet();
    assert_eq!((s.text("numbering"), s.text("repeat"), s.text("blank")), ("Manual", "Warning Only", "Warning Only"), "{}", d.app.msg);
    assert!(["prefix", "suffix", "start", "digits"].iter().all(|k| s.f(k).unwrap().k == K::Show));
    assert_eq!(d.at(), "repeat");
    d.idle();
    let label = d.spot("Duplicate Voucher Number");
    d.click(label.x + 200.0, label.y);
    d.tap("Don't Allow");
    d.idle();
    d.tap("Save (F2)");
    d.tap("Yes");
    let x = d.app.db.as_ref().unwrap().series(VType::Sales).unwrap().remove(0);
    assert_eq!((x.rules.kind, x.rules.repeat, x.rules.blank), (1, 1, 0), "{}", d.app.msg);
}

#[test]
fn a_typed_number_is_asked_about_when_it_is_blank_or_used() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.typed_series("", "");
    d.at_number();
    assert_eq!((d.sheet().text("no"), d.sheet().next_no.as_str()), ("", ""));
    d.key(Key::Enter);
    let (text, sel) = d.asked();
    assert_eq!((text.as_str(), sel), ("Voucher Number is Blank. Do you want to Continue ?", 1));
    d.tap("No");
    assert_eq!(d.at(), "no");
    d.fill(&["a-1"]);
    assert_eq!(d.sheet().text("no"), "A-1");
    d.finish_bill();
    d.at_number();
    d.fill(&["a-1"]);
    let (text, sel) = d.asked();
    assert_eq!((text.as_str(), sel), ("This Voucher No. - A-1, Dated - 01-04-2026 with Party - Sample customer already exist. Do you want to Continue ?", 1));
    d.tap("Yes");
    d.finish_bill();
    assert_eq!(d.query("SELECT count(*) FROM voucher WHERE number='A-1'"), 2);
    d.at_number();
    d.key(Key::Enter);
    d.key(Key::Y);
    d.finish_bill();
    d.at_number();
    d.key(Key::Enter);
    d.key(Key::Y);
    d.finish_bill();
    assert_eq!(d.query("SELECT count(*) FROM voucher WHERE number=''"), 2);
}

#[test]
fn typed_numbers_that_are_not_allowed_stop_the_field() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.typed_series("don", "don");
    d.at_number();
    d.key(Key::Enter);
    let q = d.app.dlg.as_ref().unwrap();
    assert_eq!((q.text.as_str(), q.btns.len()), ("Voucher Number can't be Blank.", 1));
    d.tap("OK");
    d.fill(&["a-1"]);
    d.finish_bill();
    d.at_number();
    d.text("A-1");
    d.click_beside("Party");
    let q = d.app.dlg.as_ref().unwrap();
    assert_eq!((q.text.as_str(), q.btns.len()), ("This Voucher No. - A-1, Dated - 01-04-2026 with Party - Sample customer already exist.\nLast Voucher No. used is : A-1", 1));
    d.tap("OK");
    assert_eq!(d.at(), "no");
    d.key(Key::Delete);
    d.idle();
    d.click_beside("Party");
    assert_eq!(d.dialog(), "Voucher Number can't be Blank.");
}

#[test]
fn a_number_that_was_clicked_past_is_still_asked_about_when_saving() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.typed_series("", "");
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["typed"]);
    d.click_beside("Party");
    d.fill(&["sample c", "", "sample i", "4", "", ""]);
    d.done();
    assert_eq!(d.dialog(), "Voucher Number is Blank. Do you want to Continue ?");
    d.tap("No");
    assert_eq!(d.at(), "no");
    d.text("b-7");
    d.key(Key::F2);
    assert_eq!(d.sheet().what, What::Due, "{}", d.dialog());
    d.key(Key::F2);
    d.key(Key::Y);
    assert!(d.app.msg.contains("B-7 saved"), "{}", d.app.msg);
}

#[test]
fn the_main_series_can_use_typed_numbers_and_starts_on_the_date() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.saved_bill();
    d.app.run(vec![Cmd::Act(Act::Master(Master::Series, Op::Modify))]);
    d.frame(vec![], Modifiers::NONE);
    assert_eq!(d.first_line()[..2], ["Main".to_string(), "Sales".into()]);
    d.key(Key::Enter);
    assert_eq!((d.at().as_str(), d.sheet().text("name")), ("numbering", "Main"), "{}", d.app.msg);
    d.fill(&["manual", "", ""]);
    d.key(Key::Y);
    d.app.stack.clear();
    d.press(Key::F8, Modifiers::ALT);
    assert_eq!(d.at(), "date");
    d.key(Key::Enter);
    assert_eq!(d.at(), "no");
    d.fill(&["x9"]);
    d.finish_bill();
    assert_eq!(d.query("SELECT count(*) FROM voucher WHERE number='X9'"), 1);
    d.listed();
    d.key(Key::Enter);
    assert_eq!(d.sheet().text("no"), "1/2026-27");
    d.key(Key::Enter);
    d.key(Key::Enter);
    assert_eq!(d.at(), "stype", "an old number that is not changed asks nothing: {}", d.dialog());
}

#[test]
fn a_bill_is_cancelled_by_mouse_and_found_in_its_own_list() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    let id = d.saved_bill();
    d.press(Key::F8, Modifiers::ALT);
    assert!(!d.sees("Cancel - [X]"), "a new bill has nothing to cancel");
    d.listed();
    d.key(Key::Enter);
    d.frame(vec![], Modifiers::NONE);
    d.tap("Cancel - [X]");
    let q = d.app.dlg.as_ref().unwrap();
    assert_eq!((q.title.as_str(), q.sel), ("Voucher Cancellation !", 1));
    assert!(q.text.starts_with("Do you want to Cancel this Voucher?") && q.text.contains("cannot be brought back"), "{}", q.text);
    d.tap("No");
    assert_eq!((d.sheet().id, d.query("SELECT count(*) FROM stock")), (id, 1));
    d.idle();
    d.tap("Cancel - [X]");
    d.tap("Yes");
    assert_eq!((d.sheet().what.clone(), d.sheet().title.as_str()), (What::CancelNote, "Cancellation Narration"));
    d.text("wrong party");
    d.idle();
    d.tap("OK (F2)");
    assert!(d.app.dlg.is_none() && d.app.msg.contains("cancelled"), "{}", d.dialog());
    assert!(d.first_line()[3].starts_with("Total (0"), "back on the list, without the bill: {:?}", d.first_line());
    for t in ["voucher_item", "sundry", "entry", "stock"] {
        assert_eq!(d.query(&format!("SELECT count(*) FROM {t}")), 0, "{t}");
    }
    d.cancelled_list();
    assert_eq!(d.first_line(), ["01-04-2026", "1/2026-27", "Main", "Sample customer"]);
    d.key(Key::Enter);
    let s = d.sheet();
    assert_eq!((s.id, s.text("no"), s.text("party"), s.text("narr")), (id, "1/2026-27", "Sample customer", "Wrong party"));
    assert!(d.sees("CANCELLED") && d.sees("Activate - [X]") && !d.sees("Cancel - [X]"));
    d.key(Key::Enter);
    assert!(d.app.msg.contains("Alt + X"), "{}", d.app.msg);
    d.text("5");
    d.click_beside("Party");
    assert!(d.sheet().edit.is_none() && d.app.msg.contains("Alt + X"));
    d.press(Key::P, Modifiers::ALT);
    assert!(d.app.msg.starts_with("Saved "), "{}", d.app.msg);
    d.app.stack.clear();
    d.press(Key::F8, Modifiers::ALT);
    assert_eq!(d.sheet().next_no, "2/2026-27", "the number stays used");
}

#[test]
fn an_activated_bill_is_typed_again_and_stays_cancelled_until_saved() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    let id = d.saved_bill();
    d.cancel_bill("wrong");
    d.cancelled_list();
    d.key(Key::Enter);
    d.frame(vec![], Modifiers::NONE);
    d.tap("Activate - [X]");
    let q = d.app.dlg.as_ref().unwrap();
    assert_eq!((q.title.as_str(), q.text.as_str(), q.sel), ("Voucher Activation !", "Do you want to Activate this Voucher?", 1));
    d.tap("Yes");
    assert!(!d.sees("CANCELLED") && d.sheet().grids[0].rows[0].c[0].t.is_empty() && d.sheet().dirty);
    d.key(Key::Escape);
    d.key(Key::Y);
    assert_eq!(d.query("SELECT cancelled FROM voucher"), 1, "quitting changes nothing");
    d.key(Key::Enter);
    d.press(Key::X, Modifiers::ALT);
    d.key(Key::Y);
    d.click_cell(0, 0);
    d.text("sample i");
    d.fill(&["", "2", "", ""]);
    d.done();
    d.done();
    assert!(d.dialog().contains("Save this voucher ?"), "{}", d.dialog());
    d.key(Key::Y);
    assert_eq!((d.query("SELECT cancelled FROM voucher"), d.query("SELECT max(id) FROM voucher"), d.query("SELECT count(*) FROM voucher_item")), (0, id, 1), "{}", d.app.msg);
    d.app.dlg = None;
    d.listed();
    assert_eq!(d.first_line()[2], "1/2026-27");
}

#[test]
fn a_bill_with_a_receipt_is_not_cancelled_and_a_cancelled_one_can_be_deleted() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    let id = d.saved_bill();
    let party = d.account("Sample customer");
    let db = d.app.db.as_mut().unwrap();
    let cash = db.sys_account("cash").unwrap();
    let line = |account_id, amount| voucher::Entry { account_id, amount, note: String::new() };
    let r = voucher::save(db, &voucher::Draft { entries: vec![line(cash, 10_000), line(party, -10_000)], bills: vec![(id, 10_000)], ..voucher::Draft::new(VType::Receipt, april(1)) }).unwrap();
    d.listed();
    d.key(Key::Enter);
    d.press(Key::X, Modifiers::ALT);
    assert!(d.app.dlg.is_none() && d.app.msg.contains("Other vouchers use this one"), "{}", d.dialog());
    voucher::delete(d.app.db.as_mut().unwrap(), r).unwrap();
    d.cancel_bill("");
    d.cancelled_list();
    d.key(Key::Enter);
    d.key(Key::F8);
    d.key(Key::Y);
    assert_eq!(d.query("SELECT count(*) FROM voucher"), 0, "{}", d.app.msg);
    d.app.stack.clear();
    d.press(Key::F8, Modifiers::ALT);
    assert_eq!(d.sheet().next_no, "1/2026-27");
}

#[test]
fn the_cancelled_list_can_be_narrowed_to_one_series() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.saved_bill();
    d.cancel_bill("");
    d.typed_series("", "");
    d.app.run(vec![Cmd::Act(Act::Report(Report::CancelledNos))]);
    assert_eq!((d.sheet().text("vtype"), d.sheet().text("series")), ("Sales", "ALL"));
    d.fill(&["", "typed"]);
    d.key(Key::F2);
    assert!(d.first_line().is_empty());
    d.key(Key::Escape);
    d.key(Key::ArrowUp);
    d.fill(&["main"]);
    d.key(Key::F2);
    assert_eq!(d.first_line()[2], "Main");
    d.key(Key::Escape);
    while d.at() != "vtype" {
        d.key(Key::ArrowUp);
    }
    d.fill(&["purchase"]);
    assert_eq!(d.sheet().text("series"), "ALL");
    d.key(Key::F2);
    assert!(d.first_line().is_empty());
}

#[test]
fn picking_an_order_keeps_the_typed_number() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    let id = d.saved_bill();
    d.switch_on(&["orders"]);
    d.typed_series("", "no");
    let party = d.account("Sample customer");
    let db = d.app.db.as_mut().unwrap();
    let item = db.items().unwrap()[0].id;
    let order = voucher::Draft { party_id: party, place: "09".into(), stype: "Local-ItemWise".into(), godown_id: 1, lines: vec![voucher::Line { item_id: item, qty: 2000, rate: 777, disc: 0, tax: 1800, alt: None }], ..voucher::Draft::new(VType::SalesOrder, april(1)) };
    voucher::save(db, &order).unwrap();
    d.at_number();
    d.fill(&["a-1", "", "sample c"]);
    d.press(Key::F11, Modifiers::NONE);
    d.key(Key::Enter);
    assert_eq!((d.sheet().text("no"), d.sheet().text("series"), d.sheet().grids[0].rows[0].rate), ("A-1", "Typed", 777), "{}", d.app.msg);
    d.app.stack.clear();
    d.app.dlg = None;
    d.cancel_bill("wrong order");
    d.cancelled_list();
    d.key(Key::Enter);
    d.press(Key::X, Modifiers::ALT);
    d.key(Key::Y);
    d.press(Key::F11, Modifiers::NONE);
    d.key(Key::Enter);
    assert_eq!((d.sheet().id, d.sheet().text("no"), d.sheet().grids[0].rows[0].rate), (id, "1/2026-27", 777), "the same bill is filled again: {}", d.app.msg);
}

#[test]
fn a_number_is_looked_at_again_when_the_year_changes() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.typed_series("", "");
    d.at_number();
    d.fill(&["a-1"]);
    d.finish_bill();
    d.app.stack.clear();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["typed", "01-04-2027", "a-1"]);
    assert_eq!(d.at(), "stype", "another year may use it again: {}", d.dialog());
    d.key(Key::ArrowUp);
    d.key(Key::ArrowUp);
    d.fill(&["02-04-2026"]);
    assert_eq!((d.at().as_str(), d.sheet().text("date")), ("no", "02-04-2026"));
    d.click_beside("Party");
    assert!(d.dialog().contains("already exist"), "{}", d.dialog());
}

#[test]
fn an_activated_bill_is_not_an_old_bill_for_overdue_parties() {
    let mut d = Drive::company();
    d.overdue_customer();
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["10-04-2026", "", "sample c", "", "sample i", "1", "", ""]);
    d.done();
    d.done();
    d.key(Key::Enter);
    d.app.dlg = None;
    d.app.stack.clear();
    let id = d.query("SELECT max(id) FROM voucher");
    d.alarms(&[("duebills", "2"), ("super", "N")]);
    let db = d.app.db.as_mut().unwrap();
    voucher::cancel(db, id, "wrong").unwrap();
    let s = forms::from_draft(db, &voucher::load(db, id).unwrap()).unwrap();
    d.app.run(vec![Cmd::Push(Screen::Sheet(Box::new(s)))]);
    d.press(Key::X, Modifiers::ALT);
    d.key(Key::Y);
    d.click_cell(0, 0);
    d.fill(&["sample i", "1", "", ""]);
    d.done();
    assert!(d.app.msg.contains("cannot be saved"), "{} {}", d.sheet().title, d.dialog());
}

#[test]
fn a_receipt_without_a_number_suggests_no_reference() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.saved_bill();
    let db = d.app.db.as_mut().unwrap();
    let mut main = forms::main_series(db, -1 - VType::ALL.iter().position(|v| *v == VType::Receipt).unwrap() as i64).unwrap();
    main.rules = bookish::db::Rules { kind: 1, repeat: 2, blank: 2 };
    db.save_series(&main).unwrap();
    d.press(Key::F6, Modifiers::ALT);
    d.fill(&["", "", "cash", "", "sample c", "300"]);
    assert_eq!(d.sheet().what, What::Bills(30_000), "{} at {}", d.app.msg, d.at());
    d.fill(&["1/2026", "100"]);
    d.fill(&["new"]);
    assert_eq!((d.at().as_str(), d.sheet().grids[0].rows[1].c[1].t.as_str()), ("0:1:1", ""));
}

impl Drive {
    fn print_setup(&mut self) {
        self.size = egui::vec2(1366.0, 900.0);
        self.frame(vec![], Modifiers::NONE);
        self.app.stack.clear();
        self.app.dlg = None;
        for _ in 0..3 {
            if let Some(name) = ["Tax Invoice Title (blank = auto)", "Invoice / Document Printing", "Configuration", "Administration"].into_iter().find(|n| self.sees(n)) {
                self.tap(name);
            }
        }
        assert_eq!(self.sheet().what, What::InvoiceSetup, "{}", self.app.msg);
    }
    fn answer(&mut self, label: &str, t: &str) {
        self.click_field(label);
        self.fill(&[t]);
    }
    fn click_field(&mut self, label: &str) {
        let f = self.sheet().head.iter().find(|f| f.label == label).unwrap().at;
        let r = self.texts().into_iter().find(|t| t.0 == label).unwrap_or_else(|| panic!("{label} is not on the screen")).1;
        self.click(r.left() + f.2 + 10.0, r.center().y);
    }
    fn kind(&self, key: &str) -> K {
        self.sheet().f(key).unwrap().k.clone()
    }
}

const LOGO: [&str; 5] = ["inv_logo_path", "inv_logo_pos", "inv_logo_type", "inv_logo_h", "inv_logo_w"];

#[test]
fn the_logo_fields_open_only_when_print_logo_is_yes() {
    let mut d = Drive::company();
    d.print_setup();
    assert_eq!((d.sheet().text("inv_qr"), d.sheet().text("inv_logo"), d.sheet().text("inv_logo_type"), d.sheet().text("inv_logo_h")), ("N", "N", "Superimpose", "0.00"));
    assert!(LOGO.iter().all(|k| d.kind(k) == K::Show));
    assert!(d.sees("Logo size 0 - 0.8 inch high"));
    d.click_field("Logo Image Path");
    assert_ne!(d.at(), "inv_logo_path", "a grey field does not open");
    d.click_field("Print Logo ?");
    assert_eq!(d.at(), "inv_logo");
    d.text("y");
    assert!(LOGO.iter().all(|k| d.kind(k) != K::Show));
    for k in LOGO {
        d.key(Key::Enter);
        assert_eq!(d.at(), k);
    }
    d.click_field("Print Logo ?");
    d.text("n");
    assert!(LOGO.iter().all(|k| d.kind(k) == K::Show));
}

#[test]
fn a_logo_chosen_on_screen_prints_and_a_bad_file_is_refused() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.print_setup();
    d.answer("Print Logo ?", "y");
    d.tap("F2 - Done");
    assert_eq!(d.dialog(), "Save the print settings ?");
    d.idle();
    d.tap("Yes");
    assert!(d.app.msg.contains("Choose the logo picture") && d.app.stack.len() == 1, "{}", d.app.msg);
    assert_eq!(d.at(), "inv_logo_path", "the cursor goes to the field to put right");
    let file = d.dir.join("logo.png");
    std::fs::write(&file, "not a picture").unwrap();
    d.answer("Logo Image Path", &file.display().to_string());
    d.answer("Logo Position", "top r");
    d.answer("Logo Print Type", "create");
    d.fill(&["1", "99"]);
    d.app.dlg = None;
    d.tap("F2 - Done");
    d.idle();
    d.tap("Yes");
    assert!(d.app.msg.contains("not a picture"), "{}", d.app.msg);
    std::fs::write(&file, [137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13]).unwrap();
    d.tap("F2 - Done");
    d.idle();
    d.tap("Yes");
    assert!(d.app.msg.contains("0 to 7.5") && d.at() == "inv_logo_w", "{}", d.app.msg);
    d.fill(&["2"]);
    d.app.dlg = None;
    d.tap("F2 - Done");
    d.idle();
    d.tap("Yes");
    assert_eq!(d.app.msg, "Print settings saved");
    d.print_setup();
    assert_eq!(LOGO.map(|k| d.sheet().text(k).to_string())[1..], ["Top Right", "Create Space", "1.00", "2.00"]);
    assert!(LOGO.iter().all(|k| d.kind(k) != K::Show));
    d.app.stack.clear();
    d.sale();
    d.done();
    d.done();
    d.key(Key::Enter);
    d.key(Key::Enter);
    let html = std::fs::read_to_string(&d.app.last_file).unwrap();
    assert!(html.contains("logo right") && html.contains("width:2.00in;height:1.00in") && html.contains("padding-top:1.00in"));
    std::fs::remove_file(&file).unwrap();
    d.key(Key::Escape);
    d.app.dlg = None;
    d.app.stack.clear();
    d.listed();
    d.key(Key::Enter);
    d.press(Key::P, Modifiers::ALT);
    assert!(d.app.msg.contains("without the logo"), "{}", d.app.msg);
}

#[test]
fn switching_on_the_payment_code_says_when_the_upi_id_is_missing() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.print_setup();
    d.answer("Print B2C QR Code ?", "y");
    d.tap("F2 - Done");
    assert!(d.dialog().contains("UPI ID") && d.dialog().contains("Modify Company") && d.dialog().ends_with("Save the print settings ?"), "{}", d.dialog());
    d.idle();
    d.tap("Yes");
    assert_eq!(d.app.msg, "Print settings saved");
    let db = d.app.db.as_mut().unwrap();
    let mut c = db.company().unwrap();
    c.upi = "sample@upi".into();
    db.save_company(&c).unwrap();
    d.print_setup();
    d.tap("F2 - Done");
    assert_eq!(d.dialog(), "Save the print settings ?");
    d.idle();
    d.tap("Yes");
    d.sale();
    d.done();
    d.done();
    d.key(Key::Enter);
    d.key(Key::Enter);
    let html = std::fs::read_to_string(&d.app.last_file).unwrap();
    assert!(html.contains("Scan to pay") && html.contains("Rs. 637.20"));
}

#[test]
fn choosing_a_logo_keeps_what_was_being_typed_elsewhere() {
    let mut d = Drive::company();
    d.print_setup();
    d.answer("Print Logo ?", "y");
    d.click_field("Declaration");
    d.text("true and correct");
    d.app.picked = Some("C:\\Pictures\\shop.png".into());
    d.tap("Choose Logo - F4");
    assert_eq!((d.sheet().text("inv_decl"), d.sheet().text("inv_logo_path")), ("True and correct", "C:\\Pictures\\shop.png"));
    d.click_field("Logo Image Path");
    d.text("half typed");
    d.app.picked = Some("C:\\Pictures\\other.png".into());
    d.tap("Choose Logo - F4");
    assert_eq!((d.sheet().text("inv_logo_path"), d.sheet().edit.clone()), ("C:\\Pictures\\other.png", None));
}

fn sold_four() -> Drive {
    let mut d = Drive::company();
    d.party("sample c", "sundry debtors");
    d.item();
    d.sale();
    d.done();
    d.done();
    d.key(Key::Enter);
    assert!(d.app.msg.contains("saved"), "{}", d.app.msg);
    d.tap("No");
    d
}

impl Drive {
    fn profitability(&mut self, which: &str) {
        self.app.stack.clear();
        self.size = egui::vec2(1400.0, 1100.0);
        if !self.sees("Display") {
            self.tap("Menu");
        }
        let path = ["Display", "MIS Reports", "Profitability Reports", which];
        for n in 0..path.len() {
            if n + 1 == path.len() || !self.scrolled_to(path[n + 1]) {
                self.tap(path[n]);
            }
        }
        self.frame(vec![], Modifiers::NONE);
        self.frame(vec![], Modifiers::NONE);
    }
}

#[test]
fn bill_wise_profit_is_reached_by_click_and_remembers_its_answers() {
    let mut d = sold_four();
    d.profitability("Bill-wise");
    assert_eq!(d.labels(), ["Voucher Series", "Account to be shown by", "Starting Date", "Ending Date", "Show Item Details ?", "Show Sales Return ?", "Item's Cost Price Basis"], "{}", d.app.msg);
    d.fill(&["", "", "", "", "y"]);
    d.tap("OK (F2)");
    assert_eq!(d.tab().table.title, "Bill-wise Profitability", "{}", d.app.msg);
    assert_eq!(d.column(3), ["Sample item", "", ""]);
    d.profitability("Bill-wise");
    assert_eq!(d.sheet().text("details"), "Y");
    d.tap("OK (F2)");
    d.key(Key::Home);
    d.key(Key::Enter);
    assert!(matches!(d.sheet().what, What::Voucher(VType::Sales)));
}

#[test]
fn party_wise_and_item_wise_ask_which_first_like_the_boxes() {
    let mut d = sold_four();
    d.profitability("Party-wise");
    assert_eq!(d.sheet().title, "Profit Calculation report to be generated for");
    for name in ["One Account", "Group of Accounts", "All Accounts"] {
        assert!(d.sees(name), "{name} {:?}", d.shown().iter().map(|x| x.0.clone()).collect::<Vec<_>>());
    }
    d.tap("All Accounts");
    d.tap("OK (F2)");
    assert_eq!(d.tab().table.title, "Party-wise Profitability", "{}", d.app.msg);
    d.key(Key::Home);
    d.key(Key::Enter);
    assert_eq!(d.tab().table.title, "Profitability: Sample c");
    d.profitability("Item-wise");
    assert_eq!(d.sheet().title, "Item-wise Profitability to be shown for");
    d.tap("All Vouchers");
    assert_eq!(d.sheet().title, "Item-wise Gross Profit to be shown for");
    d.tap("All Items");
    assert_eq!(d.labels(), ["Item to be shown by", "Starting Date", "Ending Date", "Show Qty. also ?"]);
    assert_eq!(d.sheet().text("from"), d.sheet().text("to"));
    d.tap("OK (F2)");
    assert_eq!(d.tab().table.title, "Item-wise Gross Profit", "{}", d.app.msg);
    d.profitability("Item-wise");
    d.tap("Only Sale Vouchers");
    d.tap("All Items");
    assert_eq!(d.labels(), ["Account to be shown by", "Item to be shown by", "Starting Date", "Ending Date", "Show Sales Return ?", "Item's Cost Price Basis"]);
    assert_eq!((d.sheet().text("from"), d.sheet().text("returns")), (d.sheet().text("to"), "N"));
    d.tap("OK (F2)");
    assert_eq!(d.tab().table.title, "Item-wise Profitability", "{}", d.app.msg);
    d.key(Key::Home);
    d.key(Key::Enter);
    assert_eq!(d.tab().table.title, "Item-wise Bills: Sample item");
    d.profitability("Item-wise");
    d.tap("Only Sale Vouchers");
    d.tap("One Item");
    assert_eq!(d.labels(), ["Select Item", "Starting Date", "Ending Date", "Show Sales Return ?", "Item's Cost Price Basis"]);
    assert_eq!(d.sheet().text("from"), d.sheet().text("to"));
    d.profitability("Item-wise");
    d.tap("Only Sale Vouchers");
    d.tap("Group of Items");
    assert_eq!(d.labels(), ["Select Group", "Item to be shown by", "Starting Date", "Ending Date", "Show Sales Return ?", "Item's Cost Price Basis"]);
    d.profitability("Party-wise");
    d.tap("Group of Accounts");
    assert_eq!(d.labels()[0], "Select Group");
}

#[test]
fn a_choice_box_opened_on_the_home_screen_is_drawn() {
    let mut d = Drive::company();
    d.press(Key::F3, Modifiers::ALT);
    d.frame(vec![], Modifiers::NONE);
    assert!(d.sees("Add Voucher") && d.sees("OK (F2)"), "{}", d.app.msg);
}

#[test]
fn accepting_a_box_at_once_takes_its_first_choice() {
    let mut d = sold_four();
    d.profitability("Party-wise");
    d.tap("OK (F2)");
    assert_eq!(d.labels()[0], "Select Account", "{}", d.app.msg);
    d.profitability("Item-wise");
    d.tap("OK (F2)");
    assert_eq!(d.sheet().title, "Item-wise Gross Profit to be shown for");
    d.key(Key::Enter);
    d.frame(vec![], Modifiers::NONE);
    assert_eq!(d.labels()[0], "Item to be shown by", "{}", d.sheet().title);
}

#[test]
fn a_voucher_type_box_accepted_empty_stays_and_asks_for_a_choice() {
    let mut d = Drive::company();
    d.press(Key::F3, Modifiers::ALT);
    d.key(Key::F2);
    assert!(d.app.msg.contains("Choose one"), "{}", d.app.msg);
    assert!(matches!(d.sheet().what, What::Pick(_)));
    d.key(Key::Escape);
    d.app.stack.clear();
    d.press(Key::F8, Modifiers::ALT);
    d.key(Key::F6);
    d.key(Key::F2);
    assert!(d.app.msg.contains("Choose one"), "{}", d.app.msg);
    assert!(matches!(d.sheet().what, What::Pick(_)));
}

#[test]
fn the_key_bar_offers_only_keys_that_do_something() {
    let mut d = Drive::company();
    let shown = |d: &mut Drive, t: &str| d.texts().iter().any(|x| x.0 == t);
    d.press(Key::F8, Modifiers::ALT);
    assert!(shown(&mut d, "F11 - Pick Order/Challan"));
    assert!(!shown(&mut d, "F8 - Delete"));
    d.app.stack.clear();
    d.press(Key::F6, Modifiers::ALT);
    assert!(!shown(&mut d, "F11 - Pick Order/Challan"));
    d.key(Key::F11);
    assert!(d.app.msg.is_empty(), "{}", d.app.msg);
    d.app.stack.clear();
    d.press(Key::F1, Modifiers::ALT);
    assert!(!shown(&mut d, "F8 - Delete"));
    d.app.stack.clear();
    d.party("sample customer", "sundry d");
    d.sale_for_keys();
    assert!(shown(&mut d, "F8 - Delete"));
}

impl Drive {
    fn sale_for_keys(&mut self) {
        self.item();
        self.sale();
        self.done();
        self.done();
        self.key(Key::Enter);
        self.key(Key::N);
        self.key(Key::F5);
        self.key(Key::Enter);
        assert!(self.sheet().id > 0, "{}", self.app.msg);
    }
}

impl Drive {
    fn analysed() -> Drive {
        let mut d = Drive::company();
        d.size = egui::vec2(1366.0, 1400.0);
        d.frame(vec![], Modifiers::NONE);
        let db = d.app.db.as_mut().unwrap();
        let grocery = db.save_simple(bookish::db::Simple::ItemGroup, 0, "Grocery").unwrap();
        let groups = db.groups().unwrap();
        let group = |n: &str| groups.iter().find(|g| g.name == n).unwrap().id;
        let (debtors, creditors) = (group("Sundry Debtors"), group("Sundry Creditors"));
        let party = |db: &mut Db, name: &str, group_id| db.save_account(&Account { name: name.into(), group_id, state: "09".into(), ..Default::default() }).unwrap();
        let (asha, mill) = (party(db, "Asha", debtors), party(db, "Mill", creditors));
        let item = db.save_item(&Item { name: "Rice".into(), group_id: grocery, unit_id: 1, opening_qty: 100_000, ..Default::default() }).unwrap();
        for (vtype, party_id, qty) in [(VType::Purchase, mill, 7), (VType::Sales, asha, 3)] {
            let line = voucher::Line { item_id: item, qty: qty * 1000, rate: 5_000, disc: 0, tax: 0, alt: None };
            voucher::save(db, &voucher::Draft { party_id, place: "09".into(), stype: "Local-ItemWise".into(), godown_id: 1, lines: vec![line], ..voucher::Draft::new(vtype, april(1)) }).unwrap();
        }
        d
    }
    fn menu_report(&mut self, section: &str, entry: &str) {
        self.app.stack.clear();
        self.app.msg.clear();
        self.frame(vec![], Modifiers::NONE);
        if !self.app.menu_shown() {
            self.key(Key::ArrowDown);
        }
        if !self.shown().iter().any(|x| x.0 == section) {
            self.tap("Display");
        }
        if !self.scrolled_to(entry) {
            self.tap(section);
        }
        self.tap(entry);
        assert!(matches!(self.app.stack.last(), Some(Screen::Sheet(_))), "{entry}: {}", self.app.msg);
    }
}

impl Drive {
    fn numbered(&mut self, series: i64, day: u32, number: &str) -> i64 {
        let party = self.account("Sample customer");
        let db = self.app.db.as_mut().unwrap();
        let item = db.items().unwrap()[0].id;
        let line = voucher::Line { item_id: item, qty: 1000, rate: 1000, disc: 0, tax: 1800, alt: None };
        voucher::save(db, &voucher::Draft { party_id: party, place: "09".into(), stype: "Local-ItemWise".into(), godown_id: 1, lines: vec![line], series_id: series, number: number.into(), ..voucher::Draft::new(VType::Sales, april(day)) }).unwrap()
    }
    fn typed_books() -> (Drive, i64) {
        let mut d = Drive::company();
        d.app.today = april(30);
        d.party("sample customer", "sundry d");
        d.item();
        d.typed_series("", "");
        let id = d.app.db.as_ref().unwrap().series(VType::Sales).unwrap()[0].id;
        d.size = egui::vec2(1366.0, 1100.0);
        d.frame(vec![], Modifiers::NONE);
        (d, id)
    }
    fn numbering_box(&mut self, entry: &str) {
        self.app.stack.clear();
        self.frame(vec![], Modifiers::NONE);
        if !self.app.menu_shown() {
            self.tap("Menu");
        }
        for name in ["Display", "Check List", "Voucher Numbering Reports", entry] {
            self.idle();
            self.tap(name);
        }
        self.frame(vec![], Modifiers::NONE);
    }
    fn headings(&self) -> Vec<&'static str> {
        self.tab().table.columns.iter().map(|c| c.0).collect()
    }
}

#[test]
fn every_new_analysis_form_opens_by_click_asks_its_questions_and_shows_its_table() {
    type Asked<'a> = (&'a str, &'a [&'a str], &'a [&'a str], &'a [&'a str]);
    let lists: [Asked; 8] = [
        ("One Party - Group of Items", &["Select Item Group", "Select Party", "Starting Date", "Ending Date", "Column to be Shown as", "Item to be shown by", "Show Unmoved Items ?", "Show Value of Items ?", "Show GST Amt. ?", "Show No. of Vouchers ?"], &["groc", "@", "", "30-4-2026", "", "", "", "", "", ""], &["Item Details", "Unit", "Qty"]),
        ("One Party - All Item Groups", &["Select Party", "Starting Date", "Ending Date", "Show Value of Items ?", "Show Unmoved Groups ?", "Show GST Amt. ?", "Column to be Shown as", "Show No. of Vouchers ?"], &["@", "", "30-4-2026", "", "", "", "", ""], &["Item Group Name", "Unit", "Qty"]),
        ("One Party Group - All Items", &["Select Party Group", "Starting Date", "Ending Date", "Column to be Shown as", "Item to be shown by", "Show Unmoved Items ?", "Show Value of Items ?", "Show GST Amt. ?", "Show No. of Vouchers ?"], &["#", "", "30-4-2026", "", "", "", "", "", ""], &["Item Details", "Unit", "Qty"]),
        ("One Party Group - Group of Items", &["Select Item Group", "Select Party Group", "Starting Date", "Ending Date", "Column to be Shown as", "Item to be shown by", "Show Unmoved Items ?", "Show Value of Items ?", "Show GST Amt. ?", "Show No. of Vouchers ?"], &["groc", "#", "", "30-4-2026", "", "", "", "", "", ""], &["Item Details", "Unit", "Qty"]),
        ("One Item - Group of Parties", &["Select Item", "Select Group of Parties", "Column to be Shown as", "Show No. of Vouchers ?", "Starting Date", "Ending Date", "Account to be shown by", "Show Address of Parties/Accounts ?", "Show Party GSTIN ?", "Show Unmoved Parties ?", "Show Value of Items ?", "Show GST Amt. ?"], &["rice", "#", "", "", "", "30-4-2026", "", "", "", "", "", ""], &["Account Name", "Qty", "Unit", "Amt", "Avg. Price"]),
        ("One Item - All Party Groups", &["Select Item", "Column to be Shown as", "Show No. of Vouchers ?", "Starting Date", "Ending Date", "Show Unmoved Groups ?", "Show Value of Items ?", "Show GST Amt. ?"], &["rice", "", "", "", "30-4-2026", "", "", ""], &["Party Group Name", "Qty", "Unit", "Amt", "Avg. Price"]),
        ("One Item Group - All Parties", &["Select Item Group", "Column to be Shown as", "Show No. of Vouchers ?", "Starting Date", "Ending Date", "Account to be shown by", "Caption for Qty. Unit", "Show Address of Parties/Accounts ?", "Show Party GSTIN ?", "Show Unmoved Parties ?", "Show Value of Items ?", "Show GST Amt. ?"], &["groc", "", "", "", "30-4-2026", "", "", "", "", "", "", ""], &["Account Name", "Qty", "Unit", "Amt", "Avg. Price"]),
        ("One Item Group - Group of Parties", &["Select Item Group", "Select Group of Parties", "Column to be Shown as", "Show No. of Vouchers ?", "Starting Date", "Ending Date", "Account to be shown by", "Caption for Qty. Unit", "Show Address of Parties/Accounts ?", "Show Party GSTIN ?", "Show Unmoved Parties ?", "Show Value of Items ?", "Show GST Amt. ?"], &["groc", "#", "", "", "", "30-4-2026", "", "", "", "", "", "", ""], &["Account Name", "Qty", "Unit", "Amt", "Avg. Price"]),
    ];
    for (word, section, party, group, qty) in [("Sale", "Sales Analysis", "asha", "sundry debtors", "3"), ("Purchase", "Purchase Analysis", "mill", "sundry creditors", "7")] {
        let mut d = Drive::analysed();
        for (name, labels, answers, columns) in lists {
            d.menu_report(section, name);
            assert_eq!(d.sheet().title, format!("{section} ({name})"));
            assert_eq!(d.labels(), labels, "{word} {name}");
            for a in answers {
                let a = match *a { "@" => party, "#" => group, a => a };
                d.fill(&[a]);
            }
            let t = &d.tab().table;
            let want: Vec<String> = columns.iter().map(|c| match *c { "Qty" => format!("Nett {word} Qty."), "Amt" => format!("Nett {word} Amt."), c => c.into() }).collect();
            assert_eq!(t.columns.iter().map(|c| c.0).collect::<Vec<_>>(), want, "{word} {name}");
            let total = t.rows.iter().find(|r| r.cells[0] == "Total").unwrap();
            let at = want.iter().position(|c| c.ends_with("Qty.")).unwrap();
            assert_eq!(total.cells[at], qty, "{word} {name}: {:?}", t.rows);
            assert!(d.shown().iter().any(|x| x.0 == format!("Nett {word} Qty.")), "{word} {name}");
        }
    }
}

#[test]
fn an_analysis_form_is_answered_with_the_mouse() {
    let mut d = Drive::analysed();
    d.menu_report("Sales Analysis", "One Party - Group of Items");
    d.fill(&["groc", "asha"]);
    d.click_field("Column to be Shown as");
    d.fill(&["sales and"]);
    d.click_field("Show Value of Items ?");
    d.text("y");
    d.click_field("Ending Date");
    d.fill(&["30-4-2026"]);
    d.tap("OK (F2)");
    let t = &d.tab().table;
    assert_eq!(t.title, "Sales Analysis (One Party - Group of Items)");
    assert!(t.period.ends_with("Item Group : Grocery      Party : Asha"), "{}", t.period);
    assert_eq!(t.columns.iter().map(|c| c.0).collect::<Vec<_>>(), ["Item Details", "Unit", "Sale Qty.", "Sale Return Qty.", "Nett Sale Qty.", "Sale Amt.", "Sale Return Amt.", "Nett Sale Amt.", "Avg. Price"]);
    assert_eq!(d.tab().table.rows[0].cells, ["Rice", "Pcs.", "3", "0", "3", "150.00", "0.00", "150.00", "50.00"]);
}

#[test]
fn the_analysis_menus_list_the_forms_in_order_and_ask_for_the_alternate_unit_only_when_it_is_on() {
    use bookish::ui::menu;
    let nodes: Vec<menu::Node> = menu::SECTIONS.iter().flat_map(|(_, b)| menu::parse(b).unwrap()).collect();
    for section in ["Sales Analysis", "Purchase Analysis"] {
        let at = nodes.iter().position(|n| n.name == section).unwrap();
        let names: Vec<&str> = nodes[at + 1..].iter().take_while(|n| n.depth > nodes[at].depth).map(|n| n.name.as_str()).filter(|n| !n.is_empty()).collect();
        assert_eq!(names, ["Item-wise", "Party-wise", "Item Group-wise", "Party Group-wise", "One Party - All Items", "One Party - Group of Items", "One Party - All Item Groups", "One Party Group - All Items", "One Party Group - Group of Items", "One Item - All Parties", "One Item - Group of Parties", "One Item - All Party Groups", "One Item Group - All Parties", "One Item Group - Group of Parties"]);
    }
    let mut d = Drive::analysed();
    d.alternate_units();
    d.menu_report("Sales Analysis", "One Party Group - All Items");
    assert!(d.labels().contains(&"Report to be shown in".to_string()), "{:?}", d.labels());
}

#[test]
fn blank_voucher_numbers_are_listed_by_mouse() {
    let (mut d, s) = Drive::typed_books();
    let id = d.numbered(s, 2, "");
    d.numbered(s, 3, "A-1");
    d.numbering_box("Blank Voucher Nos.");
    assert_eq!((d.sheet().title.as_str(), d.labels()), ("Vouchers with Blank Voucher No.", ["Voucher Type", "Voucher Series", "Starting Date", "Ending Date"].map(String::from).to_vec()), "{}", d.app.msg);
    d.tap("OK (F2)");
    assert_eq!((d.tab().table.title.as_str(), d.headings()), ("Vouchers with Blank Voucher No.", vec!["Voucher Series", "Date", "Party"]));
    assert!(d.tab().table.period.ends_with("Voucher Type : Sales ; Series : All"), "{}", d.tab().table.period);
    assert_eq!(d.tab().table.rows.iter().map(|r| r.cells.clone()).collect::<Vec<_>>(), [["Typed", "02-04-2026", "Sample customer"].map(String::from).to_vec()]);
    d.key(Key::Enter);
    assert_eq!(d.sheet().id, id);
}

#[test]
fn duplicate_voucher_numbers_are_listed_by_mouse() {
    let (mut d, s) = Drive::typed_books();
    d.numbered(s, 2, "A-1");
    let second = d.numbered(s, 3, "a-1");
    d.numbered(0, 4, "");
    d.numbering_box("Duplicate Voucher Nos.");
    assert_eq!(d.sheet().title, "Vouchers with Duplicate Voucher No.", "{}", d.app.msg);
    assert_eq!(d.labels()[2], "Consider Duplicate Vch No. across all series ?");
    assert_eq!(d.sheet().text("across"), "N");
    d.tap("OK (F2)");
    assert_eq!((d.tab().table.title.as_str(), d.headings()), ("Vouchers with Repeated Voucher No.", vec!["Voucher Series", "Voucher Number", "Reason"]));
    assert_eq!((d.column(1), d.column(2)), (vec!["A-1".to_string(), "a-1".into()], vec!["Same number on 2 vouchers".to_string(); 2]));
    d.on(1);
    d.key(Key::Enter);
    assert_eq!(d.sheet().id, second);
}

#[test]
fn missing_voucher_numbers_are_listed_by_mouse() {
    let (mut d, s) = Drive::typed_books();
    d.numbered(s, 2, "A-1");
    d.numbered(s, 3, "A-4");
    d.numbering_box("Missing Voucher Nos.");
    assert_eq!(d.sheet().title, "Missing Voucher No.", "{}", d.app.msg);
    assert_eq!(d.labels(), ["Voucher Type", "Voucher Series", "Prefix for Vch No", "Suffix for Vch No", "Starting Date", "Ending Date"]);
    d.tap("OK (F2)");
    assert_eq!((d.tab().table.title.as_str(), d.headings()), ("Missing Voucher No.", vec!["Voucher Series", "Missing Voucher Number", "Reason"]));
    assert_eq!(d.column(1), ["A-2", "A-3"]);
    d.key(Key::Enter);
    assert!(matches!(d.app.stack.last(), Some(Screen::Tab(_))));
    d.key(Key::Escape);
    assert_eq!(d.at(), "vtype");
    d.fill(&["", "", "b-"]);
    d.key(Key::F2);
    assert!(d.column(1).is_empty(), "{}", d.app.msg);
}

#[test]
fn unsequenced_voucher_numbers_are_listed_by_mouse() {
    let (mut d, s) = Drive::typed_books();
    d.numbered(s, 2, "5");
    let low = d.numbered(s, 4, "3");
    d.numbered(s, 5, "6");
    d.numbering_box("Unsequenced Voucher Nos.");
    assert_eq!(d.sheet().title, "Vouchers with Unsequenced Voucher No.", "{}", d.app.msg);
    assert_eq!(d.labels().len(), 6);
    d.tap("OK (F2)");
    assert_eq!((d.tab().table.title.as_str(), d.headings()), ("Vouchers with Unsequenced Voucher No.", vec!["Voucher Series", "Date", "Voucher Number", "Reason"]));
    assert_eq!(d.column(2), ["3"]);
    assert_eq!(d.column(3), ["Lower than 5 dated 02-04-2026"]);
    d.key(Key::Enter);
    assert_eq!(d.sheet().id, low);
}

#[test]
fn the_audit_trail_box_ends_no_earlier_than_today() {
    let mut d = Drive::company();
    d.app.today = chrono::NaiveDate::from_ymd_opt(2027, 5, 1).unwrap();
    d.open_report_box(Report::AuditLog);
    assert_eq!(d.sheet().text("to"), "01-05-2027");
}

impl Drive {
    fn open_report_box(&mut self, r: Report) {
        self.app.stack.clear();
        self.app.run(vec![bookish::ui::Cmd::Act(bookish::ui::menu::Act::Report(r))]);
    }
}

#[test]
fn delete_is_offered_on_a_report_only_when_the_row_is_a_voucher() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.sale_for_keys();
    d.open_report_box(Report::TrialBalance);
    d.key(Key::F2);
    assert!(d.texts().iter().any(|x| x.0 == "F2 - Change Date"));
    assert!(!d.texts().iter().any(|x| x.0 == "F8 - Delete"));
    d.open_report_box(Report::DayBook);
    d.key(Key::F2);
    assert!(d.texts().iter().any(|x| x.0 == "F8 - Delete"));
}

impl Drive {
    fn walk(&mut self, path: &[&str]) {
        self.app.stack.clear();
        self.size = egui::vec2(1400.0, 1100.0);
        if !self.sees("Display") {
            self.tap("Menu");
        }
        for n in 0..path.len() {
            if n + 1 == path.len() || !self.scrolled_to(path[n + 1]) {
                self.tap(path[n]);
            }
        }
        self.frame(vec![], Modifiers::NONE);
        self.frame(vec![], Modifiers::NONE);
    }
    fn ageing(&mut self, side: &str) {
        self.walk(&["Display", "Outstanding Analysis", side]);
    }
}

#[test]
fn single_column_cash_book_lists_and_accepts_only_cash_and_bank() {
    let mut d = sold_four();
    d.walk(&["Display", "Account Books", "Cash/Bank Book", "Single Column"]);
    assert_eq!(d.sheet().title, "Cash/Bank Book", "{}", d.app.msg);
    assert_eq!(d.labels(), ["Account Name", "Starting Date", "Ending Date"]);
    d.text("sample");
    assert!(!d.sees("Sample c"), "{:?}", d.shown().iter().map(|x| x.0.clone()).collect::<Vec<_>>());
    d.key(Key::Enter);
    assert!(d.at() == "account" && d.app.msg.contains("Nothing matches"), "{}", d.app.msg);
    d.walk(&["Display", "Account Books", "Cash/Bank Book", "Single Column"]);
    d.text("cas");
    d.tap("Cash");
    d.tap("OK (F2)");
    assert_eq!(d.tab().table.title, "Cash/Bank Book", "{}", d.app.msg);
    assert!(d.tab().table.period.contains("Account : Cash"), "{}", d.tab().table.period);
    assert!(d.column(3).contains(&"Opening Balance".to_string()));
    for name in ["Multiple Column", "Bank Book (As per Clr. Date)"] {
        d.walk(&["Display", "Account Books", "Cash/Bank Book", name]);
        assert!(d.app.stack.is_empty() && d.app.msg.contains("not built yet"), "{name}: {}", d.app.msg);
    }
}

#[test]
fn ageing_for_all_accounts_by_click_opens_the_pending_bills_and_the_voucher() {
    let mut d = sold_four();
    d.ageing("Ageing (Receivables)");
    assert_eq!(d.sheet().title, "Ageing Analysis for", "{}", d.app.msg);
    for name in ["One Account", "Group of Accounts", "All Accounts"] {
        assert!(d.sees(name), "{name}");
    }
    assert!(!d.sees("Selected Accounts") && !d.sees("Selected Groups"));
    d.tap("All Accounts");
    assert_eq!(d.labels(), ["Ageing Basis - Due Date / Bill Date (D/B)", "Starting Date", "Ending Date", "Bills Status as on", "Account to be shown by", "Show Mobile No. ?"]);
    assert_eq!((d.sheet().text("ageby"), d.sheet().text("status")), ("D", d.sheet().text("to")));
    d.tap("OK (F2)");
    assert_eq!(d.tab().table.title, "Ageing Analysis ( Receivables )", "{}", d.app.msg);
    let heads: Vec<&str> = d.tab().table.columns.iter().map(|c| c.0).collect();
    assert_eq!(heads, ["Account", "( 0 - 30 ) Days", "( 31 - 60 ) Days", "( 61 - 90 ) Days", "( 91 - 120 ) Days", "( 121 - 150 ) Days", "(>=151) Days", "Total Amt."]);
    assert!(d.sees("Sample c") && d.sees("Total"));
    let due = bookish::money::money(d.pending("Sample c").iter().sum());
    assert_eq!(d.column(0), ["Sample c", "Total"]);
    assert_eq!((d.column(1), d.column(2), d.column(7)), (vec![due.clone(), due.clone()], vec![String::new(); 2], vec![due.clone(), due.clone()]));
    d.key(Key::Home);
    d.key(Key::Enter);
    assert_eq!(d.tab().table.title, "Pending Bills: Sample c", "{}", d.app.msg);
    assert_eq!(d.column(3)[0], due);
    d.key(Key::Home);
    d.key(Key::Enter);
    assert!(matches!(d.sheet().what, What::Voucher(VType::Sales)), "{}", d.app.msg);
}

#[test]
fn ageing_asks_the_account_or_the_group_first() {
    let mut d = sold_four();
    d.ageing("Ageing (Receivables)");
    d.tap("One Account");
    assert_eq!(d.labels()[0], "Account Name", "{}", d.app.msg);
    d.text("sample");
    d.tap("Sample c");
    d.fill(&["b", "", "", ""]);
    assert_eq!(d.sheet().text("ageby"), "B");
    d.tap("OK (F2)");
    assert_eq!(d.column(0), ["Sample c", "Total"], "{}", d.app.msg);
    d.ageing("Ageing (Receivables)");
    d.tap("Group of Accounts");
    assert_eq!(d.labels()[0], "Group Name", "{}", d.app.msg);
    d.tap("Sundry Debtors");
    d.tap("OK (F2)");
    assert_eq!(d.column(0), ["Sample c", "Total"], "{}", d.app.msg);
    d.ageing("Ageing (Payables)");
    d.tap("All Accounts");
    d.tap("OK (F2)");
    assert_eq!(d.tab().table.title, "Ageing Analysis ( Payables )", "{}", d.app.msg);
    assert_eq!(d.column(0), ["Total"]);
}

#[test]
fn bills_status_date_follows_the_ending_date_and_a_wrong_basis_is_refused() {
    let mut d = sold_four();
    d.ageing("Ageing (Receivables)");
    d.tap("All Accounts");
    d.fill(&["x", "", "30-6-2026"]);
    assert_eq!(d.sheet().text("status"), "30-06-2026");
    d.tap("OK (F2)");
    assert!(d.app.msg.contains("D for Due Date"), "{}", d.app.msg);
}

const FULL: &str = "Warning for batch";

impl Drive {
    fn batch_company() -> Drive {
        let mut d = Drive::company();
        d.party("sample customer", "sundry d");
        d.party("main supplier", "sundry c");
        d.item();
        let db = d.app.db.as_mut().unwrap();
        db.set_options(&[("batch".into(), true)]).unwrap();
        let mut i = db.items().unwrap().remove(0);
        i.extra.insert("batch".into(), "Y".into());
        db.save_item(&i).unwrap();
        d
    }
    fn batch_line(&mut self, v: VType, party: &str, qty: &str) {
        self.app.stack.clear();
        self.app.dlg = None;
        self.app.run(vec![Cmd::Act(Act::Voucher(v, Op::Add))]);
        self.frame(vec![], Modifiers::NONE);
        self.fill(&["", "", party, "", "sample i", qty]);
        assert_eq!(self.sheet().what, What::Batch, "{}", self.app.msg);
    }
    fn price_and_save(&mut self) {
        assert_eq!(self.sheet().what, What::Price, "{}: {}", self.app.msg, self.dialog());
        self.fill(&["", "10"]);
        for k in [Key::F2, Key::F2, Key::F2, Key::Y, Key::N] {
            self.key(k);
        }
        assert!(self.app.msg.contains("saved"), "{} {}", self.app.msg, self.dialog());
    }
    fn bought_ten(&mut self) {
        self.batch_line(VType::Purchase, "main s", "10");
        self.fill(&["b1", "", "", "30-6-2026"]);
        self.price_and_save();
    }
    fn cells(&self, row: usize) -> Vec<String> {
        self.sheet().grids[0].rows[row].c.iter().map(|c| c.t.clone()).collect()
    }
    fn batch_rows(&self) -> Vec<(String, i64)> {
        let db = self.app.db.as_ref().unwrap();
        let item = db.items().unwrap()[0].id;
        bookish::batch::stock(db, item, 0, chrono::NaiveDate::MAX).unwrap().into_iter().map(|b| (b.no, bookish::money::whole(b.fine) / 1000)).collect()
    }
}

#[test]
fn the_batch_option_asks_its_settings_with_their_usual_answers() {
    let mut d = Drive::company();
    d.app.run(vec![Cmd::Act(Act::Options)]);
    d.frame(vec![], Modifiers::NONE);
    d.click_field("Batch-wise Details");
    d.fill(&["y"]);
    assert_eq!(d.sheet().title, "Batch-wise Detail Options", "{}", d.app.msg);
    assert_eq!(d.labels(), ["Mfg. Date Input", "Expiry Date Input", "Allow Issue of Expired Batches", "Warning Days before Expiry", "Allow Negative Stock", "Allow Duplicate Batches", "Enforce Full Qty allocation to Batches", "Show Zero Stock Batches in Append List", "Show Pending Batches Till Voucher Date", "Do not show Expired Batches for adjustment"]);
    let values: Vec<String> = d.sheet().head.iter().map(|f| f.t.clone()).collect();
    assert_eq!(values, ["Full Date", "Full Date", "Allow with Warning", "0", "Allow with Warning", "Allow with Warning", "Y", "N", "N", "N"]);
    d.click_field("Allow Negative Stock");
    d.fill(&["don"]);
    d.tap("OK (F2)");
    assert_eq!(d.sheet().title, "Features / Options", "{}", d.app.msg);
    d.key(Key::F2);
    d.key(Key::Enter);
    let db = d.app.db.as_ref().unwrap();
    assert!(db.option("batch"), "{}", d.app.msg);
    assert_eq!(db.setting("batch_negative"), "Don't Allow");
}

#[test]
fn a_new_item_is_batch_wise_and_asks_how_batches_are_numbered() {
    let mut d = Drive::company();
    d.press(Key::F2, Modifiers::ALT);
    assert!(d.sheet().f("batch").is_none(), "nothing changes while the option is off");
    d.app.stack.clear();
    d.app.db.as_mut().unwrap().set_options(&[("batch".into(), true)]).unwrap();
    d.press(Key::F2, Modifiers::ALT);
    assert_eq!(["batch", "batch_dates", "batch_days"].map(|k| d.sheet().text(k).to_string()), ["Y", "Both", "0"]);
    assert!(["Batch-wise Details", "Exp./Mfg. Date Required", "Expiry Days"].iter().all(|l| d.labels().contains(&l.to_string())));
    d.fill(&["sample item", "", "", "", "pcs"]);
    d.click_field("HSN/SAC Code");
    d.fill(&["8471"]);
    d.key(Key::F2);
    assert_eq!((d.sheet().title.as_str(), d.sheet().head[0].t.as_str()), ("Item - Batch Numbering Type Details", "Manual Numbering"), "{}", d.app.msg);
    d.tap("OK (F2)");
    assert_eq!(d.dialog(), "Save this master ?");
    d.key(Key::Enter);
    let i = &d.app.db.as_ref().unwrap().items().unwrap()[0];
    assert!(i.batch(), "{}", d.app.msg);
}

#[test]
fn a_purchase_takes_its_batches_and_a_sale_picks_them() {
    let mut d = Drive::batch_company();
    d.batch_line(VType::Purchase, "main s", "10");
    assert_eq!(d.sheet().title, "Item Batch Details (Purchase Voucher)");
    assert!(["Item : Sample item", "Qty. In : 10 Pcs.", "Batch No. (Manual Mode)", "Qty. (Pcs.)", "Mfg.Date", "Exp.Date", "Alt+M Manual", "Alt+P Append", "Alt+D Adjust", "Esc Quit   F2 Done", "Ok", "Quit"].iter().all(|t| d.sees(t)), "{:?}", d.shown());
    d.fill(&["b1"]);
    assert_eq!(d.cells(0), ["B1", "10", "01-04-2026", "01-04-2026"], "{}", d.app.msg);
    d.fill(&["6", ""]);
    d.fill(&["30-6-2026"]);
    assert_eq!((d.at().as_str(), d.cells(1)), ("0:1:0", vec![String::new(), "4".into(), "01-04-2026".into(), "01-04-2026".into()]), "{}", d.app.msg);
    assert!(d.sees("Batch Stock : 6 Pcs."), "{:?}", d.sheet().grids[0].foot);
    d.tap("Ok");
    assert!(d.app.msg.contains("10 Pcs.") && d.sheet().what == What::Batch, "the whole quantity is needed: {}", d.app.msg);
    d.fill(&["b2", "", "", "31-12-2026"]);
    d.price_and_save();
    assert_eq!(d.batch_rows(), [("B1".to_string(), 6), ("B2".to_string(), 4)]);

    d.batch_line(VType::Sales, "sample c", "4");
    assert_eq!(d.sheet().title, "Item Batch Details (Sales Voucher)");
    assert!(d.sees("Qty. Out : 4 Pcs.") && d.sees("Batch No. (Adjust Mode)") && d.sees("( On Account : 4 )"), "{:?}", d.shown());
    d.key(Key::Enter);
    assert!(d.sees("B1") && d.sees("6 Pcs.   Exp.: 30-06-2026") && d.sees("Mfg. Date : 01-04-2026"), "{:?}", d.shown());
    d.key(Key::Enter);
    assert_eq!(d.cells(0), ["B1", "4", "01-04-2026", "30-06-2026"], "{}", d.app.msg);
    d.key(Key::Enter);
    assert_eq!(d.sheet().what, What::Price, "{} {}", d.app.msg, d.dialog());
    d.fill(&["", "10"]);
    d.key(Key::ArrowUp);
    assert!(d.info("Item Info").ends_with("Batch No. Details:\nB1;4 Pcs.;2 Pcs."), "{}", d.info("Item Info"));
    for k in [Key::F2, Key::F2, Key::F2, Key::Y, Key::N] {
        d.key(k);
    }
    assert_eq!(d.batch_rows(), [("B1".to_string(), 2), ("B2".to_string(), 4)], "{}", d.app.msg);
}

#[test]
fn batch_warnings_ask_before_going_on_and_a_late_mfg_date_is_refused() {
    let mut d = Drive::batch_company();
    d.batch_line(VType::Purchase, "main s", "1");
    d.fill(&["b1", "", "2-4-2026", "30-6-2026"]);
    assert_eq!(d.app.msg, "Mfr. Date can not be greater than voucher date at S.No - 1", "{FULL}");
    assert_eq!(d.sheet().what, What::Batch);
    d.app.stack.clear();
    d.bought_ten();
    d.batch_line(VType::Sales, "sample c", "12");
    d.tap("Alt+M Manual");
    assert!(d.sees("Batch No. (Manual Mode)"));
    d.fill(&["b1", "", "", "30-6-2026"]);
    assert!(d.dialog().contains("negative") && d.dialog().contains("Do you want to Continue ?"), "{} {}", d.dialog(), d.app.msg);
    d.tap("No");
    assert_eq!(d.sheet().what, What::Batch);
    d.tap("Ok");
    d.tap("Yes");
    assert_eq!(d.sheet().what, What::Price, "{}", d.app.msg);
    d.app.stack.clear();
    d.batch_line(VType::Purchase, "main s", "1");
    d.fill(&["b1", "", "", ""]);
    assert!(d.dialog().contains("already"), "{}", d.dialog());
    d.app.dlg = None;
    d.press(Key::P, Modifiers::ALT);
    assert!(d.sees("Batch No. (Append Mode)"), "{}", d.app.msg);
    d.tap("Quit");
    assert_eq!(d.at(), "0:0:1", "quitting goes back to the quantity: {}", d.app.msg);
}

#[test]
fn a_saved_batch_bill_opens_with_its_batches_and_changes_the_stock() {
    let mut d = Drive::batch_company();
    d.bought_ten();
    let db = d.app.db.as_ref().unwrap();
    let id = db.conn.query_row("SELECT id FROM voucher", [], |r| r.get(0)).unwrap();
    let s = forms::from_draft(db, &voucher::load(db, id).unwrap()).unwrap();
    d.app.stack.clear();
    d.app.run(vec![Cmd::Push(Screen::Sheet(Box::new(s)))]);
    d.frame(vec![], Modifiers::NONE);
    d.click_cell(0, 1);
    d.fill(&["7"]);
    assert_eq!((d.sheet().what.clone(), d.cells(0)), (What::Batch, vec!["B1".to_string(), "10".into(), "01-04-2026".into(), "30-06-2026".into()]), "{}", d.app.msg);
    d.fill(&["", "7", "", ""]);
    assert_eq!(d.sheet().what, What::Price, "{} {}", d.app.msg, d.dialog());
    d.fill(&["", "10"]);
    for k in [Key::F2, Key::F2, Key::F2, Key::Y, Key::N] {
        d.key(k);
    }
    assert_eq!(d.batch_rows(), [("B1".to_string(), 7)], "{} {}", d.app.msg, d.dialog());
}

#[test]
fn batch_wise_reports_are_reached_by_click_and_drill_down() {
    let mut d = Drive::batch_company();
    d.bought_ten();
    d.size = egui::vec2(1400.0, 1100.0);
    let open = |d: &mut Drive, which: &str| {
        d.app.stack.clear();
        d.frame(vec![], Modifiers::NONE);
        if !d.sees("Display") {
            d.tap("Menu");
        }
        if !d.sees("Inventory Summary") {
            d.tap("Display");
        }
        if !d.sees(which) {
            d.idle();
            d.tap("Batch-wise Reports");
        }
        d.idle();
        d.tap(which);
        d.frame(vec![], Modifiers::NONE);
    };
    open(&mut d, "Batch-wise Stock");
    assert_eq!(d.sheet().title, "Batch-wise Stock for", "{}", d.app.msg);
    d.tap("All Items");
    assert_eq!(d.sheet().title, "Level of details to be shown");
    d.tap("Entry-wise Details");
    assert_eq!(d.labels(), ["Starting Date", "Ending Date", "Batches Status as on", "Batch Stock Status to be Shown for", "Type of Entries to be Considered", "Item to be shown by", "Report to be shown in", "Show Value of Batches"]);
    assert_eq!(["lots", "entries", "itemshow", "unit", "values"].map(|k| d.sheet().text(k).to_string()), ["--ALL--", "Pending", "Name", "Main Unit", "N"]);
    d.tap("OK (F2)");
    assert_eq!((d.tab().table.title.as_str(), d.column(0)), ("Batch-wise Stock", vec!["Sample item".to_string(), "Total".into()]), "{}", d.app.msg);
    d.key(Key::Home);
    d.key(Key::Enter);
    assert_eq!((d.column(0), d.column(1)), (vec!["Main supplier".to_string(), "Total".into()], vec!["B1".to_string(), String::new()]), "{}", d.app.msg);
    d.key(Key::Home);
    d.key(Key::Enter);
    assert_eq!(d.sheet().title, "Modify Purchase Voucher", "{}", d.app.msg);

    open(&mut d, "Expiring Batches");
    d.tap("All Items");
    d.tap("Entry-wise Details");
    assert_eq!(d.sheet().title, "Expiring Batches to be shown");
    d.tap("Till Date");
    assert_eq!(d.labels(), ["Expiring Batches till Date", "Show Full Details also", "Item to be shown by", "Report to be shown in", "Show Value of Batches"]);
    d.fill(&["30-9-2026"]);
    d.tap("OK (F2)");
    assert_eq!(d.tab().table.period, "Expired batches till Date : 30-09-2026", "{}", d.app.msg);
    assert_eq!(d.column(10), ["10", "10"]);
}

impl Drive {
    fn serial_company() -> Drive {
        let mut d = Drive::company();
        d.party("sample customer", "sundry d");
        d.party("main supplier", "sundry c");
        d.item();
        let db = d.app.db.as_mut().unwrap();
        db.set_options(&[("serial".into(), true)]).unwrap();
        let mut i = db.items().unwrap().remove(0);
        i.extra.insert("serial".into(), "Y".into());
        db.save_item(&i).unwrap();
        d
    }
    fn serial_line(&mut self, v: VType, party: &str, qty: &str) {
        self.app.stack.clear();
        self.app.dlg = None;
        self.app.run(vec![Cmd::Act(Act::Voucher(v, Op::Add))]);
        self.frame(vec![], Modifiers::NONE);
        self.fill(&["", "", party, "", "sample i", qty]);
        assert_eq!(self.sheet().what, What::Serial, "{}", self.app.msg);
    }
    fn paste_lines(&mut self, t: &str) {
        self.frame(vec![Event::Paste(t.into())], Modifiers::NONE);
        self.frame(vec![], Modifiers::NONE);
    }
    fn bought_three(&mut self) {
        self.serial_line(VType::Purchase, "main s", "3");
        self.fill(&["imei101", "imei102", "imei103"]);
        self.price_and_save();
    }
    fn serials(&self) -> Vec<String> {
        let db = self.app.db.as_ref().unwrap();
        let item = db.items().unwrap()[0].id;
        bookish::serial::available(db, item, 0, chrono::NaiveDate::MAX).unwrap().into_iter().map(|x| x.0).collect()
    }
    fn column_of_box(&self) -> Vec<String> {
        self.sheet().grids[0].rows.iter().map(|r| r.c[0].t.clone()).collect()
    }
    fn display(&mut self, menu: &str, which: &str) {
        self.app.stack.clear();
        self.frame(vec![], Modifiers::NONE);
        if !self.sees("Display") {
            self.tap("Menu");
        }
        if !self.sees("Inventory Summary") {
            self.tap("Display");
        }
        if !self.sees(which) {
            self.idle();
            self.tap(menu);
        }
        self.idle();
        self.tap(which);
        self.frame(vec![], Modifiers::NONE);
    }
}

#[test]
fn the_serial_option_sits_below_batches_and_opens_its_settings() {
    let mut d = Drive::company();
    d.app.run(vec![Cmd::Act(Act::Options)]);
    d.frame(vec![], Modifiers::NONE);
    let labels = d.labels();
    let at = labels.iter().position(|l| l == "Batch-wise Details").unwrap();
    assert_eq!(labels[at + 1], "Serial No.-wise Details");
    d.click_field("Serial No.-wise Details");
    d.fill(&["y"]);
    assert_eq!(d.sheet().title, "Item Serial Number Detail Options", "{}", d.app.msg);
    assert_eq!(d.labels(), ["Maintain Alt. Unit detail", "Warranty", "Description", "Installation details", "Sales Price", "MRP", "Serial No. Image", "Enforce Full Qty Allocation in Serial Number", "Sr.No. Adjustment W/O Sr. No. Stock", "Item - Serial No. Adjustment Mode", "Carry Negative Serial Numbers to Next Financial Year"]);
    let values: Vec<String> = d.sheet().head.iter().map(|f| f.t.clone()).collect();
    assert_eq!(values, ["N", "N", "N", "N", "N", "N", "N", "Y", "Don't Allow", "Discrete", "N"]);
    d.click_field("Warranty");
    assert!(d.app.msg.contains("not built yet"), "{}", d.app.msg);
    d.click_field("Enforce Full Qty Allocation in Serial Number");
    d.fill(&["n"]);
    d.tap("OK (F2)");
    assert_eq!(d.sheet().title, "Features / Options", "{}", d.app.msg);
    d.key(Key::F2);
    d.key(Key::Enter);
    let db = d.app.db.as_ref().unwrap();
    assert!(db.option("serial"), "{}", d.app.msg);
    assert_eq!(db.setting("serial_full"), "N");
}

#[test]
fn a_new_item_is_serial_wise_and_asks_how_numbers_are_made() {
    let mut d = Drive::company();
    d.press(Key::F2, Modifiers::ALT);
    assert!(d.sheet().f("serial").is_none(), "nothing changes while the option is off");
    d.app.stack.clear();
    d.app.db.as_mut().unwrap().set_options(&[("serial".into(), true)]).unwrap();
    d.press(Key::F2, Modifiers::ALT);
    assert_eq!(d.sheet().text("serial"), "Y");
    assert!(d.labels().contains(&"Serial No.-wise Details".to_string()));
    d.fill(&["sample item", "", "", "", "pcs"]);
    d.click_field("HSN/SAC Code");
    d.fill(&["8471"]);
    d.key(Key::F2);
    assert_eq!((d.sheet().title.as_str(), d.sheet().head[0].t.as_str()), ("Item - Serial Numbering Type Details", "Manual Numbering"), "{}", d.app.msg);
    d.fill(&["auto"]);
    assert!(d.app.msg.contains("not built yet"), "{}", d.app.msg);
    d.fill(&["manual"]);
    assert_eq!(d.dialog(), "Save this master ?", "{}", d.app.msg);
    d.key(Key::Enter);
    let i = &d.app.db.as_ref().unwrap().items().unwrap()[0];
    assert!(i.serial(), "{}", d.app.msg);
}

#[test]
fn a_purchase_generates_its_numbers_and_a_sale_ticks_them() {
    let mut d = Drive::serial_company();
    d.serial_line(VType::Purchase, "main s", "3");
    assert_eq!(d.sheet().title, "Input Serial Number - wise Detail");
    for t in ["Sr. No.: 1 ; Item : Sample item", "Main Qty. : 3.00 Pcs.", "Sr.No.", "Item Serial Number", "Enable Barcode Reading", "(To paste data from Excel, above option should be disabled)", "Generate Continuous No.", "OK", "Quit", "[F9 - Del. Row] [F7 - Pick Last S.N.] [Alt+F7 - Gen. Next S.N.]"] {
        assert!(d.sees(t), "{t}: {:?}", d.shown());
    }
    assert_eq!(d.column_of_box().len(), 3);
    d.tap("Generate Continuous No.");
    assert_eq!(d.sheet().title, "Generate Auto Item Serial Numbers", "{}", d.app.msg);
    assert_eq!(d.labels(), ["Item", "Main Qty.", "Starting Serial No.", "No. of Serial Numbers"]);
    assert_eq!(d.sheet().text("count"), "3");
    d.fill(&["imei101"]);
    d.tap("Ok");
    assert_eq!(d.column_of_box(), ["IMEI101", "IMEI102", "IMEI103"], "{}", d.app.msg);
    d.tap("OK");
    assert_eq!(d.sheet().what, What::Price, "{} {}", d.app.msg, d.dialog());
    d.fill(&["", "10"]);
    d.key(Key::ArrowUp);
    assert!(d.info("Item Info").ends_with("Serial No. Details:\nIMEI101;1.00 Pcs.;1.00 Pcs.\nIMEI102;1.00 Pcs.;1.00 Pcs.\nIMEI103;1.00 Pcs.;1.00 Pcs."), "{}", d.info("Item Info"));
    for k in [Key::F2, Key::F2, Key::F2, Key::Y, Key::N] {
        d.key(k);
    }
    assert_eq!(d.serials(), ["IMEI101", "IMEI102", "IMEI103"], "{}", d.app.msg);

    d.serial_line(VType::Sales, "sample c", "2");
    assert_eq!(d.sheet().title, "Adjust Item - Serial Numbers");
    for t in ["Sr. No.: 1 ; Item : Sample item", "Main Qty. : 2.00 Pcs.", "Item Serial Number", "Paste from Excel/Clipboard (multiple lines)", "Date", "IMEI101", "01-04-2026", "Available Sr.No. - 3", "Selected Sr.No. - 0", "Select All", "Clear All", "Ok", "Quit"] {
        assert!(d.sees(t), "{t}: {:?}", d.shown());
    }
    d.tap("IMEI102");
    assert!(d.sees("Selected Sr.No. - 1"), "{:?}", d.shown());
    d.tap("Ok");
    assert_eq!(d.app.dlg.as_ref().map(|x| (x.title.as_str(), x.text.as_str())), Some(("Invalid Data !", "Adjusted Serial No. is less than available quantity.")));
    d.key(Key::Enter);
    d.tap("Select All");
    assert!(d.sees("Selected Sr.No. - 3"));
    d.tap("Ok");
    assert!(d.app.msg.contains("more than") && d.sheet().what == What::Serial, "{}", d.app.msg);
    d.tap("Clear All");
    assert!(d.sees("Selected Sr.No. - 0"));
    d.paste_lines("imei101\r\nIMEI103\r\n");
    assert!(d.sees("Selected Sr.No. - 2"), "{:?}", d.shown());
    d.tap("Ok");
    d.price_and_save();
    assert_eq!(d.serials(), ["IMEI102"]);
}

#[test]
fn a_scanned_or_typed_number_is_ticked_and_quit_returns_to_the_price() {
    let mut d = Drive::serial_company();
    d.bought_three();
    d.serial_line(VType::Sales, "sample c", "1");
    d.fill(&["imei999"]);
    assert!(d.app.msg.contains("IMEI999") && d.app.msg.contains("not in stock"), "{}", d.app.msg);
    d.fill(&["imei103"]);
    assert!(d.sees("Selected Sr.No. - 1"), "{:?}", d.shown());
    d.tap("Quit");
    assert_eq!(d.at(), "0:0:3", "{}", d.app.msg);
    d.app.stack.clear();
    d.serial_line(VType::Sales, "sample c", "1");
    d.fill(&["imei103"]);
    d.tap("Ok");
    assert_eq!(d.sheet().what, What::Price, "{}", d.app.msg);
}

#[test]
fn the_inward_keys_pick_generate_and_delete_numbers() {
    let mut d = Drive::serial_company();
    d.serial_line(VType::Purchase, "main s", "3");
    d.fill(&["a09"]);
    d.press(Key::F7, Modifiers::ALT);
    assert_eq!(d.column_of_box(), ["A09", "A10", ""], "{}", d.app.msg);
    d.key(Key::Enter);
    d.key(Key::F7);
    assert_eq!(d.column_of_box(), ["A09", "A10", "A10"], "{}", d.app.msg);
    d.tap("OK");
    assert!(d.app.msg.contains("twice"), "{}", d.app.msg);
    d.key(Key::F9);
    assert_eq!(d.column_of_box(), ["A09", "A10", ""]);
    d.click_field("Enable Barcode Reading");
    d.fill(&["y"]);
    d.paste_lines("P1\nP2");
    assert!(d.app.msg.contains("Enable Barcode Reading"), "{}", d.app.msg);
    d.click_field("Enable Barcode Reading");
    d.fill(&["n"]);
    d.paste_lines("p1\np2\np3");
    assert_eq!(d.column_of_box(), ["P1", "P2", "P3"], "{}", d.app.msg);
    d.tap("OK");
    assert_eq!(d.sheet().what, What::Price, "{}", d.app.msg);
}

#[test]
fn part_of_a_number_narrows_the_list_and_ticks_nothing() {
    let mut d = Drive::serial_company();
    d.bought_three();
    d.serial_line(VType::Sales, "sample c", "1");
    d.fill(&["ei103"]);
    assert!(d.sees("IMEI103") && !d.sees("IMEI101"), "{:?}", d.shown());
    assert!(d.sees("Selected Sr.No. - 0"), "{:?}", d.shown());
}

#[test]
fn a_saved_serial_bill_opens_with_its_numbers_and_a_pasted_copy_does_not_keep_them() {
    let mut d = Drive::serial_company();
    d.bought_three();
    let db = d.app.db.as_ref().unwrap();
    let id = db.conn.query_row("SELECT id FROM voucher", [], |r| r.get(0)).unwrap();
    let s = forms::from_draft(db, &voucher::load(db, id).unwrap()).unwrap();
    d.app.stack.clear();
    d.app.run(vec![Cmd::Push(Screen::Sheet(Box::new(s)))]);
    d.frame(vec![], Modifiers::NONE);
    d.click_cell(0, 1);
    d.key(Key::Enter);
    assert_eq!((d.sheet().what.clone(), d.column_of_box()), (What::Serial, vec!["IMEI101".to_string(), "IMEI102".into(), "IMEI103".into()]), "{}", d.app.msg);
    d.tap("OK");
    assert_eq!(d.sheet().what, What::Price, "{} {}", d.app.msg, d.dialog());
    d.fill(&["", "10"]);
    d.key(Key::F12);
    d.app.stack.clear();
    d.app.run(vec![Cmd::Act(Act::Voucher(VType::Purchase, Op::Add))]);
    d.frame(vec![], Modifiers::NONE);
    d.press(Key::F12, Modifiers::ALT);
    if d.app.dlg.is_some() {
        d.key(Key::Y);
    }
    let row = &d.sheet().grids[0].rows[0];
    assert!(row.c[0].t == "Sample item" && row.serials.is_empty(), "{:?} {}", row, d.app.msg);
}

#[test]
fn serial_reports_are_reached_by_click_and_drill_down() {
    let mut d = Drive::serial_company();
    d.bought_three();
    d.size = egui::vec2(1400.0, 1100.0);
    d.display("Sr. No.-wise Reports", "Item Serial No. Stock");
    assert_eq!(d.sheet().title, "Report to be shown for", "{}", d.app.msg);
    for t in ["One Item", "Group of Items", "All Items"] {
        assert!(d.sees(t), "{t}");
    }
    d.tap("All Items");
    assert_eq!(d.labels(), ["Item - Sr.No. Stock Status as on", "Show Zero Stock Item Serial No. ?", "Show Value of Item Serial No. ?"]);
    assert_eq!((d.sheet().head[1].t.as_str(), d.sheet().head[2].t.as_str()), ("N", "N"));
    d.tap("OK (F2)");
    assert_eq!((d.tab().table.title.as_str(), d.column(1)), ("Item - Serial No. Stock Status", vec!["IMEI101".to_string(), "IMEI102".into(), "IMEI103".into(), String::new()]), "{}", d.app.msg);
    d.on(1);
    d.key(Key::Enter);
    assert_eq!(d.tab().table.title, "Item Serial No. History", "{}", d.app.msg);
    assert!(d.tab().table.period.starts_with("Sample item ; Serial No. : IMEI102"), "{}", d.tab().table.period);
    assert_eq!(d.column(0), ["Sample item", "****** Totals ******"]);
    d.on(0);
    d.key(Key::Enter);
    assert!(matches!(d.sheet().what, What::Voucher(VType::Purchase)), "{}", d.app.msg);

    d.display("Sr. No.-wise Reports", "Item Serial No. History");
    assert_eq!(d.labels(), ["Generate Report for Single Item", "Search Type", "Item - Serial No.", "Serial No. Status as on", "Show Value of Item Serial No. ?"], "{}", d.app.msg);
    assert_eq!((d.sheet().text("single"), d.sheet().text("search")), ("N", "Exact Match"));
    d.fill(&["y"]);
    assert_eq!(d.labels()[1], "Select Item");
    d.fill(&["sample i", "partial", "10"]);
    d.tap("OK (F2)");
    assert_eq!(d.column(0), ["Sample item", "Sample item", "Sample item", "****** Totals ******"], "{} {}", d.app.msg, d.tab().table.period);

    for name in ["Item Serial No. Ageing", "On Account Serial No. Entries"] {
        d.display("Sr. No.-wise Reports", name);
        assert!(d.app.stack.is_empty() && d.app.msg.contains("not built yet"), "{name}: {}", d.app.msg);
    }
}

#[test]
fn the_app_is_called_bookish() {
    let mut d = Drive::company();
    assert!(d.sees("Bookish") && !d.sees("Easy Accounting"), "{:?}", d.shown());
    assert_eq!(bookish::ui::window().title.as_deref(), Some("Bookish"));
}

#[test]
fn companies_made_under_the_old_name_are_still_found() {
    let home = std::env::temp_dir().join(format!("bookish-home-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let docs = home.join("Documents");
    assert_eq!(bookish::ui::data_dir_in(&home), docs.join("Bookish"));
    std::fs::create_dir_all(docs.join("Easy Accounting")).unwrap();
    assert_eq!(bookish::ui::data_dir_in(&home), docs.join("Easy Accounting"));
    std::fs::create_dir_all(docs.join("Bookish")).unwrap();
    assert_eq!(bookish::ui::data_dir_in(&home), docs.join("Bookish"));
    std::fs::remove_dir_all(&home).unwrap();
}

fn header(d: &mut Drive) -> (egui::Rect, Vec<(String, egui::Rect)>) {
    let top: Vec<(String, egui::Rect)> = d.texts().into_iter().filter(|x| x.1.center().y < 38.0 && !x.0.is_empty()).map(|x| (x.0, x.1)).collect();
    let name = top.iter().find(|x| x.0 == "Bookish").expect("the name is in the header").1;
    (name, top.into_iter().filter(|x| x.0 != "Bookish").collect())
}

#[test]
fn the_name_sits_in_the_middle_of_the_header() {
    let mut d = Drive::company();
    let (name, _) = header(&mut d);
    assert!((name.center().x - 683.0).abs() < 3.0, "{name:?}");
    d.press(Key::F8, Modifiers::ALT);
    let (name, _) = header(&mut d);
    assert!((name.center().x - 683.0).abs() < 3.0, "{name:?}");
}

#[test]
fn the_name_never_covers_a_header_button_in_a_small_window() {
    use bookish::ui::{menu::{self, Act}, Cmd};
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.saved_bill();
    d.size = egui::vec2(1000.0, 660.0);
    let mut bad = vec![];
    let mut check = |d: &mut Drive, at: String| {
        d.frame(vec![], Modifiers::NONE);
        let (name, rest) = header(d);
        for (t, r) in rest {
            if r.expand(8.0).intersects(name) {
                bad.push(format!("{at}: {t}"));
            }
        }
    };
    d.press(Key::F8, Modifiers::ALT);
    d.listed();
    d.key(Key::Enter);
    d.frame(vec![], Modifiers::NONE);
    assert!(d.sees("Cancel - [X]"));
    check(&mut d, "saved bill".into());
    for act in menu::SECTIONS.iter().flat_map(|s| menu::parse(s.1).unwrap()).filter_map(|n| n.act) {
        if matches!(act, Act::Planned | Act::Backup) {
            continue;
        }
        d.app.stack.clear();
        d.app.dlg = None;
        d.app.run(vec![Cmd::Act(act)]);
        d.app.dlg = None;
        check(&mut d, format!("{act:?}"));
        if matches!(act, Act::Report(_)) && matches!(d.app.stack.last(), Some(Screen::Sheet(_))) {
            d.done();
            check(&mut d, format!("{act:?} list"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

use bookish::tds;

impl Drive {
    fn tds_extra(&mut self, name: &str, set: &[(&str, &str)]) {
        let db = self.app.db.as_mut().unwrap();
        let mut a = db.accounts().unwrap().into_iter().find(|a| a.name == name).unwrap();
        for (k, v) in set {
            a.extra.insert((*k).into(), (*v).into());
        }
        db.save_account(&a).unwrap();
    }
    fn tds_category(&self, name: &str) -> tds::Category {
        tds::categories(self.app.db.as_ref().unwrap()).unwrap().into_iter().find(|c| c.name == name).unwrap()
    }
    fn tds_company() -> Drive {
        let mut d = Drive::company();
        d.size = egui::vec2(1366.0, 900.0);
        d.party("acme", "sundry c");
        d.switch_on(&["tds"]);
        tds::create_defaults(d.app.db.as_mut().unwrap()).unwrap();
        d.tds_extra("Acme", &[("tds_booking", "Y"), ("tds_payee", "2")]);
        d.press(Key::F1, Modifiers::ALT);
        d.fill(&["legal fees", "", "", "expenses (ind"]);
        d.key(Key::F2);
        d.tap("OK (F2)");
        d.key(Key::Enter);
        d.app.stack.clear();
        let cat = d.tds_category("Fees For Professional Services").id.to_string();
        d.tds_extra("Legal fees", &[("tds_cat", &cat)]);
        d.press(Key::F1, Modifiers::ALT);
        d.fill(&["city bank", "", "", "bank acc"]);
        d.done();
        d.key(Key::Enter);
        d.app.stack.clear();
        d.app.dlg = None;
        d
    }
    fn tds_journal(&mut self, rupees: &str) {
        self.app.stack.clear();
        self.press(Key::F7, Modifiers::ALT);
        self.fill(&["", "", "d", "legal", rupees, ""]);
        self.fill(&["c", "acme"]);
        self.key(Key::Enter);
    }
    fn tds_posted(&mut self) {
        self.tds_journal("60000");
        self.tap("Yes");
        self.tap("Post");
        assert_eq!(self.sheet().title, "Bill-by-bill Adjustment of Amount", "{}", self.app.msg);
        self.tap("OK (F2)");
        self.done();
        self.fill(&["r1"]);
        assert_eq!(self.dialog(), "Save this voucher ?");
        self.key(Key::Enter);
        assert_eq!(self.query("SELECT count(*) FROM tds_ref"), 1, "{}", self.app.msg);
    }
    fn grid_rows(&self) -> Vec<(String, String, String, String)> {
        let Some(Screen::Sheet(s)) = self.app.stack.first() else { panic!("{}", self.app.msg) };
        s.grids[0].rows.iter().filter(|r| !r.c[1].t.is_empty()).map(|r| (r.c[0].t.clone(), r.c[1].t.clone(), r.c[2].t.clone(), r.c[3].t.clone())).collect()
    }
}

#[test]
fn tds_is_switched_on_in_options_and_makes_its_categories() {
    use bookish::ui::{menu::Act, Cmd};
    let mut d = Drive::company();
    d.size = egui::vec2(1366.0, 900.0);
    d.app.run(vec![Cmd::Act(Act::Options)]);
    d.frame(vec![], Modifiers::NONE);
    assert!(d.sees("Enable TDS Reporting") && !d.sees("Create Default TDS Categories"));
    d.click_field("Enable TDS Reporting");
    d.fill(&["y"]);
    d.tap("Create Default TDS Categories");
    assert_eq!(d.dialog(), "Create Default TDS Categories ?");
    d.tap("Yes");
    assert_eq!(d.dialog(), "Default TDS Categories have been created", "{}", d.app.msg);
    d.tap("OK");
    assert_eq!(tds::categories(d.app.db.as_ref().unwrap()).unwrap().len(), 14);
    d.key(Key::F2);
    d.key(Key::Enter);
    assert!(d.app.db.as_ref().unwrap().option("tds"), "{}", d.app.msg);
}

#[test]
fn a_tds_category_is_added_and_listed_from_the_menu() {
    let mut d = Drive::company();
    d.size = egui::vec2(1366.0, 900.0);
    assert!(!d.sees("TDS Category"));
    d.tap("Administration");
    d.tap("Masters");
    assert!(!d.sees("TDS Category"));
    d.switch_on(&["tds"]);
    d.tap("TDS Category");
    d.tap("Add");
    assert_eq!(d.sheet().title, "Add TDS Category", "{}", d.app.msg);
    for t in ["TDS Category Name", "Section", "Section Code", "Date (w.e.f)", "Payee Category", "Threshold Limit", "TDS (With PAN) %", "TDS (Without PAN) %", "Surcharge %", "Domestic Company", "Others"] {
        assert!(d.sees(t), "{t}: {:?}", d.shown());
    }
    d.fill(&["winnings", "194B", "1058", "1-4-2026"]);
    d.fill(&["10000", "30", "30", "0"]);
    d.done();
    d.key(Key::Enter);
    let c = d.tds_category("Winnings");
    assert_eq!((c.section.as_str(), c.code.as_str(), c.wef.as_str(), c.rates.len(), c.rates[0].with_pan), ("194B", "1058", "2026-04-01", 1, 3000), "{}", d.app.msg);
    assert!(d.app.db.as_ref().unwrap().accounts().unwrap().iter().any(|a| a.id == c.account_id && a.name == "TDS (Winnings)"));
}

#[test]
fn party_and_expense_accounts_ask_their_tds_details() {
    let mut d = Drive::company();
    d.switch_on(&["tds"]);
    tds::create_defaults(d.app.db.as_mut().unwrap()).unwrap();
    d.press(Key::F1, Modifiers::ALT);
    d.fill(&["zed", "", "", "sundry c"]);
    d.key(Key::F2);
    assert_eq!(d.sheet().title, "TDS/TCS Info. for Acc. - Zed", "{}", d.app.msg);
    assert_eq!(d.labels(), ["TDS on Expense Booking", "Income Tax Return Not Filed", "Taxation applicable u/s 115BAC"]);
    assert_eq!(d.sheet().text("tds_booking"), "N");
    d.fill(&["y"]);
    assert!(d.sees("Payee Category"));
    d.fill(&["individual - res", "", ""]);
    assert_eq!(d.dialog(), "Save this master ?", "{}", d.app.msg);
    d.key(Key::Enter);
    d.app.stack.clear();
    d.press(Key::F1, Modifiers::ALT);
    d.fill(&["audit fees", "", "", "expenses (ind"]);
    d.key(Key::F2);
    assert_eq!(d.sheet().title, "TDS Information for Account - Audit fees", "{}", d.app.msg);
    assert_eq!(d.labels(), ["TDS on Expense"]);
    d.fill(&["y"]);
    d.fill(&["fees for tech"]);
    d.key(Key::Enter);
    let db = d.app.db.as_ref().unwrap();
    let extra = |n: &str| db.accounts().unwrap().into_iter().find(|a| a.name == n).unwrap().extra;
    assert_eq!((extra("Zed")["tds_booking"].as_str(), extra("Zed")["tds_payee"].as_str()), ("Y", "2"));
    assert_eq!(extra("Audit fees")["tds_cat"], d.tds_category("Fees For Technical Services").id.to_string());
}

#[test]
fn a_journal_deducts_tds_after_asking() {
    let mut d = Drive::tds_company();
    d.tds_journal("60000");
    assert_eq!(d.dialog(), "Threshold Limit for Acme ( PAN -  ) is Rs. 50,000.00\nExpense amount incurred with Acme including this voucher is Rs. 60,000.00\nThreshold Limit is being crossed ? YES\n\nCalculate TDS for Current Voucher ?", "{}", d.app.msg);
    assert!(d.sees("TDS Calculation !") && d.app.dlg.as_ref().unwrap().sel == 0);
    d.tap("Yes");
    assert_eq!(d.sheet().title, "TDS Calculation", "{}", d.app.msg);
    for t in ["TDS Account Name", "TDS (Professionals Services)", "Include Previous Expense Vouchers Also", "Vch. No", "Exp. Date", "Vchtype", "Expense Amt", "TDS Amt", "Sur Amt", "60,000.00", "12,000.00", "TDS Rate - 20 % (PAN not available)", "Acme A/c to be Credited for Rs. 48,000.00", "TDS Duty A/c to be Credited for Rs. 12,000.00", "Post", "Cancel"] {
        assert!(d.sees(t), "{t}: {:?}", d.shown());
    }
    d.tap("Post");
    assert_eq!(d.grid_rows(), [("D".into(), "Legal fees".into(), "60,000.00".into(), "".into()), ("C".into(), "Acme".into(), "".into(), "48,000.00".into()), ("C".into(), "TDS (Professionals Services)".into(), "".into(), "12,000.00".into())], "{}", d.app.msg);
    d.tap("OK (F2)");
    d.done();
    assert_eq!(d.sheet().title, "TDS Deduction Details", "{}", d.app.msg);
    for t in ["TDS Applicable", "Lower Rate Applicable", "TDS Category", "Fees For Professional Services", "Ref. No.", "TDS Ded. On", "Expense Date", "TDS%", "Sur.%", "Sur. Amt", "Total Tax"] {
        assert!(d.sees(t), "{t}: {:?}", d.shown());
    }
    d.tap("OK (F2)");
    assert_eq!(d.app.msg, "Ref. No. is blank.");
    d.fill(&["r1"]);
    assert_eq!(d.dialog(), "Save this voucher ?", "{}", d.app.msg);
    d.key(Key::Enter);
    let db = d.app.db.as_ref().unwrap();
    assert_eq!(voucher::balance(db, d.account("Acme"), 0).unwrap(), -4_800_000, "{}", d.app.msg);
    assert_eq!(d.query("SELECT count(*) FROM tds_ref WHERE ref='R1' AND tds=1200000"), 1);
}

#[test]
fn a_journal_below_the_threshold_defaults_to_no_and_can_include_earlier_bills() {
    let mut d = Drive::tds_company();
    d.tds_journal("30000");
    assert!(d.dialog().contains("crossed ? NO") && d.app.dlg.as_ref().unwrap().sel == 1, "{}", d.dialog());
    d.tap("No");
    assert_eq!(d.sheet().title, "Bill-by-bill Adjustment of Amount", "{}", d.app.msg);
    d.tap("OK (F2)");
    d.done();
    assert_eq!(d.dialog(), "Save this voucher ?", "{}", d.app.msg);
    d.key(Key::Enter);
    d.tds_journal("30000");
    assert!(d.dialog().contains("Rs. 60,000.00\nThreshold Limit is being crossed ? YES"), "{}", d.dialog());
    d.tap("Yes");
    assert!(d.sees("TDS Duty A/c to be Credited for Rs. 6,000.00"), "{:?}", d.shown());
    d.click_field("Include Previous Expense Vouchers Also");
    d.fill(&["y"]);
    assert!(d.sees("TDS Duty A/c to be Credited for Rs. 12,000.00") && d.sees("Acme A/c to be Credited for Rs. 18,000.00"), "{:?}", d.shown());
    d.tap("Post");
    assert_eq!(d.grid_rows()[1].3, "18,000.00");
}

#[test]
fn a_journal_asks_nothing_while_tds_is_off() {
    let mut d = Drive::tds_company();
    d.options_off(&["tds"]);
    d.tds_journal("60000");
    assert!(d.app.dlg.is_none(), "{}", d.dialog());
    assert_eq!(d.sheet().title, "Bill-by-bill Adjustment of Amount");
}

#[test]
fn a_payment_to_the_tds_account_adjusts_the_references_and_the_report_shows_it() {
    let mut d = Drive::tds_company();
    d.tds_posted();
    d.app.stack.clear();
    d.press(Key::F5, Modifiers::ALT);
    d.fill(&["", "city", "", "tds (professionals", "12000"]);
    d.done();
    assert_eq!(d.sheet().title, "Adjust TDS References", "{} {}", d.app.msg, d.dialog());
    for t in ["TDS Category", "Payment for the Quarter Ended", "Ist", "Tick", "Ref No", "Amt. Credited", "Credit On", "Total Amt", "R1", "12,000.00", "Interest", "Penalty", "Date of Tax Deposited", "Challan No.", "Cheque No.", "Dated", "Bank Where Tax Deposited", "BSR Code", "Nett Amount", "OK (F2)", "Quit"] {
        assert!(d.sees(t), "{t}: {:?}", d.shown());
    }
    d.tap("N");
    d.tap("N");
    d.tap("OK (F2)");
    assert_eq!(d.app.msg, "Please Select Bank in which Tax is to be Deposited");
    d.click_field("Challan No.");
    d.fill(&["ch1"]);
    d.click_field("Bank Where Tax Deposited");
    d.fill(&["city"]);
    d.tap("OK (F2)");
    assert_eq!(d.dialog(), "Save this voucher ?", "{}", d.app.msg);
    d.key(Key::Enter);
    assert_eq!(d.query("SELECT count(*) FROM tds_ref WHERE deposit_id IS NOT NULL"), 1, "{}", d.app.msg);

    d.size = egui::vec2(1900.0, 900.0);
    d.menu_report("TDS Reports", "TDS Deduction Details (Non-Salary)");
    d.tap("All TDS Category");
    d.tap("All References");
    d.tap("All Deductee");
    assert_eq!(d.labels(), ["Starting Date", "Ending Date", "Status as on"], "{}", d.app.msg);
    d.done();
    assert_eq!(d.tab().table.columns.iter().map(|c| c.0).collect::<Vec<_>>(), ["TDS Category", "Section", "Ref.No.", "Deductee Name", "Payment Amt.", "Payment On", "TDS %", "TDS Amount", "Surcharge %", "Surcharge Amt.", "Total Deducted", "Tax Deducted On", "Tax Deposited", "Date of deposit"]);
    assert_eq!(d.column(2), ["R1", ""], "{}", d.app.msg);
    assert_eq!(d.column(12), ["12,000.00", "12,000.00"]);

    d.menu_report("TDS Reports", "TDS Deduction Details (Non-Salary)");
    d.tap("Selected Category");
    d.tap("Pending References");
    d.tap("One Deductee");
    assert_eq!(d.labels(), ["TDS Category", "Deductee", "Starting Date", "Ending Date", "Status as on"], "{}", d.app.msg);
    d.fill(&["fees for professional s", "acme"]);
    d.done();
    assert!(d.tab().table.rows.is_empty(), "{:?}", d.column(2));
}

#[test]
fn tds_boxes_work_by_keyboard_and_a_deposited_journal_is_refused() {
    let mut d = Drive::tds_company();
    d.tds_posted();
    d.app.stack.clear();
    d.press(Key::F5, Modifiers::ALT);
    d.fill(&["", "city", "", "tds (professionals", "12000"]);
    d.done();
    d.fill(&["", ""]);
    d.fill(&["y"]);
    d.fill(&["", "", "", "ch1", "", ""]);
    d.fill(&["city", ""]);
    assert_eq!(d.dialog(), "Save this voucher ?", "{} {}", d.app.msg, d.at());
    d.key(Key::Enter);
    assert_eq!(d.query("SELECT count(*) FROM tds_ref WHERE deposit_id IS NOT NULL"), 1, "{}", d.app.msg);
    d.app.stack.clear();
    let id = d.query("SELECT voucher_id FROM tds_ref");
    let draft = voucher::load(d.app.db.as_ref().unwrap(), id).unwrap();
    let sheet = forms::from_draft(d.app.db.as_ref().unwrap(), &draft).unwrap();
    d.app.run(vec![bookish::ui::Cmd::Push(Screen::Sheet(Box::new(sheet)))]);
    d.key(Key::F2);
    assert_eq!(d.sheet().title, "TDS Deduction Details", "{} {}", d.app.msg, d.dialog());
    d.key(Key::F2);
    d.key(Key::Enter);
    assert!(d.app.msg.starts_with("TDS from this voucher has been deposited"), "{} {}", d.app.msg, d.dialog());
}

#[test]
fn a_pasted_tds_journal_starts_from_the_full_amount_and_asks_again() {
    let mut d = Drive::tds_company();
    d.tds_posted();
    d.app.stack.clear();
    d.press(Key::F7, Modifiers::ALT);
    d.key(Key::PageUp);
    d.key(Key::F12);
    d.app.stack.clear();
    d.press(Key::F7, Modifiers::ALT);
    d.press(Key::F12, Modifiers::ALT);
    assert_eq!(d.grid_rows(), [("D".into(), "Legal fees".into(), "60,000.00".into(), "".into()), ("C".into(), "Acme".into(), "".into(), "60,000.00".into())], "{}", d.app.msg);
    d.key(Key::F2);
    assert!(d.dialog().contains("including this voucher is Rs. 1,20,000.00"), "{} {}", d.dialog(), d.app.msg);
}

impl Drive {
    fn saved(&mut self, step: &str, count: i64) {
        for _ in 0..4 {
            if self.app.dlg.is_none() && self.query("SELECT count(*) FROM voucher") < count {
                self.done();
            }
        }
        if self.dialog().ends_with("Save this voucher ?") {
            self.key(Key::Enter);
        }
        if self.dialog().starts_with("Print ") {
            self.key(Key::N);
        }
        assert_eq!(self.query("SELECT count(*) FROM voucher"), count, "{step}: {} / {}", self.dialog(), self.app.msg);
        self.app.stack.clear();
        self.app.dlg = None;
    }
    fn bal(&self, name: &str) -> i64 {
        voucher::balance(self.app.db.as_ref().unwrap(), self.account(name), 0).unwrap()
    }
}

#[test]
fn a_full_shop_day_leaves_the_books_right() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.party("metro supplies", "sundry c");
    d.item();
    d.press(Key::F1, Modifiers::ALT);
    d.fill(&["shop rent", "", "", "expenses (ind"]);
    d.key(Key::F2);
    d.key(Key::Enter);
    d.app.stack.clear();
    d.press(Key::F1, Modifiers::ALT);
    d.fill(&["city bank", "", "", "bank acc"]);
    d.done();
    d.key(Key::Enter);
    d.app.stack.clear();
    d.app.dlg = None;

    d.press(Key::F9, Modifiers::ALT);
    d.fill(&["", "", "metro", "", "sample i", "20", "100", ""]);
    d.done();
    d.done();
    d.saved("purchase", 1);

    d.sale();
    d.saved("credit sale", 2);

    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "cash", "", "sample i", "1", "", "", ""]);
    d.saved("cash sale", 3);

    d.press(Key::F6, Modifiers::ALT);
    d.fill(&["", "cash", "", "sample c", "300"]);
    assert!(matches!(d.sheet().what, What::Bills(30000)), "receipt: {}", d.app.msg);
    d.key(Key::Enter);
    d.key(Key::Enter);
    d.done();
    d.saved("receipt", 4);

    d.press(Key::F5, Modifiers::ALT);
    d.fill(&["", "", "cash", "", "metro", "200"]);
    d.key(Key::Enter);
    d.key(Key::Enter);
    d.done();
    d.saved("supplier payment", 5);

    d.press(Key::F5, Modifiers::ALT);
    d.fill(&["", "", "cash", "", "shop r", "50", ""]);
    d.saved("rent", 6);

    use bookish::ui::{menu::{Act, Op}, Cmd};
    d.app.run(vec![Cmd::Act(Act::Voucher(VType::Contra, Op::Add))]);
    d.fill(&["", "", "d", "city", "100", ""]);
    d.fill(&["c", "cash"]);
    d.saved("bank deposit", 7);

    d.app.run(vec![Cmd::Act(Act::Voucher(VType::SalesReturn, Op::Add))]);
    d.fill(&["", "", "sample c", "", "sample i", "1", "", "", ""]);
    d.saved("sales return", 8);

    let (cust, supp, cash) = (d.bal("Sample customer"), d.bal("Metro supplies"), d.bal("Cash"));
    assert_eq!(cust, 63720 - 30000 - 17700, "customer owes");
    assert_eq!(d.bal("City bank"), 10000);
    assert_eq!(supp, -(236000 - 20000), "we owe supplier");
    assert!(cash > 0, "cash {cash}");
    assert_eq!(d.bal("Shop rent"), 5000);
    let all: i64 = d.query("SELECT COALESCE(SUM(amount),0) FROM entry");
    assert_eq!(all, 0, "books balance");
    d.open(Report::StockStatus);
    d.done();
    let row = &d.tab().table.rows[0].cells;
    assert!(row.iter().any(|c| c == "26"), "stock after the day: {row:?}");
}

impl Drive {
    fn tds_split(&mut self) {
        self.tds_journal("60000");
        self.tap("Yes");
        self.tap("Post");
        self.tap("OK (F2)");
        assert_eq!(self.grid_rows().len(), 3, "{}", self.app.msg);
    }
    fn retype(&mut self, row: usize, col: usize, t: &str) {
        self.click_cell(row, col);
        let typed = match self.app.stack.last() { Some(Screen::Sheet(s)) => s.edit.clone().map_or(0, |e| e.chars().count()), _ => 0 };
        for _ in 0..typed {
            self.key(Key::Backspace);
        }
        self.text(t);
        self.key(Key::Enter);
    }
}

#[test]
fn a_cancelled_tds_calculation_is_asked_again_at_save() {
    let mut d = Drive::tds_company();
    d.tds_journal("60000");
    d.tap("Yes");
    d.key(Key::Escape);
    if d.dialog().starts_with("Do you want") {
        d.key(Key::Y);
    }
    d.app.dlg = None;
    d.key(Key::F2);
    assert!(d.dialog().contains("Calculate TDS"), "{} / {}", d.dialog(), d.app.msg);
}

#[test]
fn removed_tds_can_be_calculated_again_also_for_another_party() {
    for name in ["acme", "beta"] {
        let mut d = Drive::tds_company();
        let db = d.app.db.as_mut().unwrap();
        let mut beta = db.accounts().unwrap().into_iter().find(|a| a.name == "Acme").unwrap();
        (beta.id, beta.name, beta.print_name) = (0, "Beta".into(), "Beta".into());
        db.save_account(&beta).unwrap();
        d.tds_split();
        d.click_cell(2, 3);
        d.key(Key::F9);
        d.retype(1, 1, name);
        d.app.stack.truncate(1);
        d.retype(1, 3, "60000");
        if d.app.dlg.is_none() {
            d.app.stack.truncate(1);
            d.key(Key::F2);
        }
        assert!(d.dialog().contains("Calculate TDS"), "{name}: {} / {} / {:?}", d.dialog(), d.app.msg, d.grid_rows());
        assert!(d.dialog().to_lowercase().contains(&format!("for {name} ")), "{}", d.dialog());
    }
}

#[test]
fn a_tds_line_moved_to_another_account_cannot_be_saved() {
    let mut d = Drive::tds_company();
    d.tds_split();
    d.retype(2, 1, "city");
    d.app.stack.truncate(1);
    d.app.dlg = None;
    d.key(Key::F2);
    assert!(d.app.msg.contains("TDS line was changed") && d.app.dlg.is_none(), "{} / {}", d.dialog(), d.app.msg);
}

impl Drive {
    fn series_screen(&mut self) {
        for _ in 0..3 {
            if let Some(name) = ["Voucher Series Configuration", "Configuration", "Administration"].into_iter().find(|n| self.sees(n)) {
                self.tap(name);
            }
        }
        assert!(self.sees("Select the Voucher Series to Configure"), "{}", self.app.msg);
    }
    fn configure(&mut self, vtype: &str) {
        self.series_screen();
        for name in [vtype, "Main", "Voucher Configuration"] {
            self.tap(name);
        }
    }
    fn counter_setup(&mut self) {
        self.size = egui::vec2(1366.0, 900.0);
        self.app.today = april(30);
        self.frame(vec![], Modifiers::NONE);
        self.configure("Sales");
        assert_eq!((self.sheet().title.as_str(), self.at().as_str()), ("Voucher Series Configuration", "transport"), "{}", self.app.msg);
        for t in ["Voucher Type - Sales  :  Series - Main", "Enable Advanced POS Data Entry", "POS Default Party"] {
            assert!(self.sees(t), "{t}");
        }
    }
    fn counter_save(&mut self) {
        self.key(Key::F2);
        assert_eq!(self.dialog(), "Save this configuration ?");
        self.key(Key::Enter);
        assert!(self.app.msg.ends_with("saved"), "{}", self.app.msg);
        self.app.stack.clear();
    }
    fn counter_billing(&mut self) {
        self.counter_setup();
        self.fill(&["", "y"]);
        assert_eq!(self.at(), "posparty", "{}", self.app.msg);
        self.text("cash");
        self.key(Key::Enter);
        if self.app.dlg.is_some() {
            self.app.dlg = None;
        }
        self.counter_save();
    }
}

#[test]
fn a_counter_bill_starts_ready_and_each_item_goes_to_the_next_line() {
    let mut d = Drive::company();
    d.item();
    d.counter_billing();
    d.press(Key::F8, Modifiers::ALT);
    assert_eq!((d.at().as_str(), d.sheet().text("party"), d.sheet().text("date")), ("stype", "Cash", "30-04-2026"), "{}", d.app.msg);
    d.fill(&["", "sample i"]);
    assert_eq!((d.at().as_str(), d.sheet().grids[0].rows[0].c[1].t.as_str()), ("0:1:0", "1"), "{}", d.app.msg);
    d.fill(&["sample i"]);
    assert_eq!(d.at(), "0:2:0", "{}", d.app.msg);
    assert!(matches!(d.sheet().what, What::Voucher(VType::Sales)));
    d.click_cell(0, 1);
    d.fill(&["3"]);
    assert_eq!(d.sheet().what, What::Price, "{}", d.app.msg);
    d.fill(&["", ""]);
    assert_eq!(d.sheet().grids[0].rows[0].c[1].t, "3");
    d.done();
    d.done();
    assert!(d.dialog().ends_with("Save this voucher ?"), "{}", d.dialog());
    d.key(Key::Enter);
    assert!(d.app.msg.ends_with("saved"), "{}", d.app.msg);
    assert_eq!(d.query("SELECT sum(qty) FROM voucher_item"), 4000);
}

#[test]
fn counter_billing_can_be_switched_off_again() {
    let mut d = Drive::company();
    d.item();
    d.counter_billing();
    d.counter_setup();
    assert_eq!((d.sheet().text("pos"), d.sheet().text("posparty")), ("Y", "Cash"), "{}", d.app.msg);
    d.fill(&["", "n"]);
    if d.app.dlg.is_none() {
        d.counter_save();
    } else {
        d.key(Key::Enter);
        d.app.stack.clear();
    }
    d.press(Key::F8, Modifiers::ALT);
    assert_eq!((d.at().as_str(), d.sheet().text("party")), ("date", ""), "{}", d.app.msg);
}

#[test]
fn the_party_of_a_counter_bill_can_still_be_changed_by_mouse() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.counter_billing();
    d.press(Key::F8, Modifiers::ALT);
    d.click_field("Party");
    assert_eq!(d.at(), "party", "{}", d.app.msg);
    d.fill(&["sample c"]);
    assert_eq!(d.sheet().text("party"), "Sample customer", "{}", d.app.msg);
}

#[test]
fn a_cancelled_bill_is_printed_by_click_and_by_alt_p() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    let id = d.saved_bill();
    d.cancel_bill("wrong order");
    d.cancelled_list();
    d.key(Key::Enter);
    d.frame(vec![], Modifiers::NONE);
    let printed = |d: &Drive| -> String {
        let folder = std::fs::read_dir(d.dir.join("Print")).ok();
        folder.into_iter().flatten().map(|f| f.unwrap().path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(&format!("Voucher {id}_"))).map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            std::fs::remove_file(p).unwrap();
            text
        }).collect()
    };
    printed(&d);
    d.tap("Print - Alt+P");
    assert!(printed(&d).contains("CANCELLED"), "{}", d.app.msg);
    d.press(Key::P, Modifiers::ALT);
    assert!(printed(&d).contains("Wrong order"), "{}", d.app.msg);
}

impl Drive {
    fn transport_asked(&mut self, answer: &str) {
        self.counter_setup();
        assert!(self.sees("Input Transport Details"));
        self.fill(&[answer]);
        self.counter_save();
    }
    fn say_yes_to_saving(&mut self) {
        self.done();
        self.done();
        assert!(self.dialog().ends_with("Save this voucher ?"), "{}", self.dialog());
        self.key(Key::Y);
    }
    fn window(&self) -> (&str, String) {
        (self.sheet().title.as_str(), self.at())
    }
    fn kept_bill(&self) -> Option<voucher::Draft> {
        voucher::load(self.app.db.as_ref().unwrap(), 1).ok()
    }
    fn printed(&self) -> String {
        bookish::print::voucher(self.app.db.as_ref().unwrap(), 1).unwrap()
    }
    fn shop_with_transport() -> Drive {
        let mut d = Drive::company();
        d.party("sample customer", "sundry d");
        d.item();
        d.transport_asked("y");
        d
    }
}

#[test]
fn a_sales_bill_asks_for_transport_details_after_yes_and_prints_them() {
    let mut d = Drive::shop_with_transport();
    d.sale();
    d.say_yes_to_saving();
    assert_eq!(d.window(), ("Transport Details", "transporter".into()), "{}", d.dialog());
    assert_eq!(d.sheet().text("grdate"), "01-04-2026");
    for t in ["Transport", "Add New", "GR/RR No.", "GR/RR Date", "Vehicle No.", "Station", "PIN Code", "OK (F2)"] {
        assert!(d.sees(t), "{t}");
    }
    assert!(d.kept_bill().is_none(), "the bill must wait for the transport details");
    d.tap("Add New");
    assert_eq!(d.sheet().title, "Transporter Details - Add");
    d.fill(&["quick carriers", "09abcde1234f1z5"]);
    assert_eq!((d.window(), d.sheet().text("transporter")), (("Transport Details", "grno".into()), "Quick carriers"), "{}", d.app.msg);
    d.fill(&["gr-17", "", "up14ab1234", "agra", "282001"]);
    assert_eq!(d.dialog(), "Print Sales voucher ?");
    let t = d.kept_bill().unwrap().transport.unwrap();
    assert_eq!((t.grno.as_str(), t.grdate, t.vehicle.as_str(), t.station.as_str(), t.pin.as_str()), ("GR-17", Some(april(1)), "UP14AB1234", "Agra", "282001"));
    let page = d.printed();
    for t in ["Transport: <b>Quick carriers</b>", "09ABCDE1234F1Z5", "GR/RR No.: GR-17", "Vehicle No.: UP14AB1234", "Station: Agra - 282001"] {
        assert!(page.contains(t), "{t}");
    }
}

#[test]
fn escape_on_transport_details_returns_to_the_bill_and_blank_details_save_by_click() {
    let mut d = Drive::shop_with_transport();
    d.sale();
    d.say_yes_to_saving();
    d.key(Key::Escape);
    assert!(matches!(d.sheet().what, What::Voucher(_)), "{}", d.sheet().title);
    assert!(d.kept_bill().is_none());
    d.done();
    assert!(d.dialog().ends_with("Save this voucher ?"), "{}", d.dialog());
    d.key(Key::Y);
    assert_eq!(d.sheet().title, "Transport Details");
    d.tap("OK (F2)");
    assert_eq!(d.dialog(), "Print Sales voucher ?", "{}", d.app.msg);
    assert!(d.kept_bill().unwrap().transport.is_none());
    assert!(!d.printed().contains("GR/RR"));
}

#[test]
fn a_changed_bill_shows_its_transport_details_again() {
    let mut d = Drive::shop_with_transport();
    d.sale();
    d.say_yes_to_saving();
    d.press(Key::F3, Modifiers::NONE);
    assert_eq!(d.sheet().title, "Transporter Details - Add", "{}", d.app.msg);
    d.fill(&["quick carriers", ""]);
    d.fill(&["gr-17"]);
    d.key(Key::F2);
    d.key(Key::N);
    d.app.stack.clear();
    d.listed();
    d.key(Key::Enter);
    d.say_yes_to_saving();
    assert_eq!((d.sheet().title.as_str(), d.sheet().text("transporter"), d.sheet().text("grno")), ("Transport Details", "Quick carriers", "GR-17"), "{}", d.dialog());
    d.key(Key::F2);
    assert_eq!(d.kept_bill().unwrap().transport.unwrap().grno, "GR-17");
}

#[test]
fn transport_details_can_be_switched_off_again() {
    let mut d = Drive::shop_with_transport();
    d.transport_asked("n");
    d.sale();
    d.say_yes_to_saving();
    assert_eq!(d.dialog(), "Print Sales voucher ?", "{}", d.app.msg);
}

impl Drive {
    fn users_menu(&mut self, entry: &str) {
        self.size = egui::vec2(1366.0, 900.0);
        self.app.stack.clear();
        self.app.dlg = None;
        self.frame(vec![], Modifiers::NONE);
        if !self.sees("Users") {
            self.tap("Administration");
        }
        let top = self.spot("Users").y;
        if !self.shown().iter().any(|x| x.0 == entry && x.1.y > top) {
            self.tap("Users");
        }
        self.tap(entry);
    }
    fn authentication_on(&mut self) {
        self.users_menu("Modify");
        assert_eq!(self.sheet().title, "User Authentication", "{}", self.app.msg);
        self.fill(&["y", "owner", "owner-pass", "owner-pass"]);
        assert!(self.dialog().ends_with("Save this configuration ?"), "{}", self.dialog());
        self.key(Key::Y);
        assert!(self.app.msg.ends_with("saved"), "{}", self.app.msg);
    }
    fn reopen(&mut self) {
        let path = self.app.db.as_ref().unwrap().path.clone();
        self.app.stack.clear();
        self.app.db = None;
        self.app.msg.clear();
        self.app.run(vec![Cmd::OpenCompany(path)]);
        self.frame(vec![], Modifiers::NONE);
    }
    fn log_in(&mut self, name: &str, password: &str) {
        assert_eq!(self.sheet().title, "Login", "{}", self.app.msg);
        self.fill(&[name, password]);
    }
}

#[test]
fn users_cannot_be_added_while_authentication_is_off() {
    let mut d = Drive::company();
    d.users_menu("Add");
    assert_eq!(d.dialog(), "You are not allowed to Add User as 'User Authentication' has been disabled.");
}

#[test]
fn a_company_with_users_opens_only_after_the_right_password() {
    let mut d = Drive::company();
    d.authentication_on();
    d.reopen();
    assert!(d.app.db.is_none(), "the company must stay shut until the login succeeds");
    for t in ["User Name", "Password"] {
        assert!(d.sees(t), "{t}");
    }
    d.log_in("owner", "wrong-pass");
    assert_eq!(d.app.msg, "Wrong User Name or Password");
    assert!(d.app.db.is_none());
    d.fill(&["owner-pass"]);
    assert!(d.app.db.is_some(), "{}", d.app.msg);
    assert!(d.app.stack.is_empty());
}

#[test]
fn a_password_is_shown_as_stars() {
    let mut d = Drive::company();
    d.authentication_on();
    d.reopen();
    d.fill(&["owner"]);
    d.text("owner-pass");
    let shown: Vec<String> = d.shown().into_iter().map(|x| x.0).collect();
    assert!(!shown.iter().any(|t| t.contains("owner-pass")), "{shown:?}");
    assert!(shown.iter().any(|t| !t.is_empty() && t.chars().all(|c| c == '•' || c == '*')), "{shown:?}");
}

#[test]
fn escape_at_the_login_leaves_the_company_shut() {
    let mut d = Drive::company();
    d.authentication_on();
    d.reopen();
    d.key(Key::Escape);
    assert!(d.app.db.is_none());
    assert!(d.app.stack.is_empty(), "{}", d.dialog());
}

#[test]
fn a_user_can_do_only_what_the_rights_allow() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.authentication_on();
    d.users_menu("Add");
    assert_eq!(d.sheet().title, "Add User", "{}", d.app.msg);
    for t in ["User Name", "Password", "Re-check Password", "Add Vouchers", "Modify Vouchers", "Delete / Cancel Vouchers", "Add / Modify Masters", "Delete Masters", "View Reports", "Modify Company", "Change Configuration", "Backup / Restore Data"] {
        assert!(d.sees(t), "{t}");
    }
    d.fill(&["clerk", "clerk-pass", "other-pass"]);
    d.key(Key::F2);
    assert_eq!(d.app.msg, "Password and Re-check Password do not match");
    d.click_field("Re-check Password");
    d.fill(&["clerk-pass"]);
    d.key(Key::F2);
    d.key(Key::Y);
    assert!(d.app.msg.ends_with("saved"), "{}", d.app.msg);
    d.users_menu("List");
    assert_eq!(d.dialog(), "Owner (Super User)\nClerk");
    d.tap("OK");
    d.reopen();
    d.log_in("clerk", "clerk-pass");
    d.app.stack.clear();
    d.sale();
    d.done();
    d.done();
    d.key(Key::Y);
    assert!(d.app.msg.contains("saved"), "{}", d.app.msg);
    d.key(Key::N);
    d.app.stack.clear();
    for a in [Act::Master(Master::Account, Op::Add), Act::Voucher(VType::Sales, Op::Modify), Act::Report(Report::BalanceSheet), Act::Company, Act::Options, Act::Backup, Act::UserAdd] {
        d.app.msg.clear();
        d.app.run(vec![Cmd::Act(a)]);
        assert!(d.app.stack.is_empty() && d.app.msg.starts_with("You do not have the right"), "{a:?}: {}", d.app.msg);
    }
}

#[test]
fn authentication_can_be_switched_off_again_by_the_superuser() {
    let mut d = Drive::company();
    d.authentication_on();
    d.users_menu("Modify");
    assert_eq!(d.sheet().title, "Modify User", "{}", d.app.msg);
    d.fill(&["owner"]);
    assert_eq!(d.sheet().title, "User Authentication", "{}", d.app.msg);
    d.fill(&["n"]);
    d.key(Key::F2);
    assert!(d.dialog().contains("remove every user"), "{}", d.dialog());
    d.key(Key::Y);
    d.reopen();
    assert!(d.app.db.is_some(), "{}", d.app.msg);
}

#[test]
fn a_user_without_those_rights_cannot_change_or_delete_a_saved_voucher() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.sale_for_keys();
    let db = d.app.db.as_mut().unwrap();
    db.save_user(0, "owner", Some("owner-pass"), true, "").unwrap();
    db.save_user(0, "clerk", Some("clerk-pass"), false, "add,reports").unwrap();
    d.reopen();
    d.log_in("clerk", "clerk-pass");
    let kept = |d: &Drive| d.app.db.as_ref().unwrap().conn.query_row("SELECT COUNT(*), MAX(narration) FROM voucher", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<String>>(1)?))).unwrap();
    let before = kept(&d);
    d.open_report_box(Report::DayBook);
    d.key(Key::F2);
    d.key(Key::F8);
    d.key(Key::Y);
    assert_eq!(d.app.msg, "You do not have the right to do this");
    assert_eq!(kept(&d), before);
    d.app.msg.clear();
    d.key(Key::Enter);
    d.done();
    d.done();
    d.key(Key::Y);
    assert_eq!(d.app.msg, "You do not have the right to do this");
    assert_eq!(kept(&d), before);
}

#[test]
fn one_user_can_be_deleted_and_can_no_longer_log_in() {
    let mut d = Drive::company();
    let db = d.app.db.as_mut().unwrap();
    db.save_user(0, "owner", Some("owner-pass"), true, "").unwrap();
    db.save_user(0, "clerk", Some("clerk-pass"), false, "add").unwrap();
    d.reopen();
    d.log_in("owner", "owner-pass");
    d.users_menu("Modify");
    d.fill(&["clerk"]);
    assert!(d.texts().iter().any(|x| x.0 == "F8 - Delete"));
    d.tap("F8 - Delete");
    assert_eq!(d.dialog(), "Delete the user clerk ?");
    d.key(Key::Y);
    assert_eq!(d.app.msg, "User clerk deleted");
    assert!(d.app.stack.is_empty());
    d.reopen();
    d.log_in("clerk", "clerk-pass");
    assert_eq!(d.app.msg, "Wrong User Name or Password");
    assert!(d.app.db.is_none());
}

impl Drive {
    fn pdc_company() -> Drive {
        let mut d = Drive::company();
        d.party("sample customer", "sundry d");
        d.party("main bank", "bank acc");
        d.app.db.as_mut().unwrap().set_options(&[("pdc".into(), true)]).unwrap();
        d
    }
    fn receipt(&mut self, kind: &str, on: &str, mode: &str) {
        self.app.stack.clear();
        self.app.dlg = None;
        self.app.run(vec![Cmd::Act(Act::Voucher(VType::Receipt, Op::Add))]);
        self.frame(vec![], Modifiers::NONE);
        self.fill(&["", kind]);
        if kind == "PDC" {
            self.fill(&[on]);
        }
        self.fill(&[mode, "", "sample", "1000"]);
        self.finish();
    }
    fn finish(&mut self) {
        for _ in 0..6 {
            if self.app.dlg.is_some() {
                break;
            }
            self.key(Key::F2);
        }
        self.key(Key::Y);
    }
    fn owed(&self, name: &str) -> i64 {
        let id = self.account(name);
        self.app.db.as_ref().unwrap().conn.query_row("SELECT coalesce(sum(amount),0) FROM entry WHERE account_id=?", [id], |r| r.get(0)).unwrap()
    }
    fn dates(&self) -> Vec<String> {
        let db = self.app.db.as_ref().unwrap();
        let mut s = db.conn.prepare("SELECT date FROM voucher ORDER BY id").unwrap();
        let all = s.query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
        all
    }
    fn regularize_menu(&mut self) {
        self.size = egui::vec2(1366.0, 900.0);
        self.app.stack.clear();
        self.app.dlg = None;
        self.app.msg.clear();
        self.frame(vec![], Modifiers::NONE);
        if !self.sees("Administration") {
            self.tap("Menu");
        }
        if !self.sees("Miscellaneous Data Entry") {
            self.tap("Administration");
        }
        if !self.sees("Regularize PDC") {
            self.tap("Miscellaneous Data Entry");
        }
        self.tap("Regularize PDC");
    }
}

#[test]
fn post_dated_fields_appear_only_when_the_feature_is_on() {
    let mut d = Drive::company();
    d.app.run(vec![Cmd::Act(Act::Voucher(VType::Receipt, Op::Add))]);
    d.frame(vec![], Modifiers::NONE);
    assert!(!d.sees("PDC Date"));
    d.app.stack.clear();
    d.app.run(vec![Cmd::Act(Act::Options)]);
    d.frame(vec![], Modifiers::NONE);
    assert!(d.sees("Post Dated Cheques (Payment/Receipt)"));
    d.click_field("Post Dated Cheques (Payment/Receipt)");
    d.text("y");
    d.key(Key::F2);
    d.key(Key::Y);
    d.app.stack.clear();
    d.app.run(vec![Cmd::Act(Act::Voucher(VType::Receipt, Op::Add))]);
    d.frame(vec![], Modifiers::NONE);
    let seen = d.shown();
    assert!(d.sees("Type") && d.sees("PDC Date"), "{} | {} | {seen:?}", d.app.msg, d.app.db.as_ref().unwrap().option("pdc"));
}

#[test]
fn a_post_dated_receipt_needs_a_bank() {
    let mut d = Drive::pdc_company();
    d.receipt("PDC", "15-05-2026", "cas");
    assert_eq!(d.app.msg, "Bank Account is missing in this PDC voucher.");
    assert!(d.dates().is_empty());
}

#[test]
fn a_post_dated_receipt_stays_out_of_the_accounts_until_regularized() {
    let mut d = Drive::pdc_company();
    d.receipt("PDC", "15-05-2026", "main bank");
    assert_eq!(d.dates(), vec!["2026-04-01"], "{}", d.app.msg);
    assert_eq!((d.owed("Sample customer"), d.owed("Main bank")), (0, 0));
    d.regularize_menu();
    assert_eq!(d.sheet().title, "PDC Details", "{}", d.app.msg);
    assert!(d.sees("PDC Start Date") && d.sees("PDC End Date"));
    d.key(Key::F2);
    for t in ["Bank Name", "PDC Date", "Type", "Vch No.", "Account", "PDC Issued", "PDC Receipt", "Retain Voucher Date", "Main bank", "15-05-2026", "Sample customer"] {
        assert!(d.sees(t), "{t}");
    }
    let left = d.texts().into_iter().find(|t| t.0 == "Bank Name").unwrap().1.left();
    assert!((d.texts().into_iter().find(|t| t.0 == "Main bank").unwrap().1.left() - left).abs() < 6.0, "names line up on the left");
    d.text("y");
    d.tap("Regularize (F2)");
    assert_eq!(d.app.msg, "Vouchers regularized successfully");
    assert_eq!(d.dates(), vec!["2026-05-15"]);
    assert_eq!((d.owed("Sample customer"), d.owed("Main bank")), (-100000, 100000));
}

#[test]
fn regularizing_can_retain_the_voucher_date() {
    let mut d = Drive::pdc_company();
    d.receipt("PDC", "15-05-2026", "main bank");
    d.regularize_menu();
    d.key(Key::F2);
    d.click_field("Retain Voucher Date");
    d.text("y");
    d.key(Key::Enter);
    d.text("y");
    d.key(Key::F2);
    assert_eq!(d.dates(), vec!["2026-04-01"], "{}", d.app.msg);
    assert_eq!(d.owed("Main bank"), 100000);
}

#[test]
fn a_waiting_cheque_can_be_found_and_deleted_from_the_modify_list() {
    let mut d = Drive::pdc_company();
    d.receipt("PDC", "15-05-2026", "main bank");
    d.app.stack.clear();
    d.app.run(vec![Cmd::Act(Act::Voucher(VType::Receipt, Op::Modify))]);
    d.frame(vec![], Modifiers::NONE);
    assert!(d.shown().iter().any(|x| x.0.starts_with("PDC 15-05-2026")), "{:?}", d.shown());
    d.key(Key::Enter);
    let seen = d.shown();
    assert!(matches!(d.app.stack.last(), Some(Screen::Sheet(_))), "{} | {seen:?}", d.app.msg);
    assert_eq!((d.sheet().text("pdctype"), d.sheet().text("pdcdate")), ("PDC", "15-05-2026"));
    d.key(Key::F8);
    d.key(Key::Y);
    assert!(d.dates().is_empty(), "{}", d.app.msg);
}

impl Drive {
    fn post(&mut self, vtype: VType, on: u32, debit: &str, credit: &str, amount: i64) {
        let side = |name: &str, amount| voucher::Entry { account_id: self.account(name), amount, note: String::new() };
        let entries = vec![side(debit, amount), side(credit, -amount)];
        let d = voucher::Draft { entries, ..voucher::Draft::new(vtype, april(on)) };
        voucher::save(self.app.db.as_mut().unwrap(), &d).unwrap();
    }
    fn fifo_company() -> Drive {
        let mut d = Drive::company();
        d.party("sample customer", "sundry d");
        d.party("sample opening", "sundry d");
        d.party("sample advisor", "sundry c");
        d.party("main bank", "bank acc");
        d.party("work done", "income (d");
        let id = d.account("Sample opening");
        d.app.db.as_ref().unwrap().conn.execute("UPDATE account SET opening=100000 WHERE id=?", [id]).unwrap();
        d.post(VType::Journal, 1, "Sample customer", "Work done", 63720);
        d.post(VType::Journal, 1, "Sample customer", "Work done", 12038);
        d.post(VType::Receipt, 1, "Main bank", "Sample customer", 31000);
        d.post(VType::Journal, 1, "Work done", "Sample advisor", 3000000);
        d
    }
    fn fifo_menu(&mut self, entry: &str) {
        self.size = egui::vec2(1366.0, 900.0);
        self.app.stack.clear();
        self.app.dlg = None;
        self.app.msg.clear();
        self.frame(vec![], Modifiers::NONE);
        if !self.sees("Display") {
            self.tap("Menu");
        }
        if !self.sees("Outstanding Analysis") {
            self.tap("Display");
        }
        if !self.scrolled_to(entry) {
            self.tap("Outstanding Analysis");
        }
        self.tap(entry);
    }
    fn fifo_all(&mut self, entry: &str, shown: &str) {
        self.fifo_menu(entry);
        self.fill(&["all", shown]);
        self.key(Key::F2);
    }
    fn lines(&self) -> Vec<String> {
        self.tab().table.rows.iter().map(|r| r.cells.join("|")).collect()
    }
}

#[test]
fn fifo_bills_ask_the_same_questions_in_the_same_order() {
    let mut d = Drive::fifo_company();
    d.fifo_menu("Bills Receivable (FIFO Basis)");
    assert!(d.sees("Generate Report for") && d.sees("All Parties") && d.sees("One Party"));
    d.fill(&["all"]);
    assert!(d.sees("Report to be shown") && d.sees("Bill-Wise") && d.sees("Summary Only"));
    d.fill(&["bill"]);
    assert!(d.sees("Bills Receivables (FIFO Basis)") && d.sees("Party Status as on") && d.sees("Account to be shown by"));
    assert_eq!((d.sheet().text("to"), d.sheet().text("show")), ("01-04-2026", "Name"));
    d.key(Key::Escape);
    assert!(d.sees("Report to be shown"), "Esc goes back one question");
    d.key(Key::Escape);
    assert!(d.sees("Generate Report for"));
}

#[test]
fn fifo_receivable_sets_receipts_against_the_oldest_bills() {
    let mut d = Drive::fifo_company();
    d.post(VType::Journal, 15, "Work done", "Main bank", 100);
    d.fifo_all("Bills Receivable (FIFO Basis)", "bill");
    assert_eq!(d.tab().table.title, "Bills Receivables (FIFO Basis)");
    assert_eq!(d.tab().table.period, "Status as On : 15-04-2026");
    assert_eq!(d.tab().table.columns.iter().map(|c| c.0).collect::<Vec<_>>(), ["Account", "Date", "Type", "Bill No.", "Bill Amt.", "Pending Amt", "Days"]);
    assert_eq!(d.lines(), [
        "Sample customer|01-04-2026|Jrnl||637.20|327.20|14",
        "|01-04-2026|Jrnl||120.38|120.38|14",
        "|||Total|757.58|447.58|",
        "||||||",
        "Sample opening|01-04-2026|OpBl|||1,000.00|14",
        "|||Total||1,000.00|",
        "||||757.58|1,447.58|",
    ]);
}

#[test]
fn an_overpaid_customer_moves_to_fifo_payable() {
    let mut d = Drive::fifo_company();
    d.post(VType::Receipt, 15, "Main bank", "Sample opening", 120000);
    d.fifo_all("Bills Receivable (FIFO Basis)", "bill");
    assert!(!d.lines().iter().any(|l| l.starts_with("Sample opening")), "{:?}", d.lines());
    d.fifo_all("Bills Payable (FIFO Basis)", "bill");
    assert_eq!(d.tab().table.title, "Bills Payables (FIFO Basis)");
    assert!(d.lines().contains(&"Sample opening|15-04-2026|Rcpt||1,200.00|200.00|".to_string()), "{:?}", d.lines());
    assert!(d.lines().contains(&"Sample advisor|01-04-2026|Jrnl||30,000.00|30,000.00|14".to_string()), "{:?}", d.lines());
}

#[test]
fn fifo_summary_and_one_party_views() {
    let mut d = Drive::fifo_company();
    d.fifo_all("Bills Receivable (FIFO Basis)", "summary");
    assert_eq!(d.tab().table.columns.iter().map(|c| c.0).collect::<Vec<_>>(), ["Account", "Pending Amt"]);
    assert_eq!(d.lines(), ["Sample customer|447.58", "Sample opening|1,000.00", "|1,447.58"]);
    d.fifo_menu("Bills Receivable (FIFO Basis)");
    d.fill(&["one"]);
    assert!(d.sees("Select Party") && d.sees("Party Status as on"));
    d.fill(&["sample cus"]);
    d.key(Key::F2);
    assert_eq!(d.tab().table.columns.iter().map(|c| c.0).collect::<Vec<_>>(), ["Date", "Type", "Bill No.", "Bill Amt.", "Pending Amt", "Days"]);
    assert_eq!(d.tab().table.period, "Account : Sample customer   Status as On : 01-04-2026");
    assert_eq!(d.lines(), ["01-04-2026|Jrnl||637.20|327.20|", "01-04-2026|Jrnl||120.38|120.38|", "|||757.58|447.58|"]);
}

impl Drive {
    fn age_all(&mut self, entry: &str, on: &str) {
        self.fifo_menu(entry);
        self.fill(&["party w", "all"]);
        self.fill(&[on]);
        self.key(Key::F2);
    }
}

const AGES: [&str; 6] = ["( 0 - 30 ) Days", "( 31 - 60 ) Days", "( 61 - 90 ) Days", "( 91 - 120 ) Days", "( 121 - 150 ) Days", "(>= 151) Days"];

#[test]
fn fifo_ageing_asks_the_same_questions() {
    let mut d = Drive::fifo_company();
    d.fifo_menu("Ageing Receivables (FIFO Basis)");
    assert!(d.sees("Report to be shown") && d.sees("Party Wise") && d.sees("Party Group Wise"));
    d.fill(&["party w"]);
    assert!(d.sees("Generate Report for") && d.sees("All Parties") && d.sees("One Party"));
    d.fill(&["all"]);
    assert!(d.sees("Ageing Receivables (FIFO Basis)") && d.sees("Party Status as on") && d.sees("Account to be shown by"));
    d.key(Key::Escape);
    assert!(d.sees("Generate Report for"));
    d.key(Key::Escape);
    assert!(d.sees("Report to be shown"));
    d.fill(&["party g"]);
    assert!(d.sees("Party Group Status as on") && !d.sees("Account to be shown by"));
}

#[test]
fn fifo_ageing_moves_to_the_next_column_on_the_thirty_first_day() {
    let mut d = Drive::fifo_company();
    d.age_all("Ageing Receivables (FIFO Basis)", "01-05-2026");
    let t = &d.tab().table;
    assert_eq!(t.title, "Ageing Receivables (FIFO Basis)");
    assert_eq!(t.period, "All Accounts      Account Status as on : 01-05-2026");
    assert_eq!(t.columns.iter().map(|c| c.0).collect::<Vec<_>>(), [&["Party Details", "Closing Amt"][..], &AGES[..]].concat());
    assert_eq!(d.lines(), ["Sample customer|447.58|447.58|||||", "Sample opening|1,000.00|1,000.00|||||", "|1,447.58|1,447.58|0.00|0.00|0.00|0.00|0.00"]);
    d.age_all("Ageing Receivables (FIFO Basis)", "02-05-2026");
    assert_eq!(d.lines()[0], "Sample customer|447.58||447.58||||");
    d.age_all("Ageing Receivables (FIFO Basis)", "31-03-2027");
    assert_eq!(d.lines()[0], "Sample customer|447.58||||||447.58");
    d.age_all("Ageing Payables (FIFO Basis)", "01-04-2026");
    assert_eq!(d.lines()[0], "Sample advisor|30,000.00|30,000.00|||||");
}

#[test]
fn fifo_ageing_for_one_party_and_by_group() {
    let mut d = Drive::fifo_company();
    d.fifo_menu("Ageing Receivables (FIFO Basis)");
    d.fill(&["party w", "one", "sample cus"]);
    d.key(Key::F2);
    assert_eq!(d.tab().table.columns[0].0, "Closing Amt");
    assert_eq!(d.tab().table.period, "Account : Sample customer      Account Status as on : 01-04-2026");
    assert_eq!(d.lines()[0], "447.58|447.58|||||");
    d.fifo_menu("Ageing Receivables (FIFO Basis)");
    d.fill(&["party g"]);
    d.key(Key::F2);
    assert_eq!(d.tab().table.columns[0].0, "Group");
    assert_eq!(d.tab().table.period, "All Account Groups      Account Status as on : 01-04-2026");
    assert_eq!(d.lines(), ["Sundry Debtors|1,447.58|1,447.58|||||", "|1,447.58|1,447.58|0.00|0.00|0.00|0.00|0.00"]);
}

#[test]
fn enter_on_an_ageing_row_opens_that_partys_fifo_bills() {
    let mut d = Drive::fifo_company();
    d.age_all("Ageing Receivables (FIFO Basis)", "02-05-2026");
    d.key(Key::Enter);
    assert_eq!(d.tab().table.title, "Bills Receivables (FIFO Basis)");
    assert_eq!(d.tab().table.period, "Account : Sample customer   Status as On : 02-05-2026");
    d.key(Key::Escape);
    assert_eq!(d.tab().table.title, "Ageing Receivables (FIFO Basis)");
}

impl Drive {
    fn middle_of_content(&self) -> egui::Pos2 {
        egui::pos2(self.size.x / 2.0, self.size.y / 2.0)
    }
    fn wait(&mut self, seconds: u32) {
        for _ in 0..seconds * 60 {
            self.frame(vec![], Modifiers::NONE);
        }
    }
    fn fills(&mut self) -> Vec<egui::Color32> {
        fn walk(s: &egui::Shape, out: &mut Vec<egui::Color32>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                egui::Shape::Rect(r) => out.push(r.fill),
                _ => {}
            }
        }
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)), focused: true, ..Default::default() };
        let app = &mut self.app;
        let mut out = vec![];
        for s in self.ctx.run(input, |c| app.ui(c)).shapes {
            walk(&s.shape, &mut out);
        }
        out
    }
}

#[test]
fn the_menu_is_a_bar_across_the_top() {
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    assert!(!d.app.menu_shown(), "the keyboard is on the entry screen");
    let at: Vec<egui::Pos2> = ["Administration", "Transactions", "Display", "Printing", "Help", "Favourites", "Exit"].iter().map(|n| d.spot(n)).collect();
    assert!(at.iter().all(|p| (p.y - at[0].y).abs() < 2.0 && p.y < 100.0), "{at:?}");
    assert!(at.windows(2).all(|w| w[0].x < w[1].x), "{at:?}");
    assert!(d.spot("Add Account").y > at[0].y);
}

impl Drive {
    fn point(&mut self, p: egui::Pos2) {
        self.frame(vec![Event::PointerMoved(p)], Modifiers::NONE);
        self.frame(vec![], Modifiers::NONE);
    }
}

#[test]
fn resting_the_pointer_on_a_heading_opens_its_list_and_leaving_closes_it() {
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    d.wait(1);
    d.point(egui::pos2(1200.0, 600.0));
    let display = d.spot("Display");
    d.point(display);
    assert!(d.app.menu_shown() && d.sees("Account Books"));
    let trans = d.spot("Transactions");
    d.point(trans);
    assert!(d.sees("Payment") && !d.sees("Account Books"));
    let list = d.spot("Payment");
    d.point(list);
    assert!(d.app.menu_shown(), "the list stays while the pointer is on it");
    d.point(egui::pos2(1200.0, 600.0));
    assert!(!d.app.menu_shown(), "the pointer has left");
    assert!(matches!(d.app.stack.last(), Some(Screen::Sheet(_))));
}

#[test]
fn a_clicked_list_stays_when_the_pointer_leaves() {
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    d.tap("Display");
    d.point(egui::pos2(1200.0, 600.0));
    assert!(d.app.menu_shown());
}

#[test]
fn a_click_on_the_menu_works_while_a_screen_is_open() {
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    d.tap("Display");
    assert!(d.app.menu_shown(), "the menu takes the keyboard");
    d.tap("Account Books");
    assert!(d.sees("Day Book"));
    assert!(matches!(d.app.stack.last(), Some(Screen::Sheet(_))), "the entry is still open");
}

#[test]
fn a_click_on_the_screen_takes_the_keyboard_back_from_the_menu() {
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    d.tap("Display");
    d.click(1200.0, 600.0);
    assert!(!d.app.menu_shown());
}

#[test]
fn menu_rows_have_room() {
    let mut d = Drive::company();
    d.tap("Transactions");
    let (a, b) = (d.spot("Sales"), d.spot("Purchase"));
    assert!(b.y - a.y >= 33.0, "{}", b.y - a.y);
}

#[test]
fn a_problem_is_shown_at_the_top_centre_until_the_next_key() {
    let mut d = Drive::new();
    d.press(Key::F8, Modifiers::ALT);
    let msg = d.app.msg.clone();
    assert!(!msg.is_empty());
    d.wait(8);
    let at = d.spot("Open or create a company first.");
    let mid = d.middle_of_content();
    assert!((at.x - mid.x).abs() < 180.0 && at.y < d.size.y * 0.25, "{at:?} {mid:?}");
    d.key(Key::ArrowDown);
    assert!(!d.sees("Open or create a company first."));
}

#[test]
fn a_saved_message_goes_away_on_its_own() {
    let mut d = Drive::company();
    assert!(d.sees("test traders is open") || d.sees("Test traders is open"), "{}", d.app.msg);
    d.wait(6);
    assert!(!d.sees("Test traders is open"));
}

#[test]
fn the_main_colour_is_teal() {
    let mut d = Drive::company();
    let fills = d.fills();
    assert!(fills.contains(&egui::Color32::from_rgb(18, 63, 61)), "top bar");
    assert!(fills.contains(&egui::Color32::from_rgb(15, 118, 110)), "highlight");
    assert!(!fills.contains(&egui::Color32::from_rgb(200, 90, 20)), "no orange left");
}

impl Drive {
    fn painted(&mut self) -> Vec<egui::Shape> {
        fn walk(s: egui::Shape, out: &mut Vec<egui::Shape>) {
            match s {
                egui::Shape::Vec(v) => v.into_iter().for_each(|s| walk(s, out)),
                s => out.push(s),
            }
        }
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)), focused: true, ..Default::default() };
        let app = &mut self.app;
        let mut out = vec![];
        for s in self.ctx.run(input, |c| app.ui(c)).shapes {
            walk(s.shape, &mut out);
        }
        out
    }
    fn section(&mut self, name: &str) -> egui::text::TextFormat {
        let found = self.painted().into_iter().rev().find_map(|s| match s {
            egui::Shape::Text(t) if t.galley.text().trim() == name => {
                let mut f = t.galley.job.sections[0].format.clone();
                if let Some(c) = t.override_text_color {
                    f.color = c;
                } else if f.color == egui::Color32::PLACEHOLDER {
                    f.color = t.fallback_color;
                }
                Some(f)
            }
            _ => None,
        });
        found.unwrap_or_else(|| panic!("{name} is not on the screen"))
    }
    fn font_of(&mut self, name: &str) -> f32 {
        self.section(name).font_id.size
    }
    fn font_colour(&mut self, name: &str) -> egui::Color32 {
        self.section(name).color
    }
    fn rect_of(&mut self, name: &str) -> egui::Rect {
        self.texts().into_iter().rev().find(|t| t.0 == name).unwrap_or_else(|| panic!("{name} is not on the screen")).1
    }
}

#[test]
fn no_menu_row_is_shown_half_hidden() {
    let mut d = Drive::company();
    d.tap("Transactions");
    for size in [egui::vec2(1366.0, 768.0), egui::vec2(1456.0, 819.0), egui::vec2(1920.0, 1080.0)] {
        d.size = size;
        d.wait(1);
        let half: Vec<String> = d.texts().into_iter().filter(|t| d.app.menu_rect().contains(t.1.center()) && t.2.height() > 1.0 && t.2.height() < 29.0).map(|t| t.0).collect();
        assert!(half.is_empty(), "{size:?}: {half:?}");
    }
}

#[test]
fn a_form_has_its_title_and_buttons_in_line_with_its_fields() {
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    let head = d.sheet().head.clone();
    let left = head.iter().map(|f| f.at.0).fold(f32::MAX, f32::min);
    let right = head.iter().map(|f| f.at.0 + f.at.2 + f.at.3).fold(0.0, f32::max);
    let mid = d.rect_of("Name").left() - 4.0 + (left + right) / 2.0 - left;
    let title = d.spot("Add Account");
    let (save, quit) = (d.spot("Save (F2)"), d.spot("Quit (Esc)"));
    assert!((title.x - mid).abs() < 20.0, "title {title:?} fields {mid}");
    assert!(((save.x + quit.x) / 2.0 - mid).abs() < 20.0, "buttons {save:?} {quit:?} fields {mid}");
}

#[test]
fn a_short_report_keeps_amounts_near_names() {
    let mut d = Drive::company();
    d.size = egui::vec2(1920.0, 1080.0);
    d.post(VType::Journal, 1, "Cash", "Sales", 100_000);
    d.app.run(vec![Cmd::Act(Act::Report(Report::TrialBalance))]);
    if matches!(d.app.stack.last(), Some(Screen::Sheet(_))) {
        d.key(Key::F2);
    }
    let t = &d.tab().table;
    assert!(t.columns.len() >= 2, "{:?}", t.columns);
    let (name, last) = (t.columns[0].0, t.columns[t.columns.len() - 1].0);
    let (a, b) = (d.rect_of(name), d.rect_of(last));
    assert!(b.right() - a.left() < 1150.0, "{name} {a:?} {last} {b:?}");
}

#[test]
fn field_names_are_dark_grey_and_the_field_being_typed_in_is_tinted() {
    let mut d = Drive::company();
    d.press(Key::F1, Modifiers::ALT);
    d.wait(1);
    assert_eq!(bookish::ui::sheet::LABEL, egui::Color32::from_rgb(64, 70, 80));
    assert!(d.fills().contains(&egui::Color32::from_rgb(232, 245, 243)), "the active field");
}

#[test]
fn the_home_screen_lists_the_daily_entries_and_their_keys() {
    let mut d = Drive::company();
    for (name, key) in [("Add Sales", "Alt + F8"), ("Add Purchase", "Alt + F9"), ("Add Payment", "Alt + F5"), ("Add Receipt", "Alt + F6"), ("Add Journal", "Alt + F7")] {
        let all = d.shown();
        assert!(all.iter().any(|x| x.0 == name && x.1.y > 100.0) && all.iter().any(|x| x.0 == key && x.1.y > 100.0), "{name} {key}");
    }
    let sales = d.shown().into_iter().find(|x| x.0 == "Add Sales" && x.1.y > 100.0).unwrap().1;
    d.click(sales.x, sales.y);
    assert_eq!(d.sheet().title, "Add Sales Voucher");
}

#[test]
fn a_saved_message_shows_at_the_top_too() {
    let mut d = Drive::company();
    let at = d.spot("Test traders is open");
    assert!(at.y < d.size.y * 0.25, "{at:?}");
}

fn journal_on(size: egui::Vec2) -> Drive {
    let mut d = Drive::company();
    d.size = size;
    d.press(Key::F8, Modifiers::ALT);
    d.wait(1);
    d
}

#[test]
fn a_tall_screen_gives_voucher_rows_more_room() {
    let mut d = journal_on(egui::vec2(1920.0, 1080.0));
    let pitch = d.rect_of("2").center().y - d.rect_of("1").center().y;
    assert!(pitch >= 5.0 * 24.0 / 5.0, "{pitch}");
    let mut d = Drive::company();
    d.size = egui::vec2(1920.0, 1080.0);
    d.press(Key::F1, Modifiers::ALT);
    d.wait(1);
    let pitch = d.rect_of("(Alias)").center().y - d.rect_of("Name").center().y;
    assert!(pitch >= 33.0, "{pitch}");
}

#[test]
fn a_voucher_starts_at_the_left_with_a_margin() {
    let mut d = journal_on(egui::vec2(1920.0, 1080.0));
    let left = d.rect_of("Series").left();
    assert!(left > 20.0 && left < 60.0, "{left}");
}

#[test]
fn a_report_table_has_a_standard_width_at_the_left() {
    let mut d = Drive::company();
    d.size = egui::vec2(1920.0, 1080.0);
    d.post(VType::Journal, 1, "Cash", "Sales", 100_000);
    d.app.run(vec![Cmd::Act(Act::Report(Report::TrialBalance))]);
    if matches!(d.app.stack.last(), Some(Screen::Sheet(_))) {
        d.key(Key::F2);
    }
    d.wait(1);
    let (first, last) = (d.rect_of("Account"), d.rect_of("Credit (Rs.)"));
    let left = first.left();
    assert!(left > 20.0 && left < 60.0, "{left}");
    let wide = last.right() - first.left();
    assert!(wide > 700.0 && wide < 900.0, "{wide}");
}

#[test]
fn the_writing_is_a_size_larger() {
    let mut d = journal_on(egui::vec2(1366.0, 768.0));
    let h = d.rect_of("Narration").height();
    let row = d.rect_of("Party").height();
    let sheet_font = d.font_of("Party");
    assert!(sheet_font >= 14.0, "{sheet_font} {h} {row}");
}

#[test]
fn report_rows_have_room() {
    let mut d = Drive::company();
    d.post(VType::Journal, 1, "Cash", "Sales", 100_000);
    d.app.run(vec![Cmd::Act(Act::Report(Report::TrialBalance))]);
    if matches!(d.app.stack.last(), Some(Screen::Sheet(_))) {
        d.key(Key::F2);
    }
    d.wait(1);
    let t = &d.tab().table;
    let (a, b) = (t.rows[0].cells[0].clone(), t.rows[1].cells[0].clone());
    let pitch = d.rect_of(&b).center().y - d.rect_of(&a).center().y;
    assert!((pitch - 25.0).abs() < 1.5, "{a} {b} {pitch}");
}

#[test]
fn the_key_bar_is_pale() {
    let mut d = journal_on(egui::vec2(1366.0, 768.0));
    assert!(d.font_colour("F2 - Done") != egui::Color32::WHITE);
}

#[test]
fn a_voucher_has_no_purple_writing() {
    let mut d = journal_on(egui::vec2(1366.0, 768.0));
    for name in ["(Wed)", "Tax Summary"] {
        assert_eq!(d.font_colour(name), egui::Color32::from_rgb(15, 118, 110), "{name}");
    }
}

#[test]
fn there_is_no_menu_button_at_any_size() {
    let mut d = Drive::company();
    for size in [egui::vec2(1366.0, 768.0), egui::vec2(1000.0, 660.0)] {
        d.size = size;
        d.wait(1);
        assert!(!d.sees("Menu") && d.sees("Administration") && d.sees("Exit"), "{size:?}");
    }
}

#[test]
fn an_error_says_no_company_is_selected_and_has_a_cross_to_close_it() {
    let mut d = Drive::new();
    d.press(Key::F8, Modifiers::ALT);
    d.wait(1);
    let (title, what) = (d.rect_of("No company is selected"), d.rect_of("Open or create a company first."));
    assert!(what.top() > title.bottom() - 2.0 && (what.left() - title.left()).abs() < 3.0, "{title:?} {what:?}");
    assert!(d.spot("\u{d7}").x > title.right(), "the cross is at the right");
    d.tap("\u{d7}");
    assert!(d.app.msg.is_empty() && !d.sees("No company is selected"), "{}", d.app.msg);
}

#[test]
fn an_error_drops_in_and_does_so_again_on_a_second_try() {
    let mut d = Drive::new();
    for _ in 0..2 {
        d.press(Key::F8, Modifiers::ALT);
        let first = d.spot("No company is selected").y;
        d.wait(1);
        let settled = d.spot("No company is selected").y;
        assert!(first < settled - 2.0, "{first} {settled}");
    }
}

#[test]
fn a_saved_message_has_a_title_and_a_cross() {
    let mut d = Drive::company();
    d.wait(1);
    assert!(d.sees("Done") && d.sees("Test traders is open"));
    d.tap("\u{d7}");
    assert!(!d.sees("Test traders is open"));
}

#[test]
fn an_error_at_a_field_has_a_cross_too() {
    let mut d = Drive::company();
    d.press(Key::F8, Modifiers::ALT);
    d.press(Key::F2, Modifiers::NONE);
    d.wait(1);
    let msg = d.app.msg.clone();
    assert!(!msg.is_empty() && d.sees(&msg), "{msg}");
    d.tap("\u{d7}");
    assert!(d.app.msg.is_empty(), "{}", d.app.msg);
}

#[test]
fn a_notice_that_something_was_copied_is_not_shown_as_a_problem() {
    let mut d = journal_on(egui::vec2(1366.0, 768.0));
    d.press(Key::F12, Modifiers::NONE);
    d.wait(1);
    assert!(d.app.msg.starts_with("Copied"), "{}", d.app.msg);
    assert!(d.sees("Done") && !d.sees("Please check"));
}

#[test]
fn freight_typed_after_choosing_it_is_rupees_not_a_percentage() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    d.down_to_sundry();
    d.fill(&["freight"]);
    assert_eq!(d.at(), "1:0:2", "{}", d.app.msg);
    d.fill(&["50"]);
    let r = &d.sheet().grids[1].rows[0].c;
    assert_eq!((r[1].t.as_str(), r[2].t.as_str()), ("", "50.00"));
}

#[test]
fn voucher_series_configuration_lists_the_types_and_their_series() {
    let mut d = Drive::company();
    d.series_screen();
    for t in ["Sales", "Purchase", "Payment", "Journal", "Add New", "Modify Series", "Delete Series", "Quit", "Voucher Numbering", "Voucher Configuration", "Bulk Voucher Numbering"] {
        assert!(d.sees(t), "{t}");
    }
    assert!(!d.sees("Main"));
    d.tap("Sales");
    assert!(d.sees("Main"));
    d.tap("Quit");
    assert!(d.app.stack.is_empty());
}

#[test]
fn the_voucher_series_screen_works_from_the_keyboard() {
    let mut d = Drive::company();
    d.series_screen();
    d.key(Key::ArrowDown);
    d.key(Key::Enter);
    d.key(Key::ArrowDown);
    d.key(Key::C);
    assert!(d.sees("Voucher Type - Purchase  :  Series - Main"), "{}", d.app.msg);
    d.key(Key::Escape);
    d.key(Key::Y);
    assert!(d.sees("Select the Voucher Series to Configure"), "{}", d.dialog());
    d.key(Key::Escape);
    assert!(d.app.stack.is_empty());
}

#[test]
fn add_new_and_modify_series_open_the_series_for_the_chosen_type() {
    let mut d = Drive::company();
    d.series_screen();
    d.tap("Purchase");
    d.tap("Add New");
    assert_eq!(d.sheet().text("vtype"), "Purchase");
    d.app.stack.pop();
    d.tap("Main");
    d.tap("Modify Series");
    assert_eq!((d.sheet().text("vtype"), d.sheet().text("name")), ("Purchase", "Main"));
}

#[test]
fn a_configuration_page_shows_the_settings_in_two_columns() {
    let mut d = Drive::company();
    d.configure("Sales");
    for t in ["No. Of Optional Fields", "Item-wise Discount", "Simple Discount % of Amount", "Set Default Date in Voucher as", "Input Transport Details", "Auto Round off Final Amt.", "Print Sales Invoice After Saving", "Enable Settlement Details", "Grey settings are not available yet"] {
        assert!(d.sees(t), "{t}");
    }
    assert!(d.spot("Input Transport Details").x > d.spot("Item-wise Discount").x + 200.0);
}

#[test]
fn saving_the_purchase_page_leaves_the_sales_settings_alone() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    let party = d.account("Sample customer");
    d.app.db.as_mut().unwrap().set_counter(0, Some(party)).unwrap();
    d.configure("Purchase");
    assert!(d.sees("Print Purchase Invoice After Saving"));
    assert!(!d.fills().contains(&egui::Color32::BLACK), "nothing on this page can be typed in");
    d.key(Key::F2);
    d.key(Key::Enter);
    assert_eq!(d.app.db.as_ref().unwrap().counter(0), Some(party), "{}", d.app.msg);
}

#[test]
fn the_configuration_screens_fit_a_small_laptop() {
    let mut d = Drive::company();
    d.size = egui::vec2(1366.0, 768.0);
    d.series_screen();
    for name in ["Modify Series", "Delete Series"] {
        assert!(d.rect_of(name).height() < 24.0, "{name} wraps");
    }
    for name in ["Sales", "Main", "Voucher Configuration"] {
        d.tap(name);
    }
    d.wait(1);
    let (save, keys) = (d.spot("Save (F2)"), d.spot("F2 - Done"));
    assert!(save.y + 16.0 < keys.y - 20.0, "{save:?} {keys:?}");
    assert!(d.sees("Long Name (to be shown during data entry)"));
    let long = d.texts().into_iter().find(|t| t.0.starts_with("Long Name")).unwrap();
    assert!(long.2.contains_rect(long.1), "the label is cut");
    let (pos, save) = (d.rect_of("Configure Standard POS Options"), d.rect_of("Save (F2)"));
    assert!(save.left() - 30.0 > pos.right() || save.top() > pos.bottom() + 6.0, "{pos:?} {save:?}");
}

#[test]
fn tax_collected_at_source_is_rounded_up_to_the_rupee() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.sale();
    d.down_to_sundry();
    d.fill(&["tax coll", "1"]);
    let r = &d.sheet().grids[1].rows[0].c;
    assert_eq!((r[1].t.as_str(), r[2].t.as_str()), ("1", "7.00"), "{}", d.sheet().grids[0].foot[1].1);
}

#[test]
fn sale_and_purchase_bills_offer_their_own_tax_types() {
    let mut d = Drive::company();
    for (key, names) in [(Key::F8, ["export-z", "sez-t", "sez-z"].as_slice()), (Key::F9, ["import-t", "local-rcm", "service im", "sez-t"].as_slice())] {
        for name in names {
            d.press(key, Modifiers::ALT);
            d.fill(&["", name]);
            assert!(d.sheet().text("stype").to_lowercase().starts_with(name), "{name}: {} {}", d.sheet().text("stype"), d.app.msg);
            d.app.stack.clear();
        }
    }
}

#[test]
fn a_bill_is_saved_when_the_other_state_warning_is_accepted() {
    let mut d = Drive::company();
    d.party("sample customer", "sundry d");
    d.item();
    d.party_state("27");
    d.press(Key::F8, Modifiers::ALT);
    d.fill(&["", "", "sample c"]);
    assert!(d.dialog().starts_with("This party is in Maharashtra"), "{}", d.dialog());
    d.key(Key::Y);
    d.fill(&["", "sample i", "2", "", "100"]);
    d.done();
    d.key(Key::Enter);
    assert_eq!(d.dialog(), "Save this voucher ?");
    d.key(Key::Enter);
    let (kind, inter): (String, i64) = d.app.db.as_ref().unwrap().conn.query_row("SELECT stype,interstate FROM voucher", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap_or_else(|e| panic!("{e}: {} | {} | {}", d.app.msg, d.at(), if d.app.dlg.is_some() { d.dialog() } else { String::new() }));
    assert_eq!((kind.as_str(), inter), ("Local-ItemWise", 0));
}

impl Drive {
    fn multirate_bill(&mut self) {
        self.party("sample customer", "sundry d");
        self.item();
        self.press(Key::F8, Modifiers::ALT);
        self.fill(&["", "local-m", "sample c", "", "sample i", "2", "1000", ""]);
        assert_eq!(self.sheet().text("stype"), "Local-MultiRate", "{} | {} | {}", self.sheet().title, self.at(), self.app.msg);
    }
    fn sundries(&mut self) -> Vec<(String, String, String)> {
        self.sheet().grids[1].rows.iter().filter(|r| !r.c[0].t.is_empty()).map(|r| (r.c[0].t.clone(), r.c[1].t.clone(), r.c[2].t.clone())).collect()
    }
    fn bill_total(&mut self) -> String {
        self.sheet().grids[1].foot.last().unwrap().1.clone()
    }
}

fn taxes(rate: &str, amount: &str) -> Vec<(String, String, String)> {
    ["CGST", "SGST"].iter().map(|n| (n.to_string(), rate.to_string(), amount.to_string())).collect()
}

#[test]
fn a_multirate_bill_takes_tax_when_apply_tax_is_clicked() {
    let mut d = Drive::company();
    d.multirate_bill();
    assert_eq!((d.sundries(), d.bill_total()), (vec![], "2,000.00".to_string()));
    let at = d.shown().into_iter().find(|t| t.0 == "Apply Tax - F4").expect("no Apply Tax button").1;
    d.click(at.x, at.y);
    assert_eq!((d.sundries(), d.bill_total()), (taxes("9", "180.00"), "2,360.00".to_string()), "{}", d.app.msg);
}

#[test]
fn choosing_cgst_in_the_bill_sundry_list_applies_the_tax_and_f9_takes_it_off() {
    let mut d = Drive::company();
    d.multirate_bill();
    d.down_to_sundry();
    d.fill(&["igst"]);
    assert_eq!(d.app.msg, "This is a Local type bill, so it takes CGST and SGST");
    d.key(Key::Escape);
    assert!(d.app.dlg.is_none() && d.at() == "1:0:0", "{} {} {:?}", d.at(), d.dialog(), d.sheet().edit);
    d.text("cgst");
    d.key(Key::Enter);
    assert_eq!(d.sundries(), taxes("9", "180.00"), "{} | {} | {}", d.app.msg, d.at(), d.dialog());
    d.key(Key::ArrowUp);
    d.key(Key::F9);
    assert_eq!((d.sundries(), d.bill_total()), (vec![], "2,000.00".to_string()), "{}", d.app.msg);
}

#[test]
fn saving_a_multirate_bill_without_tax_asks_first_and_can_go_on() {
    let mut d = Drive::company();
    d.multirate_bill();
    d.done();
    let asked = "No Tax has been charged for Item (Sample item) rated 9% at SrNo : 1\nWould you like to continue ?";
    assert_eq!(d.dialog(), asked, "{}", d.at());
    d.key(Key::Enter);
    assert!(d.app.dlg.is_none(), "No is the default");
    d.done();
    d.key(Key::Y);
    d.key(Key::Enter);
    assert!(d.dialog().ends_with("Save this voucher ?"), "{}", d.dialog());
    d.key(Key::Enter);
    let saved: (i64, i64) = d.app.db.as_ref().unwrap().conn.query_row("SELECT total,(SELECT sum(tax) FROM voucher_item) FROM voucher", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap_or_else(|e| panic!("{e}: {}", d.app.msg));
    assert_eq!(saved, (200_000, 0));
}

#[test]
fn a_saved_multirate_bill_opens_with_its_tax_lines() {
    let mut d = Drive::company();
    d.multirate_bill();
    d.key(Key::F4);
    d.done();
    d.key(Key::Enter);
    assert!(d.dialog().ends_with("Save this voucher ?"), "{}", d.dialog());
    d.key(Key::Enter);
    d.app.stack.clear();
    d.app.dlg = None;
    d.press(Key::F8, Modifiers::ALT);
    d.key(Key::F5);
    d.key(Key::Enter);
    assert!(d.sheet().id > 0, "{}", d.app.msg);
    assert_eq!((d.sundries(), d.bill_total()), (taxes("9", "180.00"), "2,360.00".to_string()));
}
