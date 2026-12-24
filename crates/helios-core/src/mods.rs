use std::path::{Path, PathBuf};

use indexmap::IndexMap;
use regex::Regex;
use serde_json::{Map, Value};

use crate::config::{Config, ModConfiguration};
use crate::distro::{HeliosDistribution, HeliosModule, module_type};

fn scan_optional_sub_modules(mdls: &[HeliosModule], origin: &HeliosModule) -> Value {
    let mut mods = Map::new();
    for mdl in mdls {
        let t = mdl.raw.module_type.as_str();
        if !module_type::is_mod(t) {
            continue;
        }
        if !mdl.required.value {
            mods.insert(
                mdl.versionless_maven_identifier(),
                scan_optional_sub_modules(&mdl.sub_modules, mdl),
            );
        } else if mdl.has_sub_modules() {
            let v = scan_optional_sub_modules(&mdl.sub_modules, mdl);
            if v.is_object() {
                mods.insert(mdl.versionless_maven_identifier(), v);
            }
        }
    }
    if !mods.is_empty() {
        let mut ret = Map::new();
        ret.insert("mods".into(), Value::Object(mods));
        if !origin.required.value {
            ret.insert("value".into(), Value::Bool(origin.required.def));
        }
        Value::Object(ret)
    } else {
        Value::Bool(origin.required.def)
    }
}

fn merge_mod_configuration(o: &Value, n: &Value, n_req: bool) -> Value {
    match (o, n) {
        (Value::Bool(_), Value::Bool(_)) => o.clone(),
        (Value::Bool(b), Value::Object(nobj)) => {
            let mut new = nobj.clone();
            if !n_req {
                new.insert("value".into(), Value::Bool(*b));
            }
            Value::Object(new)
        }
        (Value::Object(oobj), Value::Bool(_)) => {
            oobj.get("value").cloned().unwrap_or(Value::Bool(true))
        }
        (Value::Object(oobj), Value::Object(nobj)) => {
            let mut new = nobj.clone();
            if !n_req {
                let v = oobj.get("value").cloned().unwrap_or(Value::Bool(true));
                new.insert("value".into(), v);
            }
            if let Some(Value::Object(new_mods)) = new.get_mut("mods") {
                if let Some(old_mods) = oobj.get("mods").and_then(|m| m.as_object()) {
                    let keys: Vec<String> = new_mods.keys().cloned().collect();
                    for k in keys {
                        if let (Some(ov), Some(nv)) = (old_mods.get(&k), new_mods.get(&k).cloned()) {
                            let merged = merge_mod_configuration(ov, &nv, false);
                            new_mods.insert(k, merged);
                        }
                    }
                }
            }
            Value::Object(new)
        }
        _ => n.clone(),
    }
}

/// Mirrors syncModConfigurations() in uibinder.js.
pub fn sync_mod_configurations(distro: &HeliosDistribution, cfg: &mut Config) {
    let mut synced: Vec<ModConfiguration> = Vec::new();
    for serv in &distro.servers {
        let id = serv.raw.id.clone();
        let old = cfg.get_mod_configuration(&id).cloned();
        let mut mods: IndexMap<String, Value> = IndexMap::new();
        if let Some(old_cfg) = old {
            for mdl in &serv.modules {
                let t = mdl.raw.module_type.as_str();
                if !module_type::is_mod(t) {
                    continue;
                }
                let mdl_id = mdl.versionless_maven_identifier();
                if !mdl.required.value {
                    let scanned = scan_optional_sub_modules(&mdl.sub_modules, mdl);
                    let merged = match old_cfg.mods.get(&mdl_id) {
                        Some(old_val) => merge_mod_configuration(old_val, &scanned, false),
                        None => scanned,
                    };
                    mods.insert(mdl_id, merged);
                } else if !mdl.sub_modules.is_empty() {
                    let v = scan_optional_sub_modules(&mdl.sub_modules, mdl);
                    if v.is_object() {
                        let merged = match old_cfg.mods.get(&mdl_id) {
                            Some(old_val) => merge_mod_configuration(old_val, &v, true),
                            None => v,
                        };
                        mods.insert(mdl_id, merged);
                    }
                }
            }
        } else {
            for mdl in &serv.modules {
                let t = mdl.raw.module_type.as_str();
                if !module_type::is_mod(t) {
                    continue;
                }
                let mdl_id = mdl.versionless_maven_identifier();
                if !mdl.required.value {
                    mods.insert(mdl_id.clone(), scan_optional_sub_modules(&mdl.sub_modules, mdl));
                } else if !mdl.sub_modules.is_empty() {
                    let v = scan_optional_sub_modules(&mdl.sub_modules, mdl);
                    if v.is_object() {
                        mods.insert(mdl_id, v);
                    }
                }
            }
        }
        synced.push(ModConfiguration { id, mods });
    }
    cfg.mod_configurations = synced;
}

