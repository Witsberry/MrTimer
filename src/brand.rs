//! Brand drawing: the Mr.Timer mark and the Witsberry logo, painted from the
//! same geometry as assets/brand/*.svg (tools/brand.py), so they stay sharp at
//! any size without an image decoder.

use crate::theme::{self, Pal};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, pos2, vec2,
};

pub const NAME: &str = "Mr.Timer";
pub const TAGLINE: &str = "Time, kept honestly.";

pub const CORAL_A: Color32 = Color32::from_rgb(255, 138, 76);
pub const CORAL_B: Color32 = Color32::from_rgb(255, 77, 46);
const INK: Color32 = Color32::from_rgb(15, 17, 21);
const TILE: Color32 = Color32::from_rgb(24, 26, 32);
const PAPER: Color32 = Color32::from_rgb(244, 244, 241);
const TRACK: Color32 = Color32::from_rgb(44, 48, 57);
pub const BERRY: Color32 = Color32::from_rgb(155, 45, 127);

/// Full sweep of the dial in the mark, in degrees.
const SWEEP: f32 = 300.0;

fn lerp_c(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Maps the mark's 100x100 design space into `rect`.
struct Space {
    o: Pos2,
    s: f32,
}

impl Space {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        pos2(self.o.x + x * self.s, self.o.y + y * self.s)
    }
    fn polar(&self, deg: f32, r: f32) -> Pos2 {
        let a = (deg - 90.0).to_radians();
        self.p(50.0 + r * a.cos(), 55.0 + r * a.sin())
    }
}

/// Stopwatch glyph. `progress` 0..1 draws the arc that far round (the hand
/// follows it); `ink` is the body color.
pub fn glyph(painter: &Painter, rect: Rect, progress: f32, ink: Color32, track: Color32, alpha: f32) {
    let s = rect.width() / 100.0;
    let sp = Space { o: rect.min, s };
    let a = |c: Color32| c.gamma_multiply(alpha);
    // Crown, stem and side button.
    painter.rect_filled(Rect::from_min_size(sp.p(44.0, 13.0), vec2(12.0, 6.5) * s), CornerRadius::same((2.4 * s) as u8), a(ink));
    painter.rect_filled(Rect::from_min_size(sp.p(47.6, 18.0), vec2(4.8, 9.0) * s), 0.0, a(ink));
    round_line(painter, sp.p(71.2, 29.6), sp.p(75.8, 25.0), 5.0 * s, a(ink));
    // Dial track.
    painter.circle_stroke(sp.p(50.0, 55.0), 26.5 * s, Stroke::new(8.0 * s, a(track)));
    // Tracked time: coral arc with round caps.
    let sweep = SWEEP * progress.clamp(0.0, 1.0);
    if sweep > 0.5 {
        let steps = ((sweep / 3.0) as usize).max(2);
        let mut prev = sp.polar(0.0, 26.5);
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let p = sp.polar(sweep * t, 26.5);
            let c = lerp_c(CORAL_A, CORAL_B, t * sweep / SWEEP);
            painter.line_segment([prev, p], Stroke::new(8.0 * s, a(c)));
            painter.circle_filled(p, 4.0 * s - 0.2, a(c));
            prev = p;
        }
        painter.circle_filled(sp.polar(0.0, 26.5), 4.0 * s, a(CORAL_A));
    }
    // Hand and hub.
    let end = sweep.max(0.0);
    round_line(painter, sp.p(50.0, 55.0), sp.polar(end, 14.5), 5.2 * s, a(ink));
    painter.circle_filled(sp.p(50.0, 55.0), 4.6 * s, a(ink));
    // Playhead.
    if progress > 0.02 {
        let ph = sp.polar(end, 26.5);
        painter.circle_filled(ph, 5.6 * s + 1.1 * s, a(INK));
        painter.circle_filled(ph, 5.6 * s - 1.1 * s, a(ink));
    }
}

