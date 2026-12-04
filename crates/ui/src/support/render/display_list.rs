//
// Copyright 2022-Present (c) Raja Lehtihet & Wael El Oraiby
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice,
// this list of conditions and the following disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice,
// this list of conditions and the following disclaimer in the documentation
// and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors
// may be used to endorse or promote products derived from this software without
// specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
// AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
// IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
// ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE
// LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
// CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
// SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
// INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
// CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
// ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
// POSSIBILITY OF SUCH DAMAGE.
//
//! Owned render-operation and solid-geometry storage.
//!
//! Painter records through this internal operation interface and Renderer consumes it exactly once.

use super::{
    geometry::{SolidGeometry, SolidTriangle, SolidTriangleRange},
};
use crate::support::atlas::{FontId, IconId};
use crate::support::render::{Color, NinePatch};
use rs_math3d::{Color4b, Recti, Vec2f, Vec2i};

/// An owned sequence of rendering operations and their solid geometry.
///
/// Operations are intentionally opaque. Framework traversal owns the list lifecycle and reuses its
/// allocations between submitted frames.
#[derive(Default)]
pub struct DisplayList {
    /// Foreign primitive intake is charged before validation scans and retained geometry copies.
    input_budget: neocogi_platform_contracts::render::abi::FrameBudget,
    /// Bounds retained commands, copied bytes, and tessellation for every producer, including chrome.
    retained_budget: neocogi_platform_contracts::render::abi::FrameBudget,
    /// Operations in final painter order.
    pub ops: Vec<DrawOp>,
    /// Retained solid geometry and its reusable tessellation workspace.
    pub solid_geometry: SolidGeometry,
    /// Already expanded atlas geometry, shared by range-addressed operations in this frame.
    pub atlas_vertices: Vec<super::Vertex>,
    /// Concatenated UTF-8 runs retain one allocation across frames; each operation owns a byte range.
    pub text: String,
}

/// One recorded operation and its final screen-space clip.
pub struct DrawOp {
    /// Effective clip resolved when the operation was recorded.
    pub clip: Recti,
    /// Operation payload.
    pub kind: DrawKind,
}

/// Private rendering operation payload.
pub enum DrawKind {
    /// Reserved painter-order position; None means explicitly cancelled or not yet harvested.
    GpuView {
        /// Exclusive sealed block owned through the synchronous GFX submission.
        block: Option<neocogi_com_sdk::ComBox<neocogi_platform_contracts::render::abi::IRenderViewBlockAbi>>,
    },
    /// Atlas geometry already expanded by a COM widget's private UI algorithms.
    AtlasTriangles {
        /// Complete triples in this display list's screen-space atlas buffer.
        vertices: core::ops::Range<usize>,
    },
    /// Owned external image used by the COM renderer path.
    ComTexture {
        /// Resource retains its renderer/device until submission and GPU destruction finish.
        texture: neocogi_com_sdk::ComPtr<neocogi_ui::abi::core::ITextureAbi>,
        /// Destination in screen coordinates.
        rect: Recti,
        /// Normalized source region, retained through repeated clipping.
        source: neocogi_ui::abi::core::TextureRegion,
        /// Multiplicative tint.
        color: Color,
    },
    /// Draws one semantic three-by-three patch.
    NinePatch {
        /// Complete destination rectangle in screen space.
        rect: Recti,
        /// Typed cells and destination slice insets retained for renderer expansion.
        patch: NinePatch,
    },
    /// Draws one UTF-8 string through an atlas font and its missing-character fallback.
    Text {
        /// Font used for the text run.
        font: FontId,
        /// Text origin in screen space.
        pos: Vec2i,
        /// Text color.
        color: Color,
        /// UTF-8 byte range in this display list's owned text buffer.
        text: core::ops::Range<usize>,
    },
    /// Draws one atlas icon.
    Icon {
        /// Atlas icon identifier.
        id: IconId,
        /// Destination rectangle in screen space.
        rect: Recti,
        /// Icon tint.
        color: Color,
    },
    /// Draws one contiguous range of solid triangles.
    SolidTriangles {
        /// Validated range inside [`DisplayList::solid_geometry`].
        triangles: SolidTriangleRange,
    },
}

