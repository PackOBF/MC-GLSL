//! `mcglsl export-metadata`: generate the pack metadata exports that the
//! `mcglsl` library embeds (`crates/mcglsl/metadata/`). Reading, stubs and
//! embedding live in [`mcglsl::pack::metadata`].

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use mcglsl::pack::metadata::{fnv1a, summarize, Export, FileStatus};
use mcglsl::{Externals, McVersion, ParseOptions, SourceKind};
use serde_json::Value;

use crate::obf;

/// Directory (relative to the repository) holding the exports embedded in the library.
pub const DEFAULT_DIR: &str = "crates/mcglsl/metadata";

/// Summarize a vanilla version directory (containing `shaders/`) together with
/// its inventory (`data/minecraft/<version>.json`).
pub fn generate(version_dir: &Path, inventory_path: &Path, mc: &McVersion) -> Result<Export, String> {
    let inventory_text = std::fs::read(inventory_path).map_err(|e| format!("{}: {e}", inventory_path.display()))?;
    let inventory: Value =
        serde_json::from_slice(&inventory_text).map_err(|e| format!("{}: {e}", inventory_path.display()))?;
    let pv = &inventory["pack_version"];
    let pack_version = (
        pv["major"].as_u64().ok_or("inventory lacks pack_version.major")?,
        pv["minor"].as_u64().ok_or("inventory lacks pack_version.minor")?,
    );
    let mut externals = Externals::default();
    obf::add_inventory(&inventory, &mut externals);
    let strip = |id: &str| id.strip_prefix("minecraft:").unwrap_or(id).to_owned();
    let mut pairings: Vec<_> = obf::pairings(&inventory).into_iter().map(|(v, f)| (strip(&v), strip(&f))).collect();
    pairings.sort();
    pairings.dedup();

    let mut all = Vec::new();
    crate::walk_files(&version_dir.join("shaders"), &mut all).map_err(|e| format!("{}: {e}", version_dir.display()))?;
    let rel = |p: &Path| p.strip_prefix(version_dir).unwrap().to_string_lossy().replace('\\', "/");
    let mut corpus: Vec<(String, Vec<u8>)> = Vec::new();
    for p in &all {
        if crate::is_shader_file(p) || p.extension().is_some_and(|e| e == "json") {
            corpus.push((rel(p), std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?));
        }
    }
    corpus.sort();
    let corpus_digest = fnv1a(&mut corpus.iter().flat_map(|(r, b)| [r.as_bytes().to_vec(), b.clone()]));
    let inventory_digest = fnv1a(&mut std::iter::once(inventory_text));

    // The same loader `process-pack --vanilla-dir` uses.
    let mut preserved_names = BTreeSet::new();
    let (parsed, _) = obf::load_tree(version_dir, "minecraft", Some(mc), &mut preserved_names)?;
    let texts: BTreeMap<String, String> = corpus
        .iter()
        .filter(|(r, _)| crate::is_shader_file(Path::new(r)))
        .map(|(r, b)| (r.clone(), String::from_utf8_lossy(b).into_owned()))
        .collect();
    let mut files: BTreeMap<String, FileStatus> = BTreeMap::new();
    for (id, shader) in &parsed {
        let r = strip(id);
        files.insert(r.clone(), FileStatus::Parsed(summarize(shader, &texts[&r])));
    }
    for (r, text) in &texts {
        if !files.contains_key(r) {
            let mut opts = ParseOptions::for_path(r);
            opts.minecraft = Some(mc.clone());
            let msg = match mcglsl::parse(text, &opts) {
                Err(d) => d.0.first().map(|d| d.to_string()).unwrap_or_default(),
                Ok(_) => "not loaded".into(),
            };
            files.insert(r.clone(), FileStatus::Unparsed(msg));
        }
    }
    // Reverse direction: stages whose translation unit includes each file,
    // resolved with this version's import rules.
    let group = obf::group(parsed, Some(mc.clone()));
    for unit in &group.units {
        let root = &group.files[unit.root];
        if !matches!(root.shader.kind, SourceKind::Stage(_)) {
            continue;
        }
        for &f in &unit.files[1..] {
            if let Some(FileStatus::Parsed(s)) = files.get_mut(&strip(&group.files[f].id)) {
                s.used_by.insert(strip(&root.id));
            }
        }
    }
    let observes_source_location = texts.values().any(|t| t.contains("__LINE__") || t.contains("__FILE__"));
    Ok(Export {
        minecraft: mc.clone(),
        pack_version,
        externals,
        pairings,
        preserved_names,
        observes_source_location,
        files,
        corpus_digest,
        inventory_digest,
    })
}

