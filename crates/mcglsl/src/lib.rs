//! # mcglsl
//!
//! Parser, printer, minifier and obfuscator for Minecraft Java Edition GLSL shaders.
//!
//! * [`parse`] turns GLSL source into a [`Shader`] (an AST) without
//!   evaluating the preprocessor: every conditional branch is kept, imports
//!   (`#moj_import`, `#include`) stay as directives. Parsing checks lexical
//!   and syntactic correctness only; a successful parse says nothing about
//!   semantic validity.
//! * [`print()`] serializes a [`Shader`] in [`PrintStyle::Pretty`] or
//!   [`PrintStyle::Minified`] form. Both re-parse to the same normalized AST
//!   ([`normalize()`]).
//! * [`minify`] is `parse` + `print(Minified)`.
//! * The `validation` feature adds `validate`, an explicit, opt-in
//!   post-parse semantic check.
//! * [`obfuscate_group`] / [`obfuscate()`] transform parsed shaders for the
//!   smallest output (scope-aware renaming coordinated across includes and
//!   stages, plus optional proven-safe AST changes); print the result with
//!   the minified printer.
//!
//! ```
//! use mcglsl::{minify, normalize, obfuscate, parse, print, ObfuscateOptions, ParseOptions, PrintStyle, Profile};
//!
//! let source = "#version 150\nout vec4 color;\nvoid main() { float brightness = 0.5; color = vec4(brightness); }";
//! let options = ParseOptions::for_path("example.fsh");
//! let mut shader = parse(source, &options)?;
//! let pretty = print(&shader, PrintStyle::Pretty);
//! let compact = minify(source, &options)?;
//! assert_eq!(normalize(&shader), normalize(&parse(&pretty, &options)?));
//! assert_eq!(normalize(&shader), normalize(&parse(&compact, &options)?));
//!
//! let stats = obfuscate(&mut shader, &ObfuscateOptions::for_profile(Profile::Conservative))
//!     .map_err(|diagnostic| diagnostic.to_string())?;
//! let obfuscated = print(&shader, PrintStyle::Minified);
//! assert!(stats.renamed_identifiers > 0);
//! assert!(obfuscated.len() < compact.len());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub mod ast;
pub mod builtins;
pub mod diag;
pub mod group;
pub mod keywords;
pub mod lexer;
pub mod literal;
pub mod normalize;
pub mod obfuscate;
#[cfg(feature = "pack")]
pub mod pack;
mod parser;
pub mod print;
pub mod resolve;
pub mod symbols;
pub mod transform;
pub mod types;
pub mod simplify;
pub mod inline;
pub mod visit;

/// Run `f` with enough stack, growing it on the heap if needed. Used at every
/// recursion point so deeply nested input cannot overflow the stack.
#[inline]
pub(crate) fn grow<R>(f: impl FnOnce() -> R) -> R {
    stacker::maybe_grow(64 * 1024, 1024 * 1024, f)
}

#[cfg(feature = "validation")]
pub mod validate;

pub use ast::NodeId;
pub use diag::{Category, Diagnostic, Diagnostics, LineIndex, Location, Severity, Span};
pub use normalize::normalize;
pub use group::{GroupFile, ShaderGroup, Unit};
pub use obfuscate::{obfuscate, obfuscate_group, Externals, ObfuscateOptions, ObfuscationStats, Profile};
pub use print::{print, print_minified_with_cost, print_with, LiteralSpelling, PrintOptions, PrintStyle};
pub use resolve::{FsResolver, ImportRequest, IncludeResolver, MemoryResolver, ResolvedInclude};
#[cfg(feature = "validation")]
pub use validate::{
    validate, validate_pipeline, validate_stage, PipelineBindings, StageSource, ValidationBackend,
    ValidationContext, ValidationOptions, ValidationResult,
};

use std::fmt;
use std::str::FromStr;

/// Shader pipeline stage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderStage {
    /// Vertex processing stage.
    Vertex,
    /// Fragment shading stage.
    Fragment,
    /// Geometry processing stage.
    Geometry,
    /// Compute stage.
    Compute,
}

impl ShaderStage {
    /// Infer from a Minecraft file extension (`.vsh`, `.fsh`) or common GLSL ones.
    pub fn from_path(path: &str) -> Option<ShaderStage> {
        let ext = path.rsplit('.').next()?;
        Some(match ext {
            "vsh" | "vert" => ShaderStage::Vertex,
            "fsh" | "frag" => ShaderStage::Fragment,
            "gsh" | "geom" => ShaderStage::Geometry,
            "csh" | "comp" => ShaderStage::Compute,
            _ => return None,
        })
    }

