//! Opt-in semantic validation for parsed GLSL stages and Minecraft pipelines.

mod check;
mod interface;
mod pp;
mod sigs;

use std::collections::HashSet;

use crate::ast::{DirectiveKind, ImportKind};
use crate::diag::{ContextFrame, Locator, Severity};
use crate::resolve::{self, ExpandOptions, ImportRequest, ImportStyle};
use crate::{
    parse, Category, Diagnostic, IncludeResolver, LineIndex, McVersion, ParseOptions, Shader,
    ShaderStage, SourceKind, Span,
};

use check::{Checker, Env, Interface};
use pp::{Origin, PpResult};

/// Options for standalone validation of an already parsed AST.
#[derive(Clone, Debug, Default)]
pub struct ValidationOptions {
    /// Names supplied externally. Their types are treated as unknown.
    pub extra_declared: HashSet<String>,
    /// Enable checks for references to undeclared variables.
    pub check_undeclared: bool,
}

/// Check an already parsed file without requiring an entry point or a resolver.
/// For macro-dependent files, use [validate_stage] with a concrete compilation variant.
pub fn validate(shader: &Shader, opts: &ValidationOptions) -> Vec<Diagnostic> {
    #[derive(Default)]
    struct RequiresContext(bool);
    impl crate::visit::Visit for RequiresContext {
        fn visit_directive(&mut self, d: &crate::ast::Directive) {
            self.0 |= !matches!(
                d.kind,
                DirectiveKind::Version { .. } | DirectiveKind::Extension { .. }
            );
        }
        fn enter_branch(&mut self) {
            self.0 = true;
        }
    }
    let mut needs_context = RequiresContext::default();
    crate::visit::walk::items(&mut needs_context, &shader.items);
    if needs_context.0 || shader.uses_line_macro {
        return vec![skipped("source needs an explicit preprocessing context")
            .with_location(shader.locate(Span::DUMMY))];
    }
    let env = environment(shader, false, opts);
    let mut checker = Checker::new(&env);
    checker.unit(&shader.items);
    checker
        .diags
        .into_iter()
        .map(|(span, d)| d.with_location(shader.locate(span)))
        .collect()
}

/// A parsed stage and the source it was parsed from. The source is needed to
/// expand directives and preserve the original diagnostic locations.
#[derive(Clone, Copy)]
pub struct StageSource<'a> {
    /// Resource id used for import lookup and diagnostic locations.
    pub id: &'a str,
    /// Previously parsed AST for the stage.
    pub shader: &'a Shader,
    /// Original text of the stage, used during preprocessing.
    pub source: &'a str,
}

/// Compilation backend whose interface and preprocessing rules apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationBackend {
    /// Minecraft's desktop OpenGL compilation environment.
    OpenGl,
    /// Minecraft's Shaderc/Vulkan compilation environment.
    Vulkan,
}

/// One concrete compilation variant. Use a distinct name for each define set.
/// For Minecraft 26.3 both device backends use Vulkan GLSL and location-based
/// linking. Set `backend` to the actual device API.
pub struct ValidationContext<'a> {
    /// Label used to identify this compilation variant in diagnostics.
    pub name: &'a str,
    /// Minecraft version used for import and pipeline rules.
    pub minecraft: &'a McVersion,
    /// Backend whose stage and linking rules apply.
    pub backend: ValidationBackend,
    /// Injected macro names and optional replacement text.
    pub defines: &'a [(String, Option<String>)],
    /// Source lookup for imports in this compilation variant.
    pub resolver: &'a dyn IncludeResolver,
}

/// External bindings supplied by the Minecraft context inventory.
#[derive(Default)]
pub struct PipelineBindings {
    /// Vertex attribute names configured by the pipeline.
    pub attributes: Vec<String>,
    /// Resource name and configured kind or type.
    pub resources: Vec<(String, String)>,
}

/// Outcome of an explicit stage or pipeline validation.
#[derive(Debug)]
pub struct ValidationResult {
    /// False when at least one stage could not be analyzed completely enough
    /// to run the semantic checks. Errors may still have been found.
    pub checked: bool,
    /// Diagnostics collected during validation.
    pub diagnostics: Vec<Diagnostic>,
}

