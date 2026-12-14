use crate::db::Database;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const DESKTOP_CLIENT_ID_DEFAULT: &str =
    "21465066671-gvqnpen30ieuov0tvjo8bfpl3qf281fh.apps.googleusercontent.com";
const ANDROID_CLIENT_ID_DEFAULT: &str =
    "21465066671-oqciksup69upk9l32ueqbriv4vn4v7d5.apps.googleusercontent.com";
const ANDROID_REDIRECT_URI_DEFAULT: &str =
    "com.googleusercontent.apps.21465066671-oqciksup69upk9l32ueqbriv4vn4v7d5:/oauth2redirect";

const GOOGLE_AUTH_ENDPOINT: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const GOOGLE_TOKEN_ENDPOINT: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_USERINFO_ENDPOINT: &str = "https://www.googleapis.com/oauth2/v2/userinfo";
const DRIVE_FILES_API: &str = "https://www.googleapis.com/drive/v3/files";
const DRIVE_UPLOAD_API: &str = "https://www.googleapis.com/upload/drive/v3/files";
const DRIVE_FOLDER_MIME: &str = "application/vnd.google-apps.folder";
const DRIVE_ROOT_FOLDER_NAME: &str = "OpenPlaySync";
const OAUTH_SCOPES: &str =
    "https://www.googleapis.com/auth/drive.file https://www.googleapis.com/auth/userinfo.email";

#[allow(dead_code)]
fn desktop_client_id() -> String {
    std::env::var("OPENPLAY_GDRIVE_DESKTOP_CLIENT_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            option_env!("OPENPLAY_GDRIVE_DESKTOP_CLIENT_ID")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| DESKTOP_CLIENT_ID_DEFAULT.to_string())
}

#[allow(dead_code)]
fn desktop_client_secret() -> Option<String> {
    std::env::var("OPENPLAY_GDRIVE_DESKTOP_CLIENT_SECRET")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            option_env!("OPENPLAY_GDRIVE_DESKTOP_CLIENT_SECRET")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
}

#[allow(dead_code)]
fn android_client_id() -> String {
    std::env::var("OPENPLAY_GDRIVE_ANDROID_CLIENT_ID")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            option_env!("OPENPLAY_GDRIVE_ANDROID_CLIENT_ID")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| ANDROID_CLIENT_ID_DEFAULT.to_string())
}

#[allow(dead_code)]
fn android_redirect_uri() -> String {
    std::env::var("OPENPLAY_GDRIVE_ANDROID_REDIRECT_URI")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            option_env!("OPENPLAY_GDRIVE_ANDROID_REDIRECT_URI")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_else(|| ANDROID_REDIRECT_URI_DEFAULT.to_string())
}

fn active_oauth_client_id() -> String {
    #[cfg(target_os = "android")]
    {
        android_client_id()
    }
    #[cfg(not(target_os = "android"))]
    {
        desktop_client_id()
    }
}

fn active_oauth_client_secret() -> Option<String> {
    #[cfg(target_os = "android")]
    {
        None
    }
    #[cfg(not(target_os = "android"))]
    {
        desktop_client_secret()
    }
}

pub fn get_gdrive_mirror_dir() -> PathBuf {
    let dir = crate::paths::app_data_dir().join("gdrive_sync");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn get_gdrive_index_path() -> PathBuf {
    crate::paths::app_data_dir().join("gdrive_index.json")
}

pub fn is_gdrive_connected(db: &Database) -> bool {
    db.get_setting("gdrive_refresh_token")
        .ok()
        .flatten()
        .map(|s| !s.trim().is_empty())
        .unwrap_or(false)
}

pub fn get_gdrive_email(db: &Database) -> Option<String> {
    db.get_setting("gdrive_email")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
}

pub fn get_active_provider(db: &Database) -> String {
    db.get_setting("cloud_sync_provider")
        .ok()
        .flatten()
        .filter(|s| s == "gdrive" || s == "folder")
        .unwrap_or_else(|| "folder".to_string())
}

pub fn disconnect_gdrive(db: &Database) -> Result<(), String> {
    let _ = db.set_setting("gdrive_access_token", "");
    let _ = db.set_setting("gdrive_refresh_token", "");
    let _ = db.set_setting("gdrive_token_expiry", "0");
    let _ = db.set_setting("gdrive_email", "");
    let _ = db.set_setting("gdrive_root_folder_id", "");
    if get_active_provider(db) == "gdrive" {
        let _ = db.set_setting("cloud_sync_enabled", "0");
    }
    let _ = fs::remove_file(get_gdrive_index_path());
    Ok(())
}

fn generate_pkce_pair() -> (String, String) {
    // 64+ chars of URL-safe random entropy from two UUIDv4 values
    let raw = format!(
        "{}{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    );
    let verifier = URL_SAFE_NO_PAD.encode(raw.as_bytes());
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{:02X}", b));
            }
        }
    }
    out
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn build_auth_url(client_id: &str, redirect_uri: &str, code_challenge: &str, state: &str) -> String {
    format!(
        "{}?client_id={}&redirect_uri={}&response_type=code&scope={}&code_challenge={}&code_challenge_method=S256&access_type=offline&prompt=consent&state={}",
        GOOGLE_AUTH_ENDPOINT,
        url_encode(client_id),
        url_encode(redirect_uri),
        url_encode(OAUTH_SCOPES),
        url_encode(code_challenge),
        url_encode(state)
    )
}

