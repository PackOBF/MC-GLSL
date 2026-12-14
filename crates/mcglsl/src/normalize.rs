//! Canonical, span-free dump of the AST used for structural comparison.
//!
//! `normalize(parse(a)) == normalize(parse(b))` is the equivalence check for
//! lossless printing. The dump removes exactly:
//! * spans and node ids,
//! * the original spelling of numeric literals (replaced by their type and
//!   exact value, see [`crate::literal`]),
//! * whitespace information of directive tokens (`ws_before`), which has no
//!   effect after the macro name / parameter list has been parsed.
//!
//! Everything else (all preprocessor branches, directive tokens, macro bodies,
//! qualifier order, declarations, statement structure, operators) is kept.

use std::fmt::Write;

use crate::ast::*;
use crate::lexer::{Tok, Token};
use crate::Shader;

/// Canonical text form of a shader's AST (one top-level item per line,
/// statements indented).
pub fn normalize(shader: &Shader) -> String {
    let mut d = Dumper { out: String::new(), depth: 0 };
    for it in &shader.items {
        d.external(it);
    }
    d.out
}

struct Dumper {
    out: String,
    depth: usize,
}

impl Dumper {
    fn line(&mut self) {
        self.out.push('\n');
        for _ in 0..self.depth {
            self.out.push_str("  ");
        }
    }

    fn w(&mut self, s: &str) {
        self.out.push_str(s);
    }

    fn pp(&mut self, toks: &[PpToken]) {
        self.w("[");
        for (i, t) in toks.iter().enumerate() {
            if i > 0 {
                self.w(" ");
            }
            let _ = write!(self.out, "{:?}", t.text);
        }
        self.w("]");
    }

    fn raw(&mut self, toks: &[Token]) {
        self.w("(raw");
        for t in toks {
            self.w(" ");
            match &t.tok {
                Tok::Directive(d) => {
                    let _ = write!(self.out, "(#{} {:?}", d.name, d.header.as_ref().map(|h| (h.angle, &h.path)));
                    if matches!(d.name.as_str(), "error" | "pragma") {
                        let _ = write!(self.out, " {:?}", d.rest_text);
                    } else {
                        for (i, t) in d.tokens.iter().enumerate() {
                            // keep the only meaningful whitespace: `#define F (x)` vs `F(x)`
                            let ws = d.name == "define" && i == 1 && t.ws_before;
                            let _ = write!(self.out, " {}{:?}", if ws { "_" } else { "" }, t.text());
                        }
                    }
                    self.w(")");
                }
                _ => {
                    let _ = write!(self.out, "{:?}", t.text());
                }
            }
        }
        self.w(")");
    }

    fn directive(&mut self, d: &Directive) {
        match &d.kind {
            DirectiveKind::Version { number, profile } => {
                let _ = write!(self.out, "(#version {number} {profile:?})");
            }
            DirectiveKind::Extension { name, behavior } => {
                let _ = write!(self.out, "(#extension {name} {behavior})");
            }
            DirectiveKind::Define { name, params, body } => {
                let _ = write!(self.out, "(#define {}", name.name);
                if let Some(ps) = params {
                    self.w(" (");
                    for (i, p) in ps.iter().enumerate() {
                        if i > 0 {
                            self.w(" ");
                        }
                        self.w(&p.name);
                    }
                    self.w(")");
                }
                self.w(" ");
                self.pp(body);
                self.w(")");
            }
            DirectiveKind::Undef { name } => {
                let _ = write!(self.out, "(#undef {})", name.name);
            }
            DirectiveKind::Import { kind, angle, path } => {
                let _ = write!(self.out, "(#import {kind:?} {} {path:?})", if *angle { "<>" } else { "\"\"" });
            }
            DirectiveKind::ImportTokens { kind, tokens } => {
                let _ = write!(self.out, "(#import-tokens {kind:?} ");
                self.pp(tokens);
                self.w(")");
            }
            DirectiveKind::Line { tokens } => {
                self.w("(#line ");
                self.pp(tokens);
                self.w(")");
            }
            DirectiveKind::Pragma { text } => {
                let _ = write!(self.out, "(#pragma {text:?})");
            }
            DirectiveKind::Error { text } => {
                let _ = write!(self.out, "(#error {text:?})");
            }
            DirectiveKind::Other { name, text } => {
                let _ = write!(self.out, "(#{name} {text:?})");
            }
        }
    }

