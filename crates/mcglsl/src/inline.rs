//! `inline_locals`: replace a local variable that is used exactly once by
//! its initializer (`float e=max(a,b);return e*2.;` → `return max(a,b)*2.;`).
//!
//! A site is rewritten only when every condition below holds; otherwise it
//! is left alone. Together they guarantee that the initializer is evaluated
//! exactly once, in the same control flow, reading the same values, with the
//! same type, and that every name it uses still binds to the same symbol:
//!
//! * The declaration is `T x = init;` (one of possibly several
//!   declarators) in a statement list, with no qualifier other than
//!   `const`, a built-in non-array type, and [`crate::types`] proves that
//!   `init` has exactly type `T` (so no implicit conversion is lost:
//!   `float x = i; x/2.` with an `int` `i` is not touched).
//! * `x` has exactly one other occurrence in the file, in every
//!   preprocessing variant (not in a directive, not unified with another
//!   symbol), and it is in the same statement list, in a later declarator of
//!   the same declaration or a later statement.
//! * The use is evaluated exactly once whenever that statement runs: it is
//!   in an expression statement, a declarator initializer, a `return`
//!   value, an `if` condition or a `switch` selector, and not under the
//!   right operand of `&&`/`||`, a `?:` branch, a loop or an `if` branch.
//!   It is not written (assignment destination, `++`/`--`, argument of a
//!   user function or of a built-in with an output parameter).
//! * `init` has no side effects and calls no user function (it may call
//!   built-in functions without output parameters and constructors), and
//!   contains no macro name.
//! * Nothing evaluated between the declaration and the use (later
//!   declarators, intermediate statements, the part of the using statement
//!   that precedes it) can change a variable `init` reads: no assignment or
//!   `++`/`--` of such a name, no built-in writing one of them, no user
//!   function call at all if `init` reads a global (a callee may write it),
//!   or one receiving such a name otherwise. There is no jump (`return`,
//!   `discard`, `break`, `continue`), directive, conditional group or macro
//!   name in between, and no declaration of a name `init` uses (which would
//!   shadow it at the use).
//!
//! Runtime cost: the same operations run once in the same basic block, only
//! later; every compiler converts locals to SSA values, so this is the same
//! program (checked with optimized SPIR-V on the corpus).

use std::collections::HashSet;

use crate::ast::*;
use crate::symbols::{analyze, Target};
use crate::transform::Sites;
use crate::types::{Ty, TypeEnv};
use crate::visit::{walk, IdentRole, Visit, VisitMut};
use crate::Shader;

fn writes_argument(name: &str) -> bool {
    matches!(name, "modf" | "frexp" | "uaddCarry" | "usubBorrow" | "umulExtended" | "imulExtended")
        || name.starts_with("atomic")
        || name.starts_with("imageAtomic")
}

fn user_call(n: &Ident) -> bool {
    !crate::builtins::is_builtin_function(&n.name)
}

/// Built-ins that synchronize with or write memory other invocations (or
/// other names) can observe: a read of shared memory, a buffer or an image
/// must not move across them.
fn memory_effect(name: &str) -> bool {
    matches!(name, "barrier" | "memoryBarrier" | "memoryBarrierAtomicCounter" | "memoryBarrierBuffer" | "memoryBarrierShared"
        | "memoryBarrierImage" | "groupMemoryBarrier" | "imageStore" | "EmitVertex" | "EndPrimitive" | "EmitStreamVertex"
        | "EndStreamPrimitive" | "beginInvocationInterlockARB" | "endInvocationInterlockARB" | "beginInvocationInterlockNV"
        | "endInvocationInterlockNV" | "subpassLoad")
        || name.starts_with("atomic")
        || name.starts_with("imageAtomic")
}

/// Built-ins whose result depends on the control flow of neighbouring
/// invocations (derivatives, implicit-LOD sampling): they must not move
/// across a call that may `discard`, after which derivatives are undefined
/// when the exit is non-uniform (GLSL 4.60 §6.4).
fn control_flow_sensitive(name: &str) -> bool {
    name.starts_with("dFd") || name.starts_with("fwidth") || name.starts_with("texture") || name.starts_with("shadow")
        || name.starts_with("interpolateAt")
}

/// Names read by an expression, whether any of them may be a global, and
/// whether it can be moved (no side effects, no user calls, no macros).
struct Reads<'a> {
    /// Variables read.
    names: HashSet<String>,
    /// Every name the initializer binds (variables, called functions,
    /// types): a declaration of one of them in between would rebind it.
    bound: HashSet<String>,
    global: bool,
    /// Reads writable shared memory (a `buffer`/`shared` global, an image).
    memory: bool,
    movable: bool,
    /// Calls a user function (allowed only at an adjacent use, see
    /// [`Ctx::effectful_use_ok`]).
    calls: bool,
    locals: &'a HashSet<NodeId>,
    macros: &'a HashSet<String>,
    memory_names: &'a HashSet<String>,
}

impl Visit for Reads<'_> {
    fn visit_ident(&mut self, i: &Ident, role: IdentRole) {
        if self.macros.contains(&i.name) {
            self.movable = false;
        }
        if role == IdentRole::VarRef {
            self.names.insert(i.name.clone());
            let global = !self.locals.contains(&i.id);
            self.global |= global;
            self.memory |= global && self.memory_names.contains(&i.name);
        }
        if matches!(role, IdentRole::VarRef | IdentRole::CallRef | IdentRole::TypeRef) {
            self.bound.insert(i.name.clone());
        }
    }
    fn visit_expr(&mut self, e: &Expr) {
        if e.macro_argument || e.grouping > 0 {
            self.movable = false;
        }
        match &e.kind {
            ExprKind::Assign(..) | ExprKind::Postfix(..) | ExprKind::Unary(UnaryOp::PreInc | UnaryOp::PreDec, _) => self.movable = false,
            ExprKind::Call { callee: Callee::Name(n), .. } if writes_argument(&n.name) => self.movable = false,
            ExprKind::Call { callee: Callee::Name(n), .. } if user_call(n) => self.calls = true,
            ExprKind::Call { callee: Callee::Name(n), .. } if memory_effect(&n.name) => self.movable = false,
            ExprKind::Call { callee: Callee::Name(n), .. } => {
                // An image read sees other invocations' and other names'
                // writes; a derivative must not cross a possible `discard`
                // (any user call), as a global read must not cross a call.
                self.memory |= n.name.starts_with("image");
                self.global |= control_flow_sensitive(&n.name) || n.name.starts_with("image");
            }
            ExprKind::Call { callee: Callee::Method(_, m), .. } if m.name != "length" => self.movable = false,
            _ => {}
        }
        walk::expr(self, e)
    }
}

fn lvalue_root(e: &Expr) -> Option<&str> {
    lvalue_root_ident(e).map(|i| i.name.as_str())
}

fn lvalue_root_ident(e: &Expr) -> Option<&Ident> {
    match &e.kind {
        ExprKind::Ident(i) => Some(i),
        ExprKind::Field(x, _) | ExprKind::Index(x, _) => lvalue_root_ident(x),
        _ => None,
    }
}

fn mentions(e: &Expr, names: &HashSet<String>) -> bool {
    struct M<'a>(&'a HashSet<String>, bool);
    impl Visit for M<'_> {
        fn visit_ident(&mut self, i: &Ident, _: IdentRole) {
            self.1 |= self.0.contains(&i.name);
        }
    }
    let mut m = M(names, false);
    m.visit_expr(e);
    m.1
}

/// Detects anything that may change what `init` evaluates to if it ran
/// later (see module docs).
struct Hazard<'a> {
    reads: &'a HashSet<String>,
    bound: &'a HashSet<String>,
    global: bool,
    /// The initializer reads writable shared memory: no memory effect and
    /// no write to any shared-memory name (aliasing) may come between.
    memory: bool,
    memory_names: &'a HashSet<String>,
    locals: &'a HashSet<NodeId>,
    macros: &'a HashSet<String>,
    /// Allow the store of a top-level assignment (it happens after its
    /// right operand, which contains the use, is evaluated).
    allow_top_store: Option<NodeId>,
    found: bool,
}

