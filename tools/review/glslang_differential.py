"""Differential compiler check for upstream glslang's top-level GLSL stage tests."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import subprocess


def run(command):
    return subprocess.run(command, capture_output=True, timeout=30)


def check(path, cli, output):
    stage = path.suffix[1:]
    case = output / path.name
    case.mkdir(parents=True, exist_ok=True)
    # The file extension selects standalone-stage mode in the Rust CLI.
    # Shader-stage-specific compilation always uses the real stage below.
    source = case / ("input." + {"tesc": "vert", "tese": "vert"}.get(stage, stage))
    source.write_bytes(path.read_bytes())
    compile_stage = ["glslangValidator", "-S", stage]
    desktop = run([*compile_stage, source]).returncode == 0
    module_command = None
    for environment in (["-G"], ["-V", "--target-env", "vulkan1.3"]):
        args = [*compile_stage, *environment, "-g0", "--auto-map-locations", "--auto-map-bindings"]
        if run([*args, source, "-o", case / "original.spv"]).returncode == 0:
            module_command = args
            break

    result = {"file": path.name, "desktop": desktop, "module_flags": module_command}
    if not desktop and module_command is None:
        return dict(result, status="baseline rejected")
    transformed = run([cli, "obfuscate", source, "--profile", "aggressive"])
    if transformed.returncode:
        (case / "diagnostics.txt").write_bytes(transformed.stderr)
        return dict(result, status="crate rejected")

    shader = case / ("output." + stage)
    shader.write_bytes(transformed.stdout)
    commands = [[*compile_stage, shader]] if desktop else []
    if module_command:
        commands.append([*module_command, shader, "-o", case / "output.spv"])
    for command in commands:
        r = run(command)
        if r.returncode:
            (case / "compiler.log").write_bytes(r.stdout + r.stderr)
            return dict(result, status="compile divergence")

    if module_command is None:
        return dict(result, status="desktop compilation only")
    if (case / "original.spv").read_bytes() == (case / "output.spv").read_bytes():
        return dict(result, status="identical module")
    for variant in ["original", "output"]:
        r = run(["spirv-opt", "-O", "--compact-ids", case / f"{variant}.spv", "-o", case / f"{variant}.opt"])
        if r.returncode:
            (case / "optimizer.log").write_bytes(r.stdout + r.stderr)
            return dict(result, status="optimizer rejected module")
    equal = (case / "original.opt").read_bytes() == (case / "output.opt").read_bytes()
    return dict(result, status="identical optimized module" if equal else "different optimized module")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("test_directory", type=Path)
    parser.add_argument("--cli", type=Path, default=Path("target/release/mcglsl"))
    parser.add_argument("--out", type=Path, default=Path("out/review/glslang"))
    parser.add_argument("--jobs", type=int, default=6)
    parser.add_argument("--pattern", default="*", help="restrict filenames, e.g. 'spv.*'")
    args = parser.parse_args()
    files = sorted(p for p in args.test_directory.glob(args.pattern)
                   if p.suffix in {".vert", ".frag", ".comp", ".geom", ".tesc", ".tese"})
    if not files:
        parser.error("no GLSL stage files in the supplied Test directory")
    args.out.mkdir(parents=True, exist_ok=True)
    failures = 0
    with ThreadPoolExecutor(args.jobs) as pool, (args.out / "results.jsonl").open("w") as report:
        for result in pool.map(lambda p: check(p, args.cli.resolve(), args.out), files):
            print(json.dumps(result), file=report, flush=True)
            failures += result["status"] in {"compile divergence", "different optimized module"}
    return int(failures != 0)


if __name__ == "__main__":
    raise SystemExit(main())
