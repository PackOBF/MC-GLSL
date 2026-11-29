//! Syntax error diagnostics, and parsing independence from semantics.

use mcglsl::{parse, Category, ParseOptions, Severity, SourceKind};

fn opts() -> ParseOptions {
    ParseOptions { path: Some("t.fsh".into()), kind: SourceKind::Include, ..Default::default() }
}

/// (line, column, category, code) of the first error.
fn first_err(src: &str) -> (u32, u32, Category, &'static str) {
    let d = parse(src, &opts()).expect_err("expected a parse error");
    let e = d.0.iter().find(|d| d.severity == Severity::Error).unwrap();
    let l = e.location.as_ref().unwrap();
    assert_eq!(l.path.as_deref(), Some("t.fsh"));
    (l.line, l.column, e.category, e.code)
}

#[test]
fn syntax_error_positions() {
    use Category::*;
    type Case<'a> = (&'a str, (u32, u32, Category, &'a str));
    let cases: &[Case] = &[
        ("void main() { x = ; }", (1, 19, Syntactic, "unexpected-token")),
        ("void main() {\n  x = 1\n}", (3, 1, Syntactic, "unexpected-token")),
        ("void main() {", (1, 14, Syntactic, "unexpected-eof")),
        ("float x = 08;", (1, 11, Lexical, "invalid-number")),
        ("float x = 1.0ff;", (1, 11, Lexical, "invalid-number")),
        ("float x = @;", (1, 11, Lexical, "invalid-character")),
        ("float x; /* never closed", (1, 10, Lexical, "unterminated-comment")),
        ("#endif\n", (1, 1, Preprocessing, "unmatched-directive")),
        ("#ifdef A\nfloat x;\n", (1, 1, Preprocessing, "unterminated-conditional")),
        ("#ifdef A\n#else\n#else\n#endif\n", (3, 1, Preprocessing, "directive-after-else")),
        ("#ifdef\n#endif\n", (1, 1, Preprocessing, "expected-macro-name")),
        ("#if\n#endif\n", (1, 1, Preprocessing, "missing-condition")),
        ("#ifdef A\n#else junk\n#endif\n", (2, 7, Preprocessing, "extra-tokens")),
        ("#define 1 2\n", (1, 9, Preprocessing, "expected-macro-name")),
        ("#version\n", (1, 1, Preprocessing, "bad-version")),
        ("#extension GL_foo\n", (1, 1, Preprocessing, "bad-extension")),
        ("void f() { a + b = c; }", (1, 18, Syntactic, "assign-to-non-unary")),
        ("void f() { if (a) else b; }", (1, 19, Syntactic, "unexpected-token")),
        ("void f() { float x = 1.0\n#ifdef A\n+ 1.0\n#endif\n; }", (2, 1, Unsupported, "directive-in-construct")),
        ("struct { float a } s;", (1, 18, Syntactic, "unexpected-token")),
        ("uniform float;x", (1, 16, Syntactic, "unexpected-eof")),
    ];
    for (src, want) in cases {
        let got = first_err(src);
        assert_eq!(&got, want, "source: {src:?}");
    }
}

#[test]
fn multiple_errors_are_reported() {
    let d = parse("float a = ;\nfloat b;\nint c = );\nvoid main(){}\n", &opts()).unwrap_err();
    let lines: Vec<u32> = d.0.iter().filter(|d| d.is_error()).map(|d| d.location.as_ref().unwrap().line).collect();
    assert_eq!(lines, vec![1, 3]);
}

#[test]
fn error_display_has_location() {
    let d = parse("void main() { x = ; }", &opts()).unwrap_err();
    let s = d.to_string();
    assert!(s.starts_with("t.fsh:1:19: error [syntactic/unexpected-token]"), "{s}");
}

#[test]
fn semantically_invalid_shaders_parse() {
    // Every one of these is rejected by a GLSL compiler but is syntactically valid.
    let cases = [
        "void main() { undeclared_function(1); }",
        "void main() { int x = vec4(1.0); }",
        "void main() { break; }",
        "void main() { continue; }",
        "float f() { }",
        "void f() { return 1.0; }",
        "void main() { float x; float x; }",
        "uniform UnknownType u;",
        "void main() { 1 = 2; }",
        "void main() { case 3: ; }",
        "layout(nonsense = 3) in vec4 v;",
        "void main() { x.yzwq = vec5(1); }",
        "#version 999\nvoid main(){}",
        "#extension GL_does_not_exist : require\n",
        "void f(int a, int a) {}",
        "Foo bar(Baz q) { return q; }",
        "const float c = sin;",
        "invariant notDeclared;",
        "#pragma whatever you like\n#error this is not evaluated by the parser\n",
    ];
    for c in cases {
        if let Err(d) = parse(c, &opts()) {
            panic!("{c:?} should parse:\n{d}");
        }
    }
}

#[test]
fn unknown_directive_preserved() {
    let sh = parse("#foo bar  baz\nfloat x;\n", &opts()).unwrap();
    assert!(mcglsl::normalize(&sh).contains("(#foo \"bar baz\")"));
}

#[cfg(feature = "validation")]
mod validation {
    use super::*;
    use mcglsl::{validate, ValidationOptions};

    fn codes(src: &str, stage: mcglsl::ShaderStage, undeclared: bool) -> Vec<&'static str> {
        let o = ParseOptions { kind: SourceKind::Stage(stage), ..Default::default() };
        let sh = parse(src, &o).unwrap();
        let v = ValidationOptions { check_undeclared: undeclared, ..Default::default() };
        validate(&sh, &v).iter().map(|d| {
            assert_eq!(d.category, Category::Semantic);
            d.code
        }).collect()
    }

    #[test]
    fn checks() {
        use mcglsl::ShaderStage::*;
        assert_eq!(codes("void main() { break; }", Fragment, false), vec!["break-outside-loop"]);
        assert_eq!(codes("void main() { for(;;) break; while(true){continue;} switch(1){case 1: break;} }", Fragment, false), Vec::<&str>::new());
        assert_eq!(codes("void main() { continue; }", Fragment, false), vec!["continue-outside-loop"]);
        assert_eq!(codes("void main() { case 1: ; }", Fragment, false), vec!["case-outside-switch"]);
        assert_eq!(codes("void main() { discard; }", Vertex, false), vec!["discard-outside-fragment"]);
        assert_eq!(codes("void main() { discard; }", Fragment, false), Vec::<&str>::new());
        assert_eq!(codes("void f() { return 1.0; }", Fragment, false), vec!["return-value-in-void"]);
        assert_eq!(codes("float f() { return; }", Fragment, false), vec!["missing-return-value"]);
        assert_eq!(codes("void f(int a, int a) {}", Fragment, false), vec!["duplicate-parameter"]);
        assert_eq!(codes("void main() { float y = undeclared_thing + sin(1.0); }", Fragment, true), vec!["undeclared-identifier"]);
        assert_eq!(
            codes("#define M 1\nuniform Blk { float member; };\nstruct S { float a; };\nfloat g(float p) { S s = S(p); return member + M + p + s.a + gl_FragCoord.x; }", Fragment, true),
            Vec::<&str>::new()
        );
    }

    #[test]
    fn parse_is_independent_of_validation() {
        // Parsing succeeds; validation is a separate explicit step that finds the error.
        let sh = parse("void main() { break; }", &opts()).unwrap();
        assert!(sh.warnings.is_empty());
        assert!(!validate(&sh, &ValidationOptions::default()).is_empty());
    }
}

#[test]
fn import_text_in_comments_warns() {
    let sh = parse("// #moj_import <fog.glsl>\n/* # include \"x\" */\n// moj_import alone is fine\nfloat x;\n", &opts()).unwrap();
    let codes: Vec<_> = sh.warnings.iter().map(|w| (w.code, w.category, w.location.as_ref().unwrap().line)).collect();
    assert_eq!(codes, vec![("directive-in-comment", Category::Minecraft, 1), ("directive-in-comment", Category::Minecraft, 2)]);
}

#[test]
fn byte_order_mark_is_ignored() {
    let sh = parse("\u{FEFF}#version 150\nfloat x;\n", &opts()).unwrap();
    assert_eq!(sh.warnings[0].code, "byte-order-mark");
    assert_eq!(mcglsl::print(&sh, mcglsl::PrintStyle::Minified), "#version 150\nfloat x;\n");
}
