<p align="center"><img src="assets/brand/mrtimer-banner.svg" alt="Mr.Timer: Time, kept honestly." width="640"></p>

# Mr.Timer

*Time, kept honestly.* Made by [Witsberry](https://witsberry.com).

A fast, local-first time tracker. One small native binary for Linux, Windows and macOS.
Your data lives in a local SQLite database, with `.mrtimer` backups, and optionally syncs through **your own** Google Drive.

![Mr.Timer: today's timeline, figures and entries](docs/screenshots/today.png)

## Install

Download from the [latest release](https://github.com/Witsberry/MrTimer/releases/latest). It is a single
file with no installer. Put it in a folder you own, so Mr.Timer can update itself.

### Linux

64-bit Intel/AMD, glibc 2.35 or newer (Ubuntu 22.04+, Debian 12+, Fedora 36+, and most current distributions).

```sh
mkdir -p ~/.local/bin
curl -fL -o ~/.local/bin/mrtimer \
  https://github.com/Witsberry/MrTimer/releases/latest/download/mrtimer-x86_64-unknown-linux-gnu
chmod +x ~/.local/bin/mrtimer
~/.local/bin/mrtimer
```

On first start Mr.Timer adds itself to the app menu with its icon. After that, open it from the menu
like any other app. The command line (`mrtimer start`, `mrtimer status`, …) works if `~/.local/bin` is in your `PATH`.

### Windows

64-bit Windows 10 or 11.

1. Download `mrtimer-x86_64-pc-windows-msvc.exe`.
2. Make a folder such as `%LOCALAPPDATA%\Programs\Mr.Timer`, move the file there and rename it `mrtimer.exe`.
3. Double-click it. The build is not code-signed yet, so SmartScreen may warn: choose **More info → Run anyway**.
4. To pin it, right-click `mrtimer.exe` and choose **Pin to Start** or **Pin to taskbar**.

Avoid `C:\Program Files`: Mr.Timer cannot update itself there without administrator rights.

### macOS

Apple Silicon (M1 and later): `mrtimer-aarch64-apple-darwin.app.zip`. Intel Macs: `mrtimer-x86_64-apple-darwin.app.zip`.
Not sure? Apple menu → **About This Mac**: "Chip: Apple M…" means Apple Silicon.

1. Open the zip and drag **Mr.Timer.app** into **Applications**.
2. Open it. The app is not notarized yet, so macOS blocks the first start: go to **System Settings → Privacy &
   Security**, scroll down and click **Open Anyway** next to Mr.Timer.
3. If macOS says the app "is damaged", run this once in Terminal, then open it again:
   ```sh
   xattr -dr com.apple.quarantine /Applications/Mr.Timer.app
   ```

### Updates

Mr.Timer checks GitHub once a day and shows **Update 0.x.y available** in the sidebar. Click it to download the
new version; it is installed only if its SHA-256 matches. Then click **Restart to update**. Turn the daily
check off under Settings → Updates → *Check for updates daily*.

### Uninstall

Your data stays when you remove the app. Delete the data folder too to remove everything:

| | App | Data |
|---|---|---|
| Linux | run `mrtimer uninstall` (removes the menu entry and icons), then delete `~/.local/bin/mrtimer` | `~/.local/share/mrtimer` |
| Windows | delete `mrtimer.exe` and any pinned shortcuts | `%APPDATA%\mrtimer` |
| macOS | move **Mr.Timer.app** to the Bin | `~/Library/Application Support/mrtimer` |

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/timesheet.png" alt="Timesheet"><br><b>Timesheet</b>: project × day grid with daily bars against your target. Click an empty cell to log time.</td>
    <td width="50%"><img src="docs/screenshots/log-time.png" alt="Log time"><br><b>Log time on any day</b>: calendar picker, start and end, or just a duration.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/projects.png" alt="Projects"><br><b>Projects</b>: clients, hourly rates, open and paid amounts.</td>
    <td><img src="docs/screenshots/project.png" alt="Project detail"><br><b>Project detail</b>: entries by month, mark a month paid.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/calendar.png" alt="Calendar"><br><b>Calendar</b>: leave, half days, sick days and public holidays against your allowance.</td>
    <td><img src="docs/screenshots/reports.png" alt="Reports"><br><b>Reports</b>: totals, balance and per-project breakdown; export CSV, Excel or PDF.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/settings.png" alt="Settings"><br><b>Settings</b>: weekly schedule, automation, forgotten timers, sync.</td>
    <td><img src="docs/screenshots/today-light.png" alt="Light theme"><br><b>Light theme</b>.</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/splash.png" alt="Splash"><br><b>Opening</b>: the dial sweeps round as the app starts.</td>
    <td><img src="docs/screenshots/about.png" alt="About"><br><b>About</b>: made by Witsberry.</td>
  </tr>
</table>

## Features

- **Timer** always on top of every screen: pick a project, type a note, `Space` to start/stop, `B` for a break.
- **Today**: zoomed day timeline, worked / break / target / balance / earned, entry list.
  Gaps between entries are shown as "untracked" rows: click one to fill it.
- **Timesheet**: project × day grid with stacked daily bars against your target, totals and balance.
  Click an empty cell to log time for that project and day.
- **Log time after the fact**: add entries on any past day with a calendar picker, start/end times or just a
  duration (`1h30`, `90m`, `1.5`). Drag across the day timeline to fill a gap.
- **Projects**: color, client, hourly rate and its own currency (€, £, LKR…), archive. Open / paid amounts per
  project, a Paid switch on every entry,
  "mark month paid".
- **Invoices**: turn a project's time into a PDF invoice to hand to the client. Your business name,
  address, tax ID, payment details and logo; the client's billing details per project; per-day, per-entry or
  single-line items; tax; automatic numbering (`INV-0001`…); optionally mark the invoiced time as paid.
- **Calendar**: leave, half-day leave, sick days and public holidays. Vacation allowance and days left.
  Public holidays import by country code.
- **Reports**: this/last week, this/last month, year, all time. Per-project breakdown.
  Export CSV or Excel (.xlsx), or print a clean timesheet to PDF.
- **Forgotten timers**: detects system sleep and app closed while running, and long sessions.
  Offers to stop at the moment you left, or stop and restart now.
- **Floating timer** (`Ctrl+M`, sidebar or tray): a small always-on-top window of its own. It stays on screen when the main window is closed to the tray, remembers where you put it, and takes `Space`, `B` and `Esc`.
- **CSV import / export**: reads mrtimer, Toggl, Clockify and Harvest style columns; duplicates skipped.
- **Command line**: `mrtimer start <project> -m <note>`, `stop`, `break`, `toggle`, `status`, `today`,
  `export`, `import`, `backup`, `restore`. Bind them to global hotkeys; a running window picks up changes within seconds.
- **Automation**: start the timer when the app opens, stop it when the app quits, start a break or stop
  when the screen locks (break resumes work on unlock).
- **Menu bar / tray**: elapsed time, start/stop, break and recent projects. Closing the window keeps it running.
- **App usage** (opt-in): which apps were in front while you worked, stored locally only.
  X11, Windows, macOS, Sway, Hyprland, and GNOME with the *Focused Window D-Bus* extension.
- **Work screenshots** (opt-in, per project): proof of work for clients who pay by the hour, uploaded to a
  Drive folder shared with them. See [Work screenshots](#work-screenshots).
- **Automatic updates** from GitHub Releases, checked against a SHA-256 before the binary is swapped.
- Dark and light themes, 12/24-hour clock, interface scaling.

## Keyboard

| Key | Action |
| --- | --- |
| `Space` | start / stop (resume after a break) |
| `B` | break |
| `Ctrl+K` or `/` | focus the note field |
| `Ctrl+N` | add entry |
| `Ctrl+Enter` | start / stop from anywhere |
| `Ctrl+M` | floating timer window |
| `1`–`7` | switch screen |
| `←` `→` `T` | previous / next / today |

## Data, backups and Google Drive sync

Everything is stored in a local SQLite database (`mrtimer.db`). Data from older versions (`data.json`) is moved in
automatically on first start.

**`.mrtimer` backup files** hold all projects, entries, absences and preferences in one self-contained SQLite file
(app usage is never included). Settings → Backups exports and restores them; restoring merges, so nothing you
have is removed, the latest edit of each record wins, and entries deleted since the backup come back. Double-clicking a `.mrtimer` file, or
`mrtimer restore FILE.mrtimer`, does the same. A local backup is written each day the app opens or closes, last
14 kept, in the `backups` folder next to the database.

**Google Drive sync** keeps a `Mr.Timer` folder in your Drive with `Mr.Timer.mrtimer`, the copy every device merges
with, and `Backups/` with one `.mrtimer` per day (last 30). Scope `drive.file` means Mr.Timer only sees files it created,
never your other documents. Each device keeps working offline; sync runs when the app opens, after changes, every
10 minutes and when it closes. Older versions synced through a hidden app folder; that data is merged in on the first
sync, and you are asked to reconnect once to grant folder access.

Connecting takes one click: Settings → Google Drive sync → **Connect Google Drive**, then sign in with your
Google account in the browser. Do the same on every device with the same account.

Release builds carry Mr.Timer's own Google client, taken from the GitHub Actions secrets
`MRTIMER_GOOGLE_CLIENT_ID` and `MRTIMER_GOOGLE_CLIENT_SECRET` at build time. For a local build, export the same two
variables before `cargo build`, or put them in `google-client.env` (ignored by git) as `NAME=value` lines. A build without them, or anyone who prefers their own Google Cloud project, can paste
a Desktop-app OAuth client under **Use your own Google Cloud client (advanced)**.

## Work screenshots

For freelancers and contractors whose clients want to see the work behind the hours. Off by default; turned on
per project.

**For you, the freelancer**

1. Connect Google Drive (Settings → Google Drive sync).
2. Open the project, turn on **Screenshots**, and type your client's email under **Share with**.
3. Pick how often in Settings → Work screenshots (5, 10, 15 or 30 minutes). The exact moment varies.

- Shots are taken only while a work timer runs on that project. Never on a break, with the timer stopped, or
  while the screen is locked.
- A camera icon in the timer bar shows they are on. Click it to see what is waiting.
- Every shot waits **2 minutes** on your computer first. Delete any that caught something private and it never
  leaves your machine.
- They are saved as WebP, about 60 KB each (about 3 MB for an 8-hour day at 10 minutes).
- Offline, they wait and upload when you are back online. Up to 2000 are kept, oldest dropped first.
- Turning screenshots on syncs to your other computers, but each computer only starts after you save the project
  there yourself. A restored backup can't turn them on either.
- Turning screenshots off, or deleting the project, discards anything not yet uploaded.

**For your client or employer**

- You get an email from Google Drive: *"… shared a folder with you"*. It also appears in your Drive under
  **Shared with me**.
- Inside: one folder per day (`2026-12-09`), one picture per shot named by the time it was taken (`14-05-32.webp`).
- You can view and download. You can't change or delete anything.
- The files live in your freelancer's Google Drive, not on Witsberry's servers or anyone else's. If they remove your
  email from the project, your access ends.

Folder layout in the freelancer's Drive: `Mr.Timer/Screenshots/<project>/<date>/<time>.webp`.

**Permissions per system**

- **Linux (Wayland)**: the desktop's screenshot portal. GNOME may refuse without asking; Settings → Work
  screenshots then shows **Allow screenshots**, which saves the same permission as the desktop's own Allow button.
  Undo with `flatpak permission-remove screenshot screenshot mrtimer`. **Settings → Test screenshot** checks it.
- **Linux (X11)** and **Windows**: no permission needed.
- **macOS**: System Settings → Privacy & Security → **Screen Recording**, allow Mr.Timer. Until then macOS saves only
  the desktop background.

## Linux on Wayland

Wayland doesn't let an app hide or raise its own window, so closing to the tray minimises the window instead,
and the tray can't bring it back (use the dock). Turn on **Settings → Automation → Run through XWayland**
to get full hide/show from the tray.

`mrtimer doctor` prints what can be detected on your system (active app, screen lock, sync).

## Brand

`assets/brand/` holds the Mr.Timer mark (app icon, macOS variant, mono, glyph), the logo and wordmark for dark
and light backgrounds, a banner that reads on any background, tray icons, PNG sizes, `mrtimer.ico` and `mrtimer.icns`. Text is converted to outlines,
so the SVGs render the same everywhere. All of it is generated from one geometry:

```sh
python3 -m venv .venv && .venv/bin/pip install fonttools cairosvg pillow
.venv/bin/python tools/brand.py
```

## Releases

Push a tag like `v0.2.0`: CI builds all four targets and publishes a GitHub release with
`mrtimer-<target>[.exe]` and `.sha256` files. Set `repository` in `Cargo.toml` to that GitHub repo to turn on
update checks in the app. macOS targets also get `mrtimer-<target>.app.zip`, a `Mr.Timer.app` bundle
with the icon, ready for Applications.

## Updates and crash reports

- **Updates**: Mr.Timer checks GitHub Releases once a day (also while it sits in the tray) and offers the new
  version in the sidebar. Install downloads it, refuses it unless the published SHA-256 matches, swaps the
  binary in place and restarts. Turn the daily check off, or check now, in Settings.
- **Crash reports**: if the app ever crashes it writes `crash.txt` (version, platform, error and code location,
  none of your time data) to the data folder. On the next start the sidebar offers **Report on GitHub**, which
  opens a pre-filled issue for you to read and send. Nothing is uploaded on its own.

## App icon and launcher

- **Windows**: the icon is built into `mrtimer.exe`, so Explorer, the taskbar and shortcuts show it.
- **macOS**: use `Mr.Timer.app` from the release for the Dock, Launchpad and Finder icon.
- **Linux**: on first start Mr.Timer adds itself to the app menu (`~/.local/share/applications`), installs
  its icon in every size and registers `.mrtimer` files, so the dock and app grid show it too. It repairs the
  entry if you move the binary. Run `mrtimer install` / `mrtimer uninstall` to do it by hand.

## Build

```sh
cargo build --release        # target/release/mrtimer
cargo test
```

Linux needs `libxkbcommon` and either Wayland or X11 at runtime. Release profile uses `opt-level = "z"`, fat LTO,
`panic = "abort"` and stripping.

Data folder: `~/.local/share/mrtimer` (Linux), `%APPDATA%\mrtimer` (Windows),
`~/Library/Application Support/mrtimer` (macOS). Override with `MRTIMER_HOME`.

## License

MIT. © Witsberry Ltd. Plus Jakarta Sans © The Plus Jakarta Sans Project Authors, Geist Mono © Vercel,
Archivo © Omnibus-Type and Noto Sans Sinhala / Tamil © Google, SIL Open Font License
(`assets/fonts/OFL-PlusJakartaSans.txt`, `assets/fonts/OFL.txt`, `assets/fonts/OFL-Archivo.txt`,
`assets/fonts/OFL-Noto.txt`).
