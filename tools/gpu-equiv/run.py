#!/usr/bin/env python3
"""Compare vanilla OpenGL vertex/fragment pairs on a headless driver."""
import argparse
from collections import Counter
import ctypes as c
from functools import lru_cache
import hashlib
import json
import math
import os
from pathlib import Path
import re
import statistics as stats
import subprocess
import sys
import time

from prepare import asset_path, expand

ROOT = Path(__file__).resolve().parents[2]
HERE = Path(__file__).resolve().parent
VARIANTS = ("minified", "obfuscated-conservative", "obfuscated-balanced", "obfuscated-aggressive")


class Programs(c.Structure):
    _fields_ = [("render", c.c_uint), ("feedback", c.c_uint)]


class Comparison(c.Structure):
    _fields_ = [(name, c.c_int) for name in (
        "written_pixels", "differing_pixels", "differing_color_words", "differing_depth_words",
        "captured_vertices", "captured_vertex_words", "differing_vertices", "differing_vertex_words",
        "nonfinite_word_differences",
    )] + [(name, c.c_uint32) for name in ("max_ulp", "max_color_ulp", "max_depth_ulp", "max_vertex_ulp")]

    def as_dict(self):
        return {name: getattr(self, name) for name, _ in self._fields_}


class DriverError(Exception):
    pass


class Driver:
    def __init__(self, work, allow_software):
        os.environ.setdefault("__GL_SHADER_DISK_CACHE", "0")
        os.environ.setdefault("MESA_SHADER_CACHE_DISABLE", "true")
        library = work / "runner.so"
        subprocess.run([
            "cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-O2", "-fPIC", "-shared",
            str(HERE / "runner.c"), str(HERE / "fixture.c"), "-o", str(library), "-lEGL", "-lGL",
        ], check=True, timeout=30)
        lib = self.lib = c.CDLL(str(library))
        program = c.POINTER(Programs)
        string = c.c_char_p
        integer = c.c_int
        lib.gpu_init.argtypes = [integer]
        lib.gpu_init.restype = string
        lib.gpu_error.restype = string
        lib.gpu_link.argtypes = [string, string, string, string, program]
        lib.gpu_link.restype = integer
        lib.gpu_delete.argtypes = [program]
        lib.gpu_delete.restype = None
        lib.gpu_compare.argtypes = [program, program, integer, c.c_uint, integer, string, c.POINTER(Comparison)]
        lib.gpu_compare.restype = string
        lib.gpu_time.argtypes = [program, program, integer, c.c_uint, integer, integer, integer, integer,
                                 c.POINTER(c.c_uint64), c.POINTER(c.c_uint64)]
        lib.gpu_time.restype = string
        lib.gpu_binary.argtypes = [program, program, c.POINTER(integer)]
        lib.gpu_binary.restype = string
        lib.gpu_fragments.argtypes = [program, integer, c.c_uint, integer]
        lib.gpu_fragments.restype = integer
        device = lib.gpu_init(allow_software)
        if not device:
            raise DriverError(lib.gpu_error().decode("utf-8", "replace"))
        self.renderer = device.decode()

    @staticmethod
    def check(error):
        if error:
            raise DriverError(error.decode("utf-8", "replace"))

    def link(self, sources, attrs, mapping=b""):
        program = Programs()
        if not self.lib.gpu_link(*sources, attrs, mapping, program):
            self.check(self.lib.gpu_error())
        return program

    def compare(self, a, b, kind, seed, width, mapping):
        result = Comparison()
        self.check(self.lib.gpu_compare(a, b, kind, seed, width, mapping, result))
        return result.as_dict()

    def binary(self, a, b):
        fields = (c.c_int * 5)()
        try:
            self.check(self.lib.gpu_binary(a, b, fields))
        except DriverError as err:
            return {"status": "unavailable", "reason": str(err)}
        return dict(status="identical" if fields[2] else "differs",
                    original_bytes=fields[0], variant_bytes=fields[1],
                    original_format=fields[3], variant_format=fields[4])

    def timing(self, a, b, kind, seed, width, count, batch, order=0):
        for factor in (1, 4, 16):
            draws = batch * factor
            first, second = (c.c_uint64 * count)(), (c.c_uint64 * count)()
            self.check(self.lib.gpu_time(a, b, kind, seed, width, count, draws, order, first, second))
            if all(first) and all(second):
                return timing_stats(list(first), list(second), draws)
        raise DriverError("elapsed timer returned a zero duration after increasing batch size")

    def fragments(self, program, kind, seed, width):
        count = self.lib.gpu_fragments(program, kind, seed, width)
        if count < 0:
            self.check(self.lib.gpu_error())
        return count


