//! Preprocessor evaluation for one compilation variant (validation only).
//!
//! Parsing keeps every conditional branch and never expands macros. To check
//! types, validation needs the translation unit a compiler sees for one
//! concrete variant: this module evaluates `#if`/`#ifdef`/`#elif`, expands
//! object- and function-like macros (with C hide sets, so recursive macros
//! terminate), applies `#define`/`#undef`, and can resolve `#include` the way
//! Shaderc does (only in active branches). The result is a flat token text
//! plus a map from every output token back to its origin.
//!
//! The evaluation refuses to guess: anything whose outcome depends on the
//! implementation (an undefined identifier in `#if`, `defined` of an
//! implementation-defined `GL_*` extension macro, a macro invocation that
//! crosses a directive, stringification) makes the variant *indeterminate*,
//! and validation then skips its type-level checks.

use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use crate::diag::{Category, Diagnostic, LineIndex};
use crate::lexer::{lex, RawDirective, Tok, Token, MAX_SOURCE_BYTES};

const MAX_INCLUDE_DEPTH: usize = 64;
const MAX_FILES: usize = 1025;
const MAX_MACRO_DEPTH: usize = 64;
const MAX_MACRO_PARAMS: usize = 256;
const MAX_CONDITION_DEPTH: usize = 128;
use crate::literal::{classify, Number};

/// Where an output token comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Origin {
    /// Index into [`PpResult::files`].
    pub file: u32,
    /// Byte offset in that file's text.
    pub offset: u32,
    /// Outermost macro whose expansion produced the token.
    pub macro_name: Option<Rc<str>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum K {
    Ident,
    Number,
    Punct,
    Other,
}

#[derive(Clone, Debug)]
struct PTok {
    text: Rc<str>,
    kind: K,
    origin: Origin,
    /// Hide set: macros that must not be expanded again in this token.
    hs: Rc<Vec<Rc<str>>>,
    /// Painted: an identifier that was not expanded because it was in its
    /// own hide set must never be expanded later.
    painted: bool,
}

impl PTok {
    fn is(&self, p: &str) -> bool {
        self.kind == K::Punct && &*self.text == p
    }
}

#[derive(Clone, Debug)]
struct Macro {
    params: Option<Vec<String>>,
    body: Vec<(Rc<str>, K)>,
}

/// An include request from the preprocessor (Shaderc mode).
pub(crate) struct IncludeReq<'a> {
    pub path: &'a str,
    pub angle: bool,
    /// Index of the including pp file.
    pub from: &'a str,
}

type IncludeCallback<'a> = dyn FnMut(&IncludeReq<'_>) -> Result<(String, String), String> + 'a;

pub(crate) struct PpOptions<'a> {
    /// Macros defined before the first line (compiler predefined, Shaderc
    /// options). `None` value = empty replacement list.
    pub predefined: Vec<(String, Option<String>)>,
    /// Resolve active `#include` directives (Shaderc). Without it an active
    /// `#include` is an error.
    pub include: Option<&'a mut IncludeCallback<'a>>,
    /// An active `#moj_import` is an invalid directive (26.3 has no expander).
    pub moj_import_invalid: bool,
    /// Names whose definedness depends on the implementation (extension
    /// macros). Default: every `GL_*` name not listed in `predefined`.
    pub max_tokens: usize,
}

pub(crate) struct PpFile {
    pub id: String,
    pub text: String,
    pub parent: Option<(u32, u32)>,
    pub lines: LineIndex,
}

pub(crate) struct PpResult {
    pub text: String,
    /// `(output offset, origin)` for each output token, sorted by offset.
    pub map: Vec<(u32, Origin)>,
    pub files: Vec<PpFile>,
    /// Certain preprocessing errors: (origin, diagnostic without location).
    pub errors: Vec<(Origin, Diagnostic)>,
    /// Why the variant cannot be evaluated with certainty (empty = certain).
    pub indeterminate: Vec<(Origin, String)>,
}

impl PpResult {
    /// Origin of the output byte `off` (the token at or before it).
    pub fn origin_of(&self, off: u32) -> Option<&Origin> {
        let i = self
            .map
            .partition_point(|(o, _)| *o <= off)
            .checked_sub(1)?;
        Some(&self.map[i].1)
    }
}

struct Cond {
    /// This group is being emitted.
    active: bool,
    /// Some branch of the group was taken.
    taken: bool,
    /// The enclosing region is active.
    parent: bool,
    seen_else: bool,
}

