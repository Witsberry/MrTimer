//! Work screenshots: take one, shrink it, keep it as a WebP until it is
//! uploaded to the project's Drive folder.
//!
//! Each shot waits in `screenshots/pending/<project id>/<date>/<time>.webp`
//! for [`REVIEW_SECS`] so the user can delete it before anything leaves the
//! computer. After upload the local file is removed.
//!
//! Capture per platform:
//! - Linux on Wayland: the desktop's screenshot portal (the desktop may ask
//!   once for permission).
//! - Linux on X11: the root window through x11rb.
//! - Windows: GDI, every monitor.
//! - macOS: the system `screencapture` tool (asks once for Screen Recording).

use std::path::{Path, PathBuf};

/// Seconds a new shot waits before it may be uploaded.
pub const REVIEW_SECS: i64 = 120;
/// Widest side kept: enough to read text, small enough to upload often.
const MAX_W: u32 = 1600;
const THUMB_W: u32 = 360;
const QUALITY: f32 = 70.0;
/// Shots kept while they can't upload (about 60 KB each).
const MAX_PENDING: usize = 2000;

/// Pixels in RGBA order.
pub struct Frame {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

pub fn root() -> PathBuf {
    crate::store::dir().join("screenshots").join("pending")
}

/// Start of the error when the desktop refused: the app then offers
/// [`allow`].
pub const REFUSED: &str = "Your desktop blocked the screenshot";

/// Lets Mr.Timer take screenshots without asking each time, where the
/// desktop keeps such a permission (Linux portals). Blocking.
pub fn allow() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    return imp::allow();
    #[cfg(not(target_os = "linux"))]
    Err("Allow Mr.Timer in your system's privacy settings.".into())
}

/// Takes a screenshot now. Blocking: run it off the UI thread.
pub fn grab() -> Result<Frame, String> {
    imp::grab()
}

/// Shrinks to [`MAX_W`], encodes, and saves under the project's pending
/// folder. Returns the saved shot with a small thumbnail for review.
pub fn save(frame: &Frame, project: &str, at: chrono::DateTime<chrono::Local>) -> Result<PathBuf, String> {
    let big = scale(frame, MAX_W);
    let bytes = webp::Encoder::from_rgba(&big.rgba, big.w, big.h).encode(QUALITY);
    if bytes.is_empty() {
        return Err("Could not encode the screenshot".into());
    }
    let dir = root().join(safe(project)).join(at.format("%Y-%m-%d").to_string());
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Only this user may open them.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Some(top) = root().parent() {
            let _ = std::fs::set_permissions(top, std::fs::Permissions::from_mode(0o700));
        }
    }
    // Offline for weeks: keep the newest MAX_PENDING, drop the oldest.
    let waiting = pending();
    if waiting.len() >= MAX_PENDING {
        for old in &waiting[..waiting.len() + 1 - MAX_PENDING] {
            remove(&old.path);
        }
    }
    let path = dir.join(format!("{}.webp", at.format("%H-%M-%S")));
    // Written under another name, then renamed: a crash mid-write never
    // leaves a cut-off picture that would upload. The day folder can be
    // removed by an upload finishing at this moment; make it again once.
    let tmp = path.with_extension("tmp");
    let write = || std::fs::write(&tmp, &*bytes).and_then(|_| std::fs::rename(&tmp, &path));
    if let Err(e) = write() {
        if e.kind() != std::io::ErrorKind::NotFound {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.to_string());
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        write().map_err(|e| e.to_string())?;
    }
    Ok(path)
}

/// A small copy of a saved shot, for the review window.
pub fn thumbnail(path: &Path) -> Option<Frame> {
    let bytes = std::fs::read(path).ok()?;
    let img = webp::Decoder::new(&bytes).decode()?;
    let (w, h) = (img.width(), img.height());
    let rgba: Vec<u8> = if img.is_alpha() { img.to_vec() } else { img.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect() };
    if rgba.len() != (w * h * 4) as usize {
        return None;
    }
    Some(scale(&Frame { w, h, rgba }, THUMB_W))
}

