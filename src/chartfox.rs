//! ChartFox (https://chartfox.org) chart provider.
//!
//! ChartFox's public API is OAuth2 with PKCE. The user signs in with their own
//! ChartFox account in the browser, ChartFox redirects back to a one-shot
//! listener on 127.0.0.1, and we trade the code for a token. Every call after
//! that carries the bearer token.
//!
//! WILCO needs a ChartFox client ID to do any of this. Request one at
//! <https://chartfox.org/developers>, then either build with
//! `WILCO_CHARTFOX_CLIENT_ID=... cargo build --release` or paste it into the
//! Charts tab. Register the redirect URI as `http://127.0.0.1:<port>/callback`
//! with the port shown in the Charts tab (47219 unless changed).
//!
//! House rules that come with the API, which this module keeps:
//! - every request starts from something the user did;
//! - the chart's `source_url` (a link to the original publisher, sometimes
//!   with that publisher's key in it) is never read or followed;
//! - ChartFox and the chart's source are credited wherever a chart shows.

use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::georef::GeoRef;

pub const API: &str = "https://api.chartfox.org";
pub const CREDIT: &str = "Chart data powered by ChartFox";
pub const DEVELOPERS_URL: &str = "https://chartfox.org/developers";
pub const DEFAULT_REDIRECT_PORT: u16 = 47219;
const SCOPES: &str = "airports:view charts:index charts:view charts:files charts:geos";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);

/// Baked in at build time for release binaries. Empty means the user has to
/// paste their own.
pub fn builtin_client_id() -> &'static str {
    option_env!("WILCO_CHARTFOX_CLIENT_ID").unwrap_or("")
}

// ---------------------------------------------------------------------------
// Tokens

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Token {
    pub access: String,
    #[serde(default)]
    pub refresh: String,
    /// Unix seconds. Zero when ChartFox did not say.
    #[serde(default)]
    pub expires_at: u64,
}

impl Token {
    pub fn is_present(&self) -> bool {
        !self.access.is_empty()
    }

