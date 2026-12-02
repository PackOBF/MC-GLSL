//! Size-reducing AST transformations used by the obfuscator.
//!
//! Every transformation here preserves the program's behaviour exactly: it
//! changes neither evaluation order, side effects, types, precision nor the
//! external interface, and it does not add runtime work. Each is individually
//! configurable ([`TransformOptions`]) and, inside [`run_group`], kept for a
//! file only if the printed result is not larger in either size metric.
//!
//! * `merge_declarations`: `float a=1.;float b;` → `float a=1.,b;` for
//!   adjacent declarations with identical qualifiers and type (no layout, no
//!   struct definition). A declarator's scope starts after itself, so later
//!   initializers see earlier names exactly as before. Members of interface
//!   blocks and structs merge the same way (same members, same order, hence
//!   the same std140/std430 layout).
//! * `remove_braces`: `if(c){x;}` → `if(c)x;` (also loops, `else`), when the
//!   block holds exactly one statement that is not a declaration, directive
//!   or conditional group; nested bare blocks without declarations are
//!   flattened into their parent. Scopes only matter for declarations.
//! * `compound_assignment`: `x=x+y` → `x+=y` when `x` is a side-effect-free
//!   lvalue (identifier, field/swizzle, constant-free index chains of pure
//!   expressions); GLSL defines `a op= b` as `a = a op b` with `a` evaluated once.
//!   `y` must not write `x`: no assignments or `++`/`--`, no built-ins with
//!   output arguments, and calls of other functions only when `x` is a
//!   function-local variable not passed to them (`x=x+f()` reads `x` before
//!   `f()`, `x+=f()` after it).
//! * `strip_prototype_params`: `float f(float x);` → `float f(float);`.
//! * `inline_macro_constants`: `#define N 16` … `x*N` → `x*16` for a
//!   file-private object-like macro whose body is one number (see
//!   [`crate::inline::inline_macro_constants`]).
//! * `expand_macros`: replace each use of a file-private macro by its
//!   expansion when that is one operand on its own, and remove the
//!   `#define` (see [`crate::inline::expand_macros`]).
//! * `resolve_macro_guards`: once the group knows every visible macro name,
//!   lower the parenthesis and literal-spelling guards that parsing added
//!   because the file's imports were unknown (see
//!   [`crate::group::resolve_macro_guards`]).
//! * `drop_default_namespace`: `#moj_import <minecraft:x>` → `<x>` where the
//!   game resolves an omitted namespace to `minecraft` (1.21.2 and later).
//! * `remove_unused`: remove user functions, prototypes and private global
//!   constants/variables (initializers without calls) that no live code of
//!   any translation unit containing the file references (mark and sweep
//!   from everything else, directives and raw branches included). Compilers
//!   discard such code anyway, so behaviour and runtime cost are unchanged;
//!   an include's unused function disappears from its API, hence Aggressive only.
//! * `drop_include_version`: remove `#version` from an imported include when
//!   the legacy expander (through 26.2) would only comment it out and every
//!   importing root already declares at least that version.

use crate::ast::*;
use crate::group::ShaderGroup;
use crate::obfuscate::{ObfuscateOptions, ObfuscationStats, Profile};
use crate::visit::{walk_mut, VisitMut};
use crate::{print, McVersion, PrintStyle, Shader};

/// Individual AST rewrites enabled for obfuscation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TransformOptions {
    /// Combine adjacent compatible declarations, including struct and block members.
    pub merge_declarations: bool,
    /// Remove unnecessary blocks where scope and control flow are preserved.
    pub remove_braces: bool,
    /// Shorten assignments such as `x=x+y` to `x+=y` where evaluation is equivalent.
    pub compound_assignment: bool,
    /// Remove parameter names from function prototypes.
    pub strip_prototype_params: bool,
    /// Omit the default Minecraft namespace from imports where the loader permits it.
    pub drop_default_namespace: bool,
    /// Remove include version directives that cannot affect the importing stages.
    pub drop_include_version: bool,
    /// Remove unreachable private definitions.
    pub remove_unused: bool,
    /// Fold supported literal arithmetic when the result is exact.
    pub fold_constants: bool,
    /// Shorten proven identity constructors and combine compatible swizzles.
    pub constructor_swizzles: bool,
    /// Use exact integer arguments in eligible float-based constructors.
    pub constructor_int_literals: bool,
    /// Inline eligible local initializers when evaluation and precision are preserved.
    pub inline_locals: bool,
    /// Combine eligible conditional returns into a single ternary expression.
    pub return_ternary: bool,
    /// Prefer one component spelling set for vector swizzles when it helps compression.
    pub swizzle_sets: bool,
    /// Fold a compound assignment into the preceding local declaration where types agree.
    pub declaration_compound: bool,
    /// Remove an `else` whose preceding branch always jumps, preserving the body scope.
    pub drop_else: bool,
    /// Replace eligible file-private literal constants with their values.
    pub inline_global_constants: bool,
    /// Replace identical literal arguments of a vector constructor with one scalar.
    pub constructor_splats: bool,
    /// Use exact integer literals in eligible desktop GLSL scalar float declarations.
    pub float_initializer_int_literals: bool,
    /// Replace file-private object-like macros whose body is one number by that number.
    pub inline_macro_constants: bool,
    /// Expand file-private macros at their uses and remove their definitions.
    pub expand_macros: bool,
    /// Drop parentheses and literal-spelling guards that parsing added for
    /// imports whose macros were unknown, once the group knows every macro name.
    pub resolve_macro_guards: bool,
}

impl TransformOptions {
    /// Names accepted by [`TransformOptions::set`].
    pub const NAMES: [&'static str; 21] = [
        "merge_declarations",
        "remove_braces",
        "compound_assignment",
        "strip_prototype_params",
        "drop_default_namespace",
        "drop_include_version",
        "remove_unused",
        "fold_constants",
        "constructor_swizzles",
        "constructor_int_literals",
        "inline_locals",
        "return_ternary",
        "swizzle_sets",
        "declaration_compound",
        "drop_else",
        "inline_global_constants",
        "constructor_splats",
        "float_initializer_int_literals",
        "inline_macro_constants",
        "expand_macros",
        "resolve_macro_guards",
    ];

    /// Enable or disable one transformation by name.
    pub fn set(&mut self, name: &str, on: bool) -> Result<(), String> {
        let f = match name {
            "merge_declarations" => &mut self.merge_declarations,
            "remove_braces" => &mut self.remove_braces,
            "compound_assignment" => &mut self.compound_assignment,
            "strip_prototype_params" => &mut self.strip_prototype_params,
            "drop_default_namespace" => &mut self.drop_default_namespace,
            "drop_include_version" => &mut self.drop_include_version,
            "remove_unused" => &mut self.remove_unused,
            "fold_constants" => &mut self.fold_constants,
            "constructor_swizzles" => &mut self.constructor_swizzles,
            "constructor_int_literals" => &mut self.constructor_int_literals,
            "inline_locals" => &mut self.inline_locals,
            "return_ternary" => &mut self.return_ternary,
            "swizzle_sets" => &mut self.swizzle_sets,
            "declaration_compound" => &mut self.declaration_compound,
            "drop_else" => &mut self.drop_else,
            "inline_global_constants" => &mut self.inline_global_constants,
            "constructor_splats" => &mut self.constructor_splats,
            "float_initializer_int_literals" => &mut self.float_initializer_int_literals,
            "inline_macro_constants" => &mut self.inline_macro_constants,
            "expand_macros" => &mut self.expand_macros,
            "resolve_macro_guards" => &mut self.resolve_macro_guards,
            _ => return Err(format!("unknown transformation `{name}` (known: {})", Self::NAMES.join(", "))),
        };
        *f = on;
        Ok(())
    }

    /// Disable every AST rewrite. Renaming is configured separately.
    pub const NONE: TransformOptions = TransformOptions {
        merge_declarations: false,
        remove_braces: false,
        compound_assignment: false,
        strip_prototype_params: false,
        drop_default_namespace: false,
        drop_include_version: false,
        remove_unused: false,
        fold_constants: false,
        constructor_swizzles: false,
        constructor_int_literals: false,
        inline_locals: false,
        return_ternary: false,
        swizzle_sets: false,
        declaration_compound: false,
        drop_else: false,
        inline_global_constants: false,
        constructor_splats: false,
        float_initializer_int_literals: false,
        inline_macro_constants: false,
        expand_macros: false,
        resolve_macro_guards: false,
    };

