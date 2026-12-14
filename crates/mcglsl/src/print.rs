//! Shared AST emitter with pretty and minified styles.
//!
//! Both styles go through the same token emitter: tokens are appended with
//! [`crate::lexer::can_join`] deciding whether a separator is needed, so no
//! two tokens can ever merge (`a+ +b`, `a- -b`, `x/ *p`). The pretty style
//! adds optional spaces, newlines and indentation on top.
//!
//! Directives always start on a new line and end with a newline; outside
//! directives the minified style emits no newlines at all, except when the
//! source uses `__LINE__`, in which case newlines are inserted so that every
//! printed node stays on its original line (line-preserving mode).

use crate::ast::*;
use crate::diag::{LineIndex, Span};
use crate::lexer::{can_join, RawDirective, Tok, Token};
use crate::Shader;

/// Formatting style for a parsed shader.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PrintStyle {
    /// Readable, consistently indented GLSL (comments are not preserved).
    Pretty,
    /// Smallest structurally-equivalent spelling.
    #[default]
    Minified,
}

/// How numeric literals in code are spelled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum LiteralSpelling {
    /// The style's default: original spelling for [`PrintStyle::Pretty`],
    /// shortest equivalent spelling for [`PrintStyle::Minified`].
    #[default]
    Auto,
    /// Always the original spelling.
    Original,
    /// Always the shortest spelling with the same normalized value.
    Shortest,
}

/// Printer options beyond the style (see [`print_with`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PrintOptions {
    /// Formatting style.
    pub style: PrintStyle,
    /// Policy for choosing numeric literal spellings.
    pub literals: LiteralSpelling,
    /// Space between `#moj_import`/`#include` and the header name. Default:
    /// pretty style only (Minecraft's import regex and C-style preprocessors
    /// accept `#moj_import<x>`).
    pub import_space: bool,
}

impl From<PrintStyle> for PrintOptions {
    fn from(style: PrintStyle) -> Self {
        PrintOptions { style, literals: LiteralSpelling::Auto, import_space: style == PrintStyle::Pretty }
    }
}

/// Print a shader. Never modifies it and never validates it.
pub fn print(shader: &Shader, style: PrintStyle) -> String {
    print_with(shader, &style.into())
}

/// Minified printing with size guards, applied as layers on top of each
/// other (a later layer never changes an earlier decision, so adding a layer
/// can never make a file larger than before in either metric):
/// 1. shortest literal spellings, unless they make the output larger than
///    the original spellings in either metric of `cost`
///    ([`print_minified_layer1`]);
/// 2. imports without a space before the header name, unless that makes the
///    output larger in either metric.
///
/// `cost` returns `(raw, compressed)` bytes (e.g. libdeflate in the CLI; the
/// crate itself never compresses). Deterministic and idempotent for a
/// deterministic `cost`; every candidate has the same normalized AST.
/// See `docs/ARCHITECTURE.md` ("Size guards").
pub fn print_minified_with_cost(shader: &Shader, cost: &dyn Fn(&str) -> (u64, u64)) -> (String, LiteralSpelling) {
    let (base, lit) = literal_layer(shader, cost);
    let compact = print_with(shader, &PrintOptions { style: PrintStyle::Minified, literals: lit, import_space: false });
    if compact != base && no_worse(cost(&compact), cost(&base)) {
        (compact, lit)
    } else {
        (base, lit)
    }
}

/// Layer 1 of [`print_minified_with_cost`] (literal spelling guard, imports
/// spaced). Transformations are selected against this printer so that their
/// decisions do not depend on later printer layers.
pub fn print_minified_layer1(shader: &Shader, cost: &dyn Fn(&str) -> (u64, u64)) -> String {
    literal_layer(shader, cost).0
}

fn no_worse(a: (u64, u64), b: (u64, u64)) -> bool {
    a.0 <= b.0 && a.1 <= b.1
}

