//! Type-directed expression simplifications (obfuscator transformations).
//!
//! All of them use [`crate::types`] and do nothing where a type is unknown.
//! None changes the value, type, precision, evaluation count of an impure
//! expression, side effects or evaluation order. Every site is skipped when
//! it involves a macro name or is (part of) a macro argument, because the
//! preprocessor could observe or reinterpret the tokens.
//!
//! * `constructor_int_literals`: `vec3(1.)` → `vec3(1)`, `mat2(2.,0.,0.,2.)`
//!   → `mat2(2,0,0,2)`. A direct argument of a `float`-based vector, matrix
//!   or scalar constructor that is a `float` literal with an integer value
//!   of magnitude at most 2^24 is written as an `int` literal. Constructors
//!   convert each scalar argument with the int→float conversion, which is
//!   exact for |v| ≤ 2^24, so the constructed value is bit-identical. A
//!   negated literal (`-1.` → `-1`) is converted only when it is not zero:
//!   `-0.` is negative zero but `-0` is the integer 0 (positive zero).
//! * `constructor_swizzles`, inside built-in vector constructors:
//!   - adjacent swizzles of the same pure base, `vec4(a.x,a.y,..)` →
//!     `vec4(a.xy,..)` (pure: identifiers, fields and indexing by pure
//!     expressions; the base is then evaluated once instead of several
//!     times, which no pure expression can observe);
//!   - an identity swizzle `a.xy` of a `vec2` `a` → `a` (in any context;
//!     `a.xy` and `a` designate the same components, also as an lvalue);
//!   - a constructor `T(e)` whose single argument already has exactly type
//!     `T` → `e` (`vec3(v.xyz)` → `v.xyz`; a constructor of the same type is
//!     the identity);
//!   - the last argument `b.xy` of a vector constructor, where `b` is a
//!     wider vector of the constructor's basic type and the constructor
//!     needs exactly the leading components → `b` (GLSL drops the unused
//!     trailing components of the last argument, §5.4.2). Not with a
//!     conversion: `ivec2(v.xy)` → `ivec2(v)` would convert every component.
//! * `fold_constants`: `15.5/16.` → `.96875`. See [`fold_float`] for the
//!   exactness argument. Only `+`, `-`, `*` and division by a power of two of
//!   two `float` literals, and `+`, `-`, `*`, exact `/` of non-negative
//!   `int` literals without overflow.

use crate::ast::*;
use crate::literal::{Decimal, FloatLit, IntLit, Radix};
use crate::types::{swizzle_indices, Base, Ty, Types};
use crate::visit::{walk_mut, VisitMut};
use crate::Shader;
use std::collections::HashSet;

fn macro_free(e: &Expr, macros: &HashSet<String>) -> bool {
    struct C<'a>(&'a HashSet<String>, bool);
    impl crate::visit::Visit for C<'_> {
        fn visit_ident(&mut self, i: &Ident, _: crate::visit::IdentRole) {
            self.1 |= self.0.contains(&i.name);
        }
        fn visit_expr(&mut self, e: &Expr) {
            self.1 |= e.macro_argument || e.grouping > 0;
            if !self.1 {
                crate::visit::walk::expr(self, e)
            }
        }
    }
    let mut c = C(macros, false);
    crate::visit::Visit::visit_expr(&mut c, e);
    !c.1
}

/// Side-effect-free and call-free expression (its evaluation count is unobservable).
fn pure(e: &Expr) -> bool {
    use ExprKind::*;
    match &e.kind {
        Ident(_) | Int(_) | Float(_) | Bool(_) => true,
        Unary(op, x) => !matches!(op, UnaryOp::PreInc | UnaryOp::PreDec) && pure(x),
        Binary(_, x, y) | Index(x, y) => pure(x) && pure(y),
        Field(x, _) => pure(x),
        _ => false,
    }
}

fn same(a: &Expr, b: &Expr) -> bool {
    use ExprKind::*;
    match (&a.kind, &b.kind) {
        (Ident(x), Ident(y)) => x.name == y.name,
        (Int(x), Int(y)) => x.key() == y.key(),
        (Float(x), Float(y)) => x.key() == y.key(),
        (Bool(x), Bool(y)) => x == y,
        (Unary(o, x), Unary(p, y)) => o == p && same(x, y),
        (Binary(o, x1, x2), Binary(p, y1, y2)) => o == p && same(x1, y1) && same(x2, y2),
        (Index(x1, x2), Index(y1, y2)) => same(x1, y1) && same(x2, y2),
        (Field(x, f), Field(y, g)) => f.name == g.name && same(x, y),
        _ => false,
    }
}

