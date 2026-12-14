//! Resource-pack processing: a pack's shaders as overrides on top of vanilla.
//!
//! [`process_overrides`] prints (and optionally obfuscates) the shaders a
//! pack supplies while unseen vanilla shaders and other packs keep working
//! with them. Vanilla context comes from parsed sources or from a compact
//! [`metadata::Export`] (embedded per version with the `embedded-metadata`
//! feature). Files whose safety cannot be established are left unchanged and
//! reported with the reason. See `docs/PACK_METADATA.md` and
//! `docs/ARCHITECTURE.md` ("Resource-pack processing").
//!
//! ```
//! use mcglsl::pack::{process_overrides, PackOptions, PackShader, Vanilla};
//! use mcglsl::{Externals, PrintStyle};
//!
//! let stage = PackShader::parse("mypack:shaders/core/a.vsh", "#version 150\nvoid main() { float value = 1.0; gl_Position = vec4(value); }\n");
//! let opts = PackOptions { minecraft: Some("1.21.4".parse()?), ..PackOptions::default() };
//! let result = process_overrides(&[stage], &Vanilla::None("example".into()), &Externals::default(), &opts);
//! assert!(result.files[0].output.as_ref().unwrap().len() < 70);
//! # Ok::<(), String>(())
//! ```

pub mod metadata;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::ast::{DirectiveKind, ImportKind};
use crate::group::{GroupFile, ShaderGroup};
use crate::obfuscate::CostFn;
use crate::resolve::ImportStyle;
use crate::{Diagnostics, Externals, McVersion, ObfuscateOptions, ObfuscationStats, ParseOptions, PrintStyle, Shader, SourceKind};

/// Summary stub extracted from the token stream of an unparsed pack file
/// (e.g. a statement-fragment include using caller-defined macros).
#[derive(Clone, Debug)]
struct UnparsedStub {
    shader: Shader,
    opaque: String,
}

/// A shader file of the pack (or of a vanilla source tree), parsed once and
/// reusable for several target versions.
#[derive(Clone, Debug)]
pub struct PackShader {
    /// Resource id, `namespace:shaders/...`.
    pub id: String,
    /// The parsed file, or the parse diagnostics.
    pub shader: Result<Shader, Diagnostics>,
    /// The text mentions `__LINE__` or `__FILE__`.
    pub mentions_source_location: bool,
    /// Identifiers of a file that failed to parse (its content is unknown, so they are never renamed).
    pub unparsed_identifiers: BTreeSet<String>,
    /// Directive/macro stub for an unparsed file whose lexing succeeded cleanly.
    unparsed_stub: Option<UnparsedStub>,
}

/// Build a directive/macro stub from a lexically clean unparsed file so
/// importers can still resolve it conservatively without rewriting it.
fn build_unparsed_stub(rel: &str, text: &str, lx: &crate::lexer::LexOutput) -> Option<UnparsedStub> {
    use crate::lexer::{Tok, Token};
    fn has_invalid(t: &Token) -> bool {
        match &t.tok {
            Tok::Invalid(_) | Tok::UnterminatedString(_) => true,
            Tok::Directive(d) => d.tokens.iter().any(has_invalid),
            _ => false,
        }
    }
    if !lx.diagnostics.is_empty() || lx.tokens.iter().any(has_invalid) {
        return None;
    }
    let mut summary = metadata::FileSummary {
        version: None,
        imports: Vec::new(),
        import_tokens: BTreeSet::new(),
        macros: BTreeSet::new(),
        identifiers: BTreeSet::new(),
        observes_source_location: false,
        opaque: BTreeSet::new(),
        used_by: BTreeSet::new(),
    };
    if text.starts_with('\u{FEFF}') {
        summary.opaque.insert("byte-order-mark".into());
    }
    if !lx.directive_like_comments.is_empty() {
        summary.opaque.insert("directive-in-comment".into());
    }
    for t in &lx.tokens {
        let Tok::Directive(d) = &t.tok else { continue };
        match d.name.as_str() {
            "version" if summary.version.is_none() && !d.tokens.is_empty() => {
                summary.version = Some(d.tokens.iter().map(Token::text).collect::<Vec<_>>().join(" "));
            }
            "moj_import" | "include" => match &d.header {
                Some(h) if d.tokens.is_empty() && !h.path.contains('\n') => {
                    let (o, c) = if h.angle { ('<', '>') } else { ('"', '"') };
                    summary.imports.push(format!("{} {o}{}{c}", d.name, h.path));
                }
                _ => {
                    summary.import_tokens.insert(d.name.clone());
                    summary.opaque.insert("macro-form-import".into());
                }
            },
            "define" => {
                if let Some(name) = d.tokens.first().and_then(Token::ident) {
                    summary.macros.insert(name.to_owned());
                }
                if d.tokens.iter().skip(1).any(|t| matches!(&t.tok, Tok::Punct(p) if *p == "#" || *p == "##")) {
                    summary.opaque.insert("stringify-or-paste".into());
                }
            }
            _ => {}
        }
    }
    let stub = crate::parse(&metadata::Export::stub_source(&summary), &ParseOptions::for_path(rel)).ok()?;
    let opaque = summary.opaque.into_iter().collect::<Vec<_>>().join(", ");
    Some(UnparsedStub { shader: stub, opaque })
}

