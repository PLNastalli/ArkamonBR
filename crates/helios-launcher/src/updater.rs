use std::io::Write as _;
use std::path::{Path, PathBuf};

use helios_core::util::{http, http_quick, LAUNCHER_VERSION};
use serde::Deserialize;

const RELEASES_LATEST: &str = "https://api.github.com/repos/PLNastalli/ArkamonBR/releases/latest";
const ASSET_NAME: &str = "ArkamonBR.exe";

#[derive(Deserialize)]
struct LatestRelease {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    assets: Vec<ReleaseAsset>,
}

#[derive(Deserialize)]
struct ReleaseAsset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    digest: String,
}

pub fn update_dir() -> PathBuf {
    helios_core::paths::launcher_directory().join("update")
}

fn old_exe_path(exe: &Path) -> PathBuf {
    PathBuf::from(format!("{}.old", exe.display()))
}

/// Removes leftovers of a previous self-update (the `.old` executable and any
/// staged download). Call once at startup.
pub fn cleanup_old_exe() {
    if let Ok(exe) = std::env::current_exe() {
        let old = old_exe_path(&exe);
        if old.exists() {
            let _ = std::fs::remove_file(&old);
        }
    }
    let _ = std::fs::remove_file(update_dir().join(ASSET_NAME));
}

/// Checks GitHub Releases for a newer launcher version and downloads its
/// `ArkamonBR.exe` asset into `<launcher_dir>/update/`. Returns
/// `(version, staged_path)`. Blocking: run on a background thread.
pub fn check_download_latest() -> Option<(String, PathBuf)> {
    let current = semver::Version::parse(LAUNCHER_VERSION).ok()?;
    let resp = http_quick().get(RELEASES_LATEST).send().ok()?;
    if !resp.status().is_success() {
        log::info!("Auto-update: release check HTTP {}", resp.status());
        return None;
    }
    let rel: LatestRelease = resp.json().ok()?;
    let tag = rel.tag_name.trim().trim_start_matches('v').to_string();
    let latest = semver::Version::parse(&tag).ok()?;
    if latest <= current {
        return None;
    }
    let asset = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(ASSET_NAME))?;
    if asset.size < 1_000_000 || asset.browser_download_url.is_empty() {
        log::warn!("Auto-update: release v{} has no usable {} asset", tag, ASSET_NAME);
        return None;
    }
    let dir = update_dir();
    std::fs::create_dir_all(&dir).ok()?;
    let part = dir.join(format!("{}.part", ASSET_NAME));
    let staged = dir.join(ASSET_NAME);
    log::info!(
        "Auto-update: downloading v{} ({:.1} MB)...",
        tag,
        asset.size as f64 / (1024.0 * 1024.0)
    );
    let mut r = match http().get(&asset.browser_download_url).send() {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            log::warn!("Auto-update: download HTTP {}", r.status());
            return None;
        }
        Err(e) => {
            log::warn!("Auto-update: download failed: {}", e);
            return None;
        }
    };
    {
        let mut f = std::fs::File::create(&part).ok()?;
        if let Err(e) = std::io::copy(&mut r, &mut f) {
            log::warn!("Auto-update: write failed: {}", e);
            let _ = std::fs::remove_file(&part);
            return None;
        }
        let _ = f.flush();
    }
    let len = std::fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if len != asset.size {
        log::warn!("Auto-update: size mismatch ({} != {})", len, asset.size);
        let _ = std::fs::remove_file(&part);
        return None;
    }
    if let Some(expected) = asset.digest.strip_prefix("sha256:") {
        if let Ok(bytes) = std::fs::read(&part) {
            use sha2::Digest as _;
            let got = hex::encode(sha2::Sha256::digest(&bytes));
            if !got.eq_ignore_ascii_case(expected) {
                log::warn!("Auto-update: sha256 mismatch ({} != {})", got, expected);
                let _ = std::fs::remove_file(&part);
                return None;
            }
        }
    }
    let _ = std::fs::remove_file(&staged);
    if std::fs::rename(&part, &staged).is_err() {
        let _ = std::fs::remove_file(&part);
        return None;
    }
    log::info!("Auto-update: v{} downloaded to {}", tag, staged.display());
    Some((tag, staged))
}

/// Swaps the running executable with the downloaded one and starts the new
/// version. The running image can be renamed on Windows (freeing the path for
/// the new file); the leftover `.old` is removed on the next start.
pub fn apply_update(new_exe: &Path) -> bool {
    let Ok(exe) = std::env::current_exe() else {
        return false;
    };
    let old = old_exe_path(&exe);
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(&exe, &old) {
        log::warn!("Auto-update: could not rename running exe: {}", e);
        return false;
    }
    if let Err(e) = std::fs::copy(new_exe, &exe) {
        log::warn!("Auto-update: could not place new exe: {}", e);
        let _ = std::fs::rename(&old, &exe);
        return false;
    }
    let _ = std::fs::remove_file(new_exe);
    let mut cmd = std::process::Command::new(&exe);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    // Let the restarted process take the single-instance lock while this one exits.
    crate::winops::release_single_instance();
    match cmd.spawn() {
        Ok(_) => {
            log::info!("Auto-update: restarted {}", exe.display());
            true
        }
        Err(e) => {
            log::warn!("Auto-update: failed to spawn new exe: {}", e);
            let _ = std::fs::remove_file(&exe);
            let _ = std::fs::rename(&old, &exe);
            crate::winops::acquire_single_instance();
            false
        }
    }
}