struct Pp<'a, 'b> {
    opts: &'b mut PpOptions<'a>,
    macros: HashMap<String, Rc<Macro>>,
    files: Vec<PpFile>,
    out: String,
    map: Vec<(u32, Origin)>,
    errors: Vec<(Origin, Diagnostic)>,
    indeterminate: Vec<(Origin, String)>,
    budget: usize,
    depth: usize,
    bytes_left: usize,
    stopped: bool,
    paste_bytes_left: usize,
    /// Predefined names (known to be defined); every other `GL_*` name is
    /// implementation-dependent.
    known_gl: Vec<String>,
}

fn kind_of(t: &Tok) -> K {
    match t {
        Tok::Ident(_) => K::Ident,
        Tok::Number(_) => K::Number,
        Tok::Punct(_) => K::Punct,
        _ => K::Other,
    }
}

pub(crate) fn preprocess(root_id: &str, root: &str, opts: &mut PpOptions<'_>) -> PpResult {
    let budget = opts.max_tokens;
    let known_gl = opts
        .predefined
        .iter()
        .map(|(k, _)| k.clone())
        .filter(|k| k.starts_with("GL_"))
        .collect();
    let mut pp = Pp {
        opts,
        macros: HashMap::new(),
        files: Vec::new(),
        out: String::new(),
        map: Vec::new(),
        errors: Vec::new(),
        indeterminate: Vec::new(),
        budget,
        depth: 0,
        bytes_left: MAX_SOURCE_BYTES,
        stopped: false,
        paste_bytes_left: MAX_SOURCE_BYTES,
        known_gl,
    };
    let predefined = pp.opts.predefined.clone();
    for (k, v) in predefined {
        let body = v
            .map(|v| {
                lex(&v)
                    .tokens
                    .into_iter()
                    .map(|t| (Rc::from(t.text()), kind_of(&t.tok)))
                    .collect()
            })
            .unwrap_or_default();
        pp.macros.insert(k, Rc::new(Macro { params: None, body }));
    }
    pp.file(root_id, root, None);
    PpResult {
        text: pp.out,
        map: pp.map,
        files: pp.files,
        errors: pp.errors,
        indeterminate: pp.indeterminate,
    }
}

impl Pp<'_, '_> {
    fn origin(&self, file: u32, offset: u32) -> Origin {
        Origin {
            file,
            offset,
            macro_name: None,
        }
    }

    fn ptok(&self, t: &Token, file: u32) -> PTok {
        PTok {
            text: Rc::from(t.text()),
            kind: kind_of(&t.tok),
            origin: self.origin(file, t.span.start),
            hs: Rc::new(Vec::new()),
            painted: false,
        }
    }

    fn error(&mut self, o: Origin, cat: Category, code: &'static str, msg: String) {
        self.errors.push((o, Diagnostic::error(cat, code, msg)));
    }

    fn unsure(&mut self, o: Origin, why: String) {
        self.indeterminate.push((o, why));
    }

