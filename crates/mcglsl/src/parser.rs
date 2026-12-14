//! Recursive-descent GLSL parser.
//!
//! Context-sensitive disambiguation (declaration vs. expression statement)
//! is done syntactically with bounded lookahead, so the parser does not need
//! a symbol table and accepts unexpanded object-like macros used as types:
//! a statement that starts with `WORD WORD`, `WORD [..] WORD` or a type
//! keyword (not followed by `(`) is a declaration.

use std::collections::HashSet;

use crate::ast::*;
use crate::diag::{Category, Diagnostic, Span};
use crate::keywords::{self, is_type_keyword};
use crate::lexer::{RawDirective, Tok, Token};
use crate::literal::{classify, Number};

const MAX_DEPTH: u32 = 1000;
/// Maximum length of a left-associative operator chain (`a+b+c+...`), which
/// becomes tree depth for printers and visitors.
const MAX_CHAIN: usize = 4000;
const MAX_ERRORS: usize = 50;

pub(crate) struct ParseOutput {
    pub items: Vec<ExternalItem>,
    pub diagnostics: Vec<Diagnostic>,
    pub next_id: u32,
}

pub(crate) struct PErr;
type PResult<T> = Result<T, PErr>;

pub(crate) struct Parser {
    toks: Vec<Token>,
    pos: usize,
    version: u32,
    next_id: u32,
    diags: Vec<Diagnostic>,
    struct_names: HashSet<String>,
    macro_names: HashSet<String>,
    has_imports: bool,
    is_include: bool,
    macro_argument: bool,
    depth: u32,
    prev_end: u32,
    eof: Span,
}

fn span_diag(mut d: Diagnostic, sp: Span) -> Diagnostic {
    d.location = Some(crate::diag::Location { path: None, span: sp, line: 0, column: 0, end_line: 0, end_column: 0 });
    d
}

enum ListEnd {
    Eof,
    Brace,
}

/// Items that can appear in a list interleaved with directives and conditionals.
trait ListItem: Sized {
    const END: ListEnd;
    fn parse_one(p: &mut Parser) -> PResult<Self>;
    fn directive(d: Directive) -> Self;
    fn conditional(c: Conditional<Self>) -> Self;
}

impl ListItem for ExternalItem {
    const END: ListEnd = ListEnd::Eof;
    fn parse_one(p: &mut Parser) -> PResult<Self> {
        p.external_item()
    }
    fn directive(d: Directive) -> Self {
        ExternalItem::Directive(d)
    }
    fn conditional(c: Conditional<Self>) -> Self {
        ExternalItem::Conditional(c)
    }
}

impl ListItem for Stmt {
    const END: ListEnd = ListEnd::Brace;
    fn parse_one(p: &mut Parser) -> PResult<Self> {
        p.statement()
    }
    fn directive(d: Directive) -> Self {
        let span = d.span;
        Stmt { kind: StmtKind::Directive(d), span }
    }
    fn conditional(c: Conditional<Self>) -> Self {
        let span = c.branches[0].span.to(c.endif_span);
        Stmt { kind: StmtKind::Conditional(c), span }
    }
}

impl ListItem for MemberItem {
    const END: ListEnd = ListEnd::Brace;
    fn parse_one(p: &mut Parser) -> PResult<Self> {
        p.struct_member().map(MemberItem::Member)
    }
    fn directive(d: Directive) -> Self {
        MemberItem::Directive(d)
    }
    fn conditional(c: Conditional<Self>) -> Self {
        MemberItem::Conditional(c)
    }
}

enum DirOrCond {
    Directive(Directive),
    Open(CondKind, Span),
    Continue(CondKind, Span),
    Endif(Span),
    Null,
}

fn is_cond_open(d: &RawDirective) -> bool {
    matches!(d.name.as_str(), "if" | "ifdef" | "ifndef")
}

impl Parser {
    pub(crate) fn new(
        toks: Vec<Token>,
        version: u32,
        src_len: usize,
        kind: crate::SourceKind,
        external_macros: Option<&HashSet<String>>,
    ) -> Parser {
        let mut macro_names = external_macros.cloned().unwrap_or_default();
        let mut has_imports = false;
        for t in &toks {
            if let Tok::Directive(d) = &t.tok {
                match d.name.as_str() {
                    "define" | "undef" | "ifdef" | "ifndef" => {
                        if let Some(name) = d.tokens.first() {
                            macro_names.insert(name.text().to_owned());
                        }
                    }
                    "if" | "elif" => macro_names.extend(d.tokens.iter().filter_map(|t| match &t.tok {
                        Tok::Ident(s) => Some(s.clone()), _ => None,
                    })),
                    "include" | "moj_import" => has_imports = external_macros.is_none(),
                    _ => {}
                }
            }
        }
        Parser {
            macro_names,
            has_imports,
            is_include: kind == crate::SourceKind::Include,
            macro_argument: false,
            toks,
            pos: 0,
            version,
            next_id: 0,
            diags: Vec::new(),
            struct_names: HashSet::new(),
            depth: 0,
            prev_end: 0,
            eof: Span::new(src_len, src_len),
        }
    }

    pub(crate) fn parse(mut self) -> ParseOutput {
        let items = self.list::<ExternalItem>(true).unwrap_or_default();
        ParseOutput { items, diagnostics: self.diags, next_id: self.next_id }
    }

    // -- token helpers ------------------------------------------------------

    fn id(&mut self) -> NodeId {
        self.next_id += 1;
        NodeId(self.next_id - 1)
    }

    fn peek(&self) -> Option<&Token> {
        self.toks.get(self.pos)
    }

    fn peek_n(&self, n: usize) -> Option<&Token> {
        self.toks.get(self.pos + n)
    }

    fn cur_span(&self) -> Span {
        self.peek().map(|t| t.span).unwrap_or(self.eof)
    }

    fn start(&self) -> u32 {
        self.cur_span().start
    }

