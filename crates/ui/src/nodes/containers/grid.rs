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

use crate::nodes::{AvailableSpace, ContainerWidget, Dimensioni, MeasureCtx, Recti, TrackSize, Widget, WidgetPaintCtx};

use crate::nodes::layout::{TrackResolver, resolve_tracks_in_place};
use super::{ContainerLayoutCtx};

/// Validated placement extent for one child owned by a [`Grid`].
///
/// A span describes the relationship between a grid and one child; it is deliberately not stored
/// on the child widget. Private fields make the non-zero invariant impossible to bypass through a struct
/// literal, so Grid layout does not need to repeatedly repair invalid input.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct GridSpan {
    /// Positive number of adjacent column tracks occupied by this one child.
    columns: usize,
    /// Positive number of adjacent row tracks occupied by this one child.
    rows: usize,
}

impl GridSpan {
    /// Default one-cell grid placement.
    pub const ONE: Self = Self { columns: 1, rows: 1 };

    /// Creates a span, normalizing a zero component to one track.
    pub const fn new(columns: usize, rows: usize) -> Self {
        Self {
            columns: if columns == 0 { 1 } else { columns },
            rows: if rows == 0 { 1 } else { rows },
        }
    }

    /// Returns the number of occupied columns.
    pub const fn columns(self) -> usize {
        self.columns
    }

    /// Returns the number of occupied rows.
    pub const fn rows(self) -> usize {
        self.rows
    }
}

impl Default for GridSpan {
    fn default() -> Self {
        Self::ONE
    }
}

/// Complete child relationship metadata, prepared independently of the owning tree.
///
/// A candidate owns spans and derived placements together. Publishing it is an
/// infallible move after the host accepts the topology operation. Occupancy is
/// preparation-only scratch and is discarded instead of retained by every Grid.
#[derive(Default)]
pub(crate) struct GridItems {
    /// Positive authored spans, in exactly the child store's order.
    spans: Vec<GridSpan>,
    /// Non-overlapping bounded placements, indexed one-for-one with spans.
    placements: Vec<GridPlacement>,
}

impl GridItems {
    /// Reads one relationship from the last fully committed plan.
    fn span(&self, index: usize) -> Option<GridSpan> {
        debug_assert_eq!(self.spans.len(), self.placements.len());
        self.spans.get(index).copied()
    }

    /// Prepares an edge edit, or reflows unchanged spans for a column change.
    /// No live semantic state changes during validation or fallible reservation.
    fn prepare(&self, edit: Option<super::EdgeEdit<GridSpan>>, columns: usize, limits: GridLimits) -> Result<Self, NcStatus> {
        let len = match &edit {
            Some(edit) => edit.resulting_len(self.spans.len())?,
            None => self.spans.len(),
        };
        if len == 0 {
            return Ok(Self::default());
        }
        let mut spans = Vec::new();
        spans
            .try_reserve_exact(len.max(self.spans.len()))
            .map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_MEMORY)?;
        spans.extend_from_slice(&self.spans);
        if let Some(edit) = edit {
            edit.apply(&mut spans);
        }
        let placements = grid_placements(&spans, columns, limits.max_rows as usize)?;
        Ok(Self { spans, placements })
    }
}

/// Application-facing mutable state for a retained two-dimensional container.
///
/// The COM container owns the authoritative ChildStore. This inline semantic state owns
/// child spans, both track axes, derived row-major placements, and reusable layout output.
/// Metadata remains index-matched after every committed topology edit. Grid-owned spans
/// and tracks can change without changing the child's actual COM identity.
///
/// # Spans and topology
///
/// Every private `GridSpan` is normalized to at least one row and one column. Push, insert, removal,
/// replacement, span changes, and column-track changes rebuild derived placements before the
/// updated state becomes observable. The constructor's immutable limits bound every candidate,
/// including cumulative implicit rows. A temporary occupancy bitmap verifies full rectangles;
/// its allocation and the completed plan precede child attachment. Rejection retains the old
/// metadata and the incoming owner, without rollback or another ownership wrapper.
///
/// A spanning child's intrinsic deficit is distributed across the non-Fixed tracks in its span.
/// Explicit Fixed tracks remain exact overflow boundaries. Integer deficit remainders go to earlier
/// eligible tracks, matching the track resolver's deterministic leading-pixel convention.
///
/// # Measurement and placement
///
/// Grid uses the shared scalar track resolver independently on both axes. Columns resolve before
/// rows because a child's resolved column span supplies the width constraint used to measure wrapped
/// height. The private immutable `ContainerWidget::measure` replays scalar column resolution whenever a row
/// needs a child's span width. That deliberate recomputation preserves the allocation-free `&self`
/// measurement contract.
///
/// Mutable placement instead fills retained column and row vectors, resolves every track once, and
/// reuses those exact extents for row measurement and final child rectangles. The vectors retain
/// capacity between commits and are derived scratch rather than semantic Grid state. Grid therefore
/// retains `O(columns + rows)` layout output while the shared scalar resolver itself uses constant
/// temporary space.
///
/// Grid always has an effective track on each axis, but an implicit empty Content track contributes
/// zero. An empty generic Grid remains zero-sized unless an explicit Fixed track contributes extent.
#[neocogi_com_sdk::com_object(neocogi_ui::abi::nodes::Grid, ownership = exclusive)]
pub struct Grid {
    /// Non-semantic COM lifecycle and host-backed phase resources.
    runtime: crate::nodes::widget_object::WidgetRuntime,
    /// Sole writer for children mounted through this container's COM contract.
    pub(crate) editor: neocogi_com_sdk::ComBox<neocogi_ui::abi::core::IChildrenEditorAbi>,
    /// Application-selected immutable ceilings; documents cannot override these.
    limits: GridLimits,
    /// Grid-owned spans and their derived row-major placements.
    items: GridItems,
    /// Horizontal track policies used by measurement and placement.
    column_tracks: Vec<TrackSize>,
    /// Vertical track policies used by measurement and placement.
    row_tracks: Vec<TrackSize>,
    /// Bound-dependent track extents reused only by the mutable layout phase.
    layout: GridLayout,
}

