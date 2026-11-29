#!/usr/bin/env python3
"""Refresh pack formats from the official client JARs for versions in the corpus."""

import argparse
from hashlib import sha1
from http.client import HTTPException
from io import BytesIO
import json
from pathlib import Path
from urllib.request import urlopen
from zipfile import BadZipFile, ZipFile

from analyze import save_json
from pack import HERE, folder_name
from run import discover

MANIFEST = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json"


def download(url):
    with urlopen(url, timeout=60) as response:
        return response.read()


def pack_info(entry, jars):
    version = entry["id"]
    metadata_bytes = download(entry["url"])
    if sha1(metadata_bytes).hexdigest() != entry["sha1"]:
        raise ValueError(f"{version}: launcher metadata does not match Mojang's SHA-1")
    metadata = json.loads(metadata_bytes)
    client = metadata["downloads"]["client"]
    cached = jars / version / "client.jar" if jars else None
    data = cached.read_bytes() if cached is not None and cached.is_file() else download(client["url"])
    if len(data) != client["size"] or sha1(data).hexdigest() != client["sha1"]:
        raise ValueError(f"{version}: client JAR does not match Mojang's size and SHA-1")
    with ZipFile(BytesIO(data)) as archive:
        embedded = json.loads(archive.read("version.json"))
    if embedded["id"] != version:
        raise ValueError(f"{version}: unexpected client JAR ID {embedded['id']}")
    return {
        "metadata_url": entry["url"],
        "client_sha1": client["sha1"],
        "pack_version": embedded["pack_version"],
        "java_major": metadata["javaVersion"]["majorVersion"],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--client-jars", type=Path, help="reuse verified files at DIR/<version>/client.jar")
    args = parser.parse_args()
    try:
        manifest = json.loads(download(MANIFEST))
        by_folder = {folder_name(entry["id"]): entry for entry in manifest["versions"]}
        versions = {}
        for folder in discover():
            if folder not in by_folder:
                raise ValueError(f"{folder}: not in Mojang's version manifest")
            entry = by_folder[folder]
            versions[entry["id"]] = pack_info(entry, args.client_jars)
            print(f"Verified Minecraft {entry['id']}", flush=True)
        if not versions:
            raise ValueError("no shader directories discovered")
        save_json(HERE / "versions.json", {"manifest_url": MANIFEST, "versions": versions})
    except (OSError, HTTPException, ValueError, KeyError, BadZipFile) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
