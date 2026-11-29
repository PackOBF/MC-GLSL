# Vanilla OpenGL GPU equivalence

This development harness links the vanilla vertex/fragment pairs and their minified, Conservative, Balanced, and Aggressive variants on a headless OpenGL 4.3 core driver. It reads the static contexts from `data/minecraft/*.json`. The 26.3 Shaderc/SPIR-V pipeline is listed separately as excluded. The 26.2 Vulkan backend is outside this run.

Run from the repository root on a Linux host with Python 3.10+, a C compiler, OpenGL/EGL development libraries, and access to a hardware rendering device. The default probe refuses software renderers. `--allow-software` is available for smoke testing and records the selected renderer in the report.

```sh
python3 -B tools/gpu-equiv/run.py --probe
timeout 60s python3 -B tools/gpu-equiv/test_harness.py
```

Use an existing `out/corpus` or generate fresh inputs in an isolated directory.

```sh
cargo build --release -p mcglsl-cli
./target/release/mcglsl corpus --no-compiler --out out/gpu-equiv/corpus --reports out/gpu-equiv/corpus-reports
timeout 720s python3 -B tools/gpu-equiv/run.py --corpus out/gpu-equiv/corpus
```

The runner writes `reports/gpu-equiv/summary.json` and `summary.md` incrementally after each version. The JSON includes per-context fixture counts and elapsed-time summaries, with references to deduplicated raw query arrays in `out/gpu-equiv/timing-samples.json`. A rendering difference, driver error, or confirmed timing regression preserves the expanded compiler inputs when available under `out/gpu-equiv/cases`. A nonzero exit signals a comparison without an equivalence verdict, an equivalence difference, an unavailable requested timing result, or a confirmed regression. A driver setup or empty inventory failure returns 2. Set `--work` and `--report` for independent runs so they retain their own raw samples. A targeted run can change the framebuffer size, seed, sample count, and batch size.

```sh
timeout 120s python3 -B tools/gpu-equiv/run.py --corpus out/gpu-equiv/corpus \
  --version 26.2 --context 'cutout_terrain$' --timing-size 1024 --samples 37 --batch 24 \
  --work out/gpu-equiv/terrain --report out/gpu-equiv/terrain
```

## GPU workload

- **Compiler input.** The harness reconstructs the legacy GLSL for the supplied inventory by expanding literal Mojang imports before driver preprocessing, deduplicating resolved resources per root stage, promoting the root version, and emitting source-ID and line directives. It injects values and then bare pipeline flags after the first LF through the documented OpenGL path. The static startup contexts bypass import expansion. Driver compilation uses the inventory's original pair and defines for each variant.
- **Fixtures.** Two stable seeds exercise a grid with named float and integer attributes, signed zero and the smallest normal float in color attributes, and overrides for known procedural sprite, cloud, point and legacy post shaders. The driver reports the uniforms, attributes, samplers and std140 member offsets, array strides, matrix strides and orientation. The runner binds seeded uniforms and blocks, deterministic 32×32 textures with mipmaps, cube maps, and a signed texture buffer for the cloud path. The fixture sets plausible sizes, coordinate ranges and sampler filtering for the shader computations. Integer switches such as `UseRgss` and texture filtering change between seeds.
- **Equivalence.** Both candidate and original render to floating-point color attachments and a 32-bit float depth attachment. A separate link captures `gl_Position`, `gl_PointSize` when written, and reflected vertex varyings through transform feedback. A stage-specific symbol map translates any coordinated varying renames back to their original identities before comparing records. All captured words are compared bitwise. The report counts changed pixels, vertices and words, gives finite ULP distances (with a signed-zero bit difference still counted), and counts nonfinite word differences separately. Complete equality with no framebuffer writes in either original fixture yields no whole-program verdict.
- **Timing.** The normal default is 25 paired `GL_TIME_ELAPSED` samples per seed, with 16 draws per sample at 768×768, after 10 warmup draws per program. Order alternates and raw durations are retained. The report gives median nanoseconds per draw, the ratio of those medians, and the paired median ratio, MAD and approximate 95% order-statistic interval per seed. The timing screen requires the lower interval bound to exceed 1 and the paired median to exceed the measured MAD allowance. A potential slowdown is tested against an A/A control and two separately warmed 37-sample reruns. All three A/B rounds must exceed the A/A-derived noise bounds for the seed to count as a confirmed slowdown. The order-statistic interval assumes independent pairs. Repeated rounds reduce sensitivity to autocorrelation, drift and GPU scheduling. Timer queries yielding zero are retried with larger batches.
- **Program binaries.** The render-only link requests a retrievable binary. The report compares the exact returned bytes and format, with sizes recorded separately. The driver format is opaque. In the hardware control, a comment change alone altered the bytes, so differences cannot isolate differences in executable instructions.
- **Reuse.** Inventory rows with byte-identical expanded stage inputs, attribute bindings and geometry reuse GPU measurements. Variant results additionally key on the candidate input bytes and its varying identity map. Per-context reports still include every registration and post pass.

The harness uses synthetic geometry, viewport, uniforms, textures and fixed GL state on one driver. It measures these draws, including their shader, rasterization and framebuffer work. It does not reproduce Minecraft's draw topology or render state for every pipeline, chains of post passes, or scene-dependent branching. The `GL_SAMPLES_PASSED` counts document raster coverage at the timing resolution, and the readback counts document actual baseline writes at the equivalence resolution. Runtime or numerical claims apply to the measured inputs and driver.
