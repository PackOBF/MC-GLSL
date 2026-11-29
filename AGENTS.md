# Minecraft GLSL Parser, Validator, Minifier and Obfuscator

## 1. Objective

Develop a production-quality Rust crate for processing Minecraft Java Edition GLSL shaders.

The crate must provide the following capabilities:

- **Parsing:** Parse GLSL into a usable AST and detect lexical and syntactic errors. Parsing must not require semantic validation or shader compilation.
- **Optional validation:** Provide a separate, opt-in validation feature that operates on an already parsed shader and reports additional errors where supported.
- **Printing:** Serialize a parsed shader as valid GLSL in either human-readable pretty-printed form or compact minified form, without changing its normalized AST.
- **Minification:** Simply print the existing AST in minified form. This is not a separate AST transformation or source-text rewriting pass. Preserve shader behaviour, the normalized AST and preprocessing semantics.
- **Obfuscation:** Produce the smallest practical GLSL source that behaves identically, prioritizing raw source bytes and raw DEFLATE-compressed bytes over unreadability. Make the result harder to understand as a secondary goal. Transform the AST, then serialize it using the same minified printer. AST-changing transformations are allowed only if they preserve behaviour, accuracy and runtime performance.

The final product must be a reusable Rust library with a CLI for testing and standalone usage. It must not require Minecraft or Python for its normal operation.

Do not unnecessarily reinvent existing GLSL tooling. You are encouraged to study, reuse, extend or fork existing projects when appropriate.

Correctness, compatibility, unchanged numerical accuracy and no shader runtime performance regressions are hard constraints. Within those constraints, minimize GLSL source size and raw DEFLATE-compressed size, then improve obfuscation quality and maintainability.

## 2. Existing repository

The repository already contains the following infrastructure:

```text
.
├── docs/
│   └── TESTING_PACK.md
├── mc-test-resource-pack/
│   └── script.py
├── vanilla-shaders/
│   ├── download_shaders.py
│   └── vanilla/
│       ├── v1-21-1/
│       ├── v1-21-2/
│       ├── v1-21-4/
│       ├── v1-21-5/
│       ├── v1-21-6/
│       ├── v1-21-7/
│       ├── v1-21-9/
│       ├── v1-21-11/
│       ├── v26-1/
│       ├── v26-2/
│       └── v26-3/
└── tree.txt
```

Each version contains a `shaders/` directory with some combination of:

- `core/`
- `include/`
- `post/`
- `program/`

The corpus contains vertex shaders (`.vsh`), fragment shaders (`.fsh`), shared GLSL includes (`.glsl`) and JSON configuration files.

### Minecraft testing tool

`mc-test-resource-pack/script.py` is an existing tool capable of launching Minecraft with a specified resource pack and retrieving its logs.

Read `docs/TESTING_PACK.md` and inspect the implementation of `mc-test-resource-pack/script.py` before using it.

Use this existing infrastructure extensively to verify generated shaders against real Minecraft clients.

Do not replace or rewrite it unnecessarily. Extend it only if a concrete limitation prevents adequate testing.

### Vanilla shader corpus

`vanilla-shaders/download_shaders.py` downloads vanilla Minecraft shaders.

The downloaded shaders are available under `vanilla-shaders/vanilla/`.

Use every available version as a testing corpus. Discover versions and shader files dynamically rather than hardcoding the current directory contents.

Additional versions may be downloaded when necessary.

Never modify the original vanilla shader files. Generate transformed shaders and test resource packs in separate directories.

## 3. Research existing implementations

Before choosing the architecture, investigate general-purpose GLSL libraries, parsers, compilers and minifiers. Do not use existing Minecraft-specific shader-processing implementations as references or fork candidates; implement Minecraft-specific support using the supplied corpus, testing infrastructure and the game’s actual behaviour.

The following repositories are particularly relevant.

### Rust GLSL parsers

**glsl-lang**

https://github.com/alixinne/glsl-lang

Investigate its:

- GLSL grammar
- Lexer and tokenizer
- Abstract syntax tree
- Preprocessor
- Code generation
- AST traversal and transformation APIs
- Error reporting

