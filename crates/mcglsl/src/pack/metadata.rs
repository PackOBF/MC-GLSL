//! Compact vanilla shader metadata for offline `process-pack`.
//!
//! `process-pack` layers a partial pack over vanilla shaders. The vanilla
//! files never reach the output; they only decide which pack files are safe
//! to rewrite and which names new identifiers must avoid. This module
//! summarizes exactly that information per Minecraft version, so the
//! command runs without the vanilla corpus. See `docs/PACK_METADATA.md`.
//!
//! A summary keeps, per vanilla shader file: its `#version` line, its import
//! directives as written, macro-form import kinds, the names of macros it
//! defines, whether it observes `__LINE__`/`__FILE__`, opaque preprocessing
//! (stringification, token pasting, directives hidden in comments, BOM), the
//! stages whose translation units include it, and the identifier spellings it
//! uses (never-generated names). It holds no function bodies, expressions,
//! macro bodies or ASTs.
//!
//! At use time each summary becomes a *stub*: a tiny GLSL file holding only
//! the version, the import directives and empty macro definitions. Stubs
//! join the shader group in place of the vanilla sources, so the existing
//! import resolution, unit closure and macro protection run unchanged, and an
//! override in the pack replaces the stub at the same resource id.


use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{DirectiveKind, ExternalItem, ImportKind};
use crate::{Externals, McVersion, ParseOptions, Shader};
use serde_json::{json, Map, Value};

/// Value of the `format` field.
pub const FORMAT: &str = "mcglsl-pack-metadata";
/// Schema revision understood by this build.
pub const SCHEMA_VERSION: u64 = 1;

mod embedded {
    include!(concat!(env!("OUT_DIR"), "/embedded_metadata.rs"));
}

/// Summary of one parsed vanilla shader file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileSummary {
    /// First top-level `#version` operand(s), e.g. `150` or `330 core`.
    pub version: Option<String>,
    /// Import directives in source order, any branch: `moj_import <fog.glsl>`.
    pub imports: Vec<String>,
    /// Directive kinds (`moj_import`, `include`) of imports whose target is
    /// unknown: macro operands or imports inside unparsed branches.
    pub import_tokens: BTreeSet<String>,
    /// Macros defined anywhere in the file.
    pub macros: BTreeSet<String>,
    /// Identifier spellings of the file's symbols that a generated name could take.
    pub identifiers: BTreeSet<String>,
    /// The text mentions `__LINE__` or `__FILE__`.
    pub observes_source_location: bool,
    /// Reasons the file's preprocessing cannot be modeled.
    pub opaque: BTreeSet<String>,
    /// Stages (pack-relative paths) whose translation unit includes this file.
    pub used_by: BTreeSet<String>,
}

/// A vanilla file and what is known about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileStatus {
    /// Parsed and summarized.
    Parsed(FileSummary),
    /// The parser rejected the file; it cannot satisfy imports. Holds the first diagnostic.
    Unparsed(String),
}

/// Metadata export for one Minecraft version.
#[derive(Clone, Debug)]
pub struct Export {
    pub minecraft: McVersion,
    /// Resource-pack format `(major, minor)` from the version inventory.
    pub pack_version: (u64, u64),
    /// Externally visible names from the version inventory.
    pub externals: Externals,
    /// `(vertex, fragment)` stage paths linked by the inventory's programs.
    pub pairings: Vec<(String, String)>,
    /// Identifier-like strings from vanilla JSON under `shaders/` and tokens of unparsed files.
    pub preserved_names: BTreeSet<String>,
    /// Any vanilla shader file mentions `__LINE__` or `__FILE__`.
    pub observes_source_location: bool,
    /// Vanilla shader files keyed by pack-relative path (`shaders/core/x.vsh`).
    pub files: BTreeMap<String, FileStatus>,
    /// FNV-1a 64 digests of the corpus files and the inventory used.
    pub corpus_digest: String,
    pub inventory_digest: String,
}

