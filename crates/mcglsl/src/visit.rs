//! AST traversal: [`Visit`] (shared) and [`VisitMut`] (mutable) visitors.
//!
//! Override the `visit_*` methods you care about and call the matching
//! `walk_*` function to continue into children. Both traits are generated
//! from one template so they always cover the same nodes.
//!
//! Identifiers: [`Visit::visit_ident`] is called for *every* identifier node
//! (declarations, references, fields, macro names), with an [`IdentRole`]
//! telling which. Identifiers inside directive token lists (macro bodies,
//! `#if` conditions) are reported via [`Visit::visit_pp_token`], and raw
//! conditional branches via [`Visit::visit_raw_tokens`].

use crate::ast::*;
use crate::lexer::Token;

/// Why an identifier occurs where it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IdentRole {
    /// Variable declarator name (global, local, or loop condition).
    VarDecl,
    /// Function name in a prototype/definition.
    FunctionDecl,
    /// A function parameter declaration.
    ParamDecl,
    /// Struct type name in a struct specifier.
    StructDecl,
    /// Struct or block member name in its declaration.
    MemberDecl,
    /// Interface block name.
    BlockName,
    /// Interface block instance name.
    BlockInstance,
    /// User type name used as a type.
    TypeRef,
    /// Identifier expression.
    VarRef,
    /// Called function or user constructor name.
    CallRef,
    /// `.field` / swizzle.
    Field,
    /// `.method()` name (e.g. `length`).
    Method,
    /// `layout(name = ...)`.
    LayoutName,
    /// Name in `invariant x;` / `precise x;`.
    Redeclared,
    /// `#define NAME`, `#undef NAME`, `#ifdef NAME`, `#ifndef NAME`.
    MacroName,
    /// Function-like macro parameter.
    MacroParam,
    /// Type name in `subroutine(T)`.
    SubroutineType,
}

