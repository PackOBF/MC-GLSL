//! `inline_macro_constants`, `resolve_macro_guards` and mixed `int`/`float`
//! constant folding: what is rewritten, and every condition that keeps a
//! macro, a parenthesis or a literal as written.

use mcglsl::obfuscate::{Externals, ObfuscateOptions, Profile};
use mcglsl::transform::TransformOptions;
use mcglsl::{obfuscate_group, parse, print, GroupFile, ParseOptions, PrintStyle, ShaderGroup};

/// Obfuscate `files` with only the transforms named in `on` (no renaming)
/// and return the minified output of each file, in order.
fn run_ext(files: &[(&str, &str)], on: &[&str], ext: &Externals) -> Vec<String> {
    let mc = Some("1.21.4".parse().unwrap());
    let files = files
        .iter()
        .map(|(id, src)| {
            let mut o = ParseOptions::for_path(id.split_once(':').unwrap().1);
            o.minecraft = mc.clone();
            GroupFile { id: id.to_string(), shader: parse(src, &o).unwrap_or_else(|e| panic!("{id}: {e}")) }
        })
        .collect();
    let mut group = ShaderGroup::new(files, mc);
    let mut opts = ObfuscateOptions::for_profile(Profile::Conservative);
    opts.transforms = TransformOptions::NONE;
    for name in on {
        opts.transforms.set(name, true).unwrap();
    }
    obfuscate_group(&mut group, ext, &opts);
    group
        .files
        .iter()
        .map(|f| {
            let out = print(&f.shader, PrintStyle::Minified);
            let rel = f.id.split_once(':').unwrap().1;
            parse(&out, &ParseOptions::for_path(rel)).unwrap_or_else(|e| panic!("{e}\n{out}"));
            out
        })
        .collect()
}

fn run(files: &[(&str, &str)], on: &[&str]) -> Vec<String> {
    run_ext(files, on, &Externals::default())
}

const STAGE: &str = "minecraft:shaders/core/t.fsh";
const LIB: &str = "minecraft:shaders/include/lib.glsl";
const INLINE: &[&str] = &["inline_macro_constants"];

fn stage(src: &str) -> String {
    run(&[(STAGE, src)], INLINE).remove(0)
}

#[test]
fn number_macros_are_inlined() {
    assert_eq!(
        stage("#version 150\n#define SIZE 16\n#define RATE 0.5\nout vec4 c;\nvoid main(){c=vec4(SIZE*RATE);}"),
        "#version 150\nout vec4 c;void main(){c=vec4(16*.5);}"
    );
    // A layout value is an expression too; the preprocessor substitutes it.
    assert_eq!(
        stage("#version 150\n#define LOC 2\nlayout(location=LOC) out vec4 c;void main(){c=vec4(1);}"),
        "#version 150\nlayout(location=2)out vec4 c;void main(){c=vec4(1);}"
    );
}

#[test]
fn macros_that_cannot_be_inlined_stay() {
    for src in [
        // Tested by a condition.
        "#version 150\n#define N 2\n#if N > 1\nout vec4 c;\n#endif\nvoid main(){c=vec4(N);}",
        "#version 150\n#define N 2\n#ifdef N\nout vec4 c;\n#endif\nvoid main(){c=vec4(N);}",
        // Used in another macro's body.
        "#version 150\n#define N 2\n#define M (N+1)\nout vec4 c;void main(){c=vec4(M);}",
        // Redefined or undefined.
        "#version 150\n#define N 2\nout vec4 c;void main(){c=vec4(N);}\n#undef N\n",
        "#version 150\n#define N 2\nout vec4 c;void main(){c=vec4(N);}\n#undef N\n#define N 3\n",
        // Defined in a conditional group.
        "#version 150\n#ifndef N\n#define N 2\n#endif\nout vec4 c;void main(){c=vec4(N);}",
        // The spelling names something else before the definition.
        "#version 150\nconst float N=1.;\n#define N 2\nout vec4 c;void main(){c=vec4(N);}",
        // Function-like, or a body of more than one token.
        "#version 150\n#define N() 2\nout vec4 c;void main(){c=vec4(N());}",
        "#version 150\n#define N -2\nout vec4 c;void main(){c=vec4(N);}",
        "#version 150\n#define N (2)\nout vec4 c;void main(){c=vec4(N);}",
        // Not a number.
        "#version 150\n#define N true\nout vec4 c;void main(){c=vec4(N);}",
        // A swizzle of the macro (`1.0.x` would lex as one number).
        "#version 150\n#define N 1.0\nout vec4 c;void main(){c=vec4(N.x);}",
    ] {
        let out = stage(src);
        // (The profile may rename the macro itself.)
        assert!(out.contains("#define"), "inlined:\n{src}\n=>\n{out}");
    }
}

