//! Lightweight, conservative type inference (internal analysis for the
//! obfuscator's transformations; *not* the optional validation feature).
//!
//! The analysis assigns a [`Ty`] to expressions of a parsed file, with every
//! preprocessor branch present. It never guesses: whenever the type of an
//! expression could depend on the preprocessing variant, on a macro, on an
//! unknown declaration or on a rule that is not modelled, the result is
//! [`Ty::Unknown`], and transformations must then leave the expression alone.
//!
//! * Identifier resolution comes from [`crate::symbols::analyze`]. A local
//!   symbol's type is the type of its declaration(s); declarations of one
//!   symbol in different branches must agree, and a local that is unified
//!   with another symbol (a conditional declaration that may or may not be
//!   visible, a name pinned by a macro) is `Unknown`.
//! * Global-scope names are looked up in a [`TypeEnv`] built from every file
//!   of every translation unit containing the file: all file-scope
//!   declarations of a spelling (in any branch, in any of those files) must
//!   agree and the spelling must not also name a macro, a function, a block
//!   or a struct. Undeclared names fall back to a small table of built-in
//!   variables (`gl_Position`, ...).
//! * Operators follow GLSL 4.60 §5.9 with the implicit conversions of §4.1.10
//!   limited to `int`/`uint` → `float` (any other mix, e.g. `int`+`uint`,
//!   which depends on the version, is `Unknown`). Constructors, swizzles,
//!   struct and block members, array indexing and `.length()` are modelled.
//! * Built-in functions: a table of common functions (component-wise
//!   `genType` functions, geometric functions, texture lookups by sampler
//!   type, bit casts, matrix functions, vector relational functions). Any
//!   other built-in is `Unknown`. A user function with the name of a built-in
//!   makes every call of that name `Unknown`.
//! * User functions: the return type of every declaration of that name in
//!   the units (overloads included) must agree.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::group::ShaderGroup;
use crate::symbols::{analyze, Target};
use crate::visit::{walk, Visit};
use crate::Shader;

/// Basic (component) type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Base {
    /// GLSL `float`.
    Float,
    /// GLSL `double`.
    Double,
    /// GLSL signed `int`.
    Int,
    /// GLSL unsigned `uint`.
    Uint,
    /// GLSL `bool`.
    Bool,
}

/// An inferred type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ty {
    /// Not known, or not the same in every preprocessing variant.
    Unknown,
    /// A function result with no value.
    Void,
    /// Scalar (`cols == rows == 1`), vector (`cols == 1`, `rows` = size) or
    /// matrix (`cols` columns of `rows` components).
    Num {
        /// Scalar type of each component.
        base: Base,
        /// Number of columns. Scalars and vectors have one column.
        cols: u8,
        /// Number of components per column.
        rows: u8,
    },
    /// User struct (by spelling) or interface block (`"{block}Name"`).
    Struct(String),
    /// Array element type and its length, if known.
    Array(Box<Ty>, Option<u32>),
    /// Samplers, images and other opaque built-in types.
    Opaque(String),
}

impl Ty {
    /// Construct a scalar of the given component type.
    pub const fn scalar(base: Base) -> Ty {
        Ty::Num { base, cols: 1, rows: 1 }
    }
    /// Construct a vector with `n` components of the given type.
    pub const fn vector(base: Base, n: u8) -> Ty {
        Ty::Num { base, cols: 1, rows: n }
    }
    /// Whether the type and, for arrays, the element type are known.
    pub fn is_known(&self) -> bool {
        match self {
            Ty::Unknown => false,
            Ty::Array(t, _) => t.is_known(),
            _ => true,
        }
    }
    /// Component type of a scalar, vector, or matrix.
    pub fn base(&self) -> Option<Base> {
        match self {
            Ty::Num { base, .. } => Some(*base),
            _ => None,
        }
    }
    /// Whether the type has scalar shape.
    pub fn is_scalar(&self) -> bool {
        matches!(self, Ty::Num { cols: 1, rows: 1, .. })
    }
    /// Vector size (1 for scalars), `None` for matrices and non-numeric types.
    pub fn vector_size(&self) -> Option<u8> {
        match self {
            Ty::Num { cols: 1, rows, .. } => Some(*rows),
            _ => None,
        }
    }
    /// Whether the type has matrix shape.
    pub fn is_matrix(&self) -> bool {
        matches!(self, Ty::Num { cols, .. } if *cols > 1)
    }
    /// Number of scalar components (vectors, scalars and matrices).
    pub fn components(&self) -> Option<u32> {
        match self {
            Ty::Num { cols, rows, .. } => Some(*cols as u32 * *rows as u32),
            _ => None,
        }
    }
    fn join(a: Ty, b: &Ty) -> Ty {
        if a == *b { a } else { Ty::Unknown }
    }

