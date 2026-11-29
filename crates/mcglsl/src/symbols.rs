//! Per-file scope analysis and symbol resolution (used by the obfuscator).
//!
//! The analysis is purely syntactic (no types) and works on the AST with all
//! preprocessor branches. For every identifier occurrence it decides whether
//! it refers to a *local* symbol (parameter, local variable, local struct
//! type, macro parameter) or to a *global-scope name* (anything at file scope,
//! macros, built-ins, unresolved names). Global-scope names are identified by
//! their spelling; the obfuscator unifies them across the files of each
//! translation unit.
//!
//! Scoping follows GLSL 4.60 §4.2: function parameters and the function body
//! share a scope; compound statements, `for`/`while` headers and the
//! sub-statements of `if`/loops open scopes; a declared name is visible after
//! its declarator.
//!
//! Conditional compilation: branches of one `#if` group are mutually
//! exclusive. Declarations of one name in one scope (e.g. in `#ifdef`/`#else`)
//! are merged into one symbol. A reference that follows a conditional
//! declaration (outside the declaring branch) may, in some variant, resolve to
//! the declaration *or* to whatever the name resolves to without it; both
//! symbols are then unified (they must keep one common name). Self references
//! inside a declarator (`float x = x;`, whose meaning depends on the exact
//! scoping rule) are unified the same way.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crate::ast::*;
use crate::diag::Span;
use crate::lexer::{Tok, Token};
use crate::visit::{walk, IdentRole, Visit};

/// What an identifier occurrence refers to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Target {
    /// Index into [`FileSymbols::locals`].
    Local(u32),
    /// A global-scope name (spelled as the occurrence).
    Global,
}

/// An identifier occurrence and its resolved symbol within the file.
#[derive(Clone, Debug)]
pub struct Occ {
    /// AST identifier or preprocessor token ID.
    pub id: NodeId,
    /// Original identifier spelling.
    pub name: String,
    /// Local symbol index or global-scope name classification.
    pub target: Target,
    /// Occurrence is a directive token (macro body, `#if` condition).
    pub pp: bool,
    /// Location of the occurrence in the original source.
    pub span: Span,
    /// Innermost local scope containing the occurrence (`None` at file scope
    /// and for directive tokens).
    pub scope: Option<u32>,
    /// Name of the macro whose body contains this token.
    pub macro_body: Option<String>,
}

/// Kind of declaration that introduces a local symbol.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LocalKind {
    /// Block-scope variable.
    Variable,
    /// Parameter of a function definition.
    Parameter,
    /// Parameter name of a function prototype (declaration without body).
    PrototypeParameter,
    /// Struct type declared in a local scope.
    StructType,
    /// Formal parameter of a function-like macro.
    MacroParameter,
}

/// A symbol declared in a local scope.
#[derive(Clone, Debug)]
pub struct Local {
    /// Original declaration name.
    pub name: String,
    /// Index of the declaring scope in [`FileSymbols::scope_parent`].
    pub scope: u32,
    /// How the symbol was declared.
    pub kind: LocalKind,
    /// Location of the declaration name in the original source.
    pub span: Span,
}

/// A field (struct member) occurrence: declaration or `.name` access.
#[derive(Clone, Debug)]
pub struct FieldOcc {
    /// AST identifier ID.
    pub id: NodeId,
    /// Original member or selector spelling.
    pub name: String,
    /// Index into [`FileSymbols::structs`] for member declarations.
    pub decl_struct: Option<u32>,
}

/// Names declared by a struct and its members.
#[derive(Clone, Debug, Default)]
pub struct StructInfo {
    /// Declared type name, if the struct is named.
    pub name: Option<String>,
    /// Member spellings in declaration order.
    pub members: Vec<String>,
    /// Declared as the type of an interface variable (anonymous struct with
    /// a storage qualifier).
    pub interface: bool,
}