This is a strong candidate for the foundation of the project. Determine whether its preprocessing and AST representations are sufficient for Minecraft shaders and source-preserving transformations.

**glsl**

https://github.com/phaazon/glsl

Evaluate it as an alternative GLSL parser and AST implementation.

### GLSL minification and obfuscation

**Shader Minifier**

https://github.com/laurentlb/shader-minifier

Study its:

- Identifier renaming
- Scope analysis
- Function overloading
- External symbol preservation
- Compact code generation
- Numeric literal shortening
- Parenthesis elimination
- Expression transformations
- Cross-file symbol handling
- Identifier name allocation

Use it as a reference implementation and, where compatible, as a benchmark for output quality.

**glslx**

https://github.com/evanw/glslx

Study its parser, type system, semantic analysis, symbol resolution, transformations and minification algorithms.

### GLSL compilers and validation

**Khronos glslang**

https://github.com/KhronosGroup/glslang

Investigate its test corpus and use it for independent development-time compiler checks where appropriate. It may also serve as an optional validation backend, but must not be required for parsing, minification or obfuscation.

https://github.com/KhronosGroup/glslang/tree/main/Test

**Rust glslang bindings**

https://docs.rs/glslang/latest/glslang/

**Shaderc**

https://github.com/google/shaderc

Evaluate its usefulness as an optional development-time compiler or validation backend for versions using SPIR-V-oriented shader compilation. Do not make it a required dependency of the core parsing or transformation APIs.

Do not assume that GLSL-to-SPIR-V validation is equivalent to validation against Minecraft's OpenGL shader environment.

**GLSL specification**

https://registry.khronos.org/OpenGL/index_gl.php

Use the official specifications to resolve ambiguities regarding language grammar, preprocessing, scoping, operator precedence, reserved identifiers, types and compilation behaviour.

### Research requirements

You may clone these repositories locally, study their implementations, use them as dependencies, vendor relevant components or fork a suitable project.

You are not required to use all of them.

Before reusing code:

- Inspect its license.
- Verify license compatibility.
- Preserve required attribution.
- Record the upstream repository and commit.
- Explain why the selected implementation is suitable.
- Prefer maintained dependencies over unnecessary forks.
- Avoid importing an entire application when only a small component is needed.

The final architecture must be based on actual investigation rather than assumptions about what these repositories support.

## 4. Minecraft compatibility

The target is vanilla Minecraft Java Edition resource-pack shaders, including core shaders, post-processing shaders and shared include files.

Iris and OptiFine shader packs are not initial targets.

Minecraft GLSL is not necessarily identical to standard standalone GLSL. The implementation must account for version-specific differences.

Investigate and correctly handle:

- `#moj_import`
- Standard `#include` where applicable
- Namespaced resource locations
- Relative and absolute include resolution
- Nested and repeated imports
- Minecraft-specific preprocessing
- GLSL version declarations
- Conditional compilation
- Function-like and object-like macros
- Minecraft-injected preprocessor definitions
- Shared include files
- Shader program configurations
- Uniforms and uniform blocks
- Samplers
- Vertex attributes
- Cross-stage inputs and outputs
- Version-specific shader pipeline behaviour
- Different shader compilation backends where applicable

Do not assume that all Minecraft versions use the same preprocessing or rendering pipeline.

When necessary, inspect the relevant Minecraft implementation to determine the exact behaviour.

A shader include file is not necessarily a valid standalone translation unit. Parse it as a fragment or in the context of the shaders that import it; apply optional validation in the appropriate compilation context.

A shader may also be compiled multiple times with different definitions. Account for these compilation variants rather than testing only one arbitrarily selected configuration.

Check whether the existing vanilla corpus contains all the metadata necessary to reconstruct these contexts. If it does not, retrieve or extract the missing metadata without corrupting the original corpus.

## 5. Parser and validation

