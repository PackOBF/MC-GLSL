//! Size-focused obfuscation: scope-aware identifier renaming plus optional,
//! individually configurable AST transformations (see [`crate::transform`]).
//!
//! The output is always printed by the shared minified printer. See
//! `docs/ARCHITECTURE.md` ("Obfuscation") for the design and safety rules.
//!
//! Pipeline ([`obfuscate_group`]):
//! 1. [`crate::symbols::analyze`] resolves every identifier of every file to
//!    a local symbol or a global-scope name.
//! 2. Symbols are unified into *identities* that must share one new name:
//!    a global-scope name is one identity across all files of every
//!    translation unit it occurs in (includes link units together);
//!    declarations in sibling preprocessor branches, ambiguous references,
//!    names used by macros/conditions/raw branches, and (optionally)
//!    cross-stage varyings of linked stage pairs are unified too.
//! 3. Identities that are externally visible or cannot be classified are
//!    preserved (see [`PreserveReason`]).
//! 4. New names are allocated greedily by reference count, shortest first,
//!    reusing names wherever the scopes cannot interfere.
//! 5. Renames are applied by [`crate::ast::NodeId`], then the enabled AST
//!    transformations run, each kept per file only if it does not increase
//!    the caller's size metrics.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::sync::Arc;

use crate::ast::{NodeId, PpToken};
use crate::builtins::is_implementation_name;
use crate::group::{GroupFile, ShaderGroup};
use crate::symbols::{analyze, FileSymbols, GlobalInfo, LocalKind, Target, UnionWith};
use crate::visit::{IdentRole, VisitMut};
use crate::{Diagnostic, Shader, ShaderStage};

/// Obfuscation profile (a preset of [`ObfuscateOptions`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Profile {
    /// Lossless minification plus renaming of private symbols: locals,
    /// parameters, and globals/functions/macros that no shared include
    /// declares or references.
    Conservative,
    /// Conservative plus coordinated renaming of symbols shared through
    /// includes, struct members, and proven size-reducing AST changes.
    #[default]
    Balanced,
    /// Balanced plus coordinated renaming of cross-stage varyings and
    /// further structural transformations.
    Aggressive,
}

impl Profile {
    /// Lowercase profile name accepted by the CLI and by `FromStr`.
    pub fn as_str(self) -> &'static str {
        match self {
            Profile::Conservative => "conservative",
            Profile::Balanced => "balanced",
            Profile::Aggressive => "aggressive",
        }
    }
    /// Presets in order from Conservative to Aggressive.
    pub const ALL: [Profile; 3] = [Profile::Conservative, Profile::Balanced, Profile::Aggressive];
}

impl std::str::FromStr for Profile {
    type Err = String;
    fn from_str(s: &str) -> Result<Profile, String> {
        match s {
            "conservative" => Ok(Profile::Conservative),
            "balanced" => Ok(Profile::Balanced),
            "aggressive" => Ok(Profile::Aggressive),
            _ => Err(format!("unknown profile `{s}` (conservative, balanced, aggressive)")),
        }
    }
}

/// Size metric used to accept or reject transformations per file:
/// returns `(raw bytes, compressed bytes)`. The core crate never compresses;
/// callers pass e.g. a libdeflate measurement. Without one, only raw size counts.
pub type CostFn = Arc<dyn Fn(&str) -> (u64, u64) + Send + Sync>;

/// Order in which short names are handed out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NameOrder {
    /// `a`..`z`, `A`..`Z`, `_`, then two-character names.
    #[default]
    Alphabetic,
    /// Letters ordered by their frequency in the group's minified output
    /// (most frequent first), which can help entropy coding.
    TextFrequency,
}

/// Order in which identities receive names (each takes the shortest name
/// still free for it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Allocation {
    /// Most occurrences first.
    #[default]
    Frequency,
    /// Most occurrences first, but cross-stage varyings after everything
    /// else, so enabling varying renaming does not change any other name.
    CrossStageLast,
    /// In order of first occurrence (declaration order).
    FirstOccurrence,
}

/// Renaming settings, AST rewrites, and the size metric for obfuscation.
#[derive(Clone)]
pub struct ObfuscateOptions {
    /// Preset used to initialize these settings. Use [`Self::for_profile`] to
    /// construct all settings for a preset.
    pub profile: Profile,
    /// Names that must never be renamed (in addition to the built-in rules).
    pub preserve: Vec<String>,
    /// Rename parameters, local variables and local struct types.
    pub rename_locals: bool,
    /// Rename functions, private global variables/constants and struct
    /// types declared at file scope.
    pub rename_globals: bool,
    /// Rename macros defined in the group (never Minecraft-injected ones).
    pub rename_macros: bool,
    /// Also rename global-scope symbols that occur in a shared include
    /// (consistently in every importing unit). If false, they are preserved.
    pub rename_include_symbols: bool,
    /// Rename struct members (never interface block members).
    pub rename_fields: bool,
    /// Rename `out`/`in` varyings consistently across every linked stage
    /// pair (needs [`ShaderGroup::pairings`]).
    pub rename_varyings: bool,
    /// Rename the output of fragment shaders that declare exactly one output
    /// (its location is then 0 whatever its name). Off in every profile:
    /// Minecraft's data lists outputs as interface names, although no
    /// version looks them up by name (see `docs/ARCHITECTURE.md`).
    pub rename_fragment_outputs: bool,
    /// Order of candidate spellings in the short-name pool.
    pub name_order: NameOrder,
    /// Order of symbol identities when assigning short names.
    pub allocation: Allocation,
    /// Enabled AST rewrites.
    pub transforms: crate::transform::TransformOptions,
    /// Size metric for per-file acceptance of transformations and literal
    /// spelling. `None`: raw size only.
    pub cost: Option<CostFn>,
}

impl fmt::Debug for ObfuscateOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObfuscateOptions")
            .field("profile", &self.profile)
            .field("preserve", &self.preserve)
            .field("rename_locals", &self.rename_locals)
            .field("rename_globals", &self.rename_globals)
            .field("rename_macros", &self.rename_macros)
            .field("rename_include_symbols", &self.rename_include_symbols)
            .field("rename_fields", &self.rename_fields)
            .field("rename_varyings", &self.rename_varyings)
            .field("rename_fragment_outputs", &self.rename_fragment_outputs)
            .field("name_order", &self.name_order)
            .field("allocation", &self.allocation)
            .field("transforms", &self.transforms)
            .field("cost", &self.cost.as_ref().map(|_| "<fn>"))
            .finish()
    }
}