    fn conditional<T>(&mut self, c: &Conditional<T>, f: impl FnMut(&mut Self, &T)) {
        crate::grow(|| self.conditional_inner(c, f))
    }

    fn conditional_inner<T>(&mut self, c: &Conditional<T>, mut f: impl FnMut(&mut Self, &T)) {
        self.w("(#cond");
        self.depth += 1;
        for b in &c.branches {
            self.line();
            match &b.kind {
                CondKind::If(t) => {
                    self.w("(#if ");
                    self.pp(t);
                }
                CondKind::Elif(t) => {
                    self.w("(#elif ");
                    self.pp(t);
                }
                CondKind::Ifdef(n) => {
                    let _ = write!(self.out, "(#ifdef {}", n.name);
                }
                CondKind::Ifndef(n) => {
                    let _ = write!(self.out, "(#ifndef {}", n.name);
                }
                CondKind::Else => self.w("(#else"),
            }
            self.depth += 1;
            match &b.body {
                BranchBody::Items(items) => {
                    for it in items {
                        self.line();
                        f(self, it);
                    }
                }
                BranchBody::Raw(toks) => {
                    self.line();
                    self.raw(toks);
                }
            }
            self.depth -= 1;
            self.w(")");
        }
        self.depth -= 1;
        self.w(")");
    }

    fn external(&mut self, it: &ExternalItem) {
        match it {
            ExternalItem::Directive(d) => self.directive(d),
            ExternalItem::Conditional(c) => self.conditional(c, |s, it| s.external(it)),
            ExternalItem::Declaration(d) => self.decl(d),
            ExternalItem::Function(f) => {
                self.w("(function ");
                self.proto(&f.prototype);
                self.w(" ");
                self.block(&f.body);
                self.w(")");
            }
            ExternalItem::MacroBlock(m) => {
                self.w("(macro-block ");
                self.w(&m.name.name);
                self.w(" (");
                for (i, a) in m.args.iter().enumerate() {
                    if i > 0 {
                        self.w(" ");
                    }
                    self.expr(a);
                }
                self.w(") ");
                self.block(&m.body);
                self.w(")");
            }
            ExternalItem::Empty(_) => self.w("(empty)"),
        }
        if self.depth == 0 {
            self.out.push('\n');
        }
    }

    fn quals(&mut self, qs: &[Qualifier]) {
        self.w("(q");
        for q in qs {
            self.w(" ");
            match q {
                Qualifier::Keyword(k) => self.w(k),
                Qualifier::Layout(items, _) => {
                    self.w("(layout");
                    for it in items {
                        let _ = write!(self.out, " ({}", it.name.name);
                        if let Some(v) = &it.value {
                            self.w(" ");
                            self.expr(v);
                        }
                        self.w(")");
                    }
                    self.w(")");
                }
                Qualifier::Subroutine(names) => {
                    self.w("(subroutine");
                    if let Some(ns) = names {
                        for n in ns {
                            let _ = write!(self.out, " {}", n.name);
                        }
                    } else {
                        self.w(" -");
                    }
                    self.w(")");
                }
            }
        }
        self.w(")");
    }

    fn full_type(&mut self, t: &FullType) {
        self.w("(type ");
        self.quals(&t.qualifiers);
        self.w(" ");
        self.ty(&t.ty);
        self.w(")");
    }

    fn ty(&mut self, t: &TypeSpecifier) {
        match &t.kind {
            TypeKind::Builtin(n) => self.w(n),
            TypeKind::Named(n) => {
                let _ = write!(self.out, "(named {})", n.name);
            }
            TypeKind::Struct(s) => crate::grow(|| {
                let _ = write!(self.out, "(struct {}", s.name.as_ref().map_or("-", |n| &n.name));
                self.members(&s.members);
                self.w(")");
            }),
        }
        if let Some(a) = &t.array {
            self.array(a);
        }
    }

    fn members(&mut self, ms: &[MemberItem]) {
        self.depth += 1;
        for m in ms {
            self.line();
            self.member(m);
        }
        self.depth -= 1;
    }

    fn member(&mut self, m: &MemberItem) {
        match m {
            MemberItem::Member(m) => {
                self.w("(member ");
                self.full_type(&m.ty);
                for d in &m.declarators {
                    let _ = write!(self.out, " ({}", d.name.name);
                    if let Some(a) = &d.array {
                        self.array(a);
                    }
                    self.w(")");
                }
                self.w(")");
            }
            MemberItem::Directive(d) => self.directive(d),
            MemberItem::Conditional(c) => self.conditional(c, |s, m| s.member(m)),
        }
    }

