use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use anyhow::{Context, Result, anyhow};
use indexmap::IndexMap;
use regex::Regex;
use serde_json::Value;

use crate::config::{AuthAccount, GameSettings, GraphicsMode, ModConfiguration};
use crate::distro::{HeliosDistribution, HeliosModule, HeliosServer, module_type};
use crate::download::Asset;
use crate::mojang::{self, VersionJson};
use crate::util::{self, HashAlgo, mc_version_at_least};

fn placeholder_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\$\{+(.*)\}").unwrap())
}

fn natives_re() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r".+:natives-([^-]+)(?:-(.+))?").unwrap())
}

fn validate_module_assets(modules: &[HeliosModule], acc: &mut Vec<Asset>, leve: bool) {
    for m in modules {
        // Leve graphics mode only ships the essential mods: optional modules are
        // neither verified nor downloaded until the user switches to Completo.
        if leve && !m.required.value && module_type::is_mod(m.raw.module_type.as_str()) {
            continue;
        }
        let hash = m.raw.artifact.md5.clone().filter(|h| !h.is_empty());
        if !util::validate_local_file(&m.path, HashAlgo::MD5, hash.as_deref()) {
            acc.push(Asset {
                id: m.raw.id.clone(),
                hash: hash.unwrap_or_default(),
                algo: HashAlgo::MD5,
                size: m.raw.artifact.size,
                url: m.raw.artifact.url.clone(),
                path: m.path.clone(),
            });
        }
        if !m.sub_modules.is_empty() {
            validate_module_assets(&m.sub_modules, acc, leve);
        }
    }
}

/// FullRepair validate step: Mojang index + distribution index. Stages 5 total.
pub fn validate_game_files(
    common_dir: &Path,
    instance_dir: &Path,
    distro: &HeliosDistribution,
    server_id: &str,
    leve: bool,
    on_progress: &(dyn Fn(u32) + Sync),
) -> Result<Vec<Asset>> {
    let server = distro
        .server_by_id(server_id)
        .ok_or_else(|| anyhow!("Invalid server id {}", server_id))?;
    let mut assets: Vec<Asset> = Vec::new();
    let stage_cb = |stage: u32, total: u32| {
        on_progress(((stage as f32 / total as f32) * 80.0) as u32);
    };
    let mojang_assets = mojang::validate_mojang(common_dir, &server.raw.minecraft_version, &stage_cb)?;
    assets.extend(mojang_assets);
    let mut distro_assets = Vec::new();
    validate_module_assets(&server.modules, &mut distro_assets, leve);
    assets.extend(distro_assets);
    on_progress(100);
    let _ = instance_dir;
    Ok(assets)
}

pub fn is_forge_gradle_3(mc_version: &str, forge_version: &str) -> bool {
    if mc_version_at_least("1.13", mc_version) {
        return true;
    }
    let Some(forge_ver) = forge_version.split('-').nth(1) else {
        return true;
    };
    let max_fg2 = [14u32, 23, 5, 2847];
    let parts: Vec<u32> = forge_ver.split('.').filter_map(|p| p.parse().ok()).collect();
    if parts.len() < 4 {
        return true;
    }
    for i in 0..4 {
        if parts[i] > max_fg2[i] {
            return true;
        } else if parts[i] < max_fg2[i] {
            return false;
        }
    }
    false
}

/// Mirrors DistributionIndexProcessor.loadModLoaderVersionJson().
pub fn load_mod_loader_version_json(
    common_dir: &Path,
    _distro: &HeliosDistribution,
    server: &HeliosServer,
) -> Result<VersionJson> {
    let modloader = server
        .modules
        .iter()
        .find(|m| module_type::is_mod_loader(&m.raw.module_type))
        .ok_or_else(|| anyhow!("No mod loader found!"))?;

    let is_fabric = modloader.raw.module_type == module_type::FABRIC;
    let fg3 = is_fabric
        || is_forge_gradle_3(
            &server.raw.minecraft_version,
            &modloader.version(),
        );

    if fg3 {
        let manifest_mod = modloader
            .sub_modules
            .iter()
            .find(|m| m.raw.module_type == module_type::VERSION_MANIFEST)
            .ok_or_else(|| anyhow!("No mod loader version manifest module found!"))?;
        let raw = std::fs::read_to_string(&manifest_mod.path)
            .with_context(|| format!("read {}", manifest_mod.path.display()))?;
        return Ok(serde_json::from_str::<VersionJson>(&raw)?);
    }

    // Legacy Forge: version.json is embedded in the modloader jar.
    let file = std::fs::File::open(&modloader.path)
        .with_context(|| format!("open {}", modloader.path.display()))?;
    let mut zip = zip::ZipArchive::new(file)?;
    let mut entry = zip.by_name("version.json")?;
    let mut raw = String::new();
    std::io::Read::read_to_string(&mut entry, &mut raw)?;
    drop(entry);
    let data: VersionJson = serde_json::from_str(&raw)?;
    let write_path = mojang::version_json_path(common_dir, &data.id);
    if let Some(parent) = write_path.parent() {
        std::fs::create_dir_all(parent).ok();
    }
    let _ = std::fs::write(&write_path, &raw);
    Ok(data)
}

// ---------------------------------------------------------------------------
// ProcessBuilder port
// ---------------------------------------------------------------------------

pub fn is_mod_enabled(mod_cfg: Option<&Value>, required: &crate::distro::ReqValues) -> bool {
    match mod_cfg {
        Some(Value::Bool(b)) => *b,
        Some(Value::Object(o)) => o.get("value").and_then(|v| v.as_bool()).unwrap_or(true),
        Some(_) => true,
        None => required.def,
    }
}

fn resolve_mod_configuration(
    mod_cfg: &IndexMap<String, Value>,
    modules: &[HeliosModule],
    leve: bool,
) -> (Vec<HeliosModule>, Vec<HeliosModule>) {
    let mut f_mods = Vec::new();
    let mut l_mods = Vec::new();
    for mdl in modules {
        let t = mdl.raw.module_type.as_str();
        if !module_type::is_mod(t) {
            continue;
        }
        // Leve graphics mode ignores every optional mod, whatever the per-mod
        // toggles say: only the required (essential) mods are launched.
        if leve && !mdl.required.value {
            continue;
        }
        let key = mdl.versionless_maven_identifier();
        let conf = mod_cfg.get(&key);
        let optional = !mdl.required.value;
        let enabled = is_mod_enabled(conf, &mdl.required);
        if !optional || enabled {
            if mdl.has_sub_modules() {
                let empty = IndexMap::new();
                let child_cfg = conf
                    .and_then(|c| c.get("mods"))
                    .and_then(|m| m.as_object())
                    .map(|o| o.iter().map(|(k, v)| (k.clone(), v.clone())).collect::<IndexMap<_, _>>())
                    .unwrap_or(empty);
                let (cf, cl) = resolve_mod_configuration(&child_cfg, &mdl.sub_modules, leve);
                f_mods.extend(cf);
                l_mods.extend(cl);
                if t == module_type::LITE_LOADER {
                    continue;
                }
            }
            if t == module_type::FORGE_MOD || t == module_type::FABRIC_MOD {
                f_mods.push(mdl.clone());
            } else {
                l_mods.push(mdl.clone());
            }
        }
    }
    (f_mods, l_mods)
}

