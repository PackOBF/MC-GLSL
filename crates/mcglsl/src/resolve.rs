//! Include resolution (`#moj_import`, `#include`) and import expansion.
//!
//! Parsing never resolves imports. This module maps import directives to
//! resource ids and sources, and can textually expand them the way Minecraft
//! does before handing a stage to the GLSL compiler (used for compilation
//! contexts, validation and development-time compiler checks).
//!
//! Resource ids have the form `namespace:shaders/...` (e.g.
//! `minecraft:shaders/include/fog.glsl`).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use crate::ast::{DirectiveKind, ImportKind};
use crate::{parse, Category, Diagnostic, Diagnostics, McVersion, ParseOptions, SourceKind};

/// How import operands map to resource ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportStyle {
    /// Minecraft's own `#moj_import` expander (up to 26.2): `<[ns:]path>` is
    /// under `shaders/include/`, `"path"` is relative to the including
    /// stage's directory. Imports are expanded before conditionals and
    /// deduplicated per root stage.
    MojImport,
    /// 26.3+: Shaderc `#include` callback; both forms are `[ns:]path` under
    /// `shaders/include/`, no deduplication (files use include guards).
    Shaderc,
}

impl ImportStyle {
    /// Select the import rules for a Minecraft version. An unspecified version uses legacy rules.
    pub fn for_version(v: Option<&McVersion>) -> ImportStyle {
        match v {
            Some(v) if *v >= McVersion(vec![26, 3]) => ImportStyle::Shaderc,
            _ => ImportStyle::MojImport,
        }
    }
}

/// Information needed to resolve an import in its compilation context.
#[derive(Clone, Debug)]
pub struct ImportRequest<'a> {
    /// Directive spelling used by the source.
    pub kind: ImportKind,
    /// Whether the operand used angle brackets.
    pub angle: bool,
    /// Operand path with delimiters removed.
    pub path: &'a str,
    /// Resource id of the file containing the directive.
    pub from: &'a str,
    /// Resource id of the root stage being compiled.
    pub root: &'a str,
    /// Import rules governing the request.
    pub style: ImportStyle,
}

/// Source returned by an include resolver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedInclude {
    /// Canonical resource id (used for deduplication).
    pub id: String,
    /// Contents of the resolved resource.
    pub source: String,
}

/// Supplies include sources. Implement this to plug in custom pack stacks.
pub trait IncludeResolver {
    /// Load an include or return a human-readable resolution error.
    fn resolve(&self, req: &ImportRequest<'_>) -> Result<ResolvedInclude, String>;
}

fn normalize_path(p: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            s => out.push(s),
        }
    }
    out.join("/")
}

/// Mojang prepends the accumulated quoted directory to either kind of
/// nested operand. An angle import clears the prefix for its children.
pub(crate) fn nested_operand(style: ImportStyle, prefix: &str, path: &str, angle: bool) -> (String, String) {
    if style == ImportStyle::Shaderc { return (path.to_owned(), String::new()); }
    let operand = format!("{prefix}{path}");
    let child = if angle { "" } else { operand.rsplit_once('/').map_or("", |(dir, _)| &operand[..dir.len() + 1]) };
    let child = child.to_owned();
    (operand, child)
}

/// Compute the resource id an import refers to.
pub fn resolve_id(req: &ImportRequest<'_>) -> Result<String, String> {
    let split_ns = |s: &str| -> (String, String) {
        match s.split_once(':') {
            Some((ns, p)) => (ns.to_string(), p.to_string()),
            None => ("minecraft".to_string(), s.to_string()),
        }
    };
    if req.angle || req.style == ImportStyle::Shaderc {
        let (ns, p) = split_ns(req.path);
        if ns.is_empty() || p.is_empty() {
            return Err(format!("invalid resource location `{}`", req.path));
        }
        return Ok(format!("{ns}:shaders/include/{p}"));
    }
    if req.path.contains(':') {
        return Err(format!("quoted import `{}` must not contain a namespace", req.path));
    }
    let (ns, root_path) = split_ns(req.root);
    let dir = root_path.rsplit_once('/').map_or("", |(d, _)| d);
    Ok(format!("{ns}:{}", normalize_path(&format!("{dir}/{}", req.path))))
}

/// In-memory sources keyed by resource id.
#[derive(Clone, Debug, Default)]
pub struct MemoryResolver {
    /// Include source text keyed by canonical resource id.
    pub files: HashMap<String, String>,
}