    fn expired(&self) -> bool {
        self.expires_at != 0 && now_secs() + 60 >= self.expires_at
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn token_path() -> PathBuf {
    crate::config::config_path()
        .parent()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join("chartfox_token.json")
}

pub fn load_token() -> Option<Token> {
    let raw = std::fs::read_to_string(token_path()).ok()?;
    serde_json::from_str::<Token>(&raw)
        .ok()
        .filter(Token::is_present)
}

pub fn store_token(token: &Token) -> Result<(), String> {
    let path = token_path();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string(token).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| format!("{}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

pub fn forget_token() {
    let _ = std::fs::remove_file(token_path());
}

// ---------------------------------------------------------------------------
// Sign-in

fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}/callback")
}

fn random_url_safe(bytes: usize) -> Result<String, String> {
    let mut out = vec![0u8; bytes];
    getrandom::fill(&mut out).map_err(|e| format!("No randomness available: {e}"))?;
    Ok(base64_url(&out))
}

fn base64_url(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(data.len() * 4 / 3 + 3);
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        let chars = [(n >> 18) & 63, (n >> 12) & 63, (n >> 6) & 63, n & 63];
        for &c in chars.iter().take(chunk.len() + 1) {
            out.push(ALPHABET[c as usize] as char);
        }
    }
    out
}

fn sha256(data: &[u8]) -> [u8; 32] {
    // Small, dependency-free SHA-256 for the PKCE challenge.
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[4 * i],
                block[4 * i + 1],
                block[4 * i + 2],
                block[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let mut v = h;
        for i in 0..64 {
            let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
            let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
            let t1 = v[7]
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
            let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
            let t2 = s0.wrapping_add(maj);
            v[7] = v[6];
            v[6] = v[5];
            v[5] = v[4];
            v[4] = v[3].wrapping_add(t1);
            v[3] = v[2];
            v[2] = v[1];
            v[1] = v[0];
            v[0] = t1.wrapping_add(t2);
        }
        for i in 0..8 {
            h[i] = h[i].wrapping_add(v[i]);
        }
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Opens the browser on ChartFox's sign-in page, waits for the redirect and
/// returns a fresh token. Times out after five minutes.
pub async fn sign_in(client_id: String, port: u16) -> Result<Token, String> {
    let client_id = client_id.trim().to_string();
    if client_id.is_empty() {
        return Err("No ChartFox client ID set.".into());
    }

    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|e| {
            format!("Port {port} is busy ({e}). Close whatever uses it, or pick another port.")
        })?;

    let verifier = random_url_safe(48)?;
    let challenge = base64_url(&sha256(verifier.as_bytes()));
    let state = random_url_safe(12)?;
    let redirect = redirect_uri(port);

    let url = format!(
        "{API}/oauth/authorize?response_type=code&client_id={}&redirect_uri={}&scope={}&state={}&code_challenge={}&code_challenge_method=S256",
        url_encode(&client_id),
        url_encode(&redirect),
        url_encode(SCOPES),
        url_encode(&state),
        url_encode(&challenge),
    );
    open::that_detached(&url).map_err(|e| format!("Could not open the browser: {e}"))?;

    let code = tokio::time::timeout(LOGIN_TIMEOUT, wait_for_code(&listener, &state))
        .await
        .map_err(|_| "Sign-in timed out. Try again.".to_string())??;

    let form = [
        ("grant_type", "authorization_code"),
        ("client_id", client_id.as_str()),
        ("redirect_uri", redirect.as_str()),
        ("code", code.as_str()),
        ("code_verifier", verifier.as_str()),
    ];
    let token = request_token(&form, None).await?;
    store_token(&token)?;
    Ok(token)
}

async fn wait_for_code(listener: &tokio::net::TcpListener, state: &str) -> Result<String, String> {
    loop {
        let (mut stream, _) = listener.accept().await.map_err(|e| e.to_string())?;
        let mut buf = vec![0u8; 8192];
        let n = stream.read(&mut buf).await.unwrap_or(0);
        let head = String::from_utf8_lossy(&buf[..n]);
        let target = head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .unwrap_or("");

        // Browsers also ask for /favicon.ico. Ignore anything else.
        if !target.starts_with("/callback") {
            let _ = stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
            continue;
        }

        let params = parse_query(target);
        let get = |key: &str| {
            params
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
        };

        let (ok, page) = match (get("state"), get("code"), get("error")) {
            (_, _, Some(error)) => (
                Err(format!("ChartFox refused the sign-in: {error}")),
                "Sign-in was cancelled. You can close this tab.",
            ),
            (Some(s), Some(code), None) if s == state => (
                Ok(code),
                "Signed in to ChartFox. You can close this tab and go back to wilco.",
            ),
            _ => (
                Err("The sign-in answer did not match. Try again.".to_string()),
                "Something did not match. Go back to wilco and try again.",
            ),
        };
        let body = format!(
            "<!doctype html><meta charset=utf-8><title>wilco</title><body style=\"font:16px 'B612',system-ui,sans-serif;background:#0a0f14;color:#dce6f0;display:grid;place-items:center;height:100vh;margin:0\"><p>{page}</p>"
        );
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(response.as_bytes()).await;
        let _ = stream.shutdown().await;
        return ok;
    }
}

fn parse_query(target: &str) -> Vec<(String, String)> {
    let Some((_, query)) = target.split_once('?') else {
        return Vec::new();
    };
    query
        .split('&')
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (url_decode(k), url_decode(v))
        })
        .collect()
}

