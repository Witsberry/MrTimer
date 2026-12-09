//! Update check and in-place install from GitHub Releases.
//!
//! The repository comes from `repository` in Cargo.toml. Release assets are
//! named `mrtimer-<target-triple>[.exe]` with a matching `.sha256` file (the
//! CI workflow publishes both). The download is verified before it replaces
//! the running binary; the old binary is kept as `<exe>.old` until next start.

use sha2::{Digest, Sha256};
use std::io::Read;
use std::time::Duration;

pub const TARGET: &str = env!("MRTIMER_TARGET");

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub page: String,
    pub asset_url: Option<String>,
    pub sha_url: Option<String>,
}

pub fn repo() -> Option<(String, String)> {
    let r = env!("CARGO_PKG_REPOSITORY");
    let rest = r.trim_end_matches('/').trim_end_matches(".git").split("github.com/").nth(1)?;
    let mut it = rest.split('/');
    Some((it.next()?.to_owned(), it.next()?.to_owned()))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).build().into()
}

fn parse_ver(s: &str) -> Vec<u64> {
    s.trim_start_matches('v').split(['.', '-']).take(3).map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn newer(remote: &str, local: &str) -> bool {
    parse_ver(remote) > parse_ver(local)
}

fn asset_name() -> String {
    if cfg!(windows) { format!("mrtimer-{TARGET}.exe") } else { format!("mrtimer-{TARGET}") }
}

/// `Ok(None)` when up to date.
pub fn check() -> Result<Option<Release>, String> {
    let (owner, name) = repo().ok_or("No GitHub repository configured")?;
    let mut r = match agent()
        .get(format!("https://api.github.com/repos/{owner}/{name}/releases/latest"))
        .header("User-Agent", "mrtimer-updater")
        .header("Accept", "application/vnd.github+json")
        .call()
    {
        Ok(r) => r,
        // No release published yet: nothing newer than this build.
        Err(ureq::Error::StatusCode(404)) => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let v: serde_json::Value = r.body_mut().read_json().map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().ok_or("No release found")?;
    if !newer(tag, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let want = asset_name();
    let find = |n: &str| {
        v["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"].as_str() == Some(n))).and_then(|x| x["browser_download_url"].as_str()).map(str::to_owned)
    };
    Ok(Some(Release {
        version: tag.trim_start_matches('v').to_owned(),
        page: v["html_url"].as_str().unwrap_or_default().to_owned(),
        asset_url: find(&want),
        sha_url: find(&format!("{want}.sha256")),
    }))
}

fn download(url: &str) -> Result<Vec<u8>, String> {
    let mut r = agent().get(url).header("User-Agent", "mrtimer-updater").call().map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    r.body_mut().with_config().limit(200 * 1024 * 1024).reader().read_to_end(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

/// The app's own path, read once at start. After an update renames the
/// running file to `.old`, `current_exe()` on Linux points at that, so
/// restart and the launcher must use this instead.
pub fn exe() -> Option<std::path::PathBuf> {
    static EXE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    EXE.get_or_init(|| std::env::current_exe().ok()).clone()
}

fn is_leftover(p: &std::path::Path) -> bool {
    matches!(p.extension().and_then(|x| x.to_str()), Some("old" | "update"))
}

/// Download, verify and swap the binary. Takes effect on next start.
pub fn install(rel: &Release) -> Result<(), String> {
    let url = rel.asset_url.as_deref().ok_or("No download for this platform; use the release page")?;
    let sha_url = rel.sha_url.as_deref().ok_or("Release has no checksum; refusing to install")?;
    let bin = download(url)?;
    let expected = String::from_utf8_lossy(&download(sha_url)?).split_whitespace().next().unwrap_or("").to_lowercase();
    let got: String = Sha256::digest(&bin).iter().map(|b| format!("{b:02x}")).collect();
    if expected.len() != 64 || got != expected {
        return Err("Checksum mismatch; update not installed".into());
    }
    let exe = exe().ok_or("Cannot find the app's own file")?;
    if is_leftover(&exe) {
        return Err("Restart Mr.Timer first, then update".into());
    }
    let new = exe.with_extension("update");
    let write = || -> std::io::Result<()> {
        use std::io::Write;
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o755);
        }
        let mut f = o.open(&new)?;
        f.write_all(&bin)?;
        // On disk before the swap, so a power cut cannot leave an empty app.
        f.sync_all()
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&new);
        return Err(format!("Cannot write next to the app ({e}). Download manually."));
    }
    let old = exe.with_extension("old");
    let _ = std::fs::remove_file(&old);
    // Renaming a running executable is allowed on Windows, macOS and Linux.
    std::fs::rename(&exe, &old).map_err(|e| e.to_string())?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        let _ = std::fs::remove_file(&new);
        return Err(e.to_string());
    }
    #[cfg(unix)]
    if let Some(dir) = exe.parent()
        && let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
    Ok(())
}

/// Remove the previous binary left by an update.
pub fn cleanup() {
    if let Some(exe) = exe()
        && !is_leftover(&exe) {
            let _ = std::fs::remove_file(exe.with_extension("old"));
            let _ = std::fs::remove_file(exe.with_extension("update"));
        }
}

pub fn restart() {
    if let Some(exe) = exe() {
        // The new copy waits for this one to quit before it takes over.
        let _ = std::process::Command::new(exe).env(crate::instance::RESTART_ENV, "1").spawn();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn versions() {
        assert!(super::newer("v0.2.0", "0.1.9"));
        assert!(super::newer("1.0.0", "0.9.9"));
        assert!(!super::newer("v0.1.0", "0.1.0"));
        assert!(!super::newer("0.0.9", "0.1.0"));
    }
}