impl Visit for Hazard<'_> {
    fn visit_ident(&mut self, i: &Ident, role: IdentRole) {
        self.found |= self.macros.contains(&i.name);
        if matches!(role, IdentRole::VarDecl | IdentRole::ParamDecl | IdentRole::StructDecl) {
            self.found |= self.bound.contains(&i.name);
        }
    }
    fn visit_pp_token(&mut self, _: &PpToken) {
        self.found = true;
    }
    fn visit_raw_tokens(&mut self, _: &Vec<crate::lexer::Token>) {
        self.found = true;
    }
    fn visit_stmt(&mut self, s: &Stmt) {
        // A `case`/`default` label is a jump target: control can enter
        // between the declaration and the use.
        if matches!(s.kind, StmtKind::Return(_) | StmtKind::Discard | StmtKind::Break | StmtKind::Continue
            | StmtKind::Directive(_) | StmtKind::Conditional(_) | StmtKind::Case(_) | StmtKind::Default) {
            self.found = true;
        }
        if !self.found {
            walk::stmt(self, s)
        }
    }
    fn visit_expr(&mut self, e: &Expr) {
        let writes = |x: &Expr| {
            lvalue_root_ident(x).is_none_or(|r| {
                self.reads.contains(&r.name)
                    || (self.memory && self.global && !self.locals.contains(&r.id) && self.memory_names.contains(&r.name))
            })
        };
        match &e.kind {
            ExprKind::Assign(_, l, _) if Some(e.id) != self.allow_top_store => self.found |= writes(l),
            ExprKind::Postfix(_, x) | ExprKind::Unary(UnaryOp::PreInc | UnaryOp::PreDec, x) => self.found |= writes(x),
            ExprKind::Call { callee: Callee::Name(n), args } => {
                if writes_argument(&n.name) || user_call(n) {
                    self.found |= (user_call(n) && self.global) || args.iter().any(|a| mentions(a, self.reads));
                }
                // Atomics write their first argument through any alias.
                self.found |= self.global && self.memory && memory_effect(&n.name);
                self.found |= self.global && matches!(n.name.as_str(), "barrier" | "memoryBarrier" | "memoryBarrierShared"
                    | "memoryBarrierBuffer" | "memoryBarrierImage" | "groupMemoryBarrier");
            }
            _ => {}
        }
        if !self.found {
            walk::expr(self, e)
        }
    }
}

/// Where the use occurs in its statement.
#[derive(PartialEq, Eq, Debug)]
enum Found {
    No,
    /// Evaluated exactly once, as an rvalue.
    Ok,
    Bad,
}

fn join(a: Found, b: Found) -> Found {
    match (a, b) {
        (Found::No, x) | (x, Found::No) => x,
        _ => Found::Bad,
    }
}

/// Search the identifier occurrence `target` in `e`. `cond`: conditionally
/// evaluated; `write`: an lvalue position.
fn search(e: &Expr, target: NodeId, cond: bool, write: bool) -> Found {
    crate::grow(|| {
        use ExprKind::*;
        match &e.kind {
            Ident(i) if i.id == target => {
                if cond || write { Found::Bad } else { Found::Ok }
            }
            Ident(_) | Int(_) | Float(_) | Bool(_) => Found::No,
            Unary(UnaryOp::PreInc | UnaryOp::PreDec, x) | Postfix(_, x) => search(x, target, cond, true),
            Unary(_, x) => search(x, target, cond, false),
            Binary(BinaryOp::And | BinaryOp::Or, a, b) => join(search(a, target, cond, false), search(b, target, true, false)),
            Binary(_, a, b) | Comma(a, b) => join(search(a, target, cond, false), search(b, target, cond, false)),
            Assign(_, l, r) => join(search(l, target, cond, true), search(r, target, cond, false)),
            Ternary(c, a, b) => join(search(c, target, cond, false), join(search(a, target, true, false), search(b, target, true, false))),
            Index(a, i) => join(search(a, target, cond, write), search(i, target, cond, false)),
            Field(b, _) => search(b, target, cond, write),
            Call { callee, args } => {
                let out = match callee {
                    Callee::Name(n) => user_call(n) || writes_argument(&n.name),
                    _ => false,
                };
                let mut r = match callee {
                    Callee::Method(b, _) => search(b, target, cond, false),
                    _ => Found::No,
                };
                for a in args {
                    r = join(r, search(a, target, cond, out));
                }
                r
            }
        }
    })
}

/// Checks for [`Ctx::effectful_use_ok`].
struct Quiet<'a> {
    locals: &'a HashSet<NodeId>,
    avoid: &'a HashSet<String>,
    macros: &'a HashSet<String>,
}

impl Quiet<'_> {
    /// A declared name that does not rebind anything the initializer uses.
    fn ident_ok(&self, i: &Ident) -> bool {
        !self.avoid.contains(&i.name) && !self.macros.contains(&i.name)
    }

    /// Nothing observable by (or observing) a call evaluated before or after it.
    fn quiet(&self, e: &Expr) -> bool {
        struct Q<'a, 'b>(&'a Quiet<'b>, bool);
        impl Visit for Q<'_, '_> {
            fn visit_ident(&mut self, i: &Ident, role: IdentRole) {
                if self.0.macros.contains(&i.name) {
                    self.1 = false;
                }
                if role == IdentRole::VarRef && (!self.0.locals.contains(&i.id) || self.0.avoid.contains(&i.name)) {
                    self.1 = false;
                }
            }
            fn visit_expr(&mut self, e: &Expr) {
                match &e.kind {
                    ExprKind::Assign(..) | ExprKind::Postfix(..) | ExprKind::Unary(UnaryOp::PreInc | UnaryOp::PreDec, _) => self.1 = false,
                    ExprKind::Call { callee: Callee::Name(n), .. }
                        if user_call(n) || writes_argument(&n.name) || memory_effect(&n.name) || n.name.starts_with("image") =>
                    {
                        self.1 = false
                    }
                    ExprKind::Call { callee: Callee::Method(_, m), .. } if m.name != "length" => self.1 = false,
                    _ => {}
                }
                if e.macro_argument || e.grouping > 0 {
                    self.1 = false;
                }
                if self.1 {
                    walk::expr(self, e)
                }
            }
        }
        let mut q = Q(self, true);
        q.visit_expr(e);
        q.1
    }

    /// Store destination: its root is written after the right operand, so
    /// only its index expressions are evaluated (and must be quiet).
    fn quiet_lvalue(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Ident(i) => !self.macros.contains(&i.name),
            ExprKind::Field(b, f) => !self.macros.contains(&f.name) && self.quiet_lvalue(b),
            ExprKind::Index(b, ix) => self.quiet_lvalue(b) && self.quiet(ix),
            _ => false,
        }
    }

    /// Along the path from `e` to the use, every operand off the path is quiet.
    fn path_ok(&self, e: &Expr, target: NodeId) -> bool {
        crate::grow(|| {
            if matches!(&e.kind, ExprKind::Ident(i) if i.id == target) {
                return true;
            }
            if e.macro_argument || e.grouping > 0 {
                return false;
            }
            let has = |x: &Expr| search(x, target, false, false) != Found::No;
            let step = |xs: &[&Expr]| xs.iter().all(|x| if has(x) { self.path_ok(x, target) } else { self.quiet(x) });
            match &e.kind {
                ExprKind::Assign(AssignOp::Assign, l, r) if has(r) => self.quiet_lvalue(l) && self.path_ok(r, target),
                ExprKind::Unary(_, x) | ExprKind::Field(x, _) => step(&[x]),
                ExprKind::Binary(_, a, b) | ExprKind::Index(a, b) | ExprKind::Comma(a, b) => step(&[a, b]),
                ExprKind::Ternary(c, a, b) => step(&[c, a, b]),
                ExprKind::Call { callee, args } => {
                    if let Callee::Name(n) = callee {
                        if self.macros.contains(&n.name) {
                            return false;
                        }
                    }
                    let mut xs: Vec<&Expr> = args.iter().collect();
                    if let Callee::Method(b, _) = callee {
                        xs.push(b);
                    }
                    step(&xs)
                }
                _ => false,
            }
        })
    }
}

fn contains_id(s: &Stmt, target: NodeId) -> bool {
    struct C(NodeId, bool);
    impl Visit for C {
        fn visit_ident(&mut self, i: &Ident, _: IdentRole) {
            self.1 |= i.id == self.0;
        }
    }
    let mut c = C(target, false);
    c.visit_stmt(s);
    c.1
}

