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

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct DriveAuth {
    pub client_id: String,
    pub client_secret: String,
    pub refresh_token: String,
    #[serde(skip)]
    pub access_token: String,
    #[serde(skip)]
    pub expires_at: i64,
    pub file_id: String,
    pub account: String,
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
        }
    }
}

pub fn dir() -> PathBuf {
    if let Ok(p) = std::env::var("MRTIMER_HOME") {
        return PathBuf::from(p);
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("mrtimer")
}

pub fn data_path() -> PathBuf {
    dir().join("data.json")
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
    std::fs::create_dir_all(p.parent().unwrap())?;
    let tmp = p.with_extension("tmp");
    let bytes = if pretty { serde_json::to_vec_pretty(v)? } else { serde_json::to_vec(v)? };
    std::fs::write(&tmp, bytes)?;
    // Settings hold a Drive refresh token: keep files private to the user.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(tmp, p)
}

/// Modification time of the data file, to notice edits made by the CLI or
/// another process.
pub fn data_mtime() -> Option<std::time::SystemTime> {
    std::fs::metadata(data_path()).and_then(|m| m.modified()).ok()
}

pub fn load_data() -> Data {
    let mut d: Data = load(&data_path());
    d.normalize();
    d
}

pub fn save_data(d: &Data) -> std::io::Result<()> {
    save(&data_path(), d, false)
}

pub fn load_settings() -> Settings {
    load(&settings_path())
}

pub fn save_settings(s: &Settings) -> std::io::Result<()> {
    save(&settings_path(), s, true)
}
