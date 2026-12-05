#!/usr/bin/env python3
"""Build the UI release archives and test them with an external app, without uploading.

Packaging resolves unpublished members locally in an invocation-owned target.
The clean release check packages a private checkout of the selected Git commit.
All subsequent internal code comes exclusively from inspected, extracted archives.
Archive builds and fixture children use a fresh external target and explicit host
environment. Linked and dynamic acceptance execute the Cargo-built consumer directly.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import shutil
import subprocess
import tarfile
import tempfile
import tomllib

from package_inputs import reconcile

ROOT = Path(__file__).resolve().parents[1]
RELEASE = tomllib.loads((ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
SCHEMA_OWNER = "neocogi-ui-contracts"
PROVIDER = "neocogi-ui-dylib"
CONSUMER = "neocogi-ui-package-consumer"
SHARED_README_PACKAGES = {"neocogi-ui", PROVIDER}
PUBLIC_PACKAGES = {SCHEMA_OWNER, *SHARED_README_PACKAGES}
PRIVATE_CHOICE_SCHEMA = "neocogi/ui/runtime/internal/choice_menu.ncidl"
PRIVATE_CHOICE_PARTS = PurePosixPath(PRIVATE_CHOICE_SCHEMA).parts
PRIVATE_CHOICE_PATH = PurePosixPath("schemas/runtime") / PRIVATE_CHOICE_SCHEMA
# The Ubuntu release check uses installed host tools and system libraries.
# The script passes its Cargo settings to nested builds and tests.
HOST_ENVIRONMENT = (
    "HOME", "PATH", "LANG", "LC_ALL", "LC_CTYPE",
    "RUSTUP_HOME", "RUSTUP_DIST_SERVER", "RUSTUP_UPDATE_ROOT",
    "CC", "CXX", "AR", "RANLIB", "PKG_CONFIG", "PKG_CONFIG_PATH", "PKG_CONFIG_LIBDIR",
    "HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY",
    "http_proxy", "https_proxy", "all_proxy", "no_proxy",
    "SSL_CERT_FILE", "SSL_CERT_DIR", "CURL_CA_BUNDLE",
    "CARGO_HTTP_PROXY", "CARGO_HTTP_CAINFO", "CARGO_HTTP_PROXY_CAINFO",
    "CARGO_BUILD_JOBS", "CARGO_PROFILE_DEV_DEBUG", "CARGO_PROFILE_TEST_DEBUG", "CARGO_INCREMENTAL",
)


def run(arguments, *, cwd=ROOT, env=None, capture=False):
    """Sequence one foreground command and preserve its concrete failure and diagnostics."""
    print("+ " + " ".join(str(arg) for arg in arguments), flush=True)
    if capture:
        return subprocess.check_output(arguments, cwd=cwd, env=env, text=True)
    subprocess.run(arguments, cwd=cwd, env=env, check=True)


def workspace_packages(metadata):
    """Index actual workspace members by package name, independent of dependency aliases."""
    members = set(metadata["workspace_members"])
    return {package["name"]: package for package in metadata["packages"] if package["id"] in members}


def exact_peer(owner, name, requirement, workspace):
    """Return the public peer's metadata or reject an internal dependency that cannot be released."""
    peer = workspace.get(name)
    if peer is not None:
        if name not in PUBLIC_PACKAGES:
            raise ValueError(f"release depends on private package: {owner} -> {name}")
        if requirement != "=" + RELEASE:
            raise ValueError(f"internal dependency is not exact: {owner} -> {name}")
    return peer


