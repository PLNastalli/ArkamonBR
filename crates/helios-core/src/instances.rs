use std::path::Path;

use anyhow::Result;

#[derive(Clone, Debug)]
pub struct InstanceInfo {
    pub server_id: String,
    pub server_name: String,
    pub path: String,
    pub exists: bool,
    pub size_bytes: u64,
    pub worlds: usize,
    pub mods: usize,
    pub screenshots: usize,
}

pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            total += dir_size(&p);
        } else if let Ok(m) = entry.metadata() {
            total += m.len();
        }
    }
    total
}

fn count_files(dir: &Path, exts: Option<&[&str]>) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|e| e.path().is_file())
        .filter(|e| match exts {
            None => true,
            Some(list) => {
                let name = e.file_name().to_string_lossy().to_lowercase();
                list.iter().any(|ext| name.ends_with(ext))
            }
        })
        .count()
}

/// Collects lightweight stats for a server instance folder.
pub fn inspect_instance(instance_dir: &Path, server_id: &str, server_name: &str) -> InstanceInfo {
    let path = instance_dir.join(server_id);
    let exists = path.is_dir();
    InstanceInfo {
        server_id: server_id.to_string(),
        server_name: server_name.to_string(),
        path: path.to_string_lossy().into_owned(),
        exists,
        size_bytes: if exists { dir_size(&path) } else { 0 },
        worlds: count_files(&path.join("saves"), None),
        mods: count_files(&path.join("mods"), Some(&[".jar", ".zip", ".litemod"])),
        screenshots: count_files(&path.join("screenshots"), None),
    }
}

/// Deletes a server instance folder (used by the instance manager). The folder
/// is recreated lazily on the next launch/validation.
pub fn delete_instance(instance_dir: &Path, server_id: &str) -> Result<()> {
    let path = instance_dir.join(server_id);
    if path.exists() {
        std::fs::remove_dir_all(&path)?;
    }
    Ok(())
}
