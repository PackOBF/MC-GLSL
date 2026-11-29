//! Corpus test harness: every version and shader under the vanilla corpus.
//!
//! For each file: parse, print pretty and minified, re-parse both, compare
//! normalized ASTs, check idempotence, measure raw and raw-DEFLATE sizes.
//! For each Minecraft compilation context (from `data/minecraft/<v>.json`):
//! expand imports the way the game does, inject the context's defines, and
//! compile+link original and minified stage pairs with glslangValidator,
//! comparing results and glslang's intermediate trees.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Instant;

use mcglsl::resolve::{expand_imports, inject_defines_after_first_lf, ExpandOptions, ImportStyle};
use mcglsl::obfuscate::{canonical_units, Profile};
use mcglsl::{normalize, parse, print, McVersion, MemoryResolver, ObfuscateOptions, ParseOptions, PrintStyle, Shader};
use serde_json::{json, Value};

use crate::measure::{deflate_len, LEVEL, LIBDEFLATE_VERSION};
use crate::obf;
use crate::{diag_json, is_shader_file, walk_files, Args};

/// Profile whose output also goes to `out/corpus/<v>/obfuscated/`.
pub const DEFAULT_PROFILE: Profile = Profile::Balanced;

struct Sizes {
    raw: u64,
    deflate: Option<u64>,
}

fn sizes(s: &str) -> Sizes {
    Sizes { raw: s.len() as u64, deflate: deflate_len(s.as_bytes()) }
}

fn sizes_json(s: &Sizes) -> Value {
    json!({"raw": s.raw, "deflate": s.deflate})
}

struct StyleResult {
    reparse_ok: bool,
    reparse_errors: Vec<Value>,
    equivalent: bool,
    idempotent: bool,
    sizes: Sizes,
}

fn write_file(path: &Path, content: &str) {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(path, content);
}

fn check_style(
    orig_norm: &str,
    printed: &str,
    reprint: &dyn Fn(&mcglsl::Shader) -> String,
    opts: &ParseOptions,
    ast_dir: &Path,
    rel: &str,
    tag: &str,
) -> StyleResult {
    let sizes = sizes(printed);
    match parse(printed, opts) {
        Ok(sh) => {
            let n = normalize(&sh);
            let equivalent = n == orig_norm;
            if !equivalent {
                write_file(&ast_dir.join(format!("{rel}.{tag}.ast")), &n);
            }
            let idempotent = reprint(&sh) == printed;
            StyleResult { reparse_ok: true, reparse_errors: vec![], equivalent, idempotent, sizes }
        }
        Err(d) => StyleResult {
            reparse_ok: false,
            reparse_errors: d.iter().map(diag_json).collect(),
            equivalent: false,
            idempotent: false,
            sizes,
        },
    }
}


fn style_json(r: &StyleResult) -> Value {
    json!({
        "reparse_ok": r.reparse_ok,
        "reparse_errors": r.reparse_errors,
        "equivalent": r.equivalent,
        "idempotent": r.idempotent,
        "sizes": sizes_json(&r.sizes),
    })
}

/// Corpus directory name (`v1-21-4`) → Minecraft version id (`1.21.4`).
fn mc_id(dir: &str) -> String {
    dir.trim_start_matches('v').replace('-', ".")
}

pub fn run(args: &Args) -> Result<ExitCode, String> {
    let corpus = PathBuf::from(args.get("--corpus").unwrap_or("vanilla-shaders/vanilla"));
    let data_dir = PathBuf::from(args.get("--data").unwrap_or("data/minecraft"));
    let out_dir = PathBuf::from(args.get("--out").unwrap_or("out/corpus"));
    let reports = PathBuf::from(args.get("--reports").unwrap_or("reports"));
    let glslang = args.get("--glslang").unwrap_or("glslangValidator").to_string();
    let jobs: usize = args
        .get("--jobs")
        .and_then(|j| j.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()));
    let compiler = !args.has("--no-compiler");
    let glslang_version = if compiler {
        Command::new(&glslang)
            .arg("--version")
            .output()
            .ok()
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| s.lines().next().map(str::to_owned))
    } else {
        None
    };

    let mut versions: Vec<String> = std::fs::read_dir(&corpus)
        .map_err(|e| format!("{}: {e}", corpus.display()))?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().join("shaders").is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    versions.sort_by_key(|v| v.parse::<McVersion>().unwrap_or(McVersion(vec![u32::MAX])));
    if let Some(only) = args.get("--only") {
        versions.retain(|v| v == only || mc_id(v) == only);
    }

    let externals = obf::load_externals(&data_dir)?;
    let t_all = Instant::now();
    let mut version_reports = Vec::new();
    for vdir in &versions {
        eprintln!("== {vdir}");
        version_reports.push(run_version(
            vdir,
            (&corpus, &out_dir),
            &data_dir,
            if compiler && glslang_version.is_some() { Some(glslang.as_str()) } else { None },
            jobs,
            &externals,
            args.get("--transforms"),
        )?);
    }

    let aggregate = aggregate(&version_reports);
    let report = json!({
        "schema": 1,
        "tool": {
            "mcglsl": env!("CARGO_PKG_VERSION"),
            "libdeflate": LIBDEFLATE_VERSION,
            "deflate_level": LEVEL,
            "deflate_api": "libdeflate_deflate_compress (raw DEFLATE)",
            "glslang": glslang_version,
        },
        "elapsed_ms": t_all.elapsed().as_millis() as u64,
        "aggregate": aggregate,
        "versions": version_reports,
    });
    std::fs::create_dir_all(&reports).map_err(|e| e.to_string())?;
    let jpath = reports.join("corpus.json");
    std::fs::write(&jpath, serde_json::to_string_pretty(&report).unwrap()).map_err(|e| e.to_string())?;
    let md = crate::report::markdown(&report);
    std::fs::write(reports.join("corpus.md"), &md).map_err(|e| e.to_string())?;
    eprintln!("{}", crate::report::summary_text(&report));
    eprintln!("wrote {} and {}", jpath.display(), reports.join("corpus.md").display());
    let failed = aggregate["failures"].as_u64().unwrap_or(0);
    Ok(if failed > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS })
}

