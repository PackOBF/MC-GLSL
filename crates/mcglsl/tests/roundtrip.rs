//! Printing round-trip, precedence, literal, token-boundary and directive tests.

use mcglsl::{normalize, parse, print, ParseOptions, PrintStyle, SourceKind};

fn opts() -> ParseOptions {
    ParseOptions { kind: SourceKind::Include, ..Default::default() }
}

/// Asserts the round-trip invariants for both styles and returns the minified text.
fn rt(src: &str) -> String {
    let sh = parse(src, &opts()).unwrap_or_else(|d| panic!("parse failed:\n{d}\n--- source:\n{src}"));
    let n = normalize(&sh);
    for style in [PrintStyle::Minified, PrintStyle::Pretty] {
        let out = print(&sh, style);
        let sh2 = parse(&out, &opts()).unwrap_or_else(|d| panic!("{style:?} output does not parse:\n{d}\n--- output:\n{out}"));
        assert_eq!(normalize(&sh2), n, "{style:?} changed the AST\n--- output:\n{out}");
        assert_eq!(print(&sh2, style), out, "{style:?} not idempotent");
    }
    print(&sh, PrintStyle::Minified)
}

fn min_body(stmt: &str) -> String {
    let m = rt(&format!("void f(){{{stmt}}}"));
    m.strip_prefix("void f(){").unwrap().strip_suffix("}\n").unwrap().to_string()
}

#[test]
fn precedence_minimal_parens() {
    let cases = [
        ("x=a-(b-c);", "x=a-(b-c);"),
        ("x=(a-b)-c;", "x=a-b-c;"),
        ("x=a*(b+c);", "x=a*(b+c);"),
        ("x=(a*b)+c;", "x=a*b+c;"),
        ("x=((a));", "x=a;"),
        ("x=a/(b*c);", "x=a/(b*c);"),
        ("x=(a/b)*c;", "x=a/b*c;"),
        ("x=a<<(b+c);", "x=a<<b+c;"),
        ("x=(a<<b)+c;", "x=(a<<b)+c;"),
        ("x=(a==b)==c;", "x=a==b==c;"),
        ("x=a==(b==c);", "x=a==(b==c);"),
        ("x=(a&&b)||c;", "x=a&&b||c;"),
        ("x=a&&(b||c);", "x=a&&(b||c);"),
        ("x=(a^^b)&&c;", "x=(a^^b)&&c;"),
        ("x=a|b&c^d;", "x=a|b&c^d;"),
        ("x=(a|b)&c;", "x=(a|b)&c;"),
        ("x=a?b:c?d:e;", "x=a?b:c?d:e;"),
        ("x=(a?b:c)?d:e;", "x=(a?b:c)?d:e;"),
        ("x=a?(b,c):d;", "x=a?b,c:d;"),
        ("x=a?b:(c,d);", "x=a?b:(c,d);"),
        ("x=(a?b:c,d);", "x=(a?b:c,d);"),
        ("x=a?b=c:d;", "x=a?b=c:d;"),
        ("x=a?b:(c=d);", "x=a?b:c=d;"),
        ("a=b=c;", "a=b=c;"),
        ("x=(a,b);", "x=(a,b);"),
        ("f((a,b),c);", "f((a,b),c);"),
        ("x=-(-a);", "x=- -a;"),
        ("x=-(a.y);", "x=-a.y;"),
        ("x=(-a).y;", "x=(-a).y;"),
        ("x=(-a)[0];", "x=(-a)[0];"),
        ("x=-a[0];", "x=-a[0];"),
        ("x=(a++)+(++b);", "x=a+++ ++b;"),
        ("x=a+(+b);", "x=a+ +b;"),
        ("x=a-(-b);", "x=a- -b;"),
        ("x=a-(--b);", "x=a- --b;"),
        ("x=(a--)-b;", "x=a---b;"),
        ("x=!(a&&b);", "x=!(a&&b);"),
        ("x=~(~a);", "x=~~a;"),
        ("x=!!a;", "x=!!a;"),
        ("x=(a=b)+1;", "x=(a=b)+1;"),
        ("x=(a+b)[1];", "x=(a+b)[1];"),
        ("x=a[(b,c)];", "x=a[b,c];"),
        ("x=(a?b:c).x;", "x=(a?b:c).x;"),
        ("x=vec4(1.0).xyz;", "x=vec4(1.).xyz;"),
        ("x=a.length();", "x=a.length();"),
        ("x=(a+b).length();", "x=(a+b).length();"),
        ("x=a<b==c>d;", "x=a<b==c>d;"),
        ("x=a%b*c;", "x=a%b*c;"),
        ("x=a*(b%c);", "x=a*(b%c);"),
    ];
    for (src, want) in cases {
        assert_eq!(min_body(src), want, "{src}");
    }
}

