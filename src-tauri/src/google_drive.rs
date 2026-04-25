use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::header::CONTENT_TYPE;
use serde::Deserialize;
use sha2::Digest;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use tauri::Manager;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

use crate::AppDb;

const OAUTH_AUTH: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const OAUTH_TOKEN: &str = "https://oauth2.googleapis.com/token";
const DRIVE_BASE: &str = "https://www.googleapis.com/drive/v3";
const DRIVE_UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
const FOLDER_NAME: &str = "Bakery POS Backups";
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const MAX_AUTO_INTERVAL_SECS: i64 = 6 * 3600;

pub const K_REFRESH: &str = "google_oauth_refresh_token";
pub const K_AUTO: &str = "google_drive_auto_backup";
pub const K_LAST_BACKUP: &str = "google_last_backup_at";

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct GoogFile {
    id: String,
}

/// BAKERY_* is preferred; GOOGLE_* matches common Vite / `.env` names.
const ENV_CLIENT_ID_KEYS: &[&str] = &[
    "BAKERY_GOOGLE_OAUTH_CLIENT_ID",
    "GOOGLE_OAUTH_CLIENT_ID",
    "GOOGLE_CLIENT_ID",
];
const ENV_CLIENT_SECRET_KEYS: &[&str] = &[
    "BAKERY_GOOGLE_OAUTH_CLIENT_SECRET",
    "GOOGLE_OAUTH_CLIENT_SECRET",
    "GOOGLE_CLIENT_SECRET",
];

fn first_nonempty_env(key_names: &[&str]) -> Option<String> {
    for k in key_names {
        if let Ok(v) = std::env::var(k) {
            let t = v.trim();
            if !t.is_empty() {
                return Some(t.to_string());
            }
        }
    }
    None
}

/// OAuth app ID + secret from the process environment (after `.env` load in `main`).
pub fn oauth_pair_from_env() -> Option<(String, String)> {
    let id = first_nonempty_env(ENV_CLIENT_ID_KEYS)?;
    let secret = first_nonempty_env(ENV_CLIENT_SECRET_KEYS)?;
    Some((id, secret))
}

pub fn has_oauth_creds_in_env() -> bool {
    oauth_pair_from_env().is_some()
}

/// OAuth **app** credentials come only from the environment (or `.env` loaded at startup), not from the DB or UI.
pub fn resolve_client_credentials(_db: &AppDb) -> Result<(String, String), String> {
    oauth_pair_from_env().ok_or_else(|| {
        "Set BAKERY_GOOGLE_OAUTH_CLIENT_ID and BAKERY_GOOGLE_OAUTH_CLIENT_SECRET (or GOOGLE_CLIENT_ID and \
         GOOGLE_CLIENT_SECRET) in the environment or a `.env` file next to the app, then restart."
            .to_string()
    })
}