/// What a file says about one global-scope name.
#[derive(Clone, Debug, Default)]
pub struct GlobalInfo {
    /// Declared at file scope (variable, function, struct, block) or defined as a macro.
    pub declared: bool,
    /// Declared as a function or function prototype.
    pub function: bool,
    /// Introduced by a `#define` directive in the file.
    pub macro_defined: bool,
    /// Declared with a storage qualifier other than `const` (`uniform`, `in`,
    /// `out`, `buffer`, ...), as an interface block name/instance, as a
    /// subroutine, or used as the type of such a declaration.
    pub interface: bool,
    /// Declared as a plain interface input, making it a candidate varying.
    pub varying_in: bool,
    /// Declared as a plain interface output, making it a candidate varying.
    pub varying_out: bool,
    /// Any other interface reason (uniform, block, attribute, ...).
    pub interface_other: bool,
    /// Used in `#ifdef`, `#ifndef`, `defined` or an `#if` expression.
    pub condition: bool,
    /// Occurs in a macro body, `#line` or macro-form import.
    pub directive_token: bool,
    /// Occurs in a raw (unparsed) branch.
    pub raw: bool,
    /// Used as a type name.
    pub type_ref: bool,
}

/// Syntactic scope and identifier analysis of one parsed shader file.
#[derive(Clone, Debug, Default)]
pub struct FileSymbols {
    /// Resolved local and global identifier occurrences.
    pub occs: Vec<Occ>,
    /// Symbols declared in local scopes.
    pub locals: Vec<Local>,
    /// Parent of each scope (`None` for function / prototype / macro roots).
    pub scope_parent: Vec<Option<u32>>,
    /// Pairs that must be renamed together.
    pub unions: Vec<(u32, UnionWith)>,
    /// Struct member declarations and field selectors.
    pub fields: Vec<FieldOcc>,
    /// Struct declarations found in the file.
    pub structs: Vec<StructInfo>,
    /// File-level declarations and references grouped by original spelling.
    pub globals: BTreeMap<String, GlobalInfo>,
    /// Interface block member names (never renamed).
    pub block_members: BTreeSet<String>,
    /// Names whose every occurrence in a translation unit must keep one
    /// spelling (macro names, names in directive tokens, conditions, raw
    /// branches).
    pub pinned: BTreeSet<String>,
    /// A macro body uses `##` (token pasting) or `#`.
    pub token_paste: bool,
    /// The file has a macro-form import (`#include MACRO`).
    pub import_tokens: bool,
    /// Every identifier spelling in the file, including fields, layout names
    /// and raw tokens.
    pub all_names: BTreeSet<String>,
}

/// A symbol that must share the same spelling as a local in every variant.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum UnionWith {
    /// Another local, indexed into [`FileSymbols::locals`].
    Local(u32),
    /// A global-scope symbol, identified by spelling.
    Global(String),
}

type BranchPath = Vec<(u32, u32)>;