#[test]
fn literals() {
    let cases = [
        ("x=1.0;", "x=1.;"),
        ("x=0.5;", "x=.5;"),
        ("x=0.50f;", "x=.5;"),
        ("x=100.0;", "x=1e2;"),
        ("x=0.0001;", "x=1e-4;"),
        ("x=1.5e3;", "x=15e2;"),
        ("x=2.0lf;", "x=2.lf;"),
        ("x=0x10;", "x=16;"),
        ("x=010;", "x=8;"),
        ("x=0xFFFFFFFF;", "x=0xffffffff;"),
        ("x=0xFFu;", "x=255u;"),
        ("x=1U;", "x=1u;"),
        ("x=true;", "x=true;"),
        ("return .5;", "return.5;"),
        ("return 0.5;", "return.5;"),
        ("return -1.0;", "return-1.;"),
        ("x=1.0.xxx;", "x=1. .xxx;"),
        ("x=a.x;", "x=a.x;"),
    ];
    for (src, want) in cases {
        assert_eq!(min_body(src), want, "{src}");
    }
}

#[test]
fn keyword_boundaries() {
    assert_eq!(min_body("if (a) { b; } else { c; }"), "if(a){b;}else{c;}");
    assert_eq!(min_body("if (a) b; else c;"), "if(a)b;else c;");
    assert_eq!(min_body("if (a) b; else if (c) d; else e;"), "if(a)b;else if(c)d;else e;");
    assert_eq!(min_body("return a;"), "return a;");
    assert_eq!(min_body("return (a);"), "return a;");
    assert_eq!(min_body("return;"), "return;");
    assert_eq!(min_body("discard;"), "discard;");
    assert_eq!(min_body("for (int i = 0; i < 4; ++i) {}"), "for(int i=0;i<4;++i){}");
    assert_eq!(min_body("for (;;) break;"), "for(;;)break;");
    assert_eq!(min_body("while (true) continue;"), "while(true)continue;");
    assert_eq!(min_body("do x++; while (x < 3);"), "do x++;while(x<3);");
    assert_eq!(min_body("do { x++; } while (x < 3);"), "do{x++;}while(x<3);");
    assert_eq!(min_body("switch (a) { case 1: b; break; default: c; }"), "switch(a){case 1:b;break;default:c;}");
    assert_eq!(min_body("switch (a) { case -1: break; }"), "switch(a){case-1:break;}");
    assert_eq!(min_body("const float x = 1.0;"), "const float x=1.;");
    assert_eq!(min_body("highp vec4 v;"), "highp vec4 v;");
    assert_eq!(min_body("float a[2] = float[](1.0, 2.0);"), "float a[2]=float[](1.,2.);");
    assert_eq!(min_body("float[2] a = float[2](1.0, 2.0);"), "float[2]a=float[2](1.,2.);");
    assert_eq!(min_body("S s = S(1, 2);"), "S s=S(1,2);");
    assert_eq!(min_body("S[2] s = S[2](a, b);"), "S[2]s=S[2](a,b);");
    assert_eq!(min_body("vec4(1);"), "vec4(1);");
    assert_eq!(min_body("float[2](1., 2.);"), "float[2](1.,2.);");
    assert_eq!(min_body("float x = 1.0, y, z[3];"), "float x=1.,y,z[3];");
    assert_eq!(min_body("float a[2][3];"), "float a[2][3];");
    assert_eq!(min_body("vec2 v = {1.0, 2.0,};"), "vec2 v={1.,2.};");
    assert_eq!(min_body("while (bool b = f()) {}"), "while(bool b=f()){}");
    assert_eq!(min_body("f(void);"), "f();");
    assert_eq!(min_body(";;"), ";;");
}

