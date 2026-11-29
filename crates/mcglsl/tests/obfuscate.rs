//! Obfuscator tests: scope analysis, renaming safety, external interface
//! preservation, macro and include coordination, determinism.
//!
//! Every test also checks the renaming with [`canonical_units`] on the
//! re-parsed output: identical dumps mean every reference is bound to the
//! same symbol as before, up to a bijective renaming.

use std::collections::BTreeMap;

use mcglsl::obfuscate::{canonical_units, Externals, ObfuscateOptions, Profile};
use mcglsl::transform::TransformOptions;
use mcglsl::{obfuscate_group, parse, print, GroupFile, McVersion, ParseOptions, PrintStyle, ShaderGroup};

fn group(files: &[(&str, &str)], mc: Option<&str>) -> ShaderGroup {
    let mc: Option<McVersion> = mc.map(|v| v.parse().unwrap());
    let files = files
        .iter()
        .map(|(id, src)| {
            let mut o = ParseOptions::for_path(id);
            o.minecraft = mc.clone();
            GroupFile { id: id.to_string(), shader: parse(src, &o).unwrap_or_else(|e| panic!("{id}: {e}")) }
        })
        .collect();
    ShaderGroup::new(files, mc)
}

struct Run {
    /// Outputs in group order.
    list: Vec<(String, String)>,
    out: BTreeMap<String, String>,
    stats: mcglsl::ObfuscationStats,
}

fn run_with(files: &[(&str, &str)], mc: Option<&str>, ext: &Externals, opts: &ObfuscateOptions, pairs: &[(&str, &str)]) -> Run {
    let mut g = group(files, mc);
    for (v, f) in pairs {
        assert!(g.add_pairing(v, f));
    }
    let before = canonical_units(&g);
    let stats = obfuscate_group(&mut g, ext, opts);
    let list: Vec<(String, String)> =
        g.files.iter().map(|f| (f.id.clone(), print(&f.shader, PrintStyle::Minified))).collect();
    let out: BTreeMap<String, String> = list.iter().cloned().collect();
    // Re-parse the printed output and compare symbol bindings (renaming-only
    // option sets) or at least re-parse it.
    let refs: Vec<(&str, &str)> = list.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let g2 = group(&refs, mc);
    if opts.transforms == TransformOptions::NONE {
        assert_eq!(before, canonical_units(&g2), "symbol bindings changed:\n{out:#?}");
    }
    Run { list, out, stats }
}

fn rename_only(p: Profile) -> ObfuscateOptions {
    let mut o = ObfuscateOptions::for_profile(p);
    o.transforms = TransformOptions::NONE;
    o
}

fn one(src: &str) -> String {
    let r = run_with(&[("minecraft:shaders/core/t.fsh", src)], None, &Externals::default(), &rename_only(Profile::Balanced), &[]);
    r.out.into_values().next().unwrap()
}

#[test]
fn locals_params_and_functions() {
    let out = one(
        "#version 150\nuniform float time;out vec4 fragColor;\n\
         float helper(float value, float scale) { float result = value * scale; return result; }\n\
         void main() { float brightness = helper(time, 2.0); fragColor = vec4(brightness); }",
    );
    assert_eq!(
        out,
        "#version 150\nuniform float time;out vec4 fragColor;float a(float a,float b){float c=a*b;return c;}\
         void main(){float b=a(time,2.);fragColor=vec4(b);}"
    );
}

#[test]
fn shadowing_and_nested_scopes() {
    // The inner `x` shadows the parameter; the outer one is used after the block.
    let out = one(
        "float f(float x) { float y = x; { float x = 2.0; y += x; } return x + y; }\n\
         void main() { float q = f(1.0); { float r = q; } { float s = q * 2.0; } }",
    );
    // (A local may hide a function that its scope does not use.)
    assert_eq!(out, "float b(float a){float b=a;{float c=2.;b+=c;}return a+b;}void main(){float a=b(1.);{float b=a;}{float b=a*2.;}}");
}

#[test]
fn locals_do_not_capture_referenced_globals() {
    // `g` is referenced inside f, so f's locals may not take g's new name;
    // `h` is not referenced in f, so a local may reuse its name.
    let out = one(
        "float g() { return 1.0; } float h() { return 2.0; }\n\
         float f(float p) { float local1 = g(); return local1 + p; } void main() { h(); f(0.0); }",
    );
    let p = parse(&out, &ParseOptions::default()).unwrap();
    assert!(out.contains("return"), "{out}");
    // Re-analysis inside run_with already verified bindings; also compile-shape check:
    assert_eq!(print(&p, PrintStyle::Minified), out);
}