/// A candidate: statement `stmt`, declarator `decl`; the use is in
/// statement `use_stmt` (`== stmt`: in a later declarator).
struct Site {
    stmt: usize,
    decl: usize,
    /// Uses to replace (several only for a literal constant).
    uses: Vec<NodeId>,
}

struct Ctx<'a> {
    types: crate::types::Types,
    locals: HashSet<NodeId>,
    /// Declarator id → the single use's identifier id.
    single_use: std::collections::HashMap<NodeId, NodeId>,
    /// Declarator id → every use (locals without directive occurrences or unions).
    all_uses: std::collections::HashMap<NodeId, Vec<NodeId>>,
    /// Identifier occurrences in a written position.
    written: HashSet<NodeId>,
    macros: &'a HashSet<String>,
    memory: &'a HashSet<String>,
}

impl Ctx<'_> {
    fn candidates(&self, stmts: &[Stmt], out: &mut Vec<Site>) {
        for (i, s) in stmts.iter().enumerate() {
            let StmtKind::Declaration(Declaration { kind: DeclKind::Variables { ty, declarators }, .. }) = &s.kind else { continue };
            let qual_ok = ty.qualifiers.iter().all(|q| matches!(q, Qualifier::Keyword(k) if k == "const"));
            if !qual_ok || ty.ty.array.is_some() || !matches!(ty.ty.kind, TypeKind::Builtin(_)) {
                continue;
            }
            for (k, d) in declarators.iter().enumerate() {
                if let Some(uses) = self.literal_ok(d) {
                    out.push(Site { stmt: i, decl: k, uses });
                } else if let Some(use_id) = self.site_ok(stmts, i, k, d) {
                    out.push(Site { stmt: i, decl: k, uses: vec![use_id] });
                }
            }
        }
    }

    /// A local whose initializer is a literal (or a negated literal) of
    /// exactly the declared type and that is never written denotes that
    /// constant at every use; each use can be replaced by the literal,
    /// wherever it is (loops and branches included: a literal costs nothing
    /// to evaluate and reads nothing).
    fn literal_ok(&self, d: &Declarator) -> Option<Vec<NodeId>> {
        let Some(Initializer::Expr(init)) = &d.init else { return None };
        if d.array.is_some() || self.macros.contains(&d.name.name) || init.macro_argument || init.grouping > 0 {
            return None;
        }
        let literal = |e: &Expr| matches!(e.kind, ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_)) && !e.macro_argument && e.grouping == 0;
        let ok = match &init.kind {
            ExprKind::Unary(UnaryOp::Minus, x) => literal(x),
            _ => literal(init),
        };
        let t = self.types.decls.get(&d.name.id)?;
        // Not for doubles: glslang folds a conversion of a double literal
        // at compile time (dropping the Float64 capability), so the module
        // changes; doubles are left alone entirely.
        if !ok || !matches!(t, Ty::Num { base, .. } if *base != crate::types::Base::Double) || *t != self.types.of(init) {
            return None;
        }
        let uses = self.all_uses.get(&d.name.id)?;
        (!uses.is_empty() && uses.iter().all(|u| !self.written.contains(u))).then(|| uses.clone())
    }

    fn site_ok(&self, stmts: &[Stmt], i: usize, k: usize, d: &Declarator) -> Option<NodeId> {
        let Some(Initializer::Expr(init)) = &d.init else { return None };
        if d.array.is_some() || self.macros.contains(&d.name.name) {
            return None;
        }
        let use_id = *self.single_use.get(&d.name.id)?;
        let t = self.types.decls.get(&d.name.id)?;
        if !matches!(t, Ty::Num { base, .. } if *base != crate::types::Base::Double) || *t != self.types.of(init) {
            return None;
        }
        let mut reads = Reads { names: HashSet::new(), bound: HashSet::new(), global: false, memory: false, movable: true, calls: false,
            locals: &self.locals, macros: self.macros, memory_names: self.memory };
        reads.visit_expr(init);
        if !reads.movable || reads.bound.contains(&d.name.name) {
            return None;
        }
        if reads.calls {
            return self.effectful_use_ok(stmts, i, k, use_id, &reads).then_some(use_id);
        }
        let hazard = |allow: Option<NodeId>| Hazard { reads: &reads.names, bound: &reads.bound, global: reads.global, memory: reads.memory,
            memory_names: self.memory, locals: &self.locals, macros: self.macros, allow_top_store: allow, found: false };
        let StmtKind::Declaration(Declaration { kind: DeclKind::Variables { declarators, .. }, .. }) = &stmts[i].kind else { return None };
        // Later declarators of the same declaration.
        for dc in &declarators[k + 1..] {
            let mut h = hazard(None);
            h.visit_ident(&dc.name, IdentRole::VarDecl);
            if let Some(a) = &dc.array {
                walk::array(&mut h, a);
            }
            let found = match &dc.init {
                Some(Initializer::Expr(e)) => search(e, use_id, false, false),
                Some(Initializer::List(..)) => if contains_list(dc, use_id) { Found::Bad } else { Found::No },
                None => Found::No,
            };
            match found {
                Found::Ok => return (!h.found).then_some(use_id),
                Found::Bad => return None,
                Found::No => {
                    if let Some(init) = &dc.init {
                        walk::initializer(&mut h, init);
                    }
                    if h.found {
                        return None;
                    }
                }
            }
        }
        // Later statements.
        for s in &stmts[i + 1..] {
            if !contains_id(s, use_id) {
                let mut h = hazard(None);
                h.visit_stmt(s);
                if h.found {
                    return None;
                }
                continue;
            }
            return self.use_stmt_ok(s, use_id, &hazard).then_some(use_id);
        }
        None
    }

    /// An initializer that calls a user function (which may have side
    /// effects and read or write globals) moves only to an *adjacent* use:
    /// the next declarator of the same declaration, or the next statement
    /// if the declarator is the last one. In the using expression, the use
    /// must be evaluated exactly once as an rvalue, and everything that is
    /// not an ancestor of the use (and so might be evaluated before it) must
    /// be "quiet": no calls other than constructors and built-ins without
    /// output parameters, no writes, no macros, and reads only of
    /// function-local variables that the initializer does not mention (a
    /// callee can reach a local only through an argument). Ancestors run
    /// after their operands, i.e. after the call, as before.
    fn effectful_use_ok(&self, stmts: &[Stmt], i: usize, k: usize, use_id: NodeId, reads: &Reads) -> bool {
        let StmtKind::Declaration(Declaration { kind: DeclKind::Variables { declarators, .. }, .. }) = &stmts[i].kind else { return false };
        let q = Quiet { locals: &self.locals, avoid: &reads.bound, macros: self.macros };
        let expr_ok = |e: &Expr| search(e, use_id, false, false) == Found::Ok && q.path_ok(e, use_id);
        if let Some(next) = declarators.get(k + 1) {
            if !q.ident_ok(&next.name) || next.array.is_some() {
                return false;
            }
            return matches!(&next.init, Some(Initializer::Expr(e)) if expr_ok(e));
        }
        let Some(s) = stmts.get(i + 1) else { return false };
        match &s.kind {
            StmtKind::Expr(e) | StmtKind::Return(Some(e)) => expr_ok(e),
            StmtKind::If { cond, .. } => expr_ok(cond),
            StmtKind::Switch { expr, .. } => expr_ok(expr),
            StmtKind::Declaration(Declaration { kind: DeclKind::Variables { declarators, .. }, .. }) => {
                let Some(first) = declarators.first() else { return false };
                q.ident_ok(&first.name) && first.array.is_none() && matches!(&first.init, Some(Initializer::Expr(e)) if expr_ok(e))
            }
            _ => false,
        }
    }

    /// The statement containing the use: the use must be evaluated exactly
    /// once and nothing evaluated with it may interfere.
    fn use_stmt_ok<'h>(&self, s: &Stmt, use_id: NodeId, hazard: &dyn Fn(Option<NodeId>) -> Hazard<'h>) -> bool {
        let check = |e: &Expr, allow: Option<NodeId>| {
            let mut h = hazard(allow);
            h.visit_expr(e);
            !h.found && search(e, use_id, false, false) == Found::Ok
        };
        match &s.kind {
            StmtKind::Expr(e) => {
                let top = match &e.kind {
                    ExprKind::Assign(_, l, _) if lvalue_root(l).is_some() => Some(e.id),
                    _ => None,
                };
                check(e, top)
            }
            StmtKind::Return(Some(e)) => check(e, None),
            StmtKind::If { cond, .. } => check(cond, None),
            StmtKind::Switch { expr, .. } => check(expr, None),
            StmtKind::Declaration(Declaration { kind: DeclKind::Variables { declarators, .. }, .. }) => {
                for dc in declarators {
                    let mut h = hazard(None);
                    // The declared name is in scope in its own initializer.
                    h.visit_ident(&dc.name, IdentRole::VarDecl);
                    if h.found {
                        return false;
                    }
                    match &dc.init {
                        Some(Initializer::Expr(e)) => match search(e, use_id, false, false) {
                            Found::Ok => return check(e, None),
                            Found::Bad => return false,
                            Found::No => {
                                h.visit_expr(e);
                                if h.found {
                                    return false;
                                }
                            }
                        },
                        Some(i @ Initializer::List(..)) => {
                            if contains_list(dc, use_id) {
                                return false;
                            }
                            walk::initializer(&mut h, i);
                            if h.found {
                                return false;
                            }
                        }
                        None => {}
                    }
                    if dc.array.as_ref().is_some_and(|a| a.dims.iter().flatten().any(|e| search(e, use_id, false, false) != Found::No)) {
                        return false;
                    }
                }
                false
            }
            _ => false,
        }
    }
}

