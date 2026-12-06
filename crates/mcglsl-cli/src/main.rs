//! `mcglsl` command-line interface.

mod corpus;
mod measure;
mod experiment;
mod metadata;
mod obf;
mod pack;
mod report;
mod spirv_sem;
#[cfg(feature = "validation")]
mod validation;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use mcglsl::{normalize, parse, print, Diagnostic, McVersion, ParseOptions, PrintStyle};
use serde_json::{json, Value};

const USAGE: &str = "\
mcglsl — Minecraft GLSL parser / printer / minifier / obfuscator

USAGE:
  mcglsl parse <file> [--mc-version V] [--json] [--ast]
                                              (--ast writes the normalized AST after any diagnostics on stdout)
  mcglsl print <file> [--style pretty|minified] [-o <out>] [--mc-version V] [--force] [--json]
                                              (defaults to pretty; --json formats parse errors)
  mcglsl minify <file> [-o <out>] [--mc-version V] [--force] [--json] [--style pretty|minified]
                                              (defaults to minified; --json formats parse errors)
  mcglsl obfuscate <file|dir> [--mc-version V] [--profile conservative|balanced|aggressive]
                  [--data DIR] [--map map.json] [-o <out>] [--force]
                  [--transforms +name,-name,...] [--name-order alphabetic|text-frequency]
                  [--preserve NAME,...]
                                              (balanced by default; --data defaults to data/minecraft;
                                               a file under shaders/ is processed with its surrounding tree;
                                               directory input requires -o <out-dir>)
  mcglsl expand <stage> --root <dir-containing-shaders> [--mc-version V] [--define K[=V]]...
                [-o <out>] [--force]
                                              (expand imports and inject defines)
  mcglsl validate <file> [--version V [--context ID|--pack DIR] [--data DIR] [--corpus DIR]] [--json]
                                              (--mc-version is an alias; requires the validation feature)
  mcglsl spirv-sem <a.spvasm> <b.spvasm> [-o]
                                              (compare spirv-dis --raw-id listings; exit 0 if equal, 1 if
                                               different, 2 if inconclusive; -o writes .sem files on differences)
  mcglsl process-pack <pack-dir> <out-dir> [--style pretty|minified] [--mc-version V] [--force]
                      [--metadata FILE | --vanilla-dir DIR | --no-metadata] [--data DIR]
                      [--assume-complete]
                      [--obfuscate [--profile P] [--map map.json]
                       [--transforms +name,-name,...] [--name-order alphabetic|text-frequency]
                       [--preserve NAME,...]]
                                              (defaults to minified; --obfuscate emits minified obfuscated shaders;
                                               vanilla context comes from the metadata embedded for the version
                                               unless --metadata or --vanilla-dir selects another source;
                                               --data DIR replaces the embedded inventories)
  mcglsl export-metadata [--corpus DIR] [--data DIR] [--out DIR] [--only VERSION] [--check]
                                              (regenerate the pack metadata embedded in the binary from the
                                               vanilla corpus and data/minecraft; --check exits 1 if stale)
  mcglsl corpus [--corpus DIR] [--data DIR] [--out DIR] [--reports DIR] [--no-compiler]
                [--glslang PATH] [--jobs N] [--only VERSION] [--transforms +name,-name,...]
  mcglsl report-diff <old.json> <new.json>
  mcglsl obf-experiment [--corpus DIR] [--data DIR] [--base SPEC] [--variant SPEC]...
                                              (compare obfuscation option sets over the corpus;
                                               base defaults to balanced; SPEC = profile[:switches],
                                               e.g. balanced:-remove_braces)
  mcglsl size <files...>                      (raw and libdeflate raw-DEFLATE level-12 sizes;
                                               the compressed column is zero without the deflate feature)

Shader output defaults to stdout for print, minify, expand and single-file
obfuscate. These commands require --force to replace an existing -o file.
Use a separate directory for pack and corpus outputs and a fresh path for
each rename map.";

pub struct Args {
    pub pos: Vec<String>,
    pub flags: Vec<(String, Option<String>)>,
}

