//! SQLite storage.
//!
//! The live database (`mrtimer.db`, WAL mode) holds projects, entries,
//! absences, preferences and local app usage. A `.mrtimer` file is the same
//! schema in a single self-contained SQLite file, tagged with an application
//! id: it's the backup format, the export/import format and what is synced
//! through Google Drive. App usage never goes into a `.mrtimer` file.
//!
//! The app keeps working on an in-memory `Data`; this module maps it to rows.
//! Every record carries `updated` and `deleted`, so merging two copies is
//! last-writer-wins per record (see `Data::merge`).

use crate::model::{Absence, AbsenceKind, Data, Entry, Kind, Prefs, Project};
use chrono::NaiveDate;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::collections::BTreeMap;
use std::path::Path;

/// "MRTM": marks a SQLite file as a Mr.Timer database or backup.
pub const APP_ID: i32 = 0x4D52_544D;
pub const SCHEMA: i32 = 2;
pub const EXT: &str = "mrtimer";

const DDL: &str = "
CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS projects (
    id       TEXT PRIMARY KEY,
    name     TEXT NOT NULL,
    client   TEXT NOT NULL DEFAULT '',
    color    TEXT NOT NULL,
    rate     REAL NOT NULL DEFAULT 0,
    currency TEXT NOT NULL DEFAULT '',
    bill_to TEXT NOT NULL DEFAULT '',
    screenshots INTEGER NOT NULL DEFAULT 0,
    share_with TEXT NOT NULL DEFAULT '',
    archived INTEGER NOT NULL DEFAULT 0,
    updated  INTEGER NOT NULL,
    deleted  INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS entries (
    id      TEXT PRIMARY KEY,
    kind    TEXT NOT NULL,
    project TEXT,
    start   INTEGER NOT NULL,
    end     INTEGER,
    note    TEXT NOT NULL DEFAULT '',
    paid    INTEGER NOT NULL DEFAULT 0,
    updated INTEGER NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS entries_start ON entries(start);
CREATE TABLE IF NOT EXISTS absences (
    id      TEXT PRIMARY KEY,
    date    TEXT NOT NULL,
    kind    TEXT NOT NULL,
    half    INTEGER NOT NULL DEFAULT 0,
    name    TEXT NOT NULL DEFAULT '',
    updated INTEGER NOT NULL,
    deleted INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS app_usage (
    day  TEXT NOT NULL,
    app  TEXT NOT NULL,
    secs INTEGER NOT NULL,
    PRIMARY KEY (day, app)
);
";

fn e(err: rusqlite::Error) -> String {
    err.to_string()
}

fn init(c: &Connection) -> Result<(), String> {
    c.busy_timeout(std::time::Duration::from_secs(5)).map_err(e)?;
    let app: i32 = c.query_row("PRAGMA application_id", [], |r| r.get(0)).map_err(e)?;
    let fresh: i64 = c.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0)).map_err(e)?;
    if fresh > 0 && app != APP_ID {
        return Err("Not a Mr.Timer database".into());
    }
    c.execute_batch(DDL).map_err(e)?;
    // Schema 2: per-project currency.
    if !has_column(c, "projects", "currency")? {
        c.execute_batch("ALTER TABLE projects ADD COLUMN currency TEXT NOT NULL DEFAULT ''").map_err(e)?;
    }
    // Billing details for invoices. Older readers ignore the extra column.
    if !has_column(c, "projects", "bill_to")? {
        c.execute_batch("ALTER TABLE projects ADD COLUMN bill_to TEXT NOT NULL DEFAULT ''").map_err(e)?;
    }
    // Work screenshots per project.
    if !has_column(c, "projects", "screenshots")? {
        c.execute_batch(
            "ALTER TABLE projects ADD COLUMN screenshots INTEGER NOT NULL DEFAULT 0;
             ALTER TABLE projects ADD COLUMN share_with TEXT NOT NULL DEFAULT '';",
        )
        .map_err(e)?;
    }
    c.execute_batch(&format!("PRAGMA application_id = {APP_ID}; PRAGMA user_version = {SCHEMA};")).map_err(e)?;
    Ok(())
}

/// Opens (creating if needed) the live database.
pub fn open(path: &Path) -> Result<Connection, String> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|x| x.to_string())?;
    }
    let c = Connection::open(path).map_err(e)?;
    c.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;").map_err(e)?;
    init(&c)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(c)
}

