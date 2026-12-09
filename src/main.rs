// Hide the console window on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod activity;
mod app;
mod brand;
mod capture;
mod crash;
mod instance;
mod invoice;
mod pdf;
#[cfg(target_os = "linux")]
mod desktop;
mod cli;
mod csvio;
mod db;
mod model;
mod platform;
mod report;
mod store;
mod sync;
mod theme;
mod timefmt;
mod tray;
mod updates;
mod views;
mod widgets;
mod xlsx;

pub fn app_icon() -> eframe::egui::IconData {
    // Pre-rendered from assets/brand/mrtimer-mark.svg by tools/brand.py.
    eframe::egui::IconData { rgba: include_bytes!("../assets/icons/app-256.rgba").to_vec(), width: 256, height: 256 }
}

fn main() -> eframe::Result {
    // TLS for Drive sync, holidays and updates.
    #[allow(deprecated)] // ring provider: no post-quantum key exchange, but no C toolchain or big binary
    let _ = rustls::crypto::ring::default_provider().install_default();
    crash::install();
    // Remember our own path before anything (an update) can rename it.
    let _ = updates::exe();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = cli::run(&args) {
        std::process::exit(code);
    }
    // Wayland gives apps no way to hide or raise their own window, which a
    // tray app needs. If asked, start under XWayland instead: winit picks
    // X11 when WAYLAND_DISPLAY is absent. It is restored in App::new so
    // anything we launch (browser, file manager) still sees Wayland.
    #[cfg(target_os = "linux")]
    if store::load_settings().prefer_x11 && std::env::var_os("DISPLAY").is_some()
        && let Some(w) = std::env::var_os("WAYLAND_DISPLAY") {
            // SAFETY: still single-threaded here.
            unsafe {
                std::env::set_var("MRTIMER_WAYLAND_DISPLAY", w);
                std::env::remove_var("WAYLAND_DISPLAY");
            }
        }
    // One copy at a time: a second launch shows the running one instead.
    let restarted = std::env::var_os(instance::RESTART_ENV).is_some();
    // SAFETY: still single-threaded here.
    unsafe { std::env::remove_var(instance::RESTART_ENV) };
    if !instance::claim(restarted) {
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    desktop::ensure();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Mr.Timer")
            .with_app_id("mrtimer")
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([760.0, 520.0])
            .with_icon(app_icon()),
        ..Default::default()
    };
    eframe::run_native("mrtimer", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
