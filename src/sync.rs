//! Google Drive sync and backups.
//!
//! Scope `drive.file`: Mr.Timer sees only files it created, never the user's
//! other documents. In the user's Drive it keeps a "Mr.Timer" folder with
//! `Mr.Timer.mrtimer`, the copy every device syncs with, and `Backups/` with
//! one `.mrtimer` per day (last 30). `drive.appdata` is kept only to bring in
//! the JSON sync file older versions used.
//!
//! Flow: OAuth 2.0 for installed apps with PKCE and a loopback redirect.
//! Sync = download remote `.mrtimer`, merge record by record, upload result.
//! All network work runs on a worker thread; results come back over a channel.

use crate::model::{Data, now_s};
use crate::store::DriveAuth;
use base64::Engine;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc::Sender;
use std::time::Duration;

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file https://www.googleapis.com/auth/drive.appdata openid email";
const FILE_SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const LEGACY_NAME: &str = "mrtimer-data.json";
const FOLDER: &str = "Mr.Timer";
const BACKUPS: &str = "Backups";
const SYNC_NAME: &str = "Mr.Timer.mrtimer";
const FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const MIME: &str = "application/x-mrtimer";
/// Daily backups kept in Drive.
const KEEP: usize = 30;
/// Largest Drive file we download (a decade of entries is a few MB).
const MAX_DOWNLOAD: u64 = 200 << 20;

/// Prefix on errors meaning the refresh token is dead and the user must
/// sign in again. Every other failure (offline, 5xx) keeps the session.
pub const AUTH_EXPIRED: &str = "auth-expired:";

pub enum Msg {
    Connected(DriveAuth),
    AuthExpired(String),
    Synced { merged: Box<Data>, auth: DriveAuth },
    /// Screenshot upload finished: how many went up, the possibly refreshed
    /// token, and the first error if it stopped early.
    ShotsUploaded { sent: usize, token: (String, String, i64), err: Option<String> },
    Failed(String),
    Holidays(Result<Vec<(chrono::NaiveDate, String)>, String>),
}

/// The app's folder in Drive. Debug builds can use another one
/// (`MRTIMER_DRIVE_FOLDER`), so testing never touches real data.
fn folder_name() -> String {
    #[cfg(debug_assertions)]
    if let Ok(f) = std::env::var("MRTIMER_DRIVE_FOLDER")
        && !f.trim().is_empty()
    {
        return f;
    }
    FOLDER.to_owned()
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn random(n: usize) -> String {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("OS random source");
    b64(&b)
}

pub(crate) fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{b:02X}"));
        }
    }
    o
}

fn dec(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                // Bytes, not str slices: a multi-byte char after % must not panic.
                let hex = |c: u8| (c as char).to_digit(16);
                if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                    o.push((h * 16 + l) as u8);
                    i += 3;
                    continue;
                }
                o.push(b'%');
            }
            b'+' => o.push(b' '),
            c => o.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&o).into_owned()
}

#[derive(Deserialize)]
struct TokenResp {
    access_token: String,
    expires_in: i64,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
    #[serde(default)]
    scope: Option<String>,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .build()
        .into()
}

fn read_body(mut r: ureq::http::Response<ureq::Body>) -> Result<String, String> {
    let status = r.status().as_u16();
    let body = r.body_mut().read_to_string().map_err(|e| e.to_string())?;
    if !(200..300).contains(&status) {
        let short: String = body.chars().take(300).collect();
        return Err(format!("HTTP {status}: {short}"));
    }
    Ok(body)
}

/// Email claim from an id_token (no verification needed: display only, and it
/// came straight from Google over TLS).
fn email_from_id_token(t: &str) -> Option<String> {
    let payload = t.split('.').nth(1)?;
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(payload.trim_end_matches('=')).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    v.get("email")?.as_str().map(str::to_owned)
}

/// Mr.Timer's own Google client, baked in at build time from CI secrets
/// (`MRTIMER_GOOGLE_CLIENT_ID`, `MRTIMER_GOOGLE_CLIENT_SECRET`). For an
/// installed app Google treats the secret as public; it identifies the app,
/// it does not grant access. Builds without it ask for the user's own client.
const BUILTIN_ID: Option<&str> = option_env!("MRTIMER_GOOGLE_CLIENT_ID");
const BUILTIN_SECRET: Option<&str> = option_env!("MRTIMER_GOOGLE_CLIENT_SECRET");

/// True when this build can connect without any setup.
pub fn has_builtin_client() -> bool {
    BUILTIN_ID.is_some_and(|s| !s.trim().is_empty())
}