/// version found in the corpus.
pub fn command(args: &crate::Args) -> Result<std::process::ExitCode, String> {
    let corpus = Path::new(args.get("--corpus").unwrap_or("vanilla-shaders/vanilla"));
    let data = Path::new(args.get("--data").unwrap_or("data/minecraft"));
    let out = Path::new(args.get("--out").unwrap_or(DEFAULT_DIR));
    let check = args.has("--check");
    let mut versions: Vec<(McVersion, std::path::PathBuf)> = std::fs::read_dir(corpus)
        .map_err(|e| format!("{}: {e}", corpus.display()))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.join("shaders").is_dir())
        .filter_map(|p| Some((p.file_name()?.to_str()?.parse::<McVersion>().ok()?, p)))
        .collect();
    versions.sort();
    if versions.is_empty() {
        return Err(format!("{}: no version directories containing shaders/", corpus.display()));
    }
    if let Some(only) = args.get("--only") {
        let only: McVersion = only.parse()?;
        versions.retain(|(v, _)| *v == only);
    }
    let mut stale = 0;
    let (mut raw, mut deflated) = (0u64, 0u64);
    for (mc, dir) in &versions {
        let inventory = data.join(format!("{mc}.json"));
        if !inventory.is_file() {
            eprintln!("skipped {mc}: no inventory at {}", inventory.display());
            continue;
        }
        let text = generate(dir, &inventory, mc)?.to_json();
        // The parser must round-trip what the generator wrote.
        let back = Export::from_json(&text)?;
        if back.to_json() != text {
            return Err(format!("{mc}: export does not round-trip"));
        }
        let path = out.join(format!("{mc}.json"));
        let d = crate::measure::deflate_len(text.as_bytes()).unwrap_or(0);
        raw += text.len() as u64;
        deflated += d;
        if check {
            if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
                stale += 1;
                println!("stale\t{}", path.display());
            } else {
                println!("ok\t{}\t{}\t{}", text.len(), d, path.display());
            }
        } else {
            std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
            std::fs::write(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
            println!("{}\t{}\t{}", text.len(), d, path.display());
        }
    }
    println!("{raw}\t{deflated}\ttotal (raw bytes, libdeflate level 12 raw DEFLATE bytes)");
    Ok(if stale > 0 { std::process::ExitCode::from(1) } else { std::process::ExitCode::SUCCESS })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without `--data`, `process-pack` uses the embedded union of externals;
    /// it must equal the union read from `data/minecraft`.
    #[test]
    fn embedded_externals_match_inventories() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/minecraft");
        let from_data = obf::load_externals(&data).unwrap();
        let (embedded, formats) = mcglsl::pack::metadata::embedded_context();
        assert_eq!(embedded.names, from_data.names);
        assert_eq!(embedded.varyings, from_data.varyings);
        assert_eq!(embedded.fragment_outputs, from_data.fragment_outputs);
        assert_eq!(embedded.defines, from_data.defines);
        let inventories = std::fs::read_dir(&data).unwrap().filter(|e| {
            e.as_ref().unwrap().path().extension().is_some_and(|x| x == "json")
        });
        assert_eq!(formats.len(), inventories.count());
    }
}