def timing_stats(first, second, batch):
    if any(value <= 0 for value in (*first, *second)):
        raise DriverError("elapsed timer returned a zero duration")
    paired = sorted(b / a for a, b in zip(first, second))
    center = stats.median(paired)
    mad = stats.median(abs(ratio - center) for ratio in paired)
    # Distribution-free 95% interval for the median, assuming independent pairs.
    # GPU samples can be autocorrelated, so positive signals need separate reruns.
    n = len(paired)
    tail = 0
    rank = 0
    for k in range(n // 2):
        tail += math.comb(n, k)
        if tail * 40 > (1 << n):
            break
        rank = k + 1
    original, variant = stats.median(first) / batch, stats.median(second) / batch
    return dict(original_median_ns=original, variant_median_ns=variant, median_ratio=variant / original,
                paired_median_ratio=center, paired_mad_ratio=mad, paired_median_ci95=[paired[rank - 1], paired[-rank]],
                original_samples_ns=first, variant_samples_ns=second, draws_per_sample=batch)


def slower(timing, extra_noise=0.0):
    return (timing["paired_median_ci95"][0] > 1 + extra_noise and
            timing["paired_median_ratio"] > 1 + max(3 * 1.4826 * timing["paired_mad_ratio"], extra_noise))


def measure_seed(driver, a, b, kind, seed, args):
    try:
        result = driver.timing(a, b, kind, seed, args.timing_size, args.samples, args.batch)
        result["status"] = "within_noise"
        if slower(result):
            # Same workload, reversed start order and separately warmed queues.
            # A/A control establishes observed drift on the very same original.
            control = driver.timing(a, a, kind, seed, args.timing_size, args.confirm_samples, args.batch, order=1)
            result["control"] = control
            low, high = control["paired_median_ci95"]
            noise = max(abs(low - 1), abs(high - 1), 3 * 1.4826 * control["paired_mad_ratio"])
            result["control_noise_ratio"] = noise
            reruns = [driver.timing(a, b, kind, seed, args.timing_size,
                                    args.confirm_samples, args.batch, order=order) for order in (1, 0)]
            result["confirmation"] = reruns
            result["status"] = "confirmed_slower" if all(slower(r, noise) for r in [result, *reruns]) else "unconfirmed_signal"
        return result
    except DriverError as err:
        return {"status": "unavailable", "reason": str(err)}


def measure(driver, a, b, kind, args):
    if args.no_timing:
        return {"status": "skipped", "reason": "--no-timing"}
    fixtures = [dict(seed=seed, **measure_seed(driver, a, b, kind, seed, args))
                for seed in (args.seed, args.seed ^ 1)]
    statuses = {fixture["status"] for fixture in fixtures}
    status = next(x for x in ("confirmed_slower", "unconfirmed_signal", "unavailable", "within_noise") if x in statuses)
    ratios = [fixture["median_ratio"] for fixture in fixtures if "median_ratio" in fixture]
    mads = [fixture["paired_mad_ratio"] for fixture in fixtures if "paired_mad_ratio" in fixture]
    result = dict(status=status, fixtures=fixtures)
    if ratios:
        result.update(median_ratio=stats.median(ratios), paired_mad_ratio=max(mads))
    return result


def fixture_kind(context, sources):
    vertex = Path(context["vertex"]).stem
    if vertex == "animate_sprite":
        return 2
    if vertex == "rendertype_clouds" and b"CloudFaces" in sources[0]:
        return 3
    if b"gl_PointSize" in sources[0]:
        return 4
    if context["kind"] == "post" and b"gl_VertexID" not in sources[0]:
        return 1
    return 0


def resolve_inputs(args, version, context, variant):
    directory = "v" + version.replace(".", "-")
    if variant == "original":
        root = args.vanilla / directory
    else:
        root = args.corpus / directory / variant
    defines = tuple(sorted(context["defines"].items(), key=lambda entry: entry[1] is None))
    startup = context.get("compile_trigger") == "vanilla_only_startup"
    return tuple(expand(root, context[stage], version, defines, startup) for stage in ("vertex", "fragment"))



@lru_cache(maxsize=128)
def stage_varying_maps(path):
    by_file = {}
    for symbol in json.loads(path.read_text())["symbols"]:
        if symbol["kind"] != "varying" or not symbol["new"]:
            continue
        for file in symbol["files"]:
            names = by_file.setdefault(file, {})
            names.setdefault(symbol["new"], set()).add(symbol["old"])
    return by_file


def varying_map(args, version, context, variant):
    if variant == "minified":
        return b""
    folder = args.corpus / ("v" + version.replace(".", "-"))
    path = folder / f"{variant}.map.json"
    if not path.is_file():
        if variant == "obfuscated-aggressive":
            raise ValueError(f"missing varying identity map: {path}")
        return b""
    by_file = stage_varying_maps(path)
    names = by_file.get("minecraft:" + asset_path(context["vertex"]), {})
    vertex_outputs = set(context["external_names"]["vertex"]["outputs"])
    entries = []
    for new, old in sorted(names.items()):
        old = old & vertex_outputs
        if not old:
            continue
        if len(old) != 1:
            raise ValueError(f"varying identity is ambiguous for {new}: {sorted(old)}")
        entries.append(f"{new}\t{next(iter(old))}\n")
    return "".join(entries).encode()

def file_key(context):
    return re.sub(r"[^a-zA-Z0-9._-]", "_", context["id"]) + "-" + hashlib.sha256(context["id"].encode()).hexdigest()[:8]


def dump_sources(args, version, context, variant, sources):
    dest = args.work / "cases" / version / file_key(context) / variant
    dest.mkdir(parents=True, exist_ok=True)
    for stage, source in zip(("vert", "frag"), sources):
        (dest / f"stage.{stage}").write_bytes(source)
    return str(dest.relative_to(ROOT)) if dest.is_relative_to(ROOT) else str(dest)


def compare_context(driver, args, version, context, originals, comparisons):
    entry = {k: context[k] for k in ("id", "vertex", "fragment", "defines", "kind", "compile_trigger")}
    entry["original"] = {}
    entry["variants"] = {}
    bindings = context.get("vertex_bindings", {})
    names = [name for slot in sorted(bindings, key=int) for name in bindings[slot]["attributes"]]
    if not names:
        names = context["external_names"]["attributes"]
    attrs = "\n".join(names).encode()
    entry["vertex_attributes"] = names
    try:
        sources = resolve_inputs(args, version, context, "original")
        kind = fixture_kind(context, sources)
        for variant in VARIANTS:
            try:
                candidate = resolve_inputs(args, version, context, variant)
                mapping = varying_map(args, version, context, variant)
            except (ValueError, OSError) as err:
                entry["variants"][variant] = {"status": "not_runnable", "reason": f"preparing variant: {err}"}
                continue
            entry["variants"][variant] = (candidate, mapping)
    except (ValueError, OSError) as err:
        return skip(entry, f"preparing original: {err}")
    entry["fixture"] = ("grid", "legacy_post_grid", "sprite", "cloud_quads", "points")[kind]

    def key_for(pair):
        return tuple(hashlib.sha256(stage).digest() for stage in pair)

    identity = (key_for(sources), attrs, kind)
    candidates = {v: x for v, x in entry["variants"].items() if isinstance(x, tuple)}
    required = {v: (identity, key_for(pair), mapping) for v, (pair, mapping) in candidates.items()}
    if identity in originals and all(key in comparisons for key in required.values()):
        entry["original"] = originals[identity]
        entry["variants"].update({v: comparisons[k] for v, k in required.items()})
        return entry
    try:
        a = driver.link(sources, attrs)
        entry["original"] = {"status": "linked"}
    except DriverError as err:
        skip(entry, f"original: {err}")
        entry["original"]["sources"] = dump_sources(args, version, context, "original", sources)
        return entry
    try:
        try:
            entry["original"]["surviving_samples_at_timing_resolution"] = {
                str(seed): driver.fragments(a, kind, seed, args.timing_size) for seed in (args.seed, args.seed ^ 1)
            }
        except DriverError as err:
            entry["original"]["coverage_error"] = str(err)
        originals[identity] = entry["original"]
        for variant, (candidate, mapping) in candidates.items():
            if required[variant] in comparisons:
                entry["variants"][variant] = comparisons[required[variant]]
                continue
            b = None
            result = {}
            try:
                b = driver.link(candidate, attrs, mapping)
                comparison = [dict(seed=seed, **driver.compare(a, b, kind, seed, args.size, mapping))
                              for seed in (args.seed, args.seed ^ 1)]
                result["fixtures"] = comparison
                result["binary"] = driver.binary(a, b)
                if any(row["differing_pixels"] or row["differing_vertices"] for row in comparison):
                    result["status"] = "differs"
                elif not any(row["written_pixels"] for row in comparison):
                    result["status"] = "not_runnable"
                    result["reason"] = "no framebuffer writes from the original in either fixture (vertex matched)"
                else:
                    result["status"] = "identical"
                result["timing"] = measure(driver, a, b, kind, args)
            except DriverError as err:
                result.update(status="not_runnable", reason=f"variant or comparison: {err}")
            finally:
                if b:
                    driver.lib.gpu_delete(b)
            if result["status"] == "differs" or result["status"] == "not_runnable" or (
                    result.get("timing", {}).get("status") == "confirmed_slower"):
                result["original_sources"] = dump_sources(args, version, context, "original", sources)
                result["variant_sources"] = dump_sources(args, version, context, variant, candidate)
            entry["variants"][variant] = result
            comparisons[required[variant]] = result
    finally:
        driver.lib.gpu_delete(a)
    return entry


def skip(entry, reason):
    entry["original"] = {"status": "not_runnable", "reason": reason}
    entry["variants"] = {v: {"status": "not_runnable", "reason": reason} for v in VARIANTS}
    return entry


def aggregate(entries):
    tables = {}
    for variant in VARIANTS:
        rows = [entry["variants"][variant] for entry in entries]
        ratios = [row["timing"]["median_ratio"] for row in rows if "median_ratio" in row.get("timing", {})]
        equivalence = Counter(row["status"] for row in rows)
        binary = Counter(row.get("binary", {}).get("status", "unavailable") for row in rows)
        timing = Counter(row.get("timing", {}).get("status", "unavailable") for row in rows)
        tables[variant] = dict(equivalence=equivalence, binary=binary, timing=timing,
                               median_context_timing_ratio=stats.median(ratios) if ratios else None)
    return tables


def timing_artifacts(report, work):
    """Deduplicate raw query arrays outside the committed summary."""
    samples = {}

    def visit(value):
        if isinstance(value, dict):
            output = {}
            for key, datum in value.items():
                if key not in ("original_samples_ns", "variant_samples_ns"):
                    output[key] = visit(datum)
            if "original_samples_ns" in value:
                arrays = [value["original_samples_ns"], value["variant_samples_ns"]]
                digest = hashlib.sha256(json.dumps(arrays).encode()).hexdigest()
                samples[digest] = dict(original_samples_ns=arrays[0], variant_samples_ns=arrays[1])
                output["sample_id"] = digest
            return output
        if isinstance(value, list):
            return [visit(item) for item in value]
        return value

    compact = visit(report)
    if samples:
        path = work / "timing-samples.json"
        path.write_text(json.dumps(samples, separators=(",", ":")) + "\n")
        compact["timing_samples"] = str(path.relative_to(ROOT) if path.is_relative_to(ROOT) else path)
        compact["unique_timing_sample_sets"] = len(samples)
    return compact


def write_report(report, destination, work):
    entries = [row for version in report["versions"].values() for row in version["contexts"]]
    report["aggregate"] = aggregate(entries)
    report["contexts"] = len(entries)
    report["original_linked_contexts"] = sum(row["original"]["status"] == "linked" for row in entries)
    report["fully_compared_contexts"] = sum(all(v["status"] in {"identical", "differs"} for v in row["variants"].values())
                                            for row in entries)
    destination.mkdir(parents=True, exist_ok=True)
    path = destination / "summary.json"
    tmp = path.with_suffix(".tmp")
    compact = timing_artifacts(report, work)
    # Write one line per context, and keep the inventory-level metadata readable.
    versions = compact.pop("versions")
    with tmp.open("w") as stream:
        stream.write(json.dumps(compact, indent=2)[:-2] + ',\n  "versions": {\n')
        for index, (version, data) in enumerate(versions.items()):
            rows = data.pop("contexts")
            metadata = json.dumps(data, indent=2)[:-2].replace("\n", "\n    ")
            stream.write(f'    {json.dumps(version)}: {metadata},\n      "contexts": [\n')
            for row_index, row in enumerate(rows):
                suffix = "," if row_index + 1 < len(rows) else ""
                stream.write(f'        {json.dumps(row, separators=(",", ":"))}{suffix}\n')
            suffix = "," if index + 1 < len(versions) else ""
            stream.write(f'      ]\n    }}{suffix}\n')
        stream.write("  }\n}\n")
    tmp.replace(path)
    lines = [
        "# OpenGL corpus equivalence", "", f"Renderer — {report.get('renderer') or 'unavailable'}", "",
        f"Original programs linked with transform feedback in {report['original_linked_contexts']}/{len(entries)} contexts. "
        f"All four variants had conclusive equivalence comparisons in {report['fully_compared_contexts']}/{len(entries)} contexts.", "",
        "| Variant | Identical | Differs | Not runnable | Identical binary / retrieved | Median timing ratio | Timed | Unconfirmed signals | Confirmed slower |",
        "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
    ]

    def summarize(v, table):
        eq, bin_, timing = table["equivalence"], table["binary"], table["timing"]
        ratio = table["median_context_timing_ratio"]
        ratio_text = f"{ratio:.4f}×" if ratio is not None else "—"
        return (f"| {v} | {eq['identical']} | {eq['differs']} | {eq['not_runnable']} | "
                f"{bin_['identical']} / {bin_['identical'] + bin_['differs']} | {ratio_text} | "
                f"{timing['within_noise'] + timing['unconfirmed_signal'] + timing['confirmed_slower']} | "
                f"{timing['unconfirmed_signal']} | {timing['confirmed_slower']} |")

    lines.extend(summarize(v, t) for v, t in report["aggregate"].items())
    lines.extend(["", "## Versions", "",
                  "| Version | Contexts | Originals linked | All variants compared |",
                  "| --- | ---: | ---: | ---: |"])
    for version, data in report["versions"].items():
        rows = data["contexts"]
        if data["status"] == "excluded":
            lines.append(f"| {version} | {data['excluded_contexts']} excluded | — | — |")
            continue
        linked = sum(row["original"]["status"] == "linked" for row in rows)
        compared = sum(all(v["status"] != "not_runnable" for v in row["variants"].values()) for row in rows)
        lines.append(f"| {version} | {len(rows)} | {linked} | {compared} |")
    lines.extend(["", "## Contexts", "",
                  "Each variant cell shows equivalence, binary bytes (original→variant), and the median draw-time ratio "
                  "across two fixtures with the larger paired median absolute deviation. The JSON records each fixture, driver diagnostics, and the query-sample artifact."])
    for version, data in report["versions"].items():
        lines.extend(["", f"### {version}", ""])
        if data["status"] == "excluded":
            lines.append(data["reason"])
            continue
        lines.extend([
            "| Variant | Identical | Differs | Not runnable | Identical binary / retrieved | Median timing ratio | Timed | Unconfirmed signals | Confirmed slower |",
            "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |",
        ])
        lines.extend(summarize(v, t) for v, t in data["aggregate"].items())
        lines.extend(["",
            "| Context | Minified | Conservative | Balanced | Aggressive |",
            "| --- | --- | --- | --- | --- |",
        ])
        for row in data["contexts"]:
            cells = []
            for result in row["variants"].values():
                eq = result["status"]
                binary, timing = result.get("binary", {}), result.get("timing", {})
                load = ""
                if "original_bytes" in binary:
                    symbol = "=" if binary["status"] == "identical" else "→"
                    load += f" · {binary['original_bytes']}{symbol}{binary['variant_bytes']} B"
                if "median_ratio" in timing:
                    load += f" · {timing['median_ratio']:.3f}× (MAD {timing['paired_mad_ratio']:.3f})"
                    if timing["status"] == "confirmed_slower":
                        load += " **slower**"
                if eq == "differs":
                    n = sum(x["differing_pixels"] for x in result["fixtures"])
                    vertices = sum(x["differing_vertices"] for x in result["fixtures"])
                    ulp = max(x["max_ulp"] for x in result["fixtures"])
                    load += f" · {n} px, {vertices} vertices, {ulp} ULP"
                cells.append(eq.replace("_", " ") + load)
            lines.append("| " + " | ".join([f"`{row['id']}`", *cells]) + " |")
    failures = [(v, row["id"], name, result["reason"].splitlines()[0])
                for v, data in report["versions"].items() for row in data["contexts"]
                for name, result in row["variants"].items() if result["status"] == "not_runnable"]
    if failures:
        by_reason = Counter(re.sub(r" \[.*\]$", "", reason) for _, _, _, reason in failures)
        lines.extend(["", "## Comparisons with no verdict", ""])
        lines.extend(f"- {count} — {reason}" for reason, count in by_reason.most_common())
    (destination / "summary.md").write_text("\n".join(lines) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", action="append", help="limit to one Minecraft version (repeatable)")
    parser.add_argument("--context", help="regular expression matched against context IDs")
    parser.add_argument("--size", type=int, default=128, help="correctness framebuffer width and height")
    parser.add_argument("--timing-size", type=int, default=768, help="timing framebuffer width and height")
    parser.add_argument("--samples", type=int, default=25, help="paired elapsed-time samples")
    parser.add_argument("--confirm-samples", type=int, default=37)
    parser.add_argument("--batch", type=int, default=16, help="draws per elapsed-time sample")
    parser.add_argument("--seed", type=lambda text: int(text, 0), default=0x4D43474C)
    parser.add_argument("--no-timing", action="store_true")
    parser.add_argument("--allow-software", action="store_true", help="enable software OpenGL for harness smoke testing")
    parser.add_argument("--probe", action="store_true", help="build runner and print the selected OpenGL renderer")
    parser.add_argument("--work", type=Path, default=ROOT / "out/gpu-equiv")
    parser.add_argument("--report", type=Path, default=ROOT / "reports/gpu-equiv")
    parser.add_argument("--vanilla", type=Path, default=ROOT / "vanilla-shaders/vanilla")
    parser.add_argument("--corpus", type=Path, default=ROOT / "out/corpus")
    args = parser.parse_args()
    if not (10 <= args.samples <= 64 and 10 <= args.confirm_samples <= 64
            and 8 <= args.size <= 1024 and 8 <= args.timing_size <= 2048 and 1 <= args.batch <= 100
            and 0 <= args.seed < 1 << 32):
        parser.error("invalid sample count, framebuffer size, draw batch or seed")
    for option in ("work", "report", "vanilla", "corpus"):
        setattr(args, option, getattr(args, option).resolve())
    args.work.mkdir(parents=True, exist_ok=True)
    start = time.monotonic()
    try:
        driver = Driver(args.work, args.allow_software)
        error = None
    except (DriverError, subprocess.SubprocessError, OSError) as err:
        driver, error = None, str(err)
    if args.probe:
        print(driver.renderer if driver else error, file=sys.stdout if driver else sys.stderr)
        return 0 if driver else 2
    if driver:
        print(driver.renderer, flush=True)
    report = dict(schema_version=1, renderer=driver.renderer if driver else None,
                  driver_error=error, software_allowed=args.allow_software,
                  configuration={k: getattr(args, k) for k in (
                      "size", "timing_size", "seed", "samples", "confirm_samples", "batch", "no_timing")},
                  versions={})
    report["input_roots"] = {name: str(path.relative_to(ROOT) if path.is_relative_to(ROOT) else path)
                             for name, path in (("vanilla", args.vanilla), ("transformed", args.corpus))}
    originals, comparisons = {}, {}
    pattern = re.compile(args.context) if args.context else None
    inventory = sorted((ROOT / "data/minecraft").glob("*.json"),
                       key=lambda path: tuple(map(int, path.stem.split("."))))
    for path in inventory:
        if args.version and path.stem not in args.version:
            continue
        metadata = json.loads(path.read_text())
        version = metadata["minecraft_version"]
        contexts = [x for x in metadata["contexts"] if not pattern or pattern.search(x["id"])]
        if not any(x["compiler"] == "opengl_driver" for x in metadata["backends"]):
            report["versions"][version] = dict(status="excluded", excluded_contexts=len(contexts), contexts=[],
                                               reason="Client compiles through Shaderc and SPIR-V, outside this desktop GLSL harness.")
            continue
        data = report["versions"][version] = dict(status="completed", contexts=[])
        for context in contexts:
            if driver:
                row = compare_context(driver, args, version, context, originals, comparisons)
            else:
                row = skip({k: context[k] for k in ("id", "vertex", "fragment", "defines", "kind")},
                           f"driver unavailable: {error}")
            data["contexts"].append(row)
        data["aggregate"] = aggregate(data["contexts"])
        report["unique_linked_originals"] = len(originals)
        report["unique_variant_comparisons"] = len(comparisons)
        report["elapsed_seconds"] = round(time.monotonic() - start, 2)
        print(f"{version}: {len(contexts)} contexts ({report['elapsed_seconds']} s)", flush=True)
        write_report(report, args.report, args.work)
    report["elapsed_seconds"] = round(time.monotonic() - start, 2)
    write_report(report, args.report, args.work)
    if not driver or not report["contexts"]:
        return 2
    return int(any(result["status"] != "identical" or result.get("timing", {}).get("status") in {"confirmed_slower", "unavailable"}
                   for data in report["versions"].values() for row in data["contexts"] for result in row["variants"].values()))


if __name__ == "__main__":
    sys.exit(main())
