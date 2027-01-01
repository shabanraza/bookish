use chrono::{Datelike, NaiveDate};

fn parse_scaled(text: &str, places: u32) -> Result<i64, String> {
    let bad = || format!("\"{}\" is not a valid number", text.trim());
    let clean: String = text.trim().replace(',', "");
    if clean.is_empty() {
        return Ok(0);
    }
    let (neg, digits) = match clean.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, clean.as_str()),
    };
    let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
    if (whole.is_empty() && frac.is_empty())
        || !whole.chars().chain(frac.chars()).all(|c| c.is_ascii_digit())
    {
        return Err(bad());
    }
    if frac.len() > places as usize {
        return Err(format!("Use at most {places} decimal places in \"{}\"", text.trim()));
    }
    let scale = 10i64.pow(places);
    let w: i64 = if whole.is_empty() { 0 } else { whole.parse().map_err(|_| bad())? };
    let padded = format!("{frac:0<width$}", width = places as usize);
    let f: i64 = if padded.is_empty() { 0 } else { padded.parse().map_err(|_| bad())? };
    let v = w.checked_mul(scale).and_then(|x| x.checked_add(f)).ok_or_else(bad)?;
    if v > 1_000_000_000_000_000 {
        return Err("That number is too large".into());
    }
    Ok(if neg { -v } else { v })
}

pub fn parse_money(text: &str) -> Result<i64, String> {
    parse_scaled(text, 2)
}

pub fn parse_qty(text: &str) -> Result<i64, String> {
    parse_scaled(text, 3)
}

pub fn parse_pct(text: &str) -> Result<i64, String> {
    let v = parse_scaled(text.trim().trim_end_matches('%'), 2)?;
    if (0..=10_000).contains(&v) {
        Ok(v)
    } else {
        Err("A percentage must be between 0 and 100".into())
    }
}

pub fn group_indian(n: u64) -> String {
    let s = n.to_string();
    if s.len() <= 3 {
        return s;
    }
    let (head, tail) = s.split_at(s.len() - 3);
    let mut parts = Vec::new();
    let mut end = head.len();
    while end > 0 {
        let start = end.saturating_sub(2);
        parts.push(&head[start..end]);
        end = start;
    }
    parts.reverse();
    format!("{},{}", parts.join(","), tail)
}

pub fn money(v: i64) -> String {
    let a = v.unsigned_abs();
    format!("{}{}.{:02}", if v < 0 { "-" } else { "" }, group_indian(a / 100), a % 100)
}

pub fn money_blank(v: i64) -> String {
    if v == 0 { String::new() } else { money(v) }
}

pub fn drcr(v: i64) -> String {
    match v {
        0 => "0.00".into(),
        v if v > 0 => format!("{} Dr", money(v)),
        v => format!("{} Cr", money(-v)),
    }
}

pub fn plain(v: i64, places: u32) -> String {
    let scale = 10u64.pow(places);
    let a = v.unsigned_abs();
    let mut s = format!("{}{}", if v < 0 { "-" } else { "" }, a / scale);
    let f = a % scale;
    if f > 0 {
        let frac = format!("{f:0>width$}", width = places as usize);
        s.push('.');
        s.push_str(frac.trim_end_matches('0'));
    }
    s
}

pub fn qty(v: i64) -> String {
    plain(v, 3)
}

pub fn pct(v: i64) -> String {
    plain(v, 2)
}

pub const TOO_LARGE: i64 = 1_000_000_000_000_000;

pub fn mul_div(a: i64, b: i64, d: i64) -> i64 {
    ratio(a as i128, b as i128, d as i128).clamp(-(TOO_LARGE as i128), TOO_LARGE as i128) as i64
}

pub fn ratio(a: i128, b: i128, d: i128) -> i128 {
    if d == 0 {
        return 0;
    }
    let n = a * b;
    let (n, d) = if d < 0 { (-n, -d) } else { (n, d) };
    if n >= 0 { (2 * n + d) / (2 * d) } else { -((-2 * n + d) / (2 * d)) }
}

pub const FINE: i64 = 1_000_000;