    fn file(&mut self, id: &str, text: &str, parent: Option<(u32, u32)>) {
        let file_limit = self.files.len() >= MAX_FILES || text.len() > self.bytes_left;
        if file_limit || self.depth > MAX_INCLUDE_DEPTH {
            // Point to the import in its parent. On an oversized root keep a
            // minimal origin record for the diagnostic mapper.
            let (file, offset) = parent.unwrap_or((0, 0));
            if parent.is_none() {
                self.files.push(PpFile {
                    id: id.to_owned(),
                    text: String::new(),
                    parent,
                    lines: LineIndex::new(""),
                });
            }
            let o = self.origin(file, offset);
            if file_limit {
                self.unsure(
                    o,
                    "validation exceeds the combined include size or file count limit".into(),
                );
            } else {
                self.error(
                    o,
                    Category::Preprocessing,
                    "include-depth",
                    format!("include nesting too deep at `{id}`"),
                );
            }
            self.stopped = true;
            return;
        }
        self.bytes_left -= text.len();
        let fi = self.files.len() as u32;
        self.files.push(PpFile {
            id: id.to_string(),
            text: text.to_string(),
            parent,
            lines: LineIndex::new(text),
        });
        let lexed = lex(text);
        if let Some(d) = lexed.diagnostics.into_iter().find(Diagnostic::is_error) {
            let offset = d.location.as_ref().map_or(0, |l| l.span.start);
            self.unsure(
                self.origin(fi, offset),
                format!("cannot tokenize the preprocessing input: {}", d.message),
            );
            return;
        }
        let toks = lexed.tokens;
        let mut stack: Vec<Cond> = Vec::new();
        let mut pending: Vec<PTok> = Vec::new();
        let active = |s: &[Cond]| s.last().map_or(true, |c| c.active);
        for t in &toks {
            if self.stopped {
                return;
            }
            let Tok::Directive(d) = &t.tok else {
                if active(&stack) {
                    pending.push(self.ptok(t, fi));
                }
                continue;
            };
            let o = self.origin(fi, d.span.start);
            match d.name.as_str() {
                "if" | "ifdef" | "ifndef" => {
                    let parent = active(&stack);
                    let v = if parent {
                        self.flush(&mut pending);
                        self.condition(d, fi)
                    } else {
                        Some(false)
                    };
                    let v = v.unwrap_or(false);
                    stack.push(Cond {
                        active: parent && v,
                        taken: v,
                        parent,
                        seen_else: false,
                    });
                }
                "elif" => {
                    let Some(top) = stack.last() else {
                        self.error(
                            o,
                            Category::Preprocessing,
                            "unbalanced-conditional",
                            "`#elif` without `#if`".into(),
                        );
                        continue;
                    };
                    let (parent, taken, seen_else) = (top.parent, top.taken, top.seen_else);
                    if seen_else {
                        self.error(
                            o,
                            Category::Preprocessing,
                            "elif-after-else",
                            "`#elif` after `#else`".into(),
                        );
                    }
                    if top.active {
                        self.flush(&mut pending);
                    }
                    let v = if parent && !taken {
                        self.condition(d, fi).unwrap_or(false)
                    } else {
                        false
                    };
                    let top = stack.last_mut().unwrap();
                    top.active = parent && v;
                    top.taken |= v;
                }
                "else" => {
                    let Some(top) = stack.last() else {
                        self.error(
                            o,
                            Category::Preprocessing,
                            "unbalanced-conditional",
                            "`#else` without `#if`".into(),
                        );
                        continue;
                    };
                    if top.active {
                        self.flush(&mut pending);
                    }
                    if top.seen_else {
                        self.error(
                            o,
                            Category::Preprocessing,
                            "else-after-else",
                            "second `#else`".into(),
                        );
                    }
                    let top = stack.last_mut().unwrap();
                    top.active = top.parent && !top.taken;
                    top.taken = true;
                    top.seen_else = true;
                }
                "endif" => {
                    if stack.last().is_some_and(|c| c.active) {
                        self.flush(&mut pending);
                    }
                    if stack.pop().is_none() {
                        self.error(
                            o,
                            Category::Preprocessing,
                            "unbalanced-conditional",
                            "`#endif` without `#if`".into(),
                        );
                    }
                }
                _ if !active(&stack) => {}
                name => {
                    self.flush(&mut pending);
                    self.directive(name, d, fi, o);
                }
            }
        }
        self.flush(&mut pending);
        if !stack.is_empty() {
            let o = self.origin(fi, text.len() as u32);
            self.error(
                o,
                Category::Preprocessing,
                "unterminated-conditional",
                format!("unterminated conditional in `{id}`"),
            );
        }
    }

    fn directive(&mut self, name: &str, d: &RawDirective, fi: u32, o: Origin) {
        match name {
            "" | "pragma" | "line" => {}
            "version" | "extension" => {
                let mut line = format!("#{name}");
                for t in &d.tokens {
                    line.push(' ');
                    line.push_str(t.text());
                }
                if !self.reserve_output(line.len() + 2, &o) {
                    return;
                }
                if !self.out.is_empty() && !self.out.ends_with('\n') {
                    self.out.push('\n');
                }
                self.map.push((self.out.len() as u32, o));
                self.out.push_str(&line);
                self.out.push('\n');
            }
            "define" => self.define(d, fi, o),
            "undef" => {
                if let Some(n) = d.tokens.first().and_then(|t| t.ident()) {
                    self.macros.remove(n);
                }
            }
            "error" => {
                let msg = format!("#error {}", d.rest_text);
                self.error(o, Category::Preprocessing, "error-directive", msg);
            }
            "include" | "moj_import" => {
                if name == "moj_import" && !self.opts.moj_import_invalid {
                    // Already expanded textually by the caller (<= 26.2); a
                    // remaining one is an expansion leftover.
                    self.unsure(o, "`#moj_import` left after import expansion".into());
                    return;
                }
                if name == "moj_import" {
                    self.error(
                        o,
                        Category::Minecraft,
                        "moj-import-unsupported",
                        "`#moj_import` is not processed by this Minecraft version (Shaderc `#include` only): invalid directive".into(),
                    );
                    return;
                }
                let Some(h) = &d.header else {
                    self.unsure(o, "`#include` with a macro operand".into());
                    return;
                };
                let req = IncludeReq {
                    path: &h.path,
                    angle: h.angle,
                    from: &self.files[fi as usize].id,
                };
                let r = match self.opts.include.as_mut() {
                    Some(f) => f(&req),
                    None => {
                        Err("`#include` is not supported in this compilation context".to_string())
                    }
                };
                match r {
                    Ok((id, text)) => {
                        self.depth += 1;
                        crate::grow(|| self.file(&id, &text, Some((fi, d.span.start))));
                        self.depth -= 1;
                    }
                    Err(e) => self.error(
                        o,
                        Category::Minecraft,
                        "unresolved-include",
                        format!("`#include` target does not resolve: {e}"),
                    ),
                }
            }
            other => {
                let other = other.to_string();
                self.error(
                    o,
                    Category::Preprocessing,
                    "invalid-directive",
                    format!("invalid directive `#{other}`"),
                );
            }
        }
    }