fn extract_zip_entries(
    zip_path: &Path,
    dest_dir: &Path,
    exclusions: &[String],
    basename_only: bool,
) -> Result<()> {
    let file = std::fs::File::open(zip_path)
        .with_context(|| format!("open {}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)?;
    std::fs::create_dir_all(dest_dir)?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry.name().to_string();
        if exclusions.iter().any(|ex| !ex.is_empty() && raw_name.contains(ex)) {
            continue;
        }
        let final_name = if basename_only {
            raw_name.rsplit('/').next().unwrap_or(&raw_name).to_string()
        } else {
            raw_name.clone()
        };
        let mut rel = PathBuf::new();
        for comp in final_name.split(['/', '\\']) {
            if comp.is_empty() || comp == "." || comp == ".." || comp.contains(':') {
                continue;
            }
            rel.push(comp);
        }
        if rel.as_os_str().is_empty() {
            continue;
        }
        let out = dest_dir.join(rel);
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p)?;
        }
        let mut f = std::fs::File::create(&out)?;
        std::io::copy(&mut entry, &mut f)?;
    }
    Ok(())
}

fn resolve_module_libraries(mdl: &HeliosModule, libs: &mut IndexMap<String, String>) {
    if mdl.sub_modules.is_empty() {
        return;
    }
    for sm in &mdl.sub_modules {
        if sm.raw.module_type == module_type::LIBRARY && sm.raw.classpath {
            libs.insert(
                sm.versionless_maven_identifier(),
                sm.path.to_string_lossy().into_owned(),
            );
        }
        resolve_module_libraries(sm, libs);
    }
}

fn resolve_mojang_libraries(
    vanilla: &VersionJson,
    lib_dir: &Path,
    temp_native: &Path,
) -> IndexMap<String, String> {
    let mut libs: IndexMap<String, String> = IndexMap::new();
    std::fs::create_dir_all(temp_native).ok();
    let arch_num = util::process_arch().replace('x', "");
    for lib in &vanilla.libraries {
        if !mojang::is_library_compatible(lib) {
            continue;
        }
        let Some(downloads) = &lib.downloads else {
            continue;
        };
        if let Some(natives) = &lib.natives {
            // Pre-1.19 natives object.
            let Some(classifier_tpl) = natives.get(util::mojang_os()) else {
                continue;
            };
            let classifier = classifier_tpl.replace("${arch}", &arch_num);
            let artifact = downloads
                .classifiers
                .as_ref()
                .and_then(|m| m.get(&classifier));
            let Some(artifact) = artifact else { continue };
            let zip_path = lib_dir.join(artifact.path.replace('/', std::path::MAIN_SEPARATOR_STR));
            let exclusions: Vec<String> = lib
                .extract
                .as_ref()
                .map(|e| e.exclude.clone())
                .unwrap_or_else(|| vec!["META-INF/".to_string()]);
            if let Err(e) = extract_zip_entries(&zip_path, temp_native, &exclusions, false) {
                log::error!("Error while extracting native library {}: {}", lib.name, e);
            }
        } else if lib.name.contains("natives-") {
            // 1.19+ natives artifact.
            let Some(caps) = natives_re().captures(&lib.name) else {
                continue;
            };
            let arch = caps.get(2).map(|m| m.as_str()).unwrap_or("x64");
            if arch != util::process_arch() {
                continue;
            }
            let Some(artifact) = &downloads.artifact else {
                continue;
            };
            let zip_path = lib_dir.join(artifact.path.replace('/', std::path::MAIN_SEPARATOR_STR));
            let exclusions: Vec<String> = lib
                .extract
                .as_ref()
                .map(|e| e.exclude.clone())
                .unwrap_or_else(|| {
                    vec!["META-INF/".to_string(), ".git".to_string(), ".sha1".to_string()]
                });
            if let Err(e) = extract_zip_entries(&zip_path, temp_native, &exclusions, true) {
                log::error!("Error while extracting native library {}: {}", lib.name, e);
            }
            // Keep the natives jar on the classpath as well: modern clients let
            // LWJGL/JNA load and extract their natives from classpath jars
            // (SharedLibraryExtractPath / jna.tmpdir) and 26.4.1 points
            // java.library.path at <natives>/java. Keyed by full name (with
            // classifier) so it never collides with the base library entry.
            libs.insert(lib.name.clone(), zip_path.to_string_lossy().into_owned());
        } else {
            let Some(artifact) = &downloads.artifact else {
                continue;
            };
            if let Some(idx) = lib.name.rfind(':') {
                let key = &lib.name[..idx];
                let to = lib_dir.join(artifact.path.replace('/', std::path::MAIN_SEPARATOR_STR));
                libs.insert(key.to_string(), to.to_string_lossy().into_owned());
            }
        }
    }
    libs
}

fn resolve_server_libraries(server: &HeliosServer) -> IndexMap<String, String> {
    let mut libs: IndexMap<String, String> = IndexMap::new();
    for mdl in &server.modules {
        let t = mdl.raw.module_type.as_str();
        if t == module_type::FORGE_HOSTED || t == module_type::FABRIC || t == module_type::LIBRARY {
            libs.insert(
                mdl.versionless_maven_identifier(),
                mdl.path.to_string_lossy().into_owned(),
            );
            if mdl.has_sub_modules() {
                resolve_module_libraries(mdl, &mut libs);
            }
        }
    }
    libs
}

fn process_class_path_list(list: &mut [String]) {
    for s in list.iter_mut() {
        if let Some(idx) = s.find(".jar") {
            if idx + 4 != s.len() {
                s.truncate(idx + 4);
            }
        }
    }
}

fn classpath_separator() -> &'static str {
    if cfg!(windows) { ";" } else { ":" }
}

struct ClasspathCtx<'a> {
    common_dir: &'a Path,
    lib_dir: &'a Path,
    server: &'a HeliosServer,
    vanilla: &'a VersionJson,
    temp_native: &'a Path,
    using_fabric: bool,
    using_litelloader: bool,
    ll_path: Option<PathBuf>,
    f_mods: &'a [HeliosModule],
}

