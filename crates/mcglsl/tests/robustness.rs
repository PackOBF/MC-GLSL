//! Targeted regressions for adversarial sizes and preprocessing graphs.

use mcglsl::resolve::{expand_imports, ExpandOptions, ImportStyle};
use mcglsl::{parse, MemoryResolver, ParseOptions};

const ROOT: &str = "minecraft:shaders/core/test.fsh";

#[test]
fn lexer_bounds_source_and_directive_tokens() {
    let huge = "\n".repeat(4 * 1024 * 1024 + 1);
    let diagnostics = parse(&huge, &ParseOptions::for_path(ROOT)).unwrap_err();
    assert_eq!(diagnostics.0[0].code, "source-size-limit");
    assert_eq!(
        diagnostics.0[0].location.as_ref().unwrap().path.as_deref(),
        Some(ROOT)
    );

    for source in [
        ";".repeat(100_001),
        format!("#define MANY {}", "+ ".repeat(100_001)),
    ] {
        let diagnostics = mcglsl::lexer::lex(&source).diagnostics;
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "token-count-limit");
    }
}

#[test]
fn long_identifiers_and_literals_round_trip() {
    let id = "a".repeat(70_000);
    let fraction = format!("0.{}1", "0".repeat(70_000));
    let source = format!("void main(){{float {id}={fraction};}}");
    let opts = ParseOptions::for_path(ROOT);
    let original = parse(&source, &opts).unwrap();
    for style in [mcglsl::PrintStyle::Pretty, mcglsl::PrintStyle::Minified] {
        let printed = mcglsl::print(&original, style);
        let reparsed = parse(&printed, &opts).unwrap();
        assert_eq!(mcglsl::normalize(&original), mcglsl::normalize(&reparsed));
        assert_eq!(printed, mcglsl::print(&reparsed, style));
    }
}

#[test]
fn nested_glsl_is_rejected_with_a_diagnostic() {
    let source = format!(
        "void main(){{float x={}0{};}}",
        "(".repeat(1_200),
        ")".repeat(1_200)
    );
    let diagnostics = parse(&source, &ParseOptions::for_path(ROOT)).unwrap_err();
    assert!(diagnostics.0.iter().any(|d| d.code == "nesting-too-deep"));
}

fn include_id(n: usize) -> String {
    format!("minecraft:shaders/include/node{n}.glsl")
}

fn depth_chain(count: usize, edge_count: usize) -> MemoryResolver {
    let mut resolver = MemoryResolver::new();
    for i in 0..count {
        let include = format!("#include <node{}.glsl>\n", i + 1);
        let text = if i + 1 < count {
            include.repeat(edge_count)
        } else {
            "// empty leaf".to_string()
        };
        resolver.insert(include_id(i), text);
    }
    resolver
}

#[test]
fn expand_imports_bounds_depth_breadth_and_bytes() {
    let src = "#include <node0.glsl>\nvoid main(){}";
    let mut opts = ExpandOptions::for_style(ImportStyle::Shaderc);
    opts.max_depth = usize::MAX;
    let deep = depth_chain(70, 1);
    assert_eq!(
        expand_imports(ROOT, src, &deep, &opts).unwrap_err().0[0].code,
        "include-depth"
    );

    let wide = depth_chain(20, 2);
    assert_eq!(
        expand_imports(ROOT, src, &wide, &opts).unwrap_err().0[0].code,
        "include-count-limit"
    );

    let mut large = MemoryResolver::new();
    large.insert(include_id(0), " ".repeat(3 * 1024 * 1024));
    let src = format!("#include <node0.glsl>\n{src}");
    assert_eq!(
        expand_imports(ROOT, &src, &large, &opts).unwrap_err().0[0].code,
        "include-size-limit"
    );
}

