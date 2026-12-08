//! Application state, frame loop, timer bar, modals and background work.

use crate::model::{self, Data, Id, Kind, now_s};
use crate::store::{self, Settings, Theme};
use crate::sync;
use crate::theme::{self, pal};
use crate::timefmt;
use crate::widgets::{self as w, Icon};
use chrono::{Duration, NaiveDate, NaiveTime, Timelike};
use eframe::egui::{self, Color32, CornerRadius, Key, Modifiers, RichText, Stroke, Ui, vec2};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Day,
    Week,
    Projects,
    Calendar,
    Reports,
    Settings,
}

impl View {
    pub const ALL: [(View, &'static str, &'static str); 6] = [
        (View::Day, "Today", "1"),
        (View::Week, "Timesheet", "2"),
        (View::Projects, "Projects", "3"),
        (View::Calendar, "Calendar", "4"),
        (View::Reports, "Reports", "5"),
        (View::Settings, "Settings", "6"),
    ];
}

pub struct EntryEdit {
    pub id: Option<Id>,
    pub kind: Kind,
    pub project: Option<Id>,
    pub date: NaiveDate,
    pub start: String,
    pub end: String,
    pub running: bool,
    pub note: String,
    pub paid: bool,
    pub err: String,
}

pub struct ProjectEdit {
    pub id: Option<Id>,
    pub name: String,
    pub client: String,
    pub rate: f64,
    pub color: [u8; 3],
    pub archived: bool,
    pub confirm_delete: bool,
    pub err: String,
}

/// A running timer that probably should have been stopped earlier.
pub struct Forgotten {
    pub entry: Id,
    /// Suggested stop time.
    pub at: i64,
    pub reason: String,
}

pub struct Toast {
    pub text: String,
    pub err: bool,
    pub until: Instant,
}

pub struct App {
    pub data: Data,
    pub settings: Settings,
    dirty: bool,
    settings_dirty: bool,
    last_save: Instant,
    pub view: View,
    pub day: NaiveDate,
    pub week: NaiveDate,
    pub month: NaiveDate,
    pub next_note: String,
    pub edit: Option<EntryEdit>,
    pub proj_edit: Option<ProjectEdit>,
    pub proj_open: Option<Id>,
    pub show_archived: bool,
    pub report_range: crate::views::Range,
    pub toast: Option<Toast>,
    pub forgotten: Option<Forgotten>,
    dismissed_long: Option<Id>,
    sync_tx: Sender<sync::Msg>,
    sync_rx: Receiver<sync::Msg>,
    pub sync_busy: bool,
    pub sync_err: Option<String>,
    sync_due: Option<Instant>,
    last_periodic_sync: Instant,
    pub compact: bool,
    alive: Arc<AtomicI64>,
    sleep_rx: Receiver<i64>,
    last_seen_saved: Instant,
    focus_note: bool,
    pub picker_query: String,
    disk_mtime: Option<std::time::SystemTime>,
    last_disk_check: Instant,
    pub holiday_busy: bool,
    #[cfg(debug_assertions)]
    shots: Option<ShotState>,
}

