#!/usr/bin/env python3
"""Report matched cohorts and reproduce selected optimization comparisons."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import shutil

from benchmark import (Bench, Failure, ROOT, STAGES, external_signature, json_file, link,
                       metadata_names, path_label, run)

# These observations use actual tool outputs. The initial examples are tied
# to a specific source/context, so changed output is shown explicitly on reruns.
EXAMPLES = [
    {
        "technique": "Reachability by resolved symbol after import expansion",
        "id": "minecraft:core/rendertype_breeze_wind", "stage": "vert", "mode": "shader-minifier",
        "before": "float e(float vertexDistance,float a,float b)",
        "after": None,
        "note": "Four uncalled imported helpers disappear. The existing MC-GLSL reachability pass operates on spellings after renaming. Local and global name reuse can conservatively keep an unrelated definition live. Use resolved identities or sweep before allocating short names, within a complete unit.",
        "ablation": [["--no-inlining", "--no-remove-unused"], ["--no-inlining"]],
    },
    {
        "technique": "Typed single-use local and helper inlining",
        "id": "minecraft:core/rendertype_solid", "stage": "vert", "mode": "shader-minifier",
        "before": "vertexDistance=c(a,FogShape);",
        "after": "vertexDistance=FogShape==0?length(v):max(length(v.xz),abs(v.y));",
        "note": "Preserve argument conversions, evaluation count/order and lexical bindings. The ablation includes downstream simplifications enabled by inlining.",
        "ablation": [["--no-inlining"], []],
    },
    {
        "technique": "Coalesce adjacent vector components and shorten constructor arguments",
        "id": "minecraft:core/blit_screen", "stage": "vert", "mode": "shader-minifier",
        "before": "gl_Position=vec4(a.x,a.y,1.,1.);",
        "after": "gl_Position=vec4((Position.xy*2.-1.).xy,1,1);",
        "note": "With temporary a retained, replacing a.x,a.y with a and using exact integer arguments saves 8 raw bytes at this site. Require a resolved vec2 and float constructor conversion, with bit-identical constants and no signed-zero change. The observed output also inlines the temporary, so the full-file delta includes inlining.",
    },
    {
        "technique": "Reuse same-typed locals with disjoint live ranges",
        "id": "minecraft:shaders/post/spider/pass/4", "stage": "vert", "mode": "shader-minifier",
        "before": "g=texCoord.y*b+texCoord.x*c;",
        "after": "I=texCoord.y*d+texCoord.x*t;",
        "note": "Shader Minifier's trace identifies RotV reusing InRadians after its last use. Here MC-GLSL already merged adjacent declarations, so the isolated assignment and declarator use the same raw bytes. The full-stage comparison includes other rewrites. Test compression on the entire stage and require same-type, scope and liveness proofs.",
    },
    {
        "technique": "Fold exact, short constant expressions",
        "id": "minecraft:core/rendertype_solid", "stage": "vert", "mode": "shader-minifier",
        "before": "vec2(15.5/16.)",
        "after": "vec2(.96875)",
        "note": "This expression shortens by 2 raw bytes and its result is exactly representable in binary32. Measure the DEFLATE change on the whole shader. Restrict the first pass to proven exact cases and retain the original AST when either size grows.",
    },
    {
        "technique": "Join adjacent expression statements with the comma operator",
        "id": "vertex_color", "stage": "vert", "mode": "glslx",
        "before": "vertexColor=Color;gl_Position=b;",
        "after": "vertexColor=Color,gl_Position=projectedPosition;",
        "note": "The delimiter swap saves zero bytes at this site. glslx's full control rewrite saves 15 raw bytes and adds 1 DEFLATE byte versus its rewrite-disabled mode. This is a negative control for accepting raw-only savings. Braced control bodies could offer larger wins, subject to evaluation-order and compressed-size checks.",
    },
]


def measure(bench, path):
    return bench.measure([path])[0]


def raw_deflate(size):
    return f'{size["raw"]:,} / {size["deflate"]:,}'


def savings(before, after):
    return {metric: before[metric] - after[metric] for metric in ("raw", "deflate")}


def ablate(bench, row, stage, pair, output_dir, context):
    folder = ROOT / row["dir"]
    source = folder / "original" / f"stage.{stage}"
    baseline = folder / "shader-minifier" / f"stage.{stage}"
    before, names = external_signature(bench.normalized(source, row["version"]))
    pinned = ",".join(sorted(names | metadata_names(context, stage)))
    outcomes = []
    for i, flags in enumerate(pair):
        target = output_dir / ("disabled" if i == 0 else "enabled")
        target.mkdir(parents=True, exist_ok=True)
        path = target / source.name
        if flags:
            cmd = [bench.args.dotnet, bench.args.shader_minifier, "--format", "text",
                   "--preserve-externals", "--no-renaming-list", pinned, "-o", "-", *flags, source]
            path.write_bytes(run(cmd, "tool_failed"))
        else:
            shutil.copyfile(baseline, path)
        peer = "vert" if stage == "frag" else "frag"
        shutil.copyfile(folder / "shader-minifier" / f"stage.{peer}", target / f"stage.{peer}")
        try:
            link(bench.args.glslang, target, row["backend"] == "vulkan")
            sig, _ = external_signature(bench.normalized(path, row["version"]))
            if before != sig:
                raise Failure("interface_mismatch", "Ablated output changed the declared interface")
            state = {"status": "pass"}
        except Failure as exc:
            log = target / "check.log"
            log.write_text(exc.log + "\n")
            state = {"status": exc.phase, "log": path_label(log)}
        outcomes.append({"extra_flags": flags, "path": path_label(path), **state, **measure(bench, path)})
    return {"disabled": outcomes[0], "enabled": outcomes[1],
            "savings": savings(*outcomes) if all(o["status"] == "pass" for o in outcomes) else None}


def spirv(bench, source, target):
    rebased = target / source.name
    rebased.write_bytes(re.sub(rb"^#version 150\b", b"#version 330", source.read_bytes()))
    run([bench.args.glslang, "-G", "--amb", "--aml", "-g0", "-o", "stage.spv", rebased],
        "spirv_compile_failed", cwd=target)
    run([bench.args.spirv_opt, "-O", "--compact-ids", "stage.spv", "-o", "stage.opt.spv"],
        "spirv_opt_failed", cwd=target)
    return hashlib.sha256((target / "stage.opt.spv").read_bytes()).hexdigest()


def spirv_comparison(bench, sources, target):
    try:
        hashes = {}
        for label, source in sources.items():
            directory = target / ("spirv-" + label)
            directory.mkdir(parents=True, exist_ok=True)
            hashes[label] = spirv(bench, source, directory)
        return {"status": "identical" if len(set(hashes.values())) == 1 else "differs", "sha256": hashes}
    except Failure as exc:
        return {"status": exc.phase, "diagnostic": exc.log}


def examples(bench, report, out):
    result = []
    for i, spec in enumerate(EXAMPLES):
        row = next((r for r in report["contexts"] if r["id"] == spec["id"]
                    and r["version"] == ("1.21.1" if r["suite"] == "minecraft" else None)), None)
        if row is None:
            result.append({**spec, "status": "context_missing"})
            continue
        mode, stage = spec["mode"], spec["stage"]
        outputs = row["modes"]
        base = outputs.get("mcglsl-aggressive", {})
        other = outputs.get(mode, {})
        if base.get("status") != "pass" or other.get("status") != "pass":
            result.append({**spec, "status": "ineligible", "context": row["dir"]})
            continue
        before = base["stages"][stage]
        after = other["stages"][stage]
        lhs, rhs = (ROOT / before["path"]), (ROOT / after["path"])
        observed = spec["before"] in lhs.read_text() and (
            spec["after"] in rhs.read_text() if spec["after"] else spec["before"] not in rhs.read_text()
        )
        item = {**spec, "status": "observed" if observed else "example_changed",
                "context": row["dir"], "file": row["sources"][stage], "mcglsl": before, "reference": after,
                "reference_savings": savings(before, after)}
        target = out / f"{i + 1:02d}"
        if "ablation" in spec:
            contexts = json.loads((ROOT / f'data/minecraft/{row["version"]}.json').read_text())["contexts"]
            context = next(c for c in contexts if c["id"] == row["id"])
            comparison = ablate(bench, row, stage, spec["ablation"], target, context)
            if bench.args.spirv_opt and comparison["savings"] is not None:
                sources = {key: ROOT / comparison[key]["path"] for key in ("disabled", "enabled")}
                comparison["optimized_spirv"] = spirv_comparison(bench, sources, target)
            item["ablation_result"] = comparison
        if bench.args.spirv_opt and row["suite"] == "minecraft":
            item["optimized_spirv"] = spirv_comparison(bench, {"mcglsl": lhs, "reference": rhs}, target)
        result.append(item)
    return result


def stage_table(report, out):
    header = ["suite", "version", "backend", "context", "stage", "resource"]
    for key in report["modes"]:
        header += [f"{key}_{suffix}" for suffix in
                   ("status", "raw", "deflate", "raw_saved_vs_minified", "deflate_saved_vs_minified")]
    with out.open("w", newline="") as stream:
        writer = csv.writer(stream, delimiter="\t")
        writer.writerow(header)
        for row in report["contexts"]:
            for stage in STAGES:
                cols = [row["suite"], row["version"], row["backend"], row["id"], stage, row["sources"][stage]]
                for mode in report["modes"]:
                    result = row["modes"].get(mode, {})
                    sizes = result.get("stages", {}).get(stage, {})
                    delta = sizes.get("savings_vs_minified", {})
                    cols += [result.get("status", ""), sizes.get("raw", ""), sizes.get("deflate", ""),
                             delta.get("raw", ""), delta.get("deflate", "")]
                writer.writerow(cols)


def matched_results(report):
    """Keep savings on passing paired cohorts, including the minified baseline."""
    comparisons = {}
    for suite in report["aggregates"]:
        rows = [row for row in report["contexts"] if row["suite"] == suite]
        for row in rows:
            modes = row["modes"]
            base = modes.get("mcglsl-minified", {})
            for mode in modes.values():
                for stage, size in mode.get("stages", {}).items():
                    if mode["status"] == base.get("status") == "pass":
                        size["savings_vs_minified"] = savings(base["stages"][stage], size)
        for mode in report["modes"]:
            if not (mode.startswith("shader-minifier") or mode.startswith("glslx")):
                continue
            for baseline in report["modes"]:
                if not baseline.startswith("mcglsl-"):
                    continue
                key = f"{suite}:{mode}:{baseline}"
                entry = {"pairs": 0, "wins_both": 0, "losses_both": 0, "raw": 0, "deflate": 0}
                for row in rows:
                    comparison = row["modes"].get(mode, {})
                    reference = row["modes"].get(baseline, {})
                    if comparison.get("status") != "pass" or reference.get("status") != "pass":
                        continue
                    entry["pairs"] += 1
                    for stage in STAGES:
                        delta = savings(reference["stages"][stage], comparison["stages"][stage])
                        entry["wins_both"] += delta["raw"] > 0 and delta["deflate"] > 0
                        entry["losses_both"] += delta["raw"] < 0 and delta["deflate"] < 0
                        for metric, value in delta.items():
                            entry[metric] += value
                comparisons[key] = entry
    report["matched_comparisons"] = comparisons


def markdown(report):
    rows = report["contexts"]
    versions = report["inventory"]
    attempted = sum(row["suite"] == "minecraft" for row in rows)
    lines = [
        "# GLSL cross-tool benchmark",
        "",
        f"Measured {attempted:,} Minecraft program contexts across {len(versions)} versions. "
        f"The discovered corpus has {sum(v['shader_files'] for v in versions.values()):,} shader files. "
        "Each program contributes one vertex and one fragment output. Reused assets can contribute "
        "several times. Each output size is raw bytes / raw DEFLATE bytes, libdeflate 1.26 level 12.",
        "",
        "See [reproduction and comparison rules](../../tools/bench/README.md), "
        "[per-stage results](per-stage.tsv), and [machine-readable report](summary.json). "
        "Per-stage rows include failed outputs with their status. Only eligible sizes appear below.",
        "",
        "## Tools",
        "",
        f"- MC-GLSL release binary SHA-256 `{report['tools']['mcglsl_sha256']}`.",
        f"- {report['tools']['glslang']}.",
    ]
    sm = report["tools"].get("shader_minifier")
    if sm:
        lines.append(f"- Shader Minifier source tag {sm['source_tag']}, `{sm['commit']}`, {sm['license']}. "
                     f".NET SDK {sm['dotnet_sdk']}. Tagged source prints the 1.5.1 banner.")
    gx = report["tools"].get("glslx")
    if gx:
        lines.append(f"- glslx {gx['version']}, `{gx['commit']}`, {gx['license']}.")
    for suite, title in [("minecraft", "Minecraft desktop GLSL"), ("control", "GLSL ES 100 control")]:
        if suite not in report["aggregates"]:
            continue
        lines += ["", f"## {title}", "",
                  "| Mode | Linked | Eligible pairs | Eligible bytes | Matched pairs | Matched bytes | MC-GLSL Aggressive on match |",
                  "| --- | ---: | ---: | ---: | ---: | ---: | ---: |"]
        group = report["aggregates"][suite]["all"]
        for mode, data in group.items():
            sizes = raw_deflate(data["total"]) if data["passed"] else "—"
            matched = raw_deflate(data["matched_total"]) if data["matched"] else "—"
            aggressive = raw_deflate(data["matched_mcglsl_aggressive"]) if data["matched"] else "—"
            lines.append(f"| {mode} | {data['linked']:,} | {data['passed']:,} | {sizes} | {data['matched']:,} | {matched} | {aggressive} |")
        for mode, data in group.items():
            failures = ", ".join(f"`{status}` {count:,}" for status, count in sorted(data["statuses"].items())
                                 if status != "pass")
            if failures:
                lines.append(("" if lines[-1] == "" or lines[-1].startswith("-") else "\n") + f"- {mode} — {failures}.")
        if suite == "minecraft":
            if group.get("glslx", {}).get("statuses", {}).get("tool_failed") == attempted:
                lines += ["", "glslx rejected the desktop GLSL dialect. The separate ESSL control below confirms the adapter works in its supported dialect."]
            if group.get("shader-minifier", {}).get("statuses", {}).get("compile_failed"):
                lines += ["", "In representative failed Shader Minifier cases, an optimized helper appears before a global declaration it references. The tool also rejects the LightmapInfo uniform block in the affected lightmap contexts. The JSON links the original compiler and parser diagnostics."]
            lines += ["", "### Eligible pairs by Minecraft version", "",
                      "| Version | " + " | ".join(group) + " |",
                      "| --- |" + " ---: |" * len(group)]
            for version, counts in report["aggregates"][suite].items():
                if version != "all":
                    lines.append(f"| {version} | " + " | ".join(str(data["passed"]) for data in counts.values()) + " |")
    comparison = report["matched_comparisons"].get("minecraft:shader-minifier:mcglsl-aggressive")
    if comparison and comparison["pairs"]:
        lines += ["",
                  f"On the {comparison['pairs']:,} matched Minecraft pairs, Shader Minifier saves "
                  f"**{raw_deflate(comparison)} bytes** versus MC-GLSL Aggressive. "
                  f"It wins in both metrics on {comparison['wins_both']:,} individual stages "
                  f"and loses in both on {comparison['losses_both']:,}. "
                  "The JSON also includes matched comparisons against MC-GLSL's other profiles."]
    lines += ["", "## Optimization observations", "",
              "The first two entries include whole-stage ablations of upstream flags. Other entries show local "
              "source deltas or full-stage differences involving several rewrites. These are example measurements "
              "from selected contexts and should not be extrapolated to pack totals.", ""]
    for i, item in enumerate(report.get("techniques", []), 1):
        lines += [f"### {i}. {item['technique']}", ""]
        if item["status"] != "observed":
            lines += [f"Example status — {item['status']}.", ""]
            continue
        use = str(item["file"]).removeprefix("assets/minecraft/")
        lines += [f"`{use}`, {item['id']}.", "",
                  f"- MC-GLSL Aggressive produces `{item['before']}`.",
                  (f"- {item['mode']} produces `{item['after']}`." if item["after"]
                   else f"- {item['mode']} removes that helper and other unreachable definitions."),
                  f"- Whole stage **{raw_deflate(item['mcglsl'])} → {raw_deflate(item['reference'])}**."]
        ablation = item.get("ablation_result")
        if ablation and ablation["savings"] is not None:
            amount = raw_deflate(ablation["savings"])
            lines.append(f"- Matched ablation saves **{amount}** bytes. Both variants link and retain their interfaces.")
            spirv_status = ablation.get("optimized_spirv", {}).get("status")
            if spirv_status:
                lines.append(f"- Ablation optimized OpenGL SPIR-V comparison — `{spirv_status}`.")
        elif ablation:
            lines.append("- Ablation failed the eligibility check. See the log paths in the JSON.")
        status = item.get("optimized_spirv", {}).get("status")
        if status:
            lines.append(f"- Optimized OpenGL SPIR-V comparison — `{status}`.")
        lines += ["", item["note"], ""]
    lines += ["## Scope", "",
              "Compiler acceptance and declared-interface checks gate the size tables. "
              "The optimized SPIR-V probes recompile selected desktop stages with a common GLSL 330 floor, "
              "strip debug output and run spirv-opt. A difference is inconclusive for numerical equivalence "
              "and runtime performance. No runtime tests were run for these outputs.", "",
              "See the [method](../../tools/bench/README.md#method) for backend coverage and mode differences.", ""]
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    local = Path(os.environ.get("MCGLSL_BENCH_TOOLS", "/tmp/mcglsl-bench-tools")).resolve()
    parser.add_argument("--reports", type=Path, default=ROOT / "reports/bench")
    parser.add_argument("--out", type=Path, default=ROOT / "out/bench")
    parser.add_argument("--mcglsl", type=Path, default=ROOT / "target/release/mcglsl")
    parser.add_argument("--dotnet", type=Path, default=local / "dotnet/dotnet")
    parser.add_argument("--shader-minifier", type=Path, default=local / "shader-minifier/ShaderMinifier.dll")
    parser.add_argument("--glslang", default=shutil.which("glslangValidator"))
    parser.add_argument("--spirv-opt", default=shutil.which("spirv-opt"))
    parser.add_argument("--skip-probes", action="store_true")
    args = parser.parse_args()
    args.mcglsl = args.mcglsl.resolve()
    args.out = args.out.resolve()
    path = args.reports / "summary.json"
    report = json.loads(path.read_text())
    matched_results(report)
    if not args.skip_probes:
        expected = report["tools"]["mcglsl_sha256"]
        if hashlib.sha256(args.mcglsl.read_bytes()).hexdigest() != expected:
            parser.error("--mcglsl must match the benchmark snapshot")
        if args.spirv_opt:
            report["tools"]["spirv_opt"] = run([args.spirv_opt, "--version"], "version").decode().strip()
        report["techniques"] = examples(Bench(args), report, args.out / "techniques")
    json_file(path, report)
    stage_table(report, args.reports / "per-stage.tsv")
    (args.reports / "summary.md").write_text(markdown(report))


if __name__ == "__main__":
    main()