    /// Type of a built-in type keyword (`float`, `vec3`, `mat2x4`,
    /// `sampler2D`, `void`...).
    pub fn from_keyword(k: &str) -> Ty {
        let num = |base, cols, rows| Ty::Num { base, cols, rows };
        match k {
            "void" => return Ty::Void,
            "float" => return num(Base::Float, 1, 1),
            "double" => return num(Base::Double, 1, 1),
            "int" => return num(Base::Int, 1, 1),
            "uint" => return num(Base::Uint, 1, 1),
            "bool" => return num(Base::Bool, 1, 1),
            _ => {}
        }
        let digit = |c: u8| (b'2'..=b'4').contains(&c).then_some(c - b'0');
        let b = k.as_bytes();
        let (base, rest) = match b {
            [b'v', b'e', b'c', ..] => (Base::Float, &b[3..]),
            [b'd', b'v', b'e', b'c', ..] => (Base::Double, &b[4..]),
            [b'i', b'v', b'e', b'c', ..] => (Base::Int, &b[4..]),
            [b'u', b'v', b'e', b'c', ..] => (Base::Uint, &b[4..]),
            [b'b', b'v', b'e', b'c', ..] => (Base::Bool, &b[4..]),
            [b'm', b'a', b't', ..] => return matrix(Base::Float, &b[3..]),
            [b'd', b'm', b'a', b't', ..] => return matrix(Base::Double, &b[4..]),
            _ => {
                return if k.contains("sampler") || k.contains("image") || k.starts_with("atomic_") || k.contains("texture") || k.contains("subpass") {
                    Ty::Opaque(k.to_string())
                } else {
                    Ty::Unknown
                };
            }
        };
        fn matrix(base: Base, r: &[u8]) -> Ty {
            let d = |c: u8| (b'2'..=b'4').contains(&c).then_some(c - b'0');
            match r {
                [c] => d(*c).map_or(Ty::Unknown, |n| Ty::Num { base, cols: n, rows: n }),
                [c, b'x', r] => match (d(*c), d(*r)) {
                    (Some(c), Some(r)) => Ty::Num { base, cols: c, rows: r },
                    _ => Ty::Unknown,
                },
                _ => Ty::Unknown,
            }
        }
        match rest {
            [c] => digit(*c).map_or(Ty::Unknown, |n| num(base, 1, n)),
            _ => Ty::Unknown,
        }
    }
}

/// Implicit conversion of two basic types to a common one (GLSL 4.60
/// §4.1.10, restricted to the conversions available since GLSL 1.20 that
/// do not depend on the version: `int`/`uint` → `float`, and to `double`).
fn common_base(a: Base, b: Base) -> Option<Base> {
    use Base::*;
    match (a, b) {
        _ if a == b => Some(a),
        (Int | Uint, Float) | (Float, Int | Uint) => Some(Float),
        (Int | Uint | Float, Double) | (Double, Int | Uint | Float) => Some(Double),
        _ => None,
    }
}

/// Swizzle component indices (`None` if `name` is not a swizzle of one set).
pub fn swizzle_indices(name: &str) -> Option<Vec<u8>> {
    const SETS: [&[u8; 4]; 3] = [b"xyzw", b"rgba", b"stpq"];
    if name.is_empty() || name.len() > 4 {
        return None;
    }
    let first = name.as_bytes()[0];
    let set = SETS.iter().find(|s| s.contains(&first))?;
    name.bytes().map(|c| set.iter().position(|&x| x == c).map(|i| i as u8)).collect()
}

/// What the files around a file declare at global scope.
#[derive(Clone, Debug, Default)]
pub struct TypeEnv {
    /// File-scope variable types by spelling (`Unknown` if they disagree or
    /// the name has another meaning).
    pub globals: HashMap<String, Ty>,
    /// User function return types by name (`Unknown` if overloads disagree).
    pub functions: HashMap<String, Ty>,
    /// Struct and block member types: type key → member → type.
    pub structs: HashMap<String, Option<HashMap<String, Ty>>>,
    /// Macro names visible in some unit containing the file.
    pub macros: HashSet<String>,
    /// File-scope names of writable shared memory: `buffer` and `shared`
    /// variables, `buffer` block instances and members of nameless `buffer`
    /// blocks. Another invocation, or a write through another name (buffers
    /// may alias), can change what they read.
    pub memory: HashSet<String>,
    /// Precision qualifiers can change evaluation in some file of the
    /// environment: an ES `#version`, a `precision` statement, or a `lowp` /
    /// `mediump` keyword anywhere (also in a macro body or an inactive
    /// branch). glslang then emits `RelaxedPrecision`, also for desktop GLSL
    /// compiled for Vulkan, and moving an expression out of a variable of a
    /// different precision changes the precision it is evaluated in.
    pub precision: bool,
}

/// See [`TypeEnv::precision`].
pub fn precision_sensitive(sh: &Shader) -> bool {
    use crate::lexer::{Tok, Token};
    fn scan(ts: &[Token]) -> bool {
        ts.iter().any(|t| match &t.tok {
            Tok::Ident(s) => matches!(s.as_str(), "lowp" | "mediump" | "precision"),
            Tok::Directive(d) => (d.name == "version" && d.tokens.iter().any(|t| t.ident() == Some("es"))) || scan(&d.tokens),
            _ => false,
        })
    }
    scan(&crate::lexer::lex(&crate::print(sh, crate::PrintStyle::Minified)).tokens)
}

fn memory_qualified(qs: &[Qualifier]) -> bool {
    qs.iter().any(|q| matches!(q, Qualifier::Keyword(k) if k == "buffer" || k == "shared"))
}

/// Inferred types of one file.
#[derive(Clone, Debug, Default)]
pub struct Types {
    /// Type of each expression (by [`Expr::id`]); missing means `Unknown`.
    pub exprs: HashMap<NodeId, Ty>,
    /// Declared type of each variable or parameter declarator (by the
    /// declared [`Ident::id`]).
    pub decls: HashMap<NodeId, Ty>,
}

impl Types {
    /// Inferred type of an expression, or [`Ty::Unknown`] when unavailable.
    pub fn of(&self, e: &Expr) -> Ty {
        self.exprs.get(&e.id).cloned().unwrap_or(Ty::Unknown)
    }
}

