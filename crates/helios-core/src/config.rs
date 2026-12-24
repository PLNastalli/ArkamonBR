use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::distro::{JavaVersionProps, RamOptions};
use crate::paths;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct GameSettings {
    #[serde(rename = "resWidth")]
    pub res_width: u32,
    #[serde(rename = "resHeight")]
    pub res_height: u32,
    #[serde(default)]
    pub fullscreen: bool,
    #[serde(rename = "autoConnect", default = "default_true")]
    pub auto_connect: bool,
    #[serde(rename = "launchDetached", default = "default_true")]
    pub launch_detached: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct LauncherSettings {
    #[serde(rename = "allowPrerelease", default)]
    pub allow_prerelease: bool,
    #[serde(rename = "dataDirectory")]
    pub data_directory: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Settings {
    pub game: GameSettings,
    pub launcher: LauncherSettings,
}

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct NewsCache {
    #[serde(default)]
    pub date: Option<Value>,
    #[serde(default)]
    pub content: Option<Value>,
    #[serde(default)]
    pub dismissed: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct MicrosoftTokens {
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub expires_at: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AuthAccount {
    #[serde(rename = "type", default)]
    pub account_type: String,
    #[serde(rename = "accessToken", default)]
    pub access_token: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub uuid: String,
    #[serde(rename = "displayName", default)]
    pub display_name: String,
    #[serde(rename = "expiresAt", default)]
    pub expires_at: Option<i64>,
    #[serde(default)]
    pub microsoft: Option<MicrosoftTokens>,
}

impl AuthAccount {
    pub fn is_microsoft(&self) -> bool {
        self.account_type == "microsoft"
    }
    pub fn is_mojang(&self) -> bool {
        self.account_type == "mojang"
    }
    pub fn is_offline(&self) -> bool {
        self.account_type == "offline"
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct JavaConfig {
    #[serde(rename = "minRAM", default)]
    pub min_ram: String,
    #[serde(rename = "maxRAM", default)]
    pub max_ram: String,
    #[serde(default)]
    pub executable: Option<String>,
    #[serde(rename = "jvmOptions", default)]
    pub jvm_options: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ModConfiguration {
    pub id: String,
    #[serde(default)]
    pub mods: IndexMap<String, Value>,
}

/// Graphics preset selected in the launcher. Leve launches only the required
/// (essential) mods; Completo launches every mod in the distribution.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum GraphicsMode {
    Leve,
    #[default]
    Completo,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    pub settings: Settings,
    #[serde(rename = "newsCache")]
    pub news_cache: NewsCache,
    #[serde(rename = "clientToken", default)]
    pub client_token: Option<String>,
    #[serde(rename = "selectedServer", default)]
    pub selected_server: Option<String>,
    #[serde(rename = "selectedAccount", default)]
    pub selected_account: Option<String>,
    #[serde(rename = "graphicsMode", default)]
    pub graphics_mode: GraphicsMode,
    #[serde(rename = "authenticationDatabase", default)]
    pub authentication_database: IndexMap<String, AuthAccount>,
    #[serde(rename = "modConfigurations", default)]
    pub mod_configurations: Vec<ModConfiguration>,
    #[serde(rename = "javaConfig", default)]
    pub java_config: IndexMap<String, JavaConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            settings: Settings {
                game: GameSettings {
                    res_width: 1280,
                    res_height: 720,
                    fullscreen: false,
                    auto_connect: true,
                    launch_detached: true,
                },
                launcher: LauncherSettings {
                    allow_prerelease: false,
                    data_directory: paths::default_data_directory().to_string_lossy().into_owned(),
                },
            },
            news_cache: NewsCache {
                date: None,
                content: None,
                dismissed: false,
            },
            client_token: None,
            selected_server: None,
            selected_account: None,
            graphics_mode: GraphicsMode::Completo,
            authentication_database: IndexMap::new(),
            mod_configurations: Vec::new(),
            java_config: IndexMap::new(),
        }
    }
}

fn merge_value(defaults: &Value, dest: &mut Value) {
    match (defaults, dest) {
        (Value::Object(d), Value::Object(dst)) => {
            for (k, v) in d {
                if k == "authenticationDatabase" || k == "javaConfig" {
                    if !dst.contains_key(k) {
                        dst.insert(k.clone(), v.clone());
                    }
                    continue;
                }
                if let Some(existing) = dst.get_mut(k) {
                    if v.is_object() && existing.is_object() {
                        merge_value(v, existing);
                    }
                } else {
                    dst.insert(k.clone(), v.clone());
                }
            }
        }
        _ => {}
    }
}

impl Config {
    /// Loads config, migrating legacy path and filling missing keys with defaults.
    /// Returns (config, first_launch).
    pub fn load(launcher_dir: &Path) -> Result<(Config, bool)> {
        let config_path = paths::config_path(launcher_dir);
        let legacy = paths::legacy_config_path();
        let first_launch = !config_path.exists() && !legacy.exists();

        if !config_path.exists() {
            if let Some(parent) = config_path.parent() {
                std::fs::create_dir_all(parent).ok();
            }
            if legacy.exists() {
                if let Some(parent) = config_path.parent() {
                    std::fs::create_dir_all(parent).ok();
                }
                let _ = std::fs::copy(&legacy, &config_path);
                let _ = std::fs::remove_file(&legacy);
            } else {
                let cfg = Config::default();
                cfg.save(launcher_dir)?;
                return Ok((cfg, first_launch));
            }
        }

        let raw = match std::fs::read_to_string(&config_path) {
            Ok(s) => s,
            Err(_) => {
                let cfg = Config::default();
                cfg.save(launcher_dir)?;
                return Ok((cfg, first_launch));
            }
        };
        let parsed: Result<Value, _> = serde_json::from_str(&raw);
        let mut value = match parsed {
            Ok(v) => v,
            Err(_) => {
                let cfg = Config::default();
                cfg.save(launcher_dir)?;
                return Ok((cfg, first_launch));
            }
        };
        let defaults = serde_json::to_value(Config::default())?;
        merge_value(&defaults, &mut value);
        let mut cfg: Config = serde_json::from_value(value).unwrap_or_default();
        // Rebrand migration: configs copied from Helios Launcher still point at
        // the old default data directory.
        if cfg.settings.launcher.data_directory.ends_with(".helioslauncher") {
            cfg.settings.launcher.data_directory =
                paths::default_data_directory().to_string_lossy().into_owned();
        }
        // RAM optimization: do not pre-commit the whole maximum heap up-front.
        // Old configs (and Helios defaults) set -Xms == -Xmx, which forces the JVM
        // to reserve the full amount immediately. Keep -Xmx untouched and start
        // the heap at 512M so it grows on demand.
        for jc in cfg.java_config.values_mut() {
            // HotSpot rejects fractional heap units ("-Xmx6.5G" -> "Invalid
            // maximum heap size"); rewrite old slider values to whole MB.
            if !jc.max_ram.is_empty() {
                jc.max_ram = sanitize_ram_label(&jc.max_ram);
            }
            if !jc.min_ram.is_empty() {
                jc.min_ram = sanitize_ram_label(&jc.min_ram);
            }
            if !jc.min_ram.is_empty()
                && ram_to_gb(&jc.min_ram) >= ram_to_gb(&jc.max_ram)
                && ram_to_gb(&jc.max_ram) > 1.0
            {
                jc.min_ram = "512M".to_string();
            }
        }
        cfg.save(launcher_dir).ok();
        Ok((cfg, first_launch))
    }

    pub fn save(&self, launcher_dir: &Path) -> Result<()> {
        let path = paths::config_path(launcher_dir);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        let mut buf = Vec::new();
        let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
        let mut ser = serde_json::Serializer::with_formatter(&mut buf, formatter);
        self.serialize(&mut ser)?;
        std::fs::write(&path, buf).with_context(|| format!("write {}", path.display()))?;
        Ok(())
    }

    // ---- Paths -------------------------------------------------------------

    pub fn data_directory(&self) -> PathBuf {
        let raw = &self.settings.launcher.data_directory;
        if raw.trim().is_empty() {
            paths::default_data_directory()
        } else {
            PathBuf::from(raw)
        }
    }

    pub fn set_data_directory(&mut self, dir: impl Into<String>) {
        self.settings.launcher.data_directory = dir.into();
    }

    pub fn common_directory(&self) -> PathBuf {
        paths::common_dir(&self.data_directory())
    }

    pub fn instance_directory(&self) -> PathBuf {
        paths::instance_dir(&self.data_directory())
    }

    // ---- Auth --------------------------------------------------------------

    pub fn get_client_token(&self) -> Option<String> {
        self.client_token.clone()
    }

    pub fn get_or_create_client_token(&mut self) -> String {
        if let Some(t) = &self.client_token {
            if !t.is_empty() {
                return t.clone();
            }
        }
        let t = uuid::Uuid::new_v4().to_string();
        self.client_token = Some(t.clone());
        t
    }

    pub fn add_mojang_auth_account(
        &mut self,
        uuid: &str,
        access_token: &str,
        username: &str,
        display_name: &str,
    ) -> &AuthAccount {
        let uuid = uuid.trim().to_string();
        self.selected_account = Some(uuid.clone());
        let acc = AuthAccount {
            account_type: "mojang".into(),
            access_token: access_token.to_string(),
            username: username.trim().to_string(),
            uuid: uuid.clone(),
            display_name: display_name.trim().to_string(),
            expires_at: None,
            microsoft: None,
        };
        self.authentication_database.insert(uuid.clone(), acc);
        self.authentication_database.get(&uuid).unwrap()
    }

    pub fn add_microsoft_auth_account(
        &mut self,
        uuid: &str,
        access_token: &str,
        name: &str,
        mc_expires: i64,
        ms_access_token: &str,
        ms_refresh_token: &str,
        ms_expires: i64,
    ) -> &AuthAccount {
        let uuid = uuid.trim().to_string();
        self.selected_account = Some(uuid.clone());
        let acc = AuthAccount {
            account_type: "microsoft".into(),
            access_token: access_token.to_string(),
            username: name.trim().to_string(),
            uuid: uuid.clone(),
            display_name: name.trim().to_string(),
            expires_at: Some(mc_expires),
            microsoft: Some(MicrosoftTokens {
                access_token: ms_access_token.to_string(),
                refresh_token: ms_refresh_token.to_string(),
                expires_at: Some(ms_expires),
            }),
        };
        self.authentication_database.insert(uuid.clone(), acc);
        self.authentication_database.get(&uuid).unwrap()
    }

    pub fn add_offline_auth_account(&mut self, uuid: &str, name: &str) -> &AuthAccount {
        let uuid = uuid.trim().to_string();
        self.selected_account = Some(uuid.clone());
        let acc = AuthAccount {
            account_type: "offline".into(),
            access_token: "0".into(),
            username: name.trim().to_string(),
            uuid: uuid.clone(),
            display_name: name.trim().to_string(),
            expires_at: None,
            microsoft: None,
        };
        self.authentication_database.insert(uuid.clone(), acc);
        self.authentication_database.get(&uuid).unwrap()
    }

    pub fn update_mojang_auth_account(&mut self, uuid: &str, access_token: &str) {
        if let Some(acc) = self.authentication_database.get_mut(uuid) {
            acc.access_token = access_token.to_string();
            acc.account_type = "mojang".into();
        }
    }

    pub fn update_microsoft_auth_account(
        &mut self,
        uuid: &str,
        access_token: &str,
        ms_access_token: &str,
        ms_refresh_token: &str,
        ms_expires: i64,
        mc_expires: i64,
    ) {
        if let Some(acc) = self.authentication_database.get_mut(uuid) {
            acc.access_token = access_token.to_string();
            acc.expires_at = Some(mc_expires);
            acc.microsoft = Some(MicrosoftTokens {
                access_token: ms_access_token.to_string(),
                refresh_token: ms_refresh_token.to_string(),
                expires_at: Some(ms_expires),
            });
        }
    }

    pub fn remove_auth_account(&mut self, uuid: &str) -> bool {
        if self.authentication_database.shift_remove(uuid).is_some() {
            if self.selected_account.as_deref() == Some(uuid) {
                if let Some((first, _)) = self.authentication_database.first() {
                    self.selected_account = Some(first.clone());
                } else {
                    self.selected_account = None;
                    self.client_token = None;
                }
            }
            true
        } else {
            false
        }
    }

    pub fn selected_account_obj(&self) -> Option<&AuthAccount> {
        self.selected_account
            .as_ref()
            .and_then(|uuid| self.authentication_database.get(uuid))
    }

    pub fn get_auth_account(&self, uuid: &str) -> Option<&AuthAccount> {
        self.authentication_database.get(uuid)
    }

    pub fn set_selected_account(&mut self, uuid: &str) -> Option<AuthAccount> {
        if let Some(acc) = self.authentication_database.get(uuid).cloned() {
            self.selected_account = Some(uuid.to_string());
            Some(acc)
        } else {
            None
        }
    }

    // ---- Mods --------------------------------------------------------------

    pub fn get_mod_configuration(&self, server_id: &str) -> Option<&ModConfiguration> {
        self.mod_configurations.iter().find(|c| c.id == server_id)
    }

    pub fn set_mod_configuration(&mut self, server_id: &str, config: ModConfiguration) {
        if let Some(existing) = self
            .mod_configurations
            .iter_mut()
            .find(|c| c.id == server_id)
        {
            *existing = config;
        } else {
            self.mod_configurations.push(config);
        }
    }

    // ---- Java --------------------------------------------------------------

    pub fn ensure_java_config(
        &mut self,
        server_id: &str,
        effective: &JavaVersionProps,
        ram: Option<&RamOptions>,
    ) {
        if !self.java_config.contains_key(server_id) {
            self.java_config.insert(
                server_id.to_string(),
                default_java_config(effective.suggested_major.unwrap_or(8), ram),
            );
        }
    }

    pub fn java_config(&self, server_id: &str) -> Option<&JavaConfig> {
        self.java_config.get(server_id)
    }

    pub fn java_config_mut(&mut self, server_id: &str) -> Option<&mut JavaConfig> {
        self.java_config.get_mut(server_id)
    }
}

// ---- Memory helpers --------------------------------------------------------

#[cfg(windows)]
fn mem_status() -> (u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut st: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut st) };
    if ok != 0 {
        (st.ullTotalPhys, st.ullAvailPhys)
    } else {
        (8 * 1024 * 1024 * 1024, 4 * 1024 * 1024 * 1024)
    }
}

#[cfg(not(windows))]
fn mem_status() -> (u64, u64) {
    let mut total = 8u64 * 1024 * 1024 * 1024;
    let mut avail = 4u64 * 1024 * 1024 * 1024;
    if let Ok(text) = std::fs::read_to_string("/proc/meminfo") {
        for line in text.lines() {
            let mut it = line.split_whitespace();
            match (it.next(), it.next()) {
                (Some("MemTotal:"), Some(kb)) => total = kb.parse::<u64>().unwrap_or(0) * 1024,
                (Some("MemAvailable:"), Some(kb)) => avail = kb.parse::<u64>().unwrap_or(0) * 1024,
                _ => {}
            }
        }
    }
    (total, avail)
}

pub fn total_memory_bytes() -> u64 {
    mem_status().0
}

pub fn available_memory_bytes() -> u64 {
    mem_status().1
}

pub fn total_memory_gb() -> f64 {
    total_memory_bytes() as f64 / 1_073_741_824.0
}

pub fn available_memory_gb() -> f64 {
    available_memory_bytes() as f64 / 1_073_741_824.0
}

const GIB: f64 = 1_073_741_824.0;

pub fn get_absolute_min_ram(ram: Option<&RamOptions>) -> f64 {
    if let Some(r) = ram {
        if r.minimum > 0.0 {
            return r.minimum / 1024.0;
        }
    }
    let mem = total_memory_bytes() as f64;
    if mem >= 6.0 * GIB { 3.0 } else { 2.0 }
}

pub fn get_absolute_max_ram(_ram: Option<&RamOptions>) -> f64 {
    let mem = total_memory_bytes() as f64;
    let g_t16 = mem - 16.0 * GIB;
    let extra = if g_t16 > 0.0 {
        ((g_t16 / 8.0) as i64) as f64 + (16.0 * GIB) / 4.0
    } else {
        mem / 4.0
    };
    ((mem - extra) / GIB).floor().max(1.0)
}

pub fn resolve_selected_ram(ram: Option<&RamOptions>) -> String {
    if let Some(r) = ram {
        if r.recommended > 0.0 {
            return format!("{}M", r.recommended as i64);
        }
    }
    let mem = total_memory_bytes() as f64;
    if mem >= 8.0 * GIB {
        "4G".into()
    } else if mem >= 6.0 * GIB {
        "3G".into()
    } else {
        "2G".into()
    }
}

pub fn default_java_config(suggested_major: u32, ram: Option<&RamOptions>) -> JavaConfig {
    let selected = resolve_selected_ram(ram);
    let options: Vec<String> = if suggested_major > 8 {
        vec![
            "-XX:+UnlockExperimentalVMOptions",
            "-XX:+UseG1GC",
            "-XX:G1NewSizePercent=20",
            "-XX:G1ReservePercent=20",
            "-XX:MaxGCPauseMillis=50",
            "-XX:G1HeapRegionSize=32M",
        ]
    } else {
        vec![
            "-XX:+UseConcMarkSweepGC",
            "-XX:+CMSIncrementalMode",
            "-XX:-UseAdaptiveSizePolicy",
            "-Xmn128M",
        ]
    }
    .into_iter()
    .map(String::from)
    .collect();
    JavaConfig {
        // Start small and let the JVM grow up to -Xmx on demand.
        min_ram: "512M".to_string(),
        max_ram: selected,
        executable: None,
        jvm_options: options,
    }
}

/// Parse values like "4G", "2048M" into gigabytes.
pub fn ram_to_gb(value: &str) -> f64 {
    let v = value.trim().to_ascii_uppercase();
    if let Some(num) = v.strip_suffix('G') {
        num.parse::<f64>().unwrap_or(2.0)
    } else if let Some(num) = v.strip_suffix('M') {
        num.parse::<f64>().unwrap_or(2048.0) / 1024.0
    } else {
        v.parse::<f64>().unwrap_or(2.0)
    }
}

pub fn gb_to_ram_label(gb: f64) -> String {
    let rounded = (gb * 10.0).round() / 10.0;
    if (rounded.fract()).abs() < 0.001 {
        format!("{}G", rounded as i64)
    } else {
        // HotSpot only accepts integer heap sizes: half-GB slider values
        // become whole megabytes ("6.5G" -> "6656M").
        format!("{}M", (rounded * 1024.0).round().max(1.0) as i64)
    }
}

/// Rewrites a RAM label into a value HotSpot accepts for -Xms/-Xmx ("6G",
/// "6656M", ...). Fractional units like "6.5G" kill the JVM with "Invalid
/// maximum heap size", so they are converted to whole megabytes.
pub fn sanitize_ram_label(value: &str) -> String {
    let v = value.trim().to_ascii_uppercase();
    let valid = v.len() >= 2 && {
        let unit = v.chars().last().unwrap_or('M');
        let num = &v[..v.len() - 1];
        matches!(unit, 'K' | 'M' | 'G' | 'T')
            && !num.is_empty()
            && num.chars().all(|c| c.is_ascii_digit())
            && num.parse::<u64>().map(|n| n > 0).unwrap_or(false)
    };
    if valid {
        return v;
    }
    let unit = v.chars().last().unwrap_or('G');
    let num_part = v.trim_end_matches(|c: char| c.is_ascii_alphabetic()).replace(',', ".");
    let mut n = num_part.parse::<f64>().unwrap_or(2.0);
    if !n.is_finite() || n <= 0.0 {
        n = 2.0;
    }
    let mb = match unit {
        'K' => n / 1024.0,
        'M' => n,
        'T' => n * 1024.0 * 1024.0,
        _ => n * 1024.0,
    };
    format!("{}M", mb.round().max(1.0) as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ram_labels_are_hotspot_safe() {
        assert_eq!(sanitize_ram_label("6.5G"), "6656M");
        assert_eq!(sanitize_ram_label("0.5G"), "512M");
        assert_eq!(sanitize_ram_label("2.5g"), "2560M");
        assert_eq!(sanitize_ram_label("6G"), "6G");
        assert_eq!(sanitize_ram_label("512m"), "512M");
        assert_eq!(sanitize_ram_label("2048M"), "2048M");
        assert_eq!(gb_to_ram_label(6.5), "6656M");
        assert_eq!(gb_to_ram_label(7.0), "7G");
        assert_eq!(gb_to_ram_label(0.5), "512M");
    }
}
