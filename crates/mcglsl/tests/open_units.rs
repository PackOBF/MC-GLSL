//! Pack stages layered over vanilla includes ("open" translation units):
//! the imported files keep every name, while symbols private to the stage
//! are renamed and rewritten (regression: such stages used to be printed
//! minified only, with every name preserved).

use mcglsl::obfuscate::{ObfuscateOptions, Profile};
use mcglsl::pack::{process_overrides, PackOptions, PackShader, Vanilla};
use mcglsl::{parse, Externals, McVersion, ParseOptions, PrintStyle};

const LIB: &str = "minecraft:shaders/include/lib.glsl";
const STAGE: &str = "minecraft:shaders/core/custom.fsh";

/// An include whose macros reference `color` (a common local spelling) and
/// `userHook` (a function the importing stage must define).
const LIB_SRC: &str = "#version 150
#define TINT(c) ((c) * tintScale * color)
#define CALL_HOOK userHook()
uniform float tintScale;
vec4 shade(vec4 color) { return color * 0.5; }
";

fn run(stage: &str) -> (String, Vec<(String, String)>) {
    let mc: McVersion = "1.21.4".parse().unwrap();
    let vanilla = Vanilla::Sources(vec![PackShader::parse(LIB, LIB_SRC)]);
    let opts = PackOptions {
        minecraft: Some(mc),
        has_overlays: false,
        style: PrintStyle::Minified,
        obfuscate: Some(ObfuscateOptions::for_profile(Profile::Aggressive)),
        cost: None,
    };
    let result = process_overrides(&[PackShader::parse(STAGE, stage)], &vanilla, &Externals::default(), &opts);
    let file = result.files.iter().find(|f| f.id == STAGE).unwrap();
    assert!(file.kept.is_empty(), "{:?}", file.kept);
    let out = file.output.clone().unwrap();
    parse(&out, &ParseOptions::for_path("shaders/core/custom.fsh")).unwrap_or_else(|e| panic!("{e}\n{out}"));
    (out, result.stats.rename_map)
}

fn renamed(map: &[(String, String)], name: &str) -> bool {
    map.iter().any(|(old, _)| old == name)
}

