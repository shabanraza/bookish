use eframe::egui::{self, epaint::text::Fonts, Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::path::{Path, PathBuf};

pub fn definitions(windir: &Path) -> FontDefinitions {
    let mut usual = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(windir.join("Fonts").join("segoeui.ttf")) {
        let mut all = usual.clone();
        all.font_data.insert("clear".into(), FontData::from_owned(bytes).into());
        all.families.entry(FontFamily::Proportional).or_default().insert(0, "clear".into());
        if loads(&all) {
            usual = all;
        }
    }
    for file in ["Nirmala.ttc", "Nirmala.ttf", "mangal.ttf"] {
        let Ok(bytes) = std::fs::read(windir.join("Fonts").join(file)) else { continue };
        let mut all = usual.clone();
        all.font_data.insert("indian".into(), FontData::from_owned(bytes).into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            all.families.entry(family).or_default().push("indian".into());
        }
        if loads(&all) {
            return all;
        }
    }
    usual
}

fn loads(all: &FontDefinitions) -> bool {
    std::panic::catch_unwind(|| {
        let fonts = Fonts::new(1.0, 2048, all.clone());
        for font in [FontId::proportional(13.0), FontId::monospace(13.0)] {
            fonts.layout_no_wrap("क".into(), font, Color32::WHITE);
        }
    })
    .is_ok()
}

pub fn install(ctx: &egui::Context) {
    let windir = std::env::var_os("WINDIR").map_or_else(|| PathBuf::from("C:/Windows"), PathBuf::from);
    ctx.set_fonts(definitions(&windir));
}