impl Grid {
    /// Combines tracks/limits already validated by construction with the authoritative child writer.
    pub(crate) fn from_runtime(
        runtime: crate::nodes::widget_object::WidgetRuntime,
        editor: neocogi_com_sdk::ComBox<neocogi_ui::abi::core::IChildrenEditorAbi>,
        column_tracks: Vec<TrackSize>,
        row_tracks: Vec<TrackSize>,
        limits: GridLimits,
    ) -> Self {
        let items = GridItems::default();
        Self {
            runtime,
            editor,
            items,
            limits,
            column_tracks,
            row_tracks,
            layout: GridLayout::default(),
        }
    }

    /// Returns the column track policies.
    pub fn column_tracks(&self) -> &[TrackSize] {
        &self.column_tracks
    }

    /// Returns the row track policies.
    pub fn row_tracks(&self) -> &[TrackSize] {
        &self.row_tracks
    }
}

impl crate::nodes::widget_object::WidgetAlgorithm for Grid {}

impl crate::nodes::widget_object::HostedWidget for Grid {
    /// Borrows common phase state stored directly beside Grid's layout fields.
    fn runtime(&self) -> &crate::nodes::widget_object::WidgetRuntime {
        &self.runtime
    }

    /// Exclusively borrows common phase state for mutation or resource refresh.
    fn runtime_mut(&mut self) -> &mut crate::nodes::widget_object::WidgetRuntime {
        &mut self.runtime
    }
}

impl super::ContainerAlgorithm for Grid {
    type Edge = GridSpan;
    /// Returns the same span consumed by the existing row-major placement algorithm.
    fn edge(&self, index: usize) -> Option<Self::Edge> {
        self.items.span(index)
    }
    type Prepared = GridItems;

    /// Compute the entire bounded plan while the old child collection remains authoritative.
    fn prepare_edges(&mut self, edit: super::EdgeEdit<Self::Edge>) -> Result<GridItems, NcStatus> {
        self.items.prepare(Some(edit), self.column_tracks.len().max(1), self.limits)
    }

    /// No validation or allocation remains after the host accepts the child operation.
    fn commit_edges(&mut self, prepared: GridItems) {
        self.items = prepared;
    }
}

use crate::nodes::widget_object::{HostedWidget, WidgetRuntime, direct_container_layout_impl, direct_widget_phase_impl};
use neocogi_ui::abi::core::{IWidgetHostAbi};
use neocogi_ui::abi::nodes::{GridAbi, GridExtent, GridLimits, LayoutTrack};
use neocogi_com_sdk::{ComPtr, NcCopyFromBufferOffset, NcOutputWriter, NcStatus};

direct_widget_phase_impl!(Grid);
direct_container_layout_impl!(Grid);

impl Grid {
    /// Constructs the class for the host-bound factory through the registry's typed contract.
    pub(crate) fn create_com(
        host: ComPtr<IWidgetHostAbi>,
        resources: crate::nodes::widget_object::SharedAssets,
        columns: NcCopyFromBufferOffset<'_, LayoutTrack>,
        rows: NcCopyFromBufferOffset<'_, LayoutTrack>,
        limits: GridLimits,
    ) -> Result<neocogi_com_sdk::ComBox<GridAbi>, NcStatus> {
        let value = Self::build(host, columns, rows, limits, Some(&resources))?;
        Ok(Self::into_box(value).query().expect("Grid declares its callable class contract"))
    }

    /// Builds one Grid with either directly imported or runtime-shared resources.
    fn build(
        host: ComPtr<IWidgetHostAbi>,
        columns: NcCopyFromBufferOffset<'_, LayoutTrack>,
        rows: NcCopyFromBufferOffset<'_, LayoutTrack>,
        limits: GridLimits,
        resources: Option<&crate::nodes::widget_object::SharedAssets>,
    ) -> Result<Self, NcStatus> {
        limits.validate()?;
        let columns = local_tracks(columns, limits.max_columns)?;
        let rows = local_tracks(rows, limits.max_rows)?;
        let editor = host.create_children()?;
        let runtime = WidgetRuntime::for_resources(host, crate::nodes::WidgetOption::NO_INTERACT, resources)?;
        Ok(Self::from_runtime(runtime, editor, columns, rows, limits))
    }
}

impl neocogi_ui::abi::nodes::Grid for Grid {
    container_methods!();

    /// Resource policy is immutable for the lifetime of this Grid.
    fn limits(&self) -> Result<GridLimits, NcStatus> {
        self.runtime().state.readable()?;
        Ok(self.limits)
    }

    /// Copies column policy from the one concrete Grid state.
    fn columns(&self, output: NcOutputWriter<'_, LayoutTrack>) -> Result<u32, NcStatus> {
        self.runtime().state.readable()?;
        copy_tracks(self.column_tracks(), output)
    }