impl Default for ObfuscateOptions {
    fn default() -> Self {
        ObfuscateOptions::for_profile(Profile::default())
    }
}

impl ObfuscateOptions {
    /// Construct the default renaming and transformation settings for a preset.
    pub fn for_profile(profile: Profile) -> ObfuscateOptions {
        let balanced = profile != Profile::Conservative;
        let aggressive = profile == Profile::Aggressive;
        ObfuscateOptions {
            profile,
            preserve: Vec::new(),
            rename_locals: true,
            rename_globals: true,
            rename_macros: true,
            rename_include_symbols: balanced,
            rename_fields: balanced,
            rename_varyings: aggressive,
            rename_fragment_outputs: false,
            name_order: NameOrder::Alphabetic,
            allocation: Allocation::CrossStageLast,
            transforms: crate::transform::TransformOptions::for_profile(profile),
            cost: None,
        }
    }

    /// Measure `s` with [`ObfuscateOptions::cost`] (raw size only without one).
    pub fn measure(&self, s: &str) -> (u64, u64) {
        match &self.cost {
            Some(c) => c(s),
            None => (s.len() as u64, 0),
        }
    }
}

/// Names that Minecraft, the graphics API or configuration files look up by
/// string (from `data/minecraft/<version>.json` and pack JSON files).
#[derive(Clone, Debug, Default)]
pub struct Externals {
    /// Never renamed: attributes, uniforms, samplers, blocks and members,
    /// fragment outputs, entry points, JSON-referenced names.
    pub names: BTreeSet<String>,
    /// Cross-stage varyings (vertex outputs / fragment inputs). Preserved
    /// unless [`ObfuscateOptions::rename_varyings`] coordinates them.
    pub varyings: BTreeSet<String>,
    /// Fragment outputs. Preserved unless
    /// [`ObfuscateOptions::rename_fragment_outputs`].
    pub fragment_outputs: BTreeSet<String>,
    /// Macro names the game or backend may define (context defines, backend
    /// global and conditional defines). Never renamed.
    pub defines: BTreeSet<String>,
    /// Spellings that new names must avoid without preserving identities
    /// that happen to share them, for example every symbol spelling of
    /// unseen files summarized by pack metadata. In a full group these
    /// spellings come from the preserved identities of those files.
    pub reserved: BTreeSet<String>,
}

/// Why an identity keeps its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PreserveReason {
    /// Keyword, reserved word, built-in function/variable/macro, `main`.
    Implementation,
    /// Listed in [`Externals`] or [`ObfuscateOptions::preserve`].
    External,
    /// Injected or externally checked preprocessor macro.
    ExternalDefine,
    /// Interface declaration (uniform, attribute, block, output, ...).
    Interface,
    /// Varying not coordinated across all linked stages.
    Varying,
    /// Referenced but never declared in the group (external or built-in).
    Undeclared,
    /// Occurs in a raw (unparsed) preprocessor branch.
    RawBranch,
    /// In a translation unit with unresolved or macro-form imports, or token pasting.
    IncompleteUnit,
    /// Shared with (or possibly referenced by) imported files that shaders
    /// outside the group also use ([`crate::group::Unit::open`]).
    SharedImport,
    /// Disabled by the options (profile).
    Disabled,
    /// No shorter name was available.
    NoShorterName,
}

impl PreserveReason {
    /// Label used in rename maps and preservation statistics.
    pub fn as_str(self) -> &'static str {
        use PreserveReason::*;
        match self {
            Implementation => "implementation",
            External => "external",
            ExternalDefine => "external-define",
            Interface => "interface",
            Varying => "varying",
            Undeclared => "undeclared",
            RawBranch => "raw-branch",
            IncompleteUnit => "incomplete-unit",
            SharedImport => "shared-import",
            Disabled => "disabled",
            NoShorterName => "no-shorter-name",
        }
    }
}

/// One renamed (or preserved) symbol, for the optional symbol map.
#[derive(Clone, Debug)]
pub struct RenameEntry {
    /// `local`, `parameter`, `global`, `function`, `macro`, `varying`, `field`, ...
    pub kind: &'static str,
    /// Original spelling.
    pub old: String,
    /// `None` if preserved.
    pub new: Option<String>,
    /// Reason the original spelling was kept, if applicable.
    pub preserved: Option<PreserveReason>,
    /// Files (resource ids) where it occurs.
    pub files: Vec<String>,
    /// Number of occurrences.
    pub occurrences: usize,
}

