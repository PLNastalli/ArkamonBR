use std::borrow::Cow;
use std::path::PathBuf;

use gpui::{AssetSource, SharedString};

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_assets.rs"));
}

pub fn embedded_background_count() -> usize {
    embedded::EMBEDDED_ASSETS
        .iter()
        .filter(|(k, _)| k.starts_with("assets/images/backgrounds/"))
        .count()
}

fn normalize(path: &str) -> String {
    let p = path.replace('\\', "/");
    let p = p.trim_start_matches("./").trim_start_matches('/');
    p.to_string()
}

pub struct Assets;

fn candidate_bases() -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = Vec::new();
    bases.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join(".."));
    if let Ok(cwd) = std::env::current_dir() {
        bases.push(cwd);
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            bases.push(dir.to_path_buf());
            if let Some(p) = dir.parent() {
                bases.push(p.to_path_buf());
                if let Some(pp) = p.parent() {
                    bases.push(pp.to_path_buf());
                }
            }
        }
    }
    bases
}

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        let key = normalize(path);
        if let Some((_, bytes)) = embedded::EMBEDDED_ASSETS
            .iter()
            .find(|(k, _)| *k == key.as_str())
        {
            return Ok(Some(Cow::Borrowed(*bytes)));
        }
        // Fallback: optional files on disk (allows hot-overriding assets in dev).
        for base in candidate_bases() {
            let p = base.join(&key);
            if p.is_file() {
                return Ok(Some(Cow::Owned(std::fs::read(p)?)));
            }
        }
        Ok(None)
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        let key = normalize(path);
        let prefix = if key.ends_with('/') { key.clone() } else { format!("{}/", key) };
        let mut out: Vec<SharedString> = embedded::EMBEDDED_ASSETS
            .iter()
            .filter_map(|(k, _)| {
                k.strip_prefix(&prefix).and_then(|rest| {
                    if rest.is_empty() || rest.contains('/') {
                        None
                    } else {
                        Some(SharedString::from(rest.to_string()))
                    }
                })
            })
            .collect();
        if out.is_empty() {
            for base in candidate_bases() {
                let p = base.join(&key);
                if p.is_dir() {
                    for e in std::fs::read_dir(p)?.flatten() {
                        out.push(SharedString::from(e.file_name().to_string_lossy().into_owned()));
                    }
                    break;
                }
            }
        }
        Ok(out)
    }
}