fn round_line(painter: &Painter, a: Pos2, b: Pos2, w: f32, c: Color32) {
    painter.line_segment([a, b], Stroke::new(w, c));
    painter.circle_filled(a, w / 2.0, c);
    painter.circle_filled(b, w / 2.0, c);
}

/// The app icon: ink tile with the glyph. `pop` 0..1 scales the tile in.
pub fn mark(painter: &Painter, rect: Rect, progress: f32, pop: f32) {
    let pop = pop.clamp(0.0, 1.2);
    if pop <= 0.0 {
        return;
    }
    let r = Rect::from_center_size(rect.center(), rect.size() * pop);
    let s = r.width() / 100.0;
    let radius = (23.0 + 20.0 * (1.0 - pop.min(1.0))) * s;
    painter.rect(r, CornerRadius::same(radius as u8), TILE, Stroke::new(1.0, Color32::from_white_alpha(16)), StrokeKind::Inside);
    // Soft top sheen.
    let top = Rect::from_min_max(r.min, pos2(r.max.x, r.center().y));
    painter.rect_filled(top.shrink(1.0), CornerRadius { nw: radius as u8, ne: radius as u8, sw: 0, se: 0 }, Color32::from_white_alpha(5));
    let g = Rect::from_min_size(pos2(r.min.x + 6.0 * s, r.min.y + 3.0 * s), vec2(88.0, 88.0) * s);
    glyph(painter, g, progress, PAPER, TRACK, pop.min(1.0));
}

/// "Mr.Timer" with the full stop in coral. Returns the width used.
pub fn wordmark(painter: &Painter, left_center: Pos2, size: f32, ink: Color32, alpha: f32) -> f32 {
    let font = theme::fb(size);
    let mut x = left_center.x;
    for (t, c) in [("Mr", ink), (".", CORAL_B), ("Timer", ink)] {
        let g = painter.layout_no_wrap(t.to_owned(), font.clone(), c.gamma_multiply(alpha));
        let w = g.size().x;
        painter.galley(pos2(x, left_center.y - g.size().y / 2.0), g, c);
        x += w - size * 0.02;
    }
    x - left_center.x
}

// ---------------------------------------------------------------- witsberry

fn cubic(p0: Pos2, p1: Pos2, p2: Pos2, p3: Pos2, n: usize) -> Vec<Pos2> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let u = 1.0 - t;
            let v = p0.to_vec2() * (u * u * u) + p1.to_vec2() * (3.0 * u * u * t) + p2.to_vec2() * (3.0 * u * t * t) + p3.to_vec2() * (t * t * t);
            v.to_pos2()
        })
        .collect()
}

/// Witsberry's berry mark in a `size` square. `ground` is the color behind
/// it (the "w" and leaf outline are cut in it).
pub fn witsberry_mark(painter: &Painter, rect: Rect, ink: Color32, ground: Color32) {
    let s = rect.width() / 200.0;
    let p = |x: f32, y: f32| pos2(rect.min.x + x * s, rect.min.y + y * s);
    painter.circle_filled(p(100.0, 110.0), 78.0 * s, BERRY);
    let w = 20.0 * s;
    for seg in [[(100.0, 58.0), (100.0, 104.0)], [(52.0, 92.0), (76.0, 148.0)], [(76.0, 148.0), (100.0, 104.0)], [(100.0, 104.0), (124.0, 148.0)], [(124.0, 148.0), (148.0, 92.0)]] {
        round_line(painter, p(seg[0].0, seg[0].1), p(seg[1].0, seg[1].1), w, ground);
    }
    let mut leaf = cubic(p(100.0, 56.0), p(100.0, 36.0), p(116.0, 24.0), p(138.0, 20.0), 16);
    leaf.extend(cubic(p(138.0, 20.0), p(138.0, 44.0), p(122.0, 56.0), p(100.0, 56.0), 16).into_iter().skip(1));
    painter.add(Shape::convex_polygon(leaf.clone(), ink, Stroke::NONE));
    painter.add(Shape::closed_line(leaf, Stroke::new(6.0 * s, ground)));
}

