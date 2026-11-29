//! Built-in function signatures and built-in variables used by the strict
//! checker (desktop GLSL, GLSL 4.60 §7 and §8, with the version each
//! signature appeared in).
//!
//! A function listed in [`modelled`] has *all* of its desktop overloads for
//! the supported versions here, so "no matching overload" is a certain error
//! for it. Any other built-in name is typed `Unknown` and never reported.
//! Double-precision overloads are not listed: an argument of type `double`
//! makes the call `Unknown`.

use crate::types::{Base, Ty};

/// Pattern of a parameter or return type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pat {
    /// genType of a base: scalar or vector of the signature's size `N`
    /// (`vec_only`: sizes 2..4 only).
    Gen(Base, bool),
    Fixed(Base, u8),
    /// Float matrix of the signature's shape.
    Mat,
    /// Transposed shape.
    MatT,
    /// Square float matrix of the signature's size.
    Square,
    Void,
}

#[derive(Clone, Debug)]
pub(crate) struct Sig {
    pub ret: Pat,
    /// `(pattern, out/inout)`.
    pub params: Vec<(Pat, bool)>,
}

fn pat(s: &str) -> (Pat, bool) {
    let (out, s) = match s.strip_prefix('&') {
        Some(r) => (true, r),
        None => (false, s),
    };
    use Base::*;
    let p = match s {
        "F" => Pat::Gen(Float, false),
        "I" => Pat::Gen(Int, false),
        "U" => Pat::Gen(Uint, false),
        "B" => Pat::Gen(Bool, false),
        "vF" => Pat::Gen(Float, true),
        "vI" => Pat::Gen(Int, true),
        "vU" => Pat::Gen(Uint, true),
        "vB" => Pat::Gen(Bool, true),
        "f" => Pat::Fixed(Float, 1),
        "i" => Pat::Fixed(Int, 1),
        "u" => Pat::Fixed(Uint, 1),
        "b" => Pat::Fixed(Bool, 1),
        "vec2" => Pat::Fixed(Float, 2),
        "vec3" => Pat::Fixed(Float, 3),
        "vec4" => Pat::Fixed(Float, 4),
        "uvec2" => Pat::Fixed(Uint, 2),
        "M" => Pat::Mat,
        "Mt" => Pat::MatT,
        "S" => Pat::Square,
        "void" => Pat::Void,
        _ => unreachable!("bad pattern {s}"),
    };
    (p, out)
}