    /// Select the AST rewrites enabled by an obfuscation preset.
    pub fn for_profile(p: Profile) -> TransformOptions {
        match p {
            Profile::Conservative => TransformOptions::NONE,
            Profile::Balanced => TransformOptions {
                merge_declarations: true,
                remove_braces: true,
                compound_assignment: false,
                strip_prototype_params: true,
                drop_default_namespace: true,
                drop_include_version: true,
                remove_unused: false,
                fold_constants: false,
                constructor_swizzles: false,
                // Byte-identical SPIR-V on the whole corpus (the compiler
                // folds the constructor to the same constant).
                constructor_int_literals: true,
                inline_locals: false,
                return_ternary: false,
                // Byte-identical SPIR-V on the whole corpus.
                swizzle_sets: true,
                declaration_compound: false,
                drop_else: false,
                inline_global_constants: false,
                constructor_splats: true,
                float_initializer_int_literals: true,
                // The compiler sees the same tokens after preprocessing.
                inline_macro_constants: true,
                expand_macros: true,
                // Only parentheses the tree already implies are dropped.
                resolve_macro_guards: true,
            },
            // `compound_assignment`: equivalent by the GLSL spec; glslang
            // emits its loads in a different order, so only the optimized
            // SPIR-V comparison confirms it (Aggressive only).
            Profile::Aggressive => TransformOptions {
                merge_declarations: true,
                remove_braces: true,
                compound_assignment: true,
                strip_prototype_params: true,
                drop_default_namespace: true,
                drop_include_version: true,
                remove_unused: true,
                fold_constants: true,
                constructor_swizzles: true,
                constructor_int_literals: true,
                inline_locals: true,
                // Opt-in: glslang lowers early returns through spirv-opt's
                // merge-return wrapper, the `?:` as a plain selection, so
                // equivalence cannot be checked mechanically (see
                // docs/ARCHITECTURE.md).
                return_ternary: false,
                swizzle_sets: true,
                declaration_compound: true,
                // Opt-in for the same reason as `return_ternary`: the
                // control-flow graph glslang emits changes shape.
                drop_else: false,
                inline_global_constants: true,
                constructor_splats: true,
                float_initializer_int_literals: true,
                inline_macro_constants: true,
                expand_macros: true,
                resolve_macro_guards: true,
            },
        }
    }
}

/// What a pass may know about the file's place in its group.
pub struct PassContext<'a> {
    /// Minecraft version used by version-specific rewrites, if known.
    pub minecraft: Option<&'a McVersion>,
    /// The file's `#version` can be removed without changing any importing
    /// unit (see [`drop_include_version`]).
    pub version_removable: bool,
    /// File-scope names (functions, private constants/variables) that no
    /// live code of any unit containing the file references.
    pub dead: &'a std::collections::HashSet<String>,
    /// Macro spellings visible in units that contain the file.
    pub macros: &'a std::collections::HashSet<String>,
    /// Global declarations of the units containing the file (for type inference).
    pub env: &'a crate::types::TypeEnv,
    /// Spellings occurring in directive tokens (macro bodies, conditions)
    /// or raw branches of the units containing the file: a macro can read
    /// or write any variable of such a spelling.
    pub pinned: &'a std::collections::HashSet<String>,
    /// Spellings of the file that no other file of any unit containing it
    /// mentions (empty if the file is in no unit).
    pub private: &'a std::collections::HashSet<String>,
    /// Names the caller asked to preserve.
    pub preserve: &'a std::collections::HashSet<String>,
    /// Macro names the game may inject ([`crate::Externals::defines`]).
    pub external_defines: &'a std::collections::HashSet<String>,
}

type Pass = fn(&mut Shader, &PassContext) -> usize;

