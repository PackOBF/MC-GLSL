//! Handcrafted shader corpus under `tests/glsl/`:
//! * `valid/`: must parse and round-trip; when glslangValidator is installed
//!   (and the file has no Minecraft imports) original and minified outputs
//!   must both compile, with identical intermediate trees.
//! * `malformed/`: first line `// expect: LINE:COL CATEGORY CODE`.
//! * `semantic-invalid/`: fixtures with a first-line
//!   `// expect-validation: CODE` exercise standalone AST validation.
//!   The full directory is covered by the context tests in `validation.rs`.

use std::path::{Path, PathBuf};
use std::process::Command;

use mcglsl::{normalize, parse, print, ParseOptions, PrintStyle};

fn dir(sub: &str) -> Vec<PathBuf> {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glsl").join(sub);
    let mut v: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().path()).collect();
    v.sort();
    assert!(!v.is_empty(), "{} is empty", d.display());
    v
}

fn header(src: &str, key: &str) -> String {
    src.lines().next().and_then(|l| l.strip_prefix(&format!("// {key}: "))).unwrap_or_else(|| panic!("missing `// {key}:` header")).to_string()
}

fn glslang_ir(path: &Path) -> Option<(bool, String)> {
    let out = Command::new("glslangValidator").arg("-i").arg(path).output().ok()?;
    let ir: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .skip(1)
        .map(|l| {
            let t = l.trim_start();
            match t.split_once(' ') {
                Some((loc, rest)) if loc.contains(':') && loc.chars().all(|c| c.is_ascii_digit() || c == ':' || c == '?') => rest.to_string(),
                _ => t.to_string(),
            }
        })
        .collect();
    Some((out.status.success(), ir.join("\n")))
}

#[test]
fn valid_shaders() {
    let tmp = std::env::temp_dir().join(format!("mcglsl-handcrafted-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).unwrap();
    for p in dir("valid") {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&p).unwrap();
        let o = ParseOptions::for_path(&name);
        let sh = parse(&src, &o).unwrap_or_else(|d| panic!("{name}:\n{d}"));
        let min = print(&sh, PrintStyle::Minified);
        let pretty = print(&sh, PrintStyle::Pretty);
        for out in [&min, &pretty] {
            let sh2 = parse(out, &o).unwrap();
            assert_eq!(normalize(&sh2), normalize(&sh), "{name}");
        }
        if src.contains("#moj_import") || src.contains("#include") {
            eprintln!("SKIPPED compiler check for {name}: Minecraft imports are not resolvable standalone");
            continue;
        }
        let ext = if name.ends_with(".vert") || name.ends_with(".vsh") { "vert" } else { "frag" };
        let (po, pm) = (tmp.join(format!("orig.{ext}")), tmp.join(format!("min.{ext}")));
        std::fs::write(&po, &src).unwrap();
        std::fs::write(&pm, &min).unwrap();
        match (glslang_ir(&po), glslang_ir(&pm)) {
            (Some((ok_o, ir_o)), Some((ok_m, ir_m))) => {
                assert!(ok_o, "{name}: original does not compile with glslang");
                assert!(ok_m, "{name}: minified does not compile with glslang:\n{min}");
                if name != "line_macro.vert" {
                    assert_eq!(ir_o, ir_m, "{name}: glslang intermediate trees differ");
                } else {
                    // __LINE__ values are part of the tree; they must match too.
                    assert_eq!(ir_o, ir_m, "{name}: __LINE__ changed");
                }
            }
            _ => eprintln!("SKIPPED compiler check for {name}: glslangValidator not available"),
        }
    }
}

#[test]
fn malformed_shaders() {
    for p in dir("malformed") {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&p).unwrap();
        let want = header(&src, "expect");
        let d = parse(&src, &ParseOptions::for_path(&name)).expect_err(&name);
        let e = d.0.iter().find(|d| d.is_error()).unwrap();
        let l = e.location.as_ref().unwrap();
        let got = format!("{}:{} {} {}", l.line, l.column, e.category.as_str(), e.code);
        assert_eq!(got, want, "{name}: {e}");
    }
}

#[test]
fn semantically_invalid_shaders_parse() {
    for p in dir("semantic-invalid") {
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(&p).unwrap();
        if !src.starts_with("// expect-validation: ") {
            continue;
        }
        let sh = parse(&src, &ParseOptions::for_path(&name)).unwrap_or_else(|d| panic!("{name}:\n{d}"));
        let _want = header(&src, "expect-validation");
        #[cfg(feature = "validation")]
        {
            let opts = mcglsl::ValidationOptions { check_undeclared: true, ..Default::default() };
            let codes: Vec<_> = mcglsl::validate(&sh, &opts).iter().map(|d| d.code).collect();
            if _want.starts_with("(none") {
                assert!(codes.is_empty(), "{name}: {codes:?}");
            } else {
                assert!(codes.contains(&_want.as_str()), "{name}: expected {_want}, got {codes:?}");
            }
        }
        let _ = sh;
    }
}