impl ValidationResult {
    /// Return whether any diagnostic is an error.
    pub fn has_errors(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::is_error)
    }
}

/// Validate one parsed shader using the game's import and define conventions.
pub fn validate_stage(stage: StageSource<'_>, context: &ValidationContext<'_>) -> ValidationResult {
    let (result, _) = analyze_stage(stage, context);
    name_result(result, context.name)
}

/// Validate both stages of a program and check their interface and bindings.
pub fn validate_pipeline(
    vertex: StageSource<'_>,
    fragment: StageSource<'_>,
    context: &ValidationContext<'_>,
    bindings: &PipelineBindings,
) -> ValidationResult {
    if vertex.shader.kind != SourceKind::Stage(ShaderStage::Vertex)
        || fragment.shader.kind != SourceKind::Stage(ShaderStage::Fragment)
    {
        return name_result(
            ValidationResult {
                checked: false,
                diagnostics: vec![Diagnostic::error(
                    Category::Linking,
                    "stage-pair",
                    "expected a vertex stage followed by a fragment stage",
                )],
            },
            context.name,
        );
    }
    let (mut vertex_result, v) = analyze_stage(vertex, context);
    let (fragment_result, f) = analyze_stage(fragment, context);
    vertex_result.checked &= fragment_result.checked;
    vertex_result
        .diagnostics
        .extend(fragment_result.diagnostics);
    if let (Some(v), Some(f)) = (v, f) {
        vertex_result
            .diagnostics
            .extend(interface::check(&v, &f, context, bindings));
    }
    name_result(vertex_result, context.name)
}

fn name_result(mut result: ValidationResult, name: &str) -> ValidationResult {
    for d in &mut result.diagnostics {
        d.message = format!("[{name}] {}", d.message);
    }
    result
}

struct Analyzed {
    interface: Interface,
    stage: Shader,
    expanded: Option<resolve::ExpandedSource>,
    pp: PpResult,
}

impl Analyzed {
    fn locate(&self, span: Span) -> crate::Location {
        self.pp.origin_of(span.start).map_or_else(
            || self.stage.locate(span),
            |origin| origin_location(&self.pp, self.expanded.as_ref(), origin, span.len()).0,
        )
    }
}

fn environment(shader: &Shader, vulkan: bool, opts: &ValidationOptions) -> Env {
    let mut es = shader.glsl_version == 100;
    let mut extensions = false;
    crate::visit::for_each_directive(&shader.items, &mut |d| match &d.kind {
        DirectiveKind::Version { profile, .. } => es |= profile.as_deref() == Some("es"),
        DirectiveKind::Extension { name, behavior } if behavior != "disable" => {
            extensions |= !matches!(
                name.as_str(),
                "GL_GOOGLE_include_directive"
                    | "GL_ARB_explicit_attrib_location"
                    | "GL_ARB_separate_shader_objects"
            );
        }
        _ => {}
    });
    Env {
        version: shader.glsl_version,
        es,
        stage: match shader.kind {
            SourceKind::Stage(stage) => stage,
            SourceKind::Include => ShaderStage::Fragment,
        },
        vulkan,
        extensions,
        check_undeclared: opts.check_undeclared,
        extra_declared: opts.extra_declared.clone(),
        fragment_source: shader.kind == SourceKind::Include,
    }
}

fn skipped(message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(
        Severity::Note,
        Category::Unsupported,
        "validation-incomplete",
        message,
    )
}

fn incomplete(diagnostics: Vec<Diagnostic>) -> (ValidationResult, Option<Analyzed>) {
    (
        ValidationResult {
            checked: false,
            diagnostics,
        },
        None,
    )
}

struct LegacyResolver<'a> {
    inner: &'a dyn IncludeResolver,
    version: &'a McVersion,
}