#[test]
fn import_cycles_terminate_in_both_dialects() {
    let mut resolver = MemoryResolver::new();
    let shaderc = ExpandOptions::for_style(ImportStyle::Shaderc);
    let self_include = "#include <node0.glsl>\n";
    resolver.insert(include_id(0), self_include);
    assert_eq!(
        expand_imports(ROOT, self_include, &resolver, &shaderc)
            .unwrap_err()
            .0[0]
            .code,
        "include-cycle"
    );

    resolver.insert(include_id(0), "#include <node1.glsl>\n");
    resolver.insert(include_id(1), self_include);
    assert_eq!(
        expand_imports(ROOT, self_include, &resolver, &shaderc)
            .unwrap_err()
            .0[0]
            .code,
        "include-cycle"
    );

    let legacy = ExpandOptions::for_style(ImportStyle::MojImport);
    resolver.insert(include_id(0), "#moj_import <node1.glsl>\n");
    resolver.insert(include_id(1), "#moj_import <node0.glsl>\n");
    let result = expand_imports(ROOT, "#moj_import <node0.glsl>\n", &resolver, &legacy).unwrap();
    assert_eq!(result.included, [include_id(0), include_id(1)]);
}

#[cfg(feature = "validation")]
fn validate(src: &str, resolver: &MemoryResolver) -> mcglsl::validate::ValidationResult {
    use mcglsl::validate::{validate_stage, StageSource, ValidationBackend, ValidationContext};
    let shader = parse(src, &ParseOptions::for_path(ROOT)).unwrap();
    let minecraft = mcglsl::McVersion(vec![26, 3]);
    let ctx = ValidationContext {
        name: "adversarial",
        minecraft: &minecraft,
        backend: ValidationBackend::Vulkan,
        defines: &[],
        resolver,
    };
    validate_stage(
        StageSource {
            id: ROOT,
            shader: &shader,
            source: src,
        },
        &ctx,
    )
}

#[cfg(feature = "validation")]
#[test]
fn validation_terminates_on_branching_includes_and_cycles() {
    let src = "#version 450\n#include <node0.glsl>\nvoid main(){}";
    let wide = validate(src, &depth_chain(35, 2));
    assert!(!wide.checked);
    assert!(wide
        .diagnostics
        .iter()
        .any(|d| d.message.contains("file count limit")));

    let mut resolver = MemoryResolver::new();
    resolver.insert(include_id(0), "#include <node0.glsl>\n");
    let cycle = validate(src, &resolver);
    assert!(!cycle.checked);
    assert!(cycle.diagnostics.iter().any(|d| d.code == "include-depth"));

    // A repeated file is legal as long as the active guard prevents recursion.
    resolver.insert(
        include_id(0),
        "#ifndef GUARD\n#define GUARD\n#include <node0.glsl>\n#endif\n",
    );
    let guarded = validate(src, &resolver);
    assert!(guarded.checked && !guarded.has_errors(), "{guarded:?}");
}

#[cfg(feature = "validation")]
#[test]
fn validation_bounds_macro_work_and_conditional_nesting() {
    let resolver = MemoryResolver::new();
    let mut bomb = "#version 450\n".to_string();
    for n in 0..35 {
        bomb.push_str(&format!("#define A{n} A{next} A{next}\n", next = n + 1));
    }
    bomb.push_str("#define A35 1\n#if A0\n#endif\nvoid main(){}\n");
    let d = validate(&bomb, &resolver);
    assert!(!d.checked);
    assert!(d
        .diagnostics
        .iter()
        .any(|d| d.message.contains("macro expansion exceeds")));

    let deeply_nested_args = format!(
        "#version 450\n#define F(x) x\n#if {}1{}\n#endif\nvoid main(){{}}",
        "F(".repeat(150),
        ")".repeat(150)
    );
    let d = validate(&deeply_nested_args, &resolver);
    assert!(!d.checked);
    assert!(d
        .diagnostics
        .iter()
        .any(|d| d.message.contains("argument nesting")));

    let deeply_nested_condition = format!(
        "#version 450\n#if {}1{}\n#endif\nvoid main(){{}}",
        "(".repeat(2_000),
        ")".repeat(2_000)
    );
    let d = validate(&deeply_nested_condition, &resolver);
    assert!(!d.checked);
    assert!(d
        .diagnostics
        .iter()
        .any(|d| d.message.contains("`#if` nesting")));
}
