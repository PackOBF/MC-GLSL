#!/usr/bin/env python3
"""Preprocess controls and deliberately different GPU programs."""
import argparse
import pathlib
import tempfile
from types import SimpleNamespace

from prepare import expand
from run import Driver, ROOT, measure_seed

VERTEX = b"""#version 330
in vec3 Position;
out float payload;
void main() {
    payload = Position.x;
    gl_Position = vec4(Position, 1);
}"""
FRAGMENT = b"""#version 330
out vec4 fragColor;
void main() {
    fragColor = vec4(0.5, 0.25, 0.125, 1);
}"""
HEAVY = b"""#version 330
out vec4 fragColor;
void main() {
    float value = gl_FragCoord.x / (gl_FragCoord.y + 1.0);
    for (int i = 0; i < 96; ++i) {
        value = sin(value + float(i));
    }
    fragColor = vec4(value);
}"""


def preprocessor(work):
    with tempfile.TemporaryDirectory(dir=work) as folder:
        root = pathlib.Path(folder)
        include = root / "shaders/include"
        core = root / "shaders/core"
        (core / "sub").mkdir(parents=True)
        include.mkdir()
        (core / "stage.vsh").write_text(
            '#version 150\n// #moj_import <missing>\n#moj_import "sub/quoted.glsl"\n'
            '#moj_import <minecraft:same.glsl>\n#moj_import <same.glsl>\nvoid main(){}\n')
        (core / "sub/quoted.glsl").write_text(
            '#version 330\n#moj_import "nested.glsl"\n')
        (core / "sub/nested.glsl").write_text('int nested = 1;\n')
        (include / "same.glsl").write_text('int marker = 2;\n')
        stage = "assets/minecraft/shaders/core/stage.vsh"
        output = expand(root, stage, "26.2", (("VALUE", "3"), ("FLAG", None)), False)
        assert output.startswith(b"#version 330\n#define VALUE 3\n#define FLAG\n#line 1 0\n")
        assert output.count(b"int marker") == output.count(b"int nested") == 1
        assert b"#line 0 1" in output and b"#line 0 2" in output and b"#line 0 3" in output
        startup = expand(root, stage, "26.2", (), True)
        assert startup == (core / "stage.vsh").read_bytes()


def gpu(work, allow_software):
    driver = Driver(work, allow_software)
    attrs = b"Position"
    mapping = b"p\tpayload\n"
    a = driver.link((VERTEX, FRAGMENT), attrs)
    copy = driver.link((VERTEX, FRAGMENT), attrs)
    whitespace = driver.link((VERTEX, FRAGMENT + b"\n// whitespace control"), attrs)
    renamed = driver.link((VERTEX.replace(b"payload", b"p"), FRAGMENT), attrs, mapping)
    moved_varying = driver.link((VERTEX.replace(b"payload = Position.x", b"payload = Position.y"), FRAGMENT), attrs)
    changed_color = driver.link((VERTEX, FRAGMENT.replace(b"0.5", b"0.625")), attrs)
    heavy = driver.link((VERTEX, HEAVY), attrs)
    try:
        same = driver.compare(a, renamed, 0, 17, 64, mapping)
        vertex = driver.compare(a, moved_varying, 0, 17, 64, b"")
        color = driver.compare(a, changed_color, 0, 17, 64, b"")
        assert same["written_pixels"] and not same["differing_pixels"] and not same["differing_vertices"]
        assert vertex["differing_vertices"] and not vertex["differing_pixels"], vertex
        assert color["differing_pixels"] and not color["differing_vertices"], color
        control = driver.timing(a, copy, 0, 17, 256, 19, 12)
        settings = SimpleNamespace(timing_size=256, samples=19, confirm_samples=37, batch=12)
        slow = measure_seed(driver, a, heavy, 0, 17, settings)
        assert slow["status"] == "confirmed_slower" and slow["paired_median_ratio"] > 1.5, slow
        print(driver.renderer)
        print(f"Varying-only change detected on {vertex['differing_vertices']} vertices.")
        print(f"Color-only change detected on {color['differing_pixels']} pixels.")
        print(f"Identical-source binary control: {driver.binary(a, copy)}")
        print(f"Comment-only binary control: {driver.binary(a, whitespace)}")
        print(f"A/A timing ratio: {control['paired_median_ratio']:.4f}x.")
        print(f"Confirmed deliberately slower shader: {slow['paired_median_ratio']:.3f}x.")
    finally:
        for program in (a, copy, whitespace, renamed, moved_varying, changed_color, heavy):
            driver.lib.gpu_delete(program)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--allow-software", action="store_true")
    parser.add_argument("--preprocess-only", action="store_true")
    args = parser.parse_args()
    work = ROOT / "out/gpu-equiv/controls"
    work.mkdir(parents=True, exist_ok=True)
    preprocessor(work)
    if not args.preprocess_only:
        gpu(work, args.allow_software)
