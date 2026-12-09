//! Small custom-painted widgets: vector icons, buttons, chips, switches.
//! Painting our own keeps the binary free of icon fonts and image decoders.

use crate::theme::{self, R, pal};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Play,
    Stop,
    Cup,
    Plus,
    Left,
    Right,
    Trash,
    Check,
    Cloud,
    Compact,
    Expand,
    Edit,
    Dot,
    Cross,
    // Navigation.
    Clock,
    Grid,
    Folder,
    Calendar,
    Chart,
    Apps,
    Gear,
    Camera,
}

pub fn paint_icon(p: &egui::Painter, r: Rect, icon: Icon, c: Color32) {
    let s = Stroke::new(1.6, c);
    let cn = r.center();
    let u = r.width().min(r.height()) / 16.0; // 16-unit grid
    let pt = |x: f32, y: f32| pos2(cn.x + (x - 8.0) * u, cn.y + (y - 8.0) * u);
    match icon {
        Icon::Play => {
            p.add(Shape::convex_polygon(vec![pt(4.5, 2.5), pt(13.5, 8.0), pt(4.5, 13.5)], c, Stroke::NONE));
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_min_max(pt(3.5, 3.5), pt(12.5, 12.5)), CornerRadius::same((2.0 * u) as u8), c);
        }
        Icon::Cup => {
            let body = Rect::from_min_max(pt(2.5, 6.0), pt(11.0, 13.5));
            p.rect_stroke(body, CornerRadius { nw: 0, ne: 0, sw: (3.0 * u) as u8, se: (3.0 * u) as u8 }, s, StrokeKind::Middle);
            p.add(egui::epaint::CubicBezierShape::from_points_stroke(
                [pt(11.0, 7.5), pt(14.5, 7.5), pt(14.5, 11.5), pt(11.0, 11.0)],
                false,
                Color32::TRANSPARENT,
                s,
            ));
            p.line_segment([pt(5.0, 2.0), pt(5.0, 4.0)], s);
            p.line_segment([pt(8.5, 2.0), pt(8.5, 4.0)], s);
        }
        Icon::Plus => {
            p.line_segment([pt(8.0, 3.0), pt(8.0, 13.0)], s);
            p.line_segment([pt(3.0, 8.0), pt(13.0, 8.0)], s);
        }
        Icon::Left => {
            p.add(Shape::line(vec![pt(10.0, 3.5), pt(5.5, 8.0), pt(10.0, 12.5)], s));
        }
        Icon::Right => {
            p.add(Shape::line(vec![pt(6.0, 3.5), pt(10.5, 8.0), pt(6.0, 12.5)], s));
        }
        Icon::Trash => {
            p.line_segment([pt(2.5, 4.5), pt(13.5, 4.5)], s);
            p.add(Shape::line(vec![pt(6.0, 4.5), pt(6.0, 2.5), pt(10.0, 2.5), pt(10.0, 4.5)], s));
            p.add(Shape::line(vec![pt(4.0, 4.5), pt(4.8, 13.5), pt(11.2, 13.5), pt(12.0, 4.5)], s));
        }
        Icon::Check => {
            p.add(Shape::line(vec![pt(3.0, 8.5), pt(6.5, 12.0), pt(13.0, 4.5)], Stroke::new(1.9, c)));
        }
        Icon::Cloud => {
            p.circle_filled(pt(5.5, 10.0), 3.0 * u, c);
            p.circle_filled(pt(9.0, 7.5), 4.2 * u, c);
            p.circle_filled(pt(12.2, 10.3), 2.7 * u, c);
            p.rect_filled(Rect::from_min_max(pt(5.5, 10.0), pt(12.2, 13.0)), 0.0, c);
        }
        Icon::Compact => {
            p.rect_stroke(Rect::from_min_max(pt(2.5, 3.5), pt(13.5, 12.5)), CornerRadius::same((2.0 * u) as u8), s, StrokeKind::Middle);
            p.rect_filled(Rect::from_min_max(pt(8.0, 8.0), pt(12.0, 11.0)), CornerRadius::same(1), c);
        }
        Icon::Expand => {
            p.add(Shape::line(vec![pt(9.5, 2.5), pt(13.5, 2.5), pt(13.5, 6.5)], s));
            p.add(Shape::line(vec![pt(6.5, 13.5), pt(2.5, 13.5), pt(2.5, 9.5)], s));
            p.line_segment([pt(13.5, 2.5), pt(9.0, 7.0)], s);
            p.line_segment([pt(2.5, 13.5), pt(7.0, 9.0)], s);
        }
        Icon::Edit => {
            p.add(Shape::line(vec![pt(3.0, 13.0), pt(3.5, 10.5), pt(11.0, 3.0), pt(13.0, 5.0), pt(5.5, 12.5), pt(3.0, 13.0)], s));
        }
        Icon::Dot => {
            p.circle_filled(cn, 3.5 * u, c);
        }
        Icon::Cross => {
            p.line_segment([pt(4.0, 4.0), pt(12.0, 12.0)], s);
            p.line_segment([pt(12.0, 4.0), pt(4.0, 12.0)], s);
        }
        Icon::Camera => {
            p.rect_stroke(Rect::from_min_max(pt(1.8, 4.8), pt(14.2, 13.2)), CornerRadius::same((2.4 * u) as u8), s, StrokeKind::Middle);
            p.add(Shape::line(vec![pt(5.4, 4.8), pt(6.4, 2.9), pt(9.6, 2.9), pt(10.6, 4.8)], s));
            p.circle_stroke(pt(8.0, 9.0), 2.5 * u, s);
        }
        Icon::Clock => {
            p.circle_stroke(cn, 6.2 * u, s);
            p.add(Shape::line(vec![pt(8.0, 4.6), pt(8.0, 8.0), pt(10.6, 9.6)], s));
        }
        Icon::Grid => {
            let r = Rect::from_min_max(pt(2.0, 2.5), pt(14.0, 13.5));
            p.rect_stroke(r, CornerRadius::same((2.5 * u) as u8), s, StrokeKind::Middle);
            p.line_segment([pt(2.0, 6.3), pt(14.0, 6.3)], s);
            p.line_segment([pt(6.5, 6.3), pt(6.5, 13.5)], s);
        }
        Icon::Folder => {
            p.add(Shape::closed_line(
                vec![pt(2.0, 4.0), pt(6.2, 4.0), pt(7.6, 5.6), pt(14.0, 5.6), pt(14.0, 13.0), pt(2.0, 13.0)],
                s,
            ));
        }
        Icon::Calendar => {
            p.rect_stroke(Rect::from_min_max(pt(2.0, 3.5), pt(14.0, 13.8)), CornerRadius::same((2.5 * u) as u8), s, StrokeKind::Middle);
            p.line_segment([pt(2.0, 6.8), pt(14.0, 6.8)], s);
            p.line_segment([pt(5.5, 2.0), pt(5.5, 4.5)], s);
            p.line_segment([pt(10.5, 2.0), pt(10.5, 4.5)], s);
        }
        Icon::Chart => {
            let w = Stroke::new(2.0 * u.max(0.9), c);
            p.line_segment([pt(4.0, 13.0), pt(4.0, 8.5)], w);
            p.line_segment([pt(8.0, 13.0), pt(8.0, 3.5)], w);
            p.line_segment([pt(12.0, 13.0), pt(12.0, 6.5)], w);
        }
        Icon::Apps => {
            for (x, y) in [(2.5, 2.5), (9.0, 2.5), (2.5, 9.0), (9.0, 9.0)] {
                p.rect_stroke(Rect::from_min_size(pt(x, y), egui::vec2(4.5 * u, 4.5 * u)), CornerRadius::same((1.5 * u) as u8), s, StrokeKind::Middle);
            }
        }
        Icon::Gear => {
            p.circle_stroke(cn, 2.3 * u, s);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let (sn, cs) = a.sin_cos();
                p.line_segment([cn + egui::vec2(cs, sn) * 4.6 * u, cn + egui::vec2(cs, sn) * 6.6 * u], Stroke::new(1.9 * u.max(0.9), c));
            }
            p.circle_stroke(cn, 4.6 * u, s);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// High-contrast inverted button. One per screen.
    Primary,
    /// Filled signal color: the stop / record action.
    Rec,
    /// Bordered neutral.
    Subtle,
    /// Text only until hovered.
    Ghost,
    Danger,
}

