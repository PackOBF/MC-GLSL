# Cross-tool shader benchmark

Run from the repository root with Python 3.10+, Cargo, curl, npm/Node,
GNU tar and sha256sum, and glslangValidator. The recorded compiler is
glslang 16.6.0. Upstream tools and the SDK install under one local prefix.

```sh
export MCGLSL_BENCH_TOOLS=/tmp/mcglsl-bench-tools
bash tools/bench/install.sh
cargo build --release -p mcglsl-cli
cp target/release/mcglsl "$MCGLSL_BENCH_TOOLS/mcglsl"
python3 tools/bench/benchmark.py --mcglsl "$MCGLSL_BENCH_TOOLS/mcglsl"
python3 tools/bench/report.py --mcglsl "$MCGLSL_BENCH_TOOLS/mcglsl"
```

Copying the binary keeps the run consistent if a new build starts in the
workspace. The benchmarked binary is also saved at
`out/bench/mcglsl-snapshot`. Use distinct `--out` and `--reports` directories for a second
implementation so the original output remains available for diffing.
The JSON records the binary hash, per-version totals, compiler and
interface statuses, exact per-stage sizes, and relative paths to emit
artifacts and diagnostics. The Markdown report includes matched totals and
attributed examples. `per-stage.tsv` exposes the file-level results for
sorting and filtering. Shell installer downloads require network access.

For a smoke run, use `--only 1.21.1 --only 26.3 --limit 2` on
`benchmark.py` with separate output and report directories. Run
`report.py --reports <dir> --skip-probes` for a subset without all the
example contexts. The `--mode` option selects a subset of tool modes.
Each result is linked as a single vertex/fragment program.

## Upstream provenance

- Shader Minifier release tag **1.6.1**, commit
  `41175b0f5083e4d1ad5a1e7dc5c6093569f054c3`, Apache-2.0. Its release
  asset is a Windows executable, so we build the tagged source with the
  Linux-local .NET SDK **8.0.419**. The tagged source has a **1.5.1**
  version string, which is also recorded as the runtime banner.
  [Release](https://github.com/laurentlb/shader-minifier/releases/tag/1.6.1) ·
  [License](https://github.com/laurentlb/shader-minifier/blob/41175b0f5083e4d1ad5a1e7dc5c6093569f054c3/LICENSE)
- glslx npm **0.4.5**, commit `3876ed3c21ec16a1dc86adaf51c4f9c6789437db`,
  MIT. The installer verifies the locked npm integrity value.
  [Package](https://www.npmjs.com/package/glslx/v/0.4.5) ·
  [License](https://github.com/evanw/glslx/blob/3876ed3c21ec16a1dc86adaf51c4f9c6789437db/LICENSE.md)

The tools run as independent executables. The benchmark incorporates no
upstream implementation code.

## Method

1. Discover versions and static vertex/fragment pairs from
   `data/minecraft/*.json`. Resolve version-specific imports through
   `mcglsl expand`, with exact pipeline and backend global defines.
   Use the desktop glslang OpenGL validation path through 26.2 and
   Vulkan 1.2 with automatic binding/location mapping for 26.3.
2. Use `glslangValidator -E` to evaluate conditionals and macros identically
   for every tool. Supply `VULKAN=120` explicitly for the Vulkan
   preprocessing call because glslang disallows combining `-E` with
   `-V`. Remove residual `#line` directives after evaluation. Retain
   `#version` and extensions. Require both the import-expanded original
   and shared preprocessed pair to compile and link.
3. Run all modes on those standalone stages. Minecraft mode names are
   assigned per stage. Metadata names and parsed external declarations
   are passed to `mcglsl --preserve` and Shader Minifier's
   `--no-renaming-list`. Mode details follow below. glslx requires its
   `export` marker on `main` and emits a JSON wrapper, so the adapter adds
   only that input annotation and extracts the output GLSL unchanged.
   The separate ESSL 100 control demonstrates the adapter on glslx's
   native dialect. Its totals are separate from Minecraft.
4. Require glslang linking under the original context settings and
   compare each stage's declared interface (names, types, qualifiers,
   layout, block members, and order) with the baseline. Declaration
   grouping can vary. The check includes inactive symbols that runtime
   reflection can omit. Require identical normalized ASTs for the
   lossless MC-GLSL mode and glslx's rewrite-disabled control. Record
   diagnostics separately for every failed pair.
5. Measure each emitted file using `mcglsl size`. It calls libdeflate
   **1.26** through libdeflater **1.26.1**, raw DEFLATE API, level **12**.
   Sum individual sizes. A context contributes to size comparisons only
   when both stages link and pass the applicable interface/AST checks.
   The matched columns compare each tool with MC-GLSL Aggressive on
   the exact same passing pairs.

| Mode | Settings and interpretation |
| --- | --- |
| MC-GLSL Minified | Syntax-preserving printer with normalized AST verification |
| MC-GLSL Conservative | Minification and private name shortening |
| MC-GLSL Balanced | Conservative plus broader renaming and structural rewrites |
| MC-GLSL Aggressive | Balanced plus additional optimization, with stage interfaces pinned |
| Shader Minifier, no rename | `--format text --preserve-externals --no-renaming`. Still optimizes |
| Shader Minifier | `--format text --preserve-externals --no-renaming-list …`. Optimizes and renames private identifiers |
| glslx, no rewrite | `--disable-rewriting --keep-symbols --renaming=none` |
| glslx | Default rewriting, `--renaming=none` to preserve varyings |

On the control, glslx `--renaming=internal-only` renamed a varying
differently in the vertex and fragment shaders. Both recorded glslx
modes disable renaming to enforce the common interface policy.
Shader Minifier's no-rename mode has no structurally lossless guarantee.

Repeated source assets can contribute more than once because one stage
may participate in several pairs or compile with several define sets.
Totals describe preprocessed programs weighted by static context, so
they cannot be compared directly with pack-file totals in
`docs/SIZE_HISTORY.md`. Shared include code is repeated across stages
and may become unused after specialization. The benchmark covers the
selected static backend for each version and its pipeline defines.
It leaves device-conditional globals, alternate backends, unreferenced
stages, and in-game rendering for separate checks. Compilation and
interface checks establish acceptance. Numerical equivalence and
shader runtime performance remain unmeasured for cross-tool outputs.

Per-stage tool timings include process launch and omit linking and
compression. Identical jobs are memoized and reuse one timing sample.
The wall time depends on parallelism and should not be used to compare
compiler performance.