fn contains_list(d: &Declarator, id: NodeId) -> bool {
    struct C(NodeId, bool);
    impl Visit for C {
        fn visit_ident(&mut self, i: &Ident, _: IdentRole) {
            self.1 |= i.id == self.0;
        }
    }
    let mut c = C(id, false);
    if let Some(i) = &d.init {
        walk::initializer(&mut c, i);
    }
    c.1
}

/// Call `f` on every statement list of the shader, in traversal order, until it returns true.
fn for_each_list(items: &mut [ExternalItem], f: &mut dyn FnMut(&mut Vec<Stmt>) -> bool) -> bool {
    struct L<'a>(&'a mut dyn FnMut(&mut Vec<Stmt>) -> bool, bool);
    impl VisitMut for L<'_> {
        fn visit_function(&mut self, fd: &mut FunctionDefinition) {
            if !self.1 {
                self.1 = (self.0)(&mut fd.body.stmts);
            }
            if !self.1 {
                crate::visit::walk_mut::function(self, fd)
            }
        }
        fn visit_stmt(&mut self, s: &mut Stmt) {
            if self.1 {
                return;
            }
            match &mut s.kind {
                StmtKind::Block(b) => self.1 = (self.0)(&mut b.stmts),
                StmtKind::Conditional(c) => {
                    for br in &mut c.branches {
                        if let BranchBody::Items(xs) = &mut br.body {
                            if !self.1 {
                                self.1 = (self.0)(xs);
                            }
                        }
                    }
                }
                _ => {}
            }
            if !self.1 {
                crate::visit::walk_mut::stmt(self, s)
            }
        }
    }
    let mut l = L(f, false);
    for it in items {
        l.visit_external_item(it);
    }
    l.1
}

fn analysis<'a>(shader: &Shader, env: &'a TypeEnv, macros: &'a HashSet<String>, pinned: &HashSet<String>) -> Ctx<'a> {
    use crate::symbols::{LocalKind, UnionWith};
    let syms = analyze(shader);
    let types = crate::types::infer(shader, env);
    let mut unified: HashSet<u32> = HashSet::new();
    for (l, w) in &syms.unions {
        unified.insert(*l);
        if let UnionWith::Local(o) = w {
            unified.insert(*o);
        }
    }
    let mut by_local: std::collections::HashMap<u32, Vec<(NodeId, bool)>> = Default::default();
    let mut locals = HashSet::new();
    for o in &syms.occs {
        if let Target::Local(l) = o.target {
            by_local.entry(l).or_default().push((o.id, o.pp));
            if !o.pp && !unified.contains(&l) && matches!(syms.locals[l as usize].kind, LocalKind::Variable | LocalKind::Parameter) {
                locals.insert(o.id);
            }
        }
    }
    let mut single_use = std::collections::HashMap::new();
    let mut all_uses = std::collections::HashMap::new();
    for (l, occs) in by_local {
        // A spelling used in a macro body or condition can be read or
        // written by a macro expansion that is not an occurrence here.
        let local = &syms.locals[l as usize];
        if unified.contains(&l) || local.kind != LocalKind::Variable || occs.iter().any(|o| o.1) || pinned.contains(&local.name) {
            continue;
        }
        // Exactly one declaration (a local declared in several branches is skipped).
        let decls: Vec<NodeId> = occs.iter().map(|o| o.0).filter(|id| types.decls.contains_key(id)).collect();
        let [decl] = decls[..] else { continue };
        let uses: Vec<NodeId> = occs.iter().map(|o| o.0).filter(|&id| id != decl).collect();
        if let [u] = uses[..] {
            single_use.insert(decl, u);
        }
        all_uses.insert(decl, uses);
    }
    Ctx { types, locals, single_use, all_uses, written: written_occurrences(shader), macros, memory: &env.memory }
}

/// Identifier occurrences that may be written: roots of assignment
/// destinations and `++`/`--` operands, and of lvalue arguments of user
/// functions and of built-ins with output parameters.
fn written_occurrences(shader: &Shader) -> HashSet<NodeId> {
    fn root(e: &Expr, out: &mut HashSet<NodeId>) {
        match &e.kind {
            ExprKind::Ident(i) => {
                out.insert(i.id);
            }
            ExprKind::Field(x, _) | ExprKind::Index(x, _) => root(x, out),
            _ => {}
        }
    }
    struct W(HashSet<NodeId>);
    impl Visit for W {
        fn visit_expr(&mut self, e: &Expr) {
            match &e.kind {
                ExprKind::Assign(_, l, _) | ExprKind::Postfix(_, l) | ExprKind::Unary(UnaryOp::PreInc | UnaryOp::PreDec, l) => root(l, &mut self.0),
                ExprKind::Call { callee: Callee::Name(n), args } if user_call(n) || writes_argument(&n.name) => {
                    for a in args {
                        root(a, &mut self.0);
                    }
                }
                _ => {}
            }
            walk::expr(self, e)
        }
    }
    let mut w = W(HashSet::new());
    walk::items(&mut w, &shader.items);
    w.0
}

/// A copy of a literal expression with fresh node ids.
fn fresh_copy(e: &Expr, next: &mut u32) -> Expr {
    let mut c = e.clone();
    c.id = NodeId(*next);
    *next += 1;
    if let ExprKind::Unary(_, x) = &mut c.kind {
        x.id = NodeId(*next);
        *next += 1;
    }
    c
}

fn replace_use(e: &mut Expr, id: NodeId, init: &mut Option<Expr>) -> bool {
    struct R<'a>(NodeId, &'a mut Option<Expr>);
    impl VisitMut for R<'_> {
        fn visit_expr(&mut self, e: &mut Expr) {
            if self.1.is_none() {
                return;
            }
            if matches!(&e.kind, ExprKind::Ident(i) if i.id == self.0) {
                *e = self.1.take().unwrap();
                return;
            }
            crate::visit::walk_mut::expr(self, e)
        }
    }
    let mut r = R(id, init);
    r.visit_expr(e);
    r.1.is_none()
}

fn apply(stmts: &mut Vec<Stmt>, site: &Site, next_id: &mut u32) {
    let StmtKind::Declaration(Declaration { kind: DeclKind::Variables { declarators, .. }, .. }) = &mut stmts[site.stmt].kind else { return };
    let removed = declarators.remove(site.decl);
    let Some(Initializer::Expr(mut init)) = removed.init else { return };
    init.grouping = 0;
    for (k, &use_id) in site.uses.iter().enumerate() {
        // The first use takes the initializer itself, the others copies.
        let mut slot = Some(if k == 0 { init.clone() } else { fresh_copy(&init, next_id) });
        struct S<'a>(NodeId, &'a mut Option<Expr>);
        impl VisitMut for S<'_> {
            fn visit_expr(&mut self, e: &mut Expr) {
                if self.1.is_some() {
                    replace_use(e, self.0, self.1);
                }
            }
        }
        for st in stmts[site.stmt..].iter_mut() {
            let mut s = S(use_id, &mut slot);
            s.visit_stmt(st);
            if slot.is_none() {
                break;
            }
        }
    }
    if let StmtKind::Declaration(Declaration { kind: DeclKind::Variables { declarators, .. }, .. }) = &stmts[site.stmt].kind {
        if declarators.is_empty() {
            stmts.remove(site.stmt);
        }
    }
}

