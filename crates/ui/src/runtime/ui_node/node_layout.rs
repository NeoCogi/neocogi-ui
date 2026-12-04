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

//! Runtime node identity, derived layout, and traversal transforms.

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::runtime::{
    Dimensioni, Recti, Vec2i,
    math::{RectExt, clamp_i64_to_i32},
};

/// Uses the canonical NCIDL participation vocabulary rather than maintaining a parallel enum.
pub use neocogi_ui::abi::core::LayoutParticipation as ChildParticipation;

/// Process-wide source of runtime-only node identity.
///
/// Relaxed ordering is sufficient: the counter establishes uniqueness and does not publish any
/// node memory or synchronize traversal.
static NEXT_RUNTIME_NODE_ID: AtomicU64 = AtomicU64::new(1);

/// Returns the next representable raw identity without wrapping to a reused value.
pub(super) const fn advance_runtime_node_id(current: u64) -> Option<u64> {
    // next_node_id = current_node_id + 1.
    current.checked_add(1)
}

/// Runtime-private identity assigned exactly once when an owning [`crate::runtime::Node`] is created.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) struct RuntimeNodeId(pub(super) NonZeroU64);

impl RuntimeNodeId {
    /// Allocates a process-unique, non-zero identity or panics after exhausting the `u64` space.
    pub(super) fn allocate() -> Self {
        // `try_update` changes the global counter only when checked increment succeeds. This is
        // important at exhaustion: a failed allocation must not wrap or corrupt later diagnostics.
        let raw = NEXT_RUNTIME_NODE_ID
            .try_update(Ordering::Relaxed, Ordering::Relaxed, advance_runtime_node_id)
            .expect("RuntimeNodeId space exhausted");
        Self(NonZeroU64::new(raw).expect("RuntimeNodeId allocator returned zero"))
    }
}

/// Persistent layout result for one runtime node.
#[derive(Copy, Clone, Debug)]
pub(crate) struct NodeLayout {
    /// Allocation assigned by the parent, in the parent's content coordinate space.
    pub(crate) allocation: Recti,
    /// Finite content allocation in this node's outer coordinates, including its leading insets.
    pub(crate) content: Recti,
    /// Content-local viewport and scroll translation exposed to children.
    pub(crate) children: ChildLayout,
    /// Measured/assigned virtual content size in content coordinates.
    pub(crate) content_size: Dimensioni,
    /// Whether child overflow contributes to this node's parent-visible content size.
    pub(crate) propagate_child_overflow: bool,
}

impl Default for NodeLayout {
    fn default() -> Self {
        Self {
            allocation: Recti::default(),
            content: Recti::default(),
            children: ChildLayout::new(Recti::default()),
            content_size: Dimensioni::default(),
            propagate_child_overflow: true,
        }
    }
}

impl NodeLayout {
    /// Builds a layout from the parent allocation and the runtime-resolved content rectangle.
    pub(crate) fn from_parts(allocation: Recti, content: Recti) -> Self {
        // Start with the full content viewport and no descendant scroll translation.
        Self {
            allocation,
            content,
            children: ChildLayout::new(Recti::new(0, 0, content.width, content.height)),
            content_size: Dimensioni::new(content.width, content.height),
            propagate_child_overflow: true,
        }
    }
}

/// Content-local scroll translation and viewport exposed to child nodes.
#[derive(Copy, Clone, Debug)]
pub(crate) struct ChildLayout {
    /// Scroll translation applied to child positions while their viewport stays fixed.
    pub(crate) offset: Vec2i,
    /// Visible child viewport relative to this node's content origin.
    pub(crate) clip: Recti,
}

impl ChildLayout {
    /// Builds child-layout data from a node-local viewport.
    pub(crate) fn new(clip: Recti) -> Self {
        Self { offset: Vec2i::default(), clip }
    }
}

/// Composed translation and clip derived while walking the node tree.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Transform {
    /// Accumulated screen translation. A descendant allocation may cancel a wide scroll offset.
    pub(crate) offset: [i64; 2],
    /// Inherited effective clip in screen coordinates.
    pub(crate) clip: Recti,
}

impl Transform {
    /// Creates a root transform.
    pub(crate) fn root(screen_clip: Recti) -> Self {
        Self { offset: [0; 2], clip: screen_clip }
    }