/// Conservatively guard every expression against macros that unseen importers
/// or unprocessed import directives might define.
fn protect_all_expressions(shader: &mut Shader) {
    use crate::{ast::*, visit::{walk_mut, IdentRole, VisitMut}};
    struct Mark {
        argument: bool,
        contains_ident: bool,
    }
    impl VisitMut for Mark {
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
        fn visit_ident(&mut self, _: &mut Ident, _: IdentRole) {
            self.contains_ident = true;
        }
        fn visit_expr(&mut self, e: &mut Expr) {
            let outer = self.contains_ident;
            let argument = self.argument;
            self.contains_ident = false;
            self.argument |= matches!(&e.kind, ExprKind::Call { callee: Callee::Name(_), .. });
            walk_mut::expr(self, e);
            self.argument = argument;
            e.macro_argument |= argument;
            if argument || self.contains_ident {
                e.grouping = e.source_grouping;
            }
            self.contains_ident |= outer;
        }
    }
    walk_mut::items(&mut Mark { argument: false, contains_ident: false }, &mut shader.items);
}

impl PackShader {
    /// Parse `text` as the resource `id` (`namespace:shaders/...`).
    pub fn parse(id: impl Into<String>, text: &str) -> PackShader {
        let id = id.into();
        let rel = id.split_once(':').map_or(id.as_str(), |(_, r)| r);
        let shader = crate::parse(text, &ParseOptions::for_path(rel));
        let mut unparsed_identifiers = BTreeSet::new();
        let mut unparsed_stub = None;
        if shader.is_err() {
            fn add(t: &crate::lexer::Token, out: &mut BTreeSet<String>) {
                match &t.tok {
                    crate::lexer::Tok::Ident(s) => {
                        out.insert(s.clone());
                    }
                    crate::lexer::Tok::Directive(d) => d.tokens.iter().for_each(|t| add(t, out)),
                    _ => {}
                }
            }
            let lx = crate::lexer::lex(text);
            for t in &lx.tokens {
                add(t, &mut unparsed_identifiers);
            }
            unparsed_stub = build_unparsed_stub(rel, text, &lx);
        }
        PackShader {
            id,
            shader,
            mentions_source_location: text.contains("__LINE__") || text.contains("__FILE__"),
            unparsed_identifiers,
            unparsed_stub,
        }
    }

    fn namespace(&self) -> &str {
        self.id.split_once(':').map_or("", |(ns, _)| ns)
    }
}

/// Where unseen vanilla shaders come from.
#[derive(Clone, Debug)]
pub enum Vanilla {
    /// No vanilla context; the reason is reported in [`PackResult::notes`].
    /// Files importing anything the pack does not supply are kept unchanged.
    None(String),
    /// Parsed vanilla sources (`minecraft:shaders/...`) of the target version.
    Sources(Vec<PackShader>),
    /// A metadata export for the target version, with a label for notes.
    Metadata(Arc<metadata::Export>, String),
}

impl Vanilla {
    /// The embedded export for `mc` (feature `embedded-metadata`), or
    /// [`Vanilla::None`] with the reason it is unavailable.
    pub fn embedded(mc: Option<&McVersion>) -> Vanilla {
        let Some(mc) = mc else {
            return Vanilla::None("the Minecraft version is unknown".into());
        };
        match metadata::embedded_for(mc) {
            None => Vanilla::None(format!("no metadata for Minecraft {mc}")),
            Some(Err(e)) => Vanilla::None(format!("embedded metadata for {mc}: {e}")),
            Some(Ok(e)) => Vanilla::Metadata(Arc::new(e), format!("embedded metadata for {mc}")),
        }
    }
}