/// Inline single-use locals (see module docs). With `Sites::all()` every
/// candidate is applied (re-analysing after each, since a rewrite moves
/// expressions); with `Sites::one(k)` only the `k`-th candidate of the file.
pub fn inline_locals(shader: &mut Shader, env: &TypeEnv, macros: &HashSet<String>, pinned: &HashSet<String>, sel: &mut Sites) -> usize {
    // A local of another precision than its initializer rounds the value
    // (see `TypeEnv::precision`); not attempted where precision matters.
    if env.precision {
        return 0;
    }
    let mut n = 0;
    loop {
        let ctx = analysis(shader, env, macros, pinned);
        let mut applied = false;
        let start = shader.id_bound();
        let mut next_id = start;
        for_each_list(&mut shader.items, &mut |stmts| {
            let mut sites = Vec::new();
            ctx.candidates(stmts, &mut sites);
            for site in sites {
                if sel.take() {
                    apply(stmts, &site, &mut next_id);
                    applied = true;
                    return true;
                }
            }
            false
        });
        for _ in start..next_id {
            shader.fresh_id();
        }
        if !applied {
            return n;
        }
        n += 1;
        if sel.only.is_some() {
            return n;
        }
    }
}

/// `const float g=10.;…x/g…` → `…x/10.…` for a file-scope `const` whose
/// initializer is a literal of exactly the declared type, when the constant
/// is private to its file: declared once, at the top level (not inside a
/// conditional group), and no other file of any unit containing the file
/// mentions its spelling (`private`), and no macro, directive token or
/// conditional local declaration (union) refers to it. Every occurrence
/// that resolves to it is replaced by a copy of the literal; occurrences
/// resolved to a local of the same spelling are other symbols and stay. A
/// `const` is never part of a program's interface, so this holds whatever
/// the name's external status; names the caller asked to preserve are kept.
pub fn inline_global_constants(shader: &mut Shader, env: &TypeEnv, macros: &HashSet<String>, pinned: &HashSet<String>,
                               private: &HashSet<String>, preserve: &HashSet<String>, sel: &mut Sites) -> usize {
    use crate::symbols::UnionWith;
    // A `const` has the default precision; a literal has none.
    if env.precision {
        return 0;
    }
    let syms = analyze(shader);
    let types = crate::types::infer(shader, env);
    let unioned: HashSet<&str> = syms.unions.iter().filter_map(|(_, w)| match w {
        UnionWith::Global(n) => Some(n.as_str()),
        _ => None,
    }).collect();
    // Candidates: (item index, declarator index, name).
    let mut cands: Vec<(usize, usize, String)> = Vec::new();
    for (ii, it) in shader.items.iter().enumerate() {
        let ExternalItem::Declaration(Declaration { kind: DeclKind::Variables { ty, declarators }, .. }) = it else { continue };
        let only_const = ty.qualifiers.len() == 1 && matches!(&ty.qualifiers[0], Qualifier::Keyword(k) if k == "const");
        if !only_const || ty.ty.array.is_some() || !matches!(ty.ty.kind, TypeKind::Builtin(_)) {
            continue;
        }
        for (k, d) in declarators.iter().enumerate() {
            let n = &d.name.name;
            let Some(Initializer::Expr(init)) = &d.init else { continue };
            let literal = |e: &Expr| matches!(e.kind, ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_)) && !e.macro_argument && e.grouping == 0;
            let lit = !init.macro_argument && init.grouping == 0 && match &init.kind {
                ExprKind::Unary(UnaryOp::Minus, x) => literal(x),
                _ => literal(init),
            };
            let t = types.decls.get(&d.name.id);
            let typed = matches!(t, Some(Ty::Num { base, .. }) if *base != crate::types::Base::Double) && t == Some(&types.of(init));
            if lit && typed && d.array.is_none() && private.contains(n) && !pinned.contains(n) && !macros.contains(n)
                && !preserve.contains(n) && !unioned.contains(n.as_str()) && !crate::builtins::is_implementation_name(n)
            {
                cands.push((ii, k, n.clone()));
            }
        }
    }
    let mut n = 0;
    for (ii, k, name) in cands.into_iter().rev() {
        // Declared exactly once in the file; every other occurrence is a
        // plain (non-directive) reference.
        let occs: Vec<&crate::symbols::Occ> = syms.occs.iter().filter(|o| o.name == name && o.target == Target::Global).collect();
        let decl_id = match &shader.items[ii] {
            ExternalItem::Declaration(Declaration { kind: DeclKind::Variables { declarators, .. }, .. }) => declarators[k].name.id,
            _ => continue,
        };
        let decls = types.decls.keys().filter(|id| occs.iter().any(|o| o.id == **id)).count();
        if decls != 1 || occs.iter().any(|o| o.pp) || !sel.take() {
            continue;
        }
        let uses: Vec<NodeId> = occs.iter().map(|o| o.id).filter(|&id| id != decl_id).collect();
        let ExternalItem::Declaration(Declaration { kind: DeclKind::Variables { declarators, .. }, .. }) = &mut shader.items[ii] else { continue };
        let removed = declarators.remove(k);
        let empty = declarators.is_empty();
        let Some(Initializer::Expr(mut init)) = removed.init else { continue };
        init.grouping = 0;
        let mut next = shader.id_bound();
        let start = next;
        struct R<'a>(&'a HashSet<NodeId>, &'a Expr, &'a mut u32);
        impl VisitMut for R<'_> {
            fn visit_expr(&mut self, e: &mut Expr) {
                if matches!(&e.kind, ExprKind::Ident(i) if self.0.contains(&i.id)) {
                    *e = fresh_copy(self.1, self.2);
                    return;
                }
                crate::visit::walk_mut::expr(self, e)
            }
        }
        let set: HashSet<NodeId> = uses.into_iter().collect();
        let mut r = R(&set, &init, &mut next);
        for it in shader.items.iter_mut() {
            r.visit_external_item(it);
        }
        for _ in start..next {
            shader.fresh_id();
        }
        if empty {
            shader.items.remove(ii);
        }
        n += 1;
    }
    n
}

