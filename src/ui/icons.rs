use eframe::egui::{epaint::PathShape, pos2, Color32, Pos2, Rect, Shape, Stroke, Ui};

const PLUS: &str = "M12 5 L12 19 M5 12 L19 12";
const PENCIL: &str = "M4 20 L5 16 L16 5 L19 8 L8 19 Z";
const LIST: &str = "M9 6 L20 6 M9 12 L20 12 M9 18 L20 18 O5 6 0.8 O5 12 0.8 O5 18 0.8";
const SLIDERS: &str = "M4 7 L20 7 M4 12 L20 12 M4 17 L20 17 O9 7 2 O15 12 2 O8 17 2";
const SWAP: &str = "M4 8 L19 8 L15 4 M20 16 L5 16 L9 20";
const CHART: &str = "M4 4 L4 20 L20 20 M8 16 L8 11 M12 16 L12 7 M16 16 L16 13";
const PRINTER: &str = "M7 9 L7 4 L17 4 L17 9 M7 17 L4 17 L4 9 L20 9 L20 17 L17 17 M7 14 L17 14 L17 20 L7 20 Z";
const HELP: &str = "O12 12 9 M9.5 9.5 L10.5 7.5 L13.5 7.5 L14.5 9.5 L12 12 L12 14 O12 17 0.6";
const STAR: &str = "M12 3 L14.6 9 L21 9.6 L16.2 13.8 L17.6 20 L12 16.7 L6.4 20 L7.8 13.8 L3 9.6 L9.4 9 Z";
const PERSON: &str = "O12 8 4 M4 20 L6 15.5 L9 14 L15 14 L18 15.5 L20 20";
const PEOPLE: &str = "O9 8 3 M3 19 L5 15 L13 15 L15 19 O17 9 2.5 M17 14.5 L19.5 15 L21 18";
const BOX: &str = "M4 8 L12 4 L20 8 L20 16 L12 20 L4 16 Z M4 8 L12 12 L20 8 M12 12 L12 20";
const PAGE: &str = "M6 3 L14 3 L18 7 L18 21 L6 21 Z M14 3 L14 7 L18 7 M9 12 L15 12 M9 16 L15 16";
const BOOK: &str = "M5 4 L19 4 L19 20 L5 20 Z M9 4 L9 20 M12 9 L16 9";
const CART: &str = "M3 4 L6 4 L8 15 L18 15 L20 8 L7 8 O9 19 1.5 O17 19 1.5";
const BAG: &str = "M5 8 L19 8 L18 20 L6 20 Z M9 11 L9 6 L11 4 L13 4 L15 6 L15 11";
const BACK: &str = "M9 6 L4 11 L9 16 M4 11 L16 11 L20 14 L20 19";
const OUT: &str = "M12 15 L12 4 M8 8 L12 4 L16 8 M4 14 L4 20 L20 20 L20 14";
const IN: &str = "M12 4 L12 15 M8 11 L12 15 L16 11 M4 14 L4 20 L20 20 L20 14";
const BANK: &str = "M3 9 L12 4 L21 9 Z M5 12 L5 17 M10 12 L10 17 M14 12 L14 17 M19 12 L19 17 M3 20 L21 20";
const SCALES: &str = "M12 4 L12 20 M8 20 L16 20 M5 7 L19 7 M5 7 L2.5 13 L7.5 13 Z M19 7 L16.5 13 L21.5 13 Z";
const PERCENT: &str = "M6 18 L18 6 O8 8 2.2 O16 16 2.2";
const RULER: &str = "M3 9 L21 9 L21 15 L3 15 Z M7 9 L7 12 M11 9 L11 12 M15 9 L15 12";
const STORE: &str = "M4 10 L4 20 L20 20 L20 10 M3 10 L5 4 L19 4 L21 10 Z M10 20 L10 14 L14 14 L14 20";
const SHIELD: &str = "M12 3 L19 6 L19 12 L16 18 L12 21 L8 18 L5 12 L5 6 Z M9 12 L11 14 L15 10";
const SEARCH: &str = "O10.5 10.5 6 M15 15 L20 20";
const BUILDING: &str = "M5 21 L5 3 L15 3 L15 21 M15 10 L20 10 L20 21 M3 21 L21 21 M8 7 L12 7 M8 11 L12 11 M8 15 L12 15";
const MAIL: &str = "M3 6 L21 6 L21 18 L3 18 Z M3 6 L12 13 L21 6";
const FACTORY: &str = "M3 20 L3 10 L9 14 L9 10 L15 14 L15 4 L20 4 L20 20 Z";
const CLOCK: &str = "O12 12 9 M12 7 L12 12 L16 14";
const KEYS: &str = "M3 7 L21 7 L21 17 L3 17 Z M7 14 L17 14 O7 10.5 0.5 O12 10.5 0.5 O17 10.5 0.5";
const EXIT: &str = "M10 4 L4 4 L4 20 L10 20 M9 12 L20 12 M16 8 L20 12 L16 16";
pub const BARS: &str = "M4 6 L20 6 M4 12 L20 12 M4 18 L20 18";
pub const CLOSED: &str = "M9 6 L15 12 L9 18";
pub const OPENED: &str = "M6 9 L12 15 L18 9";