/// A pending shot found on disk.
#[derive(Clone)]
pub struct Pending {
    pub path: PathBuf,
    pub project: String,
    /// `YYYY-MM-DD`, the day folder in Drive.
    pub day: String,
    pub name: String,
    pub modified: i64,
}

/// Every shot waiting to upload, oldest first.
pub fn pending() -> Vec<Pending> {
    let mut out = Vec::new();
    let Ok(projects) = std::fs::read_dir(root()) else { return out };
    for p in projects.flatten() {
        let project = p.file_name().to_string_lossy().into_owned();
        let Ok(days) = std::fs::read_dir(p.path()) else { continue };
        for d in days.flatten() {
            let day = d.file_name().to_string_lossy().into_owned();
            let Ok(files) = std::fs::read_dir(d.path()) else { continue };
            for f in files.flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                if !name.ends_with(".webp") {
                    continue;
                }
                let modified = f
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_secs() as i64);
                out.push(Pending { path: f.path(), project: project.clone(), day: day.clone(), name, modified });
            }
        }
    }
    out.sort_by(|a, b| (a.day.as_str(), a.name.as_str()).cmp(&(b.day.as_str(), b.name.as_str())));
    out
}

/// Removes a shot and any day or project folder it leaves empty.
pub fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
    let mut dir = path.parent();
    for _ in 0..2 {
        match dir {
            Some(d) if std::fs::remove_dir(d).is_ok() => dir = d.parent(),
            _ => break,
        }
    }
}

/// Project ids are already safe; this guards against anything else.
fn safe(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

/// Box-filter downscale to at most `max_w` wide (never up).
fn scale(f: &Frame, max_w: u32) -> Frame {
    if f.w <= max_w {
        return Frame { w: f.w, h: f.h, rgba: f.rgba.clone() };
    }
    let (w, h) = (max_w, ((f.h as u64 * max_w as u64) / f.w as u64).max(1) as u32);
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let (y0, y1) = ((y as u64 * f.h as u64 / h as u64) as u32, (((y + 1) as u64 * f.h as u64 / h as u64) as u32).max(y * f.h / h + 1));
        for x in 0..w {
            let (x0, x1) = ((x as u64 * f.w as u64 / w as u64) as u32, (((x + 1) as u64 * f.w as u64 / w as u64) as u32).max(x * f.w / w + 1));
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            for sy in y0..y1.min(f.h) {
                let row = (sy * f.w) as usize * 4;
                for sx in x0..x1.min(f.w) {
                    let i = row + sx as usize * 4;
                    for (a, v) in acc.iter_mut().zip(&f.rgba[i..i + 4]) {
                        *a += *v as u32;
                    }
                    n += 1;
                }
            }
            let o = ((y * w + x) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (acc[c] / n.max(1)) as u8;
            }
        }
    }
    Frame { w, h, rgba: out }
}

#[cfg_attr(windows, allow(dead_code))]
fn from_png(bytes: &[u8]) -> Result<Frame, String> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().map_err(|e| e.to_string())?;
    let mut buf = vec![0; r.output_buffer_size().ok_or("Screenshot too large")?];
    let info = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let px = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Indexed => return Err("Unexpected screenshot format".into()),
    };
    Ok(Frame { w: info.width, h: info.height, rgba })
}

// ------------------------------------------------------------------ Linux
#[cfg(target_os = "linux")]
mod imp {
    use super::Frame;
    use std::collections::HashMap;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    pub fn grab() -> Result<Frame, String> {
        // Under XWayland (the "prefer X11" setting) the X server only sees
        // X windows, so a Wayland session always goes through the portal.
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("MRTIMER_WAYLAND_DISPLAY").is_some();
        if wayland { portal() } else { x11() }
    }

