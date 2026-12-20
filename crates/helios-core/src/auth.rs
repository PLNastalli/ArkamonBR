use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::{AuthAccount, Config};
use crate::lang;
use crate::util::{self, now_ms};

pub const DEFAULT_AZURE_CLIENT_ID: &str = "1ce6e35a-126f-48fd-97fb-54d143ac6d45";
/// Public-client Azure app id registered for the native authorization-code
/// flow with loopback redirect URIs (`http://127.0.0.1:<port>/`). Used for
/// the automatic browser login: the browser is redirected back to a local
/// socket we own, so no copy/paste of the redirect URL is needed. (This is
/// the open-source PrismLauncher application id.)
pub const LOOPBACK_CLIENT_ID: &str = "c36a9fb6-4f2a-41ff-90bd-ae7cc92031eb";
const REDIRECT_URI: &str = "https://login.microsoftonline.com/common/oauth2/nativeclient";
const SCOPE: &str = "XboxLive.signin offline_access";
const DEVICE_CODE_ENDPOINT: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/devicecode";
const TOKEN_ENDPOINT: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const XBL_AUTH_ENDPOINT: &str = "https://user.auth.xboxlive.com/user/authenticate";
const XSTS_AUTH_ENDPOINT: &str = "https://xsts.auth.xboxlive.com/xsts/authorize";
const MC_AUTH_ENDPOINT: &str = "https://api.minecraftservices.com/authentication/login_with_xbox";
const MC_PROFILE_ENDPOINT: &str = "https://api.minecraftservices.com/minecraft/profile";
const MOJANG_AUTH_ENDPOINT: &str = "https://authserver.mojang.com";

#[derive(Clone, Debug, Default)]
pub struct AuthError {
    pub title: String,
    pub desc: String,
}

impl AuthError {
    fn new(title_key: &str, desc_key: &str) -> Self {
        AuthError {
            title: lang::js(title_key, &[]),
            desc: lang::js(desc_key, &[]),
        }
    }
}

// ---------------------------------------------------------------------------
// Microsoft
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MsTokens {
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub expires_in: i64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct DeviceCode {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    #[serde(default)]
    pub expires_in: i64,
    #[serde(default = "default_interval")]
    pub interval: i64,
    #[serde(default)]
    pub message: String,
}

fn default_interval() -> i64 {
    5
}

pub enum DevicePoll {
    Pending,
    SlowDown,
    Expired,
    Denied(String),
    Error(String),
    Token(MsTokens),
}

fn ms_error_unknown() -> AuthError {
    AuthError::new("auth.microsoft.error.unknownTitle", "auth.microsoft.error.unknownDesc")
}

/// Builds the OAuth2 authorize URL used by Helios (same client and nativeclient redirect).
pub fn ms_authorize_url(client_id: &str) -> String {
    format!(
        "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?prompt=select_account&client_id={}&response_type=code&scope=XboxLive.signin%20offline_access&redirect_uri={}",
        client_id, REDIRECT_URI
    )
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Accepts either the full redirect URL (…/nativeclient?code=XXX&…) or a raw auth code.
pub fn extract_auth_code(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(idx) = s.find("code=") {
        let after = &s[idx + 5..];
        let end = after
            .find(|c| c == '&' || c == '#' || c == ' ' || c == '\n' || c == '\r')
            .unwrap_or(after.len());
        let raw = &after[..end];
        if raw.is_empty() {
            return None;
        }
        return Some(percent_decode(raw));
    }
    if s.starts_with("http") {
        return None;
    }
    let cleaned: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if cleaned.is_empty() { None } else { Some(cleaned) }
}

fn form_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Automatic Microsoft login: opens the authorize page in the default browser
/// with a loopback redirect URI, then receives the authorization code on a
/// local HTTP socket (no manual copy/paste of the redirect URL).
pub struct LoopbackLogin {
    pub url: String,
    pub redirect_uri: String,
    state: String,
    listener: std::net::TcpListener,
}

/// Starts a loopback login: binds an ephemeral local port and builds the
/// Microsoft authorize URL that redirects back to it.
pub fn ms_start_loopback_login(client_id: &str) -> Result<LoopbackLogin, AuthError> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| {
        log::error!("MS loopback bind failed: {}", e);
        ms_error_unknown()
    })?;
    listener.set_nonblocking(true).ok();
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let redirect_uri = format!("http://127.0.0.1:{}/", port);
    let state = util::random_hex(16);
    let url = format!(
        "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize?client_id={}&response_type=code&scope={}&redirect_uri={}&prompt=select_account&state={}",
        form_encode(client_id),
        form_encode(SCOPE),
        form_encode(&redirect_uri),
        form_encode(&state),
    );
    Ok(LoopbackLogin { url, redirect_uri, state, listener })
}