/// Statistics of one file after obfuscation.
#[derive(Clone, Debug, Default)]
pub struct FileStats {
    /// Identifier occurrences whose spelling changed.
    pub renamed_occurrences: usize,
    /// Distinct identities renamed that occur in this file.
    pub renamed_identities: usize,
    /// Applied transformation names and rewrite counts.
    pub transforms: Vec<(&'static str, usize)>,
    /// Transformations rejected at every attempted site by the size guard.
    pub rejected_transforms: Vec<&'static str>,
    /// Literal spelling chosen by the size guard (`shortest`/`original`).
    pub literals: &'static str,
}

/// Statistics returned by [`obfuscate_group`] / [`obfuscate`].
#[derive(Clone, Debug, Default)]
pub struct ObfuscationStats {
    /// Distinct identities renamed.
    pub renamed_identifiers: usize,
    /// Identifier occurrences renamed.
    pub renamed_occurrences: usize,
    /// Counts of preserved identities by [`PreserveReason::as_str`] label.
    pub preserved: BTreeMap<&'static str, usize>,
    /// Per-file statistics in [`ShaderGroup::files`] order.
    pub files: Vec<FileStats>,
    /// Symbol map (renamed and preserved identities).
    pub map: Vec<RenameEntry>,
    /// (old name, new name) pairs, for debugging.
    pub rename_map: Vec<(String, String)>,
    /// Warnings about incomplete context or other limits on obfuscation.
    pub warnings: Vec<Diagnostic>,
}

// ---------------------------------------------------------------------------
// Union-find

struct Uf(Vec<u32>);

impl Uf {
    fn find(&mut self, mut x: usize) -> usize {
        while self.0[x] as usize != x {
            let p = self.0[x] as usize;
            self.0[x] = self.0[p];
            x = p;
        }
        x
    }
    fn union(&mut self, a: usize, b: usize) {
        let (a, b) = (self.find(a), self.find(b));
        if a != b {
            // Keep the smaller index as root (determinism).
            let (lo, hi) = if a < b { (a, b) } else { (b, a) };
            self.0[hi] = lo as u32;
        }
    }
    fn push(&mut self) -> usize {
        self.0.push(self.0.len() as u32);
        self.0.len() - 1
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum NodeKind {
    Local(usize, u32),
    Global(usize),
}

struct Nodes {
    uf: Uf,
    kinds: Vec<NodeKind>,
    names: Vec<String>,
    local_base: Vec<usize>,
    globals: HashMap<(usize, String), usize>,
}

impl Nodes {
    fn global(&mut self, f: usize, name: &str) -> usize {
        if let Some(&n) = self.globals.get(&(f, name.to_string())) {
            return n;
        }
        let n = self.uf.push();
        self.kinds.push(NodeKind::Global(f));
        self.names.push(name.to_string());
        self.globals.insert((f, name.to_string()), n);
        n
    }
    fn local(&self, f: usize, l: u32) -> usize {
        self.local_base[f] + l as usize
    }
}

/// An identity: a set of symbols that keep one common name.
struct Identity {
    name: String,
    locals: Vec<(usize, u32)>,
    global_files: BTreeSet<usize>,
    files: BTreeSet<usize>,
    units: BTreeSet<usize>,
    info: GlobalInfo,
    local_kind: Option<LocalKind>,
    weight: usize,
    first: (usize, u32),
    preserve: Option<PreserveReason>,
    new: Option<String>,
}

impl Identity {
    fn is_global(&self) -> bool {
        !self.global_files.is_empty()
    }
    fn kind(&self) -> &'static str {
        if self.is_global() {
            if self.info.macro_defined {
                "macro"
            } else if self.info.varying_in || self.info.varying_out {
                "varying"
            } else if self.info.function {
                "function"
            } else if self.info.interface {
                "interface"
            } else {
                "global"
            }
        } else {
            match self.local_kind {
                Some(LocalKind::Parameter) | Some(LocalKind::PrototypeParameter) => "parameter",
                Some(LocalKind::StructType) => "local-struct",
                Some(LocalKind::MacroParameter) => "macro-parameter",
                _ => "local",
            }
        }
    }
}

fn merge_info(a: &mut GlobalInfo, b: &GlobalInfo) {
    a.declared |= b.declared;
    a.function |= b.function;
    a.macro_defined |= b.macro_defined;
    a.interface |= b.interface;
    a.varying_in |= b.varying_in;
    a.varying_out |= b.varying_out;
    a.interface_other |= b.interface_other;
    a.condition |= b.condition;
    a.directive_token |= b.directive_token;
    a.raw |= b.raw;
    a.type_ref |= b.type_ref;
}

/// Characters allowed first in generated names, in the default order.
const FIRST: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ_";
const REST_EXTRA: &str = "0123456789";

struct Pool {
    first: Vec<char>,
    rest: Vec<char>,
    cache: Vec<String>,
}

impl Pool {
    fn new(first: Vec<char>) -> Pool {
        let mut rest = first.clone();
        rest.extend(REST_EXTRA.chars());
        Pool { first, rest, cache: Vec::new() }
    }
    fn get(&mut self, i: usize) -> &str {
        while self.cache.len() <= i {
            let k = self.cache.len();
            let s = self.make(k);
            self.cache.push(s);
        }
        &self.cache[i]
    }
    fn make(&self, mut k: usize) -> String {
        let (f, r) = (self.first.len(), self.rest.len());
        let mut len = 1;
        let mut count = f;
        while k >= count {
            k -= count;
            len += 1;
            count = f * r.pow(len as u32 - 1);
        }
        let mut chars = Vec::with_capacity(len);
        for _ in 1..len {
            chars.push(self.rest[k % r]);
            k /= r;
        }
        chars.push(self.first[k]);
        chars.reverse();
        chars.into_iter().collect()
    }
}

fn usable(name: &str) -> bool {
    !is_implementation_name(name) && !name.contains("__") && name != "main"
}

fn swizzle_like(name: &str) -> bool {
    name.len() <= 4
        && ["xyzw", "rgba", "stpq"].iter().any(|set| name.chars().all(|c| set.contains(c)))
}

// ---------------------------------------------------------------------------
// Renaming

struct Renamer<'a> {
    map: &'a HashMap<NodeId, String>,
    count: usize,
}

impl VisitMut for Renamer<'_> {
    fn visit_ident(&mut self, i: &mut crate::ast::Ident, _role: IdentRole) {
        if let Some(n) = self.map.get(&i.id) {
            if *n != i.name {
                i.name = n.clone();
                self.count += 1;
            }
        }
    }
    fn visit_pp_token(&mut self, t: &mut PpToken) {
        if let Some(n) = self.map.get(&t.id) {
            if *n != t.text {
                t.text = n.clone();
                self.count += 1;
            }
        }
    }
}

/// Apply a NodeId → name map to a shader. Returns the number of changed occurrences.
pub fn apply_renames(shader: &mut Shader, map: &HashMap<NodeId, String>) -> usize {
    let mut r = Renamer { map, count: 0 };
    for it in &mut shader.items {
        r.visit_external_item(it);
    }
    r.count
}

/// Obfuscate a single standalone file. Imports cannot be resolved here, so a
/// file with imports keeps every name (use [`obfuscate_group`] with its
/// includes instead).
pub fn obfuscate(shader: &mut Shader, opts: &ObfuscateOptions) -> Result<ObfuscationStats, Box<Diagnostic>> {
    let id = shader.path.clone().unwrap_or_else(|| "input".to_string());
    let file = GroupFile { id, shader: std::mem::replace(shader, crate::parse("", &Default::default()).unwrap()) };
    let mut g = ShaderGroup::new(vec![file], None);
    let stats = obfuscate_group(&mut g, &Externals::default(), opts);
    *shader = g.files.pop().unwrap().shader;
    Ok(stats)
}