Provide a reliable GLSL parsing API that checks lexical and syntactic correctness, including preprocessing syntax where applicable, without requiring full semantic validity. A syntactically valid shader must be parseable even if a compiler would reject it for semantic reasons. Context-sensitive disambiguation required by the GLSL grammar is part of parsing, not a full semantic validation pass.

The parser should support all GLSL constructs encountered in supported Minecraft versions, not merely the constructs present in a small subset of vanilla shaders.

Where practical, retain both:

- A source-preserving token or concrete syntax representation.
- An abstract syntax tree suitable for structural comparison, analysis and transformation.

Provide structured diagnostics containing:

- Severity
- Error category
- Human-readable message
- File path
- Line and column
- Source span
- Related diagnostics where relevant
- Include or macro expansion context where applicable

Distinguish between lexical, syntactic, preprocessing, semantic, linking and Minecraft-specific compatibility errors.

A successful parse must not be presented as proof of semantic validity.

Build a corpus of syntactically malformed shaders to test parser diagnostic accuracy, and syntactically valid but semantically invalid shaders to demonstrate that parsing and validation are independent.

### Optional post-parse validation

Expose validation as a separate API operating on the parsed AST and its context. Provide it behind an opt-in Cargo feature (for example, `validation`); the core crate must compile and operate without this feature. Even when enabled, validation must only run when explicitly requested by the caller.

Implement useful semantic and context-dependent diagnostics where supported, such as undeclared identifiers, type mismatches or incompatible shader interfaces. Full compiler-equivalent error detection is not required. Document supported checks and limitations.

Do not automatically validate as part of parsing, minification or obfuscation, and do not require a compiler, a GPU or a Minecraft installation for those operations. Internal symbol analysis and conservative transformation safety checks are not the same as optional shader validation.

Independent compiler and Minecraft runtime tests remain development-time checks, regardless of whether the public validation feature is enabled.

## 6. AST printing and lossless minification

Implement a GLSL printer that accepts a parsed shader and supports two output styles: pretty and minified. Expose both through the public library API, for example `print(&shader, PrintStyle::Pretty)` and `print(&shader, PrintStyle::Minified)`. These names are illustrative, not a required signature. Printing must not run optional validation or modify the parsed shader; both styles must reparse to the same normalized AST under the same compilation context. Pretty printing should produce readable, consistently indented GLSL with correct precedence and directive placement. Minification is exclusively the minified output style of this AST printer, not a separate transformation pass. Use a shared AST emitter for both styles; any retained source tokens or directive nodes are part of the parsed representation, not a substitute for emitting the AST.

Its fundamental invariant is:

```rust
normalize(parse(original))
    == normalize(parse(minified))
```

Normalization may remove source positions, spans and other explicitly identified non-semantic metadata.

It must not remove meaningful AST distinctions merely to make tests pass.

The comparison must use the same Minecraft version, shader stage, include environment and preprocessor definitions.

Also require:

```rust
minify(minify(original)) == minify(original)
```

Both print styles must be deterministic and idempotent: printing, reparsing and printing again in the same style must yield the same output.

Minification should remove as much unnecessary source text as possible without violating structural equivalence, preprocessing semantics or shader behaviour. This is a safe, syntax-preserving operation, not an optimization pass. It must not require the optional validation feature or a semantically valid shader.

Investigate:

- Comment removal
- Whitespace removal
- Unnecessary line breaks
- Token separator minimization
- Numeric literal shortening when structurally equivalent
- Redundant parentheses when structurally equivalent
- Compact directive formatting
- Any other representation changes proven to preserve the normalized parse result

Do not confuse minification with semantic optimization.

For example, constant folding, dead-code elimination, declaration reordering and expression rewriting may preserve behaviour while changing the AST. Such transformations must not silently occur in lossless minification mode.

### Token boundaries

Handle token concatenation correctly.

For example:

```glsl
float result = a + +b;
```

May become:

```glsl
float result=a+ +b;
```

But must not become:

```glsl
float result=a++b;
```

Test ambiguous boundaries involving operators, identifiers, numeric literals, comments and preprocessing tokens.

Avoid simplistic regex-based minification.

### Preprocessing

