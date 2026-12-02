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

# Review of the type-directed passes and `spirv_sem` (pass 3, 2026-11-29)

Scope: commit a165c74. That covers `types.rs`, `inline.rs` (`inline_locals`,
`inline_global_constants`), `simplify.rs` (`constructor_int_literals`,
`swizzle_sets`, `constructor_swizzles`, `fold_constants`,
`declaration_compound`, opt-in `return_ternary` / `drop_else`) and the
semantic SPIR-V comparison `crates/mcglsl-cli/src/spirv_sem.rs`. That
comparison is the only equivalence evidence for 917 of the 1,243 Aggressive
contexts. Every finding below was first reproduced by a failing test.

## Findings

| # | Sev. | Area | Minimal reproduction | Fix | Regression |
|---|---|---|---|---|---|
| 12 | High (checker) | `spirv_sem`: SSBO loads treated as read-only | glslang `-G` emits SPIR-V 1.0, where a `buffer` block is a `Uniform` variable whose struct is decorated `BufferBlock`. The checker treated every `Uniform` load as pure. So `float t=b.v[i];b.v[j]=2.;o=vec4(t);` compared **equal** to the order with the store first. `modf(x,b.v)` into an SSBO did the same. | A load is pure only if the pointer's *base variable* (through access chains) is `Input`, `UniformConstant`, `PushConstant`, or `Uniform` without `BufferBlock`. It must also not be `Volatile`, `Coherent` or `HelperInvocation`. | `spirv_sem::tests::buffer_block_loads_are_ordered`, probe `ssbo_reorder` |
| 13 | High (checker) | `spirv_sem`: image reads not ordered against writes in a block | `imageLoad` before or after `imageStore` in the same block compared **equal**. Pinned instructions carried only their block index. | Pinned instructions (image reads and fetches, implicit-LOD sampling, derivatives) also carry the number of earlier effects in their block that can change them. That covers calls, image writes, atomics, barriers, demotion, stores outside `Function`/`Private`/`Output`, and unknown effects. | `image_reads_are_ordered_against_writes_and_calls`, probe `image_reorder` |
| 14 | Medium (checker) | `spirv_sem`: dropped or unordered effects | An instruction without a result under a "pure" prefix (`OpSetMeshOutputsEXT`, `OpImage*`, `OpS*`) vanished from the rendering. `GLSL.std.450 Modf`/`Frexp` (pointer forms), extended instructions of other sets and `OpSubgroup*` were pure. Decorations on effect results (`RelaxedPrecision` on a load) were ignored. Past the depth limits, the rendering degraded to text built from raw ids, which could compare equal. | All of these are now effects, or are rendered. A rendering that exceeds a depth limit is an error: `render` returns `Err`, the corpus counts the context as unproven (`spirv_differs`), and `mcglsl spirv-sem` exits 2 (inconclusive). | `resultless_and_writing_instructions_are_effects`, `effect_result_decorations_count`, `depth_limit_is_inconclusive` |
| 15 | High | `declaration_compound`: implicit conversion at the declaration | `float a=i;a+=j;` with `int i,j` became `float a=i+j;`. That is an `int` addition, which wraps and rounds differently from `float(i)+float(j)`. `float a=7;a/=2;` became `float a=7/2;`, i.e. 3 instead of 3.5. Only `T op B` was type-checked, not `A`. | The initializer must already have type `T`. A rewrite's own result counts as having type `T`, so chained `a*=B;a+=C;` still folds. | `simplify::tests::compound_assignment_into_declaration` |
| 16 | High | `inline_locals`: memory synchronization and aliasing | `float t=s[0];barrier();…t` (`shared`), `vec4 t=imageLoad(img,p);imageStore(img,p,v);…t`, `float t=a.x;b.y=2.;…t` with two `buffer` blocks (which may alias), and `atomicAdd` on another buffer were all inlined past the write. Built-in calls were never hazards unless they wrote a named argument. | `TypeEnv::memory` lists the file-scope `buffer`/`shared` names of the environment. An initializer that reads one of them, or calls an `image*` built-in, may not move across barriers, `imageStore`, atomics, `EmitVertex`/`EndPrimitive`, interlocks, or a write to any such name. Global-reading initializers also do not cross barriers. Neither kind is quiet next to a moved user call. | `inline::tests::review_memory_synchronization_and_aliasing` |
| 17 | High | `inline_locals`: derivatives across a possible `discard` | `float t=dFdx(v);d();…t`, where `d()` may `discard`, moved the derivative after the call. Derivatives after a non-uniform `discard` are undefined (GLSL 4.60 §6.4). The hazard only fired when the initializer read a global. | Initializers calling `dFd*`, `fwidth*`, `texture*`, `shadow*` or `interpolateAt*` are treated like global reads: no user call may come between. A `case`/`default` label in between is now also a hazard, because it is a jump target. | `review_derivatives_do_not_cross_calls` |
| 18 | Medium | Precision (`inline_locals`, `inline_global_constants`, `declaration_compound`) | `float t=a*b;mediump float c=a;…t+c` with `mediump a,b`: `t` (highp) rounds the product. Inlined, `a*b+c` is evaluated entirely in mediump. glslang emits `RelaxedPrecision` for it, also for desktop GLSL compiled for Vulkan (`-V`, checked). An ES `const` has the default precision, which a literal does not. | `TypeEnv::precision` is set if any file of the environment has an ES `#version`, a `precision` statement, or a `lowp`/`mediump` token (macro bodies and inactive branches included). These three passes do nothing in that case. | `review_precision_qualifiers_block_inlining`, `compound_assignment_into_declaration` |