fn literal_layer(shader: &Shader, cost: &dyn Fn(&str) -> (u64, u64)) -> (String, LiteralSpelling) {
    let opts = |literals| PrintOptions { style: PrintStyle::Minified, literals, import_space: true };
    let short = print_with(shader, &opts(LiteralSpelling::Shortest));
    let orig = print_with(shader, &opts(LiteralSpelling::Original));
    if short == orig || no_worse(cost(&short), cost(&orig)) {
        (short, LiteralSpelling::Shortest)
    } else {
        (orig, LiteralSpelling::Original)
    }
}

/// [`print()`] with explicit [`PrintOptions`].
pub fn print_with(shader: &Shader, opts: &PrintOptions) -> String {
    let style = opts.style;
    let shortest = match opts.literals {
        LiteralSpelling::Auto => style == PrintStyle::Minified,
        LiteralSpelling::Original => false,
        LiteralSpelling::Shortest => true,
    };
    let mut p = Printer {
        out: String::new(),
        shortest,
        import_space: opts.import_space,
        style,
        indent: 0,
        last: None,
        line: 1,
        lines: if shader.uses_line_macro { Some(&shader.line_index) } else { None },
    };
    p.external_items(&shader.items);
    // Include files always end with a newline: Minecraft's import expander
    // appends text (e.g. `#line`) right after them. A minified stage that
    // does not end in a directive needs none.
    let stage_min = style == PrintStyle::Minified && matches!(shader.kind, crate::SourceKind::Stage(_));
    if !p.out.is_empty() && !p.out.ends_with('\n') && !stage_min {
        p.out.push('\n');
    }
    p.out
}

/// Minified text of one expression as an operand of `,` (shortest literal
/// spellings, except those guarded as macro arguments).
pub(crate) fn print_expr(e: &Expr) -> String {
    let mut p = Printer {
        out: String::new(),
        shortest: true,
        import_space: false,
        style: PrintStyle::Minified,
        indent: 0,
        last: None,
        line: 1,
        lines: None,
    };
    p.expr(e, prec::ASSIGN);
    p.out
}

struct Printer<'a> {
    out: String,
    shortest: bool,
    import_space: bool,
    style: PrintStyle,
    indent: usize,
    /// Last token on the current line, if not followed by a separator.
    last: Option<String>,
    line: u32,
    lines: Option<&'a LineIndex>,
}

const INDENT: &str = "    ";

