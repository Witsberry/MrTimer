//! OS queries polled by the activity watcher: which app is in front, and
//! whether the screen is locked. Each returns `None` when the platform can't
//! tell, so callers degrade gracefully.

/// Human readable name of the frontmost application.
pub fn active_app() -> Option<String> {
    imp::active_app().map(|s| pretty(&s)).filter(|s| !s.is_empty())
}

pub fn screen_locked() -> Option<bool> {
    imp::screen_locked()
}

/// `code.exe` / `org.gnome.Nautilus` / `firefox_firefox` -> `Code` / `Nautilus` / `Firefox`
fn pretty(raw: &str) -> String {
    let s = raw.trim();
    let s = s.rsplit(['\\', '/']).next().unwrap_or(s);
    let s = s.strip_suffix(".exe").or_else(|| s.strip_suffix(".EXE")).unwrap_or(s);
    let s = if s.contains('.') && !s.contains(' ') { s.rsplit('.').next().unwrap_or(s) } else { s };
    let s = s.split('_').next().unwrap_or(s);
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

// ------------------------------------------------------------------ Linux
#[cfg(target_os = "linux")]
mod imp {
    use std::process::Command;
    use std::sync::OnceLock;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};

    fn run(cmd: &str, args: &[&str]) -> Option<String> {
        let out = Command::new(cmd).args(args).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn json_str(v: &serde_json::Value, key: &str) -> Option<String> {
        v.get(key)?.as_str().map(str::to_owned).filter(|s| !s.is_empty())
    }

    fn sway_focused(v: &serde_json::Value) -> Option<String> {
        if v.get("focused").and_then(|f| f.as_bool()) == Some(true) && v.get("pid").is_some() {
            return json_str(v, "app_id").or_else(|| v.get("window_properties").and_then(|w| json_str(w, "class")));
        }
        for key in ["nodes", "floating_nodes"] {
            if let Some(arr) = v.get(key).and_then(|n| n.as_array())
                && let Some(x) = arr.iter().find_map(sway_focused) {
                    return Some(x);
                }
        }
        None
    }

    fn x11_active() -> Option<String> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let atom = |n: &[u8]| conn.intern_atom(true, n).ok()?.reply().ok().map(|r| r.atom);
        let active = atom(b"_NET_ACTIVE_WINDOW")?;
        let reply = conn.get_property(false, root, active, AtomEnum::WINDOW, 0, 1).ok()?.reply().ok()?;
        let win = reply.value32()?.next().filter(|w| *w != 0)?;
        let class = conn.get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256).ok()?.reply().ok()?;
        // WM_CLASS = instance\0class\0 ; the class is the nicer name.
        let parts: Vec<&[u8]> = class.value.split(|b| *b == 0).filter(|p| !p.is_empty()).collect();
        parts.last().map(|p| String::from_utf8_lossy(p).into_owned())
    }

    pub fn active_app() -> Option<String> {
        if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
            let v: serde_json::Value = serde_json::from_str(&run("hyprctl", &["activewindow", "-j"])?).ok()?;
            return json_str(&v, "class");
        }
        if std::env::var_os("SWAYSOCK").is_some() {
            let v: serde_json::Value = serde_json::from_str(&run("swaymsg", &["-t", "get_tree"])?).ok()?;
            return sway_focused(&v);
        }
        // GNOME on Wayland exposes nothing by default; the "Focused Window
        // D-Bus" shell extension does, so try it before falling back to X11.
        if std::env::var_os("WAYLAND_DISPLAY").is_some()
            && let Some(x) = gnome_focused() {
                return Some(x);
            }
        x11_active()
    }

    fn gnome_focused() -> Option<String> {
        static CONN: OnceLock<Option<zbus::blocking::Connection>> = OnceLock::new();
        let conn = CONN.get_or_init(|| zbus::blocking::Connection::session().ok()).as_ref()?;
        let p = zbus::blocking::Proxy::new(
            conn,
            "org.gnome.Shell",
            "/org/gnome/shell/extensions/FocusedWindow",
            "org.gnome.shell.extensions.FocusedWindow",
        )
        .ok()?;
        let s: String = p.call("Get", &()).ok()?;
        let v: serde_json::Value = serde_json::from_str(&s).ok()?;
        json_str(&v, "wm_class").or_else(|| json_str(&v, "title"))
    }

    pub fn screen_locked() -> Option<bool> {
        // systemd-logind knows for GNOME, KDE, and most lockers.
        static SYS: OnceLock<Option<zbus::blocking::Connection>> = OnceLock::new();
        if let Some(conn) = SYS.get_or_init(|| zbus::blocking::Connection::system().ok()).as_ref()
            && let Ok(p) = zbus::blocking::Proxy::new(
                conn,
                "org.freedesktop.login1",
                "/org/freedesktop/login1/session/auto",
                "org.freedesktop.login1.Session",
            )
                && let Ok(b) = p.get_property::<bool>("LockedHint")
                    && b {
                        return Some(true);
                    }
        static SES: OnceLock<Option<zbus::blocking::Connection>> = OnceLock::new();
        let conn = SES.get_or_init(|| zbus::blocking::Connection::session().ok()).as_ref()?;
        for (dest, path, iface) in [
            ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver", "org.gnome.ScreenSaver"),
            ("org.freedesktop.ScreenSaver", "/ScreenSaver", "org.freedesktop.ScreenSaver"),
        ] {
            if let Ok(p) = zbus::blocking::Proxy::new(conn, dest, path, iface)
                && let Ok(b) = p.call::<_, _, bool>("GetActive", &()) {
                    return Some(b);
                }
        }
        Some(false)
    }
}