    fn define(&mut self, d: &RawDirective, fi: u32, o: Origin) {
        let Some(name) = d.tokens.first().and_then(|t| t.ident()).map(str::to_string) else {
            self.error(
                o,
                Category::Preprocessing,
                "bad-define",
                "`#define` without a macro name".into(),
            );
            return;
        };
        let mut rest = &d.tokens[1..];
        let mut params = None;
        if rest
            .first()
            .is_some_and(|t| t.is_punct("(") && !t.ws_before)
        {
            let mut ps = Vec::new();
            let mut i = 1;
            loop {
                match rest.get(i) {
                    Some(t) if t.is_punct(")") => {
                        i += 1;
                        break;
                    }
                    Some(t) if t.ident().is_some() => {
                        if ps.len() == MAX_MACRO_PARAMS {
                            self.unsure(
                                o,
                                "macro parameter count exceeds the validation limit".into(),
                            );
                            return;
                        }
                        ps.push(t.text().to_string());
                        i += 1;
                        if rest.get(i).is_some_and(|t| t.is_punct(",")) {
                            i += 1;
                        }
                    }
                    _ => {
                        self.error(
                            o,
                            Category::Preprocessing,
                            "bad-define",
                            format!("malformed parameter list of macro `{name}`"),
                        );
                        return;
                    }
                }
            }
            rest = &rest[i..];
            params = Some(ps);
        }
        let body: Vec<(Rc<str>, K)> = rest
            .iter()
            .map(|t| (Rc::from(t.text()), kind_of(&t.tok)))
            .collect();
        if let Some(ps) = &params {
            for (i, (t, _)) in body.iter().enumerate() {
                if &**t == "#"
                    && body
                        .get(i + 1)
                        .is_some_and(|n| ps.iter().any(|p| **p == *n.0))
                {
                    self.unsure(
                        self.origin(fi, d.span.start),
                        format!("stringification in macro `{name}`"),
                    );
                }
            }
        }
        let m = Macro { params, body };
        if let Some(old) = self.macros.get(&name) {
            let same = old.params == m.params
                && old
                    .body
                    .iter()
                    .map(|b| &b.0)
                    .eq(m.body.iter().map(|b| &b.0));
            if !same {
                self.error(
                    o,
                    Category::Preprocessing,
                    "macro-redefined",
                    format!("macro `{name}` redefined with a different replacement list"),
                );
            }
        }
        self.macros.insert(name, Rc::new(m));
    }

    /// Evaluate the condition of `#if`/`#ifdef`/`#ifndef`/`#elif`.
    /// `None`: indeterminate (already recorded).
    fn condition(&mut self, d: &RawDirective, fi: u32) -> Option<bool> {
        let o = self.origin(fi, d.span.start);
        match d.name.as_str() {
            "ifdef" | "ifndef" => {
                let n = d.tokens.first().and_then(|t| t.ident())?.to_string();
                let def = self.is_defined(&n, &o)?;
                Some(def == (d.name == "ifdef"))
            }
            _ => {
                // Replace `defined X` / `defined(X)` first.
                let toks: Vec<PTok> = d.tokens.iter().map(|t| self.ptok(t, fi)).collect();
                let toks = self.replace_defined(toks, &o)?;
                let expanded = self.expand(toks.into(), &o, true, 0)?;
                let expanded = self.replace_defined(expanded, &o)?;
                let mut ev = Eval { t: &expanded, i: 0 };
                match ev.expr(0) {
                    Ok(v) if ev.i == expanded.len() => Some(v != 0),
                    Ok(_) | Err(EvalErr::Syntax) => {
                        self.error(
                            o,
                            Category::Preprocessing,
                            "bad-condition",
                            "malformed `#if` expression".into(),
                        );
                        None
                    }
                    Err(EvalErr::Unsure(why)) => {
                        self.unsure(o, why);
                        None
                    }
                }
            }
        }
    }