impl Args {
    fn parse(raw: Vec<String>) -> Args {
        const VALUED: &[&str] = &[
            "--mc-version", "--style", "-o", "--corpus", "--data", "--out", "--reports", "--glslang", "--jobs", "--only",
            "--root", "--define", "--profile", "--map", "--transforms", "--name-order", "--preserve", "--base", "--variant",
            "--version", "--context", "--pack", "--vanilla-dir", "--metadata",
        ];
        let mut pos = Vec::new();
        let mut flags = Vec::new();
        let mut it = raw.into_iter();
        while let Some(a) = it.next() {
            if a.starts_with('-') && a.len() > 1 {
                if let Some((k, v)) = a.split_once('=') {
                    flags.push((k.to_string(), Some(v.to_string())));
                } else if VALUED.contains(&a.as_str()) {
                    let v = it.next();
                    flags.push((a, v));
                } else {
                    flags.push((a, None));
                }
            } else {
                pos.push(a);
            }
        }
        Args { pos, flags }
    }
    pub fn get(&self, k: &str) -> Option<&str> {
        self.flags.iter().rev().find(|(n, _)| n == k).and_then(|(_, v)| v.as_deref())
    }
    pub fn has(&self, k: &str) -> bool {
        self.flags.iter().any(|(n, _)| n == k)
    }
}

pub fn diag_json(d: &Diagnostic) -> Value {
    json!({
        "severity": d.severity.as_str(),
        "category": d.category.as_str(),
        "code": d.code,
        "message": d.message,
        "location": d.location.as_ref().map(|l| json!({
            "path": l.path, "line": l.line, "column": l.column,
            "end_line": l.end_line, "end_column": l.end_column,
            "span": [l.span.start, l.span.end],
        })),
        "related": d.related.iter().map(diag_json).collect::<Vec<_>>(),
        "context": d.context.iter().map(|c| json!({"kind": c.kind, "path": c.location.path, "line": c.location.line, "column": c.location.column})).collect::<Vec<_>>(),
    })
}

fn opts_for(path: &str, args: &Args) -> Result<ParseOptions, String> {
    let mut o = ParseOptions::for_path(path);
    if let Some(v) = args.get("--mc-version") {
        o.minecraft = Some(v.parse::<McVersion>()?);
    }
    Ok(o)
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))
}

fn write_out(path: &str, content: &str, force: bool, inputs: &[&str]) -> Result<(), String> {
    let p = Path::new(path);
    for i in inputs {
        if let (Ok(a), Ok(b)) = (std::fs::canonicalize(i), std::fs::canonicalize(p)) {
            if a == b {
                return Err(format!("refusing to overwrite input file {path}"));
            }
        }
    }
    if p.exists() && !force {
        return Err(format!("{path} exists (use --force to overwrite)"));
    }
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(p, content).map_err(|e| format!("{path}: {e}"))
}

fn report_diags(diags: &[Diagnostic], json_out: bool) {
    if json_out {
        println!("{}", serde_json::to_string_pretty(&Value::Array(diags.iter().map(diag_json).collect())).unwrap());
    } else {
        for d in diags {
            eprintln!("{d}");
        }
    }
}

