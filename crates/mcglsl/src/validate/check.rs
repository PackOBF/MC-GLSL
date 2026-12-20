//! Strict semantic checks of one fully preprocessed translation unit.
//!
//! The input is the text a compiler sees for one compilation variant (see
//! [`super::pp`]): no conditionals, no macros, every include expanded. In
//! that setting name resolution is exact, so the checker can be strict.
//! It still never guesses: every rule that depends on something it does not
//! model yields [`Ty::Unknown`], and an expression with an `Unknown` operand
//! is never reported.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::diag::{Category, Diagnostic, Span};
use crate::types::{Base, Ty};
use crate::ShaderStage;

use super::sigs::{self, Pat};

/// Language environment of the unit.
#[derive(Clone, Debug)]
pub(crate) struct Env {
    pub version: u32,
    pub es: bool,
    pub stage: ShaderStage,
    /// Vulkan semantics (Shaderc / glslang `-V`).
    pub vulkan: bool,
    /// An `#extension` other than the interface-only ones is enabled:
    /// version-dependent availability is then not reported.
    pub extensions: bool,
    pub check_undeclared: bool,
    pub extra_declared: HashSet<String>,
    pub fragment_source: bool,
}

impl Env {
    fn conv(&self, from: Base, to: Base) -> bool {
        use Base::*;
        if from == to {
            return true;
        }
        if self.es || self.version < 120 {
            return false;
        }
        match (from, to) {
            (Int | Uint, Float) => true,
            (Int, Uint) => self.version >= 400,
            (Int | Uint | Float, Double) => self.version >= 400,
            _ => false,
        }
    }
}

/// A stage input or output.
#[derive(Clone, Debug)]
pub(crate) struct IoVar {
    pub name: String,
    pub ty: Ty,
    /// `flat`, `smooth` or `noperspective` (`smooth` when absent).
    pub interp: &'static str,
    pub location: Option<i64>,
    pub complex_layout: bool,
    pub span: Span,
    /// Statically referenced in some function.
    pub used: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BlockLayout {
    packing: &'static str,
    row_major: bool,
}

impl BlockLayout {
    fn apply(mut self, qualifiers: &[Qualifier]) -> Self {
        for q in qualifiers {
            let Qualifier::Layout(items, _) = q else {
                continue;
            };
            for item in items {
                match item.name.name.as_str() {
                    "std140" => self.packing = "std140",
                    "std430" => self.packing = "std430",
                    "shared" => self.packing = "shared",
                    "packed" => self.packing = "packed",
                    "row_major" => self.row_major = true,
                    "column_major" => self.row_major = false,
                    _ => {}
                }
            }
        }
        self
    }
}

#[derive(Clone, Debug)]
pub(crate) struct BlockInfo {
    pub name: String,
    pub storage: String,
    pub layout: BlockLayout,
    pub members: Vec<(String, Ty)>,
    pub span: Span,
}

/// Declared interface of a stage (for linking and Minecraft checks).
#[derive(Clone, Debug, Default)]
pub(crate) struct Interface {
    pub ins: Vec<IoVar>,
    pub outs: Vec<IoVar>,
    /// Default-block uniforms (samplers included).
    pub uniforms: Vec<(String, Ty, Span)>,
    pub blocks: Vec<BlockInfo>,
    pub has_main: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum VarKind {
    Local,
    Const,
    Uniform,
    In,
    Out,
    Buffer,
    ConstParam,
    Param,
}

#[derive(Clone, Debug)]
struct Var {
    ty: Ty,
    kind: VarKind,
    konst: Option<i64>,
    /// Index into `Interface::ins` for global inputs.
    input: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParamMode {
    In,
    Out,
    InOut,
}

#[derive(Clone, Debug)]
struct FnSig {
    params: Vec<(Ty, ParamMode)>,
    ret: Ty,
    defined: bool,
}

#[derive(Clone, Debug)]
enum Entry {
    Var(Var),
    Func(Vec<FnSig>),
    /// A struct type name.
    Type,
}

enum Lv {
    Ok,
    Unknown,
    Err(String),
}

pub(crate) struct Checker<'e> {
    env: &'e Env,
    scopes: Vec<HashMap<String, Entry>>,
    /// Struct members by type key (`None`: declared more than once).
    structs: HashMap<String, Option<Vec<(String, Ty)>>>,
    ret: Option<Ty>,
    loop_depth: usize,
    switch_depth: usize,
    uniform_layout: BlockLayout,
    pub diags: Vec<(Span, Diagnostic)>,
    pub iface: Interface,
    /// User functions that share a name with a built-in.
    user_builtins: HashSet<String>,
}

fn qual_words(qs: &[Qualifier]) -> Vec<&str> {
    qs.iter()
        .filter_map(|q| match q {
            Qualifier::Keyword(k) => Some(k.as_str()),
            _ => None,
        })
        .collect()
}

fn has_layout(qs: &[Qualifier], name: &str) -> bool {
    qs.iter()
        .any(|q| matches!(q, Qualifier::Layout(ls, _) if ls.iter().any(|l| l.name.name == name)))
}

fn layout_location(qs: &[Qualifier]) -> Option<i64> {
    for q in qs {
        if let Qualifier::Layout(ls, _) = q {
            for l in ls {
                if l.name.name == "location" {
                    if let Some(Expr {
                        kind: ExprKind::Int(i),
                        ..
                    }) = &l.value
                    {
                        return i.value.map(|v| v as i64);
                    }
                }
            }
        }
    }
    None
}

pub(crate) fn ty_name(t: &Ty) -> String {
    match t {
        Ty::Unknown => "?".into(),
        Ty::Void => "void".into(),
        Ty::Num { base, cols, rows } => {
            let (s, p) = match base {
                Base::Float => ("float", ""),
                Base::Double => ("double", "d"),
                Base::Int => ("int", "i"),
                Base::Uint => ("uint", "u"),
                Base::Bool => ("bool", "b"),
            };
            match (cols, rows) {
                (1, 1) => s.into(),
                (1, n) => format!("{p}vec{n}"),
                (c, r) if c == r => format!("{p}mat{c}"),
                (c, r) => format!("{p}mat{c}x{r}"),
            }
        }
        Ty::Struct(s) => s
            .strip_prefix("{block}")
            .map_or_else(|| s.clone(), |b| format!("block {b}")),
        Ty::Array(t, n) => format!(
            "{}[{}]",
            ty_name(t),
            n.map_or(String::new(), |n| n.to_string())
        ),
        Ty::Opaque(s) => s.clone(),
    }
}

fn num(t: &Ty) -> Option<(Base, u8, u8)> {
    match t {
        Ty::Num { base, cols, rows } => Some((*base, *cols, *rows)),
        _ => None,
    }
}

fn mk(base: Base, cols: u8, rows: u8) -> Ty {
    Ty::Num { base, cols, rows }
}

fn is_int(b: Base) -> bool {
    matches!(b, Base::Int | Base::Uint)
}

impl<'e> Checker<'e> {
    pub fn new(env: &'e Env) -> Self {
        Checker {
            env,
            scopes: vec![HashMap::new()],
            structs: HashMap::new(),
            ret: None,
            loop_depth: 0,
            switch_depth: 0,
            uniform_layout: BlockLayout {
                packing: if env.vulkan { "std140" } else { "shared" },
                row_major: false,
            },
            diags: Vec::new(),
            iface: Interface::default(),
            user_builtins: HashSet::new(),
        }
    }

    fn err(&mut self, span: Span, code: &'static str, msg: impl Into<String>) {
        self.diags
            .push((span, Diagnostic::error(Category::Semantic, code, msg)));
    }

    fn lookup(&self, n: &str) -> Option<&Entry> {
        self.scopes.iter().rev().find_map(|s| s.get(n))
    }

    fn declare(&mut self, id: &Ident, e: Entry) {
        let top = self.scopes.last_mut().unwrap();
        if let Some(old) = top.get(&id.name) {
            let ok = matches!((old, &e), (Entry::Func(_), Entry::Func(_)));
            if !ok && !id.name.starts_with("gl_") {
                let msg = format!("`{}` is already declared in this scope", id.name);
                self.err(id.span, "redeclaration", msg);
                return;
            }
        }
        self.scopes.last_mut().unwrap().insert(id.name.clone(), e);
    }

