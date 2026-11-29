# Minecraft shader runtime tests

The harness packages real shader files, launches the matching vanilla client, and checks the title-screen resource reload. It also supports bounded Quick Play rendering scenes. It uses Python 3.10+ and a POSIX host. First launch downloads the client, game assets, launcher dependency and Java as needed. On Linux, use Xvfb and a software OpenGL driver for headless runs. Newer clients may still select Vulkan, so check the backend in their logs. [Launcher](../../mc-test-resource-pack/script.py)

## Run the original and transformed packs

Run these commands from the repository root. Omit --headless to use the current graphical session.

    python3 tools/mc-runtime/run.py --headless
    python3 tools/mc-runtime/run.py --headless --variant minified --input out/corpus
    python3 tools/mc-runtime/run.py --headless --variant obfuscated --input out/corpus

The runner discovers every version directory containing shaders. Pass `--version 1.21.4` or `--version v1-21-4` to select one, and repeat the option to select several. `--input` accepts the corpus output root with `<version>/<variant>/shaders/` or `<version>/shaders/`, or a direct shader directory for a single version. In an explicit input template, `{version}` expands to the corpus folder name and `{id}` to Mojang's launcher ID. Full-pack tests require the complete GLSL tree for each version, including paths such as `core/`, `include/` and `post/`. The pack inherits any missing shader JSON from the vanilla corpus and applies any supplied JSON overrides.

For a partial pack, pass `--overlay` and point `--input` at its `assets/minecraft/shaders/` directory. The harness ZIP contains only the supplied shader resources and generated version-specific `pack.mcmeta`. Minecraft supplies all other resources from the client JAR. Use a distinct `--label` for each case so its logs and ZIP stay available. An overlay trace requires evidence of at least one supplied stage or include, so an include-only pack can pass when a vanilla stage submits the overridden include. The result lists each observed and unobserved override. [Partial-pack runtime results](../../reports/runtime/partial-packs.md)

The default cache lives in out/runtime-packs/.launcher/.minecraft. Use --work-dir /path/to/dedicated-cache to keep downloads elsewhere. The harness stages the existing launcher alongside its isolated game directory. --timeout 540 is the default total time per attempt, including setup. A timeout terminates the launcher, game and virtual display. Use the same cache, graphics settings and driver when comparing variants.

Use `--cached` after installation to skip the installer's remote checks. The cache must already contain the assets, libraries, Java and client metadata and JARs. The harness verifies the metadata and client JAR hashes against `versions.json`. The launcher library must already be available in Python or the cache's `.minecraft/.venv`.

Pack ZIPs are written to `out/runtime-packs/<version>/<variant>.zip`. Logs and result JSON live in [reports/runtime](../../reports/runtime). [summary.md](../../reports/runtime/summary.md) gives the status, coverage and links to the logs. [summary.json](../../reports/runtime/summary.json) includes the classified diagnostics and baseline differences. Run python3 tools/mc-runtime/run.py --summarize to regenerate the two summaries from saved results.

A normal run returns zero after a startup pass or a run with only sampler or uniform warnings. Transformed runs also require a usable original baseline and no new classified diagnostics. Each log retains unrelated messages, such as offline Realms authentication and missing narrator support. The analyzer compares shader, graphics pipeline, reload, rejection and crash diagnostics. A classified warning in the original corpus stays visible in the report.

## Build a ZIP without launching

    python3 tools/mc-runtime/pack.py 1.21.4 vanilla-shaders/vanilla/v1-21-4/shaders out/runtime-packs/v1-21-4/original.zip

Each ZIP has `pack.mcmeta` and `assets/minecraft/shaders/`. The builder preserves the shader bytes and relative resource paths and writes entries in a deterministic order. Old releases use a single pack_format. Releases with major and minor resource-pack formats use matching min_format and max_format arrays. [versions.json](versions.json) records the Mojang launcher metadata URL and client SHA-1 for each release. The data comes from version.json inside each official JAR. Refresh it after adding a corpus version by running python3 tools/mc-runtime/refresh_versions.py. It checks the IDs against Mojang's manifest and verifies the SHA-1 of the launcher metadata and JARs. Use --client-jars DIR to reuse existing files at `DIR/<id>/client.jar`. [Mojang launcher manifest](https://piston-meta.mojang.com/mc/game/version_manifest_v2.json) · [Minecraft pack metadata format](https://feedback.minecraft.net/hc/en-us/articles/38407004270605-Minecraft-Java-Edition-Snapshot-25w31a)

## Shader coverage

    python3 tools/mc-runtime/run.py --headless --trace --version 1.21.4
    python3 tools/mc-runtime/run.py --headless --probe core/position_tex.fsh --version 1.21.1
    python3 tools/mc-runtime/run.py --headless --probe-group vertex --version 26.3
    python3 tools/mc-runtime/run.py --headless --probe-group fragment --version 26.3
    python3 tools/mc-runtime/run.py --headless --probe-group include --version 26.3

