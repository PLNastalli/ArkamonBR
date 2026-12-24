use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow};
use serde::Deserialize;

use crate::download::Asset;
use crate::paths;
use crate::util::{self, HashAlgo};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JavaVersion {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl JavaVersion {
    pub fn to_semver_string(&self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Clone, Debug)]
pub struct JvmDetails {
    pub semver: JavaVersion,
    pub semver_str: String,
    pub vendor: String,
    pub path: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct HotSpotSettings {
    pub java_version: String,
    pub java_vendor: String,
    pub data_model: String,
    pub os_arch: String,
}

pub fn parse_java_runtime_version(ver: &str) -> Option<JavaVersion> {
    let s = ver.trim().trim_matches('"');
    if s.is_empty() {
        return None;
    }
    let legacy = s.starts_with("1.");
    let rest = if legacy { &s[2..] } else { s };
    let nums: Vec<&str> = rest.split(['.', '_', '-', '+', ' ']).collect();
    let major: u32 = nums.first()?.parse().ok()?;
    let minor: u32 = nums.get(1).and_then(|x| x.parse().ok()).unwrap_or(0);
    let patch: u32 = nums.get(2).and_then(|x| x.parse().ok()).unwrap_or(0);
    Some(JavaVersion { major, minor, patch })
}

fn fill_version(part: &str) -> String {
    let nums: Vec<&str> = part.split('.').filter(|s| !s.is_empty()).collect();
    let a = nums.first().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let b = nums.get(1).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let c = nums.get(2).and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    format!("{}.{}.{}", a, b, c)
}

fn bump_wildcard(part: &str) -> String {
    let nums: Vec<&str> = part.split('.').filter(|s| !s.is_empty()).collect();
    if nums.len() <= 1 {
        let a = nums.first().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
        format!("{}.0.0", a + 1)
    } else {
        let a = nums[0].parse::<u64>().unwrap_or(0);
        let b = nums[1].parse::<u64>().unwrap_or(0);
        format!("{}.{}.0", a, b + 1)
    }
}

fn normalize_token(token: &str) -> String {
    let t = token.trim();
    if t.is_empty() {
        return String::new();
    }
    if t == "*" || t == "x" || t == "X" {
        return "*".into();
    }
    let (op, rest) = if let Some(r) = t.strip_prefix(">=") {
        (">=", r)
    } else if let Some(r) = t.strip_prefix("<=") {
        ("<=", r)
    } else if let Some(r) = t.strip_prefix('>') {
        (">", r)
    } else if let Some(r) = t.strip_prefix('<') {
        ("<", r)
    } else if let Some(r) = t.strip_prefix('=') {
        ("=", r)
    } else if let Some(r) = t.strip_prefix('^') {
        ("^", r)
    } else if let Some(r) = t.strip_prefix('~') {
        ("~", r)
    } else {
        ("", t)
    };
    let rest = rest.trim();
    if rest.ends_with(".x") || rest.ends_with(".*") || rest.ends_with(".X") {
        let base = &rest[..rest.len() - 2];
        let low = fill_version(base);
        let high = bump_wildcard(base);
        return match op {
            "" | "=" => format!(">={}, <{}", low, high),
            ">=" => format!(">={}", low),
            ">" => format!(">={}", high),
            "<" => format!("<{}", low),
            "<=" => format!("<{}", high),
            other => format!("{}{}", other, low),
        };
    }
    if rest.eq_ignore_ascii_case("x") {
        return "*".into();
    }
    format!("{}{}", if op.is_empty() { "=" } else { op }, fill_version(rest))
}

pub fn normalize_range(range: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for token in range.split_whitespace() {
        for sub in token.split(',') {
            let n = normalize_token(sub);
            if n.is_empty() {
                continue;
            }
            if n == "*" {
                return "*".into();
            }
            out.push(n);
        }
    }
    if out.is_empty() {
        "*".into()
    } else {
        out.join(", ")
    }
}

pub fn satisfies(version: &str, range: &str) -> bool {
    let normalized = normalize_range(range);
    if normalized == "*" {
        return true;
    }
    let Ok(req) = semver::VersionReq::parse(&normalized) else {
        log::warn!("Failed to parse semver range '{}' (normalized '{}')", range, normalized);
        return false;
    };
    let Ok(v) = semver::Version::parse(version) else {
        return false;
    };
    req.matches(&v)
}

pub fn get_hotspot_settings(exec_path: &Path) -> Option<HotSpotSettings> {
    if !exec_path.is_file() {
        return None;
    }
    let mut exe = exec_path.to_path_buf();
    if let Some(name) = exec_path.file_name().and_then(|n| n.to_str()) {
        if name.eq_ignore_ascii_case("javaw.exe") {
            exe = exec_path.with_file_name("java.exe");
        }
    }
    let mut cmd = Command::new(&exe);
    cmd.args(["-XshowSettings:properties", "-version"])
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Never flash a console window when probing Java from the GUI launcher.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().ok()?;
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut settings = HotSpotSettings::default();
    for line in text.lines() {
        if line.starts_with("        ") {
            continue;
        }
        let trimmed = line.strip_prefix("    ").unwrap_or(line);
        if trimmed == line {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim().to_string();
            match key {
                "java.version" => settings.java_version = val,
                "java.vendor" => settings.java_vendor = val,
                "sun.arch.data.model" => settings.data_model = val,
                "os.arch" => settings.os_arch = val,
                _ => {}
            }
        }
    }
    if settings.java_version.is_empty() {
        None
    } else {
        Some(settings)
    }
}

pub fn filter_applicable_jvms(entries: Vec<(PathBuf, HotSpotSettings)>, range: &str) -> Vec<JvmDetails> {
    let arm = util::process_arch() == "arm64";
    let mut out: Vec<JvmDetails> = Vec::new();
    for (path, settings) in entries {
        if settings.data_model.parse::<u32>().unwrap_or(0) != 64 {
            continue;
        }
        if arm && settings.os_arch != "aarch64" {
            continue;
        }
        let Some(parsed) = parse_java_runtime_version(&settings.java_version) else {
            continue;
        };
        let semver_str = parsed.to_semver_string();
        if !satisfies(&semver_str, range) {
            continue;
        }
        out.push(JvmDetails {
            semver: parsed,
            semver_str,
            vendor: settings.java_vendor,
            path,
        });
    }
    rank_applicable_jvms(&mut out);
    out
}

pub fn rank_applicable_jvms(details: &mut [JvmDetails]) {
    details.sort_by(|a, b| {
        if a.semver.major != b.semver.major {
            return b.semver.major.cmp(&a.semver.major);
        }
        if a.semver.minor != b.semver.minor {
            return b.semver.minor.cmp(&a.semver.minor);
        }
        if a.semver.patch != b.semver.patch {
            return b.semver.patch.cmp(&a.semver.patch);
        }
        let a_jdk = a.path.to_string_lossy().to_lowercase().contains("jdk");
        let b_jdk = b.path.to_string_lossy().to_lowercase().contains("jdk");
        match (a_jdk, b_jdk) {
            (true, true) => std::cmp::Ordering::Equal,
            (true, false) => std::cmp::Ordering::Greater,
            (false, _) => std::cmp::Ordering::Less,
        }
    });
}

pub fn java_exec_from_root(root: &Path) -> PathBuf {
    if cfg!(target_os = "windows") {
        root.join("bin").join("javaw.exe")
    } else if cfg!(target_os = "macos") {
        root.join("Contents").join("Home").join("bin").join("java")
    } else {
        root.join("bin").join("java")
    }
}

pub fn ensure_java_dir_is_root(dir: &Path) -> PathBuf {
    let s = dir.to_string_lossy().to_string();
    if cfg!(target_os = "macos") {
        if let Some(i) = s.find("/Contents/Home") {
            return PathBuf::from(&s[..i]);
        }
        return dir.to_path_buf();
    }
    let needle = format!("{}bin{}java", std::path::MAIN_SEPARATOR, std::path::MAIN_SEPARATOR);
    let lower = s.to_lowercase();
    if let Some(i) = lower.find(&needle.to_lowercase()) {
        return PathBuf::from(&s[..i]);
    }
    dir.to_path_buf()
}

pub fn is_java_exec_path(pth: &Path) -> bool {
    let s = pth.to_string_lossy().to_lowercase();
    if cfg!(target_os = "windows") {
        s.ends_with("bin\\javaw.exe") || s.ends_with("bin/javaw.exe")
    } else {
        s.ends_with("bin/java")
    }
}

pub fn get_launcher_runtime_dir(data_dir: &Path) -> PathBuf {
    paths::launcher_runtime_dir(data_dir)
}

fn push_root(set: &mut Vec<PathBuf>, seen: &mut HashSet<String>, root: &Path) {
    let exec = java_exec_from_root(root);
    let key = exec.to_string_lossy().to_lowercase();
    if seen.insert(key) && exec.is_file() {
        // Store the executable path itself; converted to root when probing.
        set.push(exec);
    }
}

#[cfg(windows)]
fn registry_roots() -> Vec<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let mut roots = Vec::new();
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let bases = [
        "SOFTWARE\\JavaSoft\\JDK",
        "SOFTWARE\\JavaSoft\\JRE",
        "SOFTWARE\\Eclipse Adoptium\\JDK",
        "SOFTWARE\\Adoptium\\JDK",
        "SOFTWARE\\Microsoft\\JDK",
        "SOFTWARE\\Azul Systems\\Zulu",
        "SOFTWARE\\Amazon\\Corretto",
        "SOFTWARE\\BellSoft\\Liberica",
    ];
    for base in bases {
        if let Ok(key) = hklm.open_subkey(base) {
            for name in key.enum_keys().flatten() {
                if let Ok(sub) = key.open_subkey(&name) {
                    for val_name in ["JavaHome", "Path", "InstallationPath"] {
                        if let Ok(p) = sub.get_value::<String, _>(val_name) {
                            if !p.is_empty() {
                                roots.push(PathBuf::from(p));
                            }
                        }
                    }
                }
            }
        }
    }
    roots
}

#[cfg(not(windows))]
fn registry_roots() -> Vec<PathBuf> {
    Vec::new()
}

fn program_files_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    let mut bases: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
        if let Ok(p) = std::env::var(var) {
            if !p.is_empty() {
                bases.push(PathBuf::from(p));
            }
        }
    }
    if bases.is_empty() {
        bases.push(PathBuf::from("C:\\Program Files"));
    }
    let vendors = [
        "Java",
        "Eclipse Adoptium",
        "Eclipse Foundation",
        "AdoptOpenJDK",
        "Microsoft",
        "Amazon Corretto",
        "Zulu",
        "BellSoft",
        "JetBrains\\Runtime",
    ];
    for base in bases {
        for vendor in vendors {
            let dir = base.join(vendor);
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for e in entries.flatten() {
                    let p = e.path();
                    if p.is_dir() {
                        roots.push(p);
                    }
                }
            }
        }
    }
    roots
}