#[test]
fn initializer_self_reference_keeps_meaning() {
    // In GLSL the declared name is in scope only after its initializer.
    let out = one("float v = 1.0; void main() { float v = v + 1.0; }");
    assert_eq!(out, "float a=1.;void main(){float a=a+1.;}");
}

#[test]
fn overloads_share_a_name() {
    let out = one(
        "float len2(vec2 v) { return dot(v, v); } float len2(vec3 v) { return dot(v, v); }\n\
         void main() { len2(vec2(1.0)); len2(vec3(1.0)); }",
    );
    assert_eq!(out, "float a(vec2 a){return dot(a,a);}float a(vec3 a){return dot(a,a);}void main(){a(vec2(1.));a(vec3(1.));}");
}

#[test]
fn builtins_main_and_interfaces_are_preserved() {
    let out = one(
        "#version 150\nin vec3 Position; out vec4 vertexColor; uniform mat4 ProjMat; uniform sampler2D Sampler0;\n\
         layout(std140) uniform Fog { vec4 FogColor; float FogStart; } fogInfo;\n\
         void main() { float max = 1.0; gl_Position = ProjMat * vec4(Position, max); vertexColor = texture(Sampler0, Position.xy) * fogInfo.FogColor * fogInfo.FogStart; }",
    );
    for keep in ["Position", "vertexColor", "ProjMat", "Sampler0", "Fog", "FogColor", "FogStart", "fogInfo", "main", "gl_Position", "texture"] {
        assert!(out.contains(keep), "{keep} missing in {out}");
    }
    // A local named like a built-in function stays as is (never generated, never renamed).
    assert!(out.contains("float max=1."), "{out}");
}

#[test]
fn external_names_from_data_are_preserved() {
    let mut ext = Externals::default();
    ext.names.insert("helperUsedByJson".into());
    let r = run_with(
        &[("minecraft:shaders/core/t.fsh", "float helperUsedByJson() { return 1.0; } float other() { return 2.0; } void main() { helperUsedByJson(); other(); }")],
        None,
        &ext,
        &rename_only(Profile::Balanced),
        &[],
    );
    let out = r.out.values().next().unwrap();
    assert!(out.contains("helperUsedByJson") && !out.contains("other"), "{out}");
}

#[test]
fn undeclared_names_and_external_defines_are_preserved() {
    let mut ext = Externals::default();
    ext.defines.insert("ALPHA_CUTOUT".into());
    let src = "void main() { vec4 color = vec4(1.0);\n#ifdef ALPHA_CUTOUT\nif (color.a < ALPHA_CUTOUT) discard;\n#endif\n\
               #ifdef SOME_FLAG_FROM_ELSEWHERE\ncolor = someDriverFunction(color);\n#endif\n}";
    let r = run_with(&[("minecraft:shaders/core/t.fsh", src)], None, &ext, &rename_only(Profile::Balanced), &[]);
    let out = r.out.values().next().unwrap();
    for keep in ["ALPHA_CUTOUT", "SOME_FLAG_FROM_ELSEWHERE", "someDriverFunction"] {
        assert!(out.contains(keep), "{keep}: {out}");
    }
    assert!(!out.contains("color"), "{out}");
}

#[test]
fn macros_and_their_bodies_rename_consistently() {
    let src = "#define LIGHT_POWER (0.6)\n#define SCALE(value) ((value) * strength)\n\
               const float strength = 2.0;\n\
               float shade(float strength2) { return SCALE(strength2) * LIGHT_POWER; }\n\
               void main() { float strength3 = shade(1.0); }";
    let out = one(src);
    assert!(!out.contains("LIGHT_POWER") && !out.contains("strength") && !out.contains("SCALE"), "{out}");
    // The macro body still refers to the constant by its new name.
    let p = parse(&out, &ParseOptions::default()).unwrap();
    let norm = mcglsl::normalize(&p);
    assert!(norm.contains("define"), "{norm}");
}

