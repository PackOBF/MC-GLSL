use std::path::Path;

use mcglsl::{parse, ParseOptions};

fn fixtures() -> Vec<std::path::PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/glsl/semantic-invalid");
    let mut fixtures: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    fixtures.sort();
    assert!(!fixtures.is_empty());
    fixtures
}

#[test]
fn invalid_semantics_still_parse() {
    for file in fixtures() {
        let text = std::fs::read_to_string(&file).unwrap();
        parse(&text, &ParseOptions::for_path(file.to_str().unwrap()))
            .unwrap_or_else(|d| panic!("{}: {d}", file.display()));
    }
}

#[cfg(feature = "validation")]
mod enabled {
    use super::*;
    use mcglsl::{
        validate_pipeline, validate_stage, Category, McVersion, MemoryResolver, PipelineBindings,
        StageSource, ValidationBackend, ValidationContext,
    };

    #[test]
    fn invalid_cases_agree_with_glslang_when_available() {
        let glslang =
            std::env::var("MCGLSL_GLSLANG").unwrap_or_else(|_| "/usr/bin/glslangValidator".into());
        let available = std::path::Path::new(&glslang).is_file();
        if !available {
            eprintln!("glslang cross-check skipped: {glslang} unavailable");
        }
        let resolver = MemoryResolver::new();
        let version = McVersion(vec![1, 21, 1]);
        let context = ValidationContext {
            name: "test/opengl",
            minecraft: &version,
            backend: ValidationBackend::OpenGl,
            defines: &[],
            resolver: &resolver,
        };
        for file in fixtures() {
            let fs = std::fs::read_to_string(&file).unwrap();
            // First-line expectations belong to the standalone checks in handcrafted.rs.
            if fs.starts_with("// expect-validation: ") || !fs.contains("// expect-") {
                continue;
            }
            let fid = file.to_str().unwrap();
            let f = parse(&fs, &ParseOptions::for_path(fid)).unwrap();
            let fragment = StageSource {
                id: fid,
                shader: &f,
                source: &fs,
            };
            let mut command = std::process::Command::new(&glslang);
            command.arg("-l");
            if fs.contains("// expect-link: ") {
                command.arg("--validate-io");
            }
            let (prefix, result) = if fs.contains("// expect-link: ") {
                let vert = file.with_extension("vert");
                let vs = std::fs::read_to_string(&vert).unwrap();
                let vid = vert.to_str().unwrap();
                let v = parse(&vs, &ParseOptions::for_path(vid)).unwrap();
                command.arg(&vert);
                let vertex = StageSource {
                    id: vid,
                    shader: &v,
                    source: &vs,
                };
                (
                    "// expect-link: ",
                    validate_pipeline(vertex, fragment, &context, &PipelineBindings::default()),
                )
            } else {
                ("// expect-validation: ", validate_stage(fragment, &context))
            };
            let want = fs
                .lines()
                .find_map(|line| line.strip_prefix(prefix))
                .unwrap();
            assert!(result.checked, "{fid}: {:?}", result.diagnostics);
            assert!(
                result
                    .diagnostics
                    .iter()
                    .any(|d| d.code == want && d.is_error()),
                "{fid}: {:?}",
                result.diagnostics
            );
            if available {
                let output = command.arg(&file).output().unwrap();
                if want == "varying-interpolation" && output.status.success() {
                    // glslang applies modern interpolation rules to older
                    // desktop shaders too. The validator checks GLSL 150.
                    eprintln!("glslang does not enforce GLSL 150 interpolation matching: {fid}");
                } else {
                    assert!(
                        !output.status.success(),
                        "glslang accepted {fid}: {output:?}"
                    );
                    let compiler_log = [&output.stdout[..], &output.stderr[..]].concat();
                    assert!(
                        String::from_utf8_lossy(&compiler_log).contains("ERROR"),
                        "{fid}: {output:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn diagnostics_name_the_variant_and_trace_macro_and_include() {
        let source = "#version 150\n#moj_import <included.glsl>\nvoid main(){ helper(); }";
        let id = "minecraft:shaders/core/root.fsh";
        let shader = parse(source, &ParseOptions::for_path(id)).unwrap();
        let mut resolver = MemoryResolver::new();
        resolver.insert(
            "minecraft:shaders/include/included.glsl",
            "#define BAD() vec2(1)\nvoid helper(){\n#ifdef BROKEN\nint value = BAD();\n#endif\n}",
        );
        let version = McVersion(vec![1, 21, 4]);
        let input = StageSource {
            id,
            shader: &shader,
            source,
        };
        let ctx = ValidationContext {
            name: "without-BROKEN",
            minecraft: &version,
            backend: ValidationBackend::OpenGl,
            defines: &[],
            resolver: &resolver,
        };
        let good = validate_stage(input, &ctx);
        assert!(good.checked && good.diagnostics.is_empty(), "{good:?}");
        let bad = validate_stage(
            input,
            &ValidationContext {
                name: "with-BROKEN",
                defines: &[("BROKEN".into(), None)],
                ..ctx
            },
        );
        let d = bad
            .diagnostics
            .iter()
            .find(|d| d.code == "type-mismatch")
            .unwrap();
        assert!(d.message.contains("with-BROKEN"));
        let loc = d.location.as_ref().unwrap();
        assert_eq!(
            loc.path.as_deref(),
            Some("minecraft:shaders/include/included.glsl")
        );
        assert_eq!((loc.line, loc.column), (4, 13));
        assert_eq!(d.context.len(), 2);
    }

    #[test]
    fn unresolved_legacy_import_is_minecraft_error_even_in_inactive_branch() {
        let source = "#version 150\n#if 0\n#moj_import <missing.glsl>\n#endif\nvoid main(){}";
        let id = "minecraft:shaders/core/root.fsh";
        let shader = parse(source, &ParseOptions::for_path(id)).unwrap();
        let ctx = ValidationContext {
            name: "default",
            minecraft: &McVersion(vec![1, 21, 4]),
            backend: ValidationBackend::OpenGl,
            defines: &[],
            resolver: &MemoryResolver::new(),
        };
        let result = validate_stage(
            StageSource {
                id,
                shader: &shader,
                source,
            },
            &ctx,
        );
        assert!(!result.checked);
        assert!(result
            .diagnostics
            .iter()
            .any(|d| d.category == Category::Minecraft
                && d.code == "unresolved-import"
                && d.is_error()));
    }
    #[test]
    fn reports_inventory_warnings_and_renderpearl_location_errors() {
        let vs = "#version 450\nlayout(location=1) out vec2 fromVertex;\nvoid main(){ fromVertex=vec2(0); }";
        let fs = "#version 450\nlayout(location=2) in vec2 fromVertex;\nlayout(location=0) out vec4 color;\nuniform sampler2D wrong;\nvoid main(){ color=vec4(fromVertex,0,1); }";
        let v = parse(vs, &ParseOptions::for_path("test.vert")).unwrap();
        let f = parse(fs, &ParseOptions::for_path("test.frag")).unwrap();
        let ctx = ValidationContext {
            name: "test/RenderPearl",
            minecraft: &McVersion(vec![26, 3]),
            backend: ValidationBackend::OpenGl,
            defines: &[],
            resolver: &MemoryResolver::new(),
        };
        let bindings = PipelineBindings {
            attributes: vec!["Position".into()],
            resources: vec![
                ("Absent".into(), "UNIFORM_BUFFER".into()),
                ("wrong".into(), "VEC4".into()),
            ],
        };
        let result = validate_pipeline(
            StageSource {
                id: "test.vert",
                shader: &v,
                source: vs,
            },
            StageSource {
                id: "test.frag",
                shader: &f,
                source: fs,
            },
            &ctx,
            &bindings,
        );
        assert!(result.checked);
        let errors: Vec<_> = result
            .diagnostics
            .iter()
            .filter(|d| d.is_error())
            .map(|d| d.code)
            .collect();
        assert_eq!(errors, ["missing-vertex-output"]);
        for code in ["missing-attribute", "missing-resource", "resource-type"] {
            assert!(result
                .diagnostics
                .iter()
                .any(|d| d.code == code && d.category == Category::Minecraft && !d.is_error()));
        }
    }

    #[test]
    fn valid_implicit_out_conversion_and_unsigned_wrap() {
        let source = "#version 430\nvoid assign(out int i){ i=1; }\nvoid main(){ float f; assign(f); float a[2]; a[4294967295u + 1u] = 0.0; }";
        let shader = parse(source, &ParseOptions::default()).unwrap();
        let ctx = ValidationContext {
            name: "valid",
            minecraft: &McVersion(vec![1, 21, 4]),
            backend: ValidationBackend::OpenGl,
            defines: &[],
            resolver: &MemoryResolver::new(),
        };
        let result = validate_stage(
            StageSource {
                id: "test.frag",
                shader: &shader,
                source,
            },
            &ctx,
        );
        assert!(
            result.checked && result.diagnostics.is_empty(),
            "{result:?}"
        );
    }
    #[test]
    fn shaderc_only_resolves_active_includes() {
        let source = "#version 450\n#ifdef USE_MISSING\n#include \"absent.glsl\"\n#endif\n#include <present.glsl>\nvoid main(){ helper(); }";
        let id = "minecraft:shaders/core/test.frag";
        let shader = parse(source, &ParseOptions::for_path(id)).unwrap();
        let mut resolver = MemoryResolver::new();
        resolver.insert(
            "minecraft:shaders/include/present.glsl",
            "#ifndef PRESENT\n#define PRESENT\nvoid helper() {}\n#endif\n",
        );
        let version = McVersion(vec![26, 3]);
        let ctx = ValidationContext {
            name: "inactive",
            minecraft: &version,
            backend: ValidationBackend::Vulkan,
            defines: &[],
            resolver: &resolver,
        };
        let stage = StageSource {
            id,
            shader: &shader,
            source,
        };
        let result = validate_stage(stage, &ctx);
        assert!(result.checked && !result.has_errors(), "{result:?}");
        let result = validate_stage(
            stage,
            &ValidationContext {
                name: "active",
                defines: &[("USE_MISSING".into(), None)],
                ..ctx
            },
        );
        let d = result
            .diagnostics
            .iter()
            .find(|d| d.code == "unresolved-include")
            .unwrap();
        assert_eq!(d.category, Category::Minecraft);
        assert_eq!(d.location.as_ref().unwrap().line, 3);
        assert!(d.message.starts_with("[active]"));
    }

    #[test]
    fn ast_only_validation_does_not_guess_conditional_declarations() {
        let source = "#version 150\n#ifdef INJECTED\nfloat x;\n#endif\nvoid main(){ float y=x; }";
        let shader = parse(source, &ParseOptions::default()).unwrap();
        let diagnostics = mcglsl::validate(
            &shader,
            &mcglsl::ValidationOptions {
                check_undeclared: true,
                ..Default::default()
            },
        );
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].code, "validation-incomplete");
    }

    #[test]
    fn subpass_input_and_input_attachment_binding_in_26_4() {
        let vs = "#version 330\nvoid main() { gl_Position = vec4(0.0); }\n";
        let fs = "#version 330\nlayout(input_attachment_index = 0) uniform subpassInput DepthBoundsSampler;\nlayout(location = 0) out vec4 fragColor;\nvoid main() { fragColor = subpassLoad(DepthBoundsSampler); }\n";
        let v = parse(vs, &ParseOptions::for_path("test.vsh")).unwrap();
        let f = parse(fs, &ParseOptions::for_path("test.fsh")).unwrap();
        let version = McVersion(vec![26, 4]);
        let ctx = ValidationContext {
            name: "26.4",
            minecraft: &version,
            backend: ValidationBackend::OpenGl,
            defines: &[],
            resolver: &MemoryResolver::new(),
        };
        let ok_bindings = PipelineBindings {
            attributes: vec![],
            resources: vec![("DepthBoundsSampler".into(), "INPUT_ATTACHMENT".into())],
        };
        let res = validate_pipeline(
            StageSource { id: "test.vsh", shader: &v, source: vs },
            StageSource { id: "test.fsh", shader: &f, source: fs },
            &ctx,
            &ok_bindings,
        );
        assert!(res.checked && res.diagnostics.is_empty(), "{res:?}");

        let bad_bindings = PipelineBindings {
            attributes: vec![],
            resources: vec![("DepthBoundsSampler".into(), "COMBINED_IMAGE_SAMPLER".into())],
        };
        let res = validate_pipeline(
            StageSource { id: "test.vsh", shader: &v, source: vs },
            StageSource { id: "test.fsh", shader: &f, source: fs },
            &ctx,
            &bad_bindings,
        );
        assert!(res.checked && !res.has_errors(), "{res:?}");
        assert!(res.diagnostics.iter().any(|d| d.code == "resource-type"), "{res:?}");
    }
}