// --- declarations -------------------------------------------------------------

/// Collects declarations of one file.
#[derive(Default)]
struct Decls {
    /// Variable/parameter declarator id → type (structs not yet resolved:
    /// `Struct(name)` for named types).
    vars: Vec<(NodeId, String, Ty, bool)>,
    functions: Vec<(String, Ty)>,
    structs: Vec<(String, HashMap<String, Ty>, bool)>,
    /// Other global-scope names (block names, struct names, functions).
    other_globals: HashSet<String>,
    /// See [`TypeEnv::memory`].
    memory: HashSet<String>,
    depth: u32,
}

fn spec_ty(t: &TypeSpecifier) -> Ty {
    let base = match &t.kind {
        TypeKind::Builtin(k) => Ty::from_keyword(k),
        TypeKind::Named(n) => Ty::Struct(n.name.clone()),
        TypeKind::Struct(s) => s.name.as_ref().map_or(Ty::Unknown, |n| Ty::Struct(n.name.clone())),
    };
    with_array(base, t.array.as_ref())
}

fn with_array(t: Ty, a: Option<&ArraySpec>) -> Ty {
    let Some(a) = a else { return t };
    let mut t = t;
    for d in a.dims.iter().rev() {
        let n = match d.as_ref().map(|e| &e.kind) {
            Some(ExprKind::Int(i)) => i.value,
            _ => None,
        };
        t = Ty::Array(Box::new(t), n);
    }
    t
}

fn member_table(ms: &[MemberItem], out: &mut HashMap<String, Ty>, conflict: &mut bool) {
    for m in ms {
        match m {
            MemberItem::Member(sm) => {
                let base = spec_ty(&sm.ty.ty);
                for d in &sm.declarators {
                    let t = with_array(base.clone(), d.array.as_ref());
                    match out.get(&d.name.name) {
                        Some(old) if *old != t => *conflict = true,
                        _ => {
                            out.insert(d.name.name.clone(), t);
                        }
                    }
                }
            }
            MemberItem::Directive(_) => {}
            MemberItem::Conditional(c) => {
                for b in &c.branches {
                    match &b.body {
                        BranchBody::Items(xs) => member_table(xs, out, conflict),
                        BranchBody::Raw(_) => *conflict = true,
                    }
                }
            }
        }
    }
}

impl Visit for Decls {
    fn visit_function(&mut self, f: &FunctionDefinition) {
        self.functions.push((f.prototype.name.name.clone(), spec_ty(&f.prototype.return_type.ty)));
        for p in &f.prototype.params {
            if let Some(n) = &p.name {
                self.vars.push((n.id, n.name.clone(), with_array(spec_ty(&p.ty), p.array.as_ref()), false));
            }
        }
        self.depth += 1;
        walk::function(self, f);
        self.depth -= 1;
    }
    fn visit_declaration(&mut self, d: &Declaration) {
        let global = self.depth == 0;
        match &d.kind {
            DeclKind::Variables { ty, declarators } => {
                let base = spec_ty(&ty.ty);
                if global && memory_qualified(&ty.qualifiers) {
                    self.memory.extend(declarators.iter().map(|dc| dc.name.name.clone()));
                }
                for dc in declarators {
                    self.vars.push((dc.name.id, dc.name.name.clone(), with_array(base.clone(), dc.array.as_ref()), global));
                }
            }
            DeclKind::Prototype(p) => {
                self.functions.push((p.name.name.clone(), spec_ty(&p.return_type.ty)));
            }
            DeclKind::Block { name, members, instance, qualifiers } => {
                let mut table = HashMap::new();
                let mut conflict = false;
                member_table(members, &mut table, &mut conflict);
                if memory_qualified(qualifiers) {
                    match instance {
                        Some((inst, _)) => {
                            self.memory.insert(inst.name.clone());
                        }
                        None => self.memory.extend(table.keys().cloned()),
                    }
                }
                self.other_globals.insert(name.name.clone());
                match instance {
                    Some((inst, arr)) => {
                        let key = format!("{{block}}{}", name.name);
                        self.structs.push((key.clone(), table, conflict));
                        self.vars.push((inst.id, inst.name.clone(), with_array(Ty::Struct(key), arr.as_ref()), global));
                    }
                    None => {
                        for (m, t) in table {
                            // Anonymous block members are global variables.
                            self.vars.push((NodeId(u32::MAX), m, if conflict { Ty::Unknown } else { t }, true));
                        }
                    }
                }
            }
            _ => {}
        }
        walk::declaration(self, d)
    }
    fn visit_type_specifier(&mut self, t: &TypeSpecifier) {
        if let TypeKind::Struct(s) = &t.kind {
            if let Some(n) = &s.name {
                let mut table = HashMap::new();
                let mut conflict = false;
                member_table(&s.members, &mut table, &mut conflict);
                self.structs.push((n.name.clone(), table, conflict));
                self.other_globals.insert(n.name.clone());
            }
        }
        walk::type_specifier(self, t)
    }
    fn visit_stmt(&mut self, s: &Stmt) {
        let cond = match &s.kind {
            StmtKind::While { cond, .. } => Some(&**cond),
            StmtKind::For { cond: Some(c), .. } => Some(&**c),
            _ => None,
        };
        if let Some(Condition::Decl { ty, name, .. }) = cond {
            self.vars.push((name.id, name.name.clone(), spec_ty(&ty.ty), false));
        }
        walk::stmt(self, s)
    }
}