impl LoopbackLogin {
    /// Blocks until the browser is redirected back with an authorization code
    /// (or the timeout/cancel fires). Returns `(code, redirect_uri)` ready for
    /// [`AuthEntry::LoopbackCode`]. Call from a background thread.
    pub fn wait(
        self,
        timeout: std::time::Duration,
        cancel: &dyn Fn() -> bool,
    ) -> Result<(String, String), AuthError> {
        use std::io::{Read, Write};
        use std::time::{Duration, Instant};
        let deadline = Instant::now() + timeout;
        loop {
            if cancel() {
                return Err(ms_error_unknown());
            }
            if Instant::now() >= deadline {
                return Err(AuthError::new(
                    "auth.microsoft.error.loopbackTimeoutTitle",
                    "auth.microsoft.error.loopbackTimeoutDesc",
                ));
            }
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                    let target = req
                        .lines()
                        .next()
                        .and_then(|l| l.split_whitespace().nth(1))
                        .unwrap_or("/")
                        .to_string();
                    let path = target.split('?').next().unwrap_or("/");
                    if path != "/" {
                        // Ignore extra requests such as /favicon.ico.
                        let _ = stream.write_all(
                            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                        continue;
                    }
                    let mut code: Option<String> = None;
                    let mut state: Option<String> = None;
                    let mut error: Option<String> = None;
                    if let Some(q) = target.splitn(2, '?').nth(1) {
                        for pair in q.split('&') {
                            let mut it = pair.splitn(2, '=');
                            let k = it.next().unwrap_or("");
                            let v = percent_decode(it.next().unwrap_or(""));
                            match k {
                                "code" => code = Some(v),
                                "state" => state = Some(v),
                                "error" => error = Some(v),
                                _ => {}
                            }
                        }
                    }
                    let ok = error.is_none()
                        && code.is_some()
                        && state.as_deref() == Some(self.state.as_str());
                    let page_ok = "<!doctype html><html><head><meta charset=\"utf-8\"><title>ArkamonBR</title></head><body style=\"font-family:'Segoe UI',sans-serif;text-align:center;padding-top:80px;background:#111;color:#fff\"><h2>Login concluido!</h2><p>Pode fechar esta aba e voltar para o ArkamonBR.</p></body></html>";
                    let page_err = "<!doctype html><html><head><meta charset=\"utf-8\"><title>ArkamonBR</title></head><body style=\"font-family:'Segoe UI',sans-serif;text-align:center;padding-top:80px;background:#111;color:#fff\"><h2>Nao foi possivel concluir o login.</h2><p>Volte para o ArkamonBR e tente novamente.</p></body></html>";
                    let html = if ok { page_ok } else { page_err };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        html.len(),
                        html
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    let _ = stream.flush();
                    if ok {
                        return Ok((code.unwrap(), self.redirect_uri.clone()));
                    }
                    if let Some(e) = error {
                        log::warn!("MS loopback returned error: {}", e);
                    }
                    return Err(ms_error_unknown());
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(120));
                }
                Err(e) => {
                    log::error!("MS loopback accept failed: {}", e);
                    return Err(ms_error_unknown());
                }
            }
        }
    }
}
pub fn ms_start_device_code(client_id: &str) -> Result<DeviceCode, AuthError> {
    let resp = util::http()
        .post(DEVICE_CODE_ENDPOINT)
        .form(&[("client_id", client_id), ("scope", SCOPE)])
        .send()
        .map_err(|e| {
            log::error!("MS device code request failed: {}", e);
            ms_error_unknown()
        })?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        log::error!("MS device code HTTP {}: {}", status, body);
        return Err(ms_error_unknown());
    }
    resp.json::<DeviceCode>().map_err(|e| {
        log::error!("MS device code parse failed: {}", e);
        ms_error_unknown()
    })
}