pub fn button(ui: &mut Ui, kind: Kind, icon: Option<Icon>, label: &str) -> Response {
    button_sized(ui, kind, icon, label, None)
}

pub fn button_sized(ui: &mut Ui, kind: Kind, icon: Option<Icon>, label: &str, min: Option<Vec2>) -> Response {
    let p = pal(ui.ctx());
    let font = if matches!(kind, Kind::Primary | Kind::Rec) { theme::fb(13.0) } else { theme::fm(13.0) };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, Color32::WHITE);
    let icon_w = if icon.is_some() { 14.0 + if label.is_empty() { 0.0 } else { 7.0 } } else { 0.0 };
    let pad = if label.is_empty() { 10.0 } else { 16.0 };
    let mut size = vec2(galley.size().x + icon_w + pad * 2.0, CONTROL_H);
    if let Some(m) = min {
        size = size.max(m);
    }
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if ui.is_rect_visible(rect) {
        let hov = resp.hovered();
        let down = resp.is_pointer_button_down_on();
        let (bg, fg, stroke) = match kind {
            Kind::Primary => (if hov { p.accent_deep } else { p.accent }, p.on_accent, Stroke::NONE),
            Kind::Rec => (if hov { p.accent_deep } else { p.rec }, p.on_accent, Stroke::NONE),
            Kind::Subtle => (if hov { p.hover } else { p.raised }, p.text, Stroke::NONE),
            Kind::Ghost => (if hov { p.raised } else { Color32::TRANSPARENT }, if hov { p.text } else { p.muted }, Stroke::NONE),
            Kind::Danger => (if hov { p.bad.gamma_multiply(0.16) } else { Color32::TRANSPARENT }, p.bad, Stroke::NONE),
        };
        let rr = if down { rect.shrink(1.0) } else { rect };
        let pill = CornerRadius::same((rr.height() / 2.0) as u8);
        // The brand buttons glow softly, like Centme's primary action.
        if matches!(kind, Kind::Primary | Kind::Rec) && ui.is_enabled() {
            let glow = egui::epaint::Shadow { offset: [0, 4], blur: 14, spread: 0, color: p.accent.gamma_multiply(if hov { 0.42 } else { 0.30 }) };
            ui.painter().add(glow.as_shape(rr, pill));
        }
        ui.painter().rect(rr, pill, bg, stroke, StrokeKind::Inside);
        let total = icon_w + galley.size().x;
        let mut x = rect.center().x - total / 2.0;
        if let Some(ic) = icon {
            paint_icon(ui.painter(), Rect::from_center_size(pos2(x + 7.0, rect.center().y), vec2(14.0, 14.0)), ic, fg);
            x += icon_w;
        }
        ui.painter().galley_with_override_text_color(pos2(x, rect.center().y - galley.size().y / 2.0), galley, fg);
        if resp.has_focus() {
            ui.painter().rect_stroke(rect.expand(2.0), CornerRadius::same((rect.height() / 2.0 + 2.0) as u8), Stroke::new(1.5, p.accent.gamma_multiply(0.5)), StrokeKind::Outside);
        }
    }
    resp
}

