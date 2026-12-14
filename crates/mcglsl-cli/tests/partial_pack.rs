//! Check that pack output can be layered over unchanged vanilla resources.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use mcglsl::resolve::{expand_imports, inject_defines_after_first_lf, ExpandOptions, ImportStyle};
use mcglsl::MemoryResolver;
use serde_json::Value;

const POSITION: &str = "minecraft:shaders/core/position.vsh";
const CLOUDS: &str = "minecraft:shaders/core/rendertype_clouds.fsh";
const FOG: &str = "minecraft:shaders/include/fog.glsl";
const CUSTOM: &str = "mypack:shaders/include/x.glsl";

fn read(path: impl AsRef<Path>) -> String {
    fs::read_to_string(path).unwrap()
}

fn put(path: impl AsRef<Path>, text: &str) {
    let path = path.as_ref();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn asset(pack: &Path, id: &str) -> PathBuf {
    let (ns, rel) = id.split_once(':').unwrap();
    pack.join("assets").join(ns).join(rel)
}

fn process(cwd: &Path, input: &Path, output: &Path, flags: &[&str]) {
    let run = Command::new(env!("CARGO_BIN_EXE_mcglsl"))
        .current_dir(cwd)
        .arg("process-pack")
        .arg(input)
        .arg(output)
        .args(["--obfuscate", "--profile", "aggressive"])
        .args(flags)
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

fn vanilla_sources(root: &Path) -> MemoryResolver {
    let mut resolver = MemoryResolver::new();
    for dir in ["core", "include", "post", "program"] {
        if let Ok(entries) = fs::read_dir(root.join("shaders").join(dir)) {
            for file in entries {
                let path = file.unwrap().path();
                if matches!(
                    path.extension().and_then(|e| e.to_str()),
                    Some("vsh" | "fsh" | "glsl")
                ) {
                    let id = format!("minecraft:{}", path.strip_prefix(root).unwrap().display());
                    resolver.insert(id, read(&path));
                }
            }
        }
    }
    resolver
}

fn link_affected(
    vanilla: &MemoryResolver,
    overrides: &BTreeMap<&str, String>,
    contexts: &[Value],
    work: &Path,
    expect_ok: bool,
) -> usize {
    let mut merged = vanilla.clone();
    for (&id, text) in overrides {
        merged.insert(id, text);
    }
    let opts = ExpandOptions::for_style(ImportStyle::MojImport);
    let mut linked = 0;
    let mut failures = 0;
    for context in contexts {
        let defines: Vec<_> = context["defines"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(key, val)| (key.clone(), val.as_str().map(str::to_string)))
            .collect();
        let mut sources = Vec::new();
        let mut affected = false;
        for stage in ["vertex", "fragment"] {
            let path = context[stage]
                .as_str()
                .unwrap()
                .strip_prefix("assets/minecraft/")
                .unwrap();
            let id = format!("minecraft:{path}");
            let expanded = expand_imports(&id, &merged.files[&id], &merged, &opts).unwrap();
            affected |= overrides.contains_key(id.as_str())
                || expanded
                    .included
                    .iter()
                    .any(|id| overrides.contains_key(id.as_str()));
            sources.push(inject_defines_after_first_lf(&expanded.source, &defines));
        }
        if affected {
            put(work.join("test.vert"), &sources[0]);
            put(work.join("test.frag"), &sources[1]);
            let run = Command::new("glslangValidator")
                .current_dir(work)
                .args(["-l", "test.vert", "test.frag"])
                .output()
                .unwrap();
            linked += 1;
            if !run.status.success() {
                failures += 1;
                if expect_ok {
                    panic!(
                        "{}: {}",
                        context["id"],
                        String::from_utf8_lossy(&run.stdout)
                    );
                }
            }
        }
    }
    assert!(linked > 0);
    if !expect_ok {
        assert!(
            failures > 0,
            "the incomplete closed-set control unexpectedly linked"
        );
        eprintln!("closed-set control failed {failures} of {linked} affected contexts");
    }
    linked
}

#[test]
fn partial_packs_link_against_unchanged_vanilla() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let tmp = std::env::temp_dir().join(format!("mcglsl-pack-{}", std::process::id()));
    let vanilla_dir = repo.join("vanilla-shaders/vanilla/v1-21-4");
    let vanilla = vanilla_sources(&vanilla_dir);
    let fog = &vanilla.files[FOG];
    let position = &vanilla.files[POSITION];
    let clouds = &vanilla.files[CLOUDS];
    let using_custom = position.replace("minecraft:fog.glsl", "mypack:x.glsl");
    let contexts: Value =
        serde_json::from_str(&read(repo.join("data/minecraft/1.21.4.json"))).unwrap();
    let contexts = contexts["contexts"].as_array().unwrap();
    let has_compiler = Command::new("glslangValidator")
        .arg("--version")
        .output()
        .is_ok();
    if !has_compiler {
        eprintln!("SKIPPED: glslangValidator unavailable, checking names and pack contents only");
    }
    for (case, overrides) in [
        ("single-stage", vec![(POSITION, position.as_str())]),
        ("one-side-of-pair", vec![(CLOUDS, clouds.as_str())]),
        ("include-only", vec![(FOG, fog.as_str())]),
        (
            "include-and-one-importer",
            vec![(POSITION, position.as_str()), (FOG, fog.as_str())],
        ),
        (
            "namespaced-include",
            vec![(POSITION, using_custom.as_str()), (CUSTOM, fog.as_str())],
        ),
    ] {
        let input = tmp.join(case).join("in");
        let output = tmp.join(case).join("out");
        put(
            input.join("pack.mcmeta"),
            r#"{"pack":{"pack_format":46,"description":"partial pack regression"}}"#,
        );
        for &(id, text) in &overrides {
            put(asset(&input, id), text);
        }
        process(&repo, &input, &output, &[]);
        assert!(!asset(&output, "minecraft:shaders/core/position.fsh").exists());
        let transformed: BTreeMap<_, _> = overrides
            .iter()
            .map(|&(id, src)| {
                let out = read(asset(&output, id));
                if id == POSITION {
                    assert!(
                        out.len() < src.len(),
                        "known import stage should still minify"
                    );
                    assert!(out.contains("vertexDistance") && out.contains("fog_distance"));
                    // 1.21.2+ resolves an omitted namespace to `minecraft`.
                    assert!(out.contains(if case == "namespaced-include" {
                        "<mypack:x.glsl>"
                    } else {
                        "<fog.glsl>"
                    }));
                } else if id == CLOUDS {
                    assert!(out.contains("vertexDistance") && out.contains("linear_fog"));
                } else {
                    assert!(
                        out.len() < src.len()
                            && out.ends_with('\n')
                            && out.contains("linear_fog")
                            && out.contains("fog_distance")
                            && out.contains("#version"),
                        "open include must minify conservatively while keeping public symbols and #version:\n{out}"
                    );
                }
                (id, out)
            })
            .collect();
        if has_compiler {
            let checked = link_affected(
                &vanilla,
                &transformed,
                contexts,
                &tmp.join(case).join("compiler"),
                true,
            );
            eprintln!("{case}: {checked} affected contexts linked");
        }
        if case == "include-and-one-importer" {
            let closed = tmp.join(case).join("closed");
            process(&repo, &input, &closed, &["--assume-complete"]);
            let closed_fog = read(asset(&closed, FOG));
            assert!(!closed_fog.contains("linear_fog") && !closed_fog.contains("#version"));
            if has_compiler {
                let closed_files = BTreeMap::from([
                    (FOG, closed_fog),
                    (POSITION, read(asset(&closed, POSITION))),
                ]);
                link_affected(
                    &vanilla,
                    &closed_files,
                    contexts,
                    &tmp.join(case).join("closed-compiler"),
                    false,
                );
            }
        }
    }
    fs::remove_dir_all(tmp).unwrap();
}

#[test]
fn pack_without_corpus_preserves_macros_and_unknown_imports() {
    let work = std::env::temp_dir().join(format!("mcglsl-pack-no-corpus-{}", std::process::id()));
    let input = work.join("in");
    let output = work.join("out");
    let include = "#version 150\n#define EXPORTED_MACRO(x) ((x) + __LINE__)\n";
    let stage = "#version 150\n#moj_import <lower:external.glsl>\nout float vertexDistance;\nvoid main(){vertexDistance=EXPORTED_MACRO((1.000));}\n";
    put(asset(&input, CUSTOM), include);
    put(asset(&input, POSITION), stage);
    process(&work, &input, &output, &["--mc-version", "1.21.4"]);
    let out_custom = read(asset(&output, CUSTOM));
    assert!(
        out_custom.contains("#version 150")
            && out_custom.contains("#define EXPORTED_MACRO(x)")
            && out_custom.contains("__LINE__")
            && out_custom.lines().count() == include.lines().count(),
        "{out_custom}"
    );
    assert_eq!(read(asset(&output, POSITION)), stage);

    let vanilla = work.join("fallback");
    put(vanilla.join("shaders/include/external.glsl"), include);
    let known = stage.replace("lower:", "minecraft:");
    put(asset(&input, POSITION), &known);
    let output = work.join("with-fallback");
    process(
        &work,
        &input,
        &output,
        &[
            "--mc-version",
            "1.21.4",
            "--vanilla-dir",
            vanilla.to_str().unwrap(),
        ],
    );
    let transformed = read(asset(&output, POSITION));
    assert!(transformed.contains("EXPORTED_MACRO((1.000))"));
    assert_eq!(transformed.lines().count(), known.lines().count());
    fs::remove_dir_all(work).unwrap();
}