pub fn fnv1a(parts: &mut dyn Iterator<Item = Vec<u8>>) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for p in parts {
        for b in p.into_iter().chain([0xff]) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("fnv1a64:{h:016x}")
}

/// Why a parsed file's preprocessing cannot be modeled (empty if it can).
/// Shared with `process-pack`, which applies it to pack files.
pub fn opaque_reasons(shader: &Shader) -> BTreeSet<String> {
    use crate::ast::Directive;
    use crate::lexer::{Tok, Token};
    use crate::visit::{walk, Visit};

    struct Opaque(BTreeSet<String>);
    impl Visit for Opaque {
        fn visit_directive(&mut self, d: &Directive) {
            match &d.kind {
                DirectiveKind::ImportTokens { .. } => {
                    self.0.insert("macro-form-import".into());
                }
                DirectiveKind::Define { body, .. } if body.iter().any(|t| matches!(t.text.as_str(), "#" | "##")) => {
                    self.0.insert("stringify-or-paste".into());
                }
                _ => {}
            }
        }

        fn visit_raw_tokens(&mut self, tokens: &Vec<Token>) {
            if tokens.iter().any(|t| {
                matches!(&t.tok, Tok::Directive(d) if d.name == "define"
                    && d.tokens.iter().any(|t| t.is_punct("#") || t.is_punct("##")))
            }) {
                self.0.insert("stringify-or-paste".into());
            }
        }
    }
    let mut opaque = Opaque(BTreeSet::new());
    for w in &shader.warnings {
        if matches!(w.code, "directive-in-comment" | "byte-order-mark") {
            opaque.0.insert(w.code.to_string());
        }
    }
    walk::items(&mut opaque, &shader.items);
    opaque.0
}

fn import_text(kind: ImportKind, angle: bool, path: &str) -> String {
    let k = match kind {
        ImportKind::MojImport => "moj_import",
        ImportKind::Include => "include",
    };
    if angle {
        format!("{k} <{path}>")
    } else {
        format!("{k} \"{path}\"")
    }
}

/// Kinds of imports with unknown targets, as `ShaderGroup` detects them.
fn import_token_kinds(shader: &Shader) -> BTreeSet<String> {
    use crate::visit::{walk, Visit};
    struct Scan(BTreeSet<String>);
    impl Visit for Scan {
        fn visit_directive(&mut self, d: &crate::ast::Directive) {
            if let DirectiveKind::ImportTokens { kind, .. } = &d.kind {
                self.0.insert(if *kind == ImportKind::MojImport { "moj_import" } else { "include" }.into());
            }
        }
        fn visit_raw_tokens(&mut self, tokens: &Vec<crate::lexer::Token>) {
            for t in tokens {
                if let crate::lexer::Tok::Directive(d) = &t.tok {
                    if matches!(d.name.as_str(), "moj_import" | "include") {
                        self.0.insert(d.name.clone());
                    }
                }
            }
        }
    }
    let mut s = Scan(BTreeSet::new());
    walk::items(&mut s, &shader.items);
    s.0
}

/// A name the obfuscator could ever generate (mirrors its allocation filter).
fn generatable(name: &str) -> bool {
    !crate::builtins::is_implementation_name(name) && !name.contains("__") && name != "main"
}

/// Spellings of a file's symbols that a generated name could take
/// ([`FileSummary::identifiers`]): declared and referenced names, macro
/// names and every name a macro body or raw branch mentions.
pub fn identifiers(shader: &Shader) -> BTreeSet<String> {
    let syms = crate::symbols::analyze(shader);
    syms.locals
        .iter()
        .map(|l| l.name.as_str())
        .chain(syms.globals.keys().map(String::as_str))
        .filter(|n| generatable(n))
        .map(str::to_owned)
        .collect()
}