    fn span_from(&self, start: u32) -> Span {
        Span { start, end: self.prev_end.max(start) }
    }

    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        self.pos += 1;
        self.prev_end = t.span.end;
        t
    }

    fn at_punct(&self, p: &str) -> bool {
        self.peek().is_some_and(|t| t.is_punct(p))
    }

    fn at_punct_n(&self, n: usize, p: &str) -> bool {
        self.peek_n(n).is_some_and(|t| t.is_punct(p))
    }

    fn at_word(&self, w: &str) -> bool {
        self.peek().and_then(Token::ident) == Some(w)
    }

    fn word(&self) -> Option<&str> {
        self.peek().and_then(Token::ident)
    }

    fn eat_punct(&mut self, p: &str) -> bool {
        if self.at_punct(p) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn err_at(&mut self, sp: Span, cat: Category, code: &'static str, msg: impl Into<String>) -> PErr {
        if self.diags.iter().filter(|d| d.is_error()).count() < MAX_ERRORS {
            self.diags.push(span_diag(Diagnostic::error(cat, code, msg), sp));
        }
        PErr
    }

    /// Error about the current token.
    fn unexpected(&mut self, expected: &str) -> PErr {
        let sp = self.cur_span();
        match self.peek().map(|t| t.tok.clone()) {
            None => self.err_at(sp, Category::Syntactic, "unexpected-eof", format!("expected {expected}, found end of input")),
            Some(Tok::Directive(d)) => self.err_at(
                sp,
                Category::Unsupported,
                "directive-in-construct",
                format!(
                    "expected {expected}, found preprocessor directive `#{}`; directives are supported between \
                     declarations, statements and struct members, but not inside them",
                    d.name
                ),
            ),
            Some(Tok::Invalid(s)) => {
                self.err_at(sp, Category::Lexical, "invalid-character", format!("invalid character `{s}`"))
            }
            Some(t) => {
                let text = match &t {
                    Tok::Ident(s) | Tok::Number(s) => s.clone(),
                    Tok::Punct(p) => p.to_string(),
                    _ => String::new(),
                };
                self.err_at(sp, Category::Syntactic, "unexpected-token", format!("expected {expected}, found `{text}`"))
            }
        }
    }

    fn expect_punct(&mut self, p: &str) -> PResult<Span> {
        if self.at_punct(p) {
            Ok(self.bump().span)
        } else {
            Err(self.unexpected(&format!("`{p}`")))
        }
    }

    /// An identifier that is not a reserved keyword of the core set.
    fn ident(&mut self, what: &str) -> PResult<Ident> {
        match self.peek() {
            Some(Token { tok: Tok::Ident(s), .. })
                if !keywords::CORE_KEYWORDS.contains(&s.as_str()) && !is_type_keyword(s, self.version) =>
            {
                let t = self.bump();
                let id = self.id();
                Ok(Ident { name: t.text().to_string(), span: t.span, id })
            }
            _ => Err(self.unexpected(what)),
        }
    }

    fn enter(&mut self) -> PResult<()> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            let sp = self.cur_span();
            return Err(self.err_at(sp, Category::Syntactic, "nesting-too-deep", "nesting depth limit exceeded"));
        }
        Ok(())
    }

    fn chain_err(&mut self) -> PErr {
        let sp = self.cur_span();
        self.err_at(sp, Category::Syntactic, "expression-too-long", "operator chain exceeds the supported length")
    }

    fn leave(&mut self) {
        self.depth -= 1;
    }

    // -- lists, directives and conditionals ---------------------------------

    fn at_list_end<T: ListItem>(&self) -> bool {
        match self.peek() {
            None => true,
            Some(t) => match &t.tok {
                Tok::Directive(d) => matches!(d.name.as_str(), "elif" | "else" | "endif"),
                Tok::Punct("}") => matches!(T::END, ListEnd::Brace),
                _ => false,
            },
        }
    }

    fn list<T: ListItem>(&mut self, root: bool) -> PResult<Vec<T>> {
        let mut items = Vec::new();
        loop {
            if self.at_list_end::<T>() {
                if root {
                    match self.peek().map(|t| t.tok.clone()) {
                        None => break,
                        Some(Tok::Directive(d)) => {
                            let sp = self.cur_span();
                            self.err_at(
                                sp,
                                Category::Preprocessing,
                                "unmatched-directive",
                                format!("`#{}` without matching `#if`", d.name),
                            );
                            self.bump();
                            continue;
                        }
                        Some(_) => {
                            let e = self.unexpected("declaration");
                            let _ = e;
                            self.bump();
                            continue;
                        }
                    }
                }
                break;
            }
            let res = if matches!(self.peek().map(|t| &t.tok), Some(Tok::Directive(_))) {
                self.directive_item::<T>()
            } else {
                T::parse_one(self).map(Some)
            };
            match res {
                Ok(Some(it)) => items.push(it),
                Ok(None) => {}
                Err(e) => {
                    if !root {
                        return Err(e);
                    }
                    if self.diags.iter().filter(|d| d.is_error()).count() >= MAX_ERRORS {
                        break;
                    }
                    self.depth = 0;
                    self.recover();
                }
            }
        }
        Ok(items)
    }

    /// Skip to a plausible declaration boundary after an error at file scope.
    fn recover(&mut self) {
        let start = self.pos;
        let mut depth = 0i32;
        while let Some(t) = self.peek() {
            match &t.tok {
                Tok::Directive(_) if depth == 0 && self.pos > start => return,
                Tok::Punct("{") => depth += 1,
                Tok::Punct("}") => {
                    depth -= 1;
                    if depth <= 0 {
                        self.bump();
                        return;
                    }
                }
                Tok::Punct(";") if depth == 0 => {
                    self.bump();
                    return;
                }
                _ => {}
            }
            self.bump();
        }
    }

    fn pp_tokens(&mut self, toks: &[Token]) -> Vec<PpToken> {
        toks.iter()
            .map(|t| {
                let kind = match &t.tok {
                    Tok::Ident(_) => PpTokenKind::Ident,
                    Tok::Number(_) => PpTokenKind::Number,
                    Tok::Punct(_) => PpTokenKind::Punct,
                    _ => PpTokenKind::Other,
                };
                PpToken { kind, text: t.text().to_string(), span: t.span, ws_before: t.ws_before, id: self.id() }
            })
            .collect()
    }

    fn pp_ident(&mut self, d: &RawDirective, idx: usize) -> PResult<Ident> {
        match d.tokens.get(idx) {
            Some(t @ Token { tok: Tok::Ident(s), .. }) => {
                let id = self.id();
                Ok(Ident { name: s.clone(), span: t.span, id })
            }
            Some(t) => Err(self.err_at(
                t.span,
                Category::Preprocessing,
                "expected-macro-name",
                format!("`#{}` expects an identifier", d.name),
            )),
            None => Err(self.err_at(
                d.span,
                Category::Preprocessing,
                "expected-macro-name",
                format!("`#{}` expects an identifier", d.name),
            )),
        }
    }

    fn no_extra(&mut self, d: &RawDirective, from: usize) -> PResult<()> {
        if let Some(t) = d.tokens.get(from) {
            return Err(self.err_at(
                t.span,
                Category::Preprocessing,
                "extra-tokens",
                format!("unexpected tokens after `#{}`", d.name),
            ));
        }
        Ok(())
    }

    fn convert_directive(&mut self, d: &RawDirective) -> PResult<DirOrCond> {
        let span = d.span;
        let kind = match d.name.as_str() {
            "" => {
                if d.tokens.is_empty() {
                    return Ok(DirOrCond::Null);
                }
                return Err(self.err_at(span, Category::Preprocessing, "invalid-directive", "invalid preprocessor directive"));
            }
            "version" => {
                let number = match d.tokens.first() {
                    Some(Token { tok: Tok::Number(n), .. }) => n.clone(),
                    _ => {
                        return Err(self.err_at(span, Category::Preprocessing, "bad-version", "`#version` expects a number"))
                    }
                };
                let profile = match d.tokens.get(1) {
                    Some(Token { tok: Tok::Ident(p), .. }) => Some(p.clone()),
                    Some(t) => {
                        let sp = t.span;
                        return Err(self.err_at(sp, Category::Preprocessing, "bad-version", "invalid `#version` profile"));
                    }
                    None => None,
                };
                self.no_extra(d, if profile.is_some() { 2 } else { 1 })?;
                DirectiveKind::Version { number, profile }
            }
            "extension" => match (d.tokens.first(), d.tokens.get(1), d.tokens.get(2)) {
                (Some(Token { tok: Tok::Ident(n), .. }), Some(c), Some(Token { tok: Tok::Ident(b), .. })) if c.is_punct(":") => {
                    let (n, b) = (n.clone(), b.clone());
                    self.no_extra(d, 3)?;
                    DirectiveKind::Extension { name: n, behavior: b }
                }
                _ => {
                    return Err(self.err_at(
                        span,
                        Category::Preprocessing,
                        "bad-extension",
                        "`#extension` expects `name : behavior`",
                    ))
                }
            },
            "define" => {
                let name = self.pp_ident(d, 0)?;
                let mut i = 1;
                let mut params = None;
                if d.tokens.get(1).is_some_and(|t| t.is_punct("(") && !t.ws_before) {
                    let mut ps = Vec::new();
                    i = 2;
                    if d.tokens.get(i).is_some_and(|t| t.is_punct(")")) {
                        i += 1;
                    } else {
                        loop {
                            ps.push(self.pp_ident(d, i)?);
                            i += 1;
                            match d.tokens.get(i) {
                                Some(t) if t.is_punct(",") => i += 1,
                                Some(t) if t.is_punct(")") => {
                                    i += 1;
                                    break;
                                }
                                _ => {
                                    return Err(self.err_at(
                                        span,
                                        Category::Preprocessing,
                                        "bad-macro-params",
                                        "malformed macro parameter list",
                                    ))
                                }
                            }
                        }
                    }
                    params = Some(ps);
                }
                let body = self.pp_tokens(&d.tokens[i..]);
                DirectiveKind::Define { name, params, body }
            }
            "undef" => {
                let name = self.pp_ident(d, 0)?;
                self.no_extra(d, 1)?;
                DirectiveKind::Undef { name }
            }
            "include" | "moj_import" => {
                let kind = if d.name == "include" { ImportKind::Include } else { ImportKind::MojImport };
                match &d.header {
                    Some(h) => {
                        self.no_extra(d, 0)?;
                        DirectiveKind::Import { kind, angle: h.angle, path: h.path.clone() }
                    }
                    None => {
                        if d.tokens.is_empty() {
                            return Err(self.err_at(
                                span,
                                Category::Preprocessing,
                                "bad-include",
                                format!("`#{}` expects a file name", d.name),
                            ));
                        }
                        let tokens = self.pp_tokens(&d.tokens);
                        DirectiveKind::ImportTokens { kind, tokens }
                    }
                }
            }
            "line" => DirectiveKind::Line { tokens: self.pp_tokens(&d.tokens) },
            "pragma" => DirectiveKind::Pragma { text: d.rest_text.clone() },
            "error" => DirectiveKind::Error { text: d.rest_text.clone() },
            "if" | "elif" => {
                if d.tokens.is_empty() {
                    return Err(self.err_at(
                        span,
                        Category::Preprocessing,
                        "missing-condition",
                        format!("`#{}` with no expression", d.name),
                    ));
                }
                let toks = self.pp_tokens(&d.tokens);
                return Ok(if d.name == "if" {
                    DirOrCond::Open(CondKind::If(toks), span)
                } else {
                    DirOrCond::Continue(CondKind::Elif(toks), span)
                });
            }
            "ifdef" | "ifndef" => {
                let name = self.pp_ident(d, 0)?;
                self.no_extra(d, 1)?;
                let k = if d.name == "ifdef" { CondKind::Ifdef(name) } else { CondKind::Ifndef(name) };
                return Ok(DirOrCond::Open(k, span));
            }
            "else" => {
                self.no_extra(d, 0)?;
                return Ok(DirOrCond::Continue(CondKind::Else, span));
            }
            "endif" => {
                self.no_extra(d, 0)?;
                return Ok(DirOrCond::Endif(span));
            }
            other => DirectiveKind::Other { name: other.to_string(), text: d.rest_text.clone() },
        };
        Ok(DirOrCond::Directive(Directive { kind, span }))
    }

    fn take_directive(&mut self) -> Box<RawDirective> {
        match self.bump().tok {
            Tok::Directive(d) => d,
            _ => unreachable!(),
        }
    }

    fn directive_item<T: ListItem>(&mut self) -> PResult<Option<T>> {
        let d = self.take_directive();
        match self.convert_directive(&d)? {
            DirOrCond::Null => Ok(None),
            DirOrCond::Directive(d) => Ok(Some(T::directive(d))),
            DirOrCond::Open(kind, span) => {
                self.enter()?;
                let r = crate::grow(|| self.conditional::<T>(kind, span)).map(|c| Some(T::conditional(c)));
                self.leave();
                r
            }
            DirOrCond::Continue(..) | DirOrCond::Endif(_) => unreachable!("handled by at_list_end"),
        }
    }

    fn conditional<T: ListItem>(&mut self, mut kind: CondKind, mut span: Span) -> PResult<Conditional<T>> {
        let mut branches = Vec::new();
        let mut seen_else = false;
        loop {
            let body_start = self.pos;
            let diag_mark = self.diags.len();
            let saved_ids = self.next_id;
            let saved_structs = self.struct_names.clone();
            let saved_depth = self.depth;
            let parsed = self.list::<T>(false);
            let ok_end = matches!(self.peek().map(|t| &t.tok), Some(Tok::Directive(d)) if matches!(d.name.as_str(), "elif" | "else" | "endif"));
            let body = match parsed {
                Ok(items) if ok_end => BranchBody::Items(items),
                other => {
                    // Fall back to raw tokens for this branch.
                    let first_err = if other.is_err() {
                        self.diags.get(diag_mark).map(|d| d.message.clone())
                    } else {
                        Some("unbalanced `}` inside conditional branch".to_string())
                    };
                    self.diags.truncate(diag_mark);
                    self.next_id = saved_ids;
                    self.struct_names = saved_structs;
                    self.depth = saved_depth;
                    self.pos = body_start;
                    let raw = self.raw_branch(span)?;
                    self.diags.push(span_diag(
                        Diagnostic::warning(
                            Category::Preprocessing,
                            "raw-branch",
                            format!(
                                "conditional branch is not a sequence of complete declarations/statements and is \
                                 preserved as raw tokens ({})",
                                first_err.unwrap_or_default()
                            ),
                        ),
                        span,
                    ));
                    BranchBody::Raw(raw)
                }
            };
            branches.push(CondBranch { kind, span, body });
            // Now at #elif / #else / #endif.
            let d = self.take_directive();
            match self.convert_directive(&d)? {
                DirOrCond::Continue(k, sp) => {
                    if seen_else {
                        return Err(self.err_at(
                            sp,
                            Category::Preprocessing,
                            "directive-after-else",
                            format!("`#{}` after `#else`", d.name),
                        ));
                    }
                    seen_else = matches!(k, CondKind::Else);
                    kind = k;
                    span = sp;
                }
                DirOrCond::Endif(sp) => return Ok(Conditional { branches, endif_span: sp }),
                _ => unreachable!(),
            }
        }
    }

    /// Collect tokens up to the `#elif`/`#else`/`#endif` that ends the current branch.
    fn raw_branch(&mut self, open: Span) -> PResult<Vec<Token>> {
        let mut depth = 0usize;
        let mut out = Vec::new();
        loop {
            let Some(t) = self.peek() else {
                return Err(self.err_at(open, Category::Preprocessing, "unterminated-conditional", "unterminated conditional directive (missing `#endif`)"));
            };
            if let Tok::Directive(d) = &t.tok {
                if is_cond_open(d) {
                    depth += 1;
                } else if d.name == "endif" {
                    if depth == 0 {
                        return Ok(out);
                    }
                    depth -= 1;
                } else if (d.name == "elif" || d.name == "else") && depth == 0 {
                    return Ok(out);
                }
            }
            out.push(self.bump());
        }
    }

    // -- external declarations ----------------------------------------------

    fn external_item(&mut self) -> PResult<ExternalItem> {
        if self.at_punct(";") {
            let sp = self.bump().span;
            return Ok(ExternalItem::Empty(sp));
        }
        if self.is_macro_block_start() {
            return self.macro_block().map(ExternalItem::MacroBlock);
        }
        match self.declaration(true)? {
            DeclOrFn::Decl(d) => Ok(ExternalItem::Declaration(d)),
            DeclOrFn::Fn(f) => Ok(ExternalItem::Function(f)),
        }
    }

    fn is_macro_block_start(&self) -> bool {
        if !self.is_include {
            return false;
        }
        let Some(w) = self.word() else { return false };
        if keywords::CORE_KEYWORDS.contains(&w)
            || is_type_keyword(w, self.version)
            || matches!(w, "layout" | "subroutine" | "struct" | "precision")
        {
            return false;
        }
        if !self.at_punct_n(1, "(") {
            return false;
        }
        let mut depth = 0usize;
        let mut n = 1;
        loop {
            match self.peek_n(n) {
                None => return false,
                Some(Token { tok: Tok::Directive(_), .. }) => return false,
                Some(t) if t.is_punct("(") => depth += 1,
                Some(t) if t.is_punct(")") => {
                    depth -= 1;
                    if depth == 0 {
                        return self.at_punct_n(n + 1, "{");
                    }
                }
                _ => {}
            }
            n += 1;
        }
    }

    fn macro_block(&mut self) -> PResult<MacroBlock> {
        let start = self.start();
        let name = self.ident("identifier")?;
        let previous = self.macro_argument;
        self.macro_argument = true;
        let args = self.call_args();
        self.macro_argument = previous;
        let args = args?;
        let body = self.block()?;
        Ok(MacroBlock { name, args, body, span: self.span_from(start) })
    }

    fn declaration(&mut self, allow_fn: bool) -> PResult<DeclOrFn> {
        let start = self.start();
        if self.at_word("precision") {
            self.bump();
            let precision = match self.word() {
                Some(w @ ("highp" | "mediump" | "lowp")) => w.to_string(),
                _ => return Err(self.unexpected("precision qualifier")),
            };
            self.bump();
            let ty = self.type_specifier()?;
            self.expect_punct(";")?;
            return Ok(DeclOrFn::Decl(Declaration {
                kind: DeclKind::Precision { precision, ty },
                span: self.span_from(start),
            }));
        }
        let qualifiers = self.qualifiers()?;
        if !qualifiers.is_empty() {
            if self.at_punct(";") {
                self.bump();
                return Ok(DeclOrFn::Decl(Declaration {
                    kind: DeclKind::QualifierOnly(qualifiers),
                    span: self.span_from(start),
                }));
            }
            let w = self.word().map(str::to_owned);
            if let Some(w) = w {
                let plain = w != "struct" && !is_type_keyword(&w, self.version) && !keywords::CORE_KEYWORDS.contains(&w.as_str());
                if plain && self.at_punct_n(1, "{") {
                    return self.block_decl(start, qualifiers).map(DeclOrFn::Decl);
                }
                if plain && !self.struct_names.contains(&w) && (self.at_punct_n(1, ";") || self.at_punct_n(1, ",")) {
                    let mut names = vec![self.ident("identifier")?];
                    while self.eat_punct(",") {
                        names.push(self.ident("identifier")?);
                    }
                    self.expect_punct(";")?;
                    return Ok(DeclOrFn::Decl(Declaration {
                        kind: DeclKind::Redeclare { qualifiers, names },
                        span: self.span_from(start),
                    }));
                }
            }
        }
        let ty = self.type_specifier()?;
        let full = FullType { qualifiers, ty };
        if self.eat_punct(";") {
            return Ok(DeclOrFn::Decl(Declaration {
                kind: DeclKind::Variables { ty: full, declarators: Vec::new() },
                span: self.span_from(start),
            }));
        }
        let name = self.ident("identifier")?;
        if self.at_punct("(") {
            let params = self.params()?;
            let proto = FunctionPrototype { return_type: full, name, params, span: self.span_from(start) };
            if allow_fn && self.at_punct("{") {
                let body = self.block()?;
                return Ok(DeclOrFn::Fn(FunctionDefinition { prototype: proto, body, span: self.span_from(start) }));
            }
            self.expect_punct(";")?;
            return Ok(DeclOrFn::Decl(Declaration { kind: DeclKind::Prototype(proto), span: self.span_from(start) }));
        }
        let mut declarators = vec![self.declarator_rest(name)?];
        while self.eat_punct(",") {
            let n = self.ident("identifier")?;
            declarators.push(self.declarator_rest(n)?);
        }
        self.expect_punct(";")?;
        Ok(DeclOrFn::Decl(Declaration {
            kind: DeclKind::Variables { ty: full, declarators },
            span: self.span_from(start),
        }))
    }

    fn declarator_rest(&mut self, name: Ident) -> PResult<Declarator> {
        let array = self.opt_array_spec()?;
        let init = if self.eat_punct("=") { Some(self.initializer()?) } else { None };
        Ok(Declarator { name, array, init })
    }

    fn initializer(&mut self) -> PResult<Initializer> {
        if self.at_punct("{") {
            self.enter()?;
            let start = self.bump().span.start;
            let mut list = Vec::new();
            loop {
                list.push(crate::grow(|| self.initializer())?);
                if self.eat_punct(",") {
                    if self.at_punct("}") {
                        break;
                    }
                    continue;
                }
                break;
            }
            self.expect_punct("}")?;
            self.leave();
            Ok(Initializer::List(list, self.span_from(start)))
        } else {
            Ok(Initializer::Expr(self.assign_expr()?))
        }
    }

    fn block_decl(&mut self, start: u32, qualifiers: Vec<Qualifier>) -> PResult<Declaration> {
        let name = self.ident("block name")?;
        self.expect_punct("{")?;
        let members = self.list::<MemberItem>(false)?;
        self.expect_punct("}")?;
        let instance = if self.word().is_some() {
            let n = self.ident("instance name")?;
            let a = self.opt_array_spec()?;
            Some((n, a))
        } else {
            None
        };
        self.expect_punct(";")?;
        Ok(Declaration { kind: DeclKind::Block { qualifiers, name, members, instance }, span: self.span_from(start) })
    }

    fn struct_member(&mut self) -> PResult<StructMember> {
        let start = self.start();
        let qualifiers = self.qualifiers()?;
        let ty = self.type_specifier()?;
        let mut declarators = Vec::new();
        loop {
            let name = self.ident("member name")?;
            let array = self.opt_array_spec()?;
            declarators.push(MemberDeclarator { name, array });
            if !self.eat_punct(",") {
                break;
            }
        }
        self.expect_punct(";")?;
        Ok(StructMember { ty: FullType { qualifiers, ty }, declarators, span: self.span_from(start) })
    }

    fn params(&mut self) -> PResult<Vec<Param>> {
        self.expect_punct("(")?;
        let mut params = Vec::new();
        if self.eat_punct(")") {
            return Ok(params);
        }
        if self.at_word("void") && self.at_punct_n(1, ")") {
            self.bump();
            self.bump();
            return Ok(params);
        }
        loop {
            let start = self.start();
            let qualifiers = self.qualifiers()?;
            let ty = self.type_specifier()?;
            let (name, array) = if self.word().is_some() && !self.at_punct(",") {
                let n = self.ident("parameter name")?;
                (Some(n), self.opt_array_spec()?)
            } else {
                (None, None)
            };
            params.push(Param { qualifiers, ty, name, array, span: self.span_from(start) });
            if self.eat_punct(",") {
                continue;
            }
            self.expect_punct(")")?;
            return Ok(params);
        }
    }

    /// Whether a late (contextual) qualifier word at `self.pos + n` acts as a qualifier.
    fn late_qualifier_at(&self, n: usize) -> bool {
        match self.peek_n(n + 1) {
            Some(Token { tok: Tok::Ident(_), .. }) => true,
            Some(t) => t.is_punct("(") && self.peek_n(n).and_then(Token::ident) == Some("subroutine"),
            None => false,
        }
    }

    /// An identifier acting as a qualifier: an extension qualifier
    /// (`nonuniformEXT`, `pervertexEXT`, `workgroupcoherent`, ...) or a macro
    /// expanding to one. Recognised when followed by another qualifier,
    /// `layout`, a built-in type keyword, or `NAME {` (an interface block).
    fn is_unknown_qualifier(&self, w: &str) -> bool {
        if keywords::CORE_KEYWORDS.contains(&w) || is_type_keyword(w, self.version) || w == "struct" || w == "precision" {
            return false;
        }
        match self.peek_n(1).and_then(Token::ident) {
            Some(n) => {
                n == "layout"
                    || (keywords::is_qualifier_word(n) && (!keywords::LATE_QUALIFIERS.contains(&n) || self.late_qualifier_at(1)))
                    || is_type_keyword(n, self.version)
                    || (self.peek_n(2).is_some_and(|t| t.is_punct("{")) && !keywords::CORE_KEYWORDS.contains(&n))
            }
            None => false,
        }
    }

    fn qualifiers(&mut self) -> PResult<Vec<Qualifier>> {
        let mut qs = Vec::new();
        while let Some(w) = self.word().map(str::to_owned) {
            match w.as_str() {
                "layout" => {
                    let start = self.bump().span.start;
                    self.expect_punct("(")?;
                    let mut items = Vec::new();
                    loop {
                        let t = match self.peek() {
                            Some(t @ Token { tok: Tok::Ident(_), .. }) => t.clone(),
                            _ => return Err(self.unexpected("layout qualifier")),
                        };
                        self.bump();
                        let id = self.id();
                        let name = Ident { name: t.text().to_string(), span: t.span, id };
                        let value = if self.eat_punct("=") { Some(self.ternary_expr()?) } else { None };
                        items.push(LayoutQualifier { name, value });
                        if !self.eat_punct(",") {
                            break;
                        }
                    }
                    self.expect_punct(")")?;
                    qs.push(Qualifier::Layout(items, self.span_from(start)));
                }
                "subroutine" if self.late_qualifier_at(0) => {
                    self.bump();
                    if self.eat_punct("(") {
                        let mut names = Vec::new();
                        loop {
                            let t = match self.peek() {
                                Some(t @ Token { tok: Tok::Ident(_), .. }) => t.clone(),
                                _ => return Err(self.unexpected("type name")),
                            };
                            self.bump();
                            let id = self.id();
                            names.push(Ident { name: t.text().to_string(), span: t.span, id });
                            if !self.eat_punct(",") {
                                break;
                            }
                        }
                        self.expect_punct(")")?;
                        qs.push(Qualifier::Subroutine(Some(names)));
                    } else {
                        qs.push(Qualifier::Subroutine(None));
                    }
                }
                w if keywords::LATE_QUALIFIERS.contains(&w) => {
                    if !self.late_qualifier_at(0) {
                        break;
                    }
                    self.bump();
                    qs.push(Qualifier::Keyword(w.to_string()));
                }
                w if keywords::is_qualifier_word(w) => {
                    self.bump();
                    qs.push(Qualifier::Keyword(w.to_string()));
                }
                w if self.is_unknown_qualifier(w) => {
                    self.bump();
                    qs.push(Qualifier::Keyword(w.to_string()));
                }
                _ => break,
            }
        }
        Ok(qs)
    }

    fn type_specifier(&mut self) -> PResult<TypeSpecifier> {
        let start = self.start();
        let kind = match self.word().map(str::to_owned) {
            Some(w) if w == "struct" => TypeKind::Struct(Box::new(self.struct_specifier()?)),
            Some(w) if is_type_keyword(&w, self.version) => {
                self.bump();
                TypeKind::Builtin(w)
            }
            Some(_) => TypeKind::Named(self.ident("type")?),
            None => return Err(self.unexpected("type")),
        };
        let array = self.opt_array_spec()?;
        Ok(TypeSpecifier { kind, array, span: self.span_from(start) })
    }

    fn struct_specifier(&mut self) -> PResult<StructSpecifier> {
        let start = self.bump().span.start; // struct
        let name = if self.at_punct("{") { None } else { Some(self.ident("struct name")?) };
        self.expect_punct("{")?;
        self.enter()?;
        let members = crate::grow(|| self.list::<MemberItem>(false))?;
        self.leave();
        self.expect_punct("}")?;
        if let Some(n) = &name {
            self.struct_names.insert(n.name.clone());
        }
        Ok(StructSpecifier { name, members, span: self.span_from(start) })
    }

    fn opt_array_spec(&mut self) -> PResult<Option<ArraySpec>> {
        if !self.at_punct("[") {
            return Ok(None);
        }
        let start = self.start();
        let mut dims = Vec::new();
        while self.eat_punct("[") {
            if self.eat_punct("]") {
                dims.push(None);
            } else {
                dims.push(Some(self.ternary_expr()?));
                self.expect_punct("]")?;
            }
        }
        Ok(Some(ArraySpec { dims, span: self.span_from(start) }))
    }

    // -- statements ---------------------------------------------------------

    fn block(&mut self) -> PResult<Block> {
        let start = self.expect_punct("{")?.start;
        self.enter()?;
        let stmts = crate::grow(|| self.list::<Stmt>(false))?;
        self.leave();
        self.expect_punct("}")?;
        Ok(Block { stmts, span: self.span_from(start) })
    }

    /// Index after skipping balanced `[...]` groups starting at `self.pos + n`.
    fn skip_brackets(&self, mut n: usize) -> usize {
        while self.at_punct_n(n, "[") {
            let mut depth = 0;
            loop {
                match self.peek_n(n) {
                    None => return n,
                    Some(t) if t.is_punct("[") => depth += 1,
                    Some(t) if t.is_punct("]") => {
                        depth -= 1;
                        if depth == 0 {
                            n += 1;
                            break;
                        }
                    }
                    Some(Token { tok: Tok::Directive(_), .. }) => return n,
                    _ => {}
                }
                n += 1;
            }
        }
        n
    }

    /// Does a declaration start here (statement context)?
    fn is_decl_start(&self) -> bool {
        let Some(w) = self.word() else { return false };
        if matches!(w, "precision" | "struct" | "layout") || keywords::CORE_KEYWORDS.contains(&w) && keywords::is_qualifier_word(w) {
            return true;
        }
        if keywords::LATE_QUALIFIERS.contains(&w) {
            return self.late_qualifier_at(0);
        }
        if keywords::CORE_KEYWORDS.contains(&w) {
            return false;
        }
        let n = self.skip_brackets(1);
        match self.peek_n(n) {
            Some(Token { tok: Tok::Ident(_), .. }) => true,
            Some(t) if t.is_punct(";") => is_type_keyword(w, self.version),
            _ => false,
        }
    }

    fn statement(&mut self) -> PResult<Stmt> {
        self.enter()?;
        let r = crate::grow(|| self.statement_inner());
        self.leave();
        r
    }

    fn statement_inner(&mut self) -> PResult<Stmt> {
        let start = self.start();
        let mk = |p: &Parser, kind| Stmt { kind, span: p.span_from(start) };
        if self.at_punct("{") {
            let b = self.block()?;
            return Ok(mk(self, StmtKind::Block(b)));
        }
        if self.eat_punct(";") {
            return Ok(mk(self, StmtKind::Empty));
        }
        let w = self.word().map(str::to_owned);
        match w.as_deref() {
            Some("if") => {
                self.bump();
                self.expect_punct("(")?;
                let cond = self.expr()?;
                self.expect_punct(")")?;
                let then = Box::new(self.statement()?);
                let els = if self.at_word("else") {
                    self.bump();
                    Some(Box::new(self.statement()?))
                } else {
                    None
                };
                Ok(mk(self, StmtKind::If { cond, then, els }))
            }
            Some("switch") => {
                self.bump();
                self.expect_punct("(")?;
                let expr = self.expr()?;
                self.expect_punct(")")?;
                let body = self.block()?;
                Ok(mk(self, StmtKind::Switch { expr, body }))
            }
            Some("case") => {
                self.bump();
                let e = self.expr()?;
                self.expect_punct(":")?;
                Ok(mk(self, StmtKind::Case(e)))
            }
            Some("default") => {
                self.bump();
                self.expect_punct(":")?;
                Ok(mk(self, StmtKind::Default))
            }
            Some("while") => {
                self.bump();
                self.expect_punct("(")?;
                let cond = self.condition()?;
                self.expect_punct(")")?;
                let body = Box::new(self.statement()?);
                Ok(mk(self, StmtKind::While { cond: Box::new(cond), body }))
            }
            Some("do") => {
                self.bump();
                let body = Box::new(self.statement()?);
                if !self.at_word("while") {
                    return Err(self.unexpected("`while`"));
                }
                self.bump();
                self.expect_punct("(")?;
                let cond = self.expr()?;
                self.expect_punct(")")?;
                self.expect_punct(";")?;
                Ok(mk(self, StmtKind::DoWhile { body, cond }))
            }
            Some("for") => {
                self.bump();
                self.expect_punct("(")?;
                let istart = self.start();
                let init = if self.eat_punct(";") {
                    Stmt { kind: StmtKind::Empty, span: self.span_from(istart) }
                } else if self.is_decl_start() {
                    let d = self.local_declaration()?;
                    Stmt { kind: StmtKind::Declaration(d), span: self.span_from(istart) }
                } else {
                    let e = self.expr()?;
                    self.expect_punct(";")?;
                    Stmt { kind: StmtKind::Expr(e), span: self.span_from(istart) }
                };
                let cond = if self.at_punct(";") { None } else { Some(Box::new(self.condition()?)) };
                self.expect_punct(";")?;
                let step = if self.at_punct(")") { None } else { Some(Box::new(self.expr()?)) };
                self.expect_punct(")")?;
                let body = Box::new(self.statement()?);
                Ok(mk(self, StmtKind::For { init: Box::new(init), cond, step, body }))
            }
            Some("break") => {
                self.bump();
                self.expect_punct(";")?;
                Ok(mk(self, StmtKind::Break))
            }
            Some("continue") => {
                self.bump();
                self.expect_punct(";")?;
                Ok(mk(self, StmtKind::Continue))
            }
            Some("discard") => {
                self.bump();
                self.expect_punct(";")?;
                Ok(mk(self, StmtKind::Discard))
            }
            Some("return") => {
                self.bump();
                let e = if self.at_punct(";") { None } else { Some(self.expr()?) };
                self.expect_punct(";")?;
                Ok(mk(self, StmtKind::Return(e)))
            }
            Some("else") => Err(self.unexpected("statement")),
            _ if self.is_decl_start() => {
                let d = self.local_declaration()?;
                Ok(mk(self, StmtKind::Declaration(d)))
            }
            _ => {
                let e = self.expr()?;
                self.expect_punct(";")?;
                Ok(mk(self, StmtKind::Expr(e)))
            }
        }
    }

    fn local_declaration(&mut self) -> PResult<Declaration> {
        match self.declaration(false)? {
            DeclOrFn::Decl(d) => Ok(d),
            DeclOrFn::Fn(_) => unreachable!(),
        }
    }

    fn condition(&mut self) -> PResult<Condition> {
        if self.is_decl_start() {
            let qualifiers = self.qualifiers()?;
            let ty = self.type_specifier()?;
            let name = self.ident("identifier")?;
            self.expect_punct("=")?;
            let init = self.initializer()?;
            Ok(Condition::Decl { ty: FullType { qualifiers, ty }, name, init })
        } else {
            Ok(Condition::Expr(self.expr()?))
        }
    }

    // -- expressions --------------------------------------------------------

    fn mk_expr(&mut self, kind: ExprKind, start: u32) -> Expr {
        let id = self.id();
        Expr { kind, span: self.span_from(start), id, grouping: 0, source_grouping: 0, macro_argument: self.macro_argument }
    }

    pub(crate) fn expr(&mut self) -> PResult<Expr> {
        let start = self.start();
        let mut e = self.assign_expr()?;
        let mut n = 0;
        while self.eat_punct(",") {
            n += 1;
            if n > MAX_CHAIN {
                return Err(self.chain_err());
            }
            let r = self.assign_expr()?;
            e = self.mk_expr(ExprKind::Comma(Box::new(e), Box::new(r)), start);
        }
        Ok(e)
    }

    fn assign_expr(&mut self) -> PResult<Expr> {
        crate::grow(|| self.assign_expr_inner())
    }

    fn assign_expr_inner(&mut self) -> PResult<Expr> {
        self.enter()?;
        let start = self.start();
        let lhs = self.ternary_expr()?;
        let op = match self.peek() {
            Some(Token { tok: Tok::Punct(p), .. }) => AssignOp::from_token(p),
            _ => None,
        };
        let r = if let Some(op) = op {
            if lhs.precedence() < prec::UNARY {
                let sp = self.cur_span();
                self.leave();
                return Err(self.err_at(
                    sp,
                    Category::Syntactic,
                    "assign-to-non-unary",
                    "the left-hand side of an assignment must be a unary expression",
                ));
            }
            self.bump();
            let rhs = self.assign_expr()?;
            Ok(self.mk_expr(ExprKind::Assign(op, Box::new(lhs), Box::new(rhs)), start))
        } else {
            Ok(lhs)
        };
        self.leave();
        r
    }

    fn ternary_expr(&mut self) -> PResult<Expr> {
        let start = self.start();
        let cond = self.binary_expr(prec::LOGICAL_OR)?;
        if self.eat_punct("?") {
            self.enter()?;
            let a = self.expr()?;
            self.expect_punct(":")?;
            let b = self.assign_expr()?;
            self.leave();
            return Ok(self.mk_expr(ExprKind::Ternary(Box::new(cond), Box::new(a), Box::new(b)), start));
        }
        Ok(cond)
    }

    fn binary_expr(&mut self, min: u8) -> PResult<Expr> {
        let start = self.start();
        let mut lhs = self.unary_expr()?;
        let mut n = 0;
        loop {
            n += 1;
            if n > MAX_CHAIN {
                return Err(self.chain_err());
            }
            let op = match self.peek() {
                Some(Token { tok: Tok::Punct(p), .. }) => BinaryOp::from_token(p),
                _ => None,
            };
            let Some(op) = op else { break };
            if op.precedence() < min {
                break;
            }
            self.bump();
            self.enter()?;
            let rhs = self.binary_expr(op.precedence() + 1)?;
            self.leave();
            lhs = self.mk_expr(ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)), start);
        }
        Ok(lhs)
    }

    fn unary_expr(&mut self) -> PResult<Expr> {
        let start = self.start();
        let op = match self.peek() {
            Some(Token { tok: Tok::Punct(p), .. }) => match *p {
                "+" => Some(UnaryOp::Plus),
                "-" => Some(UnaryOp::Minus),
                "!" => Some(UnaryOp::Not),
                "~" => Some(UnaryOp::BitNot),
                "++" => Some(UnaryOp::PreInc),
                "--" => Some(UnaryOp::PreDec),
                _ => None,
            },
            _ => None,
        };
        if let Some(op) = op {
            self.bump();
            self.enter()?;
            let e = crate::grow(|| self.unary_expr())?;
            self.leave();
            return Ok(self.mk_expr(ExprKind::Unary(op, Box::new(e)), start));
        }
        self.postfix_expr()
    }

    fn postfix_expr(&mut self) -> PResult<Expr> {
        let start = self.start();
        let mut e = self.primary_expr()?;
        let mut n = 0;
        loop {
            n += 1;
            if n > MAX_CHAIN {
                return Err(self.chain_err());
            }
            if self.eat_punct("[") {
                let i = self.expr()?;
                self.expect_punct("]")?;
                e = self.mk_expr(ExprKind::Index(Box::new(e), Box::new(i)), start);
            } else if self.eat_punct(".") {
                let t = match self.peek() {
                    Some(t @ Token { tok: Tok::Ident(_), .. }) => t.clone(),
                    _ => return Err(self.unexpected("field name")),
                };
                self.bump();
                let id = self.id();
                let field = Ident { name: t.text().to_string(), span: t.span, id };
                if self.at_punct("(") {
                    let args = self.call_args()?;
                    e = self.mk_expr(ExprKind::Call { callee: Callee::Method(Box::new(e), field), args }, start);
                } else {
                    e = self.mk_expr(ExprKind::Field(Box::new(e), field), start);
                }
            } else if self.eat_punct("++") {
                e = self.mk_expr(ExprKind::Postfix(PostfixOp::Inc, Box::new(e)), start);
            } else if self.eat_punct("--") {
                e = self.mk_expr(ExprKind::Postfix(PostfixOp::Dec, Box::new(e)), start);
            } else {
                break;
            }
        }
        Ok(e)
    }

    fn call_args(&mut self) -> PResult<Vec<Expr>> {
        self.expect_punct("(")?;
        let mut args = Vec::new();
        if self.eat_punct(")") {
            return Ok(args);
        }
        if self.at_word("void") && self.at_punct_n(1, ")") {
            if self.macro_argument {
                let start = self.start();
                let token = self.bump();
                let name = Ident { name: token.text().to_owned(), span: token.span, id: self.id() };
                args.push(self.mk_expr(ExprKind::Ident(name), start));
            } else {
                self.bump();
            }
            self.bump();
            return Ok(args);
        }
        loop {
            args.push(self.assign_expr()?);
            if !self.eat_punct(",") {
                break;
            }
        }
        self.expect_punct(")")?;
        Ok(args)
    }

    fn primary_expr(&mut self) -> PResult<Expr> {
        let start = self.start();
        let Some(t) = self.peek().cloned() else { return Err(self.unexpected("expression")) };
        match &t.tok {
            Tok::Number(n) => {
                self.bump();
                match classify(n) {
                    Ok(Number::Int(i)) => Ok(self.mk_expr(ExprKind::Int(i), start)),
                    Ok(Number::Float(f)) => Ok(self.mk_expr(ExprKind::Float(f), start)),
                    Err(msg) => Err(self.err_at(t.span, Category::Lexical, "invalid-number", format!("`{n}`: {msg}"))),
                }
            }
            Tok::Punct("(") => {
                self.bump();
                self.enter()?;
                let first = self.pos;
                let mut e = self.expr()?;
                self.leave();
                e.source_grouping += 1;
                if self.macro_argument || self.toks[first..self.pos].iter().any(|t| match &t.tok {
                    Tok::Ident(name) => self.has_imports || self.macro_names.contains(name),
                    _ => false,
                }) {
                    e.grouping += 1;
                }
                self.expect_punct(")")?;
                Ok(e)
            }
            Tok::Ident(w) if w == "true" || w == "false" => {
                self.bump();
                Ok(self.mk_expr(ExprKind::Bool(w == "true"), start))
            }
            Tok::Ident(w) if is_type_keyword(w, self.version) || w == "struct" => {
                if w == "struct" {
                    return Err(self.unexpected("expression"));
                }
                let ty = self.type_specifier()?;
                if !self.at_punct("(") {
                    return Err(self.unexpected("`(` after type name in constructor"));
                }
                let args = self.call_args()?;
                Ok(self.mk_expr(ExprKind::Call { callee: Callee::Type(Box::new(ty)), args }, start))
            }
            Tok::Ident(w) if keywords::CORE_KEYWORDS.contains(&w.as_str()) => Err(self.unexpected("expression")),
            Tok::Ident(_) => {
                if self.at_punct_n(1, "(") {
                    let name = self.ident("identifier")?;
                    let previous = self.macro_argument;
                    self.macro_argument |= self.has_imports || self.macro_names.contains(&name.name);
                    let args = self.call_args();
                    self.macro_argument = previous;
                    return Ok(self.mk_expr(ExprKind::Call { callee: Callee::Name(name), args: args? }, start));
                }
                if self.at_punct_n(1, "[") {
                    let n = self.skip_brackets(1);
                    if self.at_punct_n(n, "(") {
                        let ty = self.type_specifier()?;
                        let args = self.call_args()?;
                        return Ok(self.mk_expr(ExprKind::Call { callee: Callee::Type(Box::new(ty)), args }, start));
                    }
                }
                let name = self.ident("identifier")?;
                Ok(self.mk_expr(ExprKind::Ident(name), start))
            }
            _ => Err(self.unexpected("expression")),
        }
    }
}

enum DeclOrFn {
    Decl(Declaration),
    Fn(FunctionDefinition),
}