pub fn icon_button(ui: &mut Ui, icon: Icon, tip: &str) -> Response {
    let p = pal(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(tip);
    if resp.hovered() {
        ui.painter().circle_filled(rect.center(), 16.0, if matches!(icon, Icon::Trash) { p.bad.gamma_multiply(0.14) } else { p.raised });
    }
    let c = match icon {
        Icon::Trash if resp.hovered() => p.bad,
        _ if resp.hovered() => p.text,
        _ => p.muted,
    };
    paint_icon(ui.painter(), Rect::from_center_size(rect.center(), vec2(14.0, 14.0)), icon, c);
    resp
}

/// Color swatch + name, used everywhere a project is referenced.
pub fn project_label(ui: &mut Ui, color: Option<Color32>, name: &str, strong: bool) -> Response {
    let p = pal(ui.ctx());
    let font = if strong { theme::fm(13.5) } else { theme::f(13.5) };
    let text_c = if color.is_some() { p.text } else { p.muted };
    let galley = ui.painter().layout_no_wrap(name.to_owned(), font, text_c);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 16.0, 20.0), Sense::hover());
    let c = color.unwrap_or(p.faint);
    ui.painter().circle_filled(pos2(rect.left() + 4.0, rect.center().y), 4.0, c);
    ui.painter().galley(pos2(rect.left() + 16.0, rect.center().y - galley.size().y / 2.0), galley, text_c);
    resp
}