// ---------------------------------------------------------------------------
// Mod list for the settings UI
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct ModUiEntry {
    pub key: String,
    pub name: String,
    pub version: String,
    pub required: bool,
    pub enabled: bool,
    pub mod_type: String,
    pub path: Vec<String>,
    pub children: Vec<ModUiEntry>,
}

pub fn conf_enabled(conf: Option<&Value>) -> bool {
    match conf {
        Some(Value::Bool(b)) => *b,
        Some(Value::Object(o)) => o.get("value").and_then(|v| v.as_bool()).unwrap_or(true),
        _ => true,
    }
}

fn parse_level(mdls: &[HeliosModule], serv_conf: &Value) -> (Vec<ModUiEntry>, Vec<ModUiEntry>) {
    let mut req = Vec::new();
    let mut opt = Vec::new();
    for mdl in mdls {
        let t = mdl.raw.module_type.as_str();
        if !module_type::is_mod(t) {
            continue;
        }
        let key = mdl.versionless_maven_identifier();
        if mdl.required.value {
            let child_conf = serv_conf.get(&key).unwrap_or(&Value::Null);
            let (cr, co) = parse_level(&mdl.sub_modules, child_conf);
            let mut children = cr;
            children.extend(co);
            req.push(ModUiEntry {
                key: key.clone(),
                name: mdl.raw.name.clone(),
                version: mdl.version(),
                required: true,
                enabled: true,
                mod_type: t.to_string(),
                path: vec![key],
                children,
            });
        } else {
            let conf = serv_conf.get(&key);
            let enabled = conf_enabled(conf);
            let child_conf = conf.and_then(|c| c.get("mods")).unwrap_or(&Value::Null);
            let (cr, co) = parse_level(&mdl.sub_modules, child_conf);
            let mut children = cr;
            children.extend(co);
            opt.push(ModUiEntry {
                key: key.clone(),
                name: mdl.raw.name.clone(),
                version: mdl.version(),
                required: false,
                enabled,
                mod_type: t.to_string(),
                path: vec![key],
                children,
            });
        }
    }
    (req, opt)
}

pub fn parse_mods_for_ui(modules: &[HeliosModule], serv_conf: &Value) -> (Vec<ModUiEntry>, Vec<ModUiEntry>) {
    parse_level(modules, serv_conf)
}

/// Marks every optional entry (and nested children) as disabled: the Mods tab
/// uses this while the launcher is in Leve graphics mode, where only required
/// modules are loaded.
pub fn mark_all_disabled(entries: &mut [ModUiEntry]) {
    for e in entries {
        if !e.required {
            e.enabled = false;
        }
        mark_all_disabled(&mut e.children);
    }
}

fn set_enabled_in_value(entry: &mut Value, path: &[String], enabled: bool) {
    if path.is_empty() {
        return;
    }
    let key = &path[0];
    if path.len() == 1 {
        match entry {
            Value::Bool(b) => *b = enabled,
            Value::Object(o) => {
                o.insert("value".into(), Value::Bool(enabled));
            }
            _ => *entry = Value::Bool(enabled),
        }
        return;
    }
    let Value::Object(o) = entry else {
        *entry = {
            let mut m = Map::new();
            m.insert("mods".into(), Value::Object(Map::new()));
            Value::Object(m)
        };
        return set_enabled_in_value(entry, path, enabled);
    };
    let mods_val = o
        .entry("mods".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !mods_val.is_object() {
        *mods_val = Value::Object(Map::new());
    }
    let Value::Object(mods_obj) = mods_val else { return };
    let child = mods_obj
        .entry(key.clone())
        .or_insert(Value::Null);
    set_enabled_in_value(child, &path[1..], enabled);
}

/// Toggle a mod (possibly nested via path) in the stored configuration.
pub fn set_mod_enabled_in_config(cfg: &mut Config, server_id: &str, path: &[String], enabled: bool) {
    if path.is_empty() {
        return;
    }
    let Some(mc) = cfg.mod_configurations.iter_mut().find(|c| c.id == server_id) else {
        return;
    };
    if path.len() == 1 {
        let key = &path[0];
        match mc.mods.get_mut(key) {
            Some(Value::Object(o)) => {
                o.insert("value".into(), Value::Bool(enabled));
            }
            Some(v) => {
                *v = Value::Bool(enabled);
            }
            None => {
                mc.mods.insert(key.clone(), Value::Bool(enabled));
            }
        }
        return;
    }
    // Ensure root object exists with a nested "mods" map.
    let root = mc
        .mods
        .entry(path[0].clone())
        .or_insert_with(|| {
            let mut m = Map::new();
            m.insert("mods".into(), Value::Object(Map::new()));
            Value::Object(m)
        });
    if !root.is_object() {
        *root = {
            let mut m = Map::new();
            m.insert("mods".into(), Value::Object(Map::new()));
            Value::Object(m)
        };
    }
    let Value::Object(root_obj) = root else { return };
    let mods_val = root_obj
        .entry("mods".to_string())
        .or_insert_with(|| Value::Object(Map::new()));
    if !mods_val.is_object() {
        *mods_val = Value::Object(Map::new());
    }
    let Value::Object(mods_obj) = mods_val else { return };
    let child = mods_obj.entry(path[1].clone()).or_insert(Value::Null);
    set_enabled_in_value(child, &path[1..], enabled);
}

// ---------------------------------------------------------------------------
// Drop-in mods & shaderpacks
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct DropinMod {
    pub full_name: String,
    pub name: String,
    pub ext: String,
    pub disabled: bool,
}

pub fn mod_regex() -> &'static Regex {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(.+\.(jar|zip|litemod))(?:\.(disabled))?$").unwrap())
}