pub fn fine(q: i64, x: i64) -> i128 {
    q as i128 * FINE as i128 + x as i128
}

pub fn whole(fine: i128) -> i64 {
    ratio(fine, 1, FINE as i128) as i64
}

pub fn parse_date(text: &str) -> Result<NaiveDate, String> {
    let t = text.trim().replace(['/', '.'], "-");
    NaiveDate::parse_from_str(&t, "%d-%m-%Y")
        .ok()
        .filter(|d| (1990..2100).contains(&d.year()))
        .ok_or_else(|| format!("\"{}\" is not a valid date. Use DD-MM-YYYY", text.trim()))
}

pub fn show_date(d: NaiveDate) -> String {
    d.format("%d-%m-%Y").to_string()
}

pub fn iso(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn from_iso(s: &str) -> NaiveDate {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap_or_default()
}

pub fn fy_start(d: NaiveDate) -> NaiveDate {
    let y = if d.month() >= 4 { d.year() } else { d.year() - 1 };
    NaiveDate::from_ymd_opt(y, 4, 1).unwrap_or(d)
}

pub fn fy_end(d: NaiveDate) -> NaiveDate {
    NaiveDate::from_ymd_opt(fy_start(d).year() + 1, 3, 31).unwrap_or(d)
}

pub fn fy_label(d: NaiveDate) -> String {
    let y = fy_start(d).year();
    format!("{y}-{:02}", (y + 1) % 100)
}

pub fn in_words(v: i64) -> String {
    const ONES: [&str; 20] = [
        "", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten", "Eleven",
        "Twelve", "Thirteen", "Fourteen", "Fifteen", "Sixteen", "Seventeen", "Eighteen", "Nineteen",
    ];
    const TENS: [&str; 10] =
        ["", "", "Twenty", "Thirty", "Forty", "Fifty", "Sixty", "Seventy", "Eighty", "Ninety"];
    fn go(n: u64, out: &mut Vec<String>) {
        for (size, name) in [(10_000_000, "Crore"), (100_000, "Lakh"), (1_000, "Thousand"), (100, "Hundred")] {
            if n >= size {
                go(n / size, out);
                out.push(name.into());
                return go(n % size, out);
            }
        }
        if n >= 20 {
            out.push(TENS[(n / 10) as usize].into());
            go(n % 10, out);
        } else if n > 0 {
            out.push(ONES[n as usize].into());
        }
    }
    let a = v.unsigned_abs();
    let mut w = Vec::new();
    go(a / 100, &mut w);
    if w.is_empty() {
        w.push("Zero".into());
    }
    let mut s = format!("Rupees {}", w.join(" "));
    if a % 100 > 0 {
        let mut p = Vec::new();
        go(a % 100, &mut p);
        s.push_str(&format!(" and {} Paise", p.join(" ")));
    }
    s + " Only"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats_exactly() {
        assert_eq!(parse_money("1,23,456.7"), Ok(12_345_670));
        assert_eq!(money(12_345_670), "1,23,456.70");
        assert_eq!(money(-5), "-0.05");
        assert_eq!(parse_qty("2.125"), Ok(2125));
        assert_eq!(qty(2500), "2.5");
        for bad in ["1.234", "abc", "1.2.3", "-", ".", "99999999999999999999"] {
            assert!(parse_money(bad).is_err(), "{bad}");
        }
        assert!(parse_pct("101").is_err());
    }

    #[test]
    fn rounds_half_away_from_zero() {
        assert_eq!(mul_div(5, 1, 2), 3);
        assert_eq!(mul_div(-5, 1, 2), -3);
        assert_eq!(mul_div(10, 1, 3), 3);
    }

    #[test]
    fn words_and_years() {
        assert_eq!(
            in_words(12_345_650),
            "Rupees One Lakh Twenty Three Thousand Four Hundred Fifty Six and Fifty Paise Only"
        );
        assert_eq!(fy_label(from_iso("2027-03-31")), "2026-27");
        assert_eq!(fy_label(from_iso("2027-04-01")), "2027-28");
        assert!(parse_date("31-02-2026").is_err());
    }
}
