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

Current savings (rows 9 and 10, identical):

| Output | Raw | vs original | vs minified | DEFLATE | vs original | vs minified |
|---|---|---|---|---|---|---|
| minified | 486194 | −16.8% | — | 239497 | −11.2% | — |
| Conservative | 435054 | −25.6% | −10.5% | 228974 | −15.1% | −4.4% |
| Balanced | 390859 | −33.1% | −19.6% | 216528 | −19.7% | −9.6% |
| Aggressive | 332841 | −43.1% | −31.5% | 200990 | −25.5% | −16.1% |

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