    fn is_defined(&mut self, n: &str, o: &Origin) -> Option<bool> {
        if self.macros.contains_key(n) || matches!(n, "__LINE__" | "__FILE__" | "__VERSION__") {
            return Some(true);
        }
        if n.starts_with("GL_") && !self.known_gl.iter().any(|k| k == n) {
            self.unsure(
                o.clone(),
                format!("`{n}` is defined by the implementation (extension macro)"),
            );
            return None;
        }
        Some(false)
    }

    fn replace_defined(&mut self, toks: Vec<PTok>, o: &Origin) -> Option<Vec<PTok>> {
        let mut out = Vec::with_capacity(toks.len());
        let mut i = 0;
        while i < toks.len() {
            if toks[i].kind == K::Ident && &*toks[i].text == "defined" {
                let (name, next) = if toks.get(i + 1).is_some_and(|t| t.is("(")) {
                    match (toks.get(i + 2), toks.get(i + 3)) {
                        (Some(n), Some(c)) if n.kind == K::Ident && c.is(")") => {
                            (n.text.clone(), i + 4)
                        }
                        _ => return self.bad_defined(o),
                    }
                } else {
                    match toks.get(i + 1) {
                        Some(n) if n.kind == K::Ident => (n.text.clone(), i + 2),
                        _ => return self.bad_defined(o),
                    }
                };
                let v = self.is_defined(&name, o)?;
                let mut t = toks[i].clone();
                t.text = Rc::from(if v { "1" } else { "0" });
                t.kind = K::Number;
                out.push(t);
                i = next;
            } else {
                out.push(toks[i].clone());
                i += 1;
            }
        }
        Some(out)
    }

    fn bad_defined(&mut self, o: &Origin) -> Option<Vec<PTok>> {
        self.error(
            o.clone(),
            Category::Preprocessing,
            "bad-condition",
            "malformed `defined` operator".into(),
        );
        None
    }

    /// Expand and emit pending text tokens.
    fn reserve_output(&mut self, len: usize, o: &Origin) -> bool {
        if len <= MAX_SOURCE_BYTES - self.out.len() {
            return true;
        }
        self.unsure(
            o.clone(),
            "preprocessed validation output exceeds 4 MiB".into(),
        );
        self.stopped = true;
        false
    }

    fn flush(&mut self, pending: &mut Vec<PTok>) {
        if pending.is_empty() {
            return;
        }
        let toks = std::mem::take(pending);
        let o = toks[0].origin.clone();
        if let Some(out) = self.expand(toks.into(), &o, false, 0) {
            for t in out {
                if !self.reserve_output(t.text.len() + 1, &t.origin) {
                    return;
                }
                if !self.out.is_empty() && !self.out.ends_with('\n') {
                    self.out.push(' ');
                }
                self.map.push((self.out.len() as u32, t.origin.clone()));
                self.out.push_str(&t.text);
            }
        }
    }

    fn special(&self, t: &PTok) -> Option<String> {
        match &*t.text {
            "__VERSION__" => Some(self.version_number().to_string()),
            _ => None,
        }
    }

    fn version_number(&self) -> u32 {
        // First `#version` of the output.
        self.out
            .lines()
            .find_map(|l| {
                l.strip_prefix("#version ")
                    .and_then(|r| r.split(' ').next())
                    .and_then(|n| n.parse().ok())
            })
            .unwrap_or(110)
    }