/// Transformations in application order.
pub fn passes(t: &TransformOptions) -> Vec<(&'static str, Pass)> {
    let mut v: Vec<(&'static str, Pass)> = Vec::new();
    if t.drop_default_namespace {
        v.push(("drop_default_namespace", |s, c| drop_default_namespace(s, c.minecraft)));
    }
    if t.inline_macro_constants {
        v.push(("inline_macro_constants", |s, c| inline_macro_constants_sites(s, &mut Sites::all(), c)));
    }
    if t.resolve_macro_guards {
        v.push(("resolve_macro_guards", |s, c| crate::group::resolve_macro_guards(s, c.macros, &mut Sites::all())));
    }
    if t.remove_unused {
        v.push(("remove_unused", |s, c| remove_unused(s, c.dead)));
    }
    // After `remove_unused`: removed code can leave macros unused.
    if t.expand_macros {
        v.push(("expand_macros", |s, c| expand_macros_sites(s, &mut Sites::all(), c)));
    }
    if t.drop_include_version {
        v.push(("drop_include_version", |s, c| if c.version_removable { drop_include_version(s) } else { 0 }));
    }
    if t.strip_prototype_params {
        v.push(("strip_prototype_params", |s, _| strip_prototype_params(s)));
    }
    if t.compound_assignment {
        v.push(("compound_assignment", |s, c| compound_assignment_with_macros(s, c.macros)));
    }
    if t.remove_braces {
        v.push(("remove_braces", |s, c| remove_braces_checked(s, &mut Sites::all(), c.macros)));
    }
    if t.merge_declarations {
        v.push(("merge_declarations", |s, _| merge_declarations(s)));
    }
    // Second layer (see `guard_layer`), in this order.
    if t.inline_locals {
        v.push(("inline_locals", |s, c| crate::inline::inline_locals(s, c.env, c.macros, c.pinned, &mut Sites::all())));
    }
    if t.inline_global_constants {
        v.push(("inline_global_constants", |s, c| crate::inline::inline_global_constants(s, c.env, c.macros, c.pinned, c.private, c.preserve, &mut Sites::all())));
    }
    if t.return_ternary {
        v.push(("return_ternary", |s, c| crate::simplify::return_ternary(s, c.env, c.macros, &mut Sites::all())));
    }
    if t.declaration_compound {
        v.push(("declaration_compound", |s, c| crate::simplify::declaration_compound(s, c.env, c.macros, c.pinned, &mut Sites::all())));
    }
    if t.drop_else {
        v.push(("drop_else", |s, c| crate::simplify::drop_else(s, c.macros, &mut Sites::all())));
    }
    // The structural layer-1 passes again, on what the passes above produced
    // (an inlined declaration can leave a one-statement block or two
    // adjacent declarations of one type).
    if t.inline_locals || t.return_ternary || t.declaration_compound || t.drop_else || t.inline_global_constants {
        if t.remove_braces {
            v.push(("cleanup_braces", |s, c| remove_braces_checked(s, &mut Sites::all(), c.macros)));
        }
        if t.merge_declarations {
            v.push(("cleanup_declarations", |s, _| merge_declarations(s)));
        }
    }
    if t.constructor_swizzles {
        v.push(("constructor_swizzles", |s, c| constructor_swizzles_sites(s, &mut Sites::all(), c)));
    }
    if t.constructor_int_literals {
        v.push(("constructor_int_literals", |s, c| crate::simplify::constructor_int_literals(s, c.macros, &mut Sites::all())));
    }
    if t.fold_constants {
        v.push(("fold_constants", |s, _| crate::simplify::fold_constants(s, &mut Sites::all())));
    }
    if t.swizzle_sets {
        // Two candidates: every swizzle as `xyzw`, then as `rgba` (each kept
        // only if it shrinks the file further).
        v.push(("swizzle_sets", |s, c| {
            let types = crate::types::infer(s, c.env);
            crate::simplify::swizzle_sets(s, &types, c.macros, "x", &mut Sites::all())
        }));
        v.push(("swizzle_sets_rgba", |s, c| {
            let types = crate::types::infer(s, c.env);
            crate::simplify::swizzle_sets(s, &types, c.macros, "r", &mut Sites::all())
        }));
    }
    if t.constructor_splats {
        v.push(("constructor_splats", |s, c| crate::simplify::constructor_splats(s, c.macros, &mut Sites::all())));
    }
    if t.float_initializer_int_literals {
        v.push(("float_initializer_int_literals", |s, c| float_initializer_sites(s, &mut Sites::all(), c)));
    }
    v
}

type SitePass = fn(&mut Shader, &mut Sites, &PassContext) -> usize;

fn inline_macro_constants_sites(s: &mut Shader, sites: &mut Sites, c: &PassContext) -> usize {
    crate::inline::inline_macro_constants(s, c.private, c.preserve, c.external_defines, sites)
}

fn expand_macros_sites(s: &mut Shader, sites: &mut Sites, c: &PassContext) -> usize {
    crate::inline::expand_macros(s, c.private, c.preserve, c.external_defines, c.macros, sites)
}

fn constructor_swizzles_sites(s: &mut Shader, sites: &mut Sites, c: &PassContext) -> usize {
    let types = crate::types::infer(s, c.env);
    crate::simplify::constructor_swizzles(s, &types, c.macros, sites)
}

fn float_initializer_sites(s: &mut Shader, sites: &mut Sites, c: &PassContext) -> usize {
    // Desktop GLSL 1.20 introduced the implicit int-to-float conversion.
    // An include's own version does not establish its compilation dialect.
    if c.env.precision || matches!(s.kind, crate::SourceKind::Include) || !version_of(s).is_some_and(|v| v >= 120) {
        return 0;
    }
    crate::simplify::float_initializer_int_literals(s, c.macros, sites)
}

/// Passes that can be applied one rewrite site at a time.
fn site_pass(name: &str) -> Option<SitePass> {
    match name {
        "merge_declarations" => Some(|s, sites, _| merge_declarations_sites(s, sites)),
        "remove_braces" => Some(|s, sites, c| remove_braces_checked(s, sites, c.macros)),
        "fold_constants" => Some(|s, sites, _| crate::simplify::fold_constants(s, sites)),
        "constructor_swizzles" => Some(constructor_swizzles_sites),
        "constructor_int_literals" => Some(|s, sites, c| crate::simplify::constructor_int_literals(s, c.macros, sites)),
        "inline_locals" => Some(|s, sites, c| crate::inline::inline_locals(s, c.env, c.macros, c.pinned, sites)),
        "return_ternary" => Some(|s, sites, c| crate::simplify::return_ternary(s, c.env, c.macros, sites)),
        "cleanup_braces" => Some(|s, sites, c| remove_braces_checked(s, sites, c.macros)),
        "declaration_compound" => Some(|s, sites, c| crate::simplify::declaration_compound(s, c.env, c.macros, c.pinned, sites)),
        "drop_else" => Some(|s, sites, c| crate::simplify::drop_else(s, c.macros, sites)),
        "inline_global_constants" => Some(|s, sites, c| crate::inline::inline_global_constants(s, c.env, c.macros, c.pinned, c.private, c.preserve, sites)),
        "cleanup_declarations" => Some(|s, sites, _| merge_declarations_sites(s, sites)),
        "constructor_splats" => Some(|s, sites, c| crate::simplify::constructor_splats(s, c.macros, sites)),
        "float_initializer_int_literals" => Some(float_initializer_sites),
        "inline_macro_constants" => Some(inline_macro_constants_sites),
        "expand_macros" => Some(expand_macros_sites),
        "resolve_macro_guards" => Some(|s, sites, c| crate::group::resolve_macro_guards(s, c.macros, sites)),
        _ => None,
    }
}

/// Run the enabled transformations on every file, keeping each one per file
/// only if neither size metric grows and at least one shrinks.
pub fn run_group(group: &mut ShaderGroup, opts: &ObfuscateOptions, stats: &mut ObfuscationStats) {
    run_group_with_externals(group, opts, &Default::default(), stats);
}

pub(crate) fn run_group_with_externals(group: &mut ShaderGroup, opts: &ObfuscateOptions, ext: &crate::Externals, stats: &mut ObfuscationStats) {
    let ps = passes(&opts.transforms);
    if ps.is_empty() {
        return;
    }
    let mc = group.minecraft.clone();
    let removable = removable_versions(group);
    let mut macros = group.macro_names_per_file();
    for names in &mut macros { names.extend(ext.defines.iter().cloned()); }
    let mut envs = crate::types::TypeEnv::for_group(group, &macros);
    // An open root sees its imports only through their names: metadata stubs
    // carry no declarations, and the vanilla-source path must match them.
    for u in group.units.iter().filter(|u| u.open.is_some()) {
        envs[u.root] = crate::types::TypeEnv::build(&[&group.files[u.root].shader], &macros[u.root]);
    }
    let pinned = pinned_per_file(group);
    let private = private_per_file(group);
    let preserve: std::collections::HashSet<String> = opts.preserve.iter().cloned().collect();
    let external_defines: std::collections::HashSet<String> = ext.defines.iter().cloned().collect();
    let dead = if opts.transforms.remove_unused { dead_definitions(group, opts, ext, &macros) } else { vec![Default::default(); group.files.len()] };
    // Measure with the first printer layer (literal-spelling guard); later
    // printer layers are applied on top of the chosen AST and only ever
    // shrink it further (see `print_minified_with_cost`).
    let measure = |sh: &Shader| -> (u64, u64) {
        match &opts.cost {
            Some(c) => c(&crate::print::print_minified_layer1(sh, &**c)),
            None => opts.measure(&print(sh, PrintStyle::Minified)),
        }
    };
    let measure_final = |sh: &Shader| -> (u64, u64) {
        match &opts.cost {
            Some(c) => c(&crate::print_minified_with_cost(sh, &**c).0),
            None => opts.measure(&print(sh, PrintStyle::Minified)),
        }
    };
    let opaque: Vec<_> = group.files.iter().map(|f| {
        let s = crate::symbols::analyze(&f.shader);
        s.token_paste || s.import_tokens
    }).collect();
    let mut protected: std::collections::HashSet<_> = group.units.iter()
        .filter(|u| !u.complete() || u.files.iter().any(|&f| opaque[f]))
        .flat_map(|u| u.files.iter().copied()).collect();
    // Open units: imported files keep their bytes, and the root may only
    // remove or inline its own definitions under spellings those files never use.
    // Locals stay pinned when the root uses an imported macro, whose body may
    // name them.
    let mut dead = dead;
    let mut private = private;
    let mut pinned = pinned;
    for (i, u) in group.units.iter().enumerate() {
        let Some(foreign) = &u.open else { continue };
        protected.extend(u.files.iter().copied().filter(|&f| f != u.root));
        let shared = |n: &String| foreign.contains(n) || n.contains("__");
        dead[u.root].retain(|n| !shared(n));
        let syms = crate::symbols::analyze(&group.files[u.root].shader);
        let own = syms.all_names;
        private[u.root] = own.iter().filter(|n| !shared(n)).cloned().collect();
        pinned[u.root] = syms.pinned.into_iter().collect();
        if group.root_uses_imported_macro(i) {
            pinned[u.root].extend(foreign.iter().cloned());
            pinned[u.root].extend(own.into_iter().filter(|n| n.contains("__")));
        }
    }
    for (f, file) in group.files.iter_mut().enumerate() {
        if file.shader.uses_line_macro || protected.contains(&f) {
            continue;
        }
        let ctx = PassContext { minecraft: mc.as_ref(), version_removable: removable[f], dead: &dead[f], macros: &macros[f], env: &envs[f], pinned: &pinned[f], private: &private[f], preserve: &preserve, external_defines: &external_defines };
        let mut base = measure(&file.shader);
        let mut rejected = Vec::new();
        for (name, pass) in ps.iter().filter(|(n, _)| guard_layer(n) == 1) {
            let mut cand = file.shader.clone();
            let n = pass(&mut cand, &ctx);
            if n == 0 {
                continue;
            }
            let c = measure(&cand);
            if c.0 <= base.0 && c.1 <= base.1 && c != base {
                file.shader = cand;
                base = c;
                stats.files[f].transforms.push((name, n));
            } else {
                rejected.push(*name);
            }
        }
        // Passes rejected as a whole: try their sites one at a time, keeping
        // each that does not grow either metric of the complete printer.
        // This layer runs after every all-at-once decision, so it can only
        // shrink the final output.
        let mut fbase = measure_final(&file.shader);
        retry_sites(file, &ctx, rejected, &mut fbase, &measure_final, &mut stats.files[f]);
        // Complete earlier layers, including the per-site retries, before
        // measuring a later layer against their accepted output.
        for layer in [2, 3, 4] {
            let mut rejected = Vec::new();
            for (name, pass) in ps.iter().filter(|(n, _)| guard_layer(n) == layer) {
                let mut cand = file.shader.clone();
                let n = pass(&mut cand, &ctx);
                if n == 0 {
                    continue;
                }
                let c = measure_final(&cand);
                if c.0 <= fbase.0 && c.1 <= fbase.1 && c != fbase {
                    file.shader = cand;
                    fbase = c;
                    stats.files[f].transforms.push((name, n));
                } else {
                    rejected.push(*name);
                }
            }
            retry_sites(file, &ctx, rejected, &mut fbase, &measure_final, &mut stats.files[f]);
        }
    }
}

/// Pinned spellings ([`crate::symbols::FileSymbols::pinned`]) of every file
/// of every unit containing each file.
fn pinned_per_file(group: &ShaderGroup) -> Vec<std::collections::HashSet<String>> {
    let own: Vec<_> = group.files.iter().map(|f| crate::symbols::analyze(&f.shader).pinned).collect();
    (0..group.files.len())
        .map(|f| {
            let mut out: std::collections::HashSet<String> = own[f].iter().cloned().collect();
            for u in group.units.iter().filter(|u| u.files.contains(&f)) {
                for &g in &u.files {
                    out.extend(own[g].iter().cloned());
                }
            }
            out
        })
        .collect()
}

/// Spellings of each file that no other file of any unit containing it
/// mentions anywhere (identifiers, fields, directive and raw tokens).
fn private_per_file(group: &ShaderGroup) -> Vec<std::collections::HashSet<String>> {
    let names: Vec<_> = group.files.iter().map(|f| crate::symbols::analyze(&f.shader).all_names).collect();
    (0..group.files.len())
        .map(|f| {
            let units: Vec<_> = group.units.iter().filter(|u| u.files.contains(&f)).collect();
            if units.is_empty() {
                return Default::default();
            }
            names[f].iter()
                .filter(|n| units.iter().all(|u| u.files.iter().all(|&g| g == f || !names[g].contains(*n))))
                .cloned()
                .collect()
        })
        .collect()
}

/// Guard layer of each pass (see [`run_group`]).
fn guard_layer(name: &str) -> u8 {
    match name {
        "float_initializer_int_literals" => 4,
        "constructor_splats" => 3,
        "fold_constants" | "constructor_swizzles" | "constructor_int_literals" | "inline_locals" | "return_ternary"
        | "cleanup_braces" | "cleanup_declarations" | "declaration_compound" | "drop_else" | "inline_global_constants"
        | "swizzle_sets" | "swizzle_sets_rgba" => 2,
        _ => 1,
    }
}

/// Apply the sites of rejected passes one at a time, keeping each that does
/// not grow either metric of `measure`.
fn retry_sites(
    file: &mut crate::GroupFile,
    ctx: &PassContext,
    rejected: Vec<&'static str>,
    fbase: &mut (u64, u64),
    measure: &dyn Fn(&Shader) -> (u64, u64),
    stats: &mut crate::obfuscate::FileStats,
) {
    for name in rejected {
        let Some(sites) = site_pass(name) else {
            stats.rejected_transforms.push(name);
            continue;
        };
        let (mut k, mut kept) = (0, 0);
        loop {
            let mut cand = file.shader.clone();
            if sites(&mut cand, &mut Sites::one(k), ctx) == 0 {
                break;
            }
            let c = measure(&cand);
            if c.0 <= fbase.0 && c.1 <= fbase.1 && c != *fbase {
                // The kept site disappears; the same index now names the next one.
                file.shader = cand;
                *fbase = c;
                kept += 1;
            } else {
                k += 1;
            }
        }
        if kept > 0 {
            stats.transforms.push((name, kept));
        } else {
            stats.rejected_transforms.push(name);
        }
    }
}

// ---------------------------------------------------------------------------

// --- dead code ------------------------------------------------------------------

/// Names referenced (as variables, calls, types) inside a node.
struct Refs(std::collections::HashSet<String>);
impl crate::visit::Visit for Refs {
    fn visit_ident(&mut self, i: &Ident, role: crate::visit::IdentRole) {
        use crate::visit::IdentRole::*;
        if matches!(role, VarRef | CallRef | TypeRef | Redeclared | SubroutineType) {
            self.0.insert(i.name.clone());
        }
    }
    fn visit_pp_token(&mut self, t: &PpToken) {
        self.0.insert(t.text.clone());
    }
    fn visit_raw_tokens(&mut self, toks: &Vec<crate::lexer::Token>) {
        raw_idents(toks, &mut self.0)
    }
}

fn raw_idents(t: &[crate::lexer::Token], out: &mut std::collections::HashSet<String>) {
    for t in t {
        match &t.tok {
            crate::lexer::Tok::Ident(s) => {
                out.insert(s.clone());
            }
            crate::lexer::Tok::Directive(d) => raw_idents(&d.tokens, out),
            _ => {}
        }
    }
}

/// Global-scope references inside a node: like [`Refs`], but identifier
/// occurrences that resolve to a local symbol in every preprocessing
/// variant are skipped (they cannot keep a file-scope definition alive,
/// whatever their spelling). Directive and raw tokens count by spelling.
struct GlobalRefs<'a>(std::collections::HashSet<String>, &'a std::collections::HashSet<NodeId>);
impl crate::visit::Visit for GlobalRefs<'_> {
    fn visit_ident(&mut self, i: &Ident, role: crate::visit::IdentRole) {
        use crate::visit::IdentRole::*;
        if matches!(role, VarRef | CallRef | TypeRef | Redeclared | SubroutineType) && !self.1.contains(&i.id) {
            self.0.insert(i.name.clone());
        }
    }
    fn visit_pp_token(&mut self, t: &PpToken) {
        self.0.insert(t.text.clone());
    }
    fn visit_raw_tokens(&mut self, toks: &Vec<crate::lexer::Token>) {
        raw_idents(toks, &mut self.0)
    }
}

