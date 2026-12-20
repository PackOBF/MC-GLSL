//! Deterministic property-based and mutation fuzz tests.
//!
//! Property: for every input the parser accepts, both print styles re-parse
//! to the same normalized AST and are idempotent. The parser must never panic.
//! Set `MCGLSL_FUZZ_ITERS` to run longer.

use mcglsl::{normalize, parse, print, ParseOptions, PrintStyle, SourceKind};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len())]
    }
}

fn iters(default: usize) -> usize {
    std::env::var("MCGLSL_FUZZ_ITERS").ok().and_then(|s| s.parse().ok()).unwrap_or(default)
}

fn opts() -> ParseOptions {
    ParseOptions { kind: SourceKind::Include, ..Default::default() }
}

fn check(src: &str) -> bool {
    let _ = mcglsl::lexer::lex(src);
    let Ok(sh) = parse(src, &opts()) else { return false };
    let n = normalize(&sh);
    for style in [PrintStyle::Minified, PrintStyle::Pretty] {
        let out = print(&sh, style);
        let sh2 = parse(&out, &opts()).unwrap_or_else(|d| panic!("{style:?} output does not parse:\n{d}\n--- input:\n{src}\n--- output:\n{out}"));
        assert_eq!(normalize(&sh2), n, "{style:?} changed the AST\n--- input:\n{src}\n--- output:\n{out}");
        assert_eq!(print(&sh2, style), out, "{style:?} not idempotent\n--- input:\n{src}");
    }
    check_obfuscation(src, &sh);
    // Exercise transformations on a complete stage as well as the include API
    // whenever the input is also valid as a standalone stage.
    if let Ok(stage) = parse(src, &ParseOptions { kind: mcglsl::SourceKind::Stage(mcglsl::ShaderStage::Fragment), ..opts() }) {
        check_obfuscation(src, &stage);
        #[cfg(feature = "validation")]
        {
            use mcglsl::validate::{validate_stage, StageSource, ValidationBackend, ValidationContext};
            let resolver = mcglsl::MemoryResolver::default();
            let minecraft = mcglsl::McVersion(vec![26, 3]);
            let context = ValidationContext {
                name: "generated",
                minecraft: &minecraft,
                backend: ValidationBackend::Vulkan,
                defines: &[],
                resolver: &resolver,
            };
            let _ = validate_stage(StageSource { id: "minecraft:shaders/core/test.fsh", shader: &stage, source: src }, &context);
        }
    }
    true
}

/// Obfuscation of anything that parses: renaming must keep every binding
/// (canonical dumps equal after re-parsing) and the full profile must print
/// re-parseable output. Never panics.
fn check_obfuscation(src: &str, sh: &mcglsl::Shader) {
    use mcglsl::obfuscate::{canonical_units, Externals, ObfuscateOptions, Profile};
    let kind = sh.kind;
    let one = |mut sh: mcglsl::Shader| {
        sh.kind = kind;
        mcglsl::ShaderGroup::new(vec![mcglsl::GroupFile { id: "t.glsl".into(), shader: sh }], None)
    };
    let before = canonical_units(&one(sh.clone()));
    for (profile, full) in [
        (Profile::Conservative, true),
        (Profile::Balanced, true),
        (Profile::Aggressive, true),
        (Profile::Aggressive, false),
    ] {
        let mut o = ObfuscateOptions::for_profile(profile);
        if !full {
            o.transforms = mcglsl::transform::TransformOptions::NONE;
        }
        let mut g = one(sh.clone());
        mcglsl::obfuscate_group(&mut g, &Externals::default(), &o);
        let out = print(&g.files[0].shader, PrintStyle::Minified);
        let re = parse(&out, &ParseOptions { kind, ..opts() }).unwrap_or_else(|d| panic!("obfuscated output does not parse:\n{d}\n--- input:\n{src}\n--- output:\n{out}"));
        assert_eq!(print(&re, PrintStyle::Minified), out, "obfuscated output not idempotent\n--- input:\n{src}");
        if !full {
            assert_eq!(canonical_units(&one(re)), before, "renaming changed bindings\n--- input:\n{src}\n--- output:\n{out}");
        }
    }
}