fn collect(sh: &Shader) -> Decls {
    let mut d = Decls::default();
    walk::items(&mut d, &sh.items);
    d
}

impl TypeEnv {
    /// Environment of a file from the declarations of `files`.
    pub(crate) fn build(files: &[&Shader], macros: &HashSet<String>) -> TypeEnv {
        let mut env = TypeEnv { macros: macros.clone(), ..Default::default() };
        let mut other: HashSet<String> = HashSet::new();
        for sh in files {
            env.precision |= precision_sensitive(sh);
            let d = collect(sh);
            env.memory.extend(d.memory.iter().cloned());
            for (_, name, t, global) in d.vars {
                if global {
                    let t = match env.globals.remove(&name) {
                        Some(old) => Ty::join(old, &t),
                        None => t,
                    };
                    env.globals.insert(name, t);
                }
            }
            for (name, t) in d.functions {
                let t = match env.functions.remove(&name) {
                    Some(old) => Ty::join(old, &t),
                    None => t,
                };
                env.functions.insert(name, t);
            }
            for (name, table, conflict) in d.structs {
                let new = (!conflict).then_some(table);
                let v = match env.structs.remove(&name) {
                    Some(old) if old == new => old,
                    Some(_) => None,
                    None => new,
                };
                env.structs.insert(name, v);
            }
            other.extend(d.other_globals);
        }
        // A spelling with several meanings, or a macro, has no reliable type.
        let ambiguous: Vec<String> = env.globals.keys()
            .filter(|n| other.contains(*n) || env.functions.contains_key(*n) || macros.contains(*n))
            .cloned().collect();
        for n in ambiguous {
            env.globals.insert(n, Ty::Unknown);
        }
        for (n, t) in env.functions.iter_mut() {
            if macros.contains(n) || crate::builtins::is_builtin_function(n) {
                *t = Ty::Unknown;
            }
        }
        for n in macros {
            env.structs.insert(n.clone(), None);
        }
        env
    }

    /// Environment of a standalone file (its own declarations only).
    pub fn for_shader(sh: &Shader) -> TypeEnv {
        TypeEnv::build(&[sh], &crate::transform::macro_names(sh))
    }

    /// Environment of every file of a group: declarations of every file of
    /// every unit containing it; `macros[f]` are the macro names visible in
    /// those units (plus externally injected defines).
    pub fn for_group(group: &ShaderGroup, macros: &[HashSet<String>]) -> Vec<TypeEnv> {
        (0..group.files.len())
            .map(|f| {
                let mut files: Vec<usize> = group.units.iter().filter(|u| u.files.contains(&f)).flat_map(|u| u.files.iter().copied()).collect();
                if files.is_empty() {
                    files.push(f);
                }
                files.sort_unstable();
                files.dedup();
                let shaders: Vec<&Shader> = files.iter().map(|&i| &group.files[i].shader).collect();
                TypeEnv::build(&shaders, &macros[f])
            })
            .collect()
    }

    fn member(&self, key: &str, m: &str) -> Ty {
        match self.structs.get(key) {
            Some(Some(t)) => t.get(m).cloned().unwrap_or(Ty::Unknown),
            _ => Ty::Unknown,
        }
    }

    /// Resolve `Struct(name)` declarations: only known, unambiguous structs.
    fn resolve(&self, t: Ty) -> Ty {
        match t {
            Ty::Struct(n) => match self.structs.get(&n) {
                Some(Some(_)) if !self.macros.contains(&n) => Ty::Struct(n),
                _ => Ty::Unknown,
            },
            Ty::Array(t, n) => {
                let t = self.resolve(*t);
                if t.is_known() { Ty::Array(Box::new(t), n) } else { Ty::Unknown }
            }
            t => t,
        }
    }
}

fn builtin_variable(n: &str) -> Ty {
    match n {
        "gl_Position" | "gl_FragCoord" | "gl_FragColor" => Ty::vector(Base::Float, 4),
        "gl_PointCoord" => Ty::vector(Base::Float, 2),
        "gl_PointSize" | "gl_FragDepth" => Ty::scalar(Base::Float),
        "gl_VertexID" | "gl_InstanceID" | "gl_VertexIndex" | "gl_InstanceIndex" | "gl_PrimitiveID" => Ty::scalar(Base::Int),
        "gl_FrontFacing" => Ty::scalar(Base::Bool),
        _ => Ty::Unknown,
    }
}

// --- expressions -------------------------------------------------------------------

/// Infer the types of every expression of `shader` in environment `env`.
pub fn infer(shader: &Shader, env: &TypeEnv) -> Types {
    let syms = analyze(shader);
    let decls = collect(shader);
    let mut decl_ty: HashMap<NodeId, Ty> = HashMap::new();
    for (id, _, t, _) in &decls.vars {
        decl_ty.insert(*id, env.resolve(t.clone()));
    }
    // Locals: join of their declarations; unified locals are unknown.
    let mut unified: HashSet<u32> = HashSet::new();
    for (l, w) in &syms.unions {
        unified.insert(*l);
        if let crate::symbols::UnionWith::Local(o) = w {
            unified.insert(*o);
        }
    }
    let mut local_ty: HashMap<u32, Ty> = HashMap::new();
    let mut target: HashMap<NodeId, Target> = HashMap::new();
    for o in &syms.occs {
        if o.pp {
            continue;
        }
        target.insert(o.id, o.target);
        if let (Target::Local(l), Some(t)) = (o.target, decl_ty.get(&o.id)) {
            let t = match local_ty.remove(&l) {
                Some(old) => Ty::join(old, t),
                None => t.clone(),
            };
            local_ty.insert(l, t);
        }
    }
    for l in unified {
        local_ty.insert(l, Ty::Unknown);
    }
    let mut inf = Infer { env, target, local_ty, out: Types { exprs: HashMap::new(), decls: decl_ty } };
    walk::items(&mut inf, &shader.items);
    inf.out
}

