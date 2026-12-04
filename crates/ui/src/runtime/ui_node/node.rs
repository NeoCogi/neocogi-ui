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

use crate::runtime::ui_node::ComNode;
use crate::runtime::ui_node::mounted_node::NodeLayoutKind;
use neocogi_com_sdk::NcStatus;

use crate::runtime::{AtlasHandle, Constraints, Dimensioni, Skin};

use super::{ChildParticipation, NodeLayout, RuntimeNodeId, placement::{PlacementOutcome, PlacementState}};

/// One preferred-size result associated with an exact installed skin generation.
struct MeasurementEntry {
    /// Parent-supplied bounds that produced this retained preferred size.
    constraints: Constraints,
    /// Complete skin generation observed by the public widget measurement contract.
    revision: crate::runtime::theme::SkinRevision,
    /// Normalized content preference before adding the node frame.
    preferred_content: Dimensioni,
}

/// Bounded preferred-size cache owned directly by one retained node.
///
/// Four retained entries cover the small set of constraints produced by responsive parent flows.
/// Clearing preserves the vector's capacity, so warmed invalidation reuses its storage.
struct MeasurementCache {
    /// Most recent successful preferences for this node, bounded to four constraint keys.
    entries: Vec<MeasurementEntry>,
}

impl MeasurementCache {
    /// Starts without cached geometry; the first traversal must measure and place.
    fn new() -> Self {
        Self { entries: Vec::new() }
    }

    /// Retains allocation while discarding preferences and the placement commit.
    fn invalidate(&mut self) {
        self.entries.clear();
    }

    /// Returns a retained result only for the exact constraints and complete skin generation.
    fn lookup(&self, constraints: Constraints, revision: crate::runtime::theme::SkinRevision) -> Option<Dimensioni> {
        // SkinRevision represents all Skin fields and the paired atlas at the bundle boundary, so
        // no incomplete list of measurement-relevant fields can drift from LeafWidget::measure.
        self.entries
            .iter()
            .find(|cached| cached.constraints == constraints && cached.revision == revision)
            .map(|cached| cached.preferred_content)
    }

    /// Evicts the oldest constraint key when the fixed cache budget is reached.
    fn insert(&mut self, entry: MeasurementEntry) {
        if self.entries.len() == 4 {
            self.entries.remove(0);
        }
        self.entries.push(entry);
    }
}

use super::Transform;

/// Common derived and transient runtime state shared by widgets and containers.
///
/// This state deliberately has no generic visibility bit. Root visibility and container-owned
/// descendant gating are separate mechanisms with different owners.
pub(crate) struct NodeRuntime {
    /// Private process-unique runtime identity.
    id: RuntimeNodeId,
    /// Placement and its reuse validity share one geometry outcome.
    placement: PlacementState<NodePlacement>,
    /// Persistent preferred sizes owned directly by this retained node.
    measurement: MeasurementCache,
}

/// Geometry and participation certified by the same layout segment.
#[derive(Clone, Copy)]
struct NodePlacement {
    /// Allocated geometry and viewport for this attempt.
    layout: NodeLayout,
    /// Participation chosen by the direct parent.
    participation: ChildParticipation,
    /// Whether the current measurement and exact allocation can reuse this placement.
    revision: Option<crate::runtime::theme::SkinRevision>,
    /// New clipped nodes still get an update before their first authoritative allocation.
    placed: bool,
}

impl NodeRuntime {
    /// Returns this node's private process-unique identity.
    pub(crate) fn id(&self) -> RuntimeNodeId {
        self.id
    }

    /// Reads geometry under the engine checkout, including candidates in this layout segment.
    pub(crate) fn layout(&self) -> NodeLayout {
        self.placement.working().layout
    }

    /// Resolves the direct parent's participation within the current engine checkout.
    pub(crate) fn participation(&self) -> ChildParticipation {
        self.placement.working().participation
    }

    /// Stages a changed participation without touching unchanged children on a cache hit.
    pub(crate) fn set_participation(&mut self, participation: ChildParticipation, outcome: impl FnOnce() -> PlacementOutcome) {
        let mut placement = self.placement.working();
        if placement.participation != participation {
            placement.participation = participation;
            self.placement.stage(Some(&outcome()), placement);
        }
    }

