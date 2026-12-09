//! CSV export and import. Import understands mrtimer's own format plus the
//! common column names used by Toggl, Clockify and Harvest exports.

use crate::model::{self, Data, Entry, Kind, local_ts, new_id, now_ms};
use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime, Timelike};
use std::path::Path;

const HEADER: [&str; 12] =
    ["date", "start", "end", "hours", "project", "client", "type", "note", "rate", "currency", "amount", "paid"];

pub fn export(d: &Data, path: &Path, range: Option<(i64, i64)>) -> Result<usize, String> {
    let mut w = csv::Writer::from_path(path).map_err(|e| e.to_string())?;
    w.write_record(HEADER).map_err(|e| e.to_string())?;
    let now = model::now_s();
    let mut n = 0;
    for e in d.live_entries() {
        if let Some((a, b)) = range
            && (e.end_or(now) <= a || e.start >= b) {
                continue;
            }
        let s = model::to_local(e.start);
        let en = model::to_local(e.end_or(now));
        let p = d.project(&e.project);
        let hours = e.secs(now) as f64 / 3600.0;
        let rate = p.map(|p| p.rate).unwrap_or(0.0);
        let amount = if e.kind == Kind::Work { hours * rate } else { 0.0 };
        w.write_record([
            s.format("%Y-%m-%d").to_string(),
            s.format("%H:%M").to_string(),
            if en.date_naive() != s.date_naive() {
                en.format("%Y-%m-%d %H:%M").to_string()
            } else {
                en.format("%H:%M").to_string()
            },
            format!("{hours:.2}"),
            p.map(|p| p.name.clone()).unwrap_or_default(),
            p.map(|p| p.client.clone()).unwrap_or_default(),
            if e.kind == Kind::Work { "work" } else { "break" }.into(),
            e.note.clone(),
            format!("{rate:.2}"),
            p.map(|p| d.currency_of(p).to_owned()).unwrap_or_default(),
            format!("{amount:.2}"),
            if e.paid { "yes" } else { "no" }.into(),
        ])
        .map_err(|e| e.to_string())?;
        n += 1;
    }
    w.flush().map_err(|e| e.to_string())?;
    Ok(n)
}

pub struct ImportReport {
    pub added: usize,
    pub skipped_dupes: usize,
    pub bad_rows: usize,
    pub new_projects: usize,
}

fn col(headers: &csv::StringRecord, names: &[&str]) -> Option<usize> {
    headers.iter().position(|h| {
        let h = h.trim().trim_start_matches('\u{feff}').to_lowercase();
        names.iter().any(|n| h == *n)
    })
}

fn parse_date(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    for f in ["%Y-%m-%d", "%d/%m/%Y", "%m/%d/%Y", "%d.%m.%Y", "%Y/%m/%d"] {
        if let Ok(d) = NaiveDate::parse_from_str(s, f) {
            return Some(d);
        }
    }
    None
}

/// Parse "HH:MM", "YYYY-MM-DD HH:MM", RFC3339 etc. relative to a base date.
fn parse_dt(s: &str, base: Option<NaiveDate>) -> Option<i64> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(t) = chrono::DateTime::parse_from_rfc3339(s) {
        return Some(t.timestamp());
    }
    for f in ["%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M", "%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M"] {
        if let Ok(t) = NaiveDateTime::parse_from_str(s, f) {
            return Some(local_ts(t.date(), t.hour(), t.minute()));
        }
    }
    let t: NaiveTime = NaiveTime::parse_from_str(s, "%H:%M:%S").ok().or_else(|| crate::timefmt::parse_time(s))?;
    let d = base?;
    Some(local_ts(d, t.hour(), t.minute()))
}

