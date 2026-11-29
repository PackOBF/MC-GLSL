# Partial resource-pack runtime checks

Minecraft Java Edition 1.21.4 and 26.2 were tested with the cached isolated client, Xvfb, and Mesa software OpenGL. A sandboxed Xvfb could not bind its local display sockets, so the client matrix ran outside the sandbox using the same dedicated cache. The harness required pack application and reload progress, compared classified diagnostics against the recorded vanilla trace for each scene, and captured Mesa GLSL submissions. The world runs used the fixed glowing-entity scene.

Each case used `mcglsl process-pack --obfuscate --profile aggressive --mc-version VERSION` in its default partial-pack mode. The harness's `--overlay` switch shipped just the listed overrides and a generated `pack.mcmeta`. The client JAR supplied every other shader, stage partner, and resource. Trace comments were appended to the override copies inside the ZIP. The processed packs, trace ZIPs, logs, source dumps and frame comparisons are available in the workspace. [Processed packs and run log](../../out/partial-pack-runtime.ofsDXH/) · [Runtime ZIPs](../../out/runtime-packs/) · [Harness commands](../../tools/mc-runtime/README.md)

The safe-mode output kept `include/fog.glsl` byte-identical in both versions. The other override files were minified while keeping their external interfaces. The table shows per-file raw and libdeflate raw DEFLATE bytes at level 12.

| Version | Stage | Original raw / DEFLATE | Processed raw / DEFLATE |
| --- | --- | ---: | ---: |
| 1.21.4 | `core/gui.vsh` | 227 / 140 | 180 / 124 |
| 1.21.4 | `core/rendertype_text.fsh` | 484 / 252 | 418 / 229 |
| 26.2 | `core/gui.vsh` | 517 / 289 | 307 / 183 |
| 26.2 | `core/sky.fsh` | 346 / 186 | 320 / 172 |

## Client results

All 12 safe-mode runs applied the pack and reported no new shader or reload diagnostics against the corresponding vanilla trace. Mesa captured every override listed below in both scenes. The world captures produced 18 frame pairs against vanilla. Nine were pixel-identical, and the largest channel difference across all pairs was one RGB level. The trace establishes driver submission for these files in these scenes. Other runtime defines, rendering paths, and GPU performance were outside this check.

| Version | Overrides | Title screen | Glowing world |
| --- | --- | --- | --- |
| 1.21.4 | `include/fog.glsl` | [Pass](v1-21-4/trace-obfuscated-aggressive-partial-fog/result.json) | [Pass](v1-21-4/world-glowing-trace-obfuscated-aggressive-partial-fog/result.json) |
| 1.21.4 | `core/gui.vsh` | [Pass](v1-21-4/trace-obfuscated-aggressive-partial-stage/result.json) | [Pass](v1-21-4/world-glowing-trace-obfuscated-aggressive-partial-stage/result.json) |
| 1.21.4 | `include/fog.glsl` and `core/rendertype_text.fsh` | [Pass](v1-21-4/trace-obfuscated-aggressive-partial-fog-importer/result.json) | [Pass](v1-21-4/world-glowing-trace-obfuscated-aggressive-partial-fog-importer/result.json) |
| 26.2 | `include/fog.glsl` | [Pass](v26-2/trace-obfuscated-aggressive-partial-fog/result.json) | [Pass](v26-2/world-glowing-trace-obfuscated-aggressive-partial-fog/result.json) |
| 26.2 | `core/gui.vsh` | [Pass](v26-2/trace-obfuscated-aggressive-partial-stage/result.json) | [Pass](v26-2/world-glowing-trace-obfuscated-aggressive-partial-stage/result.json) |
| 26.2 | `include/fog.glsl` and `core/sky.fsh` | [Pass](v26-2/trace-obfuscated-aggressive-partial-fog-importer/result.json) | [Pass](v26-2/world-glowing-trace-obfuscated-aggressive-partial-fog-importer/result.json) |

### Closed-set negative control

Processing the same 1.21.4 fog and importer pack with `--assume-complete` renamed `linear_fog` and removed `fog_distance` from the include. Those original names are still used by the vanilla shaders outside the pack. During reload the shader compiler reported missing fog functions and Minecraft rejected the pack. The world client then fell back to vanilla before entering the scene. [Title log](v1-21-4/trace-obfuscated-aggressive-partial-fog-importer-closed/log.txt) · [World log](v1-21-4/world-glowing-trace-obfuscated-aggressive-partial-fog-importer-closed/log.txt)

## Reproduction

Stage the listed vanilla paths under `assets/minecraft/shaders/` in a separate input pack with the matching `pack.mcmeta`. Use a new output directory and an isolated cache with the client installed. This example reruns the 1.21.4 fog and importer case.

```sh
output=out/verify-fog-importer
./target/release/mcglsl process-pack out/fog-importer-input "$output" \
  --mc-version 1.21.4 --obfuscate --profile aggressive

export JAVA_TOOL_OPTIONS='-Xmx2g -XX:ActiveProcessorCount=4'
export LP_NUM_THREADS=2
run=(python3 -B tools/mc-runtime/run.py --cached --headless --no-summary \
     --overlay --trace --timeout 90 --version 1.21.4 \
     --variant obfuscated-aggressive --label verify-fog-importer \
     --input "$output/assets/minecraft/shaders")
"${run[@]}"
"${run[@]}" --world --glowing
```

For the negative control, process the same fog and importer input into another directory with `--assume-complete`. Use that output and a distinct label for the two runtime invocations.
