use super::check::{ty_name, IoVar};
use super::{Analyzed, PipelineBindings, ValidationContext};
use crate::diag::Severity;
use crate::types::{Base, Ty};
use crate::{Category, Diagnostic, McVersion};

fn known_equal(a: &Ty, b: &Ty) -> Option<bool> {
    match (a, b) {
        (Ty::Unknown | Ty::Struct(_), _) | (_, Ty::Unknown | Ty::Struct(_)) => None,
        (Ty::Array(a, n), Ty::Array(b, m)) => match known_equal(a, b) {
            Some(true) => Some(n.as_ref()? == m.as_ref()?),
            other => other,
        },
        _ => Some(a == b),
    }
}

fn link_error(
    v: &Analyzed,
    f: &Analyzed,
    input: &IoVar,
    output: &IoVar,
    code: &'static str,
    msg: String,
) -> Diagnostic {
    Diagnostic::error(Category::Linking, code, msg)
        .with_location(f.locate(input.span))
        .with_related(
            Diagnostic::new(
                Severity::Note,
                Category::Linking,
                "vertex-output",
                "vertex output declared here",
            )
            .with_location(v.locate(output.span)),
        )
}

pub(super) fn check(
    v: &Analyzed,
    f: &Analyzed,
    ctx: &ValidationContext<'_>,
    bindings: &PipelineBindings,
) -> Vec<Diagnostic> {
    let renderpearl = *ctx.minecraft >= McVersion(vec![26, 3]);
    let mut out = Vec::new();
    for input in &f.interface.ins {
        if input.name.starts_with("gl_") {
            continue;
        }
        let use_locations = renderpearl
            || (ctx.backend == super::ValidationBackend::OpenGl
                && f.stage.glsl_version >= 410
                && v.stage.glsl_version >= 410);
        if input.complex_layout {
            continue;
        }
        let output = v.interface.outs.iter().find(|output| {
            if output.complex_layout {
                return false;
            }
            match (input.location, output.location) {
                (Some(a), Some(b)) if use_locations => a == b,
                _ => output.name == input.name,
            }
        });
        if let Some(output) = output {
            if known_equal(&input.ty, &output.ty) == Some(false) {
                out.push(link_error(
                    v,
                    f,
                    input,
                    output,
                    "varying-type",
                    format!(
                        "fragment input `{}` is {}, but vertex output `{}` is {}",
                        input.name,
                        ty_name(&input.ty),
                        output.name,
                        ty_name(&output.ty)
                    ),
                ));
            }
            if input.interp != output.interp
                && (renderpearl
                    || (ctx.backend == super::ValidationBackend::OpenGl
                        && f.stage.glsl_version < 430
                        && v.stage.glsl_version < 430))
            {
                out.push(link_error(
                    v,
                    f,
                    input,
                    output,
                    "varying-interpolation",
                    format!(
                        "fragment input `{}` uses {}, but vertex output `{}` uses {}",
                        input.name, input.interp, output.name, output.interp
                    ),
                ));
            }
        } else if input.used && definitely_missing(v, input, use_locations) {
            out.push(
                Diagnostic::error(
                    Category::Linking,
                    "missing-vertex-output",
                    format!(
                        "fragment input `{}` has no matching vertex output",
                        input.name
                    ),
                )
                .with_location(f.locate(input.span)),
            );
        }
    }

    for a in v.interface.blocks.iter().filter(|b| b.storage == "uniform") {
        let Some(b) = f
            .interface
            .blocks
            .iter()
            .find(|b| b.storage == "uniform" && b.name == a.name)
        else {
            continue;
        };
        let members_conflict = a.members.len() != b.members.len()
            || a.members
                .iter()
                .zip(&b.members)
                .any(|((an, at), (bn, bt))| an != bn || known_equal(at, bt) == Some(false));
        if a.layout != b.layout || members_conflict {
            out.push(
                Diagnostic::error(
                    Category::Linking,
                    "uniform-block-layout",
                    format!(
                        "uniform block `{}` has different layouts in vertex and fragment stages",
                        a.name
                    ),
                )
                .with_location(f.locate(b.span))
                .with_related(
                    Diagnostic::new(
                        Severity::Note,
                        Category::Linking,
                        "vertex-uniform-block",
                        "vertex uniform block declared here",
                    )
                    .with_location(v.locate(a.span)),
                ),
            );
        }
    }

    for name in &bindings.attributes {
        if !v.interface.ins.iter().any(|input| input.name == *name) {
            out.push(Diagnostic::warning(Category::Minecraft, "missing-attribute",
                format!("Minecraft configures vertex attribute `{name}`, but the vertex stage does not declare it")));
        }
    }
    for (name, expected) in &bindings.resources {
        let mut declared = false;
        for stage in [v, f] {
            if let Some(block) = stage
                .interface
                .blocks
                .iter()
                .find(|b| b.name == *name && b.storage == "uniform")
            {
                declared = true;
                if known_resource_kind(expected) && expected != "UNIFORM_BUFFER" {
                    out.push(
                        resource_type(name, expected, "a uniform block")
                            .with_location(stage.locate(block.span)),
                    );
                }
            }
            if let Some((_, ty, span)) = stage.interface.uniforms.iter().find(|(n, _, _)| n == name)
            {
                declared = true;
                if binding_matches(ty, expected) == Some(false) {
                    out.push(
                        resource_type(name, expected, &ty_name(ty))
                            .with_location(stage.locate(*span)),
                    );
                }
            }
        }
        if !declared {
            out.push(Diagnostic::warning(
                Category::Minecraft,
                "missing-resource",
                format!(
                    "Minecraft configures `{name}` as {expected}, but neither stage declares it"
                ),
            ));
        }
    }
    out
}

