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
    Apps,
    Settings,
    About,
}

impl View {
    pub const ALL: [(View, &'static str, &'static str); 7] = [
        (View::Day, "Today", "1"),
        (View::Week, "Timesheet", "2"),
        (View::Projects, "Projects", "3"),
        (View::Calendar, "Calendar", "4"),
        (View::Reports, "Reports", "5"),
        (View::Apps, "Apps", "6"),
        (View::Settings, "Settings", "7"),
    ];
}

pub struct EntryEdit {
    pub id: Option<Id>,
    pub kind: Kind,
    pub project: Option<Id>,
    pub date: NaiveDate,
    pub start: String,
    pub end: String,
    /// Duration as typed; editing it moves the end time.
    pub dur: String,
    pub running: bool,
    pub note: String,
    pub paid: bool,
    pub err: String,
    /// What the form showed when opened, and the exact stored times, so a
    /// save that does not touch the times keeps them to the second (and
    /// keeps entries longer than a day intact).
    pub orig: Option<EntryOrig>,
}

#[derive(Clone)]
pub struct EntryOrig {
    pub date: NaiveDate,
    pub start_txt: String,
    pub end_txt: String,
    pub dur_txt: String,
    pub start: i64,
    pub end: Option<i64>,
}

pub struct ProjectEdit {
    pub id: Option<Id>,
    pub name: String,
    pub client: String,
    pub rate: f64,
    pub currency: String,
    /// Client's billing details for invoices.
    pub bill_to: String,
    pub color: [u8; 3],
    pub archived: bool,
    pub screenshots: bool,
    /// Emails, comma separated, given view access to the screenshot folder.
    pub share_with: String,
    /// Explicit "allow on this computer" for settings made elsewhere.
    pub approve: bool,
    pub confirm_delete: bool,
    pub err: String,
}

/// The "Create invoice" form.
pub struct InvoiceEdit {
    pub opts: crate::invoice::Options,
    pub mark_paid: bool,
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
    pub inv_edit: Option<InvoiceEdit>,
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
    /// Floating mini timer window is open.
    pub mini: bool,
    /// Set from the mini window: bring the main window forward.
    want_show: bool,
    alive: Arc<AtomicI64>,
    sleep_rx: Receiver<i64>,
    last_seen_saved: Instant,
    focus_note: bool,
    pub picker_query: String,
    disk_mtime: Option<std::time::SystemTime>,
    last_disk_check: Instant,
    pub holiday_busy: bool,
    tray: Option<crate::tray::Tray>,
    tray_rx: Receiver<crate::tray::TrayCmd>,
    tray_last: Option<crate::tray::TrayState>,
    quitting: bool,
    hidden: bool,
    pub usage: crate::activity::Usage,
    usage_dirty: bool,
    last_usage_save: Instant,
    act_flags: Arc<crate::activity::Flags>,
    act_rx: Receiver<crate::activity::Event>,
    /// Work to resume when the screen unlocks after an automatic break.
    lock_resume: Option<(Option<Id>, String)>,
    pub update: Option<crate::updates::Release>,
    pub update_busy: bool,
    pub update_installed: bool,
    /// Report from a crash in the previous run, offered once.
    crash_report: Option<String>,
    upd_tx: Sender<UpdMsg>,
    upd_rx: Receiver<UpdMsg>,
    /// Opening animation start; None once it has played.
    splash: Option<Instant>,
    /// Work screenshots: results of captures, when the next is due (unix
    /// seconds), and upload state.
    shot_tx: Sender<(u64, bool, Result<Option<std::path::PathBuf>, String>)>,
    shot_rx: Receiver<(u64, bool, Result<Option<std::path::PathBuf>, String>)>,
    shot_busy: bool,
    shot_started: Instant,
    /// Numbers each capture, so a late answer from one given up on is ignored.
    shot_gen: u64,
    /// When the next screenshot is due. A monotonic clock: changing the
    /// system time doesn't skip or delay shots.
    pub shot_next: Option<Instant>,
    /// Shots waiting to upload, re-read every few seconds, not every frame.
    pub shot_pending: Vec<crate::capture::Pending>,
    shot_pending_at: Option<Instant>,
    /// Projects' screenshot settings at the last upload run, to notice
    /// changes that need sharing fixed in Drive.
    shot_sig: String,
    shot_upload_busy: bool,
    shot_upload_last: Instant,
    pub shot_err: Option<String>,
    /// The review window is open.
    pub shot_review: bool,
    /// "Reset everything" window: open, and its "I understand" box.
    pub reset_open: bool,
    reset_ack: bool,
    /// Thumbnails for the review window, by file path.
    shot_tex: std::collections::HashMap<std::path::PathBuf, egui::TextureHandle>,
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
    waited: u32,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        #[cfg(target_os = "linux")]
        if let Some(w) = std::env::var_os("MRTIMER_WAYLAND_DISPLAY") {
            // SAFETY: no other threads of ours run yet; the event loop has
            // already chosen its backend.
            unsafe {
                std::env::set_var("WAYLAND_DISPLAY", w);
                std::env::remove_var("MRTIMER_WAYLAND_DISPLAY");
            }
            X11_FORCED.store(true, Ordering::Relaxed);
        }
        let data = store::load_data();
        let mut settings = store::load_settings();
        // A copy of the built-in client saved from a manual setup: forget it,
        // so the settings show one-click connect and rotated secrets apply.
        let forgot_client = sync::forget_builtin_copy(&mut settings.drive);
        theme::install_fonts(&cc.egui_ctx);
        theme::apply(&cc.egui_ctx, settings.theme == Theme::Dark);
        cc.egui_ctx.set_zoom_factor(settings.ui_scale.clamp(0.75, 2.0));

        let (sync_tx, sync_rx) = channel();
        let (sleep_tx, sleep_rx) = channel();
        let alive = Arc::new(AtomicI64::new(now_s()));
        spawn_watchdog(alive.clone(), sleep_tx, cc.egui_ctx.clone());