#[derive(Debug, Clone)]
struct PendingOAuth {
    verifier: String,
    redirect_uri: String,
    state: String,
}

static PENDING_ANDROID_OAUTH: OnceLock<Mutex<Option<PendingOAuth>>> = OnceLock::new();

fn pending_android_oauth() -> &'static Mutex<Option<PendingOAuth>> {
    PENDING_ANDROID_OAUTH.get_or_init(|| Mutex::new(None))
}

#[derive(Debug, Clone, Serialize)]
pub struct AndroidOAuthStart {
    pub auth_url: String,
    pub redirect_uri: String,
}

/// Step 1 of Android OAuth: generates PKCE pair and returns the Google sign-in URL for Chrome Custom Tabs.
pub fn prepare_android_oauth() -> AndroidOAuthStart {
    let (verifier, challenge) = generate_pkce_pair();
    let state = uuid::Uuid::new_v4().simple().to_string();
    let redirect_uri = android_redirect_uri();
    let auth_url = build_auth_url(&android_client_id(), &redirect_uri, &challenge, &state);
    if let Ok(mut guard) = pending_android_oauth().lock() {
        *guard = Some(PendingOAuth {
            verifier,
            redirect_uri: redirect_uri.clone(),
            state,
        });
    }
    AndroidOAuthStart {
        auth_url,
        redirect_uri,
    }
}

/// Step 2 of Android OAuth: exchanges the authorization code captured by MainActivity's redirect intent.
pub async fn complete_android_oauth(
    db: &Database,
    code: &str,
    state_opt: Option<&str>,
) -> Result<String, String> {
    let pending = {
        let mut guard = pending_android_oauth()
            .lock()
            .map_err(|_| "OAuth state lock poisoned".to_string())?;
        guard
            .take()
            .ok_or_else(|| "No pending Google Drive sign-in session found".to_string())?
    };

    if let Some(st) = state_opt {
        if !st.is_empty() && st != pending.state {
            return Err("OAuth state mismatch. Please try signing in again.".to_string());
        }
    }

    exchange_code_and_save(
        db,
        code,
        &android_client_id(),
        None,
        &pending.redirect_uri,
        &pending.verifier,
    )
    .await
}