/// Obfuscate every file of a group in place, coordinating names across the
/// translation units. Never fails: anything that cannot be handled safely is
/// preserved (and counted in [`ObfuscationStats::preserved`]).
pub fn obfuscate_group(group: &mut ShaderGroup, ext: &Externals, opts: &ObfuscateOptions) -> ObfuscationStats {
    let mut stats = ObfuscationStats::default();
    let maps = plan_renames(group, ext, opts, &mut stats);
    for (f, map) in maps.iter().enumerate() {
        let n = apply_renames(&mut group.files[f].shader, map);
        stats.files[f].renamed_occurrences = n;
        stats.renamed_occurrences += n;
    }
    crate::transform::run_group_with_externals(group, opts, ext, &mut stats);
    stats
}

/// Whether `id` may change in `unit`: always in a closed unit; in an open
/// unit only if it occurs in the root alone and the unit's other files never
/// use its spelling. A function-local symbol is visible to other files only
/// through macros they define, so its spelling matters only when the root
/// uses such a macro (`imported_macro`). Names containing `__` are reserved
/// and are not recorded in metadata summaries, so they are kept.
fn private_to_open_root(unit: &crate::group::Unit, imported_macro: bool, id: &Identity) -> bool {
    unit.open.as_ref().is_none_or(|foreign| {
        id.files.iter().all(|&f| f == unit.root)
            && !id.name.contains("__")
            && (!foreign.contains(&id.name) || (!id.is_global() && !imported_macro))
    })
}

