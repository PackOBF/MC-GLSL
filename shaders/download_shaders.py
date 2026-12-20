#!/usr/bin/env python3
"""Download the built-in Minecraft Java shaders from Mojang's client JARs."""

import argparse
import hashlib
import json
import os
import shutil
import sys
import tempfile
from http.client import HTTPException
from pathlib import Path
from urllib.request import urlopen
from zipfile import BadZipFile, ZipFile


# Add Mojang version IDs here to include them in the default run.
VERSIONS = (
    "1.21.1",
    "1.21.2",
    "1.21.4",
    "1.21.5",
    "1.21.6",
    "1.21.7",
    "1.21.9",
    "1.21.11",
    "26.1",
    "26.2",
    "26.3",
    "26.4",
    "26.4.1",
)
MANIFEST_URL = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"
SHADER_PREFIX = "assets/minecraft/shaders/"
TIMEOUT = 60


def folder_name(version):
    return "v" + version.replace(".", "-")


def fetch_json(url):
    with urlopen(url, timeout=TIMEOUT) as response:
        return json.load(response)


def download_client(client, jar_path):
    digest = hashlib.sha1()
    with urlopen(client["url"], timeout=TIMEOUT) as response, jar_path.open("wb") as jar:
        while chunk := response.read(1024 * 1024):
            jar.write(chunk)
            digest.update(chunk)

    if jar_path.stat().st_size != client["size"] or digest.hexdigest() != client["sha1"]:
        raise ValueError("Client JAR did not match Mojang's size and SHA-1.")


def extract_shaders(jar_path, destination):
    count = 0
    with ZipFile(jar_path) as jar:
        for entry in jar.infolist():
            if entry.is_dir() or not entry.filename.startswith(SHADER_PREFIX):
                continue

            parts = entry.filename[len(SHADER_PREFIX):].split("/")
            if any(part in ("", ".", "..") or "\\" in part or ":" in part for part in parts):
                raise ValueError(f"Invalid shader path in client JAR: {entry.filename}")

            target = destination.joinpath(*parts)
            target.parent.mkdir(parents=True, exist_ok=True)
            with jar.open(entry) as source, target.open("wb") as output:
                shutil.copyfileobj(source, output)
            count += 1

    if not count:
        raise ValueError(f"No files found under {SHADER_PREFIX} in the client JAR.")
    return count


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "versions", nargs="*", default=VERSIONS,
        help="Mojang IDs or folder names (e.g. 26.3 or v26-3). Defaults to the VERSIONS list.",
    )
    parser.add_argument(
        "-o", "--output", type=Path, default=Path(__file__).resolve().parent / "vanilla",
        help="Directory for the version folders (defaults to vanilla/ next to the script).",
    )
    args = parser.parse_args()

    try:
        manifest = fetch_json(MANIFEST_URL)
        metadata_urls = {entry["id"]: entry["url"] for entry in manifest["versions"]}
        aliases = {folder_name(version): version for version in metadata_urls}
        args.output.mkdir(parents=True, exist_ok=True)
    except (OSError, HTTPException, ValueError, KeyError) as error:
        print(f"Setup failed: {error}", file=sys.stderr)
        return 1

    failed = False
    resolved_versions = (
        name if name in metadata_urls else aliases.get(name, name)
        for name in args.versions
    )
    for version in dict.fromkeys(resolved_versions):
        if version not in metadata_urls:
            print(f"{version}: Version not found in Mojang's manifest.", file=sys.stderr)
            failed = True
            continue

        destination = args.output / folder_name(version) / "shaders"
        print(f"Downloading Minecraft Java {version}...", flush=True)
        try:
            client = fetch_json(metadata_urls[version])["downloads"]["client"]
            with tempfile.TemporaryDirectory(dir=args.output) as temp_dir:
                temp = Path(temp_dir)
                jar_path = temp / "client.jar"
                download_client(client, jar_path)
                staged_shaders = temp / "shaders"
                count = extract_shaders(jar_path, staged_shaders)
                shutil.copytree(
                    staged_shaders, destination, dirs_exist_ok=True, copy_function=os.replace
                )
        except (OSError, HTTPException, ValueError, KeyError, BadZipFile) as error:
            print(f"{version}: {error}", file=sys.stderr)
            failed = True
            continue

        print(f"Extracted {count} files to {destination}", flush=True)

    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