pub fn scan_dropin_mods(mods_dir: &Path, version: &str) -> Vec<DropinMod> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(mods_dir) else {
        return out;
    };
    let mut scan = |entries: Vec<String>, prefix: Option<&str>| {
        for file in entries {
            if let Some(caps) = mod_regex().captures(&file) {
                let full = match prefix {
                    Some(p) => format!("{}{}{}", p, std::path::MAIN_SEPARATOR, &caps[0]),
                    None => caps[0].to_string(),
                };
                out.push(DropinMod {
                    full_name: full,
                    name: caps.get(1).map(|m| m.as_str().to_string()).unwrap_or_default(),
                    ext: caps.get(2).map(|m| m.as_str().to_string()).unwrap_or_default(),
                    disabled: caps.get(3).is_some(),
                });
            }
        }
    };
    let names: Vec<String> = entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    scan(names, None);
    let version_dir = mods_dir.join(version);
    if let Ok(ver_entries) = std::fs::read_dir(&version_dir) {
        let ver_names: Vec<String> = ver_entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        scan(ver_names, Some(version));
    }
    out
}

pub fn add_dropin_mods(files: &[PathBuf], mods_dir: &Path) -> Vec<PathBuf> {
    let _ = std::fs::create_dir_all(mods_dir);
    let mut added = Vec::new();
    for f in files {
        let Some(name) = f.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if mod_regex().is_match(&name) {
            let dest = mods_dir.join(&name);
            if std::fs::rename(f, &dest).is_err() {
                if std::fs::copy(f, &dest).is_ok() {
                    let _ = std::fs::remove_file(f);
                }
            }
            added.push(dest);
        }
    }
    added
}

pub fn toggle_dropin_mod(mods_dir: &Path, full_name: &str, enable: bool) -> std::io::Result<()> {
    let old_path = mods_dir.join(full_name);
    let new_name = if enable {
        full_name
            .strip_suffix(".disabled")
            .unwrap_or(full_name)
            .to_string()
    } else {
        format!("{}.disabled", full_name)
    };
    let new_path = mods_dir.join(new_name);
    std::fs::rename(old_path, new_path)
}

pub fn delete_dropin_mod(mods_dir: &Path, full_name: &str) -> bool {
    let path = mods_dir.join(full_name);
    // Move to a local .trash folder inside the instance directory (recoverable).
    let trash_dir = mods_dir.join(".trash");
    if std::fs::create_dir_all(&trash_dir).is_ok() {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "mod".into());
        let stamp = chrono::Utc::now().format("%Y%m%d%H%M%S");
        let dest = trash_dir.join(format!("{}-{}", stamp, name));
        if std::fs::rename(&path, &dest).is_ok() {
            return true;
        }
    }
    std::fs::remove_file(&path).is_ok()
}

#[derive(Clone, Debug)]
pub struct Shaderpack {
    pub full_name: String,
    pub name: String,
}

pub fn scan_shaderpacks(instance_dir: &Path) -> Vec<Shaderpack> {
    let mut packs = vec![Shaderpack {
        full_name: "OFF".into(),
        name: "Off (Default)".into(),
    }];
    let shader_dir = instance_dir.join("shaderpacks");
    if let Ok(entries) = std::fs::read_dir(&shader_dir) {
        for e in entries.flatten() {
            let file = e.file_name().to_string_lossy().into_owned();
            if let Some(stem) = file.strip_suffix(".zip") {
                packs.push(Shaderpack {
                    full_name: file.clone(),
                    name: stem.to_string(),
                });
            }
        }
    }
    packs
}

