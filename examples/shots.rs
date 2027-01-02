use bookish::ui::{fonts, menu, App, Cmd};
use eframe::egui::{self, Event, Key, Modifiers};
use std::io::Write;

const STEPS: &str = "k N|f test traders|f 1 main road|f uttar p|s company|k F2|s ask|k Enter|s menu
a F1|f sample customer|f|f|f sundry d|s account|k F2|k Enter|k Escape|k Enter
a F2|f sample item|f|f|f|f pcs|f 10|f 1000|f gst 18|f 8471|f 150|f 100|s item|k F2|k Enter|k Escape|k Enter
a F8|f|f|k Enter|s party_list|f sample c|f|f sample i|f 4|s price|f|f 10|s sales|k F2|s due|k F2|s save|k Enter|s print|k N|k Escape|k Enter
a F6|f|f cash|f|f sample c|f 300|s bills|k Enter|k Enter|k F2|k F2|k Enter|k Escape|k Enter
a F7|s journal|k Escape|k Enter
a B|s report_options|k F2|s balance_sheet|k Escape|k Escape
a T|k F2|s trial|k Escape|k Escape
a L|f sample|k F2|s ledger|k Enter|s modify|k Escape|k Enter|k Escape|k Escape|k F1|s keys|k Escape
c T|k Enter|k Enter|s transactions|c D|k Enter|s display";

struct Shots {
    app: App,
    steps: Vec<(char, String)>,
    n: usize,
    wait: u8,
    out: std::path::PathBuf,
}

impl eframe::App for Shots {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        ctx.request_repaint();
        let shot = ctx.input(|i| i.events.iter().find_map(|e| if let Event::Screenshot { image, .. } = e { Some(image.clone()) } else { None }));
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Key { .. } | Event::Text(_))));
        let step = self.steps.get(self.n).cloned();
        if let Some(im) = shot {
            let mut f = std::fs::File::create(self.out.join(format!("{}.ppm", step.unwrap().1))).unwrap();
            writeln!(f, "P6 {} {} 255", im.size[0], im.size[1]).unwrap();
            f.write_all(&im.pixels.iter().flat_map(|p| [p.r(), p.g(), p.b()]).collect::<Vec<_>>()).unwrap();
            (self.n, self.wait) = (self.n + 1, 0);
        } else {
            match step {
                None => {
                    self.app.db = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Some(('s', _)) => {
                    self.wait += 1;
                    if self.wait == 4 {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
                    }
                }
                Some(('t', t)) => {
                    ctx.input_mut(|i| i.events.push(Event::Text(t)));
                    self.n += 1;
                }
                Some(('o', path)) => {
                    self.app.stack.clear();
                    self.app.run(vec![Cmd::Act(find(&path))]);
                    self.n += 1;
                }
                Some((m, k)) => {
                    let modifiers = match m {
                        'a' => Modifiers::ALT,
                        'c' => Modifiers { alt: true, ctrl: true, command: true, ..Default::default() },
                        _ => Modifiers::NONE,
                    };
                    let key = Key::from_name(&k).unwrap();
                    ctx.input_mut(|i| i.events.push(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }));
                    self.n += 1;
                }
            }
        }
        self.app.ui(ctx);
    }
}

fn find(path: &str) -> menu::Act {
    for (_, body) in menu::SECTIONS {
        let mut at: Vec<String> = vec![];
        for n in menu::parse(body).unwrap() {
            at.truncate(n.depth);
            at.push(n.name.clone());
            if let (Some(a), true) = (n.act, at.join(">").ends_with(path)) {
                return a;
            }
        }
    }
    panic!("no menu entry {path}")
}

fn main() {
    let out = std::path::PathBuf::from(std::env::args().nth(1).expect("output folder"));
    let script = std::env::args().nth(2).map(|p| std::fs::read_to_string(p).unwrap());
    let mut steps = vec![];
    for s in script.as_deref().unwrap_or(STEPS).split(['|', '\n']).filter(|s| !s.trim().is_empty()).map(|s| s.trim_end_matches('\r')) {
        let (k, v) = s.split_once(' ').unwrap_or((s, ""));
        if k == "f" {
            if !v.is_empty() {
                steps.push(('t', v.to_string()));
            }
            steps.push(('k', "Enter".into()));
        } else {
            steps.push((k.chars().next().unwrap(), v.into()));
        }
    }
    let mut app = App::new(out.join("data"), chrono::NaiveDate::from_ymd_opt(2026, 4, 1).unwrap()).unwrap();
    app.quiet = true;
    let options = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([1366.0, 768.0]).with_active(false).with_taskbar(false).with_position([-4000.0, 0.0]), ..Default::default() };
    eframe::run_native("Bookish (pictures)", options, Box::new(|cc| {
        cc.egui_ctx.set_theme(egui::Theme::Light);
        fonts::install(&cc.egui_ctx);
        Ok(Box::new(Shots { app, steps, n: 0, wait: 0, out }))
    })).unwrap();
}