Add `--trace` to any variant to build a separate copy with a trailing comment marker on each shader and include. With Mesa OpenGL, each marker names a source file submitted to the driver. The coverage section of `result.json` lists observed and unobserved paths and their evidence files under `mesa-dumps/`. A distinct dump can represent another define variant of the same file. The coverage count is by source file. A full-pack trace exits nonzero when no shader stages are captured, even if the pack reached startup. [Mesa shader replacement and capture](https://docs.mesa3d.org/envvars.html#experimenting-with-shader-replacements)

`--probe` appends a compiler error to one file in a dedicated pack. `--probe-group` appends a named compiler error to each file in one group. They also work with transformed inputs. A probe returns zero when it sees the marker in compiler diagnostics. The report records expected errors and fallback separately from exact-byte runs. A broken stage can prevent later compilation, so each group runs independently and the observed files are a lower bound.

Pack reload begins with a log record naming file/pack.zip. The analyzer also checks for subsequent reload progress, a normal idle shutdown and any fallback. The launcher stops after three seconds without new client logs. Its opt-in --full-log flag captures the startup stream and the rejection line, which its normal console output omits. These runs exercise resource reload and title-screen startup. Driver submission does not establish that a stage was drawn or that all of its define variants ran.

All 11 original vanilla packs reached startup. Minecraft 1.21.1 logged a missing Sampler2 warning in rendertype_entity_translucent_emissive. Mesa captured seven program stages in 1.21.1 and fourteen post stages in 1.21.4. The other OpenGL captures observed core stages only. The 26.3 Vulkan probes identified 28 vertex stages, 33 fragment stages and 12 includes. The summary links to the full path lists and the corresponding captured logs.

## Rerun the recorded minified snapshot

    export JAVA_TOOL_OPTIONS='-Xmx2g -XX:ActiveProcessorCount=6'
    snapshot=out/runtime-packs/inputs/minified-2026-11-29
    python3 -B tools/mc-runtime/run.py --headless --cached --timeout 75 --variant minified --input "$snapshot"
    python3 -B tools/mc-runtime/run.py --headless --cached --timeout 75 --variant minified --input "$snapshot" --trace
    for group in vertex fragment include; do
      python3 -B tools/mc-runtime/run.py --headless --cached --timeout 75 --variant minified --input "$snapshot" --version 26.3 --probe-group "$group"
    done

The 26.3 Vulkan client produces no Mesa GLSL dump. Its probe groups supply separate evidence of compiler visits. If a sandbox prevents Xvfb from opening a local display socket, run the harness on a host that permits it. The harness does not use a running desktop Minecraft instance.

## Rerun the type-aware transform snapshots

The `typed` run label keeps the original snapshots, packs, logs and screenshots available for comparison. Each world result pairs frames with vanilla and with the previous capture for the same variant. The Conservative shader trees matched the archive byte for byte and reuse the existing runs.

Run from the repository root with the cached clients and `onboardAccessibility:false` in the isolated cache's `.minecraft/options.txt`.

    export JAVA_TOOL_OPTIONS='-Xmx2g -XX:ActiveProcessorCount=4'
    export LP_NUM_THREADS=2
    run=(python3 -B tools/mc-runtime/run.py --headless --cached --no-summary --label typed)
    for variant in obfuscated-balanced obfuscated-aggressive minified; do
      snapshot="$variant-typed-2026-11-29"
      input="out/runtime-packs/inputs/$snapshot"
      (cd "$input" && sha256sum --check --quiet "../$snapshot.sha256") || break
      args=(--variant "$variant" --input "$input")
      "${run[@]}" "${args[@]}" --timeout 75
      "${run[@]}" "${args[@]}" --timeout 75 --trace
      for group in vertex fragment include; do
        "${run[@]}" "${args[@]}" --timeout 75 --version 26.3 --probe-group "$group"
      done
      "${run[@]}" "${args[@]}" --timeout 105 --world --glowing
    done
    python3 -B tools/mc-runtime/run.py --summarize

The all-version trace command returns nonzero on Vulkan 26.3 because there is no Mesa capture. Check the separate probe and exact-byte results in the summary.

## Rerun the third size round

The R3 snapshots came from the uncommitted working tree at HEAD `dd0037b9fd435a1039bafe57d8df6c361108c89d`. Balanced changed 28 shaders and Aggressive changed 21 relative to their typed snapshots. Only the affected versions need new runtime evidence. These commands compare glowing-world frames against vanilla and the corresponding typed variant.

    export JAVA_TOOL_OPTIONS='-Xmx2g -XX:ActiveProcessorCount=4'
    export LP_NUM_THREADS=2
    run=(python3 -B tools/mc-runtime/run.py --headless --cached --no-summary --label r3)
    common=(--version 1.21.6 --version 1.21.7 --version 1.21.9 --version 1.21.11
            --version 26.1 --version 26.2 --version 26.3)
    for profile in balanced aggressive; do
      variant="obfuscated-$profile"
      snapshot="$variant-r3-2026-11-29"
      input="out/runtime-packs/inputs/$snapshot"
      (cd "$input" && sha256sum --check --quiet "../$snapshot.sha256") || break
      versions=("${common[@]}")
      if [[ $profile == balanced ]]; then versions+=(--version 1.21.1); fi
      args=(--variant "$variant" --input "$input")
      "${run[@]}" "${args[@]}" --timeout 75 "${versions[@]}"
      "${run[@]}" "${args[@]}" --timeout 75 --trace "${versions[@]}"
      for group in vertex fragment include; do
        "${run[@]}" "${args[@]}" --timeout 75 --version 26.3 --probe-group "$group"
      done
      "${run[@]}" "${args[@]}" --timeout 105 --world --glowing --previous-label typed "${versions[@]}"
    done
    python3 -B tools/mc-runtime/run.py --summarize

Use a cached client with `onboardAccessibility:false` in its isolated options. The trace command exits nonzero on 26.3 because its Vulkan renderer cannot produce Mesa OpenGL dumps. Use the three separate probes for coverage. The summary lists the versions whose typed results were reused.

## Rerun the recorded obfuscated snapshots

Run from the repository root with the installed cache. Each snapshot contains 11 per-version trees and the corresponding rename maps. Run the exact-byte and instrumented tests separately.

    export JAVA_TOOL_OPTIONS='-Xmx2g -XX:ActiveProcessorCount=6'
    run=(python3 -B tools/mc-runtime/run.py --headless --cached --no-summary --timeout 75)
    gl_versions=(--version 1.21.1 --version 1.21.2 --version 1.21.4 --version 1.21.5
                 --version 1.21.6 --version 1.21.7 --version 1.21.9 --version 1.21.11
                 --version 26.1 --version 26.2)
    for profile in conservative balanced aggressive; do
      variant="obfuscated-$profile"
      input="out/runtime-packs/inputs/$variant-2026-11-29"
      (cd "$input" && sha256sum --check --quiet "../$variant-2026-11-29.sha256")
      "${run[@]}" --variant "$variant" --input "$input"
      "${run[@]}" --variant "$variant" --input "$input" --trace "${gl_versions[@]}"
      for group in vertex fragment include; do
        "${run[@]}" --variant "$variant" --input "$input" --version 26.3 --probe-group "$group"
      done
    done
    python3 -B tools/mc-runtime/run.py --summarize

For comparison against the recorded title-screen coverage, use `onboardAccessibility:false` in the isolated cache's `.minecraft/options.txt`. Startup onboarding can submit the menu post-blur shader. When running clients in parallel, use a separate `--work-dir` for each worker, distinct `--display-number` values and `--no-summary`. Regenerate both summaries after the workers exit. The launcher's three-second idle timer can interrupt reload before it completes on a heavily loaded host.

## World rendering and screenshots

    world=(--headless --cached --world --timeout 90)
    python3 -B tools/mc-runtime/run.py "${world[@]}"
    python3 -B tools/mc-runtime/run.py "${world[@]}" --variant minified --input "$snapshot"
    python3 -B tools/mc-runtime/run.py "${world[@]}" --trace
    python3 -B tools/mc-runtime/run.py "${world[@]}" --trace --variant minified --input "$snapshot"

`--world` runs 1.21.4 and 1.21.5 by default. Use `--version` to select within that set. It requires Xvfb and FFmpeg with X11 capture support. The harness creates a fresh fixed-seed superflat save for each run using the version's vanilla world preset and a small scene datapack. Quick Play starts the isolated save, and the scene sets a fixed camera at noon with weather, clouds and mob spawning disabled. Fabulous graphics renders two stained-glass walls over opaque blocks. The harness restores the cache's options and discards the temporary save when the run ends.

Once the integrated server confirms scene setup, the harness gives the world time to render and captures three 800×600 PNGs. It counts exact RGB pixel differences and pixels differing by more than two levels in any channel. It compares frames within the same run and pairs corresponding transformed and original frames. Logs, captures and shader paths are linked from [the runtime summary](../../reports/runtime/summary.md). Screen comparisons cover the captured view. The reported tests do not exercise every dimension, entity or post effect, and do not measure GPU performance.

### Glowing entity scene

Use `--world --glowing` to run any of the discovered versions. This adds a stationary glowing armor stand between the glass walls, verifies that it exists before capture, and keeps the earlier scene's results under their own names. The scene uses version-specific world-generation storage and transparency settings. The reports compare same-index frames with vanilla and, for obfuscated variants, with minified. Vanilla frame-to-frame differences remain visible in the results.

    world=(python3 -B tools/mc-runtime/run.py --headless --cached --no-summary --world --glowing --timeout 105)
    "${world[@]}"
    "${world[@]}" --variant minified --input out/runtime-packs/inputs/minified-2026-11-29
    for profile in conservative balanced aggressive; do
      variant="obfuscated-$profile"
      "${world[@]}" --variant "$variant" --input "out/runtime-packs/inputs/$variant-2026-11-29"
    done
    "${world[@]}" --trace "${gl_versions[@]}"
    python3 -B tools/mc-runtime/run.py --summarize

## Harness tests

    python3 -B -m unittest discover -s tools/mc-runtime -v
