use std::path::{Path, PathBuf};

/// Root of the user's roaming application data.
pub fn sys_root() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        if !appdata.is_empty() {
            return PathBuf::from(appdata);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.is_empty() {
            if cfg!(target_os = "macos") {
                return PathBuf::from(&home).join("Library").join("Application Support");
            }
            return PathBuf::from(home);
        }
    }
    std::env::temp_dir()
}

/// Launcher user-data directory (config + distribution cache + logs).
pub fn launcher_directory() -> PathBuf {
    sys_root().join("ArkamonBR")
}

/// Default game data directory (common files, instances, runtimes).
pub fn default_data_directory() -> PathBuf {
    sys_root().join("ArkamonBR").join("data")
}

/// Legacy Helios Launcher locations, used for one-time migration.
pub fn legacy_launcher_directory() -> PathBuf {
    sys_root().join("Helios Launcher")
}

pub fn legacy_config_path() -> PathBuf {
    sys_root().join(".helioslauncher").join("config.json")
}

pub fn config_path(launcher_dir: &Path) -> PathBuf {
    launcher_dir.join("config.json")
}

pub fn common_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("common")
}

pub fn instance_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("instances")
}

pub fn temp_native_folder() -> &'static str {
    "WCNatives"
}

pub fn launcher_runtime_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("runtime").join(crate::util::process_arch())
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    let _ = std::fs::create_dir_all(dst);
    let Ok(entries) = std::fs::read_dir(src) else {
        return;
    };
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_recursive(&from, &to);
        } else {
            let _ = std::fs::copy(&from, &to);
        }
    }
}

/// One-time migration from a previous Helios Launcher install so existing
/// accounts, configs and downloaded game files are preserved after rebranding.
pub fn migrate_legacy() {
    let new_launcher = launcher_directory();
    let old_launcher = legacy_launcher_directory();
    let new_data = default_data_directory();
    let old_data = sys_root().join(".helioslauncher");

    let _ = std::fs::create_dir_all(&new_launcher);

    if !config_path(&new_launcher).exists() && old_launcher.join("config.json").exists() {
        let _ = std::fs::copy(old_launcher.join("config.json"), config_path(&new_launcher));
        let old_distro = old_launcher.join("distribution.json");
        if old_distro.exists() {
            let _ = std::fs::copy(&old_distro, new_launcher.join("distribution.json"));
        }
    }

    if !new_data.exists() && old_data.exists() {
        if let Some(parent) = new_data.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if std::fs::rename(&old_data, &new_data).is_err() {
            copy_dir_recursive(&old_data, &new_data);
        }
    }
}