fn has_column(c: &Connection, table: &str, col: &str) -> Result<bool, String> {
    let mut q = c.prepare(&format!("PRAGMA table_info({table})")).map_err(e)?;
    let names = q.query_map([], |r| r.get::<_, String>(1)).map_err(e)?;
    Ok(names.flatten().any(|n| n == col))
}

fn kind_str(k: Kind) -> &'static str {
    match k {
        Kind::Work => "work",
        Kind::Break => "break",
    }
}

fn kind_from(s: &str) -> Kind {
    if s == "break" { Kind::Break } else { Kind::Work }
}

fn absence_str(k: AbsenceKind) -> &'static str {
    match k {
        AbsenceKind::Leave => "leave",
        AbsenceKind::Sick => "sick",
        AbsenceKind::Holiday => "holiday",
    }
}

fn absence_from(s: &str) -> AbsenceKind {
    match s {
        "sick" => AbsenceKind::Sick,
        "holiday" => AbsenceKind::Holiday,
        _ => AbsenceKind::Leave,
    }
}

fn color_str(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn color_from(s: &str) -> [u8; 3] {
    let h = s.trim_start_matches('#');
    let p = |i: usize| h.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).unwrap_or(128);
    [p(0), p(2), p(4)]
}

/// Reads every record, tombstones included.
pub fn read(c: &Connection) -> Result<Data, String> {
    let mut d = Data::default();
    // Backups from schema 1 have no currency column.
    let cur = if has_column(c, "projects", "currency")? { "currency" } else { "''" };
    let bill = if has_column(c, "projects", "bill_to")? { "bill_to" } else { "''" };
    let (shots, share) = if has_column(c, "projects", "screenshots")? { ("screenshots", "share_with") } else { ("0", "''") };
    let mut q = c
        .prepare(&format!("SELECT id, name, client, color, rate, archived, updated, deleted, {cur}, {bill}, {shots}, {share} FROM projects"))
        .map_err(e)?;
    d.projects = q
        .query_map([], |r| {
            Ok(Project {
                id: r.get(0)?,
                name: r.get(1)?,
                client: r.get(2)?,
                color: color_from(&r.get::<_, String>(3)?),
                rate: r.get(4)?,
                currency: r.get(8)?,
                bill_to: r.get(9)?,
                screenshots: r.get(10)?,
                share_with: r.get(11)?,
                archived: r.get(5)?,
                updated: r.get(6)?,
                deleted: r.get(7)?,
            })
        })
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)?;
    let mut q = c
        .prepare("SELECT id, kind, project, start, end, note, paid, updated, deleted FROM entries ORDER BY start")
        .map_err(e)?;
    d.entries = q
        .query_map([], |r| {
            Ok(Entry {
                id: r.get(0)?,
                kind: kind_from(&r.get::<_, String>(1)?),
                project: r.get(2)?,
                start: r.get(3)?,
                end: r.get(4)?,
                note: r.get(5)?,
                paid: r.get(6)?,
                updated: r.get(7)?,
                deleted: r.get(8)?,
            })
        })
        .map_err(e)?
        .collect::<Result<_, _>>()
        .map_err(e)?;
    let mut q = c.prepare("SELECT id, date, kind, half, name, updated, deleted FROM absences").map_err(e)?;
    d.absences = q
        .query_map([], |r| {
            let date: String = r.get(1)?;
            Ok((
                Absence {
                    id: r.get(0)?,
                    date: NaiveDate::MIN,
                    kind: absence_from(&r.get::<_, String>(2)?),
                    half: r.get(3)?,
                    name: r.get(4)?,
                    updated: r.get(5)?,
                    deleted: r.get(6)?,
                },
                date,
            ))
        })
        .map_err(e)?
        .filter_map(|x| x.ok())
        .filter_map(|(mut a, date)| {
            a.date = NaiveDate::parse_from_str(&date, "%Y-%m-%d").ok()?;
            Some(a)
        })
        .collect();
    let prefs: Option<String> = c.query_row("SELECT value FROM meta WHERE key = 'prefs'", [], |r| r.get(0)).optional().map_err(e)?;
    d.prefs = prefs.and_then(|p| serde_json::from_str::<Prefs>(&p).ok()).unwrap_or_default();
    Ok(d)
}