fn url_encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn random_verifier() -> String {
    use rand::Rng;
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn pkce_challenge(verifier: &str) -> String {
    let h = sha2::Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(h)
}

/// Must match an authorized redirect URI in Google Cloud (Desktop OAuth client).
pub fn redirect_url() -> String {
    "http://127.0.0.1:53421/".to_string()
}

fn serve_ok_page(stream: &mut TcpStream) {
    let body =
        b"<!doctype html><meta charset='utf-8'/><p>Account linked. You can close this window.</p>";
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
    let _ = stream.shutdown(Shutdown::Both);
}

fn parse_code_from_get(req_bytes: &[u8], expected_state: &str) -> Option<String> {
    let req = String::from_utf8_lossy(req_bytes);
    let first = req.lines().next()?;
    if !first.starts_with("GET ") {
        return None;
    }
    let path = first.strip_prefix("GET ")?.split_whitespace().next()?;
    if path == "/favicon.ico" {
        return None;
    }
    let u = format!("http://127.0.0.1:53421{path}");
    let parsed = url::Url::parse(&u).ok()?;
    let st = parsed
        .query_pairs()
        .find_map(|(k, v)| (k == "state").then_some(v.into_owned()))?;
    if st != expected_state {
        return None;
    }
    let code = parsed
        .query_pairs()
        .find_map(|(k, v)| (k == "code").then_some(v.into_owned()))?;
    if code.is_empty() {
        return None;
    }
    Some(code)
}

/// Blocks. Run with `std::thread::spawn` or Tauri’s blocking pool.
pub fn run_oauth_flow_sync(db: &AppDb) -> Result<String, String> {
    let (client_id, client_secret) = resolve_client_credentials(db)?;
    let state = random_verifier();
    let code_verifier = random_verifier();
    let code_challenge = pkce_challenge(&code_verifier);
    let rurl = redirect_url();
    let auth = format!(
        "{OAUTH_AUTH}?client_id={}&redirect_uri={}&response_type=code&scope={}&state={}&access_type=offline&prompt=consent&code_challenge={}&code_challenge_method=S256",
        url_encode(&client_id),
        url_encode(&rurl),
        url_encode(SCOPE),
        url_encode(&state),
        url_encode(&code_challenge),
    );
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    let (code_tx, code_rx) = mpsc::channel::<Result<String, String>>();
    let st_thread = state.clone();
    let code_tx_b = code_tx.clone();
    let server = thread::spawn(move || {
        let listener = match TcpListener::bind("127.0.0.1:53421") {
            Ok(l) => l,
            Err(e) => {
                let _ = ready_tx.send(Err(format!(
                    "Port 53421 in use. Close the other app or process using this port. ({e})"
                )));
                return;
            }
        };
        if ready_tx.send(Ok(())).is_err() {
            return;
        }
        for conn in listener.incoming() {
            let mut stream = match conn {
                Ok(s) => s,
                Err(e) => {
                    let _ = code_tx_b.send(Err(e.to_string()));
                    return;
                }
            };
            let mut buf = [0u8; 16384];
            let n = match stream.read(&mut buf) {
                Ok(n) => n,
                Err(e) => {
                    let _ = code_tx_b.send(Err(e.to_string()));
                    return;
                }
            };
            if let Some(code) = parse_code_from_get(&buf[..n], &st_thread) {
                serve_ok_page(&mut stream);
                let _ = code_tx_b.send(Ok(code));
                return;
            }
        }
    });
    match ready_rx.recv() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            let _ = server.join();
            return Err(e);
        }
        Err(_) => {
            let _ = server.join();
            return Err("Local OAuth server did not start.".to_string());
        }
    }
    opener::open(&auth).map_err(|e| format!("Could not open browser: {e}"))?;
    let code = match code_rx.recv_timeout(Duration::from_secs(120)) {
        Ok(Ok(c)) => c,
        Ok(Err(s)) => {
            let _ = server.join();
            return Err(s);
        }
        Err(_) => {
            let _ = server.join();
            return Err("Timed out waiting for Google sign-in. If the browser did not open, use Settings again.".to_string());
        }
    };
    let _ = server.join();
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| e.to_string())?;
    let tr: TokenResponse = client
        .post(OAUTH_TOKEN)
        .form(&[
            ("code", code.as_str()),
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("redirect_uri", rurl.as_str()),
            ("grant_type", "authorization_code"),
            ("code_verifier", &code_verifier),
        ])
        .send()
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| format!("Token exchange failed: {e}"))?
        .json()
        .map_err(|e| e.to_string())?;
    if let Some(refresh) = tr.refresh_token {
        db.set_kv(K_REFRESH, &refresh)?;
        return Ok(
            "Google Drive connected. Your backup folder will be 'Bakery POS Backups'.".to_string(),
        );
    }
    if db
        .get_kv(K_REFRESH)
        .ok()
        .flatten()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        return Ok("Re-authorized. Your saved refresh token is still valid.".to_string());
    }
    Err("No refresh token from Google. Remove Bakery POS from https://myaccount.google.com/permissions and try Connect again.".to_string())
}

fn get_access_token(db: &AppDb) -> Result<String, String> {
    let (client_id, client_secret) = resolve_client_credentials(db)?;
    let refresh = db
        .get_kv(K_REFRESH)?
        .ok_or("Not connected to Google.")?
        .trim()
        .to_string();
    if refresh.is_empty() {
        return Err("Not connected to Google. Use Connect in Settings first.".to_string());
    }
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(40))
        .build()
        .map_err(|e| e.to_string())?;
    let tr: TokenResponse = client
        .post(OAUTH_TOKEN)
        .form(&[
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("refresh_token", &refresh),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| format!("Token refresh: {e}"))?
        .json()
        .map_err(|e| e.to_string())?;
    Ok(tr.access_token)
}

