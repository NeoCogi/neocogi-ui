# COM 0.2 and Platform 0.3 migration

This checkout uses the published COM/IDL/serialization `0.2.0` packages and
Platform/contracts/dylib `0.3.0-alpha.1`, with exact crates.io requirements and
checksums in [Cargo.toml](../../Cargo.toml) and [Cargo.lock](../../Cargo.lock).
`rs-math3d` remains `0.21.0`. No sibling source override is required.

Implementation commit: `e1e457af`.

## Serialization and editable assets

The UI's custom S-expression parser, writer and Serde adapter have been removed.
The [JSON entrypoints](../../crates/ui/src/json.rs) select
`neocogi_com_serialization::json::factory()` and the UI's traversal limits.
The COM provider owns syntax, framing, typed traversal, diagnostics and resource
accounting. Application values use `ComSerialize` and `ComDeserialize`; native
paths, shared theme sections and named role keys have value adapters over that
same protocol. These adapters also round-trip through COM NCB.

Themes now use schema 3 and `theme.json`; editable documents use `.ui.json` and
`from_json`/`to_json`; plugin catalogs use descriptor version 14 and COM JSON.
The bundled themes, document fixtures, package-contained fixtures, examples and
guides use the provider's representation, including `$some`, `$case` and `$map`.
The `theme-json` feature replaces `theme-sexp`. These are intentional source and
format breaks; the previous text codec is not retained.

Generated geometry, color, palette and metrics codecs are authoritative.
Authored theme metrics reject unknown raw enum values before serialization or
resource lookup. Paths require UTF-8; shared `Arc` sections save values rather
than ownership identities. Missing optional theme sections retain their concrete
defaults. Unknown fields, duplicates and malformed typed values are rejected.

Binary documents and plugin settings use the published COM NCB codec. NCB-v1
bytes and document version 7 are retained. The codec depth ceiling is 128;
regressions cover every admitted authored expression depth through 32, rejection
at 33, exact settings byte limits, truncation and trailing bytes.

## Native contracts, shaders and audio

All generated providers and consumers use COM ABI v2. Both UI library entrypoints
export `nc_get_plugin_descriptor_v2`. Obsolete declaration-version annotations
have been removed; IDL compatibility follows declaration structure.

Eight shader modules now use Platform's `(module ...)` S-expression language,
including the compositor, full-demo mesh, smoke demo and native GPU fixtures.
Shader data layouts and math are preserved. WGPU retains its required Naga
formatter support; Glow and Vulkan do not introduce Naga through the UI.

Platform hosting and audio use the new builtin composition. The real shared-library
suite checks ABI v2 discovery, one runtime registry and dummy SDL audio, including
fixed-point PCM formats, wrong-direction errors and a stream that outlives its
root capability. Backend selection is explicit for test and independent package
consumers.

The existing published UI `0.2.0` release predates this checkout's ABI migration.
This work does not publish a UI release; downstream providers must be rebuilt
together against the matching SDK before a coordinated release.

## Verification

Checks used `nightly-2026-09-29` (`rustc 1.101.0-nightly`, September 28 build)
and the registry lockfile. Cargo work sharing a target directory ran sequentially.

| Check | Result |
| --- | --- |
| Final UI library unit suite | 632 passed; one manual performance test ignored. |
| Contracts, UI integrations, generated consumers, trybuild and doctests | Passed. |
| UI/contracts/dylib Clippy, all targets, warnings denied | Passed. |
| Native full/basic/platform Clippy, Vulkan, warnings denied | Passed. |
| Full-demo tests including native and packaged-resource tests | 23 passed on each of Glow, Vulkan and WGPU. |
| Public native Platform tests | 10 passed on Glow; shader diagnostic test passed on Vulkan and WGPU. |
| Shared native providers/runtime/audio | Three passed. |
| Monolithic embedded-assets Glow build | Passed. |
| WebAssembly WebGL build | Passed. |
| Independent event and generated renderer consumers | Passed. |
| Extracted package tests, static/dynamic consumers, nightly and stable | Three inspected archives passed. |
| Python script regressions | 81 passed; 16 package-policy checks passed after the schema inventory correction. |
| Native release/min-size profile checks | Three passed. |
| Performance gate regression tests | Three passed. |
| Checked-in package fixture freshness and whitespace checks | Passed. |

The extracted archive run preceded the final raw-theme-enum validation guard;
the final UI unit suite, core Clippy and all three full-demo native suites include
that guard. Archive SHA-256 identities are retained with the qualification logs.
No Windows/macOS execution or browser execution is claimed by this migration.

