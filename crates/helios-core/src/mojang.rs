use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::download::Asset;
use crate::util::{self, HashAlgo};

pub const VERSION_MANIFEST_ENDPOINT: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub const ASSET_RESOURCE_ENDPOINT: &str = "https://resources.download.minecraft.net";
pub const STATUS_ENDPOINT: &str =
    "https://raw.githubusercontent.com/AventiumSoftworks/helios-status-page/master/history/summary.json";

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct VersionEntry {
    pub id: String,
    pub url: String,
    #[serde(default)]
    pub sha1: String,
    #[serde(rename = "type", default)]
    pub kind: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct VersionManifest {
    #[serde(default)]
    pub latest: Value,
    #[serde(default)]
    pub versions: Vec<VersionEntry>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct LibraryArtifact {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub sha1: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct LibraryDownloads {
    #[serde(default)]
    pub artifact: Option<LibraryArtifact>,
    #[serde(default)]
    pub classifiers: Option<HashMap<String, LibraryArtifact>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct RuleOs {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Rule {
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub os: Option<RuleOs>,
    #[serde(default)]
    pub features: Option<HashMap<String, bool>>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Extract {
    #[serde(default)]
    pub exclude: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Library {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub downloads: Option<LibraryDownloads>,
    #[serde(default)]
    pub natives: Option<HashMap<String, String>>,
    #[serde(default)]
    pub rules: Option<Vec<Rule>>,
    #[serde(default)]
    pub extract: Option<Extract>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<Value>,
    #[serde(default)]
    pub jvm: Vec<Value>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AssetIndexRef {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub sha1: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub total_size: u64,
    #[serde(default)]
    pub url: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct VersionDownloads {
    #[serde(default)]
    pub client: Option<LibraryArtifact>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct LoggingFile {
    #[serde(default)]
    pub argument: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub file: LibraryArtifact,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Logging {
    #[serde(default)]
    pub client: Option<LoggingFile>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct VersionJson {
    #[serde(default)]
    pub id: String,
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(rename = "mainClass", default)]
    pub main_class: Option<String>,
    #[serde(rename = "minecraftArguments", default)]
    pub minecraft_arguments: Option<String>,
    #[serde(default)]
    pub arguments: Option<Arguments>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    #[serde(rename = "assetIndex", default)]
    pub asset_index: Option<AssetIndexRef>,
    #[serde(default)]
    pub downloads: Option<VersionDownloads>,
    #[serde(default)]
    pub logging: Option<Logging>,
    #[serde(default)]
    pub assets: Option<String>,
    #[serde(default)]
    pub inherits_from: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AssetObject {
    #[serde(default)]
    pub hash: String,
    #[serde(default)]
    pub size: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct AssetIndex {
    #[serde(default)]
    pub objects: HashMap<String, AssetObject>,
}

pub fn asset_index_path(common_dir: &Path, id: &str) -> PathBuf {
    common_dir.join("assets").join("indexes").join(format!("{}.json", id))
}

pub fn version_json_path(common_dir: &Path, version: &str) -> PathBuf {
    common_dir
        .join("versions")
        .join(version)
        .join(format!("{}.json", version))
}

pub fn version_jar_path(common_dir: &Path, version: &str) -> PathBuf {
    common_dir
        .join("versions")
        .join(version)
        .join(format!("{}.jar", version))
}

pub fn library_dir(common_dir: &Path) -> PathBuf {
    common_dir.join("libraries")
}

pub fn load_version_manifest() -> Option<VersionManifest> {
    let resp = util::http_quick().get(VERSION_MANIFEST_ENDPOINT).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json::<VersionManifest>().ok()
}

fn load_content_with_remote_fallback<T: serde::de::DeserializeOwned>(
    url: &str,
    path: &Path,
    sha1: Option<&str>,
) -> Option<T> {
    if path.is_file() {
        if let Ok(raw) = std::fs::read_to_string(path) {
            let hash_ok = match sha1 {
                Some(h) if !h.is_empty() => util::hash_bytes(raw.as_bytes(), HashAlgo::SHA1).eq_ignore_ascii_case(h),
                _ => true,
            };
            if hash_ok {
                if let Ok(v) = serde_json::from_str::<T>(&raw) {
                    return Some(v);
                }
            }
        }
    }
    if url.is_empty() {
        return None;
    }
    let bytes = util::http_quick().get(url).send().ok()?.bytes().ok()?;
    let parsed: T = serde_json::from_slice(&bytes).ok()?;
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, &bytes);
    Some(parsed)
}

/// Mirrors MojangIndexProcessor.getVersionJson().
pub fn get_version_json(common_dir: &Path, version: &str) -> Result<VersionJson> {
    let manifest = load_version_manifest();
    let vpath = version_json_path(common_dir, version);
    if let Some(manifest) = manifest {
        let entry = manifest
            .versions
            .iter()
            .find(|v| v.id == version)
            .ok_or_else(|| anyhow!("Invalid version: {}.", version))?;
        load_content_with_remote_fallback::<VersionJson>(&entry.url, &vpath, Some(&entry.sha1))
            .ok_or_else(|| anyhow!("Failed to download {} json index.", version))
    } else if vpath.is_file() {
        let raw = std::fs::read_to_string(&vpath)?;
        Ok(serde_json::from_str(&raw)?)
    } else {
        Err(anyhow!(
            "Unable to load version manifest and {} json index does not exist locally.",
            version
        ))
    }
}

pub fn load_asset_index(common_dir: &Path, version_json: &VersionJson) -> Result<AssetIndex> {
    let idx_ref = version_json
        .asset_index
        .as_ref()
        .ok_or_else(|| anyhow!("Version json has no asset index."))?;
    let path = asset_index_path(common_dir, &idx_ref.id);
    load_content_with_remote_fallback::<AssetIndex>(&idx_ref.url, &path, Some(&idx_ref.sha1))
        .ok_or_else(|| anyhow!("Failed to download {} asset index.", idx_ref.id))
}

pub fn is_library_compatible(lib: &Library) -> bool {
    match &lib.rules {
        None => match &lib.natives {
            None => true,
            Some(n) => n.contains_key(util::mojang_os()),
        },
        Some(rules) => {
            for rule in rules {
                if !rule.action.is_empty() {
                    if let Some(os) = &rule.os {
                        if let Some(name) = &os.name {
                            if rule.action == "allow" {
                                return name == util::mojang_os();
                            } else if rule.action == "disallow" {
                                return name != util::mojang_os();
                            }
                        }
                    }
                }
            }
            true
        }
    }
}

fn sha1_none_if_empty(s: &str) -> Option<&str> {
    if s.is_empty() { None } else { Some(s) }
}

/// Mirrors MojangIndexProcessor.validate(); 4 stages reported via callback.
pub fn validate_mojang(
    common_dir: &Path,
    version: &str,
    on_stage: &(dyn Fn(u32, u32) + Sync),
) -> Result<Vec<Asset>> {
    let manifest = load_version_manifest();
    let vpath = version_json_path(common_dir, version);
    let version_json = if let Some(manifest) = &manifest {
        let entry = manifest
            .versions
            .iter()
            .find(|v| v.id == version)
            .ok_or_else(|| anyhow!("Invalid version: {}.", version))?;
        load_content_with_remote_fallback::<VersionJson>(&entry.url, &vpath, Some(&entry.sha1))
            .ok_or_else(|| anyhow!("Failed to download {} json index.", version))?
    } else if vpath.is_file() {
        serde_json::from_str(&std::fs::read_to_string(&vpath)?)?
    } else {
        return Err(anyhow!(
            "Unable to load version manifest and {} json index does not exist locally.",
            version
        ));
    };

    let asset_index = load_asset_index(common_dir, &version_json)?;
    let mut assets: Vec<Asset> = Vec::new();
    let total_stages = 4;

    // Stage 1: assets
    let object_dir = common_dir.join("assets").join("objects");
    for (name, obj) in &asset_index.objects {
        let prefix = obj.hash.get(0..2).unwrap_or("");
        let path = object_dir.join(prefix).join(&obj.hash);
        if !util::validate_local_file(&path, HashAlgo::SHA1, sha1_none_if_empty(&obj.hash)) {
            assets.push(Asset {
                id: name.clone(),
                hash: obj.hash.clone(),
                algo: HashAlgo::SHA1,
                size: obj.size,
                url: format!("{}/{}/{}", ASSET_RESOURCE_ENDPOINT, prefix, obj.hash),
                path,
            });
        }
    }
    on_stage(1, total_stages);

    // Stage 2: libraries
    let lib_dir = library_dir(common_dir);
    for lib in &version_json.libraries {
        if !is_library_compatible(lib) {
            continue;
        }
        let Some(downloads) = &lib.downloads else {
            continue;
        };
        let artifact: Option<&LibraryArtifact> = if let Some(natives) = &lib.natives {
            let moj_os = util::mojang_os();
            let classifier = natives
                .get(moj_os)
                .map(|c| c.replace("${arch}", &util::process_arch().replace('x', "")));
            match (classifier, &downloads.classifiers) {
                (Some(c), Some(map)) => map.get(&c),
                _ => None,
            }
        } else {
            downloads.artifact.as_ref()
        };
        let Some(artifact) = artifact else { continue };
        let path = lib_dir.join(artifact.path.replace('/', std::path::MAIN_SEPARATOR_STR));
        if !util::validate_local_file(&path, HashAlgo::SHA1, sha1_none_if_empty(&artifact.sha1)) {
            assets.push(Asset {
                id: lib.name.clone(),
                hash: artifact.sha1.clone(),
                algo: HashAlgo::SHA1,
                size: artifact.size,
                url: artifact.url.clone(),
                path,
            });
        }
    }
    on_stage(2, total_stages);

    // Stage 3: client jar
    if let Some(client) = version_json.downloads.as_ref().and_then(|d| d.client.as_ref()) {
        let path = version_jar_path(common_dir, &version_json.id);
        if !util::validate_local_file(&path, HashAlgo::SHA1, sha1_none_if_empty(&client.sha1)) {
            assets.push(Asset {
                id: format!("{} client", version_json.id),
                hash: client.sha1.clone(),
                algo: HashAlgo::SHA1,
                size: client.size,
                url: client.url.clone(),
                path,
            });
        }
    }
    on_stage(3, total_stages);

    // Stage 4: logging config
    if let Some(file) = version_json.logging.as_ref().and_then(|l| l.client.as_ref()).map(|c| &c.file) {
        let path = common_dir.join("assets").join("log_configs").join(&file.id);
        if !util::validate_local_file(&path, HashAlgo::SHA1, sha1_none_if_empty(&file.sha1)) {
            assets.push(Asset {
                id: file.id.clone(),
                hash: file.sha1.clone(),
                algo: HashAlgo::SHA1,
                size: file.size,
                url: file.url.clone(),
                path,
            });
        }
    }
    on_stage(4, total_stages);

    Ok(assets)
}

// ---- Mojang service status -------------------------------------------------

#[derive(Clone, Debug)]
pub struct MojangStatus {
    pub service: String,
    pub name: String,
    pub status: String, // green | yellow | red | grey
    pub essential: bool,
}

pub fn default_statuses() -> Vec<MojangStatus> {
    let rows = [
        ("mojang-multiplayer-session-service", "Multiplayer Session Service", true),
        ("minecraft-skins", "Minecraft Skins", false),
        ("mojang-s-public-api", "Public API", false),
        ("mojang-accounts-website", "Mojang Accounts Website", false),
        ("microsoft-o-auth-server", "Microsoft OAuth Server", true),
        ("xbox-live-auth-server", "Xbox Live Auth Server", true),
        ("xbox-live-gatekeeper", "Xbox Live Gatekeeper", true),
        ("microsoft-minecraft-api", "Minecraft API for Microsoft Accounts", true),
        ("microsoft-minecraft-profile", "Minecraft Profile for Microsoft Accounts", false),
    ];
    rows.iter()
        .map(|(s, n, e)| MojangStatus {
            service: s.to_string(),
            name: n.to_string(),
            status: "grey".into(),
            essential: *e,
        })
        .collect()
}

pub fn status_to_hex(status: &str) -> u32 {
    match status {
        "green" => 0xa5c325,
        "yellow" => 0xeac918,
        "red" => 0xc32625,
        _ => 0x848484,
    }
}

/// Mirrors MojangRestAPI.status().
pub fn fetch_statuses() -> Vec<MojangStatus> {
    let mut list = default_statuses();
    let resp = util::http_quick().get(STATUS_ENDPOINT).send();
    let Ok(resp) = resp else {
        return list;
    };
    if !resp.status().is_success() {
        return list;
    }
    let Ok(entries) = resp.json::<Vec<Value>>() else {
        return list;
    };
    for item in entries {
        let slug = item.get("slug").and_then(|v| v.as_str()).unwrap_or("");
        let st = item.get("status").and_then(|v| v.as_str()).unwrap_or("");
        if let Some(s) = list.iter_mut().find(|s| s.service == slug) {
            s.status = match st {
                "up" => "green".into(),
                "down" => "red".into(),
                _ => "grey".into(),
            };
        }
    }
    list
}

pub fn aggregate_status(statuses: &[MojangStatus]) -> &'static str {
    let mut status = "grey";
    let mut green = 0usize;
    let mut grey = 0usize;
    for s in statuses {
        if s.status == "yellow" && status != "red" {
            status = "yellow";
        } else if s.status == "red" {
            status = "red";
        } else {
            if s.status == "grey" {
                grey += 1;
            }
            green += 1;
        }
    }
    if green == statuses.len() {
        if grey == statuses.len() {
            "grey"
        } else {
            "green"
        }
    } else {
        status
    }
}
