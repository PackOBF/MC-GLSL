#!/usr/bin/env python3
"""Compare like-for-like fully preprocessed stages and validate linked pairs."""
import argparse
import collections
import concurrent.futures
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[2]
PROFILES = ("conservative", "balanced", "aggressive")
MODES = {
    "original": "Shared preprocessed input",
    "mcglsl-minified": "Lossless AST printing",
    **{f"mcglsl-{p}": f"{p.title()} obfuscation, stage interfaces pinned" for p in PROFILES},
    "shader-minifier-no-rename": "Optimization with renaming disabled",
    "shader-minifier": "Optimization with internal renaming",
    "glslx-no-rewrite": "Rewriting, removal and renaming disabled",
    "glslx": "Optimization with renaming disabled to preserve varyings",
}
STAGES = ("vert", "frag")
STORAGE = {"in", "out", "inout", "attribute", "varying", "uniform", "buffer"}
DIRECTIVE = re.compile(rb"^[ \t]*#[ \t]*line\b[^\n]*(?:\n|$)", re.M)
MAIN = re.compile(rb"\bvoid\s+main\s*\(")
AST_TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|[^\s()[\]{}]+|[()[\]{}]')
GROUP_END = {"(": ")", "[": "]", "{": "}"}


class Failure(Exception):
    def __init__(self, phase, log):
        self.phase = phase
        self.log = log
        super().__init__(log)


def run(cmd, phase, *, cwd=None):
    try:
        result = subprocess.run(list(map(str, cmd)), cwd=cwd, capture_output=True, timeout=30)
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise Failure(phase, str(exc)) from exc
    if result.returncode:
        log = (result.stdout + result.stderr).decode(errors="replace")
        raise Failure(phase, f"exit {result.returncode}\n{log}")
    return result.stdout


def json_file(path, data):
    path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n")


def path_label(path):
    return str(path.relative_to(ROOT)) if path.is_relative_to(ROOT) else str(path)


def parse_ast(text):
    root = []
    stack = [(root, None)]
    for token in AST_TOKEN.findall(text):
        if token in GROUP_END:
            node = []
            stack[-1][0].append(node)
            stack.append((node, GROUP_END[token]))
        elif token in GROUP_END.values():
            if stack[-1][1] != token:
                raise Failure("interface_check_failed", "Invalid normalized AST delimiters")
            stack.pop()
        else:
            stack[-1][0].append(token)
    if len(stack) != 1:
        raise Failure("interface_check_failed", "Unclosed normalized AST delimiter")
    return root


def external_signature(ast):
    """Record declared interfaces, including declarations absent from reflection."""
    signature = []
    names = {"main"}
    for node in parse_ast(ast):
        if not node or not isinstance(node, list):
            continue
        kind = node[0]
        if kind == "vars":
            ty = node[1]
            quals = ty[1]
        elif kind in {"block", "qualifier-only", "redeclare"}:
            quals = node[1]
        else:
            continue
        keywords = {q for q in quals if isinstance(q, str)}
        if not (keywords & STORAGE or (kind == "qualifier-only" and len(quals) > 1)):
            continue
        if kind == "vars":
            for decl in node[2:]:
                names.add(decl[0])
                signature.append([kind, ty, decl])
        elif kind == "block":
            names.add(node[2])
            members = []
            for member in node[3:]:
                if member[0] == "member":
                    for decl in member[2:]:
                        names.add(decl[0])
                        members.append(["member", member[1], decl])
                else:
                    if member[0] == "instance":
                        names.add(member[1])
                    members.append(member)
            signature.append([kind, quals, node[2], members])
        else:
            names.update(n for n in node[2:] if isinstance(n, str))
            signature.append(node)
    return signature, names