Also fixed, at the orchestrator's request: `mcglsl <cmd> --help`/`-h` (and
`mcglsl help <cmd>`) prints that command's usage and exits. Before,
`mcglsl corpus --help` started a full corpus run. The regression test is
`tests/review.rs::help_prints_usage_without_side_effects`.

No vanilla file contains SSBOs, images, `shared`, barriers, precision
qualifiers, or a `float` declaration initialized from an `int` that is
followed by a compound assignment. So **the Balanced and Aggressive output of
all 11 versions is byte-identical** to the output before the fixes (2,012
files, `diff -r`), and the in-game results of 1643108 stay valid.

## `spirv_sem` evidence after the fixes

- **Corpus.** Before: 917 `pass_semantic` contexts. After strengthening the
  checker: **917**. Every one was re-rendered from its existing optimized
  modules and still compares equal, and the full `mcglsl corpus` run
  reproduces it (`pass` 261, `pass_optimized` 45, `pass_canonical` 20,
  `pass_semantic` 917, 0 different).
- **Controls.** `tools/review/spirv_sem_controls.py --limit 100`: 100/100
  positive controls equal, and 116/116 one-token mutations detected.
- **Probes.** `tools/review/spirv_sem_probes.sh`: 12 GLSL pairs. Each one
  that behaves differently must compare different. The checker before this
  review called `ssbo_reorder` and `image_reorder` equal. The probes cover
  reordered SSBO and image accesses, atomics in a different order, a texture
  moved across `discard`, swapped `?:` operands, a different loop trip count,
  `precise`, `flat` versus `noperspective`, `-0.0` versus `0.0`, NaN payloads
  and swapped `-` operands. `equal_inline` must compare equal.
- **What equal means.** Equal renderings depend on spirv-opt's `-O` being
  semantics-preserving. They ignore names, so interface renaming is checked by
  the canonical dumps, not here. The checker is incomplete in the safe
  direction: `vec4(n[0],v.xy)` versus `vec4(n[0],v)` loads the vector
  differently and is reported as different.

## Numerical check on the GPU

`tools/review/gl_exec/` contains `glrun.c` (EGL with no window, an OpenGL 4.3
core context and a compute shader on the real driver) and `run.py`. For each
case it compares the 4,096 output words of the original and of each profile's
`mcglsl obfuscate` output, bit for bit. The inputs include ±0, ±∞, NaN,
subnormals, 2^24+1 and values near ±2^31. The cases exercise every
type-directed pass: integer constructor literals, swizzle merging and
truncation, `T(e)`, swizzle sets, folding, file-private constants, single-use
and literal locals, writes between the declaration and the use, an adjacent
user call, and compound declarations, including matrix × vector. On the
NVIDIA GeForce RTX 4070 (driver GL), `constructors.comp` and `inline.comp`
are identical in all three profiles.

## Areas checked without a defect

- **`fold_constants`.** Only `+ - *` and division by ±2^k, of literals
  that are exact `f32` values with a normal exact result. `int` folds need
  non-negative `int` operands (never `uint`) and a result in `[0, 2^31)`.
  `/` must be exact, and there are no shifts or `%`. Overflow, wrap, division
  by zero, shifts ≥ 32 and `int`/`uint` mixes are therefore never folded.
  An `int` operand of a `float` operation is folded only as its exact
  conversion (≤ 2^24), the value the compiler converts it to.
- **`constructor_int_literals`.** Only `float`-based built-in
  constructors, so `mat2(1.)`→`mat2(1)` stays diagonal. `dvec`, `ivec`,
  `uvec`, `bvec`, arrays and structs are untouched, and `-0.` is kept.
- **`constructor_swizzles`.** Swizzles are merged only for one pure base of
  the same width. The identity rule applies only when the swizzle covers the
  whole vector, so `vec4(a.x,a.y,..)` with a `vec3`/`vec4` `a` becomes
  `vec4(a.xy,..)`, never `vec4(a,..)`. Truncating the last argument needs the
  same basic type, and matrices are excluded. Types of merged swizzles are
  recomputed rather than read from stale ids.
- **`declaration_compound`.** `a*=M` builds `A*M`, never `M*A`. A `B` that
  mentions `a`, contains macros, or has qualifiers is rejected. `B`'s side
  effects run after `A` in both forms.
- **`inline_locals`.** Writes of a dependency through `out`/`inout`
  arguments, array elements, members, swizzles, macros, `++`, or later in the
  using statement are hazards. So are uses in loops, branches, `?:` arms or
  `&&`/`||` right operands, jumps in between, and implicit conversions.
- **`inline_global_constants`.** Literal-only, exact type, declared once,
  private to the file, no directive uses, resolved occurrences only.

## Still open

- Function purity is still decided by name: a user overload of a built-in's
  name is treated as the built-in (item 11 note).
- `return_ternary`/`drop_else` stay opt-in. No SPIR-V level can confirm them.
- The GPU check covers handwritten compute cases, not the corpus vertex and
  fragment shaders. Those would need uniform and attribute set-up, and are
  covered by the SPIR-V levels and the in-game runs.
- `spirv_sem` treats an `OpUndef` like any other value: two undefined values
  compare equal.