#[derive(Default)]
struct ScopeFrame {
    id: u32,
    /// name -> (local, branch paths of its declarations in this scope)
    names: HashMap<String, (u32, Vec<BranchPath>)>,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum Visibility {
    Definite,
    Maybe,
    Invisible,
}

fn visibility(decl: &BranchPath, at: &BranchPath) -> Visibility {
    for (k, d) in decl.iter().enumerate() {
        match at.get(k) {
            Some(a) if a == d => continue,
            Some(a) if a.0 == d.0 => return Visibility::Invisible,
            _ => return Visibility::Maybe,
        }
    }
    Visibility::Definite
}

/// True if the declarations `paths` cover every branch of one `#if ...
/// #else` group that is closed at `at` (each declared directly in its branch,
/// on the reference's own branch path), so exactly one is always active.
fn exhaustive(paths: &[BranchPath], at: &BranchPath, shape: &[(u32, bool)]) -> bool {
    let mut by_cond: HashMap<u32, Vec<u32>> = HashMap::new();
    for p in paths {
        let Some((last, prefix)) = p.split_last() else { continue };
        if prefix.len() <= at.len() && at[..prefix.len()] == *prefix && at.get(prefix.len()).map_or(true, |a| a.0 != last.0) {
            by_cond.entry(last.0).or_default().push(last.1);
        }
    }
    by_cond.into_iter().any(|(c, mut idx)| {
        idx.sort_unstable();
        idx.dedup();
        shape.get(c as usize).is_some_and(|&(n, has_else)| has_else && idx.len() as u32 == n)
    })
}

struct Analyzer {
    out: FileSymbols,
    scopes: Vec<ScopeFrame>,
    path: BranchPath,
    pending: (u32, u32),
    last_at_depth: Vec<(u32, u32)>,
    next_cond: u32,
    in_block: bool,
    anonymous_block: bool,
    struct_stack: Vec<u32>,
    /// Occurrence indices recorded while a declarator is being visited.
    capture: Option<Vec<usize>>,
    cur_macro: Option<String>,
    /// Per conditional group: number of branches and whether it has `#else`.
    cond_shape: Vec<(u32, bool)>,
}

const STORAGE: &[&str] = &["uniform", "in", "out", "inout", "attribute", "varying", "buffer", "shared", "patch"];

fn qualifier_words(qs: &[Qualifier]) -> Vec<&str> {
    qs.iter()
        .filter_map(|q| match q {
            Qualifier::Keyword(k) => Some(k.as_str()),
            _ => None,
        })
        .collect()
}

fn has_subroutine(qs: &[Qualifier]) -> bool {
    qs.iter().any(|q| matches!(q, Qualifier::Subroutine(_)))
}

impl Analyzer {
    fn global(&mut self, name: &str) -> &mut GlobalInfo {
        self.out.globals.entry(name.to_string()).or_default()
    }

    fn at_file_scope(&self) -> bool {
        self.scopes.is_empty()
    }

    fn push_occ(&mut self, id: NodeId, name: &str, target: Target, pp: bool, span: Span) {
        self.out.all_names.insert(name.to_string());
        if target == Target::Global {
            self.out.globals.entry(name.to_string()).or_default();
        }
        let i = self.out.occs.len();
        let scope = if pp { None } else { self.scopes.last().map(|s| s.id) };
        let macro_body = if pp { self.cur_macro.clone() } else { None };
        self.out.occs.push(Occ { id, name: name.to_string(), target, pp, span, scope, macro_body });
        if let Some(c) = &mut self.capture {
            c.push(i);
        }
    }

    fn new_scope(&mut self, root: bool) {
        let parent = if root { None } else { self.scopes.last().map(|s| s.id) };
        let id = self.out.scope_parent.len() as u32;
        self.out.scope_parent.push(parent);
        self.scopes.push(ScopeFrame { id, names: HashMap::new() });
    }

    /// Declare a local in the innermost scope; returns its index.
    fn declare_local(&mut self, ident: &Ident, kind: LocalKind) -> u32 {
        let path = self.path.clone();
        let frame = self.scopes.last_mut().expect("local declaration outside a scope");
        let l = if let Some((l, paths)) = frame.names.get_mut(&ident.name) {
            paths.push(path);
            *l
        } else {
            let l = self.out.locals.len() as u32;
            self.out.locals.push(Local { name: ident.name.clone(), scope: frame.id, kind, span: ident.span });
            frame.names.insert(ident.name.clone(), (l, vec![path]));
            l
        };
        self.push_occ(ident.id, &ident.name, Target::Local(l), false, ident.span);
        l
    }

