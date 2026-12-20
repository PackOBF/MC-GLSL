//! Process a resource pack as an override layer on top of other resources.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use std::sync::Arc;

use mcglsl::pack::metadata;
use mcglsl::pack::{PackOptions, PackShader, Vanilla};
use mcglsl::{McVersion, ObfuscationStats, PrintStyle};
use serde_json::Value;

use crate::{obf, Args};

type Format = (u64, u64);

fn format(value: &Value, implicit_minor: u64) -> Option<Format> {
    if let Some(major) = value.as_u64() {
        return Some((major, implicit_minor));
    }
    let parts = value.as_array()?;
    match parts.as_slice() {
        [major] => Some((major.as_u64()?, implicit_minor)),
        [major, minor] => Some((major.as_u64()?, minor.as_u64()?)),
        _ => None,
    }
}

fn format_range(pack: &Value) -> Option<(Format, Format)> {
    if pack.get("min_format").is_some() || pack.get("max_format").is_some() {
        return version_range(pack);
    }
    let singleton = &pack["pack_format"];
    let supported = pack.get("supported_formats").filter(|v| !v.is_null()).unwrap_or(singleton);
    major_range(supported)
}

fn version_range(entry: &Value) -> Option<(Format, Format)> {
    Some((format(&entry["min_format"], 0)?, format(&entry["max_format"], i32::MAX as u64)?))
}

fn major_range(supported: &Value) -> Option<(Format, Format)> {
    const ANY_MINOR: u64 = i32::MAX as u64;
    let inclusive_major = |min, max| Some(((min, 0), (max, ANY_MINOR)));
    match supported {
        Value::Number(n) => inclusive_major(n.as_u64()?, n.as_u64()?),
        Value::Array(a) if a.len() == 2 => inclusive_major(a[0].as_u64()?, a[1].as_u64()?),
        Value::Object(o) => inclusive_major(
            o.get("min_inclusive")?.as_u64()?,
            o.get("max_inclusive")?.as_u64()?,
        ),
        _ => None,
    }
}

pub(super) fn read_meta(input: &Path) -> Value {
    std::fs::read(input.join("pack.mcmeta"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or(Value::Null)
}

pub(super) fn declares_overlays(meta: &Value) -> bool {
    let entries = &meta["overlays"]["entries"];
    !entries.is_null() && !entries.as_array().is_some_and(Vec::is_empty)
}

fn active_overlays(meta: &Value, pack_format: Format) -> Option<Vec<&str>> {
    let mut active = Vec::new();
    for entry in meta["overlays"]["entries"].as_array()? {
        let directory = entry["directory"].as_str()?;
        if matches!(directory, "" | "." | "..") || directory.contains(['/', '\\', ':', '\0']) {
            return None;
        }
        // Legacy clients read "formats", while clients with minor formats
        // use the explicit range when present.
        let (min, max) = if (pack_format.0 < 65 && entry.get("formats").is_some())
            || (entry.get("min_format").is_none() && entry.get("max_format").is_none())
        {
            major_range(&entry["formats"])?
        } else {
            version_range(entry)?
        };
        if min > max {
            return None;
        }
        if (min..=max).contains(&pack_format) {
            active.push(directory);
        }
    }
    Some(active)
}

pub(super) fn infer_version(meta: &Value, args: &Args) -> Option<McVersion> {
    let (min, max) = format_range(&meta["pack"])?;
    // An open-ended or non-exact range can also cover releases outside the inventory.
    if !(min == max || (min.0 == max.0 && max.1 == i32::MAX as u64)) {
        return None;
    }
    let mut matches: Vec<(McVersion, Format)> = known_formats(args)
        .into_iter()
        .filter(|(_, version_format)| (min..=max).contains(version_format))
        .collect();
    matches.sort_by(|a, b| a.0.cmp(&b.0));
    matches.dedup_by(|a, b| a.0 == b.0);
    if matches.is_empty() {
        return None;
    }
    if matches.len() == 1 {
        return Some(matches.remove(0).0);
    }
    // Multiple releases can share one pack format (e.g. hotfixes 26.4 and 26.4.1).
    // Infer a version only when every matched release has the exact same pack
    // format, import dialect, and vanilla shader context.
    let first_format = matches[0].1;
    let first_style = mcglsl::resolve::ImportStyle::for_version(Some(&matches[0].0));
    if matches.iter().any(|(v, f)| {
        *f != first_format || mcglsl::resolve::ImportStyle::for_version(Some(v)) != first_style
    }) {
        return None;
    }
    let equivalent = if let Some(dir) = args.get("--data") {
        let signature = |v: &McVersion| -> Option<(Value, Value, Value)> {
            let path = Path::new(dir).join(format!("{v}.json"));
            let inv: Value = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
            Some((inv["preprocessing"].clone(), inv["shader_files"].clone(), inv["contexts"].clone()))
        };
        let base = signature(&matches[0].0)?;
        matches[1..].iter().all(|(v, _)| signature(v).as_ref() == Some(&base))
    } else {
        let signature = |v: &McVersion| -> Option<_> {
            let e = metadata::embedded_for(v)?.ok()?;
            Some((
                e.corpus_digest,
                e.observes_source_location,
                e.preserved_names,
                e.pairings,
                (
                    e.externals.names,
                    e.externals.varyings,
                    e.externals.fragment_outputs,
                    e.externals.defines,
                ),
                e.files,
            ))
        };
        let base = signature(&matches[0].0)?;
        matches[1..].iter().all(|(v, _)| signature(v).as_ref() == Some(&base))
    };
    if !equivalent {
        return None;
    }
    if let Some(meta_ver) = args
        .get("--metadata")
        .and_then(|path| read_export(path).ok())
        .map(|e| e.minecraft)
    {
        if matches.iter().any(|(v, _)| *v == meta_ver) {
            return Some(meta_ver);
        }
    }
    matches.pop().map(|(v, _)| v)
}

/// `(version, pack format)` of every known release: from `--data DIR` when
/// given, otherwise from the metadata embedded in this binary.
fn known_formats(args: &Args) -> Vec<(McVersion, Format)> {
    let Some(dir) = args.get("--data") else {
        return metadata::embedded_context().1;
    };
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if !path.extension().is_some_and(|ext| ext == "json") {
            continue;
        }
        let Some(inventory) = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else {
            continue;
        };
        let pack = &inventory["pack_version"];
        let (Some(major), Some(minor)) = (pack["major"].as_u64(), pack["minor"].as_u64()) else { continue };
        if let Some(v) = path.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse().ok()) {
            out.push((v, (major, minor)));
        }
    }
    out
}