/// Settings for [`process_overrides`].
#[derive(Clone, Default)]
pub struct PackOptions {
    /// Target version (selects import rules). `None` keeps every importer.
    pub minecraft: Option<McVersion>,
    /// Unresolved overlays may replace imported files. Leave this false
    /// when `pack` already contains the winning overrides for this version.
    pub has_overlays: bool,
    /// Output style when not obfuscating (obfuscation always prints minified).
    pub style: PrintStyle,
    /// Obfuscate with these options. Renaming of varyings, fragment outputs,
    /// structure fields and macros is always off: unseen shaders use them.
    pub obfuscate: Option<ObfuscateOptions>,
    /// Size metric for the minified printer's literal layer `(raw, compressed)`.
    /// Without one, only raw size counts.
    pub cost: Option<CostFn>,
}

/// Outcome for one pack shader.
#[derive(Clone, Debug)]
pub struct FileResult {
    /// Resource id.
    pub id: String,
    /// New text, or `None` to keep the original bytes.
    pub output: Option<String>,
    /// Why the file is kept (empty when it is rewritten, or when it failed to parse; see [`PackResult::failed`]).
    pub kept: Vec<String>,
}

/// Result of [`process_overrides`].
#[derive(Clone, Debug, Default)]
pub struct PackResult {
    /// Every pack shader, in deterministic order (namespace, then path).
    pub files: Vec<FileResult>,
    /// Obfuscation statistics (empty when not obfuscating).
    pub stats: ObfuscationStats,
    /// Notes about the vanilla context (missing or unusable metadata, ...).
    pub notes: Vec<String>,
    /// Pack shaders that failed to parse, with the first diagnostic. They are kept unchanged.
    pub failed: Vec<(String, String)>,
}

/// Identifier-like strings of a JSON document (keys and values). Add those of
/// a pack's shader and post-effect JSON to [`Externals::names`]: the game
/// looks them up by string.
pub fn add_json_strings(v: &serde_json::Value, out: &mut BTreeSet<String>) {
    use serde_json::Value;
    let is_ident = |s: &str| {
        let mut c = s.chars();
        c.next().is_some_and(|f| f.is_ascii_alphabetic() || f == '_') && c.all(|x| x.is_ascii_alphanumeric() || x == '_')
    };
    match v {
        Value::String(s) if is_ident(s) => {
            out.insert(s.clone());
        }
        Value::Array(a) => a.iter().for_each(|x| add_json_strings(x, out)),
        Value::Object(o) => {
            for (k, x) in o {
                if is_ident(k) {
                    out.insert(k.clone());
                }
                add_json_strings(x, out);
            }
        }
        _ => {}
    }
}

/// Sort key: namespace, then path components (directory walk order).
fn order_key(id: &str) -> (&str, Vec<&str>) {
    let (ns, rel) = id.split_once(':').unwrap_or(("", id));
    (ns, rel.split('/').collect())
}

/// Parsed files of `shaders` with every file of a namespace marked
/// line-sensitive when any of them mentions a source-location macro. Failed
/// files add their identifiers to `names` and are returned separately.
fn load(shaders: &[PackShader], mc: Option<&McVersion>, names: &mut BTreeSet<String>) -> (Vec<GroupFile>, Vec<(String, String)>) {
    let mut sorted: Vec<&PackShader> = shaders.iter().collect();
    sorted.sort_by(|a, b| order_key(&a.id).cmp(&order_key(&b.id)));
    let line_ns: BTreeSet<&str> = sorted.iter().filter(|s| s.mentions_source_location).map(|s| s.namespace()).collect();
    let mut files = Vec::new();
    let mut failed = Vec::new();
    for s in sorted {
        match &s.shader {
            Ok(sh) => {
                let mut sh = sh.clone();
                sh.minecraft = mc.cloned();
                sh.uses_line_macro |= line_ns.contains(s.namespace());
                files.push(GroupFile { id: s.id.clone(), shader: sh });
            }
            Err(d) => {
                names.extend(s.unparsed_identifiers.iter().cloned());
                failed.push((s.id.clone(), d.0.first().map(|d| d.to_string()).unwrap_or_default()));
            }
        }
    }
    (files, failed)
}

