#!/usr/bin/env python3
"""Build shader packs, run isolated Minecraft clients and summarize their logs."""

import argparse
import fcntl
import hashlib
import json
import math
import os
import re
import shutil
import signal
import subprocess
import sys
import time
from contextlib import nullcontext
from pathlib import Path

from analyze import PROBE, analyze, compare, save_json, write_summary
from pack import CORPUS, PACKS, ROOT, TRACE_MARKER, VERSIONS, build_pack, folder_name, version_id
from world import FRAME_SIZE, WORLD_VERSIONS, prepare_world, screenshot_evidence

REPORTS = ROOT / "reports" / "runtime"
LAUNCHER = ROOT / "mc-test-resource-pack" / "script.py"
CACHED_LAUNCHER = Path(__file__).with_name("cached_launcher.py")
STARTUP_OK = {"startup_pass", "startup_warnings", "world_pass", "world_warnings"}
MARKER = re.compile(rb"(?m)^// " + TRACE_MARKER.encode() + rb" ([a-z0-9_./-]+)\s*$")
PROBE_PATH = re.compile(r"\b" + PROBE + r" ([a-z0-9_./-]+\.(?:vsh|fsh|glsl))\b")
PROBE_GROUPS = {"vertex": ".vsh", "fragment": ".fsh", "include": ".glsl"}
VARIANTS = ("original", "minified", "obfuscated",
            "obfuscated-conservative", "obfuscated-balanced", "obfuscated-aggressive")


def discover():
    return sorted(
        (path.parent.name for path in CORPUS.glob("*/shaders") if path.is_dir()),
        key=lambda name: [int(part) if part.isdigit() else part for part in re.split(r"(\d+)", name)],
    )


def file_sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def path_label(path):
    return str(path.relative_to(ROOT)) if path.is_relative_to(ROOT) else str(path)


def stop_group(process, sig):
    try:
        os.killpg(process.pid, sig)
    except ProcessLookupError:
        pass


def stop_client(process):
    stop_group(process, signal.SIGTERM)
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        pass
    # A wrapper can exit before its children.
    stop_group(process, signal.SIGKILL)
    process.wait()


def run_client(work, version, pack, log, timeout, headless, dumps, *, cached=False, world=None, frames=None,
               display_number=99):
    launcher = work / "script.py"
    shutil.copy2(LAUNCHER, launcher)
    command = [sys.executable]
    if cached:
        python = work / ".minecraft" / ".venv" / "bin" / "python"
        if python.is_file():
            command[0] = str(python)
        command.extend([str(CACHED_LAUNCHER), str(launcher), str(CACHED_LAUNCHER.with_name("versions.json"))])
    else:
        command.append(str(launcher))
    command.extend([str(pack), "--version", version, "--full-log"])
    if world:
        command.extend(["--keep-open"])
        command = [sys.executable, str(Path(__file__).with_name("world.py")), str(log), str(frames), *command]
    if headless:
        width, height = FRAME_SIZE if world else (1280, 720)
        command = ["xvfb-run", "-a", "-n", str(display_number), "-s", f"-screen 0 {width}x{height}x24", *command]
    env = os.environ.copy()
    env["XDG_CACHE_HOME"] = str(work / "cache")
    if world:
        env["MC_GLSL_RUNTIME_QUICK_PLAY"] = world
    if dumps is not None:
        env["MESA_SHADER_DUMP_PATH"] = str(dumps)
        env["MESA_SHADER_CACHE_DISABLE"] = "true"
    if headless:
        env["LIBGL_ALWAYS_SOFTWARE"] = "true"
        # Keep SDL on the virtual display when invoked from a Wayland session.
        env["SDL_VIDEODRIVER"] = "x11"
    with log.open("wb") as output:
        process = subprocess.Popen(
            command, cwd=work, env=env, stdout=output, stderr=subprocess.STDOUT,
            stdin=subprocess.DEVNULL, start_new_session=True,
        )
        try:
            return process.wait(timeout=timeout), False
        except subprocess.TimeoutExpired:
            stop_client(process)
            return process.returncode, True
        except BaseException:
            stop_client(process)
            raise


