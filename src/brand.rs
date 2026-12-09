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
    let h = if items.iter().any(|t| t.sub.is_some()) { 100.0 } else { 88.0 };
    let dark = ui.visuals().dark_mode;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for t in items {
            let (r, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
            let painter = ui.painter();
            let rad = CornerRadius::same(theme::CARD_R);
            painter.add(theme::card_shadow(p, dark).as_shape(r, rad));
            painter.rect(r, rad, p.surface, if dark { Stroke::new(1.0, p.line) } else { Stroke::NONE }, StrokeKind::Inside);
            // Accent chip: a soft disc with the colour at its heart.
            let c = pos2(r.left() + 25.0, r.top() + 24.0);
            painter.circle_filled(c, 11.0, theme::tint(t.accent, p.surface, 0.16));
            painter.circle_filled(c, 4.0, t.accent);
            painter.text(pos2(c.x + 18.0, c.y), Align2::LEFT_CENTER, t.caption, theme::fm(12.5), p.muted);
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
            let top = r.top() + 58.0 - lh * (lines.len() as f32 - 1.0) / 2.0 + if lines.len() > 1 { 4.0 } else { 0.0 };
            for (i, l) in lines.iter().enumerate() {
                painter.text(
                    pos2(r.left() + 16.0, top + lh * i as f32),
                    Align2::LEFT_CENTER,
                    *l,
                    theme::mono(size),
                    t.value_color.unwrap_or(p.text),
                );
            }
            if let Some(sub) = &t.sub {
                painter.text(pos2(r.left() + 16.0, r.bottom() - 16.0), Align2::LEFT_CENTER, sub, theme::f(11.5), p.faint);
            }
        }
    });
}

/// One figure inside the hero card.
pub struct HeroChip {
    pub caption: String,
    pub value: String,
}

/// The brand card at the top of a screen: a coral gradient with the main
/// figure large, and the supporting figures on frosted chips below it.
pub fn hero(ui: &mut Ui, p: &Pal, caption: &str, value: &str, note: &str, progress: Option<f32>, chips: &[HeroChip]) {
    let w = ui.available_width();
    let h = if chips.is_empty() { 120.0 } else { 186.0 };
    let (r, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
    let painter = ui.painter();
    let rad = 22.0;
    painter.add(
        egui::epaint::Shadow { offset: [0, 10], blur: 30, spread: 0, color: p.accent.gamma_multiply(0.30) }
            .as_shape(r, CornerRadius::same(rad as u8)),
    );
    gradient_fill(painter, &rrect_points(r, rad), r.left_top(), r.right_bottom(), p.accent, p.accent_deep);
    // A faint arc echoes the timer mark, kept inside the card.
    let ring_c = pos2(r.right() - 70.0, r.top() + 40.0);
    painter.with_clip_rect(r.shrink(2.0).intersect(painter.clip_rect())).circle_stroke(ring_c, 90.0, Stroke::new(26.0, Color32::from_white_alpha(14)));
    let white = Color32::WHITE;
    let soft = Color32::from_white_alpha(200);
    painter.text(r.left_top() + vec2(22.0, 24.0), Align2::LEFT_CENTER, caption, theme::fm(13.0), soft);
    painter.text(r.left_top() + vec2(20.0, 62.0), Align2::LEFT_CENTER, value, theme::mono(40.0), white);
    if !note.is_empty() {
        painter.text(r.right_top() + vec2(-22.0, 24.0), Align2::RIGHT_CENTER, note, theme::fm(12.5), soft);
    }
    if let Some(f) = progress {
        let bar = Rect::from_min_size(r.right_top() + vec2(-182.0, 56.0), vec2(160.0, 8.0));
        painter.rect_filled(bar, CornerRadius::same(4), Color32::from_white_alpha(46));
        let fw = (bar.width() * f.clamp(0.0, 1.0)).max(if f > 0.0 { 8.0 } else { 0.0 });
        painter.rect_filled(Rect::from_min_size(bar.min, vec2(fw, bar.height())), CornerRadius::same(4), white);
        painter.text(bar.right_bottom() + vec2(0.0, 14.0), Align2::RIGHT_CENTER, format!("{:.0}% of target", f * 100.0), theme::f(11.5), soft);
    }
    if chips.is_empty() {
        return;
    }
    let gap = 10.0;
    let n = chips.len() as f32;
    let cw = (r.width() - 40.0 - gap * (n - 1.0)) / n;
    for (i, c) in chips.iter().enumerate() {
        let cr = Rect::from_min_size(pos2(r.left() + 20.0 + (cw + gap) * i as f32, r.bottom() - 82.0), vec2(cw, 62.0));
        painter.rect_filled(cr, CornerRadius::same(14), Color32::from_white_alpha(34));
        painter.text(cr.left_top() + vec2(14.0, 19.0), Align2::LEFT_CENTER, &c.caption, theme::fm(11.5), soft);
        // Several currencies: show the first and count the rest.
        let mut parts = c.value.split(" + ");
        let first = parts.next().unwrap_or_default();
        let more = parts.count();
        let v = if more > 0 { format!("{first} +{more}") } else { first.to_owned() };
        let mut size = 19.0;
        let vw = painter.layout_no_wrap(v.clone(), theme::mono(size), white).size().x;
        if vw > cw - 26.0 {
            size = (size * (cw - 26.0) / vw).max(11.0);
        }
        painter.text(cr.left_top() + vec2(14.0, 42.0), Align2::LEFT_CENTER, v, theme::mono(size), white);
    }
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

// ---------------------------------------------------------------- sibling products

/// Outline of a rounded rectangle, clockwise from the top-left corner.
fn rrect_points(r: Rect, radius: f32) -> Vec<Pos2> {
    let rad = radius.min(r.width() / 2.0).min(r.height() / 2.0);
    let corners = [
        (pos2(r.left() + rad, r.top() + rad), 180.0f32),
        (pos2(r.right() - rad, r.top() + rad), 270.0),
        (pos2(r.right() - rad, r.bottom() - rad), 0.0),
        (pos2(r.left() + rad, r.bottom() - rad), 90.0),
    ];
    let mut pts = Vec::with_capacity(4 * 9);
    for (c, a0) in corners {
        for i in 0..=8 {
            let a = (a0 + 90.0 * i as f32 / 8.0).to_radians();
            pts.push(pos2(c.x + rad * a.cos(), c.y + rad * a.sin()));
        }
    }
    pts
}

/// Filled shape (convex outline) with a linear gradient from `from` (c0) to
/// `to` (c1), as a triangle fan with per-vertex colours.
fn gradient_fill(painter: &Painter, outline: &[Pos2], from: Pos2, to: Pos2, c0: Color32, c1: Color32) {
    let d = to - from;
    let len2 = d.length_sq().max(1e-3);
    let col = |p: Pos2| lerp_c(c0, c1, ((p - from).dot(d) / len2).clamp(0.0, 1.0));
    let center = outline.iter().fold(Pos2::ZERO, |a, p| a + p.to_vec2()) / outline.len() as f32;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(center, col(center));
    for p in outline {
        mesh.colored_vertex(*p, col(*p));
    }
    let n = outline.len() as u32;
    for i in 0..n {
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % n);
    }
    painter.add(Shape::mesh(mesh));
}

/// Centme's mark: a violet tile holding a "c" drawn as an open coin, with the
/// cent dot in its mouth (assets/brand/centme-mark.svg of the Centme app).
pub fn centme_mark(painter: &Painter, rect: Rect) {
    let s = rect.width() / 100.0;
    let p = |x: f32, y: f32| pos2(rect.min.x + x * s, rect.min.y + y * s);
    let tile = rrect_points(rect, 28.0 * s);
    gradient_fill(painter, &tile, rect.left_top(), rect.right_bottom(), Color32::from_rgb(0x8B, 0x5C, 0xFF), Color32::from_rgb(0x4E, 0x22, 0xC9));
    // Shine: white 22% at the top fading out by 55% height.
    let shine: Vec<Pos2> = tile.iter().map(|q| pos2(q.x, q.y.min(rect.top() + rect.height() * 0.55))).collect();
    gradient_fill(painter, &shine, rect.left_top(), pos2(rect.left(), rect.top() + rect.height() * 0.55), Color32::from_white_alpha(56), Color32::TRANSPARENT);
    // The "c": 270 degrees of a circle, open to the right.
    let w = 11.0 * s;
    let steps = 40;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let a = (-45.0 - 270.0 * i as f32 / steps as f32).to_radians();
            p(50.0 + 24.0 * a.cos(), 50.0 + 24.0 * a.sin())
        })
        .collect();
    painter.add(Shape::line(pts.clone(), Stroke::new(w, Color32::WHITE)));
    painter.circle_filled(pts[0], w / 2.0, Color32::WHITE);
    painter.circle_filled(pts[steps], w / 2.0, Color32::WHITE);
    painter.circle_filled(p(71.5, 50.0), 6.2 * s, Color32::WHITE);
}

