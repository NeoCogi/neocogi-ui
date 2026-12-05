"""Exercise archive admission, exact release ownership and derived fixture freshness."""
import copy
import hashlib
import io
import json
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import tomllib
import unittest
from unittest.mock import patch

import check_packages as packages
import package_inputs


def metadata():
    """Minimal real metadata shape has one reusable owner and one private application."""
    public = [{"id": name, "name": name, "version": packages.RELEASE,
               "manifest_path": str(packages.ROOT / "crates" / directory / "Cargo.toml"),
               "publish": ["crates-io"], "dependencies": []}
              for name, directory in [(packages.SCHEMA_OWNER, "ui-contracts"), ("neocogi-ui", "ui"), ("neocogi-ui-dylib", "ui-dylib")]]
    private = {"id": "app", "name": "application", "version": packages.RELEASE,
               "manifest_path": str(packages.ROOT / "examples/app/Cargo.toml"), "publish": [], "dependencies": []}
    return {"workspace_members": [p["id"] for p in public] + ["app"], "packages": public + [private]}


def release(fixture):
    """Select the release from the same indexed metadata used by qualification."""
    return packages.release_packages(packages.workspace_packages(fixture))


def cargo_artifact(manifest, name, kind, path):
    """Describe the relevant fields of one final Cargo compiler-artifact message."""
    return {"reason": "compiler-artifact", "manifest_path": str(manifest), "profile": {"test": False},
            "target": {"name": name, "kind": [kind], "crate_types": [kind]},
            "executable": str(path) if kind == "bin" else None, "filenames": [str(path)]}


class ReleaseSelection(unittest.TestCase):
    """Registry policy must reject incomplete, mixed or accidentally expanded releases."""
    def test_private_examples_and_exact_release_are_enforced(self):
        current = metadata()
        self.assertEqual(set(release(current)), packages.PUBLIC_PACKAGES)
        for field, value in [("publish", ["crates-io"]), ("version", "0.0.0")]:
            changed = copy.deepcopy(current)
            changed["packages"][-1][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError): release(changed)

    def test_private_workspace_and_nonmember_checkout_dependencies_are_rejected(self):
        for name, path, message in [("application", None, "private package"),
                                    ("application", "/local", "private package"),
                                    ("external", "/local", "nonmember path")]:
            current = metadata()
            current["packages"][0]["dependencies"] = [{"name": name, "path": path, "kind": "dev", "req": "=" + packages.RELEASE}]
            with self.subTest(name=name, path=path), self.assertRaisesRegex(ValueError, message):
                release(current)

    def test_missing_or_additional_public_package_is_rejected(self):
        current = metadata()
        current["packages"].pop(1)
        with self.assertRaisesRegex(ValueError, "exactly"):
            release(current)
        current = metadata()
        extra = copy.deepcopy(current["packages"][0])
        extra.update(id="extra", name="extra")
        current["packages"].append(extra)
        current["workspace_members"].append("extra")
        with self.assertRaisesRegex(ValueError, "exactly"):
            release(current)

    def test_aliased_target_specific_dev_and_build_peers_require_the_actual_path_and_exact_version(self):
        current = metadata()
        path = str(packages.ROOT / "crates/ui")
        for kind in (None, "dev", "build"):
            correct = {"name": "neocogi-ui", "rename": "implementation", "path": path, "kind": kind,
                       "target": "cfg(unix)", "req": "=" + packages.RELEASE}
            current["packages"][0]["dependencies"] = [correct, {"name": "ordinary-external", "req": "^1.0"}]
            self.assertEqual(set(release(current)), packages.PUBLIC_PACKAGES)
            for field, value, message in [("path", None, "checkout path"), ("path", "/local", "checkout path"),
                                          ("req", "^" + packages.RELEASE, "not exact")]:
                current["packages"][0]["dependencies"][0] = dict(correct, **{field: value})
                with self.subTest(kind=kind, field=field, value=value), self.assertRaisesRegex(ValueError, message):
                    release(current)

    def test_publication_preflight_is_explicitly_nonuploading_and_selective(self):
        for preflight in [False, True]:
            command = packages.archive_command(["cargo", "+nightly"], {"peer", "owner"}, [] if preflight else ["--offline"],
                                               Path("/temporary resolution/config.toml"), Path("/private target"),
                                               allow_dirty=False, publish_dry_run=preflight)
            self.assertEqual(command[:4] if preflight else command[:3],
                             ["cargo", "+nightly", "publish", "--dry-run"] if preflight else ["cargo", "+nightly", "package"])
            self.assertEqual(command[-4:], ["-p", "owner", "-p", "peer"])
            self.assertNotIn("--allow-dirty", command)
            self.assertIn("/temporary resolution/config.toml", command)
            self.assertIn("--no-verify", command)
            self.assertEqual(command[command.index("--target-dir") + 1], "/private target")


