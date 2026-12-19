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
        let abs = f.to_string_lossy().replace('\\', "/");
        writeln!(code, "    (\"assets/{}\", include_bytes!(\"{}\")),", rel, abs).unwrap();
    }
    code.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("embedded_assets.rs");
    std::fs::write(out, code).unwrap();
}
