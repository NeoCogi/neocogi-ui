//! Native experiment facade. The shared atlas and its placement remain GFX-owned.

use super::{Bitmap, EntryKey, Layout, Pixels, Residency, Sources, content, uv};
use super::composition::Offscreen;
use crate::gfx::abi::{DrawPoint, GfxCompositor, IAssetBundleAbi};
use crate::gfx::compositor::{GfxCompositorObject, clipped_quad, intersection, triangulate_quad};
use neocogi_com_sdk::{ComBox, ComPtr, ComRef, NC_E_INVALID_ARG, NC_E_NOT_FOUND, NcCopyFromBufferOffset, NcOutputBuffer, NcStatus};
use neocogi_platform_contracts::render::{abi::*, source::initial_bytes};
use std::collections::{BTreeMap, BTreeSet};

/// Selects the external-image reference or an experimental compositor path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtlasPath {
    /// Existing standalone image draws with identical source pixels.
    External,
    /// Complete CPU composition followed by the existing static atlas upload.
    Cpu,
    /// Complete offscreen composition from immutable growing source sheets.
    Gpu,
}

/// Identifies decoded experiment input without exposing its placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AtlasAsset(EntryKey);

/// Painter-ordered input shared by the control and dynamic atlas fixtures.
pub enum AtlasDraw<'a> {
    /// Existing baked text.
    Text {
        /// Bundle-local font index.
        font: u32,
        /// Baseline origin in drawable pixels.
        origin: DrawPoint,
        /// Content with the current baked UTF-8 fallback policy.
        text: &'a str,
        /// Straight RGBA tint.
        rgba: u32,
    },
    /// Registered image or rasterized glyph bitmap.
    Asset {
        /// Logical decoded source reused by both implementations.
        asset: AtlasAsset,
        /// Full destination, clipped against the drawable.
        rect: Rect,
        /// Straight RGBA tint.
        rgba: u32,
    },
}

/// Counters emitted by the fixture along with end-to-end times.
#[derive(Clone, Copy, Debug, Default)]
pub struct AtlasCounters {
    /// Complete prepared main images.
    pub compositions: usize,
    /// Source rasterizations, independent of main-atlas admissions.
    pub rasterizations: usize,
    /// Prepared texture bytes from CPU and source-sheet uploads.
    pub uploaded_bytes: usize,
    /// Offscreen copy batches, including the baked source.
    pub offscreen_batches: usize,
    /// Candidate requests rejected by the source-sheet size or memory policy.
    pub source_pressure: usize,
    /// Frames falling back after composition returned Busy.
    pub backpressure: usize,
    /// Visible fallback quads recorded, including any rejected window frames.
    pub misses: usize,
    /// Ordered window batches, each a draw for the fixture's small geometry.
    pub screen_batches: usize,
}

/// Test-only driver of real GFX recording and native window submission.
pub struct AtlasProbe {
    /// Ordinary compositor and its immutable installed atlas.
    compositor: GfxCompositorObject,
    /// Retained bitmap pixels shared by reference and experiment.
    sources: Sources,
    /// Current main placements and usage.
    resident: Residency,
    /// CPU bake materialized only on the CPU atlas path.
    bake: Option<Bitmap>,
    /// Separate same-device image target for the GPU path.
    offscreen: Option<Offscreen>,
    /// Existing window image factory used by external controls.
    textures: ComPtr<ITextureFactoryAbi>,
    /// Standalone control textures are retained across all fitting draws.
    external: BTreeMap<EntryKey, ComPtr<ITextureAbi>>,
    /// Fixture-selected composition.
    path: AtlasPath,
    /// Cumulative experiment evidence.
    counters: AtlasCounters,
}

impl AtlasProbe {
    /// Binds real Platform resources, leaving the ordinary bake current until first admission.
    pub fn new(
        assets: ComRef<'_, IAssetBundleAbi>,
        host: ComRef<'_, IRenderHostAbi>,
        surface: ComRef<'_, IRenderSurfaceAbi>,
        textures: ComPtr<ITextureFactoryAbi>,
        size: Size,
        path: AtlasPath,
    ) -> Result<Self, RenderError> {
        let mut compositor = GfxCompositorObject::new(assets)?;
        let result = compositor.bind_render_host_result(host, surface)?;
        check_outcome(&result, "bind atlas fixture")?;
        let resident = Residency::new(size, compositor.resources.tables.size)?;
        let offscreen = if path == AtlasPath::Gpu {
            Some(Offscreen::new(assets, host, size)?)
        } else {
            None
        };
        Ok(Self {
            compositor,
            sources: Sources::default(),
            resident,
            bake: None,
            offscreen,
            textures,
            external: BTreeMap::new(),
            path,
            counters: AtlasCounters::default(),
        })
    }

