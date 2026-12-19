# MC-GLSL

> [!WARNING]
> This project has been developed by AI agents, I ([Misieur](https://github.com/misieur)) started coding in Rust in January 2026 (as far as I know), and I do know how to code in Rust; however, almost all of the code in this project has not been manually reviewed by a human. This project is for [PackOBF](https://github.com/PackOBF/PackOBF), I am confident that this isn't a big issue as nowadays AI Agents are able to write high quality code that have very few bugs. In scenarios that let AI agents verify, and test each changes against real vanilla (and custom) assets and with the help of the Rust's type system, the code can actually be safe to use. Beginning after this notice, all of the code in this repository were written by AI.

---

> **AI development disclosure.** AI coding agents built MC-GLSL under Misieur’s direction, following the project requirements in `AGENTS.md` and using the existing vanilla shader corpus and resource-pack launcher. They studied general-purpose GLSL tools and the GLSL specification, then wrote a Rust parser and printer that retain Minecraft’s imports and conditional branches. They kept semantic validation opt-in and minification specific to printing the existing AST. For obfuscation, they developed separate AST transformations to reduce source and raw DEFLATE size with shader behavior, numerical accuracy, and runtime performance as constraints. [Project brief](AGENTS.md) · [Research notes](docs/RESEARCH.md)
>
> The agents inspected generated shaders, checked AST round trips and idempotence across the vanilla corpus, and tested transformed shaders with glslang, isolated Minecraft clients, and a GPU comparison harness. They measured source and raw DEFLATE sizes per shader and benchmarked output against other GLSL tools. In-game testing covered selected scenes and compilation variants, and the GPU comparison harness tested OpenGL contexts. [Test results](#test-infrastructure-and-recorded-results) · [Known limitations](docs/LIMITATIONS.md)

MC-GLSL is a Rust parser, printer, minifier, and obfuscator for Minecraft Java Edition resource-pack shaders. It handles core shaders, post-processing stages, and shared includes. The `mcglsl` library exposes the AST and transformation APIs. The `mcglsl-cli` crate builds the `mcglsl` executable and runs corpus checks. [Library crate](crates/mcglsl/) · [CLI crate](crates/mcglsl-cli/)

Parsing checks syntax and retains imports and conditional branches. Pretty printing and lossless minification share the same AST printer. Obfuscation transforms the AST before printing it and prioritizes smaller source and raw DEFLATE sizes. Optional semantic validation runs only when requested.

## Build and test

Use Rust 1.88 or later. The workspace minimum matches the requirement of the locked `psm` and `ar_archive_writer` releases. The default CLI build also needs a C toolchain for bundled libdeflate. Parsing, printing, obfuscating, and optional validation run without Minecraft, Python, a GLSL compiler, or a GPU.

```sh
cargo build --locked --release -p mcglsl-cli
cargo test --locked --workspace
cargo test --locked --workspace --features mcglsl-cli/validation
cargo doc --locked --workspace --no-deps
cargo doc --locked --workspace --no-deps --features mcglsl-cli/validation
```

## CLI

Run from the repository root after building. `mcglsl <command> --help` prints command-specific usage.

```sh
mcglsl=./target/release/mcglsl
root=vanilla-shaders/vanilla/v1-21-4
shader="$root/shaders/core/entity.fsh"

"$mcglsl" parse "$shader" --mc-version 1.21.4 --json
"$mcglsl" parse "$shader" --ast
"$mcglsl" print "$shader" --style pretty -o out/entity.pretty.fsh
"$mcglsl" print "$shader" --style minified -o out/entity.compact.fsh
"$mcglsl" minify "$shader" -o out/entity.min.fsh
"$mcglsl" expand "$shader" --root "$root" --mc-version 1.21.4 \
  --define ALPHA_CUTOUT=0.1 -o out/entity.expanded.fsh

"$mcglsl" obfuscate "$root" --mc-version 1.21.4 --profile balanced \
  --transforms=-remove_braces --map out/entity-tree-map.json -o out/entity-tree
"$mcglsl" process-pack /path/to/pack out/minified-pack --mc-version 1.21.4
"$mcglsl" process-pack /path/to/pack out/obfuscated-pack --mc-version 1.21.4 \
  --obfuscate --profile conservative --map out/pack-map.json
"$mcglsl" export-metadata --check   # embedded pack metadata matches the corpus

cargo run --release -p mcglsl-cli --features validation -- \
  validate "$shader" --version 1.21.4 --json

"$mcglsl" corpus --out out/corpus --reports out/corpus-reports
"$mcglsl" report-diff reports/corpus.json out/corpus-reports/corpus.json
"$mcglsl" obf-experiment --base balanced --variant balanced:-remove_braces
"$mcglsl" size out/entity.pretty.fsh out/entity.min.fsh
"$mcglsl" spirv-sem original.spvasm variant.spvasm
```

`parse --json` emits diagnostics and `parse --ast` emits the normalized AST. Use them in separate calls for a JSON-only stream. `validate --version` checks matching registered contexts. Use `--context ID` to select one or `--pack DIR` to supply resource-pack overrides. `expand` emits development-time compiler input using version-specific import rules and the supplied defines. `spirv-sem` compares `spirv-dis --raw-id` listings and returns 0 for equal, 1 for different, or 2 for inconclusive.

A single-file `obfuscate` call under a `shaders/` tree analyzes the tree and emits only the requested file. Directory obfuscation emits shader files. `process-pack` copies the pack and treats its shaders as overrides over matching vanilla assets. It uses vanilla shaders for analysis and leaves them out of the output. Include files and potentially unsafe importers are copied byte for byte, and stage interfaces, macro names, and field names are preserved so untouched vanilla shaders can still use the overrides. The vanilla context comes from compact per-version metadata embedded in the binary, so `process-pack` runs offline without the corpus, the repository or a Minecraft installation. Use `--mc-version` to select the target explicitly, `--metadata FILE` to supply an export, or `--vanilla-dir` to analyze a version directory containing `shaders/` instead. Each file kept byte for byte is reported with its reason. [Pack processing and switches](docs/ARCHITECTURE.md#resource-pack-processing) · [Pack metadata](docs/PACK_METADATA.md)

Use `process-pack --assume-complete` for a pack without overlays when all cooperating stages and includes are supplied and deployed together. With `--obfuscate`, this enables coordinated rewrites that can change shared symbols. Use separate output directories and fresh paths for rename maps.

## Library

```rust
use mcglsl::resolve::{expand_imports, ExpandOptions, ImportStyle};
use mcglsl::{
    minify, normalize, obfuscate, obfuscate_group, parse, print, Externals, GroupFile,
    McVersion, MemoryResolver, ObfuscateOptions, ParseOptions, PrintStyle, Profile, ShaderGroup,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = "#version 150\nout vec4 color;\nvoid main(){float brightness=0.5;color=vec4(brightness);}";
    let opts = ParseOptions::for_path("example.fsh");
    let mut shader = parse(source, &opts)?;
    let pretty = print(&shader, PrintStyle::Pretty);
    let compact = minify(source, &opts)?;
    assert_eq!(normalize(&parse(&pretty, &opts)?), normalize(&parse(&compact, &opts)?));

    let options = ObfuscateOptions::for_profile(Profile::Conservative);
    let stats = obfuscate(&mut shader, &options).map_err(|diagnostic| diagnostic.to_string())?;
    assert!(stats.renamed_identifiers > 0);
    println!("{}", print(&shader, PrintStyle::Minified));

    let version = McVersion(vec![1, 21, 4]);
    let stage_id = "minecraft:shaders/core/demo.fsh";
    let include_id = "minecraft:shaders/include/demo.glsl";
    let stage = "#version 150\n#moj_import <demo.glsl>\nout vec4 color;\nvoid main(){color=vec4(brightness());}";
    let include = "float brightness(){return 0.5;}";
    let mut resolver = MemoryResolver::new();
    resolver.insert(include_id, include);
    let expand_options = ExpandOptions::for_style(ImportStyle::for_version(Some(&version)));
    let expanded = expand_imports(stage_id, stage, &resolver, &expand_options)?;
    assert_eq!(expanded.included, [include_id]);

    let mut group = ShaderGroup::new(
        vec![
            GroupFile { id: stage_id.into(), shader: parse(stage, &ParseOptions::for_path(stage_id))? },
            GroupFile { id: include_id.into(), shader: parse(include, &ParseOptions::for_path(include_id))? },
        ],
        Some(version),
    );
    let options = ObfuscateOptions::for_profile(Profile::Balanced);
    let stats = obfuscate_group(&mut group, &Externals::default(), &options);
    println!("{} identities renamed", stats.renamed_identifiers);
    for file in &group.files {
        println!("{}\n{}", file.id, print(&file.shader, PrintStyle::Minified));
    }
    Ok(())
}
```

Use `FsResolver::for_pack` for filesystem includes or implement `IncludeResolver` for custom lookup. Give `ShaderGroup` the parsed files under their resource IDs. Add known vertex/fragment pairs with `add_pairing` and supply engine- or caller-visible names through `Externals`. The optional `validation` feature exposes `validate`, `validate_stage`, and `validate_pipeline` for different levels of context. [Validation checks and limits](docs/ARCHITECTURE.md#validation-supported-checks-and-limitations)

## Profiles and preservation

| Profile | Renaming | Structural passes |
| --- | --- | --- |
| Conservative | Locals, parameters, and private globals, functions and macros outside shared include interfaces | None |
| Balanced (default) | Conservative plus eligible struct members and symbols shared through includes | Includes, declarations, braces, prototype parameters, and selected constructor, swizzle, and float initializer changes |
| Aggressive | Balanced plus eligible varyings across known linked stages | Additional inlining, dead-code removal, exact folding and compound assignments, among other guarded passes |

Both printer styles are designed to reparse to the same normalized AST and be idempotent. They retain conditional branches, import directives, and token boundaries such as the space in `a+ +b`. Source locations and macro-observable spellings are preserved when the relevant preprocessing context is known. Obfuscation keeps engine bindings such as entry points, uniforms, samplers, block members, and vertex attributes. Closed groups can coordinate eligible include and varying renames across known users. [Printer and symbol analysis](docs/ARCHITECTURE.md) · [Minecraft context](docs/MINECRAFT_CONTEXT.md) · [Known limitations](docs/LIMITATIONS.md)

For compressed comparisons, the default CLI uses libdeflate **1.26**, bundled by `libdeflater` **1.26.1**, at level **12** through `libdeflate_deflate_compress`. Reports sum individually compressed shader files. Library callers can supply a cost function to the obfuscator and the minified printer. [Size measurement](docs/ARCHITECTURE.md#size-measurement)

## Test infrastructure and recorded results

The lexer caps input at 4 MiB and 100,000 tokens. Import expansion and optional validation have separate work limits. Run `cargo test --release -p mcglsl --features validation --test robustness --test property` for boundary regressions and deterministic mutation tests. [Limits and extended mutation runs](docs/ARCHITECTURE.md#resource-limits-and-mutation-tests)

- **Corpus and compiler checks.** The Rust harness discovers versions and shader files, writes pretty, minified and obfuscated sources under the output directory, and records per-file and per-context results. With glslang and SPIRV-Tools available it also compiles and links reconstructed pairs and compares intermediate output. The recorded run parsed **1,006/1,006 files** across **11 versions**, matched the normalized AST and idempotence in both styles for **1,006/1,006**, and passed the minified compiler comparison in **1,243/1,243 contexts**. Each obfuscation profile reparsed and was idempotent on **1,006/1,006** files with **0** per-file size regressions against minified. Optional validation was disabled for this report. [Corpus report](reports/corpus.md)
- **Minecraft runtime.** The isolated client harness uses the existing resource-pack launcher and collects logs, shader path evidence, and optional world captures. Title-screen stage and include sets matched vanilla for the reported variants across all **11 versions**. The type-aware snapshots recorded **33** exact-byte title runs and **33** glowing world runs with applied packs and no new shader or reload diagnostics. The 1.21.1 baseline `Sampler2` warning remained. [Runtime tooling](tools/mc-runtime/README.md) · [Launcher guide](docs/TESTING_PACK.md) · [Runtime report](reports/runtime/summary.md) · [Partial-pack checks](reports/runtime/partial-packs.md) · [Runtime exceptions](reports/runtime/obfuscated-failures.md)
- **OpenGL GPU checks.** On the NVIDIA GeForce RTX 4070 with driver **620.73.04**, all four variants had bitwise-identical results in **1,024/1,024** tested contexts. The median recorded timing ratio was **1.0000×** and there were **0** confirmed slower contexts per variant. The run excluded the **219** Minecraft 26.3 contexts. [GPU tooling](tools/gpu-equiv/README.md) · [GPU report](reports/gpu-equiv/summary.md)
- **Cross-tool benchmark.** Shader Minifier linked **828** desktop GLSL pairs. On those matched pairs its default output saved **14,679 raw bytes** and **6,447 DEFLATE bytes** against MC-GLSL Aggressive. glslx linked **0** desktop pairs and its separate GLSL ES 100 control linked **1**. Expanded stages repeat include code and can appear in multiple program contexts. [Benchmark tooling](tools/bench/README.md) · [Typed benchmark report](reports/bench-typed/summary.md)
- **Targeted review.** Differential glslang tests, deliberately different SPIR-V controls, and handwritten GPU cases check the printer, optimizer and comparison harness. [Review tools](tools/review/) · [Review findings](docs/REVIEW.md) · [Review reports](reports/review/README.md)

| Recorded corpus output | Raw bytes | Raw DEFLATE bytes |
| --- | ---: | ---: |
| Original | 584,503 | 269,758 |
| Pretty | 563,178 | 258,809 |
| Minified | 486,194 | 239,497 |
| Conservative | 435,054 | 228,974 |
| Balanced | 389,310 | 215,728 |
| Aggressive | 327,282 | 198,193 |

The latest size-history comparison against the type-pass review snapshot saved **295 raw / 93 DEFLATE bytes** in Balanced and **288 raw / 79 DEFLATE bytes** in Aggressive. The compiler check covered **1,243** contexts for both steps, including **917** Aggressive contexts compared with `spirv-sem`. The runtime, GPU, and cross-tool reports describe their own recorded snapshots. Use `report-diff` to compare generated JSON reports and inspect per-file changes. [Size history](docs/SIZE_HISTORY.md)

## License and attribution

MC-GLSL’s original code and documentation are licensed under the **MIT License**. [License text](LICENSE.md)

The project implements its own Rust lexer, parser, AST, printer and obfuscator. glsl-lang, glsl, and Shader Minifier informed the design. The research notes record the inspected revisions and licenses. Shader Minifier (Apache-2.0) and glslx (MIT) also run as external benchmarks. The vanilla corpus contains Minecraft assets from Mojang's client distributions. [Research and upstream provenance](docs/RESEARCH.md) · [Benchmark provenance](tools/bench/README.md) · [Minecraft asset provenance](docs/MINECRAFT_CONTEXT.md#evidence-and-verification)

The core uses `stacker` and its `psm` dependency (MIT OR Apache-2.0). The CLI uses `serde_json` (MIT OR Apache-2.0) and optionally `libdeflater` and `libdeflate-sys` (Apache-2.0), which bundle libdeflate (MIT). [Dependency lockfile](Cargo.lock)
