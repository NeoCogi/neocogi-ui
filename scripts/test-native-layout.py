#!/usr/bin/env python3
"""Exercise real Cargo outputs, cache restoration and relocated native startup.

This is an acceptance test, not an application build helper. Production staging
never invokes Cargo. --run requires an SDL/Vulkan-capable desktop (or Xvfb).
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
LIBRARIES = ("libnc_ui.so", "libnc_platform.so", "libneocogi_com_serialization_dylib.so")
FULL = ("neocogi-demo-full", "neocogi-demo-full")
SIMPLE = ("neocogi-demo-basic", "neocogi-demo-simple")


def build(profile, application=FULL, renderer="glow", target_dir=None):
    """Build one selection into Cargo's ordinary profile and read its reported artifacts."""
    package, binary = application
    command = ["cargo", "build", "--locked", "-p", package, "--bin", binary, "--profile", profile,
               "--no-default-features", "--features", f"dynamic,{renderer}",
               "--message-format=json-render-diagnostics"]
    if target_dir is not None:
        command.extend(["--target-dir", str(target_dir)])
    environment = os.environ.copy()
    environment.pop("NEOCOGI_NATIVE_OUTPUT_DIR", None)
    result = subprocess.run(command, cwd=ROOT, env=environment, capture_output=True, text=True, check=False)
    assert result.returncode == 0, result.stderr
    messages = [json.loads(line) for line in result.stdout.splitlines() if line.startswith("{")]
    artifacts = [message for message in messages if message.get("reason") == "compiler-artifact"]
    executable = next(Path(a["executable"]) for a in artifacts if a.get("executable")
                      and a["target"]["name"] == binary)
    return executable, artifacts