/// `(name, min version, "ret:arg,arg")`.
const TABLE: &[(&str, u32, &str)] = &[
    ("radians", 110, "F:F"),
    ("degrees", 110, "F:F"),
    ("sin", 110, "F:F"),
    ("cos", 110, "F:F"),
    ("tan", 110, "F:F"),
    ("asin", 110, "F:F"),
    ("acos", 110, "F:F"),
    ("atan", 110, "F:F,F"),
    ("atan", 110, "F:F"),
    ("sinh", 130, "F:F"),
    ("cosh", 130, "F:F"),
    ("tanh", 130, "F:F"),
    ("asinh", 130, "F:F"),
    ("acosh", 130, "F:F"),
    ("atanh", 130, "F:F"),
    ("pow", 110, "F:F,F"),
    ("exp", 110, "F:F"),
    ("log", 110, "F:F"),
    ("exp2", 110, "F:F"),
    ("log2", 110, "F:F"),
    ("sqrt", 110, "F:F"),
    ("inversesqrt", 110, "F:F"),
    ("abs", 110, "F:F"),
    ("abs", 130, "I:I"),
    ("sign", 110, "F:F"),
    ("sign", 130, "I:I"),
    ("floor", 110, "F:F"),
    ("ceil", 110, "F:F"),
    ("fract", 110, "F:F"),
    ("trunc", 130, "F:F"),
    ("round", 130, "F:F"),
    ("roundEven", 130, "F:F"),
    ("mod", 110, "F:F,f"),
    ("mod", 110, "F:F,F"),
    ("modf", 130, "F:F,&F"),
    ("min", 110, "F:F,F"),
    ("min", 110, "F:F,f"),
    ("min", 130, "I:I,I"),
    ("min", 130, "I:I,i"),
    ("min", 130, "U:U,U"),
    ("min", 130, "U:U,u"),
    ("max", 110, "F:F,F"),
    ("max", 110, "F:F,f"),
    ("max", 130, "I:I,I"),
    ("max", 130, "I:I,i"),
    ("max", 130, "U:U,U"),
    ("max", 130, "U:U,u"),
    ("clamp", 110, "F:F,F,F"),
    ("clamp", 110, "F:F,f,f"),
    ("clamp", 130, "I:I,I,I"),
    ("clamp", 130, "I:I,i,i"),
    ("clamp", 130, "U:U,U,U"),
    ("clamp", 130, "U:U,u,u"),
    ("mix", 110, "F:F,F,F"),
    ("mix", 110, "F:F,F,f"),
    ("mix", 130, "F:F,F,B"),
    ("mix", 450, "I:I,I,B"),
    ("mix", 450, "U:U,U,B"),
    ("mix", 450, "B:B,B,B"),
    ("step", 110, "F:F,F"),
    ("step", 110, "F:f,F"),
    ("smoothstep", 110, "F:F,F,F"),
    ("smoothstep", 110, "F:f,f,F"),
    ("isnan", 130, "B:F"),
    ("isinf", 130, "B:F"),
    ("floatBitsToInt", 330, "I:F"),
    ("floatBitsToUint", 330, "U:F"),
    ("intBitsToFloat", 330, "F:I"),
    ("uintBitsToFloat", 330, "F:U"),
    ("fma", 400, "F:F,F,F"),
    ("frexp", 400, "F:F,&I"),
    ("ldexp", 400, "F:F,I"),
    ("packUnorm2x16", 400, "u:vec2"),
    ("packSnorm2x16", 420, "u:vec2"),
    ("packUnorm4x8", 400, "u:vec4"),
    ("packSnorm4x8", 400, "u:vec4"),
    ("unpackUnorm2x16", 400, "vec2:u"),
    ("unpackSnorm2x16", 420, "vec2:u"),
    ("unpackUnorm4x8", 400, "vec4:u"),
    ("unpackSnorm4x8", 400, "vec4:u"),
    ("packHalf2x16", 420, "u:vec2"),
    ("unpackHalf2x16", 420, "vec2:u"),
    ("length", 110, "f:F"),
    ("distance", 110, "f:F,F"),
    ("dot", 110, "f:F,F"),
    ("cross", 110, "vec3:vec3,vec3"),
    ("normalize", 110, "F:F"),
    ("faceforward", 110, "F:F,F,F"),
    ("reflect", 110, "F:F,F"),
    ("refract", 110, "F:F,F,f"),
    ("matrixCompMult", 110, "M:M,M"),
    ("transpose", 120, "Mt:M"),
    ("determinant", 150, "f:S"),
    ("inverse", 140, "S:S"),
    ("lessThan", 110, "vB:vF,vF"),
    ("lessThan", 110, "vB:vI,vI"),
    ("lessThan", 130, "vB:vU,vU"),
    ("lessThanEqual", 110, "vB:vF,vF"),
    ("lessThanEqual", 110, "vB:vI,vI"),
    ("lessThanEqual", 130, "vB:vU,vU"),
    ("greaterThan", 110, "vB:vF,vF"),
    ("greaterThan", 110, "vB:vI,vI"),
    ("greaterThan", 130, "vB:vU,vU"),
    ("greaterThanEqual", 110, "vB:vF,vF"),
    ("greaterThanEqual", 110, "vB:vI,vI"),
    ("greaterThanEqual", 130, "vB:vU,vU"),
    ("equal", 110, "vB:vF,vF"),
    ("equal", 110, "vB:vI,vI"),
    ("equal", 130, "vB:vU,vU"),
    ("equal", 110, "vB:vB,vB"),
    ("notEqual", 110, "vB:vF,vF"),
    ("notEqual", 110, "vB:vI,vI"),
    ("notEqual", 130, "vB:vU,vU"),
    ("notEqual", 110, "vB:vB,vB"),
    ("any", 110, "b:vB"),
    ("all", 110, "b:vB"),
    ("not", 110, "vB:vB"),
    ("bitfieldExtract", 400, "I:I,i,i"),
    ("bitfieldExtract", 400, "U:U,i,i"),
    ("bitfieldInsert", 400, "I:I,I,i,i"),
    ("bitfieldInsert", 400, "U:U,U,i,i"),
    ("bitfieldReverse", 400, "I:I"),
    ("bitfieldReverse", 400, "U:U"),
    ("bitCount", 400, "I:I"),
    ("bitCount", 400, "I:U"),
    ("findLSB", 400, "I:I"),
    ("findLSB", 400, "I:U"),
    ("findMSB", 400, "I:I"),
    ("findMSB", 400, "I:U"),
    ("uaddCarry", 400, "U:U,U,&U"),
    ("usubBorrow", 400, "U:U,U,&U"),
    ("umulExtended", 400, "void:U,U,&U,&U"),
    ("imulExtended", 400, "void:I,I,&I,&I"),
    ("dFdx", 110, "F:F"),
    ("dFdy", 110, "F:F"),
    ("fwidth", 110, "F:F"),
];

