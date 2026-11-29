//! Regression shaders whose original and transformed forms must produce the same SPIR-V.
//!
//! Minified, pretty and Conservative/Balanced output must give byte-identical
//! optimized SPIR-V. Aggressive output changes structure (inlining moves
//! pure instructions and declarations), so it may instead be equal under the
//! corpus harness's semantic comparison (`mcglsl spirv-sem`).
use std::{fs, path::{Path, PathBuf}, process::Command};

fn output(cmd: &mut Command) -> Vec<u8> {
    let r = cmd.output().unwrap();
    assert!(r.status.success(), "{cmd:?}\n{}\n{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
    r.stdout
}

fn module(dir: &Path, shader: &Path) -> Vec<u8> {
    let spv = dir.join("shader.spv");
    let opt = dir.join("optimized.spv");
    output(Command::new("glslangValidator").args(["-G", "-S", "vert", "-g0", "--auto-map-bindings", "--auto-map-locations"]).arg(shader).arg("-o").arg(&spv));
    output(Command::new("spirv-opt").args(["-O", "--compact-ids"]).arg(spv).arg("-o").arg(&opt));
    fs::read(opt).unwrap()
}

fn semantic_equal(dir: &Path, cli: &str, a: &[u8], b: &[u8]) -> bool {
    let mut listings = Vec::new();
    for (name, m) in [("a", a), ("b", b)] {
        let spv = dir.join(format!("{name}.opt.spv"));
        fs::write(&spv, m).unwrap();
        let text = output(Command::new("spirv-dis").args(["--raw-id", "--no-header"]).arg(&spv));
        let path = dir.join(format!("{name}.spvasm"));
        fs::write(&path, text).unwrap();
        listings.push(path);
    }
    Command::new(cli).arg("spirv-sem").args(&listings).status().unwrap().success()
}

#[test]
fn review_compiler_and_fixed_points() {
    let compiler = ["glslangValidator", "spirv-opt"].iter().all(|p| Command::new(p).arg("--version").output().is_ok());
    if !compiler { eprintln!("SKIPPED SPIR-V comparison: glslangValidator or spirv-opt missing"); }
    let dir = std::env::temp_dir().join(format!("mcglsl-review-tests-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/glsl/valid");
    let cli = env!("CARGO_BIN_EXE_mcglsl");
    for f in fs::read_dir(root).unwrap() {
        let f = f.unwrap().path();
        if !f.file_name().unwrap().to_string_lossy().starts_with("review_") { continue; }
        let original = compiler.then(|| module(&dir, &f));
        let opts = mcglsl::ParseOptions::for_path("shader.vert");
        let src = fs::read_to_string(&f).unwrap();
        let min = mcglsl::minify(&src, &opts).unwrap();
        assert_eq!(min, mcglsl::minify(&min, &opts).unwrap(), "{}", f.display());
        for mode in [&["minify"][..], &["print", "--style", "pretty"], &["obfuscate", "--profile", "conservative"],
                     &["obfuscate", "--profile", "balanced"], &["obfuscate", "--profile", "aggressive"]] {
            let text = output(Command::new(cli).arg(mode[0]).arg(&f).args(&mode[1..]));
            let p = dir.join("output.vert");
            fs::write(&p, &text).unwrap();
            if mode[0] != "obfuscate" {
                assert_eq!(text, output(Command::new(cli).arg(mode[0]).arg(&p).args(&mode[1..])), "{f:?} {mode:?}");
            }
            if let Some(original) = &original {
                let new = module(&dir, &p);
                let equal = original == &new || (mode[2] == "aggressive" && semantic_equal(&dir, cli, original, &new));
                assert!(equal, "{f:?} {mode:?}\n{}", String::from_utf8_lossy(&text));
            }
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

/// `--help`/`-h` prints the subcommand's usage and has no side effects (a
/// `corpus --help` used to start a full corpus run).
#[test]
fn help_prints_usage_without_side_effects() {
    let dir = std::env::temp_dir().join(format!("mcglsl-help-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for cmd in ["parse", "print", "minify", "obfuscate", "expand", "validate", "spirv-sem", "process-pack", "corpus",
                "report-diff", "obf-experiment", "size"] {
        for flag in ["--help", "-h"] {
            let o = std::process::Command::new(env!("CARGO_BIN_EXE_mcglsl"))
                .current_dir(&dir)
                .args([cmd, flag])
                .output()
                .unwrap();
            assert!(o.status.success(), "{cmd} {flag}");
            let text = String::from_utf8_lossy(&o.stdout);
            assert!(text.contains(&format!("mcglsl {cmd}")), "{cmd} {flag}: {text}");
        }
    }
    let o = std::process::Command::new(env!("CARGO_BIN_EXE_mcglsl")).current_dir(&dir).arg("--help").output().unwrap();
    assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("mcglsl corpus"));
    // Nothing was written in the working directory.
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}
