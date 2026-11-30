//! Embed the pack metadata exports (`metadata/<version>.json`) in the library
//! (feature `embedded-metadata`), so pack processing works without the
//! vanilla corpus or the repository.

use std::fmt::Write;
use std::path::Path;

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("metadata");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut entries: Vec<_> = std::fs::read_dir(&dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    entries.retain(|p: &std::path::PathBuf| p.extension().is_some_and(|e| e == "json"));
    entries.sort();
    if std::env::var_os("CARGO_FEATURE_EMBEDDED_METADATA").is_none() {
        entries.clear();
    }
    let mut code = String::from("pub static EXPORTS: &[(&str, &str)] = &[\n");
    for p in entries {
        println!("cargo:rerun-if-changed={}", p.display());
        let version = p.file_stem().unwrap().to_str().unwrap();
        writeln!(code, "    ({version:?}, include_str!({:?})),", p.display().to_string()).unwrap();
    }
    code.push_str("];\n");
    let out = Path::new(&std::env::var("OUT_DIR").unwrap()).join("embedded_metadata.rs");
    std::fs::write(out, code).unwrap();
}