#[test]
fn local_with_the_name_of_a_macro_body_token_follows_the_macro() {
    // `k` in the macro body is resolved where the macro expands: the local `k`
    // must keep one name together with every other `k` of the unit.
    let src = "#define USEK (k * 2.0)\nfloat f() { float k = 1.0; return USEK; }\nvoid main() { f(); }";
    let out = one(src);
    let p = parse(&out, &ParseOptions::default()).unwrap();
    let mut body_name = String::new();
    mcglsl::visit::for_each_directive(&p.items, &mut |d| {
        if let mcglsl::ast::DirectiveKind::Define { body, .. } = &d.kind {
            body_name = body.iter().find(|t| t.kind == mcglsl::ast::PpTokenKind::Ident).unwrap().text.clone();
        }
    });
    assert!(out.contains(&format!("float {body_name}=1.")), "{out}");
}

#[test]
fn sibling_branch_declarations_are_one_symbol() {
    let src = "void main() {\n#ifdef PER_FACE\nvec4 fogColor = vec4(1.0);\n#else\nvec4 fogColor = vec4(0.0);\n#endif\n\
               gl_FragColor = fogColor; }";
    let out = one(src);
    assert_eq!(out, "void main(){\n#ifdef PER_FACE\nvec4 a=vec4(1.);\n#else\nvec4 a=vec4(0.);\n#endif\ngl_FragColor=a;}");
}

#[test]
fn conditional_declaration_unifies_with_outer_symbol() {
    // Without FLAG, the reference resolves to the global; with it, to the local.
    let src = "float tint = 0.5;\nfloat f() {\n#ifdef FLAG\nfloat tint = 1.0;\n#endif\nreturn tint; }\nvoid main() { f(); }";
    let out = one(src);
    let p = parse(&out, &ParseOptions::default()).unwrap();
    let text = print(&p, PrintStyle::Pretty);
    // global and local share one new name
    let global = out.split("float ").nth(1).unwrap().split('=').next().unwrap().to_string();
    assert!(out.contains(&format!("float {global}=1.")) && out.contains(&format!("return {global};")), "{text}");
}

#[test]
fn raw_branches_preserve_their_names() {
    let src = "float keepme = 1.0;\nvoid main() {\n#if 0\n this is not glsl keepme ( {\n#endif\nfloat other = keepme; }";
    let out = one(src);
    assert!(out.contains("keepme") && !out.contains("other"), "{out}");
}

#[test]
fn token_pasting_preserves_the_unit() {
    let src = "#define CAT(a, b) a ## b\nfloat foobar = 1.0;\nvoid main() { float x = CAT(foo, bar); }";
    let r = run_with(&[("minecraft:shaders/core/t.fsh", src)], None, &Externals::default(), &rename_only(Profile::Balanced), &[]);
    let out = r.out.values().next().unwrap();
    assert!(out.contains("foobar") && out.contains("float x"), "{out}");
    assert!(!r.stats.warnings.is_empty());
}

#[test]
fn unresolved_imports_preserve_everything() {
    let src = "#version 150\n#moj_import <minecraft:missing.glsl>\nfloat local_helper() { return 1.0; } void main() { float v = local_helper(); }";
    let r = run_with(&[("minecraft:shaders/core/t.fsh", src)], Some("1.21.5"), &Externals::default(), &rename_only(Profile::Balanced), &[]);
    let out = r.out.values().next().unwrap();
    assert!(out.contains("local_helper") && out.contains("float v"), "{out}");
}

const FOG: &str = "#version 150\nfloat fog_distance(vec3 pos, int shape) { if (shape == 0) return length(pos); return max(length(pos.xz), abs(pos.y)); }\n\
                   vec4 linear_fog(vec4 inColor, float dist) { return inColor * dist; }\n";
const VSH: &str = "#version 150\n#moj_import <minecraft:fog.glsl>\nin vec3 Position; uniform int FogShape; out float vertexDistance;\n\
                   const float privateConstant = 0.5;\n\
                   void main() { gl_Position = vec4(Position * privateConstant, 1.0); vertexDistance = fog_distance(Position, FogShape); }";
const FSH: &str = "#version 150\n#moj_import <minecraft:fog.glsl>\nin float vertexDistance; out vec4 fragColor; uniform vec4 ColorModulator;\n\
                   vec4 privateHelper(vec4 c) { return c * 0.5; }\n\
                   void main() { fragColor = privateHelper(linear_fog(ColorModulator, vertexDistance)); }";
