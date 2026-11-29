# GLSL cross-tool benchmark

Measured 1,243 Minecraft program contexts across 11 versions. The discovered corpus has 1,006 shader files. Each program contributes one vertex and one fragment output. Reused assets can contribute several times. Each output size is raw bytes / raw DEFLATE bytes, libdeflate 1.26 level 12.

See [reproduction and comparison rules](../../tools/bench/README.md), [per-stage results](per-stage.tsv), and [machine-readable report](summary.json). Per-stage rows include failed outputs with their status. Only eligible sizes appear below.

## Tools

- MC-GLSL release binary SHA-256 `2c59bc9fb5a21263c8766883cb6a95113a68feb779fde01f11c772c7cde2417c`.
- Glslang Version: 11:16.6.0.
- Shader Minifier source tag 1.6.1, `41175b0f5083e4d1ad5a1e7dc5c6093569f054c3`, Apache-2.0. .NET SDK 8.0.419. Tagged source prints the 1.5.1 banner.
- glslx 0.4.5, `3876ed3c21ec16a1dc86adaf51c4f9c6789437db`, MIT.

## Minecraft desktop GLSL

| Mode | Linked | Eligible pairs | Eligible bytes | Matched pairs | Matched bytes | MC-GLSL Aggressive on match |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| original | 1,243 | 1,243 | 3,982,210 / 1,286,395 | 1,243 | 3,982,210 / 1,286,395 | 2,094,856 / 939,480 |
| mcglsl-minified | 1,243 | 1,243 | 3,320,558 / 1,168,013 | 1,243 | 3,320,558 / 1,168,013 | 2,094,856 / 939,480 |
| mcglsl-conservative | 1,243 | 1,243 | 2,288,217 / 987,050 | 1,243 | 2,288,217 / 987,050 | 2,094,856 / 939,480 |
| mcglsl-balanced | 1,243 | 1,243 | 2,190,508 / 973,477 | 1,243 | 2,190,508 / 973,477 | 2,094,856 / 939,480 |
| mcglsl-aggressive | 1,243 | 1,243 | 2,094,856 / 939,480 | 1,243 | 2,094,856 / 939,480 | 2,094,856 / 939,480 |
| shader-minifier-no-rename | 828 | 828 | 761,836 / 392,467 | 828 | 761,836 / 392,467 | 816,955 / 427,291 |
| shader-minifier | 828 | 828 | 658,891 / 369,088 | 828 | 658,891 / 369,088 | 816,955 / 427,291 |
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

On the 828 matched Minecraft pairs, Shader Minifier saves **158,064 / 58,203 bytes** versus MC-GLSL Aggressive. It wins in both metrics on 1,214 individual stages and loses in both on 23. The JSON also includes matched comparisons against MC-GLSL's other profiles.

## Optimization observations

The first two entries include whole-stage ablations of upstream flags. Other entries show local source deltas or full-stage differences involving several rewrites. These are example measurements from selected contexts and should not be extrapolated to pack totals.

### 1. Reachability by resolved symbol after import expansion

`shaders/core/rendertype_breeze_wind.vsh`, minecraft:core/rendertype_breeze_wind.

- MC-GLSL Aggressive produces `float e(float vertexDistance,float a,float b)`.
- shader-minifier removes that helper and other unreachable definitions.
- Whole stage **1,128 / 509 → 531 / 293**.
- Matched ablation saves **551 / 194** bytes. Both variants link and retain their interfaces.
- Ablation optimized OpenGL SPIR-V comparison — `identical`.
- Optimized OpenGL SPIR-V comparison — `differs`.

Four uncalled imported helpers disappear. The existing MC-GLSL reachability pass operates on spellings after renaming. Local and global name reuse can conservatively keep an unrelated definition live. Use resolved identities or sweep before allocating short names, within a complete unit.

### 2. Typed single-use local and helper inlining

`shaders/core/rendertype_solid.vsh`, minecraft:core/rendertype_solid.

- MC-GLSL Aggressive produces `vertexDistance=c(a,FogShape);`.
- shader-minifier produces `vertexDistance=FogShape==0?length(v):max(length(v.xz),abs(v.y));`.
- Whole stage **1,078 / 492 → 496 / 286**.
- Matched ablation saves **106 / 48** bytes. Both variants link and retain their interfaces.
- Ablation optimized OpenGL SPIR-V comparison — `differs`.
- Optimized OpenGL SPIR-V comparison — `differs`.

Preserve argument conversions, evaluation count/order and lexical bindings. The ablation includes downstream simplifications enabled by inlining.

### 3. Coalesce adjacent vector components and shorten constructor arguments

`shaders/core/blit_screen.vsh`, minecraft:core/blit_screen.

- MC-GLSL Aggressive produces `gl_Position=vec4(a.x,a.y,1.,1.);`.
- shader-minifier produces `gl_Position=vec4((Position.xy*2.-1.).xy,1,1);`.
- Whole stage **139 / 104 → 127 / 96**.
- Optimized OpenGL SPIR-V comparison — `differs`.

With temporary a retained, replacing a.x,a.y with a and using exact integer arguments saves 8 raw bytes at this site. Require a resolved vec2 and float constructor conversion, with bit-identical constants and no signed-zero change. The observed output also inlines the temporary, so the full-file delta includes inlining.

### 4. Reuse same-typed locals with disjoint live ranges

`shaders/program/rotscale.vsh`, minecraft:shaders/post/spider/pass/4.

- MC-GLSL Aggressive produces `g=texCoord.y*b+texCoord.x*c;`.
- shader-minifier produces `I=texCoord.y*d+texCoord.x*t;`.
- Whole stage **414 / 242 → 400 / 233**.
- Optimized OpenGL SPIR-V comparison — `differs`.

Shader Minifier's trace identifies RotV reusing InRadians after its last use. Here MC-GLSL already merged adjacent declarations, so the isolated assignment and declarator use the same raw bytes. The full-stage comparison includes other rewrites. Test compression on the entire stage and require same-type, scope and liveness proofs.

### 5. Fold exact, short constant expressions

`shaders/core/rendertype_solid.vsh`, minecraft:core/rendertype_solid.

- MC-GLSL Aggressive produces `vec2(15.5/16.)`.
- shader-minifier produces `vec2(.96875)`.
- Whole stage **1,078 / 492 → 496 / 286**.
- Optimized OpenGL SPIR-V comparison — `differs`.

This expression shortens by 2 raw bytes and its result is exactly representable in binary32. Measure the DEFLATE change on the whole shader. Restrict the first pass to proven exact cases and retain the original AST when either size grows.

### 6. Join adjacent expression statements with the comma operator

`vertex_color.vert`, vertex_color.

- MC-GLSL Aggressive produces `vertexColor=Color;gl_Position=b;`.
- glslx produces `vertexColor=Color,gl_Position=projectedPosition;`.
- Whole stage **210 / 143 → 288 / 159**.

The delimiter swap saves zero bytes at this site. glslx's full control rewrite saves 15 raw bytes and adds 1 DEFLATE byte versus its rewrite-disabled mode. This is a negative control for accepting raw-only savings. Braced control bodies could offer larger wins, subject to evaluation-order and compressed-size checks.

## Scope

Compiler acceptance and declared-interface checks gate the size tables. The optimized SPIR-V probes recompile selected desktop stages with a common GLSL 330 floor, strip debug output and run spirv-opt. A difference is inconclusive for numerical equivalence and runtime performance. No runtime tests were run for these outputs.

See the [method](../../tools/bench/README.md#method) for backend coverage and mode differences.
