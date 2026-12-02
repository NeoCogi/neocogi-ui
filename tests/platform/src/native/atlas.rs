//! Native entry point for the private GFX atlas experiment and its external-image control.

use super::{framebuffer, native_session};
use neocogi_com_sdk::{ComPtr, ComRef, NcStatus, com_object};
use neocogi_platform::platform::testing::{self, NativeWindow};
use neocogi_platform_contracts::render::abi::*;
use neocogi_ui::gfx::testing::{AtlasAsset, AtlasDraw, AtlasPath, AtlasProbe};
use neocogi_ui_contracts::gfx::abi::DrawPoint;
use std::time::{Duration, Instant};

/// Shared drawable and full-size experiment settings.
const WINDOW: Size = Size { width: 640, height: 480 };
const PAGE: Size = Size { width: 2048, height: 2048 };
/// Source icon size and the original timing scene's destination size.
const ICON_SIZE: Size = Size { width: 41, height: 43 };

/// Uses the production platform host and ordinary baked bundle.
fn bind(native: &NativeWindow, path: AtlasPath) -> AtlasProbe {
    bind_page(native, path, PAGE)
}

/// The small pressure fixture can use an extent different from the measured default.
fn bind_page(native: &NativeWindow, path: AtlasPath, page: Size) -> AtlasProbe {
    let assets = neocogi_demo_assets::load_bundle(crate::host_runtime()).unwrap();
    let host = native.window.graphics_host().unwrap();
    AtlasProbe::new(
        assets.as_com_ref(),
        host.as_com_ref(),
        framebuffer(host.as_com_ref()).as_com_ref(),
        native.window.query().unwrap(),
        page,
        path,
    )
    .unwrap()
}

/// Asymmetric straight-alpha content distinguishes orientation and copy policy.
fn icon(atlas: &mut AtlasProbe, serial: u8) -> AtlasAsset {
    let size = ICON_SIZE;
    let pixels = (0..size.height)
        .flat_map(|y| {
            (0..size.width).flat_map(move |x| {
                [
                    serial.wrapping_add(x as u8),
                    (y * 3) as u8,
                    239,
                    if x < 4 {
                        0
                    } else if y < 6 {
                        127
                    } else {
                        255
                    },
                ]
            })
        })
        .collect();
    atlas.icon(size, pixels).unwrap()
}

/// Alternating text and images gives the shared page an opportunity to merge actual draws.
fn scene<'a>(assets: &[AtlasAsset], image_size: Size) -> Vec<AtlasDraw<'a>> {
    let mut draws = Vec::with_capacity(assets.len() * 2);
    for (i, &asset) in assets.iter().enumerate() {
        let i = i as i32;
        let x = 16 + (i % 8) * 75;
        let y = 16 + (i / 8) * 90;
        draws.push(AtlasDraw::Text {
            font: 0,
            origin: DrawPoint { x, y: y + 65 },
            text: "Aa",
            rgba: 0xffffffff,
        });
        draws.push(AtlasDraw::Asset {
            asset,
            rect: Rect { x, y, width: image_size.width, height: image_size.height },
            rgba: 0xffffffff,
        });
    }
    draws
}

/// Adds a real non-ASCII bitmap and exercises the same glyph lookup twice.
fn add_font(atlas: &mut AtlasProbe) -> AtlasAsset {
    let face = atlas
        .face(include_bytes!("../../../../crates/ui/tests/package-inputs/assets/NORMAL.ttf"))
        .unwrap();
    let (first, advance) = atlas.glyph(face, 27, 'é').unwrap();
    assert!(advance > 0.0);
    assert_eq!(atlas.glyph(face, 27, 'é').unwrap().0, first);
    first.unwrap()
}

/// Compares the complete framebuffer while keeping a failure small enough for CI.
#[cfg(feature = "glow")]
fn assert_pixels_match(path: AtlasPath, actual: &[u8], expected: &[u8]) {
    let bytes = rgba_bytes(WINDOW).unwrap();
    assert_eq!(actual.len(), bytes);
    assert_eq!(expected.len(), bytes);
    let differences = actual
        .as_chunks::<4>().0.iter()
        .zip(expected.as_chunks::<4>().0)
        .enumerate()
        .filter(|(_, (actual, expected))| actual != expected);
    let mut mismatches = 0;
    let mut max_channel_delta = 0u8;
    let mut samples = Vec::new();
    for (index, (actual, expected)) in differences {
        mismatches += 1;
        for (&actual, &expected) in actual.iter().zip(expected) {
            max_channel_delta = max_channel_delta.max(actual.abs_diff(expected));
        }
        if samples.len() < 4 {
            let width = WINDOW.width as usize;
            samples.push((index % width, index / width, *actual, *expected));
        }
    }
    assert_eq!(
        mismatches, 0,
        "{path:?} differs from external textures by up to {max_channel_delta}. Sample (x, row, actual, expected) pixels {samples:?}"
    );
}