    /// Validates all input before rebuilding column-dependent span placement.
    fn set_columns(&mut self, tracks: NcCopyFromBufferOffset<'_, LayoutTrack>) -> Result<(), NcStatus> {
        self.runtime().state.writable()?;
        let tracks = local_tracks(tracks, self.limits.max_columns)?;
        if self.column_tracks() != tracks {
            let prepared = self.items.prepare(None, tracks.len().max(1), self.limits)?;
            self.column_tracks = tracks;
            self.items = prepared;
            self.runtime_mut().state.record_change(neocogi_ui::abi::core::GeometryChange::Changed);
        }
        Ok(())
    }

    /// Copies row policy without exposing Grid's placement scratch.
    fn rows(&self, output: NcOutputWriter<'_, LayoutTrack>) -> Result<u32, NcStatus> {
        self.runtime().state.readable()?;
        copy_tracks(self.row_tracks(), output)
    }

    /// Replaces row policy only after validating the complete typed input.
    fn set_rows(&mut self, tracks: NcCopyFromBufferOffset<'_, LayoutTrack>) -> Result<(), NcStatus> {
        self.runtime().state.writable()?;
        let tracks = local_tracks(tracks, self.limits.max_rows)?;
        if self.row_tracks() != tracks {
            // Row policy does not change placement. Existing implicit rows have
            // already passed the same immutable ceiling during plan preparation.
            self.row_tracks = tracks;
            self.runtime_mut().state.record_change(neocogi_ui::abi::core::GeometryChange::Changed);
        }
        Ok(())
    }

    container_edges!(GridExtent, local_grid_edge, grid_edge);
}

/// Validates a complete track sequence before constructing or mutating Grid state.
fn local_tracks(tracks: NcCopyFromBufferOffset<'_, LayoutTrack>, maximum: u32) -> Result<Vec<TrackSize>, NcStatus> {
    if tracks.offset() != 0 {
        return Err(neocogi_com_sdk::NC_E_INVALID_ARG);
    }
    if tracks.len() > maximum as usize {
        return Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE);
    }
    let mut result = Vec::new();
    result.try_reserve_exact(tracks.len()).map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_MEMORY)?;
    for track in tracks.as_slice() {
        result.push(super::local_track(*track)?);
    }
    Ok(result)
}

/// Copies a requested track range and returns the complete retained cardinality.
fn copy_tracks(tracks: &[TrackSize], mut output: NcOutputWriter<'_, LayoutTrack>) -> Result<u32, NcStatus> {
    let offset = usize::try_from(output.offset()).map_err(|_| neocogi_com_sdk::NC_E_INVALID_ARG)?;
    let source = tracks.get(offset..).ok_or(neocogi_com_sdk::NC_E_INVALID_ARG)?;
    for track in source.iter().take(output.capacity()) {
        output.push(super::layout_track(*track))?;
    }
    u32::try_from(tracks.len()).map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_RANGE)
}

/// Rejects empty spans before the existing Grid placement algorithm can clamp their edges.
fn local_grid_edge(edge: GridExtent) -> Result<GridSpan, NcStatus> {
    if edge.columns == 0 || edge.rows == 0 {
        return Err(neocogi_com_sdk::NC_E_INVALID_ARG);
    }
    Ok(GridSpan::new(edge.columns as usize, edge.rows as usize))
}

/// Copies one positive retained span into its public contract value.
fn grid_edge(edge: GridSpan) -> GridExtent {
    GridExtent {
        columns: edge.columns() as u32,
        rows: edge.rows() as u32,
    }
}

/// Reusable output buffers for one committed Grid layout.
///
/// Measurement does not read or mutate these buffers. It follows the scalar path below; layout
/// fills them so each resolved track is computed once before placing all children.
#[derive(Default)]
struct GridLayout {
    /// Resolved widths indexed by column.
    columns: Vec<i32>,
    /// Resolved heights indexed by row.
    rows: Vec<i32>,
}

/// Shared child-measurement surface used by Grid's immutable and placement-time solvers.
trait GridMeasureCtx {
    /// Returns nonnegative spacing shared by both axis solvers.
    fn spacing(&self) -> i32;
    /// Returns a child preference or the unchanged service failure.
    fn measure_child(&mut self, index: usize, constraints: crate::nodes::Constraints) -> Result<Dimensioni, NcStatus>;
}

impl GridMeasureCtx for MeasureCtx<'_> {
    /// Reads the appearance revision installed for this measurement pass.
    fn spacing(&self) -> i32 {
        self.skin().metrics().spacing.max(0)
    }

    /// Forwards failures without replacing missing geometry with zero.
    fn measure_child(&mut self, index: usize, constraints: crate::nodes::Constraints) -> Result<Dimensioni, NcStatus> {
        MeasureCtx::measure_child(self, index, constraints)
    }
}

/// Placement supplies the same indexed measurement capability without an adapter struct.
impl GridMeasureCtx for ContainerLayoutCtx<'_> {
    /// Reads the common spacing policy used by both measurement phases.
    fn spacing(&self) -> i32 {
        self.skin().metrics().spacing.max(0)
    }
    /// Measures a direct child through the bounded placement context.
    fn measure_child(&mut self, index: usize, constraints: crate::nodes::Constraints) -> Result<Dimensioni, NcStatus> {
        ContainerLayoutCtx::measure_child(self, index, constraints)
    }
}