    fn push(&mut self) {
        self.scopes.push(HashMap::new());
    }
    fn pop(&mut self) {
        self.scopes.pop();
    }

    fn unavailable(&mut self, span: Span, required: u32, what: &str) {
        if self.env.version < required && !self.env.extensions && !self.env.es {
            self.err(
                span,
                "version-feature",
                format!(
                    "{what} requires GLSL {required} (unit is `#version {}`)",
                    self.env.version
                ),
            );
        }
    }

    // --- types ---------------------------------------------------------

    fn spec(&mut self, t: &TypeSpecifier) -> Ty {
        let base = match &t.kind {
            TypeKind::Builtin(k) => match Ty::from_keyword(k) {
                Ty::Unknown => Ty::Unknown,
                t => t,
            },
            TypeKind::Named(n) => match self.lookup(&n.name) {
                Some(Entry::Type) => match self.structs.get(&n.name) {
                    Some(Some(_)) => Ty::Struct(n.name.clone()),
                    _ => Ty::Unknown,
                },
                Some(_) => {
                    let msg = format!("`{}` is not a type", n.name);
                    self.err(n.span, "not-a-type", msg);
                    Ty::Unknown
                }
                None if self.env.vulkan
                    && matches!(
                        n.name.as_str(),
                        "subpassInput"
                            | "isubpassInput"
                            | "usubpassInput"
                            | "subpassInputMS"
                            | "isubpassInputMS"
                            | "usubpassInputMS"
                    ) =>
                {
                    Ty::Opaque(n.name.clone())
                }
                None => {
                    match crate::keywords::type_keyword_version(&n.name) {
                        Some(v) => self.unavailable(n.span, v, &format!("type `{}`", n.name)),
                        None if self.env.extensions
                            || self.env.extra_declared.contains(&n.name) => {}
                        None => {
                            let msg = format!("unknown type `{}`", n.name);
                            self.err(n.span, "undeclared-type", msg);
                        }
                    }
                    Ty::Unknown
                }
            },
            TypeKind::Struct(s) => self.struct_spec(s),
        };
        self.with_array(base, t.array.as_ref())
    }

    fn struct_spec(&mut self, s: &StructSpecifier) -> Ty {
        let mut members = Vec::new();
        let mut seen = HashSet::new();
        self.members(&s.members, &mut members, &mut seen);
        let Some(n) = &s.name else { return Ty::Unknown };
        let known = !members.iter().any(|(_, t): &(String, Ty)| !t.is_known());
        let entry = if self.structs.contains_key(&n.name) {
            None
        } else {
            known.then_some(members)
        };
        self.structs.insert(n.name.clone(), entry);
        self.declare(n, Entry::Type);
        Ty::Struct(n.name.clone())
    }

    fn members(
        &mut self,
        ms: &[MemberItem],
        out: &mut Vec<(String, Ty)>,
        seen: &mut HashSet<String>,
    ) {
        for m in ms {
            match m {
                MemberItem::Member(sm) => {
                    let base = self.spec(&sm.ty.ty);
                    for d in &sm.declarators {
                        let t = self.with_array(base.clone(), d.array.as_ref());
                        if !seen.insert(d.name.name.clone()) {
                            let msg = format!("duplicate member `{}`", d.name.name);
                            self.err(d.name.span, "redeclaration", msg);
                        }
                        out.push((d.name.name.clone(), t));
                    }
                }
                MemberItem::Directive(_) => {}
                MemberItem::Conditional(_) => out.push((String::new(), Ty::Unknown)),
            }
        }
    }

    fn with_array(&mut self, t: Ty, a: Option<&ArraySpec>) -> Ty {
        let Some(a) = a else { return t };
        let mut t = t;
        for d in a.dims.iter().rev() {
            let n = match d {
                Some(e) => {
                    self.expr(e);
                    match self.const_int(e) {
                        Some(n) if n <= 0 => {
                            self.err(
                                e.span,
                                "array-size",
                                format!("array size must be positive, got {n}"),
                            );
                            None
                        }
                        Some(n) => u32::try_from(n).ok(),
                        None => None,
                    }
                }
                None => None,
            };
            if !t.is_known() {
                return Ty::Unknown;
            }
            t = Ty::Array(Box::new(t), n);
        }
        t
    }

    fn const_int(&self, e: &Expr) -> Option<i64> {
        self.constant(e).map(|(value, _)| value)
    }

    fn constant(&self, e: &Expr) -> Option<(i64, Base)> {
        crate::grow(|| match &e.kind {
            ExprKind::Int(i) if i.unsigned => Some((i64::from(i.value?), Base::Uint)),
            ExprKind::Int(i) => Some((i64::from(i.value? as i32), Base::Int)),
            ExprKind::Unary(UnaryOp::Minus, x) => {
                let (n, base) = self.constant(x)?;
                // Unsigned negation wraps. This evaluator only uses arithmetic
                // results whose exact values fit the operand type.
                (base == Base::Int).then_some(())?;
                Some((i64::from(i32::try_from(n).ok()?.checked_neg()?), base))
            }
            ExprKind::Unary(UnaryOp::Plus, x) => self.constant(x),
            ExprKind::Binary(op, a, b) => {
                let ((a, base), (b, rhs)) = (self.constant(a)?, self.constant(b)?);
                (base == rhs).then_some(())?;
                let n = match op {
                    BinaryOp::Add => a.checked_add(b),
                    BinaryOp::Sub => a.checked_sub(b),
                    BinaryOp::Mul => a.checked_mul(b),
                    BinaryOp::Div => a.checked_div(b),
                    _ => None,
                }?;
                match base {
                    Base::Int => i32::try_from(n).ok().map(|n| (i64::from(n), base)),
                    Base::Uint => u32::try_from(n).ok().map(|n| (i64::from(n), base)),
                    _ => None,
                }
            }
            ExprKind::Ident(i) => match self.lookup(&i.name) {
                Some(Entry::Var(v)) if v.kind == VarKind::Const => Some((v.konst?, v.ty.base()?)),
                _ => None,
            },
            _ => None,
        })
    }

    /// Can a value of type `from` be used where `to` is expected (with the
    /// implicit conversions of the version)? `None`: unknown.
    fn convertible(&self, from: &Ty, to: &Ty) -> Option<bool> {
        if !from.is_known() || !to.is_known() || (self.env.es && from != to) {
            return None;
        }
        Some(match (from, to) {
            (
                Ty::Num {
                    base: a,
                    cols: c1,
                    rows: r1,
                },
                Ty::Num {
                    base: b,
                    cols: c2,
                    rows: r2,
                },
            ) => {
                c1 == c2
                    && r1 == r2
                    && (a == b
                        || ((*c1 == 1 || matches!(b, Base::Double)) && self.env.conv(*a, *b)))
            }
            (Ty::Array(a, n), Ty::Array(b, m)) => {
                if let (Some(n), Some(m)) = (n, m) {
                    if n != m {
                        return Some(false);
                    }
                }
                if self.convertible(a, b) == Some(false) || self.convertible(b, a) == Some(false) {
                    return Some(false);
                }
                return (n.is_some() && m.is_some() && a == b).then_some(true);
            }
            _ => from == to,
        })
    }

    // --- external declarations ------------------------------------------

    pub fn unit(&mut self, items: &[ExternalItem]) {
        for it in items {
            match it {
                ExternalItem::Declaration(d) => self.declaration(d, true),
                ExternalItem::Function(f) => self.function(f),
                ExternalItem::Directive(_) | ExternalItem::Empty(_) => {}
                ExternalItem::Conditional(_) | ExternalItem::MacroBlock(_) => {}
            }
        }
    }

    fn params(&mut self, p: &FunctionPrototype) -> Vec<(Ty, ParamMode)> {
        p.params
            .iter()
            .map(|pa| {
                let t = self.spec(&pa.ty);
                let t = self.with_array(t, pa.array.as_ref());
                let q = qual_words(&pa.qualifiers);
                let mode = match () {
                    _ if q.contains(&"inout") => ParamMode::InOut,
                    _ if q.contains(&"out") => ParamMode::Out,
                    _ => ParamMode::In,
                };
                (t, mode)
            })
            .collect()
    }