#[test]
fn declarations() {
    let m = rt("#version 450\nlayout(std140, binding = 0) uniform Block { mat4 m; layout(offset = 64) vec4 v[2]; } inst[2];\n\
                layout(local_size_x = 8, local_size_y = 1) in;\ninvariant gl_Position;\nprecise out vec4 o;\n\
                struct Light { vec3 dir; float power; };\nLight lights[4];\nstruct { int a; } anon;\n\
                precision highp float;\nflat out int id;\nlayout(location = 0) smooth centroid in vec2 uv;\n\
                uniform sampler2D tex;\nvoid f(void);\nvoid g(in float a, out vec2 b[2], inout int c, const float);\n\
                float h(float x) { return x; }\nbuffer Data { readonly float values[]; };\n\
                shared float cache[64];\nsubroutine vec4 Sub(vec4);\nsubroutine(Sub) vec4 sub1(vec4 c) { return c; }\n\
                layout(rgba8) uniform writeonly image2D img;\ncoherent restrict volatile buffer B2 { int q; };\n");
    assert!(m.contains("layout(std140,binding=0)uniform Block{mat4 m;layout(offset=64)vec4 v[2];}inst[2];"), "{m}");
    assert!(m.contains("layout(local_size_x=8,local_size_y=1)in;"), "{m}");
    assert!(m.contains("invariant gl_Position;"), "{m}");
    assert!(m.contains("struct Light{vec3 dir;float power;};Light lights[4];struct{int a;}anon;"), "{m}");
    assert!(m.contains("void f();void g(in float a,out vec2 b[2],inout int c,const float);"), "{m}");
    assert!(m.contains("subroutine(Sub)vec4 sub1(vec4 c){return c;}"), "{m}");
}

#[test]
fn late_qualifiers_as_identifiers() {
    // `sample`, `patch`, `buffer`, ... are identifiers when not used as qualifiers.
    let m = rt("#version 150\nfloat sample = 1.0;\nvoid main() { float patch = sample; buffer = 2; double x; }\n");
    assert!(m.contains("float sample=1.;"), "{m}");
    let sh = parse("#version 150\ndouble d;", &opts()).unwrap();
    assert!(normalize(&sh).contains("(named double)"));
    let sh = parse("#version 400\ndouble d;", &opts()).unwrap();
    assert!(normalize(&sh).contains("(q) double)"));
}

