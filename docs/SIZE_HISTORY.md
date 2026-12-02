# Size history

Whole vanilla corpus (11 versions, 1006 files), sum of per-file sizes:
raw bytes / raw DEFLATE bytes (libdeflate 1.26 via `libdeflater` 1.26.1,
`libdeflate_deflate_compress`, level 12). Original sources: **584503 /
269758**. Every row was produced by `mcglsl corpus`; the JSON reports are in
`reports/baseline/` (compare two with `mcglsl report-diff old.json new.json`,
which lists every file that grew in either metric for minified and each
obfuscation profile). "Regressions" counts files larger than in the previous
row in either metric.

| # | Change | Minified | Conservative | Balanced | Aggressive | Regressions | Report |
|---|---|---|---|---|---|---|---|
| 0 | initial printer | 488259 / 240754 | — | — | — | — | `corpus-v0-initial.json` |
| 1 | no trailing newline in minified stages, always-shortest literals | 487330 / 239935 | — | — | — | 3 files +1 B DEFLATE (item 0) | `corpus-v1.json`, `corpus-pre-obfuscation.json` |
| 2 | literal-spelling size guard (item 0) | 487396 / 239932 | — | — | — | 0 | — |
| 3 | first obfuscator (renaming, varyings, compound assignment in Aggressive) | 487396 / 239932 | 436835 / 229449 | 394852 / 217744 | 336484 / 202092 | 16 Aggressive contexts with different SPIR-V | — |
| 4 | transform guard measures the final printer; varyings allocated last; compound assignment disabled | 487396 / 239932 | 436835 / 229449 | 394816 / 217744 | 336692 / 202215 | 0 | — |
| 5 | merge interface block / struct members | 487396 / 239932 | 436835 / 229449 | 393791 / 217689 | 335753 / 202156 | 0 | — |
| 6 | `#if`/`#else` branches declaring a name in every branch count as a definite declaration | 487396 / 239932 | 436259 / 229374 | 393215 / 217598 | 335177 / 202063 | 0 | `corpus-obfuscation-v1.json` |
| 7 | compact imports `#moj_import<x>` as a guarded printer layer | 486194 / 239497 | 435054 / 228974 | 392003 / 217190 | 333994 / 201684 | 0 | `corpus-obfuscation-v2.json` |
| 8 | `drop_include_version`; compound assignment back in Aggressive (verified by optimized SPIR-V) | 486194 / 239497 | 435054 / 228974 | 391223 / 216537 | 333091 / 200995 | 0 | `corpus-obfuscation-v3.json` |
| 9 | per-site retry of rejected `merge_declarations` / `remove_braces` | 486194 / 239497 | 435054 / 228974 | 390859 / 216528 | 332841 / 200990 | 0 | `corpus-obfuscation-v4.json` |
| 10 | correctness review fixes (`docs/REVIEW.md` items 1–11) | 486194 / 239497 | 435054 / 228974 | 390859 / 216528 | 332841 / 200990 | 0 (no per-file change in any metric) | `corpus-post-review.json` |
| 11 | type inference; `constructor_int_literals` (B, A), `constructor_swizzles`, `fold_constants` (A) as a second guard layer; dead-code reachability by resolved symbols | 486194 / 239497 | 435054 / 228974 | 389605 / 215961 | 331490 / 200328 | 0 | `corpus-typed-step1.json` |
| 12 | `inline_locals` (A): single-use locals, adjacent user-call initializers, literal-valued locals; layer-2 brace/declaration cleanup | 486194 / 239497 | 435054 / 228974 | 389605 / 215961 | 328194 / 198686 | 0 | `corpus-typed-step2.json` |
| 13 | `swizzle_sets` (B, A), `declaration_compound` (A); `return_ternary`, `drop_else` implemented but opt-in | 486194 / 239497 | 435054 / 228974 | 389605 / 215821 | 328126 / 198514 | 0 | — |
| 14 | `inline_global_constants` (A): file-private literal `const`s | 486194 / 239497 | 435054 / 228974 | 389605 / 215821 | 327570 / 198272 | 0 | `corpus-typed-v1.json` |
| 15 | type-pass review fixes (`docs/REVIEW.md` items 12–18; stricter `spirv_sem`) | 486194 / 239497 | 435054 / 228974 | 389605 / 215821 | 327570 / 198272 | 0 (output byte-identical) | `corpus-typed-review.json` |
| 16 | `constructor_splats` (B, A) | 486194 / 239497 | 435054 / 228974 | 389317 / 215729 | 327282 / 198193 | 0 | `corpus-r3-1.json` |
| 17 | `float_initializer_int_literals` (B, A, savings in B) | 486194 / 239497 | 435054 / 228974 | 389310 / 215728 | 327282 / 198193 | 0 | `corpus-r3-2.json` |
| 18 | `inline_macro_constants`, `resolve_macro_guards` (B, A); mixed `int`/`float` literal folds (A). Vanilla stages rarely define numeric macros; on a pack layered over vanilla includes the three save 3–4% raw | 486194 / 239497 | 435054 / 228974 | 389232 / 215664 | 327204 / 198135 | 0 | `corpus-r4-macros.json` |
| 19 | `expand_macros` (B, A): file-private macros expanded at their uses where the expansion is one operand, unused definitions removed (also in conditional groups). On a pack layered over vanilla includes, stage macros are also renamed now (pack mode no longer disables macro renaming) | 486194 / 239497 | 435054 / 228974 | 388878 / 215488 | 326734 / 197847 | 0 | `corpus-r5-expand.json` |