fn find_or_create_folder(access: &str) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(40))
        .build()
        .map_err(|e| e.to_string())?;
    let q = format!(
        "name = '{}' and mimeType = 'application/vnd.google-apps.folder' and trashed = false",
        FOLDER_NAME
    );
    let list = client
        .get(&format!("{DRIVE_BASE}/files"))
        .bearer_auth(access)
        .query(&[
            ("q", q.as_str()),
            ("fields", "files(id)"),
            ("pageSize", "5"),
        ])
        .send()
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .text()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&list).map_err(|e| e.to_string())?;
    if let Some(arr) = v.get("files").and_then(|f| f.as_array()) {
        if let Some(first) = arr.first() {
            if let Some(id) = first.get("id").and_then(|x| x.as_str()) {
                return Ok(id.to_string());
            }
        }
    }
    let create = client
        .post(&format!("{DRIVE_BASE}/files"))
        .bearer_auth(access)
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .json(&serde_json::json!({
            "name": FOLDER_NAME,
            "mimeType": "application/vnd.google-apps.folder"
        }))
        .send()
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .json::<GoogFile>()
        .map_err(|e| e.to_string())?;
    Ok(create.id)
}

pub fn upload_db_backup(db: &AppDb, app: &tauri::AppHandle) -> Result<String, String> {
    let access = get_access_token(db)?;
    let folder = find_or_create_folder(&access)?;
    let name = format!("bakerypos-{}.sqlite", crate::backup_timestamp());
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let temp: PathBuf = data_dir.join(format!(".upload-{name}"));
    db.backup_to_path(&temp).map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&temp).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&temp);
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| e.to_string())?;
    let up = client
        .post(&format!("{DRIVE_UPLOAD}?uploadType=media"))
        .bearer_auth(&access)
        .header(CONTENT_TYPE, "application/x-sqlite3")
        .body(bytes)
        .send()
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| format!("Upload failed: {e}"))?
        .json::<GoogFile>()
        .map_err(|e| e.to_string())?;
    client
        .patch(format!("{DRIVE_BASE}/files/{}", up.id))
        .bearer_auth(&access)
        .query(&[("addParents", folder.as_str())])
        .header(CONTENT_TYPE, "application/json; charset=utf-8")
        .json(&serde_json::json!({ "name": name }))
        .send()
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| format!("Could not add file to folder: {e}"))?;
    let now = OffsetDateTime::now_utc()
        .format(&Rfc3339)
        .map_err(|e| e.to_string())?;
    db.set_kv(K_LAST_BACKUP, &now)?;
    Ok(name)
}

pub fn auto_enabled(db: &AppDb) -> bool {
    db.get_kv(K_AUTO)
        .ok()
        .flatten()
        .map(|s| s == "1")
        .unwrap_or(false)
}

pub fn should_run_auto(db: &AppDb) -> bool {
    if !auto_enabled(db) {
        return false;
    }
    if !db
        .get_kv(K_REFRESH)
        .ok()
        .flatten()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
    {
        return false;
    }
    if resolve_client_credentials(db).is_err() {
        return false;
    }
    if let Some(s) = db.get_kv(K_LAST_BACKUP).ok().flatten() {
        if let Ok(t) = OffsetDateTime::parse(&s, &Rfc3339) {
            let now = OffsetDateTime::now_utc();
            if (now.unix_timestamp() - t.unix_timestamp()) < MAX_AUTO_INTERVAL_SECS {
                return false;
            }
        }
    }
    true
}

pub fn upload_if_should(db: &AppDb, app: &tauri::AppHandle) -> Option<String> {
    if !should_run_auto(db) {
        return None;
    }
    match upload_db_backup(db, app) {
        Ok(name) => {
            eprintln!("Google Drive auto-backup uploaded: {name}");
            Some(name)
        }
        Err(e) => {
            eprintln!("Google Drive auto-backup: {e}");
            None
        }
    }
}
