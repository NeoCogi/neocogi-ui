# Vulkan performance measurements

Use the existing `min-size` profile, `dynamic,vulkan` features, and full demo scene.
Linux measurements require `perf`, a C compiler, Vulkan development headers and
loader, and access to the native graphics session.

Build the published dependency set using Platform and COM 0.4.0 and
rs-math3d 0.21.0.

```sh
cargo build --locked --profile min-size -p neocogi-demo-full --no-default-features --features dynamic,vulkan
```

For unpublished companion development, `--local-overrides /tmp/neocogi-local.toml`
generates an optional configuration for the sibling Platform and math checkouts.
Pass it to Cargo with `--config /tmp/neocogi-local.toml`. This deliberately updates
the development lockfile; release builds use the committed registry resolution.

Measure complete intervals between presentation entries after warmup:

```sh
python3 tools/perf/profile_vulkan.py \
  --exe optimized=target/min-size/neocogi-demo-full \
  --output /tmp/neocogi-vulkan-measurement
```

Repeat `--exe LABEL=PATH` to alternate independently retained distributions. Each
executable needs its matching native `lib`, `assets`, and `themes` deployment beside
it. Build or copy each distribution before measurement; keep compilation sequential
and stop builds while benchmarks run.

Enforce a 2% median FPS-loss and CPU-cost ceiling against a retained baseline:

```sh
python3 tools/perf/profile_vulkan.py \
  --exe baseline=/absolute/path/to/baseline/neocogi-demo-full \
  --exe candidate=/absolute/path/to/candidate/neocogi-demo-full \
  --baseline baseline --max-regression-percent 2 --runs 7 \
  --output /tmp/neocogi-vulkan-comparison
```

The command writes `comparison.json` and exits unsuccessfully if either metric
exceeds the threshold for any candidate. Keep every run and its range: this
median gate describes the selected scene, backend, machine and sampling interval,
and does not establish a bound for other workloads or hosts.

The observer preserves native arguments and results. Warmed FPS includes all CPU
application work and native waits between presentation calls. `task-clock` measures
the complete process, including startup and teardown. Vulkan stage wall times
identify fence, acquisition, submission and presentation delays; those stage totals
also include final cleanup after the last presentation. This tool expects the demo's
single presentation thread and queue. Desktop activity and power management can
affect elapsed time, so retain the full range alongside the median.

Raw logs, all accepted runs and a median/range summary remain in the output directory.
The [published COM 0.3 / Platform alpha.2 qualification](../../docs/project/DYNAMIC_SERIALIZATION_2026-11-14.md)
compares the fully dynamic serializer composition with both retained baselines,
records all three corrected CPU harnesses, and preserves earlier failing trials.
The [COM 0.2 / Platform 0.3 qualification](../../docs/project/SDK_0_2_PLATFORM_0_3_MIGRATION_2026-11-14.md)
retains the migration baseline, all twelve CPU workload comparisons and the seven-run
Vulkan comparison, including executable hashes and every timing sample.
The source and raw-data locations for the November investigation are recorded in the
[performance report](../../docs/project/VULKAN_PERFORMANCE_2026-11-04.md).
The [Platform alpha.2 qualification](../../docs/project/PLATFORM_ALPHA2_QUALIFICATION_2026-11-04.md)
records that historical registry build, deployment size and all repeated timings.

The [November 20 FPS baseline](../../docs/project/BACKEND_FPS_BASELINE_2026-11-20.md)
records the pre-upgrade full demo on Glow, Vulkan, WGPU and WebGL2.

## Runtime atlas experiment

The native test fixture submits the same text, icon and glyph scene through
ordinary external textures, CPU composition and GPU offscreen composition.
Compile it with one backend feature at a time. The fixture requires the
private GFX test support. Application interfaces need no atlas settings.
The exact framebuffer comparison uses power-of-two destination extents so
nearest sampling stays clear of source texel boundaries. The timing workload
uses the existing 41 by 43 pixel destinations.

```sh
SDL_VIDEODRIVER=x11 NEOCOGI_ATLAS_PATH=gpu NEOCOGI_ATLAS_TRACE=churn \
  cargo test --locked --profile min-size -p neocogi-ui-platform-tests \
  --no-default-features --features vulkan native::atlas::atlas_timing -- \
  --exact --ignored --nocapture
```

Use `external`, `cpu` or `gpu` for the path and `warm` or `churn` for the
trace. Warm reuses 16 assets for 600 measured frames. Churn adds one new
visible icon on each of 64 measured frames. Setup includes retained bitmap
registration. First-frame latency includes atlas preparation and submission
after setup. The reported CPU upload counter covers authored pixel bytes,
while offscreen draw counts expose the GPU composition work separately.

The fixture keeps both composition paths for measurement. The GPU path uses
existing immutable texture creation and import. It composes one quad per
selected entry, including entries from the same sheet. The full page is a
fresh allocation on each changed frame.