fn run_version(
    vdir: &str,
    (corpus, out_dir): (&Path, &Path),
    data_dir: &Path,
    glslang: Option<&str>,
    jobs: usize,
    externals: &mcglsl::Externals,
    switches: Option<&str>,
) -> Result<Value, String> {
    let vpath = corpus.join(vdir);
    let out = &out_dir.join(vdir);
    let mc: Option<McVersion> = vdir.parse().ok();
    let cost = obf::deflate_cost();
    let guarded = |sh: &Shader| mcglsl::print_minified_with_cost(sh, &*cost).0;
    let mut parsed_files: Vec<(String, Shader)> = Vec::new();
    let mut files = Vec::new();
    walk_files(&vpath.join("shaders"), &mut files).map_err(|e| e.to_string())?;
    let metadata_files = files.iter().filter(|f| f.extension().is_some_and(|e| e == "json")).count();
    files.retain(|f| is_shader_file(f));

    let mut file_reports = Vec::new();
    // id -> source, for both variants (used by compile checks)
    let mut orig_sources = HashMap::new();
    let mut min_sources = HashMap::new();
    #[cfg(feature = "validation")]
    let mut pretty_sources = HashMap::new();
    let ast_dir = out.join("ast");
    // If any file of the version mentions __LINE__, preserve lines everywhere
    // (a macro from an include can observe the includer's line numbers).
    let any_line_macro = files.iter().any(|f| std::fs::read_to_string(f).is_ok_and(|s| s.contains("__LINE__") || s.contains("__FILE__")));
    // Metadata for this version.
    let data_path = data_dir.join(format!("{}.json", mc_id(vdir)));
    let data: Option<Value> = match std::fs::read_to_string(&data_path) {
        Ok(text) => Some(serde_json::from_str(&text).map_err(|e| format!("{}: {e}", data_path.display()))?),
        Err(_) => None,
    };
    let mut macro_names = std::collections::HashSet::new();
    for f in &files {
        let source = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        for t in mcglsl::lexer::lex(&source).tokens {
            if let mcglsl::lexer::Tok::Directive(d) = t.tok {
                if d.name == "define" {
                    if let Some(name) = d.tokens.first() {
                        macro_names.insert(name.text().to_owned());
                    }
                }
            }
        }
    }
    // A backend alias to a single non-macro identifier cannot introduce an
    // operator when expanded. Keep other injected replacements conservative.
    if let Some(data) = &data {
        let known = |name: &str| externals.defines.contains(name) || macro_names.contains(name);
        let mut injected = Vec::new();
        for c in data["contexts"].as_array().into_iter().flatten() {
            if let Some(o) = c["defines"].as_object() { injected.extend(o.keys().cloned()); }
        }
        for b in data["backends"].as_array().into_iter().flatten() {
            if let Some(o) = b["conditional_global_defines"].as_object() { injected.extend(o.keys().cloned()); }
            for (name, value) in b["global_defines"].as_object().into_iter().flatten() {
                let alias = value.as_str().is_some_and(|v| {
                    let lexed = mcglsl::lexer::lex(v);
                    matches!(lexed.tokens.as_slice(), [t] if matches!(&t.tok, mcglsl::lexer::Tok::Ident(s) if !known(s)))
                });
                if !alias { injected.push(name.clone()); }
            }
        }
        macro_names.extend(injected);
    } else {
        macro_names.extend(externals.defines.iter().cloned());
    }
    let macro_names = std::sync::Arc::new(macro_names);
    for f in &files {
        let rel = f.strip_prefix(&vpath).unwrap().to_string_lossy().replace('\\', "/");
        let src = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        let id = format!("minecraft:{rel}");
        orig_sources.insert(id.clone(), src.clone());
        let mut opts = ParseOptions::for_path(&rel);
        opts.minecraft = mc.clone();
        opts.external_macros = Some(macro_names.clone());
        let kind = match opts.kind {
            mcglsl::SourceKind::Stage(s) => s.as_str(),
            mcglsl::SourceKind::Include => "include",
        };
        let t0 = Instant::now();
        let parsed = parse(&src, &opts);
        let parse_us = t0.elapsed().as_micros() as u64;
        let orig_sizes = sizes(&src);
        let mut rep = json!({
            "path": rel,
            "kind": kind,
            "sizes": {"original": sizes_json(&orig_sizes)},
            "parse_us": parse_us,
        });
        match parsed {
            Err(d) => {
                rep["parse_ok"] = json!(false);
                rep["parse_errors"] = d.iter().map(diag_json).collect();
                eprintln!("  PARSE FAIL {rel}: {}", d.0.first().map(|d| d.to_string()).unwrap_or_default());
            }
            Ok(mut sh) => {
                sh.uses_line_macro |= any_line_macro;
                rep["parse_ok"] = json!(true);
                rep["warnings"] = sh.warnings.iter().map(diag_json).collect();
                let norm = normalize(&sh);
                write_file(&ast_dir.join(format!("{rel}.ast")), &norm);
                let t1 = Instant::now();
                let pretty = print(&sh, PrintStyle::Pretty);
                let (min, lit) = mcglsl::print_minified_with_cost(&sh, &*cost);
                let print_us = t1.elapsed().as_micros() as u64;
                write_file(&out.join("pretty").join(&rel), &pretty);
                write_file(&out.join("minified").join(&rel), &min);
                min_sources.insert(id.clone(), min.clone());
                #[cfg(feature = "validation")]
                pretty_sources.insert(id.clone(), pretty.clone());
                let pr =
                    check_style(&norm, &pretty, &|s: &Shader| print(s, PrintStyle::Pretty), &opts, &ast_dir, &rel, "pretty");
                let mr = check_style(&norm, &min, &guarded, &opts, &ast_dir, &rel, "minified");
                for (tag, r) in [("pretty", &pr), ("minified", &mr)] {
                    if !(r.reparse_ok && r.equivalent && r.idempotent) {
                        eprintln!(
                            "  {tag} FAIL {rel}: reparse={} equivalent={} idempotent={}",
                            r.reparse_ok, r.equivalent, r.idempotent
                        );
                    }
                }
                rep["print_us"] = json!(print_us);
                rep["sizes"]["pretty"] = sizes_json(&pr.sizes);
                rep["sizes"]["minified"] = sizes_json(&mr.sizes);
                rep["pretty"] = style_json(&pr);
                rep["minified"] = style_json(&mr);
                rep["uses_line_macro"] = json!(sh.uses_line_macro);
                rep["minified"]["literals"] = json!(format!("{lit:?}").to_lowercase());
                parsed_files.push((id.clone(), sh));
            }
        }
        file_reports.push(rep);
    }

    let pairs = data.as_ref().map(obf::pairings).unwrap_or_default();
    let mut ext = externals.clone();
    {
        // Names referenced by the version's JSON configuration files.
        let mut jf = Vec::new();
        walk_files(&vpath.join("shaders"), &mut jf).map_err(|e| e.to_string())?;
        for f in jf.iter().filter(|f| f.extension().is_some_and(|e| e == "json")) {
            if let Ok(v) = serde_json::from_str::<Value>(&std::fs::read_to_string(f).unwrap_or_default()) {
                obf::add_json_strings(&v, &mut ext.names);
            }
        }
    }

    // Obfuscation, per profile.
    let index_of: HashMap<String, usize> =
        file_reports.iter().enumerate().map(|(i, r)| (format!("minecraft:{}", r["path"].as_str().unwrap()), i)).collect();
    let make_group = |files: Vec<(String, Shader)>| {
        let mut g = obf::group(files, mc.clone());
        for (v, f) in &pairs {
            g.add_pairing(v, f);
        }
        g
    };
    let original_canon = canonical_units(&make_group(parsed_files.clone()));
    let mut obf_variants: Vec<(String, HashMap<String, String>)> = Vec::new();
    let mut profiles_report = serde_json::Map::new();
    for profile in Profile::ALL {
        let pname = profile.as_str();
        // (a) renaming only: structural equivalence modulo symbol identities.
        let mut ro_opts = ObfuscateOptions::for_profile(profile);
        ro_opts.transforms = mcglsl::transform::TransformOptions::NONE;
        ro_opts.cost = Some(cost.clone());
        let mut ro = make_group(parsed_files.clone());
        mcglsl::obfuscate_group(&mut ro, &ext, &ro_opts);
        let mut reparsed = Vec::new();
        let mut ro_reparse_fail = 0;
        for f in &ro.files {
            let text = guarded(&f.shader);
            let mut po = ParseOptions::for_path(f.id.split_once(':').map_or("", |x| x.1));
            po.minecraft = mc.clone();
            po.external_macros = Some(macro_names.clone());
            match parse(&text, &po) {
                Ok(sh) => reparsed.push((f.id.clone(), sh)),
                Err(_) => {
                    ro_reparse_fail += 1;
                    reparsed.push((f.id.clone(), f.shader.clone()));
                }
            }
        }
        let ro_canon = canonical_units(&make_group(reparsed));
        let ro_dir = out.join(format!("canonical-{pname}"));
        let mut canon_fail = Vec::new();
        for (u, (a, b)) in original_canon.iter().zip(&ro_canon).enumerate() {
            if a != b {
                let root = &ro.files[ro.units[u].root].id;
                canon_fail.push(json!(root));
                let safe = root.replace([':', '/'], "_");
                write_file(&ro_dir.join(format!("{safe}.original")), a);
                write_file(&ro_dir.join(format!("{safe}.renamed")), b);
                eprintln!("  {pname}: renaming changed symbol bindings in unit {root}");
            }
        }

        // (b) the full profile.
        let mut opts = ObfuscateOptions::for_profile(profile);
        opts.cost = Some(cost.clone());
        if let Some(t) = switches {
            crate::obf::apply_switches(&mut opts, t)?;
        }
        let mut g = make_group(parsed_files.clone());
        let t0 = Instant::now();
        let stats = mcglsl::obfuscate_group(&mut g, &ext, &opts);
        let obf_us = t0.elapsed().as_micros() as u64;
        let dir = out.join(format!("obfuscated-{pname}"));
        let mut sources = HashMap::new();
        let mut regress = Vec::new();
        for (fi, f) in g.files.iter().enumerate() {
            let rel = f.id.split_once(':').map_or("", |x| x.1).to_string();
            let (text, lit) = mcglsl::print_minified_with_cost(&f.shader, &*cost);
            write_file(&dir.join(&rel), &text);
            if profile == DEFAULT_PROFILE {
                write_file(&out.join("obfuscated").join(&rel), &text);
            }
            let mut po = ParseOptions::for_path(&rel);
            po.minecraft = mc.clone();
            po.external_macros = Some(macro_names.clone());
            let (reparse_ok, idempotent, errors) = match parse(&text, &po) {
                Ok(sh) => (true, guarded(&sh) == text, vec![]),
                Err(d) => (false, false, d.iter().map(diag_json).collect::<Vec<_>>()),
            };
            if !(reparse_ok && idempotent) {
                eprintln!("  {pname} FAIL {rel}: reparse={reparse_ok} idempotent={idempotent}");
            }
            let sz = sizes(&text);
            let ri = index_of[&f.id];
            let rep = &mut file_reports[ri];
            let (mr, md) = (rep["sizes"]["minified"]["raw"].as_u64().unwrap_or(0), rep["sizes"]["minified"]["deflate"].as_u64().unwrap_or(0));
            let (or, od) = (sz.raw, sz.deflate.unwrap_or(0));
            if or > mr || od > md {
                regress.push(json!(rel));
                eprintln!("  {pname} SIZE REGRESSION {rel}: raw {mr} -> {or}, deflate {md} -> {od}");
            }
            let fs = &stats.files[fi];
            rep["obfuscated"][pname] = json!({
                "sizes": sizes_json(&sz),
                "savings_vs_minified": {"raw": mr as i64 - or as i64, "deflate": md as i64 - od as i64},
                "renamed_identities": fs.renamed_identities,
                "renamed_occurrences": fs.renamed_occurrences,
                "transforms": fs.transforms.iter().map(|(n, c)| json!({"name": n, "count": c})).collect::<Vec<_>>(),
                "rejected_transforms": fs.rejected_transforms,
                "literals": format!("{lit:?}").to_lowercase(),
                "reparse_ok": reparse_ok,
                "reparse_errors": errors,
                "idempotent": idempotent,
            });
            if profile == DEFAULT_PROFILE {
                rep["sizes"]["obfuscated"] = sizes_json(&sz);
            }
            sources.insert(f.id.clone(), text);
        }
        let map = obf::map_json(&stats);
        write_file(&out.join(format!("obfuscated-{pname}.map.json")), &serde_json::to_string_pretty(&map).unwrap());
        profiles_report.insert(
            pname.to_string(),
            json!({
                "renamed_identifiers": stats.renamed_identifiers,
                "renamed_occurrences": stats.renamed_occurrences,
                "preserved": stats.preserved,
                "obfuscate_us": obf_us,
                "rename_only_units": original_canon.len(),
                "rename_only_units_equivalent": original_canon.len() - canon_fail.len(),
                "rename_only_reparse_failures": ro_reparse_fail,
                "rename_only_mismatched_units": canon_fail,
                "size_regressions_vs_minified": regress,
                "warnings": stats.warnings.iter().map(diag_json).collect::<Vec<_>>(),
            }),
        );
        obf_variants.push((format!("obfuscated-{pname}"), sources));
    }

    // Compilation contexts.
    let contexts_report;
    #[allow(unused_mut)]
    let mut validation_report = json!({"enabled": false});
    let mut n_contexts = Value::Null;
    if let Some(data) = &data {
        let ctxs = data["contexts"].as_array().cloned().unwrap_or_default();
        n_contexts = json!(ctxs.len());
        let mut variants = vec![("original".to_string(), orig_sources), ("minified".to_string(), min_sources)];
        variants.extend(obf_variants);
        #[cfg(feature = "validation")]
        {
            validation_report = if let Some(mc) = mc.as_ref() {
                variants.push(("pretty".into(), pretty_sources));
                let report = crate::validation::run_corpus(&ctxs, data, mc, &variants, jobs);
                variants.pop();
                report
            } else {
                json!({"enabled": true, "skipped": "unknown Minecraft version"})
            };
        }
        contexts_report = match glslang {
            Some(g) => run_contexts(&ctxs, data, mc.as_ref(), &variants, out, g, jobs),
            None => json!({"skipped": "glslangValidator not available or --no-compiler"}),
        };
        #[cfg(feature = "validation")]
        if let Some(mc) = mc.as_ref() {
            validation_report["glslang_agreement"] = crate::validation::compiler_agreement(&validation_report, &contexts_report, mc);
        }
    } else {
        contexts_report = json!({"skipped": format!("no context metadata at {}", data_path.display())});
        #[cfg(feature = "validation")]
        {
            validation_report = json!({"enabled": true, "skipped": "no Minecraft context metadata"});
        }
    }

    Ok(json!({
        "version": vdir,
        "minecraft": mc_id(vdir),
        "metadata_files": metadata_files,
        "contexts": n_contexts,
        "obfuscation": profiles_report,
        "summary": summarize(&file_reports),
        "files": file_reports,
        "compile": contexts_report,
        "validation": validation_report,
    }))
}