macro_rules! visitor {
    ($Trait:ident, $walk:ident, $($m:tt)?) => {
        /// Traversal hooks for visiting a shader AST in source order.
        pub trait $Trait {
            /// Visit a file-scope item and its descendants by default.
            fn visit_external_item(&mut self, it: & $($m)? ExternalItem) { $walk::external_item(self, it) }
            /// Visit a function definition and its signature and body by default.
            fn visit_function(&mut self, f: & $($m)? FunctionDefinition) { $walk::function(self, f) }
            /// Visit a macro-call-headed block and its body by default.
            fn visit_macro_block(&mut self, m: & $($m)? MacroBlock) { $walk::macro_block(self, m) }
            /// Visit a declaration and its descendants by default.
            fn visit_declaration(&mut self, d: & $($m)? Declaration) { $walk::declaration(self, d) }
            /// Visit a statement and its descendants by default.
            fn visit_stmt(&mut self, s: & $($m)? Stmt) { $walk::stmt(self, s) }
            /// Visit an expression and its descendants by default.
            fn visit_expr(&mut self, e: & $($m)? Expr) { $walk::expr(self, e) }
            /// Visit a type specifier and its descendants by default.
            fn visit_type_specifier(&mut self, t: & $($m)? TypeSpecifier) { $walk::type_specifier(self, t) }
            /// Visit a preprocessing directive and its tokens by default.
            fn visit_directive(&mut self, d: & $($m)? Directive) { $walk::directive(self, d) }
            /// Visit a conditional branch's opening directive and operands by default.
            fn visit_cond_kind(&mut self, k: & $($m)? CondKind) { $walk::cond_kind(self, k) }
            /// Visit an identifier in its grammatical role.
            fn visit_ident(&mut self, _i: & $($m)? Ident, _role: IdentRole) {}
            /// Visit a preprocessing token.
            fn visit_pp_token(&mut self, _t: & $($m)? PpToken) {}
            /// Visit the opaque token list of an unparsed branch.
            fn visit_raw_tokens(&mut self, _t: & $($m)? Vec<Token>) {}
            /// Called before/after the items of each conditional branch.
            fn enter_branch(&mut self) {}
            /// Leave a preprocessor branch after its contents are visited.
            fn leave_branch(&mut self) {}
            /// Called around blocks and other scopes (function bodies, loops).
            fn enter_scope(&mut self) {}
            /// Leave a lexical scope after its contents are visited.
            fn leave_scope(&mut self) {}
        }

        /// Default child traversal for the corresponding visitor hooks.
        pub mod $walk {
            use super::*;

            /// Visit file-scope items in order.
            pub fn items<V: $Trait + ?Sized>(v: &mut V, items: & $($m)? Vec<ExternalItem>) {
                for it in items { v.visit_external_item(it); }
            }

            /// Visit the condition and body of every branch of a conditional group.
            pub fn conditional<V: $Trait + ?Sized, T>(
                v: &mut V,
                c: & $($m)? Conditional<T>,
                mut f: impl FnMut(&mut V, & $($m)? T),
            ) {
                for b in & $($m)? c.branches {
                    v.visit_cond_kind(& $($m)? b.kind);
                    v.enter_branch();
                    match & $($m)? b.body {
                        BranchBody::Items(items) => crate::grow(|| for it in items { f(v, it) }),
                        BranchBody::Raw(toks) => v.visit_raw_tokens(toks),
                    }
                    v.leave_branch();
                }
            }

            /// Visit the operands of a conditional directive.
            pub fn cond_kind<V: $Trait + ?Sized>(v: &mut V, k: & $($m)? CondKind) {
                match k {
                    CondKind::If(t) | CondKind::Elif(t) => for t in t { v.visit_pp_token(t) },
                    CondKind::Ifdef(n) | CondKind::Ifndef(n) => v.visit_ident(n, IdentRole::MacroName),
                    CondKind::Else => {}
                }
            }

            /// Dispatch a file-scope item to its children or visitor hook.
            pub fn external_item<V: $Trait + ?Sized>(v: &mut V, it: & $($m)? ExternalItem) {
                match it {
                    ExternalItem::Directive(d) => v.visit_directive(d),
                    ExternalItem::Conditional(c) => conditional(v, c, |v, it| v.visit_external_item(it)),
                    ExternalItem::Declaration(d) => v.visit_declaration(d),
                    ExternalItem::Function(f) => v.visit_function(f),
                    ExternalItem::MacroBlock(m) => v.visit_macro_block(m),
                    ExternalItem::Empty(_) => {}
                }
            }

            /// Visit names and tokens referenced by a directive.
            pub fn directive<V: $Trait + ?Sized>(v: &mut V, d: & $($m)? Directive) {
                match & $($m)? d.kind {
                    DirectiveKind::Define { name, params, body } => {
                        v.visit_ident(name, IdentRole::MacroName);
                        if let Some(ps) = params { for p in ps { v.visit_ident(p, IdentRole::MacroParam) } }
                        for t in body { v.visit_pp_token(t) }
                    }
                    DirectiveKind::Undef { name } => v.visit_ident(name, IdentRole::MacroName),
                    DirectiveKind::ImportTokens { tokens, .. } | DirectiveKind::Line { tokens } => {
                        for t in tokens { v.visit_pp_token(t) }
                    }
                    _ => {}
                }
            }

            /// Visit a function's signature and body.
            pub fn function<V: $Trait + ?Sized>(v: &mut V, f: & $($m)? FunctionDefinition) {
                prototype_head(v, & $($m)? f.prototype);
                v.enter_scope();
                params(v, & $($m)? f.prototype.params);
                // The function body shares the parameter scope (GLSL spec 6.1.1).
                for s in & $($m)? f.body.stmts { v.visit_stmt(s) }
                v.leave_scope();
            }

            /// Visit a macro-call-headed block and its body.
            pub fn macro_block<V: $Trait + ?Sized>(v: &mut V, m: & $($m)? MacroBlock) {
                v.visit_ident(& $($m)? m.name, IdentRole::CallRef);
                for a in & $($m)? m.args { v.visit_expr(a) }
                v.enter_scope();
                for s in & $($m)? m.body.stmts { v.visit_stmt(s) }
                v.leave_scope();
            }

            fn prototype_head<V: $Trait + ?Sized>(v: &mut V, p: & $($m)? FunctionPrototype) {
                full_type(v, & $($m)? p.return_type);
                v.visit_ident(& $($m)? p.name, IdentRole::FunctionDecl);
            }

            fn params<V: $Trait + ?Sized>(v: &mut V, ps: & $($m)? Vec<Param>) {
                for p in ps {
                    qualifiers(v, & $($m)? p.qualifiers);
                    v.visit_type_specifier(& $($m)? p.ty);
                    if let Some(n) = & $($m)? p.name { v.visit_ident(n, IdentRole::ParamDecl) }
                    if let Some(a) = & $($m)? p.array { array(v, a) }
                }
            }

            /// Visit qualifier operands in source order.
            pub fn qualifiers<V: $Trait + ?Sized>(v: &mut V, qs: & $($m)? Vec<Qualifier>) {
                for q in qs {
                    match q {
                        Qualifier::Keyword(_) => {}
                        Qualifier::Layout(items, _) => for it in items {
                            v.visit_ident(& $($m)? it.name, IdentRole::LayoutName);
                            if let Some(e) = & $($m)? it.value { v.visit_expr(e) }
                        },
                        Qualifier::Subroutine(names) => if let Some(ns) = names {
                            for n in ns { v.visit_ident(n, IdentRole::SubroutineType) }
                        },
                    }
                }
            }

            /// Visit a qualified type.
            pub fn full_type<V: $Trait + ?Sized>(v: &mut V, t: & $($m)? FullType) {
                qualifiers(v, & $($m)? t.qualifiers);
                v.visit_type_specifier(& $($m)? t.ty);
            }

            /// Visit the underlying type and array dimensions.
            pub fn type_specifier<V: $Trait + ?Sized>(v: &mut V, t: & $($m)? TypeSpecifier) {
                match & $($m)? t.kind {
                    TypeKind::Builtin(_) => {}
                    TypeKind::Named(n) => v.visit_ident(n, IdentRole::TypeRef),
                    TypeKind::Struct(s) => {
                        if let Some(n) = & $($m)? s.name { v.visit_ident(n, IdentRole::StructDecl) }
                        members(v, & $($m)? s.members);
                    }
                }
                if let Some(a) = & $($m)? t.array { array(v, a) }
            }

            /// Visit the contents of a struct or interface block.
            pub fn members<V: $Trait + ?Sized>(v: &mut V, ms: & $($m)? Vec<MemberItem>) {
                for m in ms { member(v, m) }
            }

            fn member<V: $Trait + ?Sized>(v: &mut V, m: & $($m)? MemberItem) {
                match m {
                    MemberItem::Member(m) => {
                        full_type(v, & $($m)? m.ty);
                        for d in & $($m)? m.declarators {
                            v.visit_ident(& $($m)? d.name, IdentRole::MemberDecl);
                            if let Some(a) = & $($m)? d.array { array(v, a) }
                        }
                    }
                    MemberItem::Directive(d) => v.visit_directive(d),
                    MemberItem::Conditional(c) => conditional(v, c, |v, m| crate::grow(|| member(v, m))),
                }
            }

            /// Visit the expressions in sized array dimensions.
            pub fn array<V: $Trait + ?Sized>(v: &mut V, a: & $($m)? ArraySpec) {
                for d in & $($m)? a.dims { if let Some(e) = d { v.visit_expr(e) } }
            }

            /// Visit an expression or every entry in an initializer list.
            pub fn initializer<V: $Trait + ?Sized>(v: &mut V, i: & $($m)? Initializer) {
                match i {
                    Initializer::Expr(e) => v.visit_expr(e),
                    Initializer::List(items, _) => for it in items { crate::grow(|| initializer(v, it)) },
                }
            }

            /// Traverse the components of a declaration.
            pub fn declaration<V: $Trait + ?Sized>(v: &mut V, d: & $($m)? Declaration) {
                match & $($m)? d.kind {
                    DeclKind::Variables { ty, declarators } => {
                        full_type(v, ty);
                        for dc in declarators {
                            // The name is in scope inside its own initializer (GLSL spec 4.2.2).
                            v.visit_ident(& $($m)? dc.name, IdentRole::VarDecl);
                            if let Some(a) = & $($m)? dc.array { array(v, a) }
                            if let Some(i) = & $($m)? dc.init { initializer(v, i) }
                        }
                    }
                    DeclKind::Prototype(p) => {
                        prototype_head(v, p);
                        v.enter_scope();
                        params(v, & $($m)? p.params);
                        v.leave_scope();
                    }
                    DeclKind::Precision { ty, .. } => v.visit_type_specifier(ty),
                    DeclKind::Block { qualifiers: qs, name, members: ms, instance } => {
                        qualifiers(v, qs);
                        v.visit_ident(name, IdentRole::BlockName);
                        members(v, ms);
                        if let Some((n, a)) = instance {
                            v.visit_ident(n, IdentRole::BlockInstance);
                            if let Some(a) = a { array(v, a) }
                        }
                    }
                    DeclKind::QualifierOnly(qs) => qualifiers(v, qs),
                    DeclKind::Redeclare { qualifiers: qs, names } => {
                        qualifiers(v, qs);
                        for n in names { v.visit_ident(n, IdentRole::Redeclared) }
                    }
                }
            }

            /// Visit a block's statements within a lexical scope.
            pub fn block<V: $Trait + ?Sized>(v: &mut V, b: & $($m)? Block) {
                v.enter_scope();
                for s in & $($m)? b.stmts { v.visit_stmt(s) }
                v.leave_scope();
            }

            /// A sub-statement that forms its own scope (GLSL spec 6.1.1/6.3).
            fn scoped_stmt<V: $Trait + ?Sized>(v: &mut V, s: & $($m)? Stmt) {
                v.enter_scope();
                v.visit_stmt(s);
                v.leave_scope();
            }

            /// Traverse a loop condition.
            pub fn condition<V: $Trait + ?Sized>(v: &mut V, c: & $($m)? Condition) {
                match c {
                    Condition::Expr(e) => v.visit_expr(e),
                    Condition::Decl { ty, name, init } => {
                        full_type(v, ty);
                        v.visit_ident(name, IdentRole::VarDecl);
                        initializer(v, init);
                    }
                }
            }

            /// Traverse the components of a statement.
            pub fn stmt<V: $Trait + ?Sized>(v: &mut V, s: & $($m)? Stmt) {
                crate::grow(|| stmt_inner(v, s))
            }

            fn stmt_inner<V: $Trait + ?Sized>(v: &mut V, s: & $($m)? Stmt) {
                match & $($m)? s.kind {
                    StmtKind::Declaration(d) => v.visit_declaration(d),
                    StmtKind::Expr(e) | StmtKind::Case(e) => v.visit_expr(e),
                    StmtKind::Return(e) => if let Some(e) = e { v.visit_expr(e) },
                    StmtKind::Empty | StmtKind::Default | StmtKind::Break | StmtKind::Continue | StmtKind::Discard => {}
                    StmtKind::Block(b) => block(v, b),
                    StmtKind::If { cond, then, els } => {
                        v.visit_expr(cond);
                        scoped_stmt(v, then);
                        if let Some(e) = els { scoped_stmt(v, e) }
                    }
                    StmtKind::Switch { expr, body } => {
                        v.visit_expr(expr);
                        block(v, body);
                    }
                    StmtKind::While { cond, body } => {
                        v.enter_scope();
                        condition(v, cond);
                        scoped_stmt(v, body);
                        v.leave_scope();
                    }
                    StmtKind::DoWhile { body, cond } => {
                        scoped_stmt(v, body);
                        v.visit_expr(cond);
                    }
                    StmtKind::For { init, cond, step, body } => {
                        v.enter_scope();
                        v.visit_stmt(init);
                        if let Some(c) = cond { condition(v, c) }
                        if let Some(e) = step { v.visit_expr(e) }
                        scoped_stmt(v, body);
                        v.leave_scope();
                    }
                    StmtKind::Directive(d) => v.visit_directive(d),
                    StmtKind::Conditional(c) => conditional(v, c, |v, s| v.visit_stmt(s)),
                }
            }

            /// Traverse the components of an expression.
            pub fn expr<V: $Trait + ?Sized>(v: &mut V, e: & $($m)? Expr) {
                crate::grow(|| expr_inner(v, e))
            }

            fn expr_inner<V: $Trait + ?Sized>(v: &mut V, e: & $($m)? Expr) {
                match & $($m)? e.kind {
                    ExprKind::Ident(i) => v.visit_ident(i, IdentRole::VarRef),
                    ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Bool(_) => {}
                    ExprKind::Unary(_, x) | ExprKind::Postfix(_, x) => v.visit_expr(x),
                    ExprKind::Binary(_, a, b) | ExprKind::Assign(_, a, b) | ExprKind::Comma(a, b) | ExprKind::Index(a, b) => {
                        v.visit_expr(a);
                        v.visit_expr(b);
                    }
                    ExprKind::Ternary(a, b, c) => {
                        v.visit_expr(a);
                        v.visit_expr(b);
                        v.visit_expr(c);
                    }
                    ExprKind::Field(b, f) => {
                        v.visit_expr(b);
                        v.visit_ident(f, IdentRole::Field);
                    }
                    ExprKind::Call { callee, args } => {
                        match callee {
                            Callee::Name(n) => v.visit_ident(n, IdentRole::CallRef),
                            Callee::Type(t) => v.visit_type_specifier(t),
                            Callee::Method(b, m) => {
                                v.visit_expr(b);
                                v.visit_ident(m, IdentRole::Method);
                            }
                        }
                        for a in args { v.visit_expr(a) }
                    }
                }
            }
        }
    };
}