    /// Prosser's macro expansion with hide sets. `None` if the result is
    /// not certain (recorded) or the budget is exhausted.
    fn expand(
        &mut self,
        mut input: VecDeque<PTok>,
        o: &Origin,
        in_if: bool,
        depth: usize,
    ) -> Option<Vec<PTok>> {
        if depth >= MAX_MACRO_DEPTH {
            self.unsure(
                o.clone(),
                "macro argument nesting exceeds the validation limit".into(),
            );
            return None;
        }
        let mut out = Vec::new();
        while let Some(t) = input.pop_front() {
            if self.budget == 0 {
                self.stopped = true;
                self.unsure(
                    o.clone(),
                    "macro expansion exceeds the validation size limit".into(),
                );
                return None;
            }
            self.budget -= 1;
            if t.kind != K::Ident || t.painted {
                out.push(t);
                continue;
            }
            if in_if && &*t.text == "defined" {
                // Produced by a macro expansion inside `#if`: handled by the caller.
                out.push(t);
                continue;
            }
            if matches!(&*t.text, "__LINE__" | "__FILE__") {
                self.unsure(
                    t.origin.clone(),
                    format!(
                        "source-location macro `{}` needs compiler line mapping",
                        t.text
                    ),
                );
                return None;
            }
            if let Some(v) = self.special(&t) {
                out.push(PTok {
                    text: Rc::from(v.as_str()),
                    kind: K::Number,
                    ..t
                });
                continue;
            }
            let Some(m) = self.macros.get(&*t.text).cloned() else {
                if t.text.starts_with("GL_") {
                    self.unsure(
                        t.origin.clone(),
                        format!("implementation-defined macro `{}`", t.text),
                    );
                    return None;
                }
                out.push(t);
                continue;
            };
            if t.hs.contains(&t.text) {
                out.push(PTok { painted: true, ..t });
                continue;
            }
            if t.hs.len() >= MAX_MACRO_DEPTH {
                self.unsure(
                    t.origin.clone(),
                    "macro expansion nesting exceeds the validation limit".into(),
                );
                return None;
            }
            let mname = t.text.clone();
            let mo = Origin {
                macro_name: t.origin.macro_name.clone().or(Some(mname.clone())),
                ..t.origin.clone()
            };
            if m.body.len() > self.budget {
                self.unsure(
                    o.clone(),
                    "macro expansion exceeds the validation size limit".into(),
                );
                self.stopped = true;
                return None;
            }
            match &m.params {
                None => {
                    let mut hs = (*t.hs).clone();
                    hs.push(mname.clone());
                    let hs = Rc::new(hs);
                    let body: Vec<PTok> = m
                        .body
                        .iter()
                        .map(|(s, k)| PTok {
                            text: s.clone(),
                            kind: *k,
                            origin: mo.clone(),
                            hs: hs.clone(),
                            painted: false,
                        })
                        .collect();
                    self.enqueue(body, &mut input, &mo)?;
                }
                Some(params) => {
                    if !input.front().is_some_and(|n| n.is("(")) {
                        if input.is_empty() && !in_if {
                            self.unsure(
                                t.origin.clone(),
                                format!(
                                    "function-like macro `{}` at the end of a text run",
                                    t.text
                                ),
                            );
                            return None;
                        }
                        out.push(t);
                        continue;
                    }
                    input.pop_front();
                    // Collect arguments.
                    let mut args: Vec<Vec<PTok>> = vec![Vec::new()];
                    let mut arg_depth = 0usize;
                    let rparen;
                    loop {
                        let Some(a) = input.pop_front() else {
                            self.unsure(
                                t.origin.clone(),
                                format!("unterminated invocation of macro `{}`", t.text),
                            );
                            return None;
                        };
                        self.budget = match self.budget.checked_sub(1) {
                            Some(remaining) => remaining,
                            None => {
                                self.unsure(
                                    o.clone(),
                                    "macro argument exceeds the validation size limit".into(),
                                );
                                self.stopped = true;
                                return None;
                            }
                        };
                        if a.is("(") {
                            arg_depth += 1;
                        } else if a.is(")") {
                            if arg_depth == 0 {
                                rparen = a;
                                break;
                            }
                            arg_depth -= 1;
                        } else if a.is(",") && arg_depth == 0 {
                            args.push(Vec::new());
                            continue;
                        }
                        args.last_mut().unwrap().push(a);
                    }
                    if params.is_empty() && args.len() == 1 && args[0].is_empty() {
                        args.clear();
                    }
                    if args.len() != params.len() {
                        self.error(
                            t.origin.clone(),
                            Category::Preprocessing,
                            "macro-arguments",
                            format!(
                                "macro `{}` expects {} argument(s), got {}",
                                t.text,
                                params.len(),
                                args.len()
                            ),
                        );
                        return None;
                    }
                    let mut hs: Vec<Rc<str>> =
                        t.hs.iter()
                            .filter(|h| rparen.hs.contains(h))
                            .cloned()
                            .collect();
                    hs.push(mname.clone());
                    let hs = Rc::new(hs);
                    // Substitute.
                    let mut body: Vec<PTok> = Vec::new();
                    for (bi, (s, k)) in m.body.iter().enumerate() {
                        if body.len() >= self.budget {
                            self.unsure(
                                o.clone(),
                                "macro expansion exceeds the validation size limit".into(),
                            );
                            self.stopped = true;
                            return None;
                        }
                        let pasted = m.body.get(bi + 1).is_some_and(|n| &*n.0 == "##")
                            || (bi > 0 && &*m.body[bi - 1].0 == "##");
                        if let Some(pi) = (*k == K::Ident)
                            .then(|| params.iter().position(|p| **p == **s))
                            .flatten()
                        {
                            let arg = if pasted {
                                Some(args[pi].clone())
                            } else {
                                crate::grow(|| {
                                    self.expand(args[pi].clone().into(), o, in_if, depth + 1)
                                })
                            };
                            let arg = arg?;
                            if body.len() + arg.len() > self.budget {
                                self.stopped = true;
                                self.unsure(
                                    o.clone(),
                                    "macro expansion exceeds the validation size limit".into(),
                                );
                                return None;
                            }
                            if pasted && arg.is_empty() {
                                self.unsure(o.clone(), "token paste with an empty argument".into());
                                return None;
                            }
                            for a in arg {
                                let mut hs2 = (*a.hs).clone();
                                for h in hs.iter() {
                                    if !hs2.contains(h) {
                                        hs2.push(h.clone());
                                    }
                                }
                                body.push(PTok {
                                    origin: mo.clone(),
                                    hs: Rc::new(hs2),
                                    ..a
                                });
                            }
                        } else {
                            body.push(PTok {
                                text: s.clone(),
                                kind: *k,
                                origin: mo.clone(),
                                hs: hs.clone(),
                                painted: false,
                            });
                        }
                    }
                    self.enqueue(body, &mut input, &mo)?;
                }
            }
        }
        Some(out)
    }

