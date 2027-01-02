use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui};
use std::collections::BTreeSet;

use crate::voucher::{Kind, VType};

use super::sheet;

pub const PAGE: Color32 = Color32::from_rgb(253, 236, 220);
pub const BADGE: Color32 = Color32::from_rgb(192, 80, 80);
pub const MAROON: Color32 = Color32::from_rgb(128, 0, 0);
pub const GREY: Color32 = Color32::from_rgb(150, 140, 136);

#[derive(Default)]
pub struct Picker {
    pub types: Vec<VType>,
    pub open: BTreeSet<usize>,
    pub cur: usize,
    pub rows: Vec<Row>,
}

#[derive(Clone)]
pub struct Row {
    pub kind: usize,
    pub series: Option<(i64, String)>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Btn {
    Add,
    Modify,
    Delete,
    Quit,
    Numbering,
    Configure,
    NotBuilt,
}

#[derive(Clone, Copy)]
pub enum Hit {
    Row(usize),
    Press(Btn),
}

const BUTTONS: [(&str, Btn, f32, f32, f32); 11] = [
    ("Add New", Btn::Add, 326.0, 146.0, 112.0),
    ("Modify Series", Btn::Modify, 326.0, 184.0, 112.0),
    ("Delete Series", Btn::Delete, 326.0, 222.0, 112.0),
    ("Quit", Btn::Quit, 326.0, 260.0, 112.0),
    ("Voucher Numbering", Btn::Numbering, 450.0, 146.0, 174.0),
    ("Voucher Configuration", Btn::Configure, 450.0, 184.0, 174.0),
    ("Optional Fields Printing", Btn::NotBuilt, 450.0, 222.0, 174.0),
    ("Masters Controls", Btn::NotBuilt, 450.0, 260.0, 174.0),
    ("Multiple Series Creation", Btn::NotBuilt, 326.0, 298.0, 288.0),
    ("Voucher Series Group Management", Btn::NotBuilt, 326.0, 328.0, 288.0),
    ("Bulk Voucher Numbering", Btn::NotBuilt, 326.0, 358.0, 288.0),
];

impl Picker {
    pub fn row(&self) -> Option<&Row> {
        self.rows.get(self.cur)
    }

    pub fn chosen(&self) -> Option<(VType, i64, String)> {
        let r = self.row()?;
        let (id, name) = r.series.clone()?;
        Some((self.types[r.kind], id, name))
    }

    pub fn allows(&self, b: Btn) -> bool {
        match b {
            Btn::Quit => true,
            Btn::Add => self.row().is_some_and(|r| r.series.is_none()),
            Btn::Modify | Btn::Delete | Btn::Numbering => self.chosen().is_some(),
            Btn::Configure => self.chosen().is_some_and(|c| c.0.kind() == Kind::Invoice),
            Btn::NotBuilt => false,
        }
    }

    pub fn toggle(&mut self) {
        let Some(r) = self.row().filter(|r| r.series.is_none()) else { return };
        let k = r.kind;
        if !self.open.remove(&k) {
            self.open.insert(k);
        }
    }
}

pub fn draw(ui: &mut Ui, p: &Picker) -> Option<Hit> {
    let o = ui.max_rect().min;
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(o + egui::vec2(x, y), egui::vec2(w, h));
    let mut hit = None;
    let badge = at(200.0, 4.0, 230.0, 20.0);
    ui.painter().rect_filled(badge, 0.0, BADGE);
    ui.painter().text(badge.center(), egui::Align2::CENTER_CENTER, "Voucher Series Configuration", FontId::proportional(14.0), Color32::WHITE);
    sheet::text(ui, at(50.0, 44.0, 300.0, 20.0), "Select the Voucher Series to Configure", Color32::BLACK, true, false, Sense::hover());
    let tree = at(24.0, 74.0, 280.0, 400.0);
    ui.painter().rect(tree, 0.0, Color32::WHITE, (1.0, GREY), egui::StrokeKind::Inside);
    egui::ScrollArea::vertical().id_salt("series").max_height(tree.height() - 8.0).show_viewport(&mut ui.new_child(egui::UiBuilder::new().max_rect(tree.shrink(4.0))), |ui, _| {
        for (i, r) in p.rows.iter().enumerate() {
            let (line, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 17.0), Sense::click());
            let (x, name) = match &r.series {
                Some(s) => (34.0, s.1.clone()),
                None => (18.0, p.types[r.kind].title().to_string()),
            };
            let mark = match (&r.series, p.open.contains(&r.kind)) {
                (Some(_), _) => "\u{2022}",
                (None, true) => "\u{2212}",
                (None, false) => "+",
            };
            ui.painter().text(line.left_center() + egui::vec2(x - 14.0, 0.0), egui::Align2::LEFT_CENTER, mark, FontId::proportional(13.0), Color32::BLACK);
            let galley = ui.painter().layout_no_wrap(name, FontId::proportional(13.0), if i == p.cur { Color32::WHITE } else { Color32::BLACK });
            let text = Rect::from_min_size(line.left_center() + egui::vec2(x, -galley.size().y / 2.0), galley.size());
            if i == p.cur {
                ui.painter().rect_filled(text.expand(1.0), 0.0, Color32::from_rgb(0, 99, 177));
            }
            ui.painter().galley(text.min, galley, Color32::BLACK);
            sheet::hover(ui, &resp);
            if resp.clicked() {
                hit = Some(Hit::Row(i));
            }
        }
    });
    for (name, b, x, y, w) in BUTTONS {
        let on = p.allows(b);
        let label = egui::RichText::new(name).size(13.0).color(if on { Color32::BLACK } else { GREY });
        let r = ui.put(at(x, y, w, if y < 298.0 { 30.0 } else { 24.0 }), egui::Button::new(label).fill(Color32::from_rgb(240, 240, 240)).stroke((1.0, GREY)).corner_radius(0.0));
        if on {
            sheet::hover(ui, &r);
            if r.clicked() {
                hit = Some(Hit::Press(b));
            }
        }
    }
    hit
}