/// Externally visible names and stage pairings for `process-pack`: from
/// `--data DIR` when given, otherwise from the embedded metadata (the same
/// union over every inventoried version).
pub(super) fn context(args: &Args, mc: Option<&McVersion>) -> (mcglsl::Externals, Vec<(String, String)>) {
    if args.get("--data").is_some() {
        return crate::obf_context(args, mc);
    }
    let (ext, _) = metadata::embedded_context();
    let pairs = match mc.and_then(metadata::embedded_for) {
        Some(Ok(e)) => e.pairings.iter().map(|(v, f)| (format!("minecraft:{v}"), format!("minecraft:{f}"))).collect(),
        _ => Vec::new(),
    };
    (ext, pairs)
}

/// Index the resources under this shader root by the IDs Minecraft resolves.
fn shader_resources(root: &Path, namespace: &str, resources: &mut BTreeMap<String, PathBuf>) -> Result<(), String> {
    let mut files = Vec::new();
    crate::walk_files(&root.join("shaders"), &mut files).map_err(|e| format!("{}: {e}", root.display()))?;
    for path in files {
        if crate::is_shader_file(&path) || path.extension().is_some_and(|e| e == "json") {
            let rel = path.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
            resources.insert(format!("{namespace}:{rel}"), path);
        }
    }
    Ok(())
}

fn load_shaders(resources: &BTreeMap<String, PathBuf>, json_names: &mut BTreeSet<String>) -> Result<Vec<PackShader>, String> {
    let mut out = Vec::new();
    for (id, f) in resources {
        if f.extension().is_some_and(|e| e == "json") {
            if let Ok(v) = serde_json::from_str::<Value>(&std::fs::read_to_string(f).unwrap_or_default()) {
                mcglsl::pack::add_json_strings(&v, json_names);
            }
        } else {
            let src = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
            out.push(PackShader::parse(id.clone(), &src));
        }
    }
    Ok(out)
}

fn read_export(path: &str) -> Result<metadata::Export, String> {
    std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|text| metadata::Export::from_json(&text))
}