/// Compute the rename maps (NodeId → new name) for every file.
fn plan_renames(
    group: &ShaderGroup,
    ext: &Externals,
    opts: &ObfuscateOptions,
    stats: &mut ObfuscationStats,
) -> Vec<HashMap<NodeId, String>> {
    let nf = group.files.len();
    stats.files = vec![FileStats::default(); nf];
    let syms: Vec<FileSymbols> = group.files.iter().map(|f| analyze(&f.shader)).collect();
    let mut file_units: Vec<Vec<usize>> = vec![Vec::new(); nf];
    for (u, unit) in group.units.iter().enumerate() {
        for &f in &unit.files {
            file_units[f].push(u);
        }
    }
    // Units whose content is not fully known keep all names.
    let tainted_unit: Vec<bool> = group
        .units
        .iter()
        .map(|u| !u.complete() || u.files.iter().any(|&f| syms[f].token_paste || syms[f].import_tokens))
        .collect();
    for (u, unit) in group.units.iter().enumerate() {
        if tainted_unit[u] {
            let mut d = Diagnostic::warning(
                crate::Category::Unsupported,
                "obfuscation-incomplete-unit",
                format!("names of `{}` and its imports are preserved", group.files[unit.root].id),
            );
            for p in &unit.problems {
                d = d.with_related(Diagnostic::warning(crate::Category::Io, "unit-problem", p.clone()));
            }
            stats.warnings.push(d);
        }
    }

    // --- nodes -----------------------------------------------------------
    let mut nodes = Nodes { uf: Uf(Vec::new()), kinds: Vec::new(), names: Vec::new(), local_base: Vec::new(), globals: HashMap::new() };
    for (f, s) in syms.iter().enumerate() {
        nodes.local_base.push(nodes.kinds.len());
        for (l, loc) in s.locals.iter().enumerate() {
            nodes.uf.push();
            nodes.kinds.push(NodeKind::Local(f, l as u32));
            nodes.names.push(loc.name.clone());
        }
    }
    for (f, s) in syms.iter().enumerate() {
        for name in s.globals.keys() {
            nodes.global(f, name);
        }
    }
    // (b) unions recorded by the file analysis
    for (f, s) in syms.iter().enumerate() {
        for (l, with) in &s.unions {
            let a = nodes.local(f, *l);
            let b = match with {
                UnionWith::Local(o) => nodes.local(f, *o),
                UnionWith::Global(n) => nodes.global(f, n),
            };
            nodes.uf.union(a, b);
        }
    }
    // (c) names pinned anywhere in a unit: every symbol of that spelling in
    // the unit keeps one name (a macro may expand anywhere after it).
    // In an open unit, pins of the imported files are covered by
    // `private_to_open_root` (and metadata stubs do not carry them).
    for unit in &group.units {
        let pinned: BTreeSet<&String> = if unit.open.is_some() {
            syms[unit.root].pinned.iter().collect()
        } else {
            unit.files.iter().flat_map(|&f| syms[f].pinned.iter()).collect()
        };
        for &f in &unit.files {
            for (l, loc) in syms[f].locals.iter().enumerate() {
                if pinned.contains(&loc.name) {
                    let a = nodes.local(f, l as u32);
                    let b = nodes.global(f, &loc.name);
                    nodes.uf.union(a, b);
                }
            }
        }
    }
    // (a) global-scope names: one identity per spelling within each unit.
    let mut file_global_names: Vec<Vec<(String, usize)>> = vec![Vec::new(); nf];
    for ((f, n), &node) in &nodes.globals {
        file_global_names[*f].push((n.clone(), node));
    }
    for v in &mut file_global_names {
        v.sort();
    }
    for unit in &group.units {
        let mut first: HashMap<&str, usize> = HashMap::new();
        for &f in &unit.files {
            for (n, node) in &file_global_names[f] {
                match first.get(n.as_str()) {
                    Some(&o) => nodes.uf.union(o, *node),
                    None => {
                        first.insert(n, *node);
                    }
                }
            }
        }
    }
    // (d) varyings of linked stage pairs.
    let unit_of_root: HashMap<usize, usize> = group.units.iter().enumerate().map(|(u, x)| (x.root, u)).collect();
    let mut paired_as: HashSet<(usize, ShaderStage)> = HashSet::new();
    if opts.rename_varyings {
        for &(v, fr) in &group.pairings {
            let (Some(&uv), Some(&uf)) = (unit_of_root.get(&v), unit_of_root.get(&fr)) else { continue };
            if group.unit_stage(uv) != Some(ShaderStage::Vertex) || group.unit_stage(uf) != Some(ShaderStage::Fragment) {
                continue;
            }
            paired_as.insert((uv, ShaderStage::Vertex));
            paired_as.insert((uf, ShaderStage::Fragment));
            let outs: BTreeMap<&String, usize> = group.units[uv]
                .files
                .iter()
                .flat_map(|&f| syms[f].globals.iter().filter(|(_, g)| g.varying_out).map(move |(n, _)| (n, f)))
                .collect();
            for &f in &group.units[uf].files {
                for (n, g) in &syms[f].globals {
                    if g.varying_in {
                        if let Some(&fv) = outs.get(n) {
                            let a = nodes.global(fv, n);
                            let b = nodes.global(f, n);
                            nodes.uf.union(a, b);
                        }
                    }
                }
            }
        }
    }

    // --- identities --------------------------------------------------------
    let total = nodes.kinds.len();
    let mut root_to_identity: HashMap<usize, usize> = HashMap::new();
    let mut identities: Vec<Identity> = Vec::new();
    let mut node_identity = vec![0usize; total];
    for n in 0..total {
        let r = nodes.uf.find(n);
        let idx = *root_to_identity.entry(r).or_insert_with(|| {
            identities.push(Identity {
                name: nodes.names[n].clone(),
                locals: Vec::new(),
                global_files: BTreeSet::new(),
                files: BTreeSet::new(),
                units: BTreeSet::new(),
                info: GlobalInfo::default(),
                local_kind: None,
                weight: 0,
                first: (usize::MAX, u32::MAX),
                preserve: None,
                new: None,
            });
            identities.len() - 1
        });
        node_identity[n] = idx;
        let id = &mut identities[idx];
        debug_assert_eq!(id.name, nodes.names[n]);
        match nodes.kinds[n] {
            NodeKind::Local(f, l) => {
                id.locals.push((f, l));
                id.files.insert(f);
                if id.local_kind.is_none() {
                    id.local_kind = Some(syms[f].locals[l as usize].kind);
                }
            }
            NodeKind::Global(f) => {
                id.global_files.insert(f);
                id.files.insert(f);
                if let Some(g) = syms[f].globals.get(&nodes.names[n]) {
                    merge_info(&mut id.info, g);
                }
            }
        }
    }
    for id in &mut identities {
        for &f in &id.files {
            id.units.extend(file_units[f].iter().copied());
        }
    }
    // occurrence weights and first positions
    let occ_node = |f: usize, o: &crate::symbols::Occ, nodes: &Nodes| -> usize {
        match o.target {
            Target::Local(l) => nodes.local(f, l),
            Target::Global => nodes.globals[&(f, o.name.clone())],
        }
    };
    for (f, s) in syms.iter().enumerate() {
        for o in &s.occs {
            let n = occ_node(f, o, &nodes);
            let id = &mut identities[node_identity[n]];
            id.weight += 1;
            let pos = (f, o.span.start);
            if pos < id.first {
                id.first = pos;
            }
        }
    }

    // Number of distinct `out` variables declared in each fragment unit.
    let unit_outputs: Vec<usize> = group
        .units
        .iter()
        .map(|u| {
            u.files
                .iter()
                .flat_map(|&f| syms[f].globals.iter().filter(|(_, g)| g.varying_out).map(|(n, _)| n))
                .collect::<BTreeSet<_>>()
                .len()
        })
        .collect();

    // --- preservation -------------------------------------------------------
    let imported_macro: Vec<bool> =
        (0..group.units.len()).map(|u| group.units[u].open.is_some() && group.root_uses_imported_macro(u)).collect();
    let user_preserve: HashSet<&str> = opts.preserve.iter().map(String::as_str).collect();
    for id in &mut identities {
        let n = id.name.as_str();
        let reason = if is_implementation_name(n) || n == "main" {
            Some(PreserveReason::Implementation)
        } else if user_preserve.contains(n) {
            Some(PreserveReason::External)
        } else if id.units.iter().any(|&u| tainted_unit[u]) {
            Some(PreserveReason::IncompleteUnit)
        } else if !id.units.iter().all(|&u| private_to_open_root(&group.units[u], imported_macro[u], id)) {
            Some(PreserveReason::SharedImport)
        } else if !id.is_global() {
            // A pure local is private whatever its spelling.
            if opts.rename_locals {
                None
            } else {
                Some(PreserveReason::Disabled)
            }
        } else if ext.names.contains(n) {
            Some(PreserveReason::External)
        } else if ext.defines.contains(n) {
            Some(PreserveReason::ExternalDefine)
        } else if id.info.raw {
            Some(PreserveReason::RawBranch)
        } else if !id.info.declared {
            Some(PreserveReason::Undeclared)
        } else if id.info.condition && !id.info.macro_defined {
            Some(PreserveReason::ExternalDefine)
        } else if id.info.interface_other {
            Some(PreserveReason::Interface)
        } else if id.info.varying_in
            || id.info.varying_out
            || ext.varyings.contains(n)
            || ext.fragment_outputs.contains(n)
        {
            // Renameable only if every unit that declares it is a stage of
            // the right kind that is linked by a known program (or, for a
            // fragment output, the unit's only output).
            let frag_out_ok = |u: usize| {
                opts.rename_fragment_outputs
                    && group.unit_stage(u) == Some(ShaderStage::Fragment)
                    && unit_outputs[u] == 1
            };
            let ok = id.global_files.iter().all(|&f| {
                let g = &syms[f].globals[n];
                file_units[f].iter().all(|&u| {
                    (!g.varying_out || (opts.rename_varyings && paired_as.contains(&(u, ShaderStage::Vertex))) || frag_out_ok(u))
                        && (!g.varying_in || (opts.rename_varyings && paired_as.contains(&(u, ShaderStage::Fragment))))
                })
            }) && (opts.rename_varyings || !ext.varyings.contains(n))
                && (opts.rename_fragment_outputs || !ext.fragment_outputs.contains(n));
            if ok {
                None
            } else {
                Some(PreserveReason::Varying)
            }
        } else if (id.info.macro_defined && !opts.rename_macros)
            || (!id.info.macro_defined && !opts.rename_globals)
            || (!opts.rename_include_symbols && id.global_files.iter().any(|f| group.imported.contains(f)))
        {
            Some(PreserveReason::Disabled)
        } else {
            None
        };
        id.preserve = reason;
    }

    // --- allocation -----------------------------------------------------------
    let mut pool = Pool::new(match opts.name_order {
        NameOrder::Alphabetic => FIRST.chars().collect(),
        NameOrder::TextFrequency => text_frequency_order(group),
    });
    // Names that may never be generated: every preserved spelling.
    let mut forbidden: HashSet<String> = identities.iter().filter(|i| i.preserve.is_some()).map(|i| i.name.clone()).collect();
    forbidden.extend(ext.names.iter().cloned());
    forbidden.extend(ext.varyings.iter().cloned());
    forbidden.extend(ext.fragment_outputs.iter().cloned());
    forbidden.extend(ext.defines.iter().cloned());
    forbidden.extend(ext.reserved.iter().cloned());
    forbidden.extend(opts.preserve.iter().cloned());
    // Spellings a macro must not take (fields, swizzles, layout ids, ...):
    // those of its own files and units, and those of every complete unit.
    // Files only in incomplete units (such as the fallback vanilla sources
    // of pack processing, which metadata stubs replace on the other path)
    // do not change its name.
    let complete_names: HashSet<&String> = group
        .units
        .iter()
        .enumerate()
        .filter(|&(u, _)| !tainted_unit[u])
        .flat_map(|(_, u)| u.files.iter().flat_map(|&f| syms[f].all_names.iter()))
        .collect();
    let macro_clash = |id: &Identity, cand: &String| {
        complete_names.contains(cand)
            || id.units.iter().any(|&u| group.units[u].files.iter().any(|&f| syms[f].all_names.contains(cand)))
            || id.files.iter().any(|&f| syms[f].all_names.contains(cand))
    };

    let mut order: Vec<usize> = (0..identities.len()).filter(|&i| identities[i].preserve.is_none()).collect();
    let is_varying = |x: &Identity| x.is_global() && (x.info.varying_in || x.info.varying_out);
    order.sort_by(|&a, &b| {
        let (x, y) = (&identities[a], &identities[b]);
        let tier = match opts.allocation {
            Allocation::Frequency => std::cmp::Ordering::Equal,
            Allocation::CrossStageLast => is_varying(x).cmp(&is_varying(y)),
            Allocation::FirstOccurrence => x.first.cmp(&y.first),
        };
        tier.then(y.weight.cmp(&x.weight)).then(x.first.cmp(&y.first)).then(x.name.cmp(&y.name))
    });
    // Global identities referenced inside each local's scope (directly or
    // through the bodies of macros used there): a local may reuse any other
    // name, except macros', since it cannot capture those references.
    let ni = identities.len();
    let mut refs: Vec<HashSet<usize>> = vec![HashSet::new(); ni];
    let mut macro_body: HashMap<usize, HashSet<usize>> = HashMap::new();
    for (f, s) in syms.iter().enumerate() {
        let mut scope_locals: HashMap<u32, Vec<usize>> = HashMap::new();
        for (l, loc) in s.locals.iter().enumerate() {
            scope_locals.entry(loc.scope).or_default().push(node_identity[nodes.local(f, l as u32)]);
        }
        for o in &s.occs {
            if o.target != Target::Global {
                continue;
            }
            let gx = node_identity[nodes.globals[&(f, o.name.clone())]];
            if let Some(m) = &o.macro_body {
                let mi = node_identity[nodes.globals[&(f, m.clone())]];
                macro_body.entry(mi).or_default().insert(gx);
            }
            let mut sc = o.scope;
            while let Some(t) = sc {
                for &li in scope_locals.get(&t).into_iter().flatten() {
                    refs[li].insert(gx);
                }
                sc = s.scope_parent[t as usize];
            }
        }
    }
    for r in refs.iter_mut() {
        let mut work: Vec<usize> = r.iter().copied().filter(|x| macro_body.contains_key(x)).collect();
        while let Some(m) = work.pop() {
            for &x in &macro_body[&m] {
                if r.insert(x) && macro_body.contains_key(&x) {
                    work.push(x);
                }
            }
        }
    }
    let is_macro_param = |id: &Identity| id.local_kind == Some(LocalKind::MacroParameter) && !id.is_global();

    let nu = group.units.len();
    let mut unit_global_names: Vec<HashSet<String>> = vec![HashSet::new(); nu];
    let mut unit_macro_names: Vec<HashSet<String>> = vec![HashSet::new(); nu];
    let mut unit_local_names: Vec<HashMap<String, Vec<usize>>> = vec![HashMap::new(); nu];
    let mut file_local_names: Vec<HashMap<String, Vec<usize>>> = vec![HashMap::new(); nf];
    let mut current: Vec<Option<String>> = vec![None; ni];
    let take = |i: usize,
                name: &str,
                identities: &[Identity],
                unit_global_names: &mut Vec<HashSet<String>>,
                unit_macro_names: &mut Vec<HashSet<String>>,
                unit_local_names: &mut Vec<HashMap<String, Vec<usize>>>,
                file_local_names: &mut Vec<HashMap<String, Vec<usize>>>| {
        let id = &identities[i];
        for &u in &id.units {
            if id.is_global() {
                unit_global_names[u].insert(name.to_string());
                if id.info.macro_defined {
                    unit_macro_names[u].insert(name.to_string());
                }
            } else {
                unit_local_names[u].entry(name.to_string()).or_default().push(i);
            }
        }
        if !id.is_global() {
            for &f in &id.files {
                file_local_names[f].entry(name.to_string()).or_default().push(i);
            }
        }
    };
    // Preserved names are taken where they occur.
    for i in 0..ni {
        if identities[i].preserve.is_some() {
            let n = identities[i].name.clone();
            take(i, &n, &identities, &mut unit_global_names, &mut unit_macro_names, &mut unit_local_names, &mut file_local_names);
            current[i] = Some(n);
        }
    }
    let interferes = |a: &Identity, b: &Identity, syms: &[FileSymbols]| -> bool {
        a.locals.iter().any(|&(fa, la)| {
            b.locals.iter().any(|&(fb, lb)| {
                fa == fb && {
                    let s = &syms[fa];
                    let (sa, sb) = (s.locals[la as usize].scope, s.locals[lb as usize].scope);
                    s.scope_covers(sa, sb) || s.scope_covers(sb, sa)
                }
            })
        })
    };
    for &i in &order {
        let is_global = identities[i].is_global();
        let is_macro = identities[i].info.macro_defined;
        let orig = identities[i].name.clone();
        let id = &identities[i];
        let blocked = |cand: &str| -> bool {
            if is_global {
                id.units.iter().any(|&u| {
                    unit_global_names[u].contains(cand)
                        || unit_local_names[u].get(cand).is_some_and(|ls| {
                            ls.iter().any(|&l| is_macro || is_macro_param(&identities[l]) || refs[l].contains(&i))
                        })
                })
            } else {
                id.units.iter().any(|&u| {
                    unit_macro_names[u].contains(cand) || (is_macro_param(id) && unit_global_names[u].contains(cand))
                }) || refs[i].iter().any(|&g| current[g].as_deref() == Some(cand))
                    || id.files.iter().any(|&f| {
                        file_local_names[f]
                            .get(cand)
                            .is_some_and(|v| v.iter().any(|&j| interferes(id, &identities[j], &syms)))
                    })
            }
        };
        let mut orig_free: Option<bool> = None;
        let mut k = 0;
        let new = loop {
            let cand = pool.get(k).to_string();
            k += 1;
            if cand.len() > orig.len() && *orig_free.get_or_insert_with(|| !blocked(&orig)) {
                break orig.clone();
            }
            if cand == orig {
                if !blocked(&cand) {
                    break cand;
                }
                continue;
            }
            if !usable(&cand) || forbidden.contains(&cand) || (is_macro && macro_clash(id, &cand)) {
                continue;
            }
            if !blocked(&cand) {
                break cand;
            }
        };
        take(i, &new, &identities, &mut unit_global_names, &mut unit_macro_names, &mut unit_local_names, &mut file_local_names);
        current[i] = Some(new.clone());
        let id = &mut identities[i];
        if new == orig {
            id.preserve = Some(PreserveReason::NoShorterName);
        } else {
            id.new = Some(new);
        }
    }

    // --- fields -------------------------------------------------------------
    let field_plan = plan_fields(group, &syms, &identities, ext, opts, &tainted_unit, &file_units, &mut pool);

    // --- maps, stats ------------------------------------------------------------
    let mut maps: Vec<HashMap<NodeId, String>> = vec![HashMap::new(); nf];
    let mut per_file_ids: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); nf];
    for (f, s) in syms.iter().enumerate() {
        for o in &s.occs {
            let n = occ_node(f, o, &nodes);
            let idx = node_identity[n];
            if let Some(new) = &identities[idx].new {
                maps[f].insert(o.id, new.clone());
                per_file_ids[f].insert(idx);
            }
        }
        for fo in &s.fields {
            if let Some(new) = field_plan.get(&fo.name) {
                maps[f].insert(fo.id, new.clone());
            }
        }
    }
    for (f, ids) in per_file_ids.iter().enumerate() {
        stats.files[f].renamed_identities = ids.len();
    }
    for id in &identities {
        if id.new.is_some() {
            stats.renamed_identifiers += 1;
        }
        if let Some(r) = id.preserve {
            *stats.preserved.entry(r.as_str()).or_default() += 1;
        }
        stats.map.push(RenameEntry {
            kind: id.kind(),
            old: id.name.clone(),
            new: id.new.clone(),
            preserved: id.preserve,
            files: id.files.iter().map(|&f| group.files[f].id.clone()).collect(),
            occurrences: id.weight,
        });
        if let Some(n) = &id.new {
            stats.rename_map.push((id.name.clone(), n.clone()));
        }
    }
    for (old, new) in &field_plan {
        stats.renamed_identifiers += 1;
        let files: BTreeSet<usize> =
            syms.iter().enumerate().filter(|(_, s)| s.fields.iter().any(|f| &f.name == old)).map(|(f, _)| f).collect();
        let occurrences = syms.iter().map(|s| s.fields.iter().filter(|f| &f.name == old).count()).sum();
        stats.map.push(RenameEntry {
            kind: "field",
            old: old.clone(),
            new: Some(new.clone()),
            preserved: None,
            files: files.iter().map(|&f| group.files[f].id.clone()).collect(),
            occurrences,
        });
        stats.rename_map.push((old.clone(), new.clone()));
    }
    stats.map.sort_by(|a, b| (a.files.first(), &a.old, a.kind).cmp(&(b.files.first(), &b.old, b.kind)));
    maps
}