    fn proto(&mut self, p: &FunctionPrototype, defined: bool) -> Ty {
        let ret = self.spec(&p.return_type.ty);
        let params = self.params(p);
        if p.name.name == "main" {
            if ret != Ty::Void && ret.is_known() {
                self.err(p.name.span, "main-signature", "`main` must return `void`");
            }
            let void_only =
                params.len() == 1 && params[0].0 == Ty::Void && p.params[0].name.is_none();
            if !params.is_empty() && !void_only {
                self.err(
                    p.name.span,
                    "main-signature",
                    "`main` cannot take parameters",
                );
            }
            if defined {
                self.iface.has_main = true;
            }
        }
        let params = if params.len() == 1 && params[0].0 == Ty::Void {
            Vec::new()
        } else {
            params
        };
        if crate::builtins::is_builtin_function(&p.name.name) {
            self.user_builtins.insert(p.name.name.clone());
        }
        let global = &mut self.scopes[0];
        match global.get_mut(&p.name.name) {
            Some(Entry::Func(sigs)) => {
                let known = params.iter().all(|(t, _)| t.is_known());
                let same = sigs.iter().position(|s| {
                    known
                        && s.params
                            .iter()
                            .map(|x| &x.0)
                            .eq(params.iter().map(|x| &x.0))
                });
                match same {
                    Some(i) => {
                        let (old_ret, old_def) = (sigs[i].ret.clone(), sigs[i].defined);
                        sigs[i].defined |= defined;
                        if old_ret.is_known() && ret.is_known() && old_ret != ret {
                            let msg = format!(
                                "`{}` redeclared with a different return type",
                                p.name.name
                            );
                            self.err(p.name.span, "overload-return-type", msg);
                        } else if old_def && defined {
                            let msg = format!("function `{}` already has a body", p.name.name);
                            self.err(p.name.span, "function-redefinition", msg);
                        }
                    }
                    None => sigs.push(FnSig {
                        params,
                        ret: ret.clone(),
                        defined,
                    }),
                }
            }
            Some(_) => {
                let msg = format!("`{}` is already declared as a non-function", p.name.name);
                self.err(p.name.span, "redeclaration", msg);
            }
            None => {
                global.insert(
                    p.name.name.clone(),
                    Entry::Func(vec![FnSig {
                        params,
                        ret: ret.clone(),
                        defined,
                    }]),
                );
            }
        }
        ret
    }

    fn function(&mut self, f: &FunctionDefinition) {
        let ret = self.proto(&f.prototype, true);
        self.push();
        let mut seen = HashSet::new();
        for p in &f.prototype.params {
            let Some(n) = &p.name else { continue };
            if !seen.insert(&n.name) {
                self.err(
                    n.span,
                    "duplicate-parameter",
                    format!("duplicate parameter `{}`", n.name),
                );
                continue;
            }
            let t = self.spec(&p.ty);
            let t = self.with_array(t, p.array.as_ref());
            let q = qual_words(&p.qualifiers);
            let kind = if q.contains(&"const") {
                VarKind::ConstParam
            } else {
                VarKind::Param
            };
            self.declare(
                n,
                Entry::Var(Var {
                    ty: t,
                    kind,
                    konst: None,
                    input: None,
                }),
            );
        }
        self.ret = Some(ret);
        // The body shares the parameters' scope.
        for s in &f.body.stmts {
            self.stmt(s);
        }
        self.ret = None;
        self.pop();
    }

    fn declaration(&mut self, d: &Declaration, global: bool) {
        match &d.kind {
            DeclKind::Variables { ty, declarators } => {
                let base = self.spec(&ty.ty);
                let q = qual_words(&ty.qualifiers);
                let frag = self.env.stage == ShaderStage::Fragment;
                let kind = if q.contains(&"const") {
                    VarKind::Const
                } else if q.contains(&"uniform") {
                    VarKind::Uniform
                } else if q.contains(&"in")
                    || q.contains(&"attribute")
                    || (q.contains(&"varying") && frag)
                {
                    VarKind::In
                } else if q.contains(&"out") || q.contains(&"varying") {
                    VarKind::Out
                } else if q.contains(&"buffer") || q.contains(&"shared") {
                    VarKind::Buffer
                } else {
                    VarKind::Local
                };
                let interp = if q.contains(&"flat") {
                    "flat"
                } else if q.contains(&"noperspective") {
                    "noperspective"
                } else {
                    "smooth"
                };
                let loc = layout_location(&ty.qualifiers);
                for dc in declarators {
                    let mut t = self.with_array(base.clone(), dc.array.as_ref());
                    let mut konst = None;
                    match &dc.init {
                        Some(Initializer::Expr(e)) => {
                            let it = self.expr(e);
                            if let (Ty::Array(el, None), Ty::Array(el2, Some(n))) = (&t, &it) {
                                if el == el2 {
                                    t = Ty::Array(el.clone(), Some(*n));
                                }
                            }
                            if self.convertible(&it, &t) == Some(false) {
                                let msg = format!(
                                    "cannot initialize `{}` of type {} with {}",
                                    dc.name.name,
                                    ty_name(&t),
                                    ty_name(&it)
                                );
                                self.err(e.span, "type-mismatch", msg);
                            }
                            if kind == VarKind::Const
                                && t == it
                                && matches!(
                                    t,
                                    Ty::Num {
                                        base: Base::Int | Base::Uint,
                                        cols: 1,
                                        rows: 1
                                    }
                                )
                                && !has_layout(&ty.qualifiers, "constant_id")
                            {
                                konst = self.const_int(e);
                            }
                        }
                        Some(init @ Initializer::List(items, _)) => {
                            if let Ty::Array(element, None) = &t {
                                t = Ty::Array(element.clone(), u32::try_from(items.len()).ok());
                            }
                            self.initializer(init, &t);
                        }
                        None if kind == VarKind::Const => {
                            let msg =
                                format!("`const` variable `{}` must be initialized", dc.name.name);
                            self.err(dc.name.span, "const-uninitialized", msg);
                        }
                        None => {}
                    }
                    let complex_layout = has_layout(&ty.qualifiers, "component")
                        || (loc.is_none() && has_layout(&ty.qualifiers, "location"));
                    let mut input = None;
                    if global {
                        let io = IoVar {
                            name: dc.name.name.clone(),
                            ty: t.clone(),
                            interp,
                            location: loc,
                            complex_layout,
                            span: dc.name.span,
                            used: false,
                        };
                        match kind {
                            VarKind::In => {
                                input = Some(self.iface.ins.len());
                                self.iface.ins.push(io);
                            }
                            VarKind::Out => self.iface.outs.push(io),
                            VarKind::Uniform => self.iface.uniforms.push((
                                dc.name.name.clone(),
                                t.clone(),
                                dc.name.span,
                            )),
                            _ => {}
                        }
                    }
                    let kind = if !global
                        && matches!(kind, VarKind::In | VarKind::Out | VarKind::Uniform)
                    {
                        VarKind::Local
                    } else {
                        kind
                    };
                    self.declare(
                        &dc.name,
                        Entry::Var(Var {
                            ty: t,
                            kind,
                            konst,
                            input,
                        }),
                    );
                }
            }
            DeclKind::Prototype(p) => {
                self.proto(p, false);
            }
            DeclKind::Block {
                qualifiers,
                name,
                members,
                instance,
            } => {
                let mut ms = Vec::new();
                let mut seen = HashSet::new();
                self.members(members, &mut ms, &mut seen);
                let q = qual_words(qualifiers);
                let storage = ["uniform", "buffer", "in", "out"]
                    .into_iter()
                    .find(|s| q.contains(s))
                    .unwrap_or("")
                    .to_string();
                match storage.as_str() {
                    "uniform" => self.unavailable(name.span, 140, "uniform block"),
                    "in" | "out" => self.unavailable(name.span, 150, "interface block"),
                    "buffer" => self.unavailable(name.span, 430, "storage block"),
                    _ => {}
                }
                let kind = match storage.as_str() {
                    "uniform" => VarKind::Uniform,
                    "in" => VarKind::In,
                    "out" => VarKind::Out,
                    _ => VarKind::Buffer,
                };
                if global && !name.name.starts_with("gl_") {
                    self.iface.blocks.push(BlockInfo {
                        name: name.name.clone(),
                        storage: storage.clone(),
                        layout: self.uniform_layout.apply(qualifiers),
                        members: ms.clone(),
                        span: name.span,
                    });
                }
                let key = format!("{{block}}{}", name.name);
                let known = ms.iter().all(|(_, t)| t.is_known());
                match instance {
                    Some((inst, arr)) => {
                        self.structs.insert(key.clone(), known.then_some(ms));
                        let t = self.with_array(Ty::Struct(key), arr.as_ref());
                        self.declare(
                            inst,
                            Entry::Var(Var {
                                ty: t,
                                kind,
                                konst: None,
                                input: None,
                            }),
                        );
                    }
                    None => {
                        for (m, t) in ms {
                            if m.is_empty() {
                                continue;
                            }
                            let id = Ident {
                                name: m,
                                span: name.span,
                                id: name.id,
                            };
                            self.declare(
                                &id,
                                Entry::Var(Var {
                                    ty: t,
                                    kind,
                                    konst: None,
                                    input: None,
                                }),
                            );
                        }
                    }
                }
            }
            DeclKind::QualifierOnly(qs) if global && qual_words(qs).contains(&"uniform") => {
                self.uniform_layout = self.uniform_layout.apply(qs);
            }
            DeclKind::Precision { .. }
            | DeclKind::QualifierOnly(_)
            | DeclKind::Redeclare { .. } => {}
        }
    }