    /// Lowercase stage name used in diagnostics and reports.
    pub fn as_str(self) -> &'static str {
        match self {
            ShaderStage::Vertex => "vertex",
            ShaderStage::Fragment => "fragment",
            ShaderStage::Geometry => "geometry",
            ShaderStage::Compute => "compute",
        }
    }
}

/// Whether a source is a complete stage or a shared include fragment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SourceKind {
    /// A complete stage (`.vsh`, `.fsh`).
    Stage(ShaderStage),
    /// A shared include file (`.glsl`), not a standalone translation unit.
    Include,
}

impl SourceKind {
    /// Infer the stage from a recognized file extension, or treat the file as an include.
    pub fn from_path(path: &str) -> SourceKind {
        match ShaderStage::from_path(path) {
            Some(s) => SourceKind::Stage(s),
            None => SourceKind::Include,
        }
    }
}

/// A Minecraft Java Edition version such as `1.21.4` or `26.1`.
/// Also accepts the corpus directory spelling `v1-21-4`.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct McVersion(pub Vec<u32>);

impl FromStr for McVersion {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        let s = s.trim().trim_start_matches('v');
        let parts: Result<Vec<u32>, _> = s.split(['.', '-']).map(str::parse).collect();
        match parts {
            Ok(p) if !p.is_empty() => Ok(McVersion(p)),
            _ => Err(format!("invalid Minecraft version `{s}`")),
        }
    }
}

impl fmt::Display for McVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s: Vec<String> = self.0.iter().map(u32::to_string).collect();
        f.write_str(&s.join("."))
    }
}

/// Options for [`parse`].
#[derive(Clone, Debug)]
pub struct ParseOptions {
    /// File path used in diagnostics (and to infer `kind` with [`ParseOptions::for_path`]).
    pub path: Option<String>,
    /// Whether the input is a complete stage or a shared include.
    pub kind: SourceKind,
    /// Minecraft version (informational for parsing; used by include resolution
    /// and later passes).
    pub minecraft: Option<McVersion>,
    /// GLSL version used to classify keywords when the source has no
    /// `#version` directive (include files). Default 330.
    pub default_glsl_version: u32,
    /// Complete set of macro names supplied by other files and compilation
    /// variants, when known. Without this context imports can supply any name.
    pub external_macros: Option<std::sync::Arc<std::collections::HashSet<String>>>,
}

impl Default for ParseOptions {
    fn default() -> Self {
        ParseOptions {
            path: None,
            kind: SourceKind::Stage(ShaderStage::Fragment),
            minecraft: None,
            default_glsl_version: 330,
            external_macros: None,
        }
    }
}

impl ParseOptions {
    /// Options with `path` set and `kind` inferred from the extension.
    pub fn for_path(path: &str) -> ParseOptions {
        ParseOptions { path: Some(path.to_string()), kind: SourceKind::from_path(path), ..Default::default() }
    }
}

/// A parsed shader source file (stage or include fragment).
#[derive(Clone, Debug)]
pub struct Shader {
    /// File-scope items in source order.
    pub items: Vec<ast::ExternalItem>,
    /// Source path or resource id used in diagnostics.
    pub path: Option<String>,
    /// Stage or shared include classification.
    pub kind: SourceKind,
    /// Minecraft version attached by the caller, when known.
    pub minecraft: Option<McVersion>,
    /// GLSL version used for keyword classification (from `#version` or the default).
    pub glsl_version: u32,
    /// Printers preserve original line numbers. Set by [`parse`] when the
    /// source refers to `__LINE__` or `__FILE__`; callers processing a set of files should
    /// set it on every file when any file of the set uses `__LINE__` (a macro
    /// defined in an include can observe the includer's lines).
    pub uses_line_macro: bool,
    /// Line index of the original source (for spans → line/column).
    pub line_index: LineIndex,
    /// Non-fatal diagnostics produced while parsing.
    pub warnings: Vec<Diagnostic>,
    pub(crate) next_id: u32,
}

impl Shader {
    /// Allocate a fresh [`NodeId`] (for transformations that create nodes).
    pub fn fresh_id(&mut self) -> NodeId {
        self.next_id += 1;
        NodeId(self.next_id - 1)
    }