pub fn switch(ui: &mut Ui, on: &mut bool) -> Response {
    let p = pal(ui.ctx());
    let (rect, mut resp) = ui.allocate_exact_size(vec2(40.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let bg = theme::tint(p.accent, p.line_strong, t);
    ui.painter().rect_filled(rect, CornerRadius::same(12), bg);
    let x = egui::lerp(rect.left() + 12.0..=rect.right() - 12.0, t);
    let knob = pos2(x, rect.center().y);
    ui.painter().circle_filled(knob + vec2(0.0, 1.0), 9.0, Color32::from_black_alpha(30));
    ui.painter().circle_filled(knob, 9.0, Color32::WHITE);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// Segmented control. Returns true if changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut Ui, value: &mut T, items: &[(T, &str)]) -> bool {
    let p = pal(ui.ctx());
    let mut changed = false;
    let font = theme::fm(12.5);
    let widths: Vec<f32> =
        items.iter().map(|(_, l)| ui.painter().layout_no_wrap((*l).to_owned(), font.clone(), p.text).size().x + 26.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 8.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, 38.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(19), p.raised);
    let mut x = rect.left() + 4.0;
    for ((v, l), w) in items.iter().zip(widths) {
        let r = Rect::from_min_size(pos2(x, rect.top() + 4.0), vec2(w, rect.height() - 8.0));
        let resp = ui.interact(r, ui.scope_id().with(("seg", l)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let sel = *value == *v;
        let pill = CornerRadius::same(15);
        if sel {
            ui.painter().add(egui::epaint::Shadow { offset: [0, 2], blur: 8, spread: 0, color: p.accent.gamma_multiply(0.28) }.as_shape(r, pill));
            ui.painter().rect_filled(r, pill, p.accent);
        } else if resp.hovered() {
            ui.painter().rect_filled(r, pill, p.hover);
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, *l, font.clone(), if sel { p.on_accent } else { p.muted });
        if resp.clicked() && !sel {
            *value = *v;
            changed = true;
        }
        x += w;
    }
    changed
}

/// A labelled figure: small caption over a large number.
pub fn card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = pal(ui.ctx());
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(p.surface)
        .stroke(if dark { Stroke::new(1.0, p.line) } else { Stroke::NONE })
        .shadow(theme::card_shadow(&p, dark))
        .corner_radius(CornerRadius::same(theme::CARD_R))
        .inner_margin(egui::Margin::same(18))
        .show(ui, add)
        .inner
}

/// A card for a list of rows: the same floating surface, tighter padding.
pub fn list_card<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let p = pal(ui.ctx());
    let dark = ui.visuals().dark_mode;
    egui::Frame::new()
        .fill(p.surface)
        .stroke(if dark { Stroke::new(1.0, p.line) } else { Stroke::NONE })
        .shadow(theme::card_shadow(&p, dark))
        .corner_radius(CornerRadius::same(theme::CARD_R))
        .inner_margin(egui::Margin::symmetric(8, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// A soft accent disc with an icon, the lead of an empty state.
pub fn icon_disc(ui: &mut Ui, icon: Icon) {
    let p = pal(ui.ctx());
    let (r, _) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover());
    ui.painter().circle_filled(r.center(), 26.0, p.accent_soft);
    paint_icon(ui.painter(), Rect::from_center_size(r.center(), vec2(22.0, 22.0)), icon, p.accent);
}

/// A card saying there is nothing here yet, and what to do about it.
pub fn empty_state(ui: &mut Ui, icon: Icon, title: &str, hint: &str) {
    let p = pal(ui.ctx());
    list_card(ui, |ui| {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            icon_disc(ui, icon);
            ui.add_space(12.0);
            ui.label(egui::RichText::new(title).font(theme::fb(15.0)).color(p.text));
            ui.add_space(4.0);
            ui.label(egui::RichText::new(hint).font(theme::f(13.0)).color(p.muted));
        });
        ui.add_space(30.0);
    });
}

pub fn section_title(ui: &mut Ui, s: &str) {
    let p = pal(ui.ctx());
    ui.label(egui::RichText::new(s.to_uppercase()).font(theme::fb(11.0)).color(p.faint).extra_letter_spacing(1.0));
}

pub fn kbd(ui: &mut Ui, s: &str) {
    let p = pal(ui.ctx());
    let g = ui.painter().layout_no_wrap(s.to_owned(), theme::mono(10.5), p.faint);
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 10.0, 18.0), Sense::hover());
    ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(1.0, p.line_strong), StrokeKind::Inside);
    ui.painter().galley(r.center() - g.size() / 2.0, g, p.faint);
}