        let (tray_tx, tray_rx) = channel();
        crate::instance::serve(tray_tx.clone(), cc.egui_ctx.clone());
        let tray = crate::tray::Tray::new(tray_tx, cc.egui_ctx.clone());
        let (act_tx, act_rx) = channel();
        let act_flags: Arc<crate::activity::Flags> = Default::default();
        crate::activity::spawn(act_flags.clone(), act_tx, cc.egui_ctx.clone());
        let (upd_tx, upd_rx) = channel();
        let (shot_tx, shot_rx) = channel();
        crate::updates::cleanup();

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
            inv_edit: None,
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
            mini: false,
            want_show: false,
            alive,
            sleep_rx,
            last_seen_saved: Instant::now(),
            focus_note: false,
            picker_query: String::new(),
            disk_mtime: store::data_mtime(),
            last_disk_check: Instant::now(),
            holiday_busy: false,
            tray,
            tray_rx,
            tray_last: None,
            quitting: false,
            hidden: false,
            usage: crate::activity::Usage::load(),
            usage_dirty: false,
            last_usage_save: Instant::now(),
            act_flags,
            act_rx,
            lock_resume: None,
            update: None,
            update_busy: false,
            crash_report: crate::crash::take_last(),
            update_installed: false,
            upd_tx,
            upd_rx,
            shot_tx,
            shot_rx,
            shot_busy: false,
            shot_started: Instant::now(),
            shot_gen: 0,
            shot_pending: Vec::new(),
            shot_pending_at: None,
            shot_sig: String::new(),
            shot_next: None,
            shot_upload_busy: false,
            shot_upload_last: Instant::now(),
            shot_err: None,
            shot_review: false,
            reset_open: false,
            reset_ack: false,
            shot_tex: Default::default(),
            splash: (std::env::var_os("MRTIMER_SHOTS").is_none() && std::env::var_os("MRTIMER_NO_SPLASH").is_none()).then(Instant::now),
            #[cfg(debug_assertions)]
            shots: std::env::var("MRTIMER_SHOTS").ok().map(|d| ShotState {
                dir: d.into(),
                step: 0,
                frames: 0,
                pending: Default::default(),
                waited: 0,
            }),
        };
        if forgot_client {
            app.touch_settings();
        }

        app.mini = app.settings.mini_open;
        // Daily local backup, taken on open (and again on close).
        store::auto_backup(&app.data, 14);
        // Timer left running while the app was closed?
        if app.settings.forgotten_enabled
            && let Some(e) = app.data.running() {
                let last_seen = app.settings.last_seen.max(e.start);
                let gap = now_s() - last_seen;
                if app.settings.last_seen > 0 && gap > app.settings.forgotten_after_min as i64 * 60 {
                    app.forgotten = Some(Forgotten {
                        entry: e.id.clone(),
                        at: last_seen,
                        reason: format!(
                            "Mr.Timer was closed from {} until now ({}). The timer kept running.",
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
        if app.settings.check_updates && crate::updates::repo().is_some() && now_s() - app.settings.last_update_check > 86400 {
            app.check_updates(&cc.egui_ctx, false);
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

    /// True during a debug screenshot run. Release builds never take them.
    fn taking_shots(&self) -> bool {
        #[cfg(debug_assertions)]
        {
            self.shots.is_some()
        }
        #[cfg(not(debug_assertions))]
        {
            false
        }
    }

    pub fn start_sync(&mut self, ctx: &egui::Context) {
        // Screenshot runs use copied or demo data: they must never reach the
        // user's Drive, even with a signed-in settings file.
        if self.taking_shots() {
            return;
        }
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
            if !matches!(m, sync::Msg::Holidays(_) | sync::Msg::ShotsUploaded { .. }) {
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
                sync::Msg::ShotsUploaded { sent, token, err } => {
                    self.shot_upload_busy = false;
                    if let Some(e) = &err {
                        eprintln!("mrtimer: screenshot upload stopped after {sent}: {e}");
                    }
                    // Only for the same sign-in: the user may have disconnected
                    // or switched accounts while it ran.
                    let d = &mut self.settings.drive;
                    let (refresh, access, expires) = token;
                    if refresh == d.refresh_token && !d.refresh_token.is_empty() && expires > d.expires_at && !access.is_empty() {
                        (d.access_token, d.expires_at) = (access, expires);
                    }
                    self.shot_pending_at = None;
                    if sent > 0 {
                        self.shot_tex.clear();
                    }
                    match err {
                        Some(e) if e.starts_with(sync::AUTH_EXPIRED) => {
                            self.shot_err = Some("Google sign-in expired. Connect again in Settings to upload screenshots.".into());
                        }
                        Some(e) => self.shot_err = Some(format!("Screenshot upload: {e}")),
                        None => self.shot_err = None,
                    }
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
        // Daily update check also while the app stays open for days in the tray.
        if self.settings.check_updates
            && self.update.is_none()
            && crate::updates::repo().is_some()
            && now_s() - self.settings.last_update_check > 86400
        {
            self.check_updates(ctx, false);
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

    /// Amount in a project's own currency.
    pub fn pmoney(&self, p: &model::Project, v: f64) -> String {
        timefmt::money(v, self.data.currency_of(p))
    }

    /// Totals across projects, one figure per currency ("$960.17 + €120.00").
    pub fn money_by_currency(&self, st: &model::Stats, pick: impl Fn(&model::Amount) -> f64) -> String {
        let parts: Vec<String> = st.money.iter().filter(|(_, m)| pick(m) > 0.0).map(|(c, m)| timefmt::money(pick(m), c)).collect();
        if parts.is_empty() { timefmt::money(0.0, &self.data.prefs.currency) } else { parts.join(" + ") }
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
        // Just after midnight the hour before is yesterday.
        let day = if s > e && from.is_none() { day.pred_opt().unwrap_or(day) } else { day };
        let start = self.fmt_time(s.with_second(0).unwrap());
        let end = self.fmt_time(e.with_second(0).unwrap());
        let dur = timefmt::hm((e - s).num_seconds().rem_euclid(86400));
        self.edit = Some(EntryEdit {
            orig: Some(EntryOrig {
                date: day,
                start_txt: start.clone(),
                end_txt: end.clone(),
                dur_txt: dur.clone(),
                start: i64::MIN,
                end: None,
            }),
            id: None,
            kind: Kind::Work,
            project: self.settings.last_project.clone(),
            date: day,
            start,
            end,
            dur,
            running: false,
            note: String::new(),
            paid: false,
            err: String::new(),
        });
    }

    pub fn open_edit_entry(&mut self, id: &str) {
        let Some(e) = self.data.live_entries().find(|e| e.id == id).cloned() else { return };
        let s = model::to_local(e.start);
        let start = self.fmt_time(s.time());
        let end = e.end.map(|x| self.fmt_time(model::to_local(x).time())).unwrap_or_default();
        let dur = e.end.map(|x| timefmt::hm(x - e.start)).unwrap_or_default();
        self.edit = Some(EntryEdit {
            orig: Some(EntryOrig {
                date: s.date_naive(),
                start_txt: start.clone(),
                end_txt: end.clone(),
                dur_txt: dur.clone(),
                start: e.start,
                end: e.end,
            }),
            id: Some(e.id.clone()),
            kind: e.kind,
            project: e.project.clone(),
            date: s.date_naive(),
            start,
            end,
            dur,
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
                currency: p.currency.clone(),
                bill_to: p.bill_to.clone(),
                color: p.color,
                archived: p.archived,
                screenshots: p.screenshots,
                share_with: p.share_with.clone(),
                approve: false,
                confirm_delete: false,
                err: String::new(),
            },
            None => ProjectEdit {
                id: None,
                name: String::new(),
                client: String::new(),
                rate: 0.0,
                currency: String::new(),
                bill_to: String::new(),
                color: model::PALETTE[self.data.live_projects().count() % model::PALETTE.len()],
                archived: false,
                screenshots: false,
                share_with: String::new(),
                approve: false,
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
            self.set_mini(!self.mini);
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
        if cmd(Key::Q) {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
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
        for (i, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7].into_iter().enumerate() {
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

    /// Open or close the floating mini timer window.
    pub fn set_mini(&mut self, on: bool) {
        self.mini = on;
        if self.settings.mini_open != on {
            self.settings.mini_open = on;
            self.touch_settings();
        }
    }

    /// The floating timer: its own small, undecorated, always-on-top
    /// window, so it stays on screen while the main window is closed to the
    /// tray or buried under other apps. Drawn from `logic`, which keeps
    /// running while the main window is hidden.
    fn mini_window(&mut self, ctx: &egui::Context) {
        if !self.mini {
            return;
        }
        let mut b = egui::ViewportBuilder::default()
            .with_title("Mr.Timer")
            .with_app_id("mrtimer")
            .with_inner_size([380.0, 60.0])
            .with_min_inner_size([300.0, 56.0])
            .with_resizable(false)
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_icon(Arc::new(crate::app_icon()));
        if let Some([x, y]) = self.settings.mini_pos {
            b = b.with_position([x, y]);
        }
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("mrtimer-mini"), b, |ui, _class| {
            let mctx = ui.ctx().clone();
            #[cfg(debug_assertions)]
            if std::env::var_os("MRTIMER_TRACE_MINI").is_some() {
                eprintln!("mini frame hidden={}", self.hidden);
            }
            if mctx.input(|i| i.viewport().close_requested()) {
                self.set_mini(false);
                return;
            }
            // Remember where it was put (not knowable on Wayland).
            if let Some(r) = mctx.input(|i| i.viewport().outer_rect) {
                let pos = [r.min.x, r.min.y];
                let moved = self.settings.mini_pos.is_none_or(|q| (q[0] - pos[0]).abs() + (q[1] - pos[1]).abs() > 2.0);
                if moved && !mctx.input(|i| i.pointer.any_down()) {
                    self.settings.mini_pos = Some(pos);
                    self.touch_settings();
                }
            }
            let typing = mctx.memory(|m| m.focused().is_some());
            if !typing {
                if mctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
                    self.toggle();
                }
                if mctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::B)) {
                    self.start_break();
                }
            }
            if mctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::M)) || mctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.set_mini(false);
                return;
            }
            let p = pal(&mctx);
            egui::CentralPanel::default().frame(egui::Frame::new().fill(p.bg)).show(ui, |ui| self.compact_ui(ui));
        });
        if self.mini && self.data.running().is_some() {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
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
        let (rect, resp) = ui.allocate_exact_size(vec2(width, w::CONTROL_H), egui::Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let hov = resp.hovered();
        ui.painter().rect_filled(rect, CornerRadius::same(theme::R), if hov { p.hover } else { p.raised });
        let c = color.unwrap_or(p.faint);
        ui.painter().circle_filled(egui::pos2(rect.left() + 16.0, rect.center().y), 4.5, c);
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
        ui.painter().galley(egui::pos2(rect.left() + 28.0, rect.center().y - galley.size().y / 2.0), galley, p.text);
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
        let dark = ui.visuals().dark_mode;
        let rec = running.as_ref().map(|e| e.kind) == Some(Kind::Work);
        let shots_on = self.shot_project().is_some();
        let frame = egui::Frame::new()
            .fill(p.surface)
            .stroke(if rec { Stroke::new(1.5, p.rec.gamma_multiply(0.6)) } else if dark { Stroke::new(1.0, p.line) } else { Stroke::NONE })
            .shadow(theme::card_shadow(&p, dark))
            .corner_radius(CornerRadius::same(theme::CARD_R))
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
                        let r = w::field(ui, &mut note, "Add a note…", (ui.available_width() - if shots_on { 366.0 } else { 330.0 }).max(80.0));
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
                            if shots_on {
                                let (r, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::click());
                                let c = if resp.hovered() { p.text } else { p.muted };
                                w::paint_icon(ui.painter(), r.shrink(6.0), Icon::Camera, c);
                                let tip = match self.shot_next {
                                    Some(t) => format!(
                                        "Screenshots on, next around {}. Click to review.",
                                        self.fmt_ts(now + t.saturating_duration_since(Instant::now()).as_secs() as i64)
                                    ),
                                    None => "Screenshots on. Click to review.".to_owned(),
                                };
                                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tip).clicked() {
                                    self.shot_review = true;
                                }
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

    /// Opening: the mark pops in and its dial sweeps round, the name rises,
    /// Witsberry signs the foot; then it fades into the app. ~1.7 s, click
    /// to skip.
    fn splash_ui(&mut self, ctx: &egui::Context) {
        const PLAY: f32 = 1.35;
        const FADE: f32 = 0.35;
        let Some(t0) = self.splash else { return };
        let t = t0.elapsed().as_secs_f32();
        if t > PLAY + FADE {
            self.splash = None;
            return;
        }
        let p = pal(ctx);
        let fade = 1.0 - crate::brand::part(t, PLAY, PLAY + FADE);
        let k = (t / PLAY).min(1.0);
        use crate::brand::{ease, ease_back, part};
        let tile = ease_back(part(k, 0.0, 0.32));
        let arc = ease(part(k, 0.14, 0.7));
        let word = ease(part(k, 0.45, 0.8));
        let foot = ease(part(k, 0.6, 1.0));
        let screen = ctx.content_rect();
        let mut skip = false;
        egui::Area::new(egui::Id::unique("splash"))
            .order(egui::Order::Foreground)
            .fixed_pos(screen.min)
            .interactable(true)
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                skip = resp.clicked();
                let painter = ui.painter();
                painter.rect_filled(r, 0.0, p.bg.gamma_multiply(fade));
                // Coral glow opening behind the mark.
                let c = r.center() - vec2(0.0, 30.0);
                for i in 0..14 {
                    let f = i as f32 / 14.0;
                    painter.circle_filled(c, (60.0 + 220.0 * f) * (0.6 + 0.4 * arc), p.accent.gamma_multiply(0.012 * fade * (1.0 - f)));
                }
                let size = 104.0;
                let m = egui::Rect::from_center_size(c, vec2(size, size));
                if fade < 1.0 {
                    crate::brand::mark(painter, m, arc, tile * (0.98 + 0.02 * fade));
                } else {
                    crate::brand::mark(painter, m, arc, tile);
                }
                let wy = m.bottom() + 40.0 + 12.0 * (1.0 - word);
                let fs = 38.0;
                let w = painter.layout_no_wrap(crate::brand::NAME.into(), theme::fb(fs), p.text).size().x;
                crate::brand::wordmark(painter, egui::pos2(c.x - w / 2.0, wy), fs, p.text, word * fade);
                painter.text(
                    egui::pos2(c.x, wy + 34.0 + 8.0 * (1.0 - word)),
                    egui::Align2::CENTER_CENTER,
                    crate::brand::TAGLINE,
                    theme::fm(14.0),
                    p.muted.gamma_multiply(word * fade),
                );
                // Footer: by witsberry.
                let fy = r.bottom() - 44.0;
                let a = foot * fade;
                let by = painter.layout_no_wrap("by".into(), theme::f(12.5), p.faint.gamma_multiply(a));
                let wsize = 20.0;
                let wg = painter.layout_no_wrap("witsberry".into(), theme::witsberry(wsize * 0.77), p.text.gamma_multiply(a));
                let total = by.size().x + 8.0 + wsize * 1.27 + wg.size().x;
                let mut x = c.x - total / 2.0;
                painter.galley(egui::pos2(x, fy - by.size().y / 2.0), by.clone(), p.faint);
                x += by.size().x + 8.0;
                if a > 0.02 {
                    let mr = egui::Rect::from_min_size(egui::pos2(x, fy - wsize / 2.0), vec2(wsize, wsize));
                    let ink = p.text.gamma_multiply(a);
                    let mut faded = painter.clone();
                    faded.set_opacity(a);
                    crate::brand::witsberry_mark(&faded, mr, ink, p.bg);
                }
                x += wsize * 1.27;
                painter.galley(egui::pos2(x, fy - wg.size().y / 2.0 + 1.0), wg, p.text);
            });
        if skip {
            self.splash = Some(Instant::now() - std::time::Duration::from_secs_f32(PLAY));
        }
        ctx.request_repaint();
    }

    fn sidebar(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            let (r, resp) = ui.allocate_exact_size(vec2(132.0, 28.0), egui::Sense::click());
            let m = egui::Rect::from_min_size(r.min, vec2(28.0, 28.0));
            crate::brand::mark(ui.painter(), m, 1.0, 1.0);
            crate::brand::wordmark(ui.painter(), egui::pos2(m.right() + 9.0, m.center().y), 16.5, p.text, 1.0);
            if let Some(k) = self.data.running().map(|e| e.kind) {
                let c = if k == Kind::Work { p.rec } else { p.brk };
                let pulse = 0.55 + 0.45 * ((ui.input(|i| i.time) * 2.2).sin() as f32 * 0.5 + 0.5);
                ui.painter().circle_filled(m.right_top() + vec2(-1.0, 1.0), 5.0, p.panel);
                ui.painter().circle_filled(m.right_top() + vec2(-1.0, 1.0), 3.5, c.gamma_multiply(pulse));
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("About Mr.Timer").clicked() {
                self.view = View::About;
            }
        });
        ui.add_space(22.0);
        // The primary action, as Centme's "+ New".
        if w::button_sized(ui, w::Kind::Primary, Some(Icon::Plus), "New entry", Some(vec2(ui.available_width(), 44.0)))
            .on_hover_text("Ctrl+N")
            .clicked()
        {
            let day = if self.view == View::Day { self.day } else { model::today() };
            self.open_new_entry(day, None, None);
        }
        ui.add_space(18.0);
        for (v, label, key) in View::ALL {
            let sel = self.view == v;
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), egui::Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if sel {
                ui.painter().rect_filled(r, CornerRadius::same(12), p.accent_soft);
            } else if resp.hovered() {
                ui.painter().rect_filled(r, CornerRadius::same(12), p.raised);
            }
            let icon = match v {
                View::Day => Icon::Clock,
                View::Week => Icon::Grid,
                View::Projects => Icon::Folder,
                View::Calendar => Icon::Calendar,
                View::Reports => Icon::Chart,
                View::Apps => Icon::Apps,
                _ => Icon::Gear,
            };
            let fg = if sel { p.accent } else { p.muted };
            w::paint_icon(ui.painter(), egui::Rect::from_center_size(r.left_center() + vec2(22.0, 0.0), vec2(17.0, 17.0)), icon, fg);
            ui.painter().text(
                r.left_center() + vec2(42.0, 0.0),
                egui::Align2::LEFT_CENTER,
                label,
                if sel { theme::fb(13.5) } else { theme::fm(13.5) },
                if sel { p.accent } else { p.muted },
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
                    w::rounded_bar(ui, rr, st.work as f32 / target as f32, if st.work >= target { p.good } else { p.accent }, p.line);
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
            if let Some(report) = self.crash_report.clone() {
                let mut done = false;
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    if ui.add(egui::Label::new(RichText::new("Dismiss").font(theme::f(12.0)).color(p.faint)).sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        done = true;
                    }
                    ui.add_space(10.0);
                    if let Some(url) = crate::crash::issue_url(&report)
                        && ui
                            .add(egui::Label::new(RichText::new("Report on GitHub").font(theme::fm(12.5)).color(p.accent)).sense(egui::Sense::click()))
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text("Opens a pre-filled issue in your browser. You see everything before sending it.")
                            .clicked()
                    {
                        let _ = open::that_detached(url);
                        done = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Mr.Timer crashed last time.").font(theme::f(12.0)).color(p.warn));
                });
                ui.add_space(6.0);
                if done {
                    self.crash_report = None;
                }
            }
            if let Some(rel) = &self.update {
                let txt = if self.update_installed { "Restart to update".to_owned() } else { format!("Update {} available", rel.version) };
                let r = ui.add(egui::Label::new(RichText::new(txt).font(theme::fm(12.5)).color(p.good)).sense(egui::Sense::click()));
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.view = View::Settings;
                }
                ui.add_space(6.0);
            }
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                let about = ui.add(egui::Label::new(RichText::new("About").font(theme::f(12.0)).color(if self.view == View::About { p.text } else { p.faint })).sense(egui::Sense::click()));
                if about.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.view = View::About;
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                if w::icon_button(ui, Icon::Compact, if self.mini { "Close floating timer (Ctrl+M)" } else { "Floating timer (Ctrl+M)" }).clicked() {
                    self.set_mini(!self.mini);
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

    // ---------- floating timer ----------

    fn compact_ui(&mut self, ui: &mut Ui) {
        let p = pal(ui.ctx());
        let running = self.data.running().cloned();
        let rect = ui.max_rect();
        let drag = ui.interact(rect, ui.scope_id().with("drag"), egui::Sense::click_and_drag());
        if drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            self.want_show = true;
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
            if w::icon_button(ui, Icon::Cross, "Close floating timer (Esc)").clicked() {
                self.set_mini(false);
            }
            if w::icon_button(ui, Icon::Expand, "Open Mr.Timer").clicked() {
                self.want_show = true;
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
        let resp = egui::Modal::new(egui::Id::unique("entry-modal")).backdrop_color(Color32::from_black_alpha(140)).frame(w::modal_frame(ctx)).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.label(RichText::new(if ed.id.is_some() { "Edit entry" } else { "New entry" }).font(theme::fx(20.0)));
            ui.add_space(12.0);
            let mut kind = ed.kind;
            if w::segmented(ui, &mut kind, &[(Kind::Work, "Work"), (Kind::Break, "Break")]) {
                ed.kind = kind;
            }
            ui.add_space(12.0);
            egui::Grid::new("entry-grid").num_columns(2).spacing(vec2(18.0, 12.0)).show(ui, |ui| {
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
                    w::date_picker(ui, "entry-date", &mut ed.date, self.data.prefs.week_starts_monday, if ed.running { Some(model::today()) } else { None });
                    if w::icon_button(ui, Icon::Right, "Next day").clicked() {
                        ed.date += Duration::days(1);
                    }
                });
                ui.end_row();
                w::muted(ui, "Time");
                ui.horizontal(|ui| {
                    let rs = w::field(ui, &mut ed.start, "9:00", 80.0);
                    w::muted(ui, "→");
                    let mut times_changed = rs.changed();
                    if ed.running {
                        ui.label(RichText::new("running").color(p.rec));
                    } else {
                        times_changed |= w::field(ui, &mut ed.end, "17:30", 80.0).changed();
                    }
                    let s = timefmt::parse_time(&ed.start);
                    if !ed.running {
                        // Duration: typing it moves the end; typing times updates it.
                        let e = timefmt::parse_time(&ed.end);
                        if let (Some(s), Some(e)) = (s, e)
                            && times_changed {
                                let mut d = (e - s).num_seconds();
                                if d < 0 {
                                    d += 86400;
                                }
                                ed.dur = timefmt::hm(d);
                            }
                        ui.add_space(6.0);
                        let rd = w::field(ui, &mut ed.dur, "1:30", 70.0).on_hover_text("Duration: 1:30, 1h30, 90m or 1.5");
                        if rd.changed()
                            && let (Some(s), Some(d)) = (s, timefmt::parse_duration(&ed.dur)) {
                                let end = s + Duration::seconds(d);
                                ed.end = self.fmt_time(end);
                            }
                    }
                });
                ui.end_row();
                w::muted(ui, "Note");
                w::field(ui, &mut ed.note, "Optional", 300.0);
                ui.end_row();
                if ed.kind == Kind::Work {
                    w::muted(ui, "Paid");
                    ui.horizontal(|ui| {
                        w::switch(ui, &mut ed.paid);
                        w::muted(ui, if ed.paid { "This time has been paid" } else { "Not paid yet" });
                    });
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
                    w::muted(ui, "Times: 930, 9:30, 2pm · Duration: 1h30, 90m");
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
        let o = ed.orig.as_ref();
        let start_same = o.is_some_and(|o| o.date == ed.date && o.start_txt == ed.start && o.start != i64::MIN);
        let end_typed = o.is_none_or(|o| o.end_txt != ed.end);
        let dur_typed = o.is_some_and(|o| o.dur_txt != ed.dur) && !ed.dur.trim().is_empty();
        let start = match o {
            Some(o) if start_same => o.start,
            _ => {
                let s = timefmt::parse_time(&ed.start).ok_or("Start time not understood")?;
                model::local_ts(ed.date, s.hour(), s.minute())
            }
        };
        let end = if ed.running {
            // The floating timer may have stopped it while this form was open.
            ed.id.as_ref().and_then(|id| self.data.live_entries().find(|e| &e.id == id)).and_then(|e| e.end)
        } else if dur_typed && (!end_typed || timefmt::parse_duration(&ed.dur).is_some_and(|d| d >= 86400)) {
            // Duration typed: it decides the end, even past midnight or a day.
            let d = timefmt::parse_duration(&ed.dur).ok_or("Duration not understood")?;
            Some(start + d)
        } else if let Some(o) = o.filter(|o| start_same && !end_typed && o.end.is_some()) {
            o.end
        } else {
            let e = timefmt::parse_time(&ed.end).ok_or("End time not understood")?;
            let mut end = model::local_ts(ed.date, e.hour(), e.minute());
            if end < start {
                // Crossed midnight. Rebuild on the next day so DST nights stay right.
                end = model::local_ts(ed.date + Duration::days(1), e.hour(), e.minute());
            }
            Some(end)
        };
        if let Some(end) = end
            && end <= start {
                return Err("End must be after start".into());
            }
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
        let mut multiline_focus = false;
        let resp = egui::Modal::new(egui::Id::unique("project-modal")).backdrop_color(Color32::from_black_alpha(140)).frame(w::modal_frame(ctx)).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.label(RichText::new(if ed.id.is_some() { "Edit project" } else { "New project" }).font(theme::fx(20.0)));
            ui.add_space(14.0);
            egui::Grid::new("proj-grid").num_columns(2).spacing(vec2(18.0, 12.0)).show(ui, |ui| {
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
                    ui.add(egui::DragValue::new(&mut ed.rate).range(0.0..=1_000_000.0).speed(1.0).max_decimals(2));
                    w::muted(ui, "per hour");
                    w::muted(ui, if ed.rate > 0.0 { "· billable" } else { "· not billable" });
                });
                ui.end_row();
                w::muted(ui, "Currency");
                ui.horizontal(|ui| {
                    let default = self.data.prefs.currency.clone();
                    w::field(ui, &mut ed.currency, &default, 64.0).on_hover_text("A symbol or code, like € or LKR. Empty uses the default from Settings.");
                    let mut pick = None;
                    let resp = w::button(ui, w::Kind::Ghost, None, "Common ▾");
                    egui::Popup::menu(&resp).id(ui.make_persistent_id("currency-menu")).show(|ui| {
                        ui.set_min_width(220.0);
                        for (sym, name) in CURRENCIES {
                            if ui.add(egui::Button::new(format!("{sym}   {name}")).frame(false)).clicked() {
                                pick = Some(sym.to_string());
                                ui.close();
                            }
                        }
                    });
                    if let Some(c) = pick {
                        ed.currency = if c == default { String::new() } else { c };
                    }
                    if ed.currency.trim().is_empty() {
                        w::muted(ui, format!("default ({default})"));
                    }
                });
                ui.end_row();
                w::muted(ui, "Billing details");
                let bt = ui
                    .add(
                        egui::TextEdit::multiline(&mut ed.bill_to)
                            .hint_text("Client address, email, tax ID (for invoices)")
                            .desired_rows(3)
                            .desired_width(280.0)
                            .margin(w::FIELD_MARGIN),
                    );
                multiline_focus = bt.has_focus();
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
                w::muted(ui, "Screenshots");
                ui.horizontal(|ui| {
                    w::switch(ui, &mut ed.screenshots);
                    w::muted(ui, format!("every {} min while the timer runs", self.settings.shot_every_min));
                });
                ui.end_row();
                if ed.screenshots {
                    w::muted(ui, "Share with");
                    w::field(ui, &mut ed.share_with, "client@company.com", 280.0)
                        .on_hover_text("Emails, separated by commas. They get view access to this project's screenshot folder in your Google Drive.");
                    ui.end_row();
                }
                if ed.id.is_some() {
                    w::muted(ui, "Archived");
                    w::switch(ui, &mut ed.archived);
                    ui.end_row();
                }
            });
            let stored = ed.id.as_ref().and_then(|id| self.data.project(&Some(id.clone())));
            let unchanged = stored.is_some_and(|pr| pr.screenshots == ed.screenshots && sync::share_list(&pr.share_with) == sync::share_list(&ed.share_with));
            let pending_ok = stored.is_some_and(|pr| pr.screenshots && !self.shots_allowed(pr));
            if ed.screenshots && pending_ok && unchanged {
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new("These screenshot settings came from another device or a backup. Nothing is captured or shared from this computer until you allow it.")
                            .color(p.warn)
                            .size(12.5),
                    )
                    .wrap(),
                );
                ui.horizontal(|ui| {
                    w::switch(ui, &mut ed.approve);
                    let who = if ed.share_with.trim().is_empty() { "no one".to_owned() } else { ed.share_with.trim().to_owned() };
                    ui.add(egui::Label::new(format!("Allow on this computer, shared with {who}")).wrap());
                });
            }
            if ed.screenshots {
                ui.add_space(4.0);
                let note = if self.drive_connected() {
                    "Saved to Mr.Timer/Screenshots in your Google Drive. You can review and delete each one for 2 minutes before it uploads."
                } else {
                    "Connect Google Drive in Settings to upload them. Until then they wait on this computer."
                };
                ui.add(egui::Label::new(RichText::new(note).color(p.muted).size(12.5)).wrap());
            }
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
                    // Enter saves, except inside the multi-line billing field.
                    if w::button(ui, w::Kind::Primary, None, "Save").clicked() || (!multiline_focus && ui.input(|i| i.key_pressed(Key::Enter))) {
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
            if let Some(id) = &ed.id {
                self.settings.shot_ok.remove(id);
                self.touch_settings();
            }
            self.proj_open = None;
            self.touch();
            return;
        }
        if save {
            let name = ed.name.trim().to_owned();
            let clash = self.data.find_project_by_name(&name).map(|p| Some(&p.id) != ed.id.as_ref()).unwrap_or(false);
            let bad_email = ed
                .share_with
                .split([',', ';', ' '])
                .map(str::trim)
                .find(|e| !e.is_empty() && !valid_email(e))
                .map(str::to_owned);
            if name.is_empty() {
                ed.err = "Give the project a name".into();
            } else if let Some(e) = bad_email.filter(|_| ed.screenshots) {
                ed.err = format!("\"{e}\" is not an email address");
            } else if clash {
                ed.err = "A project with this name exists".into();
            } else {
                let id = match &ed.id {
                    Some(id) => id.clone(),
                    None => self.data.add_project(&name),
                };
                let was_allowed = self.data.project(&Some(id.clone())).is_some_and(|p| self.shots_allowed(p));
                let unchanged_before = ed.id.is_some()
                    && self.data.project(&Some(id.clone())).is_some_and(|pr| pr.screenshots == ed.screenshots && sync::share_list(&pr.share_with) == sync::share_list(&ed.share_with));
                if let Some(pr) = self.data.project_mut(&id) {
                    pr.name = name;
                    pr.client = ed.client.trim().to_owned();
                    pr.rate = ed.rate;
                    pr.currency = ed.currency.trim().to_owned();
                    pr.bill_to = ed.bill_to.trim().to_owned();
                    pr.color = ed.color;
                    pr.archived = ed.archived;
                    pr.screenshots = ed.screenshots;
                    pr.share_with = ed.share_with.split([',', ';', ' ']).map(str::trim).filter(|e| !e.is_empty()).collect::<Vec<_>>().join(", ");
                    pr.updated = model::now_ms();
                }
                // Consent on this device: the user turned screenshots on or
                // changed the list here, or allowed settings made elsewhere.
                // Saving other fields alone approves nothing.
                let share = self.data.project(&Some(id.clone())).map(|p| p.share_with.clone()).unwrap_or_default();
                if !ed.screenshots {
                    self.settings.shot_ok.remove(&id);
                } else if !unchanged_before || ed.approve || was_allowed {
                    self.settings.shot_ok.insert(id.clone(), share);
                    if !was_allowed {
                        self.test_screenshot(ctx);
                    }
                }
                self.touch_settings();
                self.touch();
                return;
            }
        }
        if !close {
            self.proj_edit = Some(ed);
        }
    }

    // ---------- reset ----------

    /// Background work whose result would write old data or a Google
    /// sign-in back after a reset.
    fn reset_blocked(&self) -> Option<&'static str> {
        if self.sync_busy {
            Some("Google Drive sync is running. Try again in a moment.")
        } else if self.shot_upload_busy || self.shot_busy {
            Some("A screenshot is being taken or uploaded. Try again in a moment.")
        } else if self.holiday_busy {
            Some("Public holidays are loading. Try again in a moment.")
        } else {
            None
        }
    }

    fn reset_everything(&mut self, ctx: &egui::Context) {
        if let Some(why) = self.reset_blocked() {
            self.notify_err(why);
            return;
        }
        // Back up exactly what is on disk now, edits from the CLI included.
        self.persist(true);
        self.merge_external();
        let path = match store::reset(&self.data) {
            Ok(p) => p,
            Err(e) => {
                self.notify_err(e);
                return;
            }
        };
        self.data = store::load_data();
        self.settings = store::load_settings();
        self.usage = crate::activity::Usage::default();
        self.usage_dirty = false;
        self.disk_mtime = store::data_mtime();
        self.dirty = false;
        self.settings_dirty = false;
        self.edit = None;
        self.proj_edit = None;
        self.inv_edit = None;
        self.proj_open = None;
        self.forgotten = None;
        self.lock_resume = None;
        self.next_note.clear();
        self.sync_err = None;
        self.sync_due = None;
        self.shot_err = None;
        self.shot_next = None;
        self.shot_pending.clear();
        self.shot_pending_at = None;
        self.shot_sig.clear();
        self.shot_tex.clear();
        self.shot_review = false;
        self.view = View::Day;
        self.day = model::today();
        theme::apply(ctx, self.settings.theme == Theme::Dark);
        ctx.set_zoom_factor(self.settings.ui_scale.clamp(0.75, 2.0));
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.notify(format!("Everything was reset. Backup saved as {name}"));
    }

    fn reset_modal(&mut self, ctx: &egui::Context) {
        if !self.reset_open {
            return;
        }
        let p = pal(ctx);
        let blocked = self.reset_blocked();
        let mut close = false;
        let mut go = false;
        let resp = egui::Modal::new(egui::Id::unique("reset-modal")).backdrop_color(Color32::from_black_alpha(140)).frame(w::modal_frame(ctx)).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new("Reset everything?").font(theme::fx(20.0)));
            ui.add_space(12.0);
            let para = |ui: &mut Ui, t: &str, c: Color32| {
                ui.add(egui::Label::new(RichText::new(t).color(c)).wrap());
                ui.add_space(8.0);
            };
            para(ui, "Erased on this computer: every project, time entry, leave day and holiday, your invoice details and preferences, app usage, and screenshots not yet uploaded. Settings go back to their defaults and this computer signs out of Google Drive.", p.text);
            para(
                ui,
                &format!("A full backup is saved first, in {}. Restore it any time from Settings, Backups.", store::reset_backup_dir().display()),
                p.muted,
            );
            para(ui, "Google Drive is not touched: your synced copy, backups and screenshots stay there. Connect Drive again and that data comes back, so to start clean everywhere, delete the Mr.Timer folder in Drive first.", p.muted);
            ui.horizontal(|ui| {
                w::switch(ui, &mut self.reset_ack);
                ui.label("I understand");
            });
            if let Some(why) = blocked {
                ui.add_space(6.0);
                ui.label(RichText::new(why).color(p.warn));
            }
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ready = self.reset_ack && blocked.is_none();
                if ui.add_enabled_ui(ready, |ui| w::button(ui, w::Kind::Danger, Some(Icon::Trash), "Back up and reset")).inner.clicked() {
                    go = true;
                }
                if w::button(ui, w::Kind::Ghost, None, "Cancel").clicked() {
                    close = true;
                }
            });
        });
        if go {
            self.reset_everything(ctx);
            close = true;
        }
        if close || resp.should_close() {
            self.reset_open = false;
            self.reset_ack = false;
        }
        if blocked.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    // ---------- work screenshots ----------

    /// Screenshots on for this project, and approved on this device with
    /// exactly its current share list.
    pub fn shots_allowed(&self, p: &model::Project) -> bool {
        p.screenshots && !p.deleted && self.settings.shot_ok.get(&p.id) == Some(&p.share_with)
    }

    /// The running work entry's project, when it takes screenshots.
    fn shot_project(&self) -> Option<&model::Project> {
        let e = self.data.running().filter(|e| e.kind == Kind::Work)?;
        self.data.project(&e.project).filter(|p| self.shots_allowed(p))
    }

    /// Takes a screenshot when one is due and uploads reviewed ones.
    fn work_shots(&mut self, ctx: &egui::Context) {
        while let Ok((generation, test, r)) = self.shot_rx.try_recv() {
            if generation != self.shot_gen {
                continue;
            }
            self.shot_busy = false;
            self.shot_pending_at = None;
            match r {
                Ok(_) => {
                    self.shot_err = None;
                    if test {
                        self.notify("Screenshots work on this computer");
                    }
                }
                Err(e) => {
                    if self.shot_err.as_ref() != Some(&e) {
                        self.notify_err(format!("Screenshot: {e}"));
                    }
                    self.shot_err = Some(e);
                }
            }
        }
        // A capture that never answers is given up after 2 minutes.
        if self.shot_busy && self.shot_started.elapsed().as_secs() > 120 {
            self.shot_busy = false;
            self.shot_gen += 1;
        }
        // An approval holds only for the exact settings approved: a share
        // list changed elsewhere, or a project deleted or turned off, drops
        // it, so changing it back later doesn't quietly re-approve it.
        let stale: Vec<String> = self
            .settings
            .shot_ok
            .iter()
            .filter(|(id, share)| !self.data.projects.iter().any(|p| &&p.id == id && p.screenshots && !p.deleted && &&p.share_with == share))
            .map(|(id, _)| id.clone())
            .collect();
        if !stale.is_empty() {
            for id in stale {
                self.settings.shot_ok.remove(&id);
            }
            self.touch_settings();
        }
        if self.shot_pending_at.is_none_or(|t| t.elapsed().as_secs() >= 3) {
            self.shot_pending = crate::capture::pending();
            self.shot_pending_at = Some(Instant::now());
        }
        // Debug screenshot runs show demo data: never capture the real screen.
        if self.taking_shots() {
            return;
        }
        match self.shot_project().map(|p| p.id.clone()) {
            Some(pid) => {
                let every = self.settings.shot_every_min.clamp(1, 240) as u64 * 60;
                let due = *self.shot_next.get_or_insert_with(|| Instant::now() + std::time::Duration::from_secs(jitter(every as i64) as u64));
                if Instant::now() >= due {
                    self.shot_next = Some(Instant::now() + std::time::Duration::from_secs(jitter(every as i64) as u64));
                    self.start_capture(ctx, Some(pid));
                } else {
                    ctx.request_repaint_after(due - Instant::now());
                }
            }
            None => self.shot_next = None,
        }
        // Upload when shots are ready, when a project's screenshot settings
        // changed (sharing to fix), and every few hours to recheck sharing.
        if self.drive_connected() && !self.shot_upload_busy && self.shot_upload_last.elapsed().as_secs() >= 60 {
            let projects: Vec<sync::ShotProject> = self
                .data
                .projects
                .iter()
                .filter(|p| p.screenshots || !p.share_with.is_empty())
                .map(|p| {
                    let on = p.screenshots && !p.deleted;
                    sync::ShotProject {
                        id: p.id.clone(),
                        name: p.name.clone(),
                        on,
                        share: if on { sync::share_list(&p.share_with) } else { Vec::new() },
                        approved: self.shots_allowed(p),
                    }
                })
                .collect();
            let sig = projects.iter().map(|p| format!("{}|{}|{}|{}|{}", p.id, p.name, p.on, p.approved, p.share.join(","))).collect::<Vec<_>>().join(";");
            let now = now_s();
            let ready = self.shot_pending.iter().any(|p| sync::shot_ready(p.modified, now));
            let changed = sig != self.shot_sig;
            let recheck = !projects.is_empty() && self.shot_upload_last.elapsed().as_secs() >= 6 * 3600;
            if ready || changed || recheck {
                self.shot_upload_last = Instant::now();
                self.shot_upload_busy = true;
                self.shot_sig = sig;
                sync::spawn_upload_shots(self.settings.drive.clone(), projects, self.sync_tx.clone(), ctx.clone());
            }
        }
        // Come back to upload even when nothing else repaints the window.
        if self.drive_connected() && !self.shot_upload_busy {
            ctx.request_repaint_after(std::time::Duration::from_secs(61));
        }
    }

    /// Captures on a worker thread: saved for `project`, or, with `None`,
    /// thrown away (a test).
    fn start_capture(&mut self, ctx: &egui::Context, project: Option<String>) {
        if self.shot_busy {
            return;
        }
        self.shot_busy = true;
        self.shot_started = Instant::now();
        self.shot_gen += 1;
        let (generation, tx, ctx) = (self.shot_gen, self.shot_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let test = project.is_none();
            let r = match project {
                // Nothing to show while the screen is locked.
                Some(_) if crate::platform::screen_locked() == Some(true) => Ok(None),
                Some(pid) => crate::capture::grab().and_then(|f| crate::capture::save(&f, &pid, chrono::Local::now())).map(Some),
                None => crate::capture::grab().map(|_| None),
            };
            let _ = tx.send((generation, test, r));
            ctx.request_repaint();
        });
    }

    /// Takes a screenshot and throws it away, to check it works. On GNOME
    /// this is when the desktop may ask for permission.
    pub fn test_screenshot(&mut self, ctx: &egui::Context) {
        self.start_capture(ctx, None);
    }

    /// Saves the desktop permission (off the UI thread: D-Bus can hang),
    /// then tests.
    pub fn allow_screenshots(&mut self, ctx: &egui::Context) {
        if self.shot_busy {
            return;
        }
        self.shot_busy = true;
        self.shot_started = Instant::now();
        self.shot_gen += 1;
        let (generation, tx, ctx) = (self.shot_gen, self.shot_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = crate::capture::allow().and_then(|()| crate::capture::grab()).map(|_| None);
            let _ = tx.send((generation, true, r));
            ctx.request_repaint();
        });
    }

    fn shot_review_modal(&mut self, ctx: &egui::Context) {
        if !self.shot_review {
            return;
        }
        let p = pal(ctx);
        // Newest first; the list is re-read every few seconds, not per frame.
        const SHOWN: usize = 60;
        let list: Vec<crate::capture::Pending> = self.shot_pending.iter().rev().take(SHOWN).cloned().collect();
        let more = self.shot_pending.len().saturating_sub(SHOWN);
        let now = now_s();
        // Thumbnails decode a few per frame so opening never stalls.
        let mut decode_budget = 3;
        let mut delete = None;
        let mut close = false;
        let resp = egui::Modal::new(egui::Id::unique("shot-review")).backdrop_color(Color32::from_black_alpha(140)).frame(w::modal_frame(ctx)).show(ctx, |ui| {
            ui.set_width(600.0);
            ui.label(RichText::new("Screenshots waiting to upload").font(theme::fx(20.0)));
            ui.add_space(6.0);
            let to = if self.drive_connected() { "Mr.Timer/Screenshots in your Google Drive" } else { "Google Drive once you connect it in Settings" };
            ui.add(egui::Label::new(RichText::new(format!("Each one waits 2 minutes so you can delete anything private, then goes to {to}.")).color(p.muted)).wrap());
            ui.add_space(12.0);
            if list.is_empty() {
                w::empty_state(ui, Icon::Camera, "Nothing waiting", "New screenshots show up here first.");
            }
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 300.0).max(200.0)).show(ui, |ui| {
                for shot in &list {
                    ui.horizontal(|ui| {
                        if !self.shot_tex.contains_key(&shot.path) && decode_budget > 0 {
                            decode_budget -= 1;
                            let f = crate::capture::thumbnail(&shot.path).unwrap_or(crate::capture::Frame { w: 16, h: 9, rgba: vec![0; 16 * 9 * 4] });
                            let tex = ctx.load_texture(shot.path.to_string_lossy(), egui::ColorImage::from_rgba_unmultiplied([f.w as usize, f.h as usize], &f.rgba), egui::TextureOptions::LINEAR);
                            self.shot_tex.insert(shot.path.clone(), tex);
                        }
                        match self.shot_tex.get(&shot.path) {
                            Some(tex) => {
                                let size = tex.resolution_vec2();
                                let h = 180.0 * size.y / size.x.max(1.0);
                                ui.add(egui::Image::new((tex.id(), vec2(180.0, h))).corner_radius(CornerRadius::same(8)));
                            }
                            None => {
                                let (r, _) = ui.allocate_exact_size(vec2(180.0, 101.0), egui::Sense::hover());
                                ui.painter().rect_filled(r, CornerRadius::same(8), p.raised);
                            }
                        }
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            let name = self.data.project(&Some(shot.project.clone())).map_or("Deleted project", |p| p.name.as_str());
                            ui.label(RichText::new(name).font(theme::fm(14.0)));
                            w::muted(ui, format!("{} · {}", shot.day, shot.name.trim_end_matches(".webp").replace('-', ":")));
                            let left = if sync::shot_ready(shot.modified, now) { 0 } else { crate::capture::REVIEW_SECS - (now - shot.modified) };
                            w::muted(ui, if left > 0 { format!("Uploads in {left} s") } else if self.drive_connected() { "Uploading soon".into() } else { "Not uploaded: connect Google Drive in Settings".into() });
                            ui.add_space(4.0);
                            if w::button(ui, w::Kind::Danger, Some(Icon::Trash), "Delete").clicked() {
                                delete = Some(shot.path.clone());
                            }
                        });
                    });
                    ui.add_space(10.0);
                }
                if more > 0 {
                    w::muted(ui, format!("and {more} older"));
                }
            });
            ui.add_space(8.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if w::button(ui, w::Kind::Primary, None, "Done").clicked() {
                    close = true;
                }
            });
        });
        if let Some(path) = delete {
            crate::capture::remove(&path);
            self.shot_tex.remove(&path);
            self.shot_pending.retain(|x| x.path != path);
        }
        if close || resp.should_close() {
            self.shot_review = false;
            self.shot_tex.clear();
        }
        // Count down the "uploads in" times.
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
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
    /// Runs before every frame and also while the window is hidden in the
    /// tray, so timers, sync, tray menu and lock automation keep working.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_background(ctx);
        self.poll_tray(ctx);
        self.poll_activity();
        self.poll_updates();
        self.update_tray();
        if std::mem::take(&mut self.want_show) {
            self.show_window(ctx);
        }
        self.persist(false);
        self.work_shots(ctx);
        #[cfg(debug_assertions)]
        self.shots_tick(ctx);
        if self.usage_dirty && self.last_usage_save.elapsed().as_secs() > 60 {
            self.usage.save();
            self.usage_dirty = false;
            self.last_usage_save = Instant::now();
        }
        let hidden = self.hidden || ctx.input(|i| i.viewport().visible() == Some(false));
        if hidden {
            // Keep the tray clock and background work ticking.
            let secs = if self.data.running().is_some() { 15 } else { 60 };
            ctx.request_repaint_after(std::time::Duration::from_secs(secs));
        }
        // Closing the window: hide to tray unless quitting for real.
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.tray.is_some() && self.settings.close_to_tray {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if wayland() {
                // Wayland has no way to hide a window; minimise it instead.
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            } else {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.hidden = true;
            }
        }
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        let p = pal(&ctx);

        {
            egui::Panel::left("nav")
                .exact_size(232.0)
                .resizable(false)
                .frame(egui::Frame::new().fill(p.panel).inner_margin(egui::Margin::symmetric(16, 0)).stroke(Stroke::new(1.0, p.line)))
                .show(ui, |ui| self.sidebar(ui));
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(p.bg).inner_margin(egui::Margin { left: 32, right: 32, top: 22, bottom: 0 }))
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
                        View::Apps => self.view_apps(ui),
                        View::Settings => self.view_settings(ui),
                        View::About => self.view_about(ui),
                    }
                });
        }
        self.splash_ui(&ctx);

        self.entry_modal(&ctx);
        self.project_modal(&ctx);
        self.shot_review_modal(&ctx);
        self.reset_modal(&ctx);
        self.invoice_modal(&ctx);
        self.toast_ui(&ctx);
        self.mini_window(&ctx);

        // Tick once a second while a timer runs; otherwise stay idle.
        if self.data.running().is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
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