/// Clears a saved client that is the built-in one. True if it changed.
pub fn forget_builtin_copy(a: &mut DriveAuth) -> bool {
    let id = BUILTIN_ID.unwrap_or_default().trim();
    if has_builtin_client() && a.client_id.trim() == id {
        a.client_id.clear();
        a.client_secret.clear();
        return true;
    }
    false
}

/// The client to use: the user's own if they entered one, else the built-in.
/// Tokens must be refreshed with the client that issued them, and this keeps
/// that true as long as the user does not change the fields while connected.
fn client(a: &DriveAuth) -> Option<(String, String)> {
    // The built-in client typed in by hand (or saved before it was built
    // in): use the built-in secret, which stays current when it is rotated.
    let own_is_builtin = has_builtin_client() && a.client_id.trim() == BUILTIN_ID.unwrap_or_default().trim();
    if !a.client_id.trim().is_empty() && !own_is_builtin {
        return Some((a.client_id.trim().to_owned(), a.client_secret.trim().to_owned()));
    }
    has_builtin_client().then(|| (BUILTIN_ID.unwrap_or_default().trim().to_owned(), BUILTIN_SECRET.unwrap_or_default().trim().to_owned()))
}

/// Blocking: opens the browser, waits for the redirect, exchanges the code.
pub fn connect(mut auth: DriveAuth) -> Result<DriveAuth, String> {
    let (client_id, client_secret) = client(&auth).ok_or("Enter your OAuth client ID first")?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let verifier = random(48);
    let challenge = b64(&Sha256::digest(verifier.as_bytes()));
    let state = random(16);
    let url = format!(
        "{AUTH_URL}?response_type=code&client_id={}&redirect_uri={}&scope={}&code_challenge={challenge}\
         &code_challenge_method=S256&state={state}&access_type=offline&prompt=consent",
        enc(&client_id),
        enc(&redirect),
        enc(SCOPE)
    );
    open::that_detached(&url).map_err(|e| format!("Could not open browser: {e}"))?;

    // Wait up to 5 minutes for the redirect.
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = std::time::Instant::now() + Duration::from_secs(300);
    let code = loop {
        if std::time::Instant::now() > deadline {
            return Err("Timed out waiting for Google sign-in".into());
        }
        let (mut sock, _) = match listener.accept() {
            Ok(x) => x,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        sock.set_nonblocking(false).ok();
        sock.set_read_timeout(Some(Duration::from_secs(5))).ok();
        sock.set_write_timeout(Some(Duration::from_secs(5))).ok();
        // Cap the request line: a client that never sends a newline cannot
        // grow memory or hold the loop past the deadline.
        let mut line = String::new();
        BufReader::new((&mut sock).take(8192)).read_line(&mut line).ok();
        let path = line.split_whitespace().nth(1).unwrap_or("");
        let query = path.split_once('?').map(|x| x.1).unwrap_or("");
        let mut code = None;
        let mut got_state = None;
        let mut err = None;
        for kv in query.split('&') {
            if let Some((k, v)) = kv.split_once('=') {
                match k {
                    "code" => code = Some(dec(v)),
                    "state" => got_state = Some(dec(v)),
                    "error" => err = Some(dec(v)),
                    _ => {}
                }
            }
        }
        // Only a reply carrying our state counts; anything else (favicon,
        // another local process, a web page probing the port) is ignored and
        // cannot cancel the sign-in.
        if (code.is_none() && err.is_none()) || got_state.as_deref() != Some(state.as_str()) {
            let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        }
        let ok = err.is_none();
        let body = if ok {
            "<html><body style='font-family:system-ui;background:#0e0f11;color:#e8e9eb;display:grid;place-items:center;height:100vh;margin:0'>\
             <div><h2 style='font-weight:600'>mrtimer is connected to Google Drive</h2><p style='color:#8b9099'>You can close this tab.</p></div></body></html>"
        } else {
            "<html><body style='font-family:system-ui'><h2>Sign-in failed</h2><p>Return to mrtimer and try again.</p></body></html>"
        };
        let _ = write!(
            sock,
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        if let Some(e) = err {
            return Err(format!("Google returned: {e}"));
        }
        match code {
            Some(c) if ok => break c,
            _ => return Err("Sign-in did not return a code".into()),
        }
    };

    let mut form = vec![
        ("code", code.as_str()),
        ("client_id", client_id.as_str()),
        ("code_verifier", verifier.as_str()),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect.as_str()),
    ];
    let secret = client_secret;
    if !secret.is_empty() {
        form.push(("client_secret", secret.as_str()));
    }
    let body = read_body(agent().post(TOKEN_URL).send_form(form).map_err(|e| e.to_string())?)?;
    let t: TokenResp = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    auth.access_token = t.access_token;
    auth.expires_at = now_s() + t.expires_in - 60;
    auth.refresh_token = t.refresh_token.ok_or("Google did not return a refresh token")?;
    auth.account = t.id_token.as_deref().and_then(email_from_id_token).unwrap_or_default();
    auth.scope = t.scope.unwrap_or_default();
    // Folder ids may belong to another account; find them again.
    auth.file_id.clear();
    auth.folder_id.clear();
    auth.backups_id.clear();
    auth.sync_id.clear();
    auth.backup_day.clear();
    Ok(auth)
}

fn ensure_token(a: &mut DriveAuth) -> Result<(), String> {
    if !a.access_token.is_empty() && now_s() < a.expires_at {
        return Ok(());
    }
    if a.refresh_token.is_empty() {
        return Err("Not connected to Google Drive".into());
    }
    let (client_id, client_secret) = client(a).ok_or("No Google client configured")?;
    let mut form = vec![
        ("client_id", client_id),
        ("refresh_token", a.refresh_token.clone()),
        ("grant_type", "refresh_token".to_owned()),
    ];
    if !client_secret.is_empty() {
        form.push(("client_secret", client_secret));
    }
    let body = match read_body(agent().post(TOKEN_URL).send_form(form).map_err(|e| e.to_string())?) {
        Ok(b) => b,
        // Revoked, expired (7-day limit for "Testing" consent screens), or
        // the OAuth client was deleted.
        Err(e) if e.contains("invalid_grant") || e.contains("invalid_client") || e.contains("unauthorized_client") => {
            return Err(format!("{AUTH_EXPIRED}{e}"));
        }
        Err(e) => return Err(e),
    };
    let t: TokenResp = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    a.access_token = t.access_token;
    a.expires_at = now_s() + t.expires_in - 60;
    if let Some(r) = t.refresh_token {
        a.refresh_token = r; // Google may rotate it
    }
    if let Some(sc) = t.scope {
        a.scope = sc;
    }
    Ok(())
}

fn bearer(a: &DriveAuth) -> String {
    format!("Bearer {}", a.access_token)
}

/// Drive errors that mean the token lacks a scope we need: the user signed
/// in before Mr.Timer asked for `drive.file`.
fn scope_err(e: String) -> String {
    let l = e.to_lowercase();
    if l.contains("insufficient") && l.contains("scope") || l.contains("access_token_scope_insufficient") {
        format!("{AUTH_EXPIRED}Reconnect Google Drive to let Mr.Timer use its Drive folder")
    } else {
        e
    }
}

fn q(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

/// Files (id, name) matching a Drive query, newest name first.
fn list(a: &DriveAuth, query: &str, space: &str) -> Result<Vec<(String, String)>, String> {
    let r = agent()
        .get("https://www.googleapis.com/drive/v3/files")
        .query("spaces", space)
        .query("q", query)
        .query("fields", "files(id,name)")
        .query("orderBy", "name desc")
        .query("pageSize", "200")
        .header("Authorization", bearer(a))
        .call()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&read_body(r).map_err(scope_err)?).map_err(|e| e.to_string())?;
    Ok(v["files"]
        .as_array()
        .map(|f| f.iter().filter_map(|x| Some((x["id"].as_str()?.to_owned(), x["name"].as_str()?.to_owned()))).collect())
        .unwrap_or_default())
}

/// Is this id still a live (not trashed) file we can see?
fn alive(a: &DriveAuth, id: &str) -> Result<bool, String> {
    if id.is_empty() {
        return Ok(false);
    }
    let r = agent()
        .get(format!("https://www.googleapis.com/drive/v3/files/{id}"))
        .query("fields", "id,trashed")
        .header("Authorization", bearer(a))
        .call()
        .map_err(|e| e.to_string())?;
    match r.status().as_u16() {
        404 => Ok(false),
        _ => {
            let v: serde_json::Value = serde_json::from_str(&read_body(r).map_err(scope_err)?).map_err(|e| e.to_string())?;
            Ok(!v["trashed"].as_bool().unwrap_or(false))
        }
    }
}

fn create_folder(a: &DriveAuth, name: &str, parent: Option<&str>) -> Result<String, String> {
    let mut meta = serde_json::json!({ "name": name, "mimeType": FOLDER_MIME });
    if let Some(p) = parent {
        meta["parents"] = serde_json::json!([p]);
    }
    let r = agent()
        .post("https://www.googleapis.com/drive/v3/files")
        .query("fields", "id")
        .header("Authorization", bearer(a))
        .header("Content-Type", "application/json")
        .send(meta.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&read_body(r).map_err(scope_err)?).map_err(|e| e.to_string())?;
    v["id"].as_str().map(str::to_owned).ok_or_else(|| "Drive did not return a folder id".into())
}

/// Finds or creates a folder Mr.Timer made, caching its id in `slot`.
fn ensure_folder(a: &DriveAuth, slot: &str, name: &str, parent: Option<&str>) -> Result<String, String> {
    if alive(a, slot)? {
        return Ok(slot.to_owned());
    }
    let mut query = format!("name = '{}' and mimeType = '{FOLDER_MIME}' and trashed = false", q(name));
    if let Some(p) = parent {
        query.push_str(&format!(" and '{}' in parents", q(p)));
    }
    match list(a, &query, "drive")?.into_iter().next() {
        Some((id, _)) => Ok(id),
        None => create_folder(a, name, parent),
    }
}

fn download_bytes(a: &DriveAuth, id: &str) -> Result<Option<Vec<u8>>, String> {
    let mut r = agent()
        .get(format!("https://www.googleapis.com/drive/v3/files/{id}"))
        .query("alt", "media")
        .header("Authorization", bearer(a))
        .call()
        .map_err(|e| e.to_string())?;
    let status = r.status().as_u16();
    if status == 404 {
        return Ok(None);
    }
    let mut buf = Vec::new();
    // Data files are small; refuse anything absurd instead of filling memory.
    r.body_mut().as_reader().take(MAX_DOWNLOAD + 1).read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if buf.len() as u64 > MAX_DOWNLOAD {
        return Err("The file in Drive is too large to be a Mr.Timer file".into());
    }
    if !(200..300).contains(&status) {
        return Err(scope_err(format!("HTTP {status} downloading from Drive: {}", String::from_utf8_lossy(&buf).chars().take(200).collect::<String>())));
    }
    Ok(Some(buf))
}

/// Uploads `bytes`, replacing file `id`'s content, or creating `name` in
/// `parent`. Returns the file id.
fn upload_bytes(a: &DriveAuth, id: Option<&str>, name: &str, parent: &str, bytes: &[u8]) -> Result<String, String> {
    upload_typed(a, id, name, parent, MIME, bytes)
}

fn upload_typed(a: &DriveAuth, id: Option<&str>, name: &str, parent: &str, mime: &str, bytes: &[u8]) -> Result<String, String> {
    let body = match id {
        Some(id) => read_body(
            agent()
                .patch(format!("https://www.googleapis.com/upload/drive/v3/files/{id}"))
                .query("uploadType", "media")
                .header("Authorization", bearer(a))
                .header("Content-Type", mime)
                .send(bytes)
                .map_err(|e| e.to_string())?,
        ),
        None => {
            let boundary = format!("mrtimer{}", random(12).replace(['-', '_'], "x"));
            let meta = serde_json::json!({ "name": name, "parents": [parent], "mimeType": mime }).to_string();
            let mut multipart = format!(
                "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: {mime}\r\n\r\n"
            )
            .into_bytes();
            multipart.extend_from_slice(bytes);
            multipart.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
            read_body(
                agent()
                    .post("https://www.googleapis.com/upload/drive/v3/files")
                    .query("uploadType", "multipart")
                    .header("Authorization", bearer(a))
                    .header("Content-Type", format!("multipart/related; boundary={boundary}"))
                    .send(&multipart[..])
                    .map_err(|e| e.to_string())?,
            )
        }
    }
    .map_err(scope_err)?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    v["id"].as_str().map(str::to_owned).ok_or_else(|| "Drive did not return a file id".into())
}

fn delete(a: &DriveAuth, id: &str) {
    let _ = agent()
        .delete(format!("https://www.googleapis.com/drive/v3/files/{id}"))
        .header("Authorization", bearer(a))
        .call();
}

/// The JSON file versions before 0.2 synced through the hidden app folder.
fn legacy_data(a: &mut DriveAuth) -> Option<Data> {
    let id = if a.file_id.is_empty() {
        list(a, &format!("name = '{LEGACY_NAME}' and trashed = false"), "appDataFolder").ok()?.into_iter().next()?.0
    } else {
        a.file_id.clone()
    };
    let bytes = download_bytes(a, &id).ok()??;
    serde_json::from_slice(&bytes).ok()
}

/// Blocking: pull, merge, push, and keep today's backup in Drive.
/// Returns the merged data.
pub fn sync(mut auth: DriveAuth, local: Data) -> Result<(Data, DriveAuth), String> {
    ensure_token(&mut auth)?;
    if !auth.scope.is_empty() && !auth.scope.contains(FILE_SCOPE) {
        return Err(format!("{AUTH_EXPIRED}Reconnect Google Drive to let Mr.Timer use its Drive folder"));
    }
    let folder = ensure_folder(&auth, &auth.folder_id, &folder_name(), None)?;
    if folder != auth.folder_id {
        // A new or different folder (say the old one was deleted): its
        // Backups folder has nothing in it yet, so back up today again.
        auth.backup_day.clear();
        auth.folder_id = folder;
    }

    // Find the shared copy.
    let mut id = if alive(&auth, &auth.sync_id)? { Some(auth.sync_id.clone()) } else { None };
    if id.is_none() {
        id = list(&auth, &format!("name = '{SYNC_NAME}' and '{}' in parents and trashed = false", q(&auth.folder_id)), "drive")?
            .into_iter()
            .next()
            .map(|x| x.0);
    }
    let mut merged = local;
    match &id {
        Some(i) => {
            if let Some(bytes) = download_bytes(&auth, i)? {
                let remote = crate::db::backup_from_bytes(&bytes).map_err(|e| format!("{SYNC_NAME} in Drive: {e}"))?;
                merged.merge(&remote);
            }
        }
        None => {
            // First sync with this layout: fold in what older versions synced
            // (not into a test folder).
            if folder_name() == FOLDER
                && let Some(old) = legacy_data(&mut auth)
            {
                merged.merge(&old);
            }
        }
    }
    merged.normalize();
    let bytes = crate::db::backup_bytes(&merged)?;
    auth.sync_id = upload_bytes(&auth, id.as_deref(), SYNC_NAME, &auth.folder_id, &bytes)?;
    auth.file_id.clear();

    // One backup per day in Mr.Timer/Backups, newest 30 kept.
    let today = crate::model::today();
    let day = today.format("%Y-%m-%d").to_string();
    if auth.backup_day != day {
        auth.backups_id = ensure_folder(&auth, &auth.backups_id, BACKUPS, Some(&auth.folder_id.clone()))?;
        let name = crate::store::backup_name(today);
        let existing = list(&auth, &format!("name = '{}' and '{}' in parents and trashed = false", q(&name), q(&auth.backups_id)), "drive")?;
        upload_bytes(&auth, existing.first().map(|x| x.0.as_str()), &name, &auth.backups_id, &bytes)?;
        let all = list(&auth, &format!("'{}' in parents and trashed = false", q(&auth.backups_id)), "drive")?;
        for (old, _) in all.iter().filter(|x| x.1.ends_with(".mrtimer")).skip(KEEP) {
            delete(&auth, old);
        }
        auth.backup_day = day;
    }
    Ok((merged, auth))
}

// ---------------------------------------------------------- screenshots

const SHOTS: &str = "Screenshots";
const SHOT_MIME: &str = "image/webp";
/// Marks a project's screenshot folder (app property), so it is found by
/// project id, never by a name another project once had.
const PROJECT_KEY: &str = "mrtimerProject";
/// Day folder ids remembered this long; older days are looked up again.
const KEEP_DAY_IDS: i64 = 14;
/// Sharing is checked against Drive at least this often, to catch access
/// given from another device or by hand.
const RECHECK_SECS: i64 = 6 * 3600;

/// A project as the uploader needs it. Every project that takes
/// screenshots or once had a folder is passed, deleted ones too.
pub struct ShotProject {
    pub id: String,
    pub name: String,
    /// Screenshots on and the project not deleted.
    pub on: bool,
    /// Who should have access: the project's list while screenshots are on,
    /// empty when they are off or the project is deleted.
    pub share: Vec<String>,
    /// This device's user approved screenshots with exactly this list: only
    /// then are shots uploaded and access given from here. Taking access
    /// away needs no approval.
    pub approved: bool,
}

/// Drive folder ids for screenshots, kept on this device only. Sharing is
/// always read from Drive, never from here.
#[derive(serde::Serialize, Deserialize, Default)]
#[serde(default)]
struct ShotFolders {
    account: String,
    root: String,
    projects: std::collections::BTreeMap<String, ProjectFolder>,
}

#[derive(serde::Serialize, Deserialize, Default)]
#[serde(default)]
struct ProjectFolder {
    id: String,
    /// The folder's name in Drive, to rename it with the project.
    name: String,
    /// `YYYY-MM-DD` -> folder id.
    days: std::collections::BTreeMap<String, String>,
    /// Folder id and access list last made to match, and when.
    checked: String,
    checked_at: i64,
}

fn shot_folders_path() -> std::path::PathBuf {
    crate::store::dir().join("screenshots").join("folders.json")
}

/// Normalised list: trimmed, lowercase, no blanks or repeats.
pub fn share_list(s: &str) -> Vec<String> {
    let mut v: Vec<String> = s.split([',', ';', ' ']).map(|e| e.trim().to_lowercase()).filter(|e| !e.is_empty()).collect();
    v.sort();
    v.dedup();
    v
}

fn json(r: ureq::http::Response<ureq::Body>) -> Result<serde_json::Value, String> {
    serde_json::from_str(&read_body(r).map_err(scope_err)?).map_err(|e| e.to_string())
}

fn project_folder(a: &DriveAuth, project: &str, root: &str) -> Result<Option<String>, String> {
    let query = format!(
        "appProperties has {{ key='{PROJECT_KEY}' and value='{}' }} and mimeType = '{FOLDER_MIME}' and '{}' in parents and trashed = false",
        q(project),
        q(root)
    );
    Ok(list(a, &query, "drive")?.into_iter().next().map(|x| x.0))
}

fn create_project_folder(a: &DriveAuth, project: &str, name: &str, root: &str) -> Result<String, String> {
    let meta = serde_json::json!({ "name": name, "mimeType": FOLDER_MIME, "parents": [root], "appProperties": { PROJECT_KEY: project } });
    let r = agent()
        .post("https://www.googleapis.com/drive/v3/files")
        .query("fields", "id")
        .header("Authorization", bearer(a))
        .header("Content-Type", "application/json")
        .send(meta.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    json(r)?["id"].as_str().map(str::to_owned).ok_or_else(|| "Drive did not return a folder id".into())
}

/// (permission id, email) of every person given access, owner excluded.
fn shared_with(a: &DriveAuth, id: &str) -> Result<Vec<(String, String)>, String> {
    let r = agent()
        .get(format!("https://www.googleapis.com/drive/v3/files/{id}/permissions"))
        .query("fields", "permissions(id,type,role,emailAddress)")
        .header("Authorization", bearer(a))
        .call()
        .map_err(|e| e.to_string())?;
    let v = json(r)?;
    Ok(v["permissions"]
        .as_array()
        .map(|ps| {
            ps.iter()
                .filter(|p| p["role"].as_str() != Some("owner"))
                .filter_map(|p| Some((p["id"].as_str()?.to_owned(), p["emailAddress"].as_str().unwrap_or_default().to_lowercase())))
                .collect()
        })
        .unwrap_or_default())
}

/// Gives `email` view access to `id`. Google emails them a link.
fn share(a: &DriveAuth, id: &str, email: &str, project: &str) -> Result<(), String> {
    let body = serde_json::json!({ "type": "user", "role": "reader", "emailAddress": email });
    let r = agent()
        .post(format!("https://www.googleapis.com/drive/v3/files/{id}/permissions"))
        .query("sendNotificationEmail", "true")
        .query("emailMessage", format!("Work screenshots for {project}, shared from Mr.Timer."))
        .query("fields", "id")
        .header("Authorization", bearer(a))
        .header("Content-Type", "application/json")
        .send(body.to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    match json(r) {
        Ok(v) if v["id"].as_str().is_some_and(|x| !x.is_empty()) => Ok(()),
        Ok(_) => Err(format!("Drive did not confirm sharing the {project} folder with {email}")),
        Err(e) if e.starts_with(AUTH_EXPIRED) => Err(e),
        Err(e) => Err(format!("Could not share the {project} folder with {email}: {e}")),
    }
}

fn unshare(a: &DriveAuth, id: &str, permission: &str) -> Result<(), String> {
    let r = agent()
        .delete(format!("https://www.googleapis.com/drive/v3/files/{id}/permissions/{permission}"))
        .header("Authorization", bearer(a))
        .call()
        .map_err(|e| e.to_string())?;
    match r.status().as_u16() {
        // Already gone (removed by hand in Drive).
        404 => Ok(()),
        _ => read_body(r).map(|_| ()).map_err(scope_err),
    }
}

fn rename(a: &DriveAuth, id: &str, name: &str) -> Result<(), String> {
    let r = agent()
        .patch(format!("https://www.googleapis.com/drive/v3/files/{id}"))
        .header("Authorization", bearer(a))
        .header("Content-Type", "application/json")
        .send(serde_json::json!({ "name": name }).to_string().as_bytes())
        .map_err(|e| e.to_string())?;
    read_body(r).map(|_| ()).map_err(scope_err)
}

/// Ready to upload: the review time has passed. A modified time far in the
/// future means the clock was set back; don't hold the shot for hours.
pub fn shot_ready(modified: i64, now: i64) -> bool {
    let age = now - modified;
    !(-60..crate::capture::REVIEW_SECS).contains(&age)
}

/// Blocking. Makes each project folder's sharing match its list (removing
/// anyone not on it, adding approved emails), then uploads every reviewed
/// shot of approved projects to `Mr.Timer/Screenshots/<project>/<date>/`
/// and deletes the local copy. Shots of projects whose screenshots are off
/// or that are deleted are discarded; those waiting for approval stay.
pub fn upload_shots(auth: &mut DriveAuth, projects: &[ShotProject]) -> (usize, Option<String>) {
    let now = now_s();
    let ready: Vec<_> = crate::capture::pending().into_iter().filter(|p| shot_ready(p.modified, now)).collect();
    let path = shot_folders_path();
    let mut cache: ShotFolders = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if cache.account != auth.account {
        cache = ShotFolders { account: auth.account.clone(), ..Default::default() };
    }
    let mut sent = 0;
    // Sharing problems are reported but don't stop the uploads.
    let mut first_err: Option<String> = None;
    let r = (|| -> Result<(), String> {
        ensure_token(auth)?;
        if !auth.scope.is_empty() && !auth.scope.contains(FILE_SCOPE) {
            return Err(format!("{AUTH_EXPIRED}Reconnect Google Drive to let Mr.Timer use its Drive folder"));
        }
        let top = ensure_folder(auth, &auth.folder_id.clone(), &folder_name(), None)?;
        cache.root = ensure_folder(auth, &cache.root, SHOTS, Some(&top))?;
        let root = cache.root.clone();
        for p in projects {
            let has_shots = p.approved && ready.iter().any(|s| s.project == p.id);
            let f = cache.projects.entry(p.id.clone()).or_default();
            // No folder last time we looked, and nothing to upload: look
            // again only now and then (another device may have made one).
            if !has_shots && f.id.is_empty() && now - f.checked_at < RECHECK_SECS {
                continue;
            }
            ensure_token(auth)?;
            let mut id = if !f.id.is_empty() && alive(auth, &f.id)? { Some(f.id.clone()) } else { project_folder(auth, &p.id, &root)? };
            if id.is_none() && has_shots {
                id = Some(create_project_folder(auth, &p.id, &p.name, &root)?);
            }
            let Some(id) = id else {
                *f = ProjectFolder { checked_at: now, ..Default::default() };
                continue;
            };
            if id != f.id {
                // New or replaced folder: its day folders and sharing start over.
                f.days.clear();
                f.checked.clear();
                f.id = id.clone();
                f.name = p.name.clone();
            }
            if f.name != p.name && p.on && rename(auth, &id, &p.name).is_ok() {
                f.name = p.name.clone();
            }
            let want = format!("{id} {} {}", p.approved, p.share.join(","));
            if f.checked != want || now - f.checked_at > RECHECK_SECS {
                let errors_before = first_err.is_some();
                let have = shared_with(auth, &id)?;
                for (perm, email) in &have {
                    if !p.share.contains(email)
                        && let Err(e) = unshare(auth, &id, perm) {
                            if e.starts_with(AUTH_EXPIRED) {
                                return Err(e);
                            }
                            first_err.get_or_insert(format!("Could not remove {email} from the {} folder: {e}", p.name));
                        }
                }
                if p.approved {
                    for email in &p.share {
                        if !have.iter().any(|(_, e)| e == email) {
                            // One bad address must not stop the uploads.
                            if let Err(e) = share(auth, &id, email, &p.name) {
                                if e.starts_with(AUTH_EXPIRED) {
                                    return Err(e);
                                }
                                first_err.get_or_insert(e);
                            }
                        }
                    }
                }
                if first_err.is_some() == errors_before {
                    f.checked = want;
                    f.checked_at = now;
                }
            }
        }
        for shot in &ready {
            let p = projects.iter().find(|p| p.id == shot.project);
            match p {
                Some(p) if p.approved => {}
                // Waiting for this device's approval: keep it.
                Some(p) if p.on => continue,
                // Off, deleted or unknown: never upload.
                _ => {
                    crate::capture::remove(&shot.path);
                    continue;
                }
            }
            let Some(f) = cache.projects.get_mut(&shot.project).filter(|f| !f.id.is_empty()) else { continue };
            // Deleted in the review window a moment ago: skip it.
            let Ok(bytes) = std::fs::read(&shot.path) else { continue };
            ensure_token(auth)?;
            let slot = f.days.get(&shot.day).cloned().unwrap_or_default();
            let day = ensure_folder(auth, &slot, &shot.day, Some(&f.id.clone()))?;
            f.days.insert(shot.day.clone(), day.clone());
            let file = upload_typed(auth, None, &shot.name, &day, SHOT_MIME, &bytes)?;
            if shot.path.exists() {
                crate::capture::remove(&shot.path);
            } else {
                // Deleted while it was uploading: take it back out of Drive.
                delete(auth, &file);
            }
            sent += 1;
        }
        Ok(())
    })();
    let cutoff = (crate::model::today() - chrono::Duration::days(KEEP_DAY_IDS)).format("%Y-%m-%d").to_string();
    for f in cache.projects.values_mut() {
        f.days.retain(|d, _| *d >= cutoff);
    }
    if let Ok(b) = serde_json::to_vec_pretty(&cache) {
        let _ = std::fs::write(&path, b);
    }
    (sent, r.err().or(first_err))
}

pub fn spawn_upload_shots(mut auth: DriveAuth, projects: Vec<ShotProject>, tx: Sender<Msg>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        let (sent, err) = upload_shots(&mut auth, &projects);
        // An expired sign-in comes back in `err` with the AUTH_EXPIRED prefix.
        let _ = tx.send(Msg::ShotsUploaded { sent, token: (auth.refresh_token, auth.access_token, auth.expires_at), err });
        ctx.request_repaint();
    });
}

pub fn spawn_connect(auth: DriveAuth, tx: Sender<Msg>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        let m = match connect(auth) {
            Ok(a) => Msg::Connected(a),
            Err(e) => Msg::Failed(e),
        };
        let _ = tx.send(m);
        ctx.request_repaint();
    });
}

