//! Google Drive sync. Uses the hidden per-app `appDataFolder` (scope
//! `drive.appdata`): mrtimer can only see its own file, never the user's docs.
//!
//! Flow: OAuth 2.0 for installed apps with PKCE and a loopback redirect.
//! Sync = download remote JSON, merge record-by-record, upload result.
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
const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata openid email";
const FILE_NAME: &str = "mrtimer-data.json";

/// Prefix on errors meaning the refresh token is dead and the user must
/// sign in again. Every other failure (offline, 5xx) keeps the session.
pub const AUTH_EXPIRED: &str = "auth-expired:";

pub enum Msg {
    Connected(DriveAuth),
    AuthExpired(String),
    Synced { merged: Data, auth: DriveAuth },
    Failed(String),
    Holidays(Result<Vec<(chrono::NaiveDate, String)>, String>),
}

fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn random(n: usize) -> String {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("OS random source");
    b64(&b)
}

fn enc(s: &str) -> String {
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
                if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                    o.push(v);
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

/// Blocking: opens the browser, waits for the redirect, exchanges the code.
pub fn connect(mut auth: DriveAuth) -> Result<DriveAuth, String> {
    if auth.client_id.trim().is_empty() {
        return Err("Enter your OAuth client ID first".into());
    }
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let redirect = format!("http://127.0.0.1:{port}");
    let verifier = random(48);
    let challenge = b64(&Sha256::digest(verifier.as_bytes()));
    let state = random(16);
    let url = format!(
        "{AUTH_URL}?response_type=code&client_id={}&redirect_uri={}&scope={}&code_challenge={challenge}\
         &code_challenge_method=S256&state={state}&access_type=offline&prompt=consent",
        enc(auth.client_id.trim()),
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
        let mut line = String::new();
        BufReader::new(&mut sock).read_line(&mut line).ok();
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
        if code.is_none() && err.is_none() {
            // favicon or similar: ignore
            let _ = sock.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            continue;
        }
        let ok = err.is_none() && got_state.as_deref() == Some(state.as_str());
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
        if !ok {
            return Err("State mismatch in OAuth redirect".into());
        }
        break code.unwrap();
    };

    let mut form = vec![
        ("code", code.as_str()),
        ("client_id", auth.client_id.trim()),
        ("code_verifier", verifier.as_str()),
        ("grant_type", "authorization_code"),
        ("redirect_uri", redirect.as_str()),
    ];
    let secret = auth.client_secret.trim().to_owned();
    if !secret.is_empty() {
        form.push(("client_secret", secret.as_str()));
    }
    let body = read_body(agent().post(TOKEN_URL).send_form(form).map_err(|e| e.to_string())?)?;
    let t: TokenResp = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    auth.access_token = t.access_token;
    auth.expires_at = now_s() + t.expires_in - 60;
    auth.refresh_token = t.refresh_token.ok_or("Google did not return a refresh token")?;
    auth.account = t.id_token.as_deref().and_then(email_from_id_token).unwrap_or_default();
    auth.file_id.clear();
    Ok(auth)
}

fn ensure_token(a: &mut DriveAuth) -> Result<(), String> {
    if !a.access_token.is_empty() && now_s() < a.expires_at {
        return Ok(());
    }
    if a.refresh_token.is_empty() {
        return Err("Not connected to Google Drive".into());
    }
    let mut form = vec![
        ("client_id", a.client_id.trim().to_owned()),
        ("refresh_token", a.refresh_token.clone()),
        ("grant_type", "refresh_token".to_owned()),
    ];
    if !a.client_secret.trim().is_empty() {
        form.push(("client_secret", a.client_secret.trim().to_owned()));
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
    Ok(())
}

fn find_file(a: &DriveAuth) -> Result<Option<String>, String> {
    let r = agent()
        .get("https://www.googleapis.com/drive/v3/files")
        .query("spaces", "appDataFolder")
        .query("q", format!("name = '{FILE_NAME}' and trashed = false"))
        .query("fields", "files(id,modifiedTime)")
        .query("orderBy", "modifiedTime desc")
        .header("Authorization", format!("Bearer {}", a.access_token))
        .call()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&read_body(r)?).map_err(|e| e.to_string())?;
    Ok(v["files"].as_array().and_then(|f| f.first()).and_then(|f| f["id"].as_str()).map(str::to_owned))
}

fn download(a: &DriveAuth, id: &str) -> Result<Option<Data>, String> {
    let mut r = agent()
        .get(format!("https://www.googleapis.com/drive/v3/files/{id}"))
        .query("alt", "media")
        .header("Authorization", format!("Bearer {}", a.access_token))
        .call()
        .map_err(|e| e.to_string())?;
    if r.status().as_u16() == 404 {
        return Ok(None);
    }
    let mut buf = Vec::new();
    let status = r.status().as_u16();
    r.body_mut().as_reader().read_to_end(&mut buf).map_err(|e| e.to_string())?;
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status} downloading sync file"));
    }
    serde_json::from_slice(&buf).map(Some).map_err(|e| format!("Remote file is not valid mrtimer data: {e}"))
}

fn upload(a: &DriveAuth, id: Option<&str>, d: &Data) -> Result<String, String> {
    let json = serde_json::to_string(d).map_err(|e| e.to_string())?;
    let auth = format!("Bearer {}", a.access_token);
    let body = match id {
        Some(id) => read_body(
            agent()
                .patch(format!("https://www.googleapis.com/upload/drive/v3/files/{id}"))
                .query("uploadType", "media")
                .header("Authorization", &auth)
                .header("Content-Type", "application/json")
                .send(json.as_bytes())
                .map_err(|e| e.to_string())?,
        )?,
        None => {
            let boundary = format!("mrtimer{}", random(12).replace(['-', '_'], "x"));
            let meta = format!(r#"{{"name":"{FILE_NAME}","parents":["appDataFolder"],"mimeType":"application/json"}}"#);
            let multipart = format!(
                "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n\
                 --{boundary}\r\nContent-Type: application/json\r\n\r\n{json}\r\n--{boundary}--\r\n"
            );
            read_body(
                agent()
                    .post("https://www.googleapis.com/upload/drive/v3/files")
                    .query("uploadType", "multipart")
                    .header("Authorization", &auth)
                    .header("Content-Type", format!("multipart/related; boundary={boundary}"))
                    .send(multipart.as_bytes())
                    .map_err(|e| e.to_string())?,
            )?
        }
    };
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    v["id"].as_str().map(str::to_owned).ok_or_else(|| "Drive did not return a file id".into())
}

/// Blocking: pull, merge, push. Returns the merged data.
pub fn sync(mut auth: DriveAuth, local: Data) -> Result<(Data, DriveAuth), String> {
    ensure_token(&mut auth)?;
    let mut id = if auth.file_id.is_empty() { None } else { Some(auth.file_id.clone()) };
    let mut remote = match &id {
        Some(i) => download(&auth, i)?,
        None => None,
    };
    if remote.is_none() {
        id = find_file(&auth)?;
        if let Some(i) = &id {
            remote = download(&auth, i)?;
        }
    }
    let mut merged = local;
    if let Some(r) = remote {
        merged.merge(&r);
    }
    auth.file_id = upload(&auth, id.as_deref(), &merged)?;
    Ok((merged, auth))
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
            Ok((merged, auth)) => Msg::Synced { merged, auth },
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
}