/// Occurrences that resolve to a local symbol (of one of `kinds`) in every
/// preprocessing variant: not directive tokens, and not unified (directly
/// or through other locals) with a global-scope name.
fn local_occurrences(shader: &Shader, kinds: &[crate::symbols::LocalKind]) -> std::collections::HashSet<NodeId> {
    use crate::symbols::{analyze, Target, UnionWith};
    let s = analyze(shader);
    let mut tainted: std::collections::HashSet<u32> =
        s.unions.iter().filter(|(_, w)| matches!(w, UnionWith::Global(_))).map(|(l, _)| *l).collect();
    loop {
        let before = tainted.len();
        for (a, w) in &s.unions {
            if let UnionWith::Local(b) = w {
                if tainted.contains(a) || tainted.contains(b) {
                    tainted.insert(*a);
                    tainted.insert(*b);
                }
            }
        }
        if tainted.len() == before {
            break;
        }
    }
    s.occs.iter().filter_map(|o| match o.target {
        Target::Local(l) if !o.pp && !tainted.contains(&l) && kinds.contains(&s.locals[l as usize].kind) => Some(o.id),
        _ => None,
    }).collect()
}

/// A removable file-scope definition: a user function (definition or
/// prototype) or a declarator of a `const`/unqualified global whose
/// initializer has no calls.
fn removable_def(it: &ExternalItem, macros: &std::collections::HashSet<String>) -> Vec<String> {
    match it {
        ExternalItem::Function(f) if !is_subroutine(&f.prototype) => vec![f.prototype.name.name.clone()],
        ExternalItem::Declaration(Declaration { kind: DeclKind::Prototype(p), .. }) if !is_subroutine(p) => vec![p.name.name.clone()],
        ExternalItem::Declaration(Declaration { kind: DeclKind::Variables { ty, declarators }, .. }) => {
            let private = ty.qualifiers.iter().all(|q| matches!(q, Qualifier::Keyword(k) if k == "const" || k == "highp" || k == "mediump" || k == "lowp"));
            // A user type token can be an opaque extension type or a macro
            // introducing storage qualifiers. Keep its declaration.
            if !private || !matches!(ty.ty.kind, TypeKind::Builtin(_)) {
                return vec![];
            }
            declarators.iter().filter(|d| d.init.as_ref().is_none_or(|i| !init_has_effects(i, macros))).map(|d| d.name.name.clone()).collect()
        }
        _ => vec![],
    }
}

fn is_subroutine(p: &FunctionPrototype) -> bool {
    p.return_type.qualifiers.iter().any(|q| matches!(q, Qualifier::Subroutine(_)))
}

/// Names of every macro the file defines, in any branch (including raw ones).
pub fn macro_names(shader: &Shader) -> std::collections::HashSet<String> {
    use crate::visit::Visit;
    struct Defines(std::collections::HashSet<String>);
    impl Visit for Defines {
        fn visit_directive(&mut self, d: &Directive) {
            if let DirectiveKind::Define { name, .. } = &d.kind {
                self.0.insert(name.name.clone());
            }
        }
        fn visit_raw_tokens(&mut self, tokens: &Vec<crate::lexer::Token>) {
            for t in tokens {
                if let crate::lexer::Tok::Directive(d) = &t.tok {
                    if d.name == "define" {
                        if let Some(name) = d.tokens.first().and_then(crate::lexer::Token::ident) {
                            self.0.insert(name.to_owned());
                        }
                    }
                }
            }
        }
    }
    let mut names = Defines(Default::default());
    crate::visit::walk::items(&mut names, &shader.items);
    names.0
}