Preserve all relevant preprocessor branches, not just the currently active branch.

Handle macro replacement rules, line continuations, directive boundaries and comments correctly.

Consider the observable effects of:

- `__LINE__`
- `__FILE__`
- `#line`
- Macro stringification or token concatenation where supported

Removing whitespace or newlines can change preprocessing behaviour even if one parsed AST remains identical.

Verify preprocessing equivalence across known compilation variants.

For constructs whose equivalence cannot be established, preserve the original representation conservatively or return an explicit diagnostic.

Do not flatten imports or discard conditional branches merely to simplify implementation.

## 7. Obfuscation

Implement obfuscation as a separate transformation mode.

Its primary purpose is to produce the smallest practical shader source, both in raw bytes and after raw DEFLATE compression with libdeflate, while preserving its behaviour and Minecraft compatibility. Making the result harder to read is secondary to size reduction; do not add code solely to increase obfuscation.

Obfuscation operates on the parsed AST and produces a transformed AST. Emit its final source using the same minified AST printer described above; do not implement a separate obfuscated source emitter or textual rewriting pipeline. It may apply semantics-preserving, size-reducing optimizations in addition to identifier renaming. No transformation may reduce numerical accuracy, change observable behaviour or degrade shader runtime performance.

Obfuscation must not require the optional validation feature. Perform whatever internal symbol, scope and type analysis is necessary for safe transformations, and skip transformations whose prerequisites cannot be established. Do not claim a global minimum source size; seek the smallest output attainable through reliable algorithms.

### Identifier renaming

Implement scope-aware identifier renaming based on actual declarations and references.

Investigate support for:

- Local variables
- Function parameters
- Private global variables
- User-defined functions
- Function overloads
- Structures and structure members
- Nested scopes
- Shadowed identifiers
- Shared include symbols
- Macro identifiers
- Cross-stage interfaces when safely coordinated

Renaming must preserve symbol resolution.

Do not perform blind textual replacement.

Prevent naming collisions with other symbols, GLSL built-ins, reserved identifiers and externally visible names.

### External interfaces

By default, preserve all names that Minecraft, the graphics API or other shaders may reference externally.

This includes:

- `main`
- GLSL built-ins
- Reserved identifiers
- Uniforms
- Uniform blocks and externally referenced members
- Samplers
- Vertex attributes
- Shader stage inputs and outputs
- Externally referenced functions and macros
- Identifiers referenced by JSON configuration files or Minecraft itself

Only rename these when all affected references can be identified and safely updated, and when the relevant Minecraft version permits it.

If a symbol cannot be classified reliably, preserve it rather than risking shader breakage.

### Advanced obfuscation

Once identifier renaming is reliable, investigate additional techniques:

- Shortest legal identifier allocation, weighted by reference frequency where useful
- Safe identifier reuse across independent scopes
- Declaration merging and rearrangement where valid and size-reducing
- Equivalent expression and control-flow simplifications
- Constant folding and literal shortening only when GLSL semantics and numerical accuracy are preserved
- Removal of unused code only when it has no observable effects or interface impact
- Function inlining or extraction only when it reduces total source size without runtime regression
- Other proven size-reduction techniques from general-purpose GLSL tooling

Use a byte-cost model that accounts for the complete emitted shader, including token separators and precedence. Measure the actual raw and libdeflate raw DEFLATE-compressed byte counts of emitted candidates in development tests. Prefer candidates that reduce both sizes; do not accept regressions in either metric merely to improve the other. Evaluate cooperating transformations together when necessary. Retain a known-safe smaller candidate if a proposed transformation does not improve size. Keep AST-changing transformations optional or individually configurable.

Do not introduce junk code, opaque predicates, unnecessary arithmetic, additional branches or expensive operations solely to make shaders harder to understand. Do not introduce undefined behaviour, alter floating-point evaluation, precision, types, side effects, evaluation order where observable, or externally visible interfaces. Never accept a size reduction at the expense of shader accuracy or runtime performance.

