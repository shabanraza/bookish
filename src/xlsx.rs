use crate::{e2s, money, Res};
use chrono::{Duration, NaiveDate};
use std::collections::HashMap;
use std::path::Path;

const MAX_PART: usize = 128 << 20;
const MAX_COLS: usize = 200;
const OLD: &str = "This is an old .xls file or has a password. Open it in Excel, choose File > Save As > Excel Workbook (.xlsx), and pick the new file";
pub const MERGED: &str = "#MERGED";
pub const UNSOLVED: &str = "#FORMULA";
const DAMAGED: &str = "This Excel file is damaged or incomplete. Open it in Excel, save it again and retry";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub no: usize,
    pub cells: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub name: String,
    pub rows: Vec<Row>,
}

pub fn read(path: &Path) -> Res<Vec<Page>> {
    let size = std::fs::metadata(path).map_err(|_| format!("The file was not found: {}", path.display()))?.len();
    if size > 100 << 20 {
        return Err("This file is larger than 100 MB. Split it into smaller files".into());
    }
    let b = std::fs::read(path).map_err(|e| format!("The file cannot be opened: {e}"))?;
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if b.starts_with(b"PK") {
        return workbook(&b);
    }
    if b.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) || ext == "xls" {
        return Err(OLD.into());
    }
    match ext.as_str() {
        "csv" | "txt" | "tsv" => Ok(vec![Page { name: "CSV".into(), rows: csv(&decode(&b))? }]),
        "xlsx" | "xlsm" => Err(DAMAGED.into()),
        _ => Err("Choose an Excel file (.xlsx) or a CSV file (.csv)".into()),
    }
}

const WINDOWS: [char; 32] = [
    '\u{20ac}', ' ', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', ' ', '\u{17d}', ' ',
    ' ', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', ' ', '\u{17e}', '\u{178}',
];

fn decode(b: &[u8]) -> String {
    let wide = |b: &[u8], f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b.as_chunks::<2>().0.iter().map(|c| f(*c)).collect::<Vec<_>>());
    match b {
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into(),
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        _ => String::from_utf8(b.to_vec()).unwrap_or_else(|_| b.iter().map(|c| match c {
            0x80..=0x9F => WINDOWS[(*c - 0x80) as usize],
            c => *c as char,
        }).collect()),
    }
}

fn csv(text: &str) -> Res<Vec<Row>> {
    let head: String = text.lines().take(20).collect();
    let sep = [',', ';', '\t'].into_iter().rev().max_by_key(|s| head.matches(*s).count()).unwrap_or(',');
    let (mut rows, mut cells, mut cell) = (vec![], vec![], String::new());
    let (mut quoted, mut no) = (false, 1);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                it.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            '\r' if !quoted && it.peek() == Some(&'\n') => {}
            '\n' | '\r' if !quoted => {
                cells.push(std::mem::take(&mut cell));
                rows.push(Row { no, cells: std::mem::take(&mut cells) });
                no += 1;
            }
            c if c == sep && !quoted => cells.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    if quoted {
        return Err(format!("Row {no} has a quotation mark (\") that is never closed, so the rows after it cannot be read. Correct it and try again"));
    }
    if !cell.is_empty() || !cells.is_empty() {
        cells.push(cell);
        rows.push(Row { no, cells });
    }
    Ok(tidy(rows))
}

fn tidy(rows: Vec<Row>) -> Vec<Row> {
    let clean = |c: String| c.replace('\u{a0}', " ").trim().to_string();
    rows.into_iter().map(|r| Row { no: r.no, cells: r.cells.into_iter().map(clean).collect() }).filter(|r| r.cells.iter().any(|c| !c.is_empty() && c != MERGED)).collect()
}

fn u16_at(b: &[u8], at: usize) -> Res<usize> {
    b.get(at..at + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize).ok_or_else(|| DAMAGED.into())
}

fn u32_at(b: &[u8], at: usize) -> Res<usize> {
    b.get(at..at + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize).ok_or_else(|| DAMAGED.into())
}

struct Entry {
    flags: usize,
    method: usize,
    crc: usize,
    packed: usize,
    size: usize,
    at: usize,
}