fn init_has_effects(i: &Initializer, macros: &std::collections::HashSet<String>) -> bool {
    struct C<'a>(bool, &'a std::collections::HashSet<String>);
    impl crate::visit::Visit for C<'_> {
        fn visit_ident(&mut self, i: &Ident, _: crate::visit::IdentRole) {
            self.0 |= self.1.contains(&i.name);
        }
        fn visit_expr(&mut self, e: &Expr) {
            if matches!(&e.kind, ExprKind::Call { callee: Callee::Name(_), .. } | ExprKind::Assign(..)
                | ExprKind::Postfix(..) | ExprKind::Unary(UnaryOp::PreInc | UnaryOp::PreDec, _)) {
                self.0 = true;
            }
            crate::visit::walk::expr(self, e)
        }
    }
    let mut c = C(false, macros);
    crate::visit::walk::initializer(&mut c, i);
    c.0
}

fn for_each_item<'a>(items: &'a [ExternalItem], f: &mut dyn FnMut(&'a ExternalItem)) {
    for it in items {
        f(it);
        if let ExternalItem::Conditional(c) = it {
            for b in &c.branches {
                if let BranchBody::Items(xs) = &b.body {
                    for_each_item(xs, f);
                }
            }
        }
    }
}

/// Mark and sweep per unit: roots are names referenced by anything that is
/// not a removable definition (including directives, raw branches and the
/// options' preserved names); a definition is live if a live name refers to
/// it. A file's definition is dead if it is dead in every unit containing the file.
fn dead_definitions(group: &ShaderGroup, opts: &ObfuscateOptions, ext: &crate::Externals, macros: &[std::collections::HashSet<String>]) -> Vec<std::collections::HashSet<String>> {
    use crate::visit::Visit;
    use std::collections::{HashMap, HashSet};
    // Per file: definitions name -> referenced names; and root references.
    let mut defs: Vec<HashMap<String, HashSet<String>>> = Vec::new();
    let mut roots: Vec<HashSet<String>> = Vec::new();
    for (f, macros) in group.files.iter().zip(macros) {
        use crate::symbols::LocalKind;
        // References resolved to locals cannot keep a global alive (names
        // were already reallocated, so a local `a` may share the spelling of
        // an unrelated function `a`).
        let locals = local_occurrences(&f.shader, &[LocalKind::Variable, LocalKind::Parameter, LocalKind::PrototypeParameter, LocalKind::StructType]);
        let mut d: HashMap<String, HashSet<String>> = HashMap::new();
        let mut r = GlobalRefs(HashSet::new(), &locals);
        for_each_item(&f.shader.items, &mut |it| {
            let names = removable_def(it, macros);
            match it {
                ExternalItem::Conditional(_) => {
                    // Directives of the group (conditions); bodies are visited item by item.
                    if let ExternalItem::Conditional(c) = it {
                        for b in &c.branches {
                            r.visit_cond_kind(&b.kind);
                            if let BranchBody::Raw(t) = &b.body {
                                r.visit_raw_tokens(t);
                            }
                        }
                    }
                }
                _ if !names.is_empty() && !names.iter().any(|n| n == "main") => {
                    let mut inner = GlobalRefs(HashSet::new(), &locals);
                    inner.visit_external_item(it);
                    // Every declarator of a declaration shares the references.
                    for n in &names {
                        d.entry(n.clone()).or_default().extend(inner.0.iter().cloned());
                    }
                    // Non-removable declarators of the same declaration are roots.
                    if let ExternalItem::Declaration(Declaration { kind: DeclKind::Variables { declarators, .. }, .. }) = it {
                        if declarators.len() != names.len() {
                            r.0.extend(inner.0.iter().cloned());
                        }
                    }
                }
                _ => r.visit_external_item(it),
            }
        });
        // The compiler consumes built-in redeclarations even without an AST
        // reference (for example an extension-defined execution-mode constant).
        r.0.extend(d.keys().filter(|n| crate::builtins::is_implementation_name(n)).cloned());
        r.0.insert("main".into());
        r.0.extend(opts.preserve.iter().cloned());
        r.0.extend(ext.names.iter().cloned());
        defs.push(d);
        roots.push(r.0);
    }
    let mut live_somewhere: Vec<HashSet<String>> = vec![HashSet::new(); group.files.len()];
    let mut in_unit = vec![false; group.files.len()];
    for u in &group.units {
        let mut live: HashSet<String> = HashSet::new();
        let mut work: Vec<String> = u.files.iter().flat_map(|&f| roots[f].iter().cloned()).collect();
        while let Some(n) = work.pop() {
            if live.insert(n.clone()) {
                for &f in &u.files {
                    if let Some(refs) = defs[f].get(&n) {
                        work.extend(refs.iter().filter(|r| !live.contains(*r)).cloned());
                    }
                }
            }
        }
        for &f in &u.files {
            in_unit[f] = true;
            live_somewhere[f].extend(defs[f].keys().filter(|k| live.contains(*k)).cloned());
        }
    }
    (0..group.files.len())
        .map(|f| {
            if !in_unit[f] {
                return HashSet::new();
            }
            defs[f].keys().filter(|k| !live_somewhere[f].contains(*k)).cloned().collect()
        })
        .collect()
}

/// Remove the dead definitions computed for this file.
pub fn remove_unused(shader: &mut Shader, dead: &std::collections::HashSet<String>) -> usize {
    fn sweep(items: &mut Vec<ExternalItem>, dead: &std::collections::HashSet<String>, macros: &std::collections::HashSet<String>, n: &mut usize) {
        items.retain_mut(|it| {
            match it {
                ExternalItem::Function(f) if dead.contains(&f.prototype.name.name) => {
                    *n += 1;
                    return false;
                }
                ExternalItem::Declaration(Declaration { kind: DeclKind::Prototype(p), .. }) if dead.contains(&p.name.name) => {
                    *n += 1;
                    return false;
                }
                ExternalItem::Declaration(_) => {
                    let removable: std::collections::HashSet<String> = removable_def(it, macros).into_iter().collect();
                    if let ExternalItem::Declaration(Declaration { kind: DeclKind::Variables { declarators, .. }, .. }) = it {
                        if !removable.is_empty() && !declarators.is_empty() {
                            let before = declarators.len();
                            declarators.retain(|dc| !(removable.contains(&dc.name.name) && dead.contains(&dc.name.name)));
                            *n += before - declarators.len();
                            return !declarators.is_empty();
                        }
                    }
                }
                ExternalItem::Conditional(c) => {
                    for b in &mut c.branches {
                        if let BranchBody::Items(xs) = &mut b.body {
                            sweep(xs, dead, macros, n);
                        }
                    }
                }
                _ => {}
            }
            true
        });
    }
    let mut n = 0;
    if !dead.is_empty() {
        let macros = macro_names(shader);
        sweep(&mut shader.items, dead, &macros, &mut n);
    }
    n
}

fn version_of(sh: &Shader) -> Option<u32> {
    sh.items.iter().find_map(|it| match it {
        ExternalItem::Directive(Directive { kind: DirectiveKind::Version { number, .. }, .. }) => number.parse().ok(),
        _ => None,
    })
}

/// Files whose top-level `#version` can be dropped: imported includes of a
/// Minecraft version with the legacy import expander (through 26.2), which
/// comments out an imported `#version` and raises the root's version to the
/// highest imported one. Dropping it is a no-op when every root that imports
/// the file already declares at least that version.
fn removable_versions(group: &ShaderGroup) -> Vec<bool> {
    let legacy = crate::resolve::ImportStyle::for_version(group.minecraft.as_ref()) == crate::resolve::ImportStyle::MojImport
        && group.minecraft.is_some();
    (0..group.files.len())
        .map(|f| {
            let Some(v) = version_of(&group.files[f].shader) else { return false };
            legacy
                && group.imported.contains(&f)
                && group.units.iter().all(|u| {
                    !u.files.contains(&f) || (u.root != f && version_of(&group.files[u.root].shader).is_some_and(|r| r >= v))
                })
        })
        .collect()
}

/// Remove top-level `#version` directives from an include.
///
/// Call this only when every importing stage already declares at least the
/// include's version and the Minecraft loader combines version directives.
pub fn drop_include_version(shader: &mut Shader) -> usize {
    let before = shader.items.len();
    shader.items.retain(|it| !matches!(it, ExternalItem::Directive(Directive { kind: DirectiveKind::Version { .. }, .. })));
    before - shader.items.len()
}