fn url_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let decoded = if bytes[i] == b'%' && i + 2 < bytes.len() {
            std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|hex| u8::from_str_radix(hex, 16).ok())
        } else {
            None
        };
        match (bytes[i], decoded) {
            (_, Some(b)) => {
                out.push(b);
                i += 2;
            }
            (b'+', None) => out.push(b' '),
            (b, None) => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn request_token(form: &[(&str, &str)], keep_refresh: Option<&str>) -> Result<Token, String> {
    let response = http()
        .post(format!("{API}/oauth/token"))
        .header("Accept", "application/json")
        .form(form)
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let status = response.status();
    let body: Value = response.json().await.map_err(|e| e.to_string())?;
    if !status.is_success() {
        let reason = body
            .get("error_description")
            .or_else(|| body.get("message"))
            .and_then(Value::as_str)
            .unwrap_or("unknown error");
        return Err(format!(
            "ChartFox token request failed ({status}): {reason}"
        ));
    }
    let access = str_of(&body, "access_token").ok_or("ChartFox sent no access token.")?;
    let refresh = str_of(&body, "refresh_token")
        .or_else(|| keep_refresh.map(str::to_string))
        .unwrap_or_default();
    let expires_at = body
        .get("expires_in")
        .and_then(Value::as_u64)
        .map(|s| now_secs() + s)
        .unwrap_or(0);
    Ok(Token {
        access,
        refresh,
        expires_at,
    })
}

async fn refresh(client_id: &str, token: &Token) -> Result<Token, String> {
    if token.refresh.is_empty() {
        return Err(SIGN_IN_AGAIN.into());
    }
    let form = [
        ("grant_type", "refresh_token"),
        ("client_id", client_id),
        ("refresh_token", token.refresh.as_str()),
    ];
    let fresh = request_token(&form, Some(&token.refresh))
        .await
        .map_err(|_| SIGN_IN_AGAIN.to_string())?;
    store_token(&fresh)?;
    Ok(fresh)
}

pub const SIGN_IN_AGAIN: &str = "Your ChartFox session ended. Sign in again.";

// ---------------------------------------------------------------------------
// API

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(concat!("wilco/", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(60))
        .build()
        .unwrap_or_default()
}

/// A GET against the API that refreshes the token once on 401/403. Returns
/// the token actually used so the caller can keep it.
async fn get_json(client_id: &str, token: Token, path: &str) -> Result<(Value, Token), String> {
    let mut token = token;
    if token.expired() {
        token = refresh(client_id, &token).await?;
    }
    for attempt in 0..2 {
        let response = http()
            .get(format!("{API}{path}"))
            .bearer_auth(&token.access)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let status = response.status();
        if (status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN)
            && attempt == 0
        {
            token = refresh(client_id, &token).await?;
            continue;
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err("ChartFox has nothing for that.".into());
        }
        if !status.is_success() {
            return Err(format!("ChartFox answered {status}."));
        }
        let value = response.json::<Value>().await.map_err(|e| e.to_string())?;
        return Ok((value, token));
    }
    Err(SIGN_IN_AGAIN.into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    Ground,
    Departure,
    Arrival,
    Approach,
    Reference,
    Other,
}

impl Category {
    pub const ORDER: [Category; 6] = [
        Category::Ground,
        Category::Departure,
        Category::Arrival,
        Category::Approach,
        Category::Reference,
        Category::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Category::Ground => "Airport & ground",
            Category::Departure => "Departures (SID)",
            Category::Arrival => "Arrivals (STAR)",
            Category::Approach => "Approaches",
            Category::Reference => "Reference",
            Category::Other => "Other",
        }
    }

    /// Fits a filter tab.
    pub fn short(self) -> &'static str {
        match self {
            Category::Ground => "GND",
            Category::Departure => "SID",
            Category::Arrival => "STAR",
            Category::Approach => "APP",
            Category::Reference => "REF",
            Category::Other => "ETC",
        }
    }

    /// ChartFox's numeric chart types: 1 General, 2 Textual, 3 GroundLayout,
    /// 4 SID, 5 STAR, 6 Approach, 7 Transition, 99 Briefing.
    fn from_value(json: &Value) -> Self {
        if let Some(n) = json.get("type").and_then(Value::as_i64) {
            return match n {
                3 => Category::Ground,
                4 => Category::Departure,
                5 => Category::Arrival,
                6 | 7 => Category::Approach,
                1 | 2 | 99 => Category::Reference,
                _ => Category::Other,
            };
        }
        let key = json
            .get("type_key")
            .or_else(|| json.get("type"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        match key.as_str() {
            k if k.contains("ground") => Category::Ground,
            k if k.contains("sid") || k.contains("depart") => Category::Departure,
            k if k.contains("star") || k.contains("arriv") => Category::Arrival,
            k if k.contains("approach") || k.contains("transition") => Category::Approach,
            k if k.contains("general") || k.contains("text") || k.contains("brief") => {
                Category::Reference
            }
            _ => Category::Other,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ChartEntry {
    pub id: String,
    pub name: String,
    pub code: String,
    pub category: Category,
    pub georeferenced: bool,
    /// Approaches only: "27L", or "27L/27R" when one chart serves both.
    pub runway: Option<String>,
    /// Everything a search can hit, already through `search_text`.
    haystack: String,
}

impl ChartEntry {
    pub fn new(
        id: String,
        name: String,
        code: String,
        category: Category,
        georeferenced: bool,
    ) -> Self {
        let runway = (category == Category::Approach)
            .then(|| runway_of(&name))
            .flatten();
        let haystack = search_text(&format!(
            "{name} {code} {} {} {}",
            runway.as_deref().unwrap_or(""),
            category.label(),
            category.short(),
        ));
        Self {
            id,
            name,
            code,
            category,
            georeferenced,
            runway,
            haystack,
        }
    }

    /// True when every word of `query` appears somewhere in the chart's name,
    /// code, runway or category.
    pub fn matches(&self, query: &str) -> bool {
        query.split_whitespace().all(|word| {
            let word = search_text(word);
            // "9L" must not hit "19L".
            let number = word.starts_with(|c: char| c.is_ascii_digit());
            word.is_empty()
                || self.haystack.match_indices(&word).any(|(at, _)| {
                    !number || !self.haystack[..at].ends_with(|c: char| c.is_ascii_digit())
                })
        })
    }

    /// True when `word`, already through `search_text`, is a whole word of
    /// the chart's searchable text.
    fn has_word(&self, word: &str) -> bool {
        !word.is_empty() && self.haystack.split(' ').any(|w| w == word)
    }
}

/// Folds case, punctuation, spacing and leading zeros so "RWY09L", "rwy 9l"
/// and "RWY 09L" all read the same.
fn search_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + 4);
    let mut chars = raw.chars().flat_map(char::to_lowercase).peekable();
    while let Some(c) = chars.next() {
        let last = out.chars().last();
        let in_number = last.is_some_and(|l| l.is_ascii_digit());
        if !c.is_alphanumeric() {
            if last.is_some_and(|l| l != ' ') {
                out.push(' ');
            }
            continue;
        }
        if c.is_ascii_digit() && !in_number {
            if c == '0' && chars.peek().is_some_and(char::is_ascii_digit) {
                continue;
            }
            if last.is_some_and(|l| l != ' ') {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out.truncate(out.trim_end().len());
    out
}

/// The runway an approach chart's name talks about. A number after "RWY"
/// wins; otherwise a designator with a side ("ILS 27L"), then the last bare
/// two-digit one ("VOR 27").
fn runway_of(name: &str) -> Option<String> {
    use regex::Regex;
    use std::sync::LazyLock;
    static PATTERNS: LazyLock<[Regex; 3]> = LazyLock::new(|| {
        let more =
            r"(?:\s*(?:/|&|\bAND\b|\bOR\b)\s*(?:(?:3[0-6]|[12][0-9]|0?[1-9])[LRC]?|[LRC])\b)*";
        [
            format!(
                r"(?i)\b(?:RWYS?|RUNWAYS?)[\s.:_-]*((?:3[0-6]|[12][0-9]|0?[1-9])[LRC]?\b{more})"
            ),
            format!(r"(?i)\b((?:3[0-6]|[12][0-9]|0?[1-9])[LRC]\b{more})"),
            format!(r"(?i)\b((?:3[0-6]|[12][0-9]|0[1-9])\b{more})"),
        ]
        .map(|p| Regex::new(&p).expect("runway pattern"))
    });
    static PART: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)([0-9]{1,2})([LRC]?)\b|\b([LRC])\b").expect("runway part pattern")
    });

    let found = PATTERNS
        .iter()
        .find_map(|p| p.captures_iter(name).last())?
        .get(1)?
        .as_str();
    let mut number = 0u32;
    let mut out: Vec<String> = Vec::new();
    for part in PART.captures_iter(found) {
        if let Some(n) = part.get(1) {
            number = n.as_str().parse().ok()?;
        }
        let side = part
            .get(2)
            .or_else(|| part.get(3))
            .map_or("", |m| m.as_str());
        let runway = format!("{number:02}{}", side.to_ascii_uppercase());
        if !out.contains(&runway) {
            out.push(runway);
        }
    }
    Some(out.join("/"))
}

/// Category first, then approaches by runway, then name. Approaches without
/// a recognisable runway go last in their group.
pub fn sort_charts(charts: &mut [ChartEntry]) {
    charts.sort_by_cached_key(|c| {
        (
            c.category,
            c.runway.is_none(),
            c.runway.clone(),
            natural_key(&c.name),
        )
    });
}

/// The chart for a flight plan's SID or STAR, e.g. "BPK7F" off runway "27R".
///
/// Charts name procedures every which way: "SID BPK 7F, 7G", "BPK 7F/7G
/// RWY 27R", "TRUKN TWO (RNAV)". The waypoint part of the ident (or the
/// "7F" designator on its own) has to appear; the designator, its number
/// spelled out, and the runway each make a chart a better pick. Ties go to
/// the first chart in list order.
pub fn procedure_chart<'a>(
    charts: &'a [ChartEntry],
    category: Category,
    ident: &str,
    runway: &str,
) -> Option<&'a ChartEntry> {
    const WORDS: [&str; 10] = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    let ident = ident.trim().to_ascii_uppercase();
    let split = ident.find(|c: char| c.is_ascii_digit())?;
    let (base, rest) = ident.split_at(split);
    if base.len() < 2 || !base.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let base = search_text(base);
    let designator = search_text(rest);
    let number = rest.chars().next()?.to_digit(10)? as usize;
    let spelled = WORDS[number];
    let runway = search_text(runway.trim_start_matches(|c: char| !c.is_ascii_digit()));

    charts
        .iter()
        .filter(|c| c.category == category)
        .filter_map(|c| {
            let named = c.has_word(&base);
            let exact = c.has_word(&designator);
            // A bare "2" could be anything; "7F" on its own is telling.
            let telling = exact && designator.contains(|c: char| c.is_ascii_alphabetic());
            if !named && !telling {
                return None;
            }
            let score = 4 * named as u8
                + 3 * exact as u8
                + (!exact && c.has_word(spelled)) as u8
                + (!runway.is_empty() && c.has_word(&runway)) as u8;
            Some((score, c))
        })
        // max_by_key keeps the last of equals; reverse so the first wins.
        .rev()
        .max_by_key(|(score, _)| *score)
        .map(|(_, c)| c)
}

/// ChartFox passes some source credits through HTML-escaped (`&#169; NATS`).
/// Decodes numeric entities and the few named ones that show up in credits.
fn decode_entities(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let decoded = tail.find(';').filter(|&end| end <= 10).and_then(|end| {
            let name = &tail[1..end];
            let ch = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                "copy" => Some('©'),
                _ => name
                    .strip_prefix("#x")
                    .or_else(|| name.strip_prefix("#X"))
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .or_else(|| name.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                    .and_then(char::from_u32),
            };
            ch.map(|c| (c, end))
        });
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn str_of(json: &Value, key: &str) -> Option<String> {
    match json.get(key)? {
        Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn entry_from(json: &Value) -> Option<ChartEntry> {
    Some(ChartEntry::new(
        str_of(json, "id")?,
        str_of(json, "name").unwrap_or_else(|| "Unnamed chart".into()),
        str_of(json, "code").unwrap_or_default(),
        Category::from_value(json),
        json.get("has_georeferences")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    ))
}

#[derive(Debug, Clone)]
pub struct ChartList {
    pub icao: String,
    pub charts: Vec<ChartEntry>,
    pub token: Token,
}

pub async fn list_charts(
    client_id: String,
    token: Token,
    icao: String,
) -> Result<ChartList, String> {
    let icao = icao.trim().to_ascii_uppercase();
    if icao.len() < 3 || icao.len() > 4 || !icao.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(format!("\"{icao}\" is not an airport code."));
    }
    let mut token = token;
    let mut charts = Vec::new();
    let mut page = 1u32;
    loop {
        let (body, used) = get_json(
            &client_id,
            token,
            &format!("/v2/airports/{icao}/charts?page={page}"),
        )
        .await?;
        token = used;
        match body.get("data") {
            Some(Value::Array(items)) => charts.extend(items.iter().filter_map(entry_from)),
            // The grouped endpoint shape, should ChartFox ever answer with it.
            Some(Value::Object(groups)) => {
                for group in groups.values() {
                    if let Value::Array(items) = group {
                        charts.extend(items.iter().filter_map(entry_from));
                    }
                }
            }
            _ => {}
        }
        let meta = body.get("meta").unwrap_or(&body);
        let current = meta
            .get("current_page")
            .and_then(Value::as_u64)
            .unwrap_or(1);
        let last = meta.get("last_page").and_then(Value::as_u64).unwrap_or(1);
        if current >= last || page >= 40 {
            break;
        }
        page += 1;
    }
    sort_charts(&mut charts);
    Ok(ChartList {
        icao,
        charts,
        token,
    })
}

/// "RNP Z 27L" sorts before "RNP Z 9R" by number, not by text.
fn natural_key(name: &str) -> Vec<(u8, u64, String)> {
    let mut out = Vec::new();
    let mut digits = String::new();
    let mut letters = String::new();
    for ch in name.chars() {
        if ch.is_ascii_digit() {
            if !letters.is_empty() {
                out.push((1, 0, std::mem::take(&mut letters).to_ascii_lowercase()));
            }
            digits.push(ch);
        } else {
            if !digits.is_empty() {
                out.push((0, digits.parse().unwrap_or(0), String::new()));
                digits.clear();
            }
            letters.push(ch);
        }
    }
    if !digits.is_empty() {
        out.push((0, digits.parse().unwrap_or(0), String::new()));
    }
    if !letters.is_empty() {
        out.push((1, 0, letters.to_ascii_lowercase()));
    }
    out
}

/// A chart ready to show: pixels plus whatever placement data it has.
#[derive(Clone)]
pub struct LoadedChart {
    pub id: String,
    pub name: String,
    pub source: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub georef: Option<GeoRef>,
}

impl std::fmt::Debug for LoadedChart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadedChart")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("size", &(self.width, self.height))
            .field("georef", &self.georef)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub struct ChartLoad {
    pub chart: LoadedChart,
    pub token: Token,
}

/// Longest side we rasterize a PDF page to. Big enough to read taxiway
/// labels zoomed in, small enough to stay under ~40 MB of RGBA.
const RENDER_LONG_SIDE: f32 = 3200.0;

pub async fn load_chart(
    client_id: String,
    token: Token,
    entry: ChartEntry,
) -> Result<ChartLoad, String> {
    let (detail, token) = get_json(
        &client_id,
        token,
        &format!("/v2/charts/{}", url_encode(&entry.id)),
    )
    .await?;
    let detail = detail
        .get("data")
        .filter(|d| d.is_object())
        .unwrap_or(&detail)
        .clone();

    // Prefer ChartFox's own hosted copy. Never touch `source_url`.
    let file_url = detail
        .get("files")
        .and_then(Value::as_array)
        .and_then(|files| {
            files
                .iter()
                .filter_map(|f| str_of(f, "url"))
                .find(|u| u.starts_with("https://"))
        })
        .or_else(|| str_of(&detail, "url").filter(|u| u.starts_with("https://")))
        .ok_or("ChartFox has no downloadable copy of this chart.")?;

    let georefs: Vec<GeoRef> = detail
        .get("georefs")
        .cloned()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();

    let source = detail
        .get("source")
        .and_then(|s| str_of(s, "copyright_statement_short").or_else(|| str_of(s, "display_name")))
        .map(|s| decode_entities(&s))
        .unwrap_or_default();

    let bytes = http()
        .get(&file_url)
        .bearer_auth(&token.access)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?
        .bytes()
        .await
        .map_err(|e| e.to_string())?
        .to_vec();

    // ChartFox numbers georef pages from 1 (a single-page chart says page 1).
    let page = georefs.first().map(|g| g.page).unwrap_or(1);
    let index = page.saturating_sub(1);
    let (width, height, rgba) = tokio::task::spawn_blocking(move || rasterize(bytes, index))
        .await
        .map_err(|e| e.to_string())??;

    Ok(ChartLoad {
        chart: LoadedChart {
            id: entry.id,
            name: entry.name,
            source,
            width,
            height,
            rgba,
            georef: crate::georef::for_page(&georefs, page),
        },
        token,
    })
}

/// PDF or raster image to straight RGBA.
pub fn rasterize(bytes: Vec<u8>, page: u32) -> Result<(u32, u32, Vec<u8>), String> {
    if bytes.starts_with(b"%PDF") {
        return rasterize_pdf(bytes, page);
    }
    let image = image::load_from_memory(&bytes)
        .map_err(|e| format!("Unsupported chart file: {e}"))?
        .to_rgba8();
    Ok((image.width(), image.height(), image.into_raw()))
}

fn rasterize_pdf(bytes: Vec<u8>, page_index: u32) -> Result<(u32, u32, Vec<u8>), String> {
    use hayro::hayro_interpret::InterpreterSettings;
    use hayro::hayro_syntax::Pdf;
    use hayro::vello_cpu::color::palette::css::WHITE;
    use hayro::vello_cpu::peniko::ImageAlphaType;
    use hayro::{PixmapSettings, RenderCache, RenderSettings};

    let pdf = Pdf::new(bytes).map_err(|e| format!("Could not read the chart PDF: {e:?}"))?;
    let pages = pdf.pages();
    let page = pages
        .get(page_index as usize)
        .or_else(|| pages.first())
        .ok_or("The chart PDF has no pages.")?;

    let (w, h) = page.render_dimensions();
    if w <= 0.0 || h <= 0.0 {
        return Err("The chart PDF page has no size.".into());
    }
    let scale = (RENDER_LONG_SIDE / w.max(h)).min(8.0);
    let settings = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
    };
    let cache = RenderCache::new();
    let pixmap = hayro::render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &settings,
    );
    let (pw, ph) = (pixmap.width() as u32, pixmap.height() as u32);
    Ok((pw, ph, pixmap.take_rgba8(ImageAlphaType::Alpha)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedure_finds_its_chart() {
        use Category::*;
        let entry = |id: &str, name: &str, category| {
            ChartEntry::new(id.into(), name.into(), String::new(), category, false)
        };
        let charts = vec![
            entry("1", "SID BPK 7F, 7G", Departure),
            entry("2", "SID CPT 3F, 3G", Departure),
            entry("3", "SID DET 2F RWY 27R", Departure),
            entry("4", "SID DET 2J RWY 09L", Departure),
            entry("5", "TRUKN TWO (RNAV)", Departure),
            entry("6", "STAR BIG 2E", Arrival),
            entry("7", "ILS RWY 27R", Approach),
        ];
        let pick =
            |cat, ident, rwy| procedure_chart(&charts, cat, ident, rwy).map(|c| c.id.as_str());
        assert_eq!(pick(Departure, "BPK7F", "27R"), Some("1"));
        assert_eq!(pick(Departure, "CPT3G", "—"), Some("2"));
        assert_eq!(pick(Departure, "DET2J", "09L"), Some("4"));
        assert_eq!(pick(Departure, "DET2F", "27R"), Some("3"));
        assert_eq!(pick(Departure, "TRUKN2", "28L"), Some("5"));
        assert_eq!(pick(Arrival, "BIG2E", "27R"), Some("6"));
        // Wrong category, unknown procedure, or no procedure at all.
        assert_eq!(pick(Arrival, "BPK7F", "27R"), None);
        assert_eq!(pick(Departure, "LAM3A", "27R"), None);
        assert_eq!(pick(Departure, "—", "27R"), None);
        assert_eq!(pick(Arrival, "NONE", "27R"), None);
    }

    #[test]
    fn credits_lose_html_escapes() {
        assert_eq!(decode_entities("&#169; NATS"), "© NATS");
        assert_eq!(decode_entities("&copy; A &amp; B &#xA9;"), "© A & B ©");
        assert_eq!(decode_entities("R&D; 5 & 6 &bogus;"), "R&D; 5 & 6 &bogus;");
    }

    #[test]
    fn sha256_matches_known_vectors() {
        let hex = |d: [u8; 32]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(
            hex(sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn pkce_challenge_matches_rfc7636_example() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(
            base64_url(&sha256(verifier.as_bytes())),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn query_parsing() {
        let q = parse_query("/callback?code=a%2Bb&state=x+y&empty");
        assert_eq!(q[0], ("code".into(), "a+b".into()));
        assert_eq!(q[1], ("state".into(), "x y".into()));
        assert_eq!(q[2], ("empty".into(), "".into()));
    }

    #[test]
    fn categories_from_both_shapes() {
        let numeric: Value = serde_json::json!({"id": "1", "type": 6});
        assert_eq!(Category::from_value(&numeric), Category::Approach);
        let keyed: Value = serde_json::json!({"id": "1", "type_key": "GroundLayout"});
        assert_eq!(Category::from_value(&keyed), Category::Ground);
    }

    #[test]
    fn natural_sort() {
        let mut names = vec!["ILS 27L", "ILS 9R", "ILS 09L"];
        names.sort_by_key(|n| natural_key(n));
        assert_eq!(names, vec!["ILS 09L", "ILS 9R", "ILS 27L"]);
    }

    fn approach(name: &str) -> ChartEntry {
        ChartEntry::new(
            name.into(),
            name.into(),
            String::new(),
            Category::Approach,
            false,
        )
    }

    #[test]
    fn runways_from_approach_names() {
        for (name, runway) in [
            ("ILS/DME RWY 27L", Some("27L")),
            ("RNP Z RWY 9", Some("09")),
            ("11-2 ILS 27R", Some("27R")),
            ("ILS 27L CAT 2", Some("27L")),
            ("VOR 27", Some("27")),
            ("ILS RWY 27L/R", Some("27L/27R")),
            ("Visual RWYs 09L and 09R", Some("09L/09R")),
            ("RWY 09 / CAT II", Some("09")),
            ("VOR-A", None),
        ] {
            assert_eq!(runway_of(name).as_deref(), runway, "{name}");
        }
    }

    #[test]
    fn search_matches_how_pilots_type() {
        let chart = approach("ILS/DME RWY 09L");
        for hit in [
            "", "ils", "9l", "09L", "rwy9l", "9l ils", "approach", "app", "ILS/DME", "/",
        ] {
            assert!(chart.matches(hit), "{hit:?} should match");
        }
        for miss in ["27", "9r", "ils 27", "sid"] {
            assert!(!chart.matches(miss), "{miss:?} should not match");
        }
        assert!(!approach("ILS RWY 19L").matches("9L"));
        assert!(approach("ILS RWY 27L/R").matches("27r"));
        let sid = ChartEntry::new(
            "1".into(),
            "BPK 7F".into(),
            String::new(),
            Category::Departure,
            false,
        );
        assert!(sid.matches("bpk7f") && sid.matches("sid"));
    }

    #[test]
    fn approaches_sort_by_runway() {
        let mut charts = ["VOR-A", "RNP RWY 27L", "ILS RWY 27L", "RNP RWY 09L"].map(approach);
        sort_charts(&mut charts);
        let names: Vec<_> = charts.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            ["RNP RWY 09L", "ILS RWY 27L", "RNP RWY 27L", "VOR-A"]
        );
    }

    /// End-to-end: a PDF chart drawn with targets at known positions must
    /// rasterize, and the georef must land each target on its black dot.
    /// Runs when `WILCO_TEST_CHART` points at a folder holding `chart.pdf`
    /// and `chart.json` (see the repo's test notes); skipped otherwise.
    #[test]
    fn georeferenced_pdf_lands_on_targets() {
        let Ok(dir) = std::env::var("WILCO_TEST_CHART") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        let pdf = std::fs::read(dir.join("chart.pdf")).unwrap();
        let meta: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("chart.json")).unwrap())
                .unwrap();
        let georef: GeoRef = serde_json::from_value(meta["georef"].clone()).unwrap();

        let (w, h, rgba) = rasterize(pdf, 0).unwrap();
        assert!(w > h, "landscape page should stay landscape");
        let aspect = w as f64 / h as f64;
        for (name, pos) in meta["targets"].as_object().unwrap() {
            let (lat, lon) = (pos[0].as_f64().unwrap(), pos[1].as_f64().unwrap());
            let p = georef.to_chart(lat, lon, aspect);
            let (x, y) = ((p.x * w as f64) as u32, (p.y * h as f64) as u32);
            let i = ((y * w + x) * 4) as usize;
            let luma = rgba[i] as u32 + rgba[i + 1] as u32 + rgba[i + 2] as u32;
            assert!(
                luma < 60,
                "{name} at ({x},{y}) is not on its dot (luma {luma})"
            );
        }
    }

    #[test]
    fn raster_images_decode() {
        let mut png = Vec::new();
        let img = image::RgbaImage::from_pixel(3, 2, image::Rgba([1, 2, 3, 255]));
        img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let (w, h, rgba) = rasterize(png, 0).unwrap();
        assert_eq!((w, h, rgba.len()), (3, 2, 24));
    }
}