fn literal(r: &mut Rng) -> String {
    match r.below(8) {
        0 => format!("{}", r.below(100000)),
        1 => format!("0x{:X}", r.next() as u32),
        2 => format!("0{:o}", r.below(5000)),
        3 => format!("{}u", r.below(1000)),
        4 => format!("{}.{}", r.below(1000), r.below(1000)),
        5 => format!(".{:03}e{}{}", r.below(1000), r.pick(&["", "+", "-"]), r.below(30)),
        6 => format!("{}.{}{}", r.below(10), "0".repeat(r.below(5)), r.pick(&["", "f", "F", "lf"])),
        _ => format!("{}e{}", r.below(100), r.below(12)),
    }
}

fn expr(r: &mut Rng, d: u32) -> String {
    if d == 0 {
        return match r.below(4) {
            0 => literal(r),
            1 => r.pick(&["a", "b", "c", "true", "x.y", "v[1]"]).to_string(),
            _ => r.pick(&["a", "b", "c"]).to_string(),
        };
    }
    let e = |r: &mut Rng| expr(r, d - 1);
    let s = match r.below(14) {
        0..=3 => {
            let op = r.pick(&["+", "-", "*", "/", "%", "<<", ">>", "<", ">", "<=", ">=", "==", "!=", "&", "^", "|", "&&", "^^", "||"]);
            format!("{}{op}{}", e(r), e(r))
        }
        4 => format!("{}{}", r.pick(&["-", "+", "!", "~", "++", "--", "- ", "+ "]), e(r)),
        5 => format!("{}{}", e(r), r.pick(&["++", "--"])),
        6 => format!("{}?{}:{}", e(r), e(r), e(r)),
        7 => format!("{}{}{}", r.pick(&["a", "b", "v[0]"]), r.pick(&["=", "+=", "-=", "*=", "<<=", "|="]), e(r)),
        8 => format!("({})", e(r)),
        9 => format!("{}({},{})", r.pick(&["f", "vec2", "max", "S"]), e(r), e(r)),
        10 => format!("({}).{}", e(r), r.pick(&["x", "xy", "length()"])),
        11 => format!("({})[{}]", e(r), e(r)),
        12 => format!("({},{})", e(r), e(r)),
        _ => format!("float[2]({},{})", e(r), e(r)),
    };
    if r.below(3) == 0 {
        format!("({s})")
    } else {
        s
    }
}

fn stmt(r: &mut Rng, d: u32) -> String {
    let e = |r: &mut Rng| expr(r, 3);
    if d == 0 {
        return format!("{};", e(r));
    }
    let s = |r: &mut Rng| stmt(r, d - 1);
    match r.below(14) {
        0 => format!("if({}){}", e(r), s(r)),
        1 => format!("if({}){}else {}", e(r), s(r), s(r)),
        2 => format!("for(int i=0;i<{};i++){}", e(r), s(r)),
        3 => format!("while({}){}", e(r), s(r)),
        4 => format!("do {} while({});", s(r), e(r)),
        5 => format!("{{{}{}}}", s(r), s(r)),
        6 => format!("float {}={};", r.pick(&["q", "w"]), e(r)),
        7 => format!("\n#ifdef {}\n{}\n#else\n{}\n#endif\n", r.pick(&["A", "B"]), s(r), s(r)),
        8 => format!("\n#define M{} {}\n", r.below(9), e(r)),
        9 => "return;".into(),
        10 => format!("switch({}){{case 1:{}break;default:{}}}", e(r), s(r), s(r)),
        11 => format!("const vec2 k[2]=vec2[2](vec2({}),vec2(1.));", e(r)),
        _ => format!("{};", e(r)),
    }
}

#[test]
fn random_expressions_round_trip() {
    let mut r = Rng(0x9E3779B97F4A7C15);
    let mut accepted = 0;
    for _ in 0..iters(3000) {
        let src = format!("void f(){{x={};}}", expr(&mut r, 4));
        if check(&src) {
            accepted += 1;
        }
    }
    // Some generated expressions are rejected (e.g. assignment to a non-lvalue form); most are not.
    assert!(accepted > iters(3000) * 8 / 10, "only {accepted} accepted");
}

#[test]
fn random_statements_round_trip() {
    let mut r = Rng(0xD1B54A32D192ED03);
    for _ in 0..iters(1500) {
        let src = format!("#version 330\nuniform float a;\nvoid main(){{{}}}\n", stmt(&mut r, 3));
        assert!(check(&src) || parse(&src, &opts()).is_err());
    }
}