pub fn summarize(shader: &Shader, text: &str) -> FileSummary {
    let version = shader.items.iter().find_map(|it| match it {
        ExternalItem::Directive(d) => match &d.kind {
            DirectiveKind::Version { number, profile } => {
                Some(profile.as_ref().map_or_else(|| number.clone(), |p| format!("{number} {p}")))
            }
            _ => None,
        },
        _ => None,
    });
    let imports = shader
        .imports()
        .iter()
        .filter_map(|d| match &d.kind {
            DirectiveKind::Import { kind, angle, path } => Some(import_text(*kind, *angle, path)),
            _ => None,
        })
        .collect();
    FileSummary {
        version,
        imports,
        import_tokens: import_token_kinds(shader),
        macros: crate::transform::macro_names(shader).into_iter().collect(),
        identifiers: identifiers(shader),
        observes_source_location: text.contains("__LINE__") || text.contains("__FILE__"),
        opaque: opaque_reasons(shader),
        used_by: BTreeSet::new(),
    }
}

// --- serialization -----------------------------------------------------------

struct Table(BTreeMap<String, usize>);

impl Table {
    fn ids<'a>(&self, names: impl IntoIterator<Item = &'a String>) -> Value {
        let mut v: Vec<usize> = names.into_iter().map(|n| self.0[n]).collect();
        v.sort_unstable();
        json!(v)
    }
}

fn set_json(s: &BTreeSet<String>) -> Value {
    json!(s.iter().collect::<Vec<_>>())
}

impl Export {
    /// Deterministic JSON text: one line per top-level field and per file.
    pub fn to_json(&self) -> String {
        let mut names = BTreeSet::new();
        for set in [&self.externals.names, &self.externals.varyings, &self.externals.fragment_outputs, &self.externals.defines, &self.preserved_names] {
            names.extend(set.iter().cloned());
        }
        for f in self.files.values() {
            if let FileStatus::Parsed(s) = f {
                names.extend(s.macros.iter().cloned());
                names.extend(s.identifiers.iter().cloned());
            }
        }
        let table = Table(names.iter().enumerate().map(|(i, n)| (n.clone(), i)).collect());
        let mut top: Vec<(&str, Value)> = vec![
            ("format", json!(FORMAT)),
            ("schema_version", json!(SCHEMA_VERSION)),
            ("minecraft_version", json!(self.minecraft.to_string())),
            ("pack_version", json!({"major": self.pack_version.0, "minor": self.pack_version.1})),
            (
                "import_style",
                json!(match crate::resolve::ImportStyle::for_version(Some(&self.minecraft)) {
                    crate::resolve::ImportStyle::MojImport => "moj_import",
                    crate::resolve::ImportStyle::Shaderc => "include",
                }),
            ),
            ("sources", json!({"corpus": self.corpus_digest, "inventory": self.inventory_digest})),
            ("observes_source_location", json!(self.observes_source_location)),
            ("names", json!(names)),
            (
                "externals",
                json!({
                    "names": table.ids(&self.externals.names),
                    "varyings": table.ids(&self.externals.varyings),
                    "fragment_outputs": table.ids(&self.externals.fragment_outputs),
                    "defines": table.ids(&self.externals.defines),
                }),
            ),
            ("preserved_names", table.ids(&self.preserved_names)),
            ("pairings", json!(self.pairings.iter().map(|(v, f)| [v, f]).collect::<Vec<_>>())),
        ];
        let mut out = String::from("{\n");
        for (k, v) in top.drain(..) {
            out.push_str(&format!("{}:{},\n", json!(k), v));
        }
        out.push_str("\"files\":{\n");
        let n = self.files.len();
        for (i, (path, f)) in self.files.iter().enumerate() {
            let mut m = Map::new();
            match f {
                FileStatus::Unparsed(msg) => {
                    m.insert("status".into(), json!("unparsed"));
                    m.insert("error".into(), json!(msg));
                }
                FileStatus::Parsed(s) => {
                    if let Some(v) = &s.version {
                        m.insert("version".into(), json!(v));
                    }
                    if !s.imports.is_empty() {
                        m.insert("imports".into(), json!(s.imports));
                    }
                    if !s.import_tokens.is_empty() {
                        m.insert("import_tokens".into(), set_json(&s.import_tokens));
                    }
                    if !s.macros.is_empty() {
                        m.insert("macros".into(), table.ids(&s.macros));
                    }
                    if !s.identifiers.is_empty() {
                        m.insert("identifiers".into(), table.ids(&s.identifiers));
                    }
                    if s.observes_source_location {
                        m.insert("observes_source_location".into(), json!(true));
                    }
                    if !s.opaque.is_empty() {
                        m.insert("opaque".into(), set_json(&s.opaque));
                    }
                    if !s.used_by.is_empty() {
                        m.insert("used_by".into(), set_json(&s.used_by));
                    }
                }
            }
            out.push_str(&format!("{}:{}{}\n", json!(path), Value::Object(m), if i + 1 < n { "," } else { "" }));
        }
        out.push_str("}\n}\n");
        out
    }