class CommittedQualification(unittest.TestCase):
    """Uncommitted tooling outside public package directories still invalidates release evidence."""
    def test_dirty_tooling_fails_before_preparing_or_building_packages(self):
        with patch.object(packages, "run", return_value=" M scripts/check_packages.py\n") as run, patch.object(packages, "reconcile") as prepare:
            with self.assertRaisesRegex(ValueError, "clean committed tree"):
                packages.qualify()
            run.assert_called_once_with(["git", "status", "--porcelain"], capture=True)
            prepare.assert_not_called()

    def test_explicit_development_override_reaches_preparation(self):
        with patch.object(packages, "run") as run, patch.object(packages, "reconcile", side_effect=RuntimeError("preparation boundary")) as prepare:
            with self.assertRaisesRegex(RuntimeError, "preparation boundary"):
                packages.qualify(allow_dirty=True)
            run.assert_not_called()
            prepare.assert_called_once_with(check=True, root=packages.ROOT)

    def test_offline_publication_preflight_fails_before_registry_or_source_work(self):
        with patch.object(packages, "run") as run, patch.object(packages, "reconcile") as prepare:
            with self.assertRaisesRegex(ValueError, "needs registry access"):
                packages.qualify(offline=True, publish_dry_run=True)
            run.assert_not_called()
            prepare.assert_not_called()


