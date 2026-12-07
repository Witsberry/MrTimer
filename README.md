# mrtimer

A fast, local-first time tracker. One small native binary for Linux, Windows and macOS.
Your data lives in a JSON file on your machine, and optionally syncs through **your own** Google Drive.

## Features

- **Timer** always on top of every screen: pick a project, type a note, `Space` to start/stop, `B` for a break.
- **Today**: zoomed day timeline, worked / break / target / balance / earned, entry list.
  Gaps between entries are shown as "untracked" rows: click one to fill it.
- **Timesheet**: project × day grid with stacked daily bars against your target, totals and balance.
- **Projects**: color, client, hourly rate, archive. Open / paid amounts per project, per-entry paid toggle,
  "mark month paid".
- **Calendar**: leave, half-day leave, sick days and public holidays. Vacation allowance and days left.
  Public holidays import by country code.
- **Reports**: this/last week, this/last month, year, all time. Per-project breakdown.
  Export CSV or print a clean timesheet to PDF.
- **Forgotten timers**: detects system sleep and app closed while running, and long sessions.
  Offers to stop at the moment you left, or stop and restart now.
- **Compact mode** (`Ctrl+M`): a small always-on-top timer widget.
- **CSV import / export**: reads mrtimer, Toggl, Clockify and Harvest style columns; duplicates skipped.
- **Command line**: `mrtimer start <project> -m <note>`, `stop`, `break`, `toggle`, `status`, `today`,
  `export`, `import`. Bind them to global hotkeys; a running window picks up changes within seconds.
- **Automation**: start the timer when the app opens, stop it when the app quits.
- Dark and light themes, 12/24-hour clock, interface scaling.

## Keyboard

| Key | Action |
| --- | --- |
| `Space` | start / stop (resume after a break) |
| `B` | break |
| `Ctrl+K` or `/` | focus the note field |
| `Ctrl+N` | add entry |
| `Ctrl+Enter` | start / stop from anywhere |
| `Ctrl+M` | compact mode |
| `1`–`6` | switch screen |
| `←` `→` `T` | previous / next / today |

## Google Drive sync

mrtimer stores one file in Drive's hidden *app data* folder (scope `drive.appdata`): it can't see any of your
other files. Each device keeps working offline; sync merges record by record (last edit wins, deletions sync too).

One-time setup, because the app talks to Google with credentials you own:

1. In [Google Cloud Console](https://console.cloud.google.com/), create a project and enable the **Google Drive API**.
2. Configure the OAuth consent screen (External; add your Google account as a test user).
3. Create an **OAuth client ID** of type **Desktop app**.
4. In mrtimer → Settings → Google Drive sync, paste the client ID and secret and press **Connect**.

Repeat step 4 on every device with the same client ID. Sync runs on launch, after changes, every 10 minutes and on quit.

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

MIT. Geist fonts © Vercel, SIL Open Font License (`assets/fonts/OFL.txt`).