impl Printer<'_> {
    fn pretty(&self) -> bool {
        self.style == PrintStyle::Pretty && self.lines.is_none()
    }

    fn tok(&mut self, t: &str) {
        if let Some(l) = &self.last {
            if !can_join(l, t) {
                self.out.push(' ');
            }
        }
        self.out.push_str(t);
        self.last = Some(t.to_string());
    }

    /// Optional space (pretty style only).
    fn sp(&mut self) {
        if self.pretty() {
            self.out.push(' ');
            self.last = None;
        }
    }

    /// Mandatory space.
    fn hard_sp(&mut self) {
        self.out.push(' ');
        self.last = None;
    }

    fn nl(&mut self) {
        self.out.push('\n');
        self.line += 1;
        self.last = None;
    }

    fn at_line_start(&self) -> bool {
        self.out.is_empty() || self.out.ends_with('\n')
    }

    fn catch_up(&mut self, span: Span) {
        if let Some(li) = self.lines {
            if span == Span::DUMMY {
                return;
            }
            let target = li.line_col(span.start).0;
            while self.line < target {
                self.nl();
            }
        }
    }

    /// Start a new logical line (pretty) — no-op in minified style.
    fn begin_line(&mut self, span: Span) {
        self.catch_up(span);
        if self.pretty() {
            if !self.at_line_start() {
                self.nl();
            }
            for _ in 0..self.indent {
                self.out.push_str(INDENT);
            }
        }
    }

    fn end_line(&mut self) {
        if self.pretty() {
            self.nl();
        }
    }

    // -- directives ---------------------------------------------------------

    fn directive_start(&mut self, span: Span, name: &str) {
        if !self.at_line_start() {
            self.nl();
        }
        self.catch_up(span);
        if self.pretty() {
            for _ in 0..self.indent {
                self.out.push_str(INDENT);
            }
        }
        self.out.push('#');
        self.out.push_str(name);
        self.last = Some(format!("#{name}"));
    }

    fn directive_end(&mut self) {
        self.nl();
    }

    /// A newline inside a directive must be spliced to keep the logical line.
    /// Retain the last token for separator checks across that splice.
    fn directive_token_line(&mut self, span: Span) {
        if let Some(index) = self.lines {
            let target = index.line_col(span.end.saturating_sub(1)).0;
            while self.line < target {
                self.out.push_str("\\\n");
                self.line += 1;
            }
        }
    }

    /// Directive tokens are printed with their original spelling. (Shortening
    /// numbers in macro bodies was measured and rejected: see docs/ARCHITECTURE.md.)
    fn pp_tokens(&mut self, toks: &[PpToken]) {
        for (i, t) in toks.iter().enumerate() {
            if i == 0 {
                self.hard_sp();
            } else if self.pretty() && t.ws_before {
                self.sp();
            }
            self.directive_token_line(t.span);
            self.tok(&t.text);
        }
    }

    fn directive(&mut self, d: &Directive) {
        match &d.kind {
            DirectiveKind::Version { number, profile } => {
                self.directive_start(d.span, "version");
                self.hard_sp();
                self.tok(number);
                if let Some(p) = profile {
                    self.hard_sp();
                    self.tok(p);
                }
            }
            DirectiveKind::Extension { name, behavior } => {
                self.directive_start(d.span, "extension");
                self.hard_sp();
                self.tok(name);
                self.sp();
                self.tok(":");
                self.sp();
                self.tok(behavior);
            }
            DirectiveKind::Define { name, params, body } => {
                self.directive_start(d.span, "define");
                self.hard_sp();
                self.tok(&name.name);
                if let Some(ps) = params {
                    self.tok("(");
                    for (i, p) in ps.iter().enumerate() {
                        if i > 0 {
                            self.tok(",");
                            self.sp();
                        }
                        self.tok(&p.name);
                    }
                    self.tok(")");
                }
                // Always separate the replacement list from the macro name
                // (required before `(` in object-like macros; kept for portability).
                self.pp_tokens(body);
            }
            DirectiveKind::Undef { name } => {
                self.directive_start(d.span, "undef");
                self.hard_sp();
                self.tok(&name.name);
            }
            DirectiveKind::Import { kind, angle, path } => {
                self.directive_start(d.span, import_name(*kind));
                // The header name needs no separator: Minecraft's import
                // regex is `#\h*moj_import\h*(<...>|"...")` (1.21.1-26.2)
                // and C-style preprocessors (Shaderc, 26.3) accept
                // `#include<x>`.
                if self.import_space {
                    self.hard_sp();
                }
                let (o, c) = if *angle { ("<", ">") } else { ("\"", "\"") };
                self.out.push_str(o);
                self.out.push_str(path);
                self.out.push_str(c);
                self.last = None;
            }
            DirectiveKind::ImportTokens { kind, tokens } => {
                self.directive_start(d.span, import_name(*kind));
                self.pp_tokens(tokens);
            }
            DirectiveKind::Line { tokens } => {
                self.directive_start(d.span, "line");
                self.pp_tokens(tokens);
            }
            DirectiveKind::Pragma { text } => self.text_directive(d.span, "pragma", text),
            DirectiveKind::Error { text } => self.text_directive(d.span, "error", text),
            DirectiveKind::Other { name, text } => self.text_directive(d.span, name, text),
        }
        self.directive_end();
    }

    fn text_directive(&mut self, span: Span, name: &str, text: &str) {
        self.directive_start(span, name);
        if !text.is_empty() {
            self.hard_sp();
            self.out.push_str(text);
        }
        self.last = None;
    }

    fn cond_directive(&mut self, kind: &CondKind, span: Span) {
        match kind {
            CondKind::If(t) => {
                self.directive_start(span, "if");
                self.pp_tokens(t);
            }
            CondKind::Elif(t) => {
                self.directive_start(span, "elif");
                self.pp_tokens(t);
            }
            CondKind::Ifdef(n) => {
                self.directive_start(span, "ifdef");
                self.hard_sp();
                self.tok(&n.name);
            }
            CondKind::Ifndef(n) => {
                self.directive_start(span, "ifndef");
                self.hard_sp();
                self.tok(&n.name);
            }
            CondKind::Else => self.directive_start(span, "else"),
        }
        self.directive_end();
    }

    fn conditional<T>(&mut self, c: &Conditional<T>, mut item: impl FnMut(&mut Self, &T)) {
        for b in &c.branches {
            self.cond_directive(&b.kind, b.span);
            match &b.body {
                BranchBody::Items(items) => {
                    for it in items {
                        item(self, it);
                    }
                }
                BranchBody::Raw(toks) => self.raw_tokens(toks),
            }
        }
        self.directive_start(c.endif_span, "endif");
        self.directive_end();
    }

    fn raw_tokens(&mut self, toks: &[Token]) {
        for t in toks {
            match &t.tok {
                Tok::Directive(d) => self.raw_directive(d),
                _ => {
                    if self.at_line_start() {
                        self.begin_line(t.span);
                    } else {
                        self.catch_up(t.span);
                        if self.pretty() && t.ws_before {
                            self.sp();
                        }
                    }
                    self.tok(t.text());
                    if matches!(t.tok, Tok::UnterminatedString(_)) { self.nl(); }
                }
            }
        }
    }

    fn raw_directive(&mut self, d: &RawDirective) {
        self.directive_start(d.span, &d.name);
        if let Some(h) = &d.header {
            self.hard_sp();
            let (o, c) = if h.angle { ("<", ">") } else { ("\"", "\"") };
            self.out.push_str(o);
            self.out.push_str(&h.path);
            self.out.push_str(c);
            self.last = None;
        }
        if matches!(d.name.as_str(), "error" | "pragma") {
            if !d.rest_text.is_empty() {
                self.hard_sp();
                self.out.push_str(&d.rest_text);
            }
        } else {
            for (i, t) in d.tokens.iter().enumerate() {
                if i == 0 || (d.name == "define" && i == 1 && t.ws_before) {
                    self.hard_sp();
                } else if self.pretty() && t.ws_before {
                    self.sp();
                }
                self.directive_token_line(t.span);
                self.tok(t.text());
            }
        }
        self.directive_end();
    }

    // -- external items -------------------------------------------------------

    fn external_items(&mut self, items: &[ExternalItem]) {
        let mut prev_fn = false;
        for (i, it) in items.iter().enumerate() {
            let is_fn = matches!(it, ExternalItem::Function(_) | ExternalItem::MacroBlock(_));
            if self.pretty() && i > 0 && (is_fn || prev_fn) && !self.out.ends_with("\n\n") {
                if !self.at_line_start() {
                    self.nl();
                }
                self.nl();
            }
            self.external_item(it);
            prev_fn = is_fn;
        }
    }

    fn external_item(&mut self, it: &ExternalItem) {
        match it {
            ExternalItem::Directive(d) => self.directive(d),
            ExternalItem::Conditional(c) => crate::grow(|| self.conditional(c, |p, it| p.external_item(it))),
            ExternalItem::Declaration(d) => {
                self.begin_line(d.span);
                self.declaration(d);
                self.end_line();
            }
            ExternalItem::Function(f) => {
                self.begin_line(f.span);
                self.prototype(&f.prototype);
                self.sp();
                self.block(&f.body);
                self.end_line();
            }
            ExternalItem::MacroBlock(m) => {
                self.begin_line(m.span);
                self.ident(&m.name);
                self.tok("(");
                for (i, a) in m.args.iter().enumerate() {
                    if i > 0 {
                        self.tok(",");
                        self.sp();
                    }
                    self.expr(a, prec::ASSIGN);
                }
                self.tok(")");
                self.sp();
                self.block(&m.body);
                self.end_line();
            }
            ExternalItem::Empty(sp) => {
                self.begin_line(*sp);
                self.tok(";");
                self.end_line();
            }
        }
    }

    // -- declarations ---------------------------------------------------------

    fn qualifiers(&mut self, qs: &[Qualifier]) {
        for q in qs {
            match q {
                Qualifier::Keyword(k) => self.tok(k),
                Qualifier::Layout(items, _) => {
                    self.tok("layout");
                    self.tok("(");
                    for (i, it) in items.iter().enumerate() {
                        if i > 0 {
                            self.tok(",");
                            self.sp();
                        }
                        self.ident(&it.name);
                        if let Some(v) = &it.value {
                            self.sp();
                            self.tok("=");
                            self.sp();
                            self.expr(v, prec::TERNARY);
                        }
                    }
                    self.tok(")");
                }
                Qualifier::Subroutine(names) => {
                    self.tok("subroutine");
                    if let Some(ns) = names {
                        self.tok("(");
                        for (i, n) in ns.iter().enumerate() {
                            if i > 0 {
                                self.tok(",");
                                self.sp();
                            }
                            self.ident(n);
                        }
                        self.tok(")");
                    }
                }
            }
            self.sp();
        }
    }

    fn full_type(&mut self, t: &FullType) {
        self.qualifiers(&t.qualifiers);
        self.type_spec(&t.ty);
    }

    fn type_spec(&mut self, t: &TypeSpecifier) {
        match &t.kind {
            TypeKind::Builtin(n) => self.tok(n),
            TypeKind::Named(n) => self.ident(n),
            TypeKind::Struct(s) => crate::grow(|| {
                self.tok("struct");
                if let Some(n) = &s.name {
                    self.sp();
                    self.ident(n);
                }
                self.sp();
                self.members(&s.members);
            }),
        }
        if let Some(a) = &t.array {
            self.array_spec(a);
        }
    }

    fn members(&mut self, ms: &[MemberItem]) {
        self.tok("{");
        self.end_line();
        self.indent += 1;
        for m in ms {
            self.member_item(m);
        }
        self.indent -= 1;
        self.begin_line(Span::DUMMY);
        self.tok("}");
    }

    fn member_item(&mut self, m: &MemberItem) {
        match m {
            MemberItem::Member(m) => {
                self.begin_line(m.span);
                self.full_type(&m.ty);
                self.sp();
                for (i, d) in m.declarators.iter().enumerate() {
                    if i > 0 {
                        self.tok(",");
                        self.sp();
                    }
                    self.ident(&d.name);
                    if let Some(a) = &d.array {
                        self.array_spec(a);
                    }
                }
                self.tok(";");
                self.end_line();
            }
            MemberItem::Directive(d) => self.directive(d),
            MemberItem::Conditional(c) => crate::grow(|| self.conditional(c, |p, m| p.member_item(m))),
        }
    }

    fn array_spec(&mut self, a: &ArraySpec) {
        for d in &a.dims {
            self.tok("[");
            if let Some(e) = d {
                self.expr(e, prec::TERNARY);
            }
            self.tok("]");
        }
    }

    fn declaration(&mut self, d: &Declaration) {
        match &d.kind {
            DeclKind::Variables { ty, declarators } => {
                self.full_type(ty);
                for (i, dc) in declarators.iter().enumerate() {
                    if i > 0 {
                        self.tok(",");
                    }
                    self.sp();
                    self.ident(&dc.name);
                    if let Some(a) = &dc.array {
                        self.array_spec(a);
                    }
                    if let Some(init) = &dc.init {
                        self.sp();
                        self.tok("=");
                        self.sp();
                        self.initializer(init);
                    }
                }
                self.tok(";");
            }
            DeclKind::Prototype(p) => {
                self.prototype(p);
                self.tok(";");
            }
            DeclKind::Precision { precision, ty } => {
                self.tok("precision");
                self.tok(precision);
                self.type_spec(ty);
                self.tok(";");
            }
            DeclKind::Block { qualifiers, name, members, instance } => {
                self.qualifiers(qualifiers);
                self.ident(name);
                self.sp();
                self.members(members);
                if let Some((n, a)) = instance {
                    self.sp();
                    self.ident(n);
                    if let Some(a) = a {
                        self.array_spec(a);
                    }
                }
                self.tok(";");
            }
            DeclKind::QualifierOnly(qs) => {
                self.qualifiers(qs);
                self.trim_trailing_space();
                self.tok(";");
            }
            DeclKind::Redeclare { qualifiers, names } => {
                self.qualifiers(qualifiers);
                for (i, n) in names.iter().enumerate() {
                    if i > 0 {
                        self.tok(",");
                        self.sp();
                    }
                    self.ident(n);
                }
                self.tok(";");
            }
        }
    }

    fn trim_trailing_space(&mut self) {
        if self.pretty() && self.out.ends_with(' ') {
            self.out.pop();
        }
    }

    fn initializer(&mut self, i: &Initializer) {
        match i {
            Initializer::Expr(e) => self.expr(e, prec::ASSIGN),
            Initializer::List(items, _) => {
                self.tok("{");
                for (k, it) in items.iter().enumerate() {
                    if k > 0 {
                        self.tok(",");
                        self.sp();
                    }
                    crate::grow(|| self.initializer(it));
                }
                self.tok("}");
            }
        }
    }

    fn prototype(&mut self, p: &FunctionPrototype) {
        self.full_type(&p.return_type);
        self.sp();
        self.ident(&p.name);
        self.tok("(");
        for (i, prm) in p.params.iter().enumerate() {
            if i > 0 {
                self.tok(",");
                self.sp();
            }
            self.qualifiers(&prm.qualifiers);
            self.type_spec(&prm.ty);
            if let Some(n) = &prm.name {
                self.sp();
                self.ident(n);
                if let Some(a) = &prm.array {
                    self.array_spec(a);
                }
            }
        }
        self.tok(")");
    }

    // -- statements -----------------------------------------------------------

    fn block(&mut self, b: &Block) {
        self.tok("{");
        self.end_line();
        self.indent += 1;
        for s in &b.stmts {
            self.stmt(s);
        }
        self.indent -= 1;
        self.begin_line(Span::DUMMY);
        self.tok("}");
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Directive(d) => self.directive(d),
            StmtKind::Conditional(c) => crate::grow(|| self.conditional(c, |p, s| p.stmt(s))),
            _ => {
                self.begin_line(s.span);
                self.stmt_inline(s);
                self.end_line();
            }
        }
    }

    /// A statement that ends with an `if` lacking `else` would capture a
    /// following `else`.
    fn is_open_if(s: &Stmt) -> bool {
        match &s.kind {
            StmtKind::If { els: None, .. } => true,
            StmtKind::If { els: Some(e), .. } => Self::is_open_if(e),
            StmtKind::While { body, .. } | StmtKind::For { body, .. } => Self::is_open_if(body),
            _ => false,
        }
    }

    /// Body of `if`/`while`/`for`/`do` (after the header).
    fn body(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Block(b) => {
                self.sp();
                self.block(b);
            }
            StmtKind::Directive(_) | StmtKind::Conditional(_) => {
                // Cannot occur in parsed input (directives only appear in lists).
                self.tok("{");
                self.stmt(s);
                self.tok("}");
            }
            _ => {
                if self.pretty() {
                    self.indent += 1;
                    self.nl();
                    self.begin_line(s.span);
                    self.stmt_inline(s);
                    self.indent -= 1;
                } else {
                    self.catch_up(s.span);
                    self.stmt_inline(s);
                }
            }
        }
    }

    fn stmt_inline(&mut self, s: &Stmt) {
        crate::grow(|| self.stmt_inline_inner(s))
    }

    fn stmt_inline_inner(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Declaration(d) => self.declaration(d),
            StmtKind::Expr(e) => {
                self.expr(e, prec::COMMA);
                self.tok(";");
            }
            StmtKind::Empty => self.tok(";"),
            StmtKind::Block(b) => self.block(b),
            StmtKind::If { cond, then, els } => {
                self.tok("if");
                self.sp();
                self.tok("(");
                self.expr(cond, prec::COMMA);
                self.tok(")");
                let wrap = els.is_some() && Self::is_open_if(then);
                if wrap {
                    self.sp();
                    self.tok("{");
                    self.indent += 1;
                    self.stmt(then);
                    self.indent -= 1;
                    self.begin_line(Span::DUMMY);
                    self.tok("}");
                } else {
                    self.body(then);
                }
                if let Some(e) = els {
                    if self.pretty() {
                        if matches!(then.kind, StmtKind::Block(_)) || wrap {
                            self.sp();
                        } else {
                            self.begin_line(Span::DUMMY);
                        }
                    }
                    self.tok("else");
                    if matches!(e.kind, StmtKind::If { .. }) {
                        self.sp();
                        if !self.pretty() {
                            self.catch_up(e.span);
                        }
                        self.stmt_inline(e);
                    } else {
                        self.body(e);
                    }
                }
            }
            StmtKind::Switch { expr, body } => {
                self.tok("switch");
                self.sp();
                self.tok("(");
                self.expr(expr, prec::COMMA);
                self.tok(")");
                self.sp();
                self.tok("{");
                self.end_line();
                for s in &body.stmts {
                    let is_label = matches!(s.kind, StmtKind::Case(_) | StmtKind::Default);
                    if !is_label {
                        self.indent += 1;
                    }
                    self.stmt(s);
                    if !is_label {
                        self.indent -= 1;
                    }
                }
                self.begin_line(Span::DUMMY);
                self.tok("}");
            }
            StmtKind::Case(e) => {
                self.tok("case");
                self.sp();
                self.expr(e, prec::COMMA);
                self.tok(":");
            }
            StmtKind::Default => {
                self.tok("default");
                self.tok(":");
            }
            StmtKind::While { cond, body } => {
                self.tok("while");
                self.sp();
                self.tok("(");
                self.condition(cond);
                self.tok(")");
                self.body(body);
            }
            StmtKind::DoWhile { body, cond } => {
                self.tok("do");
                self.body(body);
                if self.pretty() {
                    if matches!(body.kind, StmtKind::Block(_)) {
                        self.sp();
                    } else {
                        self.begin_line(Span::DUMMY);
                    }
                }
                self.tok("while");
                self.sp();
                self.tok("(");
                self.expr(cond, prec::COMMA);
                self.tok(")");
                self.tok(";");
            }
            StmtKind::For { init, cond, step, body } => {
                self.tok("for");
                self.sp();
                self.tok("(");
                self.stmt_inline(init);
                if let Some(c) = cond {
                    self.sp();
                    self.condition(c);
                }
                self.tok(";");
                if let Some(s) = step {
                    self.sp();
                    self.expr(s, prec::COMMA);
                }
                self.tok(")");
                self.body(body);
            }
            StmtKind::Break => {
                self.tok("break");
                self.tok(";");
            }
            StmtKind::Continue => {
                self.tok("continue");
                self.tok(";");
            }
            StmtKind::Discard => {
                self.tok("discard");
                self.tok(";");
            }
            StmtKind::Return(e) => {
                self.tok("return");
                if let Some(e) = e {
                    self.sp();
                    self.expr(e, prec::COMMA);
                }
                self.tok(";");
            }
            StmtKind::Directive(_) | StmtKind::Conditional(_) => self.stmt(s),
        }
    }

    fn condition(&mut self, c: &Condition) {
        match c {
            Condition::Expr(e) => self.expr(e, prec::COMMA),
            Condition::Decl { ty, name, init } => {
                self.full_type(ty);
                self.sp();
                self.ident(name);
                self.sp();
                self.tok("=");
                self.sp();
                self.initializer(init);
            }
        }
    }

    // -- expressions ----------------------------------------------------------

    fn ident(&mut self, i: &Ident) {
        self.catch_up(i.span);
        self.tok(&i.name);
    }

    fn expr(&mut self, e: &Expr, min: u8) {
        crate::grow(|| self.expr_inner(e, min))
    }

    fn expr_inner(&mut self, e: &Expr, min: u8) {
        let parens = e.grouping.max(usize::from(e.precedence() < min));
        for _ in 0..parens {
            self.tok("(");
        }
        match &e.kind {
            ExprKind::Ident(i) => self.ident(i),
            ExprKind::Int(i) => {
                let s = if self.shortest && !e.macro_argument { i.shortest() } else { i.text.clone() };
                self.tok(&s);
            }
            ExprKind::Float(f) => {
                let s = if self.shortest && !e.macro_argument { f.shortest() } else { f.text.clone() };
                self.tok(&s);
            }
            ExprKind::Bool(b) => self.tok(if *b { "true" } else { "false" }),
            ExprKind::Unary(op, x) => {
                self.tok(op.as_str());
                self.expr(x, prec::UNARY);
            }
            ExprKind::Postfix(op, x) => {
                self.expr(x, prec::POSTFIX);
                self.tok(op.as_str());
            }
            ExprKind::Binary(op, l, r) => {
                let p = op.precedence();
                self.expr(l, p);
                self.sp();
                self.tok(op.as_str());
                self.sp();
                self.expr(r, p + 1);
            }
            ExprKind::Assign(op, l, r) => {
                self.expr(l, prec::UNARY);
                self.sp();
                self.tok(op.as_str());
                self.sp();
                self.expr(r, prec::ASSIGN);
            }
            ExprKind::Ternary(c, a, b) => {
                self.expr(c, prec::LOGICAL_OR);
                self.sp();
                self.tok("?");
                self.sp();
                self.expr(a, prec::COMMA);
                self.sp();
                self.tok(":");
                self.sp();
                self.expr(b, prec::ASSIGN);
            }
            ExprKind::Comma(a, b) => {
                self.expr(a, prec::COMMA);
                self.tok(",");
                self.sp();
                self.expr(b, prec::ASSIGN);
            }
            ExprKind::Index(b, i) => {
                self.expr(b, prec::POSTFIX);
                self.tok("[");
                self.expr(i, prec::COMMA);
                self.tok("]");
            }
            ExprKind::Field(b, f) => {
                self.expr(b, prec::POSTFIX);
                self.tok(".");
                self.ident(f);
            }
            ExprKind::Call { callee, args } => {
                match callee {
                    Callee::Name(n) => self.ident(n),
                    Callee::Type(t) => self.type_spec(t),
                    Callee::Method(b, m) => {
                        self.expr(b, prec::POSTFIX);
                        self.tok(".");
                        self.ident(m);
                    }
                }
                self.tok("(");
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        self.tok(",");
                        self.sp();
                    }
                    self.expr(a, prec::ASSIGN);
                }
                // A macro replacement containing __LINE__ observes the line
                // on which its argument list finishes.
                self.catch_up(Span { start: e.span.end.saturating_sub(1), end: e.span.end });
                self.tok(")");
            }
        }
        for _ in 0..parens {
            self.tok(")");
        }
    }
}

fn import_name(k: ImportKind) -> &'static str {
    match k {
        ImportKind::MojImport => "moj_import",
        ImportKind::Include => "include",
    }
}