fn classpath_arg(ctx: &ClasspathCtx<'_>) -> Vec<String> {
    let mut cp: Vec<String> = Vec::new();
    if !mc_version_at_least("1.17", &ctx.server.raw.minecraft_version) || ctx.using_fabric {
        cp.push(
            ctx.common_dir
                .join("versions")
                .join(&ctx.vanilla.id)
                .join(format!("{}.jar", ctx.vanilla.id))
                .to_string_lossy()
                .into_owned(),
        );
    }
    if ctx.using_litelloader {
        if let Some(p) = &ctx.ll_path {
            cp.push(p.to_string_lossy().into_owned());
        }
    }
    let mojang_libs = resolve_mojang_libraries(ctx.vanilla, ctx.lib_dir, ctx.temp_native);
    let mut final_libs = mojang_libs;
    let server_libs = resolve_server_libraries(ctx.server);
    for (k, v) in server_libs {
        final_libs.insert(k, v);
    }
    // Mod-declared libraries (mirrors helios' loop over enabled mods).
    for m in ctx.f_mods {
        if !m.sub_modules.is_empty() && m.raw.module_type != module_type::FABRIC_MOD {
            // helios only adds submodule libraries for top-level library modules;
            // submodule libraries of mods are handled through mod sub-module trees.
        }
    }
    for v in final_libs.values() {
        cp.push(v.clone());
    }
    process_class_path_list(&mut cp);
    cp
}

fn mc_minor_version(mod_manifest: &VersionJson) -> Option<u32> {
    let first = mod_manifest.id.split('-').next()?;
    first.split('.').nth(1)?.parse().ok()
}

fn requires_absolute(mod_manifest: &VersionJson) -> bool {
    if let Some(minor) = mc_minor_version(mod_manifest) {
        if minor <= 9 {
            return false;
        }
    }
    let Some(parts) = mod_manifest.id.split('-').nth(2) else {
        return true;
    };
    let nums: Vec<i64> = parts.split('.').filter_map(|p| p.parse().ok()).collect();
    if nums.len() < 4 {
        return true;
    }
    let min = [14i64, 23, 3, 2655];
    for i in 0..4 {
        if nums[i] < min[i] {
            return false;
        } else if nums[i] > min[i] {
            return true;
        }
    }
    true
}

fn construct_json_mod_list(
    list_type: &str,
    mods: &[HeliosModule],
    common_dir: &Path,
    mod_manifest: &VersionJson,
    write_path: &Path,
) {
    let prefix = if list_type == "forge" && requires_absolute(mod_manifest) {
        "absolute:"
    } else {
        ""
    };
    let root = format!("{}{}", prefix, common_dir.join("modstore").to_string_lossy());
    let ids: Vec<String> = if list_type == "forge" {
        mods.iter().map(|m| m.extensionless_maven_identifier()).collect()
    } else {
        mods.iter().map(|m| m.maven_identifier()).collect()
    };
    let json = serde_json::json!({
        "repositoryRoot": root,
        "modRef": ids
    });
    if let Ok(text) = serde_json::to_string_pretty(&json) {
        let _ = std::fs::write(write_path, text);
    }
}

