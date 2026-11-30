//! Obfuscation glue for the CLI: externally visible names from
//! `data/minecraft/*.json` and pack JSON files, stage pairings, groups built
//! from a `shaders/` tree, and the symbol map JSON.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use mcglsl::obfuscate::{CostFn, Externals, ObfuscationStats};
use mcglsl::{GroupFile, McVersion, ParseOptions, Shader, ShaderGroup};
use serde_json::{json, Value};

use crate::measure::deflate_len;

fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|f| f.is_ascii_alphabetic() || f == '_') && c.all(|x| x.is_ascii_alphanumeric() || x == '_')
}

fn strs(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// Add every identifier-like string (keys and values) of a JSON document.
pub fn add_json_strings(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::String(s) => {
            if is_ident(s) {
                out.insert(s.clone());
            }
        }
        Value::Array(a) => a.iter().for_each(|x| add_json_strings(x, out)),
        Value::Object(o) => {
            for (k, x) in o {
                if is_ident(k) {
                    out.insert(k.clone());
                }
                add_json_strings(x, out);
            }
        }
        _ => {}
    }
}

fn add_blocks(v: &Value, out: &mut BTreeSet<String>) {
    if let Some(o) = v.as_object() {
        for (name, b) in o {
            out.insert(name.clone());
            out.extend(strs(&b["members"]).map(str::to_owned));
            if let Some(i) = b["instance"].as_str() {
                out.insert(i.to_string());
            }
        }
    }
}

/// Names looked up by string in *any* version's data (a pack may be loaded by
/// later versions), plus all game/backend-injected macro names.
pub fn load_externals(data_dir: &Path) -> Result<Externals, String> {
    let mut ext = Externals::default();
    let mut entries: Vec<_> = std::fs::read_dir(data_dir)
        .map_err(|e| format!("{}: {e}", data_dir.display()))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    entries.sort();
    for p in entries {
        let d: Value = serde_json::from_str(&std::fs::read_to_string(&p).map_err(|e| e.to_string())?)
            .map_err(|e| format!("{}: {e}", p.display()))?;
        add_inventory(&d, &mut ext);
    }
    Ok(ext)
}

/// Add the externally visible names of one version inventory
/// (`data/minecraft/<version>.json`).
pub fn add_inventory(d: &Value, ext: &mut Externals) {
    for c in d["contexts"].as_array().into_iter().flatten() {
        let en = &c["external_names"];
        ext.names.extend(strs(&en["entry_points"]).map(str::to_owned));
        ext.names.extend(strs(&en["attributes"]).map(str::to_owned));
        for st in ["vertex", "fragment"] {
            let s = &en[st];
            ext.names.extend(strs(&s["uniforms"]).map(str::to_owned));
            ext.names.extend(strs(&s["samplers"]).map(str::to_owned));
            add_blocks(&s["uniform_blocks"], &mut ext.names);
            add_blocks(&s["interface_blocks"], &mut ext.names);
        }
        ext.names.extend(strs(&en["vertex"]["inputs"]).map(str::to_owned));
        ext.fragment_outputs.extend(strs(&en["fragment"]["outputs"]).map(str::to_owned));
        ext.varyings.extend(strs(&en["vertex"]["outputs"]).map(str::to_owned));
        ext.varyings.extend(strs(&en["fragment"]["inputs"]).map(str::to_owned));
        if let Some(o) = c["configured_resources"].as_object() {
            ext.names.extend(o.keys().cloned());
        }
        if let Some(o) = c["post_uniform_block_members"].as_object() {
            for (k, v) in o {
                ext.names.insert(k.clone());
                ext.names.extend(strs(v).map(str::to_owned));
            }
        }
        if let Some(o) = c["vertex_bindings"].as_object() {
            for b in o.values() {
                ext.names.extend(strs(&b["attributes"]).map(str::to_owned));
            }
        }
        if let Some(o) = c["defines"].as_object() {
            ext.defines.extend(o.keys().cloned());
        }
    }
    if let Some(o) = d["vertex_formats"].as_object() {
        for v in o.values() {
            ext.names.extend(strs(v).map(str::to_owned));
        }
    }
    for b in d["backends"].as_array().into_iter().flatten() {
        for k in ["global_defines", "conditional_global_defines"] {
            if let Some(o) = b[k].as_object() {
                ext.defines.extend(o.keys().cloned());
            }
        }
    }
}