def release_packages(workspace, *, root=ROOT):
    """Admit only the documented reusable package set and an exact registry dependency closure."""
    selected = {}
    for name, package in workspace.items():
        path = Path(package["manifest_path"]).relative_to(root)
        public = path.parts[0] == "crates"
        if package["version"] != RELEASE:
            raise ValueError(f"workspace release version differs: {package['name']}")
        if package["publish"] != (["crates-io"] if public else []):
            raise ValueError(f"unexpected publication policy: {package['name']}")
        if public:
            selected[name] = package
    if set(selected) != PUBLIC_PACKAGES:
        raise ValueError("release must contain exactly contracts, static UI and UI dylib")
    for package in selected.values():
        for dependency in package["dependencies"]:
            name = dependency["name"]
            peer = exact_peer(package["name"], name, dependency["req"], workspace)
            path = dependency.get("path")
            if peer is None:
                if path:
                    raise ValueError(f"release depends on a nonmember path: {package['name']} -> {name}")
            elif not path or Path(path).resolve() != Path(peer["manifest_path"]).resolve().parent:
                raise ValueError(f"incorrect checkout path for internal dependency: {package['name']} -> {name}")
    return selected


def schema_inventory(package):
    """Derive the expected packaged schema paths from the owning checkout package."""
    root = Path(package["manifest_path"]).parent
    return {path.relative_to(root).as_posix() for path in (root / "schemas").rglob("*.ncidl") if path.is_file()}


def archive_manifest(archive, package, workspace, *, shared_readme, provenance=None):
    """Verify safe normalized contents, the shared README and optional source provenance."""
    package_name = package["name"]
    prefix = package_name + "-" + package["version"]
    with tarfile.open(archive) as bundle:
        members = bundle.getmembers()
        names = set()
        schemas = set()
        has_private_choice = False
        for member in members:
            path = PurePosixPath(member.name)
            if (path.is_absolute() or ".." in path.parts or not path.parts or path.parts[0] != prefix
                    or member.name != path.as_posix() or "\\" in member.name):
                raise ValueError(f"unsafe archive path: {member.name}")
            if not (member.isfile() or member.isdir()) or member.name in names:
                raise ValueError(f"nonregular or repeated archive member: {member.name}")
            names.add(member.name)
            relative = path.relative_to(prefix)
            if relative.parts[-len(PRIVATE_CHOICE_PARTS):] == PRIVATE_CHOICE_PARTS:
                if package_name != "neocogi-ui" or member.name != f"{prefix}/{PRIVATE_CHOICE_PATH}" or not member.isfile():
                    raise ValueError(f"incorrect private choice-menu schema ownership: {package_name}/{relative}")
                has_private_choice = True
            if relative.parts[:2] == ("schemas", "neocogi") and package_name != SCHEMA_OWNER:
                raise ValueError(f"incorrect public schema ownership: {package_name}/{relative}")
            if member.isfile() and relative.parts[:1] == ("schemas",) and relative.suffix == ".ncidl":
                schemas.add(relative.as_posix())
        if package_name == "neocogi-ui" and not has_private_choice:
            raise ValueError(f"missing private choice-menu schema: {package_name}/{PRIVATE_CHOICE_PATH}")
        for required in ["Cargo.toml", "README.md", "LICENSE"]:
            if f"{prefix}/{required}" not in names:
                raise ValueError(f"missing archive input: {package['name']}/{required}")
        manifest = tomllib.loads(bundle.extractfile(f"{prefix}/Cargo.toml").read().decode())
        identity = manifest["package"]
        if identity["name"] != package["name"] or identity["version"] != RELEASE:
            raise ValueError("archive identity differs from selected release")
        if package_name in SHARED_README_PACKAGES:
            readme = bundle.getmember(f"{prefix}/README.md")
            if (identity.get("readme") != "README.md" or not readme.isfile()
                    or bundle.extractfile(readme).read() != shared_readme):
                raise ValueError(f"archive README differs from the workspace README: {package_name}")
        if provenance is not None:
            commit, path = provenance
            vcs_entry = f"{prefix}/.cargo_vcs_info.json"
            if vcs_entry not in names or not bundle.getmember(vcs_entry).isfile():
                raise ValueError(f"missing VCS provenance for {package_name}")
            try:
                vcs = json.load(bundle.extractfile(vcs_entry))
            except (UnicodeError, json.JSONDecodeError) as error:
                raise ValueError(f"invalid VCS provenance for {package_name}") from error
            git = vcs.get("git") if isinstance(vcs, dict) else None
            if (not isinstance(git, dict) or git.get("sha1") != commit
                    or git.get("dirty", False) is not False or vcs.get("path_in_vcs") != path):
                raise ValueError(f"archive provenance differs from clean source {commit}: {package_name}")
        for table in [manifest, *manifest.get("target", {}).values()]:
            for group in ["dependencies", "build-dependencies", "dev-dependencies"]:
                for alias, dependency in table.get(group, {}).items():
                    if isinstance(dependency, str):
                        dependency = {"version": dependency}
                    name = dependency.get("package", alias)
                    if any(key in dependency for key in ["git", "path", "workspace", "registry", "registry-index", "branch", "tag", "rev"]):
                        raise ValueError(f"nonregistry archive dependency: {package['name']} -> {name}")
                    exact_peer(package["name"], name, dependency.get("version"), workspace)
                    if not dependency.get("version"):
                        raise ValueError(f"unversioned archive dependency: {name}")
        expected = schema_inventory(package)
        if schemas != expected:
            raise ValueError(f"incorrect schema inventory for {package['name']}: missing={sorted(expected - schemas)}, unexpected={sorted(schemas - expected)}")
        if any("/scripts/" in name or "/.agents/" in name or "/target/" in name for name in names):
            raise ValueError("repository-only files leaked into archive")
    return prefix