/// Struct member renaming: one new name per member spelling across the group.
#[allow(clippy::too_many_arguments)]
fn plan_fields(
    group: &ShaderGroup,
    syms: &[FileSymbols],
    identities: &[Identity],
    ext: &Externals,
    opts: &ObfuscateOptions,
    tainted_unit: &[bool],
    file_units: &[Vec<usize>],
    pool: &mut Pool,
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    if !opts.rename_fields {
        return out;
    }
    let _ = group;
    let mut declared: BTreeSet<&String> = BTreeSet::new();
    let mut keep: HashSet<&String> = HashSet::new();
    // interface struct types (by name)
    let interface_types: HashSet<&String> =
        identities.iter().filter(|i| i.info.interface || i.preserve.is_some()).map(|i| &i.name).collect();
    for (f, s) in syms.iter().enumerate() {
        let tainted = file_units[f].iter().any(|&u| tainted_unit[u]);
        for st in &s.structs {
            let iface = st.interface || st.name.as_ref().is_some_and(|n| interface_types.contains(n));
            for m in &st.members {
                declared.insert(m);
                if iface || tainted {
                    keep.insert(m);
                }
            }
        }
        keep.extend(s.block_members.iter());
        keep.extend(s.pinned.iter());
        if tainted {
            keep.extend(s.fields.iter().map(|f| &f.name));
        }
    }
    let mut weights: BTreeMap<&String, usize> = BTreeMap::new();
    for s in syms {
        for fo in &s.fields {
            *weights.entry(&fo.name).or_default() += 1;
        }
    }
    let renameable = |n: &String| {
        declared.contains(n)
            && !keep.contains(n)
            && !swizzle_like(n)
            && !is_implementation_name(n)
            && !ext.names.contains(n.as_str())
            && !opts.preserve.contains(n)
    };
    // Forbidden: every field spelling kept, and every macro (old or new name).
    let mut forbidden: HashSet<String> = weights.keys().filter(|n| !renameable(n)).map(|n| (*n).clone()).collect();
    forbidden.extend(ext.defines.iter().cloned());
    for id in identities {
        if id.info.macro_defined || id.info.condition {
            forbidden.insert(id.name.clone());
            if let Some(n) = &id.new {
                forbidden.insert(n.clone());
            }
        }
    }
    let mut order: Vec<&String> = weights.keys().copied().filter(|n| renameable(n)).collect();
    order.sort_by(|a, b| weights[b].cmp(&weights[a]).then(a.cmp(b)));
    // co-member constraints
    let mut co: HashMap<&String, HashSet<&String>> = HashMap::new();
    for s in syms {
        for st in &s.structs {
            for a in &st.members {
                for b in &st.members {
                    if a != b {
                        co.entry(a).or_default().insert(b);
                    }
                }
            }
        }
    }
    let mut assigned: HashMap<&String, String> = HashMap::new();
    for n in order {
        let mut k = 0;
        loop {
            let cand = pool.get(k).to_string();
            k += 1;
            if cand.len() >= n.len() {
                break;
            }
            if !usable(&cand) || forbidden.contains(&cand) {
                continue;
            }
            // An unassigned co-member may keep its original spelling.
            let clash = co.get(n).is_some_and(|others| {
                others.iter().any(|o| assigned.get(o).map_or(**o == cand, |x| *x == cand))
            });
            if !clash {
                assigned.insert(n, cand.clone());
                out.insert(n.clone(), cand);
                break;
            }
        }
    }
    out
}