fn construct_mod_list(
    f_mods: &[HeliosModule],
    using_fabric: bool,
    forge_mod_list_file: &Path,
) -> Vec<String> {
    let write_buffer = f_mods
        .iter()
        .map(|m| {
            if using_fabric {
                m.path.to_string_lossy().into_owned()
            } else {
                m.extensionless_maven_identifier()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    if write_buffer.is_empty() {
        return Vec::new();
    }
    let _ = std::fs::write(forge_mod_list_file, &write_buffer);
    if using_fabric {
        vec![
            "--fabric.addMods".to_string(),
            format!("@{}", forge_mod_list_file.to_string_lossy()),
        ]
    } else {
        vec![
            "--fml.mavenRoots".to_string(),
            PathBuf::from("..").join("..").join("common").join("modstore").to_string_lossy().into_owned(),
            "--fml.modLists".to_string(),
            forge_mod_list_file.to_string_lossy().into_owned(),
        ]
    }
}

fn auto_connect_args(server: &HeliosServer, game: &GameSettings) -> Vec<String> {
    if game.auto_connect && server.raw.autoconnect {
        if mc_version_at_least("1.20", &server.raw.minecraft_version) {
            vec![
                "--quickPlayMultiplayer".to_string(),
                format!("{}:{}", server.hostname, server.port),
            ]
        } else {
            vec![
                "--server".to_string(),
                server.hostname.clone(),
                "--port".to_string(),
                server.port.to_string(),
            ]
        }
    } else {
        Vec::new()
    }
}

pub struct LaunchInputs<'a> {
    pub common_dir: &'a Path,
    pub instance_dir: &'a Path,
    pub server: &'a HeliosServer,
    pub vanilla: &'a VersionJson,
    pub mod_manifest: &'a VersionJson,
    pub account: &'a AuthAccount,
    pub game: &'a GameSettings,
    pub mod_cfg: &'a ModConfiguration,
    pub graphics_mode: GraphicsMode,
    pub java_exec: &'a str,
    pub min_ram: &'a str,
    pub max_ram: &'a str,
    pub jvm_options: &'a [String],
    pub launcher_version: &'a str,
}

#[derive(Clone)]
pub struct LaunchPlan {
    pub java_exec: String,
    pub args: Vec<String>,
    /// Index of the main class inside `args`: everything before it is the JVM
    /// argument prefix (used by `preflight_jvm`).
    pub jvm_args_end: usize,
    pub cwd: PathBuf,
    pub game_dir: PathBuf,
    pub temp_native_path: PathBuf,
}

/// Caps -Xmx to a safe fraction of physical RAM so machines with less memory
/// than the pack author's can still initialize the JVM. Whole GB only -
/// HotSpot rejects fractional units ("-Xmx6.5G" -> "Invalid maximum heap size").

/// Tuned G1 flags for Minecraft's allocation churn plus JDK 25 compact object headers
/// (the distribution requires Java >=25). Cuts GC pause spikes and heap footprint
/// without changing anything the game renders or does.
fn jvm_perf_args(compact_headers: bool) -> &'static [&'static str] {
    // `-XX:+UseCompactObjectHeaders` only exists on JDK 25+ (the 26.4.1 server
    // requires Java 25). Older JVMs (Java 21 for the 1.21.1 server) refuse to
    // start with an unknown -XX flag, so it is only added when supported.
    if compact_headers {
        &[
            "-XX:+UseG1GC",
            "-XX:+ParallelRefProcEnabled",
            "-XX:MaxGCPauseMillis=100",
            "-XX:+UnlockExperimentalVMOptions",
            "-XX:+DisableExplicitGC",
            "-XX:G1NewSizePercent=30",
            "-XX:G1MaxNewSizePercent=40",
            "-XX:G1HeapRegionSize=8M",
            "-XX:G1ReservePercent=20",
            "-XX:G1HeapWastePercent=5",
            "-XX:G1MixedGCCountTarget=4",
            "-XX:InitiatingHeapOccupancyPercent=15",
            "-XX:G1MixedGCLiveThresholdPercent=90",
            "-XX:G1RSetUpdatingPauseTimePercent=5",
            "-XX:SurvivorRatio=32",
            "-XX:+PerfDisableSharedMem",
            "-XX:MaxTenuringThreshold=1",
            "-XX:+UseCompactObjectHeaders",
        ]
    } else {
        &[
            "-XX:+UseG1GC",
            "-XX:+ParallelRefProcEnabled",
            "-XX:MaxGCPauseMillis=100",
            "-XX:+UnlockExperimentalVMOptions",
            "-XX:+DisableExplicitGC",
            "-XX:G1NewSizePercent=30",
            "-XX:G1MaxNewSizePercent=40",
            "-XX:G1HeapRegionSize=8M",
            "-XX:G1ReservePercent=20",
            "-XX:G1HeapWastePercent=5",
            "-XX:G1MixedGCCountTarget=4",
            "-XX:InitiatingHeapOccupancyPercent=15",
            "-XX:G1MixedGCLiveThresholdPercent=90",
            "-XX:G1RSetUpdatingPauseTimePercent=5",
            "-XX:SurvivorRatio=32",
            "-XX:+PerfDisableSharedMem",
            "-XX:MaxTenuringThreshold=1",
        ]
    }
}

fn clamp_max_ram(label: &str, total_gb: f64) -> String {
    if total_gb <= 0.0 {
        return label.to_string();
    }
    let want = crate::config::ram_to_gb(label);
    let mut cap = (total_gb * 0.6).floor().max(1.0);
    // Low-RAM laptops share RAM with the iGPU and the OS; committing 8-9 GB of heap on a
    // 16 GB machine (or 4.8 GB on 8 GB) exhausts physical memory while the atlas reloads.
    if total_gb <= 16.5 {
        cap = cap.min(6.0);
    }
    if total_gb <= 8.5 {
        cap = cap.min(4.0);
    }
    if want > cap {
        log::warn!(
            "Requested max RAM {} exceeds safe limit for {:.0} GB of RAM; using {:.0}G.",
            label, total_gb, cap
        );
        format!("{}G", cap as i64)
    } else {
        label.to_string()
    }
}

pub fn build_launch_plan(inp: &LaunchInputs<'_>) -> Result<LaunchPlan> {
    let server_id = &inp.server.raw.id;
    let max_ram = crate::config::sanitize_ram_label(&clamp_max_ram(
        inp.max_ram,
        crate::config::total_memory_gb(),
    ));
    let mut min_ram = crate::config::sanitize_ram_label(inp.min_ram);
    if crate::config::ram_to_gb(&min_ram) > crate::config::ram_to_gb(&max_ram) {
        // Clamp may have lowered -Xmx below an old -Xms; keep the JVM valid.
        min_ram = "512M".to_string();
    }
    let game_dir = inp.instance_dir.join(server_id);
    std::fs::create_dir_all(&game_dir)?;
    // RenderPearl (26.4.1) only: force OpenGL + block-atlas mipmapping off for
    // integrated GPUs. 1.21.1 has no `preferredGraphicsBackend` option and must
    // keep its normal mipmaps, so this normalization is version-gated.
    let modern_renderpearl = mc_version_at_least("26.4", &inp.server.raw.minecraft_version);
    if modern_renderpearl {
        normalize_graphics_backend_option(&game_dir.join("options.txt"));
    }
    let temp_native = std::env::temp_dir()
        .join(crate::paths::temp_native_folder())
        .join(util::random_hex(16));
    std::fs::create_dir_all(&temp_native)?;
    // Modern (1.19+) launches point java.library.path / LWJGL / JNA / netty at
    // subdirectories of the natives directory; make sure they exist up front.
    for sub in ["java", "lwjgl", "jna", "netty"] {
        std::fs::create_dir_all(temp_native.join(sub))?;
    }

    let forge_mod_list_file = game_dir.join("forgeMods.list");
    let fml_dir = game_dir.join("forgeModList.json");
    let ll_dir = game_dir.join("liteloaderModList.json");
    let lib_path = inp.common_dir.join("libraries");

    let using_fabric = inp
        .server
        .modules
        .iter()
        .any(|m| m.raw.module_type == module_type::FABRIC);
    let leve_mode = inp.graphics_mode == GraphicsMode::Leve;
    let (f_mods, l_mods) = resolve_mod_configuration(&inp.mod_cfg.mods, &inp.server.modules, leve_mode);

    // LiteLoader (top level only)
    let mut using_litelloader = false;
    let mut ll_path: Option<PathBuf> = None;
    for ll in &inp.server.modules {
        if ll.raw.module_type == module_type::LITE_LOADER {
            let enabled = if !ll.required.value {
                is_mod_enabled(inp.mod_cfg.mods.get(&ll.versionless_maven_identifier()), &ll.required)
            } else {
                true
            };
            if enabled && ll.path.exists() {
                using_litelloader = true;
                ll_path = Some(ll.path.clone());
            }
        }
    }

    let mc_113 = mc_version_at_least("1.13", &inp.server.raw.minecraft_version);

    if !mc_113 {
        construct_json_mod_list("forge", &f_mods, inp.common_dir, inp.mod_manifest, &fml_dir);
        if using_litelloader {
            construct_json_mod_list("liteloader", &l_mods, inp.common_dir, inp.mod_manifest, &ll_dir);
        }
    }

    let cp_ctx = ClasspathCtx {
        common_dir: inp.common_dir,
        lib_dir: &lib_path,
        server: inp.server,
        vanilla: inp.vanilla,
        temp_native: &temp_native,
        using_fabric,
        using_litelloader,
        ll_path: ll_path.clone(),
        f_mods: &f_mods,
    };
    let cp = classpath_arg(&cp_ctx);
    let sep = classpath_separator();

    let mut args: Vec<String> = Vec::new();
    if mc_113 {
        let mut raw_args: Vec<Value> = inp
            .vanilla
            .arguments
            .as_ref()
            .map(|a| a.jvm.clone())
            .unwrap_or_default();
        if let Some(mod_args) = &inp.mod_manifest.arguments {
            for a in &mod_args.jvm {
                if let Some(s) = a.as_str() {
                    raw_args.push(Value::String(
                        s.replace("${library_directory}", &lib_path.to_string_lossy())
                            .replace("${classpath_separator}", sep)
                            .replace("${version_name}", &inp.mod_manifest.id),
                    ));
                }
            }
        }
        for f in jvm_perf_args(modern_renderpearl) {
            raw_args.push(Value::String((*f).to_string()));
        }
        raw_args.push(Value::String(format!("-Xmx{}", max_ram)));
        raw_args.push(Value::String(format!("-Xms{}", min_ram)));
        for o in inp.jvm_options {
            raw_args.push(Value::String(o.clone()));
        }
        raw_args.push(Value::String(
            inp.mod_manifest.main_class.clone().unwrap_or_default(),
        ));
        if let Some(v) = &inp.vanilla.arguments {
            raw_args.extend(v.game.clone());
        }

        let mut i: usize = 0;
        while i < raw_args.len() {
            match raw_args[i].clone() {
                Value::Object(obj) => {
                    if let Some(rules) = obj.get("rules").and_then(|r| r.as_array()).cloned() {
                        let mut checksum = 0i32;
                        let mut override_value: Option<Value> = None;
                        for rule in &rules {
                            let action = rule.get("action").and_then(|a| a.as_str()).unwrap_or("");
                            if let Some(os) = rule.get("os") {
                                let name = os.get("name").and_then(|n| n.as_str()).unwrap_or("");
                                let version = os.get("version").and_then(|v| v.as_str());
                                let version_ok = match version {
                                    Some(re) => Regex::new(re)
                                        .map(|r| r.is_match(&util::os_release()))
                                        .unwrap_or(false),
                                    None => true,
                                };
                                if name == util::mojang_os() && version_ok {
                                    if action == "allow" {
                                        checksum += 1;
                                    }
                                } else if action == "disallow" {
                                    checksum += 1;
                                }
                            } else if let Some(features) = rule.get("features") {
                                if features.get("has_custom_resolution").and_then(|v| v.as_bool()) == Some(true) {
                                    if inp.game.fullscreen {
                                        override_value = Some(Value::Array(vec![
                                            Value::String("--fullscreen".into()),
                                            Value::String("true".into()),
                                        ]));
                                    }
                                    checksum += 1;
                                }
                            }
                        }
                        if checksum as usize == rules.len() {
                            let value = override_value
                                .or_else(|| obj.get("value").cloned())
                                .unwrap_or(Value::Null);
                            match value {
                                Value::String(s) => {
                                    raw_args[i] = Value::String(s);
                                    // Reprocess the resolved value (may contain placeholders).
                                    continue;
                                }
                                Value::Array(arr) => {
                                    raw_args.splice(i..=i, arr);
                                    continue;
                                }
                                _ => {
                                    raw_args.remove(i);
                                    continue;
                                }
                            }
                        } else {
                            raw_args.remove(i);
                            continue;
                        }
                    } else {
                        let value = obj.get("value").cloned().unwrap_or(Value::Null);
                        match value {
                            Value::String(s) => {
                                raw_args[i] = Value::String(s);
                                continue;
                            }
                            Value::Array(arr) => {
                                raw_args.splice(i..=i, arr);
                                continue;
                            }
                            _ => {
                                raw_args.remove(i);
                                continue;
                            }
                        }
                    }
                }
                Value::String(s) => {
                    if let Some(caps) = placeholder_re().captures(&s) {
                        let ident = caps.get(1).map(|m| m.as_str().to_string()).unwrap_or_default();
                        let cp_join = cp.join(sep);
                        let replacement: Option<String> = match ident.as_str() {
                            "auth_player_name" => Some(inp.account.display_name.trim().to_string()),
                            "version_name" => Some(inp.server.raw.id.clone()),
                            "game_directory" => Some(game_dir.to_string_lossy().into_owned()),
                            "assets_root" => Some(inp.common_dir.join("assets").to_string_lossy().into_owned()),
                            "assets_index_name" => Some(
                                inp.vanilla
                                    .assets
                                    .clone()
                                    .or_else(|| inp.vanilla.asset_index.as_ref().map(|a| a.id.clone()))
                                    .unwrap_or_default(),
                            ),
                            "auth_uuid" => Some(inp.account.uuid.trim().to_string()),
                            "auth_access_token" => Some(inp.account.access_token.clone()),
                            "user_type" => Some(if inp.account.is_microsoft() { "msa".into() } else { "mojang".into() }),
                            "version_type" => Some(inp.vanilla.kind.clone()),
                            "clientid" => Some(String::new()),
                            "auth_xuid" => Some(String::new()),
                            "resolution_width" => Some(inp.game.res_width.to_string()),
                            "resolution_height" => Some(inp.game.res_height.to_string()),
                            "natives_directory" => Some(
                                placeholder_re()
                                    .replace(&s, temp_native.to_string_lossy().as_ref())
                                    .into_owned(),
                            ),
                            "launcher_name" => Some(
                                placeholder_re().replace(&s, "ArkamonBR").into_owned(),
                            ),
                            "launcher_version" => Some(
                                placeholder_re().replace(&s, inp.launcher_version).into_owned(),
                            ),
                            "classpath" => Some(cp_join.clone()),
                            _ => None,
                        };
                        if let Some(r) = replacement {
                            raw_args[i] = Value::String(r);
                        }
                    }
                    i += 1;
                }
                _ => {
                    i += 1;
                }
            }
        }

        // Auto connect
        for a in auto_connect_args(inp.server, inp.game) {
            raw_args.push(Value::String(a));
        }
        // Mod loader game arguments
        if let Some(mod_args) = &inp.mod_manifest.arguments {
            for a in &mod_args.game {
                if let Some(s) = a.as_str() {
                    raw_args.push(Value::String(s.to_string()));
                } else if let Some(s) = a.get("value").and_then(|v| v.as_str()) {
                    raw_args.push(Value::String(s.to_string()));
                } else if let Some(arr) = a.get("value").and_then(|v| v.as_array()) {
                    for item in arr {
                        if let Some(s) = item.as_str() {
                            raw_args.push(Value::String(s.to_string()));
                        }
                    }
                }
            }
        }

        // Append mod list args
        let mod_args = construct_mod_list(&f_mods, using_fabric, &forge_mod_list_file);
        for s in mod_args {
            raw_args.push(Value::String(s));
        }

        for v in raw_args {
            if let Value::String(s) = v {
                args.push(s);
            }
        }
    } else {
        // 1.12 and below
        args.push("-cp".to_string());
        args.push(cp.join(sep));
        for f in jvm_perf_args(modern_renderpearl) {
            args.push((*f).to_string());
        }
        args.push(format!("-Xmx{}", max_ram));
        args.push(format!("-Xms{}", min_ram));
        for o in inp.jvm_options {
            args.push(o.clone());
        }
        args.push(format!("-Djava.library.path={}", temp_native.to_string_lossy()));
        args.push(inp.mod_manifest.main_class.clone().unwrap_or_default());
        let forge_args = resolve_forge_args_112(inp, &fml_dir, &ll_dir, using_litelloader);
        args.extend(forge_args);
    }

    let redacted: Vec<String> = args
        .iter()
        .map(|a| {
            if a == &inp.account.access_token {
                "**********".to_string()
            } else {
                a.clone()
            }
        })
        .collect();
    log::info!("Launch Arguments: {:?}", redacted);

    let main_class = inp.mod_manifest.main_class.clone().unwrap_or_default();
    let jvm_args_end = if main_class.is_empty() {
        args.len()
    } else {
        args.iter().position(|a| a == &main_class).unwrap_or(args.len())
    };
    Ok(LaunchPlan {
        java_exec: inp.java_exec.to_string(),
        args,
        jvm_args_end,
        cwd: game_dir.clone(),
        game_dir,
        temp_native_path: temp_native,
    })
}

/// Removes inherited environment variables that can break or alter the JVM
/// (leftovers from other launchers/tools: _JAVA_OPTIONS, JAVA_TOOL_OPTIONS...).
fn scrub_java_env(cmd: &mut Command) {
    cmd.env_remove("_JAVA_OPTIONS");
    cmd.env_remove("JAVA_TOOL_OPTIONS");
    cmd.env_remove("JDK_JAVA_OPTIONS");
    cmd.env_remove("JAVA_OPTIONS");
}

/// Runs the JVM with the planned VM arguments and `-version` (console
/// `java.exe`, no window) to catch initialization failures - bad environment
/// options, heap larger than available memory, unknown flags - before the
/// game starts, turning javaw's cryptic dialog into a readable error.
pub fn preflight_jvm(plan: &LaunchPlan) -> std::result::Result<(), String> {
    if plan.jvm_args_end == 0 || plan.jvm_args_end > plan.args.len() {
        return Ok(());
    }
    let java_exe = {
        let p = Path::new(&plan.java_exec);
        let sibling = p.with_file_name("java.exe");
        if cfg!(windows) && sibling.is_file() {
            sibling.to_path_buf()
        } else {
            p.to_path_buf()
        }
    };
    let mut cmd = Command::new(&java_exe);
    cmd.args(&plan.args[..plan.jvm_args_end]);
    cmd.arg("-version");
    cmd.current_dir(&plan.cwd);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    scrub_java_env(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).replace('\r', "");
            let msg: Vec<&str> = err
                .lines()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty())
                .take(3)
                .collect();
            if msg.is_empty() {
                Err(format!("JVM exited with {}", out.status))
            } else {
                Err(msg.join(" | "))
            }
        }
        Err(e) => Err(format!("could not start {}: {}", java_exe.display(), e)),
    }
}

