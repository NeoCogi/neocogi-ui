#!/usr/bin/env python3
"""Check actual Cargo target profiles without compiling or inventing a build graph.

The runtime previously appeared as a build-tool artifact and silently received
unoptimized/unwinding settings. Inspect Cargo's own unit graph for the complete
Vulkan application; real loader/ABI execution lives in examples/plugins tests.
"""
import json
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[1]
PROVIDERS = {"nc_ui": "neocogi_ui", "nc_platform": "neocogi_platform",
             "neocogi_com_serialization_dylib": "neocogi_com_serialization"}


class NativeBuildProfiles(unittest.TestCase):
    """Deployed DLLs must receive their application's target compilation profile."""

    def check_profile(self, profile, panic, backend="vulkan"):
        """Compare every deployed artifact and rebuilt std with the target root."""
        result = subprocess.run(
            ["cargo", "build", "--locked", "--offline", "-p", "neocogi-demo-full", "--profile", profile,
             "--no-default-features", "--features", f"dynamic,{backend}",
             "-Zunstable-options", "--unit-graph"],
            cwd=ROOT, capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 0, result.stderr)
        units = json.loads(result.stdout)["units"]
        application = next(u for u in units if u["target"]["name"] == "neocogi-demo-full")
        self.assertEqual(application["target"]["kind"], ["bin"])
        expected = application["profile"]
        self.assertEqual(expected["opt_level"], "z")
        self.assertEqual(expected["panic"], panic)
        self.assertEqual(expected["lto"], "fat")
        self.assertEqual(expected["codegen_units"], 1)
        self.assertEqual(expected["strip"], {"resolved": {"Named": "symbols"}})
        self.assertEqual(expected["trim_paths"], "all")
        artifacts = [u for u in units if u["target"]["name"] in PROVIDERS and u["target"]["kind"] == ["cdylib"]]
        self.assertEqual({u["target"]["name"] for u in artifacts}, set(PROVIDERS))
        self.assertEqual(len(artifacts), len(PROVIDERS), "one provider artifact per target graph")
        implementations = []
        for unit in artifacts:
            self.assertIn("-dylib@", unit["pkg_id"], "only a final package owns a discovery export")
            dependency = PROVIDERS[unit["target"]["name"]]
            implementation = units[next(edge["index"] for edge in unit["dependencies"] if edge["extern_crate_name"] == dependency)]
            self.assertEqual(implementation["target"]["crate_types"], ["rlib"])
            self.assertNotIn("dynamic-plugin", implementation["features"])
            implementations.append(implementation)
        # Inspect target Rust linkage only: build scripts and procedural macros
        # are separate host executables and may explicitly use static codecs.
        for root in [application, *implementations]:
            if root["target"]["name"] == "neocogi_com_serialization":
                continue
            owner = root["target"]["name"]
            forbidden = {"neocogi_com_serialization", "neocogi_ui", "neocogi_platform"} - {owner}
            if owner != "neocogi_ui":
                forbidden.update({"fontdue", "ttf_parser"})
            linked = set()
            visited = set()
            pending = [units.index(root)]
            while pending:
                index = pending.pop()
                if index in visited:
                    continue
                visited.add(index)
                unit = units[index]
                if unit["target"]["kind"] in (["cdylib"], ["custom-build"], ["proc-macro"]) or unit["mode"] == "run-custom-build":
                    continue
                name = unit["target"]["name"]
                linked.add(name)
                self.assertNotIn(name, forbidden,
                                 f"{root['target']['name']} must consume provider capabilities instead of linking implementation code")
                pending.extend(edge["index"] for edge in unit["dependencies"])
            if owner == "neocogi_ui":
                self.assertIn("font-rasterization", root["features"])
                self.assertIn("fontdue", linked)
        for unit in artifacts + implementations:
            with self.subTest(provider=unit["target"]["name"]):
                for key in ("opt_level", "panic", "lto", "codegen_units", "strip", "trim_paths"):
                    self.assertEqual(unit["profile"][key], expected[key], key)
                self.assertEqual(unit["profile"].get("rustflags", []), expected.get("rustflags", []))
        standard = [u for u in units if u["target"]["name"] == "std"]
        self.assertEqual(len(standard), 1, "target std must be rebuilt with the selected profile")
        for key in ("opt_level", "panic"):
            self.assertEqual(standard[0]["profile"][key], expected[key], key)
        self.assertEqual(standard[0]["profile"].get("rustflags", []), expected.get("rustflags", []))
        self.assertIn("optimize_for_size", standard[0]["features"])
        if profile == "min-size":
            self.assertIn("-Cforce-unwind-tables=no", expected["rustflags"])
            self.assertIn("-Zlocation-detail=none", expected["rustflags"])
            self.assertIn("-Zfmt-debug=none", expected["rustflags"])
            # Platform's builtin Vulkan writer emits code without a Naga frontend.
            # No Debug-formatting exception is needed by the native shader compiler.
            compilers = [u for u in units if u["target"]["name"] in {"naga", "naga_types"}]
            compiler_packages = {unit["pkg_id"] for unit in compilers}
            if backend == "vulkan":
                self.assertFalse(compilers)
            else:
                self.assertEqual({u["target"]["name"] for u in compilers}, {"naga", "naga_types"})
                for unit in compilers:
                    self.assertEqual(unit["profile"].get("rustflags", []), ["-Zfmt-debug=full"])
            for unit in units:
                if unit["target"]["kind"] in (["proc-macro"], ["custom-build"]) and unit["mode"] == "build":
                    self.assertEqual(unit["profile"]["panic"], "unwind", unit["target"]["name"])
                    flags = ["-Zfmt-debug=full"] if unit["pkg_id"] in compiler_packages else []
                    self.assertEqual(unit["profile"].get("rustflags", []), flags, unit["target"]["name"])

    def test_monolith_links_all_providers_without_dll_artifacts(self):
        """One linkage choice owns UI, Platform and serialization consistently."""
        result = subprocess.run(
            ["cargo", "build", "--locked", "--offline", "-p", "neocogi-demo-full", "--profile", "min-size",
             "--no-default-features", "--features", "monolith,vulkan", "-Zunstable-options", "--unit-graph"],
            cwd=ROOT, capture_output=True, text=True, check=False)
        self.assertEqual(result.returncode, 0, result.stderr)
        units = json.loads(result.stdout)["units"]
        self.assertFalse([unit for unit in units if unit["target"]["kind"] == ["cdylib"]])
        application = next(i for i,unit in enumerate(units) if unit["target"]["name"] == "neocogi-demo-full")
        found,visited,pending = set(),set(),[application]
        while pending:
            index = pending.pop()
            if index in visited:
                continue
            visited.add(index)
            unit = units[index]
            if unit["target"]["kind"] in (["custom-build"], ["proc-macro"]) or unit["mode"] == "run-custom-build":
                continue
            found.add(unit["target"]["name"])
            pending.extend(edge["index"] for edge in unit["dependencies"])
        self.assertTrue(set(PROVIDERS.values()) <= found)
        self.assertIn("fontdue", found, "monolithic demos rasterize through the linked UI provider")

    def test_release_artifacts_use_the_target_profile(self):
        """Artifact-only providers share release settings, never build overrides."""
        self.check_profile("release", "abort")

    def test_plain_min_size_selects_the_complete_target_preset(self):
        """Plain --profile min-size includes std, panic and diagnostic policies."""
        self.check_profile("min-size", "immediate-abort")

    def test_wgpu_retains_its_internal_shader_translation_formatters(self):
        """WGPU's native translators still require executable Debug formatting."""
        self.check_profile("min-size", "immediate-abort", "wgpu")


if __name__ == "__main__":
    unittest.main()