    /// Resolve `name` from scope index `from` (exclusive upper bound) outward.
    fn resolve_from(&mut self, name: &str, from: usize) -> Target {
        let mut i = from;
        while i > 0 {
            i -= 1;
            if let Some((l, paths)) = self.scopes[i].names.get(name) {
                let l = *l;
                let mut vis = Visibility::Invisible;
                for p in paths {
                    match visibility(p, &self.path) {
                        Visibility::Definite => {
                            vis = Visibility::Definite;
                            break;
                        }
                        Visibility::Maybe => vis = Visibility::Maybe,
                        Visibility::Invisible => {}
                    }
                }
                if vis == Visibility::Maybe && exhaustive(paths, &self.path, &self.cond_shape) {
                    vis = Visibility::Definite;
                }
                match vis {
                    Visibility::Definite => return Target::Local(l),
                    Visibility::Maybe => {
                        let outer = self.resolve_from(name, i);
                        let with = match outer {
                            Target::Local(o) => UnionWith::Local(o),
                            Target::Global => UnionWith::Global(name.to_string()),
                        };
                        self.out.unions.push((l, with));
                        return Target::Local(l);
                    }
                    Visibility::Invisible => {}
                }
            }
        }
        Target::Global
    }

    fn reference(&mut self, ident: &Ident) {
        let t = self.resolve_from(&ident.name, self.scopes.len());
        self.push_occ(ident.id, &ident.name, t, false, ident.span);
    }

    /// Declare a variable after visiting its array spec / initializer.
    fn declarator(&mut self, name: &Ident, visit_rest: impl FnOnce(&mut Self)) {
        let outer_capture = self.capture.replace(Vec::new());
        visit_rest(self);
        let captured = std::mem::replace(&mut self.capture, outer_capture).unwrap_or_default();
        if let Some(c) = &mut self.capture {
            c.extend(captured.iter().copied());
        }
        if self.at_file_scope() {
            self.global(&name.name).declared = true;
            self.push_occ(name.id, &name.name, Target::Global, false, name.span);
            return;
        }
        let l = self.declare_local(name, LocalKind::Variable);
        for i in captured {
            let o = &self.out.occs[i];
            if o.name == name.name {
                let with = match o.target {
                    Target::Local(x) => UnionWith::Local(x),
                    Target::Global => UnionWith::Global(o.name.clone()),
                };
                if with != UnionWith::Local(l) {
                    self.out.unions.push((l, with));
                }
            }
        }
    }

    fn pp_names(&mut self, toks: &[PpToken], params: &HashMap<String, u32>, role: PpRole) {
        for t in toks {
            if t.kind != PpTokenKind::Ident {
                if t.text == "##" || t.text == "#" {
                    self.out.token_paste = true;
                }
                continue;
            }
            if t.text == "defined" {
                continue;
            }
            if let Some(&l) = params.get(&t.text) {
                self.push_occ(t.id, &t.text, Target::Local(l), true, t.span);
                continue;
            }
            self.push_occ(t.id, &t.text, Target::Global, true, t.span);
            self.out.pinned.insert(t.text.clone());
            let g = self.global(&t.text);
            match role {
                PpRole::Condition => g.condition = true,
                PpRole::Body => g.directive_token = true,
            }
        }
    }

    fn raw_names(&mut self, toks: &[Token]) {
        for t in toks {
            match &t.tok {
                Tok::Ident(s) => {
                    self.out.all_names.insert(s.clone());
                    self.out.pinned.insert(s.clone());
                    self.global(s).raw = true;
                }
                Tok::Punct("#" | "##") => self.out.token_paste = true,
                Tok::Directive(d) => {
                    self.out.all_names.insert(d.name.clone());
                    self.raw_names(&d.tokens)
                }
                _ => {}
            }
        }
    }
}

#[derive(Clone, Copy)]
enum PpRole {
    Condition,
    Body,
}

impl Visit for Analyzer {
    fn visit_cond_kind(&mut self, k: &CondKind) {
        match k {
            CondKind::If(_) | CondKind::Ifdef(_) | CondKind::Ifndef(_) => {
                self.pending = (self.next_cond, 0);
                self.next_cond += 1;
                self.cond_shape.push((1, false));
            }
            CondKind::Elif(_) | CondKind::Else => {
                let prev = self.last_at_depth.get(self.path.len()).copied().unwrap_or((u32::MAX, 0));
                self.pending = (prev.0, prev.1 + 1);
                if let Some(sh) = self.cond_shape.get_mut(prev.0 as usize) {
                    sh.0 += 1;
                    sh.1 |= matches!(k, CondKind::Else);
                }
            }
        }
        match k {
            CondKind::If(t) | CondKind::Elif(t) => self.pp_names(t, &HashMap::new(), PpRole::Condition),
            CondKind::Ifdef(n) | CondKind::Ifndef(n) => {
                self.push_occ(n.id, &n.name, Target::Global, true, n.span);
                self.out.pinned.insert(n.name.clone());
                self.global(&n.name).condition = true;
            }
            CondKind::Else => {}
        }
    }

