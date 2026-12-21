use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, anyhow};
use serde::{Deserialize, Serialize};

use crate::maven::{self, MavenComponents};
use crate::util::{self, mc_version_at_least};

pub const REMOTE_DISTRO_URL: &str = "https://helios-files.geekcorner.eu.org/distribution.json";

pub mod module_type {
    pub const LIBRARY: &str = "Library";
    pub const FORGE_HOSTED: &str = "ForgeHosted";
    pub const FORGE: &str = "Forge";
    pub const FABRIC: &str = "Fabric";
    pub const LITE_LOADER: &str = "LiteLoader";
    pub const FORGE_MOD: &str = "ForgeMod";
    pub const FABRIC_MOD: &str = "FabricMod";
    pub const LITE_MOD: &str = "LiteMod";
    pub const FILE: &str = "File";
    pub const VERSION_MANIFEST: &str = "VersionManifest";

    pub fn is_mod(t: &str) -> bool {
        matches!(t, FORGE_MOD | LITE_MOD | LITE_LOADER | FABRIC_MOD)
    }
    pub fn is_mod_loader(t: &str) -> bool {
        matches!(t, FORGE_HOSTED | FORGE | FABRIC)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct DiscordDistro {
    #[serde(rename = "clientId", default)]
    pub client_id: String,
    #[serde(rename = "smallImageText", default)]
    pub small_image_text: String,
    #[serde(rename = "smallImageKey", default)]
    pub small_image_key: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct ServerDiscord {
    #[serde(rename = "shortId", default)]
    pub short_id: String,
    #[serde(rename = "largeImageKey", default)]
    pub large_image_key: String,
    #[serde(rename = "largeImageText", default)]
    pub large_image_text: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct RamOptions {
    #[serde(default)]
    pub recommended: f64,
    #[serde(default)]
    pub minimum: f64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct JavaVersionProps {
    #[serde(default)]
    pub distribution: Option<String>,
    #[serde(default)]
    pub supported: Option<String>,
    #[serde(rename = "suggestedMajor", default)]
    pub suggested_major: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct JavaPlatformOptions {
    #[serde(flatten)]
    pub props: JavaVersionProps,
    #[serde(default)]
    pub platform: String,
    #[serde(default)]
    pub architecture: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct JavaOptions {
    #[serde(flatten)]
    pub props: JavaVersionProps,
    #[serde(rename = "platformOptions", default)]
    pub platform_options: Vec<JavaPlatformOptions>,
    #[serde(default)]
    pub ram: Option<RamOptions>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Required {
    #[serde(default)]
    pub value: Option<bool>,
    #[serde(rename = "def", default)]
    pub def: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Artifact {
    #[serde(default)]
    pub size: u64,
    #[serde(rename = "MD5", default)]
    pub md5: Option<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct DistroModule {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(rename = "type", default)]
    pub module_type: String,
    #[serde(default = "default_true")]
    pub classpath: bool,
    #[serde(default)]
    pub required: Option<Required>,
    #[serde(default)]
    pub artifact: Artifact,
    #[serde(rename = "subModules", default)]
    pub sub_modules: Vec<DistroModule>,
}

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Server {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub address: String,
    #[serde(rename = "minecraftVersion", default)]
    pub minecraft_version: String,
    #[serde(rename = "javaOptions", default)]
    pub java_options: Option<JavaOptions>,
    #[serde(default)]
    pub discord: Option<ServerDiscord>,
    #[serde(rename = "mainServer", default)]
    pub main_server: bool,
    #[serde(default = "default_true")]
    pub autoconnect: bool,
    #[serde(default)]
    pub modules: Vec<DistroModule>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Distribution {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub rss: Option<String>,
    #[serde(default)]
    pub discord: Option<DiscordDistro>,
    #[serde(default)]
    pub servers: Vec<Server>,
}

#[derive(Clone, Debug, Default)]
pub struct EffectiveJava {
    pub supported: String,
    pub distribution: String,
    pub suggested_major: u32,
}

impl EffectiveJava {
    pub fn as_props(&self) -> JavaVersionProps {
        JavaVersionProps {
            distribution: Some(self.distribution.clone()),
            supported: Some(self.supported.clone()),
            suggested_major: Some(self.suggested_major),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ReqValues {
    pub value: bool,
    pub def: bool,
}

#[derive(Clone, Debug)]
pub struct HeliosModule {
    pub raw: DistroModule,
    pub maven: Option<MavenComponents>,
    pub required: ReqValues,
    pub path: PathBuf,
    pub sub_modules: Vec<HeliosModule>,
}

fn rel_path(s: &str) -> PathBuf {
    let mut p = PathBuf::new();
    for seg in s.split(['/', '\\']) {
        if !seg.is_empty() && seg != "." {
            p.push(seg);
        }
    }
    p
}

impl HeliosModule {
    pub fn new(raw: &DistroModule, server_id: &str, common_dir: &Path, instance_dir: &Path) -> Self {
        let maven = if raw.module_type == module_type::VERSION_MANIFEST {
            None
        } else if raw.module_type == module_type::FILE && raw.artifact.path.is_some() {
            None
        } else {
            maven::get_maven_components(&raw.id, "jar")
        };

        let required = match &raw.required {
            Some(r) => ReqValues {
                value: r.value.unwrap_or(true),
                def: r.def.unwrap_or(true),
            },
            None => ReqValues {
                value: true,
                def: true,
            },
        };

        let path = if raw.module_type == module_type::VERSION_MANIFEST {
            common_dir
                .join("versions")
                .join(&raw.id)
                .join(format!("{}.json", raw.id))
        } else {
            let relative: PathBuf = match &raw.artifact.path {
                Some(p) => rel_path(p),
                None => match &maven {
                    Some(m) => rel_path(&maven::maven_components_as_normalized_path(m)),
                    None => PathBuf::new(),
                },
            };
            match raw.module_type.as_str() {
                module_type::LIBRARY
                | module_type::FORGE
                | module_type::FORGE_HOSTED
                | module_type::FABRIC
                | module_type::LITE_LOADER => common_dir.join("libraries").join(relative),
                module_type::FORGE_MOD | module_type::LITE_MOD => {
                    common_dir.join("modstore").join(relative)
                }
                module_type::FABRIC_MOD => common_dir.join("mods").join("fabric").join(relative),
                _ => instance_dir.join(server_id).join(relative),
            }
        };

        let sub_modules = raw
            .sub_modules
            .iter()
            .map(|m| HeliosModule::new(m, server_id, common_dir, instance_dir))
            .collect();

        HeliosModule {
            raw: raw.clone(),
            maven,
            required,
            path,
            sub_modules,
        }
    }

    pub fn has_maven(&self) -> bool {
        self.maven.is_some()
    }

    pub fn version(&self) -> String {
        self.maven
            .as_ref()
            .map(|m| m.version.clone())
            .unwrap_or_default()
    }

    pub fn maven_identifier(&self) -> String {
        self.maven
            .as_ref()
            .map(maven::maven_components_to_identifier)
            .unwrap_or_else(|| self.raw.id.clone())
    }

    pub fn extensionless_maven_identifier(&self) -> String {
        self.maven
            .as_ref()
            .map(maven::maven_components_to_extensionless)
            .unwrap_or_else(|| self.raw.id.clone())
    }

    pub fn versionless_maven_identifier(&self) -> String {
        self.maven
            .as_ref()
            .map(maven::maven_components_to_versionless)
            .unwrap_or_else(|| self.raw.id.clone())
    }

    pub fn has_sub_modules(&self) -> bool {
        !self.sub_modules.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct HeliosServer {
    pub raw: Server,
    pub hostname: String,
    pub port: u16,
    pub effective_java: EffectiveJava,
    pub modules: Vec<HeliosModule>,
}

impl HeliosServer {
    pub fn new(raw: &Server, common_dir: &Path, instance_dir: &Path) -> Self {
        let (hostname, port) = parse_address(&raw.address).unwrap_or_else(|_| (raw.address.clone(), 25565));
        let effective_java = parse_effective_java(raw);
        let modules = raw
            .modules
            .iter()
            .map(|m| HeliosModule::new(m, &raw.id, common_dir, instance_dir))
            .collect();
        HeliosServer {
            raw: raw.clone(),
            hostname,
            port,
            effective_java,
            modules,
        }
    }
}

pub fn parse_address(address: &str) -> Result<(String, u16)> {
    if let Some((host, port_str)) = address.rsplit_once(':') {
        let port: u16 = port_str
            .parse()
            .map_err(|_| anyhow!("Malformed server address. Port must be an integer!"))?;
        Ok((host.to_string(), port))
    } else {
        Ok((address.to_string(), 25565))
    }
}

fn default_java_version(mc_version: &str) -> (&'static str, u32) {
    if mc_version_at_least("1.20.5", mc_version) {
        (">=21.x", 21)
    } else if mc_version_at_least("1.17", mc_version) {
        (">=17.x", 17)
    } else {
        ("8.x", 8)
    }
}

fn parse_effective_java(server: &Server) -> EffectiveJava {
    let (default_range, default_major) = default_java_version(&server.minecraft_version);
    let platform = util::process_platform();
    let arch = util::process_arch();

    let mut exact: Option<JavaVersionProps> = None;
    let mut plat: Option<JavaVersionProps> = None;

    if let Some(jo) = &server.java_options {
        for opt in &jo.platform_options {
            if opt.platform == platform {
                if opt.architecture.as_deref() == Some(arch) {
                    exact = Some(opt.props.clone());
                } else {
                    plat = Some(opt.props.clone());
                }
            }
        }
        // Mirrors the JS loop where the lowest-index entry overwrites every field.
        let chosen = exact.or(plat).unwrap_or_else(|| jo.props.clone());
        EffectiveJava {
            supported: chosen.supported.unwrap_or_else(|| default_range.to_string()),
            distribution: chosen.distribution.unwrap_or_else(|| "TEMURIN".to_string()),
            suggested_major: chosen.suggested_major.unwrap_or(default_major),
        }
    } else {
        EffectiveJava {
            supported: default_range.to_string(),
            distribution: "TEMURIN".to_string(),
            suggested_major: default_major,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HeliosDistribution {
    pub raw: Distribution,
    pub servers: Vec<HeliosServer>,
    main_index: usize,
}

impl HeliosDistribution {
    pub fn new(mut raw: Distribution, common_dir: &Path, instance_dir: &Path) -> Self {
        let mut main_index = None;
        for (i, s) in raw.servers.iter_mut().enumerate() {
            if main_index.is_none() {
                if s.main_server {
                    main_index = Some(i);
                }
            } else {
                s.main_server = false;
            }
        }
        let main_index = match main_index {
            Some(i) => i,
            None => {
                if !raw.servers.is_empty() {
                    raw.servers[0].main_server = true;
                }
                0
            }
        };
        let servers = raw
            .servers
            .iter()
            .map(|s| HeliosServer::new(s, common_dir, instance_dir))
            .collect();
        HeliosDistribution {
            raw,
            servers,
            main_index,
        }
    }

    pub fn main_server(&self) -> Option<&HeliosServer> {
        self.servers.get(self.main_index)
    }

    pub fn server_by_id(&self, id: &str) -> Option<&HeliosServer> {
        self.servers.iter().find(|s| s.raw.id == id)
    }
}

struct ApiState {
    common_dir: PathBuf,
    instance_dir: PathBuf,
    raw: Option<Distribution>,
    built: Option<HeliosDistribution>,
}

pub struct DistributionApi {
    launcher_dir: PathBuf,
    remote_url: String,
    dev_mode: AtomicBool,
    state: Mutex<ApiState>,
}

impl DistributionApi {
    pub fn new(launcher_dir: &Path, common_dir: &Path, instance_dir: &Path, remote_url: &str) -> Self {
        DistributionApi {
            launcher_dir: launcher_dir.to_path_buf(),
            remote_url: remote_url.to_string(),
            dev_mode: AtomicBool::new(false),
            state: Mutex::new(ApiState {
                common_dir: common_dir.to_path_buf(),
                instance_dir: instance_dir.to_path_buf(),
                raw: None,
                built: None,
            }),
        }
    }

    pub fn set_dirs(&self, common_dir: &Path, instance_dir: &Path) {
        let mut st = self.state.lock().unwrap();
        st.common_dir = common_dir.to_path_buf();
        st.instance_dir = instance_dir.to_path_buf();
        if let Some(raw) = st.raw.clone() {
            st.built = Some(HeliosDistribution::new(raw, &st.common_dir, &st.instance_dir));
        }
    }

    pub fn set_dev_mode(&self, dev: bool) {
        self.dev_mode.store(dev, Ordering::SeqCst);
    }

    pub fn is_dev_mode(&self) -> bool {
        self.dev_mode.load(Ordering::SeqCst)
    }

    pub fn get(&self) -> Option<HeliosDistribution> {
        self.state.lock().unwrap().built.clone()
    }

    fn distro_file(&self) -> PathBuf {
        if self.is_dev_mode() {
            self.launcher_dir.join("distribution_dev.json")
        } else {
            self.launcher_dir.join("distribution.json")
        }
    }

    fn pull_remote(&self) -> Option<Distribution> {
        if self.remote_url.is_empty() {
            return None;
        }
        let res = util::http_quick()
            .get(&self.remote_url)
            .header(reqwest::header::CACHE_CONTROL, "no-cache")
            .send();
        let resp = match res {
            Ok(r) => r,
            Err(e) => {
                log::warn!("Pull Remote failed: {}", e);
                return None;
            }
        };
        if !resp.status().is_success() {
            log::warn!("Pull Remote failed: HTTP {}", resp.status());
            return None;
        }
        match resp.json::<Distribution>() {
            Ok(d) => Some(d),
            Err(e) => {
                log::warn!("Pull Remote parse failed: {}", e);
                None
            }
        }
    }

    fn pull_local(&self) -> Option<Distribution> {
        let path = self.distro_file();
        let raw = std::fs::read_to_string(&path).ok()?;
        match serde_json::from_str::<Distribution>(&raw) {
            Ok(d) => Some(d),
            Err(e) => {
                log::error!("Malformed distribution file at {}: {}", path.display(), e);
                None
            }
        }
    }

    fn write_local(&self, distro: &Distribution) {
        let path = self.distro_file();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).ok();
        }
        if let Ok(json) = serde_json::to_string_pretty(distro) {
            let _ = std::fs::write(path, json);
        }
    }

    fn install(&self, raw: Distribution) -> HeliosDistribution {
        let mut st = self.state.lock().unwrap();
        let built = HeliosDistribution::new(raw.clone(), &st.common_dir, &st.instance_dir);
        st.raw = Some(raw);
        st.built = Some(built.clone());
        built
    }

    /// Mirrors DistroAPI.getDistribution() in the preloader.
    pub fn load_initial(&self) -> Result<HeliosDistribution> {
        if let Some(d) = self.get() {
            return Ok(d);
        }
        let distro = if !self.is_dev_mode() {
            match self.pull_remote() {
                Some(d) => {
                    self.write_local(&d);
                    d
                }
                None => self
                    .pull_local()
                    .ok_or_else(|| anyhow!("FATAL: Unable to load distribution from remote server or local disk."))?,
            }
        } else {
            self.pull_local()
                .ok_or_else(|| anyhow!("FATAL: Unable to load distribution from local disk."))?
        };
        Ok(self.install(distro))
    }

    /// Mirrors DistroAPI.refreshDistributionOrFallback().
    pub fn refresh_or_fallback(&self) -> Result<HeliosDistribution> {
        if !self.is_dev_mode() {
            if let Some(d) = self.pull_remote() {
                self.write_local(&d);
                return Ok(self.install(d));
            }
        }
        if let Some(d) = self.get() {
            log::warn!("Failed to refresh distribution, falling back to current load.");
            return Ok(d);
        }
        self.load_initial()
    }

    pub fn refresh_local(&self) -> Result<HeliosDistribution> {
        let d = self
            .pull_local()
            .ok_or_else(|| anyhow!("FATAL: Unable to load distribution from local disk."))?;
        Ok(self.install(d))
    }
}
