//! Visual system: tokens, fonts and egui style.
//!
//! Direction: the Witsberry app family (Centme's look) in Mr.Timer's own
//! colour. Warm-tinted neutrals, white cards that float on a soft canvas,
//! generous rounding, pill buttons and chips, Plus Jakarta Sans, and the
//! brand coral for the primary action, selection and "recording".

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
    /// Darker end of the brand gradient.
    pub accent_deep: Color32,
    /// Brand tint for selected rows, nav items and chips.
    pub accent_soft: Color32,
    pub on_accent: Color32,
    /// Card shadow colour.
    pub shadow: Color32,
    /// Signal colors for figures and tiles.
    pub cyan: Color32,
    pub violet: Color32,
    pub pink: Color32,
}

pub const DARK: Pal = Pal {
    bg: Color32::from_rgb(16, 13, 12),
    panel: Color32::from_rgb(21, 17, 16),
    surface: Color32::from_rgb(28, 23, 22),
    raised: Color32::from_rgb(37, 31, 29),
    hover: Color32::from_rgb(45, 38, 36),
    line: Color32::from_rgb(47, 40, 38),
    line_strong: Color32::from_rgb(64, 55, 52),
    text: Color32::from_rgb(247, 242, 239),
    muted: Color32::from_rgb(189, 178, 172),
    faint: Color32::from_rgb(133, 122, 116),
    rec: Color32::from_rgb(255, 106, 69),
    brk: Color32::from_rgb(245, 181, 71),
    good: Color32::from_rgb(60, 203, 147),
    warn: Color32::from_rgb(245, 181, 71),
    bad: Color32::from_rgb(255, 107, 110),
    invert_bg: Color32::from_rgb(247, 242, 239),
    invert_fg: Color32::from_rgb(16, 13, 12),
    accent: Color32::from_rgb(255, 106, 69),
    accent_deep: Color32::from_rgb(226, 54, 42),
    accent_soft: Color32::from_rgb(58, 32, 26),
    on_accent: Color32::from_rgb(255, 255, 255),
    shadow: Color32::from_black_alpha(90),
    cyan: Color32::from_rgb(95, 203, 240),
    violet: Color32::from_rgb(180, 166, 255),
    pink: Color32::from_rgb(240, 122, 187),
};

pub const LIGHT: Pal = Pal {
    bg: Color32::from_rgb(247, 244, 242),
    panel: Color32::from_rgb(255, 255, 255),
    surface: Color32::from_rgb(255, 255, 255),
    raised: Color32::from_rgb(243, 239, 236),
    hover: Color32::from_rgb(237, 232, 228),
    line: Color32::from_rgb(236, 230, 226),
    line_strong: Color32::from_rgb(221, 213, 208),
    text: Color32::from_rgb(29, 22, 19),
    muted: Color32::from_rgb(110, 98, 92),
    faint: Color32::from_rgb(163, 151, 143),
    rec: Color32::from_rgb(238, 72, 38),
    brk: Color32::from_rgb(214, 140, 18),
    good: Color32::from_rgb(17, 155, 104),
    warn: Color32::from_rgb(214, 140, 18),
    bad: Color32::from_rgb(226, 69, 75),
    invert_bg: Color32::from_rgb(29, 22, 19),
    invert_fg: Color32::from_rgb(247, 244, 242),
    accent: Color32::from_rgb(240, 78, 42),
    accent_deep: Color32::from_rgb(208, 45, 30),
    accent_soft: Color32::from_rgb(253, 235, 228),
    on_accent: Color32::from_rgb(255, 255, 255),
    shadow: Color32::from_rgba_premultiplied(30, 16, 10, 22),
    cyan: Color32::from_rgb(54, 160, 214),
    violet: Color32::from_rgb(107, 63, 231),
    pink: Color32::from_rgb(226, 85, 159),
};

pub fn pal(ctx: &egui::Context) -> Pal {
    if ctx.global_style().visuals.dark_mode { DARK } else { LIGHT }
}

/// Controls (fields, small buttons).
pub const R: u8 = 12;
/// Cards and panels.
pub const CARD_R: u8 = 18;

/// The soft lift under cards; nothing in dark mode, where cards stand out
/// by their lighter surface instead.
pub fn card_shadow(p: &Pal, dark: bool) -> Shadow {
    if dark { Shadow::NONE } else { Shadow { offset: [0, 4], blur: 18, spread: 0, color: p.shadow } }
}

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}
pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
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
/// Display weight for hero figures and titles.
pub fn fx(size: f32) -> FontId {
    FontId::new(size, bold())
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
    // Plus Jakarta Sans, the Witsberry app family's typeface (cut down to
    // Latin, punctuation and currency signs). Timers stay in Geist Mono.
    add("jakarta", crate::pdf::REGULAR);
    add("jakarta-medium", include_bytes!("../assets/fonts/PlusJakartaSans-Medium.ttf"));
    add("jakarta-semibold", crate::pdf::BOLD);
    add("jakarta-bold", include_bytes!("../assets/fonts/PlusJakartaSans-Bold.ttf"));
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
    defs.families.insert(FontFamily::Proportional, fam("jakarta"));
    defs.families.insert(medium(), fam("jakarta-medium"));
    defs.families.insert(semibold(), fam("jakarta-semibold"));
    defs.families.insert(bold(), fam("jakarta-bold"));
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
            (TextStyle::Heading, fx(22.0)),
            (TextStyle::Monospace, mono(13.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.spacing.button_padding = egui::vec2(14.0, 7.0);
        s.spacing.interact_size = egui::vec2(30.0, 34.0);
        s.spacing.window_margin = Margin::same(22);
        s.spacing.menu_margin = Margin::same(8);
        s.spacing.combo_height = 320.0;
        s.spacing.scroll.bar_width = 6.0;
        s.spacing.scroll.floating = true;
        s.animation_time = 0.16;

        let v = &mut s.visuals;
        v.dark_mode = dark;
        v.override_text_color = None;
        v.panel_fill = p.bg;
        v.window_fill = p.surface;
        v.window_stroke = if dark { Stroke::new(1.0, p.line) } else { Stroke::NONE };
        v.window_corner_radius = CornerRadius::same(22);
        v.menu_corner_radius = CornerRadius::same(14);
        v.window_shadow = Shadow { offset: [0, 18], blur: 48, spread: 0, color: Color32::from_black_alpha(if dark { 140 } else { 38 }) };
        v.popup_shadow = Shadow { offset: [0, 8], blur: 24, spread: 0, color: Color32::from_black_alpha(if dark { 120 } else { 28 }) };
        v.extreme_bg_color = p.raised;
        v.text_edit_bg_color = Some(p.raised);
        v.faint_bg_color = p.raised;
        v.hyperlink_color = p.accent;
        v.selection.bg_fill = p.accent.gamma_multiply(0.30);
        // Focused fields get a coral ring.
        v.selection.stroke = Stroke::new(1.5, p.accent);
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
        w.inactive.bg_stroke = Stroke::new(1.0, Color32::TRANSPARENT);
        w.inactive.fg_stroke = Stroke::new(1.0, p.text);
        w.inactive.corner_radius = r;
        w.inactive.expansion = 0.0;

        w.hovered.bg_fill = p.hover;
        w.hovered.weak_bg_fill = p.hover;
        w.hovered.bg_stroke = Stroke::new(1.0, p.line_strong);
        w.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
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
