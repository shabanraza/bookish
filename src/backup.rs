use crate::db::Db;
use crate::{e2s, Res};
use chrono::Datelike;
use std::path::{Path, PathBuf};

pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const FILE: &str = "Backup Settings.txt";

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub days: [String; 7],
    pub prompt: bool,
    pub enforce: bool,
    pub old: Vec<String>,
    pub bad: Option<String>,
}

impl Default for Plan {
    fn default() -> Plan {
        Plan { days: Default::default(), prompt: true, enforce: false, old: vec![], bad: None }
    }
}

pub struct Made {
    pub path: PathBuf,
    pub problem: Option<String>,
}

pub fn today() -> usize {
    chrono::Local::now().weekday().num_days_from_monday() as usize
}

pub fn own(dir: &Path) -> PathBuf {
    dir.join("Backups")
}

impl Plan {
    pub fn load(dir: &Path) -> Plan {
        let mut p = Plan::default();
        let text = match std::fs::read_to_string(dir.join(FILE)) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                p.bad = Some(format!("The backup settings could not be read: {e}"));
                String::new()
            }
        };
        for (k, v) in text.trim_start_matches('\u{feff}').lines().filter_map(|l| l.split_once('=')) {
            match k {
                "Prompt" => p.prompt = v.trim() != "N",
                "Old" => p.old.push(v.trim().into()),
                "Enforce" => p.enforce = v.trim() == "Y",
                _ => {
                    if let Some(n) = DAYS.iter().position(|d| *d == k) {
                        p.days[n] = v.trim().into();
                    }
                }
            }
        }
        p.enforce &= p.prompt;
        p
    }

    pub fn save(&mut self, dir: &Path) -> Res<()> {
        for n in 0..7 {
            self.days[n] = folder(dir, &self.days[n]).map_err(|e| format!("{}: {e}", DAYS[n]))?;
        }
        self.enforce &= self.prompt;
        let was = Plan::load(dir);
        let now = self.folders();
        self.old.clear();
        for f in was.old.iter().chain(&was.days).filter(|f| !f.is_empty()) {
            if !now.iter().any(|x| same(x, Path::new(f))) && !self.old.iter().any(|x| same(Path::new(x), Path::new(f))) {
                self.old.push(f.clone());
            }
        }
        let yn = |b| if b { "Y" } else { "N" };
        let mut out: String = DAYS.iter().zip(&self.days).map(|(d, f)| format!("{d}={f}\r\n")).collect();
        out += &format!("Prompt={}\r\nEnforce={}\r\n", yn(self.prompt), yn(self.enforce));
        for f in &self.old {
            out += &format!("Old={f}\r\n");
        }
        let part = dir.join(format!("{FILE}.new"));
        std::fs::write(&part, out).and_then(|()| std::fs::rename(&part, dir.join(FILE))).map_err(|e| format!("The backup settings could not be saved: {e}"))
    }

    pub fn place(&self, dir: &Path, day: usize) -> PathBuf {
        if self.days[day].is_empty() { own(dir) } else { PathBuf::from(&self.days[day]) }
    }

    pub fn folders(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = vec![];
        for f in self.days.iter().filter(|f| !f.is_empty()).map(PathBuf::from) {
            if !out.iter().any(|x| same(x, &f)) {
                out.push(f);
            }
        }
        out
    }

    pub fn all_folders(&self) -> Vec<PathBuf> {
        let mut out = self.folders();
        out.extend(self.old.iter().map(PathBuf::from));
        out
    }

    pub fn not_searched(&self) -> Option<String> {
        let gone: Vec<String> = self.all_folders().into_iter().filter(|f| std::fs::read_dir(f).is_err()).map(|f| f.display().to_string()).collect();
        if gone.is_empty() {
            return self.bad.as_ref().map(|b| format!("{b}. Backups in your day folders are not shown"));
        }
        Some(format!("Newer backups may be missing here. These folders cannot be opened now: {}", gone.join(", ")))
    }

    pub fn missing(&self) -> Vec<String> {
        self.folders().into_iter().filter(|f| !f.is_dir()).map(|f| f.display().to_string()).collect()
    }

    pub fn make(&self, db: &Db, dir: &Path, day: usize) -> Res<Made> {
        let to = self.place(dir, day);
        let first = if same(&to, dir) { Err("Company files are kept there, so backups cannot be".to_string()) } else { db.backup(&to) };
        match first {
            Ok(path) => Ok(Made { path, problem: self.bad.clone() }),
            Err(e) if self.days[day].is_empty() => Err(e),
            Err(e) => {
                let path = db.backup(&own(dir)).map_err(|x| format!("{}: {e}\n{}: {x}", to.display(), own(dir).display()))?;
                Ok(Made { path, problem: Some(format!("The {} backup folder {} could not be used: {e}", DAYS[day], to.display())) })
            }
        }
    }
}

pub fn same(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a.components().eq(b.components()),
    }
}

fn folder(dir: &Path, t: &str) -> Res<String> {
    let t = t.trim().trim_matches('"').trim();
    if t.is_empty() {
        return Ok(String::new());
    }
    let t = if t.len() == 2 && t.ends_with(':') { format!("{t}\\") } else { t.to_string() };
    let p = Path::new(&t);
    if !p.is_absolute() {
        return Err(format!("{t} is not a full folder path. Press F4 to choose the folder"));
    }
    if p.is_file() {
        return Err(format!("{t} is a file. Choose a folder"));
    }
    if same(p, dir) {
        return Err("Choose another folder. Company files are kept in this one".into());
    }
    Ok(t)
}

pub fn files(dir: &Path) -> Vec<PathBuf> {
    let list = |d: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(d).map_err(e2s).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "db")).collect()
    };
    let mut out = list(&own(dir));
    for f in Plan::load(dir).all_folders().into_iter().filter(|f| !same(f, &own(dir)) && !same(f, dir)) {
        out.extend(list(&f).into_iter().filter(|p| Db::peek(p).is_ok()));
    }
    out
}