impl MemoryResolver {
    /// Create an empty in-memory resolver.
    pub fn new() -> Self {
        Self::default()
    }
    /// Insert or replace the source at a resource id.
    pub fn insert(&mut self, id: impl Into<String>, source: impl Into<String>) -> &mut Self {
        self.files.insert(id.into(), source.into());
        self
    }
}

impl IncludeResolver for MemoryResolver {
    fn resolve(&self, req: &ImportRequest<'_>) -> Result<ResolvedInclude, String> {
        let id = resolve_id(req)?;
        match self.files.get(&id) {
            Some(s) => Ok(ResolvedInclude { id, source: s.clone() }),
            None => Err(format!("`{id}` not found")),
        }
    }
}

/// Filesystem resolver. Maps namespaces to directories that contain `shaders/`
/// (for a resource pack: `<pack>/assets/<ns>`; for the vanilla corpus:
/// `vanilla-shaders/vanilla/<version>`).
#[derive(Clone, Debug, Default)]
pub struct FsResolver {
    /// Filesystem roots keyed by resource namespace.
    pub namespaces: HashMap<String, PathBuf>,
}

impl FsResolver {
    /// Resolver for a resource pack directory (all `assets/*` namespaces).
    pub fn for_pack(pack: impl Into<PathBuf>) -> std::io::Result<FsResolver> {
        let pack = pack.into();
        let mut namespaces = HashMap::new();
        for e in std::fs::read_dir(pack.join("assets"))? {
            let e = e?;
            if e.file_type()?.is_dir() {
                namespaces.insert(e.file_name().to_string_lossy().into_owned(), e.path());
            }
        }
        Ok(FsResolver { namespaces })
    }

    /// Resolver where the `minecraft` namespace is `dir` (containing `shaders/`).
    pub fn minecraft_dir(dir: impl Into<PathBuf>) -> FsResolver {
        let mut namespaces = HashMap::new();
        namespaces.insert("minecraft".to_string(), dir.into());
        FsResolver { namespaces }
    }

    /// Translate a namespaced resource id to its filesystem path.
    pub fn path_of(&self, id: &str) -> Option<PathBuf> {
        let (ns, p) = id.split_once(':')?;
        Some(self.namespaces.get(ns)?.join(p))
    }
}

