//! Linux desktop integration: a launcher entry, the app icon in every size
//! and the `.mrtimer` file type, all under ~/.local/share (no root needed).
//! Release builds refresh it on start when it is missing or points at an old
//! path, so the dock and app grid show the Mr.Timer icon on GNOME, KDE etc.

use std::path::PathBuf;

const ICONS: &[(u32, &[u8])] = &[
    (16, include_bytes!("../assets/brand/png/mrtimer-16.png")),
    (32, include_bytes!("../assets/brand/png/mrtimer-32.png")),
    (48, include_bytes!("../assets/brand/png/mrtimer-48.png")),
    (64, include_bytes!("../assets/brand/png/mrtimer-64.png")),
    (128, include_bytes!("../assets/brand/png/mrtimer-128.png")),
    (256, include_bytes!("../assets/brand/png/mrtimer-256.png")),
    (512, include_bytes!("../assets/brand/png/mrtimer-512.png")),
];
const SVG: &[u8] = include_bytes!("../assets/brand/mrtimer-mark.svg");

const MIME_XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-mrtimer">
    <comment>Mr.Timer backup</comment>
    <icon name="mrtimer"/>
    <glob pattern="*.mrtimer"/>
  </mime-type>
</mime-info>
"#;

fn share() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")))
}

fn desktop_file() -> Option<PathBuf> {
    share().map(|s| s.join("applications/mrtimer.desktop"))
}

/// Exec value per the Desktop Entry spec: quote, backslash-escape `"` `` ` ``
/// `$` `\` inside the quotes, then escape that as a string value
/// (`\` → `\\`), and double `%` (field codes).
fn exec_arg(exe: &str) -> String {
    let mut inner = String::new();
    for c in exe.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            inner.push('\\');
        }
        inner.push(c);
    }
    format!("\"{}\"", inner.replace('\\', "\\\\").replace('%', "%%"))
}

fn entry(exe: &str) -> String {
    let exe = exec_arg(exe);
    format!(
        "[Desktop Entry]
Type=Application
Name=Mr.Timer
GenericName=Time Tracker
Comment=Time, kept honestly.
Exec={exe} %f
Icon=mrtimer
Terminal=false
Categories=Office;ProjectManagement;
Keywords=time;tracker;timesheet;timer;hours;
MimeType=application/x-mrtimer;
StartupWMClass=mrtimer
StartupNotify=true
Actions=toggle;break;

[Desktop Action toggle]
Name=Start / stop timer
Exec={exe} toggle

[Desktop Action break]
Name=Take a break
Exec={exe} break
"
    )
}

/// Writes the launcher, icons and file type. Returns the .desktop path.
pub fn install() -> Result<PathBuf, String> {
    let share = share().ok_or("no home folder")?;
    let exe = crate::updates::exe().ok_or("cannot find the app's own file")?;
    if exe.to_string_lossy().contains(['\n', '\r']) {
        return Err("the app's path contains a line break".into());
    }
    let w = |p: PathBuf, bytes: &[u8]| -> Result<(), String> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))
    };
    for (n, png) in ICONS {
        w(share.join(format!("icons/hicolor/{n}x{n}/apps/mrtimer.png")), png)?;
        w(share.join(format!("icons/hicolor/{n}x{n}/mimetypes/application-x-mrtimer.png")), png)?;
    }
    w(share.join("icons/hicolor/scalable/apps/mrtimer.svg"), SVG)?;
    w(share.join("mime/packages/mrtimer.xml"), MIME_XML.as_bytes())?;
    let df = share.join("applications/mrtimer.desktop");
    w(df.clone(), entry(&exe.to_string_lossy()).as_bytes())?;
    // Refresh caches; each tool is optional.
    let quiet = |cmd: &str, args: &[&std::ffi::OsStr]| {
        let _ = std::process::Command::new(cmd)
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    };
    quiet("update-mime-database", &[share.join("mime").as_os_str()]);
    quiet("update-desktop-database", &[share.join("applications").as_os_str()]);
    quiet("gtk-update-icon-cache", &["-f".as_ref(), "-t".as_ref(), share.join("icons/hicolor").as_os_str()]);
    Ok(df)
}

/// Removes what `install` wrote.
pub fn uninstall() -> Result<(), String> {
    let share = share().ok_or("no home folder")?;
    let mut files = vec![
        share.join("applications/mrtimer.desktop"),
        share.join("icons/hicolor/scalable/apps/mrtimer.svg"),
        share.join("mime/packages/mrtimer.xml"),
    ];
    for (n, _) in ICONS {
        files.push(share.join(format!("icons/hicolor/{n}x{n}/apps/mrtimer.png")));
        files.push(share.join(format!("icons/hicolor/{n}x{n}/mimetypes/application-x-mrtimer.png")));
    }
    for f in files {
        let _ = std::fs::remove_file(f);
    }
    let _ = std::process::Command::new("update-mime-database").arg(share.join("mime")).status();
    Ok(())
}

/// On start (release builds): install or repair the launcher if it is
/// missing or points at another binary. Never blocks the window.
pub fn ensure() {
    if cfg!(debug_assertions) || std::env::var_os("MRTIMER_NO_DESKTOP").is_some() {
        return;
    }
    let Some(exe) = crate::updates::exe() else { return };
    // Never point the launcher at a file an update is about to remove.
    if matches!(exe.extension().and_then(|x| x.to_str()), Some("old" | "update")) || exe.to_string_lossy().contains(['\n', '\r']) {
        return;
    }
    let Some(df) = desktop_file() else { return };
    let want = entry(&exe.to_string_lossy());
    if std::fs::read_to_string(&df).map(|s| s == want).unwrap_or(false) {
        return;
    }
    std::thread::spawn(|| {
        let _ = install();
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn entry_quotes_path() {
        let e = super::entry("/opt/my apps/mrtimer");
        assert!(e.contains("Exec=\"/opt/my apps/mrtimer\" %f"));
        assert!(e.contains("Icon=mrtimer"));
        assert!(e.contains("StartupWMClass=mrtimer"));
    }

    #[test]
    fn exec_escapes_special_chars() {
        assert_eq!(super::exec_arg("/a/50%/b"), "\"/a/50%%/b\"");
        assert_eq!(super::exec_arg("/a/$x"), "\"/a/\\\\$x\"");
    }
}