impl ContainerWidget for Grid {
    /// Measures both axes and returns the first child service failure.
    fn measure(&self, ctx: &mut MeasureCtx<'_>, constraints: crate::nodes::Constraints) -> Result<Dimensioni, NcStatus> {
        grid_size(ctx, self, constraints)
    }

    /// Commits placements only after both track axes have resolved successfully.
    fn place(&mut self, ctx: &mut ContainerLayoutCtx<'_>, rect: Recti) -> Result<(), NcStatus> {
        // Move the reusable vectors out temporarily so layout can read the remaining Grid fields
        // without adding another RefCell or allocating per frame.
        let mut layout = std::mem::take(&mut self.layout);
        let result = layout_grid(self, ctx, rect, &mut layout);
        // Preserve reusable storage on failure; the next attempt recomputes every extent.
        self.layout = layout;
        result
    }
}

impl Widget for Grid {
    fn paint(&self, _ctx: &mut WidgetPaintCtx<'_>) {}
}

/// Resolves both Grid axes and commits every child at its derived placement.
///
/// Columns are resolved before rows because a child's allocated column span is its text-wrapping
/// bound and therefore affects the preferred height contributed to row tracks.
fn layout_grid(state: &Grid, ctx: &mut ContainerLayoutCtx<'_>, rect: Recti, layout: &mut GridLayout) -> Result<(), NcStatus> {
    let spacing = ctx.skin().metrics().spacing.max(0);
    // Resolve and retain each column width once for both row measurement and final placement.
    let available_width = AvailableSpace::bounded(rect.width);
    let available_height = AvailableSpace::bounded(rect.height);
    {
        resolve_columns_into(ctx, state, available_width, &mut layout.columns)?;

        // Row preferences are measured using the resolved column spans, then allocated vertically.
        resolve_rows_into(ctx, state, available_height, &layout.columns, &mut layout.rows)?;
    }

    // Placement and both track vectors are now authoritative for this layout commit.
    for placement in state.items.placements.iter().copied() {
        // child_origin = grid_origin + preceding_track_offset.
        let x = rect.x.saturating_add(track_offset(&layout.columns, placement.column, spacing));
        let y = rect.y.saturating_add(track_offset(&layout.rows, placement.row, spacing));
        let width = track_span(&layout.columns, placement.column, placement.column_span, spacing);
        let height = track_span(&layout.rows, placement.row, placement.row_span, spacing);
        ctx.layout_child(placement.child_index, Recti::new(x, y, width, height))?;
    }
    Ok(())
}

/// Measures Grid preferred size without mutating Grid state or layout buffers.
///
/// The pure measurement path resolves scalar column spans on demand when measuring row content.
/// This costs recomputation but preserves `Widget::measure(&self)` and performs no allocation.
fn grid_size(ctx: &mut MeasureCtx<'_>, state: &Grid, constraints: crate::nodes::Constraints) -> Result<Dimensioni, NcStatus> {
    let spacing = ctx.skin().metrics().spacing.max(0);
    let (columns, rows) = grid_dimensions(state);
    // Column preferences depend only on intrinsic child widths and Grid column spans.
    let width = measured_tracks(&state.column_tracks, columns, constraints.width, spacing, |index| {
        preferred_column(ctx, state, index, spacing)
    })?;
    // Row preferences additionally depend on each child's resolved column-span width.
    let height = measured_tracks(&state.row_tracks, rows, constraints.height, spacing, |index| {
        preferred_row(ctx, state, index, spacing, |ctx, placement| {
            resolved_column_span(ctx, state, spacing, constraints.width, placement)
        })
    })?;
    Ok(Dimensioni::new(width, height))
}

/// Returns the effective column and row counts represented by Grid configuration and placement.
fn grid_dimensions(state: &Grid) -> (usize, usize) {
    // A Grid always exposes at least one track on each axis, even when it has no children or
    // explicit tracks. Row spans may extend beyond the explicit row-track list.
    let columns = state.column_tracks.len().max(1);
    let rows = state
        .items
        .placements
        .iter()
        // occupied_row_end = placement_row + row_span.
        .map(|placement| placement.row.saturating_add(placement.row_span))
        .max()
        .unwrap_or(0)
        .max(state.row_tracks.len())
        .max(1);
    (columns, rows)
}

/// Computes one column's intrinsic minimum from its explicit track and spanning children.
fn preferred_column(ctx: &mut impl GridMeasureCtx, state: &Grid, index: usize, spacing: i32) -> Result<i32, NcStatus> {
    // A fixed track is an overflow boundary. Measuring children cannot change its extent.
    if let TrackSize::Fixed(extent) = track(&state.column_tracks, index) {
        return Ok(extent.max(0));
    }
    let mut preferred = 0;

    // Only children whose spans cover this column can increase its minimum.
    for placement in state.items.placements.iter().copied() {
        // column_end = first_column + column_span.
        let column_end = placement.column.saturating_add(placement.column_span);
        if index < placement.column || index >= column_end {
            continue;
        }
        let minimum = ctx.measure_child(placement.child_index, crate::nodes::Constraints::unbounded())?.width;
        preferred = preferred.max(contribution_for_track(
            &state.column_tracks,
            index,
            placement.column,
            placement.column_span,
            spacing,
            minimum,
        ));
    }
    Ok(preferred)
}

/// Computes one row's intrinsic minimum using caller-provided resolved child-span widths.
///
/// Layout supplies widths from its resolved column vector. Immutable measurement supplies a pure
/// scalar resolver. Keeping that choice at the call site prevents this helper from knowing about
/// caches, phases, or mutable container state.
fn preferred_row<C: GridMeasureCtx>(
    ctx: &mut C,
    state: &Grid,
    index: usize,
    spacing: i32,
    mut child_width: impl FnMut(&mut C, GridPlacement) -> Result<i32, NcStatus>,
) -> Result<i32, NcStatus> {
    // Skip both child measurement and column-span resolution when neither can affect this row.
    if let TrackSize::Fixed(extent) = track(&state.row_tracks, index) {
        return Ok(extent.max(0));
    }
    let mut preferred = 0;
    // Measure only children crossing this row, at the width of their complete column span.
    for placement in state.items.placements.iter().copied() {
        // row_end = first_row + row_span.
        let row_end = placement.row.saturating_add(placement.row_span);
        if index < placement.row || index >= row_end {
            continue;
        }
        let width = child_width(ctx, placement)?;
        let minimum = ctx
            .measure_child(
                placement.child_index,
                crate::nodes::Constraints::new(AvailableSpace::bounded(width), AvailableSpace::Unbounded),
            )?
            .height;
        preferred = preferred.max(contribution_for_track(
            &state.row_tracks,
            index,
            placement.row,
            placement.row_span,
            spacing,
            minimum,
        ));
    }
    Ok(preferred)
}

/// Returns the minimum required from `index` for one spanning child contribution.
///
/// The span begins at each track's explicit fixed contribution. Any remaining deficit is divided among
/// non-fixed tracks; fixed tracks never grow to hide overflow. Integer remainders are assigned from
/// left to right so the result is deterministic and, when a flexible track exists, the complete
/// span covers the child minimum.
fn contribution_for_track(tracks: &[TrackSize], index: usize, start: usize, span: usize, spacing: i32, minimum: i32) -> i32 {
    let current_track = track(tracks, index);
    let base = fixed_track_extent(current_track);
    if matches!(current_track, TrackSize::Fixed(_)) {
        // Fixed is an explicit overflow boundary, not a minimum that content may enlarge.
        return base;
    }

    // Establish how much of the child's minimum is already covered by base tracks and the spacing
    // internal to its span. `rank` identifies this track among only the flexible tracks.
    // span_end = span_start + max(span, 1).
    let end = start.saturating_add(span.max(1));
    // internal_gap_count = span - 1; initial_coverage starts with spacing * internal_gap_count.
    let mut initial = spacing.max(0).saturating_mul(span.saturating_sub(1) as i32);
    let mut flexible = 0_i32;
    let mut rank = 0_i32;
    for track_index in start..end {
        let track_size = track(tracks, track_index);
        // initial_coverage = previous_coverage + track_intrinsic_extent.
        initial = initial.saturating_add(fixed_track_extent(track_size));
        if !matches!(track_size, TrackSize::Fixed(_)) {
            if track_index < index {
                rank += 1;
            }
            flexible += 1;
        }
    }
    if flexible == 0 {
        return base;
    }

    // Divide only the uncovered pixels. Earlier flexible tracks receive the indivisible remainder.
    // deficit = max(child_minimum - initial_coverage, 0).
    let deficit = minimum.max(0).saturating_sub(initial);
    let increment = deficit / flexible + i32::from(rank < deficit % flexible);
    // contributed_extent = fixed_base_extent + allocated_deficit_increment.
    base.saturating_add(increment)
}

/// Resolves the width of one child's column span during Grid preferred-size measurement.
///
/// No resolved-width vector is available in `measure(&self)`, so this function replays the scalar
/// column allocator and accumulates only the requested span.
fn resolved_column_span(
    ctx: &mut impl GridMeasureCtx,
    state: &Grid,
    spacing: i32,
    available_width: AvailableSpace,
    placement: GridPlacement,
) -> Result<i32, NcStatus> {
    let columns = state.column_tracks.len().max(1);
    let mut resolver = TrackResolver::try_new(
        available_width,
        spacing,
        columns,
        (0..columns).map(|index| Ok((track(&state.column_tracks, index), preferred_column(ctx, state, index, spacing)?))),
    )?;
    let mut width = 0_i32;
    // placement_end = first_column + column_span.
    let placement_end = placement.column.saturating_add(placement.column_span);
    for index in 0..columns {
        let size = resolver.next(track(&state.column_tracks, index), preferred_column(ctx, state, index, spacing)?)?;
        if index >= placement.column && index < placement_end {
            // span_width = previous_span_width + resolved_track_width.
            width = width.saturating_add(size);
        }
    }
    // internal_gap_count = column_span - 1; spacing_total = spacing * internal_gap_count.
    let gap_count = placement.column_span.saturating_sub(1) as i32;
    let spacing_total = spacing.max(0).saturating_mul(gap_count);
    // complete_span_width = resolved_track_widths + internal_spacing.
    Ok(width.saturating_add(spacing_total))
}

/// Fills the layout-phase column buffer with resolved widths.
fn resolve_columns_into(ctx: &mut impl GridMeasureCtx, state: &Grid, available_width: AvailableSpace, columns: &mut Vec<i32>) -> Result<(), NcStatus> {
    let count = state.column_tracks.len().max(1);
    let spacing = ctx.spacing();
    columns.clear();
    columns.try_reserve(count).map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_MEMORY)?;
    for index in 0..count {
        columns.push(preferred_column(ctx, state, index, spacing)?);
    }
    resolve_tracks_in_place(available_width, spacing, &state.column_tracks, columns)?;
    Ok(())
}

