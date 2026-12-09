//! On-disk persistence. Data (synced) and settings (per device) live in two
//! JSON files. Writes are atomic: temp file + rename.

use crate::model::Data;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum LockAction {
    #[default]
    Nothing,
    /// Stop the timer at the moment the screen locked.
    Stop,
    /// Switch to a break while locked, resume work on unlock.
    Break,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct DriveAuth {
    pub client_id: String,
    pub client_secret: String,
    /// Long-lived. Kept so sign-in happens once per device, not per launch.
    pub refresh_token: String,
    /// Short-lived (1 h); cached so a quick relaunch needs no token round-trip.
    pub access_token: String,
    pub expires_at: i64,
    /// Legacy JSON sync file in the hidden app data folder (before 0.2).
    pub file_id: String,
    pub account: String,
    /// "Mr.Timer" folder in the user's Drive, its "Backups" subfolder, and
    /// the synced `Mr.Timer.mrtimer` file inside it.
    pub folder_id: String,
    pub backups_id: String,
    pub sync_id: String,
    /// Day (YYYY-MM-DD) of the last backup copied to Drive.
    pub backup_day: String,
    /// Scopes granted at sign-in; lets us notice when a reconnect is needed.
    pub scope: String,
}

/// Per-device settings. Not synced.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub clock_24h: bool,
    /// Minutes of absence (app closed / machine asleep) after which a running
    /// timer is flagged as possibly forgotten.
    pub forgotten_after_min: u32,
    pub forgotten_enabled: bool,
    /// Daily hard cap: a timer running past this many hours is flagged.
    pub max_session_h: u32,
    pub last_seen: i64,
    pub last_project: Option<String>,
    pub auto_sync: bool,
    pub last_sync: i64,
    pub drive: DriveAuth,
    pub ui_scale: f32,
    /// Start a work timer when the app opens (if nothing runs).
    pub auto_start: bool,
    /// Stop a running timer when the app quits.
    pub stop_on_quit: bool,
    pub lock_action: LockAction,
    /// Record which app is in front (stays on this device).
    pub track_apps: bool,
    pub apps_only_while_running: bool,
    /// Closing the window hides it to the tray instead of quitting.
    pub close_to_tray: bool,
    /// Linux: run through XWayland so the tray can hide and show the window.
    pub prefer_x11: bool,
    /// Floating mini timer window: open, and where it was last put.
    pub mini_open: bool,
    pub mini_pos: Option<[f32; 2]>,
    pub check_updates: bool,
    pub last_update_check: i64,
    /// Minutes between work screenshots (projects that have them on).
    pub shot_every_min: u32,
    /// Projects whose screenshots the user turned on on this device, with
    /// the share list they approved. Screenshot settings arrive by sync and
    /// in backups too; nothing is captured or shared until approved here.
    pub shot_ok: std::collections::BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            clock_24h: true,
            forgotten_after_min: 20,
            forgotten_enabled: true,
            max_session_h: 10,
            last_seen: 0,
            last_project: None,
            auto_sync: true,
            last_sync: 0,
            drive: DriveAuth::default(),
            ui_scale: 1.0,
            auto_start: false,
            stop_on_quit: false,
            lock_action: LockAction::Nothing,
            track_apps: false,
            apps_only_while_running: true,
            close_to_tray: true,
            prefer_x11: false,
            mini_open: false,
            mini_pos: None,
            check_updates: true,
            last_update_check: 0,
            shot_every_min: 10,
            shot_ok: Default::default(),
        }
    }
}

pub fn dir() -> PathBuf {
    if let Ok(p) = std::env::var("MRTIMER_HOME") {
        return PathBuf::from(p);
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("mrtimer")
}

/// The live SQLite database.
pub fn data_path() -> PathBuf {
    dir().join("mrtimer.db")
}

/// Pre-SQLite data file; imported once, then renamed.
fn legacy_json_path() -> PathBuf {
    dir().join("data.json")
}

/// Local automatic backups (`.mrtimer`, one per day).
pub fn backup_dir() -> PathBuf {
    dir().join("backups")
}

fn settings_path() -> PathBuf {
    dir().join("settings.json")
}

fn load<T: DeserializeOwned + Default>(p: &Path) -> T {
    match std::fs::read(p) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
            // Keep the unreadable file around instead of overwriting it.
            let bad = p.with_extension(format!("broken-{}.json", crate::model::now_s()));
            let _ = std::fs::copy(p, bad);
            eprintln!("mrtimer: could not parse {}: {e}", p.display());
            T::default()
        }),
        Err(_) => T::default(),
    }
}