/// Debug-only: `MRTIMER_SHOTS=dir` walks every screen and saves screenshots.
#[cfg(debug_assertions)]
struct ShotState {
    dir: std::path::PathBuf,
    step: usize,
    frames: u32,
    pending: Arc<std::sync::atomic::AtomicBool>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let data = store::load_data();
        let settings = store::load_settings();
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, settings.theme == Theme::Dark);
        cc.egui_ctx.set_zoom_factor(settings.ui_scale.clamp(0.75, 2.0));

        let (sync_tx, sync_rx) = channel();
        let (sleep_tx, sleep_rx) = channel();
        let alive = Arc::new(AtomicI64::new(now_s()));
        spawn_watchdog(alive.clone(), sleep_tx, cc.egui_ctx.clone());

        let today = model::today();
        let mut app = Self {
            week: model::week_start(today, data.prefs.week_starts_monday),
            month: model::month_start(today),
            data,
            settings,
            dirty: false,
            settings_dirty: false,
            last_save: Instant::now(),
            view: View::Day,
            day: today,
            next_note: String::new(),
            edit: None,
            proj_edit: None,
            proj_open: None,
            show_archived: false,
            report_range: crate::views::Range::ThisWeek,
            toast: None,
            forgotten: None,
            dismissed_long: None,
            sync_tx,
            sync_rx,
            sync_busy: false,
            sync_err: None,
            sync_due: None,
            last_periodic_sync: Instant::now(),
            compact: false,
            alive,
            sleep_rx,
            last_seen_saved: Instant::now(),
            focus_note: false,
            picker_query: String::new(),
            disk_mtime: store::data_mtime(),
            last_disk_check: Instant::now(),
            holiday_busy: false,
            #[cfg(debug_assertions)]
            shots: std::env::var("MRTIMER_SHOTS").ok().map(|d| ShotState {
                dir: d.into(),
                step: 0,
                frames: 0,
                pending: Default::default(),
            }),
        };

        // Timer left running while the app was closed?
        if app.settings.forgotten_enabled
            && let Some(e) = app.data.running() {
                let gap = now_s() - app.settings.last_seen;
                let last_seen = app.settings.last_seen.max(e.start);
                if app.settings.last_seen > 0 && gap > app.settings.forgotten_after_min as i64 * 60 {
                    app.forgotten = Some(Forgotten {
                        entry: e.id.clone(),
                        at: last_seen,
                        reason: format!(
                            "mrtimer was closed from {} until now ({}). The timer kept running.",
                            app.fmt_ts(last_seen),
                            timefmt::human(gap)
                        ),
                    });
                }
            }
        app.settings.last_seen = now_s();
        app.settings_dirty = true;
        if app.settings.auto_start && app.data.running().is_none() && app.forgotten.is_none() {
            app.start_work();
        }
        if app.drive_connected() && app.settings.auto_sync {
            app.sync_due = Some(Instant::now());
        }
        app
    }

    // ---------- persistence ----------

    pub fn touch(&mut self) {
        self.dirty = true;
        if self.settings.auto_sync && self.drive_connected() {
            self.sync_due = Some(Instant::now() + std::time::Duration::from_secs(15));
        }
    }

    pub fn touch_settings(&mut self) {
        self.settings_dirty = true;
    }

    fn persist(&mut self, force: bool) {
        if !force && self.last_save.elapsed().as_millis() < 800 {
            return;
        }
        if self.dirty {
            self.merge_external();
            match store::save_data(&self.data) {
                Ok(()) => {
                    self.dirty = false;
                    self.disk_mtime = store::data_mtime();
                }
                Err(e) => self.notify_err(format!("Could not save data: {e}")),
            }
        }
        if self.settings_dirty
            && store::save_settings(&self.settings).is_ok() {
                self.settings_dirty = false;
            }
        self.last_save = Instant::now();
    }

    /// Pick up edits another process (the CLI) wrote to the data file.
    fn merge_external(&mut self) -> bool {
        let m = store::data_mtime();
        if m.is_none() || m == self.disk_mtime {
            return false;
        }
        let disk = store::load_data();
        self.data.merge(&disk);
        self.disk_mtime = m;
        true
    }

    pub fn notify(&mut self, s: impl Into<String>) {
        self.toast = Some(Toast { text: s.into(), err: false, until: Instant::now() + std::time::Duration::from_secs(4) });
    }

    pub fn notify_err(&mut self, s: impl Into<String>) {
        self.toast = Some(Toast { text: s.into(), err: true, until: Instant::now() + std::time::Duration::from_secs(8) });
    }

    // ---------- sync ----------

    pub fn drive_connected(&self) -> bool {
        !self.settings.drive.refresh_token.is_empty()
    }

    pub fn start_sync(&mut self, ctx: &egui::Context) {
        if self.sync_busy || !self.drive_connected() {
            return;
        }
        self.sync_busy = true;
        self.sync_due = None;
        self.last_periodic_sync = Instant::now();
        sync::spawn_sync(self.settings.drive.clone(), self.data.clone(), self.sync_tx.clone(), ctx.clone());
    }

    pub fn fetch_holidays(&mut self, ctx: &egui::Context, year: i32) {
        if self.holiday_busy {
            return;
        }
        self.holiday_busy = true;
        sync::spawn_holidays(year, self.data.prefs.country.clone(), self.sync_tx.clone(), ctx.clone());
    }

    pub fn start_connect(&mut self, ctx: &egui::Context) {
        if self.sync_busy {
            return;
        }
        self.sync_busy = true;
        self.sync_err = None;
        sync::spawn_connect(self.settings.drive.clone(), self.sync_tx.clone(), ctx.clone());
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        while let Ok(m) = self.sync_rx.try_recv() {
            if !matches!(m, sync::Msg::Holidays(_)) {
                self.sync_busy = false;
            }
            match m {
                sync::Msg::Connected(a) => {
                    self.settings.drive = a;
                    // Write the refresh token to disk right away: losing it
                    // to a crash would mean signing in again.
                    let _ = store::save_settings(&self.settings);
                    self.notify("Connected to Google Drive");
                    self.start_sync(ctx);
                }
                sync::Msg::Synced { merged, auth } => {
                    // Merge rather than replace: local edits made while the
                    // request was in flight must survive.
                    self.data.merge(&merged);
                    self.dirty = true;
                    self.settings.drive = auth;
                    self.settings.last_sync = now_s();
                    self.sync_err = None;
                    self.touch_settings();
                }
                sync::Msg::Holidays(r) => {
                    self.holiday_busy = false;
                    match r {
                        Ok(list) => {
                            let n = self.data.add_holidays(&list);
                            self.touch();
                            self.notify(format!("Added {n} public holidays ({} found)", list.len()));
                        }
                        Err(e) => self.notify_err(format!("Holidays: {e}")),
                    }
                }
                sync::Msg::AuthExpired(detail) => {
                    eprintln!("mrtimer: Google session ended: {detail}");
                    let d = &mut self.settings.drive;
                    d.refresh_token.clear();
                    d.access_token.clear();
                    d.expires_at = 0;
                    self.sync_err = Some("Google sign-in expired or was revoked. Connect again in Settings.".into());
                    self.touch_settings();
                    self.notify_err("Google Drive: sign in again to keep syncing");
                }
                sync::Msg::Failed(e) => {
                    self.sync_err = Some(e.clone());
                    self.notify_err(format!("Sync: {e}"));
                }
            }
        }
        while let Ok(gap_from) = self.sleep_rx.try_recv() {
            if !self.settings.forgotten_enabled || self.forgotten.is_some() {
                continue;
            }
            if let Some(e) = self.data.running() {
                let gap = now_s() - gap_from;
                if gap > self.settings.forgotten_after_min as i64 * 60 {
                    let at = gap_from.max(e.start);
                    self.forgotten = Some(Forgotten {
                        entry: e.id.clone(),
                        at,
                        reason: format!(
                            "This computer was asleep from {} for {}. The timer kept running.",
                            self.fmt_ts(at),
                            timefmt::human(gap)
                        ),
                    });
                }
            }
        }
        // Long session check.
        if self.settings.forgotten_enabled && self.forgotten.is_none()
            && let Some(e) = self.data.running() {
                let limit = self.settings.max_session_h as i64 * 3600;
                if limit > 0 && now_s() - e.start > limit && self.dismissed_long.as_deref() != Some(e.id.as_str()) {
                    self.forgotten = Some(Forgotten {
                        entry: e.id.clone(),
                        at: e.start + limit,
                        reason: format!("This timer has been running for {}. Still on it?", timefmt::human(now_s() - e.start)),
                    });
                }
            }
        if let Some(due) = self.sync_due
            && Instant::now() >= due {
                self.start_sync(ctx);
            }
        if self.settings.auto_sync && self.drive_connected() && self.last_periodic_sync.elapsed().as_secs() > 600 {
            self.start_sync(ctx);
        }
        if self.last_disk_check.elapsed().as_millis() > 1500 {
            self.last_disk_check = Instant::now();
            if self.merge_external() {
                self.touch();
            }
        }
        // Heartbeat for "closed while running" detection.
        if self.last_seen_saved.elapsed().as_secs() >= 30 {
            self.settings.last_seen = self.alive.load(Ordering::Relaxed).max(now_s() - 1);
            self.last_seen_saved = Instant::now();
            self.settings_dirty = true;
        }
    }

    // ---------- formatting ----------

    pub fn fmt_time(&self, t: NaiveTime) -> String {
        timefmt::clock(t, self.settings.clock_24h)
    }

    pub fn fmt_ts(&self, ts: i64) -> String {
        let l = model::to_local(ts);
        let t = self.fmt_time(l.time());
        if l.date_naive() == model::today() { t } else { format!("{} {t}", l.format("%a %-d %b")) }
    }

    pub fn money(&self, v: f64) -> String {
        timefmt::money(v, &self.data.prefs.currency)
    }

    // ---------- timer actions ----------

    pub fn start_work(&mut self) {
        let note = std::mem::take(&mut self.next_note);
        let project = self.settings.last_project.clone().filter(|id| self.data.project(&Some(id.clone())).is_some());
        self.data.start(Kind::Work, project, note.trim().to_owned(), now_s());
        self.touch();
    }

    pub fn start_break(&mut self) {
        self.data.start(Kind::Break, None, String::new(), now_s());
        self.touch();
    }

    pub fn stop(&mut self) {
        self.data.stop(now_s());
        self.forgotten = None;
        self.touch();
    }

    pub fn toggle(&mut self) {
        match self.data.running().map(|e| e.kind) {
            Some(Kind::Work) => self.stop(),
            Some(Kind::Break) => self.start_work(),
            None => self.start_work(),
        }
    }

    pub fn open_new_entry(&mut self, day: NaiveDate, from: Option<i64>, to: Option<i64>) {
        let now = model::to_local(now_s());
        let (s, e) = match (from, to) {
            (Some(a), Some(b)) => (model::to_local(a).time(), model::to_local(b).time()),
            _ => {
                let end = if day == model::today() { now.time() } else { NaiveTime::from_hms_opt(17, 0, 0).unwrap() };
                (end - Duration::hours(1), end)
            }
        };
        self.edit = Some(EntryEdit {
            id: None,
            kind: Kind::Work,
            project: self.settings.last_project.clone(),
            date: day,
            start: self.fmt_time(s.with_second(0).unwrap()),
            end: self.fmt_time(e.with_second(0).unwrap()),
            running: false,
            note: String::new(),
            paid: false,
            err: String::new(),
        });
    }

    pub fn open_edit_entry(&mut self, id: &str) {
        let Some(e) = self.data.live_entries().find(|e| e.id == id).cloned() else { return };
        let s = model::to_local(e.start);
        self.edit = Some(EntryEdit {
            id: Some(e.id.clone()),
            kind: e.kind,
            project: e.project.clone(),
            date: s.date_naive(),
            start: self.fmt_time(s.time()),
            end: e.end.map(|x| self.fmt_time(model::to_local(x).time())).unwrap_or_default(),
            running: e.end.is_none(),
            note: e.note.clone(),
            paid: e.paid,
            err: String::new(),
        });
    }

    pub fn delete_entry(&mut self, id: &str) {
        if let Some(e) = self.data.entry_mut(id) {
            e.deleted = true;
            e.updated = model::now_ms();
            self.touch();
            self.notify("Entry deleted");
        }
    }

    pub fn open_project_editor(&mut self, id: Option<&str>) {
        self.proj_edit = Some(match id.and_then(|id| self.data.live_projects().find(|p| p.id == id)) {
            Some(p) => ProjectEdit {
                id: Some(p.id.clone()),
                name: p.name.clone(),
                client: p.client.clone(),
                rate: p.rate,
                color: p.color,
                archived: p.archived,
                confirm_delete: false,
                err: String::new(),
            },
            None => ProjectEdit {
                id: None,
                name: String::new(),
                client: String::new(),
                rate: 0.0,
                color: model::PALETTE[self.data.live_projects().count() % model::PALETTE.len()],
                archived: false,
                confirm_delete: false,
                err: String::new(),
            },
        });
    }

    // ---------- shortcuts ----------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.memory(|m| m.focused().is_some()) || self.edit.is_some() || self.proj_edit.is_some();
        let cmd = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        if cmd(Key::M) {
            self.set_compact(ctx, !self.compact);
        }
        if cmd(Key::N) {
            self.open_new_entry(self.day, None, None);
        }
        if cmd(Key::K) {
            self.view = View::Day;
            self.focus_note = true;
        }
        if cmd(Key::Enter) {
            self.toggle();
        }
        if typing {
            return;
        }
        let plain = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if plain(Key::Space) {
            self.toggle();
        }
        if plain(Key::B) {
            if self.data.running().map(|e| e.kind) == Some(Kind::Break) {
                self.start_work();
            } else if self.data.running().is_some() {
                self.start_break();
            }
        }
        for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].into_iter().enumerate() {
            if plain(k) {
                self.view = View::ALL[i].0;
                self.proj_open = None;
            }
        }
        if plain(Key::T) {
            self.go_today();
        }
        if plain(Key::ArrowLeft) {
            self.step(-1);
        }
        if plain(Key::ArrowRight) {
            self.step(1);
        }
        if plain(Key::Slash) {
            self.focus_note = true;
        }
    }

    pub fn go_today(&mut self) {
        let t = model::today();
        self.day = t;
        self.week = model::week_start(t, self.data.prefs.week_starts_monday);
        self.month = model::month_start(t);
    }

    pub fn step(&mut self, n: i64) {
        match self.view {
            View::Day => self.day += Duration::days(n),
            View::Week => self.week += Duration::days(7 * n),
            View::Calendar => self.month = model::add_months(self.month, n as i32),
            _ => {}
        }
    }

    pub fn set_compact(&mut self, ctx: &egui::Context, on: bool) {
        self.compact = on;
        use egui::ViewportCommand as C;
        if on {
            ctx.send_viewport_cmd(C::Decorations(false));
            ctx.send_viewport_cmd(C::MinInnerSize(vec2(300.0, 56.0)));
            ctx.send_viewport_cmd(C::InnerSize(vec2(380.0, 60.0)));
            ctx.send_viewport_cmd(C::WindowLevel(egui::WindowLevel::AlwaysOnTop));
            ctx.send_viewport_cmd(C::Resizable(false));
        } else {
            ctx.send_viewport_cmd(C::Decorations(true));
            ctx.send_viewport_cmd(C::WindowLevel(egui::WindowLevel::Normal));
            ctx.send_viewport_cmd(C::Resizable(true));
            ctx.send_viewport_cmd(C::MinInnerSize(vec2(760.0, 520.0)));
            ctx.send_viewport_cmd(C::InnerSize(vec2(1120.0, 740.0)));
        }
    }

    // ---------- project picker ----------

    /// A button that opens a searchable project list. Returns the choice.
    pub fn project_picker(&mut self, ui: &mut Ui, salt: &str, current: &Option<Id>, width: f32) -> Option<Option<Id>> {
        let p = pal(ui.ctx());
        let (name, color) = match self.data.project(current) {
            Some(pr) => (pr.name.clone(), Some(theme::project_color(pr.color))),
            None => ("No project".to_owned(), None),
        };
        let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), egui::Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let hov = resp.hovered();
        ui.painter().rect(
            rect,
            CornerRadius::same(theme::R),
            if hov { p.hover } else { p.raised },
            Stroke::new(1.0, if hov { p.line_strong } else { p.line }),
            egui::StrokeKind::Inside,
        );
        let c = color.unwrap_or(p.faint);
        ui.painter().rect_filled(
            egui::Rect::from_center_size(egui::pos2(rect.left() + 14.0, rect.center().y), vec2(8.0, 8.0)),
            CornerRadius::same(2),
            c,
        );
        let galley = ui.painter().layout(
            name,
            theme::fm(13.0),
            if color.is_some() { p.text } else { p.muted },
            rect.width() - 46.0,
        );
        let galley = if galley.rows.len() > 1 {
            ui.painter().layout_no_wrap(
                galley.text().chars().take(((rect.width() - 50.0) / 7.5) as usize).collect::<String>() + "…",
                theme::fm(13.0),
                p.text,
            )
        } else {
            galley
        };
        ui.painter().galley(egui::pos2(rect.left() + 26.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
        w::paint_icon(
            ui.painter(),
            egui::Rect::from_center_size(egui::pos2(rect.right() - 14.0, rect.center().y), vec2(10.0, 10.0)),
            Icon::Right,
            p.faint,
        );

        let mut choice = None;
        let popup_id = ui.scope_id().with(("picker", salt));
        let mut open_now = false;
        if resp.clicked() {
            egui::Popup::toggle_id(ui.ctx(), popup_id);
            self.picker_query.clear();
            open_now = true;
        }
        let mut create: Option<String> = None;
        egui::Popup::new(popup_id, ui.ctx().clone(), &resp, ui.layer_id())
            .open_memory(None)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(width.max(260.0))
            .show(|ui| {
                ui.set_min_width(width.max(260.0));
                let q = ui.add(
                    egui::TextEdit::singleline(&mut self.picker_query)
                        .hint_text("Search or create…")
                        .desired_width(f32::INFINITY)
                        .margin(egui::Margin::symmetric(8, 6)),
                );
                if open_now {
                    q.request_focus();
                }
                let query = self.picker_query.trim().to_lowercase();
                let enter = q.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                ui.add_space(4.0);
                let mut first: Option<Option<Id>> = None;
                egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                    if query.is_empty()
                        && picker_row(ui, None, "No project", current.is_none()).clicked() {
                            choice = Some(None);
                        }
                    let mut list: Vec<_> = self
                        .data
                        .live_projects()
                        .filter(|pr| !pr.archived)
                        .filter(|pr| {
                            query.is_empty()
                                || pr.name.to_lowercase().contains(&query)
                                || pr.client.to_lowercase().contains(&query)
                        })
                        .map(|pr| (pr.id.clone(), pr.name.clone(), pr.client.clone(), pr.color))
                        .collect();
                    list.sort_by_key(|a| a.1.to_lowercase());
                    for (id, name, client, col) in list {
                        if first.is_none() {
                            first = Some(Some(id.clone()));
                        }
                        let label = if client.is_empty() { name } else { format!("{name}  ·  {client}") };
                        if picker_row(ui, Some(theme::project_color(col)), &label, current.as_deref() == Some(id.as_str()))
                            .clicked()
                        {
                            choice = Some(Some(id));
                        }
                    }
                    if !query.is_empty() && self.data.find_project_by_name(&self.picker_query).is_none() {
                        let label = format!("Create “{}”", self.picker_query.trim());
                        if picker_row(ui, None, &label, false).clicked() {
                            create = Some(self.picker_query.trim().to_owned());
                        }
                    }
                });
                if enter {
                    if let Some(f) = first {
                        choice = Some(f);
                    } else if !query.is_empty() {
                        create = Some(self.picker_query.trim().to_owned());
                    }
                }
            });
        if let Some(name) = create {
            let id = self.data.add_project(&name);
            self.touch();
            choice = Some(Some(id));
        }
        if choice.is_some() {
            egui::Popup::close_id(ui.ctx(), popup_id);
        }
        choice
    }

    // ---------- timer bar ----------

    fn timer_bar(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let running = self.data.running().cloned();
        let now = now_s();
        let frame = egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, if running.as_ref().map(|e| e.kind) == Some(Kind::Work) { p.rec.gamma_multiply(0.55) } else { p.line }))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::symmetric(14, 12));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                match &running {
                    Some(e) if e.kind == Kind::Work => {
                        if let Some(c) = self.project_picker(ui, "run", &e.project, 200.0) {
                            if let Some(x) = self.data.entry_mut(&e.id) {
                                x.project = c.clone();
                                x.updated = model::now_ms();
                            }
                            self.settings.last_project = c;
                            self.touch_settings();
                            self.touch();
                        }
                        let mut note = e.note.clone();
                        let r = w::field(ui, &mut note, "Add a note…", (ui.available_width() - 330.0).max(80.0));
                        if r.changed() {
                            if let Some(x) = self.data.entry_mut(&e.id) {
                                x.note = note;
                                x.updated = model::now_ms();
                            }
                            self.touch();
                        }
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            ui.memory_mut(|m| m.surrender_focus(r.id));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if w::button(ui, w::Kind::Rec, Some(Icon::Stop), "Stop").on_hover_text("Space").clicked() {
                                self.stop();
                            }
                            if w::button(ui, w::Kind::Subtle, Some(Icon::Cup), "Break").on_hover_text("B").clicked() {
                                self.start_break();
                            }
                            ui.add_space(6.0);
                            ui.label(RichText::new(timefmt::hms(e.secs(now))).font(theme::mono(24.0)).color(p.text));
                            pulse_dot(ui, p.rec);
                        });
                    }
                    Some(e) => {
                        ui.add_space(2.0);
                        w::paint_icon(ui.painter(), egui::Rect::from_center_size(ui.cursor().min + vec2(8.0, 16.0), vec2(16.0, 16.0)), Icon::Cup, p.brk);
                        ui.add_space(20.0);
                        ui.label(RichText::new("On a break").font(theme::fm(14.0)).color(p.brk));
                        w::muted(ui, format!("since {}", self.fmt_ts(e.start)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if w::button(ui, w::Kind::Subtle, Some(Icon::Stop), "End day").clicked() {
                                self.stop();
                            }
                            if w::button(ui, w::Kind::Primary, Some(Icon::Play), "Resume").on_hover_text("Space").clicked() {
                                self.start_work();
                            }
                            ui.add_space(6.0);
                            ui.label(RichText::new(timefmt::hms(e.secs(now))).font(theme::mono(24.0)).color(p.brk));
                        });
                    }
                    None => {
                        let cur = self.settings.last_project.clone();
                        if let Some(c) = self.project_picker(ui, "next", &cur, 200.0) {
                            self.settings.last_project = c;
                            self.touch_settings();
                        }
                        let r = w::field(ui, &mut self.next_note, "What are you working on?", (ui.available_width() - 130.0).max(80.0));
                        if self.focus_note {
                            r.request_focus();
                            self.focus_note = false;
                        }
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if w::button_sized(ui, w::Kind::Primary, Some(Icon::Play), "Start", Some(vec2(104.0, 32.0)))
                                .on_hover_text("Space · Enter in the note field")
                                .clicked()
                                || enter
                            {
                                self.start_work();
                            }
                        });
                    }
                }
            });
        });
    }

    fn forgotten_banner(&mut self, ui: &mut Ui) {
        let Some(f) = &self.forgotten else { return };
        let p = pal(ui.ctx());
        let (entry, at, reason) = (f.entry.clone(), f.at, f.reason.clone());
        // Stale (entry stopped elsewhere, e.g. via sync)?
        if self.data.running().map(|e| e.id.as_str()) != Some(entry.as_str()) {
            self.forgotten = None;
            return;
        }
        ui.add_space(10.0);
        egui::Frame::new()
            .fill(theme::tint(p.warn, p.surface, 0.10))
            .stroke(Stroke::new(1.0, p.warn.gamma_multiply(0.5)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(reason).color(p.text));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if w::button(ui, w::Kind::Ghost, None, "Keep all time").clicked() {
                            self.dismissed_long = Some(entry.clone());
                            self.forgotten = None;
                        }
                        if w::button(ui, w::Kind::Subtle, None, &format!("Stop at {} and restart", self.fmt_ts(at))).clicked() {
                            let prj = self.data.running().and_then(|e| e.project.clone());
                            let note = self.data.running().map(|e| e.note.clone()).unwrap_or_default();
                            self.data.stop(at);
                            self.data.start(Kind::Work, prj, note, now_s());
                            self.forgotten = None;
                            self.touch();
                        }
                        if w::button(ui, w::Kind::Primary, None, &format!("Stop at {}", self.fmt_ts(at))).clicked() {
                            self.data.stop(at);
                            self.forgotten = None;
                            self.touch();
                        }
                    });
                });
            });
    }

    // ---------- sidebar ----------

    fn sidebar(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(6.0);
            let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
            ui.painter().circle_stroke(r.center(), 8.0, Stroke::new(2.0, p.text));
            ui.painter().line_segment([r.center(), r.center() + vec2(0.0, -5.0)], Stroke::new(2.0, p.text));
            let running = self.data.running().map(|e| e.kind);
            if running.is_some() {
                ui.painter().circle_filled(r.right_top() + vec2(-1.0, 1.0), 3.5, if running == Some(Kind::Work) { p.rec } else { p.brk });
            }
            ui.label(RichText::new("mrtimer").font(theme::fb(16.0)).color(p.text));
        });
        ui.add_space(22.0);
        for (v, label, key) in View::ALL {
            let sel = self.view == v;
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), egui::Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if sel {
                ui.painter().rect_filled(r, CornerRadius::same(7), p.raised);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(7), p.hover.gamma_multiply(0.6));
            }
            ui.painter().text(
                r.left_center() + vec2(12.0, 0.0),
                egui::Align2::LEFT_CENTER,
                label,
                if sel { theme::fm(13.5) } else { theme::f(13.5) },
                if sel { p.text } else { p.muted },
            );
            if resp.hovered() || sel {
                ui.painter().text(r.right_center() - vec2(12.0, 0.0), egui::Align2::RIGHT_CENTER, key, theme::mono(11.0), p.faint);
            }
            if resp.clicked() {
                self.view = v;
                self.proj_open = None;
            }
            ui.add_space(2.0);
        }

        // Today at a glance.
        ui.add_space(22.0);
        let (a, b) = model::day_range(model::today());
        let st = self.data.stats(a, b, now_s());
        let target = self.data.target_secs(model::today());
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.vertical(|ui| {
                w::section_title(ui, "Today");
                ui.add_space(2.0);
                ui.label(RichText::new(timefmt::hm(st.work)).font(theme::mono(22.0)).color(p.text));
                if target > 0 {
                    let rr = ui.allocate_exact_size(vec2(ui.available_width() - 12.0, 4.0), egui::Sense::hover()).0;
                    w::rounded_bar(ui, rr, st.work as f32 / target as f32, p.text, p.line);
                    ui.add_space(2.0);
                    let left = target - st.work;
                    w::muted(
                        ui,
                        if left > 0 { format!("{} to go", timefmt::human(left)) } else { format!("{} over", timefmt::human(-left)) },
                    );
                }
            });
        });

        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                if w::icon_button(ui, Icon::Compact, "Compact mode (Ctrl+M)").clicked() {
                    let ctx = ui.ctx().clone();
                    self.set_compact(&ctx, true);
                }
                if self.drive_connected() {
                    let (txt, c) = if self.sync_busy {
                        ("Syncing…".to_owned(), p.muted)
                    } else if self.sync_err.is_some() {
                        ("Sync failed".to_owned(), p.bad)
                    } else if self.settings.last_sync > 0 {
                        (format!("Synced {}", ago(now_s() - self.settings.last_sync)), p.faint)
                    } else {
                        ("Not synced yet".to_owned(), p.faint)
                    };
                    let r = ui.add(egui::Label::new(RichText::new(txt).font(theme::f(12.0)).color(c)).sense(egui::Sense::click()));
                    if r.on_hover_text("Sync now").clicked() {
                        let ctx = ui.ctx().clone();
                        self.start_sync(&ctx);
                    }
                }
            });
        });
    }

    // ---------- compact ----------

    fn compact_ui(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let running = self.data.running().cloned();
        let rect = ui.max_rect();
        let drag = ui.interact(rect, ui.scope_id().with("drag"), egui::Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            let ctx = ui.ctx().clone();
            self.set_compact(&ctx, false);
        }
        ui.painter().rect(rect.shrink(0.5), CornerRadius::same(10), p.surface, Stroke::new(1.0, p.line_strong), egui::StrokeKind::Inside);
        let inner = rect.shrink2(vec2(14.0, 0.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)));
        let ui = &mut child;
        ui.spacing_mut().item_spacing.x = 8.0;
        let now = now_s();
        match &running {
            Some(e) => {
                let (c, label) = match e.kind {
                    Kind::Work => match self.data.project(&e.project) {
                        Some(pr) => (theme::project_color(pr.color), pr.name.clone()),
                        None => (p.faint, if e.note.is_empty() { "Working".into() } else { e.note.clone() }),
                    },
                    Kind::Break => (p.brk, "Break".into()),
                };
                if e.kind == Kind::Work {
                    pulse_dot(ui, p.rec);
                }
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(6.0);
                    ui.label(RichText::new(timefmt::hms(e.secs(now))).font(theme::mono(20.0)).color(if e.kind == Kind::Break { p.brk } else { p.text }));
                    ui.horizontal(|ui| {
                        ui.add_space(0.0);
                        let short: String = label.chars().take(22).collect();
                        w::project_label(ui, Some(c), &short, false);
                    });
                });
            }
            None => {
                ui.label(RichText::new("0:00:00").font(theme::mono(20.0)).color(p.faint));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if w::icon_button(ui, Icon::Expand, "Full window (Ctrl+M)").clicked() {
                let ctx = ui.ctx().clone();
                self.set_compact(&ctx, false);
            }
            match running.as_ref().map(|e| e.kind) {
                Some(Kind::Work) => {
                    if w::button(ui, w::Kind::Rec, Some(Icon::Stop), "").on_hover_text("Stop").clicked() {
                        self.stop();
                    }
                    if w::button(ui, w::Kind::Subtle, Some(Icon::Cup), "").on_hover_text("Break").clicked() {
                        self.start_break();
                    }
                }
                Some(Kind::Break) => {
                    if w::button(ui, w::Kind::Primary, Some(Icon::Play), "").on_hover_text("Resume").clicked() {
                        self.start_work();
                    }
                }
                None => {
                    if w::button(ui, w::Kind::Primary, Some(Icon::Play), "Start").clicked() {
                        self.start_work();
                    }
                }
            }
        });
    }

    // ---------- modals ----------

    fn entry_modal(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.edit.take() else { return };
        let p = pal(ctx);
        let mut close = false;
        let mut save = false;
        let mut delete = false;
        let resp = egui::Modal::new(egui::Id::unique("entry-modal")).backdrop_color(Color32::from_black_alpha(140)).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(RichText::new(if ed.id.is_some() { "Edit entry" } else { "New entry" }).font(theme::fb(17.0)));
            ui.add_space(12.0);
            let mut kind = ed.kind;
            if w::segmented(ui, &mut kind, &[(Kind::Work, "Work"), (Kind::Break, "Break")]) {
                ed.kind = kind;
            }
            ui.add_space(12.0);
            egui::Grid::new("entry-grid").num_columns(2).spacing(vec2(14.0, 10.0)).show(ui, |ui| {
                if ed.kind == Kind::Work {
                    w::muted(ui, "Project");
                    let cur = ed.project.clone();
                    if let Some(c) = self.project_picker(ui, "modal", &cur, 300.0) {
                        ed.project = c;
                    }
                    ui.end_row();
                }
                w::muted(ui, "Date");
                ui.horizontal(|ui| {
                    if w::icon_button(ui, Icon::Left, "Previous day").clicked() {
                        ed.date -= Duration::days(1);
                    }
                    ui.label(RichText::new(ed.date.format("%a %-d %b %Y").to_string()).font(theme::fm(13.5)));
                    if w::icon_button(ui, Icon::Right, "Next day").clicked() {
                        ed.date += Duration::days(1);
                    }
                });
                ui.end_row();
                w::muted(ui, "Time");
                ui.horizontal(|ui| {
                    w::field(ui, &mut ed.start, "9:00", 90.0);
                    w::muted(ui, "→");
                    if ed.running {
                        ui.label(RichText::new("running").color(p.rec));
                    } else {
                        w::field(ui, &mut ed.end, "17:30", 90.0);
                    }
                    let s = timefmt::parse_time(&ed.start);
                    let e = timefmt::parse_time(&ed.end);
                    if let (Some(s), Some(e), false) = (s, e, ed.running) {
                        let mut d = (e - s).num_seconds();
                        if d < 0 {
                            d += 86400;
                        }
                        w::muted(ui, timefmt::human(d));
                    }
                });
                ui.end_row();
                w::muted(ui, "Note");
                w::field(ui, &mut ed.note, "Optional", 300.0);
                ui.end_row();
                let billable = self.data.project(&ed.project).map(|p| p.rate > 0.0).unwrap_or(false);
                if ed.kind == Kind::Work && billable {
                    w::muted(ui, "Paid");
                    w::switch(ui, &mut ed.paid);
                    ui.end_row();
                }
            });
            if !ed.err.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(&ed.err).color(p.bad));
            }
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ed.id.is_some() && w::button(ui, w::Kind::Danger, Some(Icon::Trash), "Delete").clicked() {
                    delete = true;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if w::button(ui, w::Kind::Primary, None, "Save").clicked() || ui.input(|i| i.key_pressed(Key::Enter) && i.modifiers.command) {
                        save = true;
                    }
                    if w::button(ui, w::Kind::Ghost, None, "Cancel").clicked() {
                        close = true;
                    }
                    w::muted(ui, "Times accept 930, 9:30, 2pm");
                });
            });
        });
        if resp.should_close() && !egui::Popup::is_any_open(ctx) {
            close = true;
        }
        if delete {
            if let Some(id) = &ed.id {
                let id = id.clone();
                self.delete_entry(&id);
            }
            return;
        }
        if save {
            match self.apply_entry_edit(&ed) {
                Ok(()) => {
                    self.touch();
                    return;
                }
                Err(e) => ed.err = e,
            }
        }
        if !close {
            self.edit = Some(ed);
        }
    }

    fn apply_entry_edit(&mut self, ed: &EntryEdit) -> Result<(), String> {
        let s = timefmt::parse_time(&ed.start).ok_or("Start time not understood")?;
        let start = model::local_ts(ed.date, s.hour(), s.minute());
        let end = if ed.running {
            None
        } else {
            let e = timefmt::parse_time(&ed.end).ok_or("End time not understood")?;
            let mut end = model::local_ts(ed.date, e.hour(), e.minute());
            if end <= start {
                end += 86400;
            }
            Some(end)
        };
        if ed.running && start > now_s() {
            return Err("A running timer cannot start in the future".into());
        }
        let project = if ed.kind == Kind::Work { ed.project.clone() } else { None };
        match &ed.id {
            Some(id) => {
                let e = self.data.entry_mut(id).ok_or("Entry no longer exists")?;
                e.kind = ed.kind;
                e.project = project;
                e.start = start;
                e.end = end;
                e.note = ed.note.trim().to_owned();
                e.paid = ed.paid;
                e.updated = model::now_ms();
            }
            None => self.data.entries.push(model::Entry {
                id: model::new_id(),
                kind: ed.kind,
                project,
                start,
                end,
                note: ed.note.trim().to_owned(),
                paid: ed.paid,
                updated: model::now_ms(),
                deleted: false,
            }),
        }
        self.data.normalize();
        Ok(())
    }

    fn project_modal(&mut self, ctx: &egui::Context) {
        let Some(mut ed) = self.proj_edit.take() else { return };
        let p = pal(ctx);
        let mut close = false;
        let mut save = false;
        let mut delete = false;
        let resp = egui::Modal::new(egui::Id::unique("project-modal")).backdrop_color(Color32::from_black_alpha(140)).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(if ed.id.is_some() { "Edit project" } else { "New project" }).font(theme::fb(17.0)));
            ui.add_space(14.0);
            egui::Grid::new("proj-grid").num_columns(2).spacing(vec2(14.0, 10.0)).show(ui, |ui| {
                w::muted(ui, "Name");
                let r = w::field(ui, &mut ed.name, "Website redesign", 280.0);
                if ed.id.is_none() && ed.name.is_empty() {
                    r.request_focus();
                }
                ui.end_row();
                w::muted(ui, "Client");
                w::field(ui, &mut ed.client, "Optional", 280.0);
                ui.end_row();
                w::muted(ui, "Hourly rate");
                ui.horizontal(|ui| {
                    ui.label(&self.data.prefs.currency);
                    ui.add(egui::DragValue::new(&mut ed.rate).range(0.0..=100000.0).speed(1.0).max_decimals(2));
                    w::muted(ui, if ed.rate > 0.0 { "billable" } else { "not billable" });
                });
                ui.end_row();
                w::muted(ui, "Color");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for c in model::PALETTE {
                        let (r, resp) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::click());
                        ui.painter().rect_filled(r.shrink(2.0), CornerRadius::same(5), theme::project_color(c));
                        if ed.color == c {
                            ui.painter().rect_stroke(r, CornerRadius::same(6), Stroke::new(1.5, p.text), egui::StrokeKind::Inside);
                        }
                        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            ed.color = c;
                        }
                    }
                });
                ui.end_row();
                if ed.id.is_some() {
                    w::muted(ui, "Archived");
                    w::switch(ui, &mut ed.archived);
                    ui.end_row();
                }
            });
            if !ed.err.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(&ed.err).color(p.bad));
            }
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                if ed.id.is_some() {
                    if ed.confirm_delete {
                        if w::button(ui, w::Kind::Danger, Some(Icon::Trash), "Confirm delete").clicked() {
                            delete = true;
                        }
                    } else if w::button(ui, w::Kind::Danger, Some(Icon::Trash), "Delete").clicked() {
                        ed.confirm_delete = true;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if w::button(ui, w::Kind::Primary, None, "Save").clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                        save = true;
                    }
                    if w::button(ui, w::Kind::Ghost, None, "Cancel").clicked() {
                        close = true;
                    }
                });
            });
            if ed.confirm_delete {
                ui.add_space(6.0);
                w::muted(ui, "Entries stay in your timesheet without a project.");
            }
        });
        if resp.should_close() {
            close = true;
        }
        if delete {
            if let Some(pr) = ed.id.as_deref().and_then(|id| self.data.project_mut(id)) {
                pr.deleted = true;
                pr.updated = model::now_ms();
            }
            self.proj_open = None;
            self.touch();
            return;
        }
        if save {
            let name = ed.name.trim().to_owned();
            let clash = self.data.find_project_by_name(&name).map(|p| Some(&p.id) != ed.id.as_ref()).unwrap_or(false);
            if name.is_empty() {
                ed.err = "Give the project a name".into();
            } else if clash {
                ed.err = "A project with this name exists".into();
            } else {
                let id = match &ed.id {
                    Some(id) => id.clone(),
                    None => self.data.add_project(&name),
                };
                if let Some(pr) = self.data.project_mut(&id) {
                    pr.name = name;
                    pr.client = ed.client.trim().to_owned();
                    pr.rate = ed.rate;
                    pr.color = ed.color;
                    pr.archived = ed.archived;
                    pr.updated = model::now_ms();
                }
                self.touch();
                return;
            }
        }
        if !close {
            self.proj_edit = Some(ed);
        }
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        let Some(t) = &self.toast else { return };
        if Instant::now() > t.until {
            self.toast = None;
            return;
        }
        let p = pal(ctx);
        let (text, err) = (t.text.clone(), t.err);
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, vec2(0.0, -20.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(p.invert_bg)
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(16, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if err {
                                w::paint_icon(ui.painter(), egui::Rect::from_center_size(ui.cursor().min + vec2(6.0, 9.0), vec2(12.0, 12.0)), Icon::Dot, p.bad);
                                ui.add_space(16.0);
                            }
                            ui.label(RichText::new(text).color(p.invert_fg));
                        });
                    });
            });
        ctx.request_repaint_after(std::time::Duration::from_millis(500));
    }
}