/// Fills the layout-phase row buffer using already resolved column widths.
fn resolve_rows_into(
    ctx: &mut impl GridMeasureCtx,
    state: &Grid,
    available_height: AvailableSpace,
    columns: &[i32],
    rows: &mut Vec<i32>,
) -> Result<(), NcStatus> {
    let (_, count) = grid_dimensions(state);
    let spacing = ctx.spacing();
    rows.clear();
    rows.try_reserve(count).map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_MEMORY)?;
    for index in 0..count {
        rows.push(preferred_row(ctx, state, index, spacing, |_ctx, placement| {
            Ok(track_span(columns, placement.column, placement.column_span, spacing))
        })?);
    }
    resolve_tracks_in_place(available_height, spacing, &state.row_tracks, rows)?;
    Ok(())
}

/// Measures one complete track axis through the allocation rules shared with layout.
///
/// Unbounded axes can return the intrinsic summary directly. Bounded axes replay preferences in
/// order because `Remainder` depends on the pixels consumed by earlier tracks.
fn measured_tracks(
    tracks: &[TrackSize],
    count: usize,
    available: AvailableSpace,
    spacing: i32,
    mut preferred: impl FnMut(usize) -> Result<i32, NcStatus>,
) -> Result<i32, NcStatus> {
    let mut resolver = TrackResolver::try_new(available, spacing, count, (0..count).map(|index| Ok((track(tracks, index), preferred(index)?))))?;
    for index in 0..count {
        resolver.next(track(tracks, index), preferred(index)?)?;
    }
    Ok(resolver.extent())
}

