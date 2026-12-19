use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Result, anyhow};

use crate::util::{self, HashAlgo};

#[derive(Clone, Debug)]
pub struct Asset {
    pub id: String,
    pub hash: String,
    pub algo: HashAlgo,
    pub size: u64,
    pub url: String,
    pub path: PathBuf,
}

fn part_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".into());
    path.with_file_name(format!("{}.part", name))
}

pub fn download_file(
    url: &str,
    path: &Path,
    progress: Option<&(dyn Fn(u64, u64) + Sync)>,
) -> Result<u64> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut last_err: Option<anyhow::Error> = None;
    for attempt in 1..=3u32 {
        let result = (|| -> Result<u64> {
            let mut resp = util::http().get(url).send()?;
            if !resp.status().is_success() {
                return Err(anyhow!("HTTP {}", resp.status()));
            }
            let total = resp.content_length().unwrap_or(0);
            let tmp = part_path(path);
            let mut file = std::fs::File::create(&tmp)?;
            let mut buf = vec![0u8; 64 * 1024];
            let mut received: u64 = 0;
            loop {
                let n = resp.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n])?;
                received += n as u64;
                if let Some(cb) = progress {
                    cb(received, total);
                }
            }
            file.flush()?;
            drop(file);
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            std::fs::rename(&tmp, path)?;
            Ok(received)
        })();
        match result {
            Ok(n) => return Ok(n),
            Err(e) => {
                last_err = Some(e);
                if attempt < 3 {
                    std::thread::sleep(Duration::from_millis(600 * attempt as u64));
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow!("download failed")))
}

/// Downloads a set of assets in parallel, verifying nothing here (caller verifies).
/// Progress callback receives (bytes_received, total_bytes, files_done).
pub fn download_assets(
    assets: &[Asset],
    on_progress: &(dyn Fn(u64, u64, usize) + Send + Sync),
) -> Result<HashMap<String, u64>> {
    let total: u64 = assets.iter().map(|a| a.size).sum();
    let received = AtomicU64::new(0);
    let done_files = AtomicUsize::new(0);
    let next_index = AtomicUsize::new(0);
    let workers = assets.len().clamp(1, 8);
    let results: Mutex<HashMap<String, u64>> = Mutex::new(HashMap::new());
    let errors: Mutex<Vec<String>> = Mutex::new(Vec::new());

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let idx = next_index.fetch_add(1, Ordering::SeqCst);
                if idx >= assets.len() {
                    break;
                }
                let asset = &assets[idx];
                let mut counted: u64 = 0;
                let res = download_file_with_progress(asset, &mut counted, |delta| {
                    let now = received.fetch_add(delta, Ordering::SeqCst) + delta;
                    on_progress(now, total, done_files.load(Ordering::SeqCst));
                });
                match res {
                    Ok(n) => {
                        results.lock().unwrap().insert(asset.id.clone(), n);
                    }
                    Err(e) => {
                        errors.lock().unwrap().push(format!("{}: {}", asset.id, e));
                    }
                }
                done_files.fetch_add(1, Ordering::SeqCst);
                on_progress(received.load(Ordering::SeqCst), total, done_files.load(Ordering::SeqCst));
            });
        }
    });

    let errs = errors.into_inner().unwrap();
    if !errs.is_empty() {
        return Err(anyhow!(errs.join("; ")));
    }
    Ok(results.into_inner().unwrap())
}

fn download_file_with_progress(
    asset: &Asset,
    counted: &mut u64,
    mut on_delta: impl FnMut(u64),
) -> Result<u64> {
    let path = &asset.path;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut last_err: Option<anyhow::Error> = None;
    for attempt in 1..=3u32 {
        *counted = 0;
        let mut local_count = 0u64;
        let result = (|| -> Result<u64> {
            let mut resp = util::http().get(&asset.url).send()?;
            if !resp.status().is_success() {
                return Err(anyhow!("HTTP {}", resp.status()));
            }
            let tmp = part_path(path);
            let mut file = std::fs::File::create(&tmp)?;
            let mut buf = vec![0u8; 64 * 1024];
            let mut received: u64 = 0;
            loop {
                let n = resp.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                file.write_all(&buf[..n])?;
                received += n as u64;
                local_count = received;
                on_delta(n as u64);
            }
            file.flush()?;
            drop(file);
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
            std::fs::rename(&tmp, path)?;
            Ok(received)
        })();
        *counted = local_count;
        match result {
            Ok(n) => return Ok(n),
            Err(e) => {
                last_err = Some(e);
                if attempt < 3 {
                    std::thread::sleep(Duration::from_millis(600 * attempt as u64));
                }
            }
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow!("download failed")))
}

pub fn validate_asset(asset: &Asset) -> bool {
    util::validate_local_file(&asset.path, asset.algo, Some(&asset.hash))
}