fn resource_type(name: &str, expected: &str, actual: &str) -> Diagnostic {
    Diagnostic::warning(
        Category::Minecraft,
        "resource-type",
        format!("Minecraft configures `{name}` as {expected}, but it is declared as {actual}"),
    )
}

fn known_resource_kind(kind: &str) -> bool {
    binding_matches(&Ty::Void, kind).is_some()
}

fn definitely_missing(v: &Analyzed, input: &IoVar, use_locations: bool) -> bool {
    if v.interface.outs.iter().any(|out| out.complex_layout)
        || (use_locations
            && v.interface
                .blocks
                .iter()
                .any(|block| block.storage == "out"))
    {
        return false;
    }
    if !use_locations
        || (input.location.is_none() && v.interface.outs.iter().all(|out| out.location.is_none()))
    {
        return true;
    }

    // Explicit arrays, matrices, interface blocks, and component-qualified
    // declarations need location accounting beyond scalar/vector varyings.
    let single_location = |io: &IoVar| {
        io.location.is_some()
            && matches!(
                io.ty,
                Ty::Num {
                    base: Base::Float | Base::Int | Base::Uint,
                    cols: 1,
                    ..
                }
            )
    };
    single_location(input)
        && v.interface.outs.iter().all(single_location)
        && !v
            .interface
            .blocks
            .iter()
            .any(|block| block.storage == "out")
}

fn binding_matches(ty: &Ty, expected: &str) -> Option<bool> {
    let mut ty = ty;
    // Legacy JSON uses the base type and counts values separately. The
    // inventory does not preserve the counts.
    if let Ty::Array(element, _) = ty {
        ty = element;
    }
    if !ty.is_known() {
        return None;
    }
    let matches = match expected {
        "SAMPLER" | "COMBINED_IMAGE_SAMPLER" => {
            matches!(ty, Ty::Opaque(s) if s.contains("sampler") && !s.ends_with("Buffer"))
        }
        "TEXEL_BUFFER" => {
            matches!(ty, Ty::Opaque(s) if (s.contains("sampler") || s.contains("texture")) && s.ends_with("Buffer"))
        }
        "INPUT_ATTACHMENT" => {
            matches!(ty, Ty::Opaque(s) if s.contains("subpassInput"))
        }
        "UNIFORM_BUFFER" => false,
        "float" => matches!(
            ty,
            Ty::Num {
                base: Base::Float,
                cols: 1,
                ..
            }
        ),
        "int" => matches!(
            ty,
            Ty::Num {
                base: Base::Int,
                cols: 1,
                ..
            }
        ),
        "MATRIX4X4" | "matrix4x4" => *ty == Ty::from_keyword("mat4"),
        "FLOAT" => *ty == Ty::from_keyword("float"),
        "INT" => *ty == Ty::from_keyword("int"),
        "VEC2" | "vec2" => *ty == Ty::from_keyword("vec2"),
        "VEC3" | "vec3" => *ty == Ty::from_keyword("vec3"),
        "VEC4" | "vec4" => *ty == Ty::from_keyword("vec4"),
        _ => return None,
    };
    Some(matches)
}
