//! Process a resource pack as an override layer on top of other resources.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mcglsl::ast::{DirectiveKind, ImportKind};
use mcglsl::resolve::ImportStyle;
use mcglsl::{McVersion, ObfuscationStats, PrintStyle, Shader, SourceKind};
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
    for entry in std::fs::read_dir(args.get("--data").unwrap_or("data/minecraft")).ok()? {
        let path = entry.ok()?.path();
        if !path.extension().is_some_and(|ext| ext == "json") {
            continue;
        }
        let inventory: Value = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
        let pack = &inventory["pack_version"];
        let version_format = (pack["major"].as_u64()?, pack["minor"].as_u64()?);
        if (min..=max).contains(&version_format) {
            matches.insert(path.file_stem()?.to_str()?.parse::<McVersion>().ok()?);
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

fn vanilla_dir(args: &Args, mc: Option<&McVersion>) -> Result<Option<PathBuf>, String> {
    if let Some(dir) = args.get("--vanilla-dir") {
        let dir = PathBuf::from(dir);
        if !dir.join("shaders").is_dir() {
            return Err(format!(
                "{}: expected a vanilla version directory containing shaders/",
                dir.display()
            ));
        }
        return Ok(Some(dir));
    }
    Ok(mc
        .map(|v| {
            Path::new("vanilla-shaders/vanilla")
                .join(format!("v{}", v.to_string().replace('.', "-")))
        })
        .filter(|dir| dir.join("shaders").is_dir()))
}

fn opaque_preprocessing(shader: &Shader) -> bool {
    use mcglsl::ast::{Directive, DirectiveKind::*};
    use mcglsl::lexer::{Tok, Token};
    use mcglsl::visit::{walk, Visit};

    struct Opaque(bool);
    impl Visit for Opaque {
        fn visit_directive(&mut self, d: &Directive) {
            self.0 |= match &d.kind {
                ImportTokens { .. } => true,
                Define { body, .. } => body.iter().any(|t| matches!(t.text.as_str(), "#" | "##")),
                _ => false,
            };
        }

        fn visit_raw_tokens(&mut self, tokens: &Vec<Token>) {
            self.0 |= tokens.iter().any(|t| {
                matches!(&t.tok, Tok::Directive(d) if d.name == "define"
                    && d.tokens.iter().any(|t| t.is_punct("#") || t.is_punct("##")))
            });
        }
    }
    let mut opaque = Opaque(
        shader
            .warnings
            .iter()
            .any(|d| matches!(d.code, "directive-in-comment" | "byte-order-mark")),
    );
    walk::items(&mut opaque, &shader.items);
    opaque.0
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
    let (mut ext, _) = crate::obf_context(args, mc);
    let mut files = Vec::new();
    let mut failures = Vec::new();
    for (root, ns) in roots {
        let (parsed, failed) = obf::load_tree(root, ns, mc, &mut ext.names)?;
        files.extend(parsed);
        failures.extend(failed);
    }
    let pack_count = files.len();
    if let Some(dir) = vanilla_dir(args, mc)? {
        let (fallback, _) = obf::load_tree(&dir, "minecraft", mc, &mut ext.names)?;
        files.extend(fallback.into_iter().filter(|(id, _)| {
            let (_, rel) = id.split_once(':').unwrap();
            !roots
                .iter()
                .any(|(root, ns)| ns == "minecraft" && root.join(rel).exists())
        }));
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
        .map(|f| opaque_preprocessing(&f.shader))
        .collect();
    let mut copy: Vec<_> = (0..pack_count)
        .map(|f| {
            opaque[f]
                || group.imported.contains(&f)
                || group.files[f].shader.kind == SourceKind::Include
        })
        .collect();
    for unit in &mut group.units {
        let f = unit.root;
        let shader = &group.files[f].shader;
        let imports = shader.imports();
        if f < pack_count {
            copy[f] |= (has_overlays && !imports.is_empty())
                || !unit.complete()
                || unit.files.iter().any(|&i| opaque[i]);
            copy[f] |= imports.iter().any(|d| {
                let DirectiveKind::Import { kind, .. } = d.kind else {
                    unreachable!()
                };
                mc.is_none()
                    || kind
                        != match ImportStyle::for_version(mc) {
                            ImportStyle::MojImport => ImportKind::MojImport,
                            ImportStyle::Shaderc => ImportKind::Include,
                        }
            });
        }
        // Imported files have potential callers in vanilla and other packs,
        // even if all callers in the supplied inventory are overridden here.
        // Protect the entire translation unit from coordinated AST changes.
        if f >= pack_count || copy.get(f) == Some(&true) || !imports.is_empty() {
            unit.problems
                .push("pack does not assert a closed shader set".into());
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
        .zip(copy)
        .filter_map(|(file, copy)| {
            if copy {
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