pub fn spawn_sync(auth: DriveAuth, data: Data, tx: Sender<Msg>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        let m = match sync(auth, data) {
            Ok((merged, auth)) => Msg::Synced { merged: Box::new(merged), auth },
            Err(e) => match e.strip_prefix(AUTH_EXPIRED) {
                Some(detail) => Msg::AuthExpired(detail.to_owned()),
                None => Msg::Failed(e),
            },
        };
        let _ = tx.send(m);
        ctx.request_repaint();
    });
}

/// Nationwide public holidays from the free Nager.Date service.
/// Only the year and country code leave the machine.
pub fn fetch_holidays(year: i32, country: &str) -> Result<Vec<(chrono::NaiveDate, String)>, String> {
    let cc: String = country.trim().to_uppercase().chars().filter(|c| c.is_ascii_alphabetic()).take(2).collect();
    if cc.len() != 2 {
        return Err("Use a two-letter country code, e.g. DE, GB, LK".into());
    }
    let r = agent()
        .get(format!("https://date.nager.at/api/v3/PublicHolidays/{year}/{cc}"))
        .call()
        .map_err(|e| e.to_string())?;
    let body = read_body(r)?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|_| format!("No holiday data for {cc}"))?;
    let mut out = Vec::new();
    for h in v.as_array().ok_or("Unexpected holiday data")? {
        if h["global"].as_bool() == Some(false) {
            continue; // regional only
        }
        let (Some(d), Some(name)) = (h["date"].as_str(), h["localName"].as_str().or(h["name"].as_str())) else { continue };
        if let Ok(d) = chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d") {
            out.push((d, name.to_owned()));
        }
    }
    Ok(out)
}