    fn enter_branch(&mut self) {
        self.path.push(self.pending);
    }

    fn leave_branch(&mut self) {
        if let Some(b) = self.path.pop() {
            let d = self.path.len();
            if self.last_at_depth.len() <= d {
                self.last_at_depth.resize(d + 1, (u32::MAX, 0));
            }
            self.last_at_depth[d] = b;
        }
    }

    fn enter_scope(&mut self) {
        let root = self.scopes.is_empty();
        self.new_scope(root);
    }

    fn leave_scope(&mut self) {
        self.scopes.pop();
    }

    fn visit_raw_tokens(&mut self, t: &Vec<Token>) {
        self.raw_names(t);
    }

    fn visit_directive(&mut self, d: &Directive) {
        match &d.kind {
            DirectiveKind::Define { name, params, body } => {
                self.push_occ(name.id, &name.name, Target::Global, true, name.span);
                self.out.pinned.insert(name.name.clone());
                let g = self.global(&name.name);
                g.macro_defined = true;
                g.declared = true;
                let mut pmap = HashMap::new();
                if let Some(ps) = params {
                    // Macro parameters live in their own root scope.
                    let saved = std::mem::take(&mut self.scopes);
                    self.new_scope(true);
                    for p in ps {
                        let l = self.declare_local(p, LocalKind::MacroParameter);
                        pmap.insert(p.name.clone(), l);
                    }
                    self.scopes = saved;
                }
                self.cur_macro = Some(name.name.clone());
                self.pp_names(body, &pmap, PpRole::Body);
                self.cur_macro = None;
            }
            DirectiveKind::Undef { name } => {
                self.push_occ(name.id, &name.name, Target::Global, true, name.span);
                self.out.pinned.insert(name.name.clone());
                self.global(&name.name).condition = true;
            }
            DirectiveKind::ImportTokens { tokens, .. } => {
                self.out.import_tokens = true;
                self.pp_names(tokens, &HashMap::new(), PpRole::Body);
            }
            DirectiveKind::Line { tokens } => self.pp_names(tokens, &HashMap::new(), PpRole::Body),
            DirectiveKind::Extension { name, .. } => {
                self.out.all_names.insert(name.clone());
            }
            _ => {}
        }
    }

    fn visit_type_specifier(&mut self, t: &TypeSpecifier) {
        if let TypeKind::Struct(s) = &t.kind {
            let idx = self.out.structs.len() as u32;
            self.out.structs.push(StructInfo { name: s.name.as_ref().map(|n| n.name.clone()), ..Default::default() });
            self.struct_stack.push(idx);
            let saved_block = std::mem::replace(&mut self.in_block, false);
            walk::members(self, &s.members);
            self.in_block = saved_block;
            self.struct_stack.pop();
            // The struct name is visible after its specifier.
            if let Some(n) = &s.name {
                self.visit_ident(n, IdentRole::StructDecl);
            }
            if let Some(a) = &t.array {
                walk::array(self, a);
            }
        } else {
            walk::type_specifier(self, t)
        }
    }