pub fn get_enabled_shaderpack(instance_dir: &Path) -> String {
    let _ = std::fs::create_dir_all(instance_dir);
    let path = instance_dir.join("optionsshaders.txt");
    if let Ok(buf) = std::fs::read_to_string(&path) {
        if let Ok(re) = Regex::new(r"shaderPack=(.+)") {
            if let Some(c) = re.captures(&buf) {
                return c.get(1).map(|m| m.as_str().trim().to_string()).unwrap_or_else(|| "OFF".into());
            }
        }
    }
    "OFF".into()
}

pub fn set_enabled_shaderpack(instance_dir: &Path, pack: &str) {
    let _ = std::fs::create_dir_all(instance_dir);
    let path = instance_dir.join("optionsshaders.txt");
    let new_line = format!("shaderPack={}", pack);
    let buf = if let Ok(existing) = std::fs::read_to_string(&path) {
        if let Ok(re) = Regex::new(r"shaderPack=(.+)") {
            re.replace(&existing, new_line.as_str()).into_owned()
        } else {
            existing
        }
    } else {
        new_line
    };
    let _ = std::fs::write(&path, buf);
}

pub fn add_shaderpacks(files: &[PathBuf], instance_dir: &Path) {
    let dir = instance_dir.join("shaderpacks");
    let _ = std::fs::create_dir_all(&dir);
    for f in files {
        let Some(name) = f.file_name().map(|n| n.to_string_lossy().into_owned()) else {
            continue;
        };
        if name.ends_with(".zip") {
            let dest = dir.join(&name);
            if std::fs::rename(f, &dest).is_err() {
                if std::fs::copy(f, &dest).is_ok() {
                    let _ = std::fs::remove_file(f);
                }
            }
        }
    }
}

fn percent_decode_name(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hi = (bytes[i + 1] as char).to_digit(16);
            let lo = (bytes[i + 2] as char).to_digit(16);
            if let (Some(h), Some(l)) = (hi, lo) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Removes drop-in jars from each instance's `mods` folder when the same file
/// is already managed by the distribution as a FabricMod/ForgeMod/LiteMod
/// module. Prevents duplicate mods after migrating a server from drop-in jars
/// to distribution-managed mods. Locked files (game running) are skipped.
pub fn prune_shadow_dropins(distro: &HeliosDistribution, instance_dir: &Path) -> usize {
    fn collect(mdls: &[HeliosModule], out: &mut Vec<String>) {
        for m in mdls {
            let t = m.raw.module_type.as_str();
            if t == module_type::FABRIC_MOD || t == module_type::FORGE_MOD || t == module_type::LITE_MOD {
                if let Some(last) = m.raw.artifact.url.rsplit('/').next() {
                    let dec = percent_decode_name(last);
                    if !dec.is_empty() {
                        out.push(dec.to_ascii_lowercase());
                    }
                }
            }
            if !m.sub_modules.is_empty() {
                collect(&m.sub_modules, out);
            }
        }
    }
    let mut removed = 0usize;
    for serv in &distro.servers {
        let mods_dir = instance_dir.join(&serv.raw.id).join("mods");
        if !mods_dir.is_dir() {
            continue;
        }
        let mut managed: Vec<String> = Vec::new();
        collect(&serv.modules, &mut managed);
        if managed.is_empty() {
            continue;
        }
        if let Ok(rd) = std::fs::read_dir(&mods_dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let lower = name.to_ascii_lowercase();
                if managed.iter().any(|n| n == &lower) && std::fs::remove_file(e.path()).is_ok() {
                    log::info!("Removed stale drop-in duplicate: {}", name);
                    removed += 1;
                }
            }
        }
    }
    removed
}

#[cfg(test)]
mod prune_tests {
    use super::*;

    #[test]
    fn prune_removes_only_managed_dropins() {
        let base = std::env::temp_dir().join(format!("ark_prune_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let common = base.join("common");
        let inst = base.join("instances");
        let mods_dir = inst.join("Srv").join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        std::fs::write(mods_dir.join("cool-mod-1.0.jar"), b"a").unwrap();
        std::fs::write(mods_dir.join("user-extra.jar"), b"b").unwrap();
        let raw: crate::distro::Distribution = serde_json::from_str(r#"{"version":"1","servers":[{"id":"Srv","name":"Srv","minecraftVersion":"26.4.1","modules":[{"id":"generated.fabricmod:cool-mod:1.0@jar","name":"Cool","type":"FabricMod","required":{"value":true,"def":true},"artifact":{"size":1,"MD5":"x","url":"https://example.com/mods/cool-mod-1.0.jar"}}]}]}"#).unwrap();
        let distro = HeliosDistribution::new(raw, &common, &inst);
        let removed = prune_shadow_dropins(&distro, &inst);
        assert_eq!(removed, 1);
        assert!(!mods_dir.join("cool-mod-1.0.jar").exists());
        assert!(mods_dir.join("user-extra.jar").exists());
        let _ = std::fs::remove_dir_all(&base);
    }
}