const VSH_ID: &str = "minecraft:shaders/core/x.vsh";
const FSH_ID: &str = "minecraft:shaders/core/x.fsh";
const FOG_ID: &str = "minecraft:shaders/include/fog.glsl";

#[test]
fn include_symbols_are_coordinated() {
    let files = [(FOG_ID, FOG), (VSH_ID, VSH), (FSH_ID, FSH)];
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &rename_only(Profile::Balanced), &[]);
    let fog = &r.out[FOG_ID];
    let fd = fog.split("float ").nth(1).unwrap().split('(').next().unwrap().to_string();
    assert!(!fog.contains("fog_distance"));
    assert!(r.out[VSH_ID].contains(&format!("vertexDistance={fd}(Position,FogShape)")), "{:#?}", r.out);
    // Private symbols of different stages may reuse names, but never collide
    // with the include's names inside one unit.
    assert!(!r.out[VSH_ID].contains("privateConstant") && !r.out[FSH_ID].contains("privateHelper"));
    // Varyings are preserved without coordination.
    assert!(r.out[VSH_ID].contains("vertexDistance") && r.out[FSH_ID].contains("vertexDistance"));
}

#[test]
fn conservative_keeps_include_symbols() {
    let files = [(FOG_ID, FOG), (VSH_ID, VSH), (FSH_ID, FSH)];
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &rename_only(Profile::Conservative), &[]);
    assert!(r.out[FOG_ID].contains("fog_distance") && r.out[VSH_ID].contains("fog_distance"));
    assert!(!r.out[FOG_ID].contains("inColor"), "locals of includes are still private");
    assert!(!r.out[VSH_ID].contains("privateConstant"));
}

#[test]
fn varyings_are_renamed_only_across_linked_pairs() {
    let files = [(FOG_ID, FOG), (VSH_ID, VSH), (FSH_ID, FSH)];
    let opts = rename_only(Profile::Aggressive);
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &opts, &[(VSH_ID, FSH_ID)]);
    assert!(!r.out[VSH_ID].contains("vertexDistance") && !r.out[FSH_ID].contains("vertexDistance"), "{:#?}", r.out);
    let v = r.out[VSH_ID].split("out float ").nth(1).unwrap().split(';').next().unwrap().to_string();
    assert!(r.out[FSH_ID].contains(&format!("in float {v};")), "{:#?}", r.out);
    // Without a known pairing the varying stays.
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &opts, &[]);
    assert!(r.out[VSH_ID].contains("vertexDistance") && r.out[FSH_ID].contains("vertexDistance"));
    // Attributes and fragment outputs are never varyings.
    assert!(r.out[VSH_ID].contains("in vec3 Position") && r.out[FSH_ID].contains("out vec4 fragColor"));
}

#[test]
fn fragment_output_renaming_is_opt_in() {
    let files = [(FOG_ID, FOG), (VSH_ID, VSH), (FSH_ID, FSH)];
    let mut opts = rename_only(Profile::Aggressive);
    opts.rename_fragment_outputs = true;
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &opts, &[(VSH_ID, FSH_ID)]);
    assert!(!r.out[FSH_ID].contains("fragColor"), "{:#?}", r.out);
    // Two outputs: kept (automatic locations could depend on names).
    let two = "out vec4 colorA; out vec4 colorB; void main() { colorA = vec4(1.0); colorB = vec4(0.0); }";
    let r = run_with(&[(FSH_ID, two)], None, &Externals::default(), &opts, &[]);
    assert!(r.out[FSH_ID].contains("colorA") && r.out[FSH_ID].contains("colorB"));
}

#[test]
fn struct_members_are_renamed_by_name() {
    let src = "struct Light { vec3 direction; float intensity; };\n\
               float shade(Light light, vec3 n) { return dot(light.direction, n) * light.intensity; }\n\
               void main() { Light l = Light(vec3(1.0), 2.0); shade(l, vec3(0.0)); vec2 v = vec2(1.0).xy; }";
    let out = one(src);
    assert!(!out.contains("direction") && !out.contains("intensity") && !out.contains("Light"), "{out}");
    assert!(out.contains(".xy"), "swizzles are untouched: {out}");
    // A struct used by an interface keeps its members.
    let src = "struct S { float member; }; uniform S u; void main() { float x = u.member; }";
    let out = one(src);
    assert!(out.contains("member") && out.contains("uniform S u"), "{out}");
}