/// `#moj_import <minecraft:x>` → `<x>` (and `#include` in 26.3).
pub fn drop_default_namespace(shader: &mut Shader, mc: Option<&McVersion>) -> usize {
    let Some(mc) = mc else { return 0 };
    if *mc < McVersion(vec![1, 21, 2]) {
        return 0;
    }
    let mut n = 0;
    fn walk_items(items: &mut [ExternalItem], n: &mut usize) {
        for it in items {
            match it {
                ExternalItem::Directive(d) => fix(d, n),
                ExternalItem::Conditional(c) => {
                    for b in &mut c.branches {
                        if let BranchBody::Items(items) = &mut b.body {
                            walk_items(items, n);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    fn fix(d: &mut Directive, n: &mut usize) {
        if let DirectiveKind::Import { angle: true, path, .. } = &mut d.kind {
            if let Some(rest) = path.strip_prefix("minecraft:") {
                if !rest.is_empty() && !rest.contains(':') {
                    *path = rest.to_string();
                    *n += 1;
                }
            }
        }
    }
    walk_items(&mut shader.items, &mut n);
    n
}

/// Remove parameter names from function prototypes (declarations without body).
pub fn strip_prototype_params(shader: &mut Shader) -> usize {
    struct V(usize);
    impl VisitMut for V {
        fn visit_declaration(&mut self, d: &mut Declaration) {
            if let DeclKind::Prototype(p) = &mut d.kind {
                for prm in &mut p.params {
                    // `float x[2]` needs its name for the array suffix.
                    if prm.array.is_none() && prm.name.take().is_some() {
                        self.0 += 1;
                    }
                }
            }
            walk_mut::declaration(self, d)
        }
    }
    let mut v = V(0);
    for it in &mut shader.items {
        v.visit_external_item(it);
    }
    v.0
}

// --- structural equality ignoring spans and ids -------------------------------

fn same_expr(a: &Expr, b: &Expr) -> bool {
    use ExprKind::*;
    match (&a.kind, &b.kind) {
        (Ident(x), Ident(y)) => x.name == y.name,
        (Int(x), Int(y)) => x.key() == y.key(),
        (Float(x), Float(y)) => x.key() == y.key(),
        (Bool(x), Bool(y)) => x == y,
        (Unary(o, x), Unary(p, y)) => o == p && same_expr(x, y),
        (Postfix(o, x), Postfix(p, y)) => o == p && same_expr(x, y),
        (Binary(o, x1, x2), Binary(p, y1, y2)) => o == p && same_expr(x1, y1) && same_expr(x2, y2),
        (Index(x1, x2), Index(y1, y2)) => same_expr(x1, y1) && same_expr(x2, y2),
        (Field(x, f), Field(y, g)) => f.name == g.name && same_expr(x, y),
        _ => false,
    }
}

/// An expression whose evaluation has no side effects and no calls.
fn pure(e: &Expr) -> bool {
    use ExprKind::*;
    match &e.kind {
        Ident(_) | Int(_) | Float(_) | Bool(_) => true,
        Unary(op, x) => !matches!(op, UnaryOp::PreInc | UnaryOp::PreDec) && pure(x),
        Binary(_, x, y) | Index(x, y) => pure(x) && pure(y),
        Field(x, _) => pure(x),
        _ => false,
    }
}

/// A side-effect-free lvalue (`x`, `x.yz`, `a[i].b`).
fn pure_lvalue(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Ident(_) => true,
        ExprKind::Field(x, _) => pure_lvalue(x),
        ExprKind::Index(x, i) => pure_lvalue(x) && pure(i),
        _ => false,
    }
}

fn contains_macro(e: &Expr, names: &std::collections::HashSet<String>) -> bool {
    struct Check<'a>(&'a std::collections::HashSet<String>, bool);
    impl crate::visit::Visit for Check<'_> {
        fn visit_ident(&mut self, i: &Ident, _: crate::visit::IdentRole) {
            self.1 |= self.0.contains(&i.name);
        }
    }
    let mut check = Check(names, false);
    crate::visit::Visit::visit_expr(&mut check, e);
    check.1
}

fn indexed_lvalue(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Index(..) => true,
        ExprKind::Field(base, _) => indexed_lvalue(base),
        _ => false,
    }
}

fn compound_op(op: BinaryOp) -> Option<AssignOp> {
    Some(match op {
        BinaryOp::Add => AssignOp::Add,
        BinaryOp::Sub => AssignOp::Sub,
        BinaryOp::Mul => AssignOp::Mul,
        BinaryOp::Div => AssignOp::Div,
        BinaryOp::Mod => AssignOp::Mod,
        BinaryOp::Shl => AssignOp::Shl,
        BinaryOp::Shr => AssignOp::Shr,
        BinaryOp::BitAnd => AssignOp::And,
        BinaryOp::BitXor => AssignOp::Xor,
        BinaryOp::BitOr => AssignOp::Or,
        _ => return None,
    })
}

/// Root variable of a [`pure_lvalue`] (`a` in `a[i].b.xy`).
fn lvalue_root(e: &Expr) -> Option<&Ident> {
    match &e.kind {
        ExprKind::Ident(i) => Some(i),
        ExprKind::Field(x, _) | ExprKind::Index(x, _) => lvalue_root(x),
        _ => None,
    }
}

/// Built-in functions that write through an `out`/`inout` argument.
fn builtin_writes_argument(name: &str) -> bool {
    matches!(name, "modf" | "frexp" | "uaddCarry" | "usubBorrow" | "umulExtended" | "imulExtended")
        || name.starts_with("atomic")
        || name.starts_with("imageAtomic")
}

/// Identifier occurrences that resolve to a function parameter or local
/// variable in every preprocessing variant (no union with a global-scope
/// name). A callee can write such a variable only through an argument.
fn function_local_occurrences(shader: &Shader) -> std::collections::HashSet<NodeId> {
    use crate::symbols::LocalKind;
    local_occurrences(shader, &[LocalKind::Variable, LocalKind::Parameter])
}

/// True if evaluating `e` may write storage designated by an lvalue rooted
/// at `root` (`local`: `root` is a function-local variable). `x = x + e` and
/// `x += e` order the read of `x` and the evaluation of `e` differently
/// (glslang loads `x` first in the former and last in the latter), so `e`
/// must not modify `x`.
fn may_write_root(e: &Expr, root: &str, local: bool) -> bool {
    use crate::visit::Visit;
    struct W<'a> { root: &'a str, local: bool, unsafe_: bool }
    fn mentions(e: &Expr, root: &str) -> bool {
        struct M<'a>(&'a str, bool);
        impl crate::visit::Visit for M<'_> {
            fn visit_ident(&mut self, i: &Ident, _: crate::visit::IdentRole) {
                self.1 |= i.name == self.0;
            }
        }
        let mut m = M(root, false);
        crate::visit::Visit::visit_expr(&mut m, e);
        m.1
    }
    impl Visit for W<'_> {
        fn visit_expr(&mut self, e: &Expr) {
            match &e.kind {
                ExprKind::Assign(..)
                | ExprKind::Unary(UnaryOp::PreInc | UnaryOp::PreDec, _)
                | ExprKind::Postfix(..) => self.unsafe_ = true,
                ExprKind::Call { callee, args } => match callee {
                    Callee::Type(_) => {}
                    Callee::Method(..) => {} // `.length()`
                    Callee::Name(n) if crate::builtins::is_builtin_function(&n.name) => {
                        self.unsafe_ |= builtin_writes_argument(&n.name);
                    }
                    // User function, user struct constructor or a name from
                    // another file: may write globals and out/inout arguments.
                    Callee::Name(_) => {
                        self.unsafe_ |= !self.local || args.iter().any(|a| mentions(a, self.root));
                    }
                },
                _ => {}
            }
            if !self.unsafe_ {
                crate::visit::walk::expr(self, e);
            }
        }
    }
    let mut w = W { root, local, unsafe_: false };
    w.visit_expr(e);
    w.unsafe_
}

/// `x = x op y` → `x op= y`.
pub fn compound_assignment(shader: &mut Shader) -> usize {
    compound_assignment_with_macros(shader, &macro_names(shader))
}

