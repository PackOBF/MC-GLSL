"""Run the staged launcher against an already installed, verified client."""

import hashlib
import json
import os
import runpy
import sys
from pathlib import Path


def verify_client(root, version, entry):
    version_dir = root / "versions" / version
    metadata = (version_dir / f"{version}.json").read_bytes()
    if hashlib.sha1(metadata).hexdigest() != entry["metadata_url"].split("/")[-2]:
        raise ValueError(f"cached Minecraft {version} metadata does not match the manifest")
    digest = hashlib.sha1()
    with (version_dir / f"{version}.jar").open("rb") as jar:
        for chunk in iter(lambda: jar.read(1024 * 1024), b""):
            digest.update(chunk)
    if digest.hexdigest() != entry["client_sha1"]:
        raise ValueError(f"cached Minecraft {version} client JAR does not match the manifest")
    major = int(json.loads(metadata)["javaVersion"]["majorVersion"])
    if not (root / f"jdk-{major}" / "bin" / "java").is_file():
        raise ValueError(f"cached Minecraft {version} requires Java {major}")
    print(f"Using verified cached Minecraft {version} client…", flush=True)
    return major


def main():
    launcher, versions, *launcher_args = sys.argv[1:]
    # Importing under a different name lets us supply the cached install step
    # and retain the original pack setup, log forwarding and shutdown logic.
    namespace = runpy.run_path(launcher)
    original_main = namespace["main"]
    entries = json.loads(Path(versions).read_text(encoding="utf-8"))["versions"]
    original_main.__globals__["install_game"] = (
        lambda root, version: verify_client(root, version, entries[version])
    )
    try:
        from minecraft_launcher_lib import command
    except ImportError:
        print("Cached mode requires minecraft-launcher-lib in Python or the cache's .venv.", file=sys.stderr)
        return 1

    if world := os.environ.get("MC_GLSL_RUNTIME_QUICK_PLAY"):
        get_command = command.get_minecraft_command

        def quick_play(version, root, options):
            return get_command(version, root, {**options, "quickPlaySingleplayer": world})

        command.get_minecraft_command = quick_play
    sys.argv = [launcher, *launcher_args]
    return original_main()


if __name__ == "__main__":
    raise SystemExit(main())