    fn initializer(&mut self, init: &Initializer, ty: &Ty) {
        crate::grow(|| match init {
            Initializer::Expr(expr) => {
                let actual = self.expr(expr);
                if self.convertible(&actual, ty) == Some(false) {
                    self.err(
                        expr.span,
                        "type-mismatch",
                        format!(
                            "initializer element is {}, expected {}",
                            ty_name(&actual),
                            ty_name(ty)
                        ),
                    );
                }
            }
            Initializer::List(items, span) => {
                self.unavailable(*span, 420, "initializer list");
                let (size, types): (Option<usize>, Vec<_>) = match ty {
                    Ty::Array(element, n) => (
                        n.map(|n| n as usize),
                        vec![(**element).clone(); items.len()],
                    ),
                    Ty::Struct(name) => match self.structs.get(name) {
                        Some(Some(members)) => (
                            Some(members.len()),
                            members.iter().map(|(_, ty)| ty.clone()).collect(),
                        ),
                        _ => (None, Vec::new()),
                    },
                    Ty::Num { base, cols, rows } if *cols > 1 => (
                        Some(*cols as usize),
                        vec![Ty::vector(*base, *rows); *cols as usize],
                    ),
                    Ty::Num {
                        base,
                        cols: 1,
                        rows,
                    } if *rows > 1 => (
                        Some(*rows as usize),
                        vec![Ty::scalar(*base); *rows as usize],
                    ),
                    Ty::Unknown => (None, Vec::new()),
                    _ => {
                        self.err(
                            *span,
                            "type-mismatch",
                            format!("{} cannot be initialized with a list", ty_name(ty)),
                        );
                        (None, Vec::new())
                    }
                };
                if let Some(size) = size {
                    if size != items.len() {
                        self.err(
                            *span,
                            "type-mismatch",
                            format!(
                                "initializer of {} has {} elements, expected {size}",
                                ty_name(ty),
                                items.len()
                            ),
                        );
                    }
                }
                for (i, item) in items.iter().enumerate() {
                    self.initializer(item, types.get(i).unwrap_or(&Ty::Unknown));
                }
            }
        });
    }

    // --- statements -------------------------------------------------------

    fn cond_bool(&mut self, e: &Expr, what: &str) {
        let t = self.expr(e);
        if t.is_known() && t != Ty::scalar(Base::Bool) {
            let msg = format!("{what} must be a scalar `bool`, found {}", ty_name(&t));
            self.err(e.span, "condition-type", msg);
        }
    }

    fn condition(&mut self, c: &Condition, what: &str) {
        match c {
            Condition::Expr(e) => self.cond_bool(e, what),
            Condition::Decl { ty, name, init } => {
                let t = self.spec(&ty.ty);
                self.initializer(init, &t);
                if t.is_known() && t != Ty::scalar(Base::Bool) {
                    let msg = format!("{what} must be a scalar `bool`, found {}", ty_name(&t));
                    self.err(name.span, "condition-type", msg);
                }
                self.declare(
                    name,
                    Entry::Var(Var {
                        ty: t,
                        kind: VarKind::Local,
                        konst: None,
                        input: None,
                    }),
                );
            }
        }
    }

    /// A statement that opens its own scope unless it is a compound
    /// statement whose braces reuse the scope just opened.
    fn scoped_body(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Block(b) => {
                for s in &b.stmts {
                    self.stmt(s);
                }
            }
            _ => self.stmt(s),
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        crate::grow(|| self.stmt_inner(s))
    }

    fn stmt_inner(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Declaration(d) => self.declaration(d, false),
            StmtKind::Expr(e) => {
                self.expr(e);
            }
            StmtKind::Break if self.loop_depth == 0 && self.switch_depth == 0 => self.err(
                s.span,
                "break-outside-loop",
                "`break` outside of a loop or switch",
            ),
            StmtKind::Continue if self.loop_depth == 0 => self.err(
                s.span,
                "continue-outside-loop",
                "`continue` outside of a loop",
            ),
            StmtKind::Discard
                if self.env.stage != ShaderStage::Fragment && !self.env.fragment_source =>
            {
                self.err(
                    s.span,
                    "discard-outside-fragment",
                    "`discard` is only allowed in fragment shaders",
                )
            }
            StmtKind::Case(_) | StmtKind::Default if self.switch_depth == 0 => self.err(
                s.span,
                "case-outside-switch",
                "case label outside of a switch",
            ),
            StmtKind::Empty
            | StmtKind::Break
            | StmtKind::Continue
            | StmtKind::Discard
            | StmtKind::Default => {}
            StmtKind::Directive(_) | StmtKind::Conditional(_) => {}
            StmtKind::Block(b) => {
                self.push();
                for s in &b.stmts {
                    self.stmt(s);
                }
                self.pop();
            }
            StmtKind::If { cond, then, els } => {
                self.cond_bool(cond, "`if` condition");
                self.push();
                self.scoped_body(then);
                self.pop();
                if let Some(e) = els {
                    self.push();
                    self.scoped_body(e);
                    self.pop();
                }
            }
            StmtKind::Switch { expr, body } => {
                let t = self.expr(expr);
                if t.is_known() && !matches!(num(&t), Some((Base::Int | Base::Uint, 1, 1))) {
                    let msg = format!(
                        "`switch` expression must be a scalar integer, found {}",
                        ty_name(&t)
                    );
                    self.err(expr.span, "condition-type", msg);
                }
                self.push();
                self.switch_depth += 1;
                for s in &body.stmts {
                    self.stmt(s);
                }
                self.switch_depth -= 1;
                self.pop();
            }
            StmtKind::Case(e) => {
                self.expr(e);
            }
            StmtKind::While { cond, body } => {
                self.push();
                self.condition(cond, "`while` condition");
                self.loop_depth += 1;
                self.scoped_body(body);
                self.loop_depth -= 1;
                self.pop();
            }
            StmtKind::DoWhile { body, cond } => {
                self.push();
                self.loop_depth += 1;
                self.scoped_body(body);
                self.loop_depth -= 1;
                self.pop();
                self.cond_bool(cond, "`do`-`while` condition");
            }
            StmtKind::For {
                init,
                cond,
                step,
                body,
            } => {
                self.push();
                self.stmt(init);
                if let Some(c) = cond {
                    self.condition(c, "`for` condition");
                }
                if let Some(e) = step {
                    self.expr(e);
                }
                self.loop_depth += 1;
                self.scoped_body(body);
                self.loop_depth -= 1;
                self.pop();
            }
            StmtKind::Return(e) => {
                let t = e.as_ref().map(|expr| self.expr(expr));
                match (self.ret.clone(), t) {
                    (Some(Ty::Void), Some(_)) => self.err(
                        s.span,
                        "return-value-in-void",
                        "`void` function cannot return a value",
                    ),
                    (Some(r), None) if r.is_known() && r != Ty::Void => self.err(
                        s.span,
                        "missing-return-value",
                        "non-`void` function must return a value",
                    ),
                    (Some(r), Some(t))
                        if r != Ty::Void && self.convertible(&t, &r) == Some(false) =>
                    {
                        self.err(
                            s.span,
                            "return-type",
                            format!(
                                "returning {} from a function returning {}",
                                ty_name(&t),
                                ty_name(&r)
                            ),
                        )
                    }
                    _ => {}
                }
            }
        }
    }