fn compound_assignment_with_macros(shader: &mut Shader, macros: &std::collections::HashSet<String>) -> usize {
    struct V<'a>(usize, &'a std::collections::HashSet<String>, std::collections::HashSet<NodeId>);
    impl VisitMut for V<'_> {
        fn visit_expr(&mut self, e: &mut Expr) {
            walk_mut::expr(self, e);
            if let ExprKind::Assign(AssignOp::Assign, l, r) = &mut e.kind {
                if let ExprKind::Binary(op, rl, rr) = &mut r.kind {
                    if let Some(aop) = compound_op(*op) {
                        let writes = || {
                            let Some(root) = lvalue_root(l) else { return true };
                            may_write_root(rr, &root.name, self.2.contains(&root.id))
                        };
                        if !e.macro_argument && pure_lvalue(l) && same_expr(l, rl)
                            && !contains_macro(l, self.1) && !contains_macro(rr, self.1)
                            && (!indexed_lvalue(l) || pure(rr)) && !writes() {
                            let rr = std::mem::replace(&mut **rr, placeholder());
                            let l = std::mem::replace(&mut **l, placeholder());
                            e.kind = ExprKind::Assign(aop, Box::new(l), Box::new(rr));
                            self.0 += 1;
                        }
                    }
                }
            }
        }
    }
    let locals = function_local_occurrences(shader);
    let mut v = V(0, macros, locals);
    for it in &mut shader.items {
        v.visit_external_item(it);
    }
    v.0
}

fn placeholder() -> Expr {
    Expr { grouping: 0, source_grouping: 0, macro_argument: false, kind: ExprKind::Bool(false), span: crate::Span::DUMMY, id: NodeId(u32::MAX) }
}

// --- braces ---------------------------------------------------------------------

/// Names referenced inside a statement (variables, calls, types, directive
/// and raw tokens).
pub(crate) fn stmt_names(s: &Stmt) -> std::collections::HashSet<String> {
    let mut refs = Refs(Default::default());
    crate::visit::Visit::visit_stmt(&mut refs, s);
    refs.0
}

fn removable_single(s: &Stmt, macros: &std::collections::HashSet<String>) -> bool {
    // A macro can expand to a declaration, multiple statements or an open if.
    let mut refs = Refs(Default::default());
    crate::visit::Visit::visit_stmt(&mut refs, s);
    refs.0.is_disjoint(macros) && !matches!(
        s.kind,
        StmtKind::Declaration(_) | StmtKind::Directive(_) | StmtKind::Conditional(_) | StmtKind::Case(_) | StmtKind::Default
    )
}

fn unbrace(body: &mut Box<Stmt>, sel: &mut Sites, macros: &std::collections::HashSet<String>) -> bool {
    if let StmtKind::Block(b) = &mut body.kind {
        if b.stmts.len() == 1 && removable_single(&b.stmts[0], macros) && sel.take() {
            let inner = b.stmts.pop().unwrap();
            **body = inner;
            return true;
        }
    }
    false
}

/// Blocks whose contents can be spliced into the parent list.
fn flattenable(b: &Block, macros: &std::collections::HashSet<String>) -> bool {
    b.stmts.iter().all(|s| removable_single(s, macros))
}

fn flatten_list(stmts: &mut Vec<Stmt>, sel: &mut Sites, macros: &std::collections::HashSet<String>) {
    if !stmts.iter().any(|s| matches!(&s.kind, StmtKind::Block(b) if flattenable(b, macros))) {
        return;
    }
    let old = std::mem::take(stmts);
    for s in old {
        match s.kind {
            StmtKind::Block(b) if flattenable(&b, macros) && sel.take() => stmts.extend(b.stmts),
            k => stmts.push(Stmt { kind: k, span: s.span }),
        }
    }
}

/// Selects which rewrite sites of a pass are applied: all, or only the
/// `only`-th site in traversal order (used for per-site size guarding).
pub struct Sites {
    /// Zero-based index of the selected site, or `None` to apply every site.
    pub only: Option<usize>,
    next: usize,
    /// Number of sites selected so far.
    pub applied: usize,
}

impl Sites {
    /// Select every site in traversal order.
    pub fn all() -> Sites {
        Sites { only: None, next: 0, applied: 0 }
    }
    /// Select one site by its zero-based position in traversal order.
    pub fn one(i: usize) -> Sites {
        Sites { only: Some(i), next: 0, applied: 0 }
    }
    /// Called once per rewrite site, in traversal order: apply it?
    pub(crate) fn take(&mut self) -> bool {
        let i = self.next;
        self.next += 1;
        let ok = self.only.is_none_or(|o| o == i);
        self.applied += ok as usize;
        ok
    }
}

/// Remove braces around single statements and flatten bare blocks.
pub fn remove_braces(shader: &mut Shader) -> usize {
    remove_braces_sites(shader, &mut Sites::all())
}

/// Apply [`remove_braces`] only at sites selected by `sel`.
pub fn remove_braces_sites(shader: &mut Shader, sel: &mut Sites) -> usize {
    remove_braces_checked(shader, sel, &macro_names(shader))
}