fn constructor_ty(callee: &Callee) -> Option<Ty> {
    match callee {
        Callee::Type(t) if t.array.is_none() => match &t.kind {
            TypeKind::Builtin(k) => match Ty::from_keyword(k) {
                t @ Ty::Num { .. } => Some(t),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

// --- integer literals in float constructors --------------------------------------

/// Integer value of an exact decimal, if it is an integer with |v| ≤ 2^24.
fn small_integer(d: &Decimal) -> Option<u32> {
    if d.digits.is_empty() {
        return Some(0);
    }
    if d.exp < 0 || d.digits.len() as i64 + d.exp > 8 {
        return None;
    }
    let mut v: u64 = d.digits.parse().ok()?;
    for _ in 0..d.exp {
        v *= 10;
    }
    (v <= 1 << 24).then_some(v as u32)
}

fn int_expr(v: u32, like: &Expr) -> Expr {
    Expr {
        grouping: 0,
        source_grouping: 0,
        macro_argument: false,
        kind: ExprKind::Int(IntLit { text: v.to_string(), value: Some(v), unsigned: false, radix: Radix::Dec }),
        span: like.span,
        id: like.id,
    }
}

/// Replace an exact float literal when the surrounding context supplies the conversion.
fn rewrite_int_literal(value: &mut Expr, sites: &mut crate::transform::Sites) {
    if value.macro_argument || value.grouping > 0 {
        return;
    }
    let exact_integer = |kind: &ExprKind| match kind {
        ExprKind::Float(f) if !f.double => f.value.as_ref().and_then(small_integer),
        _ => None,
    };
    if let ExprKind::Unary(UnaryOp::Minus, operand) = &mut value.kind {
        if !operand.macro_argument && operand.grouping == 0 {
            if let Some(integer) = exact_integer(&operand.kind).filter(|&integer| integer != 0) {
                if sites.take() {
                    **operand = int_expr(integer, operand);
                }
            }
        }
    } else if let Some(integer) = exact_integer(&value.kind) {
        if sites.take() {
            *value = int_expr(integer, value);
        }
    }
}

/// `vec3(1.)` → `vec3(1)` (see module docs).
pub fn constructor_int_literals(shader: &mut Shader, macros: &HashSet<String>, sel: &mut crate::transform::Sites) -> usize {
    struct V<'a>(&'a HashSet<String>, &'a mut crate::transform::Sites);
    impl VisitMut for V<'_> {
        fn visit_expr(&mut self, e: &mut Expr) {
            walk_mut::expr(self, e);
            if e.macro_argument || e.grouping > 0 {
                return;
            }
            if let ExprKind::Call { callee, args } = &mut e.kind {
                let keyword_macro = matches!(callee, Callee::Type(t) if matches!(&t.kind, TypeKind::Builtin(k) if self.0.contains(k)));
                if !keyword_macro && matches!(constructor_ty(callee), Some(Ty::Num { base: Base::Float, .. })) {
                    for a in args {
                        rewrite_int_literal(a, self.1);
                    }
                }
            }
        }
    }
    let mut v = V(macros, sel);
    walk_mut::items(&mut v, &mut shader.items);
    v.1.applied
}

/// Shorten exact integral literals in explicitly typed scalar float declarations.
pub fn float_initializer_int_literals(
    shader: &mut Shader,
    macros: &HashSet<String>,
    sites: &mut crate::transform::Sites,
) -> usize {
    struct Initializers<'a> {
        macros: &'a HashSet<String>,
        sites: &'a mut crate::transform::Sites,
    }

    impl VisitMut for Initializers<'_> {
        fn visit_declaration(&mut self, declaration: &mut Declaration) {
            walk_mut::declaration(self, declaration);
            let DeclKind::Variables { ty, declarators } = &mut declaration.kind else {
                return;
            };
            if ty.ty.array.is_some()
                || !matches!(&ty.ty.kind, TypeKind::Builtin(k) if k == "float")
                || ty.qualifiers.iter().any(|q| !matches!(q, Qualifier::Keyword(k) if k == "const"))
            {
                return;
            }
            for variable in declarators {
                if variable.array.is_some() || self.macros.contains(&variable.name.name) {
                    continue;
                }
                let Some(Initializer::Expr(value)) = &mut variable.init else {
                    continue;
                };
                rewrite_int_literal(value, self.sites);
            }
        }
    }

    if macros.contains("float") || macros.contains("const") {
        return 0;
    }
    let mut visitor = Initializers { macros, sites };
    walk_mut::items(&mut visitor, &mut shader.items);
    visitor.sites.applied
}

/// Use the scalar form of a vector constructor for identical literal lanes.
pub fn constructor_splats(
    shader: &mut Shader,
    macros: &HashSet<String>,
    sites: &mut crate::transform::Sites,
) -> usize {
    fn scalar_literal(expr: &Expr) -> bool {
        if matches!(expr.kind, ExprKind::Bool(_)) {
            return true;
        }
        let number = match &expr.kind {
            ExprKind::Unary(UnaryOp::Minus, operand) => operand,
            _ => expr,
        };
        match &number.kind {
            ExprKind::Int(literal) => literal.value.is_some(),
            ExprKind::Float(literal) => literal.value.is_some(),
            _ => false,
        }
    }

    struct Splat<'a> {
        macros: &'a HashSet<String>,
        sites: &'a mut crate::transform::Sites,
    }

    impl VisitMut for Splat<'_> {
        fn visit_expr(&mut self, expr: &mut Expr) {
            walk_mut::expr(self, expr);
            let ExprKind::Call { callee: Callee::Type(ty), args } = &expr.kind else {
                return;
            };
            let TypeKind::Builtin(keyword) = &ty.kind else {
                return;
            };
            let Some(width @ 2..=4) = Ty::from_keyword(keyword).vector_size() else {
                return;
            };
            if ty.array.is_some() || self.macros.contains(keyword) || args.len() != usize::from(width) {
                return;
            }
            let first = &args[0];
            // GLSL §5.4.2 replicates a single scalar across vector lanes.
            // Match typed literals and keep their sign, including negative zero.
            if scalar_literal(first)
                && args[1..].iter().all(|arg| same(first, arg))
                && macro_free(expr, self.macros)
                && self.sites.take()
            {
                let ExprKind::Call { args, .. } = &mut expr.kind else { unreachable!() };
                args.truncate(1);
            }
        }
    }

    let mut visitor = Splat { macros, sites };
    walk_mut::items(&mut visitor, &mut shader.items);
    visitor.sites.applied
}

// --- swizzles -------------------------------------------------------------------------

const SETS: [&[u8; 4]; 3] = [b"xyzw", b"rgba", b"stpq"];

fn swizzle_name(first: &str, ix: &[u8]) -> String {
    let set = SETS.iter().find(|s| s.contains(&first.as_bytes()[0])).unwrap();
    ix.iter().map(|&i| set[i as usize] as char).collect()
}

/// `(base, indices, base vector size)` of a swizzle of a vector of known type.
fn swizzle<'e>(e: &'e Expr, types: &Types) -> Option<(&'e Expr, &'e Ident, Vec<u8>, u8)> {
    let ExprKind::Field(b, f) = &e.kind else { return None };
    let n = match types.of(b) {
        Ty::Num { cols: 1, rows, .. } if rows > 1 => rows,
        _ => return None,
    };
    let ix = swizzle_indices(&f.name)?;
    ix.iter().all(|&i| i < n).then_some((b, f, ix, n))
}

fn is_prefix(ix: &[u8]) -> bool {
    ix.iter().enumerate().all(|(k, &i)| k as u8 == i)
}

struct Swz<'a> {
    types: &'a Types,
    macros: &'a HashSet<String>,
    sel: &'a mut crate::transform::Sites,
}

impl Swz<'_> {
    fn ok(&self, e: &Expr) -> bool {
        macro_free(e, self.macros)
    }

    /// `a.xy` (a: vec2) → `a`.
    fn identity(&mut self, e: &mut Expr) -> bool {
        let Some((_, _, ix, n)) = swizzle(e, self.types) else { return false };
        if ix.len() as u8 != n || !is_prefix(&ix) || !self.ok(e) || !self.sel.take() {
            return false;
        }
        let ExprKind::Field(b, _) = std::mem::replace(&mut e.kind, ExprKind::Bool(false)) else { unreachable!() };
        *e = *b;
        true
    }

    fn constructor(&mut self, e: &mut Expr) -> usize {
        let Some(cty) = (match &e.kind {
            ExprKind::Call { callee, .. } => constructor_ty(callee),
            _ => None,
        }) else {
            return 0;
        };
        let Some(need) = cty.vector_size().filter(|&n| n > 1) else { return 0 };
        if !self.ok(e) {
            return 0;
        }
        let ExprKind::Call { args, .. } = &mut e.kind else { unreachable!() };
        let mut n = 0;
        // Coalesce adjacent swizzles of one pure base.
        let mut i = 0;
        while i + 1 < args.len() {
            let merged = match (swizzle(&args[i], self.types), swizzle(&args[i + 1], self.types)) {
                (Some((b1, f1, ix1, n1)), Some((b2, _, ix2, n2)))
                    if n1 == n2 && ix1.len() + ix2.len() <= 4 && pure(b1) && same(b1, b2) =>
                {
                    let ix: Vec<u8> = ix1.iter().chain(&ix2).copied().collect();
                    Some(swizzle_name(&f1.name, &ix))
                }
                _ => None,
            };
            match merged {
                Some(name) if !self.macros.contains(&name) && self.sel.take() => {
                    args.remove(i + 1);
                    if let ExprKind::Field(_, f) = &mut args[i].kind {
                        f.name = name;
                    }
                    n += 1;
                }
                _ => i += 1,
            }
        }
        // The types map does not know merged swizzles; recompute locally.
        let arg_ty = |a: &Expr, types: &Types| -> Ty {
            if let ExprKind::Field(b, f) = &a.kind {
                if let (Ty::Num { base, cols: 1, rows }, Some(ix)) = (types.of(b), swizzle_indices(&f.name)) {
                    if rows > 1 && ix.iter().all(|&i| i < rows) {
                        return Ty::vector(base, ix.len() as u8);
                    }
                }
            }
            types.of(a)
        };
        // `T(e)` with `e` of type `T`: the constructor is the identity.
        if args.len() == 1 && arg_ty(&args[0], self.types) == cty && self.sel.take() {
            let a = args.pop().unwrap();
            *e = a;
            return n + 1 + self.identity(e) as usize;
        }
        // Identity swizzles of arguments; a wider last argument.
        let mut used = 0u32;
        let count = args.len();
        for (k, a) in args.iter_mut().enumerate() {
            let t = arg_ty(a, self.types);
            let Some(c) = t.components() else { break };
            // Only without a conversion: `ivec2(v4)` would convert all four
            // components of `v4`, not two (extra runtime work).
            if k + 1 == count && !t.is_matrix() && t.base() == cty.base() {
                if let Some((_, _, ix, w)) = swizzle(a, self.types) {
                    let remaining = need as u32 - used;
                    if is_prefix(&ix) && ix.len() as u32 == remaining && w as u32 > remaining && self.sel.take() {
                        let ExprKind::Field(b, _) = std::mem::replace(&mut a.kind, ExprKind::Bool(false)) else { unreachable!() };
                        *a = *b;
                        n += 1;
                        continue;
                    }
                }
            }
            if self.identity(a) {
                n += 1;
            }
            used += c;
        }
        n
    }
}