/// Returns an owned failure after GFX must already have prepared and lowered the atlas.
#[com_object(interfaces(IRenderer))]
struct RejectWindow {
    /// Real identity remains observable, though this fixture rejects the call.
    driver: ComPtr<IRenderDriverIdentityAbi>,
}

impl IRenderDriverBound for RejectWindow {
    fn driver_identity(&self) -> Result<ComPtr<IRenderDriverIdentityAbi>, NcStatus> {
        Ok(self.driver.clone())
    }
}

impl IRenderer for RejectWindow {
    fn render_result(&self, _: RenderInfo, _: ComRef<'_, IRenderStreamAbi>) -> Result<ComPtr<IRenderOutcomeAbi>, NcStatus> {
        Ok(operation_result(Err(RENDER_E_BUSY.into())))
    }
}

/// A retry reuses the page and a warm frame continues to render one combined batch.
#[test]
#[ignore = "requires a native graphics session"]
fn shared_atlas_uses_one_warm_window_batch() {
    let _session = native_session();
    let native = testing::window("shared atlas acceptance", WINDOW).unwrap();
    let renderer: ComPtr<IRendererAbi> = native.window.query().unwrap();
    let mut reference = bind(&native, AtlasPath::External);
    let reference_assets = [icon(&mut reference, 53), add_font(&mut reference), icon(&mut reference, 73)];
    // A 64-pixel extent places every sample center away from a texel boundary
    // for these icons and the 27-pixel glyph, whose source extents are below 128.
    let image_size = Size { width: 64, height: 64 };
    reference.render(renderer.as_com_ref(), WINDOW, 0xff302820, &scene(&reference_assets, image_size)).unwrap();
    assert_eq!(reference.counters().screen_batches, 6);
    #[cfg(feature = "glow")]
    let expected = native.probe.pixels().unwrap();
    let rejected: ComPtr<IRendererAbi> = RejectWindow::from_value(RejectWindow {
        driver: renderer.driver_identity().unwrap(),
    })
    .query()
    .unwrap();

    for path in [AtlasPath::Cpu, AtlasPath::Gpu] {
        let mut candidate = bind(&native, path);
        let assets = [icon(&mut candidate, 53), add_font(&mut candidate), icon(&mut candidate, 73)];
        let draws = scene(&assets, image_size);
        assert_eq!(
            candidate.render(rejected.as_com_ref(), WINDOW, 0xff302820, &draws).unwrap_err().status,
            RENDER_E_BUSY
        );
        assert_eq!(candidate.counters().compositions, 1);
        candidate.render(renderer.as_com_ref(), WINDOW, 0xff302820, &draws).unwrap();
        candidate.render(renderer.as_com_ref(), WINDOW, 0xff302820, &draws).unwrap();
        let counters = candidate.counters();
        assert_eq!(counters.compositions, 1);
        assert_eq!(counters.screen_batches, 2);
        assert_eq!(counters.rasterizations, 1);
        assert_eq!(counters.misses, 0);
        #[cfg(feature = "glow")]
        assert_pixels_match(path, &native.probe.pixels().unwrap(), &expected);

        if path == AtlasPath::Gpu {
            // This image fits the main page but cannot fit a bounded source sheet.
            let oversized = candidate.icon(Size { width: 1500, height: 1 }, vec![255; 6000]).unwrap();
            let small = icon(&mut candidate, 173);
            let pressured = scene(&[assets[0], oversized, small, assets[1], assets[2]], image_size);
            candidate.render(renderer.as_com_ref(), WINDOW, 0xff302820, &pressured).unwrap();
            assert_eq!(candidate.counters().compositions, 2);
            assert_eq!(candidate.counters().source_pressure, 1);
            assert_eq!(candidate.counters().misses, 1);
            candidate.render(renderer.as_com_ref(), WINDOW, 0xff302820, &draws).unwrap();
            #[cfg(feature = "glow")]
            assert_pixels_match(path, &native.probe.pixels().unwrap(), &expected);
        }
    }
}