// ---------------------------------------------------------------- Windows
#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    type Handle = *mut c_void;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetForegroundWindow() -> Handle;
        fn GetWindowThreadProcessId(hwnd: Handle, pid: *mut u32) -> u32;
        fn OpenInputDesktop(flags: u32, inherit: i32, access: u32) -> Handle;
        fn SwitchDesktop(desk: Handle) -> i32;
        fn CloseDesktop(desk: Handle) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn QueryFullProcessImageNameW(p: Handle, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
        fn CloseHandle(h: Handle) -> i32;
    }

    pub fn active_app() -> Option<String> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return None;
            }
            let h = OpenProcess(0x1000 /* PROCESS_QUERY_LIMITED_INFORMATION */, 0, pid);
            if h.is_null() {
                return None;
            }
            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(h);
            (ok != 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
        }
    }

    pub fn screen_locked() -> Option<bool> {
        unsafe {
            // The input desktop can't be opened/switched to while Winlogon's
            // secure desktop (lock screen) is active.
            let d = OpenInputDesktop(0, 0, 0x0100 /* DESKTOP_SWITCHDESKTOP */);
            if d.is_null() {
                return Some(true);
            }
            let ok = SwitchDesktop(d);
            CloseDesktop(d);
            Some(ok == 0)
        }
    }
}

// ------------------------------------------------------------------ macOS
#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::{c_char, c_void};
    type CFRef = *const c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGSessionCopyCurrentDictionary() -> CFRef;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(alloc: CFRef, s: *const c_char, enc: u32) -> CFRef;
        fn CFDictionaryGetValue(d: CFRef, key: CFRef) -> CFRef;
        fn CFBooleanGetValue(b: CFRef) -> u8;
        fn CFRelease(r: CFRef);
    }

    pub fn active_app() -> Option<String> {
        let ws = objc2_app_kit::NSWorkspace::sharedWorkspace();
        let app = ws.frontmostApplication()?;
        app.localizedName().map(|n| n.to_string())
    }

    pub fn screen_locked() -> Option<bool> {
        unsafe {
            let d = CGSessionCopyCurrentDictionary();
            if d.is_null() {
                return None;
            }
            let key = CFStringCreateWithCString(std::ptr::null(), c"CGSSessionScreenIsLocked".as_ptr(), 0x0800_0100);
            let v = CFDictionaryGetValue(d, key);
            let locked = !v.is_null() && CFBooleanGetValue(v) != 0;
            CFRelease(key);
            CFRelease(d);
            Some(locked)
        }
    }
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
mod imp {
    pub fn active_app() -> Option<String> {
        None
    }
    pub fn screen_locked() -> Option<bool> {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        assert_eq!(super::pretty("C:\\Program Files\\Code\\Code.exe"), "Code");
        assert_eq!(super::pretty("org.gnome.Nautilus"), "Nautilus");
        assert_eq!(super::pretty("firefox_firefox"), "Firefox");
        assert_eq!(super::pretty("Google Chrome"), "Google Chrome");
    }
}
