//! `mcglsl obf-experiment`: measure obfuscation option sets against a base
//! set over the whole corpus, per file (raw and libdeflate raw DEFLATE), to
//! decide which transformations and naming strategies to keep.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use mcglsl::{McVersion, ObfuscateOptions, Profile};
use serde_json::Value;

use crate::measure::deflate_len;
use crate::{obf, Args};

fn options(spec: &str) -> Result<ObfuscateOptions, String> {
    let (p, sw) = spec.split_once(':').unwrap_or((spec, ""));
    let mut o = if p == "minified" {
        let mut o = ObfuscateOptions::for_profile(Profile::Conservative);
        obf::apply_switches(&mut o, "-locals,-globals,-macros,-fields,-varyings,-include_symbols,-all_transforms")?;
        o
    } else {
        ObfuscateOptions::for_profile(p.parse()?)
    };
    obf::apply_switches(&mut o, sw)?;
    o.cost = Some(obf::deflate_cost());
    Ok(o)
}

/// (version/path) -> (raw, deflate)
fn sizes_for(corpus: &Path, data: &Path, o: &ObfuscateOptions) -> Result<HashMap<String, (u64, u64)>, String> {
    let ext0 = obf::load_externals(data)?;
    let mut out = HashMap::new();
    let mut vers: Vec<_> = std::fs::read_dir(corpus).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).collect();
    vers.sort();
    for v in vers.iter().filter(|v| v.join("shaders").is_dir()) {
        let vname = v.file_name().unwrap().to_string_lossy().into_owned();
        let mc: Option<McVersion> = vname.parse().ok();
        let mut ext = ext0.clone();
        let (files, _) = obf::load_tree(v, "minecraft", mc.as_ref(), &mut ext.names)?;
        let mut g = obf::group(files, mc.clone());
        if let Some(mc) = &mc {
            if let Ok(t) = std::fs::read_to_string(data.join(format!("{mc}.json"))) {
                if let Ok(d) = serde_json::from_str::<Value>(&t) {
                    for (a, b) in obf::pairings(&d) {
                        g.add_pairing(&a, &b);
                    }
                }
            }
        }
        mcglsl::obfuscate_group(&mut g, &ext, o);
        let cost = o.cost.clone().unwrap();
        for f in &g.files {
            let (t, _) = mcglsl::print_minified_with_cost(&f.shader, &*cost);
            out.insert(format!("{vname}/{}", f.id), (t.len() as u64, deflate_len(t.as_bytes()).unwrap_or(0)));
        }
    }
    Ok(out)
}

pub fn run(args: &Args) -> Result<ExitCode, String> {
    let corpus = PathBuf::from(args.get("--corpus").unwrap_or("vanilla-shaders/vanilla"));
    let data = PathBuf::from(args.get("--data").unwrap_or("data/minecraft"));
    let base_spec = args.get("--base").unwrap_or("balanced");
    let base = sizes_for(&corpus, &data, &options(base_spec)?)?;
    let (br, bd): (u64, u64) = base.values().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    println!("base {base_spec}: raw {br} deflate {bd} ({} files)", base.len());
    for spec in args.flags.iter().filter(|(k, _)| k == "--variant").filter_map(|(_, v)| v.as_deref()) {
        let s = sizes_for(&corpus, &data, &options(spec)?)?;
        let (mut r, mut d, mut rr, mut rd, mut better, mut worse_names) = (0i64, 0i64, 0, 0, 0, Vec::new());
        for (k, (a, b)) in &s {
            let (x, y) = base[k];
            r += *a as i64 - x as i64;
            d += *b as i64 - y as i64;
            if *a > x {
                rr += 1;
            }
            if *b > y {
                rd += 1;
                if worse_names.len() < 8 {
                    worse_names.push(format!("{k} +{}", b - y));
                }
            }
            if (*a < x || *b < y) && *a <= x && *b <= y {
                better += 1;
            }
        }
        println!(
            "{spec}: raw {r:+} deflate {d:+} | files improved {better}, raw regressions {rr}, deflate regressions {rd} {}",
            if worse_names.is_empty() { String::new() } else { format!("[{}]", worse_names.join(", ")) }
        );
    }
    Ok(ExitCode::SUCCESS)
}
