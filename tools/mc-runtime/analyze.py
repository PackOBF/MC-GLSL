"""Classify Minecraft client logs and build the runtime reports."""

import json
import re
from collections import Counter
from pathlib import Path
from tempfile import NamedTemporaryFile
from world import WORLD_CAPTURED, scene_is_ready

LOG_PREFIX = re.compile(r"^\[\d\d:\d\d:\d\d\] \[[^\n]+?/(\w+)\]:\s*")
PACK = re.compile(r"(?:^|[ ,])file/pack\.zip(?:$|[ ,])")
IDLE = "Resource pack load completed; no client logs for 3 seconds."
PROBE = "MC_GLSL_RUNTIME_PROBE"
PROBE_LINE = re.compile(r":\d+:(?=\s*error:\s+'#error'\s*:)")
CATEGORIES = {
    "glsl_compile": (
        r"(?:fail|error|could(?: not|n't)|unable).*compil(?:e|ing|ation).*(?:shader|glsl|spir-v|pipeline|(?:vertex|fragment) program)"
        r"|(?:shader|glsl|spir-v).*compil(?:e|ing|ation).*(?:fail|error)"
        r"|could(?: not|n't) parse GLSL|error:\s+syntax error|MC_GLSL_RUNTIME_PROBE"
    ),
    "link": r"(?:fail|error|could(?: not|n't)|unable).*link.*(?:shader|program|pipeline)|(?:shader|program|pipeline).*link.*(?:fail|error)|linking (?:failed|error)",
    "preprocessing_import": r"(?:fail|error|missing|cannot|could(?: not|n't)|unable).*(?:preprocess|moj_import|(?:shader|GLSL) (?:import|include))|(?:import|include) (?:not found|failed)|['\"]?#error['\"]?\s",
    "invalid_uniform": r"(?:uniform|sampler).*(?:invalid|missing|not found|could(?: not|n't) find|does not (?:exist|use)|mismatch|wrong type|without)|(?:invalid|unknown|missing|could(?: not|n't) find|no such).*\b(?:uniform|sampler)\b",
    "shader_interface": r"(?:input|output|varying|attribute|binding).*(?:mismatch|incompatible|not written|different type)|(?:invalid|missing|unknown) shader (?:input|output|attribute|binding)",
    "shader_load": r"(?:fail|error|could(?: not|n't)|unable).*load.*(?:shader|post effect|post chain)|(?:shader|post effect|post chain).*(?:not found|failed to load)|missing (?:shader|post effect)",
    "render_pipeline": r"(?:fail|error|could(?: not|n't)|unable).*(?:render pipeline|pipeline state|create pipeline)|(?:render pipeline|pipeline state).*(?:invalid|failed|error)",
    "resource_reload": r"(?:fail|error|could(?: not|n't)|unable).*(?:reload(?:ing)? (?:resource|pack)|load(?:ing)? resource\s*packs?)|resource reload (?:failed|error)",
    "pack_rejection": r"caught error loading resourcepacks|resource pack failed to load|(?:skip|ignor|reject|incompatible|invalid|failed|could(?: not|n't)|unable).*file/pack\.zip|file/pack\.zip.*(?:rejected|incompatible|invalid|missing metadata|not found)|(?:could(?: not|n't)|fail|invalid).*pack\.mcmeta",
    "crash": r"---- Minecraft Crash Report ----|the game crashed|crash report (?:saved|has been saved)|a fatal error has been detected|unexpected crash|\b(?:SIGSEGV|EXCEPTION_ACCESS_VIOLATION)\b|Minecraft exited with status (?!0\b)-?\d+",
}
PATTERNS = {name: re.compile(pattern, re.IGNORECASE) for name, pattern in CATEGORIES.items()}