pub fn ms_poll_device_token(client_id: &str, device_code: &str) -> DevicePoll {
    let resp = match util::http()
        .post(TOKEN_ENDPOINT)
        .form(&[
            ("client_id", client_id),
            ("scope", SCOPE),
            ("device_code", device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ])
        .send()
    {
        Ok(r) => r,
        Err(e) => return DevicePoll::Error(format!("request failed: {}", e)),
    };
    let status = resp.status();
    let body: Value = resp.json().unwrap_or(Value::Null);
    if status.is_success() {
        return match serde_json::from_value::<MsTokens>(body) {
            Ok(t) => DevicePoll::Token(t),
            Err(e) => DevicePoll::Error(format!("parse failed: {}", e)),
        };
    }
    let err = body.get("error").and_then(|v| v.as_str()).unwrap_or("");
    match err {
        "authorization_pending" => DevicePoll::Pending,
        "slow_down" => DevicePoll::SlowDown,
        "expired_token" => DevicePoll::Expired,
        "authorization_declined" | "bad_verification_code" | "access_denied" => {
            DevicePoll::Denied(body.get("error_description").and_then(|v| v.as_str()).unwrap_or(err).to_string())
        }
        _ => DevicePoll::Error(format!("{} {}", status, body)),
    }
}

#[derive(Clone, Debug, Deserialize)]
struct XboxToken {
    #[serde(rename = "Token")]
    token: String,
    #[serde(rename = "DisplayClaims")]
    display_claims: DisplayClaims,
}

#[derive(Clone, Debug, Deserialize)]
struct DisplayClaims {
    #[serde(default)]
    xui: Vec<Xui>,
}

#[derive(Clone, Debug, Deserialize)]
struct Xui {
    #[serde(default)]
    uhs: String,
}

#[derive(Clone, Debug, Deserialize)]
struct McToken {
    #[serde(default)]
    access_token: String,
    #[serde(default)]
    expires_in: i64,
}

#[derive(Clone, Debug, Deserialize, Default)]
pub struct McProfile {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct MsAuthResult {
    pub ms_access_token: String,
    pub ms_refresh_token: String,
    pub ms_expires_in: i64,
    pub mc_access_token: String,
    pub mc_expires_in: i64,
    pub profile_uuid: String,
    pub profile_name: String,
}

pub enum AuthEntry<'a> {
    Code(&'a str),
    /// Authorization code obtained through the local loopback redirect.
    LoopbackCode { code: &'a str, redirect_uri: &'a str },
    MsRefresh(&'a str),
    McRefresh(&'a str, &'a str, &'a str), // access_token, refresh_token, ms_expires_at
    MsAccess { access_token: &'a str, refresh_token: &'a str, expires_in: i64 },
}

fn ms_token_request(form: &[(&str, &str)]) -> Result<MsTokens, AuthError> {
    let resp = util::http().post(TOKEN_ENDPOINT).form(form).send().map_err(|e| {
        log::error!("MS token request failed: {}", e);
        ms_error_unknown()
    })?;
    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().unwrap_or_default();
        log::error!("MS token HTTP {}: {}", status, body);
        return Err(ms_error_unknown());
    }
    resp.json::<MsTokens>().map_err(|e| {
        log::error!("MS token parse failed: {}", e);
        ms_error_unknown()
    })
}

fn xsts_error(resp: reqwest::blocking::Response) -> AuthError {
    let body: Value = resp.json().unwrap_or(Value::Null);
    let xerr = body.get("XErr").and_then(|v| v.as_u64()).unwrap_or(0);
    match xerr {
        2148916233 => AuthError::new("auth.microsoft.error.noXboxAccountTitle", "auth.microsoft.error.noXboxAccountDesc"),
        2148916235 => AuthError::new("auth.microsoft.error.xblBannedTitle", "auth.microsoft.error.xblBannedDesc"),
        2148916238 => AuthError::new("auth.microsoft.error.under18Title", "auth.microsoft.error.under18Desc"),
        other => {
            log::error!("Unhandled XSTS error: {}", other);
            ms_error_unknown()
        }
    }
}

pub fn full_microsoft_auth_flow(client_id: &str, entry: AuthEntry<'_>) -> Result<MsAuthResult, AuthError> {
    let mut ms_access_token = String::new();
    let mut ms_refresh_token = String::new();
    let mut ms_expires_in: i64 = 0;

    match &entry {
        AuthEntry::Code(code) => {
            let t = ms_token_request(&[
                ("client_id", client_id),
                ("scope", SCOPE),
                ("code", code),
                ("redirect_uri", REDIRECT_URI),
                ("grant_type", "authorization_code"),
            ])?;
            ms_access_token = t.access_token.clone();
            ms_refresh_token = t.refresh_token.clone();
            ms_expires_in = t.expires_in;
        }
        AuthEntry::LoopbackCode { code, redirect_uri } => {
            let t = ms_token_request(&[
                ("client_id", client_id),
                ("scope", SCOPE),
                ("code", code),
                ("redirect_uri", redirect_uri),
                ("grant_type", "authorization_code"),
            ])?;
            ms_access_token = t.access_token.clone();
            ms_refresh_token = t.refresh_token.clone();
            ms_expires_in = t.expires_in;
        }
        AuthEntry::MsRefresh(refresh) => {
            let t = ms_token_request(&[
                ("client_id", client_id),
                ("scope", SCOPE),
                ("refresh_token", refresh),
                ("grant_type", "refresh_token"),
            ])?;
            ms_access_token = t.access_token.clone();
            ms_refresh_token = t.refresh_token.clone();
            ms_expires_in = t.expires_in;
        }
        AuthEntry::McRefresh(access, _refresh, _exp) => {
            ms_access_token = access.to_string();
        }
        AuthEntry::MsAccess { access_token, refresh_token, expires_in } => {
            ms_access_token = access_token.to_string();
            ms_refresh_token = refresh_token.to_string();
            ms_expires_in = *expires_in;
        }
    }

    // Xbox Live
    let xbl_resp = util::http()
        .post(XBL_AUTH_ENDPOINT)
        .header("Accept", "application/json")
        .header("x-xbl-contract-version", "1")
        .json(&json!({
            "Properties": {
                "AuthMethod": "RPS",
                "SiteName": "user.auth.xboxlive.com",
                "RpsTicket": format!("d={}", ms_access_token)
            },
            "RelyingParty": "http://auth.xboxlive.com",
            "TokenType": "JWT"
        }))
        .send()
        .map_err(|e| {
            log::error!("XBL request failed: {}", e);
            ms_error_unknown()
        })?;
    if !xbl_resp.status().is_success() {
        log::error!("XBL auth HTTP {}", xbl_resp.status());
        return Err(ms_error_unknown());
    }
    let xbl: XboxToken = xbl_resp.json().map_err(|_| ms_error_unknown())?;

    // XSTS
    let xsts_resp = util::http()
        .post(XSTS_AUTH_ENDPOINT)
        .header("Accept", "application/json")
        .header("x-xbl-contract-version", "1")
        .json(&json!({
            "Properties": {
                "SandboxId": "RETAIL",
                "UserTokens": [xbl.token]
            },
            "RelyingParty": "rp://api.minecraftservices.com/",
            "TokenType": "JWT"
        }))
        .send()
        .map_err(|e| {
            log::error!("XSTS request failed: {}", e);
            ms_error_unknown()
        })?;
    if !xsts_resp.status().is_success() {
        return Err(xsts_error(xsts_resp));
    }
    let xsts: XboxToken = xsts_resp.json().map_err(|_| ms_error_unknown())?;
    let uhs = xsts
        .display_claims
        .xui
        .first()
        .map(|x| x.uhs.clone())
        .unwrap_or_default();

    // Minecraft token
    let mc_resp = util::http()
        .post(MC_AUTH_ENDPOINT)
        .json(&json!({
            "identityToken": format!("XBL3.0 x={};{}", uhs, xsts.token)
        }))
        .send()
        .map_err(|_| ms_error_unknown())?;
    if !mc_resp.status().is_success() {
        log::error!("MC auth HTTP {}", mc_resp.status());
        return Err(ms_error_unknown());
    }
    let mc_token: McToken = mc_resp.json().map_err(|_| ms_error_unknown())?;

    // Minecraft profile
    let profile_resp = util::http()
        .get(MC_PROFILE_ENDPOINT)
        .header("Authorization", format!("Bearer {}", mc_token.access_token))
        .send()
        .map_err(|_| ms_error_unknown())?;
    if !profile_resp.status().is_success() {
        let status = profile_resp.status();
        log::error!("MC profile HTTP {}", status);
        if status.as_u16() == 404 {
            return Err(AuthError::new("auth.microsoft.error.noProfileTitle", "auth.microsoft.error.noProfileDesc"));
        }
        return Err(ms_error_unknown());
    }
    let profile: McProfile = profile_resp.json().map_err(|_| ms_error_unknown())?;
    if profile.id.is_empty() || profile.name.is_empty() {
        return Err(AuthError::new("auth.microsoft.error.noProfileTitle", "auth.microsoft.error.noProfileDesc"));
    }

    Ok(MsAuthResult {
        ms_access_token,
        ms_refresh_token,
        ms_expires_in,
        mc_access_token: mc_token.access_token,
        mc_expires_in: mc_token.expires_in,
        profile_uuid: profile.id,
        profile_name: profile.name,
    })
}

fn calculate_expiry(now: i64, expires_in_s: i64) -> i64 {
    now + (expires_in_s - 10) * 1000
}

pub fn auth_add_microsoft_account(
    cfg: &mut Config,
    client_id: &str,
    auth_code: &str,
) -> Result<AuthAccount, AuthError> {
    let full = full_microsoft_auth_flow(client_id, AuthEntry::Code(auth_code))?;
    let now = now_ms();
    let mc_exp = calculate_expiry(now, full.mc_expires_in);
    let ms_exp = calculate_expiry(now, full.ms_expires_in);
    let acc = cfg
        .add_microsoft_auth_account(
            &full.profile_uuid,
            &full.mc_access_token,
            &full.profile_name,
            mc_exp,
            &full.ms_access_token,
            &full.ms_refresh_token,
            ms_exp,
        )
        .clone();
    Ok(acc)
}

pub fn auth_remove_microsoft_account(cfg: &mut Config, uuid: &str) -> bool {
    cfg.remove_auth_account(uuid)
}

pub fn validate_selected_microsoft(cfg: &mut Config) -> bool {
    let Some(current) = cfg.selected_account_obj().cloned() else {
        return true;
    };
    let now = now_ms();
    let mc_expired = now >= current.expires_at.unwrap_or(0);
    if !mc_expired {
        return true;
    }
    let ms_tokens = current.microsoft.clone().unwrap_or_default();
    let ms_expired = now >= ms_tokens.expires_at.unwrap_or(0);
    if ms_expired {
        // Refresh tokens are bound to the client id that issued them: try the
        // Helios id first, then the automatic-login (loopback) id.
        let refreshed = full_microsoft_auth_flow(
            DEFAULT_AZURE_CLIENT_ID,
            AuthEntry::MsRefresh(&ms_tokens.refresh_token),
        )
        .or_else(|_| {
            full_microsoft_auth_flow(
                LOOPBACK_CLIENT_ID,
                AuthEntry::MsRefresh(&ms_tokens.refresh_token),
            )
        });
        match refreshed {
            Ok(res) => {
                let ms_exp = calculate_expiry(now, res.ms_expires_in);
                let mc_exp = calculate_expiry(now, res.mc_expires_in);
                cfg.update_microsoft_auth_account(
                    &current.uuid,
                    &res.mc_access_token,
                    &res.ms_access_token,
                    &res.ms_refresh_token,
                    ms_exp,
                    mc_exp,
                );
                true
            }
            Err(e) => {
                log::warn!("Failed to refresh Microsoft account {}: {}", current.display_name, e.title);
                false
            }
        }
    } else {
        match full_microsoft_auth_flow(
            DEFAULT_AZURE_CLIENT_ID,
            AuthEntry::McRefresh(&ms_tokens.access_token, &ms_tokens.refresh_token, &ms_tokens.expires_at.unwrap_or(0).to_string()),
        ) {
            Ok(res) => {
                let mc_exp = calculate_expiry(now, res.mc_expires_in);
                cfg.update_microsoft_auth_account(
                    &current.uuid,
                    &res.mc_access_token,
                    &ms_tokens.access_token,
                    &ms_tokens.refresh_token,
                    ms_tokens.expires_at.unwrap_or(0),
                    mc_exp,
                );
                true
            }
            Err(e) => {
                log::warn!("Failed to refresh Minecraft token for {}: {}", current.display_name, e.title);
                false
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Mojang (legacy)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MojangErrorCode {
    MethodNotAllowed,
    NotFound,
    AccountMigrated,
    InvalidCredentials,
    RateLimit,
    InvalidToken,
    AccessTokenHasProfile,
    CredentialsMissing,
    InvalidSaltVersion,
    UnsupportedMediaType,
    Gone,
    Unreachable,
    NotPaid,
    Unknown,
}

impl MojangErrorCode {
    pub fn displayable(&self) -> AuthError {
        let base = "auth.mojang.error.";
        let (t, d) = match self {
            MojangErrorCode::MethodNotAllowed => ("methodNotAllowedTitle", "methodNotAllowedDesc"),
            MojangErrorCode::NotFound => ("notFoundTitle", "notFoundDesc"),
            MojangErrorCode::AccountMigrated => ("accountMigratedTitle", "accountMigratedDesc"),
            MojangErrorCode::InvalidCredentials => ("invalidCredentialsTitle", "invalidCredentialsDesc"),
            MojangErrorCode::RateLimit => ("tooManyAttemptsTitle", "tooManyAttemptsDesc"),
            MojangErrorCode::InvalidToken => ("invalidTokenTitle", "invalidTokenDesc"),
            MojangErrorCode::AccessTokenHasProfile => ("tokenHasProfileTitle", "tokenHasProfileDesc"),
            MojangErrorCode::CredentialsMissing => ("credentialsMissingTitle", "credentialsMissingDesc"),
            MojangErrorCode::InvalidSaltVersion => ("invalidSaltVersionTitle", "invalidSaltVersionDesc"),
            MojangErrorCode::UnsupportedMediaType => ("unsupportedMediaTypeTitle", "unsupportedMediaTypeDesc"),
            MojangErrorCode::Gone => ("accountGoneTitle", "accountGoneDesc"),
            MojangErrorCode::Unreachable => ("unreachableTitle", "unreachableDesc"),
            MojangErrorCode::NotPaid => ("gameNotPurchasedTitle", "gameNotPurchasedDesc"),
            MojangErrorCode::Unknown => ("unknownErrorTitle", "unknownErrorDesc"),
        };
        AuthError::new(&format!("{}{}", base, t), &format!("{}{}", base, d))
    }
}

#[derive(Clone, Debug)]
pub struct MojangSession {
    pub access_token: String,
    pub client_token: String,
    pub selected_profile: Option<McProfile>,
}

#[derive(Clone, Debug)]
pub struct MojangProfile {
    pub id: String,
    pub name: String,
}

fn map_mojang_http(status: u16, body: &Value) -> MojangErrorCode {
    match status {
        405 => MojangErrorCode::MethodNotAllowed,
        404 => MojangErrorCode::NotFound,
        403 => {
            let msg = body.get("errorMessage").and_then(|v| v.as_str()).unwrap_or("");
            if msg.to_ascii_lowercase().contains("migrated") {
                MojangErrorCode::AccountMigrated
            } else if msg.to_ascii_lowercase().contains("too many") {
                MojangErrorCode::RateLimit
            } else if msg.to_ascii_lowercase().contains("invalid token") {
                MojangErrorCode::InvalidToken
            } else {
                MojangErrorCode::InvalidCredentials
            }
        }
        429 => MojangErrorCode::RateLimit,
        400 => {
            let msg = body.get("errorMessage").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
            if msg.contains("invalid salt version") {
                MojangErrorCode::InvalidSaltVersion
            } else if msg.contains("access token already has a profile") {
                MojangErrorCode::AccessTokenHasProfile
            } else {
                MojangErrorCode::CredentialsMissing
            }
        }
        415 => MojangErrorCode::UnsupportedMediaType,
        410 => MojangErrorCode::Gone,
        _ => {
            let msg = body.get("errorMessage").and_then(|v| v.as_str()).unwrap_or("").to_ascii_lowercase();
            if msg.contains("migrated") {
                MojangErrorCode::AccountMigrated
            } else if msg.contains("invalid credentials") {
                MojangErrorCode::InvalidCredentials
            } else if msg.contains("too many") {
                MojangErrorCode::RateLimit
            } else if msg.contains("invalid token") {
                MojangErrorCode::InvalidToken
            } else if msg.contains("not paid") || msg.contains("not purchased") {
                MojangErrorCode::NotPaid
            } else {
                MojangErrorCode::Unknown
            }
        }
    }
}

fn mojang_post(endpoint: &str, payload: Value) -> Result<Value, MojangErrorCode> {
    let url = format!("{}{}", MOJANG_AUTH_ENDPOINT, endpoint);
    let resp = util::http()
        .post(&url)
        .json(&payload)
        .send()
        .map_err(|e| {
            log::warn!("Mojang request {} failed: {}", endpoint, e);
            MojangErrorCode::Unreachable
        })?;
    let status = resp.status();
    let body: Value = resp.json().unwrap_or_else(|_| json!({}));
    if status.is_success() {
        Ok(body)
    } else {
        log::warn!("Mojang {} HTTP {}: {}", endpoint, status, body);
        Err(map_mojang_http(status.as_u16(), &body))
    }
}

pub fn mojang_authenticate(username: &str, password: &str, client_token: &str) -> Result<MojangSession, MojangErrorCode> {
    let body = mojang_post(
        "/authenticate",
        json!({
            "agent": { "name": "Minecraft", "version": 1 },
            "username": username,
            "password": password,
            "clientToken": client_token,
            "requestUser": true
        }),
    )?;
    let access_token = body.get("accessToken").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let client_tok = body
        .get("clientToken")
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
        .unwrap_or_else(|| client_token.to_string());
    let selected_profile = body.get("selectedProfile").and_then(|p| {
        if p.is_null() {
            None
        } else {
            Some(McProfile {
                id: p.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                name: p.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
            })
        }
    });
    Ok(MojangSession {
        access_token,
        client_token: client_tok,
        selected_profile,
    })
}

pub fn mojang_validate(access_token: &str, client_token: &str) -> bool {
    matches!(
        mojang_post(
            "/validate",
            json!({ "accessToken": access_token, "clientToken": client_token })
        ),
        Ok(_)
    )
}

pub fn mojang_refresh(access_token: &str, client_token: &str) -> Result<MojangSession, MojangErrorCode> {
    let body = mojang_post(
        "/refresh",
        json!({
            "accessToken": access_token,
            "clientToken": client_token,
            "requestUser": true
        }),
    )?;
    Ok(MojangSession {
        access_token: body.get("accessToken").and_then(|v| v.as_str()).unwrap_or("").to_string(),
        client_token: body
            .get("clientToken")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| client_token.to_string()),
        selected_profile: None,
    })
}

pub fn mojang_invalidate(access_token: &str, client_token: &str) -> bool {
    matches!(
        mojang_post(
            "/invalidate",
            json!({ "accessToken": access_token, "clientToken": client_token })
        ),
        Ok(_)
    )
}

// ---------------------------------------------------------------------------
// AuthManager equivalents
// ---------------------------------------------------------------------------

pub fn auth_add_mojang_account(
    cfg: &mut Config,
    username: &str,
    password: &str,
) -> Result<AuthAccount, AuthError> {
    let client_token = cfg.get_or_create_client_token();
    match mojang_authenticate(username, password, &client_token) {
        Ok(session) => {
            if let Some(profile) = session.selected_profile {
                let acc = cfg
                    .add_mojang_auth_account(&profile.id, &session.access_token, username, &profile.name)
                    .clone();
                if cfg.client_token.is_none() {
                    cfg.client_token = Some(session.client_token.clone());
                }
                Ok(acc)
            } else {
                Err(MojangErrorCode::NotPaid.displayable())
            }
        }
        Err(code) => Err(code.displayable()),
    }
}

pub fn auth_remove_mojang_account(cfg: &mut Config, uuid: &str) -> bool {
    let Some(acc) = cfg.get_auth_account(uuid).cloned() else {
        return false;
    };
    let client_token = cfg.get_client_token().unwrap_or_default();
    if mojang_invalidate(&acc.access_token, &client_token) {
        cfg.remove_auth_account(uuid)
    } else {
        log::error!("Error while removing Mojang account: invalidate failed.");
        false
    }
}

pub fn validate_selected_mojang(cfg: &mut Config) -> bool {
    let Some(current) = cfg.selected_account_obj().cloned() else {
        return true;
    };
    let client_token = cfg.get_client_token().unwrap_or_default();
    if mojang_validate(&current.access_token, &client_token) {
        return true;
    }
    match mojang_refresh(&current.access_token, &client_token) {
        Ok(session) => {
            cfg.update_mojang_auth_account(&current.uuid, &session.access_token);
            true
        }
        Err(code) => {
            log::warn!("Error while validating selected profile: {:?}", code);
            false
        }
    }
}

pub fn validate_selected_account(cfg: &mut Config) -> bool {
    let Some(current) = cfg.selected_account_obj().cloned() else {
        return true;
    };
    if current.is_offline() {
        true
    } else if current.is_microsoft() {
        validate_selected_microsoft(cfg)
    } else {
        validate_selected_mojang(cfg)
    }
}

/// Creates (or refreshes) a local offline account. Returns the account UUID.
pub fn add_offline_account(cfg: &mut Config, username: &str) -> String {
    let name = username.trim();
    let uuid = util::offline_uuid(name);
    cfg.add_offline_auth_account(&uuid, name);
    uuid
}

/// Validates an offline username: 3-16 characters, letters, digits, underscore.
pub fn is_valid_offline_username(name: &str) -> bool {
    let n = name.trim();
    (3..=16).contains(&n.len()) && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod loopback_tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn loopback_login_receives_code() {
        let login = ms_start_loopback_login(LOOPBACK_CLIENT_ID).expect("start");
        assert!(login.url.contains("redirect_uri=http%3A%2F%2F127.0.0.1%3A"));
        assert!(login.url.contains("client_id=c36a9fb6-4f2a-41ff-90bd-ae7cc92031eb"));
        let state = login.state.clone();
        let port: u16 = login
            .redirect_uri
            .trim_start_matches("http://127.0.0.1:")
            .trim_end_matches('/')
            .parse()
            .unwrap();
        let t = std::thread::spawn(move || {
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
            let req = format!(
                "GET /?code=abc123&state={} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
                state
            );
            s.write_all(req.as_bytes()).unwrap();
            let mut resp = String::new();
            s.read_to_string(&mut resp).unwrap();
            resp
        });
        let (code, ruri) = login
            .wait(std::time::Duration::from_secs(5), &|| false)
            .expect("code");
        assert_eq!(code, "abc123");
        assert!(ruri.starts_with("http://127.0.0.1:"));
        let resp = t.join().unwrap();
        assert!(resp.starts_with("HTTP/1.1 200"));
    }

    #[test]
    fn loopback_login_ignores_bad_state_and_cancels() {
        let login = ms_start_loopback_login(LOOPBACK_CLIENT_ID).expect("start");
        let port: u16 = login
            .redirect_uri
            .trim_start_matches("http://127.0.0.1:")
            .trim_end_matches('/')
            .parse()
            .unwrap();
        std::thread::spawn(move || {
            let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connect");
            let req = "GET /?code=abc123&state=wrong HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n";
            let _ = s.write_all(req.as_bytes());
        });
        assert!(login.wait(std::time::Duration::from_secs(5), &|| false).is_err());
        let login2 = ms_start_loopback_login(LOOPBACK_CLIENT_ID).expect("start");
        assert!(login2.wait(std::time::Duration::from_secs(5), &|| true).is_err());
    }
}