Treat floating-point reassociation, approximate math, precision lowering and algebraic identities involving NaNs, infinities or signed zero conservatively. Reject or skip transformations if equivalence or the absence of a performance regression cannot be justified. Use targeted runtime performance tests and compiled-code inspection where feasible; do not rely on source size or successful compilation as a proxy for runtime performance.

Do not claim that source obfuscation makes shaders impossible to reverse engineer.

### Configuration

Consider configurable obfuscation profiles such as:

- Conservative: lossless minification and safe private identifier renaming.
- Balanced: broader safe renaming and size-reducing transformations.
- Aggressive: additional proven size-reducing structural transformations, subject to the same correctness, precision and runtime constraints.

Default to deterministic, size-focused output. If randomized naming is offered, make it opt-in, reproducible through a seed and secondary to the size objective. Never use longer names merely to increase unreadability.

Support an optional symbol mapping for debugging.

For renaming-only transformations, verify structural equivalence after canonicalizing resolved internal symbol identities while preserving external interfaces.

For transformations that change program structure, use independent development-time compiler checks, behavioural tests and, where appropriate, runtime performance and numerical-equivalence tests. Do not assume syntax or compiler acceptance alone establishes equivalence.

## 8. Library design

The project must primarily be a reusable Rust crate, not merely a CLI wrapper around another executable.

Expose an ergonomic public API for:

- Parsing shader sources.
- Optionally validating already parsed shaders through an independent, opt-in Cargo feature.
- Resolving shader includes.
- Providing Minecraft version and shader stage information.
- Printing an already parsed shader in either pretty or minified style, including after obfuscation.
- Minifying individual shaders as a convenience API over the minified printer.
- Obfuscating an existing AST, either in place or by returning a transformed AST; use the common minified printer to produce the resulting shader source.
- Processing groups of related shaders.
- Returning diagnostics.
- Configuring transformations.
- Retrieving transformation statistics.

Support both standalone source strings and filesystem/resource-pack contexts.

Allow callers to supply their own include resolver where appropriate.

Keep the library independent of the Minecraft launcher, Python testing scripts and AI-specific tooling.

Prefer safe Rust, clear error handling and well-documented APIs.

Avoid unnecessary dependencies, allocations, complexity and abstraction.

You may decide the crate name, internal architecture, dependency choices and module structure based on your research. Document these decisions.

## 9. Command-line interface

Provide a practical CLI for using and testing the library.

It should support operations equivalent to:

```text
<cli> parse <shader>
<cli> validate <shader>
<cli> minify <shader>
<cli> obfuscate <shader>
<cli> process-pack <resource-pack>
```

Support Minecraft version selection, input and output paths, transformation options, include resolution and machine-readable diagnostics.

The exact CLI syntax is left to your discretion. Also expose pretty printing (for example, `print --style pretty`) and minified printing. Keep `parse`, printing, `minify` and `obfuscate` independent of the optional validation feature. Expose `validate` when validation is enabled, or provide a clear feature-disabled diagnostic.

Never overwrite input files by default.

Provide a way to batch-process the entire vanilla shader corpus.

Generated shader files must be directly accessible so their quality can be inspected manually and by the AI agent.

## 10. Automated testing infrastructure

Build a reproducible testing framework around the existing repository.

### Corpus tests

For every available Minecraft version:

1. Discover all shader files and relevant metadata.
2. Determine valid shader compilation contexts.
3. Parse the original shaders.
4. If the optional validation feature is enabled, validate the parsed original shaders and record results separately.
5. Generate pretty-printed and minified shaders from the parsed originals; verify that the pretty output also reparses to the same normalized AST and is idempotent.
6. Parse the minified shaders.
7. Compare normalized ASTs and relevant preprocessing results.
8. Test minification idempotence.
9. Generate obfuscated shaders.
10. Parse obfuscated shaders and, if the optional validation feature is enabled, validate the parsed results separately.
11. Verify symbol bindings, external interfaces and the safety of any AST-changing transformations.
12. Collect raw source size, libdeflate raw DEFLATE-compressed size, transformation performance and, where feasible, shader runtime performance statistics. Compare the minified baseline against the obfuscated output and compare optimization changes against the previous implementation.