fn save<T: Serialize>(p: &Path, v: &T, pretty: bool) -> std::io::Result<()> {
    let parent = p.parent().unwrap();
    std::fs::create_dir_all(parent)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
    }
    let bytes = if pretty { serde_json::to_vec_pretty(v)? } else { serde_json::to_vec(v)? };
    // Unique temp name: the CLI and the window may save at the same moment.
    let tmp = p.with_extension(format!("tmp-{}-{}", std::process::id(), crate::model::new_id()));
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    // Settings hold a Drive refresh token: private from the first byte.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let res = (|| {
        use std::io::Write;
        let mut f = opts.open(&tmp)?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, p)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Changes whenever the database is written by anyone (this app, the CLI,
/// another process), so external edits can be picked up.
pub fn data_mtime() -> Option<std::time::SystemTime> {
    let p = data_path();
    let wal = p.with_extension("db-wal");
    let m = |x: &Path| std::fs::metadata(x).and_then(|m| m.modified()).ok();
    m(&p).max(m(&wal))
}

pub fn load_data() -> Data {
    let mut d = match crate::db::open(&data_path()).and_then(|c| crate::db::read(&c)) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("mrtimer: could not read {}: {e}", data_path().display());
            Data::default()
        }
    };
    // First run after the move to SQLite: bring data.json in.
    let legacy = legacy_json_path();
    if legacy.exists() {
        let old: Data = load(&legacy);
        d.merge(&old);
        if save_data(&d).is_ok() {
            let _ = std::fs::rename(&legacy, legacy.with_extension("json.imported"));
        }
    }
    d.normalize();
    d
}

pub fn save_data(d: &Data) -> Result<(), String> {
    let mut c = crate::db::open(&data_path())?;
    crate::db::write(&mut c, d)
}

/// Writes today's local backup if there isn't one yet, keeping the newest
/// `keep`. Returns the file written, if any.
pub fn auto_backup(d: &Data, keep: usize) -> Option<PathBuf> {
    if d.entries.is_empty() && d.projects.is_empty() {
        return None;
    }
    let dir = backup_dir();
    let path = dir.join(backup_name(crate::model::today()));
    let wrote = if path.exists() {
        None
    } else {
        match crate::db::write_backup(d, &path) {
            Ok(()) => Some(path),
            Err(e) => {
                eprintln!("mrtimer: backup failed: {e}");
                None
            }
        }
    };
    if let Ok(rd) = std::fs::read_dir(&dir) {
        let mut files: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == crate::db::EXT)).collect();
        files.sort();
        while files.len() > keep {
            let _ = std::fs::remove_file(files.remove(0));
        }
    }
    wrote
}

/// Backups written just before a reset. A folder of their own, so the
/// daily backup pruning never removes them.
pub fn reset_backup_dir() -> PathBuf {
    dir().join("backups-before-reset")
}

/// Erases this computer's Mr.Timer data after saving and checking a full
/// backup of `d`. Returns the backup. Nothing is erased if the backup
/// can't be written or read back. Google Drive is not touched.
pub fn reset(d: &Data) -> Result<PathBuf, String> {
    let dir = reset_backup_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let path = dir.join(format!("Mr.Timer before reset {}.{}", chrono::Local::now().format("%Y-%m-%d %H-%M-%S"), crate::db::EXT));
    crate::db::write_backup(d, &path).map_err(|e| format!("Backup failed, nothing was reset: {e}"))?;
    let back = crate::db::read_backup(&path).map_err(|e| format!("The backup could not be read back, nothing was reset: {e}"))?;
    if back.projects.len() != d.projects.len() || back.entries.len() != d.entries.len() || back.absences.len() != d.absences.len() {
        return Err("The backup did not match your data, nothing was reset".into());
    }
    let mut c = crate::db::open(&data_path())?;
    crate::db::wipe(&mut c)?;
    // Screenshots not yet uploaded, and the Drive folder ids they used.
    let _ = std::fs::remove_dir_all(dir_screenshots());
    save_settings(&Settings::default()).map_err(|e| format!("Data erased, but settings could not be reset: {e}"))?;
    Ok(path)
}

fn dir_screenshots() -> PathBuf {
    dir().join("screenshots")
}

/// "Mr.Timer 2026-12-09.mrtimer": sorts by date.
pub fn backup_name(day: chrono::NaiveDate) -> String {
    format!("Mr.Timer {}.{}", day.format("%Y-%m-%d"), crate::db::EXT)
}

pub fn load_settings() -> Settings {
    load(&settings_path())
}

pub fn save_settings(s: &Settings) -> std::io::Result<()> {
    save(&settings_path(), s, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_session_survives_restart() {
        let mut s = Settings::default();
        s.drive.client_id = "cid".into();
        s.drive.refresh_token = "1//refresh".into();
        s.drive.access_token = "ya29.access".into();
        s.drive.expires_at = 42;
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.drive.refresh_token, "1//refresh");
        assert_eq!(back.drive.access_token, "ya29.access");
        assert_eq!(back.drive.expires_at, 42);
        // Older settings files without new fields still load.
        let old: Settings = serde_json::from_str(r#"{"drive":{"client_id":"x","client_secret":"","refresh_token":"r","file_id":"","account":""}}"#).unwrap();
        assert_eq!(old.drive.refresh_token, "r");
    }
}