#[test]
fn directives_and_conditionals() {
    let src = "#version 150 core\n#extension GL_ARB_separate_shader_objects : require\n\
               #define A 1\n#define F(x, y) ((x) + (y))\n#define G (x)\n#define E\n#undef E\n\
               #moj_import <minecraft:fog.glsl>\n#moj_import \"rel.glsl\"\n#include <x.glsl>\n\
               #pragma optimize(on)\n#line 10\n#\n\
               #if defined(A) && A > 0\nuniform float u;\n#elif B\nuniform int u;\n#else\n#error no  config\n#endif\n\
               struct S {\n#ifdef X\n float a;\n#else\n int a;\n#endif\n};\n\
               void main() {\n  float x = 1.0;\n  #ifdef A\n  x += 1.0;\n  #ifndef B\n  x *= 2.0;\n  #endif\n  #endif\n  if (x > 0.) {\n#define LOCAL 3\n  x = LOCAL;\n  }\n}\n";
    let m = rt(src);
    let want = "#version 150 core\n#extension GL_ARB_separate_shader_objects:require\n#define A 1\n#define F(x,y) ((x)+(y))\n\
                #define G (x)\n#define E\n#undef E\n#moj_import<minecraft:fog.glsl>\n#moj_import\"rel.glsl\"\n#include<x.glsl>\n\
                #pragma optimize(on)\n#line 10\n#if defined(A)&&A>0\nuniform float u;\n#elif B\nuniform int u;\n#else\n#error no config\n#endif\n\
                struct S{\n#ifdef X\nfloat a;\n#else\nint a;\n#endif\n};void main(){float x=1.;\n#ifdef A\nx+=1.;\n#ifndef B\nx*=2.;\n#endif\n#endif\n\
                if(x>0.){\n#define LOCAL 3\nx=LOCAL;}}\n";
    assert_eq!(m, want);
    // The function-like / object-like distinction survives.
    let sh = parse(src, &opts()).unwrap();
    let n = normalize(&sh);
    assert!(n.contains("(#define F (x y) ["), "{n}");
    assert!(n.contains("(#define G [\"(\" \"x\" \")\"])"), "{n}");
}

#[test]
fn raw_branch_fallback() {
    let src = "#if 0\nThis isn't GLSL; it's prose { with unbalanced braces\n#elif 1\nfloat ok;\n#endif\nvoid main(){}\n";
    let sh = parse(src, &opts()).unwrap();
    assert_eq!(sh.warnings.len(), 1, "{:?}", sh.warnings);
    assert_eq!(sh.warnings[0].code, "raw-branch");
    let m = rt(src);
    assert!(m.starts_with("#if 0\nThis isn't GLSL;it's prose{with unbalanced braces\n#elif 1\nfloat ok;\n#endif\n"), "{m}");
}

#[test]
fn line_continuations() {
    let m = rt("#define LONG 1 + \\\n 2\nfloat x = LO\\\nNG;\n");
    assert_eq!(m, "#define LONG 1+2\nfloat x=LONG;\n");
}

#[test]
fn comments_removed() {
    let m = rt("/* header */\n#version 150 // trailing\n// line\nfloat /* inline */ x = 1.0; /* multi\nline */\n");
    assert_eq!(m, "#version 150\nfloat x=1.;\n");
}

#[test]
fn version_is_alone_on_first_line() {
    let m = rt("#version 330\nuniform float a;\nvoid main(){}\n");
    assert!(m.starts_with("#version 330\n"));
}

#[test]
fn line_macro_preserves_lines() {
    let src = "#version 150\n\n\nint x = __LINE__;\n\nvoid main() {\n  int y =\n   __LINE__;\n}\n";
    let m = rt(src);
    let line_of = |s: &str, pat: &str| s[..s.find(pat).unwrap()].matches('\n').count() + 1;
    assert_eq!(line_of(&m, "int x"), 4);
    let first = m.find("__LINE__").unwrap();
    let second = m[first + 1..].find("__LINE__").unwrap() + first + 1;
    assert_eq!(m[..second].matches('\n').count() + 1, 8, "{m}");
}

#[test]
fn dangling_else_is_never_rebound() {
    // Parsed input binds `else` to the nearest `if`.
    assert_eq!(min_body("if (a) if (b) x; else y;"), "if(a)if(b)x;else y;");
    // A constructed AST with the else on the outer if must get braces.
    let src = "void f(){if(a){if(b)x;}else y;}";
    let mut sh = parse(src, &opts()).unwrap();
    use mcglsl::ast::*;
    if let ExternalItem::Function(f) = &mut sh.items[0] {
        if let StmtKind::If { then, .. } = &mut f.body.stmts[0].kind {
            if let StmtKind::Block(b) = &then.kind {
                let inner = b.stmts[0].clone();
                **then = inner;
            }
        }
    }
    let out = print(&sh, PrintStyle::Minified);
    assert_eq!(out, "void f(){if(a){if(b)x;}else y;}\n");
}