Do not report unsupported, untested or skipped shaders as passing.

Every discovered failure should produce actionable diagnostics.

### Independent compiler tests

Where possible, check original and transformed shaders using an independent GLSL compiler in the development test harness, not as a required part of the library operations.

Use version-appropriate compilation settings.

Test cross-stage linking where applicable.

Distinguish between a shader that is invalid, a compiler configuration mismatch and an unsupported validation environment.

### Minecraft runtime tests

Use `mc-test-resource-pack/script.py` according to `docs/TESTING_PACK.md`.

For each available Minecraft version, generate separate resource packs containing:

- Original vanilla shaders, as a baseline.
- Minified vanilla shaders.
- Obfuscated vanilla shaders.

Construct valid version-specific resource packs, including the necessary `pack.mcmeta`, resource namespace, directory structure and associated metadata.

Launch the matching Minecraft version with each generated resource pack.

Retrieve and analyze its logs for:

- GLSL compilation errors
- Shader linking errors
- Preprocessing errors
- Missing imports
- Invalid uniforms
- Invalid shader interfaces
- Shader loading failures
- Resource reload failures
- Rendering pipeline errors
- Resource-pack rejection or fallback
- Unexpected crashes

Compare transformed runs against the original baseline.

Do not assume that a successful Minecraft launch or process exit means every shader was compiled.

Investigate which shaders and pipelines are actually exercised by the testing tool.

If possible, improve coverage through appropriate test scenes, rendering triggers or additional development tooling.

Where feasible, implement deterministic screenshot comparisons between the original, minified and obfuscated versions.

If complete rendering coverage cannot be established, document the limitation explicitly.

Use isolated Minecraft instances and bounded execution times. Do not modify the user's primary Minecraft installation.

## 11. Inspect and improve generated output

This is a critical part of the project.

Do not stop development simply because the parser accepts the vanilla corpus or Minecraft launches successfully.

You must actively inspect the minified and obfuscated shader files produced by your implementation.

Compare the original, minified and obfuscated versions side by side.

Look for:

- Unnecessary whitespace
- Unnecessary token separators
- Redundant parentheses
- Unnecessarily long numeric literals
- Long identifiers that could safely be renamed
- Inefficient identifier allocation
- Missed opportunities for identifier reuse
- Excessively conservative symbol preservation
- Unnecessary formatting
- Inconsistent transformations
- Missed minification and obfuscation opportunities
- Output that remains unnecessarily readable when it could be made less readable without increasing size
- AST-changing opportunities that reduce size without reducing accuracy or runtime performance
- Transformations that fail to reduce raw or raw DEFLATE-compressed size, or introduce unnecessary runtime work

Compare your output against general-purpose implementations such as Shader Minifier and glslx where compatible.

Benchmark equivalent transformation modes fairly. Do not compare a structurally lossless minifier against an aggressive optimizer without identifying the difference.

For each discovered improvement:

1. Understand why the current implementation produces suboptimal output.
2. Create a minimal test case.
3. Improve the general transformation algorithm.
4. Regenerate the affected shaders.
5. Inspect the new output.
6. Re-run structural and behavioural checks, including optional validation and independent compiler tests where available. Check numerical accuracy and runtime performance for relevant AST-changing transformations.
7. Re-run Minecraft tests when relevant.
8. Compare raw and libdeflate raw DEFLATE-compressed sizes against the previous baseline; keep size optimizations only when they demonstrate savings in both metrics without regressions in correctness, accuracy or runtime performance.

Repeat this process throughout development.

Never manually edit generated shader files to improve their size or make Minecraft accept them.

Every improvement must originate from the Rust implementation and generalize to previously unseen shaders.

Do not merely implement a predefined list of techniques. Actively investigate new opportunities based on actual generated output.

## 12. Benchmarks and reports

Maintain machine-readable and human-readable reports.

Collect at least:

