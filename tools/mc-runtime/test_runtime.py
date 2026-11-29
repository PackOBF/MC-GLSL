"""Offline tests for pack construction, log classification and coverage evidence."""

from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from analyze import IDLE, analyze, compare, compare_coverage, coverage_evidence, snapshot_rechecks
from pack import SHADER_PREFIX, build_pack, pack_metadata, version_id
from run import collect_coverage, input_folder, probe_paths, run_client
from world import WORLD_CAPTURED, WORLD_READY, pixel_diff, screenshot_evidence, write_scene

RELOAD = "[12:01:02] [Render thread/INFO]: Reloading ResourceManager: vanilla, file/pack.zip\n"
ATLAS = "[12:01:03] [Render thread/INFO]: Created: 1024x512x0 minecraft:textures/atlas/gui.png-atlas\n"
START = "Starting Minecraft 26.3\n"


class LogTests(unittest.TestCase):
    def test_success_requires_pack_and_progress(self):
        self.assertEqual(analyze(START + RELOAD + IDLE, 0, False)["status"], "pack_unconfirmed")
        self.assertEqual(analyze(START + ATLAS + IDLE, 0, False)["status"], "pack_unconfirmed")
        run = analyze(START + RELOAD + ATLAS + IDLE, 0, False)
        self.assertTrue(run["pack_applied"])
        self.assertEqual(run["status"], "startup_pass")

    def test_fallback_invalidates_a_normal_shutdown(self):
        fallback = "[12:01:04] [Render thread/INFO]: Reloading ResourceManager: vanilla\n"
        run = analyze(START + RELOAD + ATLAS + fallback + IDLE, 0, False)
        self.assertFalse(run["pack_applied"])
        self.assertEqual(run["diagnostics"][0]["category"], "pack_rejection")

    def test_world_requires_the_server_marker_and_frames(self):
        prefix = START + RELOAD + ATLAS
        marker = f"[12:01:04] [Server thread/INFO]: [Not Secure] [Player123] {WORLD_READY}\n"
        self.assertFalse(analyze(prefix + marker, 0, False, world=True)["pack_applied"])
        self.assertFalse(analyze(prefix + WORLD_CAPTURED, 0, False, world=True)["pack_applied"])
        fake_marker = f"[12:01:04] [Server thread/ERROR]: Could not parse say {WORLD_READY}\n"
        self.assertFalse(analyze(prefix + fake_marker + WORLD_CAPTURED, 0, False, world=True)["pack_applied"])
        self.assertEqual(analyze(prefix + marker + WORLD_CAPTURED, 0, False, world=True)["status"], "world_pass")

    def test_main_diagnostic_categories(self):
        for category, message in {
            "glsl_compile": "Couldn't compile fragment shader (minecraft:core/gui)",
            "link": "Failed to link shader program",
            "preprocessing_import": "Could not open shader include minecraft:fog.glsl",
            "invalid_uniform": "Shader could not find sampler named Sampler0",
            "shader_interface": "Shader output has a different type",
            "shader_load": "Failed to load shader minecraft:core/gui",
            "render_pipeline": "Failed to create render pipeline",
            "resource_reload": "Failed to reload resources",
            "pack_rejection": "Caught error loading resourcepacks, removing all selected resourcepacks",
            "crash": "Minecraft exited with status 255",
        }.items():
            with self.subTest(category=category):
                diagnostics = analyze(START + RELOAD + message, 0, False)["diagnostics"]
                self.assertIn(category, {item["category"] for item in diagnostics})
        self.assertEqual(analyze("", 1, False)["status"], "launcher_error")
        self.assertEqual(analyze(RELOAD, -15, True)["status"], "timeout")

    def test_existing_warnings_are_not_new_with_different_timestamps(self):
        warning = "[12:01:03] [Render thread/WARN]: Shader foo could not find sampler named Sampler2"
        run = analyze(START + RELOAD + ATLAS + warning + "\n" + IDLE, 0, False)
        older = analyze(START + RELOAD + ATLAS + warning.replace("12:01:03", "11:22:33") + "\n" + IDLE, 0, False)
        self.assertEqual(run["status"], "startup_warnings")
        self.assertEqual(compare(run, older)["new_diagnostics"], [])
        self.assertEqual(compare(run, None)["baseline_status"], "missing")

    def test_shaderc_probe_path_tokens_are_rejoined(self):
        messages = [
            "Couldn't parse GLSL: error: '#error' : MC_GLSL_RUNTIME_PROBE core / terrain . vsh",
            "Couldn't compile fragment shader: #error MC_GLSL_RUNTIME_PROBE post/blur.fsh",
        ]
        diagnostics = analyze("\n".join(messages), 1, False)["diagnostics"]
        observed = probe_paths(diagnostics, ["core/terrain.vsh", "post/blur.fsh", "post/spider.fsh"])
        self.assertEqual(observed, ["core/terrain.vsh", "post/blur.fsh"])

    def test_probe_comparison_ignores_marker_line_changes_only(self):
        marker = ("Couldn't parse GLSL: minecraft:core/terrain:25: error: '#error' : "
                  "MC_GLSL_RUNTIME_PROBE core / terrain . vsh")
        compile_error = "Couldn't parse GLSL: minecraft:core/terrain:39: error: syntax error"
        baseline = analyze(marker, 1, False)
        run = analyze(marker.replace(":25:", ":12:") + "\n" + compile_error, 1, False)
        new = compare(run, baseline, probe=True)["new_diagnostics"]
        self.assertEqual([item["message"] for item in new], [compile_error])