def patch_configuration(packages, locations):
    """Resolve exactly this unpublished release from explicit local contents; no other sources change."""
    return "[patch.crates-io]\n" + "".join(name + "={path=" + json.dumps(str(locations[name])) + "}\n" for name in sorted(packages))


def selected_artifact(messages, *, manifest, name, kind, target):
    """Require one final artifact of the named target in the exact archive/consumer manifest."""
    paths = []
    for line in messages.splitlines():
        record = json.loads(line)
        if (record.get("reason") != "compiler-artifact" or record.get("manifest_path") != str(manifest)
                or record["profile"]["test"]):
            continue
        artifact = record["target"]
        if artifact["name"] != name or artifact["kind"] != [kind] or artifact["crate_types"] != [kind]:
            continue
        if kind == "bin":
            candidates = [record["executable"]] if record["executable"] else []
        else:
            candidates = [path for path in record["filenames"] if Path(path).suffix in {".so", ".dylib", ".dll"}]
        if len(candidates) != 1:
            raise ValueError(f"expected one final Cargo {kind} output for {name}")
        paths.append(Path(candidates[0]))
    if len(paths) != 1:
        raise ValueError(f"expected one Cargo {kind} artifact for {name} from {manifest}")
    path = paths[0]
    if not path.is_absolute() or not path.resolve().is_relative_to(target.resolve()) or not path.is_file():
        raise ValueError(f"Cargo artifact for {name} is missing or outside the private target: {path}")
    return path


def build_consumer(cargo, flags, *, outside, environment):
    """Build the independent consumer with the features declared in its own manifest."""
    messages = run([*cargo, "build", "-p", CONSUMER, "--bin", CONSUMER,
                    "--message-format=json-render-diagnostics", *flags], cwd=outside, env=environment, capture=True)
    return selected_artifact(messages, manifest=outside / "consumer/Cargo.toml", name=CONSUMER,
                             kind="bin", target=Path(environment["CARGO_TARGET_DIR"]))


def archive_command(cargo, packages, flags, resolution, target, *, allow_dirty, publish_dry_run):
    """Construct a package or nonuploading publish preflight over exactly the admitted release."""
    command = [*cargo, "publish", "--dry-run"] if publish_dry_run else [*cargo, "package"]
    command += ["--locked", "--no-verify", *flags, "--config", str(resolution), "--target-dir", str(target)]
    if allow_dirty: command.append("--allow-dirty")
    for name in sorted(packages): command += ["-p", name]
    return command


def source_arguments(source):
    """Select source inputs and their own Cargo settings from a controlled working directory."""
    arguments = ["--manifest-path", str(source / "Cargo.toml")]
    for name in ("config", "config.toml"):
        config = source / ".cargo" / name
        if config.is_file():
            arguments.extend(["--config", str(config)])
            break
    return arguments


