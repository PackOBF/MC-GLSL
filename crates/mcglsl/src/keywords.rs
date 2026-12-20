//! Keyword classification.
//!
//! The parser decides keyword status, not the lexer, because the GLSL keyword
//! set depends on the language version:
//! * Built-in type names are keywords from the version that introduced them
//!   (e.g. `double` from 4.00). Below that version they are parsed as ordinary
//!   identifiers (a [`crate::ast::TypeKind::Named`] type), which still parses
//!   any shader that enables them through an extension.
//! * Qualifiers introduced after GLSL 1.50 (`sample`, `patch`, `buffer`,
//!   `shared`, `subroutine`, `precise`, memory qualifiers) are recognised
//!   contextually: as a qualifier only where a qualifier can start and the next
//!   token can continue a declaration.

/// Keywords that are always reserved (GLSL >= 1.30 core set used by Minecraft).
pub const CORE_KEYWORDS: &[&str] = &[
    "attribute", "const", "uniform", "varying", "layout", "centroid", "flat", "smooth", "noperspective",
    "break", "continue", "do", "for", "while", "switch", "case", "default", "if", "else", "in", "out",
    "inout", "true", "false", "invariant", "discard", "return", "struct", "precision", "highp", "mediump",
    "lowp",
];

/// Qualifiers that are keywords only in newer versions; recognised contextually.
pub const LATE_QUALIFIERS: &[&str] = &[
    "sample", "patch", "buffer", "shared", "subroutine", "precise", "coherent", "volatile", "restrict",
    "readonly", "writeonly",
];

/// Single-keyword qualifiers (always or late).
pub fn is_qualifier_word(w: &str) -> bool {
    matches!(
        w,
        "const" | "in" | "out" | "inout" | "uniform" | "attribute" | "varying" | "centroid" | "flat" | "smooth"
            | "noperspective" | "invariant" | "highp" | "mediump" | "lowp"
    ) || LATE_QUALIFIERS.contains(&w)
}

/// Minimum `#version` at which `w` is a built-in type keyword.
pub fn type_keyword_version(w: &str) -> Option<u32> {
    let base = match w {
        "void" | "bool" | "int" | "float" | "vec2" | "vec3" | "vec4" | "bvec2" | "bvec3" | "bvec4" | "ivec2"
        | "ivec3" | "ivec4" | "mat2" | "mat3" | "mat4" | "sampler1D" | "sampler2D" | "sampler3D" | "samplerCube"
        | "sampler1DShadow" | "sampler2DShadow" => 110,
        "mat2x2" | "mat2x3" | "mat2x4" | "mat3x2" | "mat3x3" | "mat3x4" | "mat4x2" | "mat4x3" | "mat4x4" => 120,
        "uint" | "uvec2" | "uvec3" | "uvec4" | "samplerCubeShadow" | "sampler1DArray" | "sampler2DArray"
        | "sampler1DArrayShadow" | "sampler2DArrayShadow" | "isampler1D" | "isampler2D" | "isampler3D"
        | "isamplerCube" | "isampler1DArray" | "isampler2DArray" | "usampler1D" | "usampler2D" | "usampler3D"
        | "usamplerCube" | "usampler1DArray" | "usampler2DArray" => 130,
        "sampler2DRect" | "sampler2DRectShadow" | "samplerBuffer" | "isampler2DRect" | "usampler2DRect"
        | "isamplerBuffer" | "usamplerBuffer" => 140,
        "sampler2DMS" | "sampler2DMSArray" | "isampler2DMS" | "isampler2DMSArray" | "usampler2DMS"
        | "usampler2DMSArray" => 150,
        "double" | "dvec2" | "dvec3" | "dvec4" | "dmat2" | "dmat3" | "dmat4" | "dmat2x2" | "dmat2x3" | "dmat2x4"
        | "dmat3x2" | "dmat3x3" | "dmat3x4" | "dmat4x2" | "dmat4x3" | "dmat4x4" | "samplerCubeArray"
        | "samplerCubeArrayShadow" | "isamplerCubeArray" | "usamplerCubeArray" => 400,
        "atomic_uint" => 420,
        _ => 0,
    };
    if base != 0 {
        return Some(base);
    }
    let img = w.strip_prefix('i').or_else(|| w.strip_prefix('u')).unwrap_or(w);
    if let Some(rest) = img.strip_prefix("image") {
        if matches!(
            rest,
            "1D" | "2D" | "3D" | "Cube" | "2DRect" | "1DArray" | "2DArray" | "CubeArray" | "Buffer" | "2DMS"
                | "2DMSArray"
        ) {
            return Some(420);
        }
    }
    None
}

/// Return whether the spelling names a built-in type in the given GLSL version.
pub fn is_type_keyword(w: &str, version: u32) -> bool {
    type_keyword_version(w).is_some_and(|v| version >= v)
}

/// Words that are keywords or reserved for future use in some GLSL version
/// (desktop 4.60 and ES 3.20). Generated identifiers must avoid all of these.
pub const RESERVED_WORDS: &[&str] = &[
    "asm", "class", "union", "enum", "typedef", "template", "this", "resource", "goto", "inline", "noinline",
    "public", "static", "extern", "external", "interface", "long", "short", "half", "fixed", "unsigned",
    "superp", "input", "output", "hvec2", "hvec3", "hvec4", "fvec2", "fvec3", "fvec4", "sampler3DRect",
    "filter", "sizeof", "cast", "namespace", "using", "common", "partition", "active", "image1DShadow",
    "image2DShadow", "image1DArrayShadow", "image2DArrayShadow", "imageBuffer", "iimageBuffer",
    "uimageBuffer", "row_major", "packed", "lowp", "mediump", "highp", "precision", "sampler", "texture1D",
    "texture2D", "texture3D", "textureCube", "subpassInput", "isubpassInput", "usubpassInput", "subpassInputMS",
    "isubpassInputMS", "usubpassInputMS", "demote", "terminateInvocation",
];

/// True if `w` must never be used as a user identifier (keyword in any
/// supported version, reserved word, or starts with `gl_` / contains `__`).
pub fn is_reserved_identifier(w: &str) -> bool {
    CORE_KEYWORDS.contains(&w)
        || LATE_QUALIFIERS.contains(&w)
        || RESERVED_WORDS.contains(&w)
        || type_keyword_version(w).is_some()
        || w.starts_with("gl_")
        || w.contains("__")
        || w == "defined"
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(is_type_keyword("vec4", 150));
        assert!(!is_type_keyword("double", 150));
        assert!(is_type_keyword("double", 400));
        assert!(is_type_keyword("uimage2D", 450));
        assert!(!is_type_keyword("sampler", 450));
        assert!(is_reserved_identifier("gl_Foo"));
        assert!(is_reserved_identifier("a__b"));
        assert!(!is_reserved_identifier("a"));
    }
}
