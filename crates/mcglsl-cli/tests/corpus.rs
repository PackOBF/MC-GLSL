//! `cargo test -p mcglsl-cli --test corpus`: runs the full corpus harness
//! (parse / pretty / minified / equivalence / idempotence for every file of
//! every version). The glslang context checks run only with
//! `MCGLSL_CORPUS_COMPILER=1` (they take a while and need glslangValidator).

use std::path::Path;
use std::process::Command;

#[test]
fn vanilla_corpus() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let corpus = root.join("vanilla-shaders/vanilla");
    if !corpus.is_dir() {
        panic!("corpus missing at {} (this test does not silently pass without it)", corpus.display());
    }
    let tmp = std::env::temp_dir().join(format!("mcglsl-corpus-test-{}", std::process::id()));
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_mcglsl"));
    cmd.current_dir(&root).args(["corpus", "--out"]).arg(tmp.join("out")).arg("--reports").arg(tmp.join("reports"));
    if std::env::var("MCGLSL_CORPUS_COMPILER").is_err() {
        cmd.arg("--no-compiler");
    }
    let out = cmd.output().unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "corpus run failed:\n{stderr}");
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(tmp.join("reports/corpus.json")).unwrap()).unwrap();
    let a = &report["aggregate"];
    assert!(a["files"].as_u64().unwrap() > 0);
    assert_eq!(a["parsed"], a["files"]);
    assert_eq!(a["minified_equivalent"], a["parsed"]);
    assert_eq!(a["minified_idempotent"], a["parsed"]);
    assert_eq!(a["pretty_equivalent"], a["parsed"]);
    assert_eq!(a["pretty_idempotent"], a["parsed"]);
    let s = &a["sizes_of_parsed_files"];
    assert!(s["minified"]["raw"].as_u64() < s["original"]["raw"].as_u64());
    assert!(s["minified"]["deflate"].as_u64() < s["original"]["deflate"].as_u64());

    // Size regression pins (sum of per-file raw / libdeflate level-12 sizes;
    // docs/SIZE_HISTORY.md). Lower them when the output improves.
    let pins = [("minified", 486194, 239497)];
    for (k, raw, deflate) in pins {
        assert!(s[k]["raw"].as_u64().unwrap() <= raw, "{k} raw grew: {}", s[k]["raw"]);
        assert!(s[k]["deflate"].as_u64().unwrap() <= deflate, "{k} deflate grew: {}", s[k]["deflate"]);
    }
    let obf_pins = [("conservative", 435054, 228974), ("balanced", 389310, 215728), ("aggressive", 327282, 198193)];
    let mut prev = (s["minified"]["raw"].as_u64().unwrap(), s["minified"]["deflate"].as_u64().unwrap());
    for (p, raw, deflate) in obf_pins {
        let o = &a["obfuscated"][p];
        assert_eq!(o["files"], a["parsed"], "{p}");
        assert_eq!(o["reparse_ok"], o["files"], "{p}: obfuscated output does not re-parse");
        assert_eq!(o["idempotent"], o["files"], "{p}: printing not idempotent");
        assert_eq!(o["size_regressions"], 0, "{p}: a file is larger than its minified version");
        assert_eq!(o["rename_only_units_equivalent"], o["rename_only_units"], "{p}: renaming changed symbol bindings");
        let (r, d) = (o["raw"].as_u64().unwrap(), o["deflate"].as_u64().unwrap());
        assert!(r <= raw && d <= deflate, "{p} grew: {r} / {d} (pinned {raw} / {deflate})");
        assert!(r < prev.0 && d < prev.1, "{p} is not smaller than the previous profile");
        prev = (r, d);
        if std::env::var("MCGLSL_CORPUS_COMPILER").is_ok() {
            let c = &a["compile_variants"][format!("obfuscated-{p}")];
            let ok: u64 = ["pass", "pass_optimized", "pass_canonical", "pass_semantic"].iter()
                .map(|&status| c[status].as_u64().unwrap_or(0)).sum();
            assert_eq!(ok, a["contexts"].as_u64().unwrap(), "{p}: glslang/SPIR-V checks: {c}");
        }
    }
    #[cfg(feature = "validation")]
    {
        let passes = a["validation"]["original"]["pass"].as_u64().expect("no original validation passes");
        assert!(passes >= a["contexts"].as_u64().unwrap());
        for version in report["versions"].as_array().unwrap() {
            for row in version["validation"]["contexts"].as_array().unwrap() {
                for variant in row["variants"].as_array().unwrap() {
                    let outputs = variant["outputs"].as_object().unwrap();
                    assert_eq!(outputs.len(), 6);
                    for (name, result) in outputs {
                        assert_eq!(result["status"], "pass", "{} {name}: {result}", variant["name"]);
                    }
                }
            }
        }
    }
    #[cfg(not(feature = "validation"))]
    assert_eq!(a["validation_enabled"], false);
    assert_eq!(a["failures"], 0);
    let _ = std::fs::remove_dir_all(&tmp);
}