/// Convenience: infer a standalone file.
pub fn infer_standalone(shader: &Shader) -> Types {
    infer(shader, &TypeEnv::for_shader(shader))
}

struct Infer<'a> {
    env: &'a TypeEnv,
    target: HashMap<NodeId, Target>,
    local_ty: HashMap<u32, Ty>,
    out: Types,
}

impl Infer<'_> {
    fn get(&self, e: &Expr) -> Ty {
        self.out.of(e)
    }

    fn ident(&self, i: &Ident) -> Ty {
        if self.env.macros.contains(&i.name) {
            return Ty::Unknown;
        }
        match self.target.get(&i.id) {
            Some(Target::Local(l)) => self.local_ty.get(l).cloned().unwrap_or(Ty::Unknown),
            Some(Target::Global) => match self.env.globals.get(&i.name) {
                Some(t) => t.clone(),
                None if self.env.functions.contains_key(&i.name) || self.env.structs.contains_key(&i.name) => Ty::Unknown,
                None => builtin_variable(&i.name),
            },
            None => Ty::Unknown,
        }
    }

    fn compute(&self, e: &Expr) -> Ty {
        use ExprKind::*;
        match &e.kind {
            Ident(i) => self.ident(i),
            Int(i) => {
                if i.value.is_none() {
                    Ty::Unknown
                } else {
                    Ty::scalar(if i.unsigned { Base::Uint } else { Base::Int })
                }
            }
            Float(f) => Ty::scalar(if f.double { Base::Double } else { Base::Float }),
            Bool(_) => Ty::scalar(Base::Bool),
            Unary(op, x) => {
                let t = self.get(x);
                match (op, t.base()) {
                    (UnaryOp::Not, Some(Base::Bool)) if t.is_scalar() => t,
                    (UnaryOp::BitNot, Some(Base::Int | Base::Uint)) if !t.is_matrix() => t,
                    (UnaryOp::Plus | UnaryOp::Minus | UnaryOp::PreInc | UnaryOp::PreDec, Some(b)) if b != Base::Bool => t,
                    _ => Ty::Unknown,
                }
            }
            Postfix(_, x) => {
                let t = self.get(x);
                if matches!(t.base(), Some(b) if b != Base::Bool) { t } else { Ty::Unknown }
            }
            Binary(op, a, b) => binary(*op, &self.get(a), &self.get(b)),
            Assign(_, a, _) => self.get(a),
            Ternary(_, a, b) => Ty::join(self.get(a), &self.get(b)),
            Comma(_, b) => self.get(b),
            Index(a, _) => match self.get(a) {
                Ty::Array(t, _) => *t,
                Ty::Num { base, cols: 1, rows } if rows > 1 => Ty::scalar(base),
                Ty::Num { base, cols, rows } if cols > 1 => Ty::vector(base, rows),
                _ => Ty::Unknown,
            },
            Field(b, f) => match self.get(b) {
                Ty::Num { base, cols: 1, rows } => match swizzle_indices(&f.name) {
                    Some(ix) if ix.iter().all(|&i| i < rows) => Ty::vector(base, ix.len() as u8),
                    _ => Ty::Unknown,
                },
                Ty::Struct(key) => self.env.member(&key, &f.name),
                _ => Ty::Unknown,
            },
            Call { callee, args } => match callee {
                Callee::Type(t) => {
                    if t.array.is_some() {
                        return Ty::Unknown;
                    }
                    match &t.kind {
                        TypeKind::Builtin(k) => match Ty::from_keyword(k) {
                            t @ Ty::Num { .. } => t,
                            _ => Ty::Unknown,
                        },
                        _ => Ty::Unknown,
                    }
                }
                Callee::Method(_, m) if m.name == "length" && args.is_empty() => Ty::scalar(Base::Int),
                Callee::Method(..) => Ty::Unknown,
                Callee::Name(n) => {
                    if self.env.macros.contains(&n.name) {
                        return Ty::Unknown;
                    }
                    if let Some(t) = self.env.functions.get(&n.name) {
                        return if self.env.structs.contains_key(&n.name) { Ty::Unknown } else { self.env.resolve(t.clone()) };
                    }
                    if matches!(self.target.get(&n.id), Some(Target::Local(_))) {
                        // Local struct constructor (or an invalid call).
                        return Ty::Unknown;
                    }
                    if self.env.structs.contains_key(&n.name) {
                        return self.env.resolve(Ty::Struct(n.name.clone()));
                    }
                    if self.env.globals.contains_key(&n.name) {
                        return Ty::Unknown;
                    }
                    let tys: Vec<Ty> = args.iter().map(|a| self.get(a)).collect();
                    builtin_call(&n.name, &tys)
                }
            },
        }
    }
}

impl Visit for Infer<'_> {
    fn visit_expr(&mut self, e: &Expr) {
        walk::expr(self, e);
        let t = self.compute(e);
        if t.is_known() {
            self.out.exprs.insert(e.id, t);
        }
    }
}