#[test]
fn pretty_output_is_readable() {
    let src = "#version 150\nuniform float t;\nfloat f(float x){if(x>0.0){return x*2.0;}else return -x;}\nvoid main(){\n#ifdef A\nfloat y=f(t);\n#endif\nfor(int i=0;i<3;i++)y+=1.0;}\n";
    let sh = parse(src, &opts()).unwrap();
    let p = print(&sh, PrintStyle::Pretty);
    let want = "#version 150\nuniform float t;\n\nfloat f(float x) {\n    if (x > 0.0) {\n        return x * 2.0;\n    } else\n        return -x;\n}\n\nvoid main() {\n    #ifdef A\n    float y = f(t);\n    #endif\n    for (int i = 0; i < 3; i++)\n        y += 1.0;\n}\n";
    assert_eq!(p, want);
    rt(src);
}

#[test]
fn deep_nesting_is_rejected_not_crashing() {
    let deep = format!("float x = {}1{};", "(".repeat(50000), ")".repeat(50000));
    let r = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || parse(&deep, &opts()).is_err())
        .unwrap()
        .join()
        .unwrap();
    assert!(r);
    let long = format!("float x = 1{};", "+1".repeat(5000));
    assert!(parse(&long, &opts()).is_err());
    let unclosed = format!("void main(){{{}", "{".repeat(100000));
    assert!(parse(&unclosed, &opts()).is_err());
    let conds = format!("{}{}", "#ifdef A\n".repeat(20000), "#endif\n".repeat(20000));
    let _ = parse(&conds, &opts()); // must not crash; inner levels become raw branches
}