    // --- expressions ---------------------------------------------------------

    fn expr(&mut self, e: &Expr) -> Ty {
        crate::grow(|| self.expr_inner(e))
    }

    fn ident(&mut self, i: &Ident) -> Ty {
        match self.lookup(&i.name) {
            Some(Entry::Var(v)) => {
                let (t, input) = (v.ty.clone(), v.input);
                if let Some(k) = input {
                    self.iface.ins[k].used = true;
                }
                t
            }
            Some(_) => Ty::Unknown,
            None => {
                if i.name.starts_with("gl_") {
                    return sigs::variable(
                        &i.name,
                        self.env.stage == ShaderStage::Fragment,
                        self.env.vulkan,
                    )
                    .map_or(Ty::Unknown, |v| v.0);
                }
                if self.env.check_undeclared && !self.env.extra_declared.contains(&i.name) {
                    self.err(
                        i.span,
                        "undeclared-identifier",
                        format!("`{}` is not declared", i.name),
                    );
                }
                Ty::Unknown
            }
        }
    }

    fn expr_inner(&mut self, e: &Expr) -> Ty {
        use ExprKind as E;
        match &e.kind {
            E::Ident(i) => self.ident(i),
            E::Int(i) => {
                if i.unsigned {
                    self.unavailable(e.span, 130, "unsigned integer literal");
                }
                if i.value.is_none() {
                    Ty::Unknown
                } else {
                    Ty::scalar(if i.unsigned { Base::Uint } else { Base::Int })
                }
            }
            E::Float(f) => {
                if f.double {
                    self.unavailable(e.span, 400, "double-precision literal");
                }
                Ty::scalar(if f.double { Base::Double } else { Base::Float })
            }
            E::Bool(_) => Ty::scalar(Base::Bool),
            E::Unary(op, x) => {
                let t = self.expr(x);
                if matches!(op, UnaryOp::PreInc | UnaryOp::PreDec) {
                    self.require_lvalue(x, op.as_str());
                }
                self.unary(*op, &t, e.span)
            }
            E::Postfix(op, x) => {
                let t = self.expr(x);
                self.require_lvalue(x, op.as_str());
                let u = if *op == PostfixOp::Inc {
                    UnaryOp::PreInc
                } else {
                    UnaryOp::PreDec
                };
                self.unary(u, &t, e.span)
            }
            E::Binary(op, a, b) => {
                let (ta, tb) = (self.expr(a), self.expr(b));
                match self.binary(*op, &ta, &tb) {
                    Ok(t) => t,
                    Err(m) => {
                        self.err(e.span, "operand-types", m);
                        Ty::Unknown
                    }
                }
            }
            E::Assign(op, a, b) => {
                let (ta, tb) = (self.expr(a), self.expr(b));
                self.require_lvalue(a, op.as_str());
                let r = match op {
                    AssignOp::Assign => Ok(tb.clone()),
                    _ => self.binary(assign_binop(*op), &ta, &tb),
                };
                match r {
                    Err(m) => self.err(e.span, "operand-types", m),
                    Ok(r) => {
                        if self.convertible(&r, &ta) == Some(false) {
                            let msg = format!("cannot assign {} to {}", ty_name(&r), ty_name(&ta));
                            self.err(e.span, "type-mismatch", msg);
                        }
                    }
                }
                ta
            }
            E::Ternary(c, a, b) => {
                self.cond_bool(c, "`?:` condition");
                let (ta, tb) = (self.expr(a), self.expr(b));
                if !ta.is_known() || !tb.is_known() {
                    return Ty::Unknown;
                }
                if ta == tb {
                    return ta;
                }
                if self.convertible(&ta, &tb) == Some(true) {
                    return tb;
                }
                if self.convertible(&tb, &ta) == Some(true) {
                    return ta;
                }
                let msg = format!(
                    "`?:` branches have incompatible types {} and {}",
                    ty_name(&ta),
                    ty_name(&tb)
                );
                self.err(e.span, "operand-types", msg);
                Ty::Unknown
            }
            E::Comma(a, b) => {
                self.expr(a);
                self.expr(b)
            }
            E::Index(a, i) => {
                let ta = self.expr(a);
                let ti = self.expr(i);
                if ti.is_known() && !matches!(num(&ti), Some((Base::Int | Base::Uint, 1, 1))) {
                    let msg = format!("index must be a scalar integer, found {}", ty_name(&ti));
                    self.err(i.span, "index-type", msg);
                }
                let (elem, size, what) = match &ta {
                    Ty::Array(t, n) => ((**t).clone(), *n, "array"),
                    Ty::Num {
                        base,
                        cols: 1,
                        rows,
                    } if *rows > 1 => (Ty::scalar(*base), Some(*rows as u32), "vector"),
                    Ty::Num { base, cols, rows } if *cols > 1 => {
                        (Ty::vector(*base, *rows), Some(*cols as u32), "matrix")
                    }
                    Ty::Unknown => return Ty::Unknown,
                    t => {
                        let msg = format!("{} cannot be indexed", ty_name(t));
                        self.err(e.span, "index-type", msg);
                        return Ty::Unknown;
                    }
                };
                if let (Some(n), Some(k)) = (size, self.const_int(i)) {
                    if k < 0 || k >= n as i64 {
                        let msg = format!("{what} index {k} out of range (size {n})");
                        self.err(i.span, "index-out-of-range", msg);
                    }
                }
                elem
            }
            E::Field(b, f) => {
                let tb = self.expr(b);
                self.field(&tb, f)
            }
            E::Call { callee, args } => self.call(e, callee, args),
        }
    }

    fn field(&mut self, tb: &Ty, f: &Ident) -> Ty {
        match tb {
            Ty::Unknown => Ty::Unknown,
            Ty::Num {
                base,
                cols: 1,
                rows,
            } => {
                if *rows == 1 && self.env.version < 420 && !self.env.extensions {
                    let msg = format!("swizzle `.{}` of a scalar requires GLSL 4.20", f.name);
                    self.err(f.span, "invalid-swizzle", msg);
                    return Ty::Unknown;
                }
                match swizzle(&f.name, *rows) {
                    Ok(n) => {
                        if n == 1 {
                            Ty::scalar(*base)
                        } else {
                            Ty::vector(*base, n)
                        }
                    }
                    Err(m) => {
                        self.err(f.span, "invalid-swizzle", m);
                        Ty::Unknown
                    }
                }
            }
            Ty::Struct(key) => match self.structs.get(key) {
                Some(Some(ms)) => match ms.iter().find(|(n, _)| *n == f.name) {
                    Some((_, t)) => t.clone(),
                    None => {
                        let msg = format!("{} has no member `{}`", ty_name(tb), f.name);
                        self.err(f.span, "unknown-member", msg);
                        Ty::Unknown
                    }
                },
                _ => Ty::Unknown,
            },
            t => {
                let msg = format!("{} has no fields (`.{}`)", ty_name(t), f.name);
                self.err(f.span, "unknown-member", msg);
                Ty::Unknown
            }
        }
    }

    fn unary(&mut self, op: UnaryOp, t: &Ty, span: Span) -> Ty {
        let Some((b, ..)) = num(t) else {
            if t.is_known() {
                let msg = format!(
                    "operator `{}` cannot be applied to {}",
                    op.as_str(),
                    ty_name(t)
                );
                self.err(span, "operand-types", msg);
            }
            return Ty::Unknown;
        };
        let ok = match op {
            UnaryOp::Not => *t == Ty::scalar(Base::Bool),
            UnaryOp::BitNot => is_int(b) && !t.is_matrix(),
            _ => b != Base::Bool,
        };
        if ok {
            t.clone()
        } else {
            let msg = format!(
                "operator `{}` cannot be applied to {}",
                op.as_str(),
                ty_name(t)
            );
            self.err(span, "operand-types", msg);
            Ty::Unknown
        }
    }