/// Print (and optionally obfuscate) the pack's shaders as overrides layered
/// over `vanilla`. `externals` holds names the game looks up by string (see
/// [`metadata::embedded_context`] and [`add_json_strings`]).
///
/// Includes, files imported by other shaders, and stages using an import
/// dialect the target version does not process are printed conservatively
/// (without renaming or AST transforms, and with macro-safe expression guards)
/// unless they contain or share a unit with preprocessing that cannot be
/// modeled. Stages are kept unchanged when their import closure is unresolved,
/// contains preprocessing that cannot be modeled, or may be redirected by
/// unresolved overlays. In a printed stage that imports files, only symbols
/// private to the stage may be renamed or rewritten: they occur in the stage
/// alone, under a spelling its imported files never use (see
/// [`crate::group::Unit::open`]). Units without imports use the closed-set
/// obfuscator.
pub fn process_overrides(pack: &[PackShader], vanilla: &Vanilla, externals: &Externals, opts: &PackOptions) -> PackResult {
    let mc = opts.minecraft.as_ref();
    let mut ext = externals.clone();
    let mut result = PackResult::default();
    let (mut files, failed) = load(pack, mc, &mut ext.names);
    result.failed = failed;
    let pack_count = files.len();
    let overridden: BTreeSet<&str> = pack.iter().map(|s| s.id.as_str()).collect();
    let pack_line_ns: BTreeSet<&str> = pack.iter().filter(|s| s.mentions_source_location).map(PackShader::namespace).collect();

    // Metadata stubs carry no preprocessing to scan: their summaries record
    // opaque preprocessing instead.
    let mut stub_opaque: BTreeMap<String, String> = BTreeMap::new();
    let mut stub_ids: BTreeSet<String> = BTreeSet::new();
    let mut stub_identifiers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    match vanilla {
        Vanilla::Sources(sources) => {
            let (fallback, _) = load(sources, mc, &mut ext.names);
            files.extend(fallback.into_iter().filter(|f| !overridden.contains(f.id.as_str())));
            // The names metadata would reserve (see `Export::fallback`).
            for f in &files[pack_count..] {
                ext.reserved.extend(metadata::identifiers(&f.shader));
            }
        }
        Vanilla::Metadata(export, origin) => match export.fallback(|rel| !overridden.contains(format!("minecraft:{rel}").as_str())) {
            Ok(fb) => {
                ext.names.extend(export.preserved_names.iter().cloned());
                ext.reserved.extend(fb.reserved);
                for (id, why) in &fb.missing {
                    result.notes.push(format!("{origin}: {id}: {why}; files importing it are kept unchanged"));
                }
                if opts.obfuscate.as_ref().is_some_and(|o| o.name_order == crate::obfuscate::NameOrder::TextFrequency) {
                    result.notes.push(format!(
                        "{origin} has no letter frequencies of vanilla files; text-frequency names may differ from source-backed output"
                    ));
                }
                stub_opaque = fb.opaque;
                stub_identifiers = fb.identifiers;
                stub_ids.extend(fb.files.iter().map(|(id, _)| id.clone()));
                files.extend(fb.files.into_iter().map(|(id, shader)| GroupFile { id, shader }));
            }
            Err(e) => result.notes.push(format!("{origin}: {e}; files importing vanilla resources are kept unchanged")),
        },
        Vanilla::None(why) => {
            result.notes.push(format!("no vanilla shader context ({why}); files importing vanilla resources are kept unchanged"));
        }
    }

    // Add directive/macro stubs for lexically clean unparsed pack files (e.g.
    // statement-fragment includes) so importing stages can still resolve them.
    let mut unparsed_pack: Vec<&PackShader> = pack.iter().filter(|s| s.shader.is_err()).collect();
    unparsed_pack.sort_by(|a, b| order_key(&a.id).cmp(&order_key(&b.id)));
    for s in unparsed_pack {
        if let Some(us) = &s.unparsed_stub {
            let mut sh = us.shader.clone();
            sh.minecraft = mc.cloned();
            sh.uses_line_macro |= s.mentions_source_location || pack_line_ns.contains(s.namespace());
            if !us.opaque.is_empty() {
                stub_opaque.insert(s.id.clone(), us.opaque.clone());
            }
            stub_identifiers.insert(s.id.clone(), s.unparsed_identifiers.clone());
            stub_ids.insert(s.id.clone());
            files.push(GroupFile { id: s.id.clone(), shader: sh });
        }
    }

    let mut group = ShaderGroup::new(files, mc.cloned());
    let opaque: Vec<String> = group
        .files
        .iter()
        .enumerate()
        .map(|(f, file)| {
            if f < pack_count || !stub_ids.contains(&file.id) {
                metadata::opaque_reasons(&file.shader).into_iter().collect::<Vec<_>>().join(", ")
            } else {
                stub_opaque.get(&file.id).cloned().unwrap_or_default()
            }
        })
        .collect();
    // Why each pack file is copied unchanged (empty if it is printed).
    let mut kept: Vec<Vec<String>> = (0..pack_count)
        .map(|f| {
            let mut why = Vec::new();
            if !opaque[f].is_empty() {
                why.push(format!("preprocessing that cannot be modeled ({})", opaque[f]));
            }
            why
        })
        .collect();
    // Pack files printed conservatively (no renaming or AST transforms).
    let mut minify_only: Vec<bool> = (0..pack_count)
        .map(|f| group.imported.contains(&f) || group.files[f].shader.kind == SourceKind::Include)
        .collect();
    for f in 0..pack_count {
        if minify_only[f] && kept[f].is_empty() {
            if let Some(o) = group
                .units
                .iter()
                .filter(|u| u.files.contains(&f))
                .find_map(|u| u.files.iter().copied().find(|&i| i != f && !opaque[i].is_empty()))
            {
                kept[f].push(format!("shares a unit with {} which has preprocessing that cannot be modeled", group.files[o].id));
            }
        }
    }
    let expected_kind = match ImportStyle::for_version(mc) {
        ImportStyle::MojImport => ImportKind::MojImport,
        ImportStyle::Shaderc => ImportKind::Include,
    };
    for unit in &mut group.units {
        let f = unit.root;
        let shader = &group.files[f].shader;
        let imports = shader.imports();
        if f < pack_count && !minify_only[f] {
            let why = &mut kept[f];
            if opts.has_overlays && !imports.is_empty() {
                why.push("pack.mcmeta declares overlays that may replace imported files".into());
            }
            let own = format!("{}: ", group.files[f].id);
            why.extend(unit.problems.iter().map(|p| p.strip_prefix(&own).unwrap_or(p).to_owned()));
            if let Some(&o) = unit.files.iter().find(|&&i| i != f && !opaque[i].is_empty()) {
                why.push(format!("imports {} with preprocessing that cannot be modeled", group.files[o].id));
            }
            if !imports.is_empty() && mc.is_none() {
                why.push("imports cannot be resolved without a Minecraft version".into());
            } else if imports.iter().any(|d| matches!(d.kind, DirectiveKind::Import { kind, .. } if kind != expected_kind)) {
                minify_only[f] = true;
            }
        }
        if f >= pack_count || kept.get(f).is_some_and(|w| !w.is_empty()) || minify_only.get(f).copied().unwrap_or(false) {
            unit.problems.push("pack does not assert a closed shader set".into());
        } else if !imports.is_empty() {
            // Imported files have potential callers in vanilla and other
            // packs, even if all callers in the supplied inventory are
            // overridden here. They keep every name and definition; only the
            // stage's private symbols may change.
            let mut foreign = BTreeSet::new();
            for &g in unit.files.iter().filter(|&&g| g != f) {
                foreign.extend(metadata::identifiers(&group.files[g].shader));
                if let Some(ids) = stub_identifiers.get(&group.files[g].id) {
                    foreign.extend(ids.iter().cloned());
                }
            }
            unit.open = Some(foreign);
        }
    }

    let raw_cost: CostFn = Arc::new(|s: &str| (s.len() as u64, 0));
    let cost = opts.cost.clone().unwrap_or(raw_cost);
    let style = match &opts.obfuscate {
        Some(o) => {
            let mut o = o.clone();
            o.rename_varyings = false;
            o.rename_fragment_outputs = false;
            o.rename_fields = false;
            result.stats = crate::obfuscate_group(&mut group, &ext, &o);
            PrintStyle::Minified
        }
        None => opts.style,
    };
    let imported = group.imported;
    result.files = group
        .files
        .into_iter()
        .take(pack_count)
        .enumerate()
        .zip(kept)
        .map(|((f, mut file), why)| {
            let output = why.is_empty().then(|| {
                if minify_only[f] {
                    protect_all_expressions(&mut file.shader);
                }
                let mut out = match style {
                    PrintStyle::Minified => crate::print_minified_with_cost(&file.shader, &*cost).0,
                    PrintStyle::Pretty => crate::print(&file.shader, style),
                };
                if imported.contains(&f) && !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                out
            });
            FileResult { id: file.id, output, kept: why }
        })
        .collect();
    // Failed files are kept too; list them in order for callers.
    for (id, _) in &result.failed {
        result.files.push(FileResult { id: id.clone(), output: None, kept: Vec::new() });
    }
    result.files.sort_by(|a, b| order_key(&a.id).cmp(&order_key(&b.id)));
    result
}