    fn enqueue(&mut self, body: Vec<PTok>, input: &mut VecDeque<PTok>, o: &Origin) -> Option<()> {
        if body.len() + input.len() > self.budget {
            self.unsure(
                o.clone(),
                "macro expansion exceeds the validation size limit".into(),
            );
            self.stopped = true;
            return None;
        }
        // Charge substitution work as well as consuming its resulting tokens:
        // token pasting can collapse a large replacement list to one token.
        self.budget -= body.len();
        let body = self.paste(body, o)?;
        for token in body.into_iter().rev() {
            input.push_front(token);
        }
        Some(())
    }

    /// Apply `##` token pasting.
    fn paste(&mut self, body: Vec<PTok>, o: &Origin) -> Option<Vec<PTok>> {
        if !body.iter().any(|t| t.is("##")) {
            return Some(body);
        }
        let mut out: Vec<PTok> = Vec::new();
        let mut i = 0;
        while i < body.len() {
            if body[i].is("##") {
                let (Some(l), Some(r)) = (out.pop(), body.get(i + 1)) else {
                    self.error(
                        o.clone(),
                        Category::Preprocessing,
                        "bad-paste",
                        "`##` at the edge of a replacement list".into(),
                    );
                    return None;
                };
                let bytes = l.text.len() + r.text.len();
                if bytes > 64 * 1024 || bytes > self.paste_bytes_left {
                    self.unsure(
                        o.clone(),
                        "macro token pasting exceeds the validation size limit".into(),
                    );
                    return None;
                }
                self.paste_bytes_left -= bytes;
                let text = format!("{}{}", l.text, r.text);
                let lx = lex(&text).tokens;
                if lx.len() != 1 {
                    self.error(
                        o.clone(),
                        Category::Preprocessing,
                        "bad-paste",
                        format!("pasting does not give a valid token: `{text}`"),
                    );
                    return None;
                }
                out.push(PTok {
                    text: Rc::from(text.as_str()),
                    kind: kind_of(&lx[0].tok),
                    ..l
                });
                i += 2;
            } else {
                out.push(body[i].clone());
                i += 1;
            }
        }
        Some(out)
    }
}

enum EvalErr {
    Syntax,
    Unsure(String),
}

/// Evaluate the common signed 32-bit subset of preprocessor arithmetic.
struct Eval<'a> {
    t: &'a [PTok],
    i: usize,
}

