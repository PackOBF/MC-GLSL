//! `process-pack` with embedded metadata must make the same decisions, and
//! emit the same bytes, as with the vanilla sources (`--vanilla-dir`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

const MODES: &[&[&str]] = &[
    &[],
    &["--style", "pretty"],
    &["--obfuscate", "--profile", "balanced"],
    &["--obfuscate", "--profile", "aggressive"],
];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn scratch(name: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "mcglsl-meta-{}-{}-{name}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn put(path: impl AsRef<Path>, text: &str) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

struct Run {
    ok: bool,
    stderr: String,
    files: BTreeMap<String, Vec<u8>>,
}

impl Run {
    fn kept(&self) -> Vec<&str> {
        self.stderr.lines().filter(|l| l.starts_with("kept unchanged: ")).collect()
    }
    fn text(&self, rel: &str) -> String {
        String::from_utf8(self.files[rel].clone()).unwrap()
    }
}

fn read_tree(dir: &Path, base: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            read_tree(&p, base, out);
        } else {
            out.insert(p.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/"), fs::read(&p).unwrap());
        }
    }
}

fn process(cwd: &Path, input: &Path, output: &Path, flags: &[&str]) -> Run {
    let run = Command::new(env!("CARGO_BIN_EXE_mcglsl"))
        .current_dir(cwd)
        .arg("process-pack")
        .arg(input)
        .arg(output)
        .args(flags)
        .output()
        .unwrap();
    let mut files = BTreeMap::new();
    if output.is_dir() {
        read_tree(output, output, &mut files);
    }
    Run { ok: run.status.success(), stderr: String::from_utf8_lossy(&run.stderr).into_owned(), files }
}

