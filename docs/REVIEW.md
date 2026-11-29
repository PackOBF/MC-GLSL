# Review findings (printer and obfuscator correctness review, 2026-11-29)

The review was adversarial and ran in two passes. The first pass found
items 1–10 but stopped before writing its report. They are reconstructed
here from its regression shaders (`tests/glsl/valid/review_*.vert`), its
tests and `reports/review/README.md`. The second pass verified the first,
audited the size changes and spot-checked further areas. It found item 11.

**Severity.**
- **High:** a valid shader changes behaviour, stops compiling, or loses a
  name the engine uses.
- **Medium:** a structural guarantee is lost, or resource use is excessive.

**Reference.** The size baseline is `reports/baseline/corpus-pre-review.json`.
Post-review numbers are in `reports/baseline/corpus-post-review.json`.

## Findings

| # | Sev. | Area | Minimal reproduction | Fix | Regression |
|---|---|---|---|---|---|
| 1 | High | Printer: preprocessing-observable grouping | `#define SCALE(v) v*2` and `SCALE((2+3))` were printed as `SCALE(2+3)`, giving `2+3*2`. Removing parentheses around an object-like macro (`(SUM)*2`) did the same. | Keep explicit grouping and literal spellings inside macro arguments and around macro references, including names supplied by known importers (`ParseOptions::external_macros`). Normalization compares both. | `review_macro_grouping.vert`, `roundtrip.rs::preprocessor_observable_parentheses_and_literal_tokens` |
| 2 | High | Printer: `__LINE__` | Pretty-printing moved one of two `__LINE__` uses on a line to a later line. Minifying moved a multi-line macro call's `)`, changing the line of `OBSERVE(...)`. Joining a `\`-newline before `__LINE__` in `#if` flipped the branch. | Both styles honour source lines, including closing delimiters and the physical lines of directive tokens. Import spelling is protected when `__FILE__` is observable. | `review_line.vert`, `review_continuation.vert`, `roundtrip.rs::line_macro_preserves_lines` |
| 3 | High | Lexer: strings in directives | `#define MSG "macro: %d"` was minified to `"macro:%d"`. | Quoted strings, with escapes, lex as one preprocessing token. Their contents, including comment-like text, are preserved, and an unterminated string ends a raw branch correctly. | `roundtrip.rs::directive_strings_preserve_contents` |
| 4 | High | Renaming: global namespace and fields | A nameless uniform block member `a` collided with a struct renamed to `a`. A private struct nested inside a uniform's type lost its member names, which changed reflection paths (`data.inner.longMember`). A generated field name could equal an injected macro. | Members of nameless blocks are global declarations. Member names of types reachable from interface declarations are preserved transitively. The field allocator reserves injected macros. | `review_names.vert`, `obfuscate.rs` |
| 5 | High | Renaming and dead code: macro-supplied qualifiers | `#define PARAM uniform float` followed by `PARAM engineValue;` renamed the uniform. Removing unused globals of extension types dropped SPIR-V capabilities. | Declarations whose type is an unclassified token keep their names and survive `remove_unused`. | `review_macro_uniform.vert` |
| 6 | High | `remove_unused`: opaque references | Aggressive deleted a helper called only through `x ## y`, a caller-designated entry point, and public functions of an include with no known importer. | Units with token pasting or macro-form imports are protected from structural passes. `--preserve` names are liveness roots. An include without known importers is treated as incomplete. | `review_token_paste.vert`, `obfuscate.rs` |
| 7 | High | `remove_unused`: effects | Deleting the global `int unused = ++counter;` changed `counter` in `main`. Deleting `const bool gl_EnableOpacityMicromapEXT=true;` changed `OpExecutionModeId`. | Effectful initializers and compiler-consumed built-in redeclarations are kept. Subroutine declarations keep their API names. | `review_global_initializer.vert` |
| 8 | High | `compound_assignment` and `remove_braces` with macros | With `#define SLOT values[nextIndex()]`, `SLOT=SLOT+3` became `SLOT+=3`, calling `nextIndex()` once instead of twice. A right-operand macro expanding to `a?b:c` reassociated. `if(c){TWO_STMTS;}` lost its braces, so the second statement ran unconditionally. | Both passes reject sites that reference a macro name visible in the compilation unit. An indexed destination needs a pure right operand. | `review_macro_index.vert`, `review_macro_braces.vert` |
| 9 | High | Import resolution | In 1.21.5, a core shader's `#moj_import "sub/wrapper.glsl"` whose wrapper contains `#moj_import <leaf.glsl>` must reach `include/sub/leaf.glsl`, because the legacy loader carries the quoted directory. The group resolved a different file. In 26.3, the same nesting with `#include` must reach `include/leaf.glsl`. | Carry the quoted directory through recursive lookup and reset it after an angle operand. Use independent resource names for Shaderc. | `tests/obfuscate.rs` (legacy 1.21.5 and 26.3 nested-import cases) |
| 10 | Medium | Literal shortening: resource use | The shortest-decimal search built one string per decimal-point position, which was quadratic for a 180,000-digit mantissa. Exponents above the internal cap collapsed to one value. | Compare candidate lengths before allocating. Keep oversized exponents verbatim. | `roundtrip.rs::extreme_literal_spellings` |
| 11 | High | `compound_assignment`: right operand writes the destination (found in pass 2) | `float x=1.;float bump(){x=x*4.;return 1.;}` with `x=x+bump();` became `x+=bump()`. glslang reads `x` before `bump()` in the first form and after it in the second, giving 2 versus 5. The same happened with `y=y+side(y)` (`inout`), `z=z+(z=3.)`, `w=w+w++` and `k=k*modf(1.5,k)`. | Applies to every destination, not only indexed ones. The right operand may contain no assignment, `++` or `--`, and no built-in that writes an argument (`modf`, `frexp`, `uaddCarry`, `usubBorrow`, `[iu]mulExtended`, `atomic*`, `imageAtomic*`). It may call another function only when the destination root resolves (`symbols::analyze`, in every preprocessor variant) to a function-local variable or parameter that is not among the call's arguments. A callee cannot otherwise write a local. | `review_compound_writes.vert` (SPIR-V compared in all modes), `transform.rs::compound_right_operand_must_not_write_destination` |

