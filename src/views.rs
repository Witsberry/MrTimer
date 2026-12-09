//! The six main screens.

use crate::app::{App, View, ago};
use crate::model::{self, AbsenceKind, Id, Kind, now_s};
use crate::store::Theme;
use crate::theme::{self, Pal, pal};
use crate::timefmt;
use crate::widgets::{self as w, Icon};
use chrono::{Datelike, Duration, NaiveDate};
use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Range {
    ThisWeek,
    LastWeek,
    ThisMonth,
    LastMonth,
    ThisYear,
    All,
}

impl Range {
    pub fn dates(self, monday: bool) -> (NaiveDate, NaiveDate) {
        let t = model::today();
        let ws = model::week_start(t, monday);
        let ms = model::month_start(t);
        match self {
            Range::ThisWeek => (ws, ws + Duration::days(7)),
            Range::LastWeek => (ws - Duration::days(7), ws),
            Range::ThisMonth => (ms, model::add_months(ms, 1)),
            Range::LastMonth => (model::add_months(ms, -1), ms),
            Range::ThisYear => (NaiveDate::from_ymd_opt(t.year(), 1, 1).unwrap(), NaiveDate::from_ymd_opt(t.year() + 1, 1, 1).unwrap()),
            Range::All => (NaiveDate::from_ymd_opt(1970, 1, 2).unwrap(), t + Duration::days(1)),
        }
    }
}

fn tile(caption: &'static str, value: &str, accent: Color32, value_color: Option<Color32>) -> crate::brand::Tile<'static> {
    crate::brand::Tile { caption, value: value.to_owned(), accent, value_color, sub: None }
}

fn header(ui: &mut Ui, title: &str, sub: &str) {
    let p = pal(ui.ctx());
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(title).font(theme::fb(22.0)).color(p.text));
        if !sub.is_empty() {
            ui.label(RichText::new(sub).color(p.muted));
        }
    });
}

fn nav(app: &mut App, ui: &mut Ui, is_current: bool) {
    if !is_current && w::button(ui, w::Kind::Subtle, None, "Today").on_hover_text("T").clicked() {
        app.go_today();
    }
    if w::icon_button(ui, Icon::Right, "Next (→)").clicked() {
        app.step(1);
    }
    if w::icon_button(ui, Icon::Left, "Previous (←)").clicked() {
        app.step(-1);
    }
}

/// Column captions at the top of a table card. Column 0 is left-aligned,
/// the rest right-aligned to their column's end.
fn table_header(ui: &mut Ui, width: f32, cols: &[f32], titles: &[&str]) {
    let p = pal(ui.ctx());
    let (hr, _) = ui.allocate_exact_size(vec2(width, 34.0), Sense::hover());
    let mut x0 = hr.left();
    for (i, (t, w)) in titles.iter().zip(cols).enumerate() {
        let (x, align) = if i == 0 { (x0 + 16.0, Align2::LEFT_CENTER) } else { (x0 + w - 12.0, Align2::RIGHT_CENTER) };
        ui.painter().text(pos2(x, hr.center().y), align, *t, theme::fb(10.5), p.faint);
        x0 += w;
    }
    ui.painter().hline(hr.x_range().shrink(8.0), hr.bottom(), Stroke::new(1.0, p.line));
    ui.add_space(4.0);
}

fn pcolor(app: &App, id: &Option<Id>, p: &Pal) -> Color32 {
    app.data.project(id).map(|x| theme::project_color(x.color)).unwrap_or(p.faint)
}

