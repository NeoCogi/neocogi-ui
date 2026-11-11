//
// Copyright 2023-Present (c) Raja Lehtihet & Wael El Oraiby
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

use crate::nodes::math::RectExt;
use crate::nodes::{Constraints, Dimensioni, Recti, Skin, UiInputEvent, Vec2i, Widget};
use crate::nodes::ChildParticipation;
use crate::nodes::layout_client::ScopedLayout;
use neocogi_ui::abi::core::ContainerGeometry;
use neocogi_com::NcStatus;

/// Private statically dispatched algorithms for built-in COM containers.
/// Child ownership and traversal remain behind the same scoped service used by external plugins.
/// Algorithms propagate child failures immediately with `?`; parent geometry is published only
/// after success. Earlier child placements are derived state and are recomputed on retry.
pub trait ContainerWidget: Widget {
    /// Computes preferred content from indexed child measurements.
    fn measure(&self, ctx: &mut MeasureCtx<'_>, constraints: Constraints) -> Result<Dimensioni, NcStatus>;
    /// Authors child placements and one complete copied parent geometry result.
    fn place(&mut self, ctx: &mut ContainerLayoutCtx<'_>, rect: Recti) -> Result<(), NcStatus>;
    /// Filters an already selected event without changing router ownership.
    fn accepts_event(&self, _event: &UiInputEvent) -> bool {
        true
    }
}

/// Scoped measurement services borrowed by one concrete built-in algorithm.
pub struct MeasureCtx<'a> {
    /// Complete skin for this invocation's immutable resource revision.
    skin: &'a Skin,
    /// Atlas paired with that skin; no resource identity crosses an unchecked boundary.
    atlas: &'a crate::nodes::AtlasHandle,
    /// Expiring child geometry authority, never a borrowed production node collection.
    layout: ScopedLayout<'a>,
}
impl<'a> MeasureCtx<'a> {
    /// Binds the validated service for exactly this synchronous COM call.
    pub(crate) fn scoped(skin: &'a Skin, atlas: &'a crate::nodes::AtlasHandle, layout: ScopedLayout<'a>) -> Self {
        Self { skin, atlas, layout }
    }
    /// Copies the containing window context; descendants receive independent layout.
    pub fn window_context(&self) -> Result<neocogi_ui::abi::core::WindowLayoutContext, NcStatus> {
        self.layout.window_context()
    }
    /// Returns the skin installed for this call.
    pub fn skin(&self) -> &Skin {
        self.skin
    }
    /// Returns the exact atlas paired with the installed skin.
    pub fn atlas(&self) -> &crate::nodes::AtlasHandle {
        self.atlas
    }
    /// Returns cardinality validated before entering the algorithm.
    pub fn child_count(&self) -> usize {
        self.layout.child_count()
    }
    /// Measures one child under explicit finite or unbounded limits.
    pub fn measure_child(&mut self, index: usize, constraints: Constraints) -> Result<Dimensioni, NcStatus> {
        self.layout.measure(index, constraints)
    }
}

/// Scoped placement services and copied parent output for one built-in COM container.
pub struct ContainerLayoutCtx<'a> {
    /// Immutable appearance for this layout pass.
    skin: &'a Skin,
    /// Immutable resources used for intrinsic geometry.
    atlas: &'a crate::nodes::AtlasHandle,
    /// Assigned content rectangle limits the descendant viewport.
    content: Recti,
    /// No retained runtime node is borrowed by a production algorithm.
    layout: ScopedLayout<'a>,
    /// Published atomically only when all child operations succeeded.
    geometry: ContainerGeometry,
}
impl<'a> ContainerLayoutCtx<'a> {
    /// Initializes complete output for one validated scoped layout call.
    pub(crate) fn scoped(skin: &'a Skin, atlas: &'a crate::nodes::AtlasHandle, content: Recti, layout: ScopedLayout<'a>) -> Self {
        Self {
            skin,
            atlas,
            content,
            layout,
            geometry: ContainerGeometry::new(crate::nodes::boundary::copied_rect(content)),
        }
    }
    /// Copies complete parent geometry after the caller's placement algorithm succeeds.
    pub(crate) fn geometry(&self) -> ContainerGeometry {
        self.geometry
    }
    /// Copies the containing window context; descendants receive independent layout.
    pub fn window_context(&self) -> Result<neocogi_ui::abi::core::WindowLayoutContext, NcStatus> {
        self.layout.window_context()
    }
    /// Returns the skin used for measurement and placement in this invocation.
    pub fn skin(&self) -> &Skin {
        self.skin
    }
    /// Returns its paired immutable atlas.
    pub fn atlas(&self) -> &crate::nodes::AtlasHandle {
        self.atlas
    }
    /// Returns the direct child count validated before entering policy code.
    pub fn child_count(&self) -> usize {
        self.layout.child_count()
    }
    /// Measures without exposing retained geometry caches.
    pub fn measure_child(&mut self, index: usize, constraints: Constraints) -> Result<Dimensioni, NcStatus> {
        self.layout.measure(index, constraints)
    }
    /// Assigns one exact parent-owned child rectangle.
    pub fn layout_child(&mut self, index: usize, rect: Recti) -> Result<Dimensioni, NcStatus> {
        self.layout.place(index, rect)
    }
    /// Controls participation of the complete indexed child subtree.
    pub fn set_child_participation(&mut self, index: usize, participation: ChildParticipation) -> Result<(), NcStatus> {
        self.layout.set_participation(index, participation)
    }
    /// Invalidates a shared placement dependency even when allocation is unchanged.
    pub fn child_placement_changed(&mut self, index: usize) -> Result<(), NcStatus> {
        self.layout.invalidate_placement(index)
    }
    /// Replaces derived extent without modifying the descendant viewport.
    pub fn set_content_size(&mut self, size: Dimensioni) {
        self.geometry.content = neocogi_ui::abi::core::Size { width: size.width, height: size.height };
    }
    /// Narrows descendant clipping to the assigned content and copies its translation.
    pub fn set_children_viewport(&mut self, viewport: Recti, offset: Vec2i) {
        let viewport = viewport
            .positive_intersection(self.content)
            .unwrap_or_else(|| Recti::new(self.content.x, self.content.y, 0, 0));
        self.geometry.viewport = crate::nodes::boundary::copied_rect(viewport);
        self.geometry.offset_x = offset.x;
        self.geometry.offset_y = offset.y;
    }
    /// Selects whether visible descendant overflow enlarges the parent's logical extent.
    pub fn set_child_overflow_propagation(&mut self, propagate: bool) {
        self.geometry.propagate_overflow = propagate;
    }
}