impl DisplayList {
    /// Reports whether a rejected or completed frame retains any operations.
    #[cfg(feature = "test-support")]
    pub fn is_empty(&self) -> bool {
        self.ops.is_empty() && self.solid_geometry.is_empty() && self.atlas_vertices.is_empty() && self.text.is_empty()
    }
    /// Creates an empty display list.
    pub const fn new() -> Self {
        Self {
            input_budget: neocogi_platform_contracts::render::abi::FrameBudget::new(),
            retained_budget: neocogi_platform_contracts::render::abi::FrameBudget::new(),
            ops: Vec::new(),
            solid_geometry: SolidGeometry::new(),
            atlas_vertices: Vec::new(),
            text: String::new(),
        }
    }

    /// Removes every recorded operation and triangle while retaining allocated storage for reuse.
    pub fn clear(&mut self) {
        self.input_budget = neocogi_platform_contracts::render::abi::FrameBudget::new();
        self.retained_budget = neocogi_platform_contracts::render::abi::FrameBudget::new();
        self.ops.clear();
        self.solid_geometry.clear();
        self.atlas_vertices.clear();
        self.text.clear();
    }

    /// Charges one COM drawing operation before its input is scanned, copied, or expanded.
    /// The budget belongs to the frame, so moving the list between widget scopes cannot reset it.
    pub fn reserve_draw(&mut self, bytes: usize, work: usize) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.input_budget.charge(bytes, work)
    }

    /// Bounds both retained point storage and worst-case ear-clipping work before tessellation.
    pub fn reserve_polygon(&mut self, points: usize) -> Result<(), neocogi_com_sdk::NcStatus> {
        if points > neocogi_platform_contracts::render::abi::MAX_POLYGON_POINTS {
            return Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE);
        }
        self.reserve_draw(points * core::mem::size_of::<neocogi_ui::abi::core::PaintPoint>(), points * points)
    }

    /// Reserves before any retained allocation; foreign intake remains an independent boundary.
    fn reserve_retained(&mut self, bytes: usize, work: usize) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.retained_budget.charge(bytes.saturating_add(core::mem::size_of::<DrawOp>()), work)
    }

    /// Bounds polygon scanning, scratch storage, output triangles, and quadratic triangulation work.
    fn reserve_retained_polygon(&mut self, points: usize) -> Result<(), neocogi_com_sdk::NcStatus> {
        if points > neocogi_platform_contracts::render::abi::MAX_POLYGON_POINTS {
            return Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE);
        }
        // Simplification appends behind the copied boundary, so reserve/charge both fixed spans.
        let bytes = points * (core::mem::size_of::<SolidTriangle>() + 2 * core::mem::size_of::<neocogi_ui::geometry::WidePoint>());
        self.reserve_retained(bytes, points * points)
    }

    /// Reserves order before a client records any commands, including before later ordinary paint.
    pub fn reserve_gpu_view(&mut self, clip: Recti) -> Result<usize, neocogi_com_sdk::NcStatus> {
        self.reserve_retained(0, 0)?;
        self.ops.try_reserve(1).map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_MEMORY)?;
        let slot = self.ops.len();
        self.push(clip, DrawKind::GpuView { block: None });
        Ok(slot)
    }

    /// Fills only a previously reserved position; no operation can reorder or replace it.
    pub fn complete_gpu_view(
        &mut self,
        slot: usize,
        block: neocogi_com_sdk::ComBox<neocogi_platform_contracts::render::abi::IRenderViewBlockAbi>,
    ) -> Result<(), neocogi_com_sdk::NcStatus> {
        match self.ops.get_mut(slot).map(|operation| &mut operation.kind) {
            Some(DrawKind::GpuView { block: output @ None }) => {
                *output = Some(block);
                Ok(())
            }
            _ => Err(neocogi_com_sdk::NC_E_INVALID_ARG),
        }
    }

    /// Retains a complete atlas batch in painter order for final viewport clipping.
    pub fn push_atlas_triangles(&mut self, clip: Recti, origin: Vec2i, vertices: &[neocogi_ui::abi::core::RenderVertex]) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reserve_retained(core::mem::size_of_val(vertices), vertices.len())?;
        if !vertices.len().is_multiple_of(3) {
            return Err(neocogi_com_sdk::NC_E_INVALID_ARG);
        }
        for vertex in vertices {
            if !vertex.has_normalized_uv() {
                return Err(neocogi_com_sdk::NC_E_INVALID_ARG);
            }
            translated_position(Vec2f::new(vertex.x, vertex.y), origin)?;
        }
        let first = self.atlas_vertices.len();
        // Translate directly into retained storage, with no intermediate per-operation vector.
        for vertex in vertices {
            let [r, g, b, a] = vertex.rgba.to_le_bytes();
            self.atlas_vertices.push(super::Vertex::new(
                translated_position(Vec2f::new(vertex.x, vertex.y), origin)?,
                Vec2f::new(vertex.u, vertex.v),
                rs_math3d::color4b(r, g, b, a),
            ));
        }
        self.push(
            clip,
            DrawKind::AtlasTriangles {
                vertices: first..self.atlas_vertices.len(),
            },
        );
        Ok(())
    }

    /// Charges a complete colored batch before conversion, avoiding partially accepted batches.
    pub fn push_colored_triangles(
        &mut self,
        clip: Recti,
        origin: Vec2i,
        vertices: &[neocogi_ui::abi::core::ColoredVertex],
    ) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reserve_retained(core::mem::size_of_val(vertices), vertices.len())?;
        let (triangles, []) = vertices.as_chunks::<3>() else {
            return Err(neocogi_com_sdk::NC_E_INVALID_ARG);
        };
        let start = self.solid_geometry.triangles().len();
        let needs_operation = self.adjacent_solid_range(clip, start).is_none();
        let range = self.solid_geometry.append_colored_triangles(triangles, origin, || {
            if needs_operation {
                self.ops.try_reserve(1).map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_MEMORY)?;
            }
            Ok(())
        })?;
        if let Some(range) = range {
            self.push_solid_range(clip, range);
        }
        Ok(())
    }

    /// Retains an image in source order; final clipping remains centralized in the executor.
    pub fn push_com_texture(
        &mut self,
        clip: Recti,
        rect: Recti,
        source: neocogi_ui::abi::core::TextureRegion,
        color: Color,
        texture: neocogi_com_sdk::ComPtr<neocogi_ui::abi::core::ITextureAbi>,
    ) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reserve_retained(0, 4)?;
        self.push(clip, DrawKind::ComTexture { texture, rect, source, color });
        Ok(())
    }

    /// Appends one semantic three-by-three patch operation.
    pub fn push_nine_patch(&mut self, clip: Recti, rect: Recti, patch: NinePatch) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reserve_retained(0, 54)?;
        // Retain the compact patch value instead of expanding up to nine operations while the
        // display list is recorded. Renderer execution remains the sole clipping and tessellation
        // boundary for every concrete patch cell.
        self.push(clip, DrawKind::NinePatch { rect, patch });
        Ok(())
    }

    /// Appends one owned text operation.
    pub fn push_text(&mut self, clip: Recti, font: FontId, pos: Vec2i, color: Color, text: &str) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reserve_retained(text.len(), text.len())?;
        let first = self.text.len();
        self.text.push_str(text);
        self.push(
            clip,
            DrawKind::Text {
                font,
                pos,
                color,
                text: first..self.text.len(),
            },
        );
        Ok(())
    }

    /// Appends one atlas icon operation.
    pub fn push_icon(&mut self, clip: Recti, id: IconId, rect: Recti, color: Color) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reserve_retained(0, 6)?;
        self.push(clip, DrawKind::Icon { id, rect, color });
        Ok(())
    }

    /// Appends strongly typed solid triangles and records their valid contiguous range.
    pub fn push_solid_triangles(&mut self, clip: Recti, triangles: &[SolidTriangle]) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reserve_retained(core::mem::size_of_val(triangles), triangles.len().saturating_mul(3))?;
        if let Some(range) = self.solid_geometry.append_triangles(triangles, Vec2i::new(0, 0))? {
            self.push_solid_range(clip, range);
        }
        Ok(())
    }

    /// Tessellates and records one translated thick line.
    pub fn push_line(&mut self, clip: Recti, from: Vec2f, to: Vec2f, width: f32, color: Color4b, offset: Vec2i) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reserve_retained(2 * core::mem::size_of::<SolidTriangle>(), 6)?;
        if let Some(range) = self.solid_geometry.append_line(from, to, width, color, offset)? {
            self.push_solid_range(clip, range);
        }
        Ok(())
    }

    /// Tessellates and records one translated simple polygon.
    pub fn push_polygon(&mut self, clip: Recti, points: &[Vec2f], color: Color4b, offset: Vec2i) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reserve_retained_polygon(points.len())?;
        if let Some(range) = self.solid_geometry.append_polygon(points, color, offset)? {
            self.push_solid_range(clip, range);
        }
        Ok(())
    }

    /// Copies validated integer pixels directly into the one fixed-point polygon workspace.
    pub fn push_integer_polygon(&mut self, clip: Recti, points: &[neocogi_ui::Point], color: Color4b, offset: Vec2i) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reserve_retained_polygon(points.len())?;
        let points = points.iter().map(|point| Vec2f::new(point.x as f32, point.y as f32));
        if let Some(range) = self.solid_geometry.append_polygon_points(points, color, offset)? {
            self.push_solid_range(clip, range);
        }
        Ok(())
    }

    /// Converts copied COM polygon points directly into the reusable tessellation workspace.
    pub fn push_contract_polygon(
        &mut self,
        clip: Recti,
        points: &[neocogi_ui::abi::core::PaintPoint],
        color: Color4b,
        offset: Vec2i,
    ) -> Result<(), neocogi_com_sdk::NcStatus> {
        self.reserve_retained_polygon(points.len())?;
        let points = points.iter().map(|point| Vec2f::new(point.x, point.y));
        if let Some(range) = self.solid_geometry.append_polygon_points(points, color, offset)? {
            self.push_solid_range(clip, range);
        }
        Ok(())
    }

    /// Finds the previous solid range that can own the next triangle tail without a new command.
    fn adjacent_solid_range(&mut self, clip: Recti, start: usize) -> Option<&mut SolidTriangleRange> {
        match self.ops.last_mut()? {
            DrawOp {
                clip: previous_clip,
                kind: DrawKind::SolidTriangles { triangles },
            } if same_rect(*previous_clip, clip) && triangles.as_range().end == start => Some(triangles),
            _ => None,
        }
    }

    /// Associates one newly appended geometry range with operation ordering and clipping.
    fn push_solid_range(&mut self, clip: Recti, range: SolidTriangleRange) {
        if let Some(previous) = self.adjacent_solid_range(clip, range.as_range().start) {
            previous.extend(&range);
        } else {
            self.push(clip, DrawKind::SolidTriangles { triangles: range });
        }
    }

    /// Appends an opaque payload with its effective clip.
    fn push(&mut self, clip: Recti, kind: DrawKind) {
        self.ops.push(DrawOp { clip, kind });
    }

    /// Returns semantic patch destinations, clips, and payloads for UI recording assertions.
    #[cfg(feature = "test-support")]
    pub fn debug_nine_patches(&self) -> Vec<(Recti, Recti, NinePatch)> {
        // Tests may inspect what UI records, but they must not reproduce GFX expansion. Final cell
        // geometry is asserted through production compositor-stream tests at the owning boundary.
        self.ops
            .iter()
            .filter_map(|operation| match operation.kind {
                DrawKind::NinePatch { rect, patch } => Some((rect, operation.clip, patch)),
                _ => None,
            })
            .collect()
    }

    /// Returns the number of opaque operations for performance assertions.
    #[cfg(feature = "test-support")]
    pub fn debug_operation_count(&self) -> usize {
        self.ops.len()
    }
}