def qualification_environment(outside, *, offline):
    """Own Cargo policy and all scratch output while reusing the caller's registry/Git caches.

    Trybuild creates child Cargo workspaces below CARGO_TARGET_DIR. Keeping that
    target and TMPDIR under an ancestry free of Cargo config keeps generated
    workspaces under the same policy as the extracted archive workspace.
    """
    outside = outside.resolve()
    if outside.is_relative_to(ROOT.resolve()):
        raise ValueError("archive validation directory must be outside the checkout")
    # Cargo probes both spellings in every parent of its working directory.
    for parent in (outside, *outside.parents):
        for name in ("config", "config.toml"):
            config = parent / ".cargo" / name
            if config.exists():
                raise ValueError(f"archive validation directory inherits Cargo configuration: {config}")
    home = outside / "cargo-home"
    home.mkdir()
    scratch = outside / "tmp"
    scratch.mkdir()
    original_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")).resolve()
    for name in ["registry", "git"]:
        if (original_home / name).exists():
            (home / name).symlink_to(original_home / name, target_is_directory=True)
    environment = {name: os.environ[name] for name in HOST_ENVIRONMENT if name in os.environ}
    if "RUSTUP_HOME" in environment:
        environment["RUSTUP_HOME"] = str(Path(environment["RUSTUP_HOME"]).resolve())
    environment.update(CARGO_HOME=str(home), CARGO_TARGET_DIR=str(outside / "target"), TMPDIR=str(scratch))
    if offline:
        environment["CARGO_NET_OFFLINE"] = "true"
    return environment


def committed_checkout(destination, commit):
    """Materialize the exact release tree and its Git metadata without changing the caller's checkout."""
    # A local shared clone borrows immutable Git objects without copying history.
    # It has an independent index and worktree, so live source edits cannot enter the archives.
    run(["git", "clone", "--quiet", "--shared", "--no-checkout", "--", str(ROOT), str(destination)])
    run(["git", "checkout", "--quiet", "--detach", commit], cwd=destination)
    return destination