def analyze(log, returncode, timed_out, *, world=False):
    diagnostics = []
    selected_line = None
    progress_line = None
    closed_normally = False
    started = False
    renderer = None
    world_ready = False
    frames_captured = False
    for number, raw_line in enumerate(log.splitlines(), 1):
        prefix = LOG_PREFIX.match(raw_line)
        level = prefix.group(1).lower() if prefix else "unprefixed"
        line = LOG_PREFIX.sub("", raw_line).strip()
        if line.startswith("Starting Minecraft "):
            started = True
        if line.startswith(("OpenGL Renderer:", "Renderer:", "Backend API:", "Using graphics backend ")):
            renderer = line
        if line.startswith("Reloading ResourceManager:"):
            packs = line.partition(":")[2].strip()
            if PACK.search(packs):
                selected_line = number
                progress_line = None
            elif selected_line:
                diagnostics.append({
                    "category": "pack_rejection", "line": number, "message": line, "level": level,
                })
        if selected_line and re.search(r"^Created:? \d+x\d+x\d+ .*atlas|^(?:Finished|Completed) resource reload", line):
            progress_line = number
        closed_normally |= line.startswith(IDLE)
        world_ready |= scene_is_ready(raw_line)
        frames_captured |= line == WORLD_CAPTURED
        diagnostics.extend(
            {"category": name, "line": number, "message": line, "level": level}
            for name, pattern in PATTERNS.items() if pattern.search(line)
        )
    pack_rejected = any(item["category"] == "pack_rejection" for item in diagnostics)
    # The idle sentinel on its own only represents log quiescence.
    completed = world_ready and frames_captured if world else closed_normally
    applied = bool(selected_line and progress_line and completed and not pack_rejected)
    if timed_out:
        status = "timeout"
    elif any(item["level"] != "warn" or item["category"] != "invalid_uniform" for item in diagnostics):
        status = "client_errors"
    elif returncode:
        status = "launcher_error" if not started else ("world_incomplete" if world else "client_exit")
    elif not applied:
        status = "pack_unconfirmed"
    elif diagnostics:
        status = "world_warnings" if world else "startup_warnings"
    else:
        status = "world_pass" if world else "startup_pass"
    result = {
        "status": status,
        "client_started": started,
        "pack_reload_line": selected_line,
        "reload_progress_line": progress_line,
        "pack_applied": applied,
        "idle_shutdown": closed_normally,
        "renderer": renderer,
        "diagnostics": diagnostics,
    }
    if world:
        result.update(world_ready=world_ready, frames_captured=frames_captured)
    return result


def compare(run, baseline, *, probe=False):
    if baseline is None:
        return {"baseline_status": "missing", "new_diagnostics": None}

    def signature(item):
        message = item["message"]
        if probe and PROBE in message:
            # The appended #error moves when the shader source gets shorter.
            message = PROBE_LINE.sub(":<line>:", message)
        return item["category"], item["level"], message

    old = {signature(item) for item in baseline["diagnostics"]}
    return {
        "baseline_status": baseline["status"],
        "new_diagnostics": [
            item for item in run["diagnostics"]
            if signature(item) not in old
        ],
    }