/// Result type of `a op b` (`Unknown` if not modelled).
pub fn binary_type(op: BinaryOp, a: &Ty, b: &Ty) -> Ty {
    binary(op, a, b)
}

fn binary(op: BinaryOp, a: &Ty, b: &Ty) -> Ty {
    use BinaryOp::*;
    let (Ty::Num { base: ba, cols: ca, rows: ra }, Ty::Num { base: bb, cols: cb, rows: rb }) = (a, b) else {
        // `==`/`!=` on structs and arrays also give bool, but only when both
        // operands have the same type.
        return match op {
            Eq | Ne if a.is_known() && a == b => Ty::scalar(Base::Bool),
            _ => Ty::Unknown,
        };
    };
    let (ca, ra, cb, rb) = (*ca, *ra, *cb, *rb);
    let scalar_a = ca == 1 && ra == 1;
    let scalar_b = cb == 1 && rb == 1;
    match op {
        Lt | Gt | Le | Ge => {
            if scalar_a && scalar_b && *ba != Base::Bool && common_base(*ba, *bb).is_some() {
                Ty::scalar(Base::Bool)
            } else {
                Ty::Unknown
            }
        }
        Eq | Ne => {
            if common_base(*ba, *bb).is_some() && ca == cb && ra == rb {
                Ty::scalar(Base::Bool)
            } else {
                Ty::Unknown
            }
        }
        And | Or | Xor => {
            if *ba == Base::Bool && *bb == Base::Bool && scalar_a && scalar_b {
                Ty::scalar(Base::Bool)
            } else {
                Ty::Unknown
            }
        }
        Shl | Shr => {
            let int = |b: Base| matches!(b, Base::Int | Base::Uint);
            if int(*ba) && int(*bb) && ca == 1 && cb == 1 && (rb == 1 || rb == ra) {
                a.clone()
            } else {
                Ty::Unknown
            }
        }
        Add | Sub | Mul | Div | Mod | BitAnd | BitOr | BitXor => {
            let Some(base) = common_base(*ba, *bb) else { return Ty::Unknown };
            if base == Base::Bool {
                return Ty::Unknown;
            }
            let integer = matches!(base, Base::Int | Base::Uint);
            if matches!(op, Mod | BitAnd | BitOr | BitXor) {
                // Integer only, and no implicit conversion between operands.
                if !integer || ba != bb || ca > 1 || cb > 1 {
                    return Ty::Unknown;
                }
            }
            if (ca > 1 || cb > 1) && integer {
                return Ty::Unknown;
            }
            let num = |cols, rows| Ty::Num { base, cols, rows };
            if scalar_a {
                return num(cb, rb);
            }
            if scalar_b {
                return num(ca, ra);
            }
            if op == Mul && (ca > 1 || cb > 1) {
                // Linear-algebraic product.
                return if ca > 1 && cb == 1 {
                    if ca == rb { num(1, ra) } else { Ty::Unknown }
                } else if ca == 1 {
                    if ra == rb { num(1, cb) } else { Ty::Unknown }
                } else if ca == rb {
                    num(cb, ra)
                } else {
                    Ty::Unknown
                };
            }
            if ca == cb && ra == rb { num(ca, ra) } else { Ty::Unknown }
        }
    }
}