def qualify(*, offline=False, allow_dirty=False, stable=None, output=None, publish_dry_run=False):
    """Build actual archives, inspect them and execute only extracted internal implementation code."""
    if offline and publish_dry_run:
        raise ValueError("Cargo publication preflight needs registry access; omit --offline or use package mode")
    commit = None
    if not allow_dirty:
        if run(["git", "status", "--porcelain"], capture=True).strip():
            raise ValueError("release qualification requires a clean committed tree; --allow-dirty is for development")
        commit = run(["git", "rev-parse", "--verify", "HEAD"], capture=True).strip()
    if output and output.resolve().exists():
        raise ValueError(f"release output already exists: {output.resolve()}")
    flags = ["--offline"] if offline else []
    with tempfile.TemporaryDirectory(prefix="neocogi-ui-release-") as temporary:
        outside = Path(temporary).resolve()
        environment = qualification_environment(outside, offline=offline)
        source = committed_checkout(outside / "source", commit) if commit is not None else ROOT
        reconcile(check=True, root=source)
        toolchain = tomllib.loads((source / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
        environment["RUSTUP_TOOLCHAIN"] = toolchain
        cargo = ["cargo", "+" + toolchain]
        source_flags = [*flags, *source_arguments(source)]
        metadata = json.loads(run([*cargo, "metadata", "--locked", "--format-version=1", *source_flags],
                                  cwd=outside, env=environment, capture=True))
        workspace = workspace_packages(metadata)
        packages = release_packages(workspace, root=source)
        packaging_target = outside / "packaging-target"
        resolution = outside / "packaging.toml"
        resolution.write_text(patch_configuration(packages, {name: Path(p["manifest_path"]).parent for name, p in packages.items()}))
        command = archive_command(cargo, packages, source_flags, resolution, packaging_target,
                                  allow_dirty=allow_dirty, publish_dry_run=publish_dry_run)
        # No checkout code is compiled here. This resolution-only patch handles
        # exact internal registry edges before registry versions are uploaded.
        run(command, cwd=outside, env=environment)
        # The pinned workspace publisher retains its upload candidates separately
        # from `cargo package` output; never inspect stale candidates from the other mode.
        archive_directory = packaging_target / "package"
        if publish_dry_run: archive_directory /= "tmp-crate"
        locations = {}
        inventory = {}
        shared_readme = (source / "README.md").read_bytes()
        for name, package in sorted(packages.items()):
            archive = archive_directory / f"{name}-{RELEASE}.crate"
            relative = Path(package["manifest_path"]).parent.relative_to(source)
            provenance = (commit, relative.as_posix()) if commit is not None else None
            prefix = archive_manifest(archive, package, workspace, shared_readme=shared_readme,
                                      provenance=provenance)
            parent = outside / relative.parent
            parent.mkdir(parents=True, exist_ok=True)
            with tarfile.open(archive) as bundle:
                bundle.extractall(parent, filter="data")
            destination = outside / relative
            (parent / prefix).rename(destination)
            locations[name] = destination
            with archive.open("rb") as contents:
                inventory[archive.name] = hashlib.file_digest(contents, "sha256").hexdigest()
        shutil.copytree(source / "scripts/package-consumer", outside / "consumer")
        members = [str(path.relative_to(outside)) for path in locations.values()] + ["consumer"]
        manifest = "[workspace]\nresolver='3'\nmembers=" + json.dumps(members) + "\n"
        (outside / "Cargo.toml").write_text(manifest)
        shutil.copyfile(source / "Cargo.lock", outside / "Cargo.lock")
        (Path(environment["CARGO_HOME"]) / "config.toml").write_text(patch_configuration(packages, locations))
        # These commands have no repository .cargo/config.toml, scripts, assets,
        # authored schemas or source paths outside the extracted release set.
        artifacts = run([*cargo, "build", "--workspace", "--lib", "--all-features",
                         "--message-format=json-render-diagnostics", *flags], cwd=outside, env=environment, capture=True)
        library = selected_artifact(artifacts, manifest=locations[PROVIDER] / "Cargo.toml", name="nc_ui",
                                    kind="cdylib", target=Path(environment["CARGO_TARGET_DIR"]))
        executable = build_consumer(cargo, flags, outside=outside, environment=environment)
        run([executable], cwd=outside, env=environment)
        run([executable, library], cwd=outside, env=environment)
        run([*cargo, "clippy", "-p", CONSUMER, "--all-targets", *flags, "--", "-D", "warnings"], cwd=outside, env=environment)
        if stable:
            stable_environment = dict(environment, RUSTUP_TOOLCHAIN=stable)
            executable = build_consumer(["cargo", "+" + stable], flags, outside=outside, environment=stable_environment)
            run([executable], cwd=outside, env=stable_environment)
        run([*cargo, "test", "--workspace", "--all-features", *flags], cwd=outside, env=environment)
        if output:
            output = output.resolve()
            output.mkdir(parents=True)
            for filename in inventory:
                shutil.copyfile(archive_directory / filename, output / filename)
            (output / "SHA256SUMS").write_text("".join(digest + "  " + name + "\n" for name, digest in sorted(inventory.items())))
            receipt = {"version": RELEASE, "source_commit": commit,
                       "mode": "publish-dry-run" if publish_dry_run else "package"}
            (output / "RELEASE.json").write_text(json.dumps(receipt, indent=2) + "\n")
    print(f"PASS: {len(packages)} inspected archives, extracted tests and static/dynamic external consumers", flush=True)


def main():
    """Network, dirty-tree, stable compiler and retained archive policies are explicit caller choices."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--allow-dirty", action="store_true")
    parser.add_argument("--stable-toolchain")
    parser.add_argument("--publish-dry-run", action="store_true", help="Use Cargo publish --dry-run to create archives; never upload")
    parser.add_argument("--output", type=Path)
    options = parser.parse_args()
    qualify(offline=options.offline, allow_dirty=options.allow_dirty, stable=options.stable_toolchain,
            output=options.output, publish_dry_run=options.publish_dry_run)


if __name__ == "__main__":
    main()
