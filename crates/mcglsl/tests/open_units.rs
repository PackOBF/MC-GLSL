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