    /// Stages complete geometry and its placement-cache validity together.
    pub(crate) fn set_layout(&mut self, layout: NodeLayout, revision: crate::runtime::theme::SkinRevision, outcome: &PlacementOutcome) {
        let mut placement = self.placement.working();
        placement.layout = layout;
        placement.revision = Some(revision);
        placement.placed = true;
        self.placement.stage(Some(outcome), placement);
    }

    /// Semantic changes invalidate even if a later layout segment aborts.
    pub(crate) fn invalidate_measurement(&mut self) {
        self.measurement.invalidate();
        self.placement.edit(|placement| placement.revision = None);
    }

    /// Keeps the preceding published geometry but forces retry if the new placement aborts.
    pub(crate) fn invalidate_layout(&mut self) {
        self.placement.edit(|placement| placement.revision = None);
    }

    /// Tests the current placement-cache authority.
    pub(crate) fn layout_is_dirty(&self, revision: crate::runtime::theme::SkinRevision) -> bool {
        self.placement.working().revision != Some(revision)
    }
}

/// Unique owning retained-tree node.
///
/// A `Node` owns one mounted COM widget and its cached layout capability. Successful insertion
/// transfers this non-cloneable owner into one [`super::Children`] collection. Its identity and geometry
/// remain private to traversal; applications retain checked COM interfaces. Attached nodes cannot be
/// detached or reparented: topology APIs either keep ownership in place or drop the removed
/// runtime. Build a replacement node when content must move to another parent.
pub struct Node {
    /// Common state for layout, identity, and interaction.
    pub(crate) state: NodeRuntime,
    /// Node-specific payload.
    pub(crate) data: ComNode,
}

impl Node {
    /// Acquires only a weak tooltip capability, without entering the widget implementation.
    pub(crate) fn tooltip_capability(&self) -> Option<neocogi_com_sdk::WeakComBox<neocogi_ui::abi::core::ITooltipAbi>> {
        self.data.widget.query_weak().ok()
    }
    /// Collects actual widgets in child-first order without invoking handlers or
    /// lending retained-tree/child-store borrows to dispatch. A checkout conflict
    /// is an error, never a silently skipped subtree.
    pub(crate) fn collect_dispatch_widgets(
        &self,
        drivers: &mut Vec<neocogi_com_sdk::WeakComBox<neocogi_ui::abi::core::IWidgetDispatcherAbi>>,
    ) -> Result<(), NcStatus> {
        match &self.data.layout {
            NodeLayoutKind::Leaf(_) => {}
            NodeLayoutKind::Branch { children, .. } => {
                let nodes = children.take()?;
                for child in nodes.iter() {
                    child.collect_dispatch_widgets(drivers)?;
                }
            }
        }
        if let Some(dispatcher) = &self.data.dispatcher {
            drivers.push(dispatcher.clone());
        }
        Ok(())
    }

    /// Mounts an already authenticated COM leaf without another widget allocation.
    pub(crate) fn com_widget(widget: crate::runtime::ui_node::ComNode) -> Self {
        // Identity is allocated once at the final owning boundary and survives every subsequent move
        // of the non-Clone Node through unmounted construction and retained insertion.
        Self {
            state: NodeRuntime {
                id: RuntimeNodeId::allocate(),
                placement: PlacementState::new(NodePlacement {
                    layout: NodeLayout::default(),
                    participation: ChildParticipation::Active,
                    revision: None,
                    placed: false,
                }),
                measurement: MeasurementCache::new(),
            },
            data: widget,
        }
    }

    /// Returns this node's private identity for runtime-only traversal.
    pub(crate) fn id(&self) -> RuntimeNodeId {
        self.state.id()
    }

    /// Tests the committed outer allocation for positive overlap with the inherited viewport.
    /// Input and paint cannot observe pending geometry outside the committed clip.
    pub(crate) fn intersects_clip(&self, parent_transform: Transform) -> bool {
        parent_transform.visible(self.state.layout().allocation).is_some()
    }

    /// Includes new and directly mutated descendants in eventless updates before layout commits.
    /// The router still requires a positive clipped allocation for ordinary input.
    pub(crate) fn should_update(&self, parent_transform: Transform) -> bool {
        !self.state.placement.working().placed || self.data.is_measurement_dirty() || self.intersects_clip(parent_transform)
    }

    /// Resolves framing once for measurement, placement, input, and paint.
    pub(crate) fn frame_role(&self) -> Option<crate::runtime::FrameRole> {
        let (options, _, role) = self.data.policy();
        options.intersects(crate::runtime::WidgetOption::FRAME).then_some(role)
    }