def collect_coverage(directory, stages, includes):
    observed = {}
    for dump in sorted(directory.iterdir()):
        if not dump.is_file():
            continue
        for marker in set(MARKER.findall(dump.read_bytes())):
            observed.setdefault(marker.decode("ascii"), []).append(dump.name)
    return {
        "method": "mesa_glsl_source_dump",
        "dump_count": sum(path.is_file() for path in directory.iterdir()),
        "stages": sorted(observed.keys() & set(stages)),
        "includes": sorted(observed.keys() & set(includes)),
        "unobserved_stages": sorted(set(stages) - observed.keys()),
        "unobserved_includes": sorted(set(includes) - observed.keys()),
        "evidence": observed,
    }


def probe_paths(diagnostics, files):
    observed = set()
    for diagnostic in diagnostics:
        if diagnostic["category"] == "glsl_compile":
            # shaderc prints #error text as space-separated tokens.
            message = re.sub(r"\s*([/.-])\s*", r"\1", diagnostic["message"])
            observed.update(PROBE_PATH.findall(message))
    return sorted(observed.intersection(files))


def input_folder(args, folder, version):
    if not args.input:
        return CORPUS / folder / "shaders"
    root = Path(args.input.replace("{version}", folder).replace("{id}", version)).resolve()
    if "{version}" not in args.input and "{id}" not in args.input:
        version_dir = root / folder
        if (version_dir / args.variant).is_dir():
            return version_dir / args.variant
        if version_dir.is_dir():
            return version_dir
    return root