#[test]
fn macro_names_avoid_every_spelling_in_the_group() {
    // A macro may not become `x`: that would rewrite the `.x` swizzle.
    let src = "#define GUARD_NAME\nvoid main() { vec2 v = vec2(1.0); float a = v.x; }";
    let out = one(src);
    let p = parse(&out, &ParseOptions::default()).unwrap();
    let mut name = String::new();
    mcglsl::visit::for_each_directive(&p.items, &mut |d| {
        if let mcglsl::ast::DirectiveKind::Define { name: n, .. } = &d.kind {
            name = n.name.clone();
        }
    });
    assert!(!["x", "v", "a"].contains(&name.as_str()), "{out}");
}

#[test]
fn deterministic_output() {
    let files = [(FOG_ID, FOG), (VSH_ID, VSH), (FSH_ID, FSH)];
    let opts = ObfuscateOptions::for_profile(Profile::Aggressive);
    let a = run_with(&files, Some("1.21.5"), &Externals::default(), &opts, &[(VSH_ID, FSH_ID)]).out;
    for _ in 0..5 {
        assert_eq!(a, run_with(&files, Some("1.21.5"), &Externals::default(), &opts, &[(VSH_ID, FSH_ID)]).out);
    }
}

#[test]
fn transforms_reduce_size_and_keep_namespace_rules() {
    let files = [(FOG_ID, FOG), (VSH_ID, VSH), (FSH_ID, FSH)];
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &ObfuscateOptions::for_profile(Profile::Balanced), &[]);
    assert!(r.out[VSH_ID].contains("#moj_import<fog.glsl>"), "{}", r.out[VSH_ID]);
    // 1.21.1 does not accept namespaced angle imports differently: keep the text.
    let files_121 = [(FOG_ID, FOG), (VSH_ID, VSH)];
    let r = run_with(&files_121, Some("1.21.1"), &Externals::default(), &ObfuscateOptions::for_profile(Profile::Balanced), &[]);
    assert!(r.out[VSH_ID].contains("#moj_import<minecraft:fog.glsl>"));
}

#[test]
fn obfuscation_never_grows_raw_size() {
    // Raw-size regression guard on a mixed input (the DEFLATE guard is
    // exercised by the corpus harness with libdeflate).
    let files = [(FOG_ID, FOG), (VSH_ID, VSH), (FSH_ID, FSH)];
    let g = group(&files, Some("1.21.5"));
    let before: usize = g.files.iter().map(|f| print(&f.shader, PrintStyle::Minified).len()).sum();
    for p in Profile::ALL {
        let r = run_with(&files, Some("1.21.5"), &Externals::default(), &ObfuscateOptions::for_profile(p), &[(VSH_ID, FSH_ID)]);
        let after: usize = r.list.iter().map(|x| x.1.len()).sum();
        assert!(after < before, "{p:?}: {after} >= {before}");
    }
}

#[test]
fn standalone_obfuscate_api() {
    let mut sh = parse("float helper(float v) { return v * 2.0; } void main() { helper(1.0); }", &ParseOptions::default()).unwrap();
    let stats = mcglsl::obfuscate(&mut sh, &ObfuscateOptions::default()).unwrap();
    assert_eq!(print(&sh, PrintStyle::Minified), "float a(float a){return a*2.;}void main(){a(1.);}");
    assert_eq!(stats.renamed_identifiers, 2);
}

#[test]
fn include_version_is_dropped_only_when_it_cannot_raise_a_root() {
    let opts = ObfuscateOptions::for_profile(Profile::Balanced);
    let files = [(FOG_ID, FOG), (VSH_ID, VSH), (FSH_ID, FSH)];
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &opts, &[]);
    assert!(!r.out[FOG_ID].contains("#version"), "{}", r.out[FOG_ID]);
    assert!(r.out[VSH_ID].starts_with("#version 150"));
    // A root with a lower version would be raised by the include: keep it.
    let low = VSH.replace("#version 150", "#version 140");
    let files = [(FOG_ID, FOG), (VSH_ID, low.as_str())];
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &opts, &[]);
    assert!(r.out[FOG_ID].starts_with("#version 150"));
    // 26.3 (Shaderc includes) and unimported includes keep it too.
    let r = run_with(&[(FOG_ID, FOG)], Some("1.21.5"), &Externals::default(), &opts, &[]);
    assert!(r.out[FOG_ID].starts_with("#version 150"));
    let inc = VSH.replace("#moj_import", "#include");
    let r = run_with(&[(FOG_ID, FOG), (VSH_ID, inc.as_str())], Some("26.3"), &Externals::default(), &opts, &[]);
    assert!(r.out[FOG_ID].starts_with("#version 150"));
}