    /// Stores one immutable RGBA icon for normal draws.
    pub fn icon(&mut self, size: Size, rgba: Vec<u8>) -> Result<AtlasAsset, NcStatus> {
        self.sources.icon(size, rgba).map(AtlasAsset)
    }

    /// Parses a face independently of any GPU texture.
    pub fn face(&mut self, bytes: &[u8]) -> Result<u32, NcStatus> {
        self.sources.face(bytes)
    }

    /// Resolves a glyph and retains its ink for this explicit fixture request.
    pub fn glyph(&mut self, face: u32, px: u16, scalar: char) -> Result<(Option<AtlasAsset>, f32), NcStatus> {
        let measured = self.sources.glyph(face, px, scalar)?;
        self.sources.retain_glyph(&measured)?;
        Ok((measured.key.map(AtlasAsset), measured.metrics.advance_width))
    }

    /// Returns source dimensions for constructing the same-scene reference geometry.
    pub fn size(&self, asset: AtlasAsset) -> Result<Size, NcStatus> {
        Ok(self.sources.get(asset.0)?.size)
    }

    /// Returns the current counters without exposing GPU owners.
    pub fn counters(&self) -> AtlasCounters {
        AtlasCounters {
            rasterizations: self.sources.rasterizations,
            ..self.counters
        }
    }