fn picker_row(ui: &mut Ui, color: Option<Color32>, label: &str, selected: bool) -> egui::Response {
    let p = pal(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), egui::Sense::click());
    if resp.hovered() || selected {
        ui.painter().rect_filled(r, CornerRadius::same(6), if resp.hovered() { p.hover } else { p.raised });
    }
    let x = r.left() + 10.0;
    if let Some(c) = color {
        ui.painter().rect_filled(egui::Rect::from_center_size(egui::pos2(x + 4.0, r.center().y), vec2(8.0, 8.0)), CornerRadius::same(2), c);
    }
    ui.painter().text(
        egui::pos2(x + if color.is_some() { 18.0 } else { 0.0 }, r.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        theme::f(13.0),
        if color.is_some() || selected { p.text } else { p.muted },
    );
    if selected {
        w::paint_icon(ui.painter(), egui::Rect::from_center_size(egui::pos2(r.right() - 14.0, r.center().y), vec2(12.0, 12.0)), Icon::Check, p.muted);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn pulse_dot(ui: &mut Ui, c: Color32) {
    let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), egui::Sense::hover());
    let t = ui.input(|i| i.time);
    let a = 0.55 + 0.45 * ((t * 2.0).sin() as f32).abs();
    ui.painter().circle_filled(r.center(), 4.0, c.gamma_multiply(a));
}