def metadata_names(context, stage):
    external = context.get("external_names", {})
    names = set(external.get("entry_points", [])) | set(external.get("attributes", []))
    names.update(context.get("configured_resources", {}))
    names.update(context.get("post_uniform_block_members", {}))
    spec = external.get({"vert": "vertex", "frag": "fragment"}[stage], {})
    for key in ("inputs", "outputs", "uniforms", "samplers"):
        names.update(spec.get(key, []))
    for key in ("uniform_blocks", "interface_blocks"):
        for block, declaration in spec.get(key, {}).items():
            names.add(block)
            names.update(declaration["members"])
            if declaration["instance"]:
                names.add(declaration["instance"])
    return {n for n in names if re.fullmatch(r"[A-Za-z_]\w*", n, re.ASCII)}


def link(compiler, directory, vulkan):
    flags = ["-V", "--target-env", "vulkan1.2", "--amb", "--aml"] if vulkan else []
    return run([compiler, *flags, "-l", "stage.vert", "stage.frag"], "compile_failed", cwd=directory)


class Bench:
    def __init__(self, args):
        self.args = args
        self.memo = {}
        self.lock = threading.Lock()

    def memoized(self, key, task):
        with self.lock:
            entry = self.memo.get(key)
            owner = entry is None
            if owner:
                entry = self.memo[key] = concurrent.futures.Future()
        if owner:
            try:
                entry.set_result(task())
            except BaseException as exc:
                entry.set_exception(exc)
        return entry.result()

    def prepare(self, version, root, source, defines, vulkan, folder, stage):
        expanded = folder / "expanded" / f"stage.{stage}"
        expanded.parent.mkdir(exist_ok=True)
        args = [self.args.mcglsl, "expand", root / source, "--root", root, "--mc-version", version]
        for key, value in sorted(defines.items()):
            args += ["--define", key if value is None else f"{key}={value}"]
        expanded.write_bytes(run(args, "expansion_failed"))
        # glslang disallows -E with -V. Supply its Vulkan built-in explicitly.
        flags = ["-DVULKAN=120"] if vulkan else []
        canonical = run([self.args.glslang, "-E", *flags, expanded], "preprocess_failed")
        # Expansion has already resolved __LINE__, __FILE__ and other macros.
        return DIRECTIVE.sub(b"", canonical)

    def normalized(self, path, version):
        flags = ["--mc-version", version] if version else []
        return run([self.args.mcglsl, "parse", path, "--ast", *flags], "interface_check_failed").decode()

    def transform(self, mode, source, version, stage, names):
        flags = ["--mc-version", version] if version else []
        pinned = ",".join(sorted(names))
        with tempfile.TemporaryDirectory(prefix="mcglsl-bench-stage-") as scratch:
            path = Path(scratch) / f"stage.{stage}"
            path.write_bytes(source)
            start = time.perf_counter_ns()
            if mode == "mcglsl-minified":
                out = run([self.args.mcglsl, "minify", path, *flags], "tool_failed")
            elif mode.startswith("mcglsl-"):
                profile = mode.removeprefix("mcglsl-")
                out = run([self.args.mcglsl, "obfuscate", path, *flags, "--profile", profile,
                           "--preserve", pinned], "tool_failed")
            elif mode.startswith("shader-minifier"):
                flags = ["--no-renaming"] if mode.endswith("no-rename") else ["--no-renaming-list", pinned]
                out = run([self.args.dotnet, self.args.shader_minifier, "--format", "text",
                           "--preserve-externals", *flags, "-o", "-", path], "tool_failed")
            else:
                # glslx selects entry points using its export keyword. Keep the
                # actual GLSL dialect/version and all declarations intact.
                adapted, count = MAIN.subn(b"export void main(", source)
                if count != 1:
                    raise Failure("adapter_failed", f"Expected one main definition, found {count}")
                path.write_bytes(adapted)
                flags = (["--disable-rewriting", "--keep-symbols", "--renaming=none"]
                         if mode.endswith("no-rewrite") else ["--renaming=none"])
                raw = run([self.args.glslx, path, "--format=json", *flags], "tool_failed")
                try:
                    shaders = json.loads(raw)["shaders"]
                    if len(shaders) != 1 or shaders[0]["name"] != "main":
                        raise ValueError("expected one output with entry main")
                    out = shaders[0]["contents"].encode()
                except (ValueError, TypeError, KeyError) as exc:
                    raise Failure("adapter_failed", str(exc)) from exc
            elapsed = time.perf_counter_ns() - start
        if not out.strip():
            raise Failure("tool_failed", "No GLSL output")
        return out, elapsed

    def measure(self, paths):
        output = run([self.args.mcglsl, "size", *paths], "measurement_failed").decode()
        sizes = []
        for line in output.splitlines():
            raw, deflate, label = line.split("\t", 2)
            if label == "total":
                continue
            sizes.append({"raw": int(raw), "deflate": int(deflate)})
        if len(sizes) != len(paths):
            raise Failure("measurement_failed", "Unexpected number of mcglsl size rows")
        return sizes

    def context(self, suite, version, backend, idx, context, root, global_defines):
        vulkan = backend == "vulkan"
        label = re.sub(r"[^\w-]", "_", context["id"], flags=re.ASCII)
        folder = self.args.out / suite / (version or "essl100") / backend / f"{idx:04}_{label}"
        folder.mkdir(parents=True, exist_ok=True)
        defines = global_defines | context.get("defines", {})
        paths = {stage: context.get(key) for stage, key in zip(STAGES, ("vertex", "fragment"))}
        row = {"suite": suite, "version": version, "backend": backend, "id": context["id"],
               "sources": paths, "defines": defines, "dir": path_label(folder), "modes": {}}
        results = row["modes"]
        artifact_paths = {}

        def save_failure(mode, failure, stage=None):
            log = folder / mode / (f"{stage}.log" if stage else "check.log")
            log.write_text(failure.log.rstrip() + "\n")
            return {"status": failure.phase, "log": path_label(log)}

        baseline = folder / "original"
        baseline.mkdir(exist_ok=True)
        try:
            if not all(paths.values()):
                raise Failure("missing_stage", "Metadata has no vertex or fragment resource")
            sources = {}
            signatures = {}
            asts = {}
            pinned = {}
            base_paths = {}
            for stage, src in paths.items():
                if version:
                    prefix = "assets/minecraft/"
                    if not src.startswith(prefix):
                        raise Failure("expansion_failed", f"Unsupported corpus namespace: {src}")
                    code = self.prepare(version, root, src.removeprefix(prefix), defines, vulkan, folder, stage)
                else:
                    code = (root / src).read_bytes()
                sources[stage] = code
                path = baseline / f"stage.{stage}"
                path.write_bytes(code)
                base_paths[stage] = path
            artifact_paths["original"] = base_paths
            if version:
                try:
                    link(self.args.glslang, folder / "expanded", vulkan)
                except Failure as exc:
                    raise Failure("expanded_compile_failed", exc.log) from exc
            try:
                link(self.args.glslang, baseline, vulkan)
            except Failure as exc:
                raise Failure("baseline_compile_failed", exc.log) from exc
            for stage, path in base_paths.items():
                asts[stage] = self.normalized(path, version)
                signatures[stage], names = external_signature(asts[stage])
                pinned[stage] = names | metadata_names(context, stage)
            results["original"] = {"status": "pass", "linked": True}
        except Failure as exc:
            results["original"] = save_failure("original", exc)
            results.update({mode: {"status": "baseline_skipped"} for mode in MODES if mode != "original"})

        if results["original"]["status"] == "pass":
            for mode in self.args.modes:
                if mode == "original":
                    continue
                target = folder / mode
                target.mkdir(exist_ok=True)
                detail = {"stages": {}}
                results[mode] = detail
                artifact_paths[mode] = {}
                for stage in STAGES:
                    source = sources[stage]
                    names = pinned[stage]
                    key = mode, version, stage, hashlib.sha256(source).digest(), tuple(sorted(names))
                    try:
                        code, elapsed = self.memoized(key, lambda: self.transform(mode, source, version, stage, names))
                    except Failure as exc:
                        detail["stages"][stage] = save_failure(mode, exc, stage)
                        continue
                    path = target / f"stage.{stage}"
                    path.write_bytes(code)
                    artifact_paths[mode][stage] = path
                    detail["stages"][stage] = {"status": "emitted", "tool_ms": round(elapsed / 1e6, 3)}
                if len(artifact_paths[mode]) != len(STAGES):
                    detail["status"] = next(st["status"] for st in detail["stages"].values()
                                            if st["status"] != "emitted")
                    continue
                try:
                    link(self.args.glslang, target, vulkan)
                    detail["linked"] = True
                    for stage, path in artifact_paths[mode].items():
                        candidate = self.normalized(path, version)
                        signature, _ = external_signature(candidate)
                        if signature != signatures[stage]:
                            raise Failure("interface_mismatch", f"{stage}\noriginal: {signatures[stage]}\noutput: {signature}")
                        if mode in {"mcglsl-minified", "glslx-no-rewrite"} and candidate != asts[stage]:
                            raise Failure("ast_mismatch", f"{stage}: normalized AST changed")
                    detail["status"] = "pass"
                except Failure as exc:
                    detail.update(save_failure(mode, exc))

        # Ineligible sizes remain inspectable per file but are never ranked.
        outputs = [(mode, stage, path) for mode, stages in artifact_paths.items() for stage, path in stages.items()]
        for (mode, stage, path), size in zip(outputs, self.measure([entry[2] for entry in outputs]) if outputs else []):
            results[mode].setdefault("stages", {}).setdefault(stage, {}).update(size | {"path": path_label(path)})
        return row