/// Returns an explicit track or `Content` for an implicit track.
fn track(tracks: &[TrackSize], index: usize) -> TrackSize {
    tracks.get(index).copied().unwrap_or(TrackSize::Content)
}

fn fixed_track_extent(track: TrackSize) -> i32 {
    match track {
        TrackSize::Fixed(extent) => extent.max(0),
        TrackSize::Content | TrackSize::Flex(_) => 0,
    }
}

/// Sums a resolved track span including only the gaps internal to that span.
fn track_span(tracks: &[i32], start: usize, span: usize, spacing: i32) -> i32 {
    // track_total = sum(resolved_track_extents in the requested span).
    let track_total = tracks.iter().skip(start).take(span.max(1)).fold(0_i32, |sum, size| sum.saturating_add(*size));
    // internal_gap_count = span - 1; spacing_total = spacing * internal_gap_count.
    let gap_count = span.saturating_sub(1) as i32;
    let spacing_total = spacing.max(0).saturating_mul(gap_count);
    // span_extent = track_total + spacing_total.
    track_total.saturating_add(spacing_total)
}

/// Returns the offset preceding a track after earlier extents and their following gaps.
fn track_offset(tracks: &[i32], count: usize, spacing: i32) -> i32 {
    // preceding_track_total = sum(resolved extents before the requested track).
    let track_total = tracks.iter().take(count).fold(0_i32, |sum, size| sum.saturating_add(*size));
    // preceding_spacing_total = spacing * preceding_track_count.
    let spacing_total = spacing.max(0).saturating_mul(count as i32);
    // track_offset = preceding_track_total + preceding_spacing_total.
    track_total.saturating_add(spacing_total)
}

/// Concrete row-major placement of one child inside a Grid.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
struct GridPlacement {
    /// Index into the authoritative child and span collections.
    child_index: usize,
    /// First occupied column.
    column: usize,
    /// First occupied row.
    row: usize,
    /// Effective column span after clamping at the right Grid edge.
    column_span: usize,
    /// Validated row span, which may extend implicit rows.
    row_span: usize,
}

/// Prepares a complete placement vector before any child owner can be transferred.
///
/// Search advances monotonically through at most columns * max_rows origins.
/// Every candidate checks its entire effective rectangle. The bitmap grows only
/// to accepted footprints, with checked arithmetic and fallible reservations;
/// no storage is allocated for unused policy headroom.
fn grid_placements(spans: &[GridSpan], columns: usize, max_rows: usize) -> Result<Vec<GridPlacement>, NcStatus> {
    let columns = columns.max(1);
    let maximum = columns
        .checked_mul(max_rows)
        .filter(|cells| *cells <= isize::MAX as usize)
        .ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
    if spans.len() > maximum || spans.iter().any(|span| span.rows() > max_rows) {
        return Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE);
    }
    let mut occupied = Vec::new();
    let mut placements = Vec::new();
    placements.try_reserve_exact(spans.len()).map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_MEMORY)?;
    let mut search_row = 0;
    let mut search_column = 0;
    for (index, span) in spans.iter().copied().enumerate() {
        let (row, column) = first_free_grid_rectangle(&occupied, columns, search_row, search_column, span, max_rows)?;
        let column_span = span.columns().min(columns - column);
        let end_row = row.checked_add(span.rows()).ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
        let required = end_row
            .checked_mul(columns)
            .filter(|cells| *cells <= maximum)
            .ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
        if required > occupied.len() {
            occupied
                .try_reserve_exact(required - occupied.len())
                .map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_MEMORY)?;
            occupied.resize(required, false);
        }
        // Search checked this exact rectangle; marking and publication cannot fail.
        for y in row..end_row {
            occupied[y * columns + column..y * columns + column + column_span].fill(true);
        }
        placements.push(GridPlacement {
            child_index: index,
            column,
            row,
            column_span,
            row_span: span.rows(),
        });
        search_row = row;
        search_column = column + column_span;
        if search_column == columns {
            search_column = 0;
            search_row += 1;
        }
    }
    Ok(placements)
}