const ALPHABET: &[&str] = &[
    "a", "b", "1", "1.", ".5", "0x1", "e", "u", "f", "+", "-", "*", "/", "%", "<", ">", "=", "!", "&", "|", "^",
    "~", "?", ":", ";", ",", ".", "(", ")", "[", "]", "{", "}", "#", " ", "\n", "\\\n", "/*", "*/", "//", "if",
    "else", "for", "while", "float", "vec4", "struct", "uniform", "layout", "#define ", "#ifdef A\n", "#if 1\n",
    "#else\n", "#endif\n", "#moj_import <a.glsl>\n", "'", "\"", "@", "é", "\t", "return", "void", "main",
];

#[test]
fn random_token_soup_never_panics() {
    let mut r = Rng(0x2545F4914F6CDD1D);
    let mut accepted = 0;
    for _ in 0..iters(5000) {
        let n = r.below(60);
        let src: String = (0..n).map(|_| r.pick(ALPHABET)).collect();
        accepted += check(&src) as usize;
    }
    eprintln!("token soup: {accepted} accepted");
}

#[test]
fn mutated_corpus_files() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../shaders/vanilla/v26-3/shaders");
    let mut files = Vec::new();
    for sub in ["core", "include", "post"] {
        if let Ok(rd) = std::fs::read_dir(root.join(sub)) {
            for e in rd.flatten() {
                files.push(std::fs::read_to_string(e.path()).unwrap());
            }
        }
    }
    if files.is_empty() {
        eprintln!("SKIPPED: corpus not available");
        return;
    }
    files.sort();
    let mut r = Rng(0x94D049BB133111EB);
    let mut accepted = 0;
    for _ in 0..iters(1500) {
        let mut s = files[r.below(files.len())].clone().into_bytes();
        for _ in 0..1 + r.below(4) {
            if s.is_empty() {
                break;
            }
            let i = r.below(s.len());
            match r.below(3) {
                0 => {
                    let end = (i + 1 + r.below(8)).min(s.len());
                    s.drain(i..end);
                }
                1 => {
                    let ins = r.pick(ALPHABET).as_bytes().to_vec();
                    s.splice(i..i, ins);
                }
                _ => {
                    let j = r.below(s.len());
                    s.swap(i, j);
                }
            }
        }
        let src = String::from_utf8_lossy(&s).into_owned();
        accepted += check(&src) as usize;
    }
    eprintln!("mutated corpus: {accepted} accepted");
    assert!(accepted > 0);
}

#[test]
fn generated_include_graphs() {
    use mcglsl::resolve::{expand_imports, ExpandOptions, ImportStyle};
    const ROOT: &str = "minecraft:shaders/core/test.fsh";
    let mut rng = Rng(0x7D06F0D9BE580D97);
    let iterations = std::env::var("MCGLSL_INCLUDE_FUZZ_ITERS").ok().and_then(|s| s.parse().ok()).unwrap_or(150);
    for _ in 0..iterations {
        let count = 2 + rng.below(75);
        for (style, directive) in [(ImportStyle::MojImport, "moj_import"), (ImportStyle::Shaderc, "include")] {
            let mut resolver = mcglsl::MemoryResolver::new();
            let edges = rng.below(4);
            for i in 0..count {
                let mut text = format!("float value{i};\n");
                for edge in 0..edges {
                    let to = if edge == 0 { i + 1 } else { rng.below(count + 1) };
                    if to < count {
                        text.push_str(&format!("#{directive} <node{to}.glsl>\n"));
                    }
                }
                resolver.insert(format!("minecraft:shaders/include/node{i}.glsl"), text);
            }
            let src = format!("#version 450\n#{directive} <node0.glsl>\nvoid main(){{}}");
            let options = ExpandOptions::for_style(style);
            match expand_imports(ROOT, &src, &resolver, &options) {
                Ok(result) => assert!(result.source.contains("void main()")),
                Err(d) => assert!(d.0.iter().all(|d| matches!(d.code, "include-depth" | "include-cycle" | "include-count-limit"))),
            }
            #[cfg(feature = "validation")]
            if style == ImportStyle::Shaderc {
                use mcglsl::validate::{validate_stage, StageSource, ValidationBackend, ValidationContext};
                let shader = parse(&src, &ParseOptions::for_path(ROOT)).unwrap();
                let minecraft = mcglsl::McVersion(vec![26, 3]);
                let context = ValidationContext {
                    name: "generated includes",
                    minecraft: &minecraft,
                    backend: ValidationBackend::Vulkan,
                    defines: &[],
                    resolver: &resolver,
                };
                let _ = validate_stage(StageSource { id: ROOT, shader: &shader, source: &src }, &context);
            }
        }
    }
}
