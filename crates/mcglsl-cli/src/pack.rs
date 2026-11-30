//! Process a resource pack as an override layer on top of other resources.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use std::sync::Arc;

use mcglsl::pack::metadata;
use mcglsl::pack::{PackOptions, PackShader, Vanilla};
use mcglsl::{McVersion, PrintStyle};
use serde_json::Value;

use crate::{obf, Args, ObfuscatedTree};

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
    const ANY_MINOR: u64 = i32::MAX as u64;
    if pack.get("min_format").is_some() || pack.get("max_format").is_some() {
        return Some((
            format(&pack["min_format"], 0)?,
            format(&pack["max_format"], ANY_MINOR)?,
        ));
    }
    let supported = &pack["supported_formats"];
    let inclusive_major = |min, max| Some(((min, 0), (max, ANY_MINOR)));
    match supported {
        Value::Null => {
            let major = pack["pack_format"].as_u64()?;
            inclusive_major(major, major)
        }
        Value::Number(n) => inclusive_major(n.as_u64()?, n.as_u64()?),
        Value::Array(a) if a.len() == 2 => inclusive_major(a[0].as_u64()?, a[1].as_u64()?),
        Value::Object(o) => inclusive_major(
            o.get("min_inclusive")?.as_u64()?,
            o.get("max_inclusive")?.as_u64()?,
        ),
        _ => None,
    }
}

pub(super) fn infer_version(input: &Path, args: &Args) -> Option<McVersion> {
    let meta: Value =
        serde_json::from_slice(&std::fs::read(input.join("pack.mcmeta")).ok()?).ok()?;
    let (min, max) = format_range(&meta["pack"])?;
    // Ranges covering multiple versions use the unknown-version policy.
    let mut matches = BTreeSet::new();
    for (version, version_format) in known_formats(args) {
        if (min..=max).contains(&version_format) {
            matches.insert(version);
        }
    }
    // An open-ended or non-exact range can also cover releases outside the inventory.
    let version = matches.pop_first()?;
    if matches.is_empty() && (min == max || (min.0 == max.0 && max.1 == i32::MAX as u64)) {
        Some(version)
    } else {
        None
    }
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

/// Parse every shader under `<root>/shaders` as `<namespace>:shaders/...`,
/// adding identifier-like strings of JSON files there to `json_names`.
fn load_shaders(root: &Path, namespace: &str, json_names: &mut BTreeSet<String>) -> Result<Vec<PackShader>, String> {
    let mut files = Vec::new();
    crate::walk_files(&root.join("shaders"), &mut files).map_err(|e| format!("{}: {e}", root.display()))?;
    let mut out = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        if f.extension().is_some_and(|e| e == "json") {
            if let Ok(v) = serde_json::from_str::<Value>(&std::fs::read_to_string(f).unwrap_or_default()) {
                mcglsl::pack::add_json_strings(&v, json_names);
            }
        } else if crate::is_shader_file(f) {
            let src = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
            out.push(PackShader::parse(format!("{namespace}:{rel}"), &src));
        }
    }
    Ok(out)
}

/// Where unseen vanilla resources come from: `--vanilla-dir`, `--no-metadata`,
/// `--metadata FILE`, or the export embedded for the version.
fn fallback(args: &Args, mc: Option<&McVersion>, json_names: &mut BTreeSet<String>) -> Result<Vanilla, String> {
    if let Some(dir) = args.get("--vanilla-dir") {
        let dir = PathBuf::from(dir);
        if !dir.join("shaders").is_dir() {
            return Err(format!(
                "{}: expected a vanilla version directory containing shaders/",
                dir.display()
            ));
        }
        return Ok(Vanilla::Sources(load_shaders(&dir, "minecraft", json_names)?));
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
        let loaded = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|t| metadata::Export::from_json(&t));
        return Ok(match loaded {
            Err(e) => Vanilla::None(format!("{path}: {e}")),
            Ok(e) if &e.minecraft != mc => Vanilla::None(format!(
                "{path} describes Minecraft {}, not {mc}",
                e.minecraft
            )),
            Ok(e) => Vanilla::Metadata(Arc::new(e), path.to_owned()),
        });
    }
    Ok(match metadata::embedded_for(mc) {
        None => Vanilla::None(format!("this build has no metadata for Minecraft {mc}")),
        Some(_) => Vanilla::embedded(Some(mc)),
    })
}

/// Print overrides only. Fallback files supply lookup and macro context; they
/// do not become resources in the output pack.
pub(super) fn process_open_tree(
    input: &Path,
    roots: &[(PathBuf, String)],
    args: &Args,
    mc: Option<&McVersion>,
    style: PrintStyle,
) -> Result<ObfuscatedTree, String> {
    let (mut ext, _) = context(args, mc);
    let mut shaders = Vec::new();
    for (root, ns) in roots {
        shaders.extend(load_shaders(root, ns, &mut ext.names)?);
    }
    let vanilla = fallback(args, mc, &mut ext.names)?;
    let has_overlays = std::fs::read(input.join("pack.mcmeta"))
        .ok()
        .and_then(|meta| serde_json::from_slice::<Value>(&meta).ok())
        .is_some_and(|meta| {
            meta["overlays"]["entries"]
                .as_array()
                .is_some_and(|entries| !entries.is_empty())
        });
    let opts = PackOptions {
        minecraft: mc.cloned(),
        has_overlays,
        style,
        obfuscate: if args.has("--obfuscate") { Some(crate::obf_options(args)?) } else { None },
        cost: Some(obf::deflate_cost()),
    };
    let result = mcglsl::pack::process_overrides(&shaders, &vanilla, &ext, &opts);
    for note in &result.notes {
        eprintln!("note: {note}");
    }
    let mut outputs = Vec::new();
    for file in result.files {
        if !file.kept.is_empty() {
            eprintln!("kept unchanged: {}: {}", file.id, file.kept.join("; "));
        }
        if let Some(text) = file.output {
            let rel = file.id.split_once(':').unwrap().1.to_owned();
            outputs.push((file.id, rel, text));
        }
    }
    let failures = result.failed.iter().map(|(id, msg)| format!("{id}: {msg}")).collect();
    Ok((outputs, result.stats, failures))
}

#[cfg(test)]
mod tests {
    use super::format_range;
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
}