    fn array(&mut self, a: &ArraySpec) {
        self.w("[");
        for (i, d) in a.dims.iter().enumerate() {
            if i > 0 {
                self.w(" ");
            }
            match d {
                Some(e) => self.expr(e),
                None => self.w("_"),
            }
        }
        self.w("]");
    }

    fn decl(&mut self, d: &Declaration) {
        match &d.kind {
            DeclKind::Variables { ty, declarators } => {
                self.w("(vars ");
                self.full_type(ty);
                for dc in declarators {
                    let _ = write!(self.out, " ({}", dc.name.name);
                    if let Some(a) = &dc.array {
                        self.array(a);
                    }
                    if let Some(i) = &dc.init {
                        self.w(" = ");
                        self.init(i);
                    }
                    self.w(")");
                }
                self.w(")");
            }
            DeclKind::Prototype(p) => {
                self.w("(prototype ");
                self.proto(p);
                self.w(")");
            }
            DeclKind::Precision { precision, ty } => {
                let _ = write!(self.out, "(precision {precision} ");
                self.ty(ty);
                self.w(")");
            }
            DeclKind::Block { qualifiers, name, members, instance } => {
                self.w("(block ");
                self.quals(qualifiers);
                let _ = write!(self.out, " {}", name.name);
                self.members(members);
                if let Some((n, a)) = instance {
                    let _ = write!(self.out, " (instance {}", n.name);
                    if let Some(a) = a {
                        self.array(a);
                    }
                    self.w(")");
                }
                self.w(")");
            }
            DeclKind::QualifierOnly(q) => {
                self.w("(qualifier-only ");
                self.quals(q);
                self.w(")");
            }
            DeclKind::Redeclare { qualifiers, names } => {
                self.w("(redeclare ");
                self.quals(qualifiers);
                for n in names {
                    let _ = write!(self.out, " {}", n.name);
                }
                self.w(")");
            }
        }
    }

    fn init(&mut self, i: &Initializer) {
        match i {
            Initializer::Expr(e) => self.expr(e),
            Initializer::List(items, _) => {
                self.w("{");
                for (k, it) in items.iter().enumerate() {
                    if k > 0 {
                        self.w(" ");
                    }
                    crate::grow(|| self.init(it));
                }
                self.w("}");
            }
        }
    }

    fn proto(&mut self, p: &FunctionPrototype) {
        self.w("(proto ");
        self.full_type(&p.return_type);
        let _ = write!(self.out, " {} (params", p.name.name);
        for prm in &p.params {
            self.w(" (param ");
            self.quals(&prm.qualifiers);
            self.w(" ");
            self.ty(&prm.ty);
            if let Some(n) = &prm.name {
                let _ = write!(self.out, " {}", n.name);
            }
            if let Some(a) = &prm.array {
                self.array(a);
            }
            self.w(")");
        }
        self.w("))");
    }

    fn block(&mut self, b: &Block) {
        self.w("(block");
        self.depth += 1;
        for s in &b.stmts {
            self.line();
            self.stmt(s);
        }
        self.depth -= 1;
        self.w(")");
    }

    fn stmt(&mut self, s: &Stmt) {
        crate::grow(|| self.stmt_inner(s))
    }