    fn visit_declaration(&mut self, d: &Declaration) {
        match &d.kind {
            DeclKind::Variables { ty, declarators } => {
                let words = qualifier_words(&ty.qualifiers);
                let storage: Vec<&str> = words.iter().copied().filter(|w| STORAGE.contains(w)).collect();
                // An unresolved type token can expand to a qualified type, e.g.
                // #define PARAM uniform float. Its variable can be engine-visible.
                let unknown_storage = matches!(&ty.ty.kind, TypeKind::Named(n)
                    if !self.out.structs.iter().any(|s| s.name.as_deref() == Some(&n.name)));
                let interface = self.at_file_scope() && (!storage.is_empty() || unknown_storage || has_subroutine(&ty.qualifiers));
                let first_struct = self.out.structs.len();
                walk::full_type(self, ty);
                if interface {
                    for s in &mut self.out.structs[first_struct..] {
                        s.interface = true;
                    }
                    if let TypeKind::Named(n) = &ty.ty.kind {
                        self.global(&n.name).interface = true;
                        self.global(&n.name).interface_other = true;
                    }
                }
                let varying = |dir: &str| storage == [dir] && !has_subroutine(&ty.qualifiers);
                for dc in declarators {
                    self.declarator(&dc.name, |this| {
                        if let Some(a) = &dc.array {
                            walk::array(this, a);
                        }
                        if let Some(i) = &dc.init {
                            walk::initializer(this, i);
                        }
                    });
                    if interface {
                        let g = self.global(&dc.name.name);
                        g.interface = true;
                        if varying("in") {
                            g.varying_in = true;
                        } else if varying("out") {
                            g.varying_out = true;
                        } else {
                            g.interface_other = true;
                        }
                    }
                }
            }
            DeclKind::Block { instance, .. } => {
                self.anonymous_block = instance.is_none();
                let saved = std::mem::replace(&mut self.in_block, true);
                walk::declaration(self, d);
                self.in_block = saved;
                self.anonymous_block = false;
            }
            DeclKind::Prototype(p) => {
                if has_subroutine(&p.return_type.qualifiers) {
                    self.global(&p.name.name).interface_other = true;
                }
                walk::full_type(self, &p.return_type);
                self.visit_ident(&p.name, IdentRole::FunctionDecl);
                // Parameters of a prototype live in their own root scope.
                let saved = std::mem::take(&mut self.scopes);
                self.new_scope(true);
                for prm in &p.params {
                    walk::qualifiers(self, &prm.qualifiers);
                    self.visit_type_specifier(&prm.ty);
                    if let Some(a) = &prm.array {
                        walk::array(self, a);
                    }
                    if let Some(n) = &prm.name {
                        self.declare_local(n, LocalKind::PrototypeParameter);
                    }
                }
                self.scopes = saved;
            }
            _ => walk::declaration(self, d),
        }
    }

    fn visit_function(&mut self, f: &FunctionDefinition) {
        let p = &f.prototype;
        if has_subroutine(&p.return_type.qualifiers) {
            self.global(&p.name.name).interface_other = true;
        }
        walk::full_type(self, &p.return_type);
        self.visit_ident(&p.name, IdentRole::FunctionDecl);
        self.enter_scope();
        for prm in &p.params {
            walk::qualifiers(self, &prm.qualifiers);
            self.visit_type_specifier(&prm.ty);
            if let Some(a) = &prm.array {
                walk::array(self, a);
            }
            if let Some(n) = &prm.name {
                self.declare_local(n, LocalKind::Parameter);
            }
        }
        for s in &f.body.stmts {
            self.visit_stmt(s);
        }
        self.leave_scope();
    }

