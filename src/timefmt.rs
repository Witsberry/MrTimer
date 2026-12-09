//! Lenient parsing and compact formatting of times and durations.

use chrono::NaiveTime;

/// `3725` -> `1:02`
pub fn hm(secs: i64) -> String {
    let s = secs.max(0);
    format!("{}:{:02}", s / 3600, (s % 3600) / 60)
}

/// `3725` -> `1:02:05`
pub fn hms(secs: i64) -> String {
    let s = secs.max(0);
    format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

/// Signed `+1:05` / `−0:30`.
pub fn signed_hm(secs: i64) -> String {
    let sign = if secs < 0 { "−" } else { "+" };
    format!("{sign}{}", hm(secs.abs()))
}

/// Human friendly: `45m`, `2h`, `7h 30m`.
pub fn human(secs: i64) -> String {
    let m = secs.max(0) / 60;
    match (m / 60, m % 60) {
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

pub fn clock(t: NaiveTime, h24: bool) -> String {
    if h24 { t.format("%H:%M").to_string() } else { t.format("%-I:%M %p").to_string() }
}

pub fn money(v: f64, cur: &str) -> String {
    let neg = v < 0.0;
    let cents = (v.abs() * 100.0).round() as i64;
    let whole = (cents / 100).to_string();
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{}{cur}{grouped}.{:02}", if neg && cents > 0 { "-" } else { "" }, cents % 100)
}

/// Accepts `9`, `930`, `0930`, `9:30`, `9.30`, `9h30`, `2pm`, `2:15 pm`, `14:05`.
pub fn parse_time(s: &str) -> Option<NaiveTime> {
    let s = s.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    let (body, pm, am) = if let Some(b) = s.strip_suffix("pm").or_else(|| s.strip_suffix('p')) {
        (b.trim().to_string(), true, false)
    } else if let Some(b) = s.strip_suffix("am").or_else(|| s.strip_suffix('a')) {
        (b.trim().to_string(), false, true)
    } else {
        (s.clone(), false, false)
    };
    let (mut h, m): (u32, u32) = if let Some((a, b)) = body.split_once([':', '.', 'h']) {
        (a.trim().parse().ok()?, if b.trim().is_empty() { 0 } else { b.trim().parse().ok()? })
    } else {
        if !body.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        match body.len() {
            1 | 2 => (body.parse().ok()?, 0),
            3 => (body[..1].parse().ok()?, body[1..].parse().ok()?),
            4 => (body[..2].parse().ok()?, body[2..].parse().ok()?),
            _ => return None,
        }
    };
    if pm && h < 12 {
        h += 12;
    }
    if am && h == 12 {
        h = 0;
    }
    NaiveTime::from_hms_opt(h, m, 0)
}

/// Accepts `1:30`, `1h30`, `1h 30m`, `90m`, `1.5`, `1.5h`, `45` (minutes if > 12).
/// Never negative, never more than 1000 hours, so callers can add the
/// result to a timestamp without overflow.
pub fn parse_duration(s: &str) -> Option<i64> {
    const MAX: f64 = 1000.0 * 3600.0;
    let s = s.trim().to_lowercase().replace(' ', "").replace(',', ".");
    if s.is_empty() || s.starts_with('-') {
        return None;
    }
    let num = |x: &str| x.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0);
    let secs = if let Some((h, m)) = s.split_once(':') {
        let (m, sec) = match m.split_once(':') {
            Some((m, sec)) => (m, num(sec).filter(|v| *v < 60.0)?),
            None => (m, 0.0),
        };
        num(h)?.trunc() * 3600.0 + num(m).filter(|v| *v < 60.0)?.trunc() * 60.0 + sec.trunc()
    } else if let Some((h, rest)) = s.split_once('h') {
        let m = rest.trim_end_matches("in").trim_end_matches('m');
        num(h)? * 3600.0 + if m.is_empty() { 0.0 } else { num(m)? * 60.0 }
    } else if let Some(m) = s.strip_suffix("min").or_else(|| s.strip_suffix('m')) {
        num(m)? * 60.0
    } else {
        let v = num(&s)?;
        if v > 12.0 { v * 60.0 } else { v * 3600.0 }
    };
    (secs <= MAX).then_some(secs.round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(h: u32, m: u32) -> Option<NaiveTime> {
        NaiveTime::from_hms_opt(h, m, 0)
    }

    #[test]
    fn times() {
        assert_eq!(parse_time("9"), t(9, 0));
        assert_eq!(parse_time("930"), t(9, 30));
        assert_eq!(parse_time("1745"), t(17, 45));
        assert_eq!(parse_time("9:05"), t(9, 5));
        assert_eq!(parse_time("2pm"), t(14, 0));
        assert_eq!(parse_time("2:15 PM"), t(14, 15));
        assert_eq!(parse_time("12am"), t(0, 0));
        assert_eq!(parse_time("12pm"), t(12, 0));
        assert_eq!(parse_time("9h30"), t(9, 30));
        assert_eq!(parse_time("25:00"), None);
        assert_eq!(parse_time("abc"), None);
    }

    #[test]
    fn durations() {
        assert_eq!(parse_duration("1:30"), Some(5400));
        assert_eq!(parse_duration("1h30"), Some(5400));
        assert_eq!(parse_duration("1h 30m"), Some(5400));
        assert_eq!(parse_duration("90m"), Some(5400));
        assert_eq!(parse_duration("1.5"), Some(5400));
        assert_eq!(parse_duration("45"), Some(2700));
    }

    #[test]
    fn formatting() {
        assert_eq!(hm(3725), "1:02");
        assert_eq!(hms(3725), "1:02:05");
        assert_eq!(human(5400), "1h 30m");
        assert_eq!(money(1234567.891, "$"), "$1,234,567.89");
        assert_eq!(signed_hm(-1800), "−0:30");
    }

    #[test]
    fn durations_are_bounded() {
        assert_eq!(parse_duration("1:30"), Some(5400));
        assert_eq!(parse_duration("01:30:00"), Some(5400));
        assert_eq!(parse_duration("1,5"), Some(5400));
        assert_eq!(parse_duration("90min"), Some(5400));
        for bad in ["inf", "NaN", "1e16", "-1h", "-5", "1:75", "1:-30", "9999999999999999:0", "1001h"] {
            assert_eq!(parse_duration(bad), None, "{bad}");
        }
        assert_eq!(money(-0.001, "$"), "$0.00");
        assert_eq!(money(-5.0, "€"), "-€5.00");
    }
}