/// Return type of a built-in function call (`Unknown` if not modelled or the
/// argument types are not known well enough).
pub fn builtin_call(name: &str, args: &[Ty]) -> Ty {
    // Component-wise functions returning their `genType` argument type.
    let gen = |shape_arg: usize, gen_args: &[usize]| -> Ty {
        let Some(Ty::Num { cols: 1, rows, .. }) = args.get(shape_arg) else { return Ty::Unknown };
        let mut base: Option<Base> = None;
        for &i in gen_args {
            let Some(Ty::Num { base: b, cols: 1, rows: r }) = args.get(i) else { return Ty::Unknown };
            if *r != 1 && r != rows {
                return Ty::Unknown;
            }
            base = match base {
                None => Some(*b),
                Some(x) => match common_base(x, *b) {
                    Some(c) => Some(c),
                    None => return Ty::Unknown,
                },
            };
        }
        match base {
            Some(b) if b != Base::Bool => Ty::vector(b, *rows),
            _ => Ty::Unknown,
        }
    };
    let float_only = |t: Ty| if matches!(t.base(), Some(Base::Float | Base::Double)) { t } else { Ty::Unknown };
    let n = args.len();
    match (name, n) {
        ("radians" | "degrees" | "sin" | "cos" | "tan" | "asin" | "acos" | "sinh" | "cosh" | "tanh" | "asinh" | "acosh" | "atanh"
        | "exp" | "log" | "exp2" | "log2" | "sqrt" | "inversesqrt" | "floor" | "trunc" | "round" | "roundEven" | "ceil" | "fract"
        | "normalize" | "dFdx" | "dFdy" | "fwidth" | "dFdxFine" | "dFdyFine" | "dFdxCoarse" | "dFdyCoarse" | "fwidthFine" | "fwidthCoarse", 1) => {
            float_only(gen(0, &[0]))
        }
        ("abs" | "sign", 1) => gen(0, &[0]),
        ("atan", 1) => float_only(gen(0, &[0])),
        ("atan" | "pow", 2) => float_only(gen(0, &[0, 1])),
        ("mod", 2) => float_only(gen(0, &[0, 1])),
        ("min" | "max", 2) => gen(0, &[0, 1]),
        ("clamp", 3) => gen(0, &[0, 1, 2]),
        ("mix", 3) => match args.get(2).and_then(Ty::base) {
            Some(Base::Bool) => Ty::Unknown,
            _ => float_only(gen(0, &[0, 1, 2])),
        },
        ("step", 2) => float_only(gen(1, &[0, 1])),
        ("smoothstep", 3) => float_only(gen(2, &[0, 1, 2])),
        ("reflect", 2) | ("faceforward", 3) => float_only(gen(0, &(0..n).collect::<Vec<_>>())),
        ("refract", 3) => float_only(gen(0, &[0, 1])),
        ("length", 1) | ("distance", 2) | ("dot", 2) => match float_only(gen(0, &(0..n).collect::<Vec<_>>())).base() {
            Some(b) => Ty::scalar(b),
            None => Ty::Unknown,
        },
        ("cross", 2) => match float_only(gen(0, &[0, 1])) {
            t @ Ty::Num { rows: 3, .. } => t,
            _ => Ty::Unknown,
        },
        ("floatBitsToInt" | "floatBitsToUint", 1) => match &args[0] {
            Ty::Num { base: Base::Float, cols: 1, rows } => Ty::vector(if name == "floatBitsToInt" { Base::Int } else { Base::Uint }, *rows),
            _ => Ty::Unknown,
        },
        ("intBitsToFloat" | "uintBitsToFloat", 1) => match &args[0] {
            Ty::Num { base, cols: 1, rows } if (*base == Base::Int) == (name == "intBitsToFloat") && matches!(base, Base::Int | Base::Uint) => {
                Ty::vector(Base::Float, *rows)
            }
            _ => Ty::Unknown,
        },
        ("transpose", 1) => match &args[0] {
            Ty::Num { base, cols, rows } if *cols > 1 => Ty::Num { base: *base, cols: *rows, rows: *cols },
            _ => Ty::Unknown,
        },
        ("inverse", 1) => match &args[0] {
            t @ Ty::Num { cols, rows, .. } if *cols > 1 && cols == rows => t.clone(),
            _ => Ty::Unknown,
        },
        ("determinant", 1) => match &args[0] {
            Ty::Num { base, cols, rows } if *cols > 1 && cols == rows => Ty::scalar(*base),
            _ => Ty::Unknown,
        },
        ("matrixCompMult", 2) => match (&args[0], &args[1]) {
            (a @ Ty::Num { cols, .. }, b) if *cols > 1 && a == b => a.clone(),
            _ => Ty::Unknown,
        },
        ("lessThan" | "lessThanEqual" | "greaterThan" | "greaterThanEqual" | "equal" | "notEqual", 2) => match (&args[0], &args[1]) {
            (Ty::Num { base: a, cols: 1, rows }, Ty::Num { base: b, cols: 1, rows: r2 }) if a == b && rows == r2 && *rows > 1 => {
                Ty::vector(Base::Bool, *rows)
            }
            _ => Ty::Unknown,
        },
        ("any" | "all", 1) => match &args[0] {
            Ty::Num { base: Base::Bool, cols: 1, rows } if *rows > 1 => Ty::scalar(Base::Bool),
            _ => Ty::Unknown,
        },
        ("not", 1) => match &args[0] {
            t @ Ty::Num { base: Base::Bool, cols: 1, rows } if *rows > 1 => t.clone(),
            _ => Ty::Unknown,
        },
        ("texture" | "textureLod" | "textureOffset" | "textureProj" | "textureProjLod" | "textureProjOffset" | "textureLodOffset"
        | "textureGrad" | "textureGradOffset" | "textureProjGrad" | "texelFetch" | "texelFetchOffset", _) if n >= 2 => {
            // Non-shadow samplers return a 4-component vector of the
            // sampler's basic type; shadow lookups return a float.
            match &args[0] {
                Ty::Opaque(s) if s.contains("sampler") && !s.contains("Shadow") => {
                    let base = if s.starts_with('i') { Base::Int } else if s.starts_with('u') { Base::Uint } else { Base::Float };
                    Ty::vector(base, 4)
                }
                _ => Ty::Unknown,
            }
        }
        _ => Ty::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, ParseOptions};

    /// Types of the expressions initializing `r0`, `r1`, ... in `main`.
    fn results(src: &str) -> Vec<Ty> {
        let sh = parse(src, &ParseOptions::default()).unwrap();
        let t = infer_standalone(&sh);
        struct Find<'a>(&'a Types, Vec<(String, Ty)>);
        impl Visit for Find<'_> {
            fn visit_declaration(&mut self, d: &Declaration) {
                if let DeclKind::Variables { declarators, .. } = &d.kind {
                    for dc in declarators {
                        if dc.name.name.starts_with('r') {
                            if let Some(Initializer::Expr(e)) = &dc.init {
                                self.1.push((dc.name.name.clone(), self.0.of(e)));
                            }
                        }
                    }
                }
                walk::declaration(self, d)
            }
        }
        let mut f = Find(&t, vec![]);
        walk::items(&mut f, &sh.items);
        f.1.into_iter().map(|x| x.1).collect()
    }

    const V2: Ty = Ty::vector(Base::Float, 2);
    const V3: Ty = Ty::vector(Base::Float, 3);
    const V4: Ty = Ty::vector(Base::Float, 4);
    const F: Ty = Ty::scalar(Base::Float);
    const I: Ty = Ty::scalar(Base::Int);
    const B: Ty = Ty::scalar(Base::Bool);
    const U: Ty = Ty::Unknown;

    #[test]
    fn literals_operators_and_conversions() {
        let r = results("void main(){int i;uint u;float f;vec3 v;mat4 m;mat2x3 n;\
            float r0=1.;int r1=i*2;float r2=i*2.;vec3 r3=v*2;vec4 r4=m*vec4(v,1);vec3 r5=n*vec2(1);\
            vec2 r6=vec3(1)*n;bool r7=i<f;uint r8=i+u;int r9=i%2;float ra=f%2.;bool rb=v==v;}");
        assert_eq!(r, vec![F, I, F, V3, V4, V3, V2, B, U, I, U, B]);
    }

    #[test]
    fn swizzles_members_and_indexing() {
        let r = results("struct S{vec2 p;float w[3];};uniform B{mat3 rot;}blk;S s;\
            void main(){vec4 v;float r0=v.x;vec3 r1=v.zyx;vec2 r2=v.rg;float r3=v.xr;vec2 r4=s.p;float r5=s.w[1];\
            vec3 r6=blk.rot[0];float r7=blk.rot[0][1];int r8=s.w.length();vec2 r9=v.xyzwx;S ra=S(vec2(0),float[3](1.,2.,3.));}");
        assert_eq!(r, vec![F, V3, V2, U, V2, F, V3, F, I, U, Ty::Struct("S".into())]);
    }

    #[test]
    fn builtins_and_functions() {
        let r = results("uniform sampler2D t;uniform usampler2D ut;float g(float x){return x;}vec2 h(vec2 x){return x;}vec3 h(vec3 x){return x;}\
            void main(){vec3 v;float r0=length(v);vec3 r1=mix(v,v,.5);vec3 r2=max(v,0);vec4 r3=texture(t,v.xy);uvec4 r4=texelFetch(ut,ivec2(0),0);\
            float r5=g(1.);vec2 r6=h(vec2(1));vec3 r7=step(.5,v);float r8=dot(v,v);vec3 r9=cross(v,v);float ra=unknownFn(v);}");
        assert_eq!(r, vec![F, V3, V3, V4, Ty::vector(Base::Uint, 4), F, U, V3, F, V3, U]);
    }

    #[test]
    fn branches_macros_and_unions_are_unknown() {
        // A local declared with different types in two branches.
        let r = results("void main(){\n#ifdef A\nfloat x;\n#else\nvec2 x;\n#endif\nfloat r0=x;\n}");
        assert_eq!(r, vec![U]);
        // A global with a type that differs per branch.
        let r = results("#ifdef A\nfloat g;\n#else\nint g;\n#endif\nvoid main(){float r0=g;float r1=g+1.;}");
        assert_eq!(r, vec![U, U]);
        // Same type in both branches is fine.
        let r = results("#ifdef A\nfloat g=1.;\n#else\nfloat g=2.;\n#endif\nvoid main(){float r0=g;}");
        assert_eq!(r, vec![F]);
        // Macros.
        let r = results("#define M 1.\n#define F(x) x\nfloat g;void main(){float r0=M;float r1=F(g);float r2=g*M;}");
        assert_eq!(r, vec![U, U, U]);
        // A conditional local declaration that may or may not hide a global.
        let r = results("float g;void main(){\n#ifdef A\nint g;\n#endif\nfloat r0=g;}");
        assert_eq!(r, vec![U]);
        // A user function overloading a built-in name.
        let r = results("float length(vec3 v){return 1.;}void main(){vec3 v;float r0=length(v);}");
        assert_eq!(r, vec![U]);
        // A user function whose overloads disagree.
        let r = results("float k(float x){return x;}vec2 k(vec2 x){return x;}void main(){float r0=k(1.);}");
        assert_eq!(r, vec![U]);
    }

    #[test]
    fn group_environment_joins_unit_declarations() {
        let mc: Option<crate::McVersion> = Some("1.21.5".parse().unwrap());
        let files = [
            ("minecraft:shaders/include/a.glsl", "vec3 helper(vec3 v){return v;}const float K=2.;"),
            ("minecraft:shaders/core/x.vsh", "#version 150\n#moj_import <minecraft:a.glsl>\nvoid main(){vec3 r0=helper(vec3(K));float r1=K;}"),
        ];
        let files = files.iter().map(|(id, src)| {
            let mut o = ParseOptions::for_path(id);
            o.minecraft = mc.clone();
            crate::GroupFile { id: id.to_string(), shader: parse(src, &o).unwrap() }
        }).collect();
        let g = ShaderGroup::new(files, mc);
        let macros = g.macro_names_per_file();
        let envs = TypeEnv::for_group(&g, &macros);
        let f = g.index_of("minecraft:shaders/core/x.vsh").unwrap();
        let t = infer(&g.files[f].shader, &envs[f]);
        let mut got: Vec<Ty> = t.exprs.values().cloned().collect();
        got.sort_by_key(|t| format!("{t:?}"));
        assert!(got.contains(&V3) && got.contains(&F), "{got:?}");
        // Alone, the stage does not know `helper` or `K`.
        let alone = infer_standalone(&g.files[f].shader);
        let count = |t: &Types, ty: &Ty| t.exprs.values().filter(|x| *x == ty).count();
        // `vec3(K)` and `helper(..)` in the unit; only the constructor alone.
        assert_eq!((count(&t, &V3), count(&alone, &V3)), (2, 1));
        assert_eq!((count(&t, &F), count(&alone, &F)), (2, 0)); // both `K` references
    }
}
