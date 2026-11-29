"""Build and capture a fixed Minecraft Quick Play scene."""

import gzip
import json
import os
import struct
import subprocess
import sys
import time
from contextlib import contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile


WORLD_VERSIONS = ("1.21.4", "1.21.5")
FRAME_SIZE = (800, 600)
WORLD_READY = "MC_GLSL_WORLD_READY"
WORLD_CAPTURED = "MC-GLSL world frames captured."
FRAME_COUNT = 3
TOLERANCE = 2
WORLD_OPTIONS = {
    "graphicsMode": 2,
    "fullscreen": True,
    "renderClouds": False,
    "particles": 2,
    "renderDistance": 5,
    "simulationDistance": 5,
    "maxFps": 30,
    "guiScale": 2,
    "pauseOnLostFocus": False,
    "bobView": False,
    "chatVisibility": 2,
    "onboardAccessibility": False,
    "tutorialStep": "none",
    "soundCategory_master": 0.0,
}


def scene_is_ready(line):
    return "[Server thread/INFO]" in line and line.rstrip().endswith(f"] {WORLD_READY}")


def nbt(value):
    """Encode the NBT types used by the world preset and level metadata."""
    if isinstance(value, bool):
        return 1, struct.pack(">B", value)
    if isinstance(value, int):
        return 3, struct.pack(">i", value)
    if isinstance(value, str):
        data = value.encode("ascii")
        return 8, struct.pack(">H", len(data)) + data
    if isinstance(value, bytes):
        return 4, value  # Pre-encoded signed 64-bit field.
    if isinstance(value, list):
        children = [nbt(item) for item in value]
        return 9, struct.pack(">BI", children[0][0] if children else 0, len(children)) + b"".join(
            data for _, data in children
        )
    entries = []
    for key, item in value.items():
        tag, data = nbt(item)
        entries.append(bytes([tag]) + nbt(key)[1] + data)
    return 10, b"".join(entries) + b"\0"


def scene_metadata(pack_version):
    if "data" in pack_version:
        return {"pack_format": pack_version["data"], "description": "MC-GLSL render scene"}
    exact = [pack_version["data_major"], pack_version["data_minor"]]
    return {"min_format": exact, "max_format": exact, "description": "MC-GLSL render scene"}


def write_nbt(path, data):
    path.write_bytes(gzip.compress(b"\x0a\0\0" + nbt(data)[1], mtime=0))


def write_scene(save, jar, *, glowing=False):
    with ZipFile(jar) as client:
        version = json.loads(client.read("version.json"))
        preset = json.loads(client.read("data/minecraft/worldgen/world_preset/flat.json"))
    preset["dimensions"]["minecraft:overworld"]["generator"]["settings"]["structure_overrides"] = []
    world_version = version["world_version"]
    modern_rules = version["pack_version"].get("data_major", 0) >= 94
    generation = {
        **preset, "seed": struct.pack(">q", 2026), "generate_features": False, "bonus_chest": False,
    }
    level = {
        "DataVersion": world_version,
        "version": 19133,
        "Version": {"Id": world_version, "Name": version["name"], "Series": "main", "Snapshot": False},
        "LevelName": "MC-GLSL render test",
        "initialized": True,
        "GameType": 1,
        "Difficulty": 0,
        "allowCommands": True,
        "SpawnX": 0,
        "SpawnY": -60,
        "SpawnZ": 0,
        "DayTime": struct.pack(">q", 6000),
        "GameRules": {
            "doDaylightCycle": "false", "doWeatherCycle": "false", "doMobSpawning": "false",
            "randomTickSpeed": "0", "spawnChunkRadius": "0",
        },
        "DragonFight": {},
        "DataPacks": {"Enabled": ["vanilla", "file/scene"], "Disabled": []},
        "enabled_features": ["minecraft:vanilla"],
    }
    if version["pack_version"].get("data_major", 0) >= 101:
        path = save / "data" / "minecraft" / "world_gen_settings.dat"
        path.parent.mkdir(parents=True)
        write_nbt(path, {"DataVersion": world_version, "data": generation})
    else:
        level["WorldGenSettings"] = generation
    write_nbt(save / "level.dat", {"Data": level})
    datapack = save / "datapacks" / "scene"
    tags = datapack / "data" / "minecraft" / "tags" / "function"
    functions = datapack / "data" / "mcglsl" / "function"
    tags.mkdir(parents=True)
    functions.mkdir(parents=True)
    (datapack / "pack.mcmeta").write_text(json.dumps({
        "pack": scene_metadata(version["pack_version"]),
    }), encoding="utf-8")
    (tags / "tick.json").write_text('{"values":["mcglsl:tick"]}', encoding="utf-8")
    (functions / "tick.mcfunction").write_text(
        "execute as @a[tag=!mcglsl_ready] at @s if loaded 0 -60 8 run function mcglsl:prepare\n",
        encoding="utf-8",
    )
    rules = (
        "gamerule minecraft:advance_time false\n"
        "gamerule minecraft:advance_weather false\n"
        "gamerule minecraft:spawn_mobs false\n"
        "gamerule minecraft:random_tick_speed 0\n"
        if modern_rules else "gamerule doDaylightCycle false\n"
    )
    entity = (
        'summon minecraft:armor_stand 0.5 -59 7.5 {Glowing:1b,NoGravity:1b,Invulnerable:1b,Tags:["mcglsl_glowing"]}\n'
        if glowing else ""
    )
    ready = f"say {WORLD_READY}\n"
    if glowing:
        ready = ("execute positioned 0.5 -59 7.5 "
                 "if entity @e[type=minecraft:armor_stand,tag=mcglsl_glowing,distance=..1] run " + ready)
    (functions / "prepare.mcfunction").write_text(
        "fill -7 -60 9 7 -55 9 minecraft:white_concrete\n"
        "fill -6 -60 5 -1 -56 5 minecraft:cyan_stained_glass\n"
        "fill 1 -60 6 6 -56 6 minecraft:orange_stained_glass\n"
        "fill -4 -60 8 4 -60 8 minecraft:magenta_wool\n"
        + rules
        + "time set noon\n"
        + entity
        + "gamemode spectator @s\n"
        "tp @s 0.5 -60 0.5 0 6\n"
        "tag @s add mcglsl_ready\n"
        + ready,
        encoding="utf-8",
    )