    /// Plans complete visible demand, paints in order, then atomically selects the prepared page.
    pub fn render(&mut self, renderer: ComRef<'_, IRendererAbi>, size: Size, clear: u32, draws: &[AtlasDraw<'_>]) -> Result<(), RenderError> {
        rgba_bytes(size)?;
        let bounds = Rect {
            x: 0,
            y: 0,
            width: size.width,
            height: size.height,
        };
        let mut distinct = BTreeSet::new();
        let mut wanted = Vec::new();
        let mut source_blocked = false;
        for draw in draws {
            if let AtlasDraw::Asset { asset, rect, rgba } = draw {
                if rect.width < 0 || rect.height < 0 {
                    return Err(NC_E_INVALID_ARG.into());
                }
                let source = self.sources.get(asset.0)?;
                if rgba.to_le_bytes()[3] != 0 && intersection(*rect, bounds).is_some() && distinct.insert(asset.0) {
                    let resident = self.resident.current.as_ref().is_some_and(|layout| layout.rects.contains_key(&asset.0));
                    if self.path == AtlasPath::Gpu && !resident && !Offscreen::fits_source(source.size) {
                        source_blocked = true;
                        continue;
                    }
                    wanted.push(asset.0);
                }
            }
        }
        self.counters.source_pressure += usize::from(source_blocked);

        let mut draft = None;
        let mut replacement = None;
        if self.path == AtlasPath::External {
            for &key in &wanted {
                if self.external.contains_key(&key) {
                    continue;
                }
                let source = self.sources.get(key)?;
                let bytes = source.rgba()?;
                let byte_len = bytes.len();
                let image = self.textures.create_texture(source.size, initial_bytes(bytes).borrow()?)?;
                self.external.insert(key, image);
                self.counters.uploaded_bytes += byte_len;
            }
        } else if let Some(layout) = self.resident.plan(&self.sources, &wanted)? {
            match self.prepare(layout, &wanted) {
                Ok(Some((layout, buffer))) => {
                    replacement = Some(buffer);
                    draft = Some(layout);
                }
                Ok(None) => {}
                Err(error) if error.status == RENDER_E_BUSY => self.counters.backpressure += 1,
                Err(error) => return Err(error),
            }
        }
        let layout = draft.as_ref().or(self.resident.current.as_ref());
        let bake_size = self.compositor.resources.tables.size;
        self.compositor.begin(size, clear)?;
        let recorded = (|| -> Result<(), NcStatus> {
            for draw in draws {
                match draw {
                    AtlasDraw::Text { font, origin, text, rgba } => {
                        let first = self.compositor.storage.vertices.borrow().len();
                        self.compositor
                            .text(bounds, *font, *origin, *rgba, NcCopyFromBufferOffset::new(0, text.as_bytes()))?;
                        if let Some(layout) = layout {
                            let bake = content(layout.bake.ok_or(NC_E_INVALID_ARG)?);
                            for v in &mut self.compositor.storage.vertices.borrow_mut()[first..] {
                                v.u = (bake.x as f32 + v.u * bake_size.width as f32) / layout.size.width as f32;
                                v.v = (bake.y as f32 + v.v * bake_size.height as f32) / layout.size.height as f32;
                            }
                        }
                    }
                    AtlasDraw::Asset { asset, rect, rgba } => {
                        if rgba.to_le_bytes()[3] == 0 || intersection(*rect, bounds).is_none() {
                            continue;
                        }
                        if self.path == AtlasPath::External {
                            let image = self.external.get(&asset.0).ok_or(NC_E_NOT_FOUND)?;
                            self.compositor.texture(bounds, *rect, TextureRegion::FULL, *rgba, image.as_com_ref())?;
                        } else {
                            let [u0, v0, u1, v1] =
                                if let Some((layout, rect)) = layout.and_then(|layout| layout.rects.get(&asset.0).map(|rect| (layout, *rect))) {
                                    uv(content(rect), layout.size)
                                } else {
                                    self.counters.misses += 1;
                                    let white = self.compositor.resources.white;
                                    let (x, y) = layout
                                        .and_then(|layout| layout.bake)
                                        .map(|rect| {
                                            let bake = content(rect);
                                            (bake.x, bake.y)
                                        })
                                        .unwrap_or((0, 0));
                                    let atlas_size = layout.map_or(bake_size, |layout| layout.size);
                                    let u = (x as f32 + white.x as f32 + 0.5) / atlas_size.width as f32;
                                    let v = (y as f32 + white.y as f32 + 0.5) / atlas_size.height as f32;
                                    [u, v, u, v]
                                };
                            if let Some(quad) = clipped_quad(*rect, u0, v0, u1, v1, *rgba, bounds) {
                                self.compositor.charge(0, 6)?;
                                self.compositor.append_atlas(&triangulate_quad(quad))?;
                            }
                        }
                    }
                }
            }
            Ok(())
        })();
        if let Err(error) = recorded {
            self.compositor.cancel()?;
            return Err(error.into());
        }
        let batches = self.compositor.storage.batches.borrow().len();
        let result = self.compositor.submit_frame(renderer, &mut replacement);
        if replacement.is_none() {
            if let Some(layout) = draft {
                self.resident.publish(layout);
            }
        }
        if result.is_ok() {
            self.resident.credit(&wanted);
            self.counters.screen_batches += batches;
        }
        result
    }

    /// Prepares both layout and texture, filtering pressure-blocked sources before lowering.
    fn prepare(&mut self, mut layout: Layout, wanted: &[EntryKey]) -> Result<Option<(Layout, ComBox<IGpuBufferAbi>)>, RenderError> {
        let graphics = self.compositor.graphics.as_ref().ok_or(NC_E_INVALID_ARG)?;
        graphics.maintain()?;
        if let Some(offscreen) = &mut self.offscreen {
            if !offscreen.prepare_sheets(&layout, &self.sources, &self.textures, &mut self.counters.uploaded_bytes)? {
                self.counters.source_pressure += 1;
                let available: Vec<_> = wanted.iter().copied().filter(|&key| offscreen.contains(key)).collect();
                let Some(available) = self.resident.plan(&self.sources, &available)? else {
                    return Ok(None);
                };
                layout = available;
            }
            let (image, draws) = offscreen.compose(&layout)?;
            self.counters.offscreen_batches += draws;
            let texture = graphics.candidate_image(image.as_com_ref())?;
            self.counters.compositions += 1;
            return Ok(Some((layout, texture)));
        }
        if self.bake.is_none() {
            let image = &self.compositor.resources.image;
            let size = image.size()?;
            let count = rgba_bytes(size)?;
            let mut pixels = NcOutputBuffer::new();
            image.pixels(pixels.output(0, count))?;
            if pixels.len() != count {
                return Err(NC_E_INVALID_ARG.into());
            }
            self.bake = Some(Bitmap {
                size,
                pixels: Pixels::Rgba(pixels.into_vec().into_boxed_slice()),
            });
        }
        let bytes = layout.compose(&self.sources, self.bake.as_ref())?;
        let count = bytes.len();
        let texture = graphics.candidate_rgba(layout.size, bytes)?;
        self.counters.uploaded_bytes += count;
        self.counters.compositions += 1;
        Ok(Some((layout, texture)))
    }
}