/// `inline_macro_constants`: replace an object-like macro whose body is one
/// numeric literal by that literal and remove its `#define`
/// (`#define N 16 ... x*N` → `x*16`).
///
/// The preprocessor substitutes the body token for every later occurrence of
/// the name, so the compiler sees the same token sequence (up to the
/// literal's spelling, which the printer only shortens to an equal value). A
/// macro is inlined only when all of the following hold:
///
/// * The definition is a top-level `#define NAME <number>` outside any
///   conditional group. It is the only `#define` of the name in the file,
///   and the file never `#undef`s it.
/// * No other file of any translation unit containing this file mentions
///   the spelling (`private`): an importer or an imported file could test
///   it, use it after an import, or redefine it. In an open unit this
///   includes every spelling of the imported files.
/// * The game does not inject a define of that name (`external_defines`)
///   and the caller did not ask to preserve it. Names reserved to the
///   implementation are never touched.
/// * Every occurrence follows the definition and is a variable reference in
///   an expression. The name does not appear in any directive (another
///   macro's body, a condition such as `#ifdef`, `#line`), in an unparsed
///   branch, as a field, type, function or layout name, or before the
///   definition. This is checked on the result: the spelling must be gone
///   from the file. A use as the operand of `.` stays a macro reference,
///   because `1.0.x` would lex as one preprocessing number.
pub fn inline_macro_constants(shader: &mut Shader, private: &HashSet<String>, preserve: &HashSet<String>,
                              external_defines: &HashSet<String>, sel: &mut Sites) -> usize {
    struct Directives(Vec<String>);
    impl Visit for Directives {
        fn visit_directive(&mut self, d: &Directive) {
            if let DirectiveKind::Define { name, .. } | DirectiveKind::Undef { name } = &d.kind {
                self.0.push(name.name.clone());
            }
            walk::directive(self, d);
        }
    }
    struct Replace<'a> {
        name: &'a str,
        value: &'a ExprKind,
        field_base: bool,
    }
    impl VisitMut for Replace<'_> {
        fn visit_expr(&mut self, e: &mut Expr) {
            match &e.kind {
                ExprKind::Ident(i) if i.name == self.name => {
                    e.kind = self.value.clone();
                    return;
                }
                ExprKind::Field(base, _) if matches!(&base.kind, ExprKind::Ident(i) if i.name == self.name) => {
                    self.field_base = true;
                }
                _ => {}
            }
            crate::visit::walk_mut::expr(self, e);
        }
    }
    if shader.uses_line_macro {
        return 0;
    }
    let mut seen = Directives(Vec::new());
    walk::items(&mut seen, &shader.items);
    let candidates: Vec<(String, ExprKind)> = shader
        .items
        .iter()
        .filter_map(|it| match it {
            ExternalItem::Directive(Directive { kind: DirectiveKind::Define { name, params: None, body }, .. }) => {
                let [tok] = body.as_slice() else { return None };
                let value = match (tok.kind == PpTokenKind::Number).then(|| crate::literal::classify(&tok.text))? {
                    Ok(crate::literal::Number::Int(i)) => ExprKind::Int(i),
                    Ok(crate::literal::Number::Float(f)) => ExprKind::Float(f),
                    Err(_) => return None,
                };
                let n = name.name.as_str();
                let eligible = private.contains(n)
                    && !preserve.contains(n)
                    && !external_defines.contains(n)
                    && !crate::builtins::is_implementation_name(n)
                    && seen.0.iter().filter(|s| *s == n).count() == 1;
                eligible.then(|| (name.name.clone(), value))
            }
            _ => None,
        })
        .collect();
    let mut n = 0;
    for (name, value) in candidates {
        let Some(at) = shader.items.iter().position(|it| {
            matches!(it, ExternalItem::Directive(Directive { kind: DirectiveKind::Define { name: d, .. }, .. }) if d.name == name)
        }) else {
            continue;
        };
        let mut cand = shader.clone();
        cand.items.remove(at);
        // Only the items after the definition see the macro; an earlier
        // occurrence is another symbol and makes the spelling check fail.
        let mut r = Replace { name: &name, value: &value, field_base: false };
        for it in &mut cand.items[at..] {
            r.visit_external_item(it);
        }
        if r.field_base || analyze(&cand).all_names.contains(&name) {
            continue;
        }
        if sel.take() {
            *shader = cand;
            n += 1;
        }
    }
    n
}

/// `expand_macros`: replace each use of a file-private macro by its
/// expansion and remove the `#define`
/// (`#define h(v) (.6+.6*cos(v)) ... c(h(x))` → `c(.6+.6*cos(x))`).
///
/// The expansion is the preprocessor's: every parameter in the body is
/// replaced by the argument as written, and the resulting text is parsed in
/// the context of the use. A use is rewritten only when that text is one
/// operand on its own: fully parenthesized, a call or constructor, a field,
/// an index or a name. Any operator around the use then binds to it as a
/// whole, just as in the expanded source, so the compiler sees the same
/// expression tree. Arguments stay unexpanded in the result; the
/// preprocessor expands them in place as it would have before substitution.
///
/// The conditions of [`inline_macro_constants`] apply (a top-level,
/// file-private, only definition that no other file can see, every
/// occurrence after it, and the spelling gone from the result). In
/// addition the body has no `#` or `##`, every use passes as many
/// arguments as the macro has parameters, and the arguments do not mention
/// the macro. A number is not an operand of `.` (`1.0.x` would lex as one
/// preprocessing number). Definitions left unused by a removed one are
/// removed in turn. The size guard decides whether the expansions are
/// smaller than the definition.
pub fn expand_macros(shader: &mut Shader, private: &HashSet<String>, preserve: &HashSet<String>,
                     external_defines: &HashSet<String>, macros: &HashSet<String>, sel: &mut Sites) -> usize {
    struct Directives(Vec<String>);
    impl Visit for Directives {
        fn visit_directive(&mut self, d: &Directive) {
            if let DirectiveKind::Define { name, .. } | DirectiveKind::Undef { name } = &d.kind {
                self.0.push(name.name.clone());
            }
            walk::directive(self, d);
        }
    }
    if shader.uses_line_macro {
        return 0;
    }
    let opts = crate::ParseOptions {
        default_glsl_version: shader.glsl_version,
        external_macros: Some(std::sync::Arc::new(macros.clone())),
        ..Default::default()
    };
    let mut n = 0;
    // Removing a definition can leave others that only its body used.
    loop {
        let mut progress = false;
        let mut seen = Directives(Vec::new());
        walk::items(&mut seen, &shader.items);
        let eligible = |n: &str| {
            private.contains(n)
                && !preserve.contains(n)
                && !external_defines.contains(n)
                && !crate::builtins::is_implementation_name(n)
                && seen.0.iter().filter(|s| *s == n).count() == 1
        };
        let candidates: Vec<String> = shader
            .items
            .iter()
            .filter_map(|it| match it {
                ExternalItem::Directive(Directive { kind: DirectiveKind::Define { name, body, .. }, .. }) => {
                    let ok = eligible(&name.name)
                        && !body.is_empty()
                        && !body.iter().any(|t| t.kind == PpTokenKind::Punct && t.text.starts_with('#'));
                    ok.then(|| name.name.clone())
                }
                _ => None,
            })
            .collect();
        // A definition in a conditional group is only removed, when nothing
        // uses it.
        let mut nested = Vec::new();
        for it in &shader.items {
            if let ExternalItem::Conditional(c) = it {
                nested_defines(c, &mut nested);
            }
        }
        for name in nested.into_iter().filter(|n| eligible(n)) {
            let mut cand = shader.clone();
            if remove_nested_define(&mut cand.items, &name) && !analyze(&cand).all_names.contains(&name) && sel.take() {
                *shader = cand;
                n += 1;
                progress = true;
            }
        }
        for name in candidates {
            let Some((at, params, body)) = shader.items.iter().enumerate().find_map(|(i, it)| match it {
                ExternalItem::Directive(Directive { kind: DirectiveKind::Define { name: d, params, body }, .. }) if d.name == name => {
                    Some((i, params.clone(), body.clone()))
                }
                _ => None,
            }) else {
                continue;
            };
            let mut cand = shader.clone();
            cand.items.remove(at);
            let mut x = Expand { name: &name, params: params.as_deref(), body: &body, opts: &opts, next_id: cand.id_bound(), failed: false };
            for it in &mut cand.items[at..] {
                x.visit_external_item(it);
            }
            if x.failed {
                continue;
            }
            cand.next_id = x.next_id;
            if analyze(&cand).all_names.contains(&name) {
                continue;
            }
            if sel.take() {
                *shader = cand;
                n += 1;
                progress = true;
            }
        }
        if !progress {
            return n;
        }
    }
}

fn nested_defines(c: &Conditional<ExternalItem>, out: &mut Vec<String>) {
    for b in &c.branches {
        let BranchBody::Items(items) = &b.body else { continue };
        for it in items {
            match it {
                ExternalItem::Directive(Directive { kind: DirectiveKind::Define { name, .. }, .. }) => out.push(name.name.clone()),
                ExternalItem::Conditional(c) => nested_defines(c, out),
                _ => {}
            }
        }
    }
}

/// Remove the `#define` of `name` inside a conditional group of `items`.
fn remove_nested_define(items: &mut [ExternalItem], name: &str) -> bool {
    fn branch(items: &mut Vec<ExternalItem>, name: &str) -> bool {
        let at = items.iter().position(
            |it| matches!(it, ExternalItem::Directive(Directive { kind: DirectiveKind::Define { name: d, .. }, .. }) if d.name == name),
        );
        if let Some(at) = at {
            items.remove(at);
            return true;
        }
        remove_nested_define(items, name)
    }
    items.iter_mut().any(|it| match it {
        ExternalItem::Conditional(c) => {
            c.branches.iter_mut().any(|b| match &mut b.body {
                BranchBody::Items(items) => branch(items, name),
                BranchBody::Raw(_) => false,
            })
        }
        _ => false,
    })
}

struct Expand<'a> {
    name: &'a str,
    params: Option<&'a [Ident]>,
    body: &'a [PpToken],
    opts: &'a crate::ParseOptions,
    next_id: u32,
    failed: bool,
}