    /// Measures this node's desired outer size. Its parent assigns the later exact allocation.
    pub(crate) fn measure(&mut self, style: &Skin, atlas: &AtlasHandle, constraints: Constraints) -> Result<Dimensioni, NcStatus> {
        let (content, _) = self.measure_content(style, atlas, constraints)?;
        let insets = crate::runtime::ui_node::frame::frame_insets(self.frame_role(), style);
        Ok(crate::runtime::ui_node::frame::outer_preferred(content, insets))
    }

    /// Measures content and reports whether the retained result satisfied the exact query.
    pub(crate) fn measure_content(&mut self, style: &Skin, atlas: &AtlasHandle, constraints: Constraints) -> Result<(Dimensioni, bool), NcStatus> {
        let revision = style.revision();
        if let Some(cached) = self.state.measurement.lookup(constraints, revision) {
            return Ok((cached, true));
        }

        // One policy snapshot defines framing for both leaf and container capabilities.
        // COM failures remain dirty and never enter the preferred-size cache.
        let frame_insets = crate::runtime::ui_node::frame::frame_insets(self.frame_role(), style);
        let measured_content = match self
            .data
            .measure(style, atlas, crate::runtime::ui_node::frame::content_constraints(constraints, frame_insets))
        {
            Ok(size) => size,
            Err(error) => {
                self.state.invalidate_measurement();
                return Err(error);
            }
        };
        // Widgets cannot return negative geometry. Node placement policy is intentionally absent:
        // the parent consumes this desired size while resolving its own child relationship.
        let preferred_content = Dimensioni::new(measured_content.width.max(0), measured_content.height.max(0));
        self.state.measurement.insert(MeasurementEntry { constraints, revision, preferred_content });
        Ok((preferred_content, false))
    }

    /// Consumes widget mutation markers and invalidates each changed node's ancestor path.
    pub(crate) fn synchronize_measurement_invalidation(&mut self) -> Result<bool, neocogi_com_sdk::NcStatus> {
        let collected = (|| {
            let mut measurement_dirty = self.data.take_measurement_dirty()?;
            if let Some(mut children) = self.data.try_children()? {
                for child in children.iter_mut() {
                    measurement_dirty |= child.synchronize_measurement_invalidation()?;
                }
            }
            Ok(measurement_dirty)
        })();
        match collected {
            Ok(dirty) => {
                if dirty {
                    self.state.invalidate_measurement();
                }
                Ok(dirty)
            }
            Err(error) => {
                // Earlier children may already have consumed their dirty marker. Invalidate this
                // ancestor on every failed sweep so retry cannot reuse a stale preferred size.
                self.state.invalidate_measurement();
                self.data.mark_measurement_dirty();
                Err(error)
            }
        }
    }

    /// Reports whether this node or any descendant has uncommitted widget measurement state.
    pub(crate) fn has_measurement_dirty(&self) -> Result<bool, NcStatus> {
        if self.data.is_measurement_dirty() {
            return Ok(true);
        }
        if let Some(children) = self.data.try_children()? {
            for child in children.iter() {
                if child.has_measurement_dirty()? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Marks this node as the local source of a preferred-size invalidation.
    pub(crate) fn mark_measurement_dirty(&mut self) {
        self.data.mark_measurement_dirty();
    }

    /// Uses the cached layout capability without querying an interface again.
    pub(crate) fn is_container(&self) -> bool {
        self.data.is_container()
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;
    use crate::runtime::ui_node::node_layout::advance_runtime_node_id;
    use crate::runtime::{Recti, Vec2i};

    #[test]
    fn pushing_a_node_uses_node_local_child_geometry() {
        let mut layout = NodeLayout::from_parts(Recti::new(10, 20, 30, 40), Recti::new(2, 3, 20, 10));
        layout.children.clip = Recti::new(1, 2, 19, 8);
        layout.children.offset = Vec2i::new(4, -5);

        let parent = Transform {
            offset: [100, 200],
            clip: Recti::new(0, 0, 1000, 1000),
        };
        let child = parent.push(layout);

        assert_eq!(child.offset, [116, 218]);
        assert_eq!((child.clip.x, child.clip.y, child.clip.width, child.clip.height), (113, 225, 19, 8));
    }

    #[test]
    fn runtime_identity_exhaustion_is_detected_without_mutating_the_global_allocator() {
        assert_eq!(advance_runtime_node_id(1), Some(2));
        assert_eq!(advance_runtime_node_id(u64::MAX), None);
    }
}