/// `(vertex id, fragment id)` pairs of a version's contexts, as group ids
/// (`minecraft:shaders/...`).
pub fn pairings(data: &Value) -> Vec<(String, String)> {
    let id = |p: &str| format!("minecraft:{}", p.strip_prefix("assets/minecraft/").unwrap_or(p));
    data["contexts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| Some((id(c["vertex"].as_str()?), id(c["fragment"].as_str()?))))
        .collect()
}

/// Libdeflate-backed size metric (raw bytes, raw DEFLATE bytes).
pub fn deflate_cost() -> CostFn {
    Arc::new(|s: &str| (s.len() as u64, deflate_len(s.as_bytes()).unwrap_or(0)))
}

/// Build a group from parsed files `(resource id, shader)`.
pub fn group(files: Vec<(String, Shader)>, mc: Option<McVersion>) -> ShaderGroup {
    ShaderGroup::new(files.into_iter().map(|(id, shader)| GroupFile { id, shader }).collect(), mc)
}

/// Parsed files `(resource id, shader)` and parse failures.
pub type LoadedTree = (Vec<(String, Shader)>, Vec<String>);

/// Parse every shader file under `<root>/shaders` (root = a version
/// directory or `assets/<namespace>`), with ids `<namespace>:shaders/...`.
/// Also collects identifier-like strings from JSON files there.
pub fn load_tree(
    root: &Path,
    namespace: &str,
    mc: Option<&McVersion>,
    json_names: &mut BTreeSet<String>,
) -> Result<LoadedTree, String> {
    let mut files = Vec::new();
    crate::walk_files(&root.join("shaders"), &mut files).map_err(|e| format!("{}: {e}", root.display()))?;
    let any_line = files.iter().filter(|f| crate::is_shader_file(f)).any(|f| std::fs::read_to_string(f).is_ok_and(|s| s.contains("__LINE__") || s.contains("__FILE__")));
    let mut out = Vec::new();
    let mut failed = Vec::new();
    for f in &files {
        let rel = f.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/");
        if f.extension().is_some_and(|e| e == "json") {
            if let Ok(v) = serde_json::from_str::<Value>(&std::fs::read_to_string(f).unwrap_or_default()) {
                add_json_strings(&v, json_names);
            }
            continue;
        }
        if !crate::is_shader_file(f) {
            continue;
        }
        let src = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let mut opts = ParseOptions::for_path(&rel);
        opts.minecraft = mc.cloned();
        match mcglsl::parse(&src, &opts) {
            Ok(mut sh) => {
                sh.uses_line_macro |= any_line;
                out.push((format!("{namespace}:{rel}"), sh));
            }
            Err(d) => {
                // Unknown content: every identifier it mentions is preserved.
                for t in mcglsl::lexer::lex(&src).tokens {
                    add_tokens(&t, json_names);
                }
                failed.push(format!("{}: {}", f.display(), d.0.first().map(|d| d.to_string()).unwrap_or_default()))
            }
        }
    }
    Ok((out, failed))
}

fn add_tokens(t: &mcglsl::lexer::Token, out: &mut BTreeSet<String>) {
    match &t.tok {
        mcglsl::lexer::Tok::Ident(s) => {
            out.insert(s.clone());
        }
        mcglsl::lexer::Tok::Directive(d) => d.tokens.iter().for_each(|t| add_tokens(t, out)),
        _ => {}
    }
}

/// Apply `+name,-name,...` switches: transformation names, or the renaming
/// switches `locals`, `globals`, `macros`, `include_symbols`, `fields`,
/// `varyings`, and `order_text_frequency`.
pub fn apply_switches(o: &mut mcglsl::ObfuscateOptions, spec: &str) -> Result<(), String> {
    for item in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let (on, name) = match item.as_bytes()[0] {
            b'-' => (false, &item[1..]),
            b'+' => (true, &item[1..]),
            _ => (true, item),
        };
        match name {
            "locals" => o.rename_locals = on,
            "globals" => o.rename_globals = on,
            "macros" => o.rename_macros = on,
            "include_symbols" => o.rename_include_symbols = on,
            "fields" => o.rename_fields = on,
            "varyings" => o.rename_varyings = on,
            "fragment_outputs" => o.rename_fragment_outputs = on,
            "order_text_frequency" => {
                o.name_order =
                    if on { mcglsl::obfuscate::NameOrder::TextFrequency } else { mcglsl::obfuscate::NameOrder::Alphabetic }
            }
            "alloc_varyings_last" => {
                o.allocation = if on { mcglsl::obfuscate::Allocation::CrossStageLast } else { Default::default() }
            }
            "alloc_first_occurrence" => {
                o.allocation = if on { mcglsl::obfuscate::Allocation::FirstOccurrence } else { Default::default() }
            }
            "all_transforms" => {
                for n in mcglsl::transform::TransformOptions::NAMES {
                    o.transforms.set(n, on)?;
                }
            }
            _ => o.transforms.set(name, on)?,
        }
    }
    Ok(())
}

pub fn map_json(stats: &ObfuscationStats) -> Value {
    json!({
        "renamed_identifiers": stats.renamed_identifiers,
        "renamed_occurrences": stats.renamed_occurrences,
        "preserved": stats.preserved,
        "symbols": stats.map.iter().map(|e| json!({
            "kind": e.kind,
            "old": e.old,
            "new": e.new,
            "preserved": e.preserved.map(|r| r.as_str()),
            "occurrences": e.occurrences,
            "files": e.files,
        })).collect::<Vec<_>>(),
    })
}