impl Expand<'_> {
    /// The expression the use `site` (a call or name) expands to, if it is
    /// one operand on its own. `field_base`: the use is the operand of `.`.
    fn expand(&mut self, site: &Expr, field_base: bool) -> Option<Expr> {
        let args: Vec<String> = match (&site.kind, self.params) {
            (ExprKind::Call { args, .. }, Some(ps)) if args.len() == ps.len() => {
                args.iter().map(crate::print::print_expr).collect()
            }
            (ExprKind::Ident(_), None) => Vec::new(),
            _ => return None,
        };
        if args.iter().any(|a| crate::lexer::lex(a).tokens.iter().any(|t| matches!(&t.tok, crate::lexer::Tok::Ident(s) if s == self.name))) {
            return None;
        }
        let mut text = String::new();
        for t in self.body {
            let param = (t.kind == PpTokenKind::Ident)
                .then(|| self.params.and_then(|ps| ps.iter().position(|p| p.name == t.text)))
                .flatten();
            text.push(' ');
            text.push_str(param.map_or(&t.text, |i| &args[i]));
        }
        let src = format!("void f(){{x={text};}}");
        let parsed = crate::parse(&src, self.opts).ok()?;
        let [ExternalItem::Function(f)] = parsed.items.as_slice() else { return None };
        let [Stmt { kind: StmtKind::Expr(Expr { kind: ExprKind::Assign(AssignOp::Assign, _, rhs), .. }), .. }] =
            f.body.stmts.as_slice()
        else {
            return None;
        };
        let mut e = (**rhs).clone();
        let operand = e.source_grouping > 0
            || match e.kind {
                ExprKind::Ident(_) | ExprKind::Bool(_) | ExprKind::Call { .. } | ExprKind::Field(..) | ExprKind::Index(..) => true,
                ExprKind::Int(_) | ExprKind::Float(_) => !field_base,
                _ => false,
            };
        if !operand {
            return None;
        }
        e.grouping += site.grouping;
        e.source_grouping += site.source_grouping;
        let mut fix = Fix { span: site.span, macro_argument: site.macro_argument, next_id: self.next_id };
        fix.visit_expr(&mut e);
        self.next_id = fix.next_id;
        Some(e)
    }
}

impl VisitMut for Expand<'_> {
    fn visit_expr(&mut self, e: &mut Expr) {
        let is_use = |e: &Expr| match &e.kind {
            ExprKind::Call { callee: Callee::Name(n), .. } => n.name == self.name,
            ExprKind::Ident(i) => i.name == self.name,
            _ => false,
        };
        if is_use(e) {
            match self.expand(e, false) {
                Some(new) => *e = new,
                None => self.failed = true,
            }
            return;
        }
        if let ExprKind::Field(b, _) = &mut e.kind {
            if is_use(b) {
                match self.expand(b, true) {
                    Some(new) => **b = new,
                    None => self.failed = true,
                }
                return;
            }
        }
        crate::visit::walk_mut::expr(self, e);
    }
}

/// Give parsed expansion nodes fresh ids and the span of the use; inside a
/// macro argument they keep every parenthesis and literal spelling.
struct Fix {
    span: crate::Span,
    macro_argument: bool,
    next_id: u32,
}

impl Fix {
    fn id(&mut self) -> NodeId {
        self.next_id += 1;
        NodeId(self.next_id - 1)
    }
}

impl VisitMut for Fix {
    fn visit_expr(&mut self, e: &mut Expr) {
        e.id = self.id();
        e.span = self.span;
        if self.macro_argument {
            e.macro_argument = true;
            e.grouping = e.source_grouping;
        }
        crate::visit::walk_mut::expr(self, e);
    }
    fn visit_ident(&mut self, i: &mut Ident, _role: crate::visit::IdentRole) {
        i.id = self.id();
        i.span = self.span;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, print, ParseOptions, PrintStyle};

    fn run(src: &str) -> String {
        let mut s = parse(src, &ParseOptions::default()).unwrap();
        let env = TypeEnv::for_shader(&s);
        let macros = crate::transform::macro_names(&s);
        let pinned: HashSet<String> = analyze(&s).pinned.into_iter().collect();
        inline_locals(&mut s, &env, &macros, &pinned, &mut Sites::all());
        let out = print(&s, PrintStyle::Minified);
        parse(&out, &ParseOptions::default()).unwrap();
        out
    }
    fn keep(src: &str) {
        let s = parse(src, &ParseOptions::default()).unwrap();
        assert_eq!(run(src), print(&s, PrintStyle::Minified), "{src}");
    }

    #[test]
    fn inlines_single_uses() {
        assert_eq!(run("float f(float a,float b){float e=max(a,b);return e*2.;}"), "float f(float a,float b){return max(a,b)*2.;}");
        assert_eq!(run("void f(vec3 p){float d=length(p);vec2 q=vec2(d);gl_Position=vec4(q,0,1);}"), "void f(vec3 p){gl_Position=vec4(vec2(length(p)),0,1);}");
        // Precedence is restored by the printer.
        assert_eq!(run("float f(float a,float b){float s=a+b;return s*s2(a);}float s2(float x){return x;}"), "float f(float a,float b){float s=a+b;return s*s2(a);}float s2(float x){return x;}");
        assert_eq!(run("float f(float a,float b){float s=a+b;return s*a;}"), "float f(float a,float b){return(a+b)*a;}");
        // Later declarator of the same declaration; top-level store.
        assert_eq!(run("void f(float a){float b=a*2.,c=b+1.;gl_FragDepth=c;}"), "void f(float a){gl_FragDepth=a*2.+1.;}");
        assert_eq!(run("float g;void f(float a){float b=a*2.;g=b;}"), "float g;void f(float a){g=a*2.;}");
        assert_eq!(run("void f(float a){float b=a*2.;a=a+b;}"), "void f(float a){a=a+a*2.;}");
    }

    #[test]
    fn keeps_unsafe_sites() {
        keep("void f(int i){float x=i;gl_FragDepth=x/2.;}"); // implicit conversion
        keep("void f(float a){float x=a;gl_FragDepth=x+x;}"); // two uses
        keep("void f(float a){float x=a;a=2.;gl_FragDepth=x;}"); // read variable written in between
        keep("void f(float a){float x=a;a++;gl_FragDepth=x;}");
        keep("float g;void h(){g=1.;}void f(){float x=g;h();gl_FragDepth=x;}"); // callee may write a global
        keep("void f(float a){float x=a;for(int i=0;i<3;i++)gl_FragDepth=x;}"); // loop
        keep("void f(float a,bool c){float x=a;if(c)gl_FragDepth=x;}"); // conditional
        keep("void f(float a,bool c){float x=a;gl_FragDepth=c?x:0.;}");
        keep("void f(float a,bool c){float x=a*2.;bool b=c&&x>1.;gl_FrontFacing;}");
        keep("float g;float h(){g=1.;return g;}void f(){float x=h();g=2.;gl_FragDepth=x;}"); // user call in init, not adjacent
        keep("void o(out float v){v=1.;}void f(float a){float x=a;o(x);}"); // out argument
        keep("void f(float a){float x=a;{float a=3.;gl_FragDepth=x;}}"); // nested use
        keep("void f(float a){float x=a;float a2=1.;\n#define Q 1\ngl_FragDepth=x;}"); // directive in between
        keep("#define M a\nvoid f(float a){float x=M;gl_FragDepth=x;}"); // macro
        // A macro body writes the locals (review_macro_braces.vert).
        keep("#define INC x++;y++\nvoid f(){int x=0,y=0;if(gl_VertexID>1){INC;}gl_Position=vec4(x,y,0,1);}");
        keep("#define READ x\nvoid f(float a){float x=a;gl_FragDepth=READ;}");
        keep("void f(float a){float x=a;\n#ifdef A\ngl_FragDepth=x;\n#endif\n}"); // use in a branch
        keep("void f(float a){highp float x=a;gl_FragDepth=x;}"); // precision qualifier
        keep("void f(float a){float x=a;if(a>0.)return;gl_FragDepth=x;}"); // jump in between
        assert_eq!(run("void f(float a){float x=a*2.;float y=x+a,a3=y;gl_FragDepth=a3+y;}"), "void f(float a){float y=a*2.+a;gl_FragDepth=y+y;}");
        keep("float a;void f(){float x=a;float a=sin(x);gl_FragDepth=x+a*a;}"); // x used twice
        keep("float a;void f(float y){float x=a;float a=sin(y);gl_FragDepth=x+a*a;}"); // shadowing declaration in between
        // Once the shadowing local is itself inlined, the global is visible again.
        assert_eq!(run("float a;void f(){float x=a;float a=2.;gl_FragDepth=x+a;}"), "float a;void f(){gl_FragDepth=a+2.;}");
        keep("void f(vec2 v){float x=v.x;float w=modf(1.5,v.y);gl_FragDepth=x+w;}"); // writes a component of v
    }

