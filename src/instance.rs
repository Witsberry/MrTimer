//! One Mr.Timer at a time, so there is only ever one tray icon.
//!
//! The first copy holds a lock on `instance.lock` in the data folder for as
//! long as it runs (the OS drops it when the process ends, even on a crash)
//! and listens on a loopback port written to `instance.port`. A second
//! launch finds the lock taken, asks the running copy to show its window,
//! and exits. After an update, the new copy waits for the old one to finish
//! quitting instead.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use crate::tray::TrayCmd;
use eframe::egui;

/// Set on the copy that `updates::restart` starts.
pub const RESTART_ENV: &str = "MRTIMER_RESTARTED";
const SHOW: &[u8] = b"show";

/// Held for the life of the process: the lock file and the listener.
static HELD: Mutex<Option<(File, Option<TcpListener>)>> = Mutex::new(None);

fn lock_path() -> std::path::PathBuf {
    crate::store::dir().join("instance.lock")
}

fn port_path() -> std::path::PathBuf {
    crate::store::dir().join("instance.port")
}

/// `Err` when the lock file cannot be opened at all (say a read-only data
/// folder); `Ok(None)` when another copy holds it.
fn try_claim() -> Result<Option<File>, ()> {
    let _ = std::fs::create_dir_all(crate::store::dir());
    let f = OpenOptions::new().create(true).truncate(false).write(true).open(lock_path()).map_err(|_| ())?;
    Ok(f.try_lock().ok().map(|()| f))
}

/// Claims the single-instance lock. `false` means another copy runs: it has
/// been asked to show itself and this one should exit.
pub fn claim(restarted: bool) -> bool {
    // A restart waits for the copy it replaces, which saves and does a
    // last, bounded sync before it lets go.
    let deadline = Instant::now() + if restarted { Duration::from_secs(20) } else { Duration::ZERO };
    let file = loop {
        match try_claim() {
            Ok(Some(f)) => break Some(f),
            // Better two copies than none: run without the guard.
            Err(()) => return true,
            Ok(None) => {}
        }
        if Instant::now() >= deadline {
            break None;
        }
        std::thread::sleep(Duration::from_millis(150));
    };
    let Some(file) = file else {
        ask_to_show();
        return false;
    };
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok();
    if let Some(port) = listener.as_ref().and_then(|l| l.local_addr().ok()).map(|a| a.port()) {
        let _ = std::fs::write(port_path(), port.to_string());
    }
    *HELD.lock().unwrap_or_else(|e| e.into_inner()) = Some((file, listener));
    true
}

fn ask_to_show() {
    let Some(port) = std::fs::read_to_string(port_path()).ok().and_then(|s| s.trim().parse::<u16>().ok()) else { return };
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    if let Ok(mut s) = TcpStream::connect_timeout(&addr, Duration::from_secs(2)) {
        let _ = s.write_all(SHOW);
    }
}

/// Turns "show" requests from later launches into tray commands.
pub fn serve(tx: Sender<TrayCmd>, ctx: egui::Context) {
    let listener = HELD.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|h| h.1.take());
    let Some(listener) = listener else { return };
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
            let mut buf = [0u8; 8];
            let n = s.read(&mut buf).unwrap_or(0);
            if &buf[..n] == SHOW {
                if tx.send(TrayCmd::Show).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn second_copy_is_refused_and_restart_waits() {
        let dir = std::env::temp_dir().join(format!("mrtimer-instance-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lock = dir.join("instance.lock");
        let open = || std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&lock).unwrap();
        let first = open();
        first.try_lock().unwrap();
        assert!(open().try_lock().is_err(), "a second copy must not get the lock");
        // The waiting copy gets it once the first one ends.
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(first);
        });
        let started = std::time::Instant::now();
        let mut got = false;
        while started.elapsed() < std::time::Duration::from_secs(5) {
            if open().try_lock().is_ok() {
                got = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        t.join().unwrap();
        assert!(got);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
