//! Visual system: tokens, fonts and egui style.
//!
//! Direction: an instrument with a pulse. Deep ink surfaces and hairline
//! borders, the brand coral for "recording" and primary actions, and a small
//! set of vivid signal colors that give each figure its own identity.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle,
};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: Color32,
    pub panel: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub hover: Color32,
    pub line: Color32,
    pub line_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    /// Recording / running.
    pub rec: Color32,
    pub brk: Color32,
    pub good: Color32,
    pub warn: Color32,
    pub bad: Color32,
    pub invert_bg: Color32,
    pub invert_fg: Color32,
    /// Brand coral: primary actions, selection, focus.
    pub accent: Color32,
    pub on_accent: Color32,
    /// Signal colors for figures and tiles.
    pub cyan: Color32,
    pub violet: Color32,
    pub pink: Color32,
}

pub const DARK: Pal = Pal {
    bg: Color32::from_rgb(12, 13, 17),
    panel: Color32::from_rgb(16, 17, 22),
    surface: Color32::from_rgb(21, 23, 29),
    raised: Color32::from_rgb(29, 32, 39),
    hover: Color32::from_rgb(36, 39, 48),
    line: Color32::from_rgb(34, 37, 45),
    line_strong: Color32::from_rgb(52, 56, 67),
    text: Color32::from_rgb(237, 238, 242),
    muted: Color32::from_rgb(146, 151, 164),
    faint: Color32::from_rgb(94, 99, 112),
    rec: Color32::from_rgb(255, 92, 57),
    brk: Color32::from_rgb(242, 181, 68),
    good: Color32::from_rgb(64, 214, 145),
    warn: Color32::from_rgb(242, 181, 68),
    bad: Color32::from_rgb(255, 99, 110),
    invert_bg: Color32::from_rgb(240, 241, 244),
    invert_fg: Color32::from_rgb(12, 13, 17),
    accent: Color32::from_rgb(255, 92, 57),
    on_accent: Color32::from_rgb(255, 255, 255),
    cyan: Color32::from_rgb(56, 200, 240),
    violet: Color32::from_rgb(156, 124, 255),
    pink: Color32::from_rgb(255, 102, 170),
};

pub const LIGHT: Pal = Pal {
    bg: Color32::from_rgb(247, 247, 245),
    panel: Color32::from_rgb(241, 241, 238),
    surface: Color32::from_rgb(255, 255, 255),
    raised: Color32::from_rgb(244, 244, 241),
    hover: Color32::from_rgb(236, 236, 232),
    line: Color32::from_rgb(228, 228, 223),
    line_strong: Color32::from_rgb(208, 208, 202),
    text: Color32::from_rgb(22, 23, 26),
    muted: Color32::from_rgb(104, 108, 116),
    faint: Color32::from_rgb(160, 163, 170),
    rec: Color32::from_rgb(232, 72, 38),
    brk: Color32::from_rgb(196, 140, 30),
    good: Color32::from_rgb(30, 150, 90),
    warn: Color32::from_rgb(196, 140, 30),
    bad: Color32::from_rgb(210, 60, 60),
    invert_bg: Color32::from_rgb(22, 23, 26),
    invert_fg: Color32::from_rgb(247, 247, 245),
    accent: Color32::from_rgb(240, 74, 40),
    on_accent: Color32::from_rgb(255, 255, 255),
    cyan: Color32::from_rgb(8, 145, 190),
    violet: Color32::from_rgb(112, 76, 230),
    pink: Color32::from_rgb(220, 50, 130),
};

pub fn pal(ctx: &egui::Context) -> Pal {
    if ctx.global_style().visuals.dark_mode { DARK } else { LIGHT }
}

pub const R: u8 = 8;

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}
pub fn medium() -> FontFamily {
    FontFamily::Name("medium".into())
}