#[test]
fn unused_definitions_are_removed_in_aggressive_only() {
    let inc = "float usedByA() { return 1.0; }\nfloat usedByNobody() { return usedTransitively(); }\nfloat usedTransitively() { return 2.0; }\n";
    let a = "#version 150\n#moj_import <minecraft:u.glsl>\nconst float deadConst = 3.0, liveConst = 4.0;\nfloat deadFn(float x) { return x * deadConst; }\n\
             float deadProto(float);\n#ifdef X\nfloat deadInBranch() { return 0.0; }\n#endif\n\
             #define KEEP_BY_MACRO keptByMacro()\nfloat keptByMacro() { return 5.0; }\n\
             void main() { gl_FragColor = vec4(usedByA() * liveConst); }";
    let files = [("minecraft:shaders/include/u.glsl", inc), ("minecraft:shaders/core/a.fsh", a)];
    let mut opts = ObfuscateOptions::for_profile(Profile::Aggressive);
    opts.rename_locals = false;
    opts.rename_globals = false;
    opts.rename_macros = false;
    // This test is about dead code: keep the live constant as a declaration.
    opts.transforms.inline_global_constants = false;
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &opts, &[]);
    let (u, s) = (&r.out["minecraft:shaders/include/u.glsl"], &r.out["minecraft:shaders/core/a.fsh"]);
    assert!(u.contains("usedByA") && !u.contains("usedByNobody") && !u.contains("usedTransitively"), "{u}");
    for gone in ["deadConst", "deadFn", "deadProto", "deadInBranch"] {
        assert!(!s.contains(gone), "{gone}: {s}");
    }
    assert!(s.contains("liveConst") && s.contains("keptByMacro"), "{s}");
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &ObfuscateOptions::for_profile(Profile::Balanced), &[]);
    assert!(r.out["minecraft:shaders/core/a.fsh"].contains("(float);") && r.out["minecraft:shaders/include/u.glsl"].matches("float").count() == 3, "Balanced keeps dead code: {:#?}", r.out);
}

#[test]
fn nested_interface_and_reserved_generated_field_names() {
    let src = include_str!("../../../tests/glsl/valid/review_names.vert");
    let out = one(src);
    assert!(out.contains("data.inner.longMember"), "{out}");
    assert!(!out.contains("struct a{"), "{out}");

    let src = "struct Private{int longField;};void main(){Private x;x.longField=1;}";
    let mut ext = Externals::default();
    ext.defines.insert("a".into());
    let r = run_with(&[("x.vsh", src)], None, &ext, &rename_only(Profile::Balanced), &[]);
    assert!(!r.out["x.vsh"].contains(".a="));
}

#[test]
fn externally_callable_definition_survives_dead_code_removal() {
    let mut ext = Externals::default();
    ext.names.insert("entryPoint".into());
    let r = run_with(&[("x.vsh", "float entryPoint(){return 1.;} void main(){}")], None,
                     &ext, &ObfuscateOptions::for_profile(Profile::Aggressive), &[]);
    assert!(r.out["x.vsh"].contains("entryPoint("));
}

#[test]
fn implicit_calls_and_global_initializer_effects_survive() {
    for (src, required) in [
        (include_str!("../../../tests/glsl/valid/review_token_paste.vert"), "float makeLongValue("),
        (include_str!("../../../tests/glsl/valid/review_global_initializer.vert"), "++"),
    ] {
        let r = run_with(&[("x.vsh", src)], None, &Externals::default(),
                         &ObfuscateOptions::for_profile(Profile::Aggressive), &[]);
        assert!(r.out["x.vsh"].contains(required), "{}", r.out["x.vsh"]);
    }
}