    /// Parse and check an export. Errors describe why it is unusable.
    pub fn from_json(text: &str) -> Result<Export, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("not valid JSON: {e}"))?;
        if v["format"] != FORMAT {
            return Err(format!("not a `{FORMAT}` file"));
        }
        match v["schema_version"].as_u64() {
            Some(SCHEMA_VERSION) => {}
            Some(n) => return Err(format!("schema_version {n} is not supported (this build reads {SCHEMA_VERSION})")),
            None => return Err("missing schema_version".into()),
        }
        let bad = |what: &str| format!("malformed `{what}`");
        let minecraft: McVersion =
            v["minecraft_version"].as_str().ok_or_else(|| bad("minecraft_version"))?.parse()?;
        let pack_version = (
            v["pack_version"]["major"].as_u64().ok_or_else(|| bad("pack_version"))?,
            v["pack_version"]["minor"].as_u64().ok_or_else(|| bad("pack_version"))?,
        );
        let names: Vec<String> = v["names"]
            .as_array()
            .ok_or_else(|| bad("names"))?
            .iter()
            .map(|n| n.as_str().map(str::to_owned).ok_or_else(|| bad("names")))
            .collect::<Result<_, _>>()?;
        let ids = |x: &Value, what: &str| -> Result<BTreeSet<String>, String> {
            match x {
                Value::Null => Ok(BTreeSet::new()),
                Value::Array(a) => a
                    .iter()
                    .map(|i| {
                        i.as_u64().and_then(|i| names.get(i as usize)).cloned().ok_or_else(|| bad(what))
                    })
                    .collect(),
                _ => Err(bad(what)),
            }
        };
        let strings = |x: &Value, what: &str| -> Result<Vec<String>, String> {
            match x {
                Value::Null => Ok(Vec::new()),
                Value::Array(a) => a.iter().map(|s| s.as_str().map(str::to_owned).ok_or_else(|| bad(what))).collect(),
                _ => Err(bad(what)),
            }
        };
        let e = &v["externals"];
        let externals = Externals {
            names: ids(&e["names"], "externals.names")?,
            varyings: ids(&e["varyings"], "externals.varyings")?,
            fragment_outputs: ids(&e["fragment_outputs"], "externals.fragment_outputs")?,
            defines: ids(&e["defines"], "externals.defines")?,
            reserved: BTreeSet::new(),
        };
        let mut pairings = Vec::new();
        for p in v["pairings"].as_array().ok_or_else(|| bad("pairings"))? {
            let pair = strings(p, "pairings")?;
            let [a, b] = <[String; 2]>::try_from(pair).map_err(|_| bad("pairings"))?;
            pairings.push((a, b));
        }
        let mut files = BTreeMap::new();
        for (path, f) in v["files"].as_object().ok_or_else(|| bad("files"))? {
            if !path.starts_with("shaders/") || path.split('/').any(|s| s.is_empty() || s == "." || s == "..") {
                return Err(format!("invalid file path `{path}`"));
            }
            let status = if f["status"] == "unparsed" {
                FileStatus::Unparsed(f["error"].as_str().unwrap_or_default().to_owned())
            } else {
                let w = |k: &str| format!("files.{path}.{k}");
                let imports = strings(&f["imports"], &w("imports"))?;
                for i in &imports {
                    let ok = ["moj_import <", "moj_import \"", "include <", "include \""].iter().any(|p| i.starts_with(p))
                        && !i.contains('\n');
                    if !ok {
                        return Err(bad(&w("imports")));
                    }
                }
                let import_tokens: BTreeSet<String> = strings(&f["import_tokens"], &w("import_tokens"))?.into_iter().collect();
                if import_tokens.iter().any(|k| k != "moj_import" && k != "include") {
                    return Err(bad(&w("import_tokens")));
                }
                FileStatus::Parsed(FileSummary {
                    version: f["version"].as_str().map(str::to_owned),
                    imports,
                    import_tokens,
                    macros: ids(&f["macros"], &w("macros"))?,
                    identifiers: ids(&f["identifiers"], &w("identifiers"))?,
                    observes_source_location: f["observes_source_location"].as_bool().unwrap_or(false),
                    opaque: strings(&f["opaque"], &w("opaque"))?.into_iter().collect(),
                    used_by: strings(&f["used_by"], &w("used_by"))?.into_iter().collect(),
                })
            };
            files.insert(path.clone(), status);
        }
        Ok(Export {
            minecraft,
            pack_version,
            externals,
            pairings,
            preserved_names: ids(&v["preserved_names"], "preserved_names")?,
            observes_source_location: v["observes_source_location"].as_bool().ok_or_else(|| bad("observes_source_location"))?,
            files,
            corpus_digest: v["sources"]["corpus"].as_str().unwrap_or_default().to_owned(),
            inventory_digest: v["sources"]["inventory"].as_str().unwrap_or_default().to_owned(),
        })
    }

    /// Stub source standing in for a summarized file in a shader group.
    pub fn stub_source(s: &FileSummary) -> String {
        let mut out = String::new();
        if let Some(v) = &s.version {
            out.push_str(&format!("#version {v}\n"));
        }
        for i in &s.imports {
            out.push_str(&format!("#{i}\n"));
        }
        for k in &s.import_tokens {
            out.push_str(&format!("#{k} MCGLSL_UNKNOWN_IMPORT\n"));
        }
        for m in &s.macros {
            out.push_str(&format!("#define {m}\n"));
        }
        out
    }
}

