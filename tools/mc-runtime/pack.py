#!/usr/bin/env python3
"""Build a Minecraft shader resource pack from a shader directory."""

import argparse
import json
import re
from pathlib import Path
from tempfile import NamedTemporaryFile
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
CORPUS = ROOT / "vanilla-shaders" / "vanilla"
PACKS = ROOT / "out" / "runtime-packs"
VERSIONS = json.loads((HERE / "versions.json").read_text(encoding="utf-8"))["versions"]
SHADER_PREFIX = "assets/minecraft/shaders/"
RESOURCE_COMPONENT = re.compile(r"[a-z0-9_.-]+")
TRACE_MARKER = "MC_GLSL_RUNTIME_FILE"


def folder_name(version):
    return "v" + version.replace(".", "-")


def version_id(name):
    aliases = {folder_name(version): version for version in VERSIONS}
    version = aliases.get(name, name)
    if version not in VERSIONS:
        raise ValueError(f"{name}: no verified Mojang manifest entry and pack metadata in versions.json")
    return version


def parse_input_dir(path):
    if not path.is_dir():
        raise ValueError(f"shader directory does not exist: {path}")
    if (path / "shaders").is_dir():
        return path / "shaders"
    return path


def pack_metadata(version):
    pack_version = VERSIONS[version]["pack_version"]
    pack = {"description": f"MC-GLSL runtime test for Minecraft {version}"}
    if "resource" in pack_version:
        pack["pack_format"] = pack_version["resource"]
    else:
        format_pair = [pack_version["resource_major"], pack_version["resource_minor"]]
        pack.update(min_format=format_pair, max_format=format_pair)
    return {"pack": pack}


def write_entry(archive, name, content):
    # Fixed timestamps keep archives reproducible across source exports.
    entry = ZipInfo(name)
    entry.compress_type = ZIP_DEFLATED
    entry.external_attr = 0o100644 << 16
    archive.writestr(entry, content)


def build_pack(version, source, destination, *, baseline=None, probe=None, probe_suffix=None, trace=False):
    """Return the relative paths written to the pack."""
    source = parse_input_dir(source)
    if destination.resolve().is_relative_to(source.resolve()) or destination.resolve().is_relative_to(CORPUS.resolve()):
        raise ValueError(f"pack destination must be outside the input and vanilla corpus: {destination}")
    files = {}
    if baseline is not None:
        # Rust output may omit untouched JSON. Always require the shader files
        # themselves so a partial transform cannot look like runtime coverage.
        files.update((path.relative_to(baseline).as_posix(), path) for path in baseline.rglob("*.json"))
    source_files = {
        path.relative_to(source).as_posix(): path for path in source.rglob("*") if path.is_file()
    }
    if not any(Path(name).suffix in {".vsh", ".fsh", ".glsl"} for name in source_files):
        raise ValueError(f"no GLSL shaders in {source}")
    if baseline is not None:
        required = {
            path.relative_to(baseline).as_posix() for path in baseline.rglob("*")
            if path.suffix in {".vsh", ".fsh", ".glsl"}
        }
        missing = sorted(required - source_files.keys())
        if missing:
            raise ValueError(f"{len(missing)} vanilla shader files missing from {source}: {', '.join(missing[:5])}")
    files.update(source_files)
    if probe and (probe not in files or Path(probe).suffix not in {".vsh", ".fsh", ".glsl"}):
        raise ValueError(f"probe must name a shader in {source}: {probe}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    with NamedTemporaryFile(dir=destination.parent, prefix=".pack-", delete=False) as temp:
        staged = Path(temp.name)
    try:
        with ZipFile(staged, "w") as archive:
            write_entry(archive, "pack.mcmeta", json.dumps(pack_metadata(version)).encode())
            for name, path in sorted(files.items()):
                if any(not RESOURCE_COMPONENT.fullmatch(part) for part in name.split("/")):
                    raise ValueError(f"invalid Minecraft resource path: {name}")
                data = path.read_bytes()
                if trace and Path(name).suffix in {".vsh", ".fsh", ".glsl"}:
                    data += f"\n// {TRACE_MARKER} {name}\n".encode("ascii")
                if name == probe or (probe_suffix and name.endswith(probe_suffix)):
                    data += f"\n#error MC_GLSL_RUNTIME_PROBE {name}\n".encode("ascii")
                write_entry(archive, SHADER_PREFIX + name, data)
        staged.replace(destination)
    finally:
        staged.unlink(missing_ok=True)
    return sorted(files)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version", help="Mojang version ID or corpus folder name")
    parser.add_argument("input", type=Path, help="shader directory containing core/, include/, etc.")
    parser.add_argument("output", type=Path, help="destination resource pack ZIP")
    args = parser.parse_args()
    try:
        files = build_pack(version_id(args.version), args.input, args.output)
    except (OSError, ValueError) as error:
        parser.exit(1, f"{error}\n")
    print(f"Wrote {len(files)} resources to {args.output}")


if __name__ == "__main__":
    main()