impl App {
    // =====================================================================
    // Day
    // =====================================================================
    pub fn view_day(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let day = self.day;
        let now = now_s();
        let (a, b) = model::day_range(day);
        let today = model::today();
        let title = match (day - today).num_days() {
            0 => "Today".to_owned(),
            -1 => "Yesterday".to_owned(),
            1 => "Tomorrow".to_owned(),
            _ => day.format("%A").to_string(),
        };
        ui.horizontal(|ui| {
            header(ui, &title, &day.format("%A, %-d %B %Y").to_string());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::button(ui, w::Kind::Subtle, Some(Icon::Plus), "Add entry").on_hover_text("Ctrl+N").clicked() {
                    self.open_new_entry(day, None, None);
                }
                ui.add_space(8.0);
                nav(self, ui, day == today);
            });
        });
        ui.add_space(18.0);

        // Figures.
        let st = self.data.stats(a, b, now);
        let target = self.data.target_secs(day);
        let absence = self.data.absence_on(day).cloned();
        {
            use crate::brand::HeroChip;
            let mut chips = vec![HeroChip { caption: "Breaks".into(), value: timefmt::hm(st.brk) }];
            let tgt = match &absence {
                Some(a) => format!("{} · {}", timefmt::hm(target), a.kind.label()),
                None => timefmt::hm(target),
            };
            chips.push(HeroChip { caption: "Target".into(), value: tgt });
            chips.push(HeroChip { caption: "Balance".into(), value: timefmt::signed_hm(st.work - target) });
            if st.has_money() {
                chips.push(HeroChip { caption: "Earned".into(), value: self.money_by_currency(&st, |m| m.open + m.paid) });
            }
            let running = self.data.running().is_some_and(|e| e.kind == Kind::Work);
            let caption = format!("Worked · {}", day.format("%A %-d %B"));
            let note = if running { "● Recording" } else { "" };
            let progress = (target > 0).then(|| st.work as f32 / target as f32);
            crate::brand::hero(ui, &p, &caption, &timefmt::hm(st.work), note, progress, &chips);
        }
        ui.add_space(18.0);

        // Entries of the day, including those crossing midnight.
        let mut entries: Vec<model::Entry> =
            self.data.live_entries().filter(|e| e.secs_in(a, b, now) > 0 || (e.end.is_none() && e.start < b && e.start >= a)).cloned().collect();
        entries.sort_by_key(|e| e.start);

        self.timeline(ui, &entries, a, b, now);
        ui.add_space(18.0);

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if entries.is_empty() {
                w::list_card(ui, |ui| {
                ui.add_space(26.0);
                ui.vertical_centered(|ui| {
                    w::icon_disc(ui, Icon::Clock);
                    ui.add_space(10.0);
                    ui.label(RichText::new("Nothing tracked yet").font(theme::fb(15.0)).color(p.text));
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let wdt = 250.0;
                        ui.add_space((ui.available_width() - wdt) / 2.0);
                        w::muted(ui, "Press");
                        w::kbd(ui, "Space");
                        w::muted(ui, "to start, or");
                        w::kbd(ui, "Ctrl N");
                        w::muted(ui, "to add time.");
                    });
                });
                ui.add_space(26.0);
                });
                return;
            }
            w::list_card(ui, |ui| {
                let mut prev_end: Option<i64> = None;
                for e in &entries {
                    if let Some(pe) = prev_end {
                        let gap = e.start - pe;
                        if gap >= 5 * 60 {
                            self.gap_row(ui, pe, e.start);
                        }
                    }
                    self.entry_row(ui, e, now);
                    prev_end = Some(prev_end.map_or(e.end_or(now), |x: i64| x.max(e.end_or(now))));
                }
            });
            ui.add_space(30.0);
        });
    }

    fn timeline(&mut self, ui: &mut Ui, entries: &[model::Entry], a: i64, b: i64, now: i64) {
        let p = pal(ui.ctx());
        // Zoom to the interesting part of the day: at least 8:00–18:00.
        let mut h0 = 8.0f32;
        let mut h1 = 18.0f32;
        for e in entries {
            let s = (e.start.max(a) - a) as f32 / 3600.0;
            let en = (e.end_or(now).min(b) - a) as f32 / 3600.0;
            h0 = h0.min(s.floor());
            h1 = h1.max(en.ceil());
        }
        if (a..b).contains(&now) {
            h1 = h1.max(((now - a) as f32 / 3600.0).ceil());
        }
        let (h0, h1) = (h0.max(0.0), h1.min(24.0).max(h0 + 1.0));
        let width = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 64.0), Sense::click());
        let bar = Rect::from_min_size(rect.min, vec2(width, 40.0));
        let x_of = |ts: i64| -> f32 {
            let h = (ts - a) as f32 / 3600.0;
            bar.left() + (h - h0) / (h1 - h0) * bar.width()
        };
        let pt = ui.painter();
        let dark = ui.visuals().dark_mode;
        pt.add(theme::card_shadow(&p, dark).as_shape(bar, CornerRadius::same(14)));
        pt.rect(bar, CornerRadius::same(14), p.surface, if dark { Stroke::new(1.0, p.line) } else { Stroke::NONE }, egui::StrokeKind::Inside);
        // Hour ticks.
        let step = if h1 - h0 > 14.0 { 2 } else { 1 };
        let mut h = h0.ceil() as i32;
        while (h as f32) <= h1 {
            let x = bar.left() + (h as f32 - h0) / (h1 - h0) * bar.width();
            if h as f32 > h0 && (h as f32) < h1 {
                pt.vline(x, bar.y_range().shrink(10.0), Stroke::new(1.0, p.line));
            }
            if h % step == 0 {
                let label = if self.settings.clock_24h {
                    format!("{h:02}")
                } else {
                    let hh = if h % 12 == 0 { 12 } else { h % 12 };
                    format!("{hh}{}", if h < 12 || h == 24 { "a" } else { "p" })
                };
                pt.text(pos2(x, bar.bottom() + 12.0), Align2::CENTER_CENTER, label, theme::mono(10.5), p.faint);
            }
            h += 1;
        }
        // Blocks.
        let mut hovered: Option<&model::Entry> = None;
        let pointer = ui.input(|i| i.pointer.hover_pos());
        for e in entries {
            let x0 = x_of(e.start.max(a)).max(bar.left() + 2.0);
            let x1 = x_of(e.end_or(now).min(b)).min(bar.right() - 2.0);
            if x1 <= x0 {
                continue;
            }
            let r = Rect::from_x_y_ranges(x0..=x1.max(x0 + 2.0), bar.y_range().shrink(6.0));
            let c = match e.kind {
                Kind::Work => pcolor(self, &e.project, &p),
                Kind::Break => p.brk,
            };
            let hov = pointer.map(|q| r.contains(q)).unwrap_or(false);
            if hov {
                hovered = Some(e);
            }
            let fill = if e.kind == Kind::Break { theme::tint(c, p.surface, 0.35) } else if hov { c } else { theme::tint(c, p.surface, 0.85) };
            pt.rect_filled(r, CornerRadius::same(4), fill);
            if e.end.is_none() {
                pt.rect_filled(Rect::from_x_y_ranges(r.right() - 2.0..=r.right(), r.y_range()), 0.0, p.rec);
            }
        }
        if (a..b).contains(&now) {
            let x = x_of(now);
            if x > bar.left() && x < bar.right() {
                pt.vline(x, bar.y_range().expand(3.0), Stroke::new(1.5, p.rec));
            }
        }
        if let Some(e) = hovered {
            let name = match e.kind {
                Kind::Break => "Break".to_owned(),
                Kind::Work => self.data.project(&e.project).map(|x| x.name.clone()).unwrap_or_else(|| "No project".into()),
            };
            let txt = format!(
                "{name}\n{} – {} · {}{}",
                self.fmt_time(model::to_local(e.start).time()),
                e.end.map(|x| self.fmt_time(model::to_local(x).time())).unwrap_or_else(|| "now".into()),
                timefmt::human(e.secs(now)),
                if e.note.is_empty() { String::new() } else { format!("\n{}", e.note) }
            );
            let id = e.id.clone();
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(txt);
            if resp.clicked() {
                self.open_edit_entry(&id);
            }
        }
    }

    fn gap_row(&mut self, ui: &mut Ui, from: i64, to: i64) {
        let p = pal(ui.ctx());
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::click());
        let hov = resp.hovered();
        let y = r.center().y;
        let dash = Stroke::new(1.0, if hov { p.line_strong } else { p.line });
        let label = format!("{} untracked", timefmt::human(to - from));
        let txt = if hov { format!("{label} · click to fill") } else { label };
        let g = ui.painter().layout_no_wrap(txt, theme::f(12.0), if hov { p.text } else { p.faint });
        let gx = r.left() + 128.0;
        ui.painter().add(egui::Shape::dashed_line(&[pos2(r.left() + 16.0, y), pos2(gx - 10.0, y)], dash, 3.0, 3.0));
        ui.painter().galley(pos2(gx, y - g.size().y / 2.0), g.clone(), p.faint);
        ui.painter().add(egui::Shape::dashed_line(&[pos2(gx + g.size().x + 10.0, y), pos2(r.right() - 16.0, y)], dash, 3.0, 3.0));
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            self.open_new_entry(self.day, Some(from), Some(to));
        }
    }

    fn entry_row(&mut self, ui: &mut Ui, e: &model::Entry, now: i64) {
        let p = pal(ui.ctx());
        let h = 48.0;
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
        let hov = ui.rect_contains_pointer(r);
        if hov {
            ui.painter().rect_filled(r, CornerRadius::same(12), p.raised);
        }
        let pt = ui.painter().clone();
        let y = r.center().y;
        let running = e.end.is_none();
        let s = self.fmt_time(model::to_local(e.start).time());
        let en = e.end.map(|x| self.fmt_time(model::to_local(x).time())).unwrap_or_else(|| "now".into());
        // Time range
        pt.text(pos2(r.left() + 16.0, y), Align2::LEFT_CENTER, format!("{s} – {en}"), theme::mono(13.0), p.muted);
        // Duration
        let dur_x = r.left() + if self.settings.clock_24h { 150.0 } else { 196.0 };
        pt.text(
            pos2(dur_x + 56.0, y),
            Align2::RIGHT_CENTER,
            timefmt::hm(e.secs(now)),
            theme::mono(14.0),
            if running { p.rec } else { p.text },
        );
        // Project / kind
        let x = dur_x + 84.0;
        let (c, name) = match e.kind {
            Kind::Break => (p.brk, "Break".to_owned()),
            Kind::Work => match self.data.project(&e.project) {
                Some(pr) => (theme::project_color(pr.color), pr.name.clone()),
                None => (p.faint, "No project".to_owned()),
            },
        };
        pt.rect_filled(Rect::from_center_size(pos2(x + 4.0, y), vec2(3.0, 22.0)), CornerRadius::same(2), c);
        let name_g = pt.layout_no_wrap(name, theme::fm(13.5), if e.project.is_some() || e.kind == Kind::Break { p.text } else { p.muted });
        let name_w = name_g.size().x;
        pt.galley(pos2(x + 16.0, y - name_g.size().y / 2.0), name_g, p.text);
        if !e.note.is_empty() {
            let max_w = (r.right() - 200.0) - (x + 28.0 + name_w);
            if max_w > 40.0 {
                let mut job = egui::text::LayoutJob::simple_singleline(e.note.clone(), theme::f(13.0), p.muted);
                job.wrap = egui::text::TextWrapping::truncate_at_width(max_w);
                let g = pt.layout_job(job);
                pt.galley(pos2(x + 28.0 + name_w, y - g.size().y / 2.0), g, p.muted);
            }
        }
        // Right-side actions.
        let billable = e.kind == Kind::Work && self.data.project(&e.project).map(|x| x.rate > 0.0).unwrap_or(false);
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_max(pos2(r.right() - 200.0, r.top()), pos2(r.right() - 8.0, r.bottom())))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        let mut clicked_action = false;
        if hov {
            if w::icon_button(&mut child, Icon::Trash, "Delete").clicked() {
                self.delete_entry(&e.id);
                clicked_action = true;
            }
            if w::icon_button(&mut child, Icon::Edit, "Edit").clicked() {
                self.open_edit_entry(&e.id);
                clicked_action = true;
            }
        }
        // Paid switch: always on billable work, on hover for other work.
        if billable || (hov && e.kind == Kind::Work) || (e.kind == Kind::Work && e.paid) {
            let (cr, _) = child.allocate_exact_size(vec2(80.0, 22.0), Sense::hover());
            if w::paid_switch(&mut child, cr, egui::Id::unique(("paid-day", &e.id)), e.paid) {
                if let Some(x) = self.data.entry_mut(&e.id) {
                    x.paid = !x.paid;
                    x.updated = model::now_ms();
                }
                self.touch();
                clicked_action = true;
            }
        }
        if resp.double_clicked() && !clicked_action {
            self.open_edit_entry(&e.id);
        }
        let _ = resp.on_hover_cursor(egui::CursorIcon::Default);
    }

    // =====================================================================
    // Week (timesheet)
    // =====================================================================
    pub fn view_week(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let ws = self.week;
        let now = now_s();
        let days: Vec<NaiveDate> = (0..7).map(|i| ws + Duration::days(i)).collect();
        let cur = model::week_start(model::today(), self.data.prefs.week_starts_monday) == ws;
        ui.horizontal(|ui| {
            header(
                ui,
                &format!("Week {}", (ws + chrono::Duration::days(1)).iso_week().week()),
                &format!("{} – {}", ws.format("%-d %b"), days[6].format("%-d %b %Y")),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::button(ui, w::Kind::Subtle, Some(Icon::Plus), "Log time").on_hover_text("Add time to any day, including past ones (Ctrl+N)").clicked() {
                    let today = model::today();
                    let d = if (ws..ws + Duration::days(7)).contains(&today) { today } else { ws };
                    self.open_new_entry(d, None, None);
                }
                ui.add_space(8.0);
                nav(self, ui, cur)
            });
        });
        ui.add_space(18.0);

        // Matrix project x day.
        let mut cells: HashMap<(Option<Id>, usize), i64> = HashMap::new();
        let mut day_work = [0i64; 7];
        let mut day_target = [0i64; 7];
        for (i, d) in days.iter().enumerate() {
            let (a, b) = model::day_range(*d);
            let st = self.data.stats(a, b, now);
            day_work[i] = st.work;
            day_target[i] = self.data.target_secs(*d);
            for (k, v) in st.by_project {
                *cells.entry((k, i)).or_default() += v;
            }
        }
        let mut rows: Vec<Option<Id>> = cells.keys().map(|k| k.0.clone()).collect();
        rows.sort_by_key(|id| self.data.project(id).map(|x| x.name.to_lowercase()).unwrap_or_else(|| "~".into()));
        rows.dedup();

        let total: i64 = day_work.iter().sum();
        let tgt: i64 = day_target.iter().sum();
        let mut tl: Vec<crate::brand::Tile> = Vec::new();
        {
            tl.push(tile("Worked", &timefmt::hm(total), p.accent, None));
            tl.push(tile("Target", &timefmt::hm(tgt), p.cyan, None));
            let bal = total - tgt;
            tl.push(tile("Balance", &timefmt::signed_hm(bal), p.violet, Some(if bal >= 0 { p.good } else { p.muted })));
            let (a, _) = model::day_range(days[0]);
            let (_, b) = model::day_range(days[6]);
            let st = self.data.stats(a, b, now);
            if st.has_money() {
                tl.push(tile("Earned", &self.money_by_currency(&st, |m| m.open + m.paid), p.good, None));
            }
        }
        crate::brand::tiles(ui, &p, &tl);
        ui.add_space(20.0);

        let (goto, log) = w::list_card(ui, |ui| {
        ui.add_space(10.0);
        // Bars
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(vec2(width, 130.0), Sense::hover());
        let label_w = 180.0;
        let col_w = (width - label_w - 90.0) / 7.0;
        let max = day_work.iter().chain(day_target.iter()).copied().max().unwrap_or(1).max(3600) as f32 * 1.1;
        let bottom = rect.bottom() - 4.0;
        let hgt = rect.height() - 10.0;
        for (i, d) in days.iter().enumerate() {
            let cx = rect.left() + label_w + col_w * (i as f32 + 0.5);
            let bw = (col_w * 0.42).min(34.0);
            let mut y = bottom;
            for row in &rows {
                if let Some(v) = cells.get(&(row.clone(), i)) {
                    let hh = *v as f32 / max * hgt;
                    let r = Rect::from_min_max(pos2(cx - bw / 2.0, y - hh), pos2(cx + bw / 2.0, y));
                    ui.painter().rect_filled(r.shrink2(vec2(0.0, 0.75)), CornerRadius::same(4), pcolor(self, row, &p));
                    y -= hh;
                }
            }
            if day_target[i] > 0 {
                let ty = bottom - day_target[i] as f32 / max * hgt;
                ui.painter().add(egui::Shape::dashed_line(
                    &[pos2(cx - bw / 2.0 - 6.0, ty), pos2(cx + bw / 2.0 + 6.0, ty)],
                    Stroke::new(1.0, p.muted),
                    3.0,
                    2.0,
                ));
            }
            let _ = d;
        }
        ui.painter().hline(rect.left() + label_w..=rect.right() - 90.0, bottom + 0.5, Stroke::new(1.0, p.line));
        ui.add_space(8.0);

        // Grid
        let row_h = 38.0;
        let row_ui = |ui: &mut Ui, cells_txt: [(String, Color32, bool); 8], label: &dyn Fn(&mut Ui), strong: bool, clickable_days: bool| -> Option<usize> {
            let (r, _) = ui.allocate_exact_size(vec2(width, row_h), Sense::hover());
            let mut clicked = None;
            if ui.rect_contains_pointer(r) && clickable_days {
                ui.painter().rect_filled(r, CornerRadius::same(12), p.raised);
            }
            let mut lui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(Rect::from_min_size(r.min + vec2(8.0, 0.0), vec2(label_w - 8.0, row_h)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            label(&mut lui);
            for (i, (t, c, today)) in cells_txt.iter().enumerate() {
                let cx = if i < 7 { r.left() + label_w + col_w * (i as f32 + 0.5) } else { r.right() - 45.0 };
                let cr = Rect::from_center_size(pos2(cx, r.center().y), vec2(col_w.min(90.0), row_h));
                if *today {
                    ui.painter().rect_filled(cr.shrink2(vec2(6.0, 5.0)), CornerRadius::same(10), p.accent_soft);
                }
                ui.painter().text(cr.center(), Align2::CENTER_CENTER, t, if strong { theme::mono(13.5) } else { theme::mono(13.0) }, *c);
                if i < 7 && clickable_days {
                    let resp = ui.interact(cr, ui.scope_id().with(("cell", r.top() as i32, i)), Sense::click());
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        clicked = Some(i);
                    }
                }
            }
            clicked
        };

        let today = model::today();
        // Header row
        let mut hdr: [(String, Color32, bool); 8] = Default::default();
        for (i, d) in days.iter().enumerate() {
            let c = if *d == today { p.text } else { p.muted };
            hdr[i] = (d.format("%a %-d").to_string(), c, false);
        }
        hdr[7] = ("Total".into(), p.muted, false);
        let go = row_ui(ui, hdr, &|ui: &mut Ui| {
            w::section_title(ui, "Project");
        }, false, true);
        if let Some(i) = go {
            self.day = days[i];
            self.view = View::Day;
        }
        w::hline(ui);

        let mut goto = None;
        let mut log: Option<(Option<Id>, NaiveDate)> = None;
        for row in &rows {
            let mut cells_txt: [(String, Color32, bool); 8] = Default::default();
            let mut tot = 0;
            for i in 0..7 {
                let v = cells.get(&(row.clone(), i)).copied().unwrap_or(0);
                tot += v;
                cells_txt[i] = if v > 0 { (timefmt::hm(v), p.text, days[i] == today) } else { ("·".into(), p.faint, days[i] == today) };
            }
            cells_txt[7] = (timefmt::hm(tot), p.text, false);
            let (name, color) = match self.data.project(row) {
                Some(x) => (x.name.clone(), Some(theme::project_color(x.color))),
                None => ("No project".to_owned(), None),
            };
            let g = row_ui(ui, cells_txt, &|ui: &mut Ui| {
                w::project_label(ui, color, &name, false);
            }, false, true);
            if let Some(i) = g {
                if cells.contains_key(&(row.clone(), i)) {
                    goto = Some(days[i]);
                } else {
                    log = Some((row.clone(), days[i]));
                }
            }
        }
        if rows.is_empty() {
            ui.add_space(8.0);
            w::muted(ui, "No time tracked this week.");
            ui.add_space(8.0);
        }
        w::hline(ui);
        let mut tot_cells: [(String, Color32, bool); 8] = Default::default();
        let mut bal_cells: [(String, Color32, bool); 8] = Default::default();
        for i in 0..7 {
            tot_cells[i] = if day_work[i] == 0 && days[i] > today { ("·".into(), p.faint, false) } else { (timefmt::hm(day_work[i]), p.text, false) };
            let past = days[i] <= today;
            let bal = day_work[i] - day_target[i];
            bal_cells[i] = if day_target[i] == 0 && day_work[i] == 0 {
                ("·".into(), p.faint, false)
            } else if past {
                (timefmt::signed_hm(bal), if bal >= 0 { p.good } else { p.muted }, false)
            } else {
                (timefmt::hm(day_target[i]), p.faint, false)
            };
        }
        tot_cells[7] = (timefmt::hm(total), p.text, false);
        bal_cells[7] = (timefmt::signed_hm(total - tgt), if total >= tgt { p.good } else { p.muted }, false);
        row_ui(ui, tot_cells, &|ui: &mut Ui| {
            ui.label(RichText::new("Total").font(theme::fm(13.5)));
        }, true, false);
        row_ui(ui, bal_cells, &|ui: &mut Ui| {
            w::muted(ui, "Balance");
        }, false, false);
        (goto, log)
        });
        if let Some(d) = goto {
            self.day = d;
            self.view = View::Day;
        }
        if let Some((proj, d)) = log {
            self.open_new_entry(d, None, None);
            if let Some(ed) = &mut self.edit {
                ed.project = proj;
            }
        }
        ui.add_space(10.0);
        w::muted(ui, "Click an empty cell to log time for that project and day, or a filled one to open the day.");
    }

    // =====================================================================
    // Projects
    // =====================================================================
    pub fn view_projects(&mut self, ui: &mut Ui) {
        if let Some(id) = self.proj_open.clone() {
            if self.data.project(&Some(id.clone())).is_some() {
                self.project_detail(ui, &id);
                return;
            }
            self.proj_open = None;
        }
        let p = pal(ui.ctx());
        let now = now_s();
        ui.horizontal(|ui| {
            header(ui, "Projects", "");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::button(ui, w::Kind::Primary, Some(Icon::Plus), "New project").clicked() {
                    self.open_project_editor(None);
                }
                ui.add_space(8.0);
                let mut sa = self.show_archived;
                if w::switch(ui, &mut sa).changed() {
                    self.show_archived = sa;
                }
                w::muted(ui, "Show archived");
            });
        });
        ui.add_space(16.0);

        let ms = model::month_start(model::today());
        let (m0, _) = model::day_range(ms);
        let mut totals: HashMap<Option<Id>, (i64, i64, f64, f64)> = HashMap::new();
        for e in self.data.live_entries().filter(|e| e.kind == Kind::Work) {
            let t = totals.entry(e.project.clone()).or_default();
            let s = e.secs(now);
            t.0 += s;
            t.1 += e.secs_in(m0, i64::MAX, now);
            let rate = self.data.project(&e.project).map(|x| x.rate).unwrap_or(0.0);
            let amt = s as f64 / 3600.0 * rate;
            if e.paid {
                t.3 += amt
            } else {
                t.2 += amt
            }
        }
        let mut list: Vec<model::Project> =
            self.data.live_projects().filter(|x| self.show_archived || !x.archived).cloned().collect();
        list.sort_by(|a, b| a.archived.cmp(&b.archived).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));

        if list.is_empty() {
            w::empty_state(ui, Icon::Folder, "No projects yet", "Create one here, or type a new name in the project picker above.");
            return;
        }

        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            w::list_card(ui, |ui| {
            let width = ui.available_width();
            let cols = [width - 470.0, 90.0, 90.0, 140.0, 140.0];
            let col_x = |i: usize| -> f32 { cols[..i].iter().sum::<f32>() };
            table_header(ui, width, &cols, &["PROJECT", "MONTH", "TOTAL", "OPEN", "PAID"]);
            for pr in &list {
                let t = totals.get(&Some(pr.id.clone())).copied().unwrap_or_default();
                let (r, resp) = ui.allocate_exact_size(vec2(width, 60.0), Sense::click());
                let hov = resp.hovered();
                if hov {
                    ui.painter().rect_filled(r, CornerRadius::same(12), p.raised);
                }
                let c = theme::project_color(pr.color);
                let y = r.center().y;
                // Project badge: a soft disc in the project's colour.
                ui.painter().circle_filled(pos2(r.left() + 24.0, y), 14.0, theme::tint(c, p.surface, 0.18));
                ui.painter().circle_filled(pos2(r.left() + 24.0, y), 5.0, c);
                let name_c = if pr.archived { p.muted } else { p.text };
                let sub = match (pr.client.is_empty(), pr.rate > 0.0) {
                    (true, false) => String::new(),
                    (true, true) => format!("{}/h", self.pmoney(pr, pr.rate)),
                    (false, false) => pr.client.clone(),
                    (false, true) => format!("{} · {}/h", pr.client, self.pmoney(pr, pr.rate)),
                };
                let sub = if pr.archived { format!("{sub}{}archived", if sub.is_empty() { "" } else { " · " }) } else { sub };
                if sub.is_empty() {
                    ui.painter().text(pos2(r.left() + 48.0, y), Align2::LEFT_CENTER, &pr.name, theme::fb(14.0), name_c);
                } else {
                    ui.painter().text(pos2(r.left() + 48.0, y - 9.0), Align2::LEFT_CENTER, &pr.name, theme::fb(14.0), name_c);
                    ui.painter().text(pos2(r.left() + 48.0, y + 10.0), Align2::LEFT_CENTER, sub, theme::f(12.0), p.muted);
                }
                let vals = [
                    (timefmt::hm(t.1), p.text),
                    (timefmt::hm(t.0), p.text),
                    (if pr.rate > 0.0 { self.pmoney(pr, t.2) } else { "—".into() }, if t.2 > 0.0 { p.warn } else { p.faint }),
                    (if pr.rate > 0.0 { self.pmoney(pr, t.3) } else { "—".into() }, if t.3 > 0.0 { p.good } else { p.faint }),
                ];
                for (i, (v, col)) in vals.into_iter().enumerate() {
                    let x = r.left() + col_x(i + 1) + cols[i + 1] - 12.0;
                    ui.painter().text(pos2(x, y), Align2::RIGHT_CENTER, v, theme::mono(13.0), col);
                }
                if hov {
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(Rect::from_min_max(pos2(r.left() + cols[0] - 80.0, r.top()), pos2(r.left() + cols[0], r.bottom())))
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    );
                    if w::icon_button(&mut child, Icon::Edit, "Edit project").clicked() {
                        self.open_project_editor(Some(&pr.id));
                        continue;
                    }
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.proj_open = Some(pr.id.clone());
                }
            }
            });
            ui.add_space(24.0);
        });
    }

    fn project_detail(&mut self, ui: &mut Ui, id: &str) {
        let p = pal(ui.ctx());
        let now = now_s();
        let pr = self.data.project(&Some(id.to_owned())).cloned().unwrap();
        ui.horizontal(|ui| {
            if w::icon_button(ui, Icon::Left, "Back to projects").clicked() {
                self.proj_open = None;
            }
            let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::same(4), theme::project_color(pr.color));
            header(ui, &pr.name, &pr.client);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::button(ui, w::Kind::Subtle, Some(Icon::Edit), "Edit").clicked() {
                    self.open_project_editor(Some(id));
                }
                if pr.rate > 0.0 && w::button(ui, w::Kind::Subtle, None, "Create invoice").clicked() {
                    self.open_invoice(id);
                }
            });
        });
        ui.add_space(18.0);

        let mut entries: Vec<model::Entry> =
            self.data.live_entries().filter(|e| e.kind == Kind::Work && e.project.as_deref() == Some(id)).cloned().collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.start));
        let (mut total, mut open, mut paid) = (0i64, 0.0, 0.0);
        for e in &entries {
            let s = e.secs(now);
            total += s;
            let amt = s as f64 / 3600.0 * pr.rate;
            if e.paid {
                paid += amt
            } else {
                open += amt
            }
        }
        let mut tl: Vec<crate::brand::Tile> = Vec::new();
        {
            tl.push(tile("Tracked", &timefmt::hm(total), p.accent, None));
            if pr.rate > 0.0 {
                tl.push(tile("Rate", &format!("{}/h", self.pmoney(&pr, pr.rate)), p.pink, None));
                tl.push(tile("Open", &self.pmoney(&pr, open), p.warn, Some(if open > 0.0 { p.warn } else { p.text })));
                tl.push(tile("Paid", &self.pmoney(&pr, paid), p.good, Some(p.good)));
                tl.push(tile("Total", &self.pmoney(&pr, open + paid), p.good, None));
            }
        }
        crate::brand::tiles(ui, &p, &tl);
        ui.add_space(18.0);
        if entries.is_empty() {
            w::muted(ui, "No time tracked on this project yet.");
            return;
        }

        // Group by month.
        let mut groups: Vec<(NaiveDate, Vec<model::Entry>)> = Vec::new();
        for e in entries {
            let m = model::month_start(model::to_local(e.start).date_naive());
            match groups.last_mut() {
                Some((gm, v)) if *gm == m => v.push(e),
                _ => groups.push((m, vec![e])),
            }
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (m, list) in groups {
                let secs: i64 = list.iter().map(|e| e.secs(now)).sum();
                let open_amt: f64 = list.iter().filter(|e| !e.paid).map(|e| e.secs(now) as f64 / 3600.0 * pr.rate).sum();
                w::list_card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(RichText::new(m.format("%B %Y").to_string()).font(theme::fx(15.0)));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if pr.rate > 0.0 && open_amt > 0.0 && w::button(ui, w::Kind::Subtle, Some(Icon::Check), "Mark month paid").clicked() {
                            // The running entry is still growing: leave it open.
                            for e in list.iter().filter(|e| e.end.is_some()) {
                                if let Some(x) = self.data.entry_mut(&e.id) {
                                    x.paid = true;
                                    x.updated = model::now_ms();
                                }
                            }
                            self.touch();
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new(timefmt::hm(secs)).font(theme::mono(13.0)).color(p.muted));
                        if pr.rate > 0.0 {
                            ui.add_space(12.0);
                            ui.label(RichText::new(self.pmoney(&pr, secs as f64 / 3600.0 * pr.rate)).font(theme::mono(13.0)).color(p.muted));
                        }
                    });
                });
                ui.add_space(4.0);
                let lr = ui.available_rect_before_wrap();
                ui.painter().hline(lr.x_range().shrink(8.0), lr.top(), Stroke::new(1.0, p.line));
                ui.add_space(4.0);
                for e in &list {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::click());
                    if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(12), p.raised);
                    }
                    let y = r.center().y;
                    let s = model::to_local(e.start);
                    ui.painter().text(pos2(r.left() + 12.0, y), Align2::LEFT_CENTER, s.format("%a %-d").to_string(), theme::f(13.0), p.muted);
                    let range = format!(
                        "{} – {}",
                        self.fmt_time(s.time()),
                        e.end.map(|x| self.fmt_time(model::to_local(x).time())).unwrap_or_else(|| "now".into())
                    );
                    ui.painter().text(pos2(r.left() + 80.0, y), Align2::LEFT_CENTER, range, theme::mono(12.5), p.muted);
                    let note_x = r.left() + if self.settings.clock_24h { 220.0 } else { 270.0 };
                    let mut job = egui::text::LayoutJob::simple_singleline(e.note.clone(), theme::f(13.0), p.text);
                    job.wrap = egui::text::TextWrapping::truncate_at_width((r.right() - 260.0 - note_x).max(10.0));
                    let g = ui.painter().layout_job(job);
                    ui.painter().galley(pos2(note_x, y - g.size().y / 2.0), g, p.text);
                    let rx = r.right() - 12.0;
                    if pr.rate > 0.0 {
                        let cr = Rect::from_center_size(pos2(rx - 40.0, y), vec2(80.0, 22.0));
                        if w::paid_switch(ui, cr, egui::Id::unique(("paid-proj", &e.id)), e.paid) {
                            if let Some(x) = self.data.entry_mut(&e.id) {
                                x.paid = !x.paid;
                                x.updated = model::now_ms();
                            }
                            self.touch();
                        }
                        ui.painter().text(
                            pos2(rx - 92.0, y),
                            Align2::RIGHT_CENTER,
                            self.pmoney(&pr, e.secs(now) as f64 / 3600.0 * pr.rate),
                            theme::mono(13.0),
                            p.muted,
                        );
                    }
                    ui.painter().text(
                        pos2(rx - if pr.rate > 0.0 { 170.0 } else { 0.0 }, y),
                        Align2::RIGHT_CENTER,
                        timefmt::hm(e.secs(now)),
                        theme::mono(13.5),
                        p.text,
                    );
                    if resp.double_clicked() {
                        self.open_edit_entry(&e.id);
                    }
                }
                });
                ui.add_space(14.0);
            }
            ui.add_space(16.0);
        });
    }

    // =====================================================================
    // Calendar / absences
    // =====================================================================
    pub fn view_calendar(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let m = self.month;
        let now = now_s();
        let today = model::today();
        ui.horizontal(|ui| {
            let year = m.year();
            let count = |k: AbsenceKind| -> f32 {
                self.data
                    .absences
                    .iter()
                    .filter(|a| !a.deleted && a.kind == k && a.date.year() == year)
                    .map(|a| if a.half { 0.5 } else { 1.0 })
                    .sum()
            };
            let used = self.data.leave_used(year);
            let allow = self.data.prefs.vacation_days;
            let leave = if allow > 0.0 {
                format!("{} of {} leave days used · {} left", fmt_days(used), fmt_days(allow), fmt_days(allow - used))
            } else {
                format!("{} leave", fmt_days(used))
            };
            let sub = format!(
                "{year}: {leave} · {} sick · {} holidays",
                fmt_days(count(AbsenceKind::Sick)),
                fmt_days(count(AbsenceKind::Holiday))
            );
            header(ui, &m.format("%B %Y").to_string(), &sub);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| nav(self, ui, model::month_start(today) == m));
        });
        ui.add_space(16.0);

        let first = model::week_start(m, self.data.prefs.week_starts_monday);
        let width = ui.available_width();
        let cw = width / 7.0;
        let (hr, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
        for i in 0..7 {
            let d = first + Duration::days(i);
            ui.painter().text(pos2(hr.left() + cw * i as f32 + 10.0, hr.center().y), Align2::LEFT_CENTER, d.format("%a").to_string(), theme::fm(11.5), p.faint);
        }
        let weeks = {
            let next = model::add_months(m, 1);
            ((next - first).num_days() as f32 / 7.0).ceil() as i64
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        let ch = ((ui.available_height() - 6.0) / weeks as f32).clamp(64.0, 110.0);
        let mut menu_for: Option<NaiveDate> = None;
        for wk in 0..weeks {
            let (rr, _) = ui.allocate_exact_size(vec2(width, ch), Sense::hover());
            for i in 0..7 {
                let d = first + Duration::days(wk * 7 + i);
                let r = Rect::from_min_size(pos2(rr.left() + cw * i as f32, rr.top()), vec2(cw, ch)).shrink(3.0);
                let in_month = d.month() == m.month();
                let resp = ui.interact(r, ui.scope_id().with(("day", d)), Sense::click());
                let hov = resp.hovered();
                let absence = self.data.absence_on(d).cloned();
                let (a, b) = model::day_range(d);
                let st = self.data.stats(a, b, now);
                let target = self.data.target_secs(d);
                let fill = match &absence {
                    Some(ab) => absence_color(ab.kind, &p).gamma_multiply(if ab.half { 0.10 } else { 0.18 }),
                    None if hov => p.raised,
                    None if in_month => p.surface,
                    None => Color32::TRANSPARENT,
                };
                let dark = ui.visuals().dark_mode;
                if in_month && absence.is_none() && !dark {
                    ui.painter().add(theme::card_shadow(&p, dark).as_shape(r, CornerRadius::same(14)));
                }
                ui.painter().rect_filled(r, CornerRadius::same(14), fill);
                if d == today {
                    ui.painter().rect_stroke(r, CornerRadius::same(14), Stroke::new(2.0, p.accent), egui::StrokeKind::Inside);
                } else if hov {
                    ui.painter().rect_stroke(r, CornerRadius::same(14), Stroke::new(1.0, p.line_strong), egui::StrokeKind::Inside);
                }
                let num_c = if !in_month { p.faint } else if d.weekday().num_days_from_monday() >= 5 { p.muted } else { p.text };
                ui.painter().text(r.left_top() + vec2(10.0, 9.0), Align2::LEFT_TOP, d.day().to_string(), theme::fm(13.0), num_c);
                if let Some(ab) = &absence {
                    let base = if ab.name.is_empty() { ab.kind.label().to_owned() } else { ab.name.clone() };
                    let label = if ab.half { format!("½ {base}") } else { base };
                    let mut job = egui::text::LayoutJob::simple_singleline(label, theme::fm(12.0), absence_color(ab.kind, &p));
                    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 18.0);
                    let g = ui.painter().layout_job(job);
                    ui.painter().galley(r.left_bottom() + vec2(10.0, -9.0 - g.size().y), g, p.text);
                }
                if in_month && (st.work > 0 || target > 0) {
                    let txt = if st.work > 0 { timefmt::hm(st.work) } else { String::new() };
                    let c = if st.work >= target && target > 0 { p.good } else { p.text };
                    ui.painter().text(r.right_top() + vec2(-10.0, 9.0), Align2::RIGHT_TOP, txt, theme::mono(12.0), c);
                    if target > 0 && d <= today {
                        let bar = Rect::from_min_size(r.right_top() + vec2(-46.0, 28.0), vec2(36.0, 3.0));
                        w::rounded_bar(ui, bar, st.work as f32 / target as f32, if st.work >= target { p.good } else { p.muted }, p.line);
                    }
                }
                if resp.clicked() {
                    menu_for = Some(d);
                }
                if resp.double_clicked() {
                    self.day = d;
                    self.view = View::Day;
                }
                // Context menu
                let rid = resp.id;
                egui::Popup::menu(&resp).id(rid.with("m")).open_memory(if menu_for == Some(d) { Some(egui::SetOpenCommand::Toggle) } else { None }).show(|ui| {
                    ui.set_min_width(180.0);
                    ui.label(RichText::new(d.format("%A %-d %B").to_string()).font(theme::fm(12.5)).color(p.muted));
                    ui.separator();
                    let set = |app: &mut App, v: Option<(AbsenceKind, bool)>| {
                        app.data.set_absence(d, v);
                        app.touch();
                    };
                    for (k, label) in [(AbsenceKind::Leave, "Leave"), (AbsenceKind::Sick, "Sick"), (AbsenceKind::Holiday, "Public holiday")] {
                        if ui.button(label).clicked() {
                            set(self, Some((k, false)));
                            ui.close();
                        }
                    }
                    if ui.button("Half-day leave").clicked() {
                        set(self, Some((AbsenceKind::Leave, true)));
                        ui.close();
                    }
                    if absence.is_some() && ui.button("Clear").clicked() {
                        set(self, None);
                        ui.close();
                    }
                    ui.separator();
                    if ui.button("Open day").clicked() {
                        self.day = d;
                        self.view = View::Day;
                        ui.close();
                    }
                });
            }
        }
    }

    // =====================================================================
    // Reports
    // =====================================================================
    pub fn view_reports(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let now = now_s();
        let (d0, d1) = self.report_range.dates(self.data.prefs.week_starts_monday);
        let (a, b) = (model::day_start(d0), model::day_start(d1));
        ui.horizontal(|ui| {
            let sub = if self.report_range == Range::All {
                "All time".to_owned()
            } else {
                format!("{} – {}", d0.format("%-d %b %Y"), (d1 - Duration::days(1)).format("%-d %b %Y"))
            };
            header(ui, "Reports", &sub);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::button(ui, w::Kind::Subtle, None, "CSV").on_hover_text("Export CSV").clicked() {
                    let range = if self.report_range == Range::All { None } else { Some((a, b)) };
                    self.export_csv(range, &format!("mrtimer-{}-{}.csv", d0, d1 - Duration::days(1)));
                }
                if w::button(ui, w::Kind::Subtle, None, "Excel").on_hover_text("Export .xlsx").clicked() {
                    let range = if self.report_range == Range::All { None } else { Some((a, b)) };
                    self.export_xlsx(range, &format!("mrtimer-{}-{}.xlsx", d0, d1 - Duration::days(1)));
                }
                if w::button(ui, w::Kind::Subtle, None, "Print / PDF").on_hover_text("Opens a printable timesheet in your browser").clicked() {
                    let title = if self.report_range == Range::All { "All time".to_owned() } else {
                        format!("{} – {}", d0.format("%-d %b %Y"), (d1 - Duration::days(1)).format("%-d %b %Y"))
                    };
                    let html = crate::report::html(&self.data, a, b, &title, self.settings.clock_24h);
                    let path = std::env::temp_dir().join(format!("mrtimer-timesheet-{}.html", d0));
                    match std::fs::write(&path, html) {
                        Ok(()) => {
                            let _ = open::that_detached(&path);
                        }
                        Err(e) => self.notify_err(format!("Could not write report: {e}")),
                    }
                }
            });
        });
        ui.add_space(14.0);
        let mut r = self.report_range;
        if w::segmented(
            ui,
            &mut r,
            &[
                (Range::ThisWeek, "This week"),
                (Range::LastWeek, "Last week"),
                (Range::ThisMonth, "This month"),
                (Range::LastMonth, "Last month"),
                (Range::ThisYear, "This year"),
                (Range::All, "All time"),
            ],
        ) {
            self.report_range = r;
        }
        ui.add_space(20.0);

        let st = self.data.stats(a, b, now);
        let mut tgt = 0i64;
        let mut worked_days = 0;
        let end = d1.min(model::today() + Duration::days(1));
        if self.report_range != Range::All {
            let mut d = d0;
            while d < end {
                tgt += self.data.target_secs(d);
                let (x, y) = model::day_range(d);
                if self.data.stats(x, y, now).work > 0 {
                    worked_days += 1;
                }
                d += Duration::days(1);
            }
        }
        let mut tl: Vec<crate::brand::Tile> = Vec::new();
        {
            tl.push(tile("Worked", &timefmt::hm(st.work), p.accent, None));
            if self.report_range != Range::All {
                tl.push(tile("Target to date", &timefmt::hm(tgt), p.cyan, None));
                let bal = st.work - tgt;
                tl.push(tile("Balance", &timefmt::signed_hm(bal), p.violet, Some(if bal >= 0 { p.good } else { p.muted })));
                if worked_days > 0 {
                    tl.push(tile("Per worked day", &timefmt::hm(st.work / worked_days), p.pink, None));
                }
            }
            if st.has_money() {
                tl.push(tile("Open", &self.money_by_currency(&st, |m| m.open), p.warn, Some(p.warn)));
                tl.push(tile("Paid", &self.money_by_currency(&st, |m| m.paid), p.good, Some(p.good)));
            }
        }
        crate::brand::tiles(ui, &p, &tl);
        ui.add_space(24.0);
        w::section_title(ui, "By project");
        ui.add_space(8.0);
        let mut rows: Vec<(Option<Id>, i64)> = st.by_project.into_iter().collect();
        rows.sort_by_key(|r| std::cmp::Reverse(r.1));
        if rows.is_empty() {
            w::muted(ui, "No time tracked in this period.");
            return;
        }
        let max = rows[0].1.max(1) as f32;
        let total = st.work.max(1) as f32;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            w::list_card(ui, |ui| {
            for (id, secs) in rows {
                let width = ui.available_width();
                let (r, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
                let r = r.shrink2(vec2(14.0, 0.0));
                let width = r.width();
                let (name, c) = match self.data.project(&id) {
                    Some(x) => (x.name.clone(), theme::project_color(x.color)),
                    None => ("No project".to_owned(), p.faint),
                };
                let y = r.center().y;
                ui.painter().circle_filled(pos2(r.left() + 5.0, y), 5.0, c);
                ui.painter().text(pos2(r.left() + 20.0, y), Align2::LEFT_CENTER, &name, theme::fm(13.5), p.text);
                let bx = r.left() + 220.0;
                let bw = width - 220.0 - 190.0;
                let bar = Rect::from_min_size(pos2(bx, y - 5.0), vec2(bw, 10.0));
                w::rounded_bar(ui, bar, secs as f32 / max, c, p.raised);
                ui.painter().text(pos2(r.right() - 70.0, y), Align2::RIGHT_CENTER, timefmt::hm(secs), theme::mono(13.5), p.text);
                ui.painter().text(
                    pos2(r.right(), y),
                    Align2::RIGHT_CENTER,
                    format!("{:.0}%", secs as f32 / total * 100.0),
                    theme::mono(12.5),
                    p.muted,
                );
            }
            });
            ui.add_space(24.0);
        });
    }

    pub fn export_csv(&mut self, range: Option<(i64, i64)>, name: &str) {
        let Some(path) = rfd::FileDialog::new().set_file_name(name).add_filter("CSV", &["csv"]).save_file() else { return };
        match crate::csvio::export(&self.data, &path, range) {
            Ok(n) => self.notify(format!("Exported {n} entries")),
            Err(e) => self.notify_err(format!("Export failed: {e}")),
        }
    }

    pub fn export_xlsx(&mut self, range: Option<(i64, i64)>, name: &str) {
        let Some(path) = rfd::FileDialog::new().set_file_name(name).add_filter("Excel", &["xlsx"]).save_file() else { return };
        match crate::xlsx::export(&self.data, &path, range) {
            Ok(n) => self.notify(format!("Exported {n} entries")),
            Err(e) => self.notify_err(format!("Export failed: {e}")),
        }
    }

    /// Install / restart / release-page buttons for an available update.
    pub fn update_actions(&mut self, ui: &mut Ui) {
        let Some(rel) = self.update.clone() else { return };
        if self.update_installed {
            if w::button(ui, w::Kind::Primary, None, "Restart now").clicked() {
                let ctx = ui.ctx().clone();
                self.restart_now(&ctx);
            }
            return;
        }
        if rel.asset_url.is_some()
            && w::button(ui, w::Kind::Primary, None, &if self.update_busy { "Installing…".to_owned() } else { format!("Install {}", rel.version) }).clicked()
        {
            let ctx = ui.ctx().clone();
            self.install_update(&ctx);
        }
        if w::button(ui, w::Kind::Ghost, None, "Release notes").clicked() {
            let _ = open::that_detached(&rel.page);
        }
    }

    // =====================================================================
    // Apps (usage)
    // =====================================================================
    pub fn view_apps(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let (d0, d1) = self.report_range.dates(self.data.prefs.week_starts_monday);
        ui.horizontal(|ui| {
            header(ui, "App usage", "Which apps had your attention. Private to this device.");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut on = self.settings.track_apps;
                if w::switch(ui, &mut on).changed() {
                    self.settings.track_apps = on;
                    self.touch_settings();
                }
                w::muted(ui, "Recording");
            });
        });
        ui.add_space(14.0);
        let mut r = self.report_range;
        if w::segmented(
            ui,
            &mut r,
            &[
                (Range::ThisWeek, "This week"),
                (Range::LastWeek, "Last week"),
                (Range::ThisMonth, "This month"),
                (Range::LastMonth, "Last month"),
                (Range::ThisYear, "This year"),
            ],
        ) {
            self.report_range = r;
        }
        ui.add_space(20.0);
        let rows = self.usage.range(d0, d1);
        if rows.is_empty() {
            w::empty_state(
                ui,
                Icon::Apps,
                "No app usage recorded",
                if self.settings.track_apps { "Data appears after a few minutes of work." } else { "Turn on recording to see where your time goes." },
            );
            return;
        }
        let total: u32 = rows.iter().map(|r| r.1).sum();
        let max = rows[0].1.max(1) as f32;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            w::list_card(ui, |ui| {
            for (i, (name, secs)) in rows.iter().enumerate() {
                let width = ui.available_width();
                let (r, _) = ui.allocate_exact_size(vec2(width, 54.0), Sense::hover());
                let r = r.shrink2(vec2(10.0, 0.0));
                let width = r.width();
                let y = r.center().y;
                let c = theme::project_color(model::PALETTE[i % model::PALETTE.len()]);
                let initial: String = name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                let badge = Rect::from_center_size(pos2(r.left() + 16.0, y), vec2(30.0, 30.0));
                ui.painter().rect_filled(badge, CornerRadius::same(10), theme::tint(c, p.surface, 0.22));
                ui.painter().text(badge.center(), Align2::CENTER_CENTER, initial, theme::fb(14.0), c);
                ui.painter().text(pos2(r.left() + 44.0, y - 9.0), Align2::LEFT_CENTER, name, theme::fm(13.5), p.text);
                let bar = Rect::from_min_size(pos2(r.left() + 44.0, y + 6.0), vec2(width - 44.0 - 150.0, 6.0));
                w::rounded_bar(ui, bar, *secs as f32 / max, c, p.raised);
                ui.painter().text(pos2(r.right() - 60.0, y), Align2::RIGHT_CENTER, timefmt::human(*secs as i64), theme::mono(13.0), p.text);
                ui.painter().text(pos2(r.right(), y), Align2::RIGHT_CENTER, format!("{:.0}%", *secs as f32 / total as f32 * 100.0), theme::mono(12.0), p.muted);
            }
            });
            ui.add_space(16.0);
            if w::button(ui, w::Kind::Ghost, Some(Icon::Trash), "Clear app history").clicked() {
                self.usage.clear();
                self.usage.save();
            }
            ui.add_space(20.0);
        });
    }

    /// Saves everything as a `.mrtimer` backup file.
    pub fn export_backup(&mut self) {
        let name = crate::store::backup_name(model::today());
        let Some(path) = rfd::FileDialog::new().set_file_name(&name).add_filter("Mr.Timer backup", &["mrtimer"]).save_file() else { return };
        let path = if path.extension().is_some_and(|x| x == "mrtimer") { path } else { path.with_extension("mrtimer") };
        match crate::db::write_backup(&self.data, &path) {
            Ok(()) => self.notify(format!("Backup saved: {}", path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default())),
            Err(e) => self.notify_err(format!("Backup failed: {e}")),
        }
    }

    /// Merges a `.mrtimer` backup into the current data. Nothing is lost:
    /// for records in both, the most recently edited version wins.
    pub fn import_backup(&mut self, path: Option<std::path::PathBuf>) {
        let path = match path {
            Some(p) => p,
            None => {
                let mut dlg = rfd::FileDialog::new().add_filter("Mr.Timer backup", &["mrtimer"]);
                if crate::store::backup_dir().is_dir() {
                    dlg = dlg.set_directory(crate::store::backup_dir());
                }
                let Some(p) = dlg.pick_file() else { return };
                p
            }
        };
        match crate::db::read_backup(&path) {
            Ok(b) => {
                let before = self.data.live_entries().count();
                let projects_before = self.data.live_projects().count();
                let back = self.data.restore_from(&b);
                self.touch();
                let added = self.data.live_entries().count().saturating_sub(before).max(back);
                let new_p = self.data.live_projects().count().saturating_sub(projects_before);
                let mut msg = format!("Restored backup: {added} new entries");
                if new_p > 0 {
                    msg += &format!(", {new_p} new projects");
                }
                self.notify(msg);
            }
            Err(e) => self.notify_err(format!("Could not restore: {e}")),
        }
    }

    pub fn import_csv(&mut self) {
        let Some(path) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).pick_file() else { return };
        match crate::csvio::import(&mut self.data, &path) {
            Ok(r) => {
                self.touch();
                let mut msg = format!("Imported {} entries", r.added);
                if r.new_projects > 0 {
                    msg += &format!(", {} new projects", r.new_projects);
                }
                if r.skipped_dupes > 0 {
                    msg += &format!(", {} duplicates skipped", r.skipped_dupes);
                }
                if r.bad_rows > 0 {
                    msg += &format!(", {} rows unreadable", r.bad_rows);
                }
                self.notify(msg);
            }
            Err(e) => self.notify_err(format!("Import failed: {e}")),
        }
    }

    // =====================================================================
    // Settings
    // =====================================================================
    pub fn view_settings(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        header(ui, "Settings", "");
        ui.add_space(14.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.set_max_width(720.0);

            // Appearance
            settings_group(ui, "Appearance", |ui| {
                setting_row(ui, "Theme", "", |ui| {
                    let mut t = self.settings.theme;
                    if w::segmented(ui, &mut t, &[(Theme::Dark, "Dark"), (Theme::Light, "Light")]) {
                        self.settings.theme = t;
                        theme::apply(ui.ctx(), t == Theme::Dark);
                        self.touch_settings();
                    }
                });
                setting_row(ui, "24-hour clock", "", |ui| {
                    if w::switch(ui, &mut self.settings.clock_24h).changed() {
                        self.touch_settings();
                    }
                });
                setting_row(ui, "Interface size", "", |ui| {
                    let mut s = (self.settings.ui_scale * 100.0).round() as i32;
                    let mut sel = s;
                    if w::segmented(ui, &mut sel, &[(90, "90%"), (100, "100%"), (110, "110%"), (125, "125%")]) {
                        s = sel;
                        self.settings.ui_scale = s as f32 / 100.0;
                        ui.ctx().set_zoom_factor(self.settings.ui_scale);
                        self.touch_settings();
                    }
                });
            });

            // Schedule
            settings_group(ui, "Work schedule", |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
                    let mut changed = false;
                    for (i, n) in names.iter().enumerate() {
                        ui.vertical(|ui| {
                            w::muted(ui, *n);
                            changed |= ui
                                .add(egui::DragValue::new(&mut self.data.prefs.schedule[i]).range(0.0..=24.0).speed(0.25).suffix(" h").max_decimals(2))
                                .changed();
                        });
                    }
                    if changed {
                        self.data.prefs.updated = model::now_ms();
                        self.touch();
                    }
                });
                ui.add_space(6.0);
                let total: f32 = self.data.prefs.schedule.iter().sum();
                w::muted(ui, format!("{total} hours per week. Targets drive balance and overtime."));
                ui.add_space(8.0);
                setting_row(ui, "Week starts on Monday", "", |ui| {
                    if w::switch(ui, &mut self.data.prefs.week_starts_monday).changed() {
                        self.data.prefs.updated = model::now_ms();
                        self.week = model::week_start(self.week + Duration::days(3), self.data.prefs.week_starts_monday);
                        self.touch();
                    }
                });
                setting_row(ui, "Vacation days per year", "Used for the leave balance in Calendar.", |ui| {
                    if ui.add(egui::DragValue::new(&mut self.data.prefs.vacation_days).range(0.0..=366.0).speed(0.5).suffix(" days")).changed() {
                        self.data.prefs.updated = model::now_ms();
                        self.touch();
                    }
                });
                setting_row(ui, "Default currency", "Used for projects without their own currency. Set one per project in its editor.", |ui| {
                    if w::field(ui, &mut self.data.prefs.currency, "$", 70.0).changed() {
                        self.data.prefs.updated = model::now_ms();
                        self.touch();
                    }
                });
            });

            settings_group(ui, "Invoices", |ui| {
                w::muted(ui, "Printed on the PDF invoices you create from a project page (Create invoice). Synced with your other settings.");
                ui.add_space(8.0);
                let mut changed = false;
                let mut logo_err: Option<String> = None;
                let inv = &mut self.data.prefs.invoice;
                egui::Grid::new("inv-prof").num_columns(2).spacing(vec2(18.0, 10.0)).show(ui, |ui| {
                    let ml = |ui: &mut Ui, v: &mut String, hint: &str| {
                        ui.add(egui::TextEdit::multiline(v).hint_text(hint).desired_rows(2).desired_width(360.0).margin(w::FIELD_MARGIN)).changed()
                    };
                    w::muted(ui, "Business name");
                    changed |= w::field(ui, &mut inv.business, "Your name or company", 360.0).changed();
                    ui.end_row();
                    w::muted(ui, "Address");
                    changed |= ml(ui, &mut inv.address, "Street, city, country");
                    ui.end_row();
                    w::muted(ui, "Email");
                    changed |= w::field(ui, &mut inv.email, "billing@example.com", 360.0).changed();
                    ui.end_row();
                    w::muted(ui, "Phone");
                    changed |= w::field(ui, &mut inv.phone, "Optional", 360.0).changed();
                    ui.end_row();
                    w::muted(ui, "Tax / VAT ID");
                    changed |= w::field(ui, &mut inv.tax_id, "Optional", 360.0).changed();
                    ui.end_row();
                    w::muted(ui, "Payment details");
                    changed |= ml(ui, &mut inv.payment, "Bank, account number, or how to pay");
                    ui.end_row();
                    w::muted(ui, "Footer");
                    changed |= w::field(ui, &mut inv.footer, "Thank you for your business.", 360.0).changed();
                    ui.end_row();
                    w::muted(ui, "Numbering");
                    ui.horizontal(|ui| {
                        changed |= w::field(ui, &mut inv.prefix, "INV-", 80.0).changed();
                        w::muted(ui, "next");
                        changed |= ui.add(egui::DragValue::new(&mut inv.next_number).range(1..=9_999_999)).changed();
                        w::muted(ui, format!("→ {}", crate::invoice::next_number(inv)));
                    });
                    ui.end_row();
                    w::muted(ui, "Payment terms");
                    ui.horizontal(|ui| {
                        changed |= ui.add(egui::DragValue::new(&mut inv.terms_days).range(0..=365)).changed();
                        w::muted(ui, "days");
                    });
                    ui.end_row();
                    w::muted(ui, "Tax");
                    ui.horizontal(|ui| {
                        changed |= w::field(ui, &mut inv.tax_label, "VAT", 80.0).changed();
                        changed |= ui.add(egui::DragValue::new(&mut inv.tax_rate).range(0.0..=100.0).speed(0.5).max_decimals(2).suffix("%")).changed();
                        w::muted(ui, if inv.tax_rate > 0.0 { "added to the subtotal" } else { "no tax line" });
                    });
                    ui.end_row();
                    w::muted(ui, "Logo");
                    ui.horizontal(|ui| {
                        if w::button(ui, w::Kind::Subtle, None, if inv.logo.is_empty() { "Choose logo…" } else { "Change logo…" }).clicked()
                            && let Some(path) = rfd::FileDialog::new().add_filter("Image", &["png", "jpg", "jpeg"]).pick_file()
                        {
                            // Check the size before reading: the picker accepts any file.
                            let too_big = std::fs::metadata(&path).map(|m| m.len() > model::MAX_LOGO_BYTES as u64).unwrap_or(false);
                            match if too_big { Ok(Vec::new()) } else { std::fs::read(&path) } {
                                _ if too_big => logo_err = Some("That image is over 1 MB. Use a smaller PNG or JPEG.".into()),
                                Ok(b) if b.len() > model::MAX_LOGO_BYTES => logo_err = Some("That image is over 1 MB. Use a smaller PNG or JPEG.".into()),
                                Ok(b) if crate::pdf::Image::from_bytes(&b).is_some() => {
                                    use base64::Engine;
                                    inv.logo = base64::engine::general_purpose::STANDARD.encode(&b);
                                    changed = true;
                                }
                                Ok(_) => logo_err = Some("Use a PNG or an RGB/grayscale JPEG, at most 4096 px on each side.".into()),
                                Err(e) => logo_err = Some(e.to_string()),
                            }
                        }
                        if !inv.logo.is_empty() {
                            w::muted(ui, format!("Logo set ({} KB)", inv.logo.len() * 3 / 4 / 1024));
                            if w::button(ui, w::Kind::Ghost, None, "Remove").clicked() {
                                inv.logo.clear();
                                changed = true;
                            }
                        } else {
                            w::muted(ui, "PNG or JPEG, up to 1 MB. Without one, the business name is used.");
                        }
                    });
                    ui.end_row();
                });
                if changed {
                    self.data.prefs.updated = model::now_ms();
                    self.touch();
                }
                if let Some(e) = logo_err {
                    self.notify_err(e);
                }
            });

            settings_group(ui, "Public holidays", |ui| {
                w::muted(ui, "Fetch nationwide public holidays into your calendar. Only the year and country code are sent (date.nager.at).");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    w::muted(ui, "Country");
                    if w::field(ui, &mut self.data.prefs.country, "DE", 50.0).changed() {
                        self.data.prefs.updated = model::now_ms();
                        self.touch();
                    }
                    let y = model::today().year();
                    for year in [y, y + 1] {
                        let label = if self.holiday_busy { "Loading…".to_owned() } else { format!("Add {year}") };
                        if w::button(ui, w::Kind::Subtle, None, &label).clicked() {
                            let ctx = ui.ctx().clone();
                            self.fetch_holidays(&ctx, year);
                        }
                    }
                });
            });

            settings_group(ui, "Automation", |ui| {
                setting_row(ui, "Start timer when Mr.Timer opens", "Pair with launching Mr.Timer at login for hands-free tracking.", |ui| {
                    if w::switch(ui, &mut self.settings.auto_start).changed() {
                        self.touch_settings();
                    }
                });
                setting_row(ui, "Stop timer when Mr.Timer quits", "", |ui| {
                    if w::switch(ui, &mut self.settings.stop_on_quit).changed() {
                        self.touch_settings();
                    }
                });
                setting_row(ui, "When the screen locks", "Applied at the moment of locking. Break mode resumes work when you unlock.", |ui| {
                    use crate::store::LockAction;
                    let mut v = self.settings.lock_action;
                    if w::segmented(ui, &mut v, &[(LockAction::Nothing, "Keep running"), (LockAction::Break, "Start break"), (LockAction::Stop, "Stop")]) {
                        self.settings.lock_action = v;
                        self.touch_settings();
                    }
                });
                let wl = crate::app::is_wayland();
                setting_row(
                    ui,
                    "Closing the window keeps Mr.Timer in the tray",
                    if wl { "On Wayland the window is minimised instead of hidden. Quit from the tray menu or with Ctrl+Q." } else { "Quit from the tray menu or with Ctrl+Q." },
                    |ui| {
                        if w::switch(ui, &mut self.settings.close_to_tray).changed() {
                            self.touch_settings();
                        }
                    },
                );
                #[cfg(target_os = "linux")]
                if wl || self.settings.prefer_x11 {
                    setting_row(
                        ui,
                        "Run through XWayland",
                        "Lets the tray hide and reopen the window, which Wayland does not allow. May look softer with fractional scaling. Takes effect after a restart.",
                        |ui| {
                            if w::switch(ui, &mut self.settings.prefer_x11).changed() {
                                self.touch_settings();
                            }
                        },
                    );
                }
                ui.add_space(4.0);
                w::muted(ui, "Command line: mrtimer start <project> -m <note>, stop, break, toggle, status, today. Bind them to global hotkeys in your OS.");
            });

            // Tracking safety
            settings_group(ui, "Forgotten timers", |ui| {
                setting_row(
                    ui,
                    "Detect forgotten timers",
                    "When the computer sleeps or Mr.Timer is closed while a timer runs, offer to stop it at the moment you left.",
                    |ui| {
                        if w::switch(ui, &mut self.settings.forgotten_enabled).changed() {
                            self.touch_settings();
                        }
                    },
                );
                if self.settings.forgotten_enabled {
                    setting_row(ui, "Away for longer than", "", |ui| {
                        if ui.add(egui::DragValue::new(&mut self.settings.forgotten_after_min).range(5..=600).suffix(" min")).changed() {
                            self.touch_settings();
                        }
                    });
                    setting_row(ui, "Ask after a session of", "0 turns this check off.", |ui| {
                        if ui.add(egui::DragValue::new(&mut self.settings.max_session_h).range(0..=24).suffix(" h")).changed() {
                            self.touch_settings();
                        }
                    });
                }
            });

            settings_group(ui, "App usage", |ui| {
                setting_row(ui, "Record which app is in front", "Sampled every 5 seconds. Stays on this device and is never synced.", |ui| {
                    if w::switch(ui, &mut self.settings.track_apps).changed() {
                        self.touch_settings();
                    }
                });
                if self.settings.track_apps {
                    setting_row(ui, "Only while a work timer runs", "", |ui| {
                        if w::switch(ui, &mut self.settings.apps_only_while_running).changed() {
                            self.touch_settings();
                        }
                    });
                    if cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some() {
                        w::muted(ui, "Wayland: works on Hyprland and Sway, and on GNOME with the “Focused Window D-Bus” extension. Elsewhere only X11 apps are seen.");
                    }
                }
            });

            settings_group(ui, "Work screenshots", |ui| {
                setting_row(ui, "Take one every", "Only while a work timer runs on a project with screenshots on (turn them on in the project's editor). The exact moment varies.", |ui| {
                    let mut v = self.settings.shot_every_min;
                    if w::segmented(ui, &mut v, &[(5, "5 min"), (10, "10 min"), (15, "15 min"), (30, "30 min")]) {
                        self.settings.shot_every_min = v;
                        self.touch_settings();
                    }
                });
                let n = self.shot_pending.len();
                ui.horizontal(|ui| {
                    if w::button(ui, w::Kind::Subtle, None, "Review screenshots").clicked() {
                        self.shot_review = true;
                    }
                    if w::button(ui, w::Kind::Ghost, None, "Test screenshot").on_hover_text("Takes one and throws it away. Your desktop may ask you to allow it once.").clicked() {
                        let ctx = ui.ctx().clone();
                        self.test_screenshot(&ctx);
                    }
                    w::muted(ui, if n == 0 { "Nothing waiting to upload".to_owned() } else { format!("{n} waiting to upload") });
                });
                if let Some(e) = self.shot_err.clone() {
                    if e.starts_with(crate::capture::REFUSED) {
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(RichText::new("Your desktop blocked screenshots and did not ask you. You can allow them for Mr.Timer here; this saves the same permission as the desktop's own Allow button.").color(p.bad)).wrap());
                        ui.add_space(6.0);
                        if w::button(ui, w::Kind::Primary, None, "Allow screenshots").clicked() {
                            let ctx = ui.ctx().clone();
                            self.shot_err = None;
                            self.allow_screenshots(&ctx);
                        }
                    } else {
                        ui.label(RichText::new(e).color(p.bad));
                    }
                }
            });

            if crate::updates::repo().is_some() {
                settings_group(ui, "Updates", |ui| {
                    setting_row(ui, "Check for updates daily", "", |ui| {
                        if w::switch(ui, &mut self.settings.check_updates).changed() {
                            self.touch_settings();
                        }
                    });
                    ui.horizontal(|ui| {
                        if w::button(ui, w::Kind::Subtle, None, if self.update_busy { "Checking…" } else { "Check now" }).clicked() {
                            let ctx = ui.ctx().clone();
                            self.check_updates(&ctx, true);
                        }
                        self.update_actions(ui);
                    });
                });
            }

            // Data
            settings_group(ui, "Backups", |ui| {
                ui.horizontal(|ui| {
                    if w::button(ui, w::Kind::Subtle, None, "Export backup…").on_hover_text("Everything in one .mrtimer file").clicked() {
                        self.export_backup();
                    }
                    if w::button(ui, w::Kind::Subtle, None, "Restore backup…").on_hover_text("Merge a .mrtimer file into your data").clicked() {
                        self.import_backup(None);
                    }
                    if w::button(ui, w::Kind::Ghost, None, "Open backups folder").clicked() {
                        let d = crate::store::backup_dir();
                        let _ = std::fs::create_dir_all(&d);
                        let _ = open::that_detached(d);
                    }
                });
                ui.add_space(6.0);
                w::muted(
                    ui,
                    "A .mrtimer file holds all projects, entries, absences and preferences. Restoring merges it in: \
                     nothing you have is removed, the latest edit of each record wins, and entries deleted since \
                     the backup come back. \
                     A backup is taken automatically each day the app opens or closes (last 14 kept here).",
                );
                if self.drive_connected() {
                    ui.add_space(4.0);
                    w::muted(ui, "With Drive sync on, a daily backup is also kept in Drive under Mr.Timer/Backups (last 30).");
                }
            });

            settings_group(ui, "Data", |ui| {
                ui.horizontal(|ui| {
                    if w::button(ui, w::Kind::Subtle, None, "Import CSV…").clicked() {
                        self.import_csv();
                    }
                    if w::button(ui, w::Kind::Subtle, None, "Export all as CSV…").clicked() {
                        self.export_csv(None, &format!("mrtimer-all-{}.csv", model::today()));
                    }
                    if w::button(ui, w::Kind::Subtle, None, "Export all as Excel…").clicked() {
                        self.export_xlsx(None, &format!("mrtimer-all-{}.xlsx", model::today()));
                    }
                    if w::button(ui, w::Kind::Ghost, None, "Open data folder").clicked() {
                        let _ = open::that_detached(crate::store::dir());
                    }
                });
                ui.add_space(6.0);
                w::muted(ui, "Import reads Mr.Timer, Toggl, Clockify and Harvest style CSV columns. Duplicates are skipped.");
                ui.add_space(2.0);
                ui.label(RichText::new(crate::store::data_path().display().to_string()).font(theme::mono(11.5)).color(p.faint));
            });

            settings_group(ui, "Reset", |ui| {
                setting_row(ui, "Reset everything", "Erases this computer's Mr.Timer data and settings after saving a backup. Google Drive is not touched.", |ui| {
                    if w::button(ui, w::Kind::Danger, None, "Reset…").clicked() {
                        self.reset_open = true;
                    }
                });
            });

            // Sync
            self.sync_settings(ui);
            ui.add_space(30.0);
            ui.horizontal(|ui| {
                w::muted(ui, format!("Mr.Timer {}", env!("CARGO_PKG_VERSION")));
                ui.add_space(10.0);
                for (k, d) in [("Space", "start/stop"), ("B", "break"), ("Ctrl K", "note"), ("Ctrl N", "add"), ("Ctrl M", "floating timer"), ("← →", "navigate")] {
                    w::kbd(ui, k);
                    w::muted(ui, d);
                }
            });
            ui.add_space(30.0);
        });
    }

    fn sync_settings(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        settings_group(ui, "Google Drive sync", |ui| {
            if self.drive_connected() {
                ui.horizontal(|ui| {
                    w::paint_icon(ui.painter(), Rect::from_center_size(ui.cursor().min + vec2(8.0, 10.0), vec2(14.0, 14.0)), Icon::Check, p.good);
                    ui.add_space(20.0);
                    let who = if self.settings.drive.account.is_empty() { "your Google account".to_owned() } else { self.settings.drive.account.clone() };
                    ui.label(RichText::new(format!("Connected to {who}")).font(theme::fm(13.5)));
                });
                ui.add_space(4.0);
                let status = if self.sync_busy {
                    "Syncing now…".to_owned()
                } else if let Some(e) = &self.sync_err {
                    format!("Last attempt failed: {e}")
                } else if self.settings.last_sync > 0 {
                    format!("Last synced {}", ago(now_s() - self.settings.last_sync))
                } else {
                    "Not synced yet".to_owned()
                };
                ui.label(RichText::new(status).color(if self.sync_err.is_some() { p.bad } else { p.muted }));
                ui.add_space(8.0);
                setting_row(ui, "Sync automatically", "On launch, shortly after each change, every 10 minutes and on quit.", |ui| {
                    if w::switch(ui, &mut self.settings.auto_sync).changed() {
                        self.touch_settings();
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if w::button(ui, w::Kind::Primary, Some(Icon::Cloud), "Sync now").clicked() {
                        let ctx = ui.ctx().clone();
                        self.start_sync(&ctx);
                    }
                    if w::button(ui, w::Kind::Ghost, None, "Disconnect").clicked() {
                        let keep = (self.settings.drive.client_id.clone(), self.settings.drive.client_secret.clone());
                        self.settings.drive = Default::default();
                        self.settings.drive.client_id = keep.0;
                        self.settings.drive.client_secret = keep.1;
                        self.touch_settings();
                    }
                });
            } else {
                w::muted(
                    ui,
                    "Sync keeps a Mr.Timer folder in your own Google Drive: Mr.Timer.mrtimer, which every device \
                     signed in to the same account merges with, and a daily backup in Backups (last 30). Mr.Timer can only \
                     see files it created there, never your other documents. It syncs when the app opens, after changes, \
                     every 10 minutes and when it closes.",
                );
                ui.add_space(10.0);
                let builtin = crate::sync::has_builtin_client();
                let own = |this: &mut Self, ui: &mut Ui| {
                    for (i, s) in [
                        "Open Google Cloud Console, create a project and enable the Google Drive API.",
                        "Under Google Auth Platform, configure the consent screen (External).",
                        "Create an OAuth client ID of type “Desktop app”. Paste its ID and secret below.",
                        "Under Audience, press “Publish app”. In Testing mode Google ends sign-ins after 7 days.",
                    ]
                    .iter()
                    .enumerate()
                    {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new(format!("{}.", i + 1)).font(theme::mono(12.5)).color(p.faint));
                            w::muted(ui, *s);
                        });
                    }
                    ui.add_space(4.0);
                    if ui.link("console.cloud.google.com/apis/credentials").clicked() {
                        let _ = open::that_detached("https://console.cloud.google.com/apis/credentials");
                    }
                    ui.add_space(8.0);
                    egui::Grid::new("drive-grid").num_columns(2).spacing(vec2(18.0, 10.0)).show(ui, |ui| {
                        w::muted(ui, "Client ID");
                        let hint = if builtin { "Empty: use Mr.Timer's" } else { "123…apps.googleusercontent.com" };
                        if w::field(ui, &mut this.settings.drive.client_id, hint, 420.0).changed() {
                            this.touch_settings();
                        }
                        ui.end_row();
                        w::muted(ui, "Client secret");
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut this.settings.drive.client_secret)
                                    .password(true)
                                    .desired_width(420.0)
                                    .margin(w::FIELD_MARGIN),
                            )
                            .changed()
                        {
                            this.touch_settings();
                        }
                        ui.end_row();
                    });
                };
                if builtin {
                    // Ready to go: one click. Own client only for those who want it.
                    egui::CollapsingHeader::new(RichText::new("Use your own Google Cloud client (advanced)").font(theme::f(12.5)).color(p.muted))
                        .id_salt("own-client")
                        .default_open(!self.settings.drive.client_id.trim().is_empty())
                        .show(ui, |ui| own(self, ui));
                } else {
                    ui.label(RichText::new("One-time setup").font(theme::fm(13.5)));
                    ui.add_space(2.0);
                    own(self, ui);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    let label = if self.sync_busy { "Waiting for browser…" } else { "Connect Google Drive" };
                    if w::button(ui, w::Kind::Primary, Some(Icon::Cloud), label).clicked() && !self.sync_busy {
                        let ctx = ui.ctx().clone();
                        self.start_connect(&ctx);
                    }
                    if let Some(e) = &self.sync_err {
                        ui.label(RichText::new(e).color(p.bad));
                    }
                });
            }
        });
    }
}