    fn visit_stmt(&mut self, s: &Stmt) {
        crate::grow(|| match &s.kind {
            StmtKind::While { cond, body } => {
                self.enter_scope();
                self.condition(cond);
                self.enter_scope();
                self.visit_stmt(body);
                self.leave_scope();
                self.leave_scope();
            }
            StmtKind::For { init, cond, step, body } => {
                self.enter_scope();
                self.visit_stmt(init);
                if let Some(c) = cond {
                    self.condition(c);
                }
                if let Some(e) = step {
                    self.visit_expr(e);
                }
                self.enter_scope();
                self.visit_stmt(body);
                self.leave_scope();
                self.leave_scope();
            }
            _ => walk::stmt(self, s),
        })
    }

    fn visit_ident(&mut self, i: &Ident, role: IdentRole) {
        use IdentRole::*;
        match role {
            VarDecl => self.declarator(i, |_| {}),
            FunctionDecl => {
                let g = self.global(&i.name);
                g.declared = true;
                g.function = true;
                self.push_occ(i.id, &i.name, Target::Global, false, i.span);
            }
            ParamDecl => {
                self.declare_local(i, LocalKind::Parameter);
            }
            StructDecl => {
                if self.at_file_scope() {
                    self.global(&i.name).declared = true;
                    self.push_occ(i.id, &i.name, Target::Global, false, i.span);
                } else {
                    self.declare_local(i, LocalKind::StructType);
                }
            }
            MemberDecl => {
                self.out.all_names.insert(i.name.clone());
                if self.in_block {
                    self.out.block_members.insert(i.name.clone());
                    if self.anonymous_block {
                        let g = self.global(&i.name);
                        g.interface = true;
                        g.interface_other = true;
                        g.declared = true;
                    }
                } else if let Some(&s) = self.struct_stack.last() {
                    self.out.structs[s as usize].members.push(i.name.clone());
                    self.out.fields.push(FieldOcc { id: i.id, name: i.name.clone(), decl_struct: Some(s) });
                }
            }
            BlockName | BlockInstance => {
                let g = self.global(&i.name);
                g.declared = true;
                g.interface = true;
                g.interface_other = true;
                self.push_occ(i.id, &i.name, Target::Global, false, i.span);
            }
            TypeRef => {
                // A named member type can be reachable through a uniform or block
                // declared in another shader. Preserve its reflection names.
                if self.in_block || !self.struct_stack.is_empty() {
                    let g = self.global(&i.name);
                    g.interface = true;
                    g.interface_other = true;
                }
                self.reference(i);
                if let Some(o) = self.out.occs.last() {
                    if o.target == Target::Global {
                        self.global(&i.name).type_ref = true;
                    }
                }
            }
            VarRef | CallRef | Redeclared => self.reference(i),
            Field => {
                self.out.all_names.insert(i.name.clone());
                self.out.fields.push(FieldOcc { id: i.id, name: i.name.clone(), decl_struct: None });
            }
            Method | LayoutName => {
                self.out.all_names.insert(i.name.clone());
            }
            SubroutineType => {
                let g = self.global(&i.name);
                g.interface = true;
                g.interface_other = true;
                self.push_occ(i.id, &i.name, Target::Global, false, i.span);
            }
            MacroName | MacroParam => {
                // Handled in visit_directive / visit_cond_kind.
                self.push_occ(i.id, &i.name, Target::Global, true, i.span);
            }
        }
    }
}

impl Analyzer {
    fn condition(&mut self, c: &Condition) {
        match c {
            Condition::Expr(e) => self.visit_expr(e),
            Condition::Decl { ty, name, init } => {
                walk::full_type(self, ty);
                self.declarator(name, |this| walk::initializer(this, init));
            }
        }
    }
}

/// Analyze one parsed file.
pub fn analyze(shader: &crate::Shader) -> FileSymbols {
    let mut a = Analyzer {
        out: FileSymbols::default(),
        scopes: Vec::new(),
        path: Vec::new(),
        pending: (0, 0),
        last_at_depth: Vec::new(),
        next_cond: 0,
        in_block: false,
        anonymous_block: false,
        struct_stack: Vec::new(),
        capture: None,
        cur_macro: None,
        cond_shape: Vec::new(),
    };
    for it in &shader.items {
        a.visit_external_item(it);
    }
    a.out
}

impl FileSymbols {
    /// True if scope `a` is `b` or an ancestor of `b`.
    pub fn scope_covers(&self, a: u32, b: u32) -> bool {
        let mut s = Some(b);
        while let Some(x) = s {
            if x == a {
                return true;
            }
            s = self.scope_parent[x as usize];
        }
        false
    }