class PackTests(unittest.TestCase):
    def test_version_format(self):
        self.assertEqual(version_id("v1-21-1"), "1.21.1")
        self.assertEqual(pack_metadata("1.21.1")["pack"]["pack_format"], 34)
        modern = pack_metadata("26.3")["pack"]
        self.assertEqual(modern["min_format"], [97, 1])
        self.assertEqual(modern["max_format"], [97, 1])
        self.assertNotIn("pack_format", modern)

    def test_pack_keeps_metadata_and_does_not_change_inputs(self):
        with TemporaryDirectory() as workspace:
            root = Path(workspace)
            baseline = root / "original"
            transformed = root / "transformed"
            shader = "core/gui.fsh"
            for folder in (baseline, transformed):
                (folder / "core").mkdir(parents=True)
                (folder / shader).write_bytes(b"void main(){}")
            (baseline / "core/gui.json").write_text("{}", encoding="utf-8")
            first = root / "a.zip"
            second = root / "b.zip"
            build_pack("1.21.1", transformed, first, baseline=baseline, trace=True)
            build_pack("1.21.1", transformed, second, baseline=baseline, trace=True)
            self.assertEqual(first.read_bytes(), second.read_bytes())
            with ZipFile(first) as archive:
                self.assertEqual(archive.read(SHADER_PREFIX + "core/gui.json"), b"{}")
                self.assertIn(b"// MC_GLSL_RUNTIME_FILE core/gui.fsh", archive.read(SHADER_PREFIX + shader))
            self.assertEqual((transformed / shader).read_bytes(), b"void main(){}")
            (baseline / "core/gui.vsh").touch()
            with self.assertRaisesRegex(ValueError, "vanilla shader files missing"):
                build_pack("1.21.1", transformed, first, baseline=baseline)

    def test_collects_only_marked_shader_paths(self):
        with TemporaryDirectory() as workspace:
            directory = Path(workspace)
            (directory / "FS_example.glsl").write_bytes(
                b"#version 150\n// MC_GLSL_RUNTIME_FILE include/fog.glsl\n// MC_GLSL_RUNTIME_FILE core/gui.fsh\n"
            )
            result = collect_coverage(directory, ["core/gui.fsh", "core/gui.vsh"], ["include/fog.glsl"])
            self.assertEqual(result["stages"], ["core/gui.fsh"])
            self.assertEqual(result["unobserved_stages"], ["core/gui.vsh"])
            self.assertEqual(result["includes"], ["include/fog.glsl"])