impl VisitMut for Swz<'_> {
    fn visit_expr(&mut self, e: &mut Expr) {
        walk_mut::expr(self, e);
        if self.constructor(e) == 0 {
            self.identity(e);
        }
    }
}

/// Swizzle and constructor shortening (see module docs).
pub fn constructor_swizzles(shader: &mut Shader, types: &Types, macros: &HashSet<String>, sel: &mut crate::transform::Sites) -> usize {
    let before = sel.applied;
    let mut v = Swz { types, macros, sel };
    walk_mut::items(&mut v, &mut shader.items);
    v.sel.applied - before
}

// --- swizzle sets ----------------------------------------------------------------

/// `v.rgb` → `v.xyz`, `v.a` → `v.w`, `t.st` → `t.xy`: the three swizzle
/// sets name the same components (GLSL 4.60 §5.5), so the expression is
/// unchanged; using one set makes the text more repetitive for DEFLATE.
/// Only where the base is known to be a vector (a struct member spelled
/// `rgb` is not a swizzle) and no macro is involved.
///
/// `set` is the first letter of the target set (`'x'` or `'r'`).
pub fn swizzle_sets(shader: &mut Shader, types: &Types, macros: &HashSet<String>, set: &str, sel: &mut crate::transform::Sites) -> usize {
    struct V<'a>(&'a Types, &'a HashSet<String>, &'a mut crate::transform::Sites, &'a str);
    impl VisitMut for V<'_> {
        fn visit_expr(&mut self, e: &mut Expr) {
            walk_mut::expr(self, e);
            if e.macro_argument || e.grouping > 0 {
                return;
            }
            let ExprKind::Field(b, f) = &mut e.kind else { return };
            if !matches!(self.0.of(b), Ty::Num { cols: 1, rows, .. } if rows > 1) || self.1.contains(&f.name) || !macro_free(b, self.1) {
                return;
            }
            let Some(ix) = swizzle_indices(&f.name) else { return };
            // The new spelling must not be a macro either (`#define g ...`
            // would turn `a.g` into `a.(...)`).
            let new = swizzle_name(self.3, &ix);
            if new != f.name && !self.1.contains(&new) && self.2.take() {
                f.name = new;
            }
        }
    }
    let before = sel.applied;
    let mut v = V(types, macros, sel, set);
    walk_mut::items(&mut v, &mut shader.items);
    v.2.applied - before
}

// --- compound assignment into the declaration -----------------------------------------