/// Desktop OAuth flow: spawns temporary loopback HTTP listener, opens system browser, exchanges PKCE code.
#[cfg(not(target_os = "android"))]
pub async fn start_desktop_oauth(
    db: &Database,
    open_browser: impl FnOnce(&str) -> Result<(), String>,
) -> Result<String, String> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Failed to start local OAuth callback server: {}", e))?;
    let port = listener
        .local_addr()
        .map_err(|e| e.to_string())?
        .port();

    let redirect_uri = format!("http://127.0.0.1:{}/oauth/callback", port);
    let (verifier, challenge) = generate_pkce_pair();
    let state = uuid::Uuid::new_v4().simple().to_string();
    let auth_url = build_auth_url(&desktop_client_id(), &redirect_uri, &challenge, &state);

    open_browser(&auth_url)?;

    let accept_res = tokio::time::timeout(
        std::time::Duration::from_secs(180),
        listener.accept(),
    )
    .await
    .map_err(|_| "Google Drive sign-in timed out after 3 minutes.".to_string())?
    .map_err(|e| format!("OAuth callback accept failed: {}", e))?;

    let (mut stream, _) = accept_res;
    let mut buf = [0u8; 4096];
    let n = stream
        .read(&mut buf)
        .await
        .map_err(|e| format!("Failed reading OAuth callback: {}", e))?;
    let req_str = String::from_utf8_lossy(&buf[..n]);

    // Parse query string from first line: GET /oauth/callback?code=...&state=... HTTP/1.1
    let first_line = req_str.lines().next().unwrap_or("");
    let path_part = first_line.split_whitespace().nth(1).unwrap_or("");
    let query = path_part.split_once('?').map(|(_, q)| q).unwrap_or("");

    let mut code: Option<String> = None;
    let mut recv_state: Option<String> = None;
    let mut err_param: Option<String> = None;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            match k {
                "code" => code = Some(url_decode(v)),
                "state" => recv_state = Some(url_decode(v)),
                "error" => err_param = Some(url_decode(v)),
                _ => {}
            }
        }
    }

    let (status_line, body_html) = if let Some(ref e) = err_param {
        (
            "HTTP/1.1 200 OK",
            format!(
                "<html><body style='background:#0a0a0f;color:#f8fafc;font-family:sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0'><div style='text-align:center'><h2>Sign-in Cancelled</h2><p style='color:#94a3b8'>Error: {}</p><p>You can close this tab and return to OpenPlay.</p></div></body></html>",
                e
            ),
        )
    } else if code.is_some() {
        (
            "HTTP/1.1 200 OK",
            "<html><body style='background:#0a0a0f;color:#f8fafc;font-family:sans-serif;display:flex;align-items:center;justify-content:center;height:100vh;margin:0'><div style='text-align:center'><h2 style='color:#38bdf8'>Connected to OpenPlay!</h2><p style='color:#94a3b8'>Google Drive sync is ready. You can close this browser tab.</p></div></body></html>".to_string(),
        )
    } else {
        (
            "HTTP/1.1 400 Bad Request",
            "<html><body style='background:#0a0a0f;color:#f8fafc;font-family:sans-serif;text-align:center;padding:40px'><h2>Missing authorization code</h2></body></html>".to_string(),
        )
    };

    let http_resp = format!(
        "{}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        status_line,
        body_html.len(),
        body_html
    );
    let _ = stream.write_all(http_resp.as_bytes()).await;
    let _ = stream.shutdown().await;

    if let Some(e) = err_param {
        return Err(format!("Google sign-in cancelled: {}", e));
    }
    if recv_state.as_deref() != Some(state.as_str()) {
        return Err("OAuth state mismatch. Please try signing in again.".to_string());
    }
    let auth_code = code.ok_or_else(|| "Google did not return an authorization code".to_string())?;

    let secret = desktop_client_secret();
    exchange_code_and_save(
        db,
        &auth_code,
        &desktop_client_id(),
        secret.as_deref(),
        &redirect_uri,
        &verifier,
    )
    .await
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: Option<i64>,
    refresh_token: Option<String>,
}

#[derive(Deserialize)]
struct UserInfoResponse {
    email: Option<String>,
}

async fn exchange_code_and_save(
    db: &Database,
    code: &str,
    client_id: &str,
    client_secret: Option<&str>,
    redirect_uri: &str,
    code_verifier: &str,
) -> Result<String, String> {
    let mut form: Vec<(&str, &str)> = vec![
        ("code", code),
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("grant_type", "authorization_code"),
        ("code_verifier", code_verifier),
    ];
    if let Some(secret) = client_secret {
        form.push(("client_secret", secret));
    }

    let client = crate::http::client();
    let resp = client
        .post(GOOGLE_TOKEN_ENDPOINT)
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Google token exchange network error: {}", e))?;

    if !resp.status().is_success() {
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!("Google token exchange failed: {}", err_txt));
    }

    let tok: TokenResponse = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse Google token response: {}", e))?;

    let now_epoch = chrono::Utc::now().timestamp();
    let expiry = now_epoch + tok.expires_in.unwrap_or(3500);

    db.set_setting("gdrive_access_token", &tok.access_token)?;
    db.set_setting("gdrive_token_expiry", &expiry.to_string())?;
    if let Some(ref rt) = tok.refresh_token {
        if !rt.trim().is_empty() {
            db.set_setting("gdrive_refresh_token", rt)?;
        }
    }

    // Fetch email for display
    let email = match client
        .get(GOOGLE_USERINFO_ENDPOINT)
        .bearer_auth(&tok.access_token)
        .send()
        .await
    {
        Ok(r) if r.status().is_success() => r
            .json::<UserInfoResponse>()
            .await
            .ok()
            .and_then(|u| u.email)
            .unwrap_or_else(|| "Google Account".to_string()),
        _ => "Google Account".to_string(),
    };

    db.set_setting("gdrive_email", &email)?;
    db.set_setting("cloud_sync_provider", "gdrive")?;
    db.set_setting("cloud_sync_enabled", "1")?;

    // Ensure local mirror exists immediately
    let _ = get_gdrive_mirror_dir();

    Ok(email)
}