fn cmd_parse(args: &Args) -> Result<ExitCode, String> {
    let path = args.pos.get(1).ok_or("parse: missing <file>")?;
    let src = read(path)?;
    let json_out = args.has("--json");
    match parse(&src, &opts_for(path, args)?) {
        Ok(sh) => {
            report_diags(&sh.warnings, json_out);
            if args.has("--ast") {
                print!("{}", normalize(&sh));
            } else if !json_out {
                eprintln!("{path}: parsed OK (syntax only; semantic validity not checked)");
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(d) => {
            report_diags(&d.0, json_out);
            Ok(ExitCode::from(1))
        }
    }
}

fn cmd_print(args: &Args, style: PrintStyle) -> Result<ExitCode, String> {
    let path = args.pos.get(1).ok_or("missing <file>")?;
    let src = read(path)?;
    let style = match args.get("--style") {
        Some("pretty") => PrintStyle::Pretty,
        Some("minified") | Some("min") => PrintStyle::Minified,
        Some(s) => return Err(format!("unknown style `{s}`")),
        None => style,
    };
    match parse(&src, &opts_for(path, args)?) {
        Ok(sh) => {
            let out = match style {
                PrintStyle::Minified => mcglsl::print_minified_with_cost(&sh, &*obf::deflate_cost()).0,
                PrintStyle::Pretty => print(&sh, style),
            };
            match args.get("-o") {
                Some(o) => write_out(o, &out, args.has("--force"), &[path])?,
                None => print!("{out}"),
            }
            Ok(ExitCode::SUCCESS)
        }
        Err(d) => {
            report_diags(&d.0, args.has("--json"));
            Ok(ExitCode::from(1))
        }
    }
}

#[cfg(feature = "validation")]
fn cmd_validate(args: &Args) -> Result<ExitCode, String> {
    validation::command(args)
}

#[cfg(not(feature = "validation"))]
fn cmd_validate(_args: &Args) -> Result<ExitCode, String> {
    eprintln!("error [feature-disabled]: validation is an opt-in feature; rebuild with `--features validation`");
    Ok(ExitCode::from(2))
}

/// Externals and pairings for `--mc-version` from `--data` (default
/// `data/minecraft`, skipped with a warning if missing).
fn obf_context(args: &Args, mc: Option<&McVersion>) -> (mcglsl::Externals, Vec<(String, String)>) {
    let data = PathBuf::from(args.get("--data").unwrap_or("data/minecraft"));
    let ext = match obf::load_externals(&data) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("warning: no Minecraft context data ({e}); only names declared with interface qualifiers are preserved");
            Default::default()
        }
    };
    let mut pairs = Vec::new();
    if let Some(v) = mc {
        if let Ok(t) = std::fs::read_to_string(data.join(format!("{v}.json"))) {
            if let Ok(d) = serde_json::from_str::<Value>(&t) {
                pairs = obf::pairings(&d);
            }
        }
    }
    (ext, pairs)
}

fn obf_options(args: &Args) -> Result<mcglsl::ObfuscateOptions, String> {
    let profile: mcglsl::Profile = args.get("--profile").unwrap_or("balanced").parse()?;
    let mut o = mcglsl::ObfuscateOptions::for_profile(profile);
    o.cost = Some(obf::deflate_cost());
    if let Some(t) = args.get("--transforms") {
        obf::apply_switches(&mut o, t)?;
    }
    if let Some(n) = args.get("--name-order") {
        o.name_order = match n {
            "alphabetic" => mcglsl::obfuscate::NameOrder::Alphabetic,
            "text-frequency" => mcglsl::obfuscate::NameOrder::TextFrequency,
            _ => return Err(format!("unknown --name-order `{n}`")),
        };
    }
    for p in args.flags.iter().filter(|(k, _)| k == "--preserve").filter_map(|(_, v)| v.as_ref()) {
        o.preserve.extend(p.split(',').map(str::to_owned));
    }
    Ok(o)
}

/// (resource id, relative path, text) per file, statistics, parse failures.
type ObfuscatedTree = (Vec<(String, String, String)>, mcglsl::ObfuscationStats, Vec<String>);