def digest(path):
    """Compare complete artifacts rather than timestamps or backend labels."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


def selected_libraries(executable, artifacts):
    """Check the deployed bytes against the exact Cargo artifact for each provider."""
    outputs = [Path(filename) for artifact in artifacts if artifact["target"]["kind"] == ["cdylib"]
               for filename in artifact["filenames"]]
    selected = {}
    for name in LIBRARIES:
        sources = [path for path in outputs if path.name == name]
        assert len(sources) == 1, f"expected one Cargo artifact for {name}, found {sources}"
        selected[name] = digest(sources[0])
        assert digest(executable.parent / "lib" / name) == selected[name], f"staged bytes differ from {sources[0]}"
    return selected


def run_direct(executable, directory):
    """Run the reported executable outside its application directory for two frames."""
    environment = {key: value for key, value in os.environ.items()
                   if key not in ("LD_LIBRARY_PATH", "DYLD_LIBRARY_PATH", "DYLD_FALLBACK_LIBRARY_PATH")}
    environment["NEOCOGI_DEMO_FRAMES"] = "2"
    return subprocess.run([executable], cwd=directory, env=environment, capture_output=True, text=True, timeout=45)


def expect_startup(executable, directory):
    """Require direct startup and successful presentation."""
    result = run_direct(executable, directory)
    assert result.returncode == 0, result.stdout + result.stderr


def cache_checks(profile, executable, artifacts, desktop):
    """Switch named applications in one profile and restore a cached selection."""
    root = executable.parent
    full_bytes = digest(executable)
    glow = selected_libraries(executable, artifacts)
    if desktop is not None:
        expect_startup(executable, desktop)

    simple, artifacts = build(profile, SIMPLE, "vulkan")
    assert simple != executable and simple.parent == root
    assert digest(executable) == full_bytes, "sibling build changed the earlier executable"
    vulkan = selected_libraries(simple, artifacts)
    assert vulkan["libnc_platform.so"] != glow["libnc_platform.so"], "renderer switch retained the Glow provider"
    assert vulkan["libnc_ui.so"] != glow["libnc_ui.so"], "basic build retained the full UI provider"
    if desktop is not None:
        mixed = run_direct(executable, desktop)
        assert mixed.returncode != 0, "full Glow demo ran against the Vulkan provider"
        for diagnostic in ("neocogi.platform.glow", "NC_E_NOT_FOUND(-7)", "Rerun Cargo", "--target-dir"):
            assert diagnostic in mixed.stderr, mixed.stdout + mixed.stderr
        print("Unchanged full executable reported its mismatched Vulkan provider")

    restored, artifacts = build(profile)
    assert restored == executable
    assert selected_libraries(restored, artifacts) == glow, "cached full build retained the simple provider selection"
    if desktop is not None:
        expect_startup(restored, desktop)

    library = root / "lib/libnc_ui.so"
    asset = root / "assets/WHITE.png"
    originals = {path: digest(path) for path in (library, asset)}
    for path in originals:
        path.unlink()
    build(profile)
    for path, expected in originals.items():
        assert digest(path) == expected, f"deleted output was not restored: {path}"
    # Cargo records the compilation start time. Outputs restored during macro
    # expansion are newer and can require one following compile to settle its
    # timestamp dep-info. This must converge, rather than rebuild indefinitely.
    build(profile)
    _, artifacts = build(profile)
    assert all(a["fresh"] for a in artifacts), "unchanged layout unnecessarily rebuilt Cargo units"
    print("Cached full selection and deleted library/resource were restored")


def isolated_checks(profile, full, full_artifacts, directory):
    """Build the simple demo in a second target directory, then launch both directly."""
    # Reuse the restored first target. Put the other Cargo cache on the same disk.
    with tempfile.TemporaryDirectory(prefix="neocogi-isolated-target-", dir=full.parent.parent) as target_dir:
        simple, artifacts = build(profile, SIMPLE, "vulkan", target_dir)
        assert simple.parent != full.parent
        selected_libraries(simple, artifacts)
        selected_libraries(full, full_artifacts)
        expect_startup(full, directory)
        expect_startup(simple, directory)
        print("Full Glow and simple Vulkan ran directly from separate Cargo target directories")


def inspect(executable):
    """Reject private paths in deployed ELF bytes, including loader metadata."""
    libraries = [executable.parent / "lib" / name for name in LIBRARIES]
    assert all(path.is_file() for path in libraries), libraries
    private = {str(ROOT), str(Path.home()), str(executable.parent)}
    for name in ("CARGO_HOME", "RUSTUP_HOME"):
        if os.environ.get(name):
            private.add(os.environ[name])
    for binary in [executable, *libraries]:
        data = binary.read_bytes()
        for path in private:
            assert path.encode() not in data, f"private build path {path!r} in {binary}"
        dynamic = subprocess.check_output(["readelf", "-d", binary], text=True)
        assert all(name not in dynamic for name in ("libnc_com", "libneocogi_com_host")), f"COM services must be supplied by the host: {binary}"
        search = [line for line in dynamic.splitlines() if "RPATH" in line or "RUNPATH" in line]
        for line in search:
            paths = line.split("[", 1)[1].split("]", 1)[0].split(":")
            assert all(path in ("$ORIGIN/lib", "$ORIGIN") for path in paths), line
        for line in dynamic.splitlines():
            if "(NEEDED)" in line:
                assert "/" not in line.split("[", 1)[1].split("]", 1)[0], line
        print(f"{binary.name}: {binary.stat().st_size} bytes, private-path scan passed")


def relocate(executable, parent):
    """Rename the copied layout; prove required files have no build-tree fallback."""
    before, after = parent / "before", parent / "renamed app"
    before.mkdir()
    shutil.copy2(executable, before / executable.name)
    (before / "lib").mkdir()
    for name in LIBRARIES:
        shutil.copy2(executable.parent / "lib" / name, before / "lib" / name)
    for name in ("assets", "themes"):
        shutil.copytree(executable.parent / name, before / name)
    before.rename(after)
    relocated = after / executable.name
    expect_startup(relocated, parent)
    for relative in ("lib/libnc_ui.so", "lib/libnc_platform.so", "lib/libneocogi_com_serialization_dylib.so", "assets/NORMAL.ttf"):
        required = after / relative
        saved = required.with_name(required.name + ".hidden")
        required.rename(saved)
        try:
            result = run_direct(relocated, parent)
            assert result.returncode != 0, f"missing {relative} silently used a build-machine fallback"
        finally:
            saved.rename(required)
    print("Renamed full app ran for two frames; missing DLL/font failed without fallback")


def main():
    """Select optional cache/desktop acceptance boundaries explicitly."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--profile", default="min-size", choices=("release", "min-size"))
    parser.add_argument("--cache", action="store_true")
    parser.add_argument("--run", action="store_true")
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="neocogi native run ") as directory:
        desktop = Path(directory) if options.run else None
        executable, artifacts = build(options.profile, renderer="glow" if options.cache else "vulkan")
        if options.cache:
            cache_checks(options.profile, executable, artifacts, desktop)
        inspect(executable)
        if desktop is not None:
            if options.cache:
                isolated_checks(options.profile, executable, artifacts, desktop)
            relocate(executable, desktop)


if __name__ == "__main__":
    main()