fn fmt_days(v: f32) -> String {
    if v.fract() == 0.0 { format!("{v:.0}d") } else { format!("{v:.1}d") }
}

fn absence_color(k: AbsenceKind, p: &Pal) -> Color32 {
    match k {
        AbsenceKind::Leave => p.good,
        AbsenceKind::Sick => p.bad,
        AbsenceKind::Holiday => Color32::from_rgb(150, 140, 255),
    }
}

fn settings_group(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    w::section_title(ui, title);
    ui.add_space(8.0);
    w::card(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(22.0);
}

fn setting_row(ui: &mut Ui, label: &str, help: &str, add: impl FnOnce(&mut Ui)) {
    let p = pal(ui.ctx());
    // Label and control share one centre line, at least a control tall.
    let lw = (ui.available_width() - 260.0).max(120.0);
    let lh = ui.painter().layout(label.to_owned(), theme::fm(13.5), p.text, lw).size().y
        + if help.is_empty() { 0.0 } else { 2.0 + ui.painter().layout(help.to_owned(), theme::f(12.0), p.muted, lw).size().y };
    let h = lh.max(w::CONTROL_H);
    ui.horizontal(|ui| {
        ui.set_min_height(h);
        ui.allocate_ui_with_layout(vec2(lw, h), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_size(vec2(lw, h));
            ui.add_space((h - lh) / 2.0);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(egui::Label::new(RichText::new(label).font(theme::fm(13.5)).color(p.text)).wrap());
            if !help.is_empty() {
                ui.add(egui::Label::new(RichText::new(help).font(theme::f(12.0)).color(p.muted)).wrap());
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
    });
    ui.add_space(4.0);
}


// =====================================================================
// About
// =====================================================================

const WITSBERRY_URL: &str = "https://witsberry.com";

/// Which logo a link row shows.
#[derive(Clone, Copy)]
enum Logo {
    Witsberry,
    Centme,
    RustPress,
}

/// A full-width clickable row: product logo, title, subtitle, arrow.
fn link_row(ui: &mut Ui, p: &Pal, logo: Logo, title: &str, sub: &str, url: &str) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(url);
    let hov = resp.hovered();
    if hov {
        ui.painter().rect_filled(r, CornerRadius::same(10), p.hover.gamma_multiply(0.7));
    }
    let chip = Rect::from_center_size(pos2(r.left() + 30.0, r.center().y), vec2(36.0, 36.0));
    match logo {
        Logo::Witsberry => crate::brand::witsberry_mark(ui.painter(), chip, p.text, if hov { theme::tint(p.hover, p.surface, 0.7) } else { p.surface }),
        Logo::Centme => crate::brand::centme_mark(ui.painter(), chip),
        Logo::RustPress => crate::brand::rustpress_mark(ui.painter(), chip),
    }
    ui.painter().text(pos2(chip.right() + 14.0, r.center().y - 9.0), Align2::LEFT_CENTER, title, theme::fm(14.0), p.text);
    ui.painter().text(pos2(chip.right() + 14.0, r.center().y + 10.0), Align2::LEFT_CENTER, sub, theme::f(12.5), p.muted);
    let a = pos2(r.right() - 22.0, r.center().y);
    w::paint_icon(ui.painter(), Rect::from_center_size(a, vec2(14.0, 14.0)), Icon::Right, if hov { p.text } else { p.faint });
    if resp.clicked() {
        let _ = open::that_detached(url);
    }
}

impl App {
    pub fn view_about(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            let width = ui.available_width().min(720.0);
            let pad = ((ui.available_width() - width) / 2.0).max(0.0);
            ui.horizontal(|ui| {
                ui.add_space(pad);
                ui.vertical(|ui| {
                    ui.set_width(width);
                    self.about_body(ui, &p);
                });
            });
        });
    }

    fn about_body(&mut self, ui: &mut Ui, p: &Pal) {
        // The app.
        w::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                ui.add_space(10.0);
                let (r, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
                crate::brand::mark(ui.painter(), r, 1.0, 1.0);
                ui.add_space(14.0);
                let fs = 30.0;
                let wd = ui.painter().layout_no_wrap(crate::brand::NAME.into(), theme::fb(fs), p.text).size().x;
                let (r, _) = ui.allocate_exact_size(vec2(wd, 36.0), Sense::hover());
                crate::brand::wordmark(ui.painter(), r.left_center(), fs, p.text, 1.0);
                ui.add_space(4.0);
                ui.label(RichText::new(crate::brand::TAGLINE).font(theme::fm(14.0)).color(p.muted));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Version {} · {}", env!("CARGO_PKG_VERSION"), crate::updates::TARGET))
                        .font(theme::mono(11.5))
                        .color(p.faint),
                );
                ui.add_space(14.0);
                ui.label(
                    RichText::new(
                        "A fast, private time tracker. Your timesheets live on this computer, \
                         and sync goes only to your own Google Drive.",
                    )
                    .color(p.muted),
                );
                ui.add_space(8.0);
            });
        });

        // The maker.
        ui.add_space(22.0);
        w::section_title(ui, "Made by");
        ui.add_space(8.0);
        w::card(ui, |ui| {
            ui.set_width(ui.available_width());
            let r = crate::brand::witsberry_logo(ui, 30.0, p.text, p.surface);
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                let _ = open::that_detached(WITSBERRY_URL);
            }
            ui.add_space(12.0);
            ui.label(RichText::new("Signed software, built to the WB-12 standard.").font(theme::fb(15.0)));
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Witsberry builds the software businesses run on, checks it against twelve production checks, \
                     then runs it or hands it all over. Mr.Timer is built the same way.",
                )
                .color(p.muted),
            );
            ui.add_space(14.0);
            if w::button(ui, w::Kind::Subtle, Some(Icon::Right), "Visit witsberry.com").clicked() {
                let _ = open::that_detached(WITSBERRY_URL);
            }
        });

        // What Witsberry offers.
        ui.add_space(22.0);
        w::section_title(ui, "From Witsberry");
        ui.add_space(8.0);
        w::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            link_row(ui, p, Logo::Witsberry, "Software built for your business", "Designed, built and checked to WB-12, then run for you or handed over", WITSBERRY_URL);
            w::hline(ui);
            link_row(ui, p, Logo::Centme, "Centme", "A calm, private money manager", "https://centme.witsberry.com");
            w::hline(ui);
            link_row(ui, p, Logo::RustPress, "RustPress", "Fast publishing that keeps your WordPress content", "https://rustpress.witsberry.com");
        });

        // Developer.
        ui.add_space(22.0);
        w::section_title(ui, "Developer");
        ui.add_space(8.0);
        w::card(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new("dev").num_columns(2).spacing(vec2(24.0, 10.0)).show(ui, |ui| {
                for (k, v) in [
                    ("Developer", "Witsberry Ltd"),
                    ("Registered", "England & Wales, no. 13858949"),
                    ("Address", "128 City Road, London EC1V 2NX, United Kingdom"),
                    ("Established", "2015"),
                ] {
                    w::muted(ui, k);
                    ui.label(RichText::new(v).font(theme::fm(13.5)));
                    ui.end_row();
                }
            });
        });

        // Privacy and open source.
        ui.add_space(22.0);
        w::section_title(ui, "Privacy & open source");
        ui.add_space(8.0);
        w::card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(
                    "No account, no analytics. Witsberry never receives your timesheets. Network use: your own \
                     Google Drive (if connected), public holidays from date.nager.at (if you load them) and \
                     update checks against GitHub Releases (if enabled).",
                )
                .color(p.muted),
            );
            ui.add_space(10.0);
            ui.label(
                RichText::new(
                    "Built with Rust, egui and eframe, chrono, serde, ureq and rustls. Fonts: Plus Jakarta Sans, Geist Mono, Noto Sans Sinhala and Tamil, and Archivo, \
                     under the SIL Open Font License.",
                )
                .color(p.muted),
            );
        });
        ui.add_space(22.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(format!("© {} Witsberry Ltd. All rights reserved.", model::today().year())).font(theme::f(11.5)).color(p.faint));
        });
        ui.add_space(28.0);
    }
}