impl IncludeResolver for LegacyResolver<'_> {
    fn resolve(&self, req: &ImportRequest<'_>) -> Result<crate::ResolvedInclude, String> {
        if *self.version == McVersion(vec![1, 21, 1]) {
            if req
                .root
                .split_once(':')
                .map_or(req.root, |(_, path)| path)
                .starts_with("shaders/program/")
            {
                return Err(
                    "Minecraft 1.21.1 post-processing stages do not support `#moj_import`".into(),
                );
            }
            if req.path.contains(':') {
                return Err(
                    "Minecraft 1.21.1 does not resolve namespaced `#moj_import` operands".into(),
                );
            }
        }
        self.inner.resolve(req)
    }
}

fn analyze_stage(
    input: StageSource<'_>,
    ctx: &ValidationContext<'_>,
) -> (ValidationResult, Option<Analyzed>) {
    if input.shader.kind == SourceKind::Include {
        return incomplete(vec![skipped(
            "validate this include through its importing stage",
        )
        .with_location(input.shader.locate(Span::DUMMY))]);
    }
    let style = ImportStyle::for_version(Some(ctx.minecraft));
    let shaderc = style == ImportStyle::Shaderc;
    let vulkan = shaderc || ctx.backend == ValidationBackend::Vulkan;
    let mut expanded = None;
    if !shaderc {
        let resolver = LegacyResolver {
            inner: ctx.resolver,
            version: ctx.minecraft,
        };
        match resolve::expand_imports_mapped(
            input.id,
            input.source,
            &resolver,
            &ExpandOptions::for_style(style),
        ) {
            Ok(mut e) => {
                let at = e.expanded.source.find('\n').map_or(0, |i| i + 1);
                let text = resolve::inject_defines_after_first_lf(&e.expanded.source, ctx.defines);
                resolve::insert_segment(
                    &mut e.segments,
                    at,
                    text.len() - e.expanded.source.len(),
                    "<defines>",
                );
                if text.len() != e.expanded.source.len() {
                    let inserted = &text[at..at + text.len() - e.expanded.source.len()];
                    e.files.push(("<defines>".into(), inserted.into()));
                }
                e.expanded.source = text;
                expanded = Some(e);
            }
            Err(mut d) => {
                for item in &mut d.0 {
                    if item.code == "unresolved-import" {
                        item.category = Category::Minecraft;
                    }
                }
                return incomplete(d.0);
            }
        }
    }

    let input_text = expanded
        .as_ref()
        .map_or(input.source, |e| e.expanded.source.as_str());
    let mut include = |req: &pp::IncludeReq<'_>| {
        let found = ctx.resolver.resolve(&ImportRequest {
            kind: ImportKind::Include,
            angle: req.angle,
            path: req.path,
            from: req.from,
            root: input.id,
            style,
        })?;
        Ok((found.id, found.source))
    };
    let mut predefined = if shaderc {
        ctx.defines.to_vec()
    } else {
        Vec::new()
    };
    if vulkan && !predefined.iter().any(|(name, _)| name == "VULKAN") {
        predefined.push(("VULKAN".into(), Some("100".into())));
    }
    let pp = pp::preprocess(
        input.id,
        input_text,
        &mut pp::PpOptions {
            predefined,
            include: shaderc.then_some(&mut include as &mut _),
            moj_import_invalid: shaderc,
            max_tokens: 500_000,
        },
    );
    if !pp.indeterminate.is_empty() {
        // Diagnostics in branches reached using an unknown condition are
        // speculative, including preprocessing errors.
        return incomplete(
            pp.indeterminate
                .iter()
                .map(|(o, why)| at_origin(skipped(why), &pp, expanded.as_ref(), o, 0))
                .collect(),
        );
    }
    if !pp.errors.is_empty() {
        return incomplete(
            pp.errors
                .iter()
                .map(|(o, d)| at_origin(d.clone(), &pp, expanded.as_ref(), o, 0))
                .collect(),
        );
    }

    let options = ParseOptions {
        path: Some(input.id.to_owned()),
        kind: input.shader.kind,
        minecraft: Some(ctx.minecraft.clone()),
        default_glsl_version: 110,
        ..Default::default()
    };
    let stage = match parse(&pp.text, &options) {
        Ok(s) => s,
        Err(d) => {
            return incomplete(
                d.0.into_iter()
                    .map(|d| {
                        let span = d.location.as_ref().map_or(Span::DUMMY, |l| l.span);
                        let note =
                            skipped(format!("cannot analyze the expanded syntax: {}", d.message));
                        match pp.origin_of(span.start) {
                            Some(o) => at_origin(note, &pp, expanded.as_ref(), o, span.len()),
                            None => note,
                        }
                    })
                    .collect(),
            )
        }
    };
    let env = environment(
        &stage,
        vulkan,
        &ValidationOptions {
            check_undeclared: true,
            ..Default::default()
        },
    );
    let mut checker = Checker::new(&env);
    checker.unit(&stage.items);
    let mut diagnostics: Vec<_> = checker
        .diags
        .into_iter()
        .map(|(span, d)| match pp.origin_of(span.start) {
            Some(o) => at_origin(d, &pp, expanded.as_ref(), o, span.len()),
            None => d.with_location(stage.locate(span)),
        })
        .collect();
    if !checker.iface.has_main {
        diagnostics.push(
            Diagnostic::error(
                Category::Semantic,
                "missing-main",
                "stage has no definition of `main`",
            )
            .with_location(input.shader.locate(Span::DUMMY)),
        );
    }
    let analyzed = Analyzed {
        interface: checker.iface,
        stage,
        expanded,
        pp,
    };
    (
        ValidationResult {
            checked: true,
            diagnostics,
        },
        Some(analyzed),
    )
}