fn resolve_forge_args_112(
    inp: &LaunchInputs<'_>,
    fml_dir: &Path,
    ll_dir: &Path,
    using_litelloader: bool,
) -> Vec<String> {
    let mut mc_args: Vec<String> = inp
        .mod_manifest
        .minecraft_arguments
        .clone()
        .unwrap_or_default()
        .split(' ')
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    for a in mc_args.iter_mut() {
        if let Some(caps) = placeholder_re().captures(a) {
            let ident = caps.get(1).map(|m| m.as_str().to_string()).unwrap_or_default();
            let val: Option<String> = match ident.as_str() {
                "auth_player_name" => Some(inp.account.display_name.trim().to_string()),
                "version_name" => Some(inp.server.raw.id.clone()),
                "game_directory" => Some(inp.game_dir_string()),
                "assets_root" => Some(inp.common_dir.join("assets").to_string_lossy().into_owned()),
                "assets_index_name" => Some(
                    inp.vanilla
                        .assets
                        .clone()
                        .or_else(|| inp.vanilla.asset_index.as_ref().map(|a| a.id.clone()))
                        .unwrap_or_default(),
                ),
                "auth_uuid" => Some(inp.account.uuid.trim().to_string()),
                "auth_access_token" => Some(inp.account.access_token.clone()),
                "user_type" => Some(if inp.account.is_microsoft() { "msa".into() } else { "mojang".into() }),
                "user_properties" => Some("{}".into()),
                "version_type" => Some(inp.vanilla.kind.clone()),
                _ => None,
            };
            if let Some(v) = val {
                *a = v;
            }
        }
    }
    // Auto connect
    for a in auto_connect_args(inp.server, inp.game) {
        mc_args.push(a);
    }
    if inp.game.fullscreen {
        mc_args.push("--fullscreen".into());
        mc_args.push("true".into());
    } else {
        mc_args.push("--width".into());
        mc_args.push(inp.game.res_width.to_string());
        mc_args.push("--height".into());
        mc_args.push(inp.game.res_height.to_string());
    }
    mc_args.push("--modListFile".into());
    let minor = mc_minor_version(inp.mod_manifest).unwrap_or(12);
    if minor <= 9 {
        mc_args.push(
            fml_dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "forgeModList.json".into()),
        );
    } else {
        mc_args.push(format!("absolute:{}", fml_dir.to_string_lossy()));
    }
    if using_litelloader {
        mc_args.push("--modRepo".into());
        mc_args.push(ll_dir.to_string_lossy().into_owned());
        mc_args.insert(0, "com.mumfrey.liteloader.launch.LiteLoaderTweaker".into());
        mc_args.insert(0, "--tweakClass".into());
    }
    mc_args
}

