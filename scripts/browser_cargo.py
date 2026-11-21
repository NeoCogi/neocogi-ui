"""Resolve the browser scripts' shared Cargo paths and select their Wasm artifacts."""
import argparse
import json
import os
from pathlib import Path
import subprocess


def resolve(package):
    """Use Cargo's effective target directory and the selected workspace member's package ID."""
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--locked", "--no-deps", "--format-version=1"], text=True,
    ))
    package_id, = (
        entry["id"] for entry in metadata["packages"]
        if entry["name"] == package and entry["id"] in metadata["workspace_members"]
    )
    target_dir = Path(metadata["target_directory"])
    override = os.environ.get("NEOCOGI_WASM_BINDGEN")
    bindgen = Path(override).absolute() if override else target_dir / "web-tools/bin/wasm-bindgen"
    return target_dir, package_id, bindgen


def artifact(messages, package_id, kind, binary=None):
    """Select one executable Wasm for the requested binary or library test harness."""
    matches = []
    for line in messages:
        message = json.loads(line)
        if message["reason"] != "compiler-artifact" or message["package_id"] != package_id:
            continue
        target = message["target"]
        if kind not in target["kind"] or message["profile"]["test"] != (kind == "lib"):
            continue
        if binary is not None and target["name"] != binary:
            continue
        executable = message.get("executable")
        if executable and executable in message["filenames"] and Path(executable).suffix == ".wasm":
            matches.append(Path(executable))
    if len(matches) != 1:
        raise ValueError(f"expected one Wasm executable for {binary or package_id}, found {len(matches)}")
    return matches[0]


def main():
    """Run from the workspace root and return only data consumed by the shell wrapper."""
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    resolution = commands.add_parser("resolve")
    resolution.add_argument("package")
    selection = commands.add_parser("artifact")
    selection.add_argument("log", type=Path)
    selection.add_argument("package_id")
    selection.add_argument("kind", choices=("bin", "lib"))
    selection.add_argument("--binary")
    args = parser.parse_args()
    try:
        if args.command == "resolve":
            print(*resolve(args.package), sep="\n")
        else:
            with args.log.open(encoding="utf-8") as messages:
                print(artifact(messages, args.package_id, args.kind, args.binary))
    except subprocess.CalledProcessError as error:
        parser.exit(error.returncode)
    except (OSError, ValueError) as error:
        parser.exit(1, f"Browser Cargo selection failed: {error}\n")


if __name__ == "__main__":
    main()