class ValidationIsolation(unittest.TestCase):
    """Generated Cargo children must share archive sources without inheriting checkout policy."""

    def test_environment_owns_cargo_policy_and_preserves_host_settings(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            original = base / "original-home"
            original.mkdir()
            for name in ("registry", "git"):
                (original / name).mkdir()
            config = original / "config.toml"
            config.write_text('[build]\nrustflags=["--cfg", "caller_setting"]\n')
            outside = base / "validation"
            outside.mkdir()
            allowed = {
                "PATH": "/bin", "HOME": str(base), "RUSTUP_HOME": str(base / "rustup"),
                "CC": "gcc", "PKG_CONFIG_PATH": "/some/host/lib/pkgconfig",
                "https_proxy": "http://proxy.example.invalid", "CARGO_HTTP_CAINFO": "/host/certs.pem",
                "CARGO_BUILD_JOBS": "1", "CARGO_PROFILE_DEV_DEBUG": "0",
                "CARGO_PROFILE_TEST_DEBUG": "0", "CARGO_INCREMENTAL": "0",
            }
            overrides = {
                "CARGO_HOME": str(original), "CARGO_TARGET_DIR": "/other/target", "TMPDIR": "/other/tmp",
                "CARGO_BUILD_BUILD_DIR": "/other/intermediates", "CARGO_BUILD_TARGET": "wasm32-unknown-unknown",
                "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER": "/bin/true", "CARGO_PROFILE_DEV_RUSTFLAGS": "--help",
                "RUSTFLAGS": "--help", "CARGO_ENCODED_RUSTFLAGS": "--help", "CARGO_BUILD_RUSTFLAGS": "--help",
                "RUSTC": "/bin/true", "RUSTC_WRAPPER": "/bin/true", "RUSTUP_TOOLCHAIN": "other",
                "CARGO_NET_OFFLINE": "false", "LD_PRELOAD": "/other/lib.so", "LD_LIBRARY_PATH": "/other/lib",
            }
            with patch.dict(os.environ, allowed | overrides, clear=True):
                environment = packages.qualification_environment(outside, offline=True)
            home = Path(environment["CARGO_HOME"])
            self.assertEqual(environment, allowed | {
                "CARGO_HOME": str(outside / "cargo-home"), "CARGO_TARGET_DIR": str(outside / "target"),
                "TMPDIR": str(outside / "tmp"), "CARGO_NET_OFFLINE": "true",
            })
            self.assertTrue(Path(environment["TMPDIR"]).is_dir())
            for name in ("registry", "git"):
                self.assertEqual((home / name).resolve(), original / name)
            self.assertFalse((home / "config.toml").exists())
            self.assertEqual(config.read_text(), '[build]\nrustflags=["--cfg", "caller_setting"]\n')

    def test_validation_inside_checkout_is_rejected_before_creating_configuration(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            with patch.object(packages, "ROOT", root):
                for outside in (root, root / "target/generated"):
                    with self.subTest(outside=outside), self.assertRaisesRegex(ValueError, "outside the checkout"):
                        packages.qualification_environment(outside, offline=True)
                    self.assertFalse((outside / "cargo-home").exists())

    def test_configured_tmpdir_under_either_cargo_config_spelling_is_rejected(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            config_dir = base / "other-project/.cargo"
            config_dir.mkdir(parents=True)
            scratch = config_dir.parent / "scratch"
            scratch.mkdir()
            link = base / "tmp-link"
            link.symlink_to(scratch, target_is_directory=True)
            for name in ("config", "config.toml"):
                with self.subTest(name=name):
                    config = config_dir / name
                    config.write_text('[target.\'cfg(unix)\']\nrunner="/bin/true"\n')
                    with patch.dict(os.environ, {"TMPDIR": str(link)}), patch.object(packages.tempfile, "tempdir", None), \
                            patch.object(packages, "reconcile") as prepare, patch.object(packages, "run") as run:
                        with self.assertRaisesRegex(ValueError, "inherits Cargo configuration") as error:
                            packages.qualify(allow_dirty=True)
                        self.assertIn(str(config.resolve()), str(error.exception))
                        prepare.assert_not_called()
                        run.assert_not_called()
                    config.unlink()

    def test_real_child_cargo_configuration_is_isolated_from_checkout_ancestors(self):
        toolchain = tomllib.loads((packages.ROOT / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            checkout = base / "checkout"
            (checkout / ".cargo").mkdir(parents=True)
            (checkout / ".cargo/config.toml").write_text('[build]\nrustflags=["--cfg", "checkout_settings"]\n')
            outside = base / "validation"
            outside.mkdir()
            with patch.object(packages, "ROOT", checkout):
                environment = packages.qualification_environment(outside, offline=True)
            environment["RUSTUP_TOOLCHAIN"] = toolchain
            for directory, isolated in ((checkout / "target/tests/trybuild/canary", False),
                                        (Path(environment["CARGO_TARGET_DIR"]) / "tests/trybuild/canary", True)):
                with self.subTest(isolated=isolated):
                    (directory / "src").mkdir(parents=True)
                    (directory / "Cargo.toml").write_text('[package]\nname="archive-config-canary"\nversion="0.0.0"\nedition="2021"\n[workspace]\n')
                    source = '#![allow(unexpected_cfgs)]\n#[cfg(checkout_settings)]\ncompile_error!("checkout configuration leaked");\nfn main() {}\n'
                    (directory / "src/main.rs").write_text(source)
                    result = subprocess.run(["cargo", "+" + toolchain, "check", "--offline", "--quiet"],
                                            cwd=directory, env=environment, text=True,
                                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=30)
                    if isolated:
                        self.assertEqual(result.returncode, 0, result.stdout)
                    else:
                        self.assertNotEqual(result.returncode, 0, result.stdout)
                        self.assertIn("checkout configuration leaked", result.stdout)

    def test_inherited_runner_cannot_make_a_failing_cargo_test_pass(self):
        toolchain = tomllib.loads((packages.ROOT / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
        with tempfile.TemporaryDirectory() as temporary:
            workspace = Path(temporary)
            # Ask the selected toolchain for its host so this covers ARM64 and x86_64.
            details = subprocess.check_output(["rustc", "+" + toolchain, "-vV"], cwd=workspace, text=True)
            host = next(line.removeprefix("host: ") for line in details.splitlines() if line.startswith("host: "))
            variable = f"CARGO_TARGET_{host.upper().replace('-', '_')}_RUNNER"
            with patch.dict(os.environ, {variable: "/bin/true"}):
                environment = packages.qualification_environment(workspace, offline=True)
            environment["RUSTUP_TOOLCHAIN"] = toolchain
            child = Path(environment["CARGO_TARGET_DIR"]) / "tests/trybuild/runner-canary"
            (child / "src").mkdir(parents=True)
            (child / "Cargo.toml").write_text('[package]\nname="runner-canary"\nversion="0.0.0"\nedition="2021"\n[workspace]\n')
            (child / "src/lib.rs").write_text('#[test]\nfn canary() { panic!("runner canary executed"); }\n')
            cargo = ["cargo", "test", "--quiet", "--lib"]
            bypassed = subprocess.run(cargo, cwd=child, env=environment | {variable: "/bin/true"}, text=True,
                                      stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=30)
            self.assertEqual(bypassed.returncode, 0, bypassed.stdout)
            actual = subprocess.run(cargo, cwd=child, env=environment, text=True,
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=30)
            self.assertNotEqual(actual.returncode, 0, actual.stdout)
            self.assertIn("runner canary executed", actual.stdout)


class ArchiveReceipt(unittest.TestCase):
    """Inspect, test and retain one set of files even while other invocations write the same version."""

    def test_qualification_uses_committed_inputs_and_retains_the_tested_bytes(self):
        for preflight in (False, True):
            with self.subTest(preflight=preflight), tempfile.TemporaryDirectory() as temporary:
                base = Path(temporary)
                checkout = base / "checkout"
                checkout.mkdir()
                shared_target = base / "shared-target"
                output = base / "receipt"
                consumer_runs = base / "acceptance.jsonl"
                executed = []
                built_consumers = []
                inputs = {"rust-toolchain.toml": '[toolchain]\nchannel="test-toolchain"\n',
                          "README.md": "tested package",
                          "Cargo.lock": "committed lock", "scripts/package-consumer/Cargo.toml": "committed consumer",
                          ".cargo/config.toml": "[unstable]\nbindeps = true\n"}
                for name, contents in inputs.items():
                    path = checkout / name
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text(contents)

                fixture = metadata()
                for entry in fixture["packages"]:
                    relative = Path(entry["manifest_path"]).relative_to(packages.ROOT)
                    path = checkout / relative
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.write_text(entry["name"])
                private_schema = checkout / "crates/ui" / packages.PRIVATE_CHOICE_PATH
                private_schema.parent.mkdir(parents=True)
                private_schema.write_text("schema")

                def git(*arguments):
                    return subprocess.check_output(["git", "-C", str(checkout), *arguments], text=True).strip()

                git("init", "--quiet")
                git("add", ".")
                git("-c", "user.name=Archive Fixture", "-c", "user.email=archive@example.invalid",
                    "-c", "commit.gpgsign=false", "commit", "--quiet", "-m", "Create committed fixture")
                commit = git("rev-parse", "HEAD")
                private_hashes = {}

                def candidate_directory(target):
                    directory = target / "package"
                    return directory / "tmp-crate" if preflight else directory

                def write_candidates(directory, source, readme):
                    directory.mkdir(parents=True, exist_ok=True)
                    for entry in fixture["packages"][:-1]:
                        name = entry["name"]
                        relative = Path(entry["manifest_path"]).relative_to(original_root).parent
                        prefix = f"{name}-{packages.RELEASE}"
                        archive = directory / f"{prefix}.crate"
                        files = {"Cargo.toml": f'[package]\nname="{name}"\nversion="{packages.RELEASE}"\nreadme="README.md"\n',
                                 "README.md": readme, "LICENSE": "notice",
                                 ".cargo_vcs_info.json": json.dumps({"git": {"sha1": commit}, "path_in_vcs": relative.as_posix()})}
                        for schema in (source / relative / "schemas").rglob("*.ncidl"):
                            files[schema.relative_to(source / relative).as_posix()] = schema.read_text()
                        with tarfile.open(archive, "w:gz") as bundle:
                            for member, contents in files.items():
                                data = contents.encode()
                                info = tarfile.TarInfo(f"{prefix}/{member}")
                                info.size = len(data)
                                bundle.addfile(info, io.BytesIO(data))

                real_run = packages.run

                def cargo_boundary(command, *, cwd=checkout, env=None, capture=False):
                    if command[0] == "git":
                        return real_run(command, cwd=cwd, env=env, capture=capture)
                    if command[0] != "cargo":
                        executed.append(command)
                        return real_run(command, cwd=cwd, env=env, capture=capture)
                    self.assertNotIn("CARGO_BUILD_TARGET", env)
                    self.assertNotIn("CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER", env)
                    self.assertEqual(Path(env["CARGO_HOME"]).parent, cwd)
                    self.assertNotEqual(Path(env["CARGO_TARGET_DIR"]), shared_target)
                    if command[2] in ("metadata", "package", "publish"):
                        source = Path(command[command.index("--manifest-path") + 1]).parent
                        self.assertEqual(source.parent, cwd)
                        self.assertNotEqual(source, checkout)
                        self.assertIn(str(source / ".cargo/config.toml"), command)
                        self.assertFalse((Path(env["CARGO_HOME"]) / "config.toml").exists())
                    if command[2] == "metadata":
                        result = copy.deepcopy(fixture)
                        for entry in result["packages"]:
                            relative = Path(entry["manifest_path"]).relative_to(original_root)
                            entry["manifest_path"] = str(source / relative)
                        result["target_directory"] = str(shared_target)
                        return json.dumps(result)
                    if command[2] in ("package", "publish"):
                        target = Path(command[command.index("--target-dir") + 1])
                        self.assertNotEqual(target, shared_target)
                        self.assertEqual(command[2] == "publish", preflight)
                        # Live checkout changes after capture cannot leak into the external fixture.
                        for filename in ("Cargo.lock", "README.md", "scripts/package-consumer/Cargo.toml"):
                            (checkout / filename).write_text("changed after snapshot")
                        candidates = candidate_directory(target)
                        write_candidates(candidates, source, (source / "README.md").read_text())
                        private_hashes.update({path.name: hashlib.sha256(path.read_bytes()).hexdigest()
                                               for path in candidates.glob("*.crate")})
                    if command[2] == "build":
                        self.assertEqual((cwd / "crates/ui/README.md").read_text(), "tested package")
                        self.assertEqual((cwd / "Cargo.lock").read_text(), inputs["Cargo.lock"])
                        self.assertEqual((cwd / "consumer/Cargo.toml").read_text(), inputs["scripts/package-consumer/Cargo.toml"])
                        cargo_config = tomllib.loads((Path(env["CARGO_HOME"]) / "config.toml").read_text())
                        self.assertEqual(cargo_config, {"patch": {"crates-io": {
                            entry["name"]: {"path": str(cwd / Path(entry["manifest_path"]).relative_to(original_root).parent)}
                            for entry in fixture["packages"][:-1]
                        }}})
                        target = Path(env["CARGO_TARGET_DIR"])
                        target.mkdir(exist_ok=True)
                        if "--workspace" in command:
                            self.assertIn("--all-features", command)
                            self.assertNotIn("--bins", command)
                            library = target / "libnc_ui.so"
                            library.touch()
                            return json.dumps(cargo_artifact(cwd / "crates/ui-dylib/Cargo.toml", "nc_ui", "cdylib", library))
                        self.assertNotIn("--all-features", command)
                        self.assertEqual(command[command.index("--bin") + 1], packages.CONSUMER)
                        executable = target / command[1].removeprefix("+")
                        executable.write_text(
                            "#!/usr/bin/env python3\n"
                            "import json, os, sys\n"
                            f"with open({str(consumer_runs)!r}, 'a') as output:\n"
                            "    output.write(json.dumps([os.getpid(), os.environ['RUSTUP_TOOLCHAIN'], *sys.argv]) + '\\n')\n"
                        )
                        executable.chmod(0o700)
                        built_consumers.append(executable)
                        return json.dumps(cargo_artifact(cwd / "consumer/Cargo.toml", packages.CONSUMER, "bin", executable))
                    self.assertNotEqual(command[2], "run")
                    if command[2] == "test":
                        write_candidates(candidate_directory(shared_target), checkout, "another invocation")

                original_root = packages.ROOT
                with patch.object(packages, "ROOT", checkout), patch.object(packages, "reconcile"), \
                        patch.object(packages, "run", side_effect=cargo_boundary), \
                        patch.dict(os.environ, {"CARGO_TARGET_DIR": str(shared_target), "CARGO_BUILD_TARGET": "other",
                                                "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUNNER": "/bin/true"}):
                    packages.qualify(output=output, stable="stable-fixture", publish_dry_run=preflight)

                pinned, stable = built_consumers
                library = pinned.parent / "libnc_ui.so"
                self.assertEqual(executed, [[pinned], [pinned, library], [stable]])
                invocations = [json.loads(line) for line in consumer_runs.read_text().splitlines()]
                self.assertEqual(len({invocation[0] for invocation in invocations}), 3)
                self.assertEqual([invocation[1:] for invocation in invocations], [
                    ["test-toolchain", str(pinned)],
                    ["test-toolchain", str(pinned), str(library)],
                    ["stable-fixture", str(stable)],
                ])
                self.assertEqual(len(private_hashes), len(packages.PUBLIC_PACKAGES))
                self.assertEqual((output / "SHA256SUMS").read_text(), "".join(
                    f"{digest}  {name}\n" for name, digest in sorted(private_hashes.items())))
                self.assertEqual(json.loads((output / "RELEASE.json").read_text()), {
                    "version": packages.RELEASE, "source_commit": commit,
                    "mode": "publish-dry-run" if preflight else "package"})
                for name, digest in private_hashes.items():
                    self.assertEqual(hashlib.sha256((output / name).read_bytes()).hexdigest(), digest)
                    self.assertNotEqual(hashlib.sha256((candidate_directory(shared_target) / name).read_bytes()).hexdigest(), digest)


class ArchiveAdmission(unittest.TestCase):
    """Malformed archives are rejected through valid tar storage before extraction."""
    def inspect(self, *, name=packages.SCHEMA_OWNER, dependency="", extra=None, schemas=None, omit_license=False,
                readme=b"readme", readme_path="README.md", provenance=None, vcs=None):
        """Build bounded tar inputs with actual normalized manifest text and arbitrary member kinds."""
        workspace = packages.workspace_packages(metadata())
        package = workspace[name]
        prefix = package["name"] + "-" + packages.RELEASE
        manifest = (f'[package]\nname="{name}"\nversion="{packages.RELEASE}"\n'
                    f'readme={json.dumps(readme_path)}\n' + dependency)
        with tempfile.TemporaryDirectory() as temporary:
            archive = Path(temporary) / "release.crate"
            with tarfile.open(archive, "w:gz") as bundle:
                def add(name, data):
                    member = tarfile.TarInfo(prefix + "/" + name)
                    member.size = len(data)
                    bundle.addfile(member, io.BytesIO(data))
                add("Cargo.toml", manifest.encode())
                add("README.md", readme)
                if not omit_license: add("LICENSE", b"notices")
                if vcs is not None: add(".cargo_vcs_info.json", json.dumps(vcs).encode())
                for schema in packages.schema_inventory(package) if schemas is None else schemas:
                    add(schema, b"declaration")
                if extra is not None: bundle.addfile(extra)
            return packages.archive_manifest(archive, package, workspace, shared_readme=b"readme",
                                             provenance=provenance)

    def test_complete_owner_archive_is_accepted(self):
        self.assertEqual(self.inspect(), packages.SCHEMA_OWNER + "-" + packages.RELEASE)

    def test_ui_archives_use_the_workspace_readme_as_the_registry_readme(self):
        for name in ("neocogi-ui", packages.PROVIDER):
            with self.subTest(name=name):
                self.inspect(name=name)
                with self.assertRaisesRegex(ValueError, "archive README differs"):
                    self.inspect(name=name, readme=b"stale crate README")
                with self.assertRaisesRegex(ValueError, "archive README differs"):
                    self.inspect(name=name, readme_path="../../README.md")
        self.inspect(readme=b"contracts-specific README")

    def test_clean_archive_requires_the_exact_commit_member_path_and_dirty_state(self):
        commit = "a" * 40
        path = "crates/ui-contracts"
        provenance = (commit, path)
        vcs = {"git": {"sha1": commit}, "path_in_vcs": path}
        self.inspect(provenance=provenance, vcs=vcs)
        self.inspect(provenance=provenance, vcs={**vcs, "git": {"sha1": commit, "dirty": False}})
        for incorrect in ({**vcs, "path_in_vcs": "crates/ui"},
                          {**vcs, "git": {"sha1": "b" * 40}},
                          {**vcs, "git": {"sha1": commit, "dirty": True}}):
            with self.subTest(vcs=incorrect), self.assertRaisesRegex(ValueError, "archive provenance differs"):
                self.inspect(provenance=provenance, vcs=incorrect)
        with self.assertRaisesRegex(ValueError, "missing VCS provenance"):
            self.inspect(provenance=provenance)

    def test_path_escape_link_and_required_input_fail_before_extraction(self):
        prefix = packages.SCHEMA_OWNER + "-" + packages.RELEASE
        for name, kind in [("/outside", tarfile.REGTYPE), ("../outside", tarfile.REGTYPE),
                           (prefix + "/./Cargo.toml", tarfile.REGTYPE), (prefix + "/./.cargo_vcs_info.json", tarfile.REGTYPE),
                           (packages.SCHEMA_OWNER + "-" + packages.RELEASE + "/link", tarfile.SYMTYPE)]:
            member = tarfile.TarInfo(name)
            member.type = kind
            member.linkname = "../../outside"
            with self.subTest(name=name), self.assertRaises(ValueError): self.inspect(extra=member)
        with self.assertRaisesRegex(ValueError, "missing archive input"): self.inspect(omit_license=True)

    def test_nonregistry_dependencies_and_incomplete_schema_inventory_fail(self):
        for source in ['path="../sibling",version="1"', 'git="https://example.invalid/repo",version="1"', 'workspace=true', 'features=[]']:
            with self.subTest(source=source), self.assertRaises(ValueError): self.inspect(dependency='[dependencies]\npeer={' + source + '}\n')
        with self.assertRaisesRegex(ValueError, "schema inventory"): self.inspect(schemas=set())

    def test_exact_schema_inventory_rejects_same_count_and_wrong_private_owner(self):
        workspace = packages.workspace_packages(metadata())
        public = packages.schema_inventory(workspace[packages.SCHEMA_OWNER])
        wrong_names = (public - {min(public)}) | {"schemas/neocogi/another.ncidl"}
        with self.assertRaisesRegex(ValueError, "schema inventory"):
            self.inspect(schemas=wrong_names)
        misplaced = "schemas/" + packages.PRIVATE_CHOICE_SCHEMA
        with self.assertRaisesRegex(ValueError, "private choice-menu schema ownership"):
            self.inspect(schemas=public | {misplaced})
        sdk = "neocogi-ui"
        self.assertEqual(self.inspect(name=sdk), sdk + "-" + packages.RELEASE)
        private = packages.schema_inventory(workspace[sdk])
        with self.assertRaisesRegex(ValueError, "private choice-menu schema ownership"):
            self.inspect(name=sdk, schemas=(private - {"schemas/runtime/" + packages.PRIVATE_CHOICE_SCHEMA}) | {misplaced})

    def test_public_schema_ownership_is_independent_of_checkout_inventory(self):
        workspace = packages.workspace_packages(metadata())
        for name in sorted(packages.PUBLIC_PACKAGES - {packages.SCHEMA_OWNER}):
            leaked = packages.schema_inventory(workspace[name]) | {"schemas/neocogi/ui/copied.ncidl"}
            with self.subTest(name=name), patch.object(packages, "schema_inventory", return_value=leaked):
                with self.assertRaisesRegex(ValueError, "public schema ownership"):
                    self.inspect(name=name, schemas=leaked)

    def test_private_schema_suffix_is_checked_for_every_archive_file(self):
        workspace = packages.workspace_packages(metadata())
        for name in sorted(packages.PUBLIC_PACKAGES):
            expected = packages.schema_inventory(workspace[name])
            for prefix in ("", "src/runtime/", "schemas/runtime/./"):
                misplaced = prefix + packages.PRIVATE_CHOICE_SCHEMA
                reason = "unsafe archive path" if "/./" in prefix else "private choice-menu schema ownership"
                with self.subTest(name=name, misplaced=misplaced):
                    with self.assertRaisesRegex(ValueError, reason):
                        self.inspect(name=name, schemas=expected | {misplaced})
        with self.assertRaisesRegex(ValueError, "missing private choice-menu schema"):
            self.inspect(name="neocogi-ui", schemas=set())

    def test_normalized_peer_aliases_are_exact_for_every_dependency_group(self):
        for group in ("dependencies", "build-dependencies", "dev-dependencies"):
            for target in ("", "target.'cfg(unix)'."):
                header = f"[{target}{group}]\n"
                peer = 'implementation = { package="neocogi-ui", version="%s" }\n'
                with self.subTest(group=group, target=target):
                    self.inspect(dependency=header + peer % ("=" + packages.RELEASE) + 'ordinary-external = "^1.0"\n')
                    with self.assertRaisesRegex(ValueError, "not exact"):
                        self.inspect(dependency=header + peer % ("^" + packages.RELEASE))
                    with self.assertRaisesRegex(ValueError, "private package"):
                        self.inspect(dependency=header + 'implementation = { package="application", version="=' + packages.RELEASE + '" }\n')


class CargoArtifacts(unittest.TestCase):
    """Only the final binary and cdylib for the expected targets reach native execution."""
    def test_exact_manifest_name_and_kind_ignore_tests_and_other_targets(self):
        with tempfile.TemporaryDirectory() as temporary:
            target = Path(temporary)
            manifest = target / "selected/Cargo.toml"
            for name, kind, filename in [(packages.CONSUMER, "bin", packages.CONSUMER), ("nc_ui", "cdylib", "libnc_ui.so")]:
                with self.subTest(kind=kind):
                    path = target / filename
                    path.touch()
                    correct = cargo_artifact(manifest, name, kind, path)
                    harness = dict(correct, profile={"test": True})
                    other_manifest = dict(correct, manifest_path=str(target / "other/Cargo.toml"))
                    other_target = dict(correct, target=dict(correct["target"], name="other"))
                    wrong_kind = dict(correct, target=dict(correct["target"], kind=["example"]))
                    if kind == "bin":
                        correct["filenames"] = [str(target / "secondary-executable")]
                    else:
                        correct["filenames"].append(str(target / "debug-sidecar"))
                    stream = "\n".join(json.dumps(record) for record in [
                        {"reason": "build-script-executed"}, harness, other_manifest, correct, other_target, wrong_kind
                    ])
                    self.assertEqual(packages.selected_artifact(stream, manifest=manifest, name=name, kind=kind, target=target), path)

    def test_artifact_must_be_unique_and_inside_private_target(self):
        with tempfile.TemporaryDirectory() as temporary:
            base = Path(temporary)
            target = base / "target"
            target.mkdir()
            manifest = base / "selected/Cargo.toml"
            path = target / "libnc_ui.so"
            path.touch()
            library = cargo_artifact(manifest, "nc_ui", "cdylib", path)
            record = json.dumps(library)
            other_path = base / "other.so"
            other_path.touch()
            link = target / "escaped.so"
            link.symlink_to(other_path)
            for stream, message in [
                ("", "expected one Cargo cdylib artifact"),
                (record + "\n" + record, "expected one Cargo cdylib artifact"),
                (json.dumps(dict(library, filenames=[str(target / "plain")])), "one final Cargo cdylib output"),
                (json.dumps(dict(library, filenames=[str(path), str(link)])), "one final Cargo cdylib output"),
                (json.dumps(dict(library, filenames=[str(link)])), "outside the private target"),
                (json.dumps(dict(library, filenames=[str(target / "missing.so")])), "missing or outside"),
            ]:
                with self.subTest(stream=stream), self.assertRaisesRegex(ValueError, message):
                    packages.selected_artifact(stream, manifest=manifest, name="nc_ui", kind="cdylib", target=target)


class DerivedInputs(unittest.TestCase):
    """A changed canonical fixture cannot silently publish stale or unclaimed derived bytes."""
    def test_repair_freshness_and_pruning_are_scoped_to_owned_outputs(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            files = {"LICENSE": "project", "LICENSES/MIT": "notice", "Cargo.toml": '[workspace.package]\nversion="' + packages.RELEASE + '"\n', "README.md": "application",
                     "assets/WHITE.png": "pixels", "themes/classic/theme.json": "theme",
                     "examples/ui-samples/Cargo.toml": '[package]\nname="sample"\npublish=false\n',
                     "examples/assets/src/recipe.rs": "recipe", "examples/assets/src/recipe_data.rs": "data",
                     "scripts/com_dependencies.rs": "helper", "crates/ui-contracts/docs/button_events.rs": "walkthrough",
                     "crates/ui/docs/document.md": "document", "examples/ui-samples/schemas/neocogi/demo.ncidl": "schema", "crates/ui/tests/document/fixtures/view.rs": "binding",
                     "crates/ui/Cargo.toml": '[package]\nname="neocogi-ui"\npublish=["crates-io"]\n',
                     "crates/ui-dylib/Cargo.toml": '[package]\nname="neocogi-ui-dylib"\npublish=["crates-io"]\n',
                     "crates/ui-contracts/Cargo.toml": '[package]\nname="neocogi-ui-contracts"\npublish=["crates-io"]\n',
                     "crates/ui-contracts/README.md": "contracts guide"}
            for name, contents in files.items():
                path = root / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(contents)
            package_inputs.reconcile(check=False, root=root)
            self.assertEqual(package_inputs.reconcile(check=True, root=root), [])
            owned = root / "crates/ui/tests/package-inputs"
            stale = owned / "stale"
            stale.write_text("unclaimed")
            (root / "assets/WHITE.png").write_text("new pixels")
            (root / "README.md").write_text("updated application")
            untouched = root / "crates/ui/unrelated"
            untouched.write_text("keep")
            with self.assertRaisesRegex(ValueError, "stale derived") as error:
                package_inputs.reconcile(check=True, root=root)
            for name in ("ui", "ui-dylib"):
                self.assertIn(f"crates/{name}/README.md", str(error.exception))
                self.assertEqual((root / "crates" / name / "README.md").read_text(), "application")
            package_inputs.reconcile(check=False, root=root)
            self.assertFalse(stale.exists())
            self.assertEqual((owned / "assets/WHITE.png").read_text(), "new pixels")
            for name in ("ui", "ui-dylib"):
                self.assertEqual((root / "crates" / name / "README.md").read_text(), "updated application")
            self.assertEqual((root / "crates/ui-contracts/README.md").read_text(), "contracts guide")
            self.assertEqual(untouched.read_text(), "keep")


if __name__ == "__main__":
    unittest.main()