/// `vec4 a=A;a*=B;` → `vec4 a=A*B;` when the assignment directly follows the
/// declaration (of its last declarator), its destination is that local
/// variable (resolved, not unified with anything, not used by any macro),
/// `B` does not mention it, and `T op B` has exactly the declared type `T`.
/// `a op= B` means `a = a op B` with `a` read once; `a` holds `A` at that
/// point and `B` cannot reach it, so `A op B` computes the same value in the
/// same order (`A` first, then `B`). `A` must already have type `T` (no
/// implicit conversion at the declaration), no qualifier is allowed on the
/// declaration, and nothing is done where precision qualifiers matter.
pub fn declaration_compound(shader: &mut Shader, env: &crate::types::TypeEnv, macros: &HashSet<String>, pinned: &HashSet<String>, sel: &mut crate::transform::Sites) -> usize {
    use crate::symbols::{analyze, Target, UnionWith};
    // `a` rounds `A` to its own precision (see `TypeEnv::precision`).
    if env.precision {
        return 0;
    }
    let types = crate::types::infer(shader, env);
    let syms = analyze(shader);
    let mut unified: HashSet<u32> = HashSet::new();
    for (l, w) in &syms.unions {
        unified.insert(*l);
        if let UnionWith::Local(o) = w {
            unified.insert(*o);
        }
    }
    let target: std::collections::HashMap<NodeId, u32> = syms.occs.iter().filter_map(|o| match o.target {
        Target::Local(l) if !o.pp && !unified.contains(&l) => Some((o.id, l)),
        _ => None,
    }).collect();
    struct V<'a> {
        types: &'a Types,
        target: &'a std::collections::HashMap<NodeId, u32>,
        macros: &'a HashSet<String>,
        pinned: &'a HashSet<String>,
        sel: &'a mut crate::transform::Sites,
        next_id: u32,
        /// Types of the initializers built here (`T op B` has type `T`).
        built: std::collections::HashMap<NodeId, Ty>,
    }
    impl V<'_> {
        fn list(&mut self, stmts: &mut Vec<Stmt>) {
            let mut i = 0;
            while i + 1 < stmts.len() {
                if self.try_at(stmts, i) {
                    stmts.remove(i + 1);
                } else {
                    i += 1;
                }
            }
        }
        fn try_at(&mut self, stmts: &mut [Stmt], i: usize) -> bool {
            let (head, tail) = stmts.split_at_mut(i + 1);
            let StmtKind::Declaration(Declaration { kind: DeclKind::Variables { ty, declarators }, .. }) = &mut head[i].kind else { return false };
            let StmtKind::Expr(Expr { kind: ExprKind::Assign(aop, l, b), grouping: 0, macro_argument: false, .. }) = &tail[0].kind else { return false };
            if !ty.qualifiers.is_empty() || ty.ty.array.is_some() || !matches!(ty.ty.kind, TypeKind::Builtin(_)) {
                return false;
            }
            let Some(d) = declarators.last_mut() else { return false };
            let Some(op) = binary_of(*aop) else { return false };
            let ExprKind::Ident(dest) = &l.kind else { return false };
            let (Some(&dl), Some(&ul)) = (self.target.get(&d.name.id), self.target.get(&dest.id)) else { return false };
            let t = match self.types.decls.get(&d.name.id) {
                Some(t @ Ty::Num { base, .. }) if *base != Base::Double => t.clone(),
                _ => return false,
            };
            let Some(Initializer::Expr(a)) = &d.init else { return false };
            // `a` holds `A` converted to `T`; `A op B` without that
            // conversion would compute in `A`'s type (`float a=i;a+=j;`
            // with `int`s adds in `float`, `i+j` in `int`).
            if self.built.get(&a.id).cloned().unwrap_or_else(|| self.types.of(a)) != t {
                return false;
            }
            let mentions = |e: &Expr| {
                struct M<'a>(&'a str, bool);
                impl crate::visit::Visit for M<'_> {
                    fn visit_ident(&mut self, i: &Ident, _: crate::visit::IdentRole) {
                        self.1 |= i.name == self.0;
                    }
                }
                let mut m = M(&d.name.name, false);
                crate::visit::Visit::visit_expr(&mut m, e);
                m.1
            };
            if dl != ul || d.array.is_some() || l.grouping > 0 || self.pinned.contains(&d.name.name) || self.macros.contains(&d.name.name)
                || !macro_free(a, self.macros) || !macro_free(b, self.macros) || mentions(b)
                || crate::types::binary_type(op, &t, &self.types.of(b)) != t || !self.sel.take()
            {
                return false;
            }
            let Some(Initializer::Expr(a)) = d.init.take() else { unreachable!() };
            let b = (**b).clone();
            let id = NodeId(self.next_id);
            self.next_id += 1;
            self.built.insert(id, t.clone());
            d.init = Some(Initializer::Expr(Expr {
                grouping: 0,
                source_grouping: 0,
                macro_argument: false,
                span: a.span,
                kind: ExprKind::Binary(op, Box::new(a), Box::new(b)),
                id,
            }));
            true
        }
    }
    fn binary_of(op: AssignOp) -> Option<BinaryOp> {
        Some(match op {
            AssignOp::Add => BinaryOp::Add,
            AssignOp::Sub => BinaryOp::Sub,
            AssignOp::Mul => BinaryOp::Mul,
            AssignOp::Div => BinaryOp::Div,
            AssignOp::Mod => BinaryOp::Mod,
            AssignOp::Shl => BinaryOp::Shl,
            AssignOp::Shr => BinaryOp::Shr,
            AssignOp::And => BinaryOp::BitAnd,
            AssignOp::Xor => BinaryOp::BitXor,
            AssignOp::Or => BinaryOp::BitOr,
            AssignOp::Assign => return None,
        })
    }
    impl VisitMut for V<'_> {
        fn visit_function(&mut self, f: &mut FunctionDefinition) {
            walk_mut::function(self, f);
            self.list(&mut f.body.stmts);
        }
        fn visit_stmt(&mut self, s: &mut Stmt) {
            walk_mut::stmt(self, s);
            match &mut s.kind {
                StmtKind::Block(b) => self.list(&mut b.stmts),
                StmtKind::Conditional(c) => {
                    for br in &mut c.branches {
                        if let BranchBody::Items(xs) = &mut br.body {
                            self.list(xs);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let before = sel.applied;
    let start = shader.id_bound();
    let mut v = V { types: &types, target: &target, macros, pinned, sel, next_id: start, built: Default::default() };
    walk_mut::items(&mut v, &mut shader.items);
    let (n, end) = (v.sel.applied - before, v.next_id);
    for _ in start..end {
        shader.fresh_id();
    }
    n
}

// --- else after a jump ------------------------------------------------------------------

/// The statement always ends in `return`, `break` or `continue` (not
/// `discard`: with demote-to-helper semantics execution may continue).
fn always_jumps(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::Return(_) | StmtKind::Break | StmtKind::Continue => true,
        StmtKind::Block(b) => b.stmts.last().is_some_and(always_jumps),
        StmtKind::If { then, els: Some(e), .. } => always_jumps(then) && always_jumps(e),
        _ => false,
    }
}

/// `if(c)return a;else S` → `if(c)return a;S` when the `then` branch always
/// jumps: `S` then runs exactly when `c` is false, as before. `S` keeps its
/// own scope (a declaration or a block stays a block).
pub fn drop_else(shader: &mut Shader, macros: &HashSet<String>, sel: &mut crate::transform::Sites) -> usize {
    struct V<'a>(&'a HashSet<String>, &'a mut crate::transform::Sites);
    impl V<'_> {
        fn list(&mut self, stmts: &mut Vec<Stmt>) {
            let mut i = 0;
            while i < stmts.len() {
                let StmtKind::If { then, els: Some(_), .. } = &stmts[i].kind else {
                    i += 1;
                    continue;
                };
                let mut refs = crate::transform::stmt_names(&stmts[i]);
                refs.retain(|n| self.0.contains(n));
                if !always_jumps(then) || !refs.is_empty() || !self.1.take() {
                    i += 1;
                    continue;
                }
                let StmtKind::If { els, .. } = &mut stmts[i].kind else { unreachable!() };
                let e = *els.take().unwrap();
                let e = match e.kind {
                    StmtKind::Declaration(_) | StmtKind::Directive(_) | StmtKind::Conditional(_) | StmtKind::Case(_) | StmtKind::Default => {
                        let span = e.span;
                        Stmt { kind: StmtKind::Block(Block { stmts: vec![e], span }), span }
                    }
                    _ => e,
                };
                stmts.insert(i + 1, e);
                i += 1;
            }
        }
    }
    impl VisitMut for V<'_> {
        fn visit_function(&mut self, f: &mut FunctionDefinition) {
            walk_mut::function(self, f);
            self.list(&mut f.body.stmts);
        }
        fn visit_stmt(&mut self, s: &mut Stmt) {
            walk_mut::stmt(self, s);
            match &mut s.kind {
                StmtKind::Block(b) => self.list(&mut b.stmts),
                StmtKind::Conditional(c) => {
                    for br in &mut c.branches {
                        if let BranchBody::Items(xs) = &mut br.body {
                            self.list(xs);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let before = sel.applied;
    let mut v = V(macros, sel);
    walk_mut::items(&mut v, &mut shader.items);
    v.1.applied - before
}

// --- return ternaries ---------------------------------------------------------------

/// Checks and node ids for [`returned`].
struct Ret<'a> {
    types: &'a Types,
    macros: &'a HashSet<String>,
    ret: Ty,
    next_id: std::cell::Cell<u32>,
}

impl Ret<'_> {
    fn value_ok(&self, e: &Expr) -> bool {
        macro_free(e, self.macros) && self.types.of(e) == self.ret
    }
    fn cond_ok(&self, e: &Expr) -> bool {
        macro_free(e, self.macros) && self.types.of(e) == Ty::scalar(Base::Bool)
    }

    /// The value a statement returns on every path, as an expression:
    /// `return e;` → `e`; `if(c) A else B` → `c?A:B`; `if(c) A` (no `else`)
    /// followed by `return next;` → `c?A:next`. `None` if some path does not
    /// end in `return expr` or a type does not match exactly.
    fn returned(&self, s: &Stmt, next: Option<&Expr>) -> Option<Expr> {
        crate::grow(|| match &s.kind {
            StmtKind::Return(Some(e)) if self.value_ok(e) => Some(e.clone()),
            StmtKind::Block(b) if b.stmts.len() == 1 => self.returned(&b.stmts[0], next),
            StmtKind::If { cond, then, els } if self.cond_ok(cond) => {
                let a = self.returned(then, None)?;
                let b = match els {
                    Some(e) => self.returned(e, next)?,
                    None => next?.clone(),
                };
                let id = self.next_id.get();
                self.next_id.set(id + 1);
                Some(Expr {
                    grouping: 0,
                    source_grouping: 0,
                    macro_argument: false,
                    kind: ExprKind::Ternary(Box::new(cond.clone()), Box::new(a), Box::new(b)),
                    span: s.span,
                    id: NodeId(id),
                })
            }
            _ => None,
        })
    }
}

/// Whether an `if` falls through on some path (an `else`-less `if` at the
/// end of its `else` chain), so the rewrite consumed the next `return`.
fn falls_through(s: &Stmt) -> bool {
    match &s.kind {
        StmtKind::If { els: None, .. } => true,
        StmtKind::If { els: Some(e), .. } => falls_through(e),
        StmtKind::Block(b) if b.stmts.len() == 1 => falls_through(&b.stmts[0]),
        _ => false,
    }
}

/// `if(c)return a;return b;` → `return c?a:b;` (also with `else`, `else if`
/// chains and single-statement blocks) in functions returning a scalar,
/// vector or matrix type. Every returned expression must have exactly the
/// function's return type and every condition type `bool`, so no implicit
/// conversion moves from the `return` into the `?:` (whose operands must
/// have the same type). The condition is evaluated first and exactly one
/// branch afterwards, as before.
pub fn return_ternary(shader: &mut Shader, env: &crate::types::TypeEnv, macros: &HashSet<String>, sel: &mut crate::transform::Sites) -> usize {
    let types = crate::types::infer(shader, env);
    struct V<'a> {
        types: &'a Types,
        macros: &'a HashSet<String>,
        sel: &'a mut crate::transform::Sites,
        ret: Option<Ty>,
        next_id: u32,
    }
    impl V<'_> {
        fn list(&mut self, stmts: &mut Vec<Stmt>) {
            let Some(rt) = self.ret.clone() else { return };
            let r = Ret { types: self.types, macros: self.macros, ret: rt, next_id: std::cell::Cell::new(self.next_id) };
            let mut i = 0;
            while i < stmts.len() {
                if !matches!(stmts[i].kind, StmtKind::If { .. }) {
                    i += 1;
                    continue;
                }
                let next = match stmts.get(i + 1).map(|s| &s.kind) {
                    Some(StmtKind::Return(Some(e))) if r.value_ok(e) => Some(e.clone()),
                    _ => None,
                };
                let saved = r.next_id.get();
                match r.returned(&stmts[i], next.as_ref()) {
                    Some(t) if self.sel.take() => {
                        let consumed = falls_through(&stmts[i]);
                        stmts[i].kind = StmtKind::Return(Some(t));
                        if consumed {
                            stmts.remove(i + 1);
                        }
                    }
                    _ => r.next_id.set(saved),
                }
                i += 1;
            }
            self.next_id = r.next_id.get();
        }
    }
    impl VisitMut for V<'_> {
        fn visit_function(&mut self, f: &mut FunctionDefinition) {
            let rt = &f.prototype.return_type.ty;
            self.ret = match &rt.kind {
                TypeKind::Builtin(k) if rt.array.is_none() => match Ty::from_keyword(k) {
                    t @ Ty::Num { .. } => Some(t),
                    _ => None,
                },
                _ => None,
            };
            walk_mut::function(self, f);
            self.list(&mut f.body.stmts);
            self.ret = None;
        }
        fn visit_stmt(&mut self, s: &mut Stmt) {
            walk_mut::stmt(self, s);
            match &mut s.kind {
                StmtKind::Block(b) => self.list(&mut b.stmts),
                StmtKind::Conditional(c) => {
                    for br in &mut c.branches {
                        if let BranchBody::Items(xs) = &mut br.body {
                            self.list(xs);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let before = sel.applied;
    let start = shader.id_bound();
    let mut v = V { types: &types, macros, sel, ret: None, next_id: start };
    walk_mut::items(&mut v, &mut shader.items);
    let (n, end) = (v.sel.applied - before, v.next_id);
    for _ in start..end {
        shader.fresh_id();
    }
    n
}

// --- constant folding --------------------------------------------------------------------

/// Exact decimal expansion of a finite `f32` whose binary exponent is in a
/// range where the expansion fits in 128 bits (`None` otherwise).
pub fn f32_decimal(x: f32) -> Option<Decimal> {
    if !x.is_finite() || x < 0.0 {
        return None;
    }
    if x == 0.0 {
        return Some(Decimal { digits: String::new(), exp: 0 });
    }
    let bits = x.to_bits();
    let exp = ((bits >> 23) & 0xff) as i32;
    let frac = bits & 0x7f_ffff;
    let (mut m, mut e) = if exp == 0 { (frac as u128, -149) } else { ((frac | 0x80_0000) as u128, exp - 150) };
    while m % 2 == 0 && e < 0 {
        m /= 2;
        e += 1;
    }
    let (mut digits, mut dexp): (u128, i64) = if e >= 0 {
        if e > 100 {
            return None;
        }
        (m << e, 0)
    } else {
        // m * 2^e = m * 5^-e * 10^e
        if e < -40 {
            return None;
        }
        let mut v = m;
        for _ in 0..(-e) {
            v = v.checked_mul(5)?;
        }
        (v, e as i64)
    };
    while digits % 10 == 0 {
        digits /= 10;
        dexp += 1;
    }
    Some(Decimal { digits: digits.to_string(), exp: dexp })
}

/// The `f32` a float literal denotes, if its decimal value is *exactly*
/// representable (no rounding at all, so any compiler reads the same value).
pub fn exact_f32(d: &Decimal) -> Option<f32> {
    if d.digits.is_empty() {
        return Some(0.0);
    }
    let v: f64 = format!("{}e{}", d.digits, d.exp).parse().ok()?;
    let f = v as f32;
    (f32_decimal(f).as_ref() == Some(d)).then_some(f)
}

/// Exact value of a constant `float` operand: a literal or a negated literal.
fn float_const(e: &Expr) -> Option<f32> {
    if e.macro_argument || e.grouping > 0 {
        return None;
    }
    match &e.kind {
        ExprKind::Float(f) if !f.double => exact_f32(f.value.as_ref()?),
        ExprKind::Unary(UnaryOp::Minus, x) => match &x.kind {
            ExprKind::Float(f) if !f.double && !x.macro_argument && x.grouping == 0 => {
                let v = exact_f32(f.value.as_ref()?)?;
                (v != 0.0).then_some(-v)
            }
            _ => None,
        },
        _ => None,
    }
}

/// Fold `a op b` for two exactly representable `f32` constants.
///
/// Exactness argument: the result is accepted only if the *exact*
/// mathematical result of the operation is itself an `f32` value that is
/// normal (not zero, not subnormal, not infinite or NaN). IEEE 754 requires
/// `+`, `-` and `*` to round the exact result, and rounding an exactly
/// representable value returns it unchanged, so every conforming
/// implementation (the GPU at runtime, a compiler folding in `f32` or in
/// `f64` and then converting) produces exactly this value, independently of
/// rounding mode, flush-to-zero, and of whether the compiler contracts or
/// reassociates *this* operation. Division is accepted only by a power of
/// two, where `a / 2^k = a * 2^-k` is exact even on hardware that computes
/// `a * rcp(b)` with an approximate reciprocal (the reciprocal of a power of
/// two is exact). The operands are literals whose decimal value is an
/// `f32` exactly, so there is no double rounding of the inputs either.
/// Exactness is checked with error-free transformations in `f64` (two-sum
/// for `+`/`-`, an FMA residual for `*` and `/`); `f64` has more than twice
/// the precision of `f32`, so the `f64` operation itself is exact whenever
/// the residual is zero.
pub fn fold_float(op: BinaryOp, a: f32, b: f32) -> Option<f32> {
    let (x, y) = (a as f64, b as f64);
    let r = match op {
        BinaryOp::Add | BinaryOp::Sub => {
            let y = if op == BinaryOp::Sub { -y } else { y };
            let s = x + y;
            let bb = s - x;
            let err = (x - (s - bb)) + (y - bb);
            if err != 0.0 {
                return None;
            }
            s
        }
        BinaryOp::Mul => {
            let p = x * y;
            if x.mul_add(y, -p) != 0.0 {
                return None;
            }
            p
        }
        BinaryOp::Div => {
            // b must be ± a power of two.
            let m = b.abs().to_bits() & 0x7f_ffff;
            if b == 0.0 || !b.is_normal() || m != 0 {
                return None;
            }
            let q = x / y;
            if q.mul_add(y, -x) != 0.0 {
                return None;
            }
            q
        }
        _ => return None,
    };
    let f = r as f32;
    (f as f64 == r && f.is_normal()).then_some(f)
}

fn int_const(e: &Expr) -> Option<i64> {
    if e.macro_argument || e.grouping > 0 {
        return None;
    }
    match &e.kind {
        ExprKind::Int(i) if !i.unsigned => i.value.filter(|&v| v <= i32::MAX as u32).map(|v| v as i64),
        _ => None,
    }
}

/// Fold `a op b` for non-negative `int` literals: the result must be a
/// non-negative `i32` (no overflow, so no wrap-around); division only when
/// exact (`a % b == 0`), where truncation is irrelevant.
pub fn fold_int(op: BinaryOp, a: i64, b: i64) -> Option<i64> {
    let r = match op {
        BinaryOp::Add => a + b,
        BinaryOp::Sub => a - b,
        BinaryOp::Mul => a.checked_mul(b)?,
        BinaryOp::Div if b > 0 && a % b == 0 => a / b,
        _ => return None,
    };
    (0..=i32::MAX as i64).contains(&r).then_some(r)
}

fn float_expr(v: f32, like: &Expr) -> Option<Expr> {
    let d = f32_decimal(v.abs())?;
    let lit = Expr {
        grouping: 0,
        source_grouping: 0,
        macro_argument: false,
        kind: ExprKind::Float(FloatLit { text: crate::literal::shortest_decimal(&d), value: Some(d), double: false }),
        span: like.span,
        id: like.id,
    };
    Some(if v < 0.0 {
        Expr { kind: ExprKind::Unary(UnaryOp::Minus, Box::new(lit.clone())), ..lit }
    } else {
        lit
    })
}

/// Fold exact constant subexpressions (see [`fold_float`], [`fold_int`]).
/// An `int` literal operand of a `float` literal is folded as its exact
/// `float` conversion (at most 2^24).
pub fn fold_constants(shader: &mut Shader, sel: &mut crate::transform::Sites) -> usize {
    struct V<'a> {
        sel: &'a mut crate::transform::Sites,
        /// Next fresh node id (for the operand of an introduced negation).
        next: u32,
    }
    impl VisitMut for V<'_> {
        fn visit_expr(&mut self, e: &mut Expr) {
            walk_mut::expr(self, e);
            if e.macro_argument || e.grouping > 0 {
                return;
            }
            let ExprKind::Binary(op, a, b) = &e.kind else { return };
            // An `int` operand of a `float` operation is converted first
            // (GLSL implicit conversion); integers up to 2^24 convert exactly.
            let as_float = |x: &Expr| float_const(x).or_else(|| int_const(x).filter(|&v| v <= 1 << 24).map(|v| v as f32));
            let any_float = float_const(a).is_some() || float_const(b).is_some();
            let new = if let (Some(x), Some(y), true) = (as_float(a), as_float(b), any_float) {
                fold_float(*op, x, y).and_then(|r| float_expr(r, e))
            } else if let (Some(x), Some(y)) = (int_const(a), int_const(b)) {
                fold_int(*op, x, y).map(|r| int_expr(r as u32, e))
            } else {
                None
            };
            if let Some(mut new) = new {
                if self.sel.take() {
                    if let ExprKind::Unary(_, x) = &mut new.kind {
                        x.id = NodeId(self.next);
                        self.next += 1;
                    }
                    *e = new;
                }
            }
        }
    }
    let start = shader.id_bound();
    let mut v = V { sel, next: start };
    walk_mut::items(&mut v, &mut shader.items);
    let (n, next) = (v.sel.applied, v.next);
    for _ in start..next {
        shader.fresh_id();
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform::Sites;
    use crate::{parse, print, ParseOptions, PrintStyle};

    fn run(src: &str, f: impl Fn(&mut Shader) -> usize) -> String {
        let mut s = parse(src, &ParseOptions::default()).unwrap();
        f(&mut s);
        let out = print(&s, PrintStyle::Minified);
        // Output re-parses.
        parse(&out, &ParseOptions::default()).unwrap();
        out
    }
    fn ints(src: &str) -> String {
        run(src, |s| constructor_int_literals(s, &crate::transform::macro_names(s), &mut Sites::all()))
    }
    fn swz(src: &str) -> String {
        run(src, |s| {
            let t = crate::types::infer_standalone(s);
            constructor_swizzles(s, &t, &crate::transform::macro_names(s), &mut Sites::all())
        })
    }
    fn fold(src: &str) -> String {
        run(src, |s| fold_constants(s, &mut Sites::all()))
    }

    #[test]
    fn int_literals_in_float_constructors() {
        assert_eq!(ints("void f(){vec4 a=vec4(1.,0.,-2.,.5);mat2 m=mat2(1.);float x=float(3.);}"),
                   "void f(){vec4 a=vec4(1,0,-2,.5);mat2 m=mat2(1);float x=float(3);}");
        // Negative zero, huge or double values, int and double constructors,
        // nested operands, macro arguments are kept.
        assert_eq!(ints("void f(){vec2 a=vec2(-0.,16777217.);dvec2 d=dvec2(1.);ivec2 i=ivec2(1.);vec2 b=vec2(1.+x);vec2 c=vec2(1e30);}"),
                   "void f(){vec2 a=vec2(-0.,16777217.);dvec2 d=dvec2(1.);ivec2 i=ivec2(1.);vec2 b=vec2(1.+x);vec2 c=vec2(1e30);}");
        assert_eq!(ints("void f(){vec2 a=vec2(16777216.,1e3);}"), "void f(){vec2 a=vec2(16777216,1000);}");
        assert_eq!(ints("#define M(x) x\nvoid f(){vec2 a=M(vec2(1.));vec2 b=vec2(M(1.));}"),
                   "#define M(x) x\nvoid f(){vec2 a=M(vec2(1.));vec2 b=vec2(M(1.));}");
    }

    #[test]
    fn repeated_literal_vector_lanes() {
        let splat = |src: &str| {
            run(src, |s| constructor_splats(s, &crate::transform::macro_names(s), &mut Sites::all()))
        };
        assert_eq!(
            splat("vec4 a=vec4(1,1,1,1);vec2 b=vec2(-0.,-0.0);uvec2 c=uvec2(3u,3u);bvec2 d=bvec2(true,true);"),
            "vec4 a=vec4(1);vec2 b=vec2(-0.);uvec2 c=uvec2(3u);bvec2 d=bvec2(true);"
        );
        let unchanged = [
            "vec2 a=vec2(-0.,0.);",
            "mat2 a=mat2(1.,1.,1.,1.);",
            "float a[2]=float[](1.,1.);",
            "vec2 a[2]=vec2[](vec2(1.),vec2(1.));",
            "vec2 a=vec2(f(),f());",
            "vec2 a=vec2(1.,1);",
            "#define vec2(a,b) vec2(a+b,0.)\nvec2 a=vec2(1.,1.);",
            "#define M(x) x\nvec2 a=M(vec2(1.,1.));",
        ];
        for source in unchanged {
            assert_eq!(splat(source), print(&parse(source, &ParseOptions::default()).unwrap(), PrintStyle::Minified));
        }
    }

    fn ret(src: &str) -> String {
        run(src, |s| {
            let env = crate::types::TypeEnv::for_shader(s);
            return_ternary(s, &env, &crate::transform::macro_names(s), &mut Sites::all())
        })
    }

    #[test]
    fn return_ternaries() {
        assert_eq!(ret("vec4 f(vec4 a,float b,float c){if(b<=c)return a;return a*2.;}"), "vec4 f(vec4 a,float b,float c){return b<=c?a:a*2.;}");
        assert_eq!(ret("float f(float a,float b,float c){if(a<=b)return 1.;else if(a>=c)return 0.;return smoothstep(c,b,a);}"),
                   "float f(float a,float b,float c){return a<=b?1.:a>=c?0.:smoothstep(c,b,a);}");
        assert_eq!(ret("float f(vec3 a,int b){if(b==0)return length(a);else{return max(length(a.xz),abs(a.y));}}"),
                   "float f(vec3 a,int b){return b==0?length(a):max(length(a.xz),abs(a.y));}");
        // Implicit conversions in a return (int literal in a float function),
        // void functions, side statements, macros: kept.
        let keep = |src: &str| assert_eq!(ret(src), print(&parse(src, &ParseOptions::default()).unwrap(), PrintStyle::Minified), "{src}");
        keep("float f(bool c){if(c)return 1;return 2.;}");
        keep("void f(bool c){if(c)return;gl_FragDepth=1.;}");
        keep("float f(bool c){if(c){gl_FragDepth=0.;return 1.;}return 2.;}");
        keep("#define C true\nfloat f(){if(C)return 1.;return 2.;}");
        keep("float f(int c){if(c)return 1.;return 2.;}"); // non-bool condition (invalid input)
        keep("float f(bool c){if(c)return 1.;}");
    }

    #[test]
    fn else_after_jump() {
        let run_e = |src: &str| run(src, |s| drop_else(s, &crate::transform::macro_names(s), &mut Sites::all()));
        assert_eq!(run_e("float f(float a,float b,float c){if(a<=b)return 1.;else if(a>=c)return 0.;return 2.;}"),
                   "float f(float a,float b,float c){if(a<=b)return 1.;if(a>=c)return 0.;return 2.;}");
        assert_eq!(run_e("void f(){for(;;){if(x)break;else{y();z();}}}"), "void f(){for(;;){if(x)break;{y();z();}}}");
        assert_eq!(run_e("void f(){if(x){y();return;}else float q=1.;}"), "void f(){if(x){y();return;}{float q=1.;}}");
        // `discard`, a non-jumping branch, a macro: kept.
        let keep = |src: &str| assert_eq!(run_e(src), print(&parse(src, &ParseOptions::default()).unwrap(), PrintStyle::Minified), "{src}");
        keep("void f(){if(x)discard;else y();}");
        keep("void f(){if(x)y();else z();}");
        keep("void f(){if(x){return;y();}else z();}".replace("{return;y();}", "{y();}").as_str());
        keep("#define R return\nvoid f(){if(x)R;else z();}");
    }

    #[test]
    fn swizzle_set_canonicalization() {
        let run_s = |src: &str| run(src, |s| {
            let t = crate::types::infer_standalone(s);
            swizzle_sets(s, &t, &crate::transform::macro_names(s), "x", &mut Sites::all())
        });
        assert_eq!(run_s("void f(){vec4 c;vec3 r=c.rgb*c.a;vec2 t=c.st;}"), "void f(){vec4 c;vec3 r=c.xyz*c.w;vec2 t=c.xy;}");
        // A struct member spelled like a swizzle, unknown bases, macros.
        assert_eq!(run_s("struct S{float rgb;};void f(){S s;float r=s.rgb;vec4 q=u.rgba;}"), "struct S{float rgb;};void f(){S s;float r=s.rgb;vec4 q=u.rgba;}");
        assert_eq!(run_s("#define C c\nvoid f(){vec4 c;float r=C.a;}"), "#define C c\nvoid f(){vec4 c;float r=C.a;}");
        // The target spelling is a macro (corpus regression: `#define g (0.6)`).
        assert_eq!(run_s("#define w (0.6)\nvoid f(){vec4 c;float r=c.a+c.r;}"), "#define w (0.6)\nvoid f(){vec4 c;float r=c.a+c.x;}");
    }

    #[test]
    fn compound_assignment_into_declaration() {
        let run_d = |src: &str| run(src, |s| {
            let env = crate::types::TypeEnv::for_shader(s);
            let pinned: HashSet<String> = crate::symbols::analyze(s).pinned.into_iter().collect();
            declaration_compound(s, &env, &crate::transform::macro_names(s), &pinned, &mut Sites::all())
        });
        assert_eq!(run_d("uniform sampler2D t;uniform vec4 m,k;void f(){vec4 a=texture(t,vec2(0));a*=m*k;a+=m;gl_FragColor=a;}"),
                   "uniform sampler2D t;uniform vec4 m,k;void f(){vec4 a=texture(t,vec2(0))*(m*k)+m;gl_FragColor=a;}");
        assert_eq!(run_d("uniform mat4 M;void f(vec4 p){vec4 a=p;a*=M;gl_Position=a;}"), "uniform mat4 M;void f(vec4 p){vec4 a=p*M;gl_Position=a;}");
        // Type change (vec4 * mat3 is invalid; float *= vec2 changes type),
        // self reference, qualifiers, other destinations, macros: kept.
        let keep = |src: &str| assert_eq!(run_d(src), print(&parse(src, &ParseOptions::default()).unwrap(), PrintStyle::Minified), "{src}");
        keep("void f(vec2 v){float a=1.;a*=v;}");
        keep("void f(float v){float a=v;a*=a;gl_FragDepth=a;}");
        keep("void f(float v){highp float a=v;a*=2.;gl_FragDepth=a;}");
        keep("void f(float v){float a=v,b=v;a*=2.;gl_FragDepth=a+b;}");
        keep("#define M 2.\nvoid f(float v){float a=v;a*=M;gl_FragDepth=a;}");
        keep("#define INC a++\nvoid f(float v){float a=v;a*=2.;INC;gl_FragDepth=a;}");
        keep("void f(int v){int a=v;a/=2.;}");
        // Review: the initializer must already have the declared type. With
        // `int` operands `float a=i;a+=j;` adds in `float`; `i+j` would add
        // (and wrap) in `int`, `7/2` would divide in `int`.
        keep("void f(int i,int j){float a=i;a+=j;gl_FragDepth=a;}");
        keep("void f(){float a=7;a/=2;gl_FragDepth=a;}");
        keep("void f(uint i){float a=i;a*=3u;gl_FragDepth=a;}");
        // Precision: `a` (default highp) rounds `x*y`; `x*y*z` would be mediump.
        keep("void f(mediump float x,mediump float y,mediump float z){float a=x*y;a*=z;gl_FragDepth=a;}");
    }

    /// The int literal denotes the same `float` once converted: for every
    /// accepted literal, `v as f32` equals the exact `f32` of the decimal.
    #[test]
    fn int_literal_conversion_is_exact() {
        for v in (0..=4096u32).chain([65535, 1 << 20, (1 << 24) - 1, 1 << 24]) {
            let d = f32_decimal(v as f32).unwrap();
            assert_eq!(small_integer(&d), Some(v));
            assert_eq!(exact_f32(&d).unwrap().to_bits(), (v as f32).to_bits());
        }
        // 2^24 + 1 is not an f32; 2^24 + 2 is, but int→float of larger
        // values is not guaranteed exact for every literal: rejected.
        assert_eq!(small_integer(&Decimal { digits: "16777218".into(), exp: 0 }), None);
        assert_eq!(small_integer(&Decimal { digits: "5".into(), exp: -1 }), None);
    }

    #[test]
    fn adversarial_constructors() {
        // Precision qualifiers do not block or change anything.
        assert_eq!(swz("void f(){highp vec2 a;mediump vec4 r=vec4(a.x,a.y,1.,1.);}"), "void f(){highp vec2 a;mediump vec4 r=vec4(a,1.,1.);}");
        // A user function `g` returning different types per overload: unknown.
        assert_eq!(swz("float g(float x){return x;}vec2 g(vec2 x){return x;}void f(){vec2 r=vec2(g(1.));}"),
                   "float g(float x){return x;}vec2 g(vec2 x){return x;}void f(){vec2 r=vec2(g(1.));}");
        // Side effects in the base: an assignment or a call keeps both reads.
        assert_eq!(swz("void f(){vec2 a;vec2 r=vec2((a=a*2.).x,(a=a*2.).y);}"), "void f(){vec2 a;vec2 r=vec2((a=a*2.).x,(a=a*2.).y);}");
        // A swizzle of a vector whose type differs per branch.
        assert_eq!(swz("#ifdef A\nvec3 g;\n#else\nvec2 g;\n#endif\nvoid f(){vec2 r=vec2(g.xy);}"), "#ifdef A\nvec3 g;\n#else\nvec2 g;\n#endif\nvoid f(){vec2 r=vec2(g.xy);}");
        // Macro argument and macro-supplied base.
        assert_eq!(swz("#define ID(x) x\nvoid f(){vec2 a;vec2 r=ID(vec2(a.x,a.y));}"), "#define ID(x) x\nvoid f(){vec2 a;vec2 r=ID(vec2(a.x,a.y));}");
        assert_eq!(ints("#define vec2 vec3\nvoid f(){vec2 a=vec2(1.);}"), "#define vec2 vec3\nvoid f(){vec2 a=vec2(1.);}");
    }

    #[test]
    fn swizzles_and_constructors() {
        assert_eq!(swz("void f(){vec2 a;vec4 r=vec4(a.x,a.y,1.,1.);}"), "void f(){vec2 a;vec4 r=vec4(a,1.,1.);}");
        assert_eq!(swz("void f(){vec3 v;vec3 r=vec3(v.x,v.y,v.z);vec4 q;vec3 s=vec3(q.x,q.y,q.z);vec3 t=vec3(q.xyz);}"),
                   "void f(){vec3 v;vec3 r=v;vec4 q;vec3 s=q.xyz;vec3 t=q.xyz;}");
        assert_eq!(swz("void f(){vec4 q;vec4 r=vec4(q.r,q.g,0.,1.);vec2 s=vec2(q.xy);vec4 t=vec4(1.,q.xyz);}"),
                   "void f(){vec4 q;vec4 r=vec4(q.rg,0.,1.);vec2 s=q.xy;vec4 t=vec4(1.,q);}");
        // Impure bases are evaluated once per component: kept.
        assert_eq!(swz("void f(){vec4 r=vec4(g().x,g().y,0.,1.);vec2 a[2];int i;vec2 s=vec2(a[i++].x,a[i++].y);}"),
                   "void f(){vec4 r=vec4(g().x,g().y,0.,1.);vec2 a[2];int i;vec2 s=vec2(a[i++].x,a[i++].y);}");
        // Different bases, non-prefix last argument, unknown types, conversions.
        assert_eq!(swz("void f(){vec2 a,b;vec4 q;vec3 r=vec3(a.x,b.y,1.);vec2 s=vec2(q.yz);vec2 t=vec2(u.x,u.y);ivec2 i;vec2 c=vec2(i.x,i.y);}"),
                   "void f(){vec2 a,b;vec4 q;vec3 r=vec3(a.x,b.y,1.);vec2 s=q.yz;vec2 t=vec2(u.x,u.y);ivec2 i;vec2 c=vec2(i);}");
        // Matrix last argument and multiple-argument truncation.
        assert_eq!(swz("void f(){vec2 a;vec4 q;vec4 r=vec4(a,q.xy);vec3 s=vec3(q.xyz);}"), "void f(){vec2 a;vec4 q;vec4 r=vec4(a,q);vec3 s=q.xyz;}");
        // No truncation through a conversion (it would convert unused components).
        assert_eq!(swz("void f(){vec4 q;ivec2 r=ivec2(q.xy);ivec3 s=ivec3(1,q.xy);}"), "void f(){vec4 q;ivec2 r=ivec2(q.xy);ivec3 s=ivec3(1,q.xy);}");
        // Branch-dependent types and macros.
        assert_eq!(swz("void f(){\n#ifdef A\nvec2 a;\n#else\nvec3 a;\n#endif\nvec2 r=vec2(a.x,a.y);}"),
                   "void f(){\n#ifdef A\nvec2 a;\n#else\nvec3 a;\n#endif\nvec2 r=vec2(a.x,a.y);}");
        assert_eq!(swz("#define xy 1\nvoid f(){vec3 a;vec3 r=vec3(a.x,a.y,0);}"), "#define xy 1\nvoid f(){vec3 a;vec3 r=vec3(a.x,a.y,0);}");
        assert_eq!(swz("#define A a\nvoid f(){vec2 a;vec2 r=vec2(A.x,A.y);vec2 s=vec2(a.xy);}"),
                   "#define A a\nvoid f(){vec2 a;vec2 r=vec2(A.x,A.y);vec2 s=a;}");
    }

    #[test]
    fn constant_folding() {
        assert_eq!(fold("void f(){float a=15.5/16.;float b=1.-1./256.;float c=.5/16.;int d=2*3+4;float e=-1.5*2.;}"),
                   "void f(){float a=.96875;float b=.99609375;float c=.03125;int d=10;float e=-3.;}");
        // Inexact, non-power-of-two divisors, zero results, inexact literals,
        // signed values, overflow, macros: kept.
        assert_eq!(fold("void f(){float a=1./3.;float b=1./10.;float c=1.-1.;float d=.1*2.;int g=7/2;int h=2147483647+1;float i=16777216.+1.;}"),
                   "void f(){float a=1./3.;float b=1./10.;float c=1.-1.;float d=.1*2.;int g=7/2;int h=2147483647+1;float i=16777216.+1.;}");
        // Mixed types: the `int` converts exactly up to 2^24, as the compiler converts it.
        assert_eq!(fold("void f(){float e=1.*2;float j=3/2.;float k=16777217*1.;float l=1./3;}"),
                   "void f(){float e=2.;float j=1.5;float k=16777217*1.;float l=1./3;}");
        assert_eq!(fold("#define M(x) x\nvoid f(){float a=M(1./2.);float b=x*2.*4.;}"), "#define M(x) x\nvoid f(){float a=M(1./2.);float b=x*2.*4.;}");
    }

    /// Numerical equivalence: every fold equals the IEEE `f32` operation
    /// (Rust `f32` arithmetic, round-to-nearest-even) bit for bit, and the
    /// emitted decimal reads back as exactly that `f32`.
    #[test]
    fn folding_matches_f32_arithmetic() {
        let mut vals: Vec<f32> = vec![];
        for m in [1u32, 3, 5, 7, 15, 31, 255, 257, 1023, 4095, 65535, 16777215] {
            for e in -30..=30 {
                vals.push(m as f32 * (2f32).powi(e));
            }
        }
        vals.extend([0.1f32, 0.3, 1.0 / 3.0, 1e-30, 3.4e38, f32::MIN_POSITIVE]);
        let mut checked = 0;
        for &a in &vals {
            for &b in vals.iter().step_by(7) {
                for (op, want) in [(BinaryOp::Add, a + b), (BinaryOp::Sub, a - b), (BinaryOp::Mul, a * b), (BinaryOp::Div, a / b)] {
                    if let Some(r) = fold_float(op, a, b) {
                        assert_eq!(r.to_bits(), want.to_bits(), "{a} {op:?} {b}");
                        // Out-of-range exponents have no decimal here; the
                        // pass then keeps the expression.
                        let Some(d) = f32_decimal(r.abs()) else { continue };
                        assert_eq!(exact_f32(&d).map(f32::to_bits), Some(r.abs().to_bits()));
                        checked += 1;
                    }
                }
            }
        }
        assert!(checked > 1000, "{checked}");
        // The literal-reading side: inexact decimals are rejected.
        assert_eq!(exact_f32(&Decimal { digits: "1".into(), exp: -1 }), None);
        assert_eq!(exact_f32(&Decimal { digits: "96875".into(), exp: -5 }), Some(0.96875));
    }
}