pub fn spawn_holidays(year: i32, country: String, tx: Sender<Msg>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        let _ = tx.send(Msg::Holidays(fetch_holidays(year, &country)));
        ctx.request_repaint();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn url_coding() {
        assert_eq!(enc("a b/c"), "a%20b%2Fc");
        assert_eq!(dec("4%2F0Ab+x"), "4/0Ab x");
        assert_eq!(dec("abc%"), "abc%");
    }

    #[test]
    fn dec_survives_non_ascii() {
        assert_eq!(super::dec("%aé"), "%aé");
        assert_eq!(super::dec("a%20b+c"), "a b c");
    }
}

#[cfg(test)]
mod shot_tests {
    #[test]
    fn share_lists_normalise() {
        assert_eq!(super::share_list(" B@x.co, a@x.co;b@x.co  "), vec!["a@x.co", "b@x.co"]);
        assert!(super::share_list(" , ;").is_empty());
    }

    #[test]
    fn readiness_survives_clock_changes() {
        let r = crate::capture::REVIEW_SECS;
        assert!(!super::shot_ready(1000, 1000));
        assert!(!super::shot_ready(1000, 1000 + r - 1));
        assert!(super::shot_ready(1000, 1000 + r));
        // Clock set back an hour: don't hold the shot for an hour.
        assert!(super::shot_ready(1000 + 3600, 1000));
    }
}