impl<'a> LaunchInputs<'a> {
    fn game_dir_string(&self) -> String {
        self.instance_dir.join(&self.server.raw.id).to_string_lossy().into_owned()
    }
}

// ---------------------------------------------------------------------------
// Spawning
// ---------------------------------------------------------------------------

pub fn cleanup_temp_natives() {
    let dir = std::env::temp_dir().join(crate::paths::temp_native_folder());
    if dir.exists() {
        match std::fs::remove_dir_all(&dir) {
            Ok(_) => log::info!("Cleaned natives directory."),
            Err(e) => log::warn!("Error while cleaning natives directory: {}", e),
        }
    }
}

/// Spawns the JVM process. Detached mirrors child_process.spawn({detached:true}).
pub fn spawn_game(plan: &LaunchPlan, launch_detached: bool) -> Result<Child> {
    log::info!("Launching game: {}", plan.java_exec);
    let mut cmd = Command::new(&plan.java_exec);
    cmd.args(&plan.args);
    cmd.current_dir(&plan.cwd);
    scrub_java_env(&mut cmd);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        if launch_detached {
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
        } else {
            // Hidden console if the selected runtime is java.exe instead of javaw.exe.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
    }
    let _ = launch_detached;
    let mut child = cmd
        .spawn()
        .with_context(|| format!("Failed to launch {}", plan.java_exec))?;

    // Always drain stdout/stderr like Helios does: it feeds the log console and
    // keeps the game from blocking on a full pipe.
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    if let Some(out) = stdout {
        std::thread::spawn(move || {
            let reader = BufReader::new(out);
            for line in reader.lines().map_while(Result::ok) {
                log::info!("[Minecraft] {}", line);
            }
        });
    }
    if let Some(err) = stderr {
        std::thread::spawn(move || {
            let reader = BufReader::new(err);
            for line in reader.lines().map_while(Result::ok) {
                log::error!("[Minecraft] {}", line);
            }
        });
    }
    Ok(child)
}

