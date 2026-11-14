# Support and compatibility

NeoCogi UI **0.2.0** is the published stable release. This development checkout
contains the unreleased COM 0.3.0-alpha.1 / Platform 0.3.0-alpha.2 migration and requires
all hosts and providers to be rebuilt for COM ABI v2. The
[dependency guide](../guides/COM_DEPENDENCY.md) records its source and build constraints.

## Rust toolchain

The workspace uses Rust 2024 edition. The COM core, facade, runtime, macros and
IDL compiler declare Rust **1.85** as their minimum supported Rust version. The
inspector and normative ABI snippets are also exercised by the
[minimum-version suite](https://github.com/NeoCogi/neocogi-com/blob/519cd2dc084a5e042b4d1b9d5b2669af5fa49dc1/tools/xtask/README.md), which has a
dedicated upstream CI job. Compile-test tooling is pinned to a floor-compatible version.
The development workspace pins nightly Cargo because its native compositions use
artifact dependencies. External COM/IDL consumers retain the Rust 1.85 floor.
The upstream Rust task runner owns compiler-floor, extracted-archive and
independent host/provider checks. UI CI checks the pinned SDK through
its own UI, renderer and application consumers. UI and renderer dependency
versions are not covered by the COM compiler floor. The UI archive consumer is
separately exercised with current stable Rust; this does not establish an MSRV.

The [native guide](../guides/COM_NATIVE.md) documents ordinary Cargo application
builds and their current constraints. IDL generation is an in-process Cargo
build dependency; the obsolete package-scaffolding CLI is removed. The
workspace's separate min-size alias requires nightly and `rust-src`.

## Platforms and renderers

The UI plugin owns retained widget/window-manager behavior. The renderer plugin
owns the OS window, device and native renderer together. Applications retain typed
COM capabilities and drive the copied input/update/render sequence; Rust SDL/GPU
owners stay inside the renderer implementation.

The workspace includes native SDL/Glow, Vulkan and WGPU assemblies and a static
browser assembly using WebGL2 and DOM input/IME. Linux CI runs the real Cargo-built
full-demo and independent-extension tests for all three native renderers. Browser
CI checks actual Chromium input and lifecycle behavior. macOS/Windows native Cargo build
jobs are configured, but local Linux results do not establish those OSes' runtime
behavior. The [native guide](../guides/COM_NATIVE.md) records dependencies and driver limits;
the [browser guide](../guides/WEB.md) records text input and native-filesystem restrictions.
The [release guide](RELEASING.md) defines the independent archive and consumer
checks. GitHub Pages publication is a separate trusted deployment workflow.

## API compatibility

The stable `0.2.0` release preserves the public APIs, data formats and schemas
from `0.2.0-alpha.2`. Pin the same exact release for your application and every
plugin, and review the [changelog](CHANGELOG.md) before upgrading. The manifest
version alone does not establish binary compatibility between independently built
hosts and providers or identify the contents of an unreleased checkout. No
long-term-support period is defined.

The COM SDK, host implementation and IDL compiler use the exact published
crates.io release `0.3.0-alpha.1`; this checkout owns their UI/render integration. Core, plugin
descriptor and runtime table ABIs use version 2 in this development checkout.
The [COM ABI-v2 specification](https://github.com/NeoCogi/neocogi-com/blob/519cd2dc084a5e042b4d1b9d5b2669af5fa49dc1/docs/abi-v2.md) describes that
baseline; the [core version constant](https://github.com/NeoCogi/neocogi-com/blob/519cd2dc084a5e042b4d1b9d5b2669af5fa49dc1/crates/core/src/metadata/contract.rs)
is its numeric authority. The compiler owns the separate
[module fingerprint grammar](https://github.com/NeoCogi/neocogi-com/blob/519cd2dc084a5e042b4d1b9d5b2669af5fa49dc1/docs/contracts/IDL_MODULES.md#canonical-signatures)
and [encoder](https://github.com/NeoCogi/neocogi-com/blob/519cd2dc084a5e042b4d1b9d5b2669af5fa49dc1/crates/idl/src/resolve.rs). None promises
compatibility between arbitrary checkout revisions.
Use the same exact registry release for hosts and providers; a Git or path dependency
with the same package version has a different Cargo identity. Native
modules stay loaded for the process lifetime; hot reload/unload is unsupported.

## Reporting a problem

Use the [NeoCogi UI issue tracker](https://github.com/NeoCogi/neocogi-ui/issues). Include the crate
version or commit, enabled Cargo features, Rust version, operating system, rendering backend, and a
minimal reproduction when possible.