/// An oversized source cannot claim the only space needed by a fitting icon.
#[test]
#[ignore = "requires a native graphics session"]
fn oversized_source_does_not_starve_a_fitting_icon() {
    let _session = native_session();
    let native = testing::window("atlas source pressure", WINDOW).unwrap();
    let renderer: ComPtr<IRendererAbi> = native.window.query().unwrap();
    let mut candidate = bind_page(&native, AtlasPath::Gpu, Size { width: 520, height: 1286 });
    let oversized = candidate.icon(Size { width: 512, height: 1023 }, vec![255; 512 * 1023 * 4]).unwrap();
    let small = icon(&mut candidate, 173);
    candidate
        .render(renderer.as_com_ref(), WINDOW, 0xff302820, &scene(&[oversized, small], ICON_SIZE))
        .unwrap();
    let counters = candidate.counters();
    assert_eq!(counters.compositions, 1);
    assert_eq!(counters.source_pressure, 1);
    assert_eq!(counters.misses, 1);
    assert_eq!(counters.offscreen_batches, 2);
}

/// Native timing fixture. Select mode and workload one process at a time.
#[test]
#[ignore = "explicit atlas performance fixture"]
fn atlas_timing() {
    let _session = native_session();
    let name = std::env::var("NEOCOGI_ATLAS_PATH").expect("set the atlas path");
    let path = match name.as_str() {
        "external" => AtlasPath::External,
        "cpu" => AtlasPath::Cpu,
        "gpu" => AtlasPath::Gpu,
        other => panic!("select NEOCOGI_ATLAS_PATH=external, cpu or gpu, received {other:?}"),
    };
    let churn = match std::env::var("NEOCOGI_ATLAS_TRACE").as_deref() {
        Ok("warm") => false,
        Ok("churn") => true,
        other => panic!("select NEOCOGI_ATLAS_TRACE=warm or churn, received {other:?}"),
    };
    let frames = if churn { 64 } else { 600 };
    let setup = Instant::now();
    let native = testing::window("atlas experiment timing", WINDOW).unwrap();
    let renderer: ComPtr<IRendererAbi> = native.window.query().unwrap();
    let mut atlas = bind(&native, path);
    let mut assets: Vec<_> = (0..if churn { 80 } else { 16 }).map(|i| icon(&mut atlas, i as u8)).collect();
    assets.push(add_font(&mut atlas));
    let mut visible = assets[..16].to_vec();
    visible[0] = *assets.last().unwrap();
    let cold_draws = scene(&visible, ICON_SIZE);
    let setup = setup.elapsed().as_secs_f64() * 1000.0;
    let start = Instant::now();
    let mut retries = 0;
    present(&mut atlas, renderer.as_com_ref(), &cold_draws, &mut retries);
    let cold = start.elapsed().as_secs_f64() * 1000.0;
    // Give the warm scene the same run-in on every backend.
    for _ in 0..60 {
        present(&mut atlas, renderer.as_com_ref(), &cold_draws, &mut retries);
    }

    let before = atlas.counters();
    retries = 0;
    let mut durations = Vec::with_capacity(frames);
    let start = Instant::now();
    for index in 0..frames {
        if churn {
            visible[1] = assets[16 + index];
        }
        let draws = scene(&visible, ICON_SIZE);
        let frame = Instant::now();
        present(&mut atlas, renderer.as_com_ref(), &draws, &mut retries);
        durations.push(frame.elapsed().as_secs_f64() * 1000.0);
    }
    let elapsed = start.elapsed().as_secs_f64();
    durations.sort_by(f64::total_cmp);
    let after = atlas.counters();
    println!(
        "NEOCOGI_ATLAS {name} {} frames={frames} fps={:.3} setup_ms={setup:.3} cold_ms={cold:.3} p95_ms={:.3} compositions={} upload_bytes={} screen_batches={} offscreen_batches={} misses={} busy={} retries={retries} sheet_pressure={} rasters={}",
        if churn { "churn" } else { "warm" },
        frames as f64 / elapsed,
        durations[(frames * 95).div_ceil(100) - 1],
        after.compositions - before.compositions,
        after.uploaded_bytes - before.uploaded_bytes,
        after.screen_batches - before.screen_batches,
        after.offscreen_batches - before.offscreen_batches,
        after.misses - before.misses,
        after.backpressure - before.backpressure,
        after.source_pressure - before.source_pressure,
        after.rasterizations,
    );
}

/// Counts transient window backpressure as part of the measured frame interval.
fn present(atlas: &mut AtlasProbe, renderer: ComRef<'_, IRendererAbi>, draws: &[AtlasDraw<'_>], retries: &mut usize) {
    for _ in 0..128 {
        match atlas.render(renderer, WINDOW, 0xff302820, draws) {
            Ok(()) => return,
            Err(error) if error.status == RENDER_E_BUSY => {
                *retries += 1;
                std::thread::sleep(Duration::from_micros(100));
            }
            Err(error) => panic!("atlas fixture could not render: {error}"),
        }
    }
    panic!("atlas fixture remained backpressured for 128 attempts");
}