def save_json(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    with NamedTemporaryFile(dir=path.parent, prefix=f".{path.stem}-", mode="w",
                            encoding="utf-8", delete=False) as output:
        staged = Path(output.name)
        json.dump(data, output, indent=2, ensure_ascii=False)
        output.write("\n")
    staged.replace(path)


def coverage_evidence(variants, source_variant, *, world=False, scene=None):
    sources = []
    stages = set()
    includes = set()
    trace_name = "trace" if source_variant == "original" else f"trace-{source_variant}"
    if world:
        scene = scene or "world"
        trace_name = f"{scene}-{trace_name}"
        source_variant = f"{scene}-{source_variant}"
    trace = variants.get(trace_name, {})
    coverage = trace.get("coverage", {})
    source = variants.get(source_variant, {})
    if trace.get("pack_applied") and trace.get("input") == source.get("input") and coverage.get("stages"):
        stages.update(coverage["stages"])
        includes.update(coverage["includes"])
        sources.append(trace_name)
    for variant, run in variants.items():
        probe = run.get("probe", {})
        if (probe.get("compiler_marker") and run.get("input") == source.get("input")
                and run.get("run_variant", run.get("source_variant", "original")) == source_variant):
            observed = set(probe.get("observed", [probe.get("file")]))
            stages.update(observed.intersection(source.get("packed_stages", [])))
            includes.update(observed.intersection(source.get("packed_includes", [])))
            sources.append(variant)
    stage_counts = Counter(Path(name).suffix[1:] for name in stages)
    directory_counts = Counter(name.partition("/")[0] for name in stages)
    return {
        "stages": sorted(stages), "includes": sorted(includes) or None, "runs": sources,
        "stages_by_extension": dict(sorted(stage_counts.items())),
        "stages_by_directory": dict(sorted(directory_counts.items())),
    }


def compare_coverage(current, baseline):
    if not current["runs"] or not baseline["runs"]:
        return {"status": "unavailable"}
    differences = {}
    for kind in ("stages", "includes"):
        actual = set(current[kind] or ())
        expected = set(baseline[kind] or ())
        differences[f"added_{kind}"] = sorted(actual - expected)
        differences[f"missing_{kind}"] = sorted(expected - actual)
    return {"status": "different" if any(differences.values()) else "equal", **differences}


def pixel_totals(pairs):
    return {
        "pairs": len(pairs),
        "exact": sum(pair["different_pixels"] == 0 for pair in pairs),
        "max_pixels_over_tolerance": max((pair["pixels_over_tolerance"] for pair in pairs), default=None),
        "max_channel_delta": max((pair["max_channel_delta"] for pair in pairs), default=None),
    }


def snapshot_rechecks(runs, snapshots):
    rechecks = {}
    for name, snapshot in snapshots.items():
        source = snapshot.get("source", {})
        previous = source.get("previous_run")
        if previous is None:
            continue
        versions = {}
        for folder, variants in runs.items():
            paths = source["changed_shader_paths"].get(folder)
            if paths is None:
                continue
            run_name = name if paths else previous
            title = variants.get(run_name, {})
            previous_title = variants.get(previous, {})
            trace = variants.get(f"trace-{run_name}", {})
            world = variants.get(f"world-glowing-{run_name}", {})
            evidence = title.get("coverage_evidence", {})
            observed = set(evidence.get("stages", ())) | set(evidence.get("includes") or ())
            probes = {}
            for group in ("vertex", "fragment", "include"):
                if (probe_run := variants.get(f"probe-{group}-{run_name}")) is None:
                    continue
                probe = probe_run.get("probe", {})
                probe_paths = probe.get("observed", [])
                old_name = f"probe-{group}-{previous}"
                old_probe = variants.get(old_name, {}).get("probe", {})
                probes[group] = {
                    "status": probe_run["status"],
                    "compiler_marker": probe.get("compiler_marker", False),
                    "observed": probe_paths,
                    "equal_to_previous": bool(probe_paths) and set(probe_paths) == set(old_probe.get("observed", [])),
                    "diagnostics_vs_previous": compare(probe_run, variants.get(old_name), probe=True),
                }
            world_previous = variants.get(f"world-glowing-{previous}")
            versions[folder] = {
                "run": run_name,
                "reused": not paths,
                "changed_shaders": paths,
                "title_status": title.get("status", "untested"),
                "trace_status": trace.get("status", "untested"),
                "mesa_capture_available": bool(trace.get("coverage", {}).get("stages")),
                "coverage_vs_vanilla": title.get("coverage_comparison"),
                "coverage_vs_previous": compare_coverage(
                    evidence or {"runs": []}, previous_title.get("coverage_evidence", {"runs": []}),
                ),
                "changed_shaders_observed_at_title": sorted(observed.intersection(paths)),
                "probes": probes,
                "world_status": world.get("status", "untested"),
                "diagnostics_vs_previous": {
                    "title": compare(title, previous_title) if title and previous_title else None,
                    "trace": compare(trace, variants.get(f"trace-{previous}")) if trace else None,
                    "world": compare(world, world_previous) if world else None,
                },
                "screenshots": {label: pixel_totals(world.get("screenshots", {}).get(label, []))
                                for label in ("vs_original", "vs_previous", "within_run")
                                if paths or label != "vs_previous"},
            }
        rechecks[name] = versions
    return rechecks


def write_summary(reports: Path, folders):
    runs = {}
    snapshots = {}
    controls = {}
    for folder in folders:
        runs[folder] = {
            path.parent.name: json.loads(path.read_text(encoding="utf-8"))
            for path in sorted((reports / folder).glob("*/result.json"))
        }
        controls[folder] = [
            json.loads(path.read_text(encoding="utf-8"))
            for path in sorted((reports / "attempts").glob(f"control-*/{folder}/trace/result.json"))
        ]
        for variant, run in runs[folder].items():
            world = variant.startswith("world-")
            scene = run.get("scenario", "world") if world else None
            name = variant.removeprefix(f"{scene}-") if world else variant
            plain = name.removeprefix("trace-")
            transformed = (plain == "minified" or plain.startswith("obfuscated")
                           or plain == run.get("run_variant"))
            if name == "original" or (transformed and name == plain):
                evidence = coverage_evidence(runs[folder], name, world=world, scene=scene)
                if world and evidence["runs"]:
                    title = coverage_evidence(runs[folder], name)
                    if title["runs"]:
                        evidence["additional_stages_vs_title"] = sorted(set(evidence["stages"]) - set(title["stages"]))
                run["coverage_evidence"] = evidence
                if transformed:
                    baseline = coverage_evidence(runs[folder], "original", world=world, scene=scene)
                    run["coverage_comparison"] = compare_coverage(evidence, baseline)
                    if not world and controls[folder]:
                        matches = []
                        for control in controls[folder]:
                            captured = control.get("coverage", {})
                            if control["pack_applied"] and captured.get("stages"):
                                observed = {**captured, "runs": [control["log"]]}
                                if compare_coverage(evidence, observed)["status"] == "equal":
                                    matches.append(control["log"])
                        run["coverage_comparison"]["matching_vanilla_reruns"] = matches
            if transformed:
                baseline = "trace" if plain != name else "original"
                if world:
                    baseline = f"{scene}-{baseline}"
                run["comparison"] = compare(run, runs[folder].get(baseline))
            if (probe := run.get("probe", {})).get("group") and run.get("source_variant") != "original":
                baseline = runs[folder].get(f"probe-{probe['group']}")
                run["comparison"] = compare(run, baseline, probe=True)
            if transformed and plain == name and (name.startswith("obfuscated-") or "run_variant" in run) and run.get("input"):
                snapshot = Path(run["input"]).parent
                manifest = snapshot.with_suffix(".sha256")
                if (reports.parents[1] / manifest).is_file():
                    record = {"directory": str(snapshot), "sha256_manifest": str(manifest)}
                    provenance = reports.parents[1] / snapshot / "source.json"
                    if provenance.is_file():
                        record["source"] = json.loads(provenance.read_text(encoding="utf-8"))
                    snapshots[name] = record
    scenarios = {"title_screen"}
    scenarios.update(run.get("scenario", "world") for variants in runs.values()
                     for name, run in variants.items() if name.startswith("world-"))
    glowing_runs = [
        run for variants in runs.values() for name, run in variants.items()
        if name.startswith("world-glowing-") and "-trace" not in name
    ]
    historical_glowing_runs = [run for run in glowing_runs if "run_variant" not in run]
    glowing_totals = {
        label: pixel_totals([pair for run in historical_glowing_runs for pair in run.get("screenshots", {}).get(label, [])])
        for label in ("vs_original", "vs_minified")
    } if historical_glowing_runs else {}
    labeled_totals = {}
    for name in sorted({run["run_variant"] for run in glowing_runs if "run_variant" in run}):
        labeled_totals[name] = {
            label: pixel_totals([pair for run in glowing_runs if run.get("run_variant") == name
                                for pair in run.get("screenshots", {}).get(label, [])])
            for label in ("vs_original", "vs_minified", "vs_previous", "within_run")
        }
    rechecks = snapshot_rechecks(runs, snapshots)
    summary = {
        "scenario": "title_screen", "scenarios": sorted(scenarios), "input_snapshots": snapshots,
        "title_trace_controls": {folder: results for folder, results in controls.items() if results},
        "glowing_screenshot_totals": glowing_totals, "versions": runs,
        "labeled_glowing_screenshot_totals": labeled_totals,
    }
    if rechecks:
        summary["snapshot_rechecks"] = rechecks
    save_json(reports / "summary.json", summary)
    lines = [
        "# Minecraft runtime tests",
        "",
        "A startup pass records pack selection, subsequent reload progress, and normal idle shutdown without a classified error.",
        "A world pass records pack selection, reload progress, the in-world scene marker, and successful frame capture without a classified error.",
        "",
        "| Version | Variant | Result | Applied | Shader entry files observed / packed | Includes observed / packed | New diagnostics | Log |",
        "| --- | --- | --- | --- | ---: | ---: | ---: | --- |",
    ]
    for folder, variants in runs.items():
        if not variants:
            lines.append(f"| {folder} | original | untested | — | — | — | — | — |")
        for variant, run in variants.items():
            applied = "yes" if run["pack_applied"] else "unconfirmed"
            coverage = run.get("coverage", {})
            entries = coverage.get("stages")
            includes = coverage.get("includes")
            stage_count = len(run.get("packed_stages", []))
            include_count = len(run.get("packed_includes", []))
            new = run.get("comparison", {}).get("new_diagnostics")
            if entries is None and "coverage_evidence" in run:
                evidence = run["coverage_evidence"]
                entries = evidence["stages"] if evidence["runs"] else None
                includes = evidence["includes"]
            if "trace" in variant and not coverage.get("stages"):
                entries = includes = None
            log = f"[log]({folder}/{variant}/log.txt)"
            result = run["status"]
            if run.get("probe", {}).get("compiler_marker"):
                result += " (probe detected)"
                if observed := run["probe"].get("observed"):
                    entries = [name for name in observed if name.endswith((".vsh", ".fsh"))]
                    includes = [name for name in observed if name.endswith(".glsl")]
            if "trace" in variant and not coverage.get("stages"):
                result += " (capture unavailable)"
            if "coverage_evidence" in run:
                evidence = run["coverage_evidence"]
                for source in evidence["runs"]:
                    label = "capture" if "trace" in source else "probe"
                    log += f", [{label}]({folder}/{source}/result.json)"
            lines.append(
                f"| {run['version']} | {variant} | {result} | {applied} | "
                f"{'—' if entries is None else len(entries)} / {stage_count} | "
                f"{'—' if includes is None else len(includes)} / {include_count} | "
                f"{'—' if new is None else len(new)} | {log} |"
            )
    lines.extend([
        "",
        "Coverage comes from separate comment-marker runs and deliberately broken shader probes. "
        "Mesa dumps show driver submission and imported text. A missing marker means "
        "the file was unobserved in this scenario. Per-run result.json files contain the paths and evidence.",
    ])
    if snapshots:
        lines.extend(["", "## Input snapshots", ""])
        for name, snapshot in sorted(snapshots.items()):
            description = f"- `{name}` used `{snapshot['directory']}`"
            if name.startswith("obfuscated-"):
                description += ", including the per-version rename maps"
            if source := snapshot.get("source"):
                if source.get("working_tree") == "uncommitted":
                    description += f", generated from an uncommitted working tree at HEAD `{source['commit']}`"
                else:
                    description += f", generated at commit `{source['commit']}`"
                description += f". {sum(source['changed_files'].values())} files differed from the archived snapshot"
            lines.append(f"{description}. [SHA-256 manifest](../../{snapshot['sha256_manifest']})")
            if source and (other_changes := source.get("changed_other_than_import_spacing")) is not None:
                remaining = sum(map(len, other_changes.values()))
                lines.append(f"  All but {remaining} of the changed files differed only in spacing "
                             "on import directives.")
            if source and (control := source.get("byte_identical_control")):
                lines.append(f"  The {control['variant']} shader trees matched the archive byte for byte in "
                             f"all {control['versions']} versions. The existing runtime results were reused. "
                             f"Rename-map metadata differed in {control['changed_maps']} versions.")
        profiles = sorted(snapshots)
        lines.extend([
            "", "## Title-screen coverage compared with vanilla", "",
            "Equality compares the observed stage and include path sets from the historical baseline. "
            "Minecraft 26.3 uses separate Vulkan probe runs. A matched vanilla rerun is shown separately.", "",
            "| Version | " + " | ".join(profile.removeprefix("obfuscated-").title() for profile in profiles) + " |",
            "| --- | " + " | ".join("---" for _ in profiles) + " |",
        ])
        for folder, variants in runs.items():
            version = variants.get("original", {}).get("version", folder)
            cells = []
            for profile in profiles:
                coverage = variants.get(profile, {}).get("coverage_comparison", {})
                cell = coverage.get("status", "untested")
                if cell == "different" and (reruns := coverage.get("matching_vanilla_reruns")):
                    relative = Path(reruns[0]).relative_to("reports/runtime")
                    cell += f" ([vanilla rerun matched]({relative}))"
                cells.append(cell)
            lines.append(f"| {version} | " + " | ".join(cells) + " |")
        if (reports / "obfuscated-failures.md").is_file():
            lines.extend(["", "The runtime exceptions report records retries, vanilla controls and "
                          "the limits of the timing checks. [Runtime exceptions](obfuscated-failures.md)"])
    if rechecks:
        lines.extend([
            "", "## Selective snapshot reruns", "",
            "Rows marked reused point to the earlier runs for identical shader trees, including their vanilla screenshot comparisons. "
            "Minified and Conservative shader trees matched their archived inputs across all 11 versions. "
            "The earlier Minified and Conservative results were reused.", "",
            "| Version | Variant | Changed shaders observed / changed | Title | Trace | Coverage vs vanilla / earlier snapshot | Glowing world | Exact vs vanilla | Exact vs earlier snapshot |",
            "| --- | --- | ---: | --- | --- | --- | --- | ---: | ---: |",
        ])
        for folder in runs:
            for name, versions in sorted(rechecks.items(), reverse=True):
                if folder not in versions:
                    continue
                row = versions[folder]
                version = runs[folder].get("original", {}).get("version", folder)
                result = row["run"]
                title = row["title_status"] + (" (reused)" if row["reused"] else "")
                trace = row["trace_status"]
                if not row["mesa_capture_available"]:
                    trace += " (no Mesa capture)"
                vanilla = (row["coverage_vs_vanilla"] or {}).get("status", "unavailable")
                earlier = row["coverage_vs_previous"]["status"]
                original_shots = row["screenshots"]["vs_original"]
                prior_shots = row["screenshots"].get("vs_previous")
                exact_original = f"{original_shots['exact']} / {original_shots['pairs']}" if original_shots["pairs"] else "—"
                exact_prior = (f"{prior_shots['exact']} / {prior_shots['pairs']}"
                               if prior_shots and prior_shots["pairs"] else "—")
                observed = len(row["changed_shaders_observed_at_title"])
                changed = len(row["changed_shaders"])
                lines.append(
                    f"| {version} | {name} | {observed} / {changed} | [{title}]({folder}/{result}/result.json) | "
                    f"[{trace}]({folder}/trace-{result}/result.json) | {vanilla} / {earlier} | "
                    f"[{row['world_status']}]({folder}/world-glowing-{result}/result.json) | "
                    f"{exact_original} | {exact_prior} |"
                )
    if scenarios.intersection({"world", "world-glowing"}):
        lines.extend([
            "",
            "## World scene captures",
            "",
            "| Version | Variant | Frames | Exact vs original | Exact vs minified | Exact vs previous | Largest pixel count over tolerance within run | Largest pixel count over tolerance vs original | Largest pixel count over tolerance vs previous | Additional stages vs title screen |",
            "| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
        ])
        for folder, variants in runs.items():
            for name, run in variants.items():
                if not name.startswith("world-"):
                    continue
                shots = run.get("screenshots", {})
                within = max((pair["pixels_over_tolerance"] for pair in shots.get("within_run", [])), default="—")
                pairs = shots.get("vs_original", [])
                exact = f"{sum(pair['different_pixels'] == 0 for pair in pairs)} / {len(pairs)}" if pairs else "—"
                minified = shots.get("vs_minified", [])
                exact_minified = (f"{sum(pair['different_pixels'] == 0 for pair in minified)} / {len(minified)}"
                                  if minified else "—")
                previous = shots.get("vs_previous", [])
                exact_previous = (f"{sum(pair['different_pixels'] == 0 for pair in previous)} / {len(previous)}"
                                  if previous else "—")
                cross = max((pair["pixels_over_tolerance"] for pair in pairs), default="—")
                previous_cross = max((pair["pixels_over_tolerance"] for pair in previous), default="—")
                frames = ", ".join(f"[{i}]({folder}/{name}/screenshots/{frame})"
                                   for i, frame in enumerate(shots.get("frames", []), 1)) or "—"
                additional = run.get("coverage_evidence", {}).get("additional_stages_vs_title")
                lines.append(f"| {run['version']} | {name} | {frames} | {exact} | {exact_minified} | {exact_previous} | "
                             f"{within} | {cross} | {previous_cross} | "
                             f"{'—' if additional is None else len(additional)} |")
        lines.extend([
            "",
            "Each screenshot contains 480,000 pixels. A pixel exceeds tolerance if any RGB channel differs by more "
            "than 2 levels. The JSON reports exact differences as well. Each scene starts from a fresh fixed-seed "
            "save with improved transparency, a fixed camera and a stained-glass transparency test. "
            "The glowing scene adds a stationary armor stand and disables the autosave indicator.",
        ])
        if glowing_totals:
            for label, totals in glowing_totals.items():
                if totals["pairs"]:
                    reference = label.removeprefix("vs_")
                    delta = totals["max_channel_delta"]
                    levels = "level" if delta == 1 else "levels"
                    pixels = totals["max_pixels_over_tolerance"]
                    tolerance = (f"At most {pixels} pixels exceeded tolerance in one pair."
                                 if pixels else "Every pair stayed within tolerance.")
                    lines.append(
                        f"Historical glowing scene comparisons against {reference} matched exactly in "
                        f"{totals['exact']} of {totals['pairs']} frame pairs. "
                        f"The largest channel difference was {delta} {levels}. {tolerance}"
                    )
        for name, comparisons in labeled_totals.items():
            for label, totals in comparisons.items():
                if totals["pairs"] and label != "vs_minified":
                    reference = {"vs_original": "vanilla", "vs_previous": "the previous snapshot",
                                 "within_run": "the first frame of the same run"}[label]
                    lines.append(
                        f"`{name}` matched {reference} exactly in {totals['exact']} of {totals['pairs']} "
                        f"frame pairs. The largest channel difference was {totals['max_channel_delta']}. "
                        f"At most {totals['max_pixels_over_tolerance']} pixels exceeded tolerance in a pair."
                    )
    lines.extend([
        "",
        "Coverage is bounded to the reported scenarios. Other worlds, full conditional variant coverage, numerical "
        "equivalence outside the captured frames and GPU performance require separate checks.",
        "",
    ])
    (reports / "summary.md").write_text("\n".join(lines), encoding="utf-8")