/// Writes every record in one transaction. Rows are only replaced by newer
/// versions, so a concurrent writer (the CLI) never loses an edit.
pub fn write(c: &mut Connection, d: &Data) -> Result<(), String> {
    let tx = c.transaction().map_err(e)?;
    {
        let mut q = tx
            .prepare_cached(
                "INSERT INTO projects (id, name, client, color, rate, archived, updated, deleted, currency, bill_to, screenshots, share_with)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(id) DO UPDATE SET name = excluded.name, client = excluded.client, color = excluded.color,
                   rate = excluded.rate, currency = excluded.currency, bill_to = excluded.bill_to, screenshots = excluded.screenshots, share_with = excluded.share_with, archived = excluded.archived, updated = excluded.updated, deleted = excluded.deleted
                 WHERE excluded.updated >= projects.updated",
            )
            .map_err(e)?;
        for p in &d.projects {
            q.execute(params![p.id, p.name, p.client, color_str(p.color), p.rate, p.archived, p.updated, p.deleted, p.currency, p.bill_to, p.screenshots, p.share_with]).map_err(e)?;
        }
        let mut q = tx
            .prepare_cached(
                "INSERT INTO entries (id, kind, project, start, end, note, paid, updated, deleted)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                 ON CONFLICT(id) DO UPDATE SET kind = excluded.kind, project = excluded.project, start = excluded.start,
                   end = excluded.end, note = excluded.note, paid = excluded.paid, updated = excluded.updated,
                   deleted = excluded.deleted
                 WHERE excluded.updated >= entries.updated",
            )
            .map_err(e)?;
        for x in &d.entries {
            q.execute(params![x.id, kind_str(x.kind), x.project, x.start, x.end, x.note, x.paid, x.updated, x.deleted]).map_err(e)?;
        }
        let mut q = tx
            .prepare_cached(
                "INSERT INTO absences (id, date, kind, half, name, updated, deleted)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT(id) DO UPDATE SET date = excluded.date, kind = excluded.kind, half = excluded.half,
                   name = excluded.name, updated = excluded.updated, deleted = excluded.deleted
                 WHERE excluded.updated >= absences.updated",
            )
            .map_err(e)?;
        for a in &d.absences {
            q.execute(params![a.id, a.date.format("%Y-%m-%d").to_string(), absence_str(a.kind), a.half, a.name, a.updated, a.deleted])
                .map_err(e)?;
        }
        let cur: Option<String> = tx.query_row("SELECT value FROM meta WHERE key = 'prefs'", [], |r| r.get(0)).optional().map_err(e)?;
        let cur_upd = cur.and_then(|p| serde_json::from_str::<Prefs>(&p).ok()).map(|p| p.updated).unwrap_or(i64::MIN);
        if d.prefs.updated >= cur_upd {
            let json = serde_json::to_string(&d.prefs).map_err(|x| x.to_string())?;
            tx.execute("INSERT INTO meta (key, value) VALUES ('prefs', ?1) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [json])
                .map_err(e)?;
        }
    }
    tx.commit().map_err(e)
}

// ------------------------------------------------------------ app usage

/// Deletes every record (projects, entries, absences, preferences, app
/// usage) and compacts the file so nothing deleted stays readable in it.
pub fn wipe(c: &mut Connection) -> Result<(), String> {
    let tx = c.transaction().map_err(e)?;
    tx.execute_batch("DELETE FROM projects; DELETE FROM entries; DELETE FROM absences; DELETE FROM app_usage; DELETE FROM meta WHERE key = 'prefs';")
        .map_err(e)?;
    tx.commit().map_err(e)?;
    c.execute_batch("VACUUM;").map_err(e)
}

pub fn read_usage(c: &Connection) -> Result<BTreeMap<NaiveDate, BTreeMap<String, u32>>, String> {
    let mut out: BTreeMap<NaiveDate, BTreeMap<String, u32>> = BTreeMap::new();
    let mut q = c.prepare("SELECT day, app, secs FROM app_usage").map_err(e)?;
    let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, u32>(2)?))).map_err(e)?;
    for (day, app, secs) in rows.flatten() {
        if let Ok(d) = NaiveDate::parse_from_str(&day, "%Y-%m-%d") {
            out.entry(d).or_default().insert(app, secs);
        }
    }
    Ok(out)
}