Current savings (row 19):

| Output | Raw | vs original | vs minified | DEFLATE | vs original | vs minified |
|---|---|---|---|---|---|---|
| minified | 486194 | −16.8% | — | 239497 | −11.2% | — |
| Conservative | 435054 | −25.6% | −10.5% | 228974 | −15.1% | −4.4% |
| Balanced | 389232 | −33.4% | −19.9% | 215664 | −20.1% | −10.0% |
| Aggressive | 327204 | −44.0% | −32.7% | 198135 | −26.6% | −17.3% |

Rows 11–14 against row 10 (`mcglsl report-diff
reports/baseline/corpus-post-review.json reports/baseline/corpus-typed-v1.json`): Balanced
−1254 / −707, Aggressive −5271 / −2718, no file larger in either metric for
any output. Per-pass contributions (ablations with `obf-experiment`, each vs
the full profile) are in `docs/ARCHITECTURE.md` ("Transformations"). The
second guard layer measures each type-directed pass against the complete
printer on top of the first layer's result, so it cannot regress a file.

SPIR-V (glslang, all 1,243 contexts): Conservative and Balanced
byte-identical in every context. Aggressive: 261 identical, 45 identical
after `spirv-opt -O`, 20 after canonical ids (declaration order only), 917
equal under the semantic comparison (inlining reorders pure instructions;
`crates/mcglsl-cli/src/spirv_sem.rs`), 0 different. After the type-pass review strengthened the
semantic comparison (SSBO loads, image reads, effect decorations, depth
limits; `docs/REVIEW.md` items 12–14), all 917 still compare equal. The two opt-in passes
(`return_ternary`, `drop_else`) produce ~580 contexts whose control-flow
graph differs, which none of these levels can confirm; they stay off.

No file is larger than its minified version in either metric for any
profile, and each profile is no larger than the previous one per file.

Rows 3 and 4: row 3's Aggressive numbers include compound assignment, which
was disabled in row 4 until its equivalence could be checked (row 8).
Measurements of individual transformations and allocation strategies are in
`docs/ARCHITECTURE.md` ("Obfuscation").

## Printer and obfuscator correctness review

The review uses `reports/baseline/corpus-pre-review.json` as its reference.
The 1,006-file corpus retains the row 9 totals in both metrics for every
profile. The final per-file comparison is in `reports/review/size-diff.txt`.

Two intermediate checks identified unnecessary costs. Assuming that every
imported identifier could expand as an arbitrary macro kept parentheses and
long literal spellings in shaders with known compilation environments. The
corpus now supplies the shader and backend macro inventory for each version.
Applying macro names from unrelated stages to brace and assignment rewrites
also suppressed valid transformations. Those checks now use the macro names
visible in each compilation unit. The existing size thresholds still apply.

Post-review (row 10): the per-file comparison of
`reports/baseline/corpus-post-review.json` against `corpus-pre-review.json`
shows no change in any metric for any of the 1,006 files. This covers
pretty, minified and all three profiles, in raw and DEFLATE bytes. The
correctness fixes, including review item 11 (compound assignment whose right
operand writes the destination), affect only constructs that do not occur in
the vanilla corpus.

## Generated output inspection

Vector splats saved 288 raw bytes in each of Balanced and Aggressive. They
saved 92 DEFLATE bytes in Balanced and 79 in Aggressive. For example, the
26.3 cloud vertex shader now emits `vec4(1)` for the white face color. The
scalar float initializer pass saved a further 7 raw bytes and 1 DEFLATE byte
in Balanced. Six outline blur shaders and the 26.3 terrain vertex shader
used integer spellings in float declarations. Aggressive already inlines
many of these declarations. The guard accepted zero additional changes
there.

Compared with `corpus-typed-review.json`, Balanced changed 28 files and
saved 295 raw and 93 DEFLATE bytes. Aggressive changed 21 files and saved
288 raw and 79 DEFLATE bytes. Every file retained or reduced both sizes.
Pretty, minified, and Conservative output stayed byte-identical.
Both steps passed the 1,243-context compiler check, including 917
Aggressive contexts compared with `spirv_sem`.

The GPU harness rerun on an NVIDIA GeForce RTX 4070 (driver 620.73.04)
reported 1,024 bit-identical Aggressive OpenGL contexts and zero confirmed
timing regressions. Balanced, Conservative and minified had the same
counts. The GPU test covers the OpenGL fixtures; the 26.2 Vulkan and
26.3 backends require their own in-game coverage.

In-game reruns should use the changed Balanced packs for 1.21.1, 1.21.6,
1.21.7, 1.21.9, 1.21.11, 26.1, 26.2 and 26.3, and the changed Aggressive
packs for the same versions except 1.21.1.