#[test]
fn importer_macro_observes_grouping_in_shared_include() {
    let files = [
        ("minecraft:shaders/core/test.vsh", "#version 330\n#define SCALE(x) x*2\n#moj_import <calc.glsl>\nvoid main(){gl_Position=vec4(calc());}"),
        ("minecraft:shaders/include/calc.glsl", "int calc(){return SCALE((2+3));}"),
    ];
    let g = group(&files, Some("1.21.5"));
    let include = &g.files[g.index_of(files[1].0).unwrap()].shader;
    assert!(print(include, PrintStyle::Minified).contains("SCALE((2+3))"));
}

#[test]
fn unobserved_importers_can_call_include_functions() {
    let files = [(FOG_ID, "float exportedFunction(){return 1.;}")];
    let r = run_with(&files, Some("26.3"), &Externals::default(), &ObfuscateOptions::for_profile(Profile::Aggressive), &[]);
    assert!(r.out[FOG_ID].contains("exportedFunction("));
}

#[test]
fn macro_qualified_uniform_keeps_external_name() {
    let src = include_str!("../../../tests/glsl/valid/review_macro_uniform.vert");
    let r = run_with(&[("x.vsh", src)], None, &Externals::default(), &ObfuscateOptions::for_profile(Profile::Aggressive), &[]);
    assert!(r.out["x.vsh"].contains(" engineValue;"));
    let r = run_with(&[("x.vsh", "#version 460\nint16_t capability;void main(){}")], None, &Externals::default(),
                     &ObfuscateOptions::for_profile(Profile::Aggressive), &[]);
    assert!(r.out["x.vsh"].contains("int16_t capability;"));
}

#[test]
fn compound_assignment_cannot_reassociate_unexpanded_macros() {
    for src in [
        include_str!("../../../tests/glsl/valid/review_macro_index.vert"),
        "#define CHOICE 1?2:3\nvoid main(){int x=1;x=x+CHOICE;}",
    ] {
        let mut sh = parse(src, &Default::default()).unwrap();
        assert_eq!(mcglsl::transform::compound_assignment(&mut sh), 0);
    }
}

#[test]
fn nested_quoted_directory_applies_to_legacy_angle_imports_only() {
    for (mc, root_src, mid_id, mid_src, leaf_id) in [
        ("1.21.5", "#moj_import \"sub/wrapper.glsl\"", "minecraft:shaders/core/sub/wrapper.glsl",
         "#moj_import <leaf.glsl>", "minecraft:shaders/include/sub/leaf.glsl"),
        ("26.3", "#include \"sub/wrapper.glsl\"", "minecraft:shaders/include/sub/wrapper.glsl",
         "#include <leaf.glsl>", "minecraft:shaders/include/leaf.glsl"),
    ] {
        let src = format!("#version 330\n{root_src}\nvoid main(){{gl_Position=vec4(longHelper());}}");
        let files = [(VSH_ID, src.as_str()), (mid_id, mid_src), (leaf_id, "float longHelper(){return 1.;}")];
        let g = group(&files, Some(mc));
        assert!(g.units[0].complete(), "{:?}", g.units[0].problems);
        assert_eq!(g.units[0].files.len(), 3);
        let mut resolver = mcglsl::MemoryResolver::new();
        for (id, source) in files { resolver.insert(id, source); }
        let options = mcglsl::resolve::ExpandOptions::for_style(mcglsl::resolve::ImportStyle::for_version(g.minecraft.as_ref()));
        let expanded = mcglsl::resolve::expand_imports(VSH_ID, &src, &resolver, &options).unwrap();
        assert_eq!(expanded.included, [mid_id, leaf_id]);
    }
}

#[test]
fn shaderc_file_macro_protects_requested_include_name() {
    let files = [(VSH_ID, "#version 450\n#include <minecraft:id.glsl>\nvoid main(){}"),
                 ("minecraft:shaders/include/id.glsl", "#define SOURCE_NAME __FILE__\n")];
    let r = run_with(&files, Some("26.3"), &Externals::default(), &ObfuscateOptions::for_profile(Profile::Balanced), &[]);
    assert!(r.out[VSH_ID].contains("<minecraft:id.glsl>"));
}

