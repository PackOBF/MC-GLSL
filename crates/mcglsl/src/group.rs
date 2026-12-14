//! Groups of related shader files (a resource pack's or a Minecraft version's
//! `shaders/` tree) and their translation units.
//!
//! A *translation unit* is a root file (a stage, or an include nobody
//! imports) plus every file it imports transitively, in any preprocessor
//! branch, resolved with the import rules of the group's Minecraft version
//! ([`crate::resolve::resolve_id`]). Transformations that rename shared
//! symbols must be consistent within every unit.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{DirectiveKind, ImportKind};
use crate::resolve::{resolve_id, ImportRequest, ImportStyle};
use crate::{McVersion, Shader, ShaderStage, SourceKind};

/// One parsed source file in a shader group.
#[derive(Clone, Debug)]
pub struct GroupFile {
    /// Resource identifier, such as `minecraft:shaders/core/entity.vsh`.
    pub id: String,
    /// Parsed stage or include.
    pub shader: Shader,
}

/// A root shader and the transitive closure of its imports.
#[derive(Clone, Debug)]
pub struct Unit {
    /// Index of the root file.
    pub root: usize,
    /// Root first, then imported files in discovery order (no duplicates).
    pub files: Vec<usize>,
    /// Problems that make the unit's content unknown (unresolved or
    /// macro-form imports). Obfuscation preserves every name of such a unit.
    pub problems: Vec<String>,
    /// Set when the unit's imported files are shared with shaders outside
    /// the group (a pack layered over vanilla resources), so they must keep
    /// every name. Holds every identifier spelling of the unit's other files,
    /// including spellings known only from metadata. Only symbols that occur
    /// in the root alone, under a spelling outside this set, may be renamed
    /// or rewritten.
    pub open: Option<BTreeSet<String>>,
}

impl Unit {
    /// Whether the group found the root and all its imports without recorded problems.
    pub fn complete(&self) -> bool {
        self.problems.is_empty()
    }
}

/// Related shader sources with import and stage-link information for obfuscation.
#[derive(Clone, Debug)]
pub struct ShaderGroup {
    /// Source files in input order. Unit and stage-pair indices refer to this list.
    pub files: Vec<GroupFile>,
    /// Minecraft version used to select import and transformation rules, if known.
    pub minecraft: Option<McVersion>,
    /// Translation units computed from the files and their imports.
    pub units: Vec<Unit>,
    /// `(vertex file, fragment file)` pairs linked by some program
    /// (needed only to coordinate cross-stage renaming).
    pub pairings: BTreeSet<(usize, usize)>,
    /// Files imported by at least one unit (shared include files).
    pub imported: BTreeSet<usize>,
}

/// Protect expressions parsed before the other files in their unit were known.
fn protect_macro_expressions(shader: &mut Shader, names: &std::collections::HashSet<String>) {
    use crate::{ast::*, visit::{walk_mut, IdentRole, VisitMut}};
    struct Mark<'a> {
        names: &'a std::collections::HashSet<String>,
        argument: bool,
        contains_macro: bool,
    }
    impl VisitMut for Mark<'_> {
        fn visit_macro_block(&mut self, m: &mut MacroBlock) {
            self.visit_ident(&mut m.name, IdentRole::CallRef);
            let argument = self.argument;
            self.argument = true;
            for a in &mut m.args {
                self.visit_expr(a);
            }
            self.argument = argument;
            self.enter_scope();
            for s in &mut m.body.stmts {
                self.visit_stmt(s);
            }
            self.leave_scope();
        }
        fn visit_ident(&mut self, i: &mut Ident, _: IdentRole) {
            self.contains_macro |= self.names.contains(&i.name);
        }
        fn visit_expr(&mut self, e: &mut Expr) {
            let outer = self.contains_macro;
            let argument = self.argument;
            self.contains_macro = false;
            self.argument |= matches!(&e.kind, ExprKind::Call { callee: Callee::Name(n), .. } if self.names.contains(&n.name));
            walk_mut::expr(self, e);
            self.argument = argument;
            e.macro_argument |= argument;
            if argument || self.contains_macro { e.grouping = e.source_grouping; }
            self.contains_macro |= outer;
        }
    }
    if !names.is_empty() {
        walk_mut::items(&mut Mark { names, argument: false, contains_macro: false }, &mut shader.items);
    }
}