impl IncludeResolver for FsResolver {
    fn resolve(&self, req: &ImportRequest<'_>) -> Result<ResolvedInclude, String> {
        let id = resolve_id(req)?;
        let path = self.path_of(&id).ok_or_else(|| format!("unknown namespace in `{id}`"))?;
        std::fs::read_to_string(&path)
            .map(|source| ResolvedInclude { id, source })
            .map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// Options for [`expand_imports`].
#[derive(Clone, Debug)]
pub struct ExpandOptions {
    /// Import rules used during expansion.
    pub style: ImportStyle,
    /// Which directive kinds to expand.
    pub expand_moj_import: bool,
    /// Whether to expand standard #include directives.
    pub expand_include: bool,
    /// Expand each resolved id at most once per root (Minecraft <= 26.2).
    pub dedupe: bool,
    /// Remove `#version` from imported files (Minecraft comments it out).
    pub strip_imported_version: bool,
    /// Raise the root `#version` number to the highest imported version
    /// (Minecraft <= 26.2).
    pub raise_root_version: bool,
    /// Safety limit on nesting, capped at 64 by the expander.
    pub max_depth: usize,
}

impl ExpandOptions {
    /// Create expansion options for the selected Minecraft import style.
    pub fn for_style(style: ImportStyle) -> ExpandOptions {
        match style {
            ImportStyle::MojImport => ExpandOptions {
                style,
                expand_moj_import: true,
                expand_include: false,
                dedupe: true,
                strip_imported_version: true,
                raise_root_version: true,
                max_depth: 32,
            },
            ImportStyle::Shaderc => ExpandOptions {
                style,
                expand_moj_import: false,
                expand_include: true,
                dedupe: false,
                strip_imported_version: false,
                raise_root_version: false,
                max_depth: 32,
            },
        }
    }
}

/// Result of [`expand_imports`].
#[derive(Clone, Debug)]
pub struct Expanded {
    /// Expanded GLSL text.
    pub source: String,
    /// Resource ids that were expanded, in order.
    pub included: Vec<String>,
    /// Highest `#version` found in imported files (Minecraft raises the root version to it).
    pub max_imported_version: Option<u32>,
}

#[cfg_attr(not(feature = "validation"), allow(dead_code))]
pub(crate) struct ExpandedSource {
    pub expanded: Expanded,
    pub segments: Vec<SourceSegment>,
    pub files: Vec<(String, String)>,
}

/// A run of expanded source copied from one file.
#[derive(Clone, Debug)]
#[cfg_attr(not(feature = "validation"), allow(dead_code))]
pub(crate) struct SourceSegment {
    pub out: usize,
    pub file: String,
    pub file_offset: usize,
    pub chain: Vec<(String, usize)>,
}

#[cfg(feature = "validation")]
impl ExpandedSource {
    pub fn origin(&self, offset: usize) -> Option<(&SourceSegment, usize)> {
        let i = self.segments.partition_point(|s| s.out <= offset).checked_sub(1)?;
        let segment = &self.segments[i];
        Some((segment, segment.file_offset + (offset - segment.out)))
    }
}

/// Insert `len` bytes of synthetic text (from `file`) at `at` of an
/// expanded text, updating `segments`.
#[cfg(feature = "validation")]
pub(crate) fn insert_segment(segments: &mut Vec<SourceSegment>, at: usize, len: usize, file: &str) {
    if len == 0 {
        return;
    }
    let mut out = Vec::with_capacity(segments.len() + 2);
    for (i, s) in segments.iter().enumerate() {
        let end = segments.get(i + 1).map_or(usize::MAX, |n| n.out);
        if s.out >= at {
            out.push(SourceSegment { out: s.out + len, ..s.clone() });
        } else {
            out.push(s.clone());
            if at < end {
                out.push(SourceSegment { out: at + len, file_offset: s.file_offset + (at - s.out), ..s.clone() });
            }
        }
    }
    out.push(SourceSegment { out: at, file: file.to_string(), file_offset: 0, chain: Vec::new() });
    out.sort_by_key(|s| s.out);
    *segments = out;
}

/// Textually expand imports of `root_source` (resource id `root_id`).
///
/// Imports are found through the parsed AST (in every conditional branch,
/// never in comments), and each import directive line is replaced by the
/// (recursively expanded) imported text. This approximates Minecraft's
/// expander for development-time compiler checks; it does not emit Mojang's
/// `#line` source-id directives.
pub fn expand_imports(
    root_id: &str,
    root_source: &str,
    resolver: &dyn IncludeResolver,
    opts: &ExpandOptions,
) -> Result<Expanded, Diagnostics> {
    expand_imports_impl(root_id, root_source, resolver, opts, false).map(|result| result.expanded)
}

#[cfg(feature = "validation")]
pub(crate) fn expand_imports_mapped(
    root_id: &str,
    root_source: &str,
    resolver: &dyn IncludeResolver,
    opts: &ExpandOptions,
) -> Result<ExpandedSource, Diagnostics> {
    expand_imports_impl(root_id, root_source, resolver, opts, true)
}

fn expand_imports_impl(
    root_id: &str,
    root_source: &str,
    resolver: &dyn IncludeResolver,
    opts: &ExpandOptions,
    track_origins: bool,
) -> Result<ExpandedSource, Diagnostics> {
    let mut seen = HashSet::new();
    let mut st = ExpandState {
        included: Vec::new(), max_version: None, track_origins, files: Vec::new(), chain: Vec::new(),
        active: HashSet::from([root_id.to_owned()]), bytes_left: crate::lexer::MAX_SOURCE_BYTES, imports_left: 1024,
    };
    let (mut source, mut segments) = expand_rec(root_id, root_id, root_source, "", true, resolver, opts, &mut seen, &mut st, 0)?;
    if let (true, Some(maxv)) = (opts.raise_root_version, st.max_version) {
        // The root `#version` precedes every import, so its offset is unchanged.
        let shader = parse(root_source, &ParseOptions::for_path(root_id))?;
        let first_import = shader.imports().first().map_or(usize::MAX, |d| d.span.start as usize);
        let mut ver = None;
        crate::visit::for_each_directive(&shader.items, &mut |d| {
            if let DirectiveKind::Version { number, profile } = &d.kind {
                if ver.is_none() {
                    ver = Some((d.span, number.clone(), profile.clone()));
                }
            }
        });
        if let Some((span, number, profile)) = ver {
            if number.parse::<u32>().is_ok_and(|n| n < maxv) && (span.end as usize) <= first_import {
                let mut line = format!("#version {maxv}");
                if let Some(p) = profile {
                    line.push(' ');
                    line.push_str(&p);
                }
                let (a, b) = (span.start as usize, span.end as usize);
                let delta = line.len() as isize - (b - a) as isize;
                source.replace_range(a..b, &line);
                for sg in &mut segments {
                    if sg.out >= b {
                        sg.out = (sg.out as isize + delta) as usize;
                    }
                }
                if track_origins {
                    let out = a + line.len();
                    let next = SourceSegment { out, file: root_id.to_string(), file_offset: b, chain: Vec::new() };
                    let i = segments.partition_point(|s| s.out < out);
                    if segments.get(i).map_or(true, |s| s.out != out) {
                        segments.insert(i, next);
                    }
                }
            }
        }
    }
    Ok(ExpandedSource {
        expanded: Expanded { source, included: st.included, max_imported_version: st.max_version },
        segments,
        files: st.files,
    })
}

struct ExpandState {
    included: Vec<String>,
    max_version: Option<u32>,
    track_origins: bool,
    files: Vec<(String, String)>,
    chain: Vec<(String, usize)>,
    active: HashSet<String>,
    bytes_left: usize,
    imports_left: usize,
}

#[allow(clippy::too_many_arguments)]
fn expand_rec(
    root: &str,
    id: &str,
    src: &str,
    prefix: &str,
    is_root: bool,
    resolver: &dyn IncludeResolver,
    opts: &ExpandOptions,
    seen: &mut HashSet<String>,
    st: &mut ExpandState,
    depth: usize,
) -> Result<(String, Vec<SourceSegment>), Diagnostics> {
    if depth > opts.max_depth.min(64) {
        return Err(Diagnostics(vec![Diagnostic::error(Category::Io, "include-depth", format!("include nesting too deep at `{id}`"))]));
    }
    st.bytes_left = st.bytes_left.checked_sub(src.len()).ok_or_else(|| Diagnostics(vec![
        Diagnostic::error(Category::Preprocessing, "include-size-limit", "combined import source exceeds 4 MiB"),
    ]))?;
    let po = ParseOptions {
        path: Some(id.to_string()),
        kind: if is_root { SourceKind::from_path(id) } else { SourceKind::Include },
        ..Default::default()
    };
    let shader = parse(src, &po)?;
    if st.track_origins {
        st.files.push((id.to_string(), src.to_string()));
    }
    // Collect (span, replacement, segments of the replacement) triples.
    let mut repl: Vec<(usize, usize, String, Vec<SourceSegment>)> = Vec::new();
    let mut directives = Vec::new();
    crate::visit::for_each_directive(&shader.items, &mut |d| directives.push(d.clone()));
    for d in directives {
        match &d.kind {
            DirectiveKind::Version { number, .. } if !is_root && opts.strip_imported_version => {
                if let Ok(n) = number.parse::<u32>() {
                    st.max_version = Some(st.max_version.map_or(n, |m: u32| m.max(n)));
                }
                repl.push((d.span.start as usize, d.span.end as usize, String::new(), Vec::new()));
            }
            DirectiveKind::Import { kind, angle, path } => {
                let wanted = match kind {
                    ImportKind::MojImport => opts.expand_moj_import,
                    ImportKind::Include => opts.expand_include,
                };
                if !wanted {
                    continue;
                }
                st.imports_left = st.imports_left.checked_sub(1).ok_or_else(|| Diagnostics(vec![
                    Diagnostic::error(Category::Preprocessing, "include-count-limit", "import expansion exceeds 1,024 lookups")
                        .with_location(shader.locate(d.span)),
                ]))?;
                let (operand, child_prefix) = nested_operand(opts.style, prefix, path, *angle);
                let req = ImportRequest { kind: *kind, angle: *angle, path: &operand, from: id, root, style: opts.style };
                let inc = resolver.resolve(&req).map_err(|e| {
                    Diagnostics(vec![Diagnostic::error(Category::Io, "unresolved-import", e)
                        .with_location(shader.locate(d.span))])
                })?;
                let (text, segs) = if opts.dedupe && !seen.insert(inc.id.clone()) {
                    (String::new(), Vec::new())
                } else {
                    if !opts.dedupe && !st.active.insert(inc.id.clone()) {
                        return Err(Diagnostics(vec![Diagnostic::error(
                            Category::Preprocessing, "include-cycle", format!("cyclic import of `{}`", inc.id),
                        ).with_location(shader.locate(d.span))]));
                    }
                    st.included.push(inc.id.clone());
                    if st.track_origins {
                        st.chain.push((id.to_string(), d.span.start as usize));
                    }
                    let result = crate::grow(|| expand_rec(root, &inc.id, &inc.source, &child_prefix, false, resolver, opts, seen, st, depth + 1));
                    st.active.remove(&inc.id);
                    if st.track_origins {
                        st.chain.pop();
                    }
                    let (mut t, segs) = result.map_err(|mut diags| {
                        if st.track_origins {
                            for diag in &mut diags.0 {
                                diag.context.insert(0, crate::diag::ContextFrame {
                                    kind: "imported from".into(), location: shader.locate(d.span),
                                });
                            }
                        }
                        diags
                    })?;
                    if !t.ends_with('\n') {
                        t.push('\n');
                    }
                    (t, segs)
                };
                repl.push((d.span.start as usize, d.span.end as usize, text, segs));
            }
            _ => {}
        }
    }
    repl.sort_by_key(|r| r.0);
    let mut out = String::with_capacity(src.len());
    let mut segs: Vec<SourceSegment> = Vec::new();
    let own = |out: usize, file_offset: usize| SourceSegment { out, file: id.to_string(), file_offset, chain: st.chain.clone() };
    let mut pos = 0;
    for (s, e, t, child) in repl {
        if st.track_origins {
            segs.push(own(out.len(), pos));
        }
        out.push_str(&src[pos..s]);
        // Replace the directive; drop its trailing newline if the replacement ends with one.
        let base = out.len();
        segs.extend(child.into_iter().map(|mut c| {
            c.out += base;
            c
        }));
        out.push_str(&t);
        pos = e;
        if t.ends_with('\n') {
            if src[pos..].starts_with("\r\n") {
                pos += 2;
            } else if src[pos..].starts_with('\n') {
                pos += 1;
            }
        }
    }
    if st.track_origins {
        segs.push(own(out.len(), pos));
    }
    out.push_str(&src[pos..]);
    // Keep the last segment starting at each offset (empty runs are dropped).
    let mut dedup: Vec<SourceSegment> = Vec::with_capacity(segs.len());
    for sg in segs {
        if dedup.last().is_some_and(|l| l.out == sg.out) {
            dedup.pop();
        }
        dedup.push(sg);
    }
    Ok((out, dedup))
}

/// Insert `defines` the way Minecraft 1.21.2–26.2 does: right after the
/// first LF of the (expanded) source, followed by `#line 1 0`. With no
/// defines, the source is returned unchanged. Values: `None` = empty
/// replacement list.
pub fn inject_defines_after_first_lf(src: &str, defines: &[(String, Option<String>)]) -> String {
    if defines.is_empty() {
        return src.to_string();
    }
    let mut block = String::new();
    for (k, v) in defines {
        match v {
            Some(v) => block.push_str(&format!("#define {k} {v}\n")),
            None => block.push_str(&format!("#define {k}\n")),
        }
    }
    block.push_str("#line 1 0\n");
    let at = src.find('\n').map_or(0, |i| i + 1);
    let mut out = String::with_capacity(src.len() + block.len());
    out.push_str(&src[..at]);
    out.push_str(&block);
    out.push_str(&src[at..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids() {
        let r = |path: &str, angle: bool, style| {
            resolve_id(&ImportRequest {
                kind: ImportKind::MojImport,
                angle,
                path,
                from: "minecraft:shaders/core/a.vsh",
                root: "minecraft:shaders/core/a.vsh",
                style,
            })
        };
        assert_eq!(r("fog.glsl", true, ImportStyle::MojImport).unwrap(), "minecraft:shaders/include/fog.glsl");
        assert_eq!(r("ex:a/b.glsl", true, ImportStyle::MojImport).unwrap(), "ex:shaders/include/a/b.glsl");
        assert_eq!(r("../include/x.glsl", false, ImportStyle::MojImport).unwrap(), "minecraft:shaders/include/x.glsl");
        assert_eq!(r("x.glsl", false, ImportStyle::Shaderc).unwrap(), "minecraft:shaders/include/x.glsl");
    }

    #[test]
    fn expand_dedupe() {
        let mut m = MemoryResolver::new();
        m.insert("minecraft:shaders/include/a.glsl", "#version 330\nfloat a;\n#moj_import <b.glsl>\n");
        m.insert("minecraft:shaders/include/b.glsl", "float b;");
        let root = "#version 150\n#moj_import <a.glsl>\n#ifdef X\n#moj_import <b.glsl>\n#endif\nvoid main(){}\n";
        let e = expand_imports("minecraft:shaders/core/r.vsh", root, &m, &ExpandOptions::for_style(ImportStyle::MojImport)).unwrap();
        assert_eq!(e.source, "#version 330\n\nfloat a;\nfloat b;\n#ifdef X\n\n#endif\nvoid main(){}\n");
        assert_eq!(e.max_imported_version, Some(330));
    }

    #[test]
    fn defines() {
        let s = inject_defines_after_first_lf("#version 150\nx", &[("A".into(), Some("1".into())), ("B".into(), None)]);
        assert_eq!(s, "#version 150\n#define A 1\n#define B\n#line 1 0\nx");
    }
}