impl Eval<'_> {
    fn peek(&self) -> Option<&PTok> {
        self.t.get(self.i)
    }
    fn eat(&mut self, p: &str) -> bool {
        if self.peek().is_some_and(|t| t.is(p)) {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn expr(&mut self, depth: usize) -> Result<i32, EvalErr> {
        let c = crate::grow(|| self.binary(0, depth))?;
        if self.eat("?") {
            let a = crate::grow(|| self.expr(depth + 1))?;
            if !self.eat(":") {
                return Err(EvalErr::Syntax);
            }
            let b = crate::grow(|| self.expr(depth + 1))?;
            return Ok(if c != 0 { a } else { b });
        }
        Ok(c)
    }
    fn prec(p: &str) -> Option<u8> {
        Some(match p {
            "||" => 1,
            "&&" => 2,
            "|" => 3,
            "^" => 4,
            "&" => 5,
            "==" | "!=" => 6,
            "<" | ">" | "<=" | ">=" => 7,
            "<<" | ">>" => 8,
            "+" | "-" => 9,
            "*" | "/" | "%" => 10,
            _ => return None,
        })
    }
    fn binary(&mut self, min: u8, depth: usize) -> Result<i32, EvalErr> {
        let mut l = self.unary(depth)?;
        while let Some(t) = self.peek() {
            if t.kind != K::Punct {
                break;
            }
            let op = t.text.clone();
            let Some(p) = Self::prec(&op) else { break };
            if p < min {
                break;
            }
            self.i += 1;
            let r = self.binary(p + 1, depth)?;
            let overflow = || {
                EvalErr::Unsure(format!(
                    "overflow or implementation-dependent arithmetic in `#if`: {l} {op} {r}"
                ))
            };
            l = match &*op {
                "||" => i32::from(l != 0 || r != 0),
                "&&" => i32::from(l != 0 && r != 0),
                "|" => l | r,
                "^" => l ^ r,
                "&" => l & r,
                "==" => i32::from(l == r),
                "!=" => i32::from(l != r),
                "<" => i32::from(l < r),
                ">" => i32::from(l > r),
                "<=" => i32::from(l <= r),
                ">=" => i32::from(l >= r),
                "<<" if l >= 0 && (0..31).contains(&r) && l <= i32::MAX >> r => l << r,
                ">>" if l >= 0 && (0..31).contains(&r) => l >> r,
                "<<" | ">>" => return Err(overflow()),
                "+" => l.checked_add(r).ok_or_else(overflow)?,
                "-" => l.checked_sub(r).ok_or_else(overflow)?,
                "*" => l.checked_mul(r).ok_or_else(overflow)?,
                "/" => l.checked_div(r).ok_or_else(overflow)?,
                _ => l.checked_rem(r).ok_or_else(overflow)?,
            };
        }
        Ok(l)
    }
    fn unary(&mut self, depth: usize) -> Result<i32, EvalErr> {
        if depth >= MAX_CONDITION_DEPTH {
            return Err(EvalErr::Unsure(
                "`#if` nesting exceeds the validation limit".into(),
            ));
        }
        let Some(t) = self.peek().cloned() else {
            return Err(EvalErr::Syntax);
        };
        self.i += 1;
        match (t.kind, &*t.text) {
            (K::Punct, "(") => {
                let v = crate::grow(|| self.expr(depth + 1))?;
                if !self.eat(")") {
                    return Err(EvalErr::Syntax);
                }
                Ok(v)
            }
            (K::Punct, "-") => crate::grow(|| self.unary(depth + 1))?
                .checked_neg()
                .ok_or_else(|| EvalErr::Unsure("overflow in `#if` unary negation".into())),
            (K::Punct, "+") => crate::grow(|| self.unary(depth + 1)),
            (K::Punct, "!") => Ok(i32::from(crate::grow(|| self.unary(depth + 1))? == 0)),
            (K::Punct, "~") => Ok(!crate::grow(|| self.unary(depth + 1))?),
            (K::Number, s) => match classify(s) {
                Ok(Number::Int(i)) => match i.value {
                    Some(v) if !i.unsigned && v <= i32::MAX as u32 => Ok(v as i32),
                    _ => Err(EvalErr::Unsure(format!(
                        "integer `{s}` outside signed validation range in `#if`"
                    ))),
                },
                _ => Err(EvalErr::Unsure(format!("non-integer `{s}` in `#if`"))),
            },
            (K::Ident, s) => Err(EvalErr::Unsure(format!(
                "undefined identifier `{s}` in `#if` (compilers disagree: 0 or an error)"
            ))),
            _ => Err(EvalErr::Syntax),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(src: &str) -> PpResult {
        let mut o = PpOptions {
            predefined: vec![],
            include: None,
            moj_import_invalid: false,
            max_tokens: 100_000,
        };
        preprocess("t", src, &mut o)
    }

    #[test]
    fn conditionals_and_macros() {
        let r = run("#version 150\n#define A 2\n#define F(x) (x*A)\n#if A > 1 && defined(F)\nint a = F(3);\n#else\nint b;\n#endif\n");
        assert!(r.errors.is_empty() && r.indeterminate.is_empty());
        assert_eq!(r.text, "#version 150\nint a = ( 3 * 2 ) ;");
    }

    #[test]
    fn recursion_terminates() {
        let r = run("#define a a b\n#define b a\nint x = a;\n");
        assert_eq!(r.text, "int x = a a ;");
    }

    #[test]
    fn indeterminate() {
        assert!(!run("#if FOO\n#endif\n").indeterminate.is_empty());
        assert!(!run("#ifdef GL_ARB_foo\n#endif\n").indeterminate.is_empty());
        assert!(run("#ifdef FOO\n#endif\n").indeterminate.is_empty());
    }

    #[test]
    fn redefinition() {
        assert_eq!(run("#define A 1\n#define A 2\n").errors.len(), 1);
        assert!(run("#define A 1\n#define A 1\n").errors.is_empty());
    }

    #[test]
    fn paste() {
        assert_eq!(run("#define C(a,b) a##b\nint C(x,y);\n").text, "int xy ;");
    }
}
