# Obfuscated runtime exceptions

The final exact-byte title runs found no new shader compilation, linking, import, interface or reload diagnostics in the conservative, balanced or aggressive snapshots dated 2026-11-29. No driver error identified a transformed shader line or a rename-map entry that needs a Rust fix. The pre-existing Minecraft 1.21.1 warning names `Sampler2` in `rendertype_entity_translucent_emissive` and occurs with the original pack as well. [Final runtime summary](summary.md)

## Interrupted startup attempts

- The initial parallel batch reused Xvfb display `:99`. Some logs ended with `X connection to :99 broken (explicit kill or server shutdown).` or `/usr/bin/xvfb-run: line 185: kill: (...) - No such process`. This also interrupted the first aggressive fragment probe on 26.3. The reruns used distinct display numbers and recovered the expected title results and probe paths. [Interrupted 1.21.7 run](attempts/initial/v1-21-7/obfuscated-conservative/log.txt) · [Interrupted 26.3 probe](attempts/initial/v26-3/probe-fragment-obfuscated-aggressive/log.txt)
- Some Mesa traces reached pack selection and then logged `Resource pack load completed; no client logs for 3 seconds. Closed Minecraft.` before any atlas was created. Those attempts remain unconfirmed and are excluded from coverage comparisons. The reruns recorded atlas creation and completed with the expected original shader paths. [Interrupted 1.21.11 trace](attempts/initial/v1-21-11/trace-obfuscated-conservative/log.txt) · [Final 1.21.11 trace](v1-21-11/trace-obfuscated-conservative/result.json)

## Title-screen onboarding and post blur

Some successful initial traces submitted extra post-blur shaders. Repeating the affected transformed traces with `onboardAccessibility:false` restored exact stage and include path equality with the historical vanilla captures. The vanilla controls with `onboardAccessibility:true` independently reproduced both extra paths on 1.21.5 and the extra fragment stage on 1.21.11 and 26.1. [Initial extra submissions](attempts/title-coverage-variance/) · [Vanilla 1.21.5 control](attempts/control-onboarding/v1-21-5/trace/result.json) · [Vanilla 1.21.11 control](attempts/control-onboarding/v1-21-11/trace/result.json) · [Vanilla 26.1 control](attempts/control-onboarding/v26-1/trace/result.json)

## World-scene setup retries

- On 1.21.4 and 1.21.11 the initial player spawn could fall outside the radius used to check for the glowing entity. The readiness check now uses the fixed summon position. [Initial 1.21.4 log](attempts/initial/v1-21-4/world-glowing-original/log.txt) · [Initial 1.21.11 log](attempts/initial/v1-21-11/world-glowing-original/log.txt)
- On 26.3 the initial save logged `Unable to read or access the world gen settings file!` followed by `java.lang.IllegalStateException: Overworld settings missing`. The harness now writes the world-generation data under `data/minecraft/world_gen_settings.dat` for the 26.x test worlds. The rerun reached the scene and captured frames using Vulkan. [Initial 26.3 log](attempts/initial/v26-3/world-glowing-original/log.txt) · [Final 26.3 world capture](v26-3/world-glowing-original/result.json)
