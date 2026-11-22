//! Stage-one sheet snapshots and one same-device offscreen atlas composition per change.

use super::{EntryKey, Layout, Pool, Sources, grow_sheet, pack, uv};
use crate::gfx::packer::Packer;
use crate::gfx::abi::{GfxCompositor, IAssetBundleAbi};
use crate::gfx::compositor::{GfxCompositorObject, clipped_quad, gpu::Graphics, triangulate_quad};
use neocogi_com_sdk::{ComPtr, ComRef, NC_E_INVALID_ARG, NC_E_OUT_OF_RANGE, NcStatus};
use neocogi_platform_contracts::render::{abi::*, source::initial_bytes};
use std::collections::BTreeMap;

/// Keep source images small so cold uploads and peak memory are measurable.
const SHEET_SIDE: i32 = 1024;
/// Limit retained sheet bytes and temporary old/new overlap.
const SHEET_BYTES: usize = 32 * 1024 * 1024;

/// One uploaded source image and its exact packing snapshot.
struct Sheet {
    /// Source coordinates, private and independent of the main page.
    layout: Layout,
    /// Ordinary immutable texture; the image group imports it only when needed.
    image: ComPtr<ITextureAbi>,
}

/// Reused image target and independent GFX recording scope for replacement copies.
pub(super) struct Offscreen {
    /// Private same-device target. Each successful call publishes a fresh image.
    target: ComPtr<IRenderSurfaceAbi>,
    /// Target-specific submission, distinct from the window renderer.
    renderer: ComPtr<IRendererAbi>,
    /// Ordinary GFX geometry and command recording with a replacement pipeline.
    copy: GfxCompositorObject,
    /// Separately growing sources grouped by kind or face and raster size.
    sheets: BTreeMap<Pool, Vec<Sheet>>,
    /// Actual current logical RGBA bytes in these immutable sheet owners.
    bytes: usize,
}

impl Offscreen {
    /// Creates the exact-target copy session without allocating a main output.
    pub(super) fn new(assets: ComRef<'_, IAssetBundleAbi>, host: ComRef<'_, IRenderHostAbi>, size: Size) -> Result<Self, RenderError> {
        let target = host
            .try_add_ref()?
            .query::<IRenderSurfaceFactoryAbi>()?
            .create_surface(RenderSurfaceDesc::Image(size))?;
        let renderer = target.query::<IRendererAbi>()?;
        let mut copy = GfxCompositorObject::new(assets)?;
        copy.graphics = Some(Graphics::new_copy(host, target.as_com_ref(), copy.resources.image.as_com_ref())?);
        Ok(Self {
            target,
            renderer,
            copy,
            sheets: BTreeMap::new(),
            bytes: 0,
        })
    }

    /// Whether a selected bitmap already has a prepared source rectangle.
    pub(super) fn contains(&self, key: EntryKey) -> bool {
        self.sheets
            .get(&key.pool())
            .is_some_and(|pages| pages.iter().any(|sheet| sheet.layout.rects.contains_key(&key)))
    }

    /// An impossible source must not claim main-page space ahead of a fitting miss.
    pub(super) fn fits_source(size: Size) -> bool {
        pack(&mut Packer::new(SHEET_SIDE, SHEET_SIDE), size).is_some()
    }

    /// Updates each changed sheet once and reports whether every requested source fit.
    pub(super) fn prepare_sheets(
        &mut self,
        main: &Layout,
        sources: &Sources,
        factory: &ComPtr<ITextureFactoryAbi>,
        uploaded_bytes: &mut usize,
    ) -> Result<bool, RenderError> {
        let mut missing: BTreeMap<Pool, Vec<EntryKey>> = BTreeMap::new();
        for &key in main.rects.keys() {
            if !self.contains(key) {
                missing.entry(key.pool()).or_default().push(key);
            }
        }
        for (pool, keys) in missing {
            self.extend(pool, &keys, sources, factory, uploaded_bytes)?;
        }
        Ok(main.rects.keys().copied().all(|key| self.contains(key)))
    }