    /// Upper bound (exclusive) of node ids in use.
    pub fn id_bound(&self) -> u32 {
        self.next_id
    }

    /// Locate a byte span within the original shader source.
    pub fn locate(&self, span: Span) -> Location {
        diag::Locator { path: self.path.as_deref(), index: &self.line_index }.locate(span)
    }

    /// Import directives of this file, in source order (including those inside
    /// conditional branches).
    pub fn imports(&self) -> Vec<&ast::Directive> {
        let mut out = Vec::new();
        visit::for_each_directive(&self.items, &mut |d| {
            if matches!(d.kind, ast::DirectiveKind::Import { .. }) {
                out.push(d);
            }
        });
        out
    }
}

fn find_version(tokens: &[lexer::Token]) -> Option<u32> {
    tokens.iter().find_map(|t| match &t.tok {
        lexer::Tok::Directive(d) if d.name == "version" => d.tokens.first().and_then(|n| n.text().parse().ok()),
        _ => None,
    })
}

/// Parse GLSL source. Returns the AST, or all diagnostics if there was at
/// least one lexical/syntactic/preprocessing error. Warnings of a successful
/// parse are in [`Shader::warnings`].
///
/// Parsing never validates semantics and never needs an include resolver:
/// imports are kept as directives (see [`resolve`] to load them).
pub fn parse(src: &str, opts: &ParseOptions) -> Result<Shader, Diagnostics> {
    if src.len() > lexer::MAX_SOURCE_BYTES {
        let mut diag = lexer::source_limit();
        diag.location = Some(diag::Locator { path: opts.path.as_deref(), index: &LineIndex::new("") }.locate(Span::DUMMY));
        return Err(Diagnostics(vec![diag]));
    }
    let line_index = LineIndex::new(src);
    let locator = diag::Locator { path: opts.path.as_deref(), index: &line_index };
    let lx = lexer::lex(src);
    let version = find_version(&lx.tokens).unwrap_or(opts.default_glsl_version);
    let uses_line_macro = lx.tokens.iter().any(|t| match &t.tok {
        lexer::Tok::Ident(s) => matches!(s.as_str(), "__LINE__" | "__FILE__"),
        lexer::Tok::Directive(d) => d.tokens.iter().any(|t| matches!(t.text(), "__LINE__" | "__FILE__")),
        _ => false,
    });
    let mut diags = lx.diagnostics;
    if src.starts_with('\u{FEFF}') {
        diags.push(
            Diagnostic::warning(Category::Lexical, "byte-order-mark", "UTF-8 byte order mark ignored (it is not printed)")
                .with_location(Location { path: None, span: Span::new(0, 3), line: 0, column: 0, end_line: 0, end_column: 0 }),
        );
    }
    for sp in &lx.directive_like_comments {
        diags.push(
            Diagnostic::warning(
                Category::Minecraft,
                "directive-in-comment",
                "comment contains an import directive; Minecraft's textual import expander may act on it, \
                 and printing removes comments",
            )
            .with_location(Location { path: None, span: *sp, line: 0, column: 0, end_line: 0, end_column: 0 }),
        );
    }
    let out = parser::Parser::new(lx.tokens, version, src.len(), opts.kind, opts.external_macros.as_deref()).parse();
    diags.extend(out.diagnostics);
    for d in &mut diags {
        if let Some(loc) = &d.location {
            d.location = Some(locator.locate(loc.span));
        }
    }
    if diags.iter().any(Diagnostic::is_error) {
        diags.sort_by_key(|d| d.location.as_ref().map(|l| l.span.start));
        return Err(Diagnostics(diags));
    }
    Ok(Shader {
        items: out.items,
        path: opts.path.clone(),
        kind: opts.kind,
        minecraft: opts.minecraft.clone(),
        glsl_version: version,
        uses_line_macro,
        line_index,
        warnings: diags,
        next_id: out.next_id,
    })
}

/// Lossless minification: `print(&parse(src)?, PrintStyle::Minified)`.
///
/// Always uses the shortest equivalent literal spellings and compact
/// imports. [`print_minified_with_cost`] (used by the CLI with libdeflate)
/// may instead keep original spellings or spaced imports when they are
/// smaller, so the two can differ in bytes but never in the normalized AST.
/// Each is deterministic and idempotent on its own.
pub fn minify(src: &str, opts: &ParseOptions) -> Result<String, Diagnostics> {
    Ok(print(&parse(src, opts)?, PrintStyle::Minified))
}