    /// Common base of two operands (with implicit conversion).
    fn common(&self, a: Base, b: Base) -> Option<Base> {
        if a == b {
            Some(a)
        } else if self.env.conv(a, b) {
            Some(b)
        } else if self.env.conv(b, a) {
            Some(a)
        } else {
            None
        }
    }

    fn binary(&self, op: BinaryOp, a: &Ty, b: &Ty) -> Result<Ty, String> {
        use BinaryOp::*;
        if !a.is_known() || !b.is_known() {
            return Ok(Ty::Unknown);
        }
        let bad = || {
            Err(format!(
                "no operator `{}` for operands {} and {}",
                op.as_str(),
                ty_name(a),
                ty_name(b)
            ))
        };
        if matches!(op, Eq | Ne) {
            return match (num(a), num(b)) {
                (Some((x, c1, r1)), Some((y, c2, r2))) => {
                    if c1 == c2 && r1 == r2 && self.common(x, y).is_some() {
                        Ok(Ty::scalar(Base::Bool))
                    } else {
                        bad()
                    }
                }
                (None, None) if a == b && !matches!(a, Ty::Opaque(_) | Ty::Void) => {
                    if matches!(a, Ty::Array(_, None)) {
                        Ok(Ty::Unknown)
                    } else {
                        Ok(Ty::scalar(Base::Bool))
                    }
                }
                _ => bad(),
            };
        }
        let (Some((x, c1, r1)), Some((y, c2, r2))) = (num(a), num(b)) else {
            return bad();
        };
        match op {
            And | Or | Xor => {
                if *a == Ty::scalar(Base::Bool) && *b == Ty::scalar(Base::Bool) {
                    Ok(a.clone())
                } else {
                    bad()
                }
            }
            Lt | Gt | Le | Ge => {
                if c1 == 1
                    && r1 == 1
                    && c2 == 1
                    && r2 == 1
                    && x != Base::Bool
                    && y != Base::Bool
                    && self.common(x, y).is_some()
                {
                    Ok(Ty::scalar(Base::Bool))
                } else {
                    bad()
                }
            }
            Shl | Shr => {
                if !is_int(x) || !is_int(y) || c1 > 1 || c2 > 1 {
                    return bad();
                }
                if r1 == 1 && r2 > 1 {
                    return bad();
                }
                if r2 > 1 && r1 != r2 {
                    return bad();
                }
                Ok(a.clone())
            }
            Mod | BitAnd | BitOr | BitXor => {
                let Some(base) = self.common(x, y).filter(|b| is_int(*b)) else {
                    return bad();
                };
                if c1 > 1 || c2 > 1 {
                    return bad();
                }
                match (r1, r2) {
                    (1, n) | (n, 1) => Ok(mk(base, 1, n)),
                    (n, m) if n == m => Ok(mk(base, 1, n)),
                    _ => bad(),
                }
            }
            Add | Sub | Mul | Div => {
                if x == Base::Bool || y == Base::Bool {
                    return bad();
                }
                let Some(base) = self.common(x, y) else {
                    return bad();
                };
                let mat_a = c1 > 1;
                let mat_b = c2 > 1;
                let sa = c1 == 1 && r1 == 1;
                let sb = c2 == 1 && r2 == 1;
                if (mat_a || mat_b) && is_int(base) {
                    return bad();
                }
                match (mat_a, mat_b) {
                    (false, false) => match (r1, r2) {
                        (1, n) | (n, 1) => Ok(mk(base, 1, n)),
                        (n, m) if n == m => Ok(mk(base, 1, n)),
                        _ => bad(),
                    },
                    (true, false) if sb => Ok(mk(base, c1, r1)),
                    (false, true) if sa => Ok(mk(base, c2, r2)),
                    (true, true) if op != Mul => {
                        if c1 == c2 && r1 == r2 {
                            Ok(mk(base, c1, r1))
                        } else {
                            bad()
                        }
                    }
                    (true, true) => {
                        if c1 == r2 {
                            Ok(mk(base, c2, r1))
                        } else {
                            bad()
                        }
                    }
                    // matrix * vector, vector * matrix.
                    (true, false) if op == Mul => {
                        if c1 == r2 {
                            Ok(mk(base, 1, r1))
                        } else {
                            bad()
                        }
                    }
                    (false, true) if op == Mul => {
                        if r1 == r2 {
                            Ok(mk(base, 1, c2))
                        } else {
                            bad()
                        }
                    }
                    _ => bad(),
                }
            }
            Eq | Ne => unreachable!(),
        }
    }

    fn lvalue(&self, e: &Expr) -> Lv {
        match &e.kind {
            ExprKind::Ident(i) => match self.lookup(&i.name) {
                Some(Entry::Var(v)) => match v.kind {
                    VarKind::Const | VarKind::ConstParam => {
                        Lv::Err(format!("`{}` is `const`", i.name))
                    }
                    VarKind::Uniform => Lv::Err(format!("`{}` is a uniform", i.name)),
                    VarKind::In => Lv::Err(format!("`{}` is a shader input", i.name)),
                    _ => Lv::Ok,
                },
                Some(_) => Lv::Err(format!("`{}` is not a variable", i.name)),
                None if i.name.starts_with("gl_") => {
                    match sigs::variable(
                        &i.name,
                        self.env.stage == ShaderStage::Fragment,
                        self.env.vulkan,
                    ) {
                        Some((_, false)) => {
                            Lv::Err(format!("`{}` is a read-only built-in", i.name))
                        }
                        Some((_, true)) => Lv::Ok,
                        None => Lv::Unknown,
                    }
                }
                None => Lv::Unknown,
            },
            ExprKind::Field(b, f) => {
                if matches!(self.peek_ty(b), Some(Ty::Num { cols: 1, .. })) {
                    let mut seen = HashSet::new();
                    if !f.name.chars().all(|c| seen.insert(c)) {
                        return Lv::Err(format!(
                            "swizzle `.{}` with repeated components is not an l-value",
                            f.name
                        ));
                    }
                }
                self.lvalue(b)
            }
            ExprKind::Index(b, _) => self.lvalue(b),
            _ => Lv::Err("expression is not an l-value".into()),
        }
    }

    /// Type of an already checked expression, without reporting anything
    /// (only for simple paths).
    fn peek_ty(&self, e: &Expr) -> Option<Ty> {
        match &e.kind {
            ExprKind::Ident(i) => match self.lookup(&i.name) {
                Some(Entry::Var(v)) => Some(v.ty.clone()),
                None if i.name.starts_with("gl_") => sigs::variable(
                    &i.name,
                    self.env.stage == ShaderStage::Fragment,
                    self.env.vulkan,
                )
                .map(|v| v.0),
                _ => None,
            },
            ExprKind::Index(b, _) => match self.peek_ty(b)? {
                Ty::Array(t, _) => Some(*t),
                Ty::Num {
                    base,
                    cols: 1,
                    rows,
                } if rows > 1 => Some(Ty::scalar(base)),
                Ty::Num { base, cols, rows } if cols > 1 => Some(Ty::vector(base, rows)),
                _ => None,
            },
            ExprKind::Field(b, f) => match self.peek_ty(b)? {
                Ty::Num {
                    base,
                    cols: 1,
                    rows,
                } => swizzle(&f.name, rows).ok().map(|n| {
                    if n == 1 {
                        Ty::scalar(base)
                    } else {
                        Ty::vector(base, n)
                    }
                }),
                Ty::Struct(k) => self
                    .structs
                    .get(&k)?
                    .as_ref()?
                    .iter()
                    .find(|(n, _)| *n == f.name)
                    .map(|x| x.1.clone()),
                _ => None,
            },
            _ => None,
        }
    }

    fn require_lvalue(&mut self, e: &Expr, op: &str) {
        if let Lv::Err(m) = self.lvalue(e) {
            self.err(
                e.span,
                "not-an-lvalue",
                format!("cannot write with `{op}`: {m}"),
            );
        }
    }