def summarize(rows, modes):
    result = {}
    for suite in sorted({row["suite"] for row in rows}):
        suite_rows = [row for row in rows if row["suite"] == suite]
        groups = {"all": suite_rows} | {
            version: [row for row in suite_rows if (row["version"] or "essl100") == version]
            for version in sorted({row["version"] or "essl100" for row in suite_rows})
        }
        result[suite] = {}
        for name, group in groups.items():
            aggregates = {}
            for mode in modes:
                attempted = [r for r in group if mode in r["modes"]]
                passed = [r for r in attempted if r["modes"][mode]["status"] == "pass"]
                comparable = [r for r in passed if r["modes"].get("mcglsl-aggressive", {}).get("status") == "pass"]

                def total(subset, key):
                    return {metric: sum(stage[metric] for r in subset for stage in r["modes"][key]["stages"].values())
                            for metric in ("raw", "deflate")}

                both = 0
                for row in comparable:
                    for stage, size in row["modes"][mode]["stages"].items():
                        base = row["modes"]["mcglsl-aggressive"]["stages"][stage]
                        both += size["raw"] < base["raw"] and size["deflate"] < base["deflate"]
                aggregates[mode] = {
                    "statuses": dict(collections.Counter(r["modes"][mode]["status"] for r in attempted)),
                    "linked": sum(r["modes"][mode].get("linked", False) for r in attempted),
                    "passed": len(passed), "total": total(passed, mode), "matched": len(comparable),
                    "matched_total": total(comparable, mode), "matched_mcglsl_aggressive": total(comparable, "mcglsl-aggressive"),
                    "stages_smaller_in_both": both,
                }
            result[suite][name] = aggregates
    return result


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    local = Path(os.environ.get("MCGLSL_BENCH_TOOLS", "/tmp/mcglsl-bench-tools"))
    cli.add_argument("--mcglsl", type=Path, default=ROOT / "target/release/mcglsl")
    cli.add_argument("--shader-minifier", type=Path, default=local / "shader-minifier/ShaderMinifier.dll")
    cli.add_argument("--dotnet", type=Path, default=local / "dotnet/dotnet")
    cli.add_argument("--glslx", type=Path, default=local / "npm/node_modules/.bin/glslx")
    cli.add_argument("--glslang", type=Path, default=Path(shutil.which("glslangValidator") or "glslangValidator"))
    cli.add_argument("--out", type=Path, default=ROOT / "out/bench")
    cli.add_argument("--reports", type=Path, default=ROOT / "reports/bench")
    cli.add_argument("--only", action="append", help="Only these Minecraft versions")
    cli.add_argument("--limit", type=int, help="Limit selected contexts per version")
    cli.add_argument("--jobs", type=int, default=min(8, os.cpu_count() or 1))
    cli.add_argument("--mode", choices=tuple(MODES), action="append")
    args = cli.parse_args()
    for key in ("mcglsl", "shader_minifier", "dotnet", "glslx", "glslang", "out", "reports"):
        setattr(args, key, getattr(args, key).resolve())
    args.modes = list(dict.fromkeys(["original", *(args.mode or MODES)]))
    args.reports.mkdir(parents=True, exist_ok=True)
    bench = Bench(args)
    inputs = []
    inventory = {}
    for path in sorted((ROOT / "data/minecraft").glob("*.json")):
        data = json.loads(path.read_text())
        version = data["minecraft_version"]
        if args.only and version not in args.only:
            continue
        root = ROOT / "vanilla-shaders/vanilla" / f"v{version.replace('.', '-')}"
        available = data["contexts"]
        inventory[version] = {
            "contexts": len(available),
            "shader_files": sum(p.suffix in {".vsh", ".fsh", ".glsl"} for p in (root / "shaders").rglob("*")),
            "unreferenced_stage_files": data.get("unreferenced_stage_files", []),
        }
        # Match the repository's existing compiler harness backend selection.
        backend = "vulkan" if data["preprocessing"]["directive"] == "include" else "opengl"
        global_defines = next(b.get("global_defines", {}) for b in data["backends"] if b["id"] == backend)
        for idx, context in enumerate(available[:args.limit]):
            inputs.append(("minecraft", version, backend, idx, context, root, global_defines))
    if not inputs:
        cli.error("no selected Minecraft contexts")
    controls = ROOT / "tools/bench/fixtures"
    for idx, vert in enumerate(sorted(controls.glob("*.vert"))):
        fragment = vert.with_suffix(".frag")
        inputs.append(("control", None, "opengl", idx,
                       {"id": vert.stem, "vertex": vert.name, "fragment": fragment.name}, controls, {}))
    started = time.monotonic()
    rows = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as pool:
        for row in pool.map(lambda fields: bench.context(*fields), inputs):
            rows.append(row)
            if len(rows) % 50 == 0 or len(rows) == len(inputs):
                print(f"Checked {len(rows)}/{len(inputs)} contexts", flush=True)
    versions = {
        "mcglsl_sha256": hashlib.sha256(args.mcglsl.read_bytes()).hexdigest(),
        "glslang": run([args.glslang, "--version"], "version").decode().splitlines()[0],
        "libdeflate": "1.26 via libdeflater 1.26.1; raw DEFLATE level 12 via mcglsl size",
    }
    if any(m.startswith("shader-minifier") for m in args.modes):
        versions["shader_minifier"] = {
            "source_tag": "1.6.1", "commit": "41175b0f5083e4d1ad5a1e7dc5c6093569f054c3",
            "license": "Apache-2.0",
            "version_banner": run([args.dotnet, args.shader_minifier, "--version"], "version").decode().strip(),
            "dotnet_sdk": run([args.dotnet, "--version"], "version").decode().strip(),
            "dll_sha256": hashlib.sha256(args.shader_minifier.read_bytes()).hexdigest(),
        }
    if any(m.startswith("glslx") for m in args.modes):
        versions["glslx"] = {"version": "0.4.5", "commit": "3876ed3c21ec16a1dc86adaf51c4f9c6789437db",
                             "license": "MIT", "bin_sha256": hashlib.sha256(args.glslx.read_bytes()).hexdigest()}
    data = {"schema": 1, "elapsed_seconds": round(time.monotonic() - started, 2), "tools": versions,
            "modes": {m: MODES[m] for m in args.modes}, "inventory": inventory,
            "aggregates": summarize(rows, args.modes), "contexts": rows}
    json_file(args.reports / "summary.json", data)


if __name__ == "__main__":
    main()