visitor!(Visit, walk, );
visitor!(VisitMut, walk_mut, mut);

/// Visit every directive (including those nested in conditionals, function
/// bodies and member lists). Raw branches are not entered.
pub fn for_each_directive<'a>(items: &'a [ExternalItem], f: &mut dyn FnMut(&'a Directive)) {
    fn ext<'a>(it: &'a ExternalItem, f: &mut dyn FnMut(&'a Directive)) {
        match it {
            ExternalItem::Directive(d) => f(d),
            ExternalItem::Conditional(c) => {
                for b in &c.branches {
                    if let BranchBody::Items(items) = &b.body {
                        for it in items {
                            ext(it, f);
                        }
                    }
                }
            }
            ExternalItem::Function(fun) => {
                for s in &fun.body.stmts {
                    stmt(s, f);
                }
            }
            ExternalItem::MacroBlock(m) => {
                for s in &m.body.stmts {
                    stmt(s, f);
                }
            }
            ExternalItem::Declaration(d) => decl(d, f),
            ExternalItem::Empty(_) => {}
        }
    }
    fn decl<'a>(d: &'a Declaration, f: &mut dyn FnMut(&'a Directive)) {
        match &d.kind {
            DeclKind::Block { members, .. } => mems(members, f),
            DeclKind::Variables { ty, .. } => {
                if let TypeKind::Struct(s) = &ty.ty.kind {
                    mems(&s.members, f)
                }
            }
            _ => {}
        }
    }
    fn mems<'a>(ms: &'a [MemberItem], f: &mut dyn FnMut(&'a Directive)) {
        for m in ms {
            match m {
                MemberItem::Directive(d) => f(d),
                MemberItem::Conditional(c) => {
                    for b in &c.branches {
                        if let BranchBody::Items(items) = &b.body {
                            mems(items, f);
                        }
                    }
                }
                MemberItem::Member(_) => {}
            }
        }
    }
    fn stmt<'a>(s: &'a Stmt, f: &mut dyn FnMut(&'a Directive)) {
        match &s.kind {
            StmtKind::Directive(d) => f(d),
            StmtKind::Conditional(c) => {
                for b in &c.branches {
                    if let BranchBody::Items(items) = &b.body {
                        for s in items {
                            stmt(s, f);
                        }
                    }
                }
            }
            StmtKind::Block(b) | StmtKind::Switch { body: b, .. } => {
                for s in &b.stmts {
                    stmt(s, f);
                }
            }
            StmtKind::If { then, els, .. } => {
                stmt(then, f);
                if let Some(e) = els {
                    stmt(e, f);
                }
            }
            StmtKind::While { body, .. } | StmtKind::DoWhile { body, .. } | StmtKind::For { body, .. } => stmt(body, f),
            StmtKind::Declaration(d) => decl(d, f),
            _ => {}
        }
    }
    for it in items {
        ext(it, f);
    }
}