@contextmanager
def prepare_world(root, version, *, glowing=False):
    """Use a fresh save and restore launcher settings even after a timeout."""
    options = root / "options.txt"
    previous = options.read_bytes() if options.is_file() else None
    saves = root / "saves"
    if saves.is_symlink():
        raise ValueError("world scenario does not support a symbolic link at .minecraft/saves")
    if options.is_symlink():
        raise ValueError("world scenario does not support a symbolic link at .minecraft/options.txt")
    saves.mkdir(exist_ok=True)
    with TemporaryDirectory(prefix="mcglsl-render-", dir=saves) as name:
        save = Path(name)
        write_scene(save, root / "versions" / version / f"{version}.jar", glowing=glowing)
        settings = dict(WORLD_OPTIONS)
        if glowing:
            settings["showAutosaveIndicator"] = False
        parsed_version = tuple(map(int, version.split(".")))
        if parsed_version >= (1, 21, 11):
            settings.pop("graphicsMode")
            settings.update(graphicsPreset="custom", improvedTransparency=True,
                            renderClouds="false", chunkSectionFadeInTime=0)
        if parsed_version >= (26, 3):
            settings.update(fullscreen=False, overrideWidth=FRAME_SIZE[0], overrideHeight=FRAME_SIZE[1])
        options.write_text("\n".join(f"{key}:{json.dumps(value)}" for key, value in settings.items()) + "\n",
                           encoding="utf-8")
        try:
            yield save.name
        finally:
            if previous is None:
                options.unlink(missing_ok=True)
            else:
                options.write_bytes(previous)


def capture_scene(log, destination, command):
    """Run inside Xvfb, wait for the in-world setup and capture three frames."""
    process = subprocess.Popen(command)
    try:
        while process.poll() is None:
            if any(scene_is_ready(line) for line in log.read_text(encoding="utf-8", errors="replace").splitlines()):
                break
            time.sleep(0.25)
        else:
            raise RuntimeError("Minecraft exited before the scene was ready")
        time.sleep(18)
        for index in range(FRAME_COUNT):
            if process.poll() is not None:
                raise RuntimeError("Minecraft exited before frame capture")
            subprocess.run(
                ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-f", "x11grab",
                 "-draw_mouse", "0", "-video_size", "x".join(map(str, FRAME_SIZE)),
                 "-i", os.environ["DISPLAY"], "-frames:v", "1", "-threads", "1",
                 str(destination / f"frame-{index + 1}.png")],
                check=True, timeout=10,
            )
            time.sleep(1)
        print(WORLD_CAPTURED, flush=True)
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait(timeout=10)


def decode_frame(path):
    pixels = subprocess.check_output(
        ["ffmpeg", "-hide_banner", "-loglevel", "error", "-i", str(path),
         "-frames:v", "1", "-threads", "1", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"],
        timeout=10,
    )
    if len(pixels) != FRAME_SIZE[0] * FRAME_SIZE[1] * 3:
        raise ValueError(f"unexpected screenshot geometry in {path}")
    return pixels


def pixel_diff(first, second):
    a = decode_frame(first)
    b = decode_frame(second)
    different = over_tolerance = maximum = 0
    if a != b:
        for index in range(0, len(a), 3):
            delta = max(abs(a[index + c] - b[index + c]) for c in range(3))
            different += delta > 0
            over_tolerance += delta > TOLERANCE
            maximum = max(maximum, delta)
    return {
        "first": first.name,
        "second": second.name,
        "pixels": len(a) // 3,
        "different_pixels": different,
        "pixels_over_tolerance": over_tolerance,
        "tolerance_rgb_levels": TOLERANCE,
        "max_channel_delta": maximum,
    }


def screenshot_evidence(directory, baseline=None, minified=None, previous=None):
    frames = sorted(directory.glob("frame-*.png"))
    if len(frames) != FRAME_COUNT:
        raise ValueError(f"expected {FRAME_COUNT} screenshots in {directory}, found {len(frames)}")
    evidence = {
        "frames": [frame.name for frame in frames],
        "within_run": [pixel_diff(frames[0], frame) for frame in frames[1:]],
    }
    references = {"vs_original": baseline, "vs_minified": minified}
    if previous is not None:
        references["vs_previous"] = previous
    for label, reference in references.items():
        reference_frames = sorted(reference.glob("frame-*.png")) if reference else []
        evidence[label] = ([pixel_diff(a, b) for a, b in zip(reference_frames, frames)]
                           if len(reference_frames) == FRAME_COUNT else [])
    return evidence


if __name__ == "__main__":
    logfile, frames_dir, *client_command = sys.argv[1:]
    capture_scene(Path(logfile), Path(frames_dir), client_command)