    fn x11() -> Result<Frame, String> {
        let (conn, screen) = x11rb::connect(None).map_err(|e| e.to_string())?;
        let s = conn.setup().roots.get(screen).ok_or("No X screen")?;
        let (w, h) = (s.width_in_pixels, s.height_in_pixels);
        let img = conn
            .get_image(ImageFormat::Z_PIXMAP, s.root, 0, 0, w, h, !0)
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| e.to_string())?;
        let n = w as usize * h as usize;
        if img.data.len() < n * 4 {
            return Err(format!("Unsupported X display depth {}", img.depth));
        }
        // 24/32-bit TrueColor is BGRX in memory on every desktop in use.
        let rgba = img.data[..n * 4].as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0], 255]).collect();
        Ok(Frame { w: w as u32, h: h as u32, rgba })
    }

    /// org.freedesktop.portal.Screenshot, non-interactive. The portal saves
    /// a PNG (often into ~/Pictures); we read it and delete it.
    /// A request the portal hasn't answered yet. While one is open no other
    /// is made, so a stalled desktop can't pile up waiting threads.
    static WAITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    fn portal() -> Result<Frame, String> {
        use std::sync::atomic::Ordering;
        if WAITING.swap(true, Ordering::AcqRel) {
            return Err("Still waiting for the desktop to answer the last screenshot".into());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let r = portal_request();
            WAITING.store(false, Ordering::Release);
            let _ = tx.send(r);
        });
        rx.recv_timeout(std::time::Duration::from_secs(60))
            .unwrap_or_else(|_| Err("The desktop did not answer the screenshot request".into()))
    }

    fn portal_request() -> Result<Frame, String> {
        let err = |e: zbus::Error| format!("Screenshot portal: {e}");
        static CONN: std::sync::OnceLock<Option<zbus::blocking::Connection>> = std::sync::OnceLock::new();
        let conn = CONN.get_or_init(|| zbus::blocking::Connection::session().ok()).as_ref().ok_or("No D-Bus session")?;
        let mut token = [0u8; 6];
        let _ = getrandom::fill(&mut token);
        let token = format!("mrtimer{}", token.iter().map(|b| format!("{b:02x}")).collect::<String>());
        let sender = conn.unique_name().ok_or("No D-Bus name")?.trim_start_matches(':').replace('.', "_");
        let path = format!("/org/freedesktop/portal/desktop/request/{sender}/{token}");
        // Listen before asking, or a fast reply is missed.
        let req = zbus::blocking::Proxy::new(conn, "org.freedesktop.portal.Desktop", path.as_str(), "org.freedesktop.portal.Request").map_err(err)?;
        let mut replies = req.receive_signal("Response").map_err(err)?;
        let portal = zbus::blocking::Proxy::new(
            conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Screenshot",
        )
        .map_err(err)?;
        let mut opts: HashMap<&str, Value> = HashMap::new();
        opts.insert("handle_token", Value::from(token.as_str()));
        opts.insert("interactive", Value::from(false));
        let _: OwnedObjectPath = portal.call("Screenshot", &("", opts)).map_err(err)?;
        let msg = replies.next().ok_or("The screenshot portal did not answer")?;
        let (code, results): (u32, HashMap<String, OwnedValue>) = msg.body().deserialize().map_err(err)?;
        if code != 0 {
            // GNOME asks only while our window has focus, and only when it can
            // tell the window is Mr.Timer, which often fails.
            return Err(format!("{} (code {code}). Allow it in Settings, Work screenshots.", super::REFUSED));
        }
        let uri: String = results.get("uri").and_then(|v| String::try_from(v.clone()).ok()).ok_or("The portal returned no file")?;
        let file = std::path::PathBuf::from(percent_decode(uri.strip_prefix("file://").ok_or("The portal returned a non-local file")?));
        let bytes = std::fs::read(&file).map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&file);
        super::from_png(&bytes?)
    }

    /// The app id the portal knows us by, from the systemd scope desktops
    /// start apps in: `app-gnome-mrtimer-1234.scope` -> `mrtimer`.
    fn portal_app_id() -> Option<String> {
        let cg = std::fs::read_to_string("/proc/self/cgroup").ok()?;
        app_id_from_cgroup(&cg)
    }

    pub(super) fn app_id_from_cgroup(cg: &str) -> Option<String> {
        let unit = cg.lines().find_map(|l| l.strip_prefix("0::"))?.rsplit('/').next()?;
        let unit = unit.strip_suffix(".scope").or_else(|| unit.strip_suffix(".service"))?;
        let rest = unit.strip_prefix("app-")?;
        let rest = rest.split('@').next()?;
        let parts: Vec<&str> = rest.split('-').collect();
        // app-<launcher>-<id>-<random> or app-<launcher>-<id>@<random>
        let id = if unit.contains('@') {
            parts.get(1..)?.join("-")
        } else {
            parts.get(1..parts.len().saturating_sub(1))?.join("-")
        };
        let id = id.replace("\\x2d", "-");
        (!id.is_empty()).then_some(id)
    }

    /// Records "Mr.Timer may take screenshots" in the desktop's portal
    /// permissions, as the desktop's own Allow button would.
    pub fn allow() -> Result<(), String> {
        let id = portal_app_id().ok_or("Start Mr.Timer from your app menu, then try again.")?;
        let conn = zbus::blocking::Connection::session().map_err(|e| e.to_string())?;
        let store = zbus::blocking::Proxy::new(
            &conn,
            "org.freedesktop.impl.portal.PermissionStore",
            "/org/freedesktop/impl/portal/PermissionStore",
            "org.freedesktop.impl.portal.PermissionStore",
        )
        .map_err(|e| e.to_string())?;
        store
            .call::<_, _, ()>("SetPermission", &("screenshot", true, "screenshot", id.as_str(), vec!["yes"]))
            .map_err(|e| format!("Could not save the permission: {e}"))
    }

    fn percent_decode(s: &str) -> String {
        let b = s.as_bytes();
        let mut out = Vec::with_capacity(b.len());
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%'
                && i + 2 < b.len()
                && let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())
            {
                out.push(v);
                i += 3;
                continue;
            }
            out.push(b[i]);
            i += 1;
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    #[cfg(test)]
    #[test]
    fn app_id_from_scope() {
        let f = |s: &str| app_id_from_cgroup(s);
        assert_eq!(f("0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-gnome-mrtimer-640289.scope").as_deref(), Some("mrtimer"));
        assert_eq!(f("0::/x/app-gnome-com.witsberry.MrTimer-12.scope").as_deref(), Some("com.witsberry.MrTimer"));
        assert_eq!(f("0::/x/app-flatpak-org.foo.Bar@123.service").as_deref(), Some("org.foo.Bar"));
        assert_eq!(f("0::/x/snap.code.code-06bf.scope"), None);
        assert_eq!(f("0::/x/session-2.scope"), None);
    }

    #[cfg(test)]
    #[test]
    fn decodes_portal_paths() {
        assert_eq!(percent_decode("/home/a/Pictures/Screenshot%20from%202026.png"), "/home/a/Pictures/Screenshot from 2026.png");
        assert_eq!(percent_decode("/x%2"), "/x%2");
    }
}