pub fn get_validatable_java_execs(data_dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    // Launcher-installed runtimes.
    let runtime_dir = get_launcher_runtime_dir(data_dir);
    if let Ok(entries) = std::fs::read_dir(&runtime_dir) {
        for e in entries.flatten() {
            if e.path().is_dir() {
                push_root(&mut out, &mut seen, &e.path());
            }
        }
    }

    // Registry.
    for root in registry_roots() {
        push_root(&mut out, &mut seen, &root);
    }

    // JAVA_HOME.
    if let Ok(jh) = std::env::var("JAVA_HOME") {
        if !jh.is_empty() {
            push_root(&mut out, &mut seen, Path::new(&jh));
        }
    }

    // PATH.
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let exe = dir.join(if cfg!(target_os = "windows") { "javaw.exe" } else { "java" });
            if exe.is_file() {
                let key = exe.to_string_lossy().to_lowercase();
                if seen.insert(key) {
                    out.push(exe);
                }
            }
        }
    }

    // Common install locations.
    for root in program_files_roots() {
        push_root(&mut out, &mut seen, &root);
    }

    // Mojang launcher bundled runtimes (%APPDATA%/.minecraft/runtime).
    let minecraft_runtime = util::sys_home_appdata().join(".minecraft").join("runtime");
    if let Ok(entries) = std::fs::read_dir(&minecraft_runtime) {
        for e in entries.flatten() {
            if e.path().is_dir() {
                if let Ok(subs) = std::fs::read_dir(e.path()) {
                    for s in subs.flatten() {
                        let root = s.path();
                        if root.join("bin").join("javaw.exe").is_file() {
                            push_root(&mut out, &mut seen, &root);
                        } else if root.join("bin").join("java.exe").is_file() {
                            let exe = root.join("bin").join("javaw.exe");
                            if !exe.is_file() {
                                let key = root.to_string_lossy().to_lowercase();
                                if seen.insert(key) {
                                    out.push(root.join("bin").join("java.exe"));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    out
}

fn probe_jvm(exec_path: &Path) -> Option<(PathBuf, HotSpotSettings)> {
    // exec_path points at bin/javaw.exe
    let settings = get_hotspot_settings(exec_path)?;
    let root = ensure_java_dir_is_root(exec_path);
    Some((root, settings))
}

pub fn discover_best_jvm(data_dir: &Path, range: &str) -> Option<JvmDetails> {
    let execs = get_validatable_java_execs(data_dir);
    let mut probed: Vec<(PathBuf, HotSpotSettings)> = Vec::new();
    for exe in execs {
        if let Some(p) = probe_jvm(&exe) {
            probed.push(p);
        }
    }
    filter_applicable_jvms(probed, range).into_iter().next()
}

pub fn validate_selected_jvm(exec_path: &Path, range: &str) -> Option<JvmDetails> {
    let root = ensure_java_dir_is_root(exec_path);
    let exec = java_exec_from_root(&root);
    let probe = if exec.is_file() { exec } else { root.clone() };
    if !probe.exists() {
        return None;
    }
    let (r, settings) = probe_jvm(&probe)?;
    filter_applicable_jvms(vec![(r, settings)], range).into_iter().next()
}

// ---- OpenJDK downloads -----------------------------------------------------

#[derive(Deserialize)]
struct AdoptiumEntry {
    binary: AdoptiumBinary,
    version: AdoptiumVersion,
}

#[derive(Deserialize)]
struct AdoptiumBinary {
    architecture: String,
    image_type: String,
    os: String,
    package: AdoptiumPackage,
}

#[derive(Deserialize)]
struct AdoptiumPackage {
    checksum: String,
    link: String,
    name: String,
    size: u64,
}

#[derive(Deserialize)]
struct AdoptiumVersion {
    major: u32,
}

pub fn latest_adoptium(major: u32, data_dir: &Path) -> Option<Asset> {
    let os = if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "mac"
    } else {
        "linux"
    };
    let arch = if util::process_arch() == "arm64" { "aarch64" } else { "x64" };
    let url = format!("https://api.adoptium.net/v3/assets/latest/{}/hotspot?vendor=eclipse", major);
    let resp = util::http().get(&url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let entries: Vec<AdoptiumEntry> = resp.json().ok()?;
    let target = entries.into_iter().find(|e| {
        e.version.major == major
            && e.binary.os == os
            && e.binary.image_type == "jdk"
            && e.binary.architecture == arch
    })?;
    Some(Asset {
        id: target.binary.package.name.clone(),
        hash: target.binary.package.checksum.clone(),
        algo: HashAlgo::SHA256,
        size: target.binary.package.size,
        url: target.binary.package.link.clone(),
        path: get_launcher_runtime_dir(data_dir).join(&target.binary.package.name),
    })
}

pub fn latest_corretto(major: u32, data_dir: &Path) -> Option<Asset> {
    let (os, ext) = if cfg!(target_os = "windows") {
        ("windows", "zip")
    } else if cfg!(target_os = "macos") {
        ("macos", "tar.gz")
    } else {
        ("linux", "tar.gz")
    };
    let arch = if util::process_arch() == "arm64" { "aarch64" } else { "x64" };
    let name = format!("amazon-corretto-{}-{}-{}-jdk.{}", major, arch, os, ext);
    let url = format!("https://corretto.aws/downloads/latest/{}", name);
    let md5_url = format!("https://corretto.aws/downloads/latest_checksum/{}", name);
    let head = util::http().head(&url).send().ok()?;
    if !head.status().is_success() {
        return None;
    }
    let size = head
        .headers()
        .get("content-length")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let checksum = util::http().get(&md5_url).send().ok()?.text().ok()?.trim().to_string();
    Some(Asset {
        id: name.clone(),
        hash: checksum,
        algo: HashAlgo::MD5,
        size,
        url,
        path: get_launcher_runtime_dir(data_dir).join(&name),
    })
}

pub fn latest_open_jdk(major: u32, data_dir: &Path, distribution: Option<&str>) -> Option<Asset> {
    match distribution {
        Some("CORRETTO") => latest_corretto(major, data_dir),
        Some("TEMURIN") => latest_adoptium(major, data_dir),
        _ => {
            if cfg!(target_os = "macos") {
                latest_corretto(major, data_dir)
            } else {
                latest_adoptium(major, data_dir)
            }
        }
    }
}

fn safe_relative(name: &str) -> Option<PathBuf> {
    let mut p = PathBuf::new();
    for comp in name.split(['/', '\\']) {
        if comp.is_empty() || comp == "." || comp == ".." || comp.contains(':') {
            continue;
        }
        p.push(comp);
    }
    if p.as_os_str().is_empty() { None } else { Some(p) }
}

/// Extracts a JDK zip next to the archive and returns the path to javaw.exe/java.
pub fn extract_jdk(archive_path: &Path) -> Result<String> {
    let parent = archive_path
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&parent)?;
    let file = std::fs::File::open(archive_path)
        .with_context(|| format!("open {}", archive_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut top: Option<String> = None;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let raw_name = entry.name().to_string();
        let Some(rel) = safe_relative(&raw_name) else { continue };
        if top.is_none() {
            top = rel
                .components()
                .next()
                .map(|c| c.as_os_str().to_string_lossy().into_owned());
        }
        let out = parent.join(&rel);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
        } else {
            if let Some(p) = out.parent() {
                std::fs::create_dir_all(p)?;
            }
            let mut f = std::fs::File::create(&out)?;
            std::io::copy(&mut entry, &mut f)?;
        }
    }
    drop(archive);
    let _ = std::fs::remove_file(archive_path);
    let Some(top) = top else {
        return Err(anyhow!("Downloaded archive was empty."));
    };
    let root = parent.join(top);
    // Find any nested bin/javaw.exe if the archive nests further.
    let exec = java_exec_from_root(&root);
    if exec.is_file() {
        Ok(exec.to_string_lossy().into_owned())
    } else {
        // Search one level deeper for JDK folders that ship both jre and jdk layouts.
        if let Ok(entries) = std::fs::read_dir(&root) {
            for e in entries.flatten() {
                if e.path().is_dir() {
                    let alt = java_exec_from_root(&e.path());
                    if alt.is_file() {
                        return Ok(alt.to_string_lossy().into_owned());
                    }
                }
            }
        }
        Ok(exec.to_string_lossy().into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_range_21_x_rejects_newer_jdks() {
        // The 1.21.1 lobby pack (Cobblemon 1.8.4+1.21.1) requires exactly Java 21:
        // serving a Java 25 runtime made Fabric Loader abort with
        // "Mod 'Cobblemon' requires version 21 of java, but only 25 is present".
        assert!(satisfies("21.0.13", "21.x"));
        assert!(satisfies("21.0.0", "21.x"));
        assert!(!satisfies("25.0.5", "21.x"));
        assert!(!satisfies("17.0.9", "21.x"));
        // Legacy ">=21.x" range accepted 25 (the trap); keep documenting it.
        assert!(satisfies("25.0.5", ">=21.x"));
        assert_eq!(normalize_range("21.x"), ">=21.0.0, <22.0.0");
        assert_eq!(normalize_range(">=21.x"), ">=21.0.0");
    }
}