/// Canonical dump of every translation unit for checking renaming-only
/// obfuscation: each file is re-analyzed, and every identifier that names a
/// symbol declared in the unit (locals, functions, private globals, macros,
/// varyings, struct members) is replaced by a label numbered in order of first
/// occurrence of its *resolved symbol*; external and undeclared names (uniforms,
/// attributes, blocks, built-ins) stay literal. Two groups whose units dump
/// identically bind every reference the same way, up to a bijective renaming.
pub fn canonical_units(group: &ShaderGroup) -> Vec<String> {
    let syms: Vec<FileSymbols> = group.files.iter().map(|f| analyze(&f.shader)).collect();
    let mut out = Vec::new();
    for unit in &group.units {
        let mut info: HashMap<&str, GlobalInfo> = HashMap::new();
        let mut members: HashSet<&str> = HashSet::new();
        let mut block_members: HashSet<&str> = HashSet::new();
        for &f in &unit.files {
            for (n, g) in &syms[f].globals {
                merge_info(info.entry(n).or_default(), g);
            }
            for st in &syms[f].structs {
                members.extend(st.members.iter().map(String::as_str));
            }
            block_members.extend(syms[f].block_members.iter().map(String::as_str));
        }
        let mut globals: HashMap<String, String> = HashMap::new();
        let mut fields: HashMap<String, String> = HashMap::new();
        let mut counter = 0usize;
        let mut dump = String::new();
        for &f in &unit.files {
            let s = &syms[f];
            let mut locals: HashMap<u32, String> = HashMap::new();
            let mut map: HashMap<NodeId, String> = HashMap::new();
            for o in &s.occs {
                let label = match o.target {
                    Target::Local(l) => locals
                        .entry(l)
                        .or_insert_with(|| {
                            counter += 1;
                            format!("L{counter}")
                        })
                        .clone(),
                    Target::Global => {
                        let g = &info[o.name.as_str()];
                        if g.declared && !g.interface_other && !is_implementation_name(&o.name) && o.name != "main" {
                            globals
                                .entry(o.name.clone())
                                .or_insert_with(|| {
                                    counter += 1;
                                    format!("G{counter}")
                                })
                                .clone()
                        } else {
                            o.name.clone()
                        }
                    }
                };
                map.insert(o.id, label);
            }
            for fo in &s.fields {
                if members.contains(fo.name.as_str()) && !block_members.contains(fo.name.as_str()) {
                    let l = fields
                        .entry(fo.name.clone())
                        .or_insert_with(|| {
                            counter += 1;
                            format!("F{counter}")
                        })
                        .clone();
                    map.insert(fo.id, l);
                }
            }
            let mut sh = group.files[f].shader.clone();
            apply_renames(&mut sh, &map);
            dump.push_str(&format!("== {}\n", group.files[f].id.rsplit('/').next().unwrap_or("")));
            dump.push_str(&crate::normalize(&sh));
        }
        out.push(dump);
    }
    out
}

/// Letters ordered by frequency in the group's current minified text.
fn text_frequency_order(group: &ShaderGroup) -> Vec<char> {
    let mut counts: BTreeMap<char, usize> = FIRST.chars().map(|c| (c, 0)).collect();
    for f in &group.files {
        for c in crate::print(&f.shader, crate::PrintStyle::Minified).chars() {
            if let Some(n) = counts.get_mut(&c) {
                *n += 1;
            }
        }
    }
    let mut v: Vec<(char, usize)> = counts.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(FIRST.find(a.0).cmp(&FIRST.find(b.0))));
    v.into_iter().map(|(c, _)| c).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_names() {
        let mut p = Pool::new(FIRST.chars().collect());
        assert_eq!(p.get(0), "a");
        assert_eq!(p.get(52), "_");
        assert_eq!(p.get(53), "aa");
        assert_eq!(p.get(54), "ab");
        assert_eq!(p.get(53 + 63), "ba");
        assert_eq!(p.get(53 + 53 * 63), "aaa");
    }

    #[test]
    fn swizzles() {
        assert!(swizzle_like("xy") && swizzle_like("rgba") && !swizzle_like("xr") && !swizzle_like("color"));
    }
}