// ---------------------------------------------------------------- Windows
#[cfg(windows)]
mod imp {
    use super::Frame;
    use std::ffi::c_void;
    type Handle = *mut c_void;

    #[repr(C)]
    struct BitmapInfoHeader {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bit_count: u16,
        compression: u32,
        size_image: u32,
        x_ppm: i32,
        y_ppm: i32,
        clr_used: u32,
        clr_important: u32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetSystemMetrics(i: i32) -> i32;
        fn GetDC(hwnd: Handle) -> Handle;
        fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
    }
    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateCompatibleDC(dc: Handle) -> Handle;
        fn CreateCompatibleBitmap(dc: Handle, w: i32, h: i32) -> Handle;
        fn SelectObject(dc: Handle, obj: Handle) -> Handle;
        fn BitBlt(dst: Handle, x: i32, y: i32, w: i32, h: i32, src: Handle, sx: i32, sy: i32, rop: u32) -> i32;
        fn GetDIBits(dc: Handle, bmp: Handle, start: u32, lines: u32, bits: *mut c_void, bi: *mut BitmapInfoHeader, usage: u32) -> i32;
        fn DeleteObject(obj: Handle) -> i32;
        fn DeleteDC(dc: Handle) -> i32;
    }

    pub fn grab() -> Result<Frame, String> {
        unsafe {
            // The virtual screen spans every monitor.
            let (x, y, w, h) = (GetSystemMetrics(76), GetSystemMetrics(77), GetSystemMetrics(78), GetSystemMetrics(79));
            if w <= 0 || h <= 0 {
                return Err("No screen to capture".into());
            }
            let screen = GetDC(std::ptr::null_mut());
            let mem = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(mem, bmp);
            let ok = BitBlt(mem, 0, 0, w, h, screen, x, y, 0x00CC_0020 | 0x4000_0000 /* SRCCOPY | CAPTUREBLT */);
            SelectObject(mem, old);
            let mut bi = BitmapInfoHeader {
                size: std::mem::size_of::<BitmapInfoHeader>() as u32,
                width: w,
                height: -h, // top-down rows
                planes: 1,
                bit_count: 32,
                compression: 0,
                size_image: 0,
                x_ppm: 0,
                y_ppm: 0,
                clr_used: 0,
                clr_important: 0,
            };
            let mut buf = vec![0u8; w as usize * h as usize * 4];
            let lines = if ok != 0 { GetDIBits(mem, bmp, 0, h as u32, buf.as_mut_ptr().cast(), &mut bi, 0) } else { 0 };
            DeleteObject(bmp);
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen);
            if lines == 0 {
                return Err("Windows refused the screenshot".into());
            }
            for p in buf.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
                p[3] = 255;
            }
            Ok(Frame { w: w as u32, h: h as u32, rgba: buf })
        }
    }
}