    /// Root scope (function, prototype or macro) of scope `s`.
    pub fn scope_root(&self, mut s: u32) -> u32 {
        while let Some(p) = self.scope_parent[s as usize] {
            s = p;
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn an(src: &str) -> FileSymbols {
        analyze(&crate::parse(src, &crate::ParseOptions::default()).unwrap())
    }

    fn targets(fs: &FileSymbols, name: &str) -> Vec<Target> {
        fs.occs.iter().filter(|o| o.name == name).map(|o| o.target).collect()
    }

    #[test]
    fn shadowing_and_scopes() {
        let fs = an("float x; void f(float x) { x; { float x; x; } x; } void g() { x; }");
        let t = targets(&fs, "x");
        assert_eq!(t[0], Target::Global);
        let Target::Local(p) = t[1] else { panic!() };
        assert_eq!(t[2], Target::Local(p));
        let Target::Local(inner) = t[3] else { panic!() };
        assert_ne!(inner, p);
        assert_eq!(t[4], Target::Local(inner));
        assert_eq!(t[5], Target::Local(p));
        assert_eq!(t[6], Target::Global);
        assert!(fs.unions.is_empty());
    }

    #[test]
    fn initializer_self_reference_unifies() {
        let fs = an("float x; void f() { float x = x; }");
        assert_eq!(fs.unions, vec![(0, UnionWith::Global("x".into()))]);
    }

    #[test]
    fn sibling_branches_merge_and_conditional_decl_unifies() {
        // `#ifdef`/`#else` both declaring: always declared, no ambiguity.
        let fs = an("float c; void f() {\n#ifdef A\nfloat c = 1.;\n#else\nfloat c = 2.;\n#endif\nc;\n}");
        let t = targets(&fs, "c");
        assert_eq!(t[1], t[2]);
        assert_eq!(t[3], t[1]);
        assert!(fs.unions.is_empty());
        // Only one branch declares: the reference may see the global.
        let fs = an("float c; void f() {\n#ifdef A\nfloat c = 1.;\n#elif B\nfloat c = 2.;\n#endif\nc;\n}");
        assert_eq!(fs.unions, vec![(0, UnionWith::Global("c".into()))]);
        // Reference in the same branch is definite; in a sibling branch invisible.
        let fs = an("void f() {\n#ifdef A\nfloat c; c;\n#else\nc;\n#endif\n}");
        let t = targets(&fs, "c");
        assert_eq!(t[1], t[0]);
        assert_eq!(t[2], Target::Global);
        assert!(fs.unions.is_empty());
    }

    #[test]
    fn macros_are_pinned() {
        let fs = an("#define F(a) (a * k)\nvoid f() { float k; F(k); }");
        assert!(fs.pinned.contains("F") && fs.pinned.contains("k"));
        assert!(!fs.pinned.contains("a"));
        assert!(fs.globals["F"].macro_defined);
    }

    #[test]
    fn interface_classification() {
        let fs = an("in vec3 P; out vec4 c; uniform float u; layout(std140) uniform B { float m; } b; const float k = 1.;");
        assert!(fs.globals["P"].varying_in && fs.globals["c"].varying_out);
        assert!(fs.globals["u"].interface_other && !fs.globals["k"].interface);
        assert!(fs.block_members.contains("m") && fs.globals["b"].interface);
    }
}