/// Finds the first entirely free effective rectangle, or exhausts the row ceiling.
/// Empty unallocated rows require no scanning. The right-edge clamp is applied
/// here exactly as in publication, so a smaller footprint can fit at the last column.
fn first_free_grid_rectangle(
    occupied: &[bool],
    columns: usize,
    mut row: usize,
    mut column: usize,
    span: GridSpan,
    max_rows: usize,
) -> Result<(usize, usize), NcStatus> {
    loop {
        let end_row = row
            .checked_add(span.rows())
            .filter(|end| *end <= max_rows)
            .ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
        while column < columns {
            let end_column = column + span.columns().min(columns - column);
            let free = (row..end_row.min(occupied.len() / columns)).all(|y| occupied[y * columns + column..y * columns + end_column].iter().all(|cell| !cell));
            if free {
                return Ok((row, column));
            }
            column += 1;
        }
        row += 1;
        column = 0;
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;

    #[test]
    fn grid_span_normalizes_zero_components_once() {
        assert_eq!(GridSpan::new(0, 0), GridSpan::ONE);
        assert_eq!(GridSpan::new(0, 3), GridSpan::new(1, 3));
        assert_eq!(GridSpan::new(4, 0), GridSpan::new(4, 1));
        assert_eq!(GridSpan::new(4, 3).columns(), 4);
        assert_eq!(GridSpan::new(4, 3).rows(), 3);
    }

    #[test]
    fn placement_uses_validated_spans_and_clamps_only_at_the_right_edge() {
        let placements = grid_placements(&[GridSpan::new(2, 1), GridSpan::new(8, 1), GridSpan::new(1, 2)], 3, 3).unwrap();

        assert_eq!(
            placements,
            [
                GridPlacement {
                    child_index: 0,
                    column: 0,
                    row: 0,
                    column_span: 2,
                    row_span: 1,
                },
                GridPlacement {
                    child_index: 1,
                    column: 2,
                    row: 0,
                    column_span: 1,
                    row_span: 1,
                },
                GridPlacement {
                    child_index: 2,
                    column: 0,
                    row: 1,
                    column_span: 1,
                    row_span: 2,
                },
            ]
        );
    }

    /// A wide span must skip a free origin when a tall earlier child occupies its interior.
    #[test]
    fn placement_checks_the_whole_rectangle_and_preserves_edge_clamping() {
        let placements = grid_placements(&[GridSpan::ONE, GridSpan::new(1, 2), GridSpan::ONE, GridSpan::new(2, 1)], 3, 2).unwrap();
        assert_eq!(
            placements[3],
            GridPlacement {
                child_index: 3,
                column: 2,
                row: 1,
                column_span: 1,
                row_span: 1,
            }
        );
        // Check every pair independently of the occupancy representation.
        for (index, a) in placements.iter().enumerate() {
            for b in &placements[index + 1..] {
                assert!(
                    a.column + a.column_span <= b.column || b.column + b.column_span <= a.column || a.row + a.row_span <= b.row || b.row + b.row_span <= a.row
                );
            }
        }
    }

    /// The second row matters even when every cell on the candidate's first row is empty.
    #[test]
    fn rectangle_search_rejects_occupancy_below_the_origin() {
        let occupied = [false, false, false, false, true, false];
        assert_eq!(first_free_grid_rectangle(&occupied, 3, 0, 0, GridSpan::new(2, 2), 2), Ok((0, 2)));
    }

    /// Overflow and cumulative row exhaustion are rejected without a large allocation.
    #[test]
    fn placement_rejects_unrepresentable_or_exhausted_footprints() {
        use neocogi_com_sdk::NC_E_OUT_OF_RANGE;
        assert_eq!(grid_placements(&[GridSpan::ONE], usize::MAX, 2), Err(NC_E_OUT_OF_RANGE));
        assert_eq!(grid_placements(&[GridSpan::new(1, u32::MAX as usize)], 1, 2), Err(NC_E_OUT_OF_RANGE));
        assert_eq!(grid_placements(&[GridSpan::new(1, 2), GridSpan::ONE], 1, 2), Err(NC_E_OUT_OF_RANGE));
        assert!(grid_placements(&[GridSpan::new(1, 2), GridSpan::ONE], 1, 3).is_ok());
    }

    /// Enumerate small spanning layouts and check geometric exclusion without reading the bitmap.
    #[test]
    fn accepted_small_plans_have_no_overlaps_and_stay_within_the_policy() {
        let choices = [
            GridSpan::ONE,
            GridSpan::new(1, 2),
            GridSpan::new(2, 1),
            GridSpan::new(2, 2),
            GridSpan::new(4, 1),
        ];
        let mut accepted = 0;
        for mut encoded in 0..choices.len().pow(4) {
            let spans = core::array::from_fn::<_, 4, _>(|_| {
                let span = choices[encoded % choices.len()];
                encoded /= choices.len();
                span
            });
            let placements = match grid_placements(&spans, 3, 3) {
                Ok(placements) => placements,
                Err(status) => {
                    assert_eq!(status, neocogi_com_sdk::NC_E_OUT_OF_RANGE);
                    continue;
                }
            };
            accepted += 1;
            assert_eq!(placements.len(), spans.len());
            for (index, a) in placements.iter().enumerate() {
                assert_eq!(a.child_index, index);
                assert!(a.column + a.column_span <= 3 && a.row + a.row_span <= 3);
                assert_eq!(a.column_span, spans[index].columns().min(3 - a.column));
                assert_eq!(a.row_span, spans[index].rows());
                for b in &placements[index + 1..] {
                    assert!(
                        a.column + a.column_span <= b.column
                            || b.column + b.column_span <= a.column
                            || a.row + a.row_span <= b.row
                            || b.row + b.row_span <= a.row
                    );
                }
            }
        }
        assert!(accepted > 100);
    }

    #[test]
    fn grid_fixed_span_tracks_do_not_grow_to_hide_child_overflow() {
        let tracks = [TrackSize::Fixed(10), TrackSize::Fixed(12)];
        assert_eq!(contribution_for_track(&tracks, 0, 0, 2, 2, 50), 10);
        assert_eq!(contribution_for_track(&tracks, 1, 0, 2, 2, 50), 12);
    }

    /// Fixed grid measurement must not cross into any child's measurement service.
    struct FixedGridMetrics;
    impl GridMeasureCtx for FixedGridMetrics {
        /// Spacing contributes only between the explicitly sized tracks.
        fn spacing(&self) -> i32 {
            2
        }
        /// Even one request is redundant: child content cannot change either fixed axis.
        fn measure_child(&mut self, _: usize, _: crate::nodes::Constraints) -> Result<Dimensioni, NcStatus> {
            panic!("fixed track measured child content");
        }
    }

    /// Wide fixed grids resolve their configured extents without work proportional to child content.
    #[test]
    fn fixed_grid_resolves_both_axes_without_measuring_children() {
        let mut grid = crate::nodes::test_support::algorithm::Algorithm::new(crate::nodes::WidgetOption::NONE, |runtime| {
            let editor = runtime.state.host().create_children().unwrap();
            Grid::from_runtime(
                runtime,
                editor,
                vec![TrackSize::Fixed(24); 32],
                vec![TrackSize::Fixed(24); 32],
                GridLimits { max_columns: 32, max_rows: 32 },
            )
        });
        let items = &mut grid.items;
        items.spans = vec![GridSpan::ONE; 1024];
        items.placements = grid_placements(&items.spans, 32, 32).unwrap();
        let mut layout = GridLayout::default();
        resolve_columns_into(&mut FixedGridMetrics, &grid, AvailableSpace::bounded(1000), &mut layout.columns).unwrap();
        resolve_rows_into(&mut FixedGridMetrics, &grid, AvailableSpace::bounded(1000), &layout.columns, &mut layout.rows).unwrap();
        assert_eq!(layout.columns, vec![24; 32]);
        assert_eq!(layout.rows, vec![24; 32]);
    }
    /// Records synchronous measurement calls with ordinary exclusive mutation.
    struct FailingMetrics {
        /// Number of children reached before the selected failure.
        calls: usize,
        /// Exact invocation that rejects measurement, counting from one.
        fail_at: usize,
    }
    impl GridMeasureCtx for FailingMetrics {
        /// Omit gaps so the test isolates service failures from track arithmetic.
        fn spacing(&self) -> i32 {
            0
        }
        /// Reports a distinctive status at the requested point in scalar replay.
        fn measure_child(&mut self, _: usize, _: crate::nodes::Constraints) -> Result<Dimensioni, NcStatus> {
            self.calls += 1;
            match self.calls == self.fail_at {
                true => Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE),
                false => Ok(Dimensioni::new(12, 8)),
            }
        }
    }

    /// Failure during either track axis stops the solver before subsequent child measurements.
    #[test]
    fn grid_measurement_stops_at_the_first_failed_child() {
        let mut grid = crate::nodes::test_support::algorithm::Algorithm::new(crate::nodes::WidgetOption::NONE, |runtime| {
            let editor = runtime.state.host().create_children().unwrap();
            Grid::from_runtime(
                runtime,
                editor,
                vec![TrackSize::Content; 2],
                vec![TrackSize::Content; 2],
                GridLimits { max_columns: 2, max_rows: 2 },
            )
        });
        let items = &mut grid.items;
        items.spans = vec![GridSpan::ONE; 4];
        items.placements = grid_placements(&items.spans, 2, 2).unwrap();
        let mut context = FailingMetrics { calls: 0, fail_at: 2 };
        let mut columns = Vec::new();
        assert_eq!(
            resolve_columns_into(&mut context, &grid, AvailableSpace::Unbounded, &mut columns),
            Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE)
        );
        assert_eq!(context.calls, 2);
        context.calls = 0;
        let mut rows = Vec::new();
        assert_eq!(
            resolve_rows_into(&mut context, &grid, AvailableSpace::Unbounded, &[12, 12], &mut rows),
            Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE)
        );
        assert_eq!(context.calls, 2);
    }

    /// A failure during replay must be returned even after the summary pass succeeded.
    #[test]
    fn scalar_track_replay_preserves_the_original_error() {
        for fail_at in [1, 3] {
            let mut calls = 0;
            let result = measured_tracks(&[TrackSize::Content; 2], 2, AvailableSpace::Unbounded, 0, |_| {
                calls += 1;
                match calls == fail_at {
                    true => Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE),
                    false => Ok(10),
                }
            });
            assert_eq!(result, Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE));
            assert_eq!(calls, fail_at);
        }
    }
}