#[test]
fn stage_private_symbols_are_renamed() {
    let (out, map) = run("#version 150
#moj_import <minecraft:lib.glsl>
uniform sampler2D Sampler0;
in vec2 texCoord0;
out vec4 fragColor;
vec4 helperFunction(vec4 inputValue) { return shade(inputValue) + inputValue; }
void main() {
    vec4 sampledColor = texture(Sampler0, texCoord0);
    vec4 color = helperFunction(sampledColor);
    fragColor = color * tintScale;
}
");
    for name in ["helperFunction", "inputValue", "sampledColor"] {
        assert!(renamed(&map, name) && !out.contains(name), "{name} kept:\n{out}");
    }
    // No macro of the include is used, so `color` cannot be captured.
    assert!(renamed(&map, "color"), "{map:?}");
    // Include symbols and the interface keep their names; the import stays.
    for name in ["shade(", "tintScale", "Sampler0", "texCoord0", "fragColor", "lib.glsl"] {
        assert!(out.contains(name), "{name} missing:\n{out}");
    }
}

#[test]
fn spellings_an_imported_macro_may_capture_are_kept() {
    let (out, map) = run("#version 150
#moj_import <minecraft:lib.glsl>
out vec4 fragColor;
float userHook() { return 2.0; }
float helperFunction() { return CALL_HOOK; }
void main() {
    vec4 color = vec4(helperFunction());
    vec4 otherValue = TINT(color);
    fragColor = otherValue + color;
}
");
    // `TINT` names `color`; `CALL_HOOK` calls `userHook`.
    assert!(!renamed(&map, "color") && out.contains("color"), "{out}");
    assert!(!renamed(&map, "userHook") && out.contains("float userHook("), "{out}");
    assert!(out.contains("TINT(") && out.contains("CALL_HOOK"), "{out}");
    // Spellings the include never uses are still private.
    assert!(renamed(&map, "helperFunction") && renamed(&map, "otherValue"), "{map:?}");
}

#[test]
fn stage_private_macros_are_renamed() {
    let (out, map) = run("#version 150
#define tintScale 2.0
#moj_import <minecraft:lib.glsl>
#define LONG_STATEMENT_MACRO() { fragColor = vec4(1.0); }
#define LONG_EXPRESSION_MACRO(v) ((v) * 2.0)
out vec4 fragColor;
void main() {
    LONG_STATEMENT_MACRO();
    fragColor *= LONG_EXPRESSION_MACRO(fragColor.x);
}
");
    for name in ["LONG_STATEMENT_MACRO", "LONG_EXPRESSION_MACRO"] {
        assert!(renamed(&map, name) && !out.contains(name), "{name} kept:\n{out}");
    }
    // The include reads `tintScale`: that macro is part of its interface.
    assert!(!renamed(&map, "tintScale") && out.contains("#define tintScale"), "{out}");
}

#[test]
fn open_include_minifies_conservatively_with_macro_guards() {
    let mc: McVersion = "1.21.4".parse().unwrap();
    let inc_id = "minecraft:shaders/include/custom.glsl";
    let inc_src = "#version 150
// comment removed
float computeValue(float inputVal) {
    float scaled = (EXTERNAL_MACRO) * 2.0 + CALL_MACRO(0.5);
    return scaled + inputVal;
}
";
    let opts = PackOptions {
        minecraft: Some(mc),
        has_overlays: false,
        style: PrintStyle::Minified,
        obfuscate: Some(ObfuscateOptions::for_profile(Profile::Aggressive)),
        cost: None,
    };
    let result = process_overrides(&[PackShader::parse(inc_id, inc_src)], &Vanilla::None("test".into()), &Externals::default(), &opts);
    let file = result.files.iter().find(|f| f.id == inc_id).unwrap();
    assert!(file.kept.is_empty(), "{:?}", file.kept);
    let out = file.output.as_ref().unwrap();
    assert!(out.len() < inc_src.len() && out.ends_with('\n'), "{out}");
    // All symbols, #version, parens around unknown macros, and call-arg literals are preserved.
    for keep in ["#version 150", "computeValue", "inputVal", "scaled", "(EXTERNAL_MACRO)", "CALL_MACRO(0.5)"] {
        assert!(out.contains(keep), "missing `{keep}` in:\n{out}");
    }
    parse(out, &ParseOptions::for_path("shaders/include/custom.glsl")).unwrap();
}

#[test]
fn macro_block_include_minifies_and_protects_importers() {
    let mc: McVersion = "1.21.4".parse().unwrap();
    let cfg_id = "minecraft:shaders/include/_config.glsl";
    let cfg_src = "// Statement-level macro DSL\nTEXT_EFFECT(rgb(0xF8F858)) {\n    apply_shake();\n    apply_color(rgb(255, 80, 80));\n}\n";
    let utils_id = "minecraft:shaders/include/utils.glsl";
    let utils_src = "#define TEXT_EFFECT(C) if (check(C))\nvoid apply_shake() {}\nvoid runEffects() {\n#moj_import <minecraft:_config.glsl>\n}\n";
    let stage_id = "minecraft:shaders/core/text.vsh";
    let stage_src = "#version 150\n#moj_import <minecraft:utils.glsl>\nin vec3 Position;\nvoid main() {\n    vec4 localVertex = vec4(Position, 1.0);\n    gl_Position = localVertex;\n    runEffects();\n}\n";
    let opts = PackOptions {
        minecraft: Some(mc),
        has_overlays: false,
        style: PrintStyle::Minified,
        obfuscate: Some(ObfuscateOptions::for_profile(Profile::Balanced)),
        cost: None,
    };
    let pack = vec![
        PackShader::parse(cfg_id, cfg_src),
        PackShader::parse(utils_id, utils_src),
        PackShader::parse(stage_id, stage_src),
    ];
    let result = process_overrides(&pack, &Vanilla::None("test".into()), &Externals::default(), &opts);
    assert!(result.failed.is_empty(), "{:?}", result.failed);
    // _config.glsl parses as MacroBlock and minifies conservatively with hex literal preserved.
    let cfg = result.files.iter().find(|f| f.id == cfg_id).unwrap();
    assert!(cfg.kept.is_empty(), "{:?}", cfg.kept);
    let cfg_out = cfg.output.as_ref().unwrap();
    assert_eq!(cfg_out, "TEXT_EFFECT(rgb(0xF8F858)){apply_shake();apply_color(rgb(255,80,80));}\n");
    // utils.glsl is minified conservatively.
    let utils = result.files.iter().find(|f| f.id == utils_id).unwrap();
    assert!(utils.kept.is_empty(), "{:?}", utils.kept);
    assert!(utils.output.as_ref().unwrap().contains("runEffects"));
    // text.vsh resolves through _config.glsl and obfuscates its private local.
    let stage = result.files.iter().find(|f| f.id == stage_id).unwrap();
    assert!(stage.kept.is_empty(), "{:?}", stage.kept);
    let out = stage.output.as_ref().unwrap();
    assert!(!out.contains("localVertex") && out.contains("runEffects()"), "{out}");
    parse(out, &ParseOptions::for_path("shaders/core/text.vsh")).unwrap();
}

#[test]
fn unparsed_statement_fragment_include_does_not_block_importing_stage() {
    let mc: McVersion = "1.21.4".parse().unwrap();
    let cfg_id = "minecraft:shaders/include/_fragment.glsl";
    let cfg_src = "// Standalone statement fragment (not valid top-level GLSL)\nif (flag) {\n    apply_shake();\n}\n";
    let utils_id = "minecraft:shaders/include/utils.glsl";
    let utils_src = "void apply_shake() {}\nvoid runEffects(bool flag) {\n#moj_import <minecraft:_fragment.glsl>\n}\n";
    let stage_id = "minecraft:shaders/core/text.vsh";
    let stage_src = "#version 150\n#moj_import <minecraft:utils.glsl>\nin vec3 Position;\nvoid main() {\n    vec4 localVertex = vec4(Position, 1.0);\n    gl_Position = localVertex;\n    runEffects(true);\n}\n";
    let opts = PackOptions {
        minecraft: Some(mc),
        has_overlays: false,
        style: PrintStyle::Minified,
        obfuscate: Some(ObfuscateOptions::for_profile(Profile::Balanced)),
        cost: None,
    };
    let pack = vec![
        PackShader::parse(cfg_id, cfg_src),
        PackShader::parse(utils_id, utils_src),
        PackShader::parse(stage_id, stage_src),
    ];
    let result = process_overrides(&pack, &Vanilla::None("test".into()), &Externals::default(), &opts);
    // _fragment.glsl is still reported as failed and kept unchanged.
    assert_eq!(result.failed.len(), 1);
    assert_eq!(result.failed[0].0, cfg_id);
    assert!(result.files.iter().find(|f| f.id == cfg_id).unwrap().output.is_none());
    // utils.glsl is minified conservatively.
    let utils = result.files.iter().find(|f| f.id == utils_id).unwrap();
    assert!(utils.kept.is_empty(), "{:?}", utils.kept);
    assert!(utils.output.as_ref().unwrap().contains("runEffects"));
    // text.vsh resolves through the _fragment.glsl stub and obfuscates its private local.
    let stage = result.files.iter().find(|f| f.id == stage_id).unwrap();
    assert!(stage.kept.is_empty(), "{:?}", stage.kept);
    let out = stage.output.as_ref().unwrap();
    assert!(!out.contains("localVertex") && out.contains("runEffects(true)"), "{out}");
    parse(out, &ParseOptions::for_path("shaders/core/text.vsh")).unwrap();
}

#[test]
fn unparsed_include_with_opaque_preprocessing_still_keeps_importers() {
    let mc: McVersion = "1.21.4".parse().unwrap();
    let cfg_id = "minecraft:shaders/include/_opaque.glsl";
    let cfg_src = "#define STR(x) #x\nif (flag) { apply(); }\n";
    let stage_id = "minecraft:shaders/core/text.vsh";
    let stage_src = "#version 150\n#moj_import <minecraft:_opaque.glsl>\nvoid main() { gl_Position = vec4(1.0); }\n";
    let opts = PackOptions {
        minecraft: Some(mc),
        has_overlays: false,
        style: PrintStyle::Minified,
        obfuscate: Some(ObfuscateOptions::for_profile(Profile::Balanced)),
        cost: None,
    };
    let pack = vec![PackShader::parse(cfg_id, cfg_src), PackShader::parse(stage_id, stage_src)];
    let result = process_overrides(&pack, &Vanilla::None("test".into()), &Externals::default(), &opts);
    let stage = result.files.iter().find(|f| f.id == stage_id).unwrap();
    assert!(stage.output.is_none());
    assert!(stage.kept.iter().any(|k| k.contains("preprocessing that cannot be modeled")), "{:?}", stage.kept);
}

#[test]
fn mismatched_import_dialect_stage_minifies_without_obfuscating() {
    let mc: McVersion = "26.3".parse().unwrap();
    let stage_id = "minecraft:shaders/core/rendertype_text.fsh";
    let stage_src = "#version 150\n#moj_import <minecraft:fog.glsl>\nout vec4 fragColor;\nvoid main() {\n    float localAlpha = (EXT_M) * 1.0;\n    fragColor = vec4(localAlpha);\n}\n";
    let opts = PackOptions {
        minecraft: Some(mc),
        has_overlays: false,
        style: PrintStyle::Minified,
        obfuscate: Some(ObfuscateOptions::for_profile(Profile::Aggressive)),
        cost: None,
    };
    let result = process_overrides(&[PackShader::parse(stage_id, stage_src)], &Vanilla::None("test".into()), &Externals::default(), &opts);
    let stage = result.files.iter().find(|f| f.id == stage_id).unwrap();
    assert!(stage.kept.is_empty(), "{:?}", stage.kept);
    let out = stage.output.as_ref().unwrap();
    // Minified (not obfuscated): keeps localAlpha, #moj_import, and macro parens.
    assert!(out.len() < stage_src.len(), "{out}");
    assert!(out.contains("localAlpha") && out.contains("#moj_import<minecraft:fog.glsl>") && out.contains("(EXT_M)"), "{out}");
    parse(out, &ParseOptions::for_path("shaders/core/rendertype_text.fsh")).unwrap();
}