fn entries(b: &[u8]) -> Res<HashMap<String, Entry>> {
    let from = b.len().saturating_sub(66_000);
    let end = (from..b.len().saturating_sub(21)).rev().find(|i| b[*i..].starts_with(b"PK\x05\x06")).ok_or(DAMAGED)?;
    let mut at = u32_at(b, end + 16)?;
    let mut out = HashMap::new();
    for _ in 0..u16_at(b, end + 10)? {
        if !b.get(at..).is_some_and(|x| x.starts_with(b"PK\x01\x02")) {
            return Err(DAMAGED.into());
        }
        let (n, extra, note) = (u16_at(b, at + 28)?, u16_at(b, at + 30)?, u16_at(b, at + 32)?);
        let name = String::from_utf8_lossy(b.get(at + 46..at + 46 + n).ok_or(DAMAGED)?).replace('\\', "/").to_lowercase();
        out.insert(name, Entry { flags: u16_at(b, at + 8)?, method: u16_at(b, at + 10)?, crc: u32_at(b, at + 16)?, packed: u32_at(b, at + 20)?, size: u32_at(b, at + 24)?, at: u32_at(b, at + 42)? });
        at += 46 + n + extra + note;
    }
    Ok(out)
}

fn part(b: &[u8], all: &HashMap<String, Entry>, name: &str) -> Res<Option<String>> {
    let Some(e) = all.get(&name.to_lowercase()) else { return Ok(None) };
    if e.flags & 1 == 1 {
        return Err(OLD.into());
    }
    if e.size > MAX_PART {
        return Err("This Excel file is too large to read. Split it into smaller files".into());
    }
    let from = e.at + 30 + u16_at(b, e.at + 26)? + u16_at(b, e.at + 28)?;
    let raw = b.get(from..from + e.packed).ok_or(DAMAGED)?;
    let data = match e.method {
        0 => raw.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, MAX_PART).map_err(|_| DAMAGED)?,
        _ => return Err(DAMAGED.into()),
    };
    if data.len() != e.size || crc(&data) as usize != e.crc {
        return Err(DAMAGED.into());
    }
    String::from_utf8(data).map(Some).map_err(|_| DAMAGED.into())
}

fn crc(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (n, t) in table.iter_mut().enumerate() {
        *t = (0..8).fold(n as u32, |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 });
    }
    !data.iter().fold(!0u32, |c, b| table[((c ^ *b as u32) & 255) as usize] ^ (c >> 8))
}