/// Converts fractional UI input and applies the integer origin using one checked fixed kernel.
fn translated_position(point: Vec2f, origin: Vec2i) -> Result<Vec2f, neocogi_com_sdk::NcStatus> {
    use neocogi_ui::geometry::{self, WidePoint, wide_integer};
    use rs_math3d::Vector;
    let point = geometry::wide_fractional_point(point)?;
    let origin = WidePoint::new(wide_integer(origin.x), wide_integer(origin.y));
    geometry::render_point(WidePoint::checked_add_vv(&point, &origin).map_err(geometry::status)?)
}

/// Compares rectangle components without requiring an equality implementation from `rs-math3d`.
fn same_rect(left: Recti, right: Recti) -> bool {
    (left.x, left.y, left.width, left.height) == (right.x, right.y, right.width, right.height)
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::support::test_support::test_atlas;
    use crate::support::color;
    use rs_math3d::color4b;

    fn triangle_at(offset: f32) -> SolidTriangle {
        SolidTriangle::new(
            [Vec2f::new(offset, 0.0), Vec2f::new(offset + 1.0, 0.0), Vec2f::new(offset, 1.0)],
            color4b(255, 0, 0, 255),
        )
    }

    fn rect_tuple(rect: Recti) -> (i32, i32, i32, i32) {
        (rect.x, rect.y, rect.width, rect.height)
    }

    #[test]
    fn every_semantic_operation_owns_its_effective_clip() {
        // Resource operations carry stable typed identities. The display-list test does not
        // execute them, but using real identities keeps its setup identical to the production
        // recording path and prevents typeless placeholder IDs from returning.
        let atlas = test_atlas();
        let font = atlas.font_id("body").unwrap();
        let icon = atlas.white_icon();
        let mut list = DisplayList::new();
        let clips = [
            Recti::new(1, 2, 30, 40),
            Recti::new(2, 3, 29, 39),
            Recti::new(3, 4, 28, 38),
            Recti::new(4, 5, 27, 37),
        ];

        list.push_nine_patch(clips[0], Recti::new(0, 0, 2, 2), NinePatch::solid(color(1, 2, 3, 4)))
            .unwrap();
        list.push_text(clips[1], font, Vec2i::new(4, 5), color(5, 6, 7, 8), "text").unwrap();
        list.push_icon(clips[2], icon, Recti::new(6, 7, 8, 9), color(9, 10, 11, 12)).unwrap();
        list.push_com_texture(
            clips[3],
            Recti::new(10, 11, 12, 13),
            neocogi_ui::abi::core::TextureRegion { u0: 0., v0: 0., u1: 1., v1: 1. },
            color(13, 14, 15, 16),
            crate::support::test_support::test_image(12, 13).into_interface(),
        )
        .unwrap();

        assert_eq!(list.ops.len(), clips.len());
        for (operation, expected) in list.ops.iter().zip(clips) {
            assert_eq!(rect_tuple(operation.clip), rect_tuple(expected));
        }
        assert!(matches!(list.ops[0].kind, DrawKind::NinePatch { .. }));
        assert!(matches!(list.ops[1].kind, DrawKind::Text { .. }));
        assert!(matches!(list.ops[2].kind, DrawKind::Icon { .. }));
        assert!(matches!(list.ops[3].kind, DrawKind::ComTexture { .. }));
    }

    #[test]
    fn clear_retains_operation_and_triangle_allocations() {
        let mut list = DisplayList::new();
        let clip = Recti::new(0, 0, 100, 100);
        for offset in 0..32 {
            list.push_nine_patch(clip, Recti::new(offset, offset, 1, 1), NinePatch::solid(color(255, 255, 255, 255)))
                .unwrap();
        }
        list.push_solid_triangles(clip, &[triangle_at(0.0)]).unwrap();
        list.solid_geometry.reserve_polygon_capacity(32);

        let operation_capacity = list.ops.capacity();
        let triangle_capacity = list.solid_geometry.triangle_capacity();
        let polygon_capacity = list.solid_geometry.polygon_capacity();
        assert!(operation_capacity > 0);
        assert!(triangle_capacity > 0);
        assert!(polygon_capacity > 0);

        list.clear();

        assert!(list.is_empty());
        assert_eq!(list.ops.capacity(), operation_capacity);
        assert_eq!(list.solid_geometry.triangle_capacity(), triangle_capacity);
        assert_eq!(list.solid_geometry.polygon_capacity(), polygon_capacity);
    }

    #[test]
    fn adjacent_solid_triangle_ranges_merge_when_clips_match() {
        let mut list = DisplayList::new();
        let clip = Recti::new(0, 0, 100, 100);

        list.push_solid_triangles(clip, &[triangle_at(0.0)]).unwrap();
        list.push_solid_triangles(clip, &[triangle_at(10.0)]).unwrap();

        assert_eq!(list.ops.len(), 1);
        assert_eq!(list.solid_geometry.triangles().len(), 2);
        let DrawKind::SolidTriangles { triangles } = &list.ops[0].kind else {
            panic!("expected a solid-triangle operation");
        };
        assert_eq!(triangles.as_range(), 0..2);
    }

    #[test]
    fn solid_triangle_ranges_do_not_merge_across_clip_or_operation_barriers() {
        let mut list = DisplayList::new();
        let first_clip = Recti::new(0, 0, 100, 100);
        let second_clip = Recti::new(1, 1, 99, 99);

        list.push_solid_triangles(first_clip, &[triangle_at(0.0)]).unwrap();
        list.push_solid_triangles(second_clip, &[triangle_at(10.0)]).unwrap();
        list.push_nine_patch(first_clip, Recti::new(0, 0, 1, 1), NinePatch::solid(color(255, 255, 255, 255)))
            .unwrap();
        list.push_solid_triangles(second_clip, &[triangle_at(20.0)]).unwrap();

        assert_eq!(list.ops.len(), 4);
        assert_eq!(list.solid_geometry.triangles().len(), 3);

        let ranges = list
            .ops
            .iter()
            .filter_map(|operation| match &operation.kind {
                DrawKind::SolidTriangles { triangles } => Some(triangles.as_range()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(ranges, vec![0..1, 1..2, 2..3]);
    }

    #[test]
    fn solid_triangle_storage_preserves_complete_triplets() {
        let mut list = DisplayList::new();
        let clip = Recti::new(0, 0, 100, 100);
        let triangle = triangle_at(0.0);

        list.push_solid_triangles(clip, &[triangle]).unwrap();

        assert_eq!(list.solid_geometry.triangles().len(), 1);
        assert_eq!(list.solid_geometry.triangles()[0].vertices().len(), 3);
    }

    #[test]
    fn empty_solid_geometry_does_not_create_an_operation() {
        let mut list = DisplayList::new();
        list.push_solid_triangles(Recti::new(0, 0, 100, 100), &[]).unwrap();
        assert!(list.is_empty());
    }

    /// Internal producers share command limits even when no visible geometry is retained.
    #[test]
    fn internal_commands_are_bounded_and_clear_restores_capacity() {
        let mut list = DisplayList::new();
        let clip = Recti::new(0, 0, 20, 20);
        for _ in 0..neocogi_platform_contracts::render::abi::MAX_DRAW_COMMANDS {
            list.push_solid_triangles(clip, &[]).unwrap();
        }
        assert_eq!(
            list.push_nine_patch(clip, clip, NinePatch::solid(color(1, 2, 3, 255))),
            Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE)
        );
        assert!(list.is_empty());
        list.clear();
        list.push_nine_patch(clip, clip, NinePatch::solid(color(1, 2, 3, 255))).unwrap();
        assert_eq!(list.ops.len(), 1);
    }

    /// Oversized native text and polygon input fail before retaining bytes or tessellation scratch.
    #[test]
    fn native_inputs_are_rejected_before_allocation_and_smaller_work_can_retry() {
        let mut list = DisplayList::new();
        let clip = Recti::new(0, 0, 20, 20);
        let atlas = test_atlas();
        let font = atlas.font_id("body").unwrap();
        let oversized = "x".repeat(neocogi_platform_contracts::render::abi::MAX_DRAW_WORK + 1);
        assert_eq!(
            list.push_text(clip, font, Vec2i::default(), color(1, 2, 3, 255), &oversized),
            Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE)
        );
        let points = vec![Vec2f::new(f32::NAN, 0.0); neocogi_platform_contracts::render::abi::MAX_POLYGON_POINTS + 1];
        assert_eq!(
            list.push_polygon(clip, &points, color4b(1, 2, 3, 255), Vec2i::default()),
            Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE)
        );
        assert_eq!(list.text.capacity(), 0);
        assert_eq!(list.solid_geometry.polygon_capacity(), 0);
        assert_eq!(list.solid_geometry.triangle_capacity(), 0);
        assert!(list.is_empty());
        list.push_text(clip, font, Vec2i::default(), color(1, 2, 3, 255), "retry").unwrap();
        assert_eq!(list.text, "retry");
    }

    /// Both an invalid first position and a translated failure at the tail leave growth unattempted.
    #[test]
    fn rejected_colored_triangles_leave_cold_and_growing_arenas_unchanged() {
        use crate::test_allocator::AllocationMeasurement;
        use neocogi_com_sdk::NC_E_OUT_OF_RANGE;
        use neocogi_ui::abi::core::ColoredVertex;

        let mut list = DisplayList::new();
        let clip = Recti::new(0, 0, 20, 20);
        let origin = Vec2i::new(0, 0);
        let triangle = [
            ColoredVertex { x: 0.0, y: 0.0, rgba: 0x01020304 },
            ColoredVertex { x: 2.0, y: 0.0, rgba: 0x05060708 },
            ColoredVertex { x: 0.0, y: 2.0, rgba: 0x090a0b0c },
        ];
        let mut vertices = triangle.repeat(8192);
        vertices[0].x = 131_073.0;
        let measurement = AllocationMeasurement::begin();
        let result = list.push_colored_triangles(clip, origin, &vertices);
        assert_eq!(measurement.finish().events, 0);
        assert_eq!(result, Err(NC_E_OUT_OF_RANGE));
        assert!(list.is_empty());
        assert_eq!(list.ops.capacity(), 0);
        assert_eq!(list.solid_geometry.triangle_capacity(), 0);
        list.clear();
        assert_eq!(list.ops.capacity(), 0);
        assert_eq!(list.solid_geometry.triangle_capacity(), 0);

        list.push_colored_triangles(clip, origin, &triangle).unwrap();
        let triangle_capacity = list.solid_geometry.triangle_capacity();
        let op_capacity = list.ops.capacity();
        assert!(vertices.len() / 3 + 1 > triangle_capacity);
        vertices[0] = triangle[0];
        // The original coordinate is legal, but the origin takes it beyond the drawable domain.
        vertices.last_mut().unwrap().x = 131_072.0;
        let measurement = AllocationMeasurement::begin();
        let result = list.push_colored_triangles(Recti::default(), Vec2i::new(1, 0), &vertices);
        assert_eq!(measurement.finish().events, 0);
        assert_eq!(result, Err(NC_E_OUT_OF_RANGE));
        assert_eq!(list.ops.capacity(), op_capacity);
        assert_eq!(list.solid_geometry.triangle_capacity(), triangle_capacity);
        assert_eq!(list.ops.len(), 1);
        assert_eq!(list.solid_geometry.triangles().len(), 1);
        assert!(matches!(&list.ops[0].kind, DrawKind::SolidTriangles { triangles } if triangles.as_range() == (0..1)));

        list.clear();
        *vertices.last_mut().unwrap() = triangle[2];
        list.push_colored_triangles(clip, origin, &vertices).unwrap();
        assert_eq!(list.solid_geometry.triangles().len(), 8192);
    }

    /// A batch that fits the triangle arena can still require a new command. Validate it before
    /// allowing the full command vector to grow and roll back a valid triangle before a bad tail.
    #[test]
    fn rejected_colored_triangles_leave_full_command_vector_unchanged() {
        use crate::test_allocator::AllocationMeasurement;
        use neocogi_ui::abi::core::ColoredVertex;

        let mut list = DisplayList::new();
        let clip = Recti::new(0, 0, 20, 20);
        let origin = Vec2i::new(0, 0);
        let point = ColoredVertex { x: 1.0, y: 2.0, rgba: 0x01020304 };
        list.solid_geometry.reserve_triangles(3);
        list.push_colored_triangles(clip, origin, &[point; 3]).unwrap();
        while list.ops.len() < list.ops.capacity() {
            list.push_nine_patch(clip, clip, NinePatch::solid(color(1, 2, 3, 255))).unwrap();
        }

        let op_capacity = list.ops.capacity();
        let triangle_capacity = list.solid_geometry.triangle_capacity();
        let mut invalid = [point; 6];
        invalid[5].x = f32::NAN;
        let measurement = AllocationMeasurement::begin();
        let result = list.push_colored_triangles(Recti::new(1, 1, 18, 18), origin, &invalid);
        assert_eq!(measurement.finish().events, 0);
        assert_eq!(result, Err(neocogi_com_sdk::NC_E_INVALID_ARG));
        assert_eq!(list.ops.len(), op_capacity);
        assert_eq!(list.ops.capacity(), op_capacity);
        assert_eq!(list.solid_geometry.triangle_capacity(), triangle_capacity);
        assert_eq!(list.solid_geometry.triangles().len(), 1);
        assert!(matches!(&list.ops[0].kind, DrawKind::SolidTriangles { triangles } if triangles.as_range() == (0..1)));
    }

    /// Warmed colored-triangle recording reuses retained capacity without temporary heap allocations,
    /// supports virtual origins beyond 131,072 pixels, and rolls back atomically on an invalid tail vertex.
    #[test]
    fn warmed_colored_triangles_avoid_allocations_preserve_wide_origins_and_roll_back_on_error() {
        use neocogi_ui::abi::core::ColoredVertex;

        let mut list = DisplayList::new();
        let clip = Recti::new(0, 0, 100, 100);
        let batch = [
            ColoredVertex { x: 1.0, y: 2.0, rgba: 0xFF00_00FF },
            ColoredVertex { x: 10.0, y: 2.0, rgba: 0xFF00_FF00 },
            ColoredVertex { x: 5.0, y: 12.0, rgba: 0xFFFF_0000 },
        ];
        // Warm the retained arena and command list once.
        list.push_colored_triangles(clip, Vec2i::new(0, 0), &batch).unwrap();
        list.clear();

        let measurement = crate::test_allocator::AllocationMeasurement::begin();
        for _ in 0..32 {
            list.push_colored_triangles(clip, Vec2i::new(0, 0), &batch).unwrap();
            list.clear();
        }
        let counts = measurement.finish();
        assert_eq!(counts.events, 0, "warmed colored-triangle recording must not allocate");
        assert_eq!(counts.deallocations, 0, "warmed colored-triangle recording must not deallocate");

        // Wide virtual origin beyond 131,072 pixels translates accurately into visible coordinates.
        let wide_origin = Vec2i::new(131_073, -135_000);
        let wide_batch = [
            ColoredVertex { x: -131_000.0, y: 131_000.0, rgba: 0x01020304 },
            ColoredVertex { x: -130_990.0, y: 131_000.0, rgba: 0x05060708 },
            ColoredVertex { x: -130_995.0, y: 131_015.0 + 1.5 / 64.0, rgba: 0x090a0b0c },
        ];
        list.push_colored_triangles(clip, wide_origin, &wide_batch).unwrap();
        assert_eq!(list.ops.len(), 1);
        assert_eq!(list.solid_geometry.triangles().len(), 1);
        let tri = list.solid_geometry.triangles()[0];
        assert_eq!((tri.vertices()[0].position.x, tri.vertices()[0].position.y), (73.0, -4000.0));
        assert_eq!((tri.vertices()[1].position.x, tri.vertices()[1].position.y), (83.0, -4000.0));
        assert_eq!((tri.vertices()[2].position.x, tri.vertices()[2].position.y), (78.0, -3985.0 + 2.0 / 64.0));
        let colors = tri.vertices().map(|vertex| {
            let color = vertex.color;
            u32::from_le_bytes([color.x, color.y, color.z, color.w])
        });
        assert_eq!(colors, [0x01020304, 0x05060708, 0x090a0b0c]);

        // An invalid last vertex must roll back the entire batch and leave prior geometry intact.
        let invalid_tail = [
            ColoredVertex { x: 0.0, y: 0.0, rgba: 0xFFFF_FFFF },
            ColoredVertex { x: 5.0, y: 0.0, rgba: 0xFFFF_FFFF },
            ColoredVertex { x: 5.0, y: 5.0, rgba: 0xFFFF_FFFF },
            ColoredVertex { x: 1.0, y: 1.0, rgba: 0xFFFF_FFFF },
            ColoredVertex { x: 2.0, y: 2.0, rgba: 0xFFFF_FFFF },
            ColoredVertex { x: f32::NAN, y: 3.0, rgba: 0xFFFF_FFFF },
        ];
        assert_eq!(
            list.push_colored_triangles(clip, Vec2i::new(0, 0), &invalid_tail),
            Err(neocogi_com_sdk::NC_E_INVALID_ARG)
        );
        assert_eq!(list.ops.len(), 1);
        assert_eq!(list.solid_geometry.triangles().len(), 1);
    }
}