/// Recompute the preprocessing guards of every expression from the exact
/// set of macro names visible to the file (its own and those of every file
/// of its units): the flags a parse with those names known would produce.
/// A file with imports is parsed before its imports are known, so the
/// parser guards every parenthesis and call argument; this lowers the guards
/// that no visible macro needs. `macro_argument` holds inside the arguments
/// of a call to a macro name; a parenthesis is kept there and around any
/// expression mentioning a macro name. Returns the number of expressions
/// whose guards were lowered (only those `sel` selects).
pub(crate) fn resolve_macro_guards(shader: &mut Shader, names: &std::collections::HashSet<String>, sel: &mut crate::transform::Sites) -> usize {
    use crate::{ast::*, visit::{walk_mut, IdentRole, VisitMut}};
    struct Mark<'a, 'b> {
        names: &'a std::collections::HashSet<String>,
        sel: &'b mut crate::transform::Sites,
        argument: bool,
        contains_macro: bool,
        lowered: usize,
    }
    impl VisitMut for Mark<'_, '_> {
        fn visit_macro_block(&mut self, m: &mut MacroBlock) {
            self.visit_ident(&mut m.name, IdentRole::CallRef);
            let argument = self.argument;
            self.argument = true;
            for a in &mut m.args {
                self.visit_expr(a);
            }
            self.argument = argument;
            self.enter_scope();
            for s in &mut m.body.stmts {
                self.visit_stmt(s);
            }
            self.leave_scope();
        }
        fn visit_ident(&mut self, i: &mut Ident, _: IdentRole) {
            self.contains_macro |= self.names.contains(&i.name);
        }
        fn visit_expr(&mut self, e: &mut Expr) {
            let outer = self.contains_macro;
            let argument = self.argument;
            self.contains_macro = false;
            self.argument |= matches!(&e.kind, ExprKind::Call { callee: Callee::Name(n), .. } if self.names.contains(&n.name));
            walk_mut::expr(self, e);
            self.argument = argument;
            let grouping = if argument || self.contains_macro { e.source_grouping } else { 0 };
            // Only lower: a guard the parser did not set stays unset.
            let lower = (e.macro_argument && !argument) || e.grouping > grouping;
            if lower && self.sel.take() {
                e.macro_argument &= argument;
                e.grouping = e.grouping.min(grouping);
                self.lowered += 1;
            }
            self.contains_macro |= outer;
        }
    }
    let mut m = Mark { names, sel, argument: false, contains_macro: false, lowered: 0 };
    walk_mut::items(&mut m, &mut shader.items);
    m.lowered
}

