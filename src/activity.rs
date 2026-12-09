//! App usage tracking and screen-lock watching.
//!
//! A background thread samples every few seconds. App usage stays on this
//! device (the local database), never synced or backed up: it's private by design.

use crate::model::now_s;
use crate::platform;
use chrono::NaiveDate;
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;

pub const TICK_SECS: u32 = 5;

#[derive(Serialize, Deserialize, Default)]
pub struct Usage {
    /// date -> app -> seconds
    pub days: BTreeMap<NaiveDate, BTreeMap<String, u32>>,
}

impl Usage {
    pub fn load() -> Self {
        let mut days = crate::db::open(&crate::store::data_path()).and_then(|c| crate::db::read_usage(&c)).unwrap_or_default();
        // One-time move from the old usage.json.
        let legacy = crate::store::dir().join("usage.json");
        if let Some(old) = std::fs::read(&legacy).ok().and_then(|b| serde_json::from_slice::<Usage>(&b).ok()) {
            for (d, apps) in old.days {
                for (a, s) in apps {
                    *days.entry(d).or_default().entry(a).or_default() += s;
                }
            }
            let mut u = Usage { days };
            u.save();
            let _ = std::fs::rename(&legacy, legacy.with_extension("json.imported"));
            return u;
        }
        Usage { days }
    }

    pub fn save(&mut self) {
        // Keep roughly 13 months.
        let cutoff = crate::model::today() - chrono::Duration::days(400);
        self.days.retain(|d, _| *d >= cutoff);
        let r = crate::db::open(&crate::store::data_path()).and_then(|mut c| crate::db::write_usage(&mut c, &self.days, cutoff));
        if let Err(e) = r {
            eprintln!("mrtimer: could not save app usage: {e}");
        }
    }

    pub fn add(&mut self, d: NaiveDate, app: &str, secs: u32) {
        *self.days.entry(d).or_default().entry(app.to_owned()).or_default() += secs;
    }

    /// Totals for [from, to), largest first.
    pub fn range(&self, from: NaiveDate, to: NaiveDate) -> Vec<(String, u32)> {
        let mut m: BTreeMap<&str, u32> = BTreeMap::new();
        for (_, apps) in self.days.range(from..to) {
            for (a, s) in apps {
                *m.entry(a).or_default() += s;
            }
        }
        let mut v: Vec<(String, u32)> = m.into_iter().map(|(a, s)| (a.to_owned(), s)).collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1));
        v
    }

    pub fn clear(&mut self) {
        self.days.clear();
    }
}

pub enum Event {
    App(String),
    Locked(i64),
    Unlocked(i64),
}

#[derive(Default)]
pub struct Flags {
    pub track_apps: AtomicBool,
    pub only_while_running: AtomicBool,
    pub running: AtomicBool,
    pub watch_lock: AtomicBool,
}

pub fn spawn(flags: Arc<Flags>, tx: Sender<Event>, ctx: egui::Context) {
    std::thread::Builder::new()
        .name("mrtimer-activity".into())
        .spawn(move || {
            let mut was_locked = false;
            loop {
                std::thread::sleep(std::time::Duration::from_secs(TICK_SECS as u64));
                let watch_lock = flags.watch_lock.load(Ordering::Relaxed);
                let track = flags.track_apps.load(Ordering::Relaxed)
                    && (!flags.only_while_running.load(Ordering::Relaxed) || flags.running.load(Ordering::Relaxed));
                if !watch_lock && !track {
                    was_locked = false;
                    continue;
                }
                let locked = platform::screen_locked().unwrap_or(false);
                if watch_lock && locked != was_locked {
                    // The change happened somewhere within the last tick.
                    let at = now_s() - TICK_SECS as i64 / 2;
                    let _ = tx.send(if locked { Event::Locked(at) } else { Event::Unlocked(at) });
                    ctx.request_repaint();
                }
                was_locked = locked;
                if track && !locked
                    && let Some(app) = platform::active_app() {
                        let _ = tx.send(Event::App(app));
                    }
            }
        })
        .expect("spawn activity thread");
}