    // --- calls ------------------------------------------------------------------

    fn call(&mut self, e: &Expr, callee: &Callee, args: &[Expr]) -> Ty {
        let tys: Vec<Ty> = args.iter().map(|a| self.expr(a)).collect();
        match callee {
            Callee::Type(ts) => {
                let t = self.spec(&TypeSpecifier {
                    array: None,
                    ..(**ts).clone()
                });
                if let Some(a) = &ts.array {
                    return self.array_ctor(e, t, a, &tys);
                }
                self.ctor(e, &t, &tys)
            }
            Callee::Method(obj, m) => {
                let t = self.expr(obj);
                match (&t, m.name.as_str()) {
                    (Ty::Array(..), "length") if args.is_empty() => Ty::scalar(Base::Int),
                    _ => Ty::Unknown,
                }
            }
            Callee::Name(n) => {
                match self.lookup(&n.name).cloned() {
                    Some(Entry::Type) => {
                        let t = match self.structs.get(&n.name) {
                            Some(Some(_)) => Ty::Struct(n.name.clone()),
                            _ => return Ty::Unknown,
                        };
                        return self.ctor(e, &t, &tys);
                    }
                    Some(Entry::Var(_)) => return Ty::Unknown,
                    Some(Entry::Func(sigs)) => {
                        if self.user_builtins.contains(&n.name) {
                            return Ty::Unknown;
                        }
                        return self.user_call(e, n, &sigs, args, &tys);
                    }
                    None => {}
                }
                if crate::builtins::is_builtin_function(&n.name) {
                    return self.builtin_call(e, n, args, &tys);
                }
                if let Some(version) = crate::keywords::type_keyword_version(&n.name) {
                    if version > self.env.version {
                        self.unavailable(n.span, version, &format!("constructor `{}`", n.name));
                        return Ty::Unknown;
                    }
                }
                if !self.env.extensions && !self.env.extra_declared.contains(&n.name) {
                    self.err(
                        n.span,
                        "undeclared-function",
                        format!("function `{}` is not declared", n.name),
                    );
                }
                Ty::Unknown
            }
        }
    }

    fn user_call(&mut self, e: &Expr, n: &Ident, sigs: &[FnSig], args: &[Expr], tys: &[Ty]) -> Ty {
        let arity: Vec<&FnSig> = sigs
            .iter()
            .filter(|s| s.params.len() == args.len())
            .collect();
        if arity.is_empty() {
            let msg = format!(
                "no overload of `{}` takes {} argument(s)",
                n.name,
                args.len()
            );
            self.err(e.span, "no-matching-overload", msg);
            return Ty::Unknown;
        }
        if tys.iter().any(|t| !t.is_known())
            || arity
                .iter()
                .any(|s| s.params.iter().any(|p| !p.0.is_known()))
        {
            return if arity.len() == 1 {
                arity[0].ret.clone()
            } else {
                Ty::Unknown
            };
        }
        let exact: Vec<&&FnSig> = arity
            .iter()
            .filter(|s| s.params.iter().zip(tys).all(|(p, t)| p.0 == *t))
            .collect();
        let chosen: Vec<&FnSig> = if !exact.is_empty() {
            exact.into_iter().copied().collect()
        } else {
            arity
                .iter()
                .filter(|s| {
                    s.params.iter().zip(tys).all(|(p, t)| match p.1 {
                        ParamMode::In => self.convertible(t, &p.0) != Some(false),
                        ParamMode::Out => self.convertible(&p.0, t) != Some(false),
                        ParamMode::InOut => {
                            self.convertible(t, &p.0) != Some(false)
                                && self.convertible(&p.0, t) != Some(false)
                        }
                    })
                })
                .copied()
                .collect()
        };
        match chosen.as_slice() {
            [] => {
                let a: Vec<String> = tys.iter().map(ty_name).collect();
                let msg = format!("no matching overload for `{}({})`", n.name, a.join(", "));
                self.err(e.span, "no-matching-overload", msg);
                Ty::Unknown
            }
            [s] => {
                let s = (*s).clone();
                for ((_, out), a) in s.params.iter().zip(args) {
                    if *out != ParamMode::In {
                        if let Lv::Err(m) = self.lvalue(a) {
                            self.err(
                                a.span,
                                "not-an-lvalue",
                                format!("argument for an `out`/`inout` parameter: {m}"),
                            );
                        }
                    }
                }
                s.ret
            }
            many => {
                let r = &many[0].ret;
                if many.iter().all(|s| s.ret == *r) {
                    r.clone()
                } else {
                    Ty::Unknown
                }
            }
        }
    }