/// Built-in functions whose overloads are completely listed (by [`TABLE`]
/// or by [`texture_sigs`]). Calls of these are checked; other built-ins are
/// `Unknown`.
pub(crate) fn modelled(name: &str) -> bool {
    TABLE.iter().any(|(n, _, _)| *n == name)
        || TEXTURE_FNS.contains(&name)
        || name == "outerProduct"
}

/// Minimum version in which `name` exists at all (for the version check).
pub(crate) fn min_version(name: &str) -> Option<u32> {
    let t = TABLE
        .iter()
        .filter(|(n, _, _)| *n == name)
        .map(|(_, v, _)| *v)
        .min();
    t.or(match name {
        "texture" | "textureProj" | "textureLod" | "textureGrad" | "texelFetch" | "textureSize" => {
            Some(130)
        }
        "outerProduct" => Some(120),
        _ => None,
    })
}

pub(crate) fn sigs(name: &str, version: u32) -> Vec<Sig> {
    TABLE
        .iter()
        .filter(|(n, v, _)| *n == name && *v <= version)
        .map(|(_, _, s)| {
            let (r, a) = s.split_once(':').unwrap();
            Sig {
                ret: pat(r).0,
                params: a.split(',').map(pat).collect(),
            }
        })
        .collect()
}

pub(crate) const TEXTURE_FNS: &[&str] = &[
    "texture",
    "textureProj",
    "textureLod",
    "textureGrad",
    "texelFetch",
    "textureSize",
    "texture2D",
    "texture2DProj",
    "texture2DLod",
    "texture3D",
    "textureCube",
];

struct SamplerInfo {
    base: Base,
    /// Coordinate size of `texture` (including the layer, excluding a
    /// shadow reference).
    coord: u8,
    /// Spatial dimensions (gradients, `texelFetch` without layer).
    spatial: u8,
    array: bool,
    shadow: bool,
    kind: &'static str,
}

fn sampler_info(t: &str) -> Option<SamplerInfo> {
    let (base, rest) = match t.as_bytes().first() {
        Some(b'i') => (Base::Int, &t[1..]),
        Some(b'u') => (Base::Uint, &t[1..]),
        _ => (Base::Float, t),
    };
    let rest = rest.strip_prefix("sampler")?;
    let (rest, shadow) = match rest.strip_suffix("Shadow") {
        Some(r) => (r, true),
        None => (rest, false),
    };
    if shadow && base != Base::Float {
        return None;
    }
    let (kind, coord, spatial, array): (&'static str, u8, u8, bool) = match rest {
        "1D" => ("1D", 1, 1, false),
        "2D" => ("2D", 2, 2, false),
        "3D" => ("3D", 3, 3, false),
        "Cube" => ("Cube", 3, 3, false),
        "2DRect" => ("Rect", 2, 2, false),
        "1DArray" => ("1DArray", 2, 1, true),
        "2DArray" => ("2DArray", 3, 2, true),
        "CubeArray" => ("CubeArray", 4, 3, true),
        "Buffer" => ("Buffer", 1, 1, false),
        "2DMS" => ("MS", 2, 2, false),
        "2DMSArray" => ("MSArray", 3, 2, true),
        _ => return None,
    };
    Some(SamplerInfo {
        base,
        coord,
        spatial,
        array,
        shadow,
        kind,
    })
}