pub fn ago(s: i64) -> String {
    match s {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{}m ago", s / 60),
        s if s < 86400 => format!("{}h ago", s / 3600),
        s => format!("{}d ago", s / 86400),
    }
}

/// Detects system sleep: a thread that wakes every 10 s. If far more wall-clock
/// time passed than it slept, the machine was suspended.
fn spawn_watchdog(alive: Arc<AtomicI64>, tx: Sender<i64>, ctx: egui::Context) {
    std::thread::spawn(move || {
        let mut last = now_s();
        loop {
            std::thread::sleep(std::time::Duration::from_secs(10));
            let now = now_s();
            if now - last > 90 {
                let _ = tx.send(last);
                ctx.request_repaint();
            }
            alive.store(now, Ordering::Relaxed);
            last = now;
        }
    });
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_background(&ctx);
        self.shortcuts(&ctx);
        let p = pal(&ctx);

        if self.compact {
            self.compact_ui(ui);
        } else {
            egui::Panel::left("nav")
                .exact_size(212.0)
                .resizable(false)
                .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(12, 0)).stroke(Stroke::new(1.0, p.line)))
                .show(ui, |ui| self.sidebar(ui));
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin { left: 28, right: 28, top: 20, bottom: 0 }))
                .show(ui, |ui| {
                    self.timer_bar(ui);
                    self.forgotten_banner(ui);
                    ui.add_space(22.0);
                    match self.view {
                        View::Day => self.view_day(ui),
                        View::Week => self.view_week(ui),
                        View::Projects => self.view_projects(ui),
                        View::Calendar => self.view_calendar(ui),
                        View::Reports => self.view_reports(ui),
                        View::Settings => self.view_settings(ui),
                    }
                });
        }

        self.entry_modal(&ctx);
        self.project_modal(&ctx);
        self.toast_ui(&ctx);
        self.persist(false);
        #[cfg(debug_assertions)]
        self.shots_tick(&ctx);

        // Tick once a second while a timer runs; otherwise stay idle.
        if self.data.running().is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(if self.compact { 1000 } else { 250 }));
        } else if self.dirty || self.settings_dirty || self.sync_due.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        } else {
            ctx.request_repaint_after(std::time::Duration::from_secs(30));
        }
    }

    fn clear_color(&self, v: &egui::Visuals) -> [f32; 4] {
        v.panel_fill.to_normalized_gamma_f32()
    }
}

