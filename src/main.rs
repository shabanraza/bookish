#![windows_subsystem = "windows"]
use bookish::ui::{data_dir, fonts, menu, window, App};
use eframe::egui;

fn main() -> Result<(), String> {
    if std::env::args().any(|a| a == "--checklist") {
        return std::fs::write("CHECKLIST.md", menu::checklist()?).map_err(|e| e.to_string());
    }
    let app = App::new(data_dir(), chrono::Local::now().date_naive())?;
    let options = eframe::NativeOptions { viewport: window(), ..Default::default() };
    eframe::run_native(
        "Bookish",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_theme(egui::Theme::Light);
            fonts::install(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| e.to_string())
}
