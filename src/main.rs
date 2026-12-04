// Hide the console window on Windows release builds.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod cli;
mod csvio;
mod model;
mod report;
mod store;
mod sync;
mod theme;
mod timefmt;
mod views;
mod widgets;

fn icon() -> eframe::egui::IconData {
    // 64x64 clock-face mark drawn at startup: no image decoder needed.
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    let c = (n as f32 - 1.0) / 2.0;
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x as f32 - c, y as f32 - c);
            let d = (dx * dx + dy * dy).sqrt();
            let i = (y * n + x) * 4;
            let mut px = None;
            if d <= 31.0 {
                px = Some([22, 23, 26, 255]);
            }
            if (d - 22.0).abs() <= 3.0 {
                px = Some([236, 236, 238, 255]);
            }
            // hand
            if dx.abs() <= 2.5 && (-15.0..=0.0).contains(&dy) {
                px = Some([236, 236, 238, 255]);
            }
            // recording dot
            let (rx, ry) = (x as f32 - 50.0, y as f32 - 13.0);
            if (rx * rx + ry * ry).sqrt() <= 8.0 {
                px = Some([255, 92, 57, 255]);
            }
            if let Some(p) = px {
                rgba[i..i + 4].copy_from_slice(&p);
            }
        }
    }
    eframe::egui::IconData { rgba, width: n as u32, height: n as u32 }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(code) = cli::run(&args) {
        std::process::exit(code);
    }
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("mrtimer")
            .with_app_id("mrtimer")
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([760.0, 520.0])
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native("mrtimer", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