/// Where unseen vanilla resources come from: `--vanilla-dir`, `--no-metadata`,
/// `--metadata FILE`, or the export embedded for the version.
fn fallback(
    args: &Args,
    mc: Option<&McVersion>,
    json_names: &mut BTreeSet<String>,
    single_target: bool,
) -> Result<Vanilla, String> {
    if let Some(dir) = args.get("--vanilla-dir").filter(|_| single_target) {
        let dir = PathBuf::from(dir);
        if !dir.join("shaders").is_dir() {
            return Err(format!(
                "{}: expected a vanilla version directory containing shaders/",
                dir.display()
            ));
        }
        let mut resources = BTreeMap::new();
        shader_resources(&dir, "minecraft", &mut resources)?;
        return Ok(Vanilla::Sources(load_shaders(&resources, json_names)?));
    }
    if args.has("--no-metadata") {
        return Ok(Vanilla::None("disabled by --no-metadata".into()));
    }
    let Some(mc) = mc else {
        return Ok(Vanilla::None(
            "the Minecraft version is unknown (pass --mc-version or a pack.mcmeta matching one release)".into(),
        ));
    };
    if let Some(path) = args.get("--metadata") {
        match read_export(path) {
            Err(e) => return Ok(Vanilla::None(format!("{path}: {e}"))),
            Ok(e) if &e.minecraft == mc => return Ok(Vanilla::Metadata(Arc::new(e), path.to_owned())),
            Ok(e) if single_target => return Ok(Vanilla::None(format!(
                "{path} describes Minecraft {}, not {mc}",
                e.minecraft
            ))),
            Ok(_) => {}
        }
    }
    Ok(match metadata::embedded_for(mc) {
        None => Vanilla::None(format!("this build has no metadata for Minecraft {mc}")),
        Some(_) => Vanilla::embedded(Some(mc)),
    })
}

type PackOutput = (BTreeMap<PathBuf, String>, ObfuscationStats, Vec<String>);