/// RustPress's mark: an orange page with a folded corner and an "R".
pub fn rustpress_mark(painter: &Painter, rect: Rect) {
    let s = rect.width() / 64.0;
    let p = |x: f32, y: f32| pos2(rect.min.x + x * s, rect.min.y + y * s);
    let arc = |cx: f32, cy: f32, r: f32, a0: f32, a1: f32, out: &mut Vec<Pos2>| {
        for i in 0..=10 {
            let a = (a0 + (a1 - a0) * i as f32 / 10.0).to_radians();
            out.push(p(cx + r * a.cos(), cy + r * a.sin()));
        }
    };
    // Page: M15 0 H45 L64 19 V49 A15 15 0 0 1 49 64 H15 A15 15 0 0 1 0 49 V15 A15 15 0 0 1 15 0 Z
    let mut page = vec![p(15.0, 0.0), p(45.0, 0.0), p(64.0, 19.0)];
    arc(49.0, 49.0, 15.0, 0.0, 90.0, &mut page);
    arc(15.0, 49.0, 15.0, 90.0, 180.0, &mut page);
    arc(15.0, 15.0, 15.0, 180.0, 270.0, &mut page);
    painter.add(Shape::convex_polygon(page, Color32::from_rgb(0xD4, 0x47, 0x0F), Stroke::NONE));
    // Fold: M45 0 V12 A7 7 0 0 0 52 19 H64 Z
    let mut fold = vec![p(45.0, 0.0)];
    arc(52.0, 12.0, 7.0, 180.0, 90.0, &mut fold);
    fold.push(p(64.0, 19.0));
    painter.add(Shape::convex_polygon(fold, Color32::from_rgb(0x8F, 0x2E, 0x08), Stroke::NONE));
    // "R": M22 49 V15 H33 A10 10 0 0 1 33 35 H22 M31 35 L43 49
    let w = 7.0 * s;
    let mut r = vec![p(22.0, 49.0), p(22.0, 15.0)];
    arc(33.0, 25.0, 10.0, -90.0, 90.0, &mut r);
    r.push(p(22.0, 35.0));
    let ink = Color32::WHITE;
    for pair in r.windows(2) {
        round_line(painter, pair[0], pair[1], w, ink);
    }
    round_line(painter, p(31.0, 35.0), p(43.0, 49.0), w, ink);
}