/// Obfuscate the shader tree under `root` (a directory containing `shaders/`).
/// Returns (resource id, relative path, output text) for every parsed shader.
fn obfuscate_tree(
    roots: &[(PathBuf, String)],
    args: &Args,
    mc: Option<&McVersion>,
    (mut ext, pairs): (mcglsl::Externals, Vec<(String, String)>),
) -> Result<ObfuscatedTree, String> {
    let mut files = Vec::new();
    let mut failed = Vec::new();
    let mut rels = std::collections::HashMap::new();
    for (root, ns) in roots {
        let (f, bad) = obf::load_tree(root, ns, mc, &mut ext.names)?;
        for (id, _) in &f {
            let rel = id.split_once(':').map(|(_, r)| r.to_string()).unwrap_or_default();
            rels.insert(id.clone(), (root.clone(), rel));
        }
        files.extend(f);
        failed.extend(bad);
    }
    let mut group = obf::group(files, mc.cloned());
    for (v, f) in &pairs {
        group.add_pairing(v, f);
    }
    let opts = obf_options(args)?;
    let stats = mcglsl::obfuscate_group(&mut group, &ext, &opts);
    let cost = opts.cost.clone().unwrap();
    let out = group
        .files
        .iter()
        .map(|f| {
            let (text, _) = mcglsl::print_minified_with_cost(&f.shader, &*cost);
            (f.id.clone(), rels[&f.id].1.clone(), text)
        })
        .collect();
    Ok((out, stats, failed))
}

fn write_map(args: &Args, stats: &mcglsl::ObfuscationStats) -> Result<(), String> {
    if let Some(m) = args.get("--map") {
        let text = serde_json::to_string_pretty(&obf::map_json(stats)).unwrap();
        write_out(m, &text, args.has("--force"), &[])?;
    }
    Ok(())
}

/// Find `<root>` such that `path` is `<root>/shaders/...`.
fn shaders_root(path: &Path) -> Option<(PathBuf, String)> {
    let abs = std::fs::canonicalize(path).ok()?;
    let mut cur = abs.parent();
    while let Some(d) = cur {
        if d.file_name().is_some_and(|n| n == "shaders") {
            let root = d.parent()?.to_path_buf();
            // assets/<ns>/shaders -> namespace <ns>
            let ns = match (root.file_name(), root.parent().and_then(|p| p.file_name())) {
                (Some(n), Some(a)) if a == "assets" => n.to_string_lossy().into_owned(),
                _ => "minecraft".to_string(),
            };
            return Some((root, ns));
        }
        cur = d.parent();
    }
    None
}

/// Roots of a pack (`assets/<ns>`) or a single directory containing `shaders/`.
fn tree_roots(dir: &Path) -> Vec<(PathBuf, String)> {
    if dir.join("shaders").is_dir() {
        return vec![(dir.to_path_buf(), "minecraft".to_string())];
    }
    let mut v = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir.join("assets")) {
        for e in rd.flatten() {
            if e.path().join("shaders").is_dir() {
                v.push((e.path(), e.file_name().to_string_lossy().into_owned()));
            }
        }
    }
    v.sort();
    v
}