pub fn hline(ui: &mut Ui) {
    let p = pal(ui.ctx());
    let r = ui.available_rect_before_wrap();
    let y = ui.cursor().top();
    ui.painter().hline(r.x_range(), y, Stroke::new(1.0, p.line));
    ui.add_space(1.0);
}

/// Inner padding of every text field: 40 px tall with 13.5 px text.
pub const FIELD_MARGIN: egui::Margin = egui::Margin::symmetric(14, 11);
/// Height of buttons, pickers and single-line fields.
pub const CONTROL_H: f32 = 40.0;

/// A modal's card: roomy padding, generous rounding, a deep soft shadow.
pub fn modal_frame(ctx: &egui::Context) -> egui::Frame {
    let p = pal(ctx);
    let dark = ctx.global_style().visuals.dark_mode;
    egui::Frame::new()
        .fill(p.surface)
        .stroke(if dark { Stroke::new(1.0, p.line) } else { Stroke::NONE })
        .corner_radius(CornerRadius::same(24))
        .inner_margin(egui::Margin::same(26))
        .shadow(egui::epaint::Shadow { offset: [0, 20], blur: 56, spread: 0, color: Color32::from_black_alpha(if dark { 150 } else { 46 }) })
}

/// Text field with our own look (no default heavy frame).
pub fn field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let p = pal(ui.ctx());
    ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(egui::RichText::new(hint).color(p.faint))
            .desired_width(width)
            .margin(FIELD_MARGIN)
            .font(theme::f(13.5)),
    )
}

pub fn muted(ui: &mut Ui, s: impl Into<String>) -> Response {
    let p = pal(ui.ctx());
    ui.label(egui::RichText::new(s.into()).color(p.muted))
}

pub fn rounded_bar(ui: &Ui, r: Rect, frac: f32, c: Color32, track: Color32) {
    ui.painter().rect_filled(r, CornerRadius::same((r.height() / 2.0) as u8), track);
    if frac > 0.0 {
        let w = (r.width() * frac.clamp(0.0, 1.0)).max(r.height());
        ui.painter().rect_filled(
            Rect::from_min_size(r.min, vec2(w, r.height())),
            CornerRadius::same((r.height() / 2.0) as u8),
            c,
        );
    }
}


