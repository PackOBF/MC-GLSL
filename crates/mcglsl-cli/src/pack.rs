//! Process a resource pack as an override layer on top of other resources.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mcglsl::ast::{DirectiveKind, ImportKind};
use mcglsl::resolve::ImportStyle;
use mcglsl::{McVersion, ObfuscationStats, PrintStyle, SourceKind};
use serde_json::Value;

use crate::{metadata, obf, Args, ObfuscatedTree};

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

/// Where unseen vanilla resources come from.
pub(super) enum Fallback {
    /// `--vanilla-dir`: parse the version's shader sources.
    Sources(PathBuf),
    /// A metadata export (embedded or `--metadata FILE`).
    Metadata(Box<metadata::Export>, String),
    /// No vanilla context; the reason is reported.
    None(String),
}

pub(super) fn fallback(args: &Args, mc: Option<&McVersion>) -> Result<Fallback, String> {
    if let Some(dir) = args.get("--vanilla-dir") {
        let dir = PathBuf::from(dir);
        if !dir.join("shaders").is_dir() {
            return Err(format!(
                "{}: expected a vanilla version directory containing shaders/",
                dir.display()
            ));
        }
        return Ok(Fallback::Sources(dir));
    }
    if args.has("--no-metadata") {
        return Ok(Fallback::None("disabled by --no-metadata".into()));
    }
    let Some(mc) = mc else {
        return Ok(Fallback::None(
            "the Minecraft version is unknown (pass --mc-version or a pack.mcmeta matching one release)".into(),
        ));
    };
    if let Some(path) = args.get("--metadata") {
        let loaded = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|t| metadata::Export::from_json(&t));
        return Ok(match loaded {
            Err(e) => Fallback::None(format!("{path}: {e}")),
            Ok(e) if &e.minecraft != mc => Fallback::None(format!(
                "{path} describes Minecraft {}, not {mc}",
                e.minecraft
            )),
            Ok(e) => Fallback::Metadata(Box::new(e), path.to_owned()),
        });
    }
    Ok(match metadata::embedded_for(mc) {
        None => Fallback::None(format!("this build has no metadata for Minecraft {mc}")),
        Some(Err(e)) => Fallback::None(format!("embedded metadata for {mc}: {e}")),
        Some(Ok(e)) => Fallback::Metadata(Box::new(e), format!("embedded metadata for {mc}")),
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
    let mut files = Vec::new();
    let mut failures = Vec::new();
    for (root, ns) in roots {
        let (parsed, failed) = obf::load_tree(root, ns, mc, &mut ext.names)?;
        files.extend(parsed);
        failures.extend(failed);
    }
    let pack_count = files.len();
    let overridden = |rel: &str| {
        roots
            .iter()
            .any(|(root, ns)| ns == "minecraft" && root.join(rel).exists())
    };
    // Metadata stubs carry no preprocessing to scan: their summaries record
    // opaque preprocessing instead.
    let mut stub_ids = BTreeSet::new();
    let mut opaque_ids = std::collections::BTreeMap::new();
    match fallback(args, mc)? {
        Fallback::Sources(dir) => {
            let (fallback, _) = obf::load_tree(&dir, "minecraft", mc, &mut ext.names)?;
            files.extend(fallback.into_iter().filter(|(id, _)| {
                let (_, rel) = id.split_once(':').unwrap();
                !overridden(rel)
            }));
        }
        Fallback::Metadata(export, origin) => {
            let fb = export.fallback(|rel| !overridden(rel))?;
            ext.names.extend(export.preserved_names.iter().cloned());
            ext.reserved.extend(fb.reserved);
            for (id, why) in &fb.missing {
                eprintln!("note: {origin}: {id}: {why}; files importing it are kept unchanged");
            }
            if args.get("--name-order") == Some("text-frequency") && args.has("--obfuscate") {
                eprintln!("note: {origin} has no letter frequencies of vanilla files; text-frequency names may differ from --vanilla-dir output");
            }
            opaque_ids = fb.opaque;
            stub_ids.extend(fb.files.iter().map(|(id, _)| id.clone()));
            files.extend(fb.files);
        }
        Fallback::None(why) => eprintln!(
            "note: no vanilla shader context ({why}); files importing vanilla resources are kept unchanged"
        ),
    }

    let has_overlays = std::fs::read(input.join("pack.mcmeta"))
        .ok()
        .and_then(|meta| serde_json::from_slice::<Value>(&meta).ok())
        .is_some_and(|meta| {
            meta["overlays"]["entries"]
                .as_array()
                .is_some_and(|entries| !entries.is_empty())
        });
    let mut group = obf::group(files, mc.cloned());
    let opaque: Vec<_> = group
        .files
        .iter()
        .enumerate()
        .map(|(f, file)| {
            if f < pack_count || !stub_ids.contains(&file.id) {
                metadata::opaque_reasons(&file.shader).into_iter().collect::<Vec<_>>().join(", ")
            } else {
                opaque_ids.get(&file.id).cloned().unwrap_or_default()
            }
        })
        .collect();
    // Why each pack file is copied unchanged (empty if it is printed).
    let mut kept: Vec<Vec<String>> = (0..pack_count)
        .map(|f| {
            let mut why = Vec::new();
            if !opaque[f].is_empty() {
                why.push(format!("preprocessing that cannot be modeled ({})", opaque[f]));
            }
            if group.imported.contains(&f) {
                why.push("imported by other shaders (shared include)".into());
            } else if group.files[f].shader.kind == SourceKind::Include {
                why.push("include file".into());
            }
            why
        })
        .collect();
    let expected_kind = match ImportStyle::for_version(mc) {
        ImportStyle::MojImport => ImportKind::MojImport,
        ImportStyle::Shaderc => ImportKind::Include,
    };
    for unit in &mut group.units {
        let f = unit.root;
        let shader = &group.files[f].shader;
        let imports = shader.imports();
        if f < pack_count {
            let why = &mut kept[f];
            if has_overlays && !imports.is_empty() {
                why.push("pack.mcmeta declares overlays that may replace imported files".into());
            }
            let own = format!("{}: ", group.files[f].id);
            why.extend(unit.problems.iter().map(|p| p.strip_prefix(&own).unwrap_or(p).to_owned()));
            if let Some(&o) = unit.files.iter().find(|&&i| i != f && !opaque[i].is_empty()) {
                why.push(format!("imports {} with preprocessing that cannot be modeled", group.files[o].id));
            }
            if !imports.is_empty() && mc.is_none() {
                why.push("imports cannot be resolved without a Minecraft version".into());
            } else if imports.iter().any(|d| {
                matches!(d.kind, DirectiveKind::Import { kind, .. } if kind != expected_kind)
            }) {
                why.push("uses an import directive this version does not process".into());
            }
        }
        // Imported files have potential callers in vanilla and other packs,
        // even if all callers in the supplied inventory are overridden here.
        // Protect the entire translation unit from coordinated AST changes.
        if f >= pack_count || kept.get(f).is_some_and(|w| !w.is_empty()) || !imports.is_empty() {
            unit.problems
                .push("pack does not assert a closed shader set".into());
        }
    }
    for (f, why) in kept.iter().enumerate() {
        if !why.is_empty() {
            eprintln!("kept unchanged: {}: {}", group.files[f].id, why.join("; "));
        }
    }

    let cost = obf::deflate_cost();
    let (style, stats) = if args.has("--obfuscate") {
        let mut opts = crate::obf_options(args)?;
        opts.rename_varyings = false;
        opts.rename_fragment_outputs = false;
        opts.rename_fields = false;
        opts.rename_macros = false;
        let stats = mcglsl::obfuscate_group(&mut group, &ext, &opts);
        (PrintStyle::Minified, stats)
    } else {
        (style, ObfuscationStats::default())
    };
    let outputs = group
        .files
        .into_iter()
        .take(pack_count)
        .zip(kept)
        .filter_map(|(file, why)| {
            if !why.is_empty() {
                return None;
            }
            let (_, rel) = file.id.split_once(':').unwrap();
            let text = match style {
                PrintStyle::Minified => mcglsl::print_minified_with_cost(&file.shader, &*cost).0,
                PrintStyle::Pretty => mcglsl::print(&file.shader, style),
            };
            let rel = rel.to_owned();
            Some((file.id, rel, text))
        })
        .collect();
    Ok((outputs, stats, failures))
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