async fn ensure_valid_access_token(db: &Database) -> Result<String, String> {
    let now_epoch = chrono::Utc::now().timestamp();
    let expiry: i64 = db
        .get_setting("gdrive_token_expiry")
        .ok()
        .flatten()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);

    if let Some(tok) = db.get_setting("gdrive_access_token").ok().flatten() {
        if !tok.trim().is_empty() && now_epoch + 120 < expiry {
            return Ok(tok);
        }
    }

    refresh_access_token(db).await
}

async fn refresh_access_token(db: &Database) -> Result<String, String> {
    let refresh_token = db
        .get_setting("gdrive_refresh_token")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Google Drive is not signed in. Please sign in again.".to_string())?;

    let cid = active_oauth_client_id();
    let secret_opt = active_oauth_client_secret();

    let mut form: Vec<(&str, String)> = vec![
        ("client_id", cid),
        ("refresh_token", refresh_token),
        ("grant_type", "refresh_token".to_string()),
    ];
    if let Some(secret) = secret_opt {
        form.push(("client_secret", secret));
    }

    let client = crate::http::client();
    let resp = client
        .post(GOOGLE_TOKEN_ENDPOINT)
        .form(&form)
        .send()
        .await
        .map_err(|e| format!("Google token refresh failed: {}", e))?;

    if !resp.status().is_success() {
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!(
            "Google Drive session expired. Please sign in again. ({})",
            err_txt
        ));
    }

    let tok: TokenResponse = resp
        .json()
        .await
        .map_err(|e| format!("Invalid refresh response: {}", e))?;

    let expiry = chrono::Utc::now().timestamp() + tok.expires_in.unwrap_or(3500);
    db.set_setting("gdrive_access_token", &tok.access_token)?;
    db.set_setting("gdrive_token_expiry", &expiry.to_string())?;
    Ok(tok.access_token)
}

