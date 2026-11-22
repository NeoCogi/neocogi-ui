//! Native entry point for the private GFX atlas experiment and its external-image control.

use super::{framebuffer, native_session};
use neocogi_com_sdk::{ComPtr, ComRef, NcStatus, com_object};
use neocogi_platform::platform::testing::{self, NativeWindow};
use neocogi_platform_contracts::render::abi::*;
use neocogi_ui::gfx::testing::{AtlasAsset, AtlasDraw, AtlasPath, AtlasProbe};
use neocogi_ui_contracts::gfx::abi::DrawPoint;
use std::time::Instant;

/// Shared drawable and full-size experiment settings.
const WINDOW: Size = Size { width: 640, height: 480 };
const PAGE: Size = Size { width: 2048, height: 2048 };

/// Uses the production platform host and ordinary baked bundle.
fn bind(native: &NativeWindow, path: AtlasPath) -> AtlasProbe {
    let assets = neocogi_demo_assets::load_bundle(crate::host_runtime()).unwrap();
    let host = native.window.graphics_host().unwrap();
    AtlasProbe::new(
        assets.as_com_ref(),
        host.as_com_ref(),
        framebuffer(host.as_com_ref()).as_com_ref(),
        native.window.query().unwrap(),
        PAGE,
        path,
    )
    .unwrap()
}

/// Asymmetric straight-alpha content distinguishes orientation and copy policy.
fn icon(atlas: &mut AtlasProbe, serial: u8) -> AtlasAsset {
    let size = Size { width: 41, height: 43 };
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
fn scene<'a>(assets: &[AtlasAsset]) -> Vec<AtlasDraw<'a>> {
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
            rect: Rect { x, y, width: 41, height: 43 },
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
    reference.render(renderer.as_com_ref(), WINDOW, 0xff302820, &scene(&reference_assets)).unwrap();
    assert_eq!(reference.counters().screen_batches, 6);
    #[cfg(feature = "glow")]
    let expected = native.probe.pixels().unwrap();
    let rejected: ComPtr<IRendererAbi> = RejectWindow::from_value(RejectWindow {
        driver: renderer.driver_identity().unwrap(),
    })
    .query()
    .unwrap();

    let mut candidate = bind(&native, AtlasPath::Cpu);
    let assets = [icon(&mut candidate, 53), add_font(&mut candidate), icon(&mut candidate, 73)];
    let draws = scene(&assets);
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
    assert_eq!(native.probe.pixels().unwrap(), expected);
}

/// Native timing fixture. Select mode and workload one process at a time.
#[test]
#[ignore = "explicit atlas performance fixture"]
fn atlas_timing() {
    let _session = native_session();
    let path = match std::env::var("NEOCOGI_ATLAS_PATH").as_deref() {
        Ok("external") => AtlasPath::External,
        Ok("cpu") => AtlasPath::Cpu,
        other => panic!("select NEOCOGI_ATLAS_PATH=external or cpu, received {other:?}"),
    };
    let churn = std::env::var("NEOCOGI_ATLAS_TRACE").as_deref() == Ok("churn");
    let frames = if churn { 64 } else { 600 };
    let native = testing::window("atlas experiment timing", WINDOW).unwrap();
    let renderer: ComPtr<IRendererAbi> = native.window.query().unwrap();
    let mut atlas = bind(&native, path);
    let mut assets: Vec<_> = (0..if churn { 80 } else { 16 }).map(|i| icon(&mut atlas, i as u8)).collect();
    assets.push(add_font(&mut atlas));
    let mut visible = assets[..16].to_vec();
    visible[0] = *assets.last().unwrap();
    let cold_draws = scene(&visible);
    let start = Instant::now();
    atlas.render(renderer.as_com_ref(), WINDOW, 0xff302820, &cold_draws).unwrap();
    let cold = start.elapsed().as_secs_f64() * 1000.0;
    // Give the warm scene the same run-in on every backend.
    for _ in 0..60 {
        atlas.render(renderer.as_com_ref(), WINDOW, 0xff302820, &cold_draws).unwrap();
    }

    let before = atlas.counters();
    let mut durations = Vec::with_capacity(frames);
    let start = Instant::now();
    for index in 0..frames {
        if churn {
            visible[1] = assets[16 + index];
        }
        let draws = scene(&visible);
        let frame = Instant::now();
        atlas.render(renderer.as_com_ref(), WINDOW, 0xff302820, &draws).unwrap();
        durations.push(frame.elapsed().as_secs_f64() * 1000.0);
    }
    let elapsed = start.elapsed().as_secs_f64();
    durations.sort_by(f64::total_cmp);
    let after = atlas.counters();
    println!(
        "NEOCOGI_ATLAS {path:?} {} frames={frames} fps={:.3} cold_ms={cold:.3} p95_ms={:.3} compositions={} upload_bytes={} screen_batches={} misses={} busy={} rasters={}",
        if churn { "churn" } else { "warm" },
        frames as f64 / elapsed,
        durations[(frames * 95).div_ceil(100) - 1],
        after.compositions - before.compositions,
        after.uploaded_bytes - before.uploaded_bytes,
        after.screen_batches - before.screen_batches,
        after.misses - before.misses,
        after.backpressure - before.backpressure,
        after.rasterizations,
    );
}