    /// Pushes a child coordinate system. Scroll moves descendants while the viewport stays fixed.
    pub(crate) fn push(self, layout: NodeLayout) -> Self {
        let [x, y] = self.translated_origin(layout.allocation);
        let content = Self {
            offset: [x.saturating_add(i64::from(layout.content.x)), y.saturating_add(i64::from(layout.content.y))],
            clip: self.clip,
        };
        Self {
            offset: content.translated_origin(Recti::new(layout.children.offset.x, layout.children.offset.y, 0, 0)),
            clip: content.visible(layout.children.clip).unwrap_or_default(),
        }
    }

    /// Resolves the origin of a parent-local rectangle for widget-local coordinate conversion.
    pub(crate) fn resolve(self, allocation: Recti) -> Recti {
        let [x, y] = self.translated_origin(allocation);
        Recti::new(clamp_i64_to_i32(x), clamp_i64_to_i32(y), allocation.width, allocation.height)
    }

    /// Intersects a parent-local rectangle with the inherited clip before narrowing its origin.
    pub(crate) fn visible(self, allocation: Recti) -> Option<Recti> {
        if !allocation.has_positive_area() || !self.clip.has_positive_area() {
            return None;
        }
        let [x, y] = self.translated_origin(allocation);
        let left = x.max(i64::from(self.clip.x));
        let top = y.max(i64::from(self.clip.y));
        let right = x.saturating_add(i64::from(allocation.width)).min(i64::from(self.clip.x) + i64::from(self.clip.width));
        let bottom = y.saturating_add(i64::from(allocation.height)).min(i64::from(self.clip.y) + i64::from(self.clip.height));
        if left >= right || top >= bottom {
            return None;
        }
        // The intersection's extents fit the inherited clip.
        Some(Recti::new(clamp_i64_to_i32(left), clamp_i64_to_i32(top), (right - left) as i32, (bottom - top) as i32))
    }

    /// Composes local coordinates without truncating a later-cancelled scroll offset.
    fn translated_origin(self, allocation: Recti) -> [i64; 2] {
        [self.offset[0].saturating_add(i64::from(allocation.x)), self.offset[1].saturating_add(i64::from(allocation.y))]
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    //! Regression coverage for transform arithmetic at the retained coordinate boundary.

    use super::*;

    /// An overflowing frame origin must still cancel with a representable scroll translation.
    #[test]
    fn transform_push_combines_frame_and_scroll_before_narrowing() {
        let parent = Transform::root(Recti::new(i32::MAX - 8, 0, 8, 32));
        let mut layout = NodeLayout::from_parts(Recti::new(i32::MAX - 2, 0, 10, 10), Recti::new(4, 0, 6, 10));
        layout.children.offset = Vec2i::new(-5, 0);
        let child = parent.push(layout);
        assert_eq!(child.offset[0], i64::from(i32::MAX) - 3);
        assert!(!child.clip.has_positive_area());
    }

    /// Verifies translation and clipping remain total when a child rectangle extends past i32.
    #[test]
    fn transform_push_handles_a_child_far_edge_beyond_i32() {
        let parent = Transform {
            offset: [1, 0],
            clip: Recti::new(0, 0, 32, 32),
        };
        let layout = NodeLayout::from_parts(Recti::new(i32::MAX, 0, 1, 1), Recti::new(0, 0, 1, 1));

        // The translated origin remains wide, and the viewport is disjoint from the drawable.
        let child = parent.push(layout);
        assert_eq!(child.offset, [i64::from(i32::MAX) + 1, 0]);
        assert_eq!((child.clip.x, child.clip.y, child.clip.width, child.clip.height), (0, 0, 0, 0));
    }

    /// Retained scroll and allocation can cancel across the parent-child boundary.
    #[test]
    fn transform_keeps_scroll_offset_wide_until_resolving_child_allocation() {
        let parent = Transform::root(Recti::new(0, 0, 300, 120));
        let mut layout = NodeLayout::from_parts(Recti::new(100, 10, 80, 40), Recti::new(4, 3, 74, 36));
        layout.children.offset = Vec2i::new(i32::MAX, 0);
        let transform = parent.push(layout);
        let child = Recti::new(-i32::MAX, 0, 10, 10);
        let fields = |rect: Recti| (rect.x, rect.y, rect.width, rect.height);
        assert_eq!(fields(transform.resolve(child)), (104, 13, 10, 10));
        assert_eq!(transform.visible(child).map(fields), Some((104, 13, 10, 10)));
        assert_eq!(fields(transform.clip), (104, 13, 74, 36));
    }
}
