# Releasing NeoCogi UI

The coordinated UI version is **0.3.1**. The three packages eligible
for publication are `neocogi-ui-contracts`, `neocogi-ui` and `neocogi-ui-dylib`.
All workspace packages inherit one version. Each internal production, build and
test dependency of a publishable crate has an exact matching registry version
alongside its development path. This checkout uses the stable Platform, COM, IDL and
serialization releases at exactly `0.4.0`, and rs-math3d at exactly `0.21.0`.
Rebuild hosts and providers together for COM ABI v3 and core generation 21.
Persisted data uses NCB-v1 and UI component revision 7. Editable themes use COM JSON
schema 3 and plugin catalogs use descriptor revision 14. Run the release
checks on the stable archives before publishing.
All companion dependencies are published on crates.io. Ordinary builds use the
committed lockfile. The release check uses it as the starting lockfile for the
extracted workspace and its separate test app.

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

The release check requires exactly the three public packages and resolves
dependency aliases to package names. A public peer must have its
workspace path and exact version in checkout metadata and its exact default-registry
version in the normalized archive. Private workspace dependencies are rejected.
Tests require no
restored manifests or unpublished test packages. Fonts, images, themes, shared
test tooling and executed documentation examples derive into
`tests/package-inputs` using `scripts/package_inputs.py`. That command also derives
license notices from `LICENSE` and `LICENSES`. Authoritative originals remain in
their repository locations; do not edit generated copies.

## Release checks

Run the ordinary native and browser CI suites as well as the release check. The
release script uses the native Linux host toolchain in Ubuntu CI. Install
`libsdl2-dev` for the linked and dynamic archive consumers before running it.

```sh
python3 scripts/package_inputs.py
python3 scripts/package_inputs.py --check
python3 -m unittest discover -s scripts -p test_release_packages.py
rustup component add clippy
python3 scripts/check_packages.py --publish-dry-run --stable-toolchain stable --output /tmp/neocogi-ui-archives
```

The script selects the pinned toolchain explicitly. Install Clippy for that
toolchain before entering the external workspace. The final release check requires
a clean committed tree, including scripts and CI, and packages a private checkout
of that commit. `--allow-dirty` uses the development checkout and produces
provisional evidence. `--offline` uses `cargo package` after dependencies are
cached. The `--publish-dry-run` mode requires registry access. Both modes leave
registry state unchanged. Choose an output directory that does not exist.

The script creates real archives in a private Cargo target using the
selected source manifest and its top-level Cargo config. It checks safe regular
members, exact schema ownership, normalized registry dependencies, README and
license presence, and checks the embedded commit and member path on clean runs.
Edit the workspace `README.md` and run `python3 scripts/package_inputs.py` to
refresh the checked-in copies in both UI implementation crates. The release
check compares the archived copies with the workspace README and verifies that
both normalized manifests select it as their crates.io README.
It extracts those same packages into a temporary workspace outside the checkout.
Temporary source patches resolve same-version unpublished packages. Cargo creates
the normalized archives without compiling the checkout. The script copies the
lockfile and independent consumer from that same source checkout and compiles
all three libraries from the extracted archives.

An independent acceptance application generates its own derived event contract,
activates the one UI root, acquires all four typed services, derives appearance,
processes button input, chooses a nested popup item through the public choice-menu
interfaces, authenticates actual composed blocks and reads an owned event after
widget removal. The script builds the app once with the pinned toolchain and its
declared features. It selects its executable and the archived UI shared library
from Cargo's artifact messages. It starts that executable in two processes, first
with no arguments for linked registration and then with the shared-library path
for dynamic loading. Both processes check the complete descriptor version.
Clippy and all-feature unit, integration and documentation tests execute from
extracted packages. With `--stable-toolchain`, the script also builds and directly
runs the linked app using the selected stable toolchain.

Cargo commands use a temporary home with access to the existing registry and Git
caches. After packaging, the home supplies only the extracted archive patches.
Archive builds and generated Cargo children share one fresh target and a private
temporary directory outside the checkout. The script rejects scratch locations
with a `.cargo/config` or `.cargo/config.toml` in their ancestry. Cargo and the
consumer inherit an explicit list of host settings for installed tools, native C
tools and pkg-config, locale, network proxies and certificate paths. Builds and
tests use Cargo's native host defaults, free of caller-supplied Cargo runners,
targets, build directories, compiler wrappers and Rust flags. All temporary
compiled output is removed after the check.
On success, optional retained output contains the exact three archives,
`SHA256SUMS`, and `RELEASE.json` with the check mode, version and source
commit. A `null` source commit identifies a provisional `--allow-dirty` run.
The archive consumer uses a logical renderer. Native GPU and browser execution
run in their own CI jobs.

When `/tmp` is RAM-backed, set `TMPDIR` to an existing disk-backed scratch
directory outside the checkout. `CARGO_BUILD_JOBS=1` bounds concurrent compilation.
`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0` and `CARGO_INCREMENTAL=0`
reduce temporary build storage. These settings propagate to nested test consumers.

## Publication

The release check leaves registry state unchanged. Before publishing, require successful
`Rust` and `WebGL demo` push workflows for the exact release commit on `master`,
including every native/backend, macOS/Windows, browser, feature and archive job.
The annotated release tag must identify that validated commit. Record those
workflow/job results outside Cargo targets alongside the archive receipts.

The shared README uses absolute links for crate readers and pins its screenshots
to a public Git commit. When refreshing the gallery, use a public revision that
contains the new images. Check that all screenshot URLs return PNGs before
publishing. After upload, open both crates.io pages and check that each image
renders.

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