/// Stub files for a group, plus the information the stubs cannot carry.
pub struct Fallback {
    /// `(resource id, stub)` in vanilla directory walk order.
    pub files: Vec<(String, Shader)>,
    /// Ids whose summaries record opaque preprocessing, with the reasons.
    pub opaque: BTreeMap<String, String>,
    /// Spellings of the summarized files' symbols ([`Externals::reserved`]).
    pub reserved: BTreeSet<String>,
    /// Per stub id: the spellings of that file's symbols, which the stub
    /// itself does not declare.
    pub identifiers: BTreeMap<String, BTreeSet<String>>,
    /// Vanilla files without a usable summary, with the reason.
    pub missing: Vec<(String, String)>,
}

/// Sort key matching `walk_files` (per directory, by file name).
fn walk_key(path: &str) -> Vec<&str> {
    path.split('/').collect()
}

impl Export {
    /// Build stubs for every summarized file that `keep` accepts (`keep`
    /// rejects resource paths overridden by the pack).
    pub fn fallback(&self, keep: impl Fn(&str) -> bool) -> Result<Fallback, String> {
        let mut paths: Vec<&String> = self.files.keys().collect();
        paths.sort_by(|a, b| walk_key(a).cmp(&walk_key(b)));
        let mut out = Fallback { files: Vec::new(), opaque: BTreeMap::new(), reserved: BTreeSet::new(), identifiers: BTreeMap::new(), missing: Vec::new() };
        for path in paths {
            if !keep(path) {
                continue;
            }
            let id = format!("minecraft:{path}");
            match &self.files[path] {
                FileStatus::Unparsed(msg) => out.missing.push((id, format!("unparsed in the vanilla corpus: {msg}"))),
                FileStatus::Parsed(s) => {
                    let mut opts = ParseOptions::for_path(path);
                    opts.minecraft = Some(self.minecraft.clone());
                    let mut stub = crate::parse(&Self::stub_source(s), &opts)
                        .map_err(|d| format!("metadata stub for {path} does not parse: {d}"))?;
                    // `process-pack --vanilla-dir` marks every vanilla file
                    // when any of them mentions a source-location macro.
                    stub.uses_line_macro = self.observes_source_location;
                    if !s.opaque.is_empty() {
                        out.opaque.insert(id.clone(), s.opaque.iter().cloned().collect::<Vec<_>>().join(", "));
                    }
                    out.reserved.extend(s.identifiers.iter().cloned());
                    out.identifiers.insert(id.clone(), s.identifiers.clone());
                    out.files.push((id, stub));
                }
            }
        }
        Ok(out)
    }
}