enum Ev<'a> {
    Open(&'a str, &'a str),
    Close(&'a str),
    Text(String),
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn parse<'a>(xml: &'a str, mut f: impl FnMut(Ev<'a>)) -> Res<()> {
    let mut rest = xml;
    while let Some(i) = rest.find('<') {
        if i > 0 {
            f(Ev::Text(plain(&rest[..i])));
        }
        rest = &rest[i..];
        let skip = |end: &str| rest.find(end).map(|n| n + end.len()).ok_or(DAMAGED);
        if rest.starts_with("<!--") {
            rest = &rest[skip("-->")?..];
        } else if rest.starts_with("<![CDATA[") {
            let n = skip("]]>")?;
            f(Ev::Text(rest[9..n - 3].into()));
            rest = &rest[n..];
        } else if rest.starts_with("<?") || rest.starts_with("<!") {
            rest = &rest[skip(">")?..];
        } else {
            let mut quote = None;
            let end = rest.char_indices().find(|(_, c)| match quote {
                Some(q) => {
                    if *c == q {
                        quote = None;
                    }
                    false
                }
                None => {
                    if matches!(c, '"' | '\'') {
                        quote = Some(*c);
                    }
                    *c == '>'
                }
            }).ok_or(DAMAGED)?.0;
            let tag = &rest[1..end];
            rest = &rest[end + 1..];
            if let Some(name) = tag.strip_prefix('/') {
                f(Ev::Close(local(name.trim())));
                continue;
            }
            let (body, single) = tag.strip_suffix('/').map_or((tag, false), |t| (t, true));
            let (name, attrs) = body.split_once(char::is_whitespace).unwrap_or((body, ""));
            f(Ev::Open(local(name), attrs));
            if single {
                f(Ev::Close(local(name)));
            }
        }
    }
    Ok(())
}

fn attr(attrs: &str, key: &str) -> Option<String> {
    let mut rest = attrs;
    while let Some((name, after)) = rest.split_once('=') {
        let after = after.trim_start();
        let q = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (value, next) = after[1..].split_once(q)?;
        if local(name.trim()) == key {
            return Some(plain(value));
        }
        rest = next;
    }
    None
}

fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|n| *n < 12);
        let code = end.map_or("", |n| &rest[1..n]);
        let c = match code {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => code.strip_prefix('#').and_then(|n| match n.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok(),
                None => n.parse().ok(),
            }).and_then(char::from_u32),
        };
        match (c, end) {
            (Some(c), Some(n)) => {
                out.push(c);
                rest = &rest[n + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

#[derive(Clone, Debug, PartialEq)]
enum Look {
    Number(String),
    Date,
    Percent,
}

fn look(id: usize, code: &str) -> Look {
    if matches!(id, 14..=22 | 27..=36 | 45..=47 | 50..=58) {
        return Look::Date;
    }
    if matches!(id, 9 | 10) {
        return Look::Percent;
    }
    let mut bare = String::new();
    let mut it = code.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => { it.by_ref().find(|x| *x == '"'); }
            '[' => { it.by_ref().find(|x| *x == ']'); }
            '\\' | '_' | '*' => { it.next(); }
            c => bare.push(c.to_ascii_lowercase()),
        }
    }
    if bare.contains('%') {
        return Look::Percent;
    }
    if bare != "general" && !bare.contains(['0', '#']) && bare.contains(['d', 'y']) {
        return Look::Date;
    }
    Look::Number(code.into())
}

fn styled(v: f64, code: &str) -> String {
    let parts: Vec<&str> = code.split(';').collect();
    let part = parts[if v < 0.0 && parts.len() > 1 { 1 } else if v == 0.0 && parts.len() > 2 { 2 } else { 0 }];
    let (mut marks, mut words, mut fixed) = (vec![], String::new(), true);
    let mut it = part.chars();
    while let Some(c) = it.next() {
        let mut word = |w: char| {
            marks.push((w, false));
            words.push(w);
        };
        match c {
            '"' => it.by_ref().take_while(|x| *x != '"').for_each(&mut word),
            '\\' => it.next().into_iter().for_each(&mut word),
            '[' => { it.by_ref().find(|x| *x == ']'); }
            '_' | '*' => { it.next(); }
            '0' | '#' => marks.push((c, true)),
            '-' | ' ' | '/' | '(' | ')' | '+' | ':' | '$' => word(c),
            _ => fixed = false,
        }
    }
    let side = match words.trim().trim_end_matches('.').to_lowercase().as_str() {
        "dr" => " Dr",
        "cr" => " Cr",
        _ => "",
    };
    if !side.is_empty() {
        return number(v.abs()) + side;
    }
    let Some(first) = marks.iter().position(|m| m.1).filter(|_| fixed && v.fract() == 0.0 && v.abs() < 1e15) else { return number(v) };
    let mut digits = number(v.abs());
    let mut out = vec![];
    for (n, (c, slot)) in marks.iter().enumerate().rev() {
        if !slot {
            out.push(*c);
        } else if n == first {
            let rest = if digits.is_empty() && *c == '0' { "0".into() } else { std::mem::take(&mut digits) };
            out.extend(rest.chars().rev());
        } else {
            out.extend(digits.pop().or((*c == '0').then_some('0')));
        }
    }
    let text: String = out.into_iter().rev().collect();
    if v < 0.0 && !text.contains('-') { format!("-{text}") } else { text }
}

fn number(v: f64) -> String {
    let v: f64 = format!("{v:.14e}").parse().unwrap_or(v);
    if v == 0.0 { "0".into() } else { v.to_string() }
}

fn show(raw: &str, look: &Look, late: bool) -> String {
    let Ok(v) = raw.trim().parse::<f64>() else { return raw.into() };
    match look {
        Look::Percent => number(v * 100.0) + "%",
        Look::Date if (1.0..200_000.0).contains(&v) => {
            let base = if late { NaiveDate::from_ymd_opt(1904, 1, 1) } else { NaiveDate::from_ymd_opt(1899, 12, 30) };
            base.map(|b| money::show_date(b + Duration::days(v as i64))).unwrap_or_default()
        }
        Look::Date => number(v),
        Look::Number(code) => styled(v, code),
    }
}

fn column(cell: &str) -> Option<usize> {
    let letters = cell.bytes().take_while(u8::is_ascii_alphabetic);
    let n = letters.take(4).fold(0usize, |n, c| n * 26 + (c.to_ascii_uppercase() - b'A') as usize + 1);
    n.checked_sub(1)
}

fn workbook(b: &[u8]) -> Res<Vec<Page>> {
    let all = entries(b)?;
    let book = part(b, &all, "xl/workbook.xml")?.ok_or("This is not an Excel workbook. Choose an Excel file (.xlsx) or a CSV file (.csv)")?;
    let rels = part(b, &all, "xl/_rels/workbook.xml.rels")?.ok_or(DAMAGED)?;
    let (mut targets, mut sheets, mut late) = (HashMap::new(), vec![], false);
    parse(&rels, |e| if let Ev::Open("Relationship", a) = e {
        targets.insert(attr(a, "Id").unwrap_or_default(), attr(a, "Target").unwrap_or_default());
    })?;
    parse(&book, |e| match e {
        Ev::Open("sheet", a) if attr(a, "state").is_none_or(|s| s == "visible") => sheets.push((attr(a, "name").unwrap_or_default(), attr(a, "id").unwrap_or_default())),
        Ev::Open("workbookPr", a) => late = matches!(attr(a, "date1904").as_deref(), Some("1" | "true")),
        _ => {}
    })?;
    let looks = styles(&part(b, &all, "xl/styles.xml")?.unwrap_or_default())?;
    let shared = strings(&part(b, &all, "xl/sharedStrings.xml")?.unwrap_or_default())?;
    let mut out = vec![];
    for (name, id) in sheets {
        let Some(t) = targets.get(&id) else { return Err(DAMAGED.into()) };
        let at = t.strip_prefix('/').map_or_else(|| format!("xl/{t}"), Into::into);
        if at.to_lowercase().contains("chartsheets/") {
            continue;
        }
        let xml = part(b, &all, &at)?.ok_or(DAMAGED)?;
        out.push(Page { name, rows: rows(&xml, &shared, &looks, late)? });
    }
    Ok(out)
}

fn styles(xml: &str) -> Res<Vec<Look>> {
    let (mut codes, mut out, mut inside) = (HashMap::new(), vec![], false);
    parse(xml, |e| match e {
        Ev::Open("numFmt", a) => { codes.insert(attr(a, "numFmtId").unwrap_or_default(), attr(a, "formatCode").unwrap_or_default()); }
        Ev::Open("cellXfs", _) => inside = true,
        Ev::Close("cellXfs") => inside = false,
        Ev::Open("xf", a) if inside => {
            let id = attr(a, "numFmtId").unwrap_or_default();
            out.push(match codes.get(&id) {
                Some(code) => look(0, code),
                None => look(id.parse().unwrap_or(0), ""),
            });
        }
        _ => {}
    })?;
    Ok(out)
}

fn strings(xml: &str) -> Res<Vec<String>> {
    let (mut out, mut cur, mut on, mut guide) = (vec![], String::new(), false, false);
    parse(xml, |e| match e {
        Ev::Open("si", _) => cur.clear(),
        Ev::Close("si") => out.push(std::mem::take(&mut cur)),
        Ev::Open("rPh", _) => guide = true,
        Ev::Close("rPh") => guide = false,
        Ev::Open("t", _) => on = !guide,
        Ev::Close("t") => on = false,
        Ev::Text(t) if on => cur.push_str(&t),
        _ => {}
    })?;
    Ok(out)
}

fn rows(xml: &str, shared: &[String], looks: &[Look], late: bool) -> Res<Vec<Row>> {
    let mut out: Vec<Row> = vec![];
    let (mut kind, mut style, mut col, mut raw) = (String::new(), 0usize, 0usize, String::new());
    let (mut on, mut guide, mut next, mut lost) = (false, false, 0, false);
    let plain_look = Look::Number(String::new());
    let (mut formula, mut solved, mut merged) = (false, false, vec![]);
    parse(xml, |e| match e {
        Ev::Open("row", a) => {
            let no = attr(a, "r").and_then(|r| r.parse().ok()).unwrap_or_else(|| out.last().map_or(1, |r| r.no + 1));
            out.push(Row { no, cells: vec![] });
            next = 0;
        }
        Ev::Open("c", a) => {
            kind = attr(a, "t").unwrap_or_default();
            style = attr(a, "s").and_then(|s| s.parse().ok()).unwrap_or(0);
            col = attr(a, "r").and_then(|r| column(&r)).unwrap_or(next);
            next = col.saturating_add(1);
            raw.clear();
            (formula, solved) = (false, false);
        }
        Ev::Open("f", _) => formula = true,
        Ev::Open("mergeCell", a) => merged.extend(attr(a, "ref")),
        Ev::Open("rPh", _) => guide = true,
        Ev::Close("rPh") => guide = false,
        Ev::Open("v" | "t", _) => (on, solved) = (!guide, true),
        Ev::Close("v" | "t") => on = false,
        Ev::Text(t) if on => raw.push_str(&t),
        Ev::Close("c") if (!raw.is_empty() || formula && !solved) && col < MAX_COLS => {
            let text = match kind.as_str() {
                _ if raw.is_empty() => UNSOLVED.into(),
                "s" => raw.trim().parse::<usize>().ok().and_then(|n| shared.get(n)).cloned().unwrap_or_else(|| {
                    lost = true;
                    String::new()
                }),
                "str" | "inlineStr" | "e" => raw.clone(),
                "b" => if raw.trim() == "1" { "Yes" } else { "No" }.into(),
                "d" => NaiveDate::parse_from_str(raw.get(..10).unwrap_or(""), "%Y-%m-%d").map(money::show_date).unwrap_or_else(|_| raw.clone()),
                _ => show(&raw, looks.get(style).unwrap_or(&plain_look), late),
            };
            if let Some(r) = out.last_mut() {
                if r.cells.len() <= col {
                    r.cells.resize(col + 1, String::new());
                }
                r.cells[col] = text;
            }
        }
        _ => {}
    })?;
    if lost {
        return Err(DAMAGED.into());
    }
    for m in merged {
        let Some((a, b)) = m.split_once(':') else { continue };
        let line = |c: &str| c.trim_start_matches(|x: char| x.is_ascii_alphabetic()).parse::<usize>().ok();
        let (Some(left), Some(right), Some(top), Some(bottom)) = (column(a), column(b), line(a), line(b)) else { continue };
        let from = out.partition_point(|r| r.no < top);
        for r in out[from..].iter_mut().take_while(|r| r.no <= bottom) {
            for c in left..=right.min(MAX_COLS - 1) {
                if (r.no, c) != (top, left) {
                    if r.cells.len() <= c {
                        r.cells.resize(c + 1, String::new());
                    }
                    r.cells[c] = MERGED.into();
                }
            }
        }
    }
    Ok(tidy(out))
}

fn safe(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn write(pages: &[Page]) -> Res<Vec<u8>> {
    const TOP: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
    const MAIN: &str = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    const PKG: &str = "http://schemas.openxmlformats.org/package/2006";
    const KIND: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml";
    let (mut types, mut tabs, mut rels, mut files) = (String::new(), String::new(), String::new(), vec![]);
    for (n, p) in pages.iter().enumerate().map(|(n, p)| (n + 1, p)) {
        types += &format!("<Override PartName=\"/xl/worksheets/sheet{n}.xml\" ContentType=\"{KIND}.worksheet+xml\"/>");
        tabs += &format!("<sheet name=\"{}\" sheetId=\"{n}\" r:id=\"rId{n}\"/>", safe(&p.name));
        rels += &format!("<Relationship Id=\"rId{n}\" Type=\"{REL}/worksheet\" Target=\"worksheets/sheet{n}.xml\"/>");
        let wide = p.rows.iter().map(|r| r.cells.len()).max().unwrap_or(1).max(1);
        let cols: String = (0..wide).map(|c| {
            let w = p.rows.iter().filter_map(|r| r.cells.get(c)).map(|t| t.chars().count()).max().unwrap_or(0).clamp(10, 70) + 3;
            format!("<col min=\"{0}\" max=\"{0}\" width=\"{w}\" style=\"1\" customWidth=\"1\"/>", c + 1)
        }).collect();
        let body: String = p.rows.iter().map(|r| {
            let cells: String = r.cells.iter().map(|t| format!("<c s=\"{}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", if r.no == 1 { 2 } else { 1 }, safe(t))).collect();
            format!("<row r=\"{}\">{cells}</row>", r.no)
        }).collect();
        files.push((format!("xl/worksheets/sheet{n}.xml"), format!("{TOP}<worksheet {MAIN}><cols>{cols}</cols><sheetData>{body}</sheetData></worksheet>")));
    }
    let style = pages.len() + 1;
    files.insert(0, ("[Content_Types].xml".into(), format!("{TOP}<Types xmlns=\"{PKG}/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/xl/workbook.xml\" ContentType=\"{KIND}.sheet.main+xml\"/><Override PartName=\"/xl/styles.xml\" ContentType=\"{KIND}.styles+xml\"/>{types}</Types>")));
    files.push(("_rels/.rels".into(), format!("{TOP}<Relationships xmlns=\"{PKG}/relationships\"><Relationship Id=\"rId1\" Type=\"{REL}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>")));
    files.push(("xl/workbook.xml".into(), format!("{TOP}<workbook {MAIN} xmlns:r=\"{REL}\"><sheets>{tabs}</sheets></workbook>")));
    files.push(("xl/_rels/workbook.xml.rels".into(), format!("{TOP}<Relationships xmlns=\"{PKG}/relationships\">{rels}<Relationship Id=\"rId{style}\" Type=\"{REL}/styles\" Target=\"styles.xml\"/></Relationships>")));
    files.push(("xl/styles.xml".into(), format!("{TOP}<styleSheet {MAIN}><fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/></font></fonts><fills count=\"2\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill></fills><borders count=\"1\"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs><cellXfs count=\"3\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\"/><xf numFmtId=\"49\" fontId=\"0\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\"/><xf numFmtId=\"49\" fontId=\"1\" fillId=\"0\" borderId=\"0\" xfId=\"0\" applyNumberFormat=\"1\" applyFont=\"1\"/></cellXfs></styleSheet>")));
    zip(&files)
}

fn zip(files: &[(String, String)]) -> Res<Vec<u8>> {
    let (mut out, mut list) = (vec![], vec![]);
    for (name, body) in files {
        let at = u32::try_from(out.len()).map_err(e2s)?;
        let size = u32::try_from(body.len()).map_err(e2s)?;
        let mut head = vec![20, 0, 0, 8, 0, 0, 0, 0, 0x21, 0x5C];
        head.extend(crc(body.as_bytes()).to_le_bytes());
        head.extend(size.to_le_bytes());
        head.extend(size.to_le_bytes());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&head);
        out.extend(name.as_bytes());
        out.extend(body.as_bytes());
        list.extend(b"PK\x01\x02\x14\x00");
        list.extend(&head);
        list.extend([0; 10]);
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let at = u32::try_from(out.len()).map_err(e2s)?;
    let n = (files.len() as u16).to_le_bytes();
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(n);
    out.extend(n);
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_formats_keep_dates_percentages_and_dr_cr() {
        let see = |raw: &str, id: usize, code: &str| show(raw, &look(id, code), false);
        assert_eq!(see("46113", 14, ""), "01-04-2026");
        assert_eq!(see("46113.75", 0, "dd\\-mmm\\-yyyy"), "01-04-2026");
        assert_eq!(see("0.18", 9, ""), "18%");
        assert_eq!(see("0.025", 0, "0.0%"), "2.5%");
        assert_eq!(see("1500.5", 0, "\"\"0.00\" Dr\""), "1500.5 Dr");
        assert_eq!(see("-1500.5", 0, "0.00\" Dr\";0.00\" Cr\""), "1500.5 Cr");
        assert_eq!(see("0.1", 4, ""), "0.1");
        assert_eq!(see("1234.5600000000001", 0, "[Red]#,##0.00;\\-#,##0.00"), "1234.56");
        assert_eq!(see("9.87654321E9", 0, "General"), "9876543210");
        assert_eq!(see("-5", 0, "0.00"), "-5");
        assert_eq!(see("25", 0, "\"INV-\"0000"), "INV-0025");
        assert_eq!(see("25", 0, "\"CR-\"0000"), "CR-0025");
        assert_eq!(see("4012", 0, "000000"), "004012");
        assert_eq!(see("1234567", 0, "000\\-000"), "1234-567");
        assert_eq!(see("0", 0, "0\" Pcs\""), "0 Pcs");
        assert_eq!(see("-7", 0, "0;[Red]0"), "-7");
        assert_eq!(see("1500.5", 0, "0"), "1500.5");
        assert_eq!(see("1500", 0, "#,##0.00;(#,##0.00);\"-\""), "1500");
    }

    #[test]
    fn csv_reads_quotes_line_breaks_and_other_separators() {
        let r = csv("Name,Address\r\n\"Ram, Sons\",\"1 Road\nDelhi\"\r\n\r\nSay \"\"hi\"\",x\r\n").unwrap();
        assert_eq!(r[1], Row { no: 2, cells: vec!["Ram, Sons".into(), "1 Road\nDelhi".into()] });
        assert_eq!(r[2].no, 4);
        assert!(csv("a,b\n\"x,1\ny,2\n").unwrap_err().starts_with("Row 2"));
        assert_eq!(decode(b"Ravi\x92s"), "Ravi\u{2019}s");
        assert_eq!(csv("a;b\n1,5;2\n3;4").unwrap()[2].cells, ["3", "4"]);
        assert_eq!(csv("a;b;c\n1;2;3").unwrap()[1].cells, ["1", "2", "3"]);
        assert_eq!(decode(b"Caf\xE9"), "Caf\u{e9}");
    }

    #[test]
    fn xml_reads_shared_text_prefixes_and_sparse_cells() {
        let s = strings("<x:sst><x:si><x:t>A &amp; B</x:t></x:si><x:si><x:r><x:t>Ra</x:t></x:r><x:r><x:t xml:space='preserve'>vi &#8377;</x:t></x:r><x:rPh><x:t>no</x:t></x:rPh></x:si></x:sst>").unwrap();
        assert_eq!(s, ["A & B", "Ravi \u{20b9}"]);
        let xml = "<sheetData><row r=\"3\"><c r=\"B3\" t=\"s\"><v>1</v></c><c r=\"D3\"><f>1&gt;0</f><v>7</v></c></row><row r=\"4\"/><row r=\"9\"><c t=\"inlineStr\"><is><t>x</t></is></c><c t=\"e\"><v>#N/A</v></c></row></sheetData>";
        let r = rows(xml, &s, &[], false).unwrap();
        assert_eq!(r[0], Row { no: 3, cells: vec!["".into(), "Ravi \u{20b9}".into(), "".into(), "7".into()] });
        assert_eq!(r[1], Row { no: 9, cells: vec!["x".into(), "#N/A".into()] });
        let xml = "<row r='1'><c r='A1'><v>1</v></c></row><row r='2'><c r='A2'><f>B1</f></c><c r='B2' t='str'><f>C1</f><v></v></c></row><row r='3'><c r='B3'><v>2</v></c></row><mergeCells><mergeCell ref='A2:A3'/></mergeCells>";
        assert_eq!(rows(xml, &[], &[], false).unwrap()[1..].iter().map(|r| r.cells.clone()).collect::<Vec<_>>(), [vec![UNSOLVED.to_string()], vec![MERGED.into(), "2".into()]]);
        assert!(rows("<row><c t=\"s\"><v>9</v></c></row>", &s, &[], false).is_err());
    }

    #[test]
    fn a_written_workbook_reads_back_and_damage_is_noticed() {
        let page = Page { name: "A&B".into(), rows: vec![Row { no: 1, cells: vec!["HSN".into(), "<x>".into()] }, Row { no: 2, cells: vec!["0401".into(), "1/2".into()] }] };
        let mut b = write(&[page.clone(), Page { name: "Help".into(), rows: vec![] }]).unwrap();
        let back = workbook(&b).unwrap();
        assert_eq!((back.len(), &back[0].name, &back[0].rows), (2, &page.name, &page.rows));
        for n in (0..b.len()).step_by(7) {
            let _ = workbook(&b[..n]);
            let mut c = b.clone();
            c[n] ^= 0x55;
            let _ = workbook(&c);
        }
        let at = b.windows(4).position(|w| w == b"0401").unwrap();
        b[at] = b'9';
        assert_eq!(workbook(&b).unwrap_err(), DAMAGED);
    }
}