None of the 1,006 corpus files contains a construct affected by these fixes,
so the post-review corpus matches the baseline byte for byte in every size
metric. See "Size audit" below.

## Spot checks with no defect found (pass 2)

Each shader was compiled with `glslangValidator -G -g0`. Its Conservative,
Balanced and Aggressive outputs were compared with the original, either
directly or after `spirv-opt -O --compact-ids`.

- **Struct members versus swizzles and preserved members.** A private struct
  had members spelled like block members (`sharedName`, `longField`), like
  members of a uniform's struct (`xy`) and like swizzles (`.zwxy`). Spellings
  shared with preserved members are kept wherever they appear. Swizzles are
  never renamed. All outputs were identical.
- **Generated names versus keywords and built-ins.** 3,500 globals were
  declared under `#version` 150, 330 and 450, which forces 1-, 2- and 3-letter
  names. No `do`, `if`, `in`, `gl_` or `__` names were generated, and the
  SPIR-V was identical. 150 compiles as desktop GLSL only, because glslang
  requires 330 or later for SPIR-V. The reservation list is
  version-independent: every keyword of any version, every reserved word and
  every built-in function. All ≤3-letter GLSL keywords and built-ins, plus
  about 80 longer keywords, reserved words and built-ins, were confirmed
  present.
- **Brace removal and scope.** Braces stay on blocks that declare a name
  later redeclared in the parent, or that shadow a function used afterwards.
  `{float a=5.;r+=a;}` keeps its braces because the parent later calls the
  function `a`. Braces also stay where removing them would rebind a dangling
  `else`. Declaration-free bodies and bare blocks are unbraced. All outputs
  were identical.
- **Compound assignment with side effects in the destination.** `a[f()]`
  and `a[i++]` are never rewritten. `x=y+x`, `m=N*m` and `x=x-a+b` are not
  rewritten. `m=m*N`, `v=v*m` and `a[u]=a[u]/3.` are. Optimized SPIR-V was
  identical. The right-operand case is item 11.
- **Dead code referenced only from macros or inactive branches.** Functions
  and constants used only in `#ifdef FLAG`, `#if 0` or a macro body are kept,
  and the macro body is renamed consistently. Only the truly unused function
  is removed.
- **`minify(minify(x)) == minify(x)`.** The new test
  `crates/mcglsl/tests/corpus_idempotence.rs` checks the library `minify` and
  `print_minified_with_cost` (with a two-metric cost) on all 1,006 corpus
  files. Both are fixed points and both preserve the normalized AST. The CLI
  (libdeflate cost) is checked by `mcglsl corpus` (`idem 1006`) and by
  `tests/review.rs`.

  The two policies give different bytes for 3 corpus files. Those are the
  `rendertype_lines.vsh` copies, where the guard keeps original literal
  spellings ("Item 0 decision" in `ARCHITECTURE.md`).

  This divergence does not violate AGENTS.md §6. Both are the minified
  style of one shared emitter, so they differ only in a printer option,
  never in the AST. Each is deterministic and idempotent within its own
  policy. The `minify` doc comment now states the difference.

## Size audit

The audit compared `reports/corpus.json` with
`reports/baseline/corpus-pre-review.json` per file and per metric:
pretty, minified, and each obfuscation profile, in raw and DEFLATE bytes.
**No file changed size in any metric** (0 of 1,006 × 5 outputs × 2 metrics).
`mcglsl report-diff` reports 0 regressions and +0 B totals.

## Still open

- Compound assignment is not applied where the destination is a global and
  the right operand calls a user function. That is safe only with a
  transitive write analysis of the callee, which is not implemented, so the
  pass is conservative there. The corpus loses no bytes to this.
- Function-call purity is decided by name. A user function that overloads a
  built-in name with an `inout` parameter would be treated as the built-in.
  Overloading a built-in at global scope is legal GLSL but is not used in
  the corpus.
- No Minecraft runtime, frame-comparison or GPU-timing runs were made in
  this review. See `reports/runtime/summary.md` for existing coverage.
- `spv.specConstantOp.logical.comp` from glslang's test suite is
  inconclusive for optimized SPIR-V, because spirv-opt rejects the original
  module (`reports/review/README.md`).