#[test]
fn macros_other_files_can_see_stay() {
    // The include reads `SCALE` after the stage defines it and imports it.
    let lib = "float scaled(float v){return v*SCALE;}\n";
    let stage = "#version 150\n#define SCALE 2.0\n#moj_import <lib.glsl>\nout vec4 c;void main(){c=vec4(scaled(SCALE));}";
    let out = run(&[(STAGE, stage), (LIB, lib)], INLINE);
    assert!(out[0].contains("#define SCALE 2.0"), "{}", out[0]);
    // A macro the game injects keeps its definition (a redefinition would
    // otherwise silently become a plain constant).
    let ext = Externals { defines: ["ALPHA_CUTOUT".to_owned()].into(), ..Default::default() };
    let src = "#version 150\n#define ALPHA_CUTOUT 0.1\nout vec4 c;void main(){c=vec4(ALPHA_CUTOUT);}";
    let out = run_ext(&[(STAGE, src)], INLINE, &ext);
    assert!(out[0].contains("#define ALPHA_CUTOUT"), "{}", out[0]);
}

#[test]
fn guards_of_unknown_imports_are_resolved() {
    let lib = "#define TWICE(x) ((x)*2.0)\n#define HALF 0.5\nfloat half_of(float v){return v*HALF;}\n";
    let src = "#version 150\n#moj_import <lib.glsl>\nuniform float a;uniform float b;out vec4 c;\n\
               void main(){c=vec4((a+b)+a,TWICE((a+b)),(HALF)*a,half_of((0.50)));}";
    let guarded = run(&[(STAGE, src), (LIB, lib)], &[]).remove(0);
    let resolved = run(&[(STAGE, src), (LIB, lib)], &["resolve_macro_guards"]).remove(0);
    // Parsing kept every parenthesis and literal, since the imports were unknown.
    assert!(guarded.contains("(a+b)+a") && guarded.contains("half_of((0.50))"), "{guarded}");
    // Ordinary expressions lose the guards; the argument of the function-like
    // macro and the parenthesis around the object-like one stay.
    assert!(resolved.contains("vec4(a+b+a,") && resolved.contains("half_of(.5)"), "{resolved}");
    assert!(resolved.contains("TWICE((a+b))") && resolved.contains("(HALF)*a"), "{resolved}");
}

#[test]
fn mixed_int_float_literals_fold_exactly() {
    let fold = |e: &str| {
        let src = format!("#version 150\nuniform float y;out vec4 c;void main(){{c=vec4({e});}}");
        let out = run(&[(STAGE, &src)], &["fold_constants"]).remove(0);
        out.split_once("vec4(").unwrap().1.split_once(");").unwrap().0.to_owned()
    };
    assert_eq!(fold("16*2.0"), "32.");
    assert_eq!(fold("3/2.0"), "1.5");
    assert_eq!(fold("y/(16*2.0)"), "y/32.");
    // Integers above 2^24 do not convert exactly; division by a
    // non-power of two rounds.
    assert_eq!(fold("16777217*1.0"), "16777217*1.");
    assert_eq!(fold("1.0/3"), "1./3");
    // Two `int`s stay `int` arithmetic.
    assert_eq!(fold("16*2"), "32");
}