// ============================================================================
// GOOGLE DRIVE REST API v3 MIRROR SYNC
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct LocalSyncIndex {
    entries: HashMap<String, IndexEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct IndexEntry {
    file_id: String,
    remote_md5: Option<String>,
    local_sha256: Option<String>,
}

fn load_sync_index() -> LocalSyncIndex {
    fs::read_to_string(get_gdrive_index_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_sync_index(index: &LocalSyncIndex) {
    let _ = crate::cloud_sync::atomic_write_json(&get_gdrive_index_path(), index);
}

#[derive(Debug, Deserialize)]
struct DriveFileItem {
    id: String,
    name: String,
    #[serde(rename = "mimeType")]
    mime_type: String,
    #[serde(default)]
    parents: Vec<String>,
    #[serde(rename = "md5Checksum")]
    md5_checksum: Option<String>,
}

#[derive(Debug, Deserialize)]
struct DriveListResponse {
    #[serde(rename = "nextPageToken")]
    next_page_token: Option<String>,
    #[serde(default)]
    files: Vec<DriveFileItem>,
}

async fn ensure_root_folder(db: &Database, token: &str) -> Result<String, String> {
    let client = crate::http::client();

    // Check cached root ID first
    if let Some(cached_id) = db
        .get_setting("gdrive_root_folder_id")
        .ok()
        .flatten()
        .filter(|s| !s.trim().is_empty())
    {
        let check_url = format!("{}/{}?fields=id,trashed", DRIVE_FILES_API, cached_id);
        if let Ok(r) = client.get(&check_url).bearer_auth(token).send().await {
            if r.status().is_success() {
                if let Ok(v) = r.json::<serde_json::Value>().await {
                    if v.get("trashed").and_then(|t| t.as_bool()) != Some(true) {
                        return Ok(cached_id);
                    }
                }
            }
        }
    }

    // Search for existing OpenPlaySync folder created by OpenPlay (drive.file scope)
    let q = format!(
        "name='{}' and mimeType='{}' and trashed=false",
        DRIVE_ROOT_FOLDER_NAME, DRIVE_FOLDER_MIME
    );
    let list_url = format!(
        "{}?q={}&fields=files(id,name)&spaces=drive",
        DRIVE_FILES_API,
        url_encode(&q)
    );
    let resp = client
        .get(&list_url)
        .bearer_auth(token)
        .send()
        .await
        .map_err(|e| format!("Google Drive folder lookup failed: {}", e))?;

    if resp.status().is_success() {
        if let Ok(list) = resp.json::<serde_json::Value>().await {
            if let Some(first_id) = list
                .get("files")
                .and_then(|f| f.as_array())
                .and_then(|arr| arr.first())
                .and_then(|f| f.get("id"))
                .and_then(|id| id.as_str())
            {
                let _ = db.set_setting("gdrive_root_folder_id", first_id);
                return Ok(first_id.to_string());
            }
        }
    }

    // Create OpenPlaySync root folder
    let folder_id = create_drive_folder(token, DRIVE_ROOT_FOLDER_NAME, None).await?;
    let _ = db.set_setting("gdrive_root_folder_id", &folder_id);
    Ok(folder_id)
}

async fn create_drive_folder(
    token: &str,
    name: &str,
    parent_id: Option<&str>,
) -> Result<String, String> {
    let client = crate::http::client();
    let mut meta = serde_json::json!({
        "name": name,
        "mimeType": DRIVE_FOLDER_MIME,
    });
    if let Some(pid) = parent_id {
        meta["parents"] = serde_json::json!([pid]);
    }
    let resp = client
        .post(format!("{}?fields=id", DRIVE_FILES_API))
        .bearer_auth(token)
        .json(&meta)
        .send()
        .await
        .map_err(|e| format!("Failed creating Google Drive folder '{}': {}", name, e))?;

    if !resp.status().is_success() {
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!("Google Drive create folder error: {}", err_txt));
    }

    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    val.get("id")
        .and_then(|i| i.as_str())
        .map(|s| s.to_string())
        .ok_or_else(|| "Google Drive returned no folder ID".to_string())
}

/// Lists all non-trashed files & folders visible to OpenPlay (`drive.file` scope) in one paginated sweep.
async fn list_all_app_files(token: &str) -> Result<Vec<DriveFileItem>, String> {
    let client = crate::http::client();
    let mut all = Vec::new();
    let mut page_token: Option<String> = None;

    loop {
        let mut url = format!(
            "{}?q={}&pageSize=1000&fields=nextPageToken,files(id,name,mimeType,parents,md5Checksum)&spaces=drive",
            DRIVE_FILES_API,
            url_encode("trashed=false")
        );
        if let Some(ref pt) = page_token {
            url.push_str("&pageToken=");
            url.push_str(&url_encode(pt));
        }

        let resp = client
            .get(&url)
            .bearer_auth(token)
            .send()
            .await
            .map_err(|e| format!("Google Drive list failed: {}", e))?;

        if !resp.status().is_success() {
            let err_txt = resp.text().await.unwrap_or_default();
            return Err(format!("Google Drive list error: {}", err_txt));
        }

        let parsed: DriveListResponse = resp.json().await.map_err(|e| e.to_string())?;
        all.extend(parsed.files);
        match parsed.next_page_token {
            Some(next) if !next.is_empty() => page_token = Some(next),
            _ => break,
        }
    }

    Ok(all)
}

fn build_remote_path_maps<'a>(
    root_id: &str,
    items: &'a [DriveFileItem],
) -> (HashMap<String, String>, HashMap<String, &'a DriveFileItem>) {
    // Map folder_id -> relative path from OpenPlaySync root
    let mut folder_paths: HashMap<String, String> = HashMap::new();
    folder_paths.insert(root_id.to_string(), String::new());

    // Iteratively resolve nested folder paths (depth <= 6)
    for _ in 0..8 {
        let mut added = false;
        for item in items {
            if item.mime_type != DRIVE_FOLDER_MIME || folder_paths.contains_key(&item.id) {
                continue;
            }
            for parent in &item.parents {
                if let Some(parent_rel) = folder_paths.get(parent) {
                    let rel = if parent_rel.is_empty() {
                        item.name.clone()
                    } else {
                        format!("{}/{}", parent_rel, item.name)
                    };
                    folder_paths.insert(item.id.clone(), rel);
                    added = true;
                    break;
                }
            }
        }
        if !added {
            break;
        }
    }

    // Invert folder map: rel_path -> folder_id
    let mut rel_to_folder_id: HashMap<String, String> = HashMap::new();
    for (fid, rel) in &folder_paths {
        rel_to_folder_id.insert(rel.clone(), fid.clone());
    }

    // Map file rel_path -> DriveFileItem
    let mut rel_to_file: HashMap<String, &DriveFileItem> = HashMap::new();
    for item in items {
        if item.mime_type == DRIVE_FOLDER_MIME {
            continue;
        }
        for parent in &item.parents {
            if let Some(parent_rel) = folder_paths.get(parent) {
                let rel = if parent_rel.is_empty() {
                    item.name.clone()
                } else {
                    format!("{}/{}", parent_rel, item.name)
                };
                rel_to_file.insert(rel, item);
                break;
            }
        }
    }

    (rel_to_folder_id, rel_to_file)
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = std::io::Read::read(&mut file, &mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn should_skip_mirror_entry(name: &str) -> bool {
    name.starts_with(".temp_")
        || name.starts_with(".tmp")
        || name.contains(".tmp.")
        || name == "gdrive_index.json"
        || name == ".DS_Store"
        || name == "Thumbs.db"
}

fn collect_local_mirror_files(base: &Path, current: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if should_skip_mirror_entry(name) {
            continue;
        }
        if p.is_dir() {
            collect_local_mirror_files(base, &p, out);
        } else if p.is_file() {
            if let Ok(rel) = p.strip_prefix(base) {
                let rel_norm = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().to_string())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push((rel_norm, p));
            }
        }
    }
}

/// Pulls any new or updated remote files from `My Drive/OpenPlaySync/` into the local mirror directory
/// using concurrent workers for fast initial sync.
pub async fn pull_from_gdrive(db: &Database) -> Result<usize, String> {
    pull_from_gdrive_with_progress(db, |_, _| {}).await
}

pub async fn pull_from_gdrive_with_progress(
    db: &Database,
    on_progress: impl Fn(usize, usize) + Send + Sync + 'static,
) -> Result<usize, String> {
    let token = ensure_valid_access_token(db).await?;
    let root_id = ensure_root_folder(db, &token).await?;
    let all_items = list_all_app_files(&token).await?;
    let (_rel_to_folder, rel_to_file) = build_remote_path_maps(&root_id, &all_items);

    let mirror_dir = get_gdrive_mirror_dir();
    let mut index = load_sync_index();

    let current_device_id = db.get_or_create_device_id().unwrap_or_default();
    let current_device_rel = format!("devices/{}.json", current_device_id);
    let current_achievements_rel = format!("achievements/{}.json", current_device_id);

    let mut work: Vec<(String, String, Option<String>)> = Vec::new();
    for (rel_path, remote_file) in &rel_to_file {
        if should_skip_mirror_entry(&remote_file.name) {
            continue;
        }
        let local_path = mirror_dir.join(rel_path);
        if (rel_path == &current_device_rel || rel_path == &current_achievements_rel)
            && local_path.exists()
        {
            index
                .entries
                .entry(rel_path.clone())
                .and_modify(|e| e.file_id = remote_file.id.clone())
                .or_insert(IndexEntry {
                    file_id: remote_file.id.clone(),
                    remote_md5: remote_file.md5_checksum.clone(),
                    local_sha256: None,
                });
            continue;
        }

        let already_up_to_date = local_path.exists()
            && index
                .entries
                .get(rel_path)
                .map(|e| e.remote_md5.is_some() && e.remote_md5 == remote_file.md5_checksum)
                .unwrap_or(false);

        if already_up_to_date {
            continue;
        }

        work.push((
            rel_path.clone(),
            remote_file.id.clone(),
            remote_file.md5_checksum.clone(),
        ));
    }

    let total = work.len();
    if total == 0 {
        save_sync_index(&index);
        return Ok(0);
    }
    on_progress(0, total);

    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(6));
    let done_counter = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let on_prog = std::sync::Arc::new(on_progress);
    let shared_index = std::sync::Arc::new(Mutex::new(index));
    let mut handles = Vec::with_capacity(total);

    for (rel_path, file_id, remote_md5) in work {
        let permit = sem.clone().acquire_owned().await.map_err(|e| e.to_string())?;
        let tok = token.clone();
        let mirror = mirror_dir.clone();
        let counter = done_counter.clone();
        let prog = on_prog.clone();
        let idx_arc = shared_index.clone();

        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let client = crate::http::client();
            let dl_url = format!("{}/{}?alt=media", DRIVE_FILES_API, file_id);
            let resp = match client.get(&dl_url).bearer_auth(&tok).send().await {
                Ok(r) if r.status().is_success() => r,
                Ok(r) => {
                    eprintln!("[GDrive] Skip download '{}' (HTTP {})", rel_path, r.status());
                    let c = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    prog(c, total);
                    return false;
                }
                Err(e) => {
                    eprintln!("[GDrive] Download error '{}': {}", rel_path, e);
                    let c = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    prog(c, total);
                    return false;
                }
            };

            let Ok(bytes) = resp.bytes().await else {
                let c = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                prog(c, total);
                return false;
            };

            let local_path = mirror.join(&rel_path);
            if let Some(parent) = local_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let temp_path = crate::paths::app_cache_dir()
                .join(format!("gdrive_dl_{}.tmp", uuid::Uuid::new_v4()));
            if let Some(parent) = temp_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if fs::write(&temp_path, &bytes).is_ok() {
                if fs::rename(&temp_path, &local_path).is_err() {
                    let _ = fs::copy(&temp_path, &local_path);
                    let _ = fs::remove_file(&temp_path);
                }
                let local_sha = hex::encode(Sha256::digest(&bytes));
                let c = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                if let Ok(mut guard) = idx_arc.lock() {
                    guard.entries.insert(
                        rel_path,
                        IndexEntry {
                            file_id,
                            remote_md5,
                            local_sha256: Some(local_sha),
                        },
                    );
                    if c % 20 == 0 {
                        save_sync_index(&guard);
                    }
                }
                prog(c, total);
                return true;
            }
            let c = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
            prog(c, total);
            false
        }));
    }

    let mut downloaded = 0usize;
    for h in handles {
        if let Ok(true) = h.await {
            downloaded += 1;
        }
    }

    if let Ok(guard) = shared_index.lock() {
        save_sync_index(&guard);
    }
    Ok(downloaded)
}