pub fn import(d: &mut Data, path: &Path) -> Result<ImportReport, String> {
    let mut r = csv::ReaderBuilder::new().flexible(true).from_path(path).map_err(|e| e.to_string())?;
    let h = r.headers().map_err(|e| e.to_string())?.clone();
    let c_date = col(&h, &["date", "start date", "day"]);
    let c_end_date = col(&h, &["end date"]);
    let c_start = col(&h, &["start", "start time", "started at", "from"]);
    let c_end = col(&h, &["end", "end time", "stopped at", "to"]);
    let c_dur = col(&h, &["hours", "duration", "duration (h)", "time (h)", "duration (decimal)"]);
    let c_proj = col(&h, &["project", "project name"]);
    let c_client = col(&h, &["client", "client name"]);
    let c_kind = col(&h, &["type", "kind"]);
    let c_note = col(&h, &["note", "notes", "description", "task"]);
    let c_rate = col(&h, &["rate", "hourly rate", "billable rate"]);
    let c_cur = col(&h, &["currency"]);
    let c_paid = col(&h, &["paid", "invoiced", "billed"]);
    if c_start.is_none() && c_dur.is_none() {
        return Err("CSV needs at least a start or duration column".into());
    }

    let mut rep = ImportReport { added: 0, skipped_dupes: 0, bad_rows: 0, new_projects: 0 };
    let get = |rec: &csv::StringRecord, c: Option<usize>| c.and_then(|i| rec.get(i)).unwrap_or("").trim().to_string();

    for rec in r.records() {
        let Ok(rec) = rec else {
            rep.bad_rows += 1;
            continue;
        };
        let date = parse_date(&get(&rec, c_date));
        let start = parse_dt(&get(&rec, c_start), date).or_else(|| date.map(|d| local_ts(d, 9, 0)));
        let Some(start) = start else {
            rep.bad_rows += 1;
            continue;
        };
        let end_base = parse_date(&get(&rec, c_end_date)).or(date);
        let mut end = parse_dt(&get(&rec, c_end), end_base);
        if end.is_none() {
            let dur = get(&rec, c_dur);
            end = crate::timefmt::parse_duration(&dur)
                .or_else(|| dur.parse::<f64>().ok().map(|h| (h * 3600.0) as i64))
                .map(|s| start + s);
        }
        let Some(mut end) = end else {
            rep.bad_rows += 1;
            continue;
        };
        if end < start {
            end += Duration::days(1).num_seconds(); // crossed midnight
        }

        let kind = if get(&rec, c_kind).to_lowercase().starts_with("break") { Kind::Break } else { Kind::Work };
        let pname = get(&rec, c_proj);
        let project = if pname.is_empty() || kind == Kind::Break {
            None
        } else if let Some(p) = d.find_project_by_name(&pname) {
            Some(p.id.clone())
        } else {
            let id = d.add_project(&pname);
            let client = get(&rec, c_client);
            let rate = get(&rec, c_rate).parse::<f64>().unwrap_or(0.0);
            let cur = get(&rec, c_cur);
            let default = d.prefs.currency.clone();
            if let Some(p) = d.project_mut(&id) {
                p.client = client;
                p.rate = rate;
                if cur != default {
                    p.currency = cur;
                }
            }
            rep.new_projects += 1;
            Some(id)
        };

        if d.live_entries().any(|e| e.start == start && e.end == Some(end) && e.project == project) {
            rep.skipped_dupes += 1;
            continue;
        }
        let paid = matches!(get(&rec, c_paid).to_lowercase().as_str(), "yes" | "true" | "1" | "paid");
        d.entries.push(Entry {
            id: new_id(),
            kind,
            project,
            start,
            end: Some(end),
            note: get(&rec, c_note),
            paid,
            updated: now_ms(),
            deleted: false,
        });
        rep.added += 1;
    }
    d.normalize();
    Ok(rep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let dir = std::env::temp_dir().join(format!("mrtimer-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("x.csv");
        let mut d = Data::default();
        let pid = d.add_project("Alpha");
        d.project_mut(&pid).unwrap().rate = 50.0;
        let day = NaiveDate::from_ymd_opt(2026, 3, 2).unwrap();
        d.entries.push(Entry {
            id: new_id(),
            kind: Kind::Work,
            project: Some(pid),
            start: local_ts(day, 9, 0),
            end: Some(local_ts(day, 10, 30)),
            note: "hello, \"world\"".into(),
            paid: true,
            updated: 1,
            deleted: false,
        });
        assert_eq!(export(&d, &p, None).unwrap(), 1);

        let mut fresh = Data::default();
        let rep = import(&mut fresh, &p).unwrap();
        assert_eq!(rep.added, 1);
        assert_eq!(rep.new_projects, 1);
        let e = &fresh.entries[0];
        assert_eq!(e.secs(0), 5400);
        assert!(e.paid);
        assert_eq!(e.note, "hello, \"world\"");
        assert_eq!(fresh.projects[0].rate, 50.0);

        // Importing again into the same data is a no-op.
        let rep = import(&mut fresh, &p).unwrap();
        assert_eq!((rep.added, rep.skipped_dupes), (0, 1));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn toggl_style() {
        let dir = std::env::temp_dir().join(format!("mrtimer-test-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("t.csv");
        std::fs::write(
            &p,
            "Project,Description,Start date,Start time,End date,End time,Duration\n\
             Site,Fix nav,2026-03-02,22:00:00,2026-03-03,01:15:00,03:15:00\n",
        )
        .unwrap();
        let mut d = Data::default();
        let rep = import(&mut d, &p).unwrap();
        assert_eq!(rep.added, 1);
        assert_eq!(d.entries[0].secs(0), 3 * 3600 + 15 * 60);
        std::fs::remove_dir_all(dir).ok();
    }
}