/// Concrete texture-function signatures for a sampler type: `(ret, params)`
/// without the sampler argument. `None` when the sampler type or function
/// is not modelled (the call is then `Unknown`).
pub(crate) fn texture_sigs(name: &str, sampler: &str, version: u32) -> Option<Vec<(Ty, Vec<Ty>)>> {
    let s = sampler_info(sampler)?;
    let f = |n: u8| {
        if n == 1 {
            Ty::scalar(Base::Float)
        } else {
            Ty::vector(Base::Float, n)
        }
    };
    let i = |n: u8| {
        if n == 1 {
            Ty::scalar(Base::Int)
        } else {
            Ty::vector(Base::Int, n)
        }
    };
    let float = Ty::scalar(Base::Float);
    let int = Ty::scalar(Base::Int);
    let gvec4 = Ty::vector(s.base, 4);
    let ret = if s.shadow {
        float.clone()
    } else {
        gvec4.clone()
    };
    let no_lod = matches!(s.kind, "Rect" | "Buffer" | "MS" | "MSArray");
    let mut out: Vec<(Ty, Vec<Ty>)> = Vec::new();
    if s.kind == "CubeArray" && version < 400 {
        return Some(out);
    }
    match name {
        "texture" if version >= 130 => {
            if matches!(s.kind, "Buffer" | "MS" | "MSArray") {
                return Some(out);
            }
            if s.shadow && s.kind == "CubeArray" {
                out.push((float.clone(), vec![f(4), float.clone()]));
                return Some(out);
            }
            let p = f(s.coord + s.shadow as u8);
            out.push((ret.clone(), vec![p.clone()]));
            let bias = s.kind != "Rect" && !(s.shadow && s.kind == "2DArray");
            if bias {
                out.push((ret, vec![p, float]));
            }
        }
        "textureProj" if version >= 130 => {
            let ps: Vec<u8> = match (s.kind, s.shadow) {
                ("1D", false) => vec![2, 4],
                ("2D" | "Rect", false) => vec![3, 4],
                ("3D", false) => vec![4],
                ("1D" | "2D" | "Rect", true) => vec![4],
                _ => vec![],
            };
            for p in ps {
                out.push((ret.clone(), vec![f(p)]));
                if s.kind != "Rect" {
                    out.push((ret.clone(), vec![f(p), float.clone()]));
                }
            }
        }
        "textureLod" if version >= 130 => {
            let ok = !no_lod && !(s.shadow && matches!(s.kind, "Cube" | "2DArray" | "CubeArray"));
            if ok {
                out.push((ret, vec![f(s.coord + s.shadow as u8), float]));
            }
        }
        "textureGrad" if version >= 130 => {
            if !matches!(s.kind, "Buffer" | "MS" | "MSArray")
                && !(s.shadow && s.kind == "CubeArray")
            {
                let g = f(s.spatial);
                out.push((ret, vec![f(s.coord + s.shadow as u8), g.clone(), g]));
            }
        }
        "texelFetch" if version >= 130 => {
            if s.shadow || s.kind == "Cube" || s.kind == "CubeArray" {
                return Some(out);
            }
            let p = i(s.coord);
            match s.kind {
                "Rect" | "Buffer" => out.push((gvec4, vec![p])),
                "MS" | "MSArray" => out.push((gvec4, vec![p, int])),
                _ => out.push((gvec4, vec![p, int])),
            }
        }
        "textureSize" if version >= 130 => {
            let n = match s.kind {
                "Cube" => 2,
                "CubeArray" => 3,
                "Buffer" => 1,
                _ => s.spatial + s.array as u8,
            };
            if no_lod {
                out.push((i(n), vec![]));
            } else {
                out.push((i(n), vec![int]));
            }
        }
        // Legacy (removed from the core profile in 4.20; still accepted by
        // compilers for 1.50/3.30 core).
        "texture2D" if version < 420 && sampler == "sampler2D" => {
            out.push((gvec4.clone(), vec![f(2)]));
            out.push((gvec4, vec![f(2), float]));
        }
        "texture2DProj" if version < 420 && sampler == "sampler2D" => {
            for p in [3, 4] {
                out.push((gvec4.clone(), vec![f(p)]));
                out.push((gvec4.clone(), vec![f(p), float.clone()]));
            }
        }
        "texture2DLod" if version < 420 && sampler == "sampler2D" => {
            out.push((gvec4, vec![f(2), float]))
        }
        "texture3D" if version < 420 && sampler == "sampler3D" => {
            out.push((gvec4.clone(), vec![f(3)]));
            out.push((gvec4, vec![f(3), float]));
        }
        "textureCube" if version < 420 && sampler == "samplerCube" => {
            out.push((gvec4.clone(), vec![f(3)]));
            out.push((gvec4, vec![f(3), float]));
        }
        "texture2D" | "texture2DProj" | "texture2DLod" | "texture3D" | "textureCube"
            if version < 420 => {}
        _ => return None,
    }
    Some(out)
}

/// Built-in variable: `(type, writable)`. `None`: not modelled for this
/// stage/backend (its uses are `Unknown`, never errors).
pub(crate) fn variable(name: &str, fragment: bool, vulkan: bool) -> Option<(Ty, bool)> {
    use Base::*;
    let v4 = Ty::vector(Float, 4);
    let r = match (name, fragment) {
        ("gl_Position", false) => (v4, true),
        ("gl_PointSize", false) => (Ty::scalar(Float), true),
        ("gl_VertexID" | "gl_InstanceID", false) if !vulkan => (Ty::scalar(Int), false),
        ("gl_VertexIndex" | "gl_InstanceIndex", false) if vulkan => (Ty::scalar(Int), false),
        ("gl_FragCoord", true) => (v4, false),
        ("gl_FrontFacing", true) => (Ty::scalar(Bool), false),
        ("gl_PointCoord", true) => (Ty::vector(Float, 2), false),
        ("gl_PrimitiveID", true) => (Ty::scalar(Int), false),
        ("gl_FragDepth", true) => (Ty::scalar(Float), true),
        _ => return None,
    };
    Some(r)
}