pub fn cleanup_plan_temp(plan: &LaunchPlan) {
    if plan.temp_native_path.exists() {
        let _ = std::fs::remove_dir_all(&plan.temp_native_path);
    }
}

/// Forces the instance onto the OpenGL graphics backend preference ("opengl").
/// The game's "default" preference tries Vulkan first, which crashes on some
/// GPUs/drivers (e.g. Intel Iris Xe: VK_ERROR_DEVICE_LOST) and this pack also
/// depends on OpenGL (Voxy only runs on OpenGL, Iris shaders are GL). Any other
/// value ("default", "vulkan") is rewritten to "opengl" before the game starts.
/// Also moves Cobblemon's Hide Party Overlay key bind off O (vanilla friends screen).
/// Block-atlas mipmap level the launcher forces on every launch: 0 (no mipmaps).
/// With mip 4 the stitched block atlas is 8192x4096x4 (~170 MB of shared GPU/RAM); with mip 0
/// it stays at 4096x2048x0, which keeps integrated-GPU machines (e.g. Intel Iris Xe) from
/// hanging or crashing during the block atlas upload/reload. Any other value is rewritten to 0.
const MAX_OPTIONS_MIPMAP_LEVEL: u32 = 0;

pub fn normalize_graphics_backend_option(options_path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(options_path) else {
        // First boot: seed the file so the first launch already uses OpenGL and the smaller
        // block atlas instead of Minecraft's defaults (Vulkan + mipmap 4).
        if options_path.parent().map(|p| p.is_dir()).unwrap_or(false) {
            let _ = std::fs::write(
                options_path,
                "preferredGraphicsBackend:\"opengl\"\nmipmapLevels:0\n",
            );
            log::info!("options.txt: seeded opengl backend and mipmapLevels 0");
            return true;
        }
        return false;
    };
    let mut changed = false;
    let mut has_backend = false;
    let mut has_mipmap = false;
    let mut out = String::with_capacity(text.len() + 48);
    for piece in text.split_inclusive('\n') {
        let (line, ending) = if let Some(l) = piece.strip_suffix("\r\n") {
            (l, "\r\n")
        } else if let Some(l) = piece.strip_suffix('\n') {
            (l, "\n")
        } else {
            (piece, "")
        };
        if line.trim_start().starts_with("preferredGraphicsBackend:") {
            has_backend = true;
            let value = line.split_once(':').map(|(_, v)| v.trim()).unwrap_or("");
            if value != "\"opengl\"" {
                out.push_str("preferredGraphicsBackend:\"opengl\"");
                out.push_str(ending);
                changed = true;
                continue;
            }
        }
        if line.trim_start().starts_with("mipmapLevels:") {
            has_mipmap = true;
            let value = line.split_once(':').map(|(_, v)| v.trim()).unwrap_or("");
            let ok = value
                .parse::<u32>()
                .map(|level| level <= MAX_OPTIONS_MIPMAP_LEVEL)
                .unwrap_or(false);
            if !ok {
                out.push_str(&format!("mipmapLevels:{}", MAX_OPTIONS_MIPMAP_LEVEL));
                out.push_str(ending);
                changed = true;
                continue;
            }
        }
        if line.trim_start().starts_with("key_key.cobblemon.hideparty:") {
            let value = line.split_once(':').map(|(_, v)| v.trim()).unwrap_or("");
            if value == "key.keyboard.o" {
                out.push_str("key_key.cobblemon.hideparty:key.keyboard.f10");
                out.push_str(ending);
                changed = true;
                continue;
            }
        }
        out.push_str(piece);
    }
    if !has_backend {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("preferredGraphicsBackend:\"opengl\"\n");
        changed = true;
    }
    if !has_mipmap {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("mipmapLevels:{}\n", MAX_OPTIONS_MIPMAP_LEVEL));
        changed = true;
    }
    if changed {
        let _ = std::fs::write(options_path, out);
        log::info!(
            "options.txt: normalized (OpenGL backend, mipmapLevels = {})",
            MAX_OPTIONS_MIPMAP_LEVEL
        );
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jvm_perf_args_include_gc_and_compact_headers() {
        let args = jvm_perf_args(true);
        assert!(args.contains(&"-XX:+UseG1GC"));
        assert!(args.contains(&"-XX:+UseCompactObjectHeaders"));
        assert!(args.iter().all(|a| a.starts_with("-XX:")));
        // Java 21 (1.21.1 server) rejects unknown -XX flags: no compact headers.
        let legacy = jvm_perf_args(false);
        assert!(legacy.contains(&"-XX:+UseG1GC"));
        assert!(!legacy.contains(&"-XX:+UseCompactObjectHeaders"));
        assert!(legacy.iter().all(|a| a.starts_with("-XX:")));
    }

    #[test]
    fn options_graphics_backend_forced_opengl() {
        let base = std::env::temp_dir().join(format!("arkamon_test_opts_{}", crate::util::random_hex(8)));
        std::fs::create_dir_all(&base).unwrap();
        let p = base.join("options.txt");
        // "default" tries Vulkan first in 26.4.1; rewrite to OpenGL.
        std::fs::write(&p, "version:5141\r\npreferredGraphicsBackend:\"default\"\r\nfov:0.0\r\n").unwrap();
        assert!(normalize_graphics_backend_option(&p));
        let txt = std::fs::read_to_string(&p).unwrap();
        assert!(txt.contains("preferredGraphicsBackend:\"opengl\"\r\n"));
        assert!(txt.contains("fov:0.0"));
        assert!(!normalize_graphics_backend_option(&p));
        // Explicit Vulkan (and any other non-opengl value) is also rewritten.
        std::fs::write(&p, "preferredGraphicsBackend:\"vulkan\"\n").unwrap();
        assert!(normalize_graphics_backend_option(&p));
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "preferredGraphicsBackend:\"opengl\"\nmipmapLevels:0\n"
        );
        // Missing key gets an explicit opengl line appended.
        std::fs::write(&p, "fov:0.0\n").unwrap();
        assert!(normalize_graphics_backend_option(&p));
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "fov:0.0\npreferredGraphicsBackend:\"opengl\"\nmipmapLevels:0\n"
        );
        assert!(!normalize_graphics_backend_option(&p));
        std::fs::write(&p, "fov:0.0").unwrap();
        assert!(normalize_graphics_backend_option(&p));
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "fov:0.0\npreferredGraphicsBackend:\"opengl\"\nmipmapLevels:0\n"
        );
        // Missing file is seeded so the first boot already gets opengl + mipmap 0.
        let missing = base.join("missing.txt");
        assert!(normalize_graphics_backend_option(&missing));
        assert_eq!(
            std::fs::read_to_string(&missing).unwrap(),
            "preferredGraphicsBackend:\"opengl\"\nmipmapLevels:0\n"
        );
        assert!(!normalize_graphics_backend_option(&missing));
        // A path whose parent directory does not exist is left alone.
        assert!(!normalize_graphics_backend_option(&base.join("nodir").join("options.txt")));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn options_mipmap_level_capped_for_integrated_gpus() {
        let base = std::env::temp_dir().join(format!("arkamon_test_opts_{}", crate::util::random_hex(8)));
        std::fs::create_dir_all(&base).unwrap();
        let p = base.join("options.txt");
        std::fs::write(&p, "preferredGraphicsBackend:\"opengl\"\nmipmapLevels:4\n").unwrap();
        assert!(normalize_graphics_backend_option(&p));
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "preferredGraphicsBackend:\"opengl\"\nmipmapLevels:0\n"
        );
        assert!(!normalize_graphics_backend_option(&p));
        // Mesmo valores baixos (1/2) sao forçados para 0.
        std::fs::write(&p, "preferredGraphicsBackend:\"opengl\"\nmipmapLevels:1\n").unwrap();
        assert!(normalize_graphics_backend_option(&p));
        assert_eq!(
            std::fs::read_to_string(&p).unwrap(),
            "preferredGraphicsBackend:\"opengl\"\nmipmapLevels:0\n"
        );
        assert!(!normalize_graphics_backend_option(&p));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn options_cobblemon_hideparty_key_migrated() {
        let base = std::env::temp_dir().join(format!("arkamon_test_opts_{}", crate::util::random_hex(8)));
        std::fs::create_dir_all(&base).unwrap();
        let p = base.join("options.txt");
        std::fs::write(&p, "preferredGraphicsBackend:\"opengl\"\nkey_key.friends:key.keyboard.o\nkey_key.cobblemon.hideparty:key.keyboard.o\n").unwrap();
        assert!(normalize_graphics_backend_option(&p));
        let txt = std::fs::read_to_string(&p).unwrap();
        assert!(txt.contains("key_key.cobblemon.hideparty:key.keyboard.f10\n"));
        assert!(txt.contains("key_key.friends:key.keyboard.o\n"));
        assert!(!normalize_graphics_backend_option(&p));
        // Any other custom binding is left alone.
        std::fs::write(&p, "preferredGraphicsBackend:\"opengl\"\nmipmapLevels:0\nkey_key.cobblemon.hideparty:key.keyboard.apostrophe\n").unwrap();
        assert!(!normalize_graphics_backend_option(&p));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn clamp_uses_whole_gb() {
        // 12 GB machine reporting ~11.2 GB usable: 60% = 6.72 -> 6G (was "6.5G").
        assert_eq!(clamp_max_ram("8G", 11.2), "6G");
        assert_eq!(clamp_max_ram("9G", 16.0), "6G");
        assert_eq!(clamp_max_ram("8G", 16.0), "6G");
        assert_eq!(clamp_max_ram("6G", 16.0), "6G");
        assert_eq!(clamp_max_ram("10G", 32.0), "10G");
        assert_eq!(clamp_max_ram("8G", 8.0), "4G");
        assert_eq!(clamp_max_ram("4G", 11.2), "4G");
        assert_eq!(clamp_max_ram("6G", 0.0), "6G");
    }

    #[test]
    fn graphics_mode_leve_only_uses_required_mods() {
        let raw_json = r#"{
          "version": "1.0.0",
          "servers": [{
            "id": "Test-1.21.1",
            "name": "Test",
            "address": "127.0.0.1:25565",
            "minecraftVersion": "1.21.1",
            "mainServer": true,
            "modules": [
              {"id": "generated.fabricmod:reqmod:1.0@jar", "name": "Req", "type": "FabricMod", "classpath": true, "required": {"value": true, "def": true}, "artifact": {"size": 1, "MD5": "d41d8cd98f00b204e9800998ecf8427e", "url": "https://example.invalid/req.jar", "path": null}, "subModules": []},
              {"id": "generated.fabricmod:optmod:2.0@jar", "name": "Opt", "type": "FabricMod", "classpath": true, "required": {"value": false, "def": true}, "artifact": {"size": 1, "MD5": "d41d8cd98f00b204e9800998ecf8427e", "url": "https://example.invalid/opt.jar", "path": null}, "subModules": []}
            ]
          }]
        }"#;
        let raw: crate::distro::Distribution = serde_json::from_str(raw_json).unwrap();
        let distro = HeliosDistribution::new(raw, Path::new("C:/ark_none_common"), Path::new("C:/ark_none_inst"));
        let server = &distro.servers[0];
        let cfg = IndexMap::new();
        let (completo, _) = resolve_mod_configuration(&cfg, &server.modules, false);
        assert_eq!(completo.len(), 2);
        let (leve, _) = resolve_mod_configuration(&cfg, &server.modules, true);
        assert_eq!(leve.len(), 1);
        assert_eq!(leve[0].raw.id, "generated.fabricmod:reqmod:1.0@jar");
        let mut leve_assets = Vec::new();
        validate_module_assets(&server.modules, &mut leve_assets, true);
        assert!(leve_assets.iter().any(|a| a.id == "generated.fabricmod:reqmod:1.0@jar"));
        assert!(leve_assets.iter().all(|a| a.id != "generated.fabricmod:optmod:2.0@jar"));
        let mut all_assets = Vec::new();
        validate_module_assets(&server.modules, &mut all_assets, false);
        assert!(all_assets.iter().any(|a| a.id == "generated.fabricmod:optmod:2.0@jar"));
        // The 1.21.1 server runs on Java 21: no JDK 25-only perf flags.
        assert!(!mc_version_at_least("26.4", &server.raw.minecraft_version));
        assert!(mc_version_at_least("26.4", "26.4.1"));
    }
}