fn at_origin(
    mut d: Diagnostic,
    pp: &PpResult,
    expanded: Option<&resolve::ExpandedSource>,
    origin: &Origin,
    len: usize,
) -> Diagnostic {
    let (location, mut chain) = origin_location(pp, expanded, origin, len);
    if let Some(name) = &origin.macro_name {
        chain.push(ContextFrame {
            kind: format!("in expansion of macro `{name}` at"),
            location: location.clone(),
        });
    }
    d.location = Some(location);
    d.context.extend(chain);
    d
}

fn origin_location(
    pp: &PpResult,
    expanded: Option<&resolve::ExpandedSource>,
    origin: &Origin,
    len: usize,
) -> (crate::Location, Vec<ContextFrame>) {
    let file = &pp.files[origin.file as usize];
    if let Some((e, (segment, off))) =
        expanded.and_then(|e| e.origin(origin.offset as usize).map(|m| (e, m)))
    {
        if let Some((id, text)) = e.files.iter().find(|(id, _)| *id == segment.file) {
            let chain = segment
                .chain
                .iter()
                .filter_map(|(id, offset)| {
                    let (_, text) = e.files.iter().find(|(f, _)| f == id)?;
                    Some(ContextFrame {
                        kind: "imported from".into(),
                        location: locate(id, &LineIndex::new(text), text, *offset, 0),
                    })
                })
                .collect();
            return (locate(id, &LineIndex::new(text), text, off, len), chain);
        }
    }
    let mut chain = Vec::new();
    let mut parent = file.parent;
    while let Some((index, offset)) = parent {
        let file = &pp.files[index as usize];
        chain.push(ContextFrame {
            kind: "included from".into(),
            location: locate(&file.id, &file.lines, &file.text, offset as usize, 0),
        });
        parent = file.parent;
    }
    chain.reverse();
    (
        locate(
            &file.id,
            &file.lines,
            &file.text,
            origin.offset as usize,
            len,
        ),
        chain,
    )
}

fn locate(id: &str, index: &LineIndex, text: &str, off: usize, len: usize) -> crate::Location {
    let mut start = off.min(text.len());
    while !text.is_char_boundary(start) {
        start -= 1;
    }
    let end = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .count();
    let end = if end == 0 {
        start
    } else {
        start + len.min(end)
    };
    Locator {
        path: Some(id),
        index,
    }
    .locate(Span::new(start, end))
}