#[test]
fn deep_but_legal_nesting_works_on_small_stacks() {
    // 400 nested parentheses, 300 nested blocks, a 900-long else-if chain, a 3000-term sum.
    let src = format!(
        "void main(){{float x = {}1{};{}{}if(a)b;{}float s=1{};}}",
        "(".repeat(400),
        ")".repeat(400),
        "if(a){".repeat(300),
        "}".repeat(300),
        "else if(a)b;".repeat(900),
        "+1".repeat(3000)
    );
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            rt(&src);
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn directive_numbers() {
    // Directive numbers keep their spelling (respelling was measured and rejected).
    let m = rt("#define P (0.60)\n#define H 0x10\n#define CAT(a) a##0.50\n#if X > 0x10\n#elif Y == 010\n#endif\n#line 010\n");
    assert_eq!(m, "#define P (0.60)\n#define H 0x10\n#define CAT(a) a##0.50\n#if X>0x10\n#elif Y==010\n#endif\n#line 010\n");
}

#[test]
fn stage_files_need_no_trailing_newline() {
    let o = ParseOptions::for_path("a.fsh");
    let sh = parse("#version 150\nvoid main(){}\n", &o).unwrap();
    assert_eq!(print(&sh, PrintStyle::Minified), "#version 150\nvoid main(){}");
    // ... unless they end with a directive
    let sh = parse("#version 150\nvoid main(){}\n#define X\n", &o).unwrap();
    assert_eq!(print(&sh, PrintStyle::Minified), "#version 150\nvoid main(){}\n#define X\n");
    // Include files always keep it.
    let sh = parse("void f(){}", &ParseOptions::for_path("a.glsl")).unwrap();
    assert_eq!(print(&sh, PrintStyle::Minified), "void f(){}\n");
}

#[test]
fn extension_and_macro_qualifiers() {
    let m = rt("#version 460\n#define PREC highp\nPREC vec4 a;\nlayout(binding = 0, r32ui) workgroupcoherent uniform uimage2D img;\n\
                pervertexEXT in vec3 bary[3];\nnontemporal buffer B { float x; };\nlayout(heap_offset = 4) resourceheap Heap { int y; };\n\
                struct S { perprimitiveNV float q; };\nvoid f(MYQUAL float p) { nonuniformEXT vec4 v; PREC float z = 1.0Lf; }\n");
    assert!(m.contains("PREC vec4 a;"), "{m}");
    assert!(m.contains("layout(binding=0,r32ui)workgroupcoherent uniform uimage2D img;"), "{m}");
    assert!(m.contains("pervertexEXT in vec3 bary[3];nontemporal buffer B{float x;};layout(heap_offset=4)resourceheap Heap{int y;};"), "{m}");
    assert!(m.contains("void f(MYQUAL float p){nonuniformEXT vec4 v;PREC float z=1.lf;}"), "{m}");
    let sh = parse("Foo bar;\nFoo baz(Foo x);\n", &opts()).unwrap();
    assert!(normalize(&sh).contains("(named Foo)"), "plain user types still parse as types");
}

#[test]
fn preprocessor_observable_parentheses_and_literal_tokens() {
    let source = "#define M(x) x*x\n#define T 1+2\nfloat f(){return M((3.+4.))+2*(T);}";
    let output = rt(source);
    assert!(output.contains("M((3.+4.))+2*(T)"), "{output}");
    let a = parse(source, &opts()).unwrap();
    let b = parse(&source.replace("M((3.+4.))", "M(3.+4.)"), &opts()).unwrap();
    assert_ne!(normalize(&a), normalize(&b));
    assert!(rt("#define P(a,b) a##b\nint x=P(i,0x10);").contains("P(i,0x10)"));
}

#[test]
fn extreme_literal_spellings() {
    let mantissa = "123456789".repeat(20_000);
    let source = format!("float x=.{mantissa};float y=1e1000000001;");
    assert_eq!(rt(&source).trim_end(), source);
}

#[test]
fn directive_strings_preserve_contents() {
    let src = r#"#define MESSAGE "macro:  %d // literal /* comment */ \"x\""
#pragma info("repeat  spaces // quoted")
"#;
    assert_eq!(rt(src), src);
}

#[test]
fn macro_blocks_in_includes_roundtrip_and_reject_in_stages() {
    let src = r#"// config fragment
TEXT_EFFECT_WITH_SHADOW(rgb(0xF8F858)) {
    apply_wavy();
    apply_color(rgb(80, 255, 80));
}
TEXT_EFFECT((a + b), 0.5) {
    apply_rainbow();
}
EMPTY_MACRO() {}
"#;
    let inc = ParseOptions::for_path("shaders/include/_config.glsl");
    let sh = parse(src, &inc).unwrap();
    let min = print(&sh, PrintStyle::Minified);
    let pretty = print(&sh, PrintStyle::Pretty);
    assert_eq!(
        min,
        "TEXT_EFFECT_WITH_SHADOW(rgb(0xF8F858)){apply_wavy();apply_color(rgb(80,255,80));}TEXT_EFFECT((a+b),0.5){apply_rainbow();}EMPTY_MACRO(){}\n"
    );
    let sh_min = parse(&min, &inc).unwrap();
    let sh_pretty = parse(&pretty, &inc).unwrap();
    assert_eq!(normalize(&sh), normalize(&sh_min));
    assert_eq!(normalize(&sh), normalize(&sh_pretty));
    assert_eq!(print(&sh_min, PrintStyle::Minified), min);
    assert_eq!(print(&sh_pretty, PrintStyle::Pretty), pretty);

    // Stages must still reject return-type-less `ident(...) { ... }`.
    let stage = ParseOptions::for_path("shaders/core/text.vsh");
    assert!(parse(src, &stage).is_err());
}
