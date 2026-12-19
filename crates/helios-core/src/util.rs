use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha1::Digest;

pub const LAUNCHER_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HashAlgo {
    MD5,
    SHA1,
    SHA256,
}

impl HashAlgo {
    pub fn as_str(&self) -> &'static str {
        match self {
            HashAlgo::MD5 => "md5",
            HashAlgo::SHA1 => "sha1",
            HashAlgo::SHA256 => "sha256",
        }
    }
    pub fn from_str_ci(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "md5" => Some(HashAlgo::MD5),
            "sha1" => Some(HashAlgo::SHA1),
            "sha256" => Some(HashAlgo::SHA256),
            _ => None,
        }
    }
}

pub fn http() -> &'static reqwest::blocking::Client {
    static CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .user_agent(format!("ArkamonBR/{}", LAUNCHER_VERSION))
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::blocking::Client::new())
    })
}

pub fn http_quick() -> &'static reqwest::blocking::Client {
    static CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .user_agent(format!("ArkamonBR/{}", LAUNCHER_VERSION))
            .connect_timeout(Duration::from_secs(8))
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::blocking::Client::new())
    })
}

pub fn hash_bytes(bytes: &[u8], algo: HashAlgo) -> String {
    match algo {
        HashAlgo::MD5 => format!("{:x}", md5::compute(bytes)),
        HashAlgo::SHA1 => hex::encode(sha1::Sha1::digest(bytes)),
        HashAlgo::SHA256 => hex::encode(sha2::Sha256::digest(bytes)),
    }
}

pub fn hash_file(path: &Path, algo: HashAlgo) -> Result<String> {
    let mut file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut buf = vec![0u8; 128 * 1024];
    match algo {
        HashAlgo::MD5 => {
            let mut ctx = md5::Context::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                ctx.consume(&buf[..n]);
            }
            Ok(format!("{:x}", ctx.compute()))
        }
        HashAlgo::SHA1 => {
            let mut ctx = sha1::Sha1::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                ctx.update(&buf[..n]);
            }
            Ok(hex::encode(ctx.finalize()))
        }
        HashAlgo::SHA256 => {
            let mut ctx = sha2::Sha256::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                ctx.update(&buf[..n]);
            }
            Ok(hex::encode(ctx.finalize()))
        }
    }
}

/// Mirrors helios-core validateLocalFile: missing hash means "exists == valid".
pub fn validate_local_file(path: &Path, algo: HashAlgo, hash: Option<&str>) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(expected) = hash else {
        return true;
    };
    if expected.is_empty() {
        return true;
    }
    let want = expected.to_ascii_lowercase();
    if let Ok(size) = path.metadata().map(|m| m.len()) {
        let _ = size;
    }
    match hash_file(path, algo) {
        Ok(actual) => actual.eq_ignore_ascii_case(&want),
        Err(_) => false,
    }
}

pub fn mc_version_at_least(desired: &str, actual: &str) -> bool {
    let des: Vec<&str> = desired.split('.').collect();
    let mut act: Vec<&str> = actual.split('.').collect();
    while act.len() < des.len() {
        act.push("0");
    }
    for i in 0..des.len() {
        let d: i64 = des[i].parse().unwrap_or(0);
        let a: i64 = act.get(i).and_then(|s| s.parse().ok()).unwrap_or(0);
        if a > d {
            return true;
        } else if a < d {
            return false;
        }
    }
    true
}

pub fn mojang_os() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "osx"
    } else {
        "linux"
    }
}

pub fn process_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "win32"
    } else if cfg!(target_os = "macos") {
        "darwin"
    } else {
        "linux"
    }
}

pub fn process_arch() -> &'static str {
    if cfg!(target_arch = "aarch64") {
        "arm64"
    } else if cfg!(target_arch = "x86") {
        "ia32"
    } else {
        "x64"
    }
}

pub fn os_release() -> String {
    "10.0.19045".to_string()
}

pub fn sys_home_appdata() -> std::path::PathBuf {
    if let Ok(v) = std::env::var("APPDATA") {
        if !v.is_empty() {
            return std::path::PathBuf::from(v);
        }
    }
    if let Ok(v) = std::env::var("HOME") {
        if !v.is_empty() {
            return std::path::PathBuf::from(v);
        }
    }
    std::env::temp_dir()
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn gb_to_label(gb: f64) -> String {
    if (gb.fract()).abs() < f64::EPSILON {
        format!("{}G", gb as i64)
    } else {
        format!("{:.1}G", gb)
    }
}

/// Vanilla offline-mode UUID: UUID.nameUUIDFromBytes("OfflinePlayer:" + name).
pub fn offline_uuid(name: &str) -> String {
    let data = format!("OfflinePlayer:{}", name);
    let digest = md5::compute(data.as_bytes());
    let mut bytes = digest.0;
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    hex::encode(bytes)
}

pub fn random_hex(bytes: usize) -> String {
    let mut out = String::with_capacity(bytes * 2);
    let mut buf = vec![0u8; bytes];
    for chunk in buf.chunks_mut(8) {
        let n = uuid::Uuid::new_v4().as_u128().to_le_bytes();
        for (i, b) in chunk.iter_mut().enumerate() {
            *b = n[i % 16];
        }
    }
    for b in buf {
        out.push_str(&format!("{:02x}", b));
    }
    out
}

/// Minimal HTML -> plain text (for contexts that cannot render rich text).
pub fn strip_html(input: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    html_escape::decode_html_entities(&out).to_string()
}