#[cfg(debug_assertions)]
impl App {
    fn shots_tick(&mut self, ctx: &egui::Context) {
        let Some(st) = &mut self.shots else { return };
        ctx.request_repaint();
        if st.pending.load(Ordering::SeqCst) {
            return;
        }
        st.frames += 1;
        if st.frames < 12 {
            return;
        }
        st.frames = 0;
        let step = st.step;
        st.step += 1;
        let names = ["day", "week", "projects", "project", "calendar", "reports", "settings", "light", "compact"];
        if step >= names.len() * 2 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if step % 2 == 0 {
            // configure
            match names[step / 2] {
                "day" => self.view = View::Day,
                "week" => self.view = View::Week,
                "projects" => self.view = View::Projects,
                "project" => self.proj_open = self.data.live_projects().next().map(|p| p.id.clone()),
                "calendar" => {
                    self.proj_open = None;
                    self.view = View::Calendar
                }
                "reports" => {
                    self.view = View::Reports;
                    self.report_range = crate::views::Range::ThisMonth
                }
                "settings" => self.view = View::Settings,
                "light" => {
                    self.view = View::Day;
                    theme::apply(ctx, false)
                }
                "compact" => {
                    theme::apply(ctx, true);
                    self.set_compact(ctx, true)
                }
                _ => {}
            }
        } else {
            let path = st.dir.join(format!("{:02}-{}.ppm", step / 2, names[step / 2]));
            let pending = st.pending.clone();
            pending.store(true, Ordering::SeqCst);
            let c2 = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                let mut out = format!("P6\n{} {}\n255\n", img.resolution()[0], img.resolution()[1]).into_bytes();
                for px in img.pixels() {
                    out.extend_from_slice(&[px.r(), px.g(), px.b()]);
                }
                let _ = std::fs::write(path, out);
                pending.store(false, Ordering::SeqCst);
                c2.request_repaint();
            })));
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if self.settings.stop_on_quit && self.data.running().is_some() {
            self.data.stop(now_s());
            self.dirty = true;
        }
        self.settings.last_seen = now_s();
        self.settings_dirty = true;
        self.persist(true);
        // Last push to Drive, bounded so quitting never hangs.
        if self.drive_connected() && self.settings.auto_sync && self.settings.last_sync < now_s() - 5 {
            let (tx, rx) = channel();
            let auth = self.settings.drive.clone();
            let data = self.data.clone();
            std::thread::spawn(move || {
                let _ = tx.send(sync::sync(auth, data));
            });
            if let Ok(Ok((merged, auth))) = rx.recv_timeout(std::time::Duration::from_secs(5)) {
                self.data.merge(&merged);
                self.settings.drive = auth;
                self.settings.last_sync = now_s();
                let _ = store::save_data(&self.data);
                let _ = store::save_settings(&self.settings);
            }
        }
    }
}
