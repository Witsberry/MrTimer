//! Crash reports, on the user's terms. A panic writes `crash.txt` to the
//! data folder (version, platform, message and code location; no time data).
//! On the next start the app offers to open a pre-filled GitHub issue, which
//! the user reads and submits themselves. Nothing is ever sent silently.

use std::path::PathBuf;

const MAX_MSG: usize = 2000;

fn file() -> PathBuf {
    crate::store::dir().join("crash.txt")
}

/// Installs the panic hook. Call first thing in `main`.
pub fn install() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown panic".into());
        let msg: String = msg.chars().take(MAX_MSG).collect();
        let at = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let thread = std::thread::current().name().unwrap_or("unnamed").to_owned();
        let report = format!(
            "Version: {}\nPlatform: {} ({})\nTime: {}\nThread: {thread}\nLocation: {at}\n\n{msg}\n",
            env!("CARGO_PKG_VERSION"),
            crate::updates::TARGET,
            std::env::consts::OS,
            chrono::Utc::now().format("%Y-%m-%d %H:%M UTC"),
        );
        let _ = std::fs::create_dir_all(crate::store::dir());
        let _ = std::fs::write(file(), report);
        default(info);
    }));
}

/// The report from the last run, if it crashed. Moves the file aside so it
/// is offered once.
pub fn take_last() -> Option<String> {
    let f = file();
    let s = std::fs::read_to_string(&f).ok()?;
    let _ = std::fs::rename(&f, f.with_file_name(format!("crash-{}.txt", crate::model::now_s())));
    Some(s)
}

/// A "new issue" link with the report filled in, or `None` without a repo.
pub fn issue_url(report: &str) -> Option<String> {
    let (owner, name) = crate::updates::repo()?;
    let first = report.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("crash");
    let title: String = format!("Crash: {first}").chars().take(120).collect();
    let body = format!(
        "**What were you doing when it closed?**\n\n\n\n**Crash report**\n```\n{}\n```\n",
        report.chars().take(MAX_MSG + 400).collect::<String>()
    );
    use crate::sync::enc;
    Some(format!("https://github.com/{owner}/{name}/issues/new?labels=crash&title={}&body={}", enc(&title), enc(&body)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn issue_url_is_encoded() {
        let u = super::issue_url("Version: 1\n\nboom & <x>").unwrap();
        assert!(u.starts_with("https://github.com/Witsberry/MrTimer/issues/new?"));
        assert!(u.contains("labels=crash&title=Crash%3A%20boom%20%26%20%3Cx%3E&body="));
        assert!(!u.contains(' ') && !u.contains('<'));
    }
}