/// Replaces the stored usage for the given days and drops days before `keep_from`.
pub fn write_usage(c: &mut Connection, days: &BTreeMap<NaiveDate, BTreeMap<String, u32>>, keep_from: NaiveDate) -> Result<(), String> {
    let tx = c.transaction().map_err(e)?;
    tx.execute("DELETE FROM app_usage WHERE day < ?1", [keep_from.format("%Y-%m-%d").to_string()]).map_err(e)?;
    {
        let mut q = tx
            .prepare_cached("INSERT INTO app_usage (day, app, secs) VALUES (?1, ?2, ?3) ON CONFLICT(day, app) DO UPDATE SET secs = excluded.secs")
            .map_err(e)?;
        for (d, apps) in days.range(keep_from..) {
            let day = d.format("%Y-%m-%d").to_string();
            for (app, secs) in apps {
                q.execute(params![day, app, secs]).map_err(e)?;
            }
        }
    }
    tx.commit().map_err(e)
}

// ------------------------------------------------------------ .mrtimer files

/// Writes `d` to a new self-contained `.mrtimer` file (atomically).
pub fn write_backup(d: &Data, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|x| x.to_string())?;
    }
    let tmp = path.with_extension("mrtimer-tmp");
    let _ = std::fs::remove_file(&tmp);
    {
        let mut c = Connection::open(&tmp).map_err(e)?;
        c.execute_batch("PRAGMA journal_mode = DELETE;").map_err(e)?;
        init(&c)?;
        let now = crate::model::now_ms().to_string();
        c.execute("INSERT INTO meta (key, value) VALUES ('created', ?1), ('app', ?2)", params![now, format!("Mr.Timer {}", env!("CARGO_PKG_VERSION"))])
            .map_err(e)?;
        write(&mut c, d)?;
        c.execute_batch("VACUUM;").map_err(e)?;
    }
    std::fs::rename(&tmp, path).map_err(|x| x.to_string())
}

/// Reads a `.mrtimer` file. Refuses anything that isn't one.
pub fn read_backup(path: &Path) -> Result<Data, String> {
    let c = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX)
        .map_err(|x| format!("Could not open backup: {x}"))?;
    let app: i32 = c.query_row("PRAGMA application_id", [], |r| r.get(0)).map_err(|_| "Not a Mr.Timer backup".to_string())?;
    if app != APP_ID {
        return Err("Not a Mr.Timer backup".into());
    }
    let ver: i32 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(e)?;
    if ver > SCHEMA {
        return Err("This backup was made by a newer Mr.Timer. Update to open it.".into());
    }
    // A backup may come from anywhere. Ours holds only plain tables: refuse
    // views and triggers (a crafted view could loop forever) and run SQLite's
    // own integrity check before reading a single row.
    let _ = c.pragma_update(None, "trusted_schema", false);
    let odd: i64 = c
        .query_row("SELECT count(*) FROM sqlite_master WHERE type IN ('view', 'trigger')", [], |r| r.get(0))
        .map_err(|_| "Not a Mr.Timer backup".to_string())?;
    if odd > 0 {
        return Err("Not a Mr.Timer backup".into());
    }
    let check: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(|_| "The backup is damaged".to_string())?;
    if check != "ok" {
        return Err("The backup is damaged".into());
    }
    let mut d = read(&c)?;
    d.normalize();
    Ok(d)
}