const BY_NAME: &[(&[&str], &str)] = &[
    (&["add"], PLUS), (&["modify"], PENCIL), (&["list"], LIST), (&["exit"], EXIT),
    (&["administration"], SLIDERS), (&["transactions"], SWAP), (&["display"], CHART), (&["printing"], PRINTER), (&["help"], HELP), (&["favourites"], STAR),
    (&["w/o items"], PAGE), (&["shortcut"], KEYS), (&["backup", "freez", "audit", "users"], SHIELD), (&["company"], BUILDING),
    (&["import"], IN), (&["export"], OUT), (&["mail", "sms", "notif", "letters"], MAIL), (&["search", "query", "check list"], SEARCH),
    (&["config", "option", "utilit", "bulk", "custom", "setting"], SLIDERS), (&["print", "label"], PRINTER),
    (&["return"], BACK), (&["bank", "cash", "deposit", "reconcil", "cleared", "contra"], BANK),
    (&["gst", "tax", "tds", "discount", "interest"], PERCENT), (&["ageing", "outstanding", "pending", "receivable", "payable", "due", "calendar", "holiday"], CLOCK),
    (&["payment"], OUT), (&["receipt"], IN), (&["sale"], CART), (&["purchase"], BAG),
    (&["production", "bill of material", "unassemble"], FACTORY), (&["material centre", "mat."], STORE), (&["unit"], RULER),
    (&["stock", "item", "inventory"], BOX), (&["trial", "balance", "profit", "final results"], SCALES),
    (&["book", "ledger", "journal", "day"], BOOK), (&["group"], PEOPLE), (&["account", "part"], PERSON),
    (&["analysis", "summary", "report", "statistic", "chart", "flow"], CHART),
];

pub fn of(name: &str) -> &'static str {
    let n = name.to_lowercase();
    let whole = |w: &str| matches!(w, "add" | "modify" | "list");
    BY_NAME.iter().find(|(words, _)| words.iter().any(|w| if whole(w) { n == *w } else { n.contains(w) })).map_or(PAGE, |x| x.1)
}

pub fn draw(ui: &Ui, area: Rect, path: &str, color: Color32) {
    let side = area.width().min(area.height());
    let start = area.center() - eframe::egui::vec2(side, side) / 2.0;
    let line = Stroke::new((side / 24.0 * 1.7).max(1.2), color);
    let at = |x: f32, y: f32| pos2(start.x + x * side / 24.0, start.y + y * side / 24.0);
    let mut points: Vec<Pos2> = vec![];
    let finish = |points: &mut Vec<Pos2>, closed: bool| {
        if points.len() > 1 {
            let p = std::mem::take(points);
            ui.painter().add(Shape::Path(if closed { PathShape::closed_line(p, line) } else { PathShape::line(p, line) }));
        }
        points.clear();
    };
    let mut words = path.split(' ');
    while let Some(w) = words.next() {
        let num = |t: Option<&str>| t.and_then(|t| t.parse::<f32>().ok()).unwrap_or(0.0);
        match w.split_at(1) {
            ("Z", _) => finish(&mut points, true),
            ("M", x) => {
                finish(&mut points, false);
                points.push(at(num(Some(x)), num(words.next())));
            }
            ("L", x) => points.push(at(num(Some(x)), num(words.next()))),
            ("O", x) => {
                finish(&mut points, false);
                let (x, y, r) = (num(Some(x)), num(words.next()), num(words.next()));
                ui.painter().circle_stroke(at(x, y), r * side / 24.0, line);
            }
            _ => {}
        }
    }
    finish(&mut points, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_is_well_formed_and_common_entries_get_their_own() {
        let more = [BARS, CLOSED, OPENED, PAGE];
        for p in BY_NAME.iter().map(|x| x.1).chain(more) {
            let mut w = p.split(' ');
            while let Some(t) = w.next() {
                let left = match t.split_at(1).0 { "Z" => continue, "M" | "L" => 1, "O" => 2, _ => panic!("{p}") };
                assert!(t[1..].parse::<f32>().is_ok(), "{p}");
                for _ in 0..left {
                    let n: f32 = w.next().and_then(|t| t.parse().ok()).unwrap_or(-1.0);
                    assert!((0.0..=24.0).contains(&n), "{p}");
                }
            }
        }
        for (n, p) in [("Add", PLUS), ("Sales", CART), ("Sales Return (Cr. Note)", BACK), ("Bank Reconciliation", BANK), ("Item Group", BOX), ("Trial Balance", SCALES), ("Dr. Note (w/o Items)", PAGE), ("Address", PAGE)] {
            assert_eq!(of(n), p, "{n}");
        }
    }
}