class RunnerTests(unittest.TestCase):
    def test_input_accepts_a_snapshot_root_for_obfuscated_runs(self):
        with TemporaryDirectory() as workspace:
            root = Path(workspace)
            version = root / "v1-21-4"
            (version / "obfuscated" / "shaders").mkdir(parents=True)
            args = SimpleNamespace(variant="obfuscated", input=str(root))
            self.assertEqual(input_folder(args, "v1-21-4", "1.21.4"), version / "obfuscated")

    def test_trace_evidence_is_separated_by_scenario_and_variant(self):
        title = {"input": "snapshot", "pack_applied": True, "coverage": {
            "stages": ["core/terrain.vsh"], "includes": ["include/fog.glsl"],
        }}
        world = {**title, "coverage": {
            "stages": ["post/transparency.fsh"], "includes": [],
        }}
        variants = {"minified": title, "trace-minified": title, "world-minified": world,
                    "world-trace-minified": world, "trace": title}
        self.assertEqual(coverage_evidence(variants, "minified")["stages_by_extension"], {"vsh": 1})
        self.assertEqual(coverage_evidence(variants, "minified", world=True)["stages_by_directory"], {"post": 1})
        variants["trace-minified"] = {**title, "input": "older-snapshot"}
        self.assertEqual(coverage_evidence(variants, "minified")["runs"], [])

    def test_coverage_compares_paths_and_requires_evidence(self):
        baseline = {"runs": ["trace"], "stages": ["core/a.fsh"], "includes": None}
        current = {"runs": ["trace-obfuscated-balanced"], "stages": ["core/b.fsh"], "includes": None}
        self.assertEqual(compare_coverage(current, baseline), {
            "status": "different", "added_stages": ["core/b.fsh"], "missing_stages": ["core/a.fsh"],
            "added_includes": [], "missing_includes": [],
        })
        self.assertEqual(compare_coverage({**current, "runs": []}, baseline), {"status": "unavailable"})

    def test_labeled_probe_evidence_excludes_prior_runs(self):
        source = {"input": "snapshot", "packed_stages": ["core/old.vsh", "core/new.vsh"]}
        probe = dict(source, source_variant="obfuscated-balanced")
        variants = {
            "obfuscated-balanced": source,
            "obfuscated-balanced-typed": source,
            "probe-vertex-obfuscated-balanced": dict(
                probe, probe={"compiler_marker": True, "observed": ["core/old.vsh"]},
            ),
            "probe-vertex-obfuscated-balanced-typed": dict(
                probe, run_variant="obfuscated-balanced-typed",
                probe={"compiler_marker": True, "observed": ["core/new.vsh"]},
            ),
        }
        self.assertEqual(coverage_evidence(variants, "obfuscated-balanced-typed")["stages"], ["core/new.vsh"])
        self.assertEqual(coverage_evidence(variants, "obfuscated-balanced")["stages"], ["core/old.vsh"])

    def test_snapshot_rechecks_reuse_only_unchanged_versions(self):
        current, previous = "obfuscated-balanced-r3", "obfuscated-balanced-typed"
        shader = "core/a.vsh"
        title = {"status": "startup_pass", "diagnostics": [],
                 "coverage_evidence": {"runs": ["trace"], "stages": [shader], "includes": None}}
        snapshots = {current: {"source": {
            "previous_run": previous,
            "changed_shader_paths": {"changed": [shader], "unchanged": [], "pending": [shader]},
        }}}
        runs = {
            "changed": {current: title, previous: title},
            "unchanged": {previous: title},
            "pending": {previous: title},
            "outside_snapshot": {previous: title},
        }
        rows = snapshot_rechecks(runs, snapshots)[current]
        self.assertEqual(rows["changed"]["changed_shaders_observed_at_title"], [shader])
        self.assertEqual(rows["changed"]["coverage_vs_previous"]["status"], "equal")
        self.assertTrue(rows["unchanged"]["reused"])
        self.assertEqual(rows["unchanged"]["run"], previous)
        self.assertFalse(rows["pending"]["reused"])
        self.assertEqual(rows["pending"]["title_status"], "untested")
        self.assertNotIn("outside_snapshot", rows)

    def test_glowing_scene_writes_modern_worldgen_and_datapack(self):
        with TemporaryDirectory() as workspace:
            root = Path(workspace)
            jar = root / "26.3.jar"
            with ZipFile(jar, "w") as archive:
                archive.writestr("version.json",
                                 '{"name":"26.3","world_version":5000,"pack_version":{"data_major":121,"data_minor":0}}')
                archive.writestr("data/minecraft/worldgen/world_preset/flat.json",
                                 '{"dimensions":{"minecraft:overworld":{"generator":{"settings":{}}}}}')
            write_scene(root, jar, glowing=True)
            scene = root / "datapacks" / "scene"
            self.assertTrue((root / "data/minecraft/world_gen_settings.dat").is_file())
            self.assertIn('"min_format": [121, 0]', (scene / "pack.mcmeta").read_text())
            function = (scene / "data/mcglsl/function/prepare.mcfunction").read_text()
            self.assertIn("Glowing:1b", function)
            self.assertIn("gamerule minecraft:advance_time false", function)
            self.assertIn(f"tag=mcglsl_glowing,distance=..1] run say {WORLD_READY}", function)

    def test_pixel_diff_reports_exact_and_tolerated_changes(self):
        with patch("world.decode_frame", side_effect=[bytes([0, 0, 0, 1, 2, 3]), bytes([2, 0, 0, 1, 5, 3])]):
            diff = pixel_diff(Path("a.png"), Path("b.png"))
        self.assertEqual(diff["different_pixels"], 2)
        self.assertEqual(diff["pixels_over_tolerance"], 1)
        self.assertEqual(diff["max_channel_delta"], 3)

    def test_labeled_screenshots_pair_same_index_with_previous_run(self):
        with TemporaryDirectory() as workspace:
            current, previous = (Path(workspace) / name for name in ("current", "previous"))
            for directory in (current, previous):
                directory.mkdir()
                for index in range(1, 4):
                    (directory / f"frame-{index}.png").touch()
            with patch("world.pixel_diff", side_effect=lambda first, second: (first, second)):
                pairs = screenshot_evidence(current, previous=previous)["vs_previous"]
            self.assertEqual(pairs, [(previous / f"frame-{i}.png", current / f"frame-{i}.png") for i in range(1, 4)])

    def test_timeout_stops_launcher(self):
        with TemporaryDirectory() as workspace:
            root = Path(workspace)
            fake = root / "fake.py"
            fake.write_text("import time\ntime.sleep(60)\n", encoding="utf-8")
            with patch("run.LAUNCHER", fake):
                returncode, timed_out = run_client(root, "26.3", root / "pack.zip", root / "log.txt", 0.1, False, None)
            self.assertTrue(timed_out)
            self.assertNotEqual(returncode, 0)


if __name__ == "__main__":
    unittest.main()
