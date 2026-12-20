# Pack metadata export

`mcglsl process-pack` treats a resource pack as an override layer on top of vanilla shaders. The vanilla files never reach the output, but they decide which pack files can be rewritten safely and which names new identifiers must avoid. The pack metadata export captures that information for each Minecraft version. The `mcglsl` library embeds the exports (default feature `embedded-metadata`), so `process-pack` runs without a Minecraft installation, a vanilla shader corpus, the repository's `data/` directory or a network connection.

The source-backed behaviour (`--vanilla-dir`) is the reference. For every rewrite the metadata path supports, it emits the same bytes. [Verification](#verification) lists the checks.

## Library API

`mcglsl::pack` (feature `pack`, enabled by `embedded-metadata`) holds the whole override pipeline, so tools other than the CLI make the same decisions:

```rust
use mcglsl::pack::{metadata, process_overrides, PackOptions, PackShader, Vanilla};

let shaders: Vec<PackShader> = files.iter().map(|(id, text)| PackShader::parse(id, text)).collect();
let (mut externals, _) = metadata::embedded_context();          // names the game looks up by string
// mcglsl::pack::add_json_strings(&pack_shader_json, &mut externals.names);
let mc = "1.21.4".parse().ok();
let result = process_overrides(&shaders, &Vanilla::embedded(mc.as_ref()), &externals,
    &PackOptions { minecraft: mc, obfuscate: Some(mcglsl::ObfuscateOptions::default()), ..Default::default() });
for file in &result.files { /* file.output: Some(new text) or None (keep bytes), file.kept: reasons */ }
```

`PackShader::parse` does not depend on the version, so a caller targeting several releases parses once and calls `process_overrides` per version. `Vanilla::Sources` takes parsed vanilla sources instead of metadata.

## Which commands need what

| Command | Vanilla context |
| --- | --- |
| `process-pack` (default) | Embedded export for the target version. Needs no files. |
| `process-pack --metadata FILE` | The given export file. |
| `process-pack --vanilla-dir DIR` | Parses the vanilla sources in `DIR` (`DIR/shaders/...`). |
| `process-pack --no-metadata` | None. Every file importing a vanilla resource is kept unchanged. |
| `expand`, `validate`, `corpus`, `obf-experiment`, `obfuscate` | Unchanged. They still read shader sources (`--root`, `--corpus`, the shader tree) and `data/minecraft` (`--data`). |

`process-pack` uses the embedded inventories for its other version data as well: version inference from `pack.mcmeta`, external names and, for `--assume-complete`, stage pairings. `--data DIR` substitutes a directory of `data/minecraft`-style inventories.

## How the CLI selects the source

1. `--vanilla-dir DIR` selects the source-backed path. It fails if `DIR/shaders` is missing.
2. `--no-metadata` disables vanilla context.
3. The target version comes from `--mc-version` or from a `pack.mcmeta` format that identifies exactly one embedded release. If neither gives a version, vanilla context is not used.
4. `--metadata FILE` loads that export. The CLI does not use an unreadable file, malformed JSON, a different `format`, an unsupported `schema_version`, or an export for a different Minecraft version.
5. Otherwise the CLI uses the export embedded for the version. A version without one, such as 1.21.3, falls back to no vanilla context.

The CLI reports every fallback in a `note:` line. The run continues, and files that would need the missing information are kept byte for byte. A `kept unchanged: <id>: <reason>` line on stderr names each pack shader copied unchanged, for example `unresolved import \`minecraft:fog.glsl\``, `imported by other shaders (shared include)`, or `imports … with preprocessing that cannot be modeled`.

Pack files always take priority. A pack file at the same resource ID replaces the vanilla summary. The import graph is rebuilt from the pack's parsed files and the remaining summaries on every run, so an override that changes its imports changes the closure of every unit that includes it.

## What the export contains

One JSON file per version, `crates/mcglsl/metadata/<version>.json`. Keys are sorted. Each top-level field and each file entry is on its own line, so diffs stay readable.

| Field | Meaning |
| --- | --- |
| `format` | `"mcglsl-pack-metadata"`. |
| `schema_version` | `1`. Readers reject other values. |
| `minecraft_version` | Version ID, such as `1.21.4` or `26.3`. |
| `pack_version` | Resource-pack format `{major, minor}`, from `data/minecraft/<version>.json`. Used for version inference. |
| `import_style` | `moj_import` (through 26.2) or `include` (26.3+). Informational, because the reader derives the rules from the version. |
| `sources` | FNV-1a 64 digests of the vanilla `shaders/` files (shader and JSON) and of the inventory used. They identify the inputs. |
| `observes_source_location` | Some vanilla file mentions `__LINE__` or `__FILE__`. When true, the source path marks every vanilla file as line-sensitive, and stubs copy that. |
| `names` | Sorted string table. Every identifier list below holds indices into it. |
| `externals` | `names`, `varyings`, `fragment_outputs`, and `defines` that Minecraft looks up by string, from the inventory. The CLI unions them over all embedded versions, like `--data data/minecraft`. |
| `preserved_names` | Identifier-like strings from vanilla JSON under `shaders/`, plus tokens of any vanilla file that failed to parse. They are never renamed. |
| `pairings` | `[vertex, fragment]` stage paths linked by the inventory's programs. |
| `files` | Pack-relative path (`shaders/...`) to a file summary. |

A file summary has these fields. Empty fields are omitted.

| Field | Meaning |
| --- | --- |
| `version` | First top-level `#version` operands, such as `150` or `330 core`. |
| `imports` | Literal import directives in source order across all preprocessor branches, as written, for example `moj_import <minecraft:fog.glsl>` or `include "x.glsl"`. Raw operands are kept because quoted imports resolve relative to the root stage, and nested quoted prefixes accumulate. The reader resolves them with the version's rules. |
| `import_tokens` | Directive kinds of imports with unknown targets: macro operands, or imports inside branches the parser kept as raw tokens. A unit containing such a file is incomplete. |
| `macros` | Names of macros the file defines in any branch. The reader uses them to protect macro arguments and macro-adjacent grouping in importers. |
| `identifiers` | Spellings of the file's local and global symbols that the obfuscator could generate. New names must avoid them, while pack symbols with the same spelling stay renameable. |
| `observes_source_location` | The file mentions `__LINE__` or `__FILE__`. |
| `opaque` | Reasons its preprocessing cannot be modeled: `stringify-or-paste` (`#` or `##` in a macro body), `macro-form-import`, `directive-in-comment`, `byte-order-mark`. Importers are kept unchanged. |
| `used_by` | Stages whose translation unit includes the file under this version's rules (the reverse direction, transitive). |
| `status: "unparsed"`, `error` | The parser rejected the file. It cannot satisfy imports, so importers are kept unchanged with a note. |

The export excludes shader source, function bodies, expressions, macro bodies and serialized ASTs.

### How a summary is used

The reader turns each summary into a *stub*: a GLSL file containing only the `#version` line, the import directives, a placeholder `#moj_import`/`#include` for each `import_tokens` kind, and an empty `#define` for each macro. Stubs enter the shader group where the vanilla sources would. The existing import resolution, translation-unit closure, shared-include detection and macro protection then run unchanged. Three facts are applied outside the stubs. The line-sensitivity flag is set on each stub. The opaque reasons come from the summary rather than the stub's text. The symbol spellings go into `Externals::reserved`, which keeps them away from newly generated names. The source-backed path reserves the same set, computed with `metadata::identifiers` from the vanilla sources. Each stub's own spellings also form part of the foreign spellings of any open pack stage that imports it (see *Resource-pack processing* in [ARCHITECTURE.md](ARCHITECTURE.md)).

In `process-pack`, vanilla files themselves are never renamed or rewritten. Pack stages that import them change only their private symbols. Vanilla content can affect pack output in only six ways: unit completeness, shared-include status, macro-argument protection, line sensitivity, reserved spellings and the foreign spellings of open stages. The summary records each one. The comparison tests check each one.

## Regenerating

```sh
cargo build --release
./target/release/mcglsl export-metadata              # all versions in vanilla-shaders/vanilla
./target/release/mcglsl export-metadata --check      # exit 1 if any export is stale
./target/release/mcglsl export-metadata --only 1.21.4 --corpus DIR --data DIR --out DIR
cargo build --release                                # embed the new exports
```

The command discovers each `vanilla-shaders/vanilla/v*/` directory that contains `shaders/` and needs the matching `data/minecraft/<version>.json`. It skips versions without an inventory and reports them. It reads the corpus without modifying it, uses the same loader as `--vanilla-dir`, checks that each export round-trips through the reader, and prints raw and libdeflate level-12 raw DEFLATE sizes. Output is deterministic. `crates/mcglsl/build.rs` embeds every `crates/mcglsl/metadata/*.json` in the library when the default `embedded-metadata` feature is on, and `tests/pack_metadata.rs::exports_are_current` fails when the exports lag behind the corpus or inventories.

To add a version, run `vanilla-shaders/download_shaders.py`, extract its inventory into `data/minecraft/`, run `export-metadata`, and rebuild.

## Sizes

These are the exports generated from the current corpus. Raw DEFLATE uses libdeflate 1.26 (`libdeflater` 1.26.1) at level 12 on each file.

| Version | Files summarized | Raw bytes | Raw DEFLATE bytes |
| --- | ---: | ---: | ---: |
| 1.21.1 | 129 | 32,500 | 4,069 |
| 1.21.2 | 84 | 18,767 | 3,339 |
| 1.21.4 | 84 | 18,767 | 3,338 |
| 1.21.5 | 86 | 18,819 | 3,276 |
| 1.21.6 | 94 | 30,337 | 4,073 |
| 1.21.7 | 94 | 30,337 | 4,077 |
| 1.21.9 | 85 | 28,700 | 3,973 |
| 1.21.11 | 93 | 31,797 | 4,553 |
| 26.1 | 88 | 30,114 | 4,492 |
| 26.2 | 80 | 27,110 | 4,417 |
| 26.3 | 89 | 34,688 | 5,680 |
| 26.4 | 93 | 37,110 | 6,144 |
| 26.4.1 | 93 | 37,112 | 6,142 |
| **Total** | 1,192 | **376,158** | **57,573** |

In 26.3, the file summaries take about 24 KB of the 34.7 KB. Most of that is symbol-spelling indices and import lists. The string table takes 6.5 KB and the pairings 2.8 KB. The current corpus contains no unparsed or opaque vanilla files and no vanilla stage imported by another stage. Synthetic tests cover those cases.

## Verification

`crates/mcglsl-cli/tests/pack_metadata.rs` runs both paths through the built binary and compares every output byte and every `kept unchanged` reason. The tests cover four modes: minified, pretty, Balanced obfuscation and Aggressive obfuscation.

- **All versions:** each vanilla shader file as a one-file pack, each include together with its first `used_by` stage, and the whole version as one pack with the version inferred from `pack.mcmeta`. This gives 4,376 runs per path, all identical. With `Externals::reserved` disabled, 383 runs diverge, so the check is sensitive to the spellings.
- **`#include` path (26.3):** a `fog.glsl` override stays byte for byte because vanilla stages import it. The `clouds.fsh` stage alone is rewritten, with no kept reason.
- **Imported macros:** synthetic exports for 1.21.4 (`#moj_import`) and 26.3 (`#include`). An importer of an `__LINE__` macro is rewritten with the macro call on its original line. An importer of a stringifying include is kept, with the reason given. An importer of a plain function-like macro is rewritten with the macro argument protected.
- **Changed imports:** a pack `fog.glsl` that adds an import of a pack include with `#x` makes the pack stage importing `fog.glsl` stay unchanged on both paths.
- **Imported stages and nested imports:** a vanilla stage imported by another stage through a quoted import. Overriding it keeps it unchanged. Nested quoted imports accumulate the directory prefix, and a repeated import resolves the same way on both paths.
- **Missing or incompatible metadata:** no embedded export (1.21.3), an export for another version, `schema_version` 99, malformed JSON, and `--no-metadata`. Each prints its reason and keeps the importer unchanged. A stage without imports is still rewritten.
- **Offline:** a run from a temporary directory outside the checkout, with no `--vanilla-dir`, `--data` or `--mc-version`, rewrites a stage importing `minecraft:fog.glsl` and matches the source-backed bytes.
- **Inventories:** the embedded external names equal `obf::load_externals(data/minecraft)` (unit test).
- `tests/partial_pack.rs` now uses the embedded metadata by default. It still links every affected vanilla context with glslang for its five partial-pack cases.

A manual check ran a copy of the release binary under `bwrap --unshare-all` with only `/usr` and a scratch directory mounted, so `/home`, the repository and the network were absent. It inferred 1.21.11 from `pack_format: 75`, rewrote `entity.vsh` (1,462 → 1,332 bytes) and `rendertype_clouds.vsh` (2,385 → 1,688 bytes), and produced files identical to `--vanilla-dir vanilla-shaders/vanilla/v1-21-11`.

## Known differences and gaps

- `--name-order text-frequency` (opt-in) orders names by letter frequency over every file in the group, including vanilla sources. Stubs do not reproduce those letters, so names can differ from the source-backed output. Names remain safe, and `process-pack` prints a note. In a 1.21.4 test with only the post shaders, 14 files differed with the same total size.
- The export reserves only symbol spellings. Other spellings in vanilla files, such as fields, swizzles and layout names, matter only to macro renaming, which `process-pack` disables.
- Like `--vanilla-dir`, the metadata describes the bundled vanilla assets. Other enabled packs, server packs and overlays can supply different files. A pack that declares overlays keeps every importing stage unchanged.
- Runtime confirmation in Minecraft rests on the byte-identical outputs. The partial-pack in-game runs in `reports/runtime/partial-packs.md` used the source-backed path. No separate in-game run used metadata-produced packs.
