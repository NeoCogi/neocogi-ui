# Pre-upgrade backend FPS, November 20, 2026

The full demo ran from UI revision `ec0957e2ec260155caef1998f67f7dd3a273d758`
with its locked Platform `0.3.0-alpha.2` and COM `0.3.0-alpha.1` dependencies.
The host was Ubuntu 26.04.1 x86-64 with an Intel Core Ultra 7 155H, Intel Arc
graphics (MTL), Mesa 26.0.8 and the pinned Rust nightly. Native builds used
`--profile min-size --no-default-features --features dynamic,<backend>` and ran
on XWayland. The WebGL build used the release web demo with Chromium 157.0.8103.38
headless, hardware ANGLE OpenGL ES 3.2 and a 1200 × 800 canvas at scale 1.
The native demo requested a 1200 × 800 window.

| Backend | Median FPS | Range | Five samples in run order |
| --- | ---: | ---: | --- |
| Glow (OpenGL) | 59.267 | 59.102–59.929 | 59.102, 59.267, 59.270, 59.929, 59.265 |
| Vulkan | 1,672.494 | 1,665.495–1,682.415 | 1,665.495, 1,677.300, 1,672.494, 1,682.415, 1,669.872 |
| WGPU | 1,381.290 | 1,373.650–1,383.371 | 1,373.650, 1,383.301, 1,383.371, 1,378.421, 1,381.290 |
| WebGL2 | 60.000 | 59.981–60.029 | 59.981, 60.000, 60.029, 59.999, 60.020 |

Each sample used a fresh process. A small probe in a scratch copy sampled the
monotonic clock after the first post-warmup successful frame and again after
the last successful frame. It divided the number of intervals by the elapsed
time. The run did not change backend pacing. Native runs discarded 120 warmup
frames and timed 359 intervals for Glow and 1,679 for Vulkan and WGPU. WebGL
discarded 60 warmup frames and timed 240 intervals. Glow and WebGL ran near
60 FPS under the session and browser pacing. Vulkan and WGPU figures count
successful host frames and can exceed the monitor refresh rate.

Under native Wayland, the default SDL decoration path aborted on a missing GNOME
settings key, and the longer Glow trial timed out with that decoration disabled.
The recorded native samples all use XWayland with `SDL_VIDEODRIVER=x11`.

The [local evidence directory](../../tmp/sdk-04-baseline/) contains the timing
probe, build and run commands, deployed artifacts, SHA-256 hashes, raw logs and
per-run durations in `fps.json`.