- Number of discovered shader files
- Number of valid compilation contexts
- Parsing success rate
- Optional validation success rate (reported separately, including feature-disabled status)
- AST equivalence success rate
- Minification idempotence success rate
- Obfuscated shader parsing, independent compiler and optional validation success rates (reported separately)
- Minecraft runtime test results
- Shader compilation coverage
- Original source size
- Minified source size
- Obfuscated source size
- Raw DEFLATE-compressed size of each original, pretty-printed, minified and obfuscated shader (libdeflate)
- Per-shader and aggregate raw DEFLATE savings versus the minified baseline and previous implementation
- Rust transformation processing time
- Shader runtime performance and numerical-equivalence test results, where measurable
- Number of renamed identifiers
- Unsupported constructs
- Skipped tests and reasons
- Remaining errors
- Known improvement opportunities

Store statistics per shader, per Minecraft version and for the entire corpus.

Keep generated shaders, AST dumps, diagnostics, compiler logs, rename maps and relevant test reports accessible for inspection.

Provide a way to compare reports between implementation changes.

Measure raw GLSL byte count and the raw DEFLATE-compressed byte count of each individual shader. Use libdeflate (https://github.com/ebiggers/libdeflate), directly or via a Rust binding, with its raw DEFLATE API (for example `libdeflate_deflate_compress`), never its gzip or zlib APIs. Do not use ZIP archive size as a substitute for raw DEFLATE measurements. Fix and document the libdeflate version and compression level (for example level 12), and use identical settings for all compared outputs. Report per-file results and aggregate sums; do not compress concatenated shaders as a substitute for individual measurements.

For every proposed size optimization, compare the emitted shader against the previous baseline, and compare obfuscation against the minified-only baseline. Require demonstrated aggregate reductions in both raw and raw DEFLATE byte counts for affected shaders, with no per-shader regression in either metric. Unchanged sizes are acceptable for individual shaders but must not be counted as savings. Evaluate interacting passes together where appropriate. Add regression tests for both metrics. Compression is a development-time measurement requirement; the core AST printer and parser must not require libdeflate.

Do not accept any size improvement that introduces correctness, numerical accuracy or shader runtime performance regressions. Report untested or inconclusive performance and accuracy checks honestly.

Evaluate readability reduction as a secondary metric. Do not trade increased source size for stronger obfuscation.

## 13. Testing quality and robustness

Implement comprehensive automated tests covering:

- Lexer and parser behaviour
- Operator precedence
- Numeric literals
- Token boundaries
- Preprocessor directives
- Include resolution
- Conditional compilation
- Macro expansion
- Syntax errors
- Syntactically valid but semantically invalid inputs, with validation disabled and enabled
- Optional validation checks for invalid types and declarations where supported
- Core library builds and operations without the validation feature
- Nested scopes
- Function overloads
- Variable shadowing
- Symbol resolution
- Identifier collisions
- External symbol preservation
- AST round trips for both pretty and minified printers
- Pretty-printing and minification idempotence
- Deterministic obfuscation
- Size-reducing transformations, byte-cost calculations and libdeflate raw DEFLATE size regression tests
- Numerical accuracy, floating-point edge cases, observable side effects and runtime performance regressions
- Cross-stage compatibility
- Minecraft version differences

Use property-based testing and fuzzing where appropriate.

Do not overfit the implementation to vanilla shaders. Vanilla shaders are the primary integration corpus, not the entire supported language.

Add handcrafted valid and invalid shaders that exercise GLSL features not sufficiently represented in the vanilla corpus.

Consider using existing GLSL compiler test suites, subject to their licenses.

For every discovered bug, create a regression test before or alongside the fix.

Handle malformed or adversarial input gracefully. Avoid panics, infinite recursion, uncontrolled macro expansion and excessive resource consumption.

## 14. Development workflow

Work autonomously and iteratively.

Begin by inspecting:

- The existing repository.
- `docs/TESTING_PACK.md`.
- `mc-test-resource-pack/script.py`.
- `vanilla-shaders/download_shaders.py`.
- Representative shaders from every available Minecraft version.
- Relevant upstream projects.

Then establish a development plan based on actual findings.

Suggested implementation order:

1. Research existing GLSL implementations and select a foundation.
2. Initialize the Rust crate and development tooling.
3. Implement corpus discovery and baseline reporting.
4. Implement Minecraft-aware parsing and preprocessing.
5. Establish syntax checking and independent compiler baselines; implement optional post-parse validation as a separate feature without making it a prerequisite for transformations.
6. Implement the shared GLSL printer with pretty and lossless minified output styles.
7. Establish AST equivalence and idempotence tests.
8. Generate minified resource packs and test them in Minecraft.
9. Implement scope analysis and symbol resolution.
10. Implement conservative identifier obfuscation and a source-size cost model; benchmark actual raw DEFLATE sizes using libdeflate.
11. Generate obfuscated resource packs and test them in Minecraft.
12. Inspect generated outputs and improve transformation algorithms.
13. Expand compatibility and proven size-reducing transformations, checking numerical accuracy and shader runtime performance.
14. Benchmark against existing implementations.
15. Improve performance, documentation and public APIs.

This order is a suggestion. Adjust it when research or testing reveals a better approach.

Do not stop after researching or creating a plan. Implement the project and execute the tests available in the environment.

Do not repeatedly ask for approval for ordinary implementation decisions.

When facing an uncertain technical issue, investigate upstream implementations, official specifications, Minecraft behaviour and minimal reproducible tests.

Record important findings and architectural decisions in the repository so that future AI agents can continue development without repeating the same research.

## 15. Non-negotiable rules

- Never modify the original vanilla shader corpus to hide failures.
- Never hardcode shader-specific workarounds when a general solution is possible.
- Never silently discard unsupported language constructs.
- Never weaken AST comparisons to obtain passing tests.
- Never disable failing tests to improve reported success rates.
- Never fabricate compiler results or Minecraft logs.
- Never treat skipped tests as successful tests.
- Never assume that valid syntax implies valid semantics or force semantic validation as part of parsing or transformation.
- Never require the optional validation feature for parsing, minification or obfuscation.
- Never assume that successful compilation implies identical rendering.
- Never sacrifice shader compatibility, numerical accuracy or runtime performance to reduce source size.
- Never increase raw or raw DEFLATE-compressed size or add unnecessary runtime work solely to strengthen obfuscation.
- Never use existing Minecraft-specific shader-processing implementations as upstream references or fork candidates.
- Never claim complete GLSL support without evidence.
- Never use regex-based identifier replacement as a substitute for symbol resolution.
- Never introduce unnecessary rewrites of working infrastructure.
- Never stop improving generated output merely because the initial tests pass.

If a transformation cannot be proven sufficiently safe, preserve the original construct or explicitly report that it is unsupported.

## 16. Expected deliverables

The repository should eventually contain:

- A functional Rust library.
- A documented public API.
- A practical CLI.
- Minecraft-aware preprocessing and parsing.
- Structured syntax diagnostics and a separate optional post-parse validation feature.
- A GLSL printer with pretty and structurally lossless minified output styles.
- A configurable, scope-aware, size-focused obfuscator with safe AST-changing size reductions, measured in raw and raw DEFLATE-compressed bytes.
- Automated corpus tests.
- Automated Minecraft runtime tests using the existing testing script.
- Generated minified and obfuscated resource packs.
- Regression tests.
- Benchmarks.
- Compatibility reports.
- Architecture and implementation documentation.
- Attribution for reused upstream code.
- Clear documentation of remaining limitations.

The target is to achieve complete compatibility with the available vanilla corpus in all identified compilation contexts, while producing the smallest practical functionally equivalent shaders without sacrificing numerical accuracy or shader runtime performance. Obfuscation quality is secondary to raw and libdeflate raw DEFLATE-compressed size, and semantic validation remains opt-in.

Treat this as an engineering target that must be demonstrated through actual tests, not a claim that can be made without verification.

Start by inspecting the repository and researching the existing implementations. Select the most suitable foundation, establish a reproducible baseline and begin implementation.