pub fn f(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn fm(size: f32) -> FontId {
    FontId::new(size, medium())
}
pub fn fb(size: f32) -> FontId {
    FontId::new(size, semibold())
}
pub fn witsberry(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("witsberry".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// Optional system fallback so non-Latin names render instead of tofu.
fn system_fallback() -> Option<Vec<u8>> {
    let candidates: &[&str] = if cfg!(target_os = "windows") {
        &["C:\\Windows\\Fonts\\segoeui.ttf", "C:\\Windows\\Fonts\\arial.ttf"]
    } else if cfg!(target_os = "macos") {
        &["/System/Library/Fonts/Supplemental/Arial Unicode.ttf", "/Library/Fonts/Arial Unicode.ttf"]
    } else {
        &[
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        ]
    };
    candidates.iter().find_map(|p| std::fs::read(p).ok())
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut defs = FontDefinitions::empty();
    let mut add = |name: &str, bytes: &'static [u8]| {
        defs.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    add("geist", include_bytes!("../assets/fonts/Geist-Regular.ttf"));
    add("geist-medium", include_bytes!("../assets/fonts/Geist-Medium.ttf"));
    add("geist-semibold", include_bytes!("../assets/fonts/Geist-SemiBold.ttf"));
    add("geist-mono", include_bytes!("../assets/fonts/GeistMono-Medium.ttf"));
    // Witsberry's wordmark face, cut down to basic Latin (12 KB).
    add("archivo-wb", include_bytes!("../assets/fonts/Archivo-Witsberry.ttf"));
    // Sinhala and Tamil, shared with the PDF writer. System fonts cover the
    // other scripts.
    add("noto-sinhala", crate::pdf::SINHALA);
    add("noto-tamil", crate::pdf::TAMIL);
    let fallback = system_fallback().map(|b| {
        defs.font_data.insert("fallback".into(), Arc::new(FontData::from_owned(b)));
        "fallback".to_string()
    });
    let fam = |main: &str| {
        let mut v = vec![main.to_string(), "noto-sinhala".into(), "noto-tamil".into()];
        v.extend(fallback.clone());
        v
    };
    defs.families.insert(FontFamily::Proportional, fam("geist"));
    defs.families.insert(medium(), fam("geist-medium"));
    defs.families.insert(semibold(), fam("geist-semibold"));
    defs.families.insert(FontFamily::Monospace, fam("geist-mono"));
    defs.families.insert(FontFamily::Name("witsberry".into()), vec!["archivo-wb".into()]);
    ctx.set_fonts(defs);
}

pub fn apply(ctx: &egui::Context, dark: bool) {
    let p = if dark { DARK } else { LIGHT };
    ctx.set_theme(if dark { egui::Theme::Dark } else { egui::Theme::Light });
    ctx.global_style_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, f(11.5)),
            (TextStyle::Body, f(13.5)),
            (TextStyle::Button, fm(13.0)),
            (TextStyle::Heading, fb(20.0)),
            (TextStyle::Monospace, mono(13.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(12.0, 6.0);
        s.spacing.interact_size = egui::vec2(28.0, 30.0);
        s.spacing.window_margin = Margin::same(16);
        s.spacing.menu_margin = Margin::same(6);
        s.spacing.combo_height = 320.0;
        s.spacing.scroll.bar_width = 6.0;
        s.spacing.scroll.floating = true;
        s.animation_time = 0.12;

        let v = &mut s.visuals;
        v.dark_mode = dark;
        v.override_text_color = None;
        v.panel_fill = p.bg;
        v.window_fill = p.surface;
        v.window_stroke = Stroke::new(1.0, p.line_strong);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_shadow = Shadow { offset: [0, 10], blur: 32, spread: 0, color: Color32::from_black_alpha(if dark { 120 } else { 40 }) };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 30 }) };
        v.extreme_bg_color = p.surface;
        v.text_edit_bg_color = Some(p.surface);
        v.faint_bg_color = p.panel;
        v.hyperlink_color = p.accent;
        v.selection.bg_fill = p.accent.gamma_multiply(0.35);
        v.selection.stroke = Stroke::new(1.0, p.accent);
        v.warn_fg_color = p.warn;
        v.error_fg_color = p.bad;
        v.button_frame = true;
        v.text_cursor.stroke = Stroke::new(1.5, p.rec);

        let r = CornerRadius::same(R);
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = p.surface;
        w.noninteractive.weak_bg_fill = p.surface;
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
        w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
        w.noninteractive.corner_radius = r;

        w.inactive.bg_fill = p.raised;
        w.inactive.weak_bg_fill = p.raised;
        w.inactive.bg_stroke = Stroke::new(1.0, p.line);
        w.inactive.fg_stroke = Stroke::new(1.0, p.text);
        w.inactive.corner_radius = r;
        w.inactive.expansion = 0.0;

        w.hovered.bg_fill = p.hover;
        w.hovered.weak_bg_fill = p.hover;
        w.hovered.bg_stroke = Stroke::new(1.0, p.line_strong);
        w.hovered.fg_stroke = Stroke::new(1.0, p.text);
        w.hovered.corner_radius = r;
        w.hovered.expansion = 0.0;

        w.active.bg_fill = p.line_strong;
        w.active.weak_bg_fill = p.line_strong;
        w.active.bg_stroke = Stroke::new(1.0, p.faint);
        w.active.fg_stroke = Stroke::new(1.0, p.text);
        w.active.corner_radius = r;
        w.active.expansion = 0.0;

        w.open = w.hovered;
    });
}

pub fn project_color(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// Tinted background for a project chip.
pub fn tint(c: Color32, bg: Color32, amount: f32) -> Color32 {
    let l = |a: u8, b: u8| (a as f32 * amount + b as f32 * (1.0 - amount)).round() as u8;
    Color32::from_rgb(l(c.r(), bg.r()), l(c.g(), bg.g()), l(c.b(), bg.b()))
}
