# Research notes: choosing the foundation

Date: 2026-11-29. Upstream repositories were cloned into a scratch directory
outside the repository (never vendored). No upstream code was copied into this
project; the upstream projects informed the design only.

## 1. What the corpus needs

Survey of all `.vsh`/`.fsh`/`.glsl` files under `vanilla-shaders/vanilla/*`
(1006 files, 11 versions), counting directives by position (comments
stripped, brace and paren depth tracked):

| Directive | at file scope | inside function bodies | inside parentheses |
|---|---|---|---|
| `#version` | 989 | 0 | 0 |
| `#moj_import` | 1065 | 0 | 0 |
| `#include` (26.3) | 150 | 0 | 0 |
| `#extension` | 72 | 0 | 0 |
| `#define` (object-like only) | 45 | 0 | 0 |
| `#if` / `#ifdef` / `#ifndef` | 18 / 25 / 60 | 7 / 102 / 37 | 0 |
| `#elif` / `#else` / `#endif` | 1 / 11 / 103 | 8 / 52 / 146 | 0 |

Findings:

* Conditionals appear **inside function bodies at statement level** (e.g.
  `core/entity.fsh`), and inside conditional groups at file scope (`oit.glsl`
  nests `#include` inside `#if`). Every conditional branch in the corpus
  encloses complete declarations or statements; none splits an expression.
* Only object-like macros (`#define MINECRAFT_LIGHT_POWER (0.6)`, include
  guards). No function-like macros, no `##`, no `__LINE__`, no line
  continuations in the corpus, but all are legal GLSL and must be handled.
* Macros injected by Minecraft (`ALPHA_CUTOUT`, `PORTAL_LAYERS`,
  `OIT_COEFF_COUNT` ...) are used as plain identifiers in expressions, so the
  code parses without expanding them.
* GLSL versions: `#version 150` (571 files) and `#version 330` (418 files);
  includes usually have no `#version`.

The hard requirements from AGENTS.md are: keep **all** branches (no
evaluate-and-discard), keep imports unflattened, round-trip directives inside
function bodies, and produce a normalized AST where lossless minification is
provably structure-preserving.

## 2. Candidates

### glsl-lang (alixinne/glsl-lang)

* Commit inspected: `247fbba98cd1ba9e1c87f4d5a8e0568fbdc48cfe` (2025-09-15), version 0.8.1, BSD-3-Clause.
* Grammar: LALRPOP (`lang/src/parser.lalrpop`), AST in `lang-types/src/ast.rs`
  with `Node<T>` carrying spans and source ids, visitors (`lang/src/visitor.rs`),
  transpiler with formatting settings (`lang/src/transpiler`).
* Preprocessor: `lang-pp` is a full preprocessor. The `full` lexer
  (`lang-lexer/src/full/core.rs`, `handle_directive(.., masked)`) **drops
  masked (inactive) tokens and directives**; inactive branches are lost.
* The `min` lexer passes directives through as tokens, but the AST only has
  `ExternalDeclarationData::Preprocessor` (`ast.rs` line ~1466);
  `StatementData` has no directive variant. `PreprocessorIf/IfDef/...` are
  flat directive nodes without bodies. **Directives inside function bodies
  cannot be represented**, which rules out the corpus (`entity.fsh` etc.).
* Making it fit would mean forking the grammar to add statement-level and
  member-level directives, structured conditionals with raw fallback, and
  replacing the lexer; at that point little of the crate remains.

### glsl (phaazon/glsl, crates.io `glsl` 7.0.0)

* The GitHub repositories `phaazon/glsl` and `hadronized/glsl` no longer
  exist; the crates.io source of 7.0.0 (BSD-3-Clause) was inspected.
* Same model as glsl-lang's ancestor: `ExternalDeclaration::Preprocessor`
  only (`src/syntax.rs` line ~875), flat `Preprocessor` enum, no directive
  statements, and **no source spans** at all.
* Not suitable.

### Shader Minifier (laurentlb/shader-minifier)

* Commit inspected: `154c60f73960f5962848b6a9328eb410280735c8` (2026-11-26), Apache-2.0, F#.
* `Minifier/ast.fs`: directives are flat nodes at both levels —
  `Directive of string list` / `Verbatim of string` in statements and
  `TLDirective` / `TLVerbatim` at top level. The printer
  (`printer.fs`) emits each directive on its own line (`"\n" + directiveToS d`).
* `preprocessor.fs` is a partial preprocessor: evaluates conditions it can,
  and keeps directives (and preprocesses both branches) when it cannot (e.g.
  `GL_*`). The rewriter treats directives as barriers
  (`hasPreprocessor`, `TLDirective _ -> false // could be a #define used by
  the declaration after it`).
* Useful as a reference for the later obfuscation phase (renaming, literal
  shortening, `rewriter.fs` transformations), not as a dependency (.NET).

### glslx (evanw/glslx), Khronos glslang, shaderc

* glslx: not studied in this phase; relevant for the obfuscation phase (type
  system, symbol resolution, renaming).
* glslang: used as an **independent development-time compiler**
  (`glslangValidator` 16.6.0, `/usr/bin/glslangValidator`). Its `-i`
  intermediate-tree dump is used to compare original and minified
  compilations. Not a dependency of the library.
* shaderc: not needed; glslang's Vulkan 1.2 target is used to approximate the
  26.3 Shaderc path in the dev harness.

## 3. Decision

Write our own lexer, parser, AST and printer in Rust (`crates/mcglsl`),
modeled on the GLSL 4.60 grammar, with:

* directives as AST nodes at file, statement and struct/block-member level;
* structured conditional groups that keep every branch, with a raw-token
  fallback for branches that are not complete items (e.g. `#if 0` prose);
* imports as directives (never flattened during parsing);
* node ids and spans on identifiers and expressions for later analyses.

Reasons: none of the Rust candidates can represent directives inside
function bodies or keep inactive branches, and both requirements are central
(the corpus needs them). A hand-written recursive-descent parser also gives
precise diagnostics and syntactic (symbol-table-free) disambiguation, which
lets unexpanded macros used as types still parse.

## 4. Dependencies and licenses

| Crate | Used by | License | Why |
|---|---|---|---|
| `stacker` 0.1 (+ `psm`) | core | MIT OR Apache-2.0 | grows the stack on demand so deeply nested input cannot overflow it (used by rustc) |
| `serde_json` 1 | CLI | MIT OR Apache-2.0 | machine-readable reports and diagnostics |
| `libdeflater` =1.26.1 (bundles libdeflate 1.26) | CLI, feature `deflate` | Apache-2.0 (libdeflate: MIT) | raw DEFLATE size measurements (`libdeflate_deflate_compress`, level 12) |

The core crate has no other dependencies; libdeflate is never required by the
parser or printer.
