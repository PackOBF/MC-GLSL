//! Development experiment: compare numeric-literal spelling policies of the
//! minified printer over the vanilla corpus (raw and libdeflate raw DEFLATE
//! level 12, per file). Usage: `cargo run --release -p mcglsl-cli --example
//! literal_policy [corpus-dir]`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mcglsl::ast::{Expr, ExprKind};
use mcglsl::literal::{shortest_decimal, Decimal};
use mcglsl::visit::{walk_mut, VisitMut};
use mcglsl::{parse, print_with, LiteralSpelling, ParseOptions, PrintOptions, PrintStyle};

fn deflate(b: &[u8]) -> u64 {
    use libdeflater::{CompressionLvl, Compressor};
    let mut c = Compressor::new(CompressionLvl::new(12).unwrap());
    let mut out = vec![0u8; c.deflate_compress_bound(b.len())];
    c.deflate_compress(b, &mut out).unwrap() as u64
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut e: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    e.sort();
    for p in e {
        if p.is_dir() {
            walk(&p, out)
        } else if matches!(p.extension().and_then(|e| e.to_str()), Some("vsh" | "fsh" | "glsl")) {
            out.push(p)
        }
    }
}

/// Positional (no exponent) shortest spelling.
fn positional(d: &Decimal, keep_lead0: bool, keep_dot0: bool) -> String {
    if d.digits.is_empty() {
        return if keep_dot0 { "0.0" } else { "0." }.into();
    }
    let n = d.digits.len() as i64;
    let mut s = if d.exp >= 0 {
        let mut s = d.digits.clone();
        s.extend(std::iter::repeat('0').take(d.exp as usize));
        s.push('.');
        if keep_dot0 {
            s.push('0');
        }
        s
    } else {
        let k = n + d.exp;
        if k > 0 {
            format!("{}.{}", &d.digits[..k as usize], &d.digits[k as usize..])
        } else {
            let mut s = String::from(".");
            s.extend(std::iter::repeat('0').take((-k) as usize));
            s.push_str(&d.digits);
            s
        }
    };
    if keep_lead0 && s.starts_with('.') {
        s.insert(0, '0');
    }
    s
}

struct Policy(fn(&str, &Decimal) -> String);

struct Apply(fn(&str, &Decimal) -> String);
impl VisitMut for Apply {
    fn visit_expr(&mut self, e: &mut Expr) {
        match &mut e.kind {
            ExprKind::Float(f) if !f.double => {
                if let Some(d) = f.value.clone() {
                    f.text = (self.0)(&f.text, &d);
                }
            }
            ExprKind::Int(i) => i.text = i.shortest(),
            _ => {}
        }
        walk_mut::expr(self, e)
    }
}

fn main() {
    let corpus = std::env::args().nth(1).unwrap_or("vanilla-shaders/vanilla".into());
    let policies: Vec<(&str, Policy)> = vec![
        ("original", Policy(|t, _| t.to_string())),
        ("shortest", Policy(|_, d| shortest_decimal(d))),
        ("positional", Policy(|_, d| positional(d, false, false))),
        ("pos_keep_lead0", Policy(|_, d| positional(d, true, false))),
        ("pos_keep_dot0", Policy(|_, d| positional(d, false, true))),
        ("strip_suffix_only", Policy(|t, _| t.trim_end_matches(['f', 'F']).to_string())),
        ("shortest_unless_tie_orig", Policy(|t, d| {
            let s = shortest_decimal(d);
            let t2 = t.trim_end_matches(['f', 'F']);
            if s.len() < t2.len() { s } else { t2.to_string() }
        })),
    ];
    let mut files = Vec::new();
    let mut vers: Vec<_> = std::fs::read_dir(&corpus).unwrap().map(|e| e.unwrap().path()).collect();
    vers.sort();
    for v in vers {
        walk(&v.join("shaders"), &mut files);
    }
    let mut tot: BTreeMap<&str, (u64, u64, u64, u64, u64)> = BTreeMap::new();
    let mut regress: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for f in &files {
        let src = std::fs::read_to_string(f).unwrap();
        let rel = f.strip_prefix(&corpus).unwrap().to_string_lossy().to_string();
        let Ok(sh) = parse(&src, &ParseOptions::for_path(&rel)) else { continue };
        let mut base = (0, 0);
        for (i, (name, p)) in policies.iter().enumerate() {
            let mut s = sh.clone();
            let mut a = Apply(p.0);
            for it in &mut s.items {
                a.visit_external_item(it);
            }
            let out = print_with(&s, &PrintOptions { style: PrintStyle::Minified, literals: LiteralSpelling::Original, import_space: true });
            let (r, d) = (out.len() as u64, deflate(out.as_bytes()));
            if i == 0 {
                base = (r, d);
            }
            let e = tot.entry(name).or_default();
            e.0 += r;
            e.1 += d;
            if r > base.0 {
                e.2 += 1;
            }
            if d > base.1 {
                e.3 += 1;
                regress.entry(name).or_default().push(format!("{rel} +{}", d - base.1));
            }
            if d < base.1 {
                e.4 += 1;
            }
        }
    }
    println!("{:<26} {:>8} {:>8} {:>6} {:>6} {:>6}", "policy", "raw", "deflate", "raw+", "defl+", "defl-");
    for (n, _) in &policies {
        let t = tot[n];
        println!("{:<26} {:>8} {:>8} {:>6} {:>6} {:>6}", n, t.0, t.1, t.2, t.3, t.4);
    }
    for (n, r) in regress {
        println!("{n}: {}", r.join(", "));
    }
}