pub enum UpdMsg {
    Checked(Result<Option<crate::updates::Release>, String>, bool),
    Installed(Result<(), String>),
}

impl App {
    fn poll_tray(&mut self, ctx: &egui::Context) {
        use crate::tray::TrayCmd;
        while let Ok(cmd) = self.tray_rx.try_recv() {
            match cmd {
                TrayCmd::Show => self.show_window(ctx),
                TrayCmd::Toggle => self.toggle(),
                TrayCmd::Break => self.start_break(),
                TrayCmd::Start(p) => {
                    self.settings.last_project = p;
                    self.touch_settings();
                    self.start_work();
                }
                TrayCmd::Mini => self.set_mini(!self.mini),
                TrayCmd::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    pub fn show_window(&mut self, ctx: &egui::Context) {
        // Make sure the next frame comes promptly even if we were idling.
        ctx.request_repaint();
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        self.hidden = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn update_tray(&mut self) {
        use crate::tray::{Mode, TrayState};
        if self.tray.is_none() {
            return;
        }
        let now = now_s();
        let (mode, label, elapsed) = match self.data.running() {
            Some(e) if e.kind == Kind::Work => (
                Mode::Work,
                self.data.project(&e.project).map(|p| p.name.clone()).unwrap_or_else(|| "Working".into()),
                timefmt::hm(e.secs(now)),
            ),
            Some(e) => (Mode::Break, "Break".into(), timefmt::hm(e.secs(now))),
            None => (Mode::Idle, String::new(), String::new()),
        };
        // Most recently used projects first.
        let mut recent: Vec<(Id, String)> = Vec::new();
        for e in self.data.entries.iter().rev().filter(|e| !e.deleted && e.kind == Kind::Work) {
            if let Some(p) = self.data.project(&e.project)
                && !p.archived && !recent.iter().any(|(id, _)| *id == p.id) {
                    recent.push((p.id.clone(), p.name.clone()));
                }
            if recent.len() >= 8 {
                break;
            }
        }
        let st = TrayState { mode, label, elapsed, projects: recent };
        if self.tray_last.as_ref() != Some(&st) {
            if let Some(t) = &mut self.tray {
                t.update(&st);
            }
            self.tray_last = Some(st);
        }
    }

    fn poll_activity(&mut self) {
        use crate::activity::Event;
        use crate::store::LockAction;
        let f = &self.act_flags;
        f.track_apps.store(self.settings.track_apps, Ordering::Relaxed);
        f.only_while_running.store(self.settings.apps_only_while_running, Ordering::Relaxed);
        f.running.store(self.data.running().map(|e| e.kind) == Some(Kind::Work), Ordering::Relaxed);
        f.watch_lock.store(self.settings.lock_action != LockAction::Nothing, Ordering::Relaxed);
        while let Ok(ev) = self.act_rx.try_recv() {
            match ev {
                Event::App(name) => {
                    self.usage.add(model::today(), &name, crate::activity::TICK_SECS);
                    self.usage_dirty = true;
                }
                Event::Locked(at) => {
                    let Some(e) = self.data.running().cloned() else { continue };
                    if e.kind != Kind::Work {
                        continue;
                    }
                    match self.settings.lock_action {
                        LockAction::Stop => {
                            self.data.stop(at);
                            self.touch();
                        }
                        LockAction::Break => {
                            self.lock_resume = Some((e.project.clone(), e.note.clone()));
                            self.data.start(Kind::Break, None, String::new(), at);
                            self.touch();
                        }
                        LockAction::Nothing => {}
                    }
                }
                Event::Unlocked(at) => {
                    if let Some((project, note)) = self.lock_resume.take()
                        && self.data.running().map(|e| e.kind) == Some(Kind::Break) {
                            self.data.start(Kind::Work, project, note, at);
                            self.touch();
                        }
                }
            }
        }
    }

    pub fn check_updates(&mut self, ctx: &egui::Context, manual: bool) {
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        self.settings.last_update_check = now_s();
        self.touch_settings();
        let (tx, ctx) = (self.upd_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(UpdMsg::Checked(crate::updates::check(), manual));
            ctx.request_repaint();
        });
    }

    pub fn install_update(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.update.clone() else { return };
        if self.update_busy {
            return;
        }
        self.update_busy = true;
        let (tx, ctx) = (self.upd_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(UpdMsg::Installed(crate::updates::install(&rel)));
            ctx.request_repaint();
        });
    }

    pub fn restart_now(&mut self, ctx: &egui::Context) {
        self.persist(true);
        crate::updates::restart();
        self.quitting = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn poll_updates(&mut self) {
        while let Ok(m) = self.upd_rx.try_recv() {
            self.update_busy = false;
            match m {
                UpdMsg::Checked(Ok(Some(r)), _) => {
                    self.notify(format!("Mr.Timer {} is available", r.version));
                    self.update = Some(r);
                }
                UpdMsg::Checked(Ok(None), manual) => {
                    if manual {
                        self.notify("You're on the latest version");
                    }
                }
                UpdMsg::Checked(Err(e), manual) => {
                    if manual {
                        self.notify_err(format!("Update check failed: {e}"));
                    }
                }
                UpdMsg::Installed(Ok(())) => {
                    self.update_installed = true;
                    self.notify("Update installed. Restart to use it.");
                }
                UpdMsg::Installed(Err(e)) => self.notify_err(format!("Update failed: {e}")),
            }
        }
    }
}

#[cfg(debug_assertions)]
impl App {
    fn shots_tick(&mut self, ctx: &egui::Context) {
        let Some(st) = &mut self.shots else { return };
        ctx.request_repaint();
        if st.pending.load(Ordering::SeqCst) {
            // Compositors sometimes drop a screenshot request; don't hang.
            st.waited += 1;
            if st.waited < 300 {
                return;
            }
            eprintln!("shots: screenshot timed out, skipping");
            st.pending.store(false, Ordering::SeqCst);
        }
        st.waited = 0;
        st.frames += 1;
        if st.frames < 12 {
            return;
        }
        st.frames = 0;
        let step = st.step;
        st.step += 1;
        let names: Vec<&str> = std::env::var("MRTIMER_SHOTS_ONLY")
            .map(|s| s.split(',').map(|x| &*Box::leak(x.to_owned().into_boxed_str())).collect())
            .unwrap_or_else(|_| vec!["splash", "day", "week", "projects", "project", "calendar", "reports", "apps", "settings", "about", "entry", "light", "mini", "hide", "show"]);
        if step >= names.len() * 2 {
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if step % 2 == 1 && names[step / 2] == "hide" {
            return; // nothing to capture while hidden
        }
        if step % 2 == 0 {
            // configure
            match names[step / 2] {
                "day" => self.view = View::Day,
                "week" => self.view = View::Week,
                "projects" => self.view = View::Projects,
                "project" => self.proj_open = self.data.live_projects().next().map(|p| p.id.clone()),
                "invoice" => {
                    use chrono::Datelike;
                    self.view = View::Projects;
                    let id = self.data.live_projects().find(|p| p.rate > 0.0).map(|p| p.id.clone());
                    self.proj_open = id.clone();
                    if let Some(id) = id {
                        self.open_invoice(&id);
                        if let Some(ed) = &mut self.inv_edit {
                            ed.opts.from = ed.opts.from.with_day(1).unwrap_or(ed.opts.from) - Duration::days(40);
                        }
                    }
                }
                "calendar" => {
                    self.proj_open = None;
                    self.view = View::Calendar
                }
                "reports" => {
                    self.view = View::Reports;
                    self.report_range = crate::views::Range::ThisMonth
                }
                "settings" => self.view = View::Settings,
                "settings-tall" => {
                    self.view = View::Settings;
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(1120.0, 2600.0)));
                }
                "apps" => self.view = View::Apps,
                "about" => self.view = View::About,
                "about-tall" => {
                    self.view = View::About;
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(1120.0, 1250.0)));
                }
                "splash" => self.splash = Some(Instant::now() - std::time::Duration::from_millis(1150)),
                "entry" => {
                    self.view = View::Day;
                    self.open_new_entry(self.day, None, None);
                }
                "hide" => {
                    self.edit = None;
                    eprintln!("shots: requesting close (expect hide to tray)");
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                "show" => {
                    eprintln!("shots: show from tray");
                    self.show_window(ctx);
                }
                "light" => {
                    self.edit = None;
                    self.view = View::Day;
                    theme::apply(ctx, false)
                }
                "mini" => {
                    theme::apply(ctx, true);
                    self.set_mini(true);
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
        if self.usage_dirty {
            self.usage.save();
        }
        if self.settings.stop_on_quit && self.data.running().is_some() {
            self.data.stop(now_s());
            self.dirty = true;
        }
        self.settings.last_seen = now_s();
        self.settings_dirty = true;
        self.persist(true);
        store::auto_backup(&self.data, 14);
        // Last push to Drive, bounded so quitting never hangs.
        if !self.taking_shots() && self.drive_connected() && self.settings.auto_sync && self.settings.last_sync < now_s() - 5 {
            let (tx, rx) = channel();
            let auth = self.settings.drive.clone();
            let data = self.data.clone();
            std::thread::spawn(move || {
                let _ = tx.send(sync::sync(auth, data));
            });
            if let Ok(Ok((merged, auth))) = rx.recv_timeout(std::time::Duration::from_secs(8)) {
                self.data.merge(&merged);
                self.settings.drive = auth;
                self.settings.last_sync = now_s();
                let _ = store::save_data(&self.data);
                let _ = store::save_settings(&self.settings);
            }
        }
    }
}

/// Running as a native Wayland client (eframe prefers Wayland when present).
fn wayland() -> bool {
    cfg!(target_os = "linux") && !X11_FORCED.load(Ordering::Relaxed) && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

static X11_FORCED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn is_wayland() -> bool {
    wayland()
}

/// Quick picks in the project editor; any text is accepted.
const CURRENCIES: [(&str, &str); 14] = [
    ("$", "US dollar"),
    ("€", "Euro"),
    ("£", "Pound sterling"),
    ("¥", "Yen / Yuan"),
    ("₹", "Indian rupee"),
    ("LKR", "Sri Lankan rupee"),
    ("A$", "Australian dollar"),
    ("C$", "Canadian dollar"),
    ("CHF", "Swiss franc"),
    ("AED", "UAE dirham"),
    ("SGD", "Singapore dollar"),
    ("kr", "Krona / krone"),
    ("R$", "Brazilian real"),
    ("₦", "Naira"),
];

// ---------- invoices ----------

impl App {
    /// Opens the invoice form for a project. Early in the month it suggests
    /// last month, later this month.
    pub fn open_invoice(&mut self, project: &str) {
        use chrono::Datelike;
        let today = model::today();
        let first = today.with_day(1).unwrap_or(today);
        let (from, to) = if today.day() <= 7 {
            let last = first.pred_opt().unwrap_or(first);
            (last.with_day(1).unwrap_or(last), last)
        } else {
            (first, today)
        };
        let prof = &self.data.prefs.invoice;
        self.inv_edit = Some(InvoiceEdit {
            opts: crate::invoice::Options {
                project: project.to_owned(),
                from,
                to,
                unpaid_only: true,
                grouping: crate::invoice::Grouping::Day,
                number: crate::invoice::next_number(prof),
                issue: today,
                due: today.checked_add_signed(Duration::days(prof.terms_days.min(model::MAX_TERMS_DAYS) as i64)).unwrap_or(today),
                notes: String::new(),
            },
            mark_paid: false,
            err: String::new(),
        });
    }

    fn invoice_modal(&mut self, ctx: &egui::Context) {
        use crate::invoice::{self, Grouping};
        use chrono::Datelike;
        let Some(mut ed) = self.inv_edit.take() else { return };
        let Some(pr) = self.data.project(&Some(ed.opts.project.clone())).cloned() else { return };
        let p = pal(ctx);
        let monday = self.data.prefs.week_starts_monday;
        let (mut close, mut save, mut to_settings) = (false, false, false);
        let resp = egui::Modal::new(egui::Id::unique("invoice-modal")).backdrop_color(Color32::from_black_alpha(140)).frame(w::modal_frame(ctx)).show(ctx, |ui| {
            ui.set_width(480.0);
            ui.label(RichText::new("New invoice").font(theme::fx(20.0)));
            w::muted(ui, if pr.client.is_empty() { pr.name.clone() } else { format!("{} · {}", pr.name, pr.client) });
            ui.add_space(14.0);
            // The form scrolls in short windows; the totals and buttons stay put.
            let room = (ctx.content_rect().height() - 340.0).max(160.0);
            egui::ScrollArea::vertical().max_height(room).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("inv-grid").num_columns(2).spacing(vec2(18.0, 12.0)).show(ui, |ui| {
                w::muted(ui, "Period");
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let today = model::today();
                        let first = today.with_day(1).unwrap_or(today);
                        if w::button(ui, w::Kind::Subtle, None, "This month").clicked() {
                            ed.opts.from = first;
                            ed.opts.to = today;
                        }
                        if w::button(ui, w::Kind::Subtle, None, "Last month").clicked() {
                            let last = first.pred_opt().unwrap_or(first);
                            ed.opts.from = last.with_day(1).unwrap_or(last);
                            ed.opts.to = last;
                        }
                    });
                    ui.horizontal(|ui| {
                        w::date_picker(ui, "inv-from", &mut ed.opts.from, monday, None);
                        w::muted(ui, "to");
                        w::date_picker(ui, "inv-to", &mut ed.opts.to, monday, None);
                    });
                });
                ui.end_row();
                w::muted(ui, "Lines");
                w::segmented(ui, &mut ed.opts.grouping, &[(Grouping::Day, "Per day"), (Grouping::Entry, "Per entry"), (Grouping::Single, "One line")]);
                ui.end_row();
                w::muted(ui, "Only unpaid");
                w::switch(ui, &mut ed.opts.unpaid_only);
                ui.end_row();
                w::muted(ui, "Invoice no.");
                w::field(ui, &mut ed.opts.number, "INV-0001", 160.0);
                ui.end_row();
                w::muted(ui, "Issued");
                w::date_picker(ui, "inv-issue", &mut ed.opts.issue, monday, None);
                ui.end_row();
                w::muted(ui, "Due");
                w::date_picker(ui, "inv-due", &mut ed.opts.due, monday, None);
                ui.end_row();
                w::muted(ui, "Notes");
                ui.add(egui::TextEdit::multiline(&mut ed.opts.notes).hint_text("Optional, printed on the invoice").desired_rows(2).desired_width(300.0).margin(w::FIELD_MARGIN));
                ui.end_row();
                w::muted(ui, "Mark as paid");
                ui.horizontal(|ui| {
                    w::switch(ui, &mut ed.mark_paid);
                    w::muted(ui, "after saving, for the time on this invoice");
                });
                ui.end_row();
            });
            });
            if ed.opts.to < ed.opts.from {
                ed.opts.to = ed.opts.from;
            }
            ui.add_space(12.0);
            let (lines, ids, t) = invoice::lines(&self.data, &ed.opts);
            let cur = self.data.currency_of(&pr).to_owned();
            w::card(ui, |ui| {
                ui.set_width(ui.available_width());
                if lines.is_empty() {
                    w::muted(ui, "No billable time in this period.");
                } else {
                    ui.horizontal(|ui| {
                        w::muted(ui, format!("{} entries · {:.2} h", ids.len(), t.hours));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(timefmt::money(t.total, &cur)).font(theme::mono(16.0)).color(p.text));
                            w::muted(ui, "Total");
                        });
                    });
                }
            });
            if self.data.prefs.invoice.business.trim().is_empty() {
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Your business name and address are not set.").font(theme::f(12.5)).color(p.warn));
                    if ui.link("Open invoice settings").clicked() {
                        to_settings = true;
                    }
                });
            }
            if !ed.err.is_empty() {
                ui.add_space(6.0);
                ui.label(RichText::new(&ed.err).color(p.bad));
            }
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(!lines.is_empty(), |ui| {
                        if w::button(ui, w::Kind::Primary, None, "Save PDF…").clicked() {
                            save = true;
                        }
                    });
                    if w::button(ui, w::Kind::Ghost, None, "Cancel").clicked() {
                        close = true;
                    }
                });
            });
        });
        if resp.should_close() {
            close = true;
        }
        if to_settings {
            self.view = View::Settings;
            self.proj_open = None;
            return;
        }
        if save {
            let stem = format!("{} {}", ed.opts.number.trim(), if pr.client.is_empty() { &pr.name } else { &pr.client });
            // A safe file name on every OS: no separators, reserved or control
            // characters, no leading dots, not too long.
            let stem: String = stem
                .chars()
                .filter(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
                .take(100)
                .collect();
            let stem = stem.trim().trim_start_matches('.').trim_end_matches(['.', ' ']);
            let name = format!("{}.pdf", if stem.is_empty() { "invoice" } else { stem });
            if let Some(path) = rfd::FileDialog::new().set_file_name(name).add_filter("PDF", &["pdf"]).save_file() {
                match invoice::render(&self.data, &ed.opts).and_then(|pdf| std::fs::write(&path, pdf).map_err(|e| e.to_string())) {
                    Ok(()) => {
                        let prof = &mut self.data.prefs.invoice;
                        if ed.opts.number.trim() == invoice::next_number(prof) {
                            prof.next_number = prof.next_number.max(1).saturating_add(1).min(model::MAX_INVOICE_NUMBER);
                            self.data.prefs.updated = model::now_ms();
                        }
                        if ed.mark_paid {
                            let (_, ids, _) = invoice::lines(&self.data, &ed.opts);
                            for id in ids {
                                if let Some(e) = self.data.entry_mut(&id) {
                                    e.paid = true;
                                    e.updated = model::now_ms();
                                }
                            }
                        }
                        self.touch();
                        self.notify(format!("Invoice {} saved", ed.opts.number.trim()));
                        let _ = open::that_detached(&path);
                        return;
                    }
                    Err(e) => ed.err = e,
                }
            }
        }
        if !close {
            self.inv_edit = Some(ed);
        }
    }
}

/// Loose check: something@something.tld, no spaces.
fn valid_email(e: &str) -> bool {
    match e.split_once('@') {
        Some((user, host)) => !user.is_empty() && host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && !e.contains(char::is_whitespace),
        None => false,
    }
}

/// A wait around `every` seconds (half to one and a half times), so the
/// moment of the next screenshot can't be predicted.
fn jitter(every: i64) -> i64 {
    let mut b = [0u8; 8];
    let _ = getrandom::fill(&mut b);
    every / 2 + (u64::from_le_bytes(b) % every.max(1) as u64) as i64
}

#[cfg(test)]
mod shot_tests {
    #[test]
    fn email_check() {
        for ok in ["a@b.co", "first.last+tag@company.com.au"] {
            assert!(super::valid_email(ok), "{ok}");
        }
        for bad in ["", "a", "@b.co", "a@b", "a@.co", "a@b.", "a b@c.co"] {
            assert!(!super::valid_email(bad), "{bad}");
        }
    }

    #[test]
    fn jitter_stays_near_interval() {
        for _ in 0..200 {
            let j = super::jitter(600);
            assert!((300..900).contains(&j), "{j}");
        }
        assert_eq!(super::jitter(0), 0);
    }
}
