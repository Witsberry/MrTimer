//! Data model. Every record carries an `updated` stamp (ms) and a `deleted`
//! tombstone so two copies of the data can be merged record-by-record
//! (last writer wins). This is what makes Drive sync conflict-free.

use chrono::{DateTime, Datelike, Duration, Local, NaiveDate, TimeZone, Weekday};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub type Id = String;

/// A currency is a short symbol or code (€, LKR, CHF). Strip anything that
/// could break HTML, XML or CSV output and cap the length.
pub fn clean_currency(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !matches!(c, '<' | '>' | '&' | '"' | '\'' | '=' | '`'))
        .take(8)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn now_s() -> i64 {
    chrono::Utc::now().timestamp()
}

pub fn new_id() -> Id {
    let mut b = [0u8; 8];
    if getrandom::fill(&mut b).is_err() {
        b = now_ms().to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Project {
    pub id: Id,
    pub name: String,
    #[serde(default)]
    pub client: String,
    pub color: [u8; 3],
    /// Hourly rate. 0 = not billable.
    #[serde(default)]
    pub rate: f64,
    /// Currency symbol or code for this project's rate ("€", "LKR").
    /// Empty: the default currency from preferences.
    #[serde(default)]
    pub currency: String,
    /// Billing details for invoices: client's address, email, tax ID.
    #[serde(default)]
    pub bill_to: String,
    /// Take work screenshots while the timer runs on this project.
    #[serde(default)]
    pub screenshots: bool,
    /// Emails (comma separated) the project's screenshot folder is shared with.
    #[serde(default)]
    pub share_with: String,
    #[serde(default)]
    pub archived: bool,
    pub updated: i64,
    #[serde(default)]
    pub deleted: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Work,
    Break,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: Id,
    pub kind: Kind,
    #[serde(default)]
    pub project: Option<Id>,
    /// Unix seconds.
    pub start: i64,
    /// Unix seconds. `None` while running.
    pub end: Option<i64>,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub paid: bool,
    pub updated: i64,
    #[serde(default)]
    pub deleted: bool,
}

impl Entry {
    pub fn end_or(&self, now: i64) -> i64 {
        self.end.unwrap_or(now).max(self.start)
    }
    pub fn secs(&self, now: i64) -> i64 {
        self.end_or(now) - self.start
    }
    /// Seconds of this entry that fall inside [a, b).
    pub fn secs_in(&self, a: i64, b: i64, now: i64) -> i64 {
        (self.end_or(now).min(b) - self.start.max(a)).max(0)
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub enum AbsenceKind {
    Leave,
    Sick,
    Holiday,
}

impl AbsenceKind {
    pub fn label(self) -> &'static str {
        match self {
            AbsenceKind::Leave => "Leave",
            AbsenceKind::Sick => "Sick",
            AbsenceKind::Holiday => "Holiday",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Absence {
    pub id: Id,
    pub date: NaiveDate,
    pub kind: AbsenceKind,
    #[serde(default)]
    pub half: bool,
    /// e.g. public holiday name.
    #[serde(default)]
    pub name: String,
    pub updated: i64,
    #[serde(default)]
    pub deleted: bool,
}

/// Preferences that travel with the data (synced).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Prefs {
    /// Target hours Mon..Sun.
    pub schedule: [f32; 7],
    pub currency: String,
    pub week_starts_monday: bool,
    /// Paid leave days per calendar year.
    pub vacation_days: f32,
    /// ISO country code for public holiday import, e.g. "DE".
    pub country: String,
    /// Business details printed on invoices.
    pub invoice: InvoiceProfile,
    pub updated: i64,
}

pub const MAX_TERMS_DAYS: u32 = 3650;
pub const MAX_INVOICE_NUMBER: u32 = 99_999_999;
/// A 1 MB image as base64.
pub const MAX_LOGO_BYTES: usize = 1 << 20;
const MAX_LOGO_B64: usize = MAX_LOGO_BYTES / 3 * 4 + 8;

/// The sender side of an invoice. Synced with the other preferences, so
/// every device numbers invoices from the same sequence.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct InvoiceProfile {
    pub business: String,
    /// Address, one item per line.
    pub address: String,
    pub email: String,
    pub phone: String,
    pub tax_id: String,
    /// Bank or payment instructions.
    pub payment: String,
    /// Printed at the bottom of every invoice.
    pub footer: String,
    pub prefix: String,
    pub next_number: u32,
    /// Days until due.
    pub terms_days: u32,
    pub tax_label: String,
    /// Percent, 0 = no tax line.
    pub tax_rate: f64,
    /// PNG or JPEG, base64. Small: the file picker refuses big images.
    pub logo: String,
}

impl Default for InvoiceProfile {
    fn default() -> Self {
        Self {
            business: String::new(),
            address: String::new(),
            email: String::new(),
            phone: String::new(),
            tax_id: String::new(),
            payment: String::new(),
            footer: "Thank you for your business.".into(),
            prefix: "INV-".into(),
            next_number: 1,
            terms_days: 14,
            tax_label: "Tax".into(),
            tax_rate: 0.0,
            logo: String::new(),
        }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            schedule: [8.0, 8.0, 8.0, 8.0, 8.0, 0.0, 0.0],
            currency: "$".into(),
            week_starts_monday: true,
            vacation_days: 25.0,
            country: String::new(),
            invoice: InvoiceProfile::default(),
            updated: 0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Data {
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub entries: Vec<Entry>,
    #[serde(default)]
    pub absences: Vec<Absence>,
    #[serde(default)]
    pub prefs: Prefs,
}

pub const PALETTE: [[u8; 3]; 12] = [
    [94, 156, 255],  // blue
    [255, 122, 69],  // orange
    [72, 199, 142],  // green
    [236, 94, 120],  // rose
    [181, 132, 255], // violet
    [240, 190, 70],  // amber
    [64, 196, 214],  // cyan
    [160, 200, 80],  // lime
    [222, 120, 200], // pink
    [140, 150, 170], // slate
    [210, 150, 100], // tan
    [110, 120, 255], // indigo
];

/// Does `x` win over `cur`? Newer stamp wins; on a tie the larger
/// serialized form wins, so every device picks the same copy.
fn wins<T: Serialize>(x: &T, cur: &T, upd: &impl Fn(&T) -> i64) -> bool {
    match upd(x).cmp(&upd(cur)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => serde_json::to_string(x).ok() > serde_json::to_string(cur).ok(),
    }
}

fn merge_vec<T: Clone + Serialize>(a: &mut Vec<T>, b: &[T], id: impl Fn(&T) -> &str, upd: impl Fn(&T) -> i64) {
    let mut idx: HashMap<String, usize> = a.iter().enumerate().map(|(i, x)| (id(x).to_owned(), i)).collect();
    for x in b {
        match idx.get(id(x)) {
            Some(&i) => {
                if wins(x, &a[i], &upd) {
                    a[i] = x.clone();
                }
            }
            None => {
                idx.insert(id(x).to_owned(), a.len());
                a.push(x.clone());
            }
        }
    }
}

impl Data {
    /// Merge `other` into `self`. Commutative and idempotent per record.
    pub fn merge(&mut self, other: &Data) {
        // A stamp from the future (wrong clock, crafted file) would beat every
        // later edit forever; treat it as "now".
        let mut other = other.clone();
        other.clamp_future(now_ms() + 5 * 60_000);
        merge_vec(&mut self.projects, &other.projects, |x| &x.id, |x| x.updated);
        merge_vec(&mut self.entries, &other.entries, |x| &x.id, |x| x.updated);
        merge_vec(&mut self.absences, &other.absences, |x| &x.id, |x| x.updated);
        if wins(&other.prefs, &self.prefs, &|p: &Prefs| p.updated) {
            self.prefs = other.prefs.clone();
        }
        self.normalize();
    }

    /// Caps every `updated` stamp at `max`.
    pub fn clamp_future(&mut self, max: i64) {
        let now = now_ms();
        let fix = |u: &mut i64| {
            if *u > max {
                *u = now;
            }
        };
        self.projects.iter_mut().for_each(|x| fix(&mut x.updated));
        self.entries.iter_mut().for_each(|x| fix(&mut x.updated));
        self.absences.iter_mut().for_each(|x| fix(&mut x.updated));
        fix(&mut self.prefs.updated);
    }

    /// Restore from a backup: merge, then bring back records the backup has
    /// but that were deleted here since. Returns how many came back.
    pub fn restore_from(&mut self, backup: &Data) -> usize {
        self.merge(backup);
        let now = now_ms();
        let mut n = 0;
        for b in backup.projects.iter().filter(|x| !x.deleted) {
            if let Some(p) = self.projects.iter_mut().find(|p| p.id == b.id && p.deleted) {
                *p = b.clone();
                p.updated = now;
                n += 1;
            }
        }
        for b in backup.entries.iter().filter(|x| !x.deleted) {
            if let Some(e) = self.entries.iter_mut().find(|e| e.id == b.id && e.deleted) {
                *e = b.clone();
                e.updated = now;
                n += 1;
            }
        }
        self.normalize();
        n
    }

    /// Only one timer may run. If a merge produced two, close the older one
    /// where the newer one began.
    pub fn normalize(&mut self) {
        for p in &mut self.projects {
            let c = clean_currency(&p.currency);
            if c != p.currency {
                p.currency = c;
            }
            if !p.rate.is_finite() || p.rate < 0.0 {
                p.rate = 0.0;
            }
        }
        {
            let c = clean_currency(&self.prefs.currency);
            if c != self.prefs.currency {
                self.prefs.currency = c;
            }
        }
        // Invoice settings arrive through sync too: keep them in range so
        // date arithmetic and numbering never overflow.
        {
            let inv = &mut self.prefs.invoice;
            if !inv.tax_rate.is_finite() || inv.tax_rate < 0.0 {
                inv.tax_rate = 0.0;
            }
            inv.tax_rate = inv.tax_rate.min(100.0);
            inv.terms_days = inv.terms_days.min(MAX_TERMS_DAYS);
            inv.next_number = inv.next_number.clamp(1, MAX_INVOICE_NUMBER);
            if inv.logo.len() > MAX_LOGO_B64 {
                inv.logo.clear();
            }
        }
        // One absence per day: two devices may each have set one. Keep the
        // newest (ties: larger id), tombstone the rest. Every device ends
        // with the same choice.
        let mut by_day: HashMap<NaiveDate, usize> = HashMap::new();
        let now = now_ms();
        for i in 0..self.absences.len() {
            if self.absences[i].deleted {
                continue;
            }
            let d = self.absences[i].date;
            match by_day.get(&d).copied() {
                None => {
                    by_day.insert(d, i);
                }
                Some(j) => {
                    let (a, b) = (&self.absences[i], &self.absences[j]);
                    let (keep, drop) = if (a.updated, &a.id) > (b.updated, &b.id) { (i, j) } else { (j, i) };
                    self.absences[drop].deleted = true;
                    self.absences[drop].updated = now;
                    by_day.insert(d, keep);
                }
            }
        }
        let mut running: Vec<usize> =
            (0..self.entries.len()).filter(|&i| !self.entries[i].deleted && self.entries[i].end.is_none()).collect();
        if running.len() > 1 {
            running.sort_by_key(|&i| self.entries[i].start);
            let newest = self.entries[*running.last().unwrap()].start;
            for &i in &running[..running.len() - 1] {
                self.entries[i].end = Some(newest.max(self.entries[i].start));
                self.entries[i].updated = now_ms();
            }
        }
        self.entries.sort_by_key(|e| e.start);
    }

    pub fn project(&self, id: &Option<Id>) -> Option<&Project> {
        let id = id.as_ref()?;
        self.projects.iter().find(|p| &p.id == id && !p.deleted)
    }

    pub fn live_projects(&self) -> impl Iterator<Item = &Project> {
        self.projects.iter().filter(|p| !p.deleted)
    }

    pub fn live_entries(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| !e.deleted)
    }

    pub fn running(&self) -> Option<&Entry> {
        self.live_entries().filter(|e| e.end.is_none()).max_by_key(|e| e.start)
    }

    pub fn running_mut(&mut self) -> Option<&mut Entry> {
        self.entries.iter_mut().filter(|e| !e.deleted && e.end.is_none()).max_by_key(|e| e.start)
    }

    pub fn entry_mut(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    pub fn project_mut(&mut self, id: &str) -> Option<&mut Project> {
        self.projects.iter_mut().find(|p| p.id == id)
    }

    pub fn find_project_by_name(&self, name: &str) -> Option<&Project> {
        let n = name.trim().to_lowercase();
        self.live_projects().find(|p| p.name.to_lowercase() == n)
    }

    /// The currency a project bills in.
    pub fn currency_of<'a>(&'a self, p: &'a Project) -> &'a str {
        if p.currency.trim().is_empty() { &self.prefs.currency } else { p.currency.trim() }
    }

    pub fn add_project(&mut self, name: &str) -> Id {
        let used = self.live_projects().count();
        let p = Project {
            id: new_id(),
            name: name.trim().to_owned(),
            client: String::new(),
            color: PALETTE[used % PALETTE.len()],
            rate: 0.0,
            currency: String::new(),
            bill_to: String::new(),
            screenshots: false,
            share_with: String::new(),
            archived: false,
            updated: now_ms(),
            deleted: false,
        };
        let id = p.id.clone();
        self.projects.push(p);
        id
    }

    /// Stop whatever runs at `at` (unix s).
    pub fn stop(&mut self, at: i64) {
        if let Some(e) = self.running_mut() {
            e.end = Some(at.max(e.start));
            e.updated = now_ms();
        }
        // Drop zero-length accidental clicks. Tombstone rather than remove,
        // so a copy already synced while running does not come back.
        let now = now_ms();
        for e in self.entries.iter_mut().filter(|e| !e.deleted && e.end == Some(e.start) && e.note.is_empty()) {
            e.deleted = true;
            e.updated = now;
        }
    }

    pub fn start(&mut self, kind: Kind, project: Option<Id>, note: String, at: i64) {
        self.stop(at);
        self.entries.push(Entry {
            id: new_id(),
            kind,
            project,
            start: at,
            end: None,
            note,
            paid: false,
            updated: now_ms(),
            deleted: false,
        });
    }

    pub fn absence_on(&self, d: NaiveDate) -> Option<&Absence> {
        self.absences.iter().find(|a| !a.deleted && a.date == d)
    }

    pub fn set_absence(&mut self, d: NaiveDate, kind: Option<(AbsenceKind, bool)>) {
        for a in self.absences.iter_mut().filter(|a| a.date == d && !a.deleted) {
            a.deleted = true;
            a.updated = now_ms();
        }
        if let Some((kind, half)) = kind {
            self.absences.push(Absence { id: new_id(), date: d, kind, half, name: String::new(), updated: now_ms(), deleted: false });
        }
    }

    /// Leave days taken (or planned) in a calendar year.
    pub fn leave_used(&self, year: i32) -> f32 {
        self.absences
            .iter()
            .filter(|a| !a.deleted && a.kind == AbsenceKind::Leave && a.date.year() == year)
            .filter(|a| self.prefs.schedule[a.date.weekday().num_days_from_monday() as usize] > 0.0)
            .map(|a| if a.half { 0.5 } else { 1.0 })
            .sum()
    }

    /// Add public holidays; days that already have an absence are left alone.
    pub fn add_holidays(&mut self, list: &[(NaiveDate, String)]) -> usize {
        let mut n = 0;
        for (d, name) in list {
            if self.absence_on(*d).is_none() {
                self.absences.push(Absence {
                    id: new_id(),
                    date: *d,
                    kind: AbsenceKind::Holiday,
                    half: false,
                    name: name.clone(),
                    updated: now_ms(),
                    deleted: false,
                });
                n += 1;
            }
        }
        n
    }

    /// Target seconds for a day, after absences.
    pub fn target_secs(&self, d: NaiveDate) -> i64 {
        let base = (self.prefs.schedule[d.weekday().num_days_from_monday() as usize] * 3600.0) as i64;
        match self.absence_on(d) {
            Some(a) if a.half => base / 2,
            Some(_) => 0,
            None => base,
        }
    }

    pub fn stats(&self, a: i64, b: i64, now: i64) -> Stats {
        let mut s = Stats::default();
        for e in self.live_entries() {
            let secs = e.secs_in(a, b, now);
            if secs == 0 {
                continue;
            }
            match e.kind {
                Kind::Break => s.brk += secs,
                Kind::Work => {
                    s.work += secs;
                    *s.by_project.entry(e.project.clone()).or_default() += secs;
                    if let Some(p) = self.project(&e.project)
                        && p.rate > 0.0
                    {
                        let amt = secs as f64 / 3600.0 * p.rate;
                        let m = s.money.entry(self.currency_of(p).to_owned()).or_default();
                        if e.paid {
                            m.paid += amt
                        } else {
                            m.open += amt
                        }
                    }
                }
            }
        }
        s
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct Amount {
    pub open: f64,
    pub paid: f64,
}

#[derive(Default, Debug)]
pub struct Stats {
    pub work: i64,
    pub brk: i64,
    /// Billable amounts per currency: never added across currencies.
    pub money: std::collections::BTreeMap<String, Amount>,
    pub by_project: HashMap<Option<Id>, i64>,
}

impl Stats {
    pub fn has_money(&self) -> bool {
        self.money.values().any(|m| m.open + m.paid > 0.0)
    }
}

// ---------- local-time helpers ----------

pub fn day_start(d: NaiveDate) -> i64 {
    local_ts(d, 0, 0)
}

pub fn local_ts(d: NaiveDate, h: u32, m: u32) -> i64 {
    let ndt = d.and_hms_opt(h, m, 0).unwrap();
    match Local.from_local_datetime(&ndt) {
        chrono::LocalResult::Single(t) => t.timestamp(),
        chrono::LocalResult::Ambiguous(t, _) => t.timestamp(),
        // DST gap: shift forward an hour.
        chrono::LocalResult::None => Local
            .from_local_datetime(&(ndt + Duration::hours(1)))
            .earliest()
            .map(|t| t.timestamp())
            .unwrap_or(0),
    }
}

pub fn day_range(d: NaiveDate) -> (i64, i64) {
    (day_start(d), day_start(d + Duration::days(1)))
}

pub fn to_local(ts: i64) -> DateTime<Local> {
    Local.timestamp_opt(ts, 0).single().unwrap_or_else(Local::now)
}

pub fn today() -> NaiveDate {
    Local::now().date_naive()
}

pub fn week_start(d: NaiveDate, monday: bool) -> NaiveDate {
    let first = if monday { Weekday::Mon } else { Weekday::Sun };
    let mut x = d;
    while x.weekday() != first {
        x -= Duration::days(1);
    }
    x
}

pub fn month_start(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap()
}

pub fn add_months(d: NaiveDate, n: i32) -> NaiveDate {
    let m0 = d.year() * 12 + d.month0() as i32 + n;
    NaiveDate::from_ymd_opt(m0.div_euclid(12), m0.rem_euclid(12) as u32 + 1, 1).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, upd: i64) -> Entry {
        Entry {
            id: id.into(),
            kind: Kind::Work,
            project: None,
            start: 100,
            end: Some(200),
            note: format!("v{upd}"),
            paid: false,
            updated: upd,
            deleted: false,
        }
    }

    #[test]
    fn merge_is_lww_and_commutative() {
        let mut a = Data::default();
        let mut b = Data::default();
        a.entries = vec![entry("x", 1), entry("y", 5)];
        b.entries = vec![entry("x", 3), entry("z", 1)];
        let mut ab = a.clone();
        ab.merge(&b);
        let mut ba = b.clone();
        ba.merge(&a);
        let notes = |d: &Data| {
            let mut v: Vec<_> = d.entries.iter().map(|e| (e.id.clone(), e.note.clone())).collect();
            v.sort();
            v
        };
        assert_eq!(notes(&ab), notes(&ba));
        assert_eq!(notes(&ab), vec![("x".into(), "v3".into()), ("y".into(), "v5".into()), ("z".into(), "v1".into())]);
    }

    #[test]
    fn single_running_timer_after_merge() {
        let mut a = Data::default();
        a.start(Kind::Work, None, "a".into(), 1000);
        let mut b = Data::default();
        b.start(Kind::Work, None, "b".into(), 2000);
        a.merge(&b);
        assert_eq!(a.live_entries().filter(|e| e.end.is_none()).count(), 1);
        assert_eq!(a.running().unwrap().note, "b");
        assert_eq!(a.entries.iter().find(|e| e.note == "a").unwrap().end, Some(2000));
    }

    #[test]
    fn month_math() {
        let d = NaiveDate::from_ymd_opt(2026, 1, 15).unwrap();
        assert_eq!(add_months(d, -1), NaiveDate::from_ymd_opt(2025, 12, 1).unwrap());
        assert_eq!(add_months(d, 12), NaiveDate::from_ymd_opt(2027, 1, 1).unwrap());
    }

    #[test]
    fn merge_ties_converge_and_future_stamps_are_clamped() {
        let mut a = Data::default();
        let pid = a.add_project("P");
        let mut b = a.clone();
        a.project_mut(&pid).unwrap().name = "From A".into();
        b.project_mut(&pid).unwrap().name = "From B".into();
        let t = now_ms();
        a.project_mut(&pid).unwrap().updated = t;
        b.project_mut(&pid).unwrap().updated = t;
        let (mut x, mut y) = (a.clone(), b.clone());
        x.merge(&b);
        y.merge(&a);
        assert_eq!(x.project(&Some(pid.clone())).unwrap().name, y.project(&Some(pid.clone())).unwrap().name);

        let mut evil = a.clone();
        evil.project_mut(&pid).unwrap().updated = i64::MAX;
        let mut mine = a.clone();
        mine.merge(&evil);
        assert!(mine.projects.iter().all(|p| p.updated < i64::MAX));
    }

    #[test]
    fn restore_brings_back_deleted_entries() {
        let mut d = Data::default();
        d.start(Kind::Work, None, "note".into(), 1_000);
        d.stop(2_000);
        let backup = d.clone();
        let id = d.entries[0].id.clone();
        d.entry_mut(&id).unwrap().deleted = true;
        d.entry_mut(&id).unwrap().updated = now_ms() + 1;
        assert_eq!(d.live_entries().count(), 0);
        assert_eq!(d.restore_from(&backup), 1);
        assert_eq!(d.live_entries().count(), 1);
    }

    #[test]
    fn currency_is_cleaned() {
        assert!(!clean_currency("<img src=x onerror=1>").contains(['<', '>', '=']));
        assert_eq!(clean_currency(" € "), "€");
        assert_eq!(clean_currency("=1+1"), "1+1");
    }
}
