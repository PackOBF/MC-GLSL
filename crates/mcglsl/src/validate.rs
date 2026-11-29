//! Opt-in post-parse validation (cargo feature `validation`).
//!
//! Never run implicitly. Checks are conservative: a check only reports an
//! error when it is certain under *every* combination of preprocessor
//! branches. Supported checks:
//! * `break` outside a loop or `switch`, `continue` outside a loop,
//!   `case`/`default` outside a `switch`;
//! * `discard` outside fragment shaders;
//! * `return` with a value in a `void` function / without a value in a
//!   non-`void` function;
//! * duplicate parameter names in one function;
//! * use of an identifier that is declared nowhere: not in this file, not in
//!   the caller-supplied context (`ValidationOptions::extra_declared`, e.g.
//!   the stage's includes), not a GLSL built-in, not a macro.
//!
//! Not checked: types, overload resolution, constant expressions, interface
//! matching (planned).

use std::collections::HashSet;

use crate::ast::*;
use crate::visit::{walk, IdentRole, Visit};
use crate::{Category, Diagnostic, Shader, ShaderStage, SourceKind};

#[derive(Clone, Debug, Default)]
pub struct ValidationOptions {
    /// Names declared elsewhere in the compilation context (included files,
    /// injected defines).
    pub extra_declared: HashSet<String>,
    /// Report undeclared identifiers (requires a complete context for includes).
    pub check_undeclared: bool,
}

/// Validate a parsed shader. Returns semantic diagnostics (empty if none found).
pub fn validate(shader: &Shader, opts: &ValidationOptions) -> Vec<Diagnostic> {
    let mut v = Validator {
        shader,
        diags: Vec::new(),
        loop_depth: 0,
        switch_depth: 0,
        fn_void: None,
        declared: opts.extra_declared.clone(),
        uses: Vec::new(),
    };
    // Collect all declared names first (declarations may follow uses at file scope for functions).
    let mut c = Collector { names: &mut v.declared };
    walk::items(&mut c, &shader.items);
    walk::items(&mut v, &shader.items);
    let mut diags = v.diags;
    if opts.check_undeclared && !v.uses.iter().any(|_| false) {
        let declared = v.declared;
        for (name, span) in v.uses {
            if !declared.contains(&name) && !is_builtin(&name) {
                diags.push(
                    Diagnostic::error(Category::Semantic, "undeclared-identifier", format!("`{name}` is not declared"))
                        .with_location(shader.locate(span)),
                );
            }
        }
    }
    diags
}

struct Collector<'a> {
    names: &'a mut HashSet<String>,
}

impl Visit for Collector<'_> {
    fn visit_ident(&mut self, i: &Ident, role: IdentRole) {
        use IdentRole::*;
        if matches!(role, VarDecl | FunctionDecl | ParamDecl | StructDecl | BlockName | BlockInstance | MacroName | MacroParam) {
            self.names.insert(i.name.clone());
        }
    }
    fn visit_declaration(&mut self, d: &Declaration) {
        // Members of instance-less blocks are global names.
        if let DeclKind::Block { members, instance: None, .. } = &d.kind {
            collect_members(members, self.names);
        }
        walk::declaration(self, d)
    }
    fn visit_raw_tokens(&mut self, toks: &Vec<crate::lexer::Token>) {
        for t in toks {
            if let Some(n) = t.ident() {
                self.names.insert(n.to_string());
            }
        }
    }
}

fn collect_members(ms: &[MemberItem], names: &mut HashSet<String>) {
    for m in ms {
        match m {
            MemberItem::Member(m) => {
                for d in &m.declarators {
                    names.insert(d.name.name.clone());
                }
            }
            MemberItem::Conditional(c) => {
                for b in &c.branches {
                    if let BranchBody::Items(i) = &b.body {
                        collect_members(i, names);
                    }
                }
            }
            MemberItem::Directive(_) => {}
        }
    }
}

struct Validator<'a> {
    shader: &'a Shader,
    diags: Vec<Diagnostic>,
    loop_depth: u32,
    switch_depth: u32,
    fn_void: Option<bool>,
    declared: HashSet<String>,
    uses: Vec<(String, crate::Span)>,
}

impl Validator<'_> {
    fn err(&mut self, span: crate::Span, code: &'static str, msg: &str) {
        self.diags.push(Diagnostic::error(Category::Semantic, code, msg).with_location(self.shader.locate(span)));
    }
}

