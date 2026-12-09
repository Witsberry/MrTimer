//! Command line control, for scripts, launchers and global OS hotkeys.
//! Commands edit the database directly; a running window notices the change
//! and merges it within a couple of seconds.

use crate::model::{self, Kind, now_s};
use crate::{csvio, store, timefmt};

const HELP: &str = "mrtimer: local-first time tracker

USAGE
  mrtimer                         open the app
  mrtimer start [project] [-m note]
                                  start work (project matched by name, created if new)
  mrtimer stop                    stop the running timer
  mrtimer break                   start a break
  mrtimer toggle                  start if idle, stop if running
  mrtimer status                  print what is running
  mrtimer today                   print today's total and balance
  mrtimer doctor                  show what mrtimer can detect on this system
  mrtimer export FILE.csv|.xlsx   export all entries
  mrtimer import FILE.csv         import entries (duplicates skipped)
  mrtimer backup [FILE.mrtimer]   save everything to a backup file
  mrtimer restore FILE.mrtimer    merge a backup in (nothing is deleted)
  mrtimer FILE.mrtimer            restore a backup, then open the app
  mrtimer install                 add Mr.Timer to the app menu with its icon (Linux)
  mrtimer uninstall               remove that menu entry and icon (Linux)

Data folder: set MRTIMER_HOME to override.";

/// Returns `None` when no command was given (open the GUI).
pub fn run(args: &[String]) -> Option<i32> {
    let cmd = args.first()?.as_str();
    // Double-clicked .mrtimer file: merge it, then open the app as usual.
    if cmd.to_lowercase().ends_with(".mrtimer") && std::path::Path::new(cmd).is_file() {
        let code = restore(cmd);
        if code != 0 {
            return Some(code);
        }
        return None;
    }
    #[cfg(windows)]
    attach_console();
    let code = match cmd {
        "-h" | "--help" | "help" => {
            println!("{HELP}");
            0
        }
        "-V" | "--version" | "version" => {
            println!("mrtimer {}", env!("CARGO_PKG_VERSION"));
            0
        }
        "start" => start(&args[1..]),
        "stop" => edit(|d| {
            if d.running().is_none() {
                return Err("Nothing is running".into());
            }
            d.stop(now_s());
            Ok("Stopped".into())
        }),
        "break" => edit(|d| {
            d.start(Kind::Break, None, String::new(), now_s());
            Ok("Break started".into())
        }),
        "toggle" => edit(|d| {
            if d.running().map(|e| e.kind) == Some(Kind::Work) {
                d.stop(now_s());
                Ok("Stopped".into())
            } else {
                let s = store::load_settings();
                let p = s.last_project.filter(|id| d.project(&Some(id.clone())).is_some());
                d.start(Kind::Work, p, String::new(), now_s());
                Ok("Started".into())
            }
        }),
        "status" => {
            let d = store::load_data();
            match d.running() {
                Some(e) => {
                    let what = match e.kind {
                        Kind::Break => "Break".to_owned(),
                        Kind::Work => d.project(&e.project).map(|p| p.name.clone()).unwrap_or_else(|| "No project".into()),
                    };
                    let note = if e.note.is_empty() { String::new() } else { format!(" · {}", e.note) };
                    println!("{what}{note} · {}", timefmt::hms(e.secs(now_s())));
                }
                None => println!("Idle"),
            }
            0
        }
        #[cfg(target_os = "linux")]
        "install" => match crate::desktop::install() {
            Ok(p) => {
                println!("Added Mr.Timer to the app menu: {}", p.display());
                0
            }
            Err(e) => {
                eprintln!("mrtimer: {e}");
                1
            }
        },
        #[cfg(target_os = "linux")]
        "uninstall" => match crate::desktop::uninstall() {
            Ok(()) => {
                println!("Removed the Mr.Timer menu entry and icons. Your data is untouched.");
                0
            }
            Err(e) => {
                eprintln!("mrtimer: {e}");
                1
            }
        },
        // Checks that work screenshots can be taken here; prints only the size.
        "screenshot-test" => match crate::capture::grab() {
            Ok(f) => {
                // Encode as the app would, report the size, keep nothing.
                let tmp = std::env::temp_dir().join(format!("mrtimer-test-{}", std::process::id()));
                // SAFETY: single-threaded CLI.
                unsafe { std::env::set_var("MRTIMER_HOME", &tmp) };
                let size = crate::capture::save(&f, "test", chrono::Local::now()).ok().and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.len());
                let _ = std::fs::remove_dir_all(&tmp);
                println!("screenshot   ok, {}×{}, {} KB as WebP", f.w, f.h, size / 1024);
                0
            }
            Err(e) => {
                eprintln!("screenshot   failed: {e}");
                1
            }
        },
        "doctor" => {
            println!("version      {} ({})", env!("CARGO_PKG_VERSION"), crate::updates::TARGET);
            println!("data         {}", store::data_path().display());
            println!("active app   {}", crate::platform::active_app().unwrap_or_else(|| "(not detectable here)".into()));
            println!("screen lock  {}", crate::platform::screen_locked().map(|b| if b { "locked" } else { "unlocked" }).unwrap_or("(not detectable here)"));
            let s = store::load_settings();
            println!("drive        {}", if s.drive.refresh_token.is_empty() { "not connected".to_owned() } else { format!("connected {}", s.drive.account) });
            0
        }
        "today" => {
            let d = store::load_data();
            let t = model::today();
            let (a, b) = model::day_range(t);
            let st = d.stats(a, b, now_s());
            let target = d.target_secs(t);
            println!(
                "Worked {} · breaks {} · target {} · balance {}",
                timefmt::hm(st.work),
                timefmt::hm(st.brk),
                timefmt::hm(target),
                timefmt::signed_hm(st.work - target)
            );
            0
        }
        "export" => match args.get(1) {
            Some(f) => match if f.to_lowercase().ends_with(".xlsx") {
                crate::xlsx::export(&store::load_data(), std::path::Path::new(f), None)
            } else {
                csvio::export(&store::load_data(), std::path::Path::new(f), None)
            } {
                Ok(n) => {
                    println!("Exported {n} entries to {f}");
                    0
                }
                Err(e) => fail(&e),
            },
            None => fail("export needs a file name"),
        },
        "import" => match args.get(1) {
            Some(f) => {
                let mut d = store::load_data();
                match csvio::import(&mut d, std::path::Path::new(f)) {
                    Ok(r) => match store::save_data(&d) {
                        Ok(()) => {
                            println!(
                                "Imported {} entries, {} new projects, {} duplicates skipped, {} unreadable rows",
                                r.added, r.new_projects, r.skipped_dupes, r.bad_rows
                            );
                            0
                        }
                        Err(e) => fail(&e.to_string()),
                    },
                    Err(e) => fail(&e),
                }
            }
            None => fail("import needs a file name"),
        },
        "backup" => {
            let f = args.get(1).cloned().unwrap_or_else(|| store::backup_name(model::today()));
            let path = std::path::Path::new(&f);
            let path = if path.extension().is_some_and(|x| x == "mrtimer") { path.to_path_buf() } else { path.with_extension("mrtimer") };
            match crate::db::write_backup(&store::load_data(), &path) {
                Ok(()) => {
                    println!("Backup saved to {}", path.display());
                    0
                }
                Err(e) => fail(&e),
            }
        }
        "restore" => match args.get(1) {
            Some(f) => restore(f),
            None => fail("restore needs a .mrtimer file"),
        },
        other => fail(&format!("unknown command '{other}'. Try: mrtimer help")),
    };
    Some(code)
}

