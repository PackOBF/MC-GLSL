# GLSL cross-tool benchmark

Measured 1,243 Minecraft program contexts across 11 versions. The discovered corpus has 1,006 shader files. Each program contributes one vertex and one fragment output. Reused assets can contribute several times. Each output size is raw bytes / raw DEFLATE bytes, libdeflate 1.26 level 12.

See [reproduction and comparison rules](../../tools/bench/README.md), [per-stage results](per-stage.tsv), and [machine-readable report](summary.json). Per-stage rows include failed outputs with their status. Only eligible sizes appear below.

## Tools

- MC-GLSL release binary SHA-256 `8d8bcf43904d7e8ac24115208c27d9303589ad80280180cad088a8ab8ad340ae`.
- Glslang Version: 11:16.6.0.
- Shader Minifier source tag 1.6.1, `41175b0f5083e4d1ad5a1e7dc5c6093569f054c3`, Apache-2.0. .NET SDK 8.0.419. Tagged source prints the 1.5.1 banner.
- glslx 0.4.5, `3876ed3c21ec16a1dc86adaf51c4f9c6789437db`, MIT.

## Minecraft desktop GLSL

| Mode | Linked | Eligible pairs | Eligible bytes | Matched pairs | Matched bytes | MC-GLSL Aggressive on match |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| original | 1,243 | 1,243 | 3,982,210 / 1,286,395 | 1,243 | 3,982,210 / 1,286,395 | 1,682,584 / 801,512 |
| mcglsl-minified | 1,243 | 1,243 | 3,320,558 / 1,168,013 | 1,243 | 3,320,558 / 1,168,013 | 1,682,584 / 801,512 |
| mcglsl-conservative | 1,243 | 1,243 | 2,288,217 / 987,050 | 1,243 | 2,288,217 / 987,050 | 1,682,584 / 801,512 |
| mcglsl-balanced | 1,243 | 1,243 | 2,187,240 / 968,037 | 1,243 | 2,187,240 / 968,037 | 1,682,584 / 801,512 |
| mcglsl-aggressive | 1,243 | 1,243 | 1,682,584 / 801,512 | 1,243 | 1,682,584 / 801,512 | 1,682,584 / 801,512 |
| shader-minifier-no-rename | 828 | 828 | 761,836 / 392,467 | 828 | 761,836 / 392,467 | 673,570 / 375,535 |
| shader-minifier | 828 | 828 | 658,891 / 369,088 | 828 | 658,891 / 369,088 | 673,570 / 375,535 |
| glslx-no-rewrite | 0 | 0 | — | 0 | — | — |
| glslx | 0 | 0 | — | 0 | — | — |

- shader-minifier-no-rename — `compile_failed` 408, `tool_failed` 7.

- shader-minifier — `compile_failed` 408, `tool_failed` 7.

- glslx-no-rewrite — `tool_failed` 1,243.

- glslx — `tool_failed` 1,243.

glslx rejected the desktop GLSL dialect. The separate ESSL control below confirms the adapter works in its supported dialect.

In representative failed Shader Minifier cases, an optimized helper appears before a global declaration it references. The tool also rejects the LightmapInfo uniform block in the affected lightmap contexts. The JSON links the original compiler and parser diagnostics.

### Eligible pairs by Minecraft version

| Version | original | mcglsl-minified | mcglsl-conservative | mcglsl-balanced | mcglsl-aggressive | shader-minifier-no-rename | shader-minifier | glslx-no-rewrite | glslx |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1.21.1 | 82 | 82 | 82 | 82 | 82 | 82 | 82 | 0 | 0 |
| 1.21.11 | 113 | 113 | 113 | 113 | 113 | 63 | 63 | 0 | 0 |
| 1.21.2 | 82 | 82 | 82 | 82 | 82 | 82 | 82 | 0 | 0 |
| 1.21.4 | 82 | 82 | 82 | 82 | 82 | 82 | 82 | 0 | 0 |
| 1.21.5 | 111 | 111 | 111 | 111 | 111 | 111 | 111 | 0 | 0 |
| 1.21.6 | 108 | 108 | 108 | 108 | 108 | 62 | 62 | 0 | 0 |
| 1.21.7 | 109 | 109 | 109 | 109 | 109 | 63 | 63 | 0 | 0 |
| 1.21.9 | 111 | 111 | 111 | 111 | 111 | 63 | 63 | 0 | 0 |
| 26.1 | 113 | 113 | 113 | 113 | 113 | 62 | 62 | 0 | 0 |
| 26.2 | 113 | 113 | 113 | 113 | 113 | 64 | 64 | 0 | 0 |
| 26.3 | 219 | 219 | 219 | 219 | 219 | 94 | 94 | 0 | 0 |

## GLSL ES 100 control

| Mode | Linked | Eligible pairs | Eligible bytes | Matched pairs | Matched bytes | MC-GLSL Aggressive on match |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| original | 1 | 1 | 538 / 301 | 1 | 538 / 301 | 362 / 257 |
| mcglsl-minified | 1 | 1 | 475 / 277 | 1 | 475 / 277 | 362 / 257 |
| mcglsl-conservative | 1 | 1 | 377 / 257 | 1 | 377 / 257 | 362 / 257 |
| mcglsl-balanced | 1 | 1 | 362 / 257 | 1 | 362 / 257 | 362 / 257 |
| mcglsl-aggressive | 1 | 1 | 362 / 257 | 1 | 362 / 257 | 362 / 257 |
| shader-minifier-no-rename | 1 | 1 | 316 / 229 | 1 | 316 / 229 | 362 / 257 |
| shader-minifier | 1 | 1 | 316 / 229 | 1 | 316 / 229 | 362 / 257 |
| glslx-no-rewrite | 1 | 1 | 475 / 277 | 1 | 475 / 277 | 362 / 257 |
| glslx | 1 | 1 | 460 / 278 | 1 | 460 / 278 | 362 / 257 |

On the 828 matched Minecraft pairs, Shader Minifier saves **14,679 / 6,447 bytes** versus MC-GLSL Aggressive. It wins in both metrics on 593 individual stages and loses in both on 180. The JSON also includes matched comparisons against MC-GLSL's other profiles.

## Optimization observations

The first two entries include whole-stage ablations of upstream flags. Other entries show local source deltas or full-stage differences involving several rewrites. These are example measurements from selected contexts and should not be extrapolated to pack totals.

## Scope

Compiler acceptance and declared-interface checks gate the size tables. The optimized SPIR-V probes recompile selected desktop stages with a common GLSL 330 floor, strip debug output and run spirv-opt. A difference is inconclusive for numerical equivalence and runtime performance. No runtime tests were run for these outputs.

See the [method](../../tools/bench/README.md#method) for backend coverage and mode differences.