## Performance qualification

The retained baseline is revision `54803f18` with COM `0.1.0`, Platform `0.2.0`
and math `0.21.0`. Both full-demo distributions use the same pinned compiler,
`min-size` profile and `--no-default-features --features dynamic,vulkan`.
The candidate was packaged into a fresh exact native distribution; both retained
executables use their matching adjacent libraries, assets and themes.

The CPU benchmark originally failed before timing because it loaded a UI library
and then registered a conflicting statically linked UI descriptor. Its recorder
also lacked the headless host's driver identity. The same two harness fixes were
applied to the old source snapshot and the candidate. The production baseline
application and its libraries are unchanged. CPU measurements therefore compare
the SDK migration through a common working harness.

Measurements run without compilation, on Linux x86-64 with an Intel Core Ultra 7
155H and Intel Meteor Lake Arc graphics. Full-demo processes share CPU affinity
2–11; CPU-only processes use CPU 2. Process order alternates between repetitions.
Every completed run is retained. The earlier exploratory baseline run overlapped
compilation and is excluded from this qualification.

Full-demo qualification uses seven runs per distribution, 15,000 presentations per
run and 1,000 warmup presentations. The warmed presentation interval includes CPU
application work and native waits. `perf task-clock` measures full-process CPU,
including startup and teardown. Both median FPS loss and median CPU cost growth
must independently be at most 2%.

| Vulkan full-demo metric | Baseline median | Candidate median | Change |
| --- | ---: | ---: | ---: |
| Warmed frames/second | 1,281.633 | 1,635.808 | +27.63% |
| Full-process CPU milliseconds/frame | 0.661108 | 0.618188 | −6.49% |

Both Vulkan gates passed, with zero failed presentations. FPS ranges were
395.664–1,652.085 for the baseline and 1,421.650–1,765.754 for the candidate.
The broad baseline range limits how precisely the throughput improvement can be
attributed to the SDK change; these are observed medians rather than a universal
speedup claim.

CPU qualification covers single-button, 64-level and 1,024-button trees, with
unchanged updates, label edits plus layout, resize plus layout and paint plus bulk
copy. Each of five processes per shape/build takes seven samples per operation;
the comparison uses the median of process medians. Iterations are 65,536, 4,096
and 512 respectively. Every operation has its own 2% cost-growth ceiling.
For example, one single-button process is invoked as:

```sh
NEOCOGI_BENCH_ITERATIONS=65536 taskset -c 2 /path/to/neocogi-com-bench /path/to/lib/libnc_ui.so single
```

| CPU workload | Operation | Baseline ns | Candidate ns | Cost change |
| --- | --- | ---: | ---: | ---: |
| single | `unchanged_update` | 2,214 | 2,219 | +0.226% |
| single | `setters_and_layout_update` | 2,562 | 2,565 | +0.117% |
| single | `resize_layout_update` | 2,435 | 2,417 | -0.739% |
| single | `paint_and_bulk_copy` | 8,207 | 7,920 | -3.497% |
| deep | `unchanged_update` | 20,585 | 20,396 | -0.918% |
| deep | `setters_and_layout_update` | 125,830 | 125,022 | -0.642% |
| deep | `resize_layout_update` | 44,945 | 44,930 | -0.033% |
| deep | `paint_and_bulk_copy` | 30,763 | 30,638 | -0.406% |
| wide | `unchanged_update` | 265,009 | 264,444 | -0.213% |
| wide | `setters_and_layout_update` | 609,986 | 608,564 | -0.233% |
| wide | `resize_layout_update` | 342,177 | 343,374 | +0.350% |
| wide | `paint_and_bulk_copy` | 952,351 | 957,037 | +0.492% |

All twelve CPU gates passed. The largest measured slowdown was 0.492%, for
wide-tree paint and bulk copy.

The deployed executable and two selected libraries total 2,476,832 bytes for the
baseline and 1,716,304 bytes for the candidate (−30.71%). This excludes assets,
the separate benchmark executable and debug files.

All individual samples, run summaries, limits, executable/library SHA-256 hashes
and the candidate revision are in the [measurement artifact](measurements/com-0.2-platform-0.3-2026-11-14.json). Raw logs, retained binaries,
locks, archive hashes and build logs are under
`/tmp/neocogi-upgrade-evidence` on the qualification machine. This evidence applies
to these workloads and this Linux host; it does not establish a universal bound
for other hardware, backends or application scenes.