    fn builtin_call(&mut self, e: &Expr, n: &Ident, args: &[Expr], tys: &[Ty]) -> Ty {
        if !sigs::modelled(&n.name) || self.env.es || self.env.extensions {
            return Ty::Unknown;
        }
        if let Some(v) = sigs::min_version(&n.name) {
            if v > self.env.version {
                self.unavailable(n.span, v, &format!("built-in `{}`", n.name));
                return Ty::Unknown;
            }
        }
        if tys
            .iter()
            .any(|t| !t.is_known() || t.base() == Some(Base::Double))
        {
            return Ty::Unknown;
        }
        if sigs::TEXTURE_FNS.contains(&n.name.as_str()) {
            return self.texture_call(e, n, tys);
        }
        if n.name == "outerProduct" {
            return match tys {
                [Ty::Num {
                    base: a,
                    cols: 1,
                    rows: c,
                }, Ty::Num {
                    base: b,
                    cols: 1,
                    rows: r,
                }] if *c > 1
                    && *r > 1
                    && self.env.conv(*a, Base::Float)
                    && self.env.conv(*b, Base::Float) =>
                {
                    mk(Base::Float, *r, *c)
                }
                _ => {
                    self.no_overload(e, n, tys);
                    Ty::Unknown
                }
            };
        }
        let sigs = sigs::sigs(&n.name, self.env.version);
        let mut exact: Vec<Ty> = Vec::new();
        let mut conv: Vec<Ty> = Vec::new();
        let mut out_params: Vec<bool> = Vec::new();
        for s in &sigs {
            if s.params.len() != tys.len() {
                continue;
            }
            for inst in instances(s) {
                let mut is_exact = true;
                let mut ok = true;
                for ((p, out), t) in inst
                    .params
                    .iter()
                    .zip(&s.params)
                    .map(|(p, s)| (p, s.1))
                    .zip(tys)
                {
                    if p == t {
                        continue;
                    }
                    is_exact = false;
                    if out || self.convertible(t, p) != Some(true) {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    if is_exact {
                        exact.push(inst.ret.clone())
                    } else {
                        conv.push(inst.ret.clone())
                    }
                    out_params = s.params.iter().map(|p| p.1).collect();
                }
            }
        }
        let pick = if !exact.is_empty() { exact } else { conv };
        if pick.is_empty() {
            self.no_overload(e, n, tys);
            return Ty::Unknown;
        }
        for (out, a) in out_params.iter().zip(args) {
            if *out {
                if let Lv::Err(m) = self.lvalue(a) {
                    self.err(
                        a.span,
                        "not-an-lvalue",
                        format!("argument for an `out` parameter: {m}"),
                    );
                }
            }
        }
        let r = pick[0].clone();
        if pick.iter().all(|t| *t == r) {
            r
        } else {
            Ty::Unknown
        }
    }

    fn no_overload(&mut self, e: &Expr, n: &Ident, tys: &[Ty]) {
        let a: Vec<String> = tys.iter().map(ty_name).collect();
        let msg = format!(
            "no matching overload for built-in `{}({})`",
            n.name,
            a.join(", ")
        );
        self.err(e.span, "no-matching-overload", msg);
    }

    fn texture_call(&mut self, e: &Expr, n: &Ident, tys: &[Ty]) -> Ty {
        let Some(first) = tys.first() else {
            self.no_overload(e, n, tys);
            return Ty::Unknown;
        };
        let Ty::Opaque(sampler) = first else {
            self.no_overload(e, n, tys);
            return Ty::Unknown;
        };
        let Some(cands) = sigs::texture_sigs(&n.name, sampler, self.env.version) else {
            return Ty::Unknown;
        };
        let rest = &tys[1..];
        let mut exact = None;
        let mut conv = Vec::new();
        for (ret, ps) in &cands {
            if ps.len() != rest.len() {
                continue;
            }
            if ps.iter().zip(rest).all(|(p, t)| p == t) {
                exact = Some(ret.clone());
                break;
            }
            if ps
                .iter()
                .zip(rest)
                .all(|(p, t)| self.convertible(t, p) == Some(true))
            {
                conv.push(ret.clone());
            }
        }
        if let Some(r) = exact {
            return r;
        }
        match conv.first() {
            None => {
                self.no_overload(e, n, tys);
                Ty::Unknown
            }
            Some(r) if conv.iter().all(|t| t == r) => r.clone(),
            Some(_) => Ty::Unknown,
        }
    }

    // --- constructors ---------------------------------------------------------

    fn ctor(&mut self, e: &Expr, t: &Ty, tys: &[Ty]) -> Ty {
        match t {
            Ty::Unknown | Ty::Opaque(_) => Ty::Unknown,
            Ty::Void => {
                self.err(e.span, "constructor", "cannot construct `void`");
                Ty::Unknown
            }
            Ty::Array(..) => Ty::Unknown,
            Ty::Struct(k) => {
                let Some(Some(ms)) = self.structs.get(k).cloned() else {
                    return t.clone();
                };
                if ms.len() != tys.len() {
                    let msg = format!(
                        "constructor of {} takes {} argument(s), got {}",
                        ty_name(t),
                        ms.len(),
                        tys.len()
                    );
                    self.err(e.span, "constructor", msg);
                    return t.clone();
                }
                for ((m, mt), at) in ms.iter().zip(tys) {
                    if self.convertible(at, mt) == Some(false) {
                        let msg = format!(
                            "constructor of {}: member `{m}` is {}, argument is {}",
                            ty_name(t),
                            ty_name(mt),
                            ty_name(at)
                        );
                        self.err(e.span, "constructor", msg);
                    }
                }
                t.clone()
            }
            Ty::Num { cols, rows, .. } => {
                if tys.iter().any(|a| !a.is_known()) {
                    return t.clone();
                }
                if tys.is_empty() {
                    self.err(
                        e.span,
                        "constructor",
                        format!("constructor of {} needs arguments", ty_name(t)),
                    );
                    return t.clone();
                }
                for a in tys {
                    if num(a).is_none() {
                        let msg = format!(
                            "invalid argument of type {} to the constructor of {}",
                            ty_name(a),
                            ty_name(t)
                        );
                        self.err(e.span, "constructor", msg);
                        return t.clone();
                    }
                }
                let size = *cols as u32 * *rows as u32;
                let comps: Vec<u32> = tys.iter().map(|a| a.components().unwrap()).collect();
                if size == 1 {
                    if tys.len() > 1 {
                        self.err(
                            e.span,
                            "constructor",
                            format!("too many arguments to the constructor of {}", ty_name(t)),
                        );
                    }
                    return t.clone();
                }
                if tys.len() == 1 {
                    let a = &tys[0];
                    if a.is_scalar() || (*cols > 1 && a.is_matrix()) {
                        return t.clone();
                    }
                    if comps[0] < size {
                        self.err(
                            e.span,
                            "constructor",
                            format!("not enough data for the constructor of {}", ty_name(t)),
                        );
                    }
                    return t.clone();
                }
                if *cols > 1 && tys.iter().any(Ty::is_matrix) {
                    self.err(
                        e.span,
                        "constructor",
                        format!(
                            "a matrix argument to the constructor of {} must be the only argument",
                            ty_name(t)
                        ),
                    );
                    return t.clone();
                }
                let before_last: u32 = comps[..comps.len() - 1].iter().sum();
                let total = before_last + comps[comps.len() - 1];
                if before_last >= size {
                    self.err(
                        e.span,
                        "constructor",
                        format!("too many arguments to the constructor of {}", ty_name(t)),
                    );
                } else if total < size {
                    self.err(
                        e.span,
                        "constructor",
                        format!("not enough data for the constructor of {}", ty_name(t)),
                    );
                }
                t.clone()
            }
        }
    }

    fn array_ctor(&mut self, e: &Expr, el: Ty, a: &ArraySpec, tys: &[Ty]) -> Ty {
        if a.dims.len() != 1 || !el.is_known() {
            return Ty::Unknown;
        }
        let n = match &a.dims[0] {
            Some(d) => {
                self.expr(d);
                match self.const_int(d) {
                    Some(n) => Some(n),
                    None => return Ty::Unknown,
                }
            }
            None => None,
        };
        if let Some(n) = n {
            if n != tys.len() as i64 {
                let msg = format!(
                    "array constructor of size {n} has {} argument(s)",
                    tys.len()
                );
                self.err(e.span, "constructor", msg);
            }
        }
        for t in tys {
            if self.convertible(t, &el) == Some(false) {
                let msg = format!(
                    "array constructor of {}: argument of type {}",
                    ty_name(&el),
                    ty_name(t)
                );
                self.err(e.span, "constructor", msg);
            }
        }
        Ty::Array(Box::new(el), Some(tys.len() as u32))
    }
}

fn assign_binop(op: AssignOp) -> BinaryOp {
    use AssignOp as A;
    use BinaryOp as B;
    match op {
        A::Mul => B::Mul,
        A::Div => B::Div,
        A::Mod => B::Mod,
        A::Add => B::Add,
        A::Sub => B::Sub,
        A::Shl => B::Shl,
        A::Shr => B::Shr,
        A::And => B::BitAnd,
        A::Xor => B::BitXor,
        A::Or => B::BitOr,
        A::Assign => B::Add,
    }
}

/// Validate a swizzle of a vector of size `n`; returns the result size.
fn swizzle(name: &str, n: u8) -> Result<u8, String> {
    const SETS: [&[u8; 4]; 3] = [b"xyzw", b"rgba", b"stpq"];
    if name.len() > 4 {
        return Err(format!("swizzle `.{name}` has more than 4 components"));
    }
    let mut set = None;
    for c in name.bytes() {
        let Some(s) = SETS.iter().position(|s| s.contains(&c)) else {
            return Err(format!(
                "`.{name}`: `{}` is not a vector component",
                c as char
            ));
        };
        match set {
            None => set = Some(s),
            Some(p) if p != s => return Err(format!("swizzle `.{name}` mixes component sets")),
            _ => {}
        }
        let i = SETS[s].iter().position(|&x| x == c).unwrap() as u8;
        if i >= n {
            return Err(format!(
                "swizzle `.{name}`: component `{}` out of range for a {n}-component value",
                c as char
            ));
        }
    }
    Ok(name.len() as u8)
}

struct Inst {
    ret: Ty,
    params: Vec<Ty>,
}

/// Concrete instantiations of a generic signature relevant for `args`.
fn instances(s: &sigs::Sig) -> Vec<Inst> {
    let has_mat = s
        .params
        .iter()
        .any(|p| matches!(p.0, Pat::Mat | Pat::MatT | Pat::Square));
    let mut shapes: Vec<(u8, u8)> = Vec::new();
    if has_mat {
        for c in 2..=4u8 {
            for r in 2..=4u8 {
                shapes.push((c, r));
            }
        }
    } else {
        shapes.extend((1..=4u8).map(|n| (1, n)));
    }
    let mut out = Vec::new();
    for (c, r) in shapes {
        let inst = |p: Pat| -> Option<Ty> {
            Some(match p {
                Pat::Gen(b, vec_only) => {
                    if has_mat || (vec_only && r == 1) {
                        return None;
                    }
                    mk(b, 1, r)
                }
                Pat::Fixed(b, n) => mk(b, 1, n),
                Pat::Mat => mk(Base::Float, c, r),
                Pat::MatT => mk(Base::Float, r, c),
                Pat::Square => {
                    if c != r {
                        return None;
                    }
                    mk(Base::Float, c, r)
                }
                Pat::Void => Ty::Void,
            })
        };
        let params: Option<Vec<Ty>> = s.params.iter().map(|p| inst(p.0)).collect();
        let (Some(params), Some(ret)) = (params, inst(s.ret)) else {
            continue;
        };
        out.push(Inst { ret, params });
    }
    out
}