fn stage_source(
    path: &str,
    sources: &HashMap<String, String>,
    resolver: &MemoryResolver,
    mc: Option<&McVersion>,
    defines: &[(String, Option<String>)],
) -> Result<String, String> {
    let rel = path.strip_prefix("assets/minecraft/").unwrap_or(path);
    let id = format!("minecraft:{rel}");
    let src = sources.get(&id).ok_or_else(|| format!("stage `{id}` not available (missing or failed to parse)"))?;
    let style = ImportStyle::for_version(mc);
    let e = expand_imports(&id, src, resolver, &ExpandOptions::for_style(style)).map_err(|d| d.to_string())?;
    Ok(inject_defines_after_first_lf(&e.source, defines))
}

fn strip_ir(s: &str) -> String {
    s.lines()
        .map(|l| {
            // strip "0:12 " / "0:? " source-location prefixes
            let t = l.trim_start();
            if let Some((loc, rest)) = t.split_once(' ') {
                if loc.contains(':') && loc.chars().all(|c| c.is_ascii_digit() || c == ':' || c == '?') {
                    return rest.trim_start().to_string();
                }
            }
            t.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

struct CompileOutcome {
    ok: bool,
    log: String,
    ir: String,
    full: String,
    dir: PathBuf,
    /// glslang SPIR-V with debug information stripped (`-g0`): no names at
    /// all, so identical binaries mean identical programs modulo identifiers.
    spirv: Result<Vec<u8>, String>,
}

fn run_glslang(glslang: &str, dir: &Path, vert: &str, frag: &str, args: &[&str]) -> std::io::Result<std::process::Output> {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join("stage.vert"), vert);
    let _ = std::fs::write(dir.join("stage.frag"), frag);
    let mut cmd = Command::new(glslang);
    cmd.current_dir(dir).args(args).args(["stage.vert", "stage.frag"]);
    cmd.output()
}

/// `#version 150` → `#version 330` for the OpenGL SPIR-V check only (glslang
/// requires 330 for `-G`); applied identically to every compared variant.
fn bump_version(src: &str) -> String {
    match src.strip_prefix("#version 150") {
        Some(rest) => format!("#version 330{rest}"),
        None => src.to_string(),
    }
}

fn spirv(glslang: &str, dir: &Path, vert: &str, frag: &str, vulkan: bool) -> Result<Vec<u8>, String> {
    let (v, f, args): (String, String, &[&str]) = if vulkan {
        (vert.to_string(), frag.to_string(), &["-V", "--target-env", "vulkan1.2", "--amb", "--aml", "-g0"])
    } else {
        (bump_version(vert), bump_version(frag), &["-G", "--amb", "--aml", "-g0"])
    };
    let _ = std::fs::remove_file(dir.join("vert.spv"));
    let _ = std::fs::remove_file(dir.join("frag.spv"));
    let o = run_glslang(glslang, dir, &v, &f, args).map_err(|e| e.to_string())?;
    if !o.status.success() {
        let text = String::from_utf8_lossy(&o.stdout).into_owned();
        let _ = std::fs::write(dir.join("glslang.log"), &text);
        return Err(text.lines().find(|l| l.contains("ERROR")).unwrap_or("SPIR-V generation failed").to_string());
    }
    let mut b = std::fs::read(dir.join("vert.spv")).map_err(|e| e.to_string())?;
    b.extend(std::fs::read(dir.join("frag.spv")).map_err(|e| e.to_string())?);
    Ok(b)
}

/// `spirv-opt -O --compact-ids` (IDs renumbered in order of appearance) of the stage modules written by [`spirv`] in `dir`.
/// spirv-opt's passes preserve semantics (no fast-math reassociation), so
/// equal optimized modules prove equal programs.
fn spirv_optimized(dir: &Path) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for st in ["vert", "frag"] {
        let o = Command::new("spirv-opt")
            .current_dir(dir)
            .args(["-O", "--compact-ids", &format!("{st}.spv"), "-o", &format!("{st}.opt.spv")])
            .output()
            .map_err(|e| format!("spirv-opt: {e}"))?;
        if !o.status.success() {
            return Err(String::from_utf8_lossy(&o.stderr).into_owned());
        }
        out.extend(std::fs::read(dir.join(format!("{st}.opt.spv"))).map_err(|e| e.to_string())?);
    }
    Ok(out)
}

/// Canonical text of the optimized modules (after [`spirv_optimized`]):
/// `spirv-opt --canonicalize-ids` assigns every id from the content that
/// defines it, and the module-level declarations (types, constants,
/// variables: everything before the first `OpFunction`) are compared as a
/// sorted list, because their order in the binary carries no meaning (a
/// definition may only refer to earlier ones, and canonical ids already
/// encode what each refers to). Function bodies are compared in order.
fn spirv_canonical(dir: &Path) -> Result<String, String> {
    let mut out = String::new();
    for st in ["vert", "frag"] {
        let c = Command::new("spirv-opt")
            .current_dir(dir)
            .args(["--canonicalize-ids", &format!("{st}.opt.spv"), "-o", &format!("{st}.canon.spv")])
            .output()
            .map_err(|e| format!("spirv-opt: {e}"))?;
        if !c.status.success() {
            return Err(String::from_utf8_lossy(&c.stderr).into_owned());
        }
        let d = Command::new("spirv-dis")
            .current_dir(dir)
            .args(["--raw-id", "--no-header", &format!("{st}.canon.spv")])
            .output()
            .map_err(|e| format!("spirv-dis: {e}"))?;
        if !d.status.success() {
            return Err(String::from_utf8_lossy(&d.stderr).into_owned());
        }
        let text = String::from_utf8_lossy(&d.stdout).into_owned();
        let split = text.find(" OpFunction ").map_or(text.len(), |i| text[..i].rfind('\n').map_or(0, |j| j + 1));
        let mut globals: Vec<&str> = text[..split].lines().collect();
        globals.sort_unstable();
        out.push_str(&globals.join("\n"));
        out.push_str("\n--\n");
        out.push_str(&text[split..]);
    }
    Ok(out)
}

/// Semantic rendering of the optimized modules ([`crate::spirv_sem`]):
/// insensitive to where pure instructions are placed.
fn spirv_semantic(dir: &Path) -> Result<String, String> {
    let mut out = String::new();
    for st in ["vert", "frag"] {
        let d = Command::new("spirv-dis")
            .current_dir(dir)
            .args(["--raw-id", "--no-header", &format!("{st}.opt.spv")])
            .output()
            .map_err(|e| format!("spirv-dis: {e}"))?;
        if !d.status.success() {
            return Err(String::from_utf8_lossy(&d.stderr).into_owned());
        }
        out.push_str(&crate::spirv_sem::render(&String::from_utf8_lossy(&d.stdout)).map_err(|e| format!("{st}: {e}"))?);
        out.push_str("\n--\n");
    }
    Ok(out)
}

fn compile(glslang: &str, dir: &Path, vert: &str, frag: &str, vulkan: bool) -> CompileOutcome {
    let mut args: Vec<&str> = Vec::new();
    if vulkan {
        args.extend(["-V", "--target-env", "vulkan1.2", "--amb", "--aml"]);
    }
    args.extend(["-i", "-l"]);
    let spv = spirv(glslang, &dir.join("spirv"), vert, frag, vulkan);
    match run_glslang(glslang, dir, vert, frag, &args) {
        Ok(o) => {
            let stdout = String::from_utf8_lossy(&o.stdout).into_owned();
            let stderr = String::from_utf8_lossy(&o.stderr).into_owned();
            let ok = o.status.success();
            let log: String = stdout
                .lines()
                .chain(stderr.lines())
                .filter(|l| l.contains("ERROR") || l.contains("WARNING") || l.contains("error"))
                .take(40)
                .collect::<Vec<_>>()
                .join("\n");
            CompileOutcome {
                ok,
                log,
                ir: strip_ir(&stdout),
                full: format!("{stdout}\n{stderr}"),
                dir: dir.to_path_buf(),
                spirv: spv,
            }
        }
        Err(e) => CompileOutcome {
            ok: false,
            log: format!("failed to run {glslang}: {e}"),
            ir: String::new(),
            full: String::new(),
            dir: dir.to_path_buf(),
            spirv: spv,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn run_contexts(
    ctxs: &[Value],
    data: &Value,
    mc: Option<&McVersion>,
    variants: &[(String, HashMap<String, String>)],
    out: &Path,
    glslang: &str,
    jobs: usize,
) -> Value {
    let style = ImportStyle::for_version(mc);
    let vulkan = style == ImportStyle::Shaderc;
    // Backend-wide defines that are always present for the checked backend.
    let mut global: Vec<(String, Option<String>)> = Vec::new();
    if vulkan {
        if let Some(b) = data["backends"].as_array().and_then(|b| b.iter().find(|b| b["id"] == "vulkan")) {
            if let Some(g) = b["global_defines"].as_object() {
                for (k, v) in g {
                    global.push((k.clone(), v.as_str().map(str::to_owned)));
                }
            }
        }
    }
    let resolvers: Vec<MemoryResolver> = variants.iter().map(|(_, m)| MemoryResolver { files: m.clone() }).collect();
    let next = AtomicUsize::new(0);
    let results: Mutex<BTreeMap<usize, Value>> = Mutex::new(BTreeMap::new());
    std::thread::scope(|s| {
        for _ in 0..jobs.max(1) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::SeqCst);
                if i >= ctxs.len() {
                    break;
                }
                let c = &ctxs[i];
                let id = c["id"].as_str().unwrap_or("?").to_string();
                let mut defines = global.clone();
                if let Some(d) = c["defines"].as_object() {
                    for (k, v) in d {
                        defines.push((k.clone(), v.as_str().map(str::to_owned)));
                    }
                }
                let (Some(vs), Some(fs)) = (c["vertex"].as_str(), c["fragment"].as_str()) else {
                    results.lock().unwrap().insert(i, json!({"id": id, "status": "skipped", "reason": "missing stage path"}));
                    continue;
                };
                let safe: String = id.chars().map(|ch| if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' { ch } else { '_' }).collect();
                let cdir = out.join("compile").join(format!("{i:04}_{safe}"));
                let outcomes: Vec<Result<CompileOutcome, String>> = variants
                    .iter()
                    .zip(&resolvers)
                    .map(|((tag, sources), r)| {
                        let v = stage_source(vs, sources, r, mc, &defines)?;
                        let f = stage_source(fs, sources, r, mc, &defines)?;
                        Ok(compile(glslang, &cdir.join(tag), &v, &f, vulkan))
                    })
                    .collect();
                let rep = match &outcomes[0] {
                    Err(e) => json!({"id": id, "status": "skipped", "reason": format!("original context could not be built: {e}")}),
                    Ok(o) => {
                        let mut rep = json!({"id": id, "vertex": vs, "fragment": fs, "defines": defines.len(),
                            "original_ok": o.ok, "dir": cdir.to_string_lossy(),
                            "original_log": if o.ok { Value::Null } else { json!(o.log) },
                            "spirv": match &o.spirv { Ok(_) => json!("ok"), Err(e) => json!(e) }});
                        let mut any_bad = !o.ok;
                        for (k, ((tag, _), m)) in variants.iter().zip(&outcomes).enumerate().skip(1) {
                            let st = match m {
                                Err(e) => json!({"status": "regression", "reason": format!("context could not be built: {e}")}),
                                Ok(m) => {
                                    let spirv_eq = match (&o.spirv, &m.spirv) {
                                        (Ok(a), Ok(b)) => Some(a == b),
                                        _ => None,
                                    };
                                    // Not identical: equal after optimization?
                                    let opt_eq = if spirv_eq == Some(false) {
                                        match (spirv_optimized(&o.dir.join("spirv")), spirv_optimized(&m.dir.join("spirv"))) {
                                            (Ok(a), Ok(b)) => Some(a == b),
                                            _ => None,
                                        }
                                    } else {
                                        None
                                    };
                                    let canon_eq = if opt_eq == Some(false) {
                                        match (spirv_canonical(&o.dir.join("spirv")), spirv_canonical(&m.dir.join("spirv"))) {
                                            (Ok(a), Ok(b)) => Some(a == b),
                                            _ => None,
                                        }
                                    } else {
                                        None
                                    };
                                    let sem_eq = if canon_eq == Some(false) {
                                        match (spirv_semantic(&o.dir.join("spirv")), spirv_semantic(&m.dir.join("spirv"))) {
                                            (Ok(a), Ok(b)) => {
                                                if a != b {
                                                    let _ = std::fs::write(o.dir.join("spirv/semantic.txt"), &a);
                                                    let _ = std::fs::write(m.dir.join("spirv/semantic.txt"), &b);
                                                }
                                                Some(a == b)
                                            }
                                            _ => None,
                                        }
                                    } else {
                                        None
                                    };
                                    let status = match (o.ok, m.ok) {
                                        // Minified output must even keep glslang's intermediate tree.
                                        (true, true) if k == 1 && o.ir != m.ir => "ir_differs",
                                        (true, true) if spirv_eq == Some(false) && opt_eq == Some(true) => "pass_optimized",
                                        (true, true) if spirv_eq == Some(false) && canon_eq == Some(true) => "pass_canonical",
                                        (true, true) if spirv_eq == Some(false) && sem_eq == Some(true) => "pass_semantic",
                                        (true, true) if spirv_eq == Some(false) => "spirv_differs",
                                        (true, true) if spirv_eq.is_none() => "pass_compile_only",
                                        (true, true) => "pass",
                                        (true, false) => "regression",
                                        (false, false) => "original_fails",
                                        (false, true) => "original_fails_variant_ok",
                                    };
                                    if !matches!(status, "pass" | "pass_optimized" | "pass_canonical" | "pass_semantic") {
                                        any_bad = true;
                                        let _ = std::fs::write(m.dir.join("glslang.log"), &m.full);
                                    }
                                    json!({
                                        "status": status,
                                        "ok": m.ok,
                                        "ir_equal": o.ir == m.ir,
                                        "spirv_equal": spirv_eq,
                                        "spirv_optimized_equal": opt_eq,
                                        "spirv_canonical_equal": canon_eq,
                                        "spirv_semantic_equal": sem_eq,
                                        "log": if m.ok { Value::Null } else { json!(m.log) },
                                    })
                                }
                            };
                            rep[tag.as_str()] = st;
                        }
                        // Backwards-compatible minified fields.
                        rep["status"] = rep["minified"]["status"].clone();
                        rep["minified_ok"] = rep["minified"]["ok"].clone();
                        rep["ir_equal"] = rep["minified"]["ir_equal"].clone();
                        if any_bad {
                            let _ = std::fs::write(o.dir.join("glslang.log"), &o.full);
                        }
                        rep
                    }
                };
                results.lock().unwrap().insert(i, rep);
            });
        }
    });
    let list: Vec<Value> = results.into_inner().unwrap().into_values().collect();
    let mut counts: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    for r in &list {
        for (tag, _) in variants.iter().skip(1) {
            let st = r[tag.as_str()]["status"].as_str().or(r["status"].as_str()).unwrap_or("?");
            *counts.entry(tag.clone()).or_default().entry(st.to_string()).or_default() += 1;
        }
    }
    json!({
        "backend": if vulkan { "glslang vulkan1.2 (Shaderc-like, auto-mapped bindings/locations)" } else { "glslang desktop GLSL (OpenGL driver path)" },
        "spirv_check": if vulkan { "glslang -V vulkan1.2 --amb --aml -g0" } else { "glslang -G --amb --aml -g0 (#version 150 raised to 330 for this check only)" },
        "spirv_optimized_check": "spirv-opt -O --compact-ids on both sides when the unoptimized modules differ",
        "counts": counts["minified"].clone(),
        "variant_counts": counts,
        "contexts": list,
    })
}

fn summarize(files: &[Value]) -> Value {
    let n = files.len() as u64;
    let count = |f: &dyn Fn(&Value) -> bool| files.iter().filter(|x| f(x)).count() as u64;
    let parsed = count(&|x| x["parse_ok"] == true);
    let sum = |key: &str, field: &str| -> u64 {
        files.iter().filter(|x| x["parse_ok"] == true).map(|x| x["sizes"][key][field].as_u64().unwrap_or(0)).sum()
    };
    let ok = |style: &str, field: &str| count(&|x: &Value| x[style][field] == true);
    json!({
        "files": n,
        "stages": count(&|x| x["kind"] != "include"),
        "includes": count(&|x| x["kind"] == "include"),
        "parsed": parsed,
        "parse_failed": n - parsed,
        "pretty_equivalent": ok("pretty", "equivalent"),
        "pretty_idempotent": ok("pretty", "idempotent"),
        "minified_equivalent": ok("minified", "equivalent"),
        "minified_idempotent": ok("minified", "idempotent"),
        "validation_enabled": cfg!(feature = "validation"),
        "raw_branch_warnings": files.iter().map(|x| x["warnings"].as_array().map_or(0, |w| w.len())).sum::<usize>(),
        "sizes_of_parsed_files": {
            "original": {"raw": sum("original", "raw"), "deflate": sum("original", "deflate")},
            "pretty": {"raw": sum("pretty", "raw"), "deflate": sum("pretty", "deflate")},
            "minified": {"raw": sum("minified", "raw"), "deflate": sum("minified", "deflate")},
        },
        "parse_us": files.iter().map(|x| x["parse_us"].as_u64().unwrap_or(0)).sum::<u64>(),
        "print_us": files.iter().map(|x| x["print_us"].as_u64().unwrap_or(0)).sum::<u64>(),
        "obfuscated": obf_summary(files),
    })
}

fn obf_summary(files: &[Value]) -> Value {
    let mut m = serde_json::Map::new();
    for p in Profile::ALL {
        let p = p.as_str();
        let xs: Vec<&Value> = files.iter().map(|x| &x["obfuscated"][p]).filter(|x| !x.is_null()).collect();
        let sum = |k: &str| xs.iter().map(|x| x["sizes"][k].as_u64().unwrap_or(0)).sum::<u64>();
        let cnt = |f: &dyn Fn(&Value) -> bool| xs.iter().filter(|x| f(x)).count() as u64;
        let sav = |k: &str| xs.iter().map(|x| x["savings_vs_minified"][k].as_i64().unwrap_or(0)).sum::<i64>();
        m.insert(
            p.to_string(),
            json!({
                "files": xs.len(),
                "raw": sum("raw"),
                "deflate": sum("deflate"),
                "savings_vs_minified": {"raw": sav("raw"), "deflate": sav("deflate")},
                "reparse_ok": cnt(&|x| x["reparse_ok"] == true),
                "idempotent": cnt(&|x| x["idempotent"] == true),
                "size_regressions": cnt(&|x| x["savings_vs_minified"]["raw"].as_i64().unwrap_or(0) < 0
                    || x["savings_vs_minified"]["deflate"].as_i64().unwrap_or(0) < 0),
                "renamed_occurrences": xs.iter().map(|x| x["renamed_occurrences"].as_u64().unwrap_or(0)).sum::<u64>(),
            }),
        );
    }
    Value::Object(m)
}

fn aggregate(versions: &[Value]) -> Value {
    let mut a: BTreeMap<String, u64> = BTreeMap::new();
    let mut sizes: BTreeMap<(String, String), u64> = BTreeMap::new();
    let mut compile: BTreeMap<String, u64> = BTreeMap::new();
    let mut variant_compile: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    let mut obf: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    let mut contexts = 0u64;
    for v in versions {
        let s = &v["summary"];
        for k in [
            "files", "stages", "includes", "parsed", "parse_failed", "pretty_equivalent", "pretty_idempotent",
            "minified_equivalent", "minified_idempotent", "raw_branch_warnings", "parse_us", "print_us",
        ] {
            *a.entry(k.to_string()).or_default() += s[k].as_u64().unwrap_or(0);
        }
        for st in ["original", "pretty", "minified"] {
            for f in ["raw", "deflate"] {
                *sizes.entry((st.to_string(), f.to_string())).or_default() +=
                    s["sizes_of_parsed_files"][st][f].as_u64().unwrap_or(0);
            }
        }
        contexts += v["contexts"].as_u64().unwrap_or(0);
        for p in Profile::ALL {
            let p = p.as_str();
            let e = obf.entry(p.to_string()).or_default();
            let so = &s["obfuscated"][p];
            for k in ["files", "raw", "deflate", "reparse_ok", "idempotent", "size_regressions", "renamed_occurrences"] {
                *e.entry(k.to_string()).or_default() += so[k].as_i64().unwrap_or(0);
            }
            *e.entry("savings_raw".to_string()).or_default() += so["savings_vs_minified"]["raw"].as_i64().unwrap_or(0);
            *e.entry("savings_deflate".to_string()).or_default() += so["savings_vs_minified"]["deflate"].as_i64().unwrap_or(0);
            let vo = &v["obfuscation"][p];
            for k in ["renamed_identifiers", "rename_only_units", "rename_only_units_equivalent", "rename_only_reparse_failures"] {
                *e.entry(k.to_string()).or_default() += vo[k].as_i64().unwrap_or(0);
            }
        }
        if let Some(vc) = v["compile"]["variant_counts"].as_object() {
            for (tag, c) in vc {
                for (k, n) in c.as_object().into_iter().flatten() {
                    *variant_compile.entry(tag.clone()).or_default().entry(k.clone()).or_default() += n.as_u64().unwrap_or(0);
                }
            }
        }
        if let Some(c) = v["compile"]["counts"].as_object() {
            for (k, n) in c {
                *compile.entry(k.clone()).or_default() += n.as_u64().unwrap_or(0);
            }
        }
    }
    let files = a["files"];
    let parsed = a["parsed"];
    let failures = (files - parsed)
        + (parsed - a["pretty_equivalent"])
        + (parsed - a["pretty_idempotent"])
        + (parsed - a["minified_equivalent"])
        + (parsed - a["minified_idempotent"])
        + compile.get("regression").copied().unwrap_or(0)
        + compile.get("ir_differs").copied().unwrap_or(0)
        + compile.get("spirv_differs").copied().unwrap_or(0);
    // Obfuscation failures: reparse, idempotence, per-file size regressions,
    // changed symbol bindings (renaming only), compile regressions, SPIR-V
    // differences.
    let mut obf_failures = 0u64;
    for (p, e) in &obf {
        let g = |k: &str| e.get(k).copied().unwrap_or(0).max(0) as u64;
        obf_failures += (g("files") - g("reparse_ok")) + (g("files") - g("idempotent")) + g("size_regressions");
        obf_failures += (g("rename_only_units") - g("rename_only_units_equivalent")) + g("rename_only_reparse_failures");
        if let Some(c) = variant_compile.get(&format!("obfuscated-{p}")) {
            for k in ["regression", "spirv_differs"] {
                obf_failures += c.get(k).copied().unwrap_or(0);
            }
        }
    }
    let mut validation: BTreeMap<String, BTreeMap<String, u64>> = BTreeMap::new();
    for version in versions {
        for (artifact, counts) in version["validation"]["counts"].as_object().into_iter().flatten() {
            for (status, count) in counts.as_object().into_iter().flatten() {
                *validation.entry(artifact.clone()).or_default().entry(status.clone()).or_default() += count.as_u64().unwrap_or(0);
            }
        }
    }
    let validation_failures: u64 = validation.values().filter_map(|counts| counts.get("errors")).sum();
    let failures = failures + obf_failures + validation_failures;
    let mut sz = serde_json::Map::new();
    for ((st, f), n) in sizes {
        sz.entry(st).or_insert_with(|| json!({}))[f] = json!(n);
    }
    let mut out = serde_json::Map::new();
    for (k, v) in a {
        out.insert(k, json!(v));
    }
    out.insert("versions".into(), json!(versions.len()));
    out.insert("validation_enabled".into(), json!(cfg!(feature = "validation")));
    out.insert("validation".into(), json!(validation));
    out.insert("validation_failures".into(), json!(validation_failures));
    out.insert("contexts".into(), json!(contexts));
    out.insert("sizes_of_parsed_files".into(), Value::Object(sz));
    out.insert("compile".into(), json!(compile));
    out.insert("compile_variants".into(), json!(variant_compile));
    out.insert("obfuscated".into(), json!(obf));
    out.insert("obfuscation_failures".into(), json!(obf_failures));
    out.insert("failures".into(), json!(failures));
    Value::Object(out)
}