fn scratch(tag: &str) -> std::path::PathBuf {
    let mut b = [0u8; 6];
    let _ = getrandom::fill(&mut b);
    let n: String = b.iter().map(|x| format!("{x:02x}")).collect();
    // In our own private data folder, not the shared temp folder.
    let dir = crate::store::dir().join("tmp");
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    dir.join(format!("mrtimer-{tag}-{n}.{EXT}"))
}

/// A `.mrtimer` file as bytes (for upload).
pub fn backup_bytes(d: &Data) -> Result<Vec<u8>, String> {
    let p = scratch("out");
    write_backup(d, &p)?;
    let b = std::fs::read(&p).map_err(|x| x.to_string());
    let _ = std::fs::remove_file(&p);
    b
}

/// Parses `.mrtimer` bytes (from a download).
pub fn backup_from_bytes(b: &[u8]) -> Result<Data, String> {
    if b.len() > 200 << 20 {
        return Err("File too large to be a Mr.Timer backup".into());
    }
    let p = scratch("in");
    std::fs::write(&p, b).map_err(|x| x.to_string())?;
    let r = read_backup(&p);
    let _ = std::fs::remove_file(&p);
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Kind, now_s};

    fn sample() -> Data {
        let mut d = Data::default();
        let p = d.add_project("Client work");
        d.start(Kind::Work, Some(p), "first".into(), now_s() - 3600);
        d.stop(now_s() - 60);
        d.set_absence(NaiveDate::from_ymd_opt(2026, 12, 24).unwrap(), Some((AbsenceKind::Holiday, false)));
        d.absences[0].name = "Christmas Eve".into();
        d.prefs.currency = "€".into();
        d.prefs.updated = 5;
        d
    }

    #[test]
    fn wipe_leaves_nothing() {
        let dir = std::env::temp_dir().join(format!("mrtimer-test-{}", crate::model::new_id()));
        let path = dir.join("mrtimer.db");
        let mut c = open(&path).unwrap();
        write(&mut c, &sample()).unwrap();
        let mut usage = BTreeMap::new();
        usage.entry(crate::model::today()).or_insert_with(BTreeMap::new).insert("Editor".to_owned(), 60u32);
        write_usage(&mut c, &usage, crate::model::today() - chrono::Duration::days(1)).unwrap();
        wipe(&mut c).unwrap();
        let back = read(&c).unwrap();
        assert!(back.projects.is_empty() && back.entries.is_empty() && back.absences.is_empty());
        assert_eq!(back.prefs.currency, Data::default().prefs.currency);
        assert!(read_usage(&c).unwrap().is_empty());
        // Still a working database afterwards.
        write(&mut c, &sample()).unwrap();
        assert_eq!(read(&c).unwrap().projects.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn live_db_roundtrip() {
        let dir = std::env::temp_dir().join(format!("mrtimer-test-{}", crate::model::new_id()));
        let path = dir.join("mrtimer.db");
        let d = sample();
        let mut c = open(&path).unwrap();
        write(&mut c, &d).unwrap();
        let back = read(&c).unwrap();
        assert_eq!(back.projects, d.projects);
        assert_eq!(back.entries, d.entries);
        assert_eq!(back.absences, d.absences);
        assert_eq!(back.prefs.currency, "€");

        // An older copy of a record must not overwrite a newer one.
        let mut stale = d.clone();
        stale.entries[0].note = "stale".into();
        stale.entries[0].updated -= 1000;
        write(&mut c, &stale).unwrap();
        assert_eq!(read(&c).unwrap().entries[0].note, "first");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn backup_roundtrip_and_rejects_other_files() {
        let d = sample();
        let bytes = backup_bytes(&d).unwrap();
        assert_eq!(&bytes[..16], b"SQLite format 3\0");
        let back = backup_from_bytes(&bytes).unwrap();
        assert_eq!(back.entries.len(), d.entries.len());
        assert_eq!(back.projects[0].name, "Client work");
        assert!(backup_from_bytes(b"not a database at all, definitely").is_err());
    }
}
