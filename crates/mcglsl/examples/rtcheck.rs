//! Dev tool: parse + round-trip check over arbitrary files.
//! `cargo run --release -p mcglsl --example rtcheck -- <files...>`
fn main() {
    let (mut ok, mut perr, mut bad) = (0, 0, 0);
    let mut first_errors: std::collections::BTreeMap<String, usize> = Default::default();
    for p in std::env::args().skip(1) {
        let Ok(src) = std::fs::read_to_string(&p) else { continue };
        let o = mcglsl::ParseOptions { kind: mcglsl::SourceKind::Include, ..Default::default() };
        match mcglsl::parse(&src, &o) {
            Err(d) => {
                perr += 1;
                let e = d.0.iter().find(|d| d.is_error()).unwrap();
                *first_errors.entry(format!("{}/{}", e.category.as_str(), e.code)).or_default() += 1;
                if std::env::var("VERBOSE").is_ok() {
                    eprintln!("{p}: {e}");
                }
            }
            Ok(sh) => {
                let n = mcglsl::normalize(&sh);
                let mut good = true;
                for st in [mcglsl::PrintStyle::Minified, mcglsl::PrintStyle::Pretty] {
                    let out = mcglsl::print(&sh, st);
                    match mcglsl::parse(&out, &o) {
                        Ok(s2) if mcglsl::normalize(&s2) == n && mcglsl::print(&s2, st) == out => {}
                        _ => good = false,
                    }
                }
                if good { ok += 1 } else { bad += 1; eprintln!("ROUNDTRIP FAIL {p}") }
            }
        }
    }
    println!("ok {ok}, parse errors {perr}, round-trip failures {bad}");
    for (k, v) in first_errors { println!("  {v:5} {k}"); }
}
