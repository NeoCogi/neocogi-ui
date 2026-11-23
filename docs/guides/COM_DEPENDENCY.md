# COM dependency

NeoCogi UI consumes the published COM SDK, host implementation and IDL compiler
at exactly `0.4.0-alpha.2` from crates.io. The root `Cargo.toml` pins
`neocogi-com-sdk`, `neocogi-com-host`, `neocogi-com-serialization` and `neocogi-idl`.

`neocogi-com-sdk` supplies caller/provider contracts, owned handles, object macros
and optional supplied-host service clients. Final hosts and test executables
explicitly link `neocogi-com-host`, whose Rust crate is `neocogi_com_host`.
`#[neocogi_com_sdk::com_main]` initializes that implementation. Providers use their
supplied `RuntimeHandle`. The SDK’s `runtime` feature exposes wrappers for its
service operations.
`neocogi-idl` generates bindings from the subsystem-owned `.ncidl` sources.
The `neocogi-com` ABI base and the macros resolve transitively at the same version.
`neocogi-com-serialization-dylib = "=0.4.0-alpha.2"` supplies both runtime codecs
for dynamic native applications. Monoliths explicitly link and register
`neocogi-com-serialization`; UI/contracts depend only on the COM format interfaces.
Build-time asset generators own their static provider independently of target linkage. Typed value traits now traverse the
builtin COM serializer/deserializer protocol; UI documents and plugin settings
retain NCB-v1 bytes and their existing symmetric budgets. Editable UI/theme documents and plugin catalogs use the same SDK
JSON provider through `ComSerialize` and `ComDeserialize`; UI owns no text codec.

## Fetching packages

Ordinary Cargo builds download the public packages from crates.io. A GitHub SSH
identity is not required for the COM dependencies or the inspector. Run
`cargo fetch --locked` to populate the local registry cache; callers with a
complete cache can select `CARGO_NET_OFFLINE=true`.

## Platform dependencies

The three published Platform packages use exact `=0.4.0-alpha.3` registry requirements.
Math uses `rs-math3d = "=0.21.0"`. Update all three packages together:

- `neocogi-platform-contracts` owns renderer, shader, audio and platform contracts,
  shared validation, upload producers and typed GPU buffers. Build dependencies enable
  `build-support` for consumer-owned IDL generation and native staging.
- `neocogi-platform` implements renderers and their fixed-format shader compilers.
  Audio and window hosting are builtin; static hosts select exactly one renderer backend.
- `neocogi-platform-dylib` exports the final `nc_platform` provider with catalog
  identity `neocogi.platform.<backend>`. The compiler is owned by that provider.

The UI helper combines the contracts package's embedded schemas with UI-owned
sources. Each consumer generates in its own `OUT_DIR`. Resource build scripts
and the native artifact compiler hook use
`neocogi_platform_contracts::build::layout` and track both source and deployed
output paths for cached rebuilds. The hook preserves normal Cargo artifact edges
and their application compilation profiles; it owns no filesystem staging policy.

Rendering explicitly binds each compositor to a framebuffer or image surface.
Resource groups select permissions at creation; UI permits color/resource writes
and image import, with all depth operations disabled. Custom 3D groups retain
their separately selected permissions. See [rendering](../../crates/ui/docs/runtime/RENDER.md)
for ownership and per-operation errors. Rebuild hosts and every provider
together for COM ABI v3 and the updated renderer interface identities. All three
Platform packages use the COM `0.4.0-alpha.2` cohort.

## Updating the release

Update the exact COM and Platform pins in the workspace, native artifact and
standalone consumer manifests together. Then update `Cargo.lock`. Use the same
registry SDK version across hosts and providers to keep one Rust package identity. Independent Rust/Python
fixture builders copy the root declarations instead of maintaining their own pins.
Build and deploy peers together after changing the compiler or SDK.

The committed lockfile records registry checksums and the complete dependency
graph. Keep it current when changing the explicit COM versions, and validate
with `--locked`. Historical Git revision links remain recorded in
[UI and COM history](../project/HISTORY.md); switching the current dependency
source does not rewrite those snapshots.

Run these integration checks from NeoCogi UI, sequentially:

```sh
python3 -m unittest discover -s scripts -p 'test_*.py'
python3 scripts/check-contract-consumers.py
cargo test --locked -p neocogi-ui-contracts -p neocogi-ui --all-features --features neocogi-platform/glow --all-targets
cargo test --locked -p neocogi-demo-plugins --test shared_runtime --features neocogi-demo-plugins/glow,neocogi-demo-plugins/skin,neocogi-demo-plugins/extension
cargo check --locked -p neocogi-demo-full
cargo check --locked -p neocogi-demo-full --no-default-features --features monolith,glow,embed-assets
cargo check --locked -p neocogi-demo-full --target wasm32-unknown-unknown --no-default-features --features webgl
```

The document receiver schema belongs to `crates/ui/schemas`.
SDK unit/ABI/compiler-floor/archive/sanitizer checks belong to the companion
workspace and its [Rust task runner](https://github.com/NeoCogi/neocogi-com/blob/v0.4.0-alpha.2/tools/xtask/README.md).

## Inspector

The inspector is published with the SDK. Install the matching release:

```sh
cargo install neocogi-inspect --version '=0.4.0-alpha.2' --locked
neocogi-inspect dump path/to/plugin.so
```

See the [inspector guide](https://github.com/NeoCogi/neocogi-com/blob/v0.4.0-alpha.2/tools/neocogi-inspect/README.md)
for metadata, compatibility and load-order commands. The UI examples exercise
this workspace as callers and providers.