    /// Composes one complete output using its already prepared source sheets.
    pub(super) fn compose(&mut self, main: &Layout) -> Result<(ComPtr<ITextureAbi>, usize), RenderError> {
        let bounds = Rect {
            x: 0,
            y: 0,
            width: main.size.width,
            height: main.size.height,
        };
        let bake = main.bake.ok_or(NC_E_INVALID_ARG)?;
        let size = self.copy.resources.tables.size;
        let (du, dv) = (1.0 / size.width as f32, 1.0 / size.height as f32);

        self.copy.begin(main.size, 0xff000000)?;
        let recorded = (|| -> Result<(), NcStatus> {
            // Expand coordinates by one texel so the clamp sampler duplicates the complete outer gutter.
            let quad = clipped_quad(bake, -du, -dv, 1.0 + du, 1.0 + dv, 0xffffffff, bounds).ok_or(NC_E_INVALID_ARG)?;
            self.copy.append_atlas(&triangulate_quad(quad))?;

            // Source rectangles never overlap in the output, so grouping them by sheet preserves pixels.
            for sheets in self.sheets.values() {
                for sheet in sheets {
                    for (key, &src) in &sheet.layout.rects {
                        if let Some(&dst) = main.rects.get(key) {
                            let [u0, v0, u1, v1] = uv(src, sheet.layout.size);
                            self.copy
                                .texture(bounds, dst, TextureRegion { u0, v0, u1, v1 }, 0xffffffff, sheet.image.as_com_ref())?;
                        }
                    }
                }
            }
            Ok(())
        })();
        if let Err(error) = recorded {
            self.copy.cancel()?;
            return Err(RenderError::from(error));
        }
        let batches = self.copy.storage.batches.borrow().len();
        self.copy.submit_frame(self.renderer.as_com_ref(), &mut None)?;
        Ok((self.target.completed_image()?, batches))
    }

    /// Grows one existing sheet or starts a new one without allocating unsuccessful trials.
    fn extend(
        &mut self,
        pool: Pool,
        keys: &[EntryKey],
        sources: &Sources,
        factory: &ComPtr<ITextureFactoryAbi>,
        uploaded_bytes: &mut usize,
    ) -> Result<(), RenderError> {
        let pages = self.sheets.entry(pool).or_default();
        let available = SHEET_BYTES - self.bytes;
        let mut replaces_last = false;
        let mut pending = Vec::new();
        let last = pages.last().map(|page| &page.layout);
        if let Some(layout) = grow_sheet(last, sources, keys, SHEET_SIDE, available)? {
            replaces_last = last.is_some();
            pending.push(layout);
        } else if let Some(layout) = grow_sheet(None, sources, keys, SHEET_SIDE, available)? {
            pending.push(layout);
        } else {
            // The batch exceeds one sheet. Split only in this case, charging completed
            // trials before the next sheet. Existing owners remain untouched on rejection.
            let mut remaining = available;
            let mut trial = None;
            for &key in keys {
                if let Some(layout) = grow_sheet(trial.as_ref(), sources, &[key], SHEET_SIDE, remaining)? {
                    trial = Some(layout);
                    continue;
                }
                let cost = trial.as_ref().map_or(Ok(0), |full| rgba_bytes(full.size))?;
                if let Some(next) = grow_sheet(None, sources, &[key], SHEET_SIDE, remaining - cost)? {
                    remaining -= cost;
                    pending.extend(trial.replace(next));
                }
            }
            pending.extend(trial);
        }
        let staged = pending
            .iter()
            .try_fold(0usize, |sum, layout| sum.checked_add(rgba_bytes(layout.size)?).ok_or(NC_E_OUT_OF_RANGE))?;

        let mut ready = Vec::new();
        for layout in pending {
            let pixels = layout.compose(sources, None)?;
            let bytes = pixels.len();
            let image = factory.create_texture(layout.size, initial_bytes(pixels).borrow()?)?;
            *uploaded_bytes += bytes;
            ready.push(Sheet { layout, image });
        }
        // Publish the complete pool replacement together. Older samples own immutable native images.
        if replaces_last {
            let retired = pages.pop().ok_or(NC_E_INVALID_ARG)?;
            self.bytes -= rgba_bytes(retired.layout.size)?;
        }
        pages.extend(ready);
        self.bytes += staged;
        Ok(())
    }
}
