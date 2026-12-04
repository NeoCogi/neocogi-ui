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

//! Retained-tree measurement, allocation traversal, and child-content bounds.

use super::*;
use neocogi_com_sdk::NcStatus;
use crate::runtime::math::RectExt;

/// Geometry recursion contains no input router, runtime owner or borrowed tree.
/// Errors travel through ordinary results; this traversal owns no shared error state.
#[derive(Clone)]
pub(crate) struct LayoutTraversal {}

impl LayoutTraversal {
    /// Measures one already-borrowed node through the authoritative private node path.
    pub(crate) fn measure_node(
        &self,
        node: &mut Node,
        style: &Skin,
        atlas: &crate::runtime::AtlasHandle,
        constraints: Constraints,
    ) -> Result<Dimensioni, NcStatus> {
        // Node::measure is the only place that adds frame geometry; containers receive the same
        // content-only measurement contract whether reached here or through Children.
        node.measure(style, atlas, constraints)
    }

    /// Assigns one exact parent-owned rectangle through direct widget/container dispatch.
    pub(crate) fn layout_node_ref(&mut self, node: &mut Node, style: &Skin, atlas: &crate::runtime::AtlasHandle, rect: Recti) -> Result<Dimensioni, NcStatus> {
        let frame_role = node_frame_role(node);
        // Preserve the measure/layout phase contract while keeping the parent's rectangle
        // authoritative. Sizing relationships live in the parent container, never on Node.
        let (preferred_content, measurement_cached) =
            node.measure_content(style, atlas, Constraints::bounded(Dimensioni::new(rect.width, rect.height)))?;
        let outer = Recti::new(rect.x, rect.y, rect.width.max(0), rect.height.max(0));
        self.layout_node_outer_ref(node, style, frame_role, outer, preferred_content, measurement_cached)
    }

    /// Applies frame/content geometry and delegates layout for one resolved outer allocation.
    fn layout_node_outer_ref(
        &mut self,
        node: &mut Node,
        style: &Skin,
        frame_role: Option<crate::runtime::FrameRole>,
        outer: Recti,
        preferred_content: Dimensioni,
        measurement_cached: bool,
    ) -> Result<Dimensioni, NcStatus> {
        let previous = node.state.layout.allocation;
        let same_allocation = previous.x == outer.x && previous.y == outer.y && previous.width == outer.width && previous.height == outer.height;
        if measurement_cached && same_allocation && !node.state.layout_is_dirty() {
            return Ok(Dimensioni::new(outer.width, outer.height));
        }
        let insets = crate::runtime::ui_node::frame::frame_insets(frame_role, style);
        let content = crate::runtime::ui_node::frame::content_layout(Dimensioni::new(outer.width, outer.height), insets);
        let viewport = Recti::new(0, 0, content.width, content.height);
        node.set_layout(NodeLayout::from_parts(outer, content));

        if node.is_container() {
            let size = neocogi_ui::abi::core::Size { width: content.width, height: content.height };
            node.data.place(self, size, &mut node.state)?;

            // A provider can narrow its child viewport. The runtime owns the limit and
            // composes the frame origin only when traversing children.
            let layout = &mut node.state.layout;
            layout.children.clip = layout.children.clip.positive_intersection(viewport).unwrap_or_default();

            // Active and disabled children can contribute logical overflow even when clipped.
            // Hidden children retain their old allocation but do not contribute.
            if layout.propagate_child_overflow && let Some(children) = node.data.try_children()? {
                let overflow = child_overflow_size(&children);
                let size = &mut node.state.layout.content_size;
                size.width = size.width.max(overflow.width);
                size.height = size.height.max(overflow.height);
            }
        } else {
            node.state.layout.content_size = Dimensioni::new(
                content.width.max(preferred_content.width),
                content.height.max(preferred_content.height),
            );
        }
        node.state.validate_layout();
        Ok(Dimensioni::new(outer.width, outer.height))
    }
}

/// Projects a child's logical content end into its parent's space before narrowing.
/// An empty logical axis contributes only the child's assigned outer allocation.
fn child_content_end(origin: i32, allocation: i32, leading_inset: i32, content: i32) -> i64 {
    let extent = if content == 0 {
        i64::from(allocation)
    } else {
        i64::from(allocation).max(i64::from(leading_inset) + i64::from(content))
    };
    i64::from(origin) + extent
}

/// Folds participating child overflow using only the maximum right and bottom edges.
fn child_overflow_size(children: &Children) -> Dimensioni {
    let mut right = 0;
    let mut bottom = 0;
    for child in children.iter().filter(|child| node_is_visible(child)) {
        let layout = child.state.layout;
        let allocation = layout.allocation;
        right = right.max(child_content_end(allocation.x, allocation.width, layout.content.x, layout.content_size.width));
        bottom = bottom.max(child_content_end(allocation.y, allocation.height, layout.content.y, layout.content_size.height));
    }
    Dimensioni::new(crate::runtime::math::clamp_i64_to_i32(right), crate::runtime::math::clamp_i64_to_i32(bottom))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Leading insets are composed with virtual origins before clipping the final extent.
    #[test]
    fn overflow_uses_wide_endpoints() {
        assert_eq!(child_content_end(-i32::MAX, 1, 4, i32::MAX), 4);
        let right = child_content_end(-i32::MAX, 1, 0, 0).max(child_content_end(100, 10, 0, 0));
        assert_eq!(right, 110);
    }
}
