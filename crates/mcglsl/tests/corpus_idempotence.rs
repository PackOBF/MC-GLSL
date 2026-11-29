//! Library-level fixed points over the vanilla corpus (when present): the
//! plain `minify` / `print(Minified)` and the cost-guarded
//! `print_minified_with_cost` must both be idempotent, and both must reparse
//! to the original normalized AST. The two printers may legitimately differ
//! (the cost-guarded one can keep original literal spellings or spaced
//! imports when they are smaller); this test records how often.
use std::path::{Path, PathBuf};

use mcglsl::{minify, normalize, parse, print_minified_with_cost, ParseOptions};

fn walk(d: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(d) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out)
        } else if matches!(p.extension().and_then(|e| e.to_str()), Some("vsh" | "fsh" | "glsl")) {
            out.push(p)
        }
    }
}

#[test]
fn library_and_cost_guarded_minify_are_fixed_points() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla-shaders/vanilla");
    let mut files = vec![];
    walk(&root, &mut files);
    if files.is_empty() {
        eprintln!("SKIPPED: vanilla corpus not present at {}", root.display());
        return;
    }
    files.sort();
    // Raw length plus a crude second metric so both guard branches run.
    let cost = |s: &str| (s.len() as u64, s.bytes().filter(|b| b.is_ascii_digit() || *b == b' ').count() as u64);
    let (mut differ, mut checked) = (0, 0);
    for p in &files {
        let src = std::fs::read_to_string(p).unwrap();
        let o = ParseOptions::for_path(&p.to_string_lossy());
        let Ok(sh) = parse(&src, &o) else { panic!("{} does not parse standalone", p.display()) };
        let n = normalize(&sh);
        let m1 = minify(&src, &o).unwrap();
        let m2 = minify(&m1, &o).unwrap();
        assert_eq!(m1, m2, "library minify not idempotent: {}", p.display());
        assert_eq!(normalize(&parse(&m1, &o).unwrap()), n, "library minify changed AST: {}", p.display());
        let (c1, _) = print_minified_with_cost(&sh, &cost);
        let sh1 = parse(&c1, &o).unwrap();
        assert_eq!(normalize(&sh1), n, "cost-guarded minify changed AST: {}", p.display());
        let (c2, _) = print_minified_with_cost(&sh1, &cost);
        assert_eq!(c1, c2, "cost-guarded minify not idempotent: {}", p.display());
        differ += (c1 != m1) as usize;
        checked += 1;
    }
    eprintln!("{checked} files; cost-guarded output differs from library minify in {differ}");
}