fn restore(f: &str) -> i32 {
    match crate::db::read_backup(std::path::Path::new(f)) {
        Ok(b) => edit(|d| {
            let before = d.live_entries().count();
            d.restore_from(&b);
            Ok(format!("Restored {f}: {} new entries", d.live_entries().count().saturating_sub(before)))
        }),
        Err(e) => fail(&e),
    }
}

fn fail(msg: &str) -> i32 {
    eprintln!("mrtimer: {msg}");
    1
}

fn edit(f: impl FnOnce(&mut model::Data) -> Result<String, String>) -> i32 {
    let mut d = store::load_data();
    match f(&mut d) {
        Ok(msg) => match store::save_data(&d) {
            Ok(()) => {
                println!("{msg}");
                0
            }
            Err(e) => fail(&e.to_string()),
        },
        Err(e) => fail(&e),
    }
}

fn start(args: &[String]) -> i32 {
    let mut words = Vec::new();
    let mut note = String::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "-m" || a == "--note" {
            note = it.by_ref().cloned().collect::<Vec<_>>().join(" ");
        } else {
            words.push(a.clone());
        }
    }
    let name = words.join(" ");
    let mut settings = store::load_settings();
    let code = edit(|d| {
        let project = if name.trim().is_empty() {
            settings.last_project.clone().filter(|id| d.project(&Some(id.clone())).is_some())
        } else {
            let q = name.trim().to_lowercase();
            let found = d
                .find_project_by_name(&name)
                .or_else(|| d.live_projects().find(|p| !p.archived && p.name.to_lowercase().starts_with(&q)))
                .or_else(|| d.live_projects().find(|p| !p.archived && p.name.to_lowercase().contains(&q)))
                .map(|p| p.id.clone());
            Some(found.unwrap_or_else(|| d.add_project(&name)))
        };
        let label = d.project(&project).map(|p| p.name.clone()).unwrap_or_else(|| "No project".into());
        d.start(Kind::Work, project.clone(), note.trim().to_owned(), now_s());
        settings.last_project = project;
        Ok(format!("Started {label}"))
    });
    if code == 0 {
        let _ = store::save_settings(&settings);
    }
    code
}

/// Release builds on Windows are GUI-subsystem; borrow the parent console so
/// command output is visible in cmd / PowerShell.
#[cfg(windows)]
fn attach_console() {
    unsafe extern "system" {
        fn AttachConsole(pid: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}