fn mcmeta(major: u64, minor: u64) -> String {
    if minor == 0 {
        format!(r#"{{"pack":{{"pack_format":{major},"description":"metadata test"}}}}"#)
    } else {
        format!(r#"{{"pack":{{"min_format":[{major},{minor}],"max_format":[{major},{minor}],"description":"metadata test"}}}}"#)
    }
}

struct Version {
    name: String,
    dir: PathBuf,
    meta: String,
    /// Pack-relative shader paths (`shaders/...`).
    shaders: Vec<String>,
}

fn versions() -> Vec<Version> {
    let repo = repo();
    let corpus = repo.join("shaders/vanilla");
    let mut out = Vec::new();
    let Ok(rd) = fs::read_dir(&corpus) else { return out };
    for e in rd {
        let dir = e.unwrap().path();
        if !dir.join("shaders").is_dir() {
            continue;
        }
        let name = dir.file_name().unwrap().to_str().unwrap().trim_start_matches('v').replace('-', ".");
        let inv: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(repo.join(format!("data/minecraft/{name}.json"))).unwrap()).unwrap();
        let pv = &inv["pack_version"];
        let mut all = BTreeMap::new();
        read_tree(&dir.join("shaders"), &dir, &mut all);
        let shaders = all
            .keys()
            .filter(|p| p.ends_with(".vsh") || p.ends_with(".fsh") || p.ends_with(".glsl"))
            .cloned()
            .collect();
        out.push(Version { meta: mcmeta(pv["major"].as_u64().unwrap(), pv["minor"].as_u64().unwrap()), name, dir, shaders });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn make_pack(dir: &Path, meta: &str, files: &[(String, String)]) {
    put(dir.join("pack.mcmeta"), meta);
    for (rel, text) in files {
        put(dir.join("assets/minecraft").join(rel), text);
    }
}

#[derive(Default)]
struct Tally {
    runs: usize,
    transformed: usize,
    kept: usize,
    mismatches: Vec<String>,
}

/// Run one pack through both paths in every mode and compare.
fn compare(v: &Version, case: &str, files: &[(String, String)], tally: &mut Tally, infer: bool) {
    let work = scratch(case);
    let input = work.join("in");
    make_pack(&input, &v.meta, files);
    for (m, mode) in MODES.iter().enumerate() {
        let mut flags: Vec<&str> = mode.to_vec();
        if !infer {
            flags.extend(["--mc-version", &v.name]);
        }
        let meta = process(&work, &input, &work.join(format!("meta{m}")), &flags);
        let dir = v.dir.to_str().unwrap();
        let mut src_flags = flags.clone();
        src_flags.extend(["--vanilla-dir", dir]);
        let src = process(&work, &input, &work.join(format!("src{m}")), &src_flags);
        tally.runs += 1;
        if meta.ok != src.ok || meta.files != src.files || meta.kept() != src.kept() {
            let diff: Vec<_> = src
                .files
                .keys()
                .chain(meta.files.keys())
                .filter(|k| src.files.get(*k) != meta.files.get(*k))
                .collect();
            tally.mismatches.push(format!(
                "{} {case} {mode:?}: files {diff:?}\n  src kept {:?}\n  meta kept {:?}\n  meta stderr {}",
                v.name,
                src.kept(),
                meta.kept(),
                meta.stderr
            ));
            continue;
        }
        for (rel, text) in files {
            let out = &meta.files[&format!("assets/minecraft/{rel}")];
            if out == text.as_bytes() {
                tally.kept += 1;
            } else {
                tally.transformed += 1;
            }
        }
    }
    fs::remove_dir_all(work).unwrap();
}

/// Every vanilla shader file alone, each include together with one stage
/// that uses it, and the whole version as one pack.
#[test]
fn metadata_matches_sources_across_versions() {
    let versions = versions();
    if versions.is_empty() {
        eprintln!("SKIPPED: vanilla corpus not present");
        return;
    }
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let results: Vec<(String, Tally)> = std::thread::scope(|s| {
        let chunks: Vec<_> = versions.chunks(versions.len().div_ceil(threads)).collect();
        let handles: Vec<_> = chunks
            .into_iter()
            .map(|chunk| {
                s.spawn(move || {
                    chunk
                        .iter()
                        .map(|v| {
                            let mut t = Tally::default();
                            let src = |rel: &str| fs::read_to_string(v.dir.join(rel)).unwrap();
                            for rel in &v.shaders {
                                compare(v, "single", &[(rel.clone(), src(rel))], &mut t, false);
                            }
                            // Include plus one importer (first in path order).
                            let export: serde_json::Value = serde_json::from_str(
                                &fs::read_to_string(repo().join(format!("crates/mcglsl/metadata/{}.json", v.name)))
                                    .unwrap(),
                            )
                            .unwrap();
                            for (rel, f) in export["files"].as_object().unwrap() {
                                if let Some(user) = f["used_by"].as_array().and_then(|u| u.first()).and_then(|u| u.as_str()) {
                                    compare(v, "pair", &[(rel.clone(), src(rel)), (user.to_owned(), src(user))], &mut t, false);
                                }
                            }
                            let all: Vec<_> = v.shaders.iter().map(|r| (r.clone(), src(r))).collect();
                            compare(v, "whole", &all, &mut t, true);
                            (v.name.clone(), t)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    let mut failures = Vec::new();
    for (name, t) in &results {
        eprintln!(
            "{name}: {} runs identical, {} file outputs transformed, {} kept unchanged, {} mismatches",
            t.runs - t.mismatches.len(),
            t.transformed,
            t.kept,
            t.mismatches.len()
        );
        assert!(t.transformed > 0, "{name}: nothing was transformed");
        failures.extend(t.mismatches.iter().cloned());
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// A synthetic version directory, its inventory, and an export generated from them.
fn synthetic_export(work: &Path, version: &str, files: &[(&str, &str)]) -> (PathBuf, PathBuf) {
    let corpus = work.join("corpus");
    let dir = corpus.join(format!("v{}", version.replace('.', "-")));
    for (rel, text) in files {
        put(dir.join(rel), text);
    }
    let data = work.join("data");
    put(data.join(format!("{version}.json")), r#"{"pack_version":{"major":46,"minor":0},"contexts":[]}"#);
    let out = work.join("metadata");
    let run = Command::new(env!("CARGO_BIN_EXE_mcglsl"))
        .current_dir(work)
        .args(["export-metadata", "--corpus"])
        .arg(&corpus)
        .arg("--data")
        .arg(&data)
        .arg("--out")
        .arg(&out)
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    (dir, out.join(format!("{version}.json")))
}

#[test]
fn overlay_imports_follow_the_minor_pack_format() {
    let work = scratch("overlay-minor");
    let input = work.join("in");
    let data = work.join("data");
    // Keep both fixtures on the same import dialect so only the pack format
    // determines which include the importer sees.
    for (version, minor) in [("26.3.0", 0), ("26.3", 1)] {
        put(data.join(format!("{version}.json")), &serde_json::json!({
            "pack_version": {"major": 97, "minor": minor},
            "contexts": []
        }).to_string());
    }
    put(input.join("pack.mcmeta"), r#"{
        "pack": {"min_format": [97, 0], "max_format": [97, 1], "description": "overlay test"},
        "overlays": {"entries": [
            {"directory": "first", "min_format": [97, 1], "max_format": [97, 1]},
            {"directory": "last", "min_format": [97, 1], "max_format": [97, 1]}
        ]}
    }"#);
    let importer = "assets/minecraft/shaders/core/importer.fsh";
    let include = "assets/minecraft/shaders/include/value.glsl";
    let stage = "assets/minecraft/shaders/core/shadowed.fsh";
    let common = "assets/other/shaders/core/common.fsh";
    let source = "#version 450\n#include <value.glsl>\n\nout float result;\n\nvoid main() {\n    result = VALUE;\n}\n";
    let base_include = "#define VALUE 1.0\n";
    let first_include = "#include <missing.glsl>\n";
    let last_include = "#define VALUE float(__LINE__)\n";
    let standalone = |value| format!("#version 450\n\nout float result;\n\nvoid main() {{\n    result = {value}.0;\n}}\n");
    put(input.join(importer), source);
    put(input.join(include), base_include);
    put(input.join("first").join(include), first_include);
    put(input.join("last").join(include), last_include);
    put(input.join(stage), &standalone(1));
    put(input.join("first").join(stage), &standalone(2));
    put(input.join("last").join(stage), &standalone(3));
    put(input.join(common), &standalone(4));

    let run = |name, extra: &[&str]| {
        let mut flags = vec!["--data", data.to_str().unwrap(), "--no-metadata", "--obfuscate"];
        flags.extend_from_slice(extra);
        let run = process(&work, &input, &work.join(name), &flags);
        assert!(run.ok, "{}", run.stderr);
        assert_eq!(run.text(include), base_include);
        assert_eq!(run.text(&format!("first/{include}")), first_include);
        assert_eq!(run.text(&format!("last/{include}")), last_include);
        assert_eq!(run.text(&format!("first/{stage}")), standalone(2));
        run
    };
    let below = run("below", &["--mc-version", "26.3.0"]);
    assert!(below.text(importer).lines().count() < source.lines().count());
    assert_ne!(below.text(stage), standalone(1));
    assert_eq!(below.text(&format!("last/{stage}")), standalone(3));

    let at = run("at", &["--mc-version", "26.3"]);
    assert_ne!(at.text(importer), source);
    let value_line = |text: &str| text.lines().position(|line| line.contains("VALUE")).unwrap();
    assert!(value_line(&below.text(importer)) < value_line(source));
    assert_eq!(value_line(&at.text(importer)), value_line(source));
    assert_eq!(at.text(stage), standalone(1));
    assert_ne!(at.text(&format!("last/{stage}")), standalone(3));

    let both = run("both", &[]);
    assert_eq!(both.text(importer), source);
    assert!(both.stderr.contains("checked Minecraft versions produced different output"));
    assert_eq!(both.text(stage), below.text(stage));
    assert_eq!(both.text(&format!("last/{stage}")), at.text(&format!("last/{stage}")));
    assert_ne!(both.text(common), standalone(4));
    assert_eq!(both.text(common), below.text(common));
    assert_eq!(both.text(common), at.text(common));

    let unknown = run("unknown", &["--mc-version", "26.4"]);
    assert_eq!(unknown.text(importer), source);
    assert!(unknown.stderr.contains("could not determine the active pack overlays"));
    fs::remove_dir_all(work).unwrap();
}

/// Imported macros that observe `__LINE__` or stringify their argument, via
/// `#moj_import` (1.21.4) and `#include` (26.3).
#[test]
fn imported_source_location_and_stringify_macros() {
    for (version, directive) in [("1.21.4", "moj_import"), ("26.3", "include")] {
        let work = scratch("macros");
        let (dir, export) = synthetic_export(
            &work,
            version,
            &[
                ("shaders/include/line.glsl", "#define AT_LINE(x) ((x) + float(__LINE__))\n"),
                ("shaders/include/spell.glsl", "#define NAME(x) #x\n#define KEEP(x) (x)\n"),
                ("shaders/include/plain.glsl", "#define TWICE(x) ((x) * 2.0)\nfloat helper(float v) { return v; }\n"),
            ],
        );
        let stage = |inc: &str, call: &str| {
            format!(
                "#version 150\n#{directive} <{inc}>\n\nout float value;\n\nvoid main() {{\n    float unusedLocal = 1.000;\n    value = {call}(unusedLocal);\n}}\n"
            )
        };
        let cases = [
            ("line", stage("line.glsl", "AT_LINE")),
            ("spell", stage("spell.glsl", "KEEP")),
            ("plain", stage("plain.glsl", "TWICE")),
        ];
        for (case, text) in &cases {
            let input = work.join(case).join("in");
            put(input.join("pack.mcmeta"), &mcmeta(46, 0));
            let rel = "shaders/core/test.vsh";
            put(input.join("assets/minecraft").join(rel), text);
            for mode in MODES {
                let mut flags = mode.to_vec();
                flags.extend(["--mc-version", version]);
                let mut mflags = flags.clone();
                mflags.extend(["--metadata", export.to_str().unwrap()]);
                let meta = process(&work, &input, &work.join(case).join("meta"), &mflags);
                let mut sflags = flags.clone();
                sflags.extend(["--vanilla-dir", dir.to_str().unwrap()]);
                let src = process(&work, &input, &work.join(case).join("src"), &sflags);
                assert!(meta.ok && src.ok, "{}", meta.stderr);
                assert_eq!(meta.files, src.files, "{version} {case} {mode:?}");
                assert_eq!(meta.kept(), src.kept());
                let out = meta.text(&format!("assets/minecraft/{rel}"));
                match *case {
                    // Line-preserving print: the macro sees the same line numbers.
                    "line" => {
                        assert_ne!(&out, text);
                        let line = |t: &str| t.lines().position(|l| l.contains("AT_LINE("));
                        assert_eq!(line(&out), line(text), "{out}");
                    }
                    // Stringification makes the importer's spelling observable.
                    "spell" => {
                        assert_eq!(&out, text);
                        assert!(meta.kept()[0].contains("spell.glsl with preprocessing that cannot be modeled"));
                    }
                    _ => {
                        assert_ne!(&out, text);
                        assert!(out.contains("TWICE(") && out.lines().count() < text.lines().count());
                    }
                }
                fs::remove_dir_all(work.join(case).join("meta")).unwrap();
                fs::remove_dir_all(work.join(case).join("src")).unwrap();
            }
        }
        fs::remove_dir_all(work).unwrap();
    }
}

fn fog_importer() -> Option<(String, String)> {
    let v = repo().join("shaders/vanilla/v1-21-4");
    Some(("shaders/core/position.vsh".into(), fs::read_to_string(v.join("shaders/core/position.vsh")).ok()?))
}

/// An override that changes its imports must be re-resolved: the pack's
/// fog.glsl now pulls in a pack-only include, and a pack stage importing
/// fog.glsl sees the new closure.
#[test]
fn override_changes_import_closure() {
    let Some((stage_rel, stage)) = fog_importer() else {
        eprintln!("SKIPPED: vanilla corpus not present");
        return;
    };
    let work = scratch("closure");
    let input = work.join("in");
    let vanilla_fog =
        fs::read_to_string(repo().join("shaders/vanilla/v1-21-4/shaders/include/fog.glsl")).unwrap();
    let fog = format!("#version 150\n#moj_import <extra.glsl>\n{}", vanilla_fog.replacen("#version 150\n", "", 1));
    make_pack(
        &input,
        &mcmeta(46, 0),
        &[
            ("shaders/include/fog.glsl".into(), fog),
            ("shaders/include/extra.glsl".into(), "#define STRINGIFY(x) #x\n".into()),
            (stage_rel.clone(), stage.clone()),
        ],
    );
    let meta = process(&work, &input, &work.join("meta"), &["--obfuscate", "--mc-version", "1.21.4"]);
    let src = process(
        &work,
        &input,
        &work.join("src"),
        &["--obfuscate", "--mc-version", "1.21.4", "--vanilla-dir", repo().join("shaders/vanilla/v1-21-4").to_str().unwrap()],
    );
    assert_eq!(meta.files, src.files);
    assert_eq!(meta.kept(), src.kept());
    // The new transitive import is opaque, so the stage is kept.
    assert_eq!(meta.text(&format!("assets/minecraft/{stage_rel}")), stage);
    assert!(meta.kept().iter().any(|l| l.contains("position.vsh") && l.contains("extra.glsl")), "{:?}", meta.kept());
    fs::remove_dir_all(work).unwrap();
}

/// Missing, mismatched or malformed exports leave importing files unchanged
/// and say why; files without vanilla imports are still processed.
#[test]
fn missing_or_incompatible_metadata_is_reported() {
    let work = scratch("missing");
    let input = work.join("in");
    let importer = "#version 150\n#moj_import <fog.glsl>\n\nout float d;\n\nvoid main() {\n    d = fog_distance(vec3(0.0), 0);\n}\n";
    let standalone = "#version 150\n\nout float d;\n\nvoid main() {\n    float longName = 1.0;\n    d = longName;\n}\n";
    make_pack(
        &input,
        &mcmeta(46, 0),
        &[("shaders/core/a.vsh".into(), importer.into()), ("shaders/core/b.vsh".into(), standalone.into())],
    );
    let embedded = repo().join("crates/mcglsl/metadata/1.21.4.json");
    let text = fs::read_to_string(&embedded).unwrap();
    put(work.join("future.json"), &text.replace("\"schema_version\":1", "\"schema_version\":99"));
    put(work.join("garbage.json"), "{not json");
    let cases: Vec<(Vec<String>, &str)> = vec![
        (vec!["--mc-version".into(), "1.21.3".into()], "no metadata for Minecraft 1.21.3"),
        (vec!["--mc-version".into(), "1.21.5".into(), "--metadata".into(), embedded.display().to_string()], "describes Minecraft 1.21.4, not 1.21.5"),
        (vec!["--mc-version".into(), "1.21.4".into(), "--metadata".into(), work.join("future.json").display().to_string()], "schema_version 99 is not supported"),
        (vec!["--mc-version".into(), "1.21.4".into(), "--metadata".into(), work.join("garbage.json").display().to_string()], "not valid JSON"),
        (vec!["--mc-version".into(), "1.21.4".into(), "--no-metadata".into()], "disabled by --no-metadata"),
    ];
    for (i, (flags, why)) in cases.iter().enumerate() {
        let flags: Vec<&str> = flags.iter().map(String::as_str).collect();
        let run = process(&work, &input, &work.join(format!("out{i}")), &flags);
        assert!(run.ok, "{}", run.stderr);
        assert!(run.stderr.contains(why), "{why}: {}", run.stderr);
        assert_eq!(run.text("assets/minecraft/shaders/core/a.vsh"), importer, "{flags:?}");
        assert!(run.kept().iter().any(|l| l.contains("a.vsh") && l.contains("unresolved import")), "{:?}", run.kept());
        assert_ne!(run.text("assets/minecraft/shaders/core/b.vsh"), standalone);
    }
    // The matching export resolves the import.
    let run = process(&work, &input, &work.join("ok"), &["--mc-version", "1.21.4", "--metadata", embedded.to_str().unwrap()]);
    assert_ne!(run.text("assets/minecraft/shaders/core/a.vsh"), importer);
    fs::remove_dir_all(work).unwrap();
}

/// No repository, corpus or inventory next to the working directory: the
/// embedded metadata alone lets a stage importing a vanilla include be
/// rewritten, and the result equals the source-backed output.
#[test]
fn offline_run_outside_the_checkout() {
    let work = scratch("offline");
    assert!(!work.starts_with(repo()));
    let input = work.join("pack");
    // Pack format 46 identifies 1.21.4 alone among the embedded versions.
    let importer = "#version 150\n#moj_import <minecraft:fog.glsl>\n\nin vec3 Position;\nuniform mat4 ModelViewMat;\nuniform mat4 ProjMat;\nuniform int FogShape;\nout float vertexDistance;\n\nfloat scaleDistance(float distanceValue) {\n    float scaledValue = distanceValue * 1.000;\n    return scaledValue;\n}\n\nvoid main() {\n    gl_Position = ProjMat * ModelViewMat * vec4(Position, 1.0);\n    vertexDistance = scaleDistance(fog_distance(Position, FogShape));\n}\n";
    make_pack(&input, &mcmeta(46, 0), &[("shaders/core/custom.vsh".into(), importer.into())]);
    let run = process(&work, &input, &work.join("out"), &["--obfuscate", "--profile", "aggressive"]);
    assert!(run.ok, "{}", run.stderr);
    assert!(run.kept().is_empty(), "{:?}", run.kept());
    let out = run.text("assets/minecraft/shaders/core/custom.vsh");
    assert!(out.len() < importer.len() && out.contains("fog_distance") && out.contains("#moj_import"), "{out}");
    if let Some(v) = versions().into_iter().find(|v| v.name == "1.21.4") {
        let src = process(
            &work,
            &input,
            &work.join("src"),
            &["--obfuscate", "--profile", "aggressive", "--vanilla-dir", v.dir.to_str().unwrap()],
        );
        assert_eq!(src.files, run.files);
    }
    fs::remove_dir_all(work).unwrap();
}

/// The embedded externals equal those of `data/minecraft`, and every export
/// is up to date with the corpus.
#[test]
fn exports_are_current() {
    let repo = repo();
    if !repo.join("shaders/vanilla").is_dir() {
        eprintln!("SKIPPED: vanilla corpus not present");
        return;
    }
    let run = Command::new(env!("CARGO_BIN_EXE_mcglsl"))
        .current_dir(&repo)
        .args(["export-metadata", "--check"])
        .output()
        .unwrap();
    assert!(run.status.success(), "stale exports; run `mcglsl export-metadata`:\n{}", String::from_utf8_lossy(&run.stdout));
}

/// 26.3 (`#include`): overriding a shared include keeps it byte for byte
/// because unchanged vanilla stages import it, while one stage of a linked
/// pair is rewritten. Both match the source-backed path.
#[test]
fn include_path_shared_include_and_single_stage() {
    let Some(v) = versions().into_iter().find(|v| v.name == "26.3") else {
        eprintln!("SKIPPED: vanilla corpus not present");
        return;
    };
    let src = |rel: &str| fs::read_to_string(v.dir.join(rel)).unwrap();
    for (case, rel, shared) in [
        ("shared-include", "shaders/include/fog.glsl", true),
        ("one-stage", "shaders/core/clouds.fsh", false),
    ] {
        let work = scratch(case);
        let input = work.join("in");
        let text = src(rel);
        assert!(shared || text.contains("#include"));
        make_pack(&input, &v.meta, &[(rel.into(), text.clone())]);
        let meta = process(&work, &input, &work.join("meta"), &["--obfuscate", "--profile", "aggressive"]);
        let source = process(
            &work,
            &input,
            &work.join("src"),
            &["--obfuscate", "--profile", "aggressive", "--vanilla-dir", v.dir.to_str().unwrap()],
        );
        assert_eq!(meta.files, source.files, "{case}");
        assert_eq!(meta.kept(), source.kept(), "{case}");
        let out = meta.text(&format!("assets/minecraft/{rel}"));
        if shared {
            assert!(meta.kept().is_empty(), "{:?}", meta.kept());
            assert!(out.len() < text.len() && out.ends_with('\n'), "{out}");
            assert!(out.contains("fog_spherical_distance") || out.contains("linear_fog"), "{out}");
        } else {
            assert!(meta.kept().is_empty(), "{:?}", meta.kept());
            assert!(out.len() < text.len() && out.contains("#include"));
        }
        fs::remove_dir_all(work).unwrap();
    }
}

/// A vanilla stage imported by another stage (quoted, root-relative), nested
/// quoted imports whose prefix accumulates, and a repeated import.
#[test]
fn imported_stages_and_nested_quoted_imports() {
    let work = scratch("stages");
    let (dir, export) = synthetic_export(
        &work,
        "1.21.4",
        &[
            ("shaders/include/lib.glsl", "#define SCALE(x) ((x) * 0.5)\nfloat libValue(float v) { return SCALE(v); }\n"),
            ("shaders/core/sub/a.glsl", "#moj_import \"b.glsl\"\nfloat aValue() { return bValue(); }\n"),
            // The quoted prefix `sub/` also applies here (Mojang's expander
            // would turn `<lib.glsl>` into `sub/lib.glsl`), so climb out of it.
            ("shaders/core/sub/b.glsl", "#moj_import \"../../include/lib.glsl\"\nfloat bValue() { return libValue(2.0); }\n"),
            ("shaders/core/shared.vsh", "#version 150\n#moj_import <lib.glsl>\nfloat sharedValue() { return libValue(1.0); }\n"),
            ("shaders/core/user.vsh", "#version 150\n#moj_import \"shared.vsh\"\n#moj_import <lib.glsl>\nvoid main() { gl_Position = vec4(sharedValue()); }\n"),
        ],
    );
    let meta_json: serde_json::Value = serde_json::from_str(&fs::read_to_string(&export).unwrap()).unwrap();
    let files = &meta_json["files"];
    assert_eq!(files["shaders/core/shared.vsh"]["used_by"], serde_json::json!(["shaders/core/user.vsh"]));
    assert!(files["shaders/include/lib.glsl"]["used_by"].as_array().unwrap().len() == 2);
    let custom = "#version 150\n#moj_import \"sub/a.glsl\"\n#moj_import \"shared.vsh\"\n\nout float value;\n\nvoid main() {\n    float localValue = aValue() + sharedValue();\n    value = SCALE(localValue);\n}\n";
    let shared_override = "#version 150\n#moj_import <lib.glsl>\nfloat sharedValue() { return libValue(3.0); }\n";
    for (case, files) in [
        ("importer", vec![("shaders/core/custom.vsh", custom)]),
        ("imported-stage", vec![("shaders/core/shared.vsh", shared_override)]),
    ] {
        let input = work.join(case).join("in");
        put(input.join("pack.mcmeta"), &mcmeta(46, 0));
        for (rel, text) in &files {
            put(input.join("assets/minecraft").join(rel), text);
        }
        for mode in MODES {
            let mut flags = mode.to_vec();
            flags.extend(["--mc-version", "1.21.4"]);
            let mut m = flags.clone();
            m.extend(["--metadata", export.to_str().unwrap()]);
            let mut s = flags.clone();
            s.extend(["--vanilla-dir", dir.to_str().unwrap()]);
            let meta = process(&work, &input, &work.join(case).join("meta"), &m);
            let src = process(&work, &input, &work.join(case).join("src"), &s);
            assert_eq!(meta.files, src.files, "{case} {mode:?}");
            assert_eq!(meta.kept(), src.kept(), "{case} {mode:?}");
            let (rel, text) = files[0];
            let out = meta.text(&format!("assets/minecraft/{rel}"));
            if case == "importer" {
                assert!(meta.kept().is_empty(), "{:?}", meta.kept());
                assert_ne!(out, text);
                // The imported macro keeps its name; the local may be renamed
                // because lib.glsl never uses its spelling.
                assert!(out.contains("SCALE("), "{out}");
            } else {
                assert!(meta.kept().is_empty(), "{:?}", meta.kept());
                assert!(
                    out.contains("#version 150")
                        && out.contains("sharedValue")
                        && out.contains("libValue(3.0)")
                        && out.ends_with('\n'),
                    "{out}"
                );
            }
            fs::remove_dir_all(work.join(case).join("meta")).unwrap();
            fs::remove_dir_all(work.join(case).join("src")).unwrap();
        }
    }
    fs::remove_dir_all(work).unwrap();
}

/// A stage layered over an include whose macro bodies the metadata stubs do
/// not carry: both paths rename the stage's private symbols identically and
/// keep the spellings an imported macro may capture.
#[test]
fn open_stage_renames_match_sources() {
    let work = scratch("open");
    let (dir, export) = synthetic_export(
        &work,
        "1.21.4",
        &[(
            "shaders/include/lib.glsl",
            "#define TINT(c) ((c) * color)\n#define CALL_HOOK userHook()\nvec4 shade(vec4 color) { return color * 0.5; }\n",
        )],
    );
    let stages = [
        // No imported macro: every private local is renamed, `color` included.
        "#version 150\n#moj_import <lib.glsl>\nout vec4 fragColor;\nvec4 helperFunction(vec4 inputValue) { return shade(inputValue) + inputValue; }\nvoid main() {\n    vec4 color = helperFunction(vec4(1.0));\n    fragColor = color;\n}\n",
        // Imported macros: `color` and `userHook` keep their names.
        "#version 150\n#moj_import <lib.glsl>\nout vec4 fragColor;\nfloat userHook() { return 2.0; }\nvoid main() {\n    vec4 color = vec4(CALL_HOOK);\n    vec4 otherValue = TINT(color);\n    fragColor = otherValue + color;\n}\n",
    ];
    for (i, stage) in stages.iter().enumerate() {
        let input = work.join(format!("case{i}")).join("in");
        put(input.join("pack.mcmeta"), &mcmeta(46, 0));
        put(input.join("assets/minecraft/shaders/core/custom.fsh"), stage);
        for mode in MODES {
            let mut flags = mode.to_vec();
            flags.extend(["--mc-version", "1.21.4"]);
            let mut m = flags.clone();
            m.extend(["--metadata", export.to_str().unwrap()]);
            let mut s = flags.clone();
            s.extend(["--vanilla-dir", dir.to_str().unwrap()]);
            let meta = process(&work, &input, &work.join(format!("case{i}")).join("meta"), &m);
            let src = process(&work, &input, &work.join(format!("case{i}")).join("src"), &s);
            assert_eq!(meta.files, src.files, "case {i} {mode:?}");
            assert!(meta.kept().is_empty(), "{:?}", meta.kept());
            let out = meta.text("assets/minecraft/shaders/core/custom.fsh");
            if mode.contains(&"--obfuscate") {
                assert!(!out.contains("helperFunction") && !out.contains("otherValue"), "{out}");
                assert_eq!(out.contains("color"), i == 1, "{out}");
                assert_eq!(out.contains("userHook"), i == 1, "{out}");
            }
            fs::remove_dir_all(work.join(format!("case{i}")).join("meta")).unwrap();
            fs::remove_dir_all(work.join(format!("case{i}")).join("src")).unwrap();
        }
    }
    fs::remove_dir_all(work).unwrap();
}

/// 26.4 and 26.4.1 share pack format [104, 0] and identical vanilla shaders:
/// offline version inference from pack.mcmeta succeeds without --mc-version
/// and matches `--vanilla-dir` for both releases.
#[test]
fn shared_pack_format_infers_version_for_26_4_and_26_4_1() {
    let work = scratch("shared-format-26-4");
    let input = work.join("pack");
    let stage = "#version 330\n#extension GL_ARB_separate_shader_objects : require\n#include <minecraft:fullscreen_triangle.glsl>\n\nlayout(location = 0) out vec2 texCoord;\n\nvoid main() {\n    vec2 screenPosition = fullscreen_triangle_position();\n    gl_Position = vec4(screenPosition, 0.0, 1.0);\n    texCoord = screenPosition * 0.5 + 0.5;\n}\n";
    make_pack(&input, &mcmeta(104, 0), &[("shaders/core/custom.vsh".into(), stage.into())]);
    let inferred = process(&work, &input, &work.join("inferred"), &["--obfuscate", "--profile", "aggressive"]);
    assert!(inferred.ok, "{}", inferred.stderr);
    assert!(inferred.kept().is_empty(), "{:?}", inferred.kept());
    let out = inferred.text("assets/minecraft/shaders/core/custom.vsh");
    assert!(out.len() < stage.len() && out.contains("fullscreen_triangle_position"), "{out}");
    for ver in ["26.4", "26.4.1"] {
        let explicit = process(&work, &input, &work.join(format!("exp-{ver}")), &["--obfuscate", "--profile", "aggressive", "--mc-version", ver]);
        assert!(explicit.ok, "{}", explicit.stderr);
        assert_eq!(inferred.files, explicit.files, "{ver}");
        if let Some(v) = versions().into_iter().find(|v| v.name == ver) {
            let src = process(
                &work,
                &input,
                &work.join(format!("src-{ver}")),
                &["--obfuscate", "--profile", "aggressive", "--mc-version", ver, "--vanilla-dir", v.dir.to_str().unwrap()],
            );
            assert_eq!(inferred.files, src.files, "{ver} vs --vanilla-dir");
        }
    }
    fs::remove_dir_all(work).unwrap();
}