    #[test]
    fn effectful_initializers_move_only_to_adjacent_quiet_uses() {
        let h = "float g;float h(float v){g+=v;return g;}";
        // Adjacent use; the rest of the statement reads only locals.
        assert_eq!(run(&format!("{h}vec4 f(vec4 a,float b){{float i=h(b);return vec4(a.rgb*i,a.a);}}")),
                   format!("{h}vec4 f(vec4 a,float b){{return vec4(a.rgb*h(b),a.a);}}"));
        assert_eq!(run(&format!("{h}void f(float b){{float i=h(b);gl_FragDepth=i;}}")), format!("{h}void f(float b){{gl_FragDepth=h(b);}}"));
        // Not past another statement, not next to a global read or another call.
        keep(&format!("{h}void f(float b){{float i=h(b);float c=sin(b);gl_FragDepth=i+c*c;}}"));
        keep(&format!("{h}void f(float b){{float i=h(b);gl_FragDepth=g+i;}}"));
        keep(&format!("{h}void f(float b){{float i=h(b);gl_FragDepth=h(1.)+i;}}"));
        keep(&format!("{h}void f(float b){{float i=h(b);gl_FragDepth=b+i;}}")); // b is passed to h
        // A local spelled like the called function would hide it.
        keep(&format!("{h}void f(float b){{float i=h(b);float h=i;gl_FragDepth=h*h;}}"));
        keep("void f(float a){float x=max(a,1.);float max=sin(a);gl_FragDepth=x+max*max;}");
    }

    #[test]
    fn literal_constants_replace_every_use() {
        assert_eq!(run("void f(float d){const float e=16.;gl_FragDepth=(d-e)/e;}"), "void f(float d){gl_FragDepth=(d-16.)/16.;}");
        assert_eq!(run("void f(float d){float e=-2.;for(int i=0;i<3;i++)d*=e;gl_FragDepth=d;}"), "void f(float d){for(int i=0;i<3;i++)d*=-2.;gl_FragDepth=d;}");
        // Written, converted, or declared in two branches: kept.
        keep("void f(float d){float e=2.;e+=d;gl_FragDepth=e*e;}");
        keep("void f(){double d=1.lf;gl_FragDepth=float(d);}"); // review_operators.vert
        keep("void f(float d){float e=2;gl_FragDepth=e/3.*e;}");
        keep("void o(out float v){v=1.;}void f(){float e=2.;o(e);gl_FragDepth=e*e;}");
        keep("void f(){\n#ifdef A\nfloat e=1.;\n#else\nfloat e=2.;\n#endif\ngl_FragDepth=e*e;}");
    }

    fn globals(src: &str, private: &[&str]) -> String {
        let mut s = parse(src, &ParseOptions::default()).unwrap();
        let env = TypeEnv::for_shader(&s);
        let macros = crate::transform::macro_names(&s);
        let pinned: HashSet<String> = analyze(&s).pinned.into_iter().collect();
        let private: HashSet<String> = private.iter().map(|x| x.to_string()).collect();
        inline_global_constants(&mut s, &env, &macros, &pinned, &private, &HashSet::new(), &mut Sites::all());
        let out = print(&s, PrintStyle::Minified);
        parse(&out, &ParseOptions::default()).unwrap();
        out
    }

    #[test]
    fn global_literal_constants() {
        assert_eq!(globals("const float g=10.;float f(float b){return b/g+g;}", &["g"]), "float f(float b){return b/10.+10.;}");
        // A local of the same spelling is another symbol.
        assert_eq!(globals("const float g=10.;float f(){float g=2.;return g;}float h(){return g;}", &["g"]),
                   "float f(){float g=2.;return g;}float h(){return 10.;}");
        // Not private, in a conditional, used by a macro, not a literal,
        // other qualifiers, a conversion: kept.
        let keep = |src: &str| assert_eq!(globals(src, &["g"]), print(&parse(src, &ParseOptions::default()).unwrap(), PrintStyle::Minified), "{src}");
        assert_eq!(globals("const float g=10.;float f(){return g;}", &[]), "const float g=10.;float f(){return g;}");
        keep("#ifdef A\nconst float g=1.;\n#endif\nfloat f(){return g;}");
        keep("const float g=1.;\n#define G g\nfloat f(){return G;}");
        keep("const float g=1.+1.;float f(){return g;}");
        keep("uniform float g;float f(){return g;}");
        keep("const highp float g=1.;float f(){return g;}");
        keep("const float g=1;float f(){return g;}");
        keep("float f(){\n#ifdef A\nfloat g=1.;\n#endif\nreturn g;}const float g=2.;");
    }

    #[test]
    fn branches_and_overloads() {
        // Declared in both branches with different types: unknown type.
        keep("void f(float a){\n#ifdef A\nfloat x=a;\n#else\nint x=1;\n#endif\ngl_FragDepth=float(x);}");
        // An overloaded user function in the initializer is a user call.
        keep("float k(float v){return v;}vec2 k(vec2 v){return v;}void f(float a){float x=k(a);gl_FragDepth=x;}");
    }

    // Review (2026-11-29, type-pass review): hazards that are not writes of
    // a variable the initializer names.
    #[test]
    fn review_memory_synchronization_and_aliasing() {
        // Shared memory read moved across a barrier.
        keep("shared float s[4];void f(){float t=s[0];barrier();gl_FragDepth=t;}");
        keep("shared float s[4];void f(){float t=s[0];memoryBarrierShared();gl_FragDepth=t;}");
        // Image read moved across an image store.
        keep("layout(r32f)uniform image2D img;void f(){vec4 t=imageLoad(img,ivec2(0));imageStore(img,ivec2(0),vec4(1));gl_FragColor=t;}");
        // Two buffer blocks may alias the same memory.
        keep("buffer A{float x;}a;buffer B{float y;}b;void f(){float t=a.x;b.y=2.;gl_FragDepth=t;}");
        keep("buffer A{float x;};buffer B{float y;};void f(){float t=x;y=2.;gl_FragDepth=t;}");
        keep("buffer A{uint x;}a;buffer B{uint y;}b;void f(){uint t=a.x;atomicAdd(b.y,1u);gl_FragDepth=float(t);}");
    }

    #[test]
    fn review_derivatives_do_not_cross_calls() {
        // `d()` may discard: implicit derivatives after a non-uniform
        // discard are undefined.
        keep("void d(){if(gl_FragCoord.x>1.)discard;}void f(float v){float t=dFdx(v);d();gl_FragDepth=t;}");
        keep("void d(){if(gl_FragCoord.x>1.)discard;}void f(float v){float t=fwidth(v);d();gl_FragDepth=t;}");
        // Without a call in between it still inlines.
        assert_eq!(run("void f(float v){float t=dFdx(v);gl_FragDepth=t;}"), "void f(float v){gl_FragDepth=dFdx(v);}");
    }

    #[test]
    fn review_precision_qualifiers_block_inlining() {
        // `t` (default highp) holds a mediump product; inlined, `a*b+c` would
        // be evaluated entirely in mediump (glslang emits RelaxedPrecision
        // for it, also for desktop Vulkan GLSL).
        keep("void f(mediump float a,mediump float b){float t=a*b;mediump float c=a;gl_FragDepth=t+c;}");
        keep("#version 300 es\nprecision mediump float;out vec4 o;uniform highp float u;void main(){float t=u*u;o=vec4(t);}");
        keep("precision mediump float;uniform float u;void f(){float t=u*u;gl_FragDepth=t;}");
        let src = "#version 300 es\nprecision mediump float;out vec4 o;const float g=.1;uniform highp float h;void main(){o=vec4(h*g);}";
        assert_eq!(globals(src, &["g"]), print(&parse(src, &ParseOptions::default()).unwrap(), PrintStyle::Minified));
    }
}