async fn ensure_remote_subdir(
    token: &str,
    rel_dir: &str,
    rel_to_folder: &mut HashMap<String, String>,
) -> Result<String, String> {
    if let Some(existing) = rel_to_folder.get(rel_dir) {
        return Ok(existing.clone());
    }
    let (parent_rel, leaf) = match rel_dir.rsplit_once('/') {
        Some((p, l)) => (p, l),
        None => ("", rel_dir),
    };
    let parent_id = if let Some(pid) = rel_to_folder.get(parent_rel) {
        pid.clone()
    } else {
        Box::pin(ensure_remote_subdir(token, parent_rel, rel_to_folder)).await?
    };
    let new_id = create_drive_folder(token, leaf, Some(&parent_id)).await?;
    rel_to_folder.insert(rel_dir.to_string(), new_id.clone());
    Ok(new_id)
}

async fn upload_file_to_drive(
    token: &str,
    existing_file_id: Option<&str>,
    parent_folder_id: &str,
    file_name: &str,
    bytes: Vec<u8>,
) -> Result<(String, Option<String>), String> {
    let client = crate::http::client();

    if let Some(fid) = existing_file_id {
        let patch_url = format!(
            "{}/{}?uploadType=media&fields=id,md5Checksum",
            DRIVE_UPLOAD_API, fid
        );
        let resp = client
            .patch(&patch_url)
            .bearer_auth(token)
            .header("Content-Type", "application/octet-stream")
            .body(bytes)
            .send()
            .await
            .map_err(|e| format!("Google Drive upload update failed for '{}': {}", file_name, e))?;

        if !resp.status().is_success() {
            let err_txt = resp.text().await.unwrap_or_default();
            return Err(format!("Google Drive PATCH error for '{}': {}", file_name, err_txt));
        }

        let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
        let id = val
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or(fid)
            .to_string();
        let md5 = val
            .get("md5Checksum")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        return Ok((id, md5));
    }

    // Multipart upload for newly created files
    let boundary = format!("openplay_{}", uuid::Uuid::new_v4().simple());
    let metadata_json = serde_json::json!({
        "name": file_name,
        "parents": [parent_folder_id],
    })
    .to_string();

    let mut body = Vec::with_capacity(metadata_json.len() + bytes.len() + 256);
    body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
    body.extend_from_slice(b"Content-Type: application/json; charset=UTF-8\r\n\r\n");
    body.extend_from_slice(metadata_json.as_bytes());
    body.extend_from_slice(format!("\r\n--{}\r\n", boundary).as_bytes());
    body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
    body.extend_from_slice(&bytes);
    body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());

    let post_url = format!(
        "{}?uploadType=multipart&fields=id,md5Checksum",
        DRIVE_UPLOAD_API
    );
    let resp = client
        .post(&post_url)
        .bearer_auth(token)
        .header(
            "Content-Type",
            format!("multipart/related; boundary={}", boundary),
        )
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Google Drive upload create failed for '{}': {}", file_name, e))?;

    if !resp.status().is_success() {
        let err_txt = resp.text().await.unwrap_or_default();
        return Err(format!("Google Drive POST error for '{}': {}", file_name, err_txt));
    }

    let val: serde_json::Value = resp.json().await.map_err(|e| e.to_string())?;
    let id = val
        .get("id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Google Drive returned no file ID".to_string())?
        .to_string();
    let md5 = val
        .get("md5Checksum")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());
    Ok((id, md5))
}