/// A version and its resource-pack format `(major, minor)`.
pub type VersionFormat = (McVersion, (u64, u64));

/// Embedded exports: `(minecraft version, JSON text)`.
pub fn embedded() -> impl Iterator<Item = (&'static str, &'static str)> {
    embedded::EXPORTS.iter().copied()
}

/// The embedded export for `mc`, if this build carries one.
pub fn embedded_for(mc: &McVersion) -> Option<Result<Export, String>> {
    let (_, text) = embedded().find(|(v, _)| v.parse::<McVersion>().ok().as_ref() == Some(mc))?;
    Some(Export::from_json(text).and_then(|e| {
        if &e.minecraft == mc {
            Ok(e)
        } else {
            Err(format!("embedded export for {mc} declares version {}", e.minecraft))
        }
    }))
}

/// Externally visible names of every embedded version (the same union
/// `--data data/minecraft` produces) and the embedded `(version, pack format)` list.
pub fn embedded_context() -> (Externals, Vec<VersionFormat>) {
    let mut ext = Externals::default();
    let mut formats = Vec::new();
    for (v, text) in embedded() {
        match Export::from_json(text) {
            Ok(e) => {
                ext.names.extend(e.externals.names);
                ext.varyings.extend(e.externals.varyings);
                ext.fragment_outputs.extend(e.externals.fragment_outputs);
                ext.defines.extend(e.externals.defines);
                formats.push((e.minecraft, e.pack_version));
            }
            Err(err) => eprintln!("warning: embedded metadata for {v} is unusable: {err}"),
        }
    }
    (ext, formats)
}

/// `mcglsl export-metadata`: regenerate (or `--check`) one export per
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stubs_carry_imports_macros_and_version() {
        let s = FileSummary {
            version: Some("150".into()),
            imports: vec!["moj_import <fog.glsl>".into(), "moj_import \"x/y.glsl\"".into()],
            import_tokens: ["include".to_string()].into(),
            macros: ["A".to_string(), "B".to_string()].into(),
            ..Default::default()
        };
        let text = Export::stub_source(&s);
        let shader = crate::parse(&text, &ParseOptions::for_path("shaders/include/a.glsl")).unwrap();
        assert_eq!(shader.imports().len(), 2);
        assert_eq!(crate::transform::macro_names(&shader).len(), 2);
        assert!(text.starts_with("#version 150\n"));
        assert!(text.contains("#include MCGLSL_UNKNOWN_IMPORT"));
    }
}