impl ShaderGroup {
    /// Build a group and compute its translation units.
    pub fn new(mut files: Vec<GroupFile>, minecraft: Option<McVersion>) -> ShaderGroup {
        let style = ImportStyle::for_version(minecraft.as_ref());
        let index: BTreeMap<&str, usize> = files.iter().enumerate().map(|(i, f)| (f.id.as_str(), i)).collect();
        // Imports of each file, resolved later per root (quoted imports are
        // relative to the root stage in Minecraft).
        let imports: Vec<Vec<(ImportKind, bool, String)>> = files
            .iter()
            .map(|f| {
                f.shader
                    .imports()
                    .iter()
                    .filter_map(|d| match &d.kind {
                        DirectiveKind::Import { kind, angle, path } => Some((*kind, *angle, path.clone())),
                        _ => None,
                    })
                    .collect()
            })
            .collect();
        let has_import_tokens: Vec<bool> = files
            .iter()
            .map(|f| {
                use crate::visit::Visit;
                struct ImportScan { style: ImportStyle, unknown: bool }
                impl Visit for ImportScan {
                    fn visit_directive(&mut self, d: &crate::ast::Directive) {
                        if let DirectiveKind::ImportTokens { kind, .. } = &d.kind {
                            self.unknown |= processed(*kind, self.style);
                        }
                    }
                    fn visit_raw_tokens(&mut self, tokens: &Vec<crate::lexer::Token>) {
                        for token in tokens {
                            if let crate::lexer::Tok::Directive(d) = &token.tok {
                                self.unknown |= match d.name.as_str() {
                                    "moj_import" => processed(ImportKind::MojImport, self.style),
                                    "include" => processed(ImportKind::Include, self.style),
                                    _ => false,
                                };
                            }
                        }
                    }
                }
                let mut scan = ImportScan { style, unknown: false };
                crate::visit::walk::items(&mut scan, &f.shader.items);
                scan.unknown
            })
            .collect();
        // A macro operand or a raw conditional import may resolve to any
        // include in this pack. Its public symbols can have unseen callers.
        let opaque_imports = has_import_tokens.iter().any(|p| *p);
        let mut imported = BTreeSet::new();
        let closure = |root: usize, imported: &mut BTreeSet<usize>| -> Unit {
            let mut unit = Unit { root, files: vec![root], problems: Vec::new(), open: None };
            if opaque_imports {
                unit.problems.push("pack contains an import with an unknown target".into());
            }
            let mut stack = vec![(root, String::new())];
            let mut visited = BTreeSet::new();
            let root_id = files[root].id.as_str();
            while let Some((f, prefix)) = stack.pop() {
                if !visited.insert(f) { continue; }
                let mut children = Vec::new();
                if has_import_tokens[f] {
                    unit.problems.push(format!("{}: macro-form import", files[f].id));
                }
                for (kind, angle, path) in &imports[f] {
                    if !processed(*kind, style) {
                        continue;
                    }
                    let (operand, child_prefix) = crate::resolve::nested_operand(style, &prefix, path, *angle);
                    let req =
                        ImportRequest { kind: *kind, angle: *angle, path: &operand, from: &files[f].id, root: root_id, style };
                    match resolve_id(&req).ok().and_then(|id| index.get(id.as_str()).copied()) {
                        Some(t) => {
                            if t != root {
                                imported.insert(t);
                            }
                            if !unit.files.contains(&t) {
                                unit.files.push(t);
                            }
                            children.push((t, child_prefix));
                        }
                        None => unit.problems.push(format!("{}: unresolved import `{path}`", files[f].id)),
                    }
                }
                stack.extend(children.into_iter().rev());
            }
            unit
        };
        let mut units: Vec<Unit> = files
            .iter()
            .enumerate()
            .filter(|(_, f)| matches!(f.shader.kind, SourceKind::Stage(_)))
            .map(|(i, _)| closure(i, &mut imported))
            .collect();
        // Includes nobody imports form their own unit.
        for (i, f) in files.iter().enumerate() {
            if !matches!(f.shader.kind, SourceKind::Stage(_)) && !imported.contains(&i) {
                let mut dummy = BTreeSet::new();
                let mut unit = closure(i, &mut dummy);
                unit.problems.push(format!("{}: include has no known importing stage", f.id));
                units.push(unit);
            }
        }
        let observed: BTreeSet<_> = units.iter()
            .filter(|u| u.files.iter().any(|&f| files[f].shader.uses_line_macro))
            .flat_map(|u| u.files.iter().copied()).collect();
        for f in observed {
            files[f].shader.uses_line_macro = true;
        }
        let mut group = ShaderGroup { files, minecraft, units, pairings: BTreeSet::new(), imported };
        let visible = group.macro_names_per_file();
        for (file, names) in group.files.iter_mut().zip(&visible) {
            protect_macro_expressions(&mut file.shader, names);
        }
        group
    }

    pub(crate) fn macro_names_per_file(&self) -> Vec<std::collections::HashSet<String>> {
        let defined: Vec<_> = self.files.iter().map(|f| crate::transform::macro_names(&f.shader)).collect();
        let mut visible = defined.clone();
        for u in &self.units {
            let names: std::collections::HashSet<_> = u.files.iter().flat_map(|&f| &defined[f]).cloned().collect();
            for &f in &u.files { visible[f].extend(names.iter().cloned()); }
        }
        visible
    }

    /// Find a file by its resource identifier.
    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.files.iter().position(|f| f.id == id)
    }

    /// Record that a program links `vertex` and `fragment` (resource ids).
    /// Returns false if either file is not in the group.
    pub fn add_pairing(&mut self, vertex: &str, fragment: &str) -> bool {
        match (self.index_of(vertex), self.index_of(fragment)) {
            (Some(v), Some(f)) => {
                self.pairings.insert((v, f));
                true
            }
            _ => false,
        }
    }

    /// Whether the root of unit `u` mentions a macro defined in another file
    /// of the unit. In an open unit ([`Unit::open`]) such a macro's body may
    /// be unknown (metadata stubs carry only macro names) and may name any
    /// symbol visible where it expands, including the root's locals.
    pub fn root_uses_imported_macro(&self, u: usize) -> bool {
        let unit = &self.units[u];
        let names = crate::symbols::analyze(&self.files[unit.root].shader).all_names;
        unit.files
            .iter()
            .filter(|&&f| f != unit.root)
            .any(|&f| crate::transform::macro_names(&self.files[f].shader).iter().any(|m| names.contains(m)))
    }

    /// Stage of a unit's root, if it is a stage.
    pub fn unit_stage(&self, u: usize) -> Option<ShaderStage> {
        match self.files[self.units[u].root].shader.kind {
            SourceKind::Stage(s) => Some(s),
            SourceKind::Include => None,
        }
    }
}

fn processed(kind: ImportKind, style: ImportStyle) -> bool {
    match style {
        ImportStyle::MojImport => kind == ImportKind::MojImport,
        ImportStyle::Shaderc => kind == ImportKind::Include,
    }
}