/// Witsberry mark + "witsberry" wordmark in Archivo, `h` tall.
pub fn witsberry_logo(ui: &mut Ui, h: f32, ink: Color32, ground: Color32) -> egui::Response {
    let font = theme::witsberry(h * 0.77);
    let g = ui.painter().layout_no_wrap("witsberry".into(), font, ink);
    let (r, resp) = ui.allocate_exact_size(vec2(h * 1.27 + g.size().x, h), egui::Sense::click());
    witsberry_mark(ui.painter(), Rect::from_min_size(r.min, vec2(h, h)), ink, ground);
    let y = r.center().y - g.size().y / 2.0 + h * 0.04;
    ui.painter().galley(pos2(r.min.x + h * 1.27, y), g, ink);
    resp
}

// ---------------------------------------------------------------- tiles

pub struct Tile<'a> {
    pub caption: &'a str,
    pub value: String,
    pub accent: Color32,
    pub value_color: Option<Color32>,
    pub sub: Option<String>,
}

/// A row of figure tiles sharing the available width.
pub fn tiles(ui: &mut Ui, p: &Pal, items: &[Tile]) {
    if items.is_empty() {
        return;
    }
    let gap = 12.0;
    let n = items.len() as f32;
    let w = ((ui.available_width() - gap * (n - 1.0)) / n).max(110.0);
    let h = if items.iter().any(|t| t.sub.is_some()) { 92.0 } else { 80.0 };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for t in items {
            let (r, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
            let painter = ui.painter();
            painter.rect(
                r,
                CornerRadius::same(12),
                theme::tint(t.accent, p.surface, 0.07),
                Stroke::new(1.0, theme::tint(t.accent, p.line, 0.22)),
                StrokeKind::Inside,
            );
            // Accent chip.
            let chip = Rect::from_min_size(r.min + vec2(14.0, 15.0), vec2(8.0, 8.0));
            painter.rect_filled(chip.expand(3.0), CornerRadius::same(4), t.accent.gamma_multiply(0.22));
            painter.rect_filled(chip, CornerRadius::same(2), t.accent);
            painter.text(pos2(chip.right() + 10.0, chip.center().y), Align2::LEFT_CENTER, t.caption, theme::fm(12.0), p.muted);
            // One line per currency; shrink long values to fit narrow tiles.
            let lines: Vec<&str> = t.value.split(" + ").collect();
            let room = w - 28.0;
            let mut size: f32 = match lines.len() {
                1 => 24.0,
                2 => 17.0,
                _ => 14.0,
            };
            let widest = lines
                .iter()
                .map(|l| painter.layout_no_wrap((*l).to_owned(), theme::mono(size), p.text).size().x)
                .fold(0.0, f32::max);
            if widest > room {
                size = (size * room / widest).max(11.0);
            }
            let lh = size * 1.15;
            let top = r.top() + 50.0 - lh * (lines.len() as f32 - 1.0) / 2.0 + if lines.len() > 1 { 4.0 } else { 0.0 };
            for (i, l) in lines.iter().enumerate() {
                painter.text(
                    pos2(r.left() + 14.0, top + lh * i as f32),
                    Align2::LEFT_CENTER,
                    *l,
                    theme::mono(size),
                    t.value_color.unwrap_or(p.text),
                );
            }
            if let Some(sub) = &t.sub {
                painter.text(pos2(r.left() + 14.0, r.bottom() - 16.0), Align2::LEFT_CENTER, sub, theme::f(11.5), p.faint);
            }
        }
    });
}

/// Ease-out cubic.
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Ease-out with a small overshoot.
pub fn ease_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

/// Part of a 0..1 timeline mapped to 0..1.
pub fn part(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}