// ------------------------------------------------------------------ macOS
#[cfg(target_os = "macos")]
mod imp {
    use super::Frame;

    pub fn grab() -> Result<Frame, String> {
        let file = std::env::temp_dir().join(format!("mrtimer-shot-{}.png", std::process::id()));
        // -x: no sound, -m: main display. macOS asks once for Screen
        // Recording; until allowed it saves only the desktop background.
        let ok = std::process::Command::new("/usr/sbin/screencapture")
            .args(["-x", "-m", "-t", "png"])
            .arg(&file)
            .status()
            .map_err(|e| e.to_string())?
            .success();
        let bytes = std::fs::read(&file).map_err(|e| e.to_string());
        let _ = std::fs::remove_file(&file);
        if !ok {
            return Err("screencapture failed. Allow Mr.Timer under Privacy & Security, Screen Recording.".into());
        }
        super::from_png(&bytes?)
    }
}

#[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
mod imp {
    pub fn grab() -> Result<super::Frame, String> {
        Err("Screenshots are not supported on this system".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_down_and_keeps_aspect() {
        let f = Frame { w: 3200, h: 1800, rgba: vec![200; 3200 * 1800 * 4] };
        let s = scale(&f, 1600);
        assert_eq!((s.w, s.h), (1600, 900));
        assert!(s.rgba.iter().all(|v| *v == 200));
        let small = Frame { w: 800, h: 600, rgba: vec![1; 800 * 600 * 4] };
        assert_eq!(scale(&small, 1600).w, 800);
    }

    #[test]
    fn odd_sizes_do_not_panic() {
        let f = Frame { w: 1601, h: 3, rgba: vec![9; 1601 * 3 * 4] };
        let s = scale(&f, 1600);
        assert_eq!(s.w, 1600);
        assert_eq!(s.rgba.len(), (s.w * s.h * 4) as usize);
    }
}