fn cmd_obfuscate(args: &Args) -> Result<ExitCode, String> {
    let path = PathBuf::from(args.pos.get(1).ok_or("obfuscate: missing <file|dir>")?);
    let mc: Option<McVersion> = args.get("--mc-version").map(str::parse).transpose()?;
    if path.is_dir() {
        let roots = tree_roots(&path);
        if roots.is_empty() {
            return Err(format!("{}: no shaders/ or assets/<ns>/shaders/ directory", path.display()));
        }
        let out = PathBuf::from(args.get("-o").ok_or("obfuscate <dir>: missing -o <out-dir>")?);
        if let (Ok(a), Ok(b)) = (std::fs::canonicalize(&path), std::fs::canonicalize(&out)) {
            if b.starts_with(&a) {
                return Err("output directory must not be inside the input".into());
            }
        }
        let (files, stats, failed) = obfuscate_tree(&roots, args, mc.as_ref(), obf_context(args, mc.as_ref()))?;
        for (id, rel, text) in &files {
            let ns = id.split_once(':').map_or("minecraft", |x| x.0);
            let base = if path.join("shaders").is_dir() { out.clone() } else { out.join("assets").join(ns) };
            write_out(&base.join(rel).to_string_lossy(), text, args.has("--force"), &[])?;
        }
        write_map(args, &stats)?;
        for f in &failed {
            eprintln!("parse error (not written): {f}");
        }
        eprintln!(
            "obfuscated {} files: {} identifiers renamed ({} occurrences)",
            files.len(),
            stats.renamed_identifiers,
            stats.renamed_occurrences
        );
        return Ok(if failed.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(1) });
    }
    let p = path.to_string_lossy().to_string();
    let (roots, target_id) = match shaders_root(&path) {
        Some((root, ns)) => {
            let rel = std::fs::canonicalize(&path)
                .map_err(|e| e.to_string())?
                .strip_prefix(std::fs::canonicalize(&root).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            (vec![(root, ns.clone())], Some(format!("{ns}:{rel}")))
        }
        None => (Vec::new(), None),
    };
    let text = if let Some(tid) = target_id {
        let (files, stats, failed) = obfuscate_tree(&roots, args, mc.as_ref(), obf_context(args, mc.as_ref()))?;
        write_map(args, &stats)?;
        match files.into_iter().find(|f| f.0 == tid) {
            Some(f) => f.2,
            None => return Err(format!("{p} failed to parse: {}", failed.join("; "))),
        }
    } else {
        // Standalone file: its imports cannot be resolved.
        let src = read(&p)?;
        let mut sh = parse(&src, &opts_for(&p, args)?).map_err(|d| d.to_string())?;
        let opts = obf_options(args)?;
        let stats = mcglsl::obfuscate(&mut sh, &opts).map_err(|d| d.to_string())?;
        for w in &stats.warnings {
            eprintln!("{w}");
        }
        write_map(args, &stats)?;
        mcglsl::print_minified_with_cost(&sh, &*opts.cost.unwrap()).0
    };
    match args.get("-o") {
        Some(o) => write_out(o, &text, args.has("--force"), &[&p])?,
        None => print!("{text}"),
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_expand(args: &Args) -> Result<ExitCode, String> {
    use mcglsl::resolve::{expand_imports, inject_defines_after_first_lf, ExpandOptions, ImportStyle};
    let path = args.pos.get(1).ok_or("expand: missing <stage>")?;
    let root = PathBuf::from(args.get("--root").ok_or("expand: missing --root <dir containing shaders/>")?);
    let mc: Option<McVersion> = args.get("--mc-version").map(str::parse).transpose()?;
    let abs = std::fs::canonicalize(path).map_err(|e| format!("{path}: {e}"))?;
    let rel = abs
        .strip_prefix(std::fs::canonicalize(&root).map_err(|e| e.to_string())?)
        .map_err(|_| format!("{path} is not under {}", root.display()))?
        .to_string_lossy()
        .replace('\\', "/");
    let src = read(path)?;
    let resolver = mcglsl::FsResolver::minecraft_dir(&root);
    let style = ImportStyle::for_version(mc.as_ref());
    let e = expand_imports(&format!("minecraft:{rel}"), &src, &resolver, &ExpandOptions::for_style(style))
        .map_err(|d| d.to_string())?;
    let defines: Vec<(String, Option<String>)> = args
        .flags
        .iter()
        .filter(|(k, _)| k == "--define")
        .filter_map(|(_, v)| v.as_ref())
        .map(|d| match d.split_once('=') {
            Some((k, v)) => (k.to_string(), Some(v.to_string())),
            None => (d.to_string(), None),
        })
        .collect();
    let out = inject_defines_after_first_lf(&e.source, &defines);
    match args.get("-o") {
        Some(o) => write_out(o, &out, args.has("--force"), &[path])?,
        None => print!("{out}"),
    }
    Ok(ExitCode::SUCCESS)
}

fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        if e.file_type()?.is_dir() {
            walk_files(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

pub fn is_shader_file(p: &Path) -> bool {
    matches!(p.extension().and_then(|e| e.to_str()), Some("vsh" | "fsh" | "glsl"))
}

fn cmd_process_pack(args: &Args) -> Result<ExitCode, String> {
    let inp = PathBuf::from(args.pos.get(1).ok_or("process-pack: missing <pack-dir>")?);
    let out = PathBuf::from(args.pos.get(2).ok_or("process-pack: missing <out-dir>")?);
    let style = match args.get("--style") {
        Some("pretty") => PrintStyle::Pretty,
        _ => PrintStyle::Minified,
    };
    let ci = std::fs::canonicalize(&inp).map_err(|e| e.to_string())?;
    if let Ok(co) = std::fs::canonicalize(&out) {
        if co == ci || co.starts_with(&ci) {
            return Err("output directory must not be inside the input pack".into());
        }
        if !args.has("--force") {
            return Err(format!("{} exists (use --force)", out.display()));
        }
    }
    let mut files = Vec::new();
    walk_files(&inp, &mut files).map_err(|e| e.to_string())?;
    let meta = pack::read_meta(&inp);
    let overlays = pack::declares_overlays(&meta);
    let mc = if let Some(v) = args.get("--mc-version") {
        Some(v.parse::<McVersion>()?)
    } else if overlays {
        None
    } else {
        pack::infer_version(&meta, args)
    };
    let open = !args.has("--assume-complete") || overlays;
    if overlays && args.has("--assume-complete") {
        eprintln!("note: using open-pack safeguards for packs with overlays");
    }
    // Processed shader outputs by path relative to the pack.
    let (processed, stats, errors) = if open {
        pack::process_open_tree(&inp, &meta, args, mc.as_ref(), style)?
    } else if args.has("--obfuscate") {
        let roots = tree_roots(&inp);
        let (outs, stats, errors) = obfuscate_tree(&roots, args, mc.as_ref(), pack::context(args, mc.as_ref()))?;
        let outputs = outs.into_iter().map(|(id, rel, text)| {
            let ns = id.split_once(':').map_or("minecraft", |x| x.0);
            let p = if inp.join("shaders").is_dir() { PathBuf::from(rel) } else { Path::new("assets").join(ns).join(rel) };
            (p, text)
        }).collect();
        (outputs, stats, errors)
    } else {
        Default::default()
    };
    for f in &errors {
        eprintln!("parse error (copied unchanged): {f}");
    }
    let mut failed = if open { errors.len() } else { 0 };
    if args.has("--obfuscate") {
        write_map(args, &stats)?;
        eprintln!("{} identifiers renamed ({} occurrences)", stats.renamed_identifiers, stats.renamed_occurrences);
    }
    let cost = obf::deflate_cost();
    // A macro from an include can observe the includer's line numbers, so
    // `__LINE__` anywhere in the pack makes every printed file line-preserving.
    let any_line_macro = !open &&
        files.iter().filter(|f| is_shader_file(f)).any(|f| std::fs::read_to_string(f).is_ok_and(|s| s.contains("__LINE__") || s.contains("__FILE__")));
    for f in &files {
        let rel = f.strip_prefix(&inp).unwrap();
        let dest = out.join(rel);
        std::fs::create_dir_all(dest.parent().unwrap()).map_err(|e| e.to_string())?;
        if let Some(text) = processed.get(rel) {
            std::fs::write(&dest, text).map_err(|e| e.to_string())?;
        } else if !open && is_shader_file(f) {
            let src = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
            let rel_s = rel.to_string_lossy().replace('\\', "/");
            let mut opts = ParseOptions::for_path(&rel_s);
            opts.minecraft = mc.clone();
            match parse(&src, &opts) {
                Ok(mut sh) => {
                    sh.uses_line_macro |= any_line_macro;
                    for w in &sh.warnings {
                        eprintln!("{w}");
                    }
                    let text = match style {
                        PrintStyle::Minified => mcglsl::print_minified_with_cost(&sh, &*cost).0,
                        PrintStyle::Pretty => print(&sh, style),
                    };
                    std::fs::write(&dest, text).map_err(|e| e.to_string())?
                }
                Err(d) => {
                    failed += 1;
                    eprintln!("{d}\n{}: copied unchanged", f.display());
                    std::fs::copy(f, &dest).map_err(|e| e.to_string())?;
                }
            }
        } else {
            std::fs::copy(f, &dest).map_err(|e| e.to_string())?;
        }
    }
    eprintln!("processed {} files into {} ({failed} shader(s) failed to parse)", files.len(), out.display());
    Ok(if failed > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

/// `mcglsl size <files...>`: raw and raw-DEFLATE (libdeflate level 12) sizes.
fn cmd_size(args: &Args) -> Result<ExitCode, String> {
    let (mut tr, mut td) = (0u64, 0u64);
    for p in &args.pos[1..] {
        let b = std::fs::read(p).map_err(|e| format!("{p}: {e}"))?;
        let d = measure::deflate_len(&b).unwrap_or(0);
        tr += b.len() as u64;
        td += d;
        println!("{}\t{}\t{}", b.len(), d, p);
    }
    if args.pos.len() > 2 {
        println!("{tr}\t{td}\ttotal");
    }
    Ok(ExitCode::SUCCESS)
}

/// `mcglsl spirv-sem a.spvasm b.spvasm`: compare two `spirv-dis --raw-id`
/// listings with the semantic rendering used by the corpus harness (exit 0
/// if equal, 1 if different, 2 if inconclusive; `-o` writes the renderings next to the inputs).
fn cmd_spirv_sem(args: &Args) -> Result<ExitCode, String> {
    let [_, a, b] = &args.pos[..] else { return Err("usage: mcglsl spirv-sem <a.spvasm> <b.spvasm>".into()) };
    let ra = spirv_sem::render(&std::fs::read_to_string(a).map_err(|e| format!("{a}: {e}"))?);
    let rb = spirv_sem::render(&std::fs::read_to_string(b).map_err(|e| format!("{b}: {e}"))?);
    let (ra, rb) = match (ra, rb) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => {
            println!("inconclusive: {e}");
            return Ok(ExitCode::from(2));
        }
    };
    if ra == rb {
        println!("equal");
        Ok(ExitCode::SUCCESS)
    } else {
        if args.has("-o") {
            let _ = std::fs::write(format!("{a}.sem"), &ra);
            let _ = std::fs::write(format!("{b}.sem"), &rb);
        }
        println!("different");
        Ok(ExitCode::from(1))
    }
}

/// The usage lines of subcommand `cmd` (its `mcglsl cmd` line and the
/// indented continuation lines after it), or the whole text.
fn usage_for(cmd: Option<&str>) -> String {
    let Some(cmd) = cmd else { return USAGE.to_string() };
    let head = format!("  mcglsl {cmd}");
    let mut out = Vec::new();
    let mut inside = false;
    for line in USAGE.lines() {
        if line.starts_with("  mcglsl ") {
            inside = line == head || line.starts_with(&format!("{head} "));
        } else if !line.starts_with("   ") {
            inside = false;
        }
        if inside {
            out.push(line);
        }
    }
    if out.is_empty() {
        return USAGE.to_string();
    }
    format!("USAGE:\n{}\n", out.join("\n"))
}

fn main() -> ExitCode {
    let args = Args::parse(std::env::args().skip(1).collect());
    // `--help`/`-h` (anywhere) prints usage and does nothing else.
    if args.has("--help") || args.has("-h") || args.pos.first().map(String::as_str) == Some("help") {
        let cmd = match args.pos.first().map(String::as_str) {
            Some("help") => args.pos.get(1).map(String::as_str),
            c => c,
        };
        println!("{}", usage_for(cmd));
        return ExitCode::SUCCESS;
    }
    let r = match args.pos.first().map(String::as_str) {
        Some("parse") => cmd_parse(&args),
        Some("print") => cmd_print(&args, PrintStyle::Pretty),
        Some("minify") => cmd_print(&args, PrintStyle::Minified),
        Some("obfuscate") => cmd_obfuscate(&args),
        Some("validate") => cmd_validate(&args),
        Some("process-pack") => cmd_process_pack(&args),
        Some("expand") => cmd_expand(&args),
        Some("corpus") => corpus::run(&args),
        Some("report-diff") => report::diff(&args),
        Some("size") => cmd_size(&args),
        Some("obf-experiment") => experiment::run(&args),
        Some("export-metadata") => metadata::command(&args),
        Some("spirv-sem") => cmd_spirv_sem(&args),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match r {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}