/// Print overrides only. Fallback files supply lookup and macro context; they
/// do not become resources in the output pack.
pub(super) fn process_open_tree(
    input: &Path,
    meta: &Value,
    args: &Args,
    mc: Option<&McVersion>,
    style: PrintStyle,
) -> Result<PackOutput, String> {
    let overlays = declares_overlays(meta);
    let mut targets = Vec::new();
    if overlays {
        let mut formats: BTreeMap<_, _> = known_formats(args).into_iter().collect();
        if let Some(export) = args.get("--metadata").and_then(|path| read_export(path).ok()) {
            formats.entry(export.minecraft).or_insert(export.pack_version);
        }
        let range = format_range(&meta["pack"]);
        let matches = formats.into_iter().filter(|(version, format)| {
            if let Some(mc) = mc {
                version == mc
            } else {
                range.is_some_and(|(min, max)| (min..=max).contains(format))
            }
        });
        targets.extend(matches.map(|(version, format)| (Some(version), Some(format))));
    }
    if targets.is_empty() {
        targets.push((mc.cloned(), None));
    }

    let single_target = targets.len() == 1;
    if !single_target && args.get("--vanilla-dir").is_some() {
        eprintln!("note: using per-version vanilla metadata for this range; --vanilla-dir supplies sources for one version");
    }
    let mut base = BTreeMap::new();
    for (root, ns) in crate::tree_roots(input) {
        shader_resources(&root, &ns, &mut base)?;
    }
    let mut candidates = BTreeMap::<PathBuf, Option<String>>::new();
    let mut failures = BTreeSet::new();
    let mut stats = ObfuscationStats::default();
    let mut symbol_maps = Vec::new();
    let mut opts = PackOptions {
        style,
        obfuscate: args.has("--obfuscate").then(|| crate::obf_options(args)).transpose()?,
        cost: Some(obf::deflate_cost()),
        ..PackOptions::default()
    };

    for (mc, format) in targets {
        let (mut ext, _) = context(args, mc.as_ref());
        let mut resources = base.clone();
        let layers = format.and_then(|format| active_overlays(meta, format));
        opts.has_overlays = overlays && layers.is_none();
        if let Some(layers) = layers {
            for dir in layers {
                for (root, ns) in crate::tree_roots(&input.join(dir)) {
                    shader_resources(&root, &ns, &mut resources)?;
                }
            }
        } else if opts.has_overlays {
            eprintln!("note: could not determine the active pack overlays");
        }
        let shaders = load_shaders(&resources, &mut ext.names)?;
        let vanilla = fallback(args, mc.as_ref(), &mut ext.names, single_target)?;
        let label = mc.as_ref().filter(|_| overlays)
            .map(|mc| format!(" (Minecraft {mc})")).unwrap_or_default();
        opts.minecraft = mc;
        let result = mcglsl::pack::process_overrides(&shaders, &vanilla, &ext, &opts);
        for note in result.notes {
            eprintln!("note{label}: {note}");
        }
        let relative = |id: &str| resources[id].strip_prefix(input).unwrap();
        for (id, msg) in result.failed {
            failures.insert(format!("{}{label}: {msg}", relative(&id).display()));
        }
        let mut first_seen = BTreeSet::new();
        for file in result.files {
            let path = relative(&file.id);
            if !file.kept.is_empty() {
                let name = if overlays { path.display().to_string() } else { file.id };
                eprintln!("kept unchanged: {name}{label}: {}", file.kept.join("; "));
            }
            if overlays && opts.obfuscate.is_some() && !candidates.contains_key(path) {
                first_seen.insert(path);
            }
            // A keep decision or byte mismatch vetoes the rewrite for this
            // physical file, even if a later target produces a candidate.
            candidates.entry(path.to_path_buf())
                .and_modify(|previous| {
                    if previous.is_some() && *previous != file.output {
                        if file.output.is_some() {
                            eprintln!("kept unchanged: {}: checked Minecraft versions produced different output", path.display());
                        }
                        *previous = None;
                    }
                })
                .or_insert(file.output);
        }
        if overlays {
            for mut entry in result.stats.map {
                if entry.files.iter().all(|id| resources.contains_key(id) && first_seen.contains(relative(id))) {
                    entry.files = entry.files.iter().map(|id| relative(id).to_string_lossy().into_owned()).collect();
                    symbol_maps.push(entry);
                }
            }
        } else {
            stats = result.stats;
        }
    }

    let outputs: BTreeMap<_, _> = candidates.into_iter()
        .filter_map(|(path, output)| output.map(|text| (path, text)))
        .collect();
    if overlays {
        // The same physical file can appear in several runs. Count only the
        // symbols from a run whose output is actually written, once per file.
        for entry in symbol_maps {
            if entry.files.is_empty() || !entry.files.iter().all(|f| outputs.contains_key(Path::new(f))) {
                continue;
            }
            if entry.new.is_some() {
                stats.renamed_identifiers += 1;
                stats.renamed_occurrences += entry.occurrences;
            }
            if let Some(reason) = entry.preserved {
                *stats.preserved.entry(reason.as_str()).or_default() += 1;
            }
            stats.map.push(entry);
        }
    }
    Ok((outputs, stats, failures.into_iter().collect()))
}

#[cfg(test)]
mod tests {
    use super::{active_overlays, format_range};
    use serde_json::json;

    #[test]
    fn pack_format_ranges() {
        let any_minor = i32::MAX as u64;
        assert_eq!(
            format_range(&json!({"pack_format": 46})),
            Some(((46, 0), (46, any_minor)))
        );
        assert_eq!(
            format_range(
                &json!({"pack_format": 46, "supported_formats": {"min_inclusive": 42, "max_inclusive": 46}})
            ),
            Some(((42, 0), (46, any_minor)))
        );
        assert_eq!(
            format_range(&json!({"min_format": 97, "max_format": [97]})),
            Some(((97, 0), (97, any_minor)))
        );
        assert_eq!(
            format_range(&json!({"min_format": [97, 1], "max_format": [97, 1]})),
            Some(((97, 1), (97, 1)))
        );
        assert_eq!(format_range(&json!({"min_format": [97, 1]})), None);
    }

    #[test]
    fn overlay_format_ranges() {
        let meta = json!({"overlays": {"entries": [
            {"directory": "legacy", "formats": {"min_inclusive": 34, "max_inclusive": 46}},
            {"directory": "modern", "min_format": [97, 1], "max_format": [97]}
        ]}});
        assert_eq!(active_overlays(&meta, (46, 0)), Some(vec!["legacy"]));
        assert_eq!(active_overlays(&meta, (97, 0)), Some(vec![]));
        assert_eq!(active_overlays(&meta, (97, 1)), Some(vec!["modern"]));
        assert_eq!(active_overlays(&meta, (97, 2)), Some(vec!["modern"]));
        assert_eq!(active_overlays(&meta, (98, 0)), Some(vec![]));
    }
}