    fn stmt_inner(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Declaration(d) => self.decl(d),
            StmtKind::Expr(e) => {
                self.w("(expr ");
                self.expr(e);
                self.w(")");
            }
            StmtKind::Empty => self.w("(empty)"),
            StmtKind::Block(b) => self.block(b),
            StmtKind::If { cond, then, els } => {
                self.w("(if ");
                self.expr(cond);
                self.depth += 1;
                self.line();
                self.stmt(then);
                if let Some(e) = els {
                    self.line();
                    self.w("else ");
                    self.stmt(e);
                }
                self.depth -= 1;
                self.w(")");
            }
            StmtKind::Switch { expr, body } => {
                self.w("(switch ");
                self.expr(expr);
                self.w(" ");
                self.block(body);
                self.w(")");
            }
            StmtKind::Case(e) => {
                self.w("(case ");
                self.expr(e);
                self.w(")");
            }
            StmtKind::Default => self.w("(default)"),
            StmtKind::While { cond, body } => {
                self.w("(while ");
                self.cond(cond);
                self.w(" ");
                self.stmt(body);
                self.w(")");
            }
            StmtKind::DoWhile { body, cond } => {
                self.w("(do ");
                self.stmt(body);
                self.w(" ");
                self.expr(cond);
                self.w(")");
            }
            StmtKind::For { init, cond, step, body } => {
                self.w("(for ");
                self.stmt(init);
                self.w(" ");
                match cond {
                    Some(c) => self.cond(c),
                    None => self.w("-"),
                }
                self.w(" ");
                match step {
                    Some(e) => self.expr(e),
                    None => self.w("-"),
                }
                self.w(" ");
                self.stmt(body);
                self.w(")");
            }
            StmtKind::Break => self.w("(break)"),
            StmtKind::Continue => self.w("(continue)"),
            StmtKind::Discard => self.w("(discard)"),
            StmtKind::Return(e) => {
                self.w("(return");
                if let Some(e) = e {
                    self.w(" ");
                    self.expr(e);
                }
                self.w(")");
            }
            StmtKind::Directive(d) => self.directive(d),
            StmtKind::Conditional(c) => self.conditional(c, |s, st| s.stmt(st)),
        }
    }

    fn cond(&mut self, c: &Condition) {
        match c {
            Condition::Expr(e) => self.expr(e),
            Condition::Decl { ty, name, init } => {
                self.w("(cond-decl ");
                self.full_type(ty);
                let _ = write!(self.out, " {} ", name.name);
                self.init(init);
                self.w(")");
            }
        }
    }

    fn expr(&mut self, e: &Expr) {
        crate::grow(|| {
            for _ in 0..e.grouping { self.w("(pp-group "); }
            self.expr_inner(e);
            for _ in 0..e.grouping { self.w(")"); }
        })
    }

    fn expr_inner(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Ident(i) => self.w(&i.name),
            ExprKind::Int(i) => {
                let _ = write!(self.out, "(int {})", if e.macro_argument { i.text.clone() } else { i.key() });
            }
            ExprKind::Float(f) => {
                let _ = write!(self.out, "(float {})", if e.macro_argument { f.text.clone() } else { f.key() });
            }
            ExprKind::Bool(b) => self.w(if *b { "true" } else { "false" }),
            ExprKind::Unary(op, x) => {
                let _ = write!(self.out, "({} ", op.as_str());
                self.expr(x);
                self.w(")");
            }
            ExprKind::Postfix(op, x) => {
                self.w("(post");
                self.w(op.as_str());
                self.w(" ");
                self.expr(x);
                self.w(")");
            }
            ExprKind::Binary(op, l, r) => {
                let _ = write!(self.out, "({} ", op.as_str());
                self.expr(l);
                self.w(" ");
                self.expr(r);
                self.w(")");
            }
            ExprKind::Assign(op, l, r) => {
                let _ = write!(self.out, "({} ", op.as_str());
                self.expr(l);
                self.w(" ");
                self.expr(r);
                self.w(")");
            }
            ExprKind::Ternary(c, a, b) => {
                self.w("(? ");
                self.expr(c);
                self.w(" ");
                self.expr(a);
                self.w(" ");
                self.expr(b);
                self.w(")");
            }
            ExprKind::Comma(a, b) => {
                self.w("(, ");
                self.expr(a);
                self.w(" ");
                self.expr(b);
                self.w(")");
            }
            ExprKind::Index(b, i) => {
                self.w("([] ");
                self.expr(b);
                self.w(" ");
                self.expr(i);
                self.w(")");
            }
            ExprKind::Field(b, f) => {
                self.w("(. ");
                self.expr(b);
                let _ = write!(self.out, " {})", f.name);
            }
            ExprKind::Call { callee, args } => {
                self.w("(call ");
                match callee {
                    Callee::Name(n) => self.w(&n.name),
                    Callee::Type(t) => {
                        self.w("(type ");
                        self.ty(t);
                        self.w(")");
                    }
                    Callee::Method(b, m) => {
                        self.w("(method ");
                        self.expr(b);
                        let _ = write!(self.out, " {})", m.name);
                    }
                }
                for a in args {
                    self.w(" ");
                    self.expr(a);
                }
                self.w(")");
            }
        }
    }
}