/// A date button that opens a month calendar. Returns true when the date
/// changed. Days after `max` (if given) are disabled.
pub fn date_picker(ui: &mut Ui, salt: &str, date: &mut chrono::NaiveDate, monday_first: bool, max: Option<chrono::NaiveDate>) -> bool {
    use chrono::{Datelike, Duration, NaiveDate};
    let p = pal(ui.ctx());
    let label = date.format("%a %-d %b %Y").to_string();
    let (rect, resp) = ui.allocate_exact_size(vec2(178.0, CONTROL_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hov = resp.hovered();
    ui.painter().rect(
        rect,
        CornerRadius::same(R),
        if hov { p.hover } else { p.raised },
        Stroke::new(1.0, if hov { p.line_strong } else { p.line }),
        StrokeKind::Inside,
    );
    // Small calendar glyph.
    let g = Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(12.0, 11.0));
    ui.painter().rect_stroke(g, CornerRadius::same(2), Stroke::new(1.4, p.muted), StrokeKind::Inside);
    ui.painter().hline(g.x_range(), g.top() + 3.5, Stroke::new(1.4, p.muted));
    ui.painter().text(pos2(rect.left() + 30.0, rect.center().y), Align2::LEFT_CENTER, label, theme::fm(13.0), p.text);

    let state_id = ui.make_persistent_id(("date-picker-month", salt));
    let mut changed = false;
    egui::Popup::menu(&resp)
        .id(ui.make_persistent_id(("date-picker", salt)))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            let mut month: NaiveDate = ui.data(|d| d.get_temp(state_id)).unwrap_or_else(|| date.with_day(1).unwrap());
            ui.set_width(252.0);
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(month.format("%B %Y").to_string()).font(theme::fm(13.5)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::Right, "Next month").clicked() {
                        month = crate::model::add_months(month, 1);
                    }
                    if icon_button(ui, Icon::Left, "Previous month").clicked() {
                        month = crate::model::add_months(month, -1);
                    }
                });
            });
            ui.add_space(6.0);
            let cell = 36.0;
            let names = if monday_first { ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"] } else { ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"] };
            let (hr, _) = ui.allocate_exact_size(vec2(cell * 7.0, 20.0), Sense::hover());
            for (i, n) in names.iter().enumerate() {
                ui.painter().text(pos2(hr.left() + cell * (i as f32 + 0.5), hr.center().y), Align2::CENTER_CENTER, *n, theme::f(11.0), p.faint);
            }
            let first = month;
            let offset = if monday_first { first.weekday().num_days_from_monday() } else { first.weekday().num_days_from_sunday() } as i64;
            let start = first - Duration::days(offset);
            let today = crate::model::today();
            for row in 0..6 {
                let (rr, _) = ui.allocate_exact_size(vec2(cell * 7.0, cell - 4.0), Sense::hover());
                for col in 0..7 {
                    let d = start + Duration::days(row * 7 + col);
                    let r = Rect::from_min_size(pos2(rr.left() + cell * col as f32, rr.top()), vec2(cell, cell - 4.0)).shrink(2.0);
                    let disabled = max.is_some_and(|m| d > m);
                    let resp = ui.interact(r, state_id.with((row, col)), if disabled { Sense::hover() } else { Sense::click() });
                    let sel = d == *date;
                    let bg = if sel {
                        p.accent
                    } else if resp.hovered() && !disabled {
                        p.hover
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(r, CornerRadius::same(8), bg);
                    let fg = if sel {
                        p.on_accent
                    } else if disabled {
                        p.line_strong
                    } else if d.month() != month.month() {
                        p.faint
                    } else {
                        p.text
                    };
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, d.day().to_string(), theme::fm(12.5), fg);
                    if d == today && !sel {
                        ui.painter().circle_filled(pos2(r.center().x, r.bottom() - 4.0), 1.8, p.accent);
                    }
                    if resp.clicked() {
                        *date = d;
                        changed = true;
                        ui.close();
                    }
                }
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (label, d) in [("Today", today), ("Yesterday", today - Duration::days(1))] {
                    if button(ui, Kind::Subtle, None, label).clicked() {
                        *date = d;
                        changed = true;
                        ui.close();
                    }
                }
            });
            ui.data_mut(|dm| dm.insert_temp(state_id, month));
        });
    if changed {
        ui.data_mut(|dm| dm.insert_temp(state_id, date.with_day(1).unwrap()));
    }
    if !egui::Popup::is_id_open(ui.ctx(), ui.make_persistent_id(("date-picker", salt))) && !changed {
        ui.data_mut(|dm| dm.insert_temp(state_id, date.with_day(1).unwrap()));
    }
    changed
}

/// A compact paid switch: a small toggle and the word "Paid" / "Unpaid".
/// Painted into `rect` (about 84x22) so it fits inside table rows.
/// Returns true when clicked.
pub fn paid_switch(ui: &mut Ui, rect: Rect, id: egui::Id, paid: bool) -> bool {
    let p = pal(ui.ctx());
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if paid { "Paid · click to mark unpaid" } else { "Unpaid · click to mark paid" });
    let hov = resp.hovered();
    let t = ui.ctx().animate_bool_responsive(id, paid);
    let bg = if paid { theme::tint(p.good, p.surface, 0.16) } else if hov { p.hover } else { Color32::TRANSPARENT };
    let border = if paid { p.good.gamma_multiply(0.5) } else { p.line_strong };
    ui.painter().rect(rect, CornerRadius::same(11), bg, Stroke::new(1.0, border), StrokeKind::Inside);
    // Mini toggle.
    let tr = Rect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), vec2(20.0, 12.0));
    let track = egui::lerp(egui::Rgba::from(p.line_strong)..=egui::Rgba::from(p.good), t);
    ui.painter().rect_filled(tr, CornerRadius::same(6), Color32::from(track));
    let kx = egui::lerp(tr.left() + 6.0..=tr.right() - 6.0, t);
    ui.painter().circle_filled(pos2(kx, tr.center().y), 4.2, if paid { p.surface } else { p.text });
    ui.painter().text(
        pos2(tr.right() + 7.0, rect.center().y),
        Align2::LEFT_CENTER,
        if paid { "Paid" } else { "Unpaid" },
        theme::fm(11.5),
        if paid { p.good } else { p.muted },
    );
    resp.clicked()
}
