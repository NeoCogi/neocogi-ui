# Releasing NeoCogi UI

The coordinated UI version is **0.3.0-alpha.1**. The three packages eligible
for publication are `neocogi-ui-contracts`, `neocogi-ui` and `neocogi-ui-dylib`.
All workspace packages inherit one version. Each internal production, build and
test dependency of a publishable crate has an exact matching registry version
alongside its development path. This checkout uses the stable Platform, COM, IDL and
serialization releases at exactly `0.4.0`, and rs-math3d at exactly `0.21.0`.
Rebuild hosts and providers together for COM ABI v3 and core generation 21.
Persisted data uses NCB-v1 and UI component revision 7. Editable themes use COM JSON
schema 3; plugin catalogs use descriptor revision 14. Qualify the prerelease
archives before publishing them.
All companion dependencies are published on crates.io; ordinary builds and
registry/archive qualification use the committed registry checksums.

## Release boundary

Contracts owns the canonical public UI/GFX/Skin/library `.ncidl` sources,
portable values, typed clients and optional `build-support` API. It materializes
packaged sources under each consumer's `OUT_DIR`, composes the matching Platform
source graph, and selects explicit imported/emitted namespaces. The static SDK
owns concrete implementation modules, private runtime/test schemas and
package-contained regression tests. Its build script emits the private choice-menu
protocol from its own runtime schema tree, importing the public contracts.
The thin dylib exports the SDK's single
`neocogi.ui` descriptor as `nc_ui`.

Examples, the independent extension and its dylib, sample contracts, native
artifact tooling, asset tools and integration harnesses remain unpublished.
Sample ABI/schema fixtures are derived into the SDK archive for its document
regressions; they are not a fourth production schema owner. Retired crate names,
separate provider DLLs and plugin identities have no compatibility wrappers.
See [features](../guides/FEATURES.md) for ownership and service selection.

The archive gate rejects any release set other than the exact three packages
and resolves dependency aliases to package names. A public peer must have its
workspace path and exact version in checkout metadata and its exact default-registry
version in the normalized archive. Private workspace dependencies are rejected.
Tests require no
restored manifests or unpublished test packages. Fonts, images, themes, shared
test tooling and executed documentation examples derive into
`tests/package-inputs` using `scripts/package_inputs.py`. That command also derives
license notices from `LICENSE` and `LICENSES`. Authoritative originals remain in
their repository locations; do not edit generated copies.

## Qualification

Run the ordinary native and browser CI suites as well as the archive gate. On
Ubuntu, install `libsdl2-dev` for the linked and dynamic archive consumers before
running the gate.

```sh
python3 scripts/package_inputs.py
python3 scripts/package_inputs.py --check
python3 -m unittest discover -s scripts -p test_release_packages.py
rustup component add clippy
python3 scripts/check_packages.py --publish-dry-run --stable-toolchain stable --output /tmp/neocogi-ui-archives
```

The qualifier selects the pinned toolchain explicitly. Install Clippy for that
toolchain before entering the external workspace. Final qualification requires
a clean committed tree, including scripts and CI, and packages a private checkout
of that commit. `--allow-dirty` uses the development checkout and produces
provisional evidence. `--offline` uses `cargo package` after dependencies are
cached. The `--publish-dry-run` mode requires registry access. Both modes leave
registry state unchanged. Choose an output directory that does not exist.

The gate creates real archives in an invocation-owned Cargo target. It checks safe
regular members, exact schema ownership, normalized registry dependencies, README
and license presence, and checks the embedded commit and member path on clean runs.
It extracts those same packages into a temporary workspace outside the checkout.
Temporary source patches resolve same-version unpublished packages. Cargo creates
the normalized archives without compiling the checkout. The qualifier copies the
lockfile and independent consumer from that same source checkout and compiles
all three libraries from the extracted archives.

An independent acceptance application generates its own derived event contract,
activates the one UI root, acquires all four typed services, derives appearance,
processes button input, chooses a nested popup item through the public choice-menu
interfaces, authenticates actual composed blocks and reads an owned event after
widget removal. It runs against linked implementations and the real
archived UI shared library, checking the complete descriptor version. Clippy and
all-feature unit, integration and documentation tests execute from extracted
packages. Optional stable qualification runs the linked consumer without the
workspace's nightly settings; this does not establish an MSRV.

One fresh target under the temporary workspace is shared by archive tests and
their generated Cargo children. Keeping it outside the checkout prevents
trybuild from inheriting development `build-std` settings. Registry/Git caches
are shared through a temporary Cargo home whose configuration contains only
archive patches. All temporary compiled output is removed after the gate.
On success, optional retained output contains the exact three archives,
`SHA256SUMS`, and `RELEASE.json` with the qualification mode, version and source
commit. A `null` source commit identifies a provisional `--allow-dirty` run.
The archive consumer uses a logical renderer. Native GPU and browser execution
run in their own CI jobs.

When `/tmp` is RAM-backed, set `TMPDIR` to an existing disk-backed scratch
directory outside the checkout. `CARGO_BUILD_JOBS=1` bounds concurrent compilation;
`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0` and `CARGO_INCREMENTAL=0`
reduce temporary build storage. These settings propagate to nested test consumers.

## Publication

Qualification does not change registry state. Before publishing, require successful
`Rust` and `WebGL demo` push workflows for the exact release commit on `master`,
including every native/backend, macOS/Windows, browser, feature and archive job.
The annotated release tag must identify that validated commit. Record those
workflow/job results outside Cargo targets alongside the archive receipts.

Both UI crate READMEs pin their screenshot URLs to the Git commit that introduced
the images. Keep that commit reachable from a public branch or tag and check that
all screenshot URLs return PNGs before publishing. After upload, open the two
crates.io front pages and check that each image renders.

The macOS native jobs use `macos-15-intel` after hosted ARM64 capacity prevented
jobs from starting. Native execution is qualified on x86_64; a separate ARM64
monolithic consumer check retains compilation coverage without linking the
runner's Intel Homebrew SDL library. This does not establish ARM64 native execution.

Publish the exact committed packages in dependency order, waiting for each
version to become visible in the crates.io index before uploading its consumer:

```sh
cargo publish --locked -p neocogi-ui-contracts
cargo publish --locked -p neocogi-ui
cargo publish --locked -p neocogi-ui-dylib
```

Keep Cargo's package verification enabled for every upload. Confirm the registry
versions, downloaded archive checksums and embedded source commit, then run an
independent consumer against registry dependencies without local patches.
Follow Cargo's [publishing guide](https://doc.rust-lang.org/cargo/reference/publishing.html).
Record the release commit/tag and confirm registry-only checksum resolution.
Local patches establish archive completeness and interoperability; registry
ownership, acceptance and index visibility are checked at upload time.
