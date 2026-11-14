# Published COM serialization and Platform upgrade

The UI migration uses the published COM/host/IDL/serialization **0.3.0-alpha.1**
and Platform **0.3.0-alpha.2** packages. All SDK entries in `Cargo.lock` have
crates.io sources and checksums. There are no local SDK patches or forks.
UI implementation commit: `5715f4bbc7459ff09ffffbf942629dd4d177f6cf`.
CPU harness correction: `8f59a9f13088ba88007ea15986e827fb5ccfa4a4`.

## Publication and provider linkage

All nine jobs in [Platform's release CI](https://github.com/NeoCogi/neocogi-platform/actions/runs/43645437783)
passed for `72bb61f369be7246abe22aca1ef50ddc0597e173`. Contracts, Platform and
Platform dylib were then published in dependency order, with normal Cargo archive
verification enabled for every upload. Tag
[`v0.3.0-alpha.2`](https://github.com/NeoCogi/neocogi-platform/tree/v0.3.0-alpha.2)
identifies that source. UI's locked checksums match all three uploaded archives.
This publishes Platform; the UI migration remains unreleased.

COM `0.3.0-alpha.1`, source `519cd2dc084a5e042b4d1b9d5b2669af5fa49dc1`,
removes the host's unconditional codec implementation dependency. Host persistence
acquires its named NCB factory from the registered provider. Dynamic native builds
load serialization, UI and Platform libraries; an enabled extension adds its own
library. Monolith/browser builds register all corresponding static descriptors.
UI/contracts contain no codec implementation. In production dynamic builds,
only the serialization library links the codecs, and missing providers fail without fallback.
The four production graph/profile checks and real DLL persistence tests pass.
The final executable continues to own the COM host implementation.

## Capability ownership and admission

`neocogi_ui_contracts::serialization::Formats` retains the selected NCB and JSON
factories. `services::serialization(runtime)` acquires them from the caller's
explicit host. JSON/document/settings entrypoints receive `&Formats`; loaders,
reload slots, loaded recipes and extension editors retain the capabilities they
need. The UI's theme factory uses the host access supplied at library acquisition.
No global service discovery is introduced.

Build-time asset generators and standalone static fixtures own their provider
explicitly. They are separate host tools, outside the shipped runtime graph.
The CPU benchmark now uses the selected composition instead of loading a UI
library into a host whose feature selected monolithic providers. Its command line
accepts a shape rather than a library path.

NCB-v1 bytes, document revision 7, theme revision 3 and catalog revision 14 remain
unchanged. Borrowed payload and ownership admission reject oversized text and
settings before proportional output allocations or widget construction. Exact
inner/envelope checks use the provider's bounded owning writer and can buffer
temporary output. Validation discards committed provider output without copying
it into an additional caller buffer. This replaces the static codec's local
measurement API; no wire-size formula, parser or measuring codec is added to UI.

## Native size

The size baseline is UI revision `0b8248a3`, with COM 0.2.0 and statically embedded
serialization. Both builds use `nightly-2026-09-29`, rebuilt std/core,
immediate panic abort, the `min-size` profile, and
`--no-default-features --features dynamic,vulkan` on Linux x86-64.
Matching distributions are retained outside Cargo targets.

| File | Static-codec baseline bytes | Published-SDK candidate bytes | Change |
| --- | ---: | ---: | ---: |
| `neocogi-demo-full` | 280,656 | 267,384 | −13,272 (−4.73%) |
| `lib/libnc_ui.so` | 1,016,088 | 958,592 | −57,496 (−5.66%) |
| `lib/libnc_platform.so` | 419,560 | 419,560 | 0 |
| `lib/libneocogi_com_serialization_dylib.so` | — | 126,624 | +126,624 |
| Total executable and libraries | 1,716,304 | 1,772,160 | +55,856 (+3.25%) |

Both requested component sizes decrease. The single-application deployment total
increases when including the provider containing JSON and NCB. Assets, the CPU
benchmark executable and debug files are excluded from the table.

## Performance

**The 2% performance gate is not satisfied.** Vulkan passed; the latest CPU
cohort failed single-button update and paint. No Cargo compilation overlaps timing. Both the original
pre-upgrade baseline (`54803f18`, COM 0.1.0 / Platform 0.2.0) and the static-codec
baseline (`0b8248a3`, COM 0.2.0 / Platform 0.3.0-alpha.1) are compared directly
with the final candidate at a 2% regression ceiling.

The host is an Intel Core Ultra 7 155H with Intel Meteor Lake Arc graphics.
Vulkan uses CPUs 2–11, seven processes per build, 15,000 presentations and 1,000
warmup presentations. FPS includes native waits; task-clock counts full-process
CPU including startup and teardown. All runs and ranges are retained.

| Vulkan metric | Original baseline | Static-codec baseline | Candidate |
| --- | ---: | ---: | ---: |
| Median warmed frames/second | 880.044 | 892.112 | 901.139 |
| Median CPU milliseconds/frame | 0.537943 | 0.536107 | 0.537017 |
| FPS range | 839.191–1,905.731 | 861.690–1,914.390 | 817.359–1,896.548 |

Both 2% Vulkan gates pass against each baseline, with zero failed presentations.
Compared with the original baseline, FPS improves 2.397% and CPU cost decreases
0.172%. Compared with the static-codec build, FPS improves 1.012% and CPU cost
increases 0.170%. The broad FPS ranges limit attribution; these observed medians
do not establish a universal throughput improvement.

CPU qualification uses single-button, 64-parent and 1,024-button retained trees.
Each of six processes per shape/build takes seven samples for unchanged updates,
label edits plus layout, resize plus layout and paint plus bulk copy. Iterations
are 65,536, 4,096 and 512 respectively. Final isolation uses CPU 12, a physical
E-core with no SMT sibling; the `powersave` governor is unchanged. Each process
retains task-clock, hardware cycle/instruction and scheduling counters. Process order uses all six
permutations of the three builds, giving every build each order position twice.
The gate compares medians of process medians separately for every operation and
baseline. Original/static harnesses receive a UI-library argument; candidate
composition initialization takes place outside timed operations.

The original CPU harness uses the same initialization and recorder-identity fixes
recorded in the [first migration qualification](SDK_0_2_PLATFORM_0_3_MIGRATION_2026-11-14.md).
Original production binaries and libraries are unchanged. Probe implementations
linked by the separate CPU harness are excluded from production size/graph checks.

The first published-SDK CPU trial passed all twelve original-baseline gates but
failed single-button paint against the static-codec build (+3.740%). Inspection
found that the recorder constructed a fresh headless host inside every physical
identity getter. All three harnesses now retain that same genuine identity before
warmup, as an ordinary renderer does, and clone it during rendering. The three
corrected harnesses built, nine real scene/identity smoke checks passed, and all
production executable/library hashes remain unchanged. The complete initial trial
is retained separately; final CPU results use only the matched corrected harnesses.

The corrected CPU 2 cohort passed the single/deep cases but failed wide-tree
update (+5.783%) and paint (+2.487%) against the original baseline. Its wide paint
process medians ranged from 0.975 to 1.529 ms across builds. CPU 2 shares a physical
core with CPU 1. All of those samples are retained separately. A final cohort on
CPU 12 repeats the same workloads, iterations, six process orders, aggregation
and 2% ceiling, with hardware counters added to assess scheduling/frequency stability.
No samples are removed or mixed across these cohorts.

The earlier isolated COM-host prototype failed one CPU gate (+3.506% single-button
paint). Its [raw measurements](measurements/dynamic-serialization-prototype-2026-11-14.json)
remain historical evidence. They are not mixed with the final published-SDK runs.


The complete unlocked E-core cohort failed single-button update against the
original baseline (+2.187%) and paint against both original (+4.742%) and static
(+4.931%) baselines. The remaining CPU gates passed. Per-process counter-derived
mean clock rates range from 3.091 to 3.751 GHz, with zero migrations. This clock
variation prevents confidently attributing the misses to code, but the measured
time gate remains failed. No threshold was relaxed.

| CPU workload | Operation | Original ns | Static ns | Candidate ns | Change vs original | Change vs static |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| single | `unchanged_update` | 3,703.5 | 3,864.0 | 3,784.5 | +2.187% | -2.057% |
| single | `setters_and_layout_update` | 4,258.5 | 4,412.0 | 4,110.0 | -3.487% | -6.845% |
| single | `resize_layout_update` | 4,129.5 | 4,287.0 | 4,201.5 | +1.744% | -1.994% |
| single | `paint_and_bulk_copy` | 14,161.5 | 14,136.0 | 14,833.0 | +4.742% | +4.931% |
| deep | `unchanged_update` | 26,161.0 | 24,503.0 | 24,808.0 | -5.172% | +1.245% |
| deep | `setters_and_layout_update` | 139,805.5 | 139,573.5 | 138,447.0 | -0.972% | -0.807% |
| deep | `resize_layout_update` | 52,008.0 | 51,598.0 | 51,355.0 | -1.256% | -0.471% |
| deep | `paint_and_bulk_copy` | 42,096.5 | 42,514.0 | 41,850.0 | -0.586% | -1.562% |
| wide | `unchanged_update` | 306,995.0 | 307,042.0 | 310,673.5 | +1.198% | +1.183% |
| wide | `setters_and_layout_update` | 772,820.5 | 743,340.5 | 746,862.5 | -3.359% | +0.474% |
| wide | `resize_layout_update` | 427,064.0 | 415,483.0 | 423,413.0 | -0.855% | +1.909% |
| wide | `paint_and_bulk_copy` | 1,383,537.0 | 1,377,685.5 | 1,382,823.0 | -0.052% | +0.373% |

All summaries, every CPU sample and Vulkan run, executable/library hashes,
clock counters, harness sources and earlier failed trials are retained in the
[measurement artifact](measurements/dynamic-serialization-2026-11-14.json). The
harness covers retained updates/layout/paint and the full Vulkan scene; codec
throughput is not measured separately.

### Required clock-control follow-up

The session cannot fix CPU 12's frequency because `sudo` requires interactive
authentication. No real CPU policy setting was changed. A reviewable helper is
retained at `/tmp/neocogi-published-03-evidence/fixed-clock-benchmark.py`. It changes
only CPU 12's min/max limits to 2.5 GHz, keeps the governor unchanged, runs the
benchmark as the invoking non-root user, and restores both original limits on
normal exit, exceptions and handled interrupts. Restoration and shared-policy
rejection passed three temporary-file checks. The fixed-clock run has not executed.

After reviewing the helper, the machine owner can run:

```sh
sudo python3 /tmp/neocogi-published-03-evidence/fixed-clock-benchmark.py
```

Its separate cohort uses the same six orders, seven samples and 2% ceiling, with
16,384 / 1,024 / 128 iterations on single / deep / wide trees. Those batch sizes
keep runtime bounded at the lower fixed clock. New data goes to
`cpu-fixed-clock-comparison`; it never overwrites earlier cohorts.

## Verification

| Check | Published-SDK result |
| --- | --- |
| Complete UI/contracts unit, integration, generated and compile-fail consumers, doctests | 740 passed; three ignored. |
| Real DLL descriptors, shared runtime, builtin audio, JSON/NCB, host persistence and missing-provider startup | Five passed. |
| Extension settings and runtime-UI reload consumers | Two passed. |
| Matched CPU recorder identity retention | Three harness builds and nine scene smoke checks passed. |
| Full-demo tests including native/pixel/resource cases | 23 passed on each of Glow, Vulkan and WGPU. |
| Native monolith, embedded assets, `min-size` | Rendered three frames successfully. |
| Static WebGL application | Compiled successfully. |
| UI/contracts/dylib and independent archive consumer Clippy | Passed with warnings denied. |
| Target profiles, rebuilt std and all-provider linkage graphs | Four passed. |
| Python script regressions | 81 passed. |
| Asset export and compiled COM consumers | Passed in dev and min-size. |
| Inspected archives, extracted tests, linked/DLL consumers | Three archives passed on nightly; linked consumer passed on stable. |
| Derived package input freshness and changed-file Rust 2024 formatting | Passed. |

Archive qualification used `--allow-dirty` before the implementation commit;
it establishes development archive completeness and interoperability, not a clean
UI release or UI CI result. Native execution here is Linux-only; browser execution
and Windows/macOS UI execution are not claimed. Platform's publication CI is
recorded separately above.

Logs, retained distributions, archive receipts, lockfiles and raw timings are in
`/tmp/neocogi-published-03-evidence`. All required Cargo cleans run before and
immediately after each implementation/evidence commit; retained data is outside
Cargo targets. Measurements apply to these workloads, sampling intervals and this
host, and do not establish a universal performance bound.
