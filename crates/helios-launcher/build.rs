use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                collect(&p, out);
            } else if p.is_file() {
                out.push(p);
            }
        }
    }
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_root = manifest.join("..").join("..").join("assets");
    println!("cargo:rerun-if-changed={}", assets_root.display());

    // Keep legacy wallpapers on disk without shipping them in the executable.
    let background = "images/backgrounds/arca.jpg";
    assert!(assets_root.join(background).is_file(), "Missing {background}");
    println!("cargo:rustc-env=LAUNCHER_BACKGROUND=assets/{background}");

    let mut files = Vec::new();
    collect(&assets_root, &mut files);
    files.sort();

    let mut code = String::new();
    code.push_str("pub static EMBEDDED_ASSETS: &[(&str, &[u8])] = &[\n");
    for f in &files {
        let rel = f
            .strip_prefix(&assets_root)
            .unwrap_or(f)
            .to_string_lossy()
            .replace('\\', "/");
        if rel.starts_with("images/backgrounds/") && rel != background {
            continue;
        }
        let abs = f.to_string_lossy().replace('\\', "/");
        writeln!(code, "    (\"assets/{}\", include_bytes!(\"{}\")),", rel, abs).unwrap();
    }
    code.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("embedded_assets.rs");
    std::fs::write(out, code).unwrap();

    // Embed the application icon as group icon resource #1 in the Windows exe.
    #[cfg(windows)]
    {
        let ico = assets_root.join("images").join("ArkamonLogo.ico");
        println!("cargo:rerun-if-changed={}", ico.display());
        let rc_path = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("arkamonbr_icon.rc");
        let ico_str = ico.to_string_lossy().replace('\\', "\\\\");
        std::fs::write(&rc_path, format!("1 ICON \"{}\"\n", ico_str)).unwrap();
        embed_resource::compile(&rc_path, embed_resource::NONE);
    }
}