def run_variant(args, work, folder):
    version = folder
    variant = args.run_name
    result_dir = REPORTS / folder / variant
    result_dir.mkdir(parents=True, exist_ok=True)
    log = result_dir / "log.txt"
    pack = PACKS / folder / f"{variant}.zip"
    started = time.monotonic()
    result = {
        "version": version, "variant": variant, "source_variant": args.variant, "status": "input_error",
        "scenario": args.world_scene or "title_screen",
        "pack_applied": False, "diagnostics": [], "log": path_label(log),
    }
    if args.label:
        result["run_variant"] = f"{args.variant}-{args.label}"
    log.write_text("", encoding="utf-8")
    try:
        version = version_id(folder)
        result["version"] = version
        source = input_folder(args, folder, version)
        result["input"] = path_label(source)
        result["pack_version"] = VERSIONS[version]["pack_version"]
        vanilla = CORPUS / folder / "shaders"
        files = build_pack(
            version, source, pack, baseline=None if args.overlay else vanilla, probe=args.probe,
            probe_suffix=PROBE_GROUPS.get(args.probe_group), trace=args.trace,
        )
        stages = [name for name in files if name.endswith((".vsh", ".fsh"))]
        includes = [name for name in files if name.endswith(".glsl")]
        if args.overlay:
            result["overlay"] = True
        result.update(
            pack=path_label(pack), pack_sha256=file_sha256(pack),
            packed_stages=stages, packed_includes=includes,
            launcher_sha256=file_sha256(LAUNCHER), timeout_seconds=args.timeout,
            display="xvfb" if args.headless else "session",
            software_opengl_requested=args.headless, cached_client=args.cached,
        )
        dumps = None
        if args.trace:
            dumps = result_dir / "mesa-dumps"
            if dumps.exists():
                shutil.rmtree(dumps)
            dumps.mkdir()
        frames = None
        if args.world:
            frames = result_dir / "screenshots"
            frames.mkdir(exist_ok=True)
            for frame in frames.glob("frame-*.png"):
                frame.unlink()
        result["status"] = "launcher_error"
        scene = prepare_world(work / ".minecraft", version, glowing=args.glowing) if args.world else nullcontext()
        with scene as world:
            exit_code, timed_out = run_client(
                work, version, pack, log, args.timeout, args.headless, dumps, cached=args.cached,
                world=world, frames=frames, display_number=args.display_number,
            )
        output = log.read_text(encoding="utf-8", errors="replace")
        result.update(analyze(output, exit_code, timed_out, world=args.world), exit_code=exit_code, timed_out=timed_out)
        if frames:
            try:
                baseline = None
                if args.variant != "original":
                    baseline = REPORTS / folder / f"{args.world_scene}-{'trace' if args.trace else 'original'}" / "screenshots"
                elif args.glowing and args.trace:
                    baseline = REPORTS / folder / f"{args.world_scene}-original" / "screenshots"
                minified = None
                if args.variant.startswith("obfuscated"):
                    minified_name = "trace-minified" if args.trace else "minified"
                    minified = REPORTS / folder / f"{args.world_scene}-{minified_name}" / "screenshots"
                previous = None
                if args.label:
                    previous_name = f"trace-{args.variant}" if args.trace else args.variant
                    if args.previous_label:
                        previous_name += f"-{args.previous_label}"
                    previous = REPORTS / folder / f"{args.world_scene}-{previous_name}" / "screenshots"
                result["screenshots"] = screenshot_evidence(frames, baseline, minified, previous)
            except (OSError, ValueError, subprocess.SubprocessError) as error:
                result["screenshot_error"] = str(error)
                if result["status"] in STARTUP_OK:
                    result["status"] = "screenshot_error"
        if dumps is not None:
            result["coverage"] = collect_coverage(dumps, stages, includes)
        if args.probe or args.probe_group:
            observed = probe_paths(result["diagnostics"], files)
            result["probe"] = {
                "file": args.probe,
                "group": args.probe_group,
                "compiler_marker": bool(observed),
                "observed": observed,
            }
    except (OSError, ValueError) as error:
        result["error"] = str(error)
        with log.open("a", encoding="utf-8") as output:
            output.write(f"mc-runtime: {error}\n")
    if args.variant != "original" and not (args.probe or args.probe_group):
        baseline = "trace" if args.trace else "original"
        if args.world:
            baseline = f"{args.world_scene}-{baseline}"
        baseline_path = REPORTS / folder / baseline / "result.json"
        baseline = json.loads(baseline_path.read_text(encoding="utf-8")) if baseline_path.is_file() else None
        result["comparison"] = compare(result, baseline)
    result["duration_seconds"] = round(time.monotonic() - started, 2)
    save_json(result_dir / "result.json", result)
    print(f"{result['version']} {variant}: {result['status']} ({path_label(log)})", flush=True)
    if args.probe or args.probe_group:
        return result.get("probe", {}).get("compiler_marker", False)
    if args.trace:
        coverage = result.get("coverage", {})
        if not (coverage.get("stages") or (args.overlay and coverage.get("includes"))):
            return False
    if "comparison" in result:
        comparison = result["comparison"]
        if comparison["baseline_status"] not in STARTUP_OK or comparison["new_diagnostics"]:
            return False
    return result["status"] in STARTUP_OK


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", action="append", help="version ID or corpus folder, repeatable; defaults to all")
    parser.add_argument("--variant", choices=VARIANTS, default="original")
    parser.add_argument("--label", help="suffix for transformed run artifacts, preserving earlier runs")
    parser.add_argument("--previous-label", help="compare world screenshots against this earlier run label")
    parser.add_argument("--input", help="shader or corpus output directory; supports {version} and {id} placeholders")
    parser.add_argument("--overlay", action="store_true", help="ship only supplied shader resources over the client's vanilla assets")
    parser.add_argument("--work-dir", type=Path, default=PACKS / ".launcher", help="dedicated launcher and client cache")
    parser.add_argument("--timeout", type=float, default=540, help="seconds per run, including installation")
    parser.add_argument("--headless", action="store_true", help="use Linux Xvfb and software OpenGL")
    parser.add_argument("--display-number", type=int, default=99, help="first Xvfb display number to try")
    parser.add_argument("--cached", action="store_true", help="use a complete existing client cache without running the installer")
    parser.add_argument("--no-summary", action="store_true", help="defer summary generation until concurrent runs finish")
    parser.add_argument("--world", action="store_true", help=f"render a fixed Fabulous graphics scene ({', '.join(WORLD_VERSIONS)})")
    parser.add_argument("--glowing", action="store_true", help="add a glowing entity to the world scene and use separate results")
    tools = parser.add_mutually_exclusive_group()
    tools.add_argument("--trace", action="store_true", help="annotate sources with comments and collect Mesa GLSL dumps")
    tools.add_argument("--probe", help="append a deliberate compiler error to one shader path")
    tools.add_argument("--probe-group", choices=PROBE_GROUPS, help="identify compiler visits using errors in one stage or in includes")
    tools.add_argument("--summarize", action="store_true", help="regenerate summaries from saved results")
    args = parser.parse_args()
    folders = discover()
    if not folders:
        parser.error(f"no version directories containing shaders under {CORPUS}")
    if args.summarize:
        write_summary(REPORTS, folders)
        return 0
    if not math.isfinite(args.timeout) or args.timeout <= 0:
        parser.error("--timeout must be finite and positive")
    if args.display_number < 1:
        parser.error("--display-number must be positive")
    if args.variant != "original" and not args.input:
        parser.error("transformed variants require --input")
    if args.variant == "original" and args.input:
        parser.error("original baseline, trace and probe runs use the vanilla corpus")
    if args.overlay and not args.input:
        parser.error("--overlay requires --input")
    if args.label and (args.variant == "original" or not re.fullmatch(r"[a-z0-9]+(?:-[a-z0-9]+)*", args.label)):
        parser.error("--label requires a transformed variant and lowercase alphanumeric segments")
    if args.label and f"{args.variant}-{args.label}" in VARIANTS:
        parser.error("--label conflicts with an existing variant name")
    if args.previous_label and (not args.world or not args.label or args.label == args.previous_label
                                or not re.fullmatch(r"[a-z0-9]+(?:-[a-z0-9]+)*", args.previous_label)):
        parser.error("--previous-label requires --world and a distinct, lowercase alphanumeric run label")
    if args.world and (not args.headless or not args.cached or args.probe or args.probe_group):
        parser.error("--world requires --headless and --cached and supports --trace")
    if args.world and not shutil.which("ffmpeg"):
        parser.error("--world requires ffmpeg for frame capture and comparison")
    if args.glowing and not args.world:
        parser.error("--glowing requires --world")
    instrumentation = ""
    if args.trace:
        instrumentation = "trace"
    elif args.probe_group:
        instrumentation = f"probe-{args.probe_group}"
    elif args.probe:
        instrumentation = "probe-" + hashlib.sha256(args.probe.encode()).hexdigest()[:12]
    args.run_name = f"{args.variant}-{args.label}" if args.label else args.variant
    if instrumentation:
        args.run_name = instrumentation if args.variant == "original" else f"{instrumentation}-{args.run_name}"
    args.world_scene = None
    if args.world:
        args.world_scene = "world-glowing" if args.glowing else "world"
        args.run_name = f"{args.world_scene}-{args.run_name}"
        if not args.glowing:
            args.version = args.version or WORLD_VERSIONS
    if args.version:
        try:
            selected = {folder_name(version_id(item)) for item in args.version}
        except ValueError as error:
            parser.error(str(error))
        if missing := selected.difference(folders):
            parser.error(f"version directories missing from corpus: {', '.join(sorted(missing))}")
        folders_to_run = [folder for folder in folders if folder in selected]
        if args.world and not args.glowing and selected.difference(folder_name(version) for version in WORLD_VERSIONS):
            parser.error(f"--world currently supports Minecraft {', '.join(WORLD_VERSIONS)}")
    else:
        folders_to_run = folders
    work = args.work_dir.resolve()
    game_dir = work / ".minecraft"
    primary = (Path.home() / ".minecraft").resolve()
    if work.is_relative_to(CORPUS.resolve()) or game_dir.resolve().is_relative_to(primary):
        parser.error("--work-dir must be separate from the vanilla corpus and primary Minecraft installation")
    work.mkdir(parents=True, exist_ok=True)
    if game_dir.is_symlink() or (work / "script.py").is_symlink():
        parser.error("launcher cache .minecraft and script.py cannot be symbolic links")
    with (work / "run.lock").open("a", encoding="utf-8") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            parser.error(f"another run is using {work}")
        success = True
        for folder in folders_to_run:
            success = run_variant(args, work, folder) and success
        if not args.no_summary:
            write_summary(REPORTS, folders)
        return 0 if success else 1


if __name__ == "__main__":
    raise SystemExit(main())