impl Visit for Validator<'_> {
    fn visit_function(&mut self, f: &FunctionDefinition) {
        let is_void = matches!(&f.prototype.return_type.ty.kind, TypeKind::Builtin(t) if t == "void")
            && f.prototype.return_type.ty.array.is_none();
        let mut seen = HashSet::new();
        for p in &f.prototype.params {
            if let Some(n) = &p.name {
                if !seen.insert(n.name.clone()) {
                    self.err(n.span, "duplicate-parameter", &format!("duplicate parameter `{}`", n.name));
                }
            }
        }
        self.fn_void = Some(is_void);
        walk::function(self, f);
        self.fn_void = None;
    }

    fn visit_stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Break if self.loop_depth == 0 && self.switch_depth == 0 => {
                self.err(s.span, "break-outside-loop", "`break` outside of a loop or switch")
            }
            StmtKind::Continue if self.loop_depth == 0 => self.err(s.span, "continue-outside-loop", "`continue` outside of a loop"),
            StmtKind::Case(_) | StmtKind::Default if self.switch_depth == 0 => {
                self.err(s.span, "case-outside-switch", "case label outside of a switch")
            }
            StmtKind::Discard if !matches!(self.shader.kind, SourceKind::Stage(ShaderStage::Fragment) | SourceKind::Include) => {
                self.err(s.span, "discard-outside-fragment", "`discard` is only allowed in fragment shaders")
            }
            StmtKind::Return(e) => match (self.fn_void, e) {
                (Some(true), Some(_)) => self.err(s.span, "return-value-in-void", "`void` function cannot return a value"),
                (Some(false), None) => self.err(s.span, "missing-return-value", "non-`void` function must return a value"),
                _ => {}
            },
            _ => {}
        }
        match &s.kind {
            StmtKind::While { .. } | StmtKind::DoWhile { .. } | StmtKind::For { .. } => {
                self.loop_depth += 1;
                walk::stmt(self, s);
                self.loop_depth -= 1;
            }
            StmtKind::Switch { .. } => {
                self.switch_depth += 1;
                walk::stmt(self, s);
                self.switch_depth -= 1;
            }
            _ => walk::stmt(self, s),
        }
    }

    fn visit_ident(&mut self, i: &Ident, role: IdentRole) {
        if matches!(role, IdentRole::VarRef | IdentRole::CallRef | IdentRole::TypeRef) {
            self.uses.push((i.name.clone(), i.span));
        }
    }
}

/// GLSL built-in names known to the validator (variables and functions).
fn is_builtin(n: &str) -> bool {
    n.starts_with("gl_")
        || n.starts_with("__")
        || BUILTIN_FUNCTIONS.contains(&n)
        || crate::keywords::type_keyword_version(n).is_some()
}

const BUILTIN_FUNCTIONS: &[&str] = &[
    "radians", "degrees", "sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh",
    "pow", "exp", "log", "exp2", "log2", "sqrt", "inversesqrt", "abs", "sign", "floor", "trunc", "round", "roundEven",
    "ceil", "fract", "mod", "modf", "min", "max", "clamp", "mix", "step", "smoothstep", "isnan", "isinf",
    "floatBitsToInt", "floatBitsToUint", "intBitsToFloat", "uintBitsToFloat", "fma", "frexp", "ldexp",
    "packUnorm2x16", "packSnorm2x16", "packUnorm4x8", "packSnorm4x8", "unpackUnorm2x16", "unpackSnorm2x16",
    "unpackUnorm4x8", "unpackSnorm4x8", "packHalf2x16", "unpackHalf2x16", "packDouble2x32", "unpackDouble2x32",
    "length", "distance", "dot", "cross", "normalize", "faceforward", "reflect", "refract", "ftransform",
    "matrixCompMult", "outerProduct", "transpose", "determinant", "inverse", "lessThan", "lessThanEqual",
    "greaterThan", "greaterThanEqual", "equal", "notEqual", "any", "all", "not", "uaddCarry", "usubBorrow",
    "umulExtended", "imulExtended", "bitfieldExtract", "bitfieldInsert", "bitfieldReverse", "bitCount", "findLSB",
    "findMSB", "textureSize", "textureQueryLod", "textureQueryLevels", "textureSamples", "texture", "textureProj",
    "textureLod", "textureOffset", "texelFetch", "texelFetchOffset", "textureProjOffset", "textureLodOffset",
    "textureProjLod", "textureProjLodOffset", "textureGrad", "textureGradOffset", "textureProjGrad",
    "textureProjGradOffset", "textureGather", "textureGatherOffset", "textureGatherOffsets", "texture1D",
    "texture2D", "texture3D", "textureCube", "shadow2D", "texture2DLod", "texture2DProj", "dFdx", "dFdy", "fwidth",
    "dFdxFine", "dFdyFine", "dFdxCoarse", "dFdyCoarse", "fwidthFine", "fwidthCoarse", "interpolateAtCentroid",
    "interpolateAtSample", "interpolateAtOffset", "noise1", "noise2", "noise3", "noise4", "EmitStreamVertex",
    "EndStreamPrimitive", "EmitVertex", "EndPrimitive", "barrier", "memoryBarrier", "groupMemoryBarrier",
    "atomicAdd", "atomicMin", "atomicMax", "atomicAnd", "atomicOr", "atomicXor", "atomicExchange", "atomicCompSwap",
    "imageLoad", "imageStore", "imageSize", "imageAtomicAdd", "defined",
];