fn remove_braces_checked(shader: &mut Shader, sel: &mut Sites, macros: &std::collections::HashSet<String>) -> usize {
    struct V<'a>(&'a mut Sites, &'a std::collections::HashSet<String>);
    impl VisitMut for V<'_> {
        fn visit_function(&mut self, f: &mut FunctionDefinition) {
            walk_mut::function(self, f);
            flatten_list(&mut f.body.stmts, self.0, self.1);
        }
        fn visit_stmt(&mut self, s: &mut Stmt) {
            walk_mut::stmt(self, s);
            match &mut s.kind {
                StmtKind::If { then, els, .. } => {
                    unbrace(then, self.0, self.1);
                    if let Some(e) = els {
                        unbrace(e, self.0, self.1);
                    }
                }
                StmtKind::While { body, .. } | StmtKind::DoWhile { body, .. } | StmtKind::For { body, .. } => {
                    unbrace(body, self.0, self.1);
                }
                StmtKind::Block(b) => flatten_list(&mut b.stmts, self.0, self.1),
                StmtKind::Conditional(c) => {
                    for br in &mut c.branches {
                        if let BranchBody::Items(items) = &mut br.body {
                            flatten_list(items, self.0, self.1);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut v = V(sel, macros);
    for it in &mut shader.items {
        v.visit_external_item(it);
    }
    v.0.applied
}

// --- declaration merging ------------------------------------------------------------

fn same_qualifiers(a: &[Qualifier], b: &[Qualifier]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| match (x, y) {
            (Qualifier::Keyword(p), Qualifier::Keyword(q)) => p == q,
            _ => false,
        })
}

fn mergeable_type(a: &FullType, b: &FullType) -> bool {
    if a.ty.array.is_some() || b.ty.array.is_some() || !same_qualifiers(&a.qualifiers, &b.qualifiers) {
        return false;
    }
    match (&a.ty.kind, &b.ty.kind) {
        (TypeKind::Builtin(x), TypeKind::Builtin(y)) => x == y,
        (TypeKind::Named(x), TypeKind::Named(y)) => x.name == y.name,
        _ => false,
    }
}

fn try_merge(prev: &mut Declaration, next: &mut Declaration, sel: &mut Sites) -> bool {
    let (DeclKind::Variables { ty: t1, declarators: d1 }, DeclKind::Variables { ty: t2, declarators: d2 }) =
        (&mut prev.kind, &mut next.kind)
    else {
        return false;
    };
    if d1.is_empty() || d2.is_empty() || !mergeable_type(t1, t2) || !sel.take() {
        return false;
    }
    d1.append(d2);
    true
}

fn merge_stmts(stmts: &mut Vec<Stmt>, sel: &mut Sites) {
    let old = std::mem::take(stmts);
    for mut s in old {
        if let (Some(last), StmtKind::Declaration(d)) = (stmts.last_mut(), &mut s.kind) {
            if let StmtKind::Declaration(p) = &mut last.kind {
                if try_merge(p, d, sel) {
                    continue;
                }
            }
        }
        stmts.push(s);
    }
}

fn merge_items(items: &mut Vec<ExternalItem>, sel: &mut Sites) {
    let old = std::mem::take(items);
    for mut it in old {
        if let ExternalItem::Conditional(c) = &mut it {
            for b in &mut c.branches {
                if let BranchBody::Items(xs) = &mut b.body {
                    merge_items(xs, sel);
                }
            }
        }
        if let (Some(ExternalItem::Declaration(p)), ExternalItem::Declaration(d)) = (items.last_mut(), &mut it) {
            if try_merge(p, d, sel) {
                continue;
            }
        }
        items.push(it);
    }
}

fn merge_members(ms: &mut Vec<MemberItem>, sel: &mut Sites) {
    let old = std::mem::take(ms);
    for mut m in old {
        if let MemberItem::Conditional(c) = &mut m {
            for b in &mut c.branches {
                if let BranchBody::Items(xs) = &mut b.body {
                    merge_members(xs, sel);
                }
            }
        }
        if let (Some(MemberItem::Member(p)), MemberItem::Member(x)) = (ms.last_mut(), &mut m) {
            if !p.declarators.is_empty() && !x.declarators.is_empty() && mergeable_type(&p.ty, &x.ty) && sel.take() {
                p.declarators.append(&mut x.declarators);
                continue;
            }
        }
        ms.push(m);
    }
}

/// Merge adjacent declarations (and struct/block members) of the same type.
pub fn merge_declarations(shader: &mut Shader) -> usize {
    merge_declarations_sites(shader, &mut Sites::all())
}

/// Apply [`merge_declarations`] only at sites selected by `sel`.
pub fn merge_declarations_sites(shader: &mut Shader, sel: &mut Sites) -> usize {
    struct V<'a>(&'a mut Sites);
    impl VisitMut for V<'_> {
        fn visit_declaration(&mut self, d: &mut Declaration) {
            walk_mut::declaration(self, d);
            if let DeclKind::Block { members, .. } = &mut d.kind {
                merge_members(members, self.0);
            }
        }
        fn visit_type_specifier(&mut self, t: &mut TypeSpecifier) {
            walk_mut::type_specifier(self, t);
            if let TypeKind::Struct(st) = &mut t.kind {
                merge_members(&mut st.members, self.0);
            }
        }
        fn visit_function(&mut self, f: &mut FunctionDefinition) {
            walk_mut::function(self, f);
            merge_stmts(&mut f.body.stmts, self.0);
        }
        fn visit_stmt(&mut self, s: &mut Stmt) {
            walk_mut::stmt(self, s);
            match &mut s.kind {
                StmtKind::Block(b) => merge_stmts(&mut b.stmts, self.0),
                StmtKind::Conditional(c) => {
                    for br in &mut c.branches {
                        if let BranchBody::Items(items) = &mut br.body {
                            merge_stmts(items, self.0);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    let mut v = V(sel);
    for it in &mut shader.items {
        v.visit_external_item(it);
    }
    merge_items(&mut shader.items, v.0);
    v.0.applied
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{parse, ParseOptions};

    fn run(src: &str, f: impl Fn(&mut Shader) -> usize) -> String {
        let mut s = parse(src, &ParseOptions::default()).unwrap();
        f(&mut s);
        print(&s, PrintStyle::Minified)
    }

    #[test]
    fn integral_float_initializers_require_desktop_glsl() {
        let rewrite = |src: &str, path: &str| {
            let mut shader = parse(src, &ParseOptions::for_path(path)).unwrap();
            let env = crate::types::TypeEnv::for_shader(&shader);
            let macros = macro_names(&shader);
            let empty = Default::default();
            let ctx = PassContext {
                minecraft: None, version_removable: false, dead: &empty, macros: &macros,
                env: &env, pinned: &empty, private: &empty, preserve: &empty, external_defines: &empty,
            };
            float_initializer_sites(&mut shader, &mut Sites::all(), &ctx);
            print(&shader, PrintStyle::Minified)
        };
        let declarations = "const float g=2.;void main(){float x=-2.,y=-0.,z=16777217.,w=2.+g;}";
        assert_eq!(
            rewrite(&format!("#version 120\n{declarations}"), "shader.vert"),
            "#version 120\nconst float g=2;void main(){float x=-2,y=-0.,z=16777217.,w=2.+g;}"
        );
        for (version, path) in [
            ("", "shader.vert"),
            ("#version 110\n", "shader.vert"),
            ("#version 300 es\n", "shader.vert"),
            ("#version 330\nprecision mediump float;\n", "shader.vert"),
            ("#version 330\n", "shader.glsl"),
        ] {
            let source = format!("{version}{declarations}");
            assert_eq!(rewrite(&source, path), print(&parse(&source, &ParseOptions::for_path(path)).unwrap(), PrintStyle::Minified));
        }
    }

    #[test]
    fn merges() {
        assert_eq!(run("float a=1.0;float b=a;int c;", merge_declarations), "float a=1.,b=a;int c;");
        assert_eq!(run("void f(){float a;float b;b=1.;float c;}", merge_declarations), "void f(){float a,b;b=1.;float c;}");
        // layouts and different qualifiers are kept apart
        assert_eq!(
            run("layout(location=0) out vec4 a;layout(location=1) out vec4 b;", merge_declarations),
            "layout(location=0)out vec4 a;layout(location=1)out vec4 b;"
        );
        assert_eq!(run("const float a=1.;float b;", merge_declarations), "const float a=1.;float b;");
        // directives in between stop merging
        assert_eq!(run("float a;\n#define X\nfloat b;", merge_declarations), "float a;\n#define X\nfloat b;");
        // block and struct members (same order, same layout)
        assert_eq!(
            run("layout(std140) uniform B { vec4 c; float x; float y; mat4 m; };", merge_declarations),
            "layout(std140)uniform B{vec4 c;float x,y;mat4 m;};"
        );
        assert_eq!(run("struct S { float a; float b[2]; };", merge_declarations), "struct S{float a,b[2];};");
        assert_eq!(
            run("uniform B { layout(offset=0) float x; layout(offset=4) float y; };", merge_declarations),
            "uniform B{layout(offset=0)float x;layout(offset=4)float y;};"
        );
    }

    #[test]
    fn braces() {
        assert_eq!(run("void f(){if(a){b();}else{c();}}", remove_braces), "void f(){if(a)b();else c();}");
        assert_eq!(run("void f(){if(a){float x;}}", remove_braces), "void f(){if(a){float x;}}");
        assert_eq!(run("void f(){for(;;){if(a)b();}{c();d();}}", remove_braces), "void f(){for(;;)if(a)b();c();d();}");
        // dangling else keeps the braces it needs
        assert_eq!(run("void f(){if(a){if(b)c();}else d();}", remove_braces), "void f(){if(a){if(b)c();}else d();}");
        assert_eq!(
            run("void f(){if(a){\n#ifdef X\nb();\n#endif\n}}", remove_braces),
            "void f(){if(a){\n#ifdef X\nb();\n#endif\n}}"
        );
        assert_eq!(run("void f(){do{a();}while(b);}", remove_braces), "void f(){do a();while(b);}");
    }

    #[test]
    fn compound() {
        assert_eq!(run("void f(){x=x+1.;v.xy=v.xy*m;a[i]=a[i]-b;}", compound_assignment), "void f(){x+=1.;v.xy*=m;a[i]-=b;}");
        // not when the lvalue has side effects or the operand order differs
        assert_eq!(run("void f(){a[i++]=a[i++]+1;x=y+x;x=x-a+b;}", compound_assignment), "void f(){a[i++]=a[i++]+1;x=y+x;x=x-a+b;}");
        assert_eq!(run("void f(){a[g()]=a[g()]+1;}", compound_assignment), "void f(){a[g()]=a[g()]+1;}");
    }

    #[test]
    fn compound_right_operand_must_not_write_destination() {
        // Review regression: `x=x+f()` reads `x` before `f()` runs, `x+=f()`
        // after it, so a right operand that writes `x` changes the result.
        let keep = |src: &str| assert_eq!(run(src, compound_assignment), src, "{src}");
        keep("float x;float g(){x=2.;return 1.;}void f(){x=x+g();}"); // callee writes a global
        keep("float g(inout float v){v=2.;return 1.;}void f(){float y;y=y+g(y);}"); // inout argument
        keep("void f(){float z;z=z+(z=3.);}");
        keep("void f(){float z;z=z+z++;}");
        keep("void f(){float z;z=z*modf(1.5,z);}");
        keep("void f(float p){p=p+h(p);}"); // unknown callee receives the root
        keep("float x;void f(){x=x+h(1.);}"); // unknown callee may write the global
        // A callee cannot reach a local that is not passed to it; built-ins
        // without output arguments and constructors are harmless.
        assert_eq!(
            run("float g(){return 1.;}void f(float p){float y;y=y+g();p=p*h(1.);y=y*(max(y,2.)+vec2(y).x);y=y+float(a.length());}", compound_assignment),
            "float g(){return 1.;}void f(float p){float y;y+=g();p*=h(1.);y*=max(y,2.)+vec2(y).x;y+=float(a.length());}"
        );
    }

    #[test]
    fn prototypes_and_namespace() {
        assert_eq!(run("float f(float x,vec2 y[2]);", strip_prototype_params), "float f(float,vec2 y[2]);");
        let mut s = parse("#moj_import <minecraft:fog.glsl>\n#moj_import <other:x.glsl>\n", &ParseOptions::default()).unwrap();
        assert_eq!(drop_default_namespace(&mut s, Some(&McVersion(vec![1, 21, 1]))), 0);
        assert_eq!(drop_default_namespace(&mut s, Some(&McVersion(vec![1, 21, 2]))), 1);
        assert_eq!(print(&s, PrintStyle::Minified), "#moj_import<fog.glsl>\n#moj_import<other:x.glsl>\n");
    }
}