/// Pushes any new or modified local mirror files up to `My Drive/OpenPlaySync/` using concurrent workers.
pub async fn push_to_gdrive(db: &Database) -> Result<usize, String> {
    push_to_gdrive_with_progress(db, |_, _| {}).await
}

pub async fn push_to_gdrive_with_progress(
    db: &Database,
    on_progress: impl Fn(usize, usize) + Send + Sync + 'static,
) -> Result<usize, String> {
    let token = ensure_valid_access_token(db).await?;
    let root_id = ensure_root_folder(db, &token).await?;
    let all_items = list_all_app_files(&token).await?;
    let (mut rel_to_folder, rel_to_file) = build_remote_path_maps(&root_id, &all_items);

    let mirror_dir = get_gdrive_mirror_dir();
    let mut local_files = Vec::new();
    collect_local_mirror_files(&mirror_dir, &mirror_dir, &mut local_files);
    // Prioritize device state and achievements JSON first so peer devices get library & trophies immediately
    local_files.sort_by_key(|(rel, _)| {
        if rel.starts_with("devices/") {
            0
        } else if rel.starts_with("achievements/") {
            1
        } else {
            2
        }
    });

    let index = load_sync_index();

    // Pre-filter changed files and pre-create all required remote folders sequentially (prevents duplicate folders)
    let mut work: Vec<(String, PathBuf, String, Option<String>, String, String)> = Vec::new();
    for (rel_path, full_path) in local_files {
        let local_sha = match sha256_file(&full_path) {
            Ok(s) => s,
            Err(_) => continue,
        };

        let remote_existing = rel_to_file.get(&rel_path).copied();
        let is_unchanged = remote_existing.is_some()
            && index
                .entries
                .get(&rel_path)
                .map(|e| e.local_sha256.as_deref() == Some(local_sha.as_str()))
                .unwrap_or(false);

        if is_unchanged {
            continue;
        }

        let (parent_rel, file_name) = match rel_path.rsplit_once('/') {
            Some((p, n)) => (p.to_string(), n.to_string()),
            None => (String::new(), rel_path.clone()),
        };

        let parent_id = ensure_remote_subdir(&token, &parent_rel, &mut rel_to_folder).await?;
        let existing_id = remote_existing.map(|f| f.id.clone());
        work.push((rel_path, full_path, local_sha, existing_id, parent_id, file_name));
    }

    let total = work.len();
    if total == 0 {
        return Ok(0);
    }
    on_progress(0, total);

    let sem = std::sync::Arc::new(tokio::sync::Semaphore::new(6));
    let done_counter = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let on_prog = std::sync::Arc::new(on_progress);
    let shared_index = std::sync::Arc::new(Mutex::new(index));
    let mut handles = Vec::with_capacity(total);

    for (rel_path, full_path, local_sha, existing_id, parent_id, file_name) in work {
        let permit = sem.clone().acquire_owned().await.map_err(|e| e.to_string())?;
        let tok = token.clone();
        let counter = done_counter.clone();
        let prog = on_prog.clone();
        let idx_arc = shared_index.clone();

        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let Ok(bytes) = fs::read(&full_path) else {
                let c = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                prog(c, total);
                return Ok::<bool, String>(false);
            };

            let res = upload_file_to_drive(
                &tok,
                existing_id.as_deref(),
                &parent_id,
                &file_name,
                bytes,
            )
            .await;

            match res {
                Ok((fid, md5)) => {
                    let c = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    if let Ok(mut guard) = idx_arc.lock() {
                        guard.entries.insert(
                            rel_path,
                            IndexEntry {
                                file_id: fid,
                                remote_md5: md5,
                                local_sha256: Some(local_sha),
                            },
                        );
                        if c % 20 == 0 {
                            save_sync_index(&guard);
                        }
                    }
                    prog(c, total);
                    Ok(true)
                }
                Err(e) => {
                    eprintln!("[GDrive] Upload error for '{}': {}", rel_path, e);
                    let c = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                    prog(c, total);
                    Err(e)
                }
            }
        }));
    }

    let mut uploaded = 0usize;
    let mut first_err: Option<String> = None;
    for h in handles {
        match h.await {
            Ok(Ok(true)) => uploaded += 1,
            Ok(Err(e)) if first_err.is_none() => first_err = Some(e),
            _ => {}
        }
    }

    if let Ok(guard) = shared_index.lock() {
        save_sync_index(&guard);
    }

    if uploaded == 0 {
        if let Some(err) = first_err {
            return Err(err);
        }
    }

    Ok(uploaded)
}