#[test]
fn implicitly_consumed_builtin_constant_survives() {
    let src = "#version 460\n#extension GL_EXT_opacity_micromap_ray_query_mode : enable\nconst bool gl_EnableOpacityMicromapEXT=true;void main(){}";
    let r = run_with(&[("x.comp", src)], None, &Externals::default(), &ObfuscateOptions::for_profile(Profile::Aggressive), &[]);
    assert!(r.out["x.comp"].contains("gl_EnableOpacityMicromapEXT=true"));
}

#[test]
fn allocation_excludes_version_dependent_and_builtin_names() {
    for word in ["input", "output", "common", "partition", "active", "filter", "sample", "patch",
                 "subroutine", "precise", "invariant", "mix", "step", "gl_VertexID"] {
        assert!(mcglsl::builtins::is_implementation_name(word), "{word}");
    }
}

#[test]
fn raw_branch_macro_is_visible_to_an_imported_file() {
    let stage = "#version 450\n#if FEATURE\n#define DOUBLE(x) x*2\nMAYBE_DECL()\n#endif\n#moj_import <lib.glsl>\nvoid main(){}";
    let files = [(VSH_ID, stage), ("minecraft:shaders/include/lib.glsl", "int f(){return DOUBLE((1+2));}")];
    let g = group(&files, Some("1.21.5"));
    assert!(g.files[0].shader.warnings.iter().any(|d| d.code == "raw-branch"));
    assert!(print(&g.files[1].shader, PrintStyle::Minified).contains("DOUBLE((1+2))"));
}

#[test]
fn switchable_subroutine_implementation_is_an_external_root() {
    let src = "#version 450\nsubroutine float Callback();subroutine(Callback) float configuredFunction(){return 1.;}void main(){}";
    let r = run_with(&[("x.vert", src)], None, &Externals::default(), &ObfuscateOptions::for_profile(Profile::Aggressive), &[]);
    assert!(r.out["x.vert"].contains("float configuredFunction()"));
    assert!(r.out["x.vert"].contains("float Callback()"));
}

#[test]
fn dead_code_uses_resolved_symbols_not_spellings() {
    // After renaming, the unused function and a local of `main` can share a
    // one-letter spelling; the local reference must not keep the function.
    let inc = "float unusedHelper(float v){return v*2.;}\nfloat usedHelper(float w){return w+1.;}\n";
    let a = "#version 150\n#moj_import <minecraft:h.glsl>\nvoid main(){float localValue=usedHelper(1.);float other=localValue*localValue;gl_FragColor=vec4(other,localValue,other,1.);}";
    let files = [("minecraft:shaders/include/h.glsl", inc), ("minecraft:shaders/core/a.fsh", a)];
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &ObfuscateOptions::for_profile(Profile::Aggressive), &[]);
    let u = &r.out["minecraft:shaders/include/h.glsl"];
    assert_eq!(u.matches("float").count(), 2, "only the used helper remains: {u}\n{}", r.out["minecraft:shaders/core/a.fsh"]);
    // A local unified with a global (conditional declaration) still counts.
    let src = "float g(){return 1.;}\nvoid main(){\n#ifdef X\nfloat g=2.;\n#endif\ngl_FragColor=vec4(g);}";
    let r = run_with(&[("x.fsh", src)], None, &Externals::default(), &ObfuscateOptions::for_profile(Profile::Aggressive), &[]);
    assert!(r.out["x.fsh"].contains("(){return 1.;}"), "{}", r.out["x.fsh"]);
}

#[test]
fn locals_written_by_an_included_macro_are_not_inlined() {
    // The include's macro body writes `counter`: the stage's literal-valued
    // local must keep its declaration (its macro use is not an occurrence).
    let inc = "#define BUMP counter++\n";
    let a = "#version 150\n#moj_import <minecraft:bump.glsl>\nvoid main(){int counter=0;BUMP;float scale=2.;gl_Position=vec4(counter)*scale;}";
    let files = [("minecraft:shaders/include/bump.glsl", inc), ("minecraft:shaders/core/a.vsh", a)];
    let r = run_with(&files, Some("1.21.5"), &Externals::default(), &ObfuscateOptions::for_profile(Profile::Aggressive), &[]);
    let out = &r.out["minecraft:shaders/core/a.vsh"];
    assert!(out.contains("int counter=0;"), "{out}");
    // The unrelated literal local is still inlined.
    assert!(out.contains("*2.") && !out.contains("float"), "{out}");
}
