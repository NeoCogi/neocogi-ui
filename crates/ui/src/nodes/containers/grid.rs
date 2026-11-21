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

use core::ops::Range;

use crate::nodes::{AvailableSpace, Constraints, ContainerWidget, Dimensioni, MeasureCtx, Recti, TrackSize, Widget, WidgetPaintCtx};

use crate::nodes::layout::resolve_tracks_in_place;
use super::ContainerLayoutCtx;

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
/// Both phases use the same placement-driven solver. Columns resolve before rows because the
/// complete column span supplies the width constraint for wrapped content. Grid owns two vectors
/// of derived axis workspace. They may grow fallibly when a solve needs more tracks and retain
/// capacity on failure. Contents are rebuilt for each invocation, including across different
/// measurement and placement constraints.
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
    /// Derived track workspace reused by measurement and placement.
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

/// Retains capacity for two Grid axes. Values describe only the current successful solve.
#[derive(Default)]
struct GridLayout {
    /// Columns are resolved before deriving width-dependent row content.
    columns: GridAxis,
    /// Rows are resolved after child widths are available.
    rows: GridAxis,
}

impl GridLayout {
    /// Derives fresh axis extents under one invocation's constraints. Nothing is placed here.
    fn solve(
        &mut self,
        ctx: &mut impl GridMeasureCtx,
        constraints: Constraints,
        column_tracks: &[TrackSize],
        row_tracks: &[TrackSize],
        placements: &[GridPlacement],
    ) -> Result<Dimensioni, NcStatus> {
        let row_count = placements
            .iter()
            .map(|placement| placement.row_range().end)
            .max()
            .unwrap_or(0)
            .max(row_tracks.len())
            .max(1);
        self.columns.prepare(column_tracks.len().max(1))?;
        self.rows.prepare(row_count)?;

        let width = self.columns.resolve(
            ctx,
            constraints.width,
            column_tracks,
            placements,
            GridPlacement::column_range,
            |ctx, placement| Ok(ctx.measure_child(placement.child_index, Constraints::unbounded())?.width),
        )?;
        let columns = &self.columns;
        let height = self
            .rows
            .resolve(ctx, constraints.height, row_tracks, placements, GridPlacement::row_range, |ctx, placement| {
                let width = columns.span_extent(placement.column_range(), ctx.spacing());
                let bounds = Constraints::new(AvailableSpace::bounded(width), AvailableSpace::Unbounded);
                Ok(ctx.measure_child(placement.child_index, bounds)?.height)
            })?;
        Ok(Dimensioni::new(width, height))
    }

    /// Projects one accepted span into exact parent coordinates after both axes succeed.
    fn child_rect(&mut self, placement: GridPlacement, rect: Recti, spacing: i32) -> Recti {
        let x = rect.x.saturating_add(self.columns.offset(placement.column, spacing));
        let y = rect.y.saturating_add(self.rows.offset(placement.row, spacing));
        let width = self.columns.span_extent(placement.column_range(), spacing);
        let height = self.rows.span_extent(placement.row_range(), spacing);
        Recti::new(x, y, width, height)
    }
}

/// One axis reuses the same storage for intrinsic minima, resolved extents, and extent prefixes.
#[derive(Default)]
struct GridAxis {
    /// Active track entries plus spare retained capacity.
    extents: Vec<i32>,
    #[cfg(all(test, feature = "test-support"))]
    work: GridAxisWork,
}

/// Test-only counts at the loops and offset queries that do the production solver's work.
#[cfg(all(test, feature = "test-support"))]
#[derive(Default)]
struct GridAxisWork {
    /// Placements examined for axis contributions.
    placement_visits: usize,
    /// Track entries examined while sizing a child's span.
    span_track_visits: usize,
    /// Constant-time leading-offset lookups during child placement.
    offset_lookups: usize,
}

impl GridAxis {
    /// Reserves only space needed by the effective tracks and discards previous derived values.
    fn prepare(&mut self, count: usize) -> Result<(), NcStatus> {
        self.extents.clear();
        self.extents.try_reserve(count).map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_MEMORY)?;
        self.extents.resize(count, 0);
        #[cfg(all(test, feature = "test-support"))]
        {
            self.work = GridAxisWork::default();
        }
        Ok(())
    }

    /// Gathers each child's axis contribution once, then resolves and prefixes the whole axis.
    fn resolve<C: GridMeasureCtx>(
        &mut self,
        ctx: &mut C,
        available: AvailableSpace,
        tracks: &[TrackSize],
        placements: &[GridPlacement],
        span: impl Fn(GridPlacement) -> Range<usize>,
        mut measure: impl FnMut(&mut C, GridPlacement) -> Result<i32, NcStatus>,
    ) -> Result<i32, NcStatus> {
        let spacing = ctx.spacing();
        // Omitted tracks are Content, so only an entirely explicit axis can be all fixed.
        if tracks.len() != self.extents.len() || tracks.iter().any(|track| !matches!(track, TrackSize::Fixed(_))) {
            for placement in placements.iter().copied() {
                #[cfg(all(test, feature = "test-support"))]
                {
                    self.work.placement_visits += 1;
                }
                let span = span(placement);
                let mut covered = spacing.saturating_mul((span.len() - 1) as i32);
                let mut flexible = 0;
                for index in span.clone() {
                    #[cfg(all(test, feature = "test-support"))]
                    {
                        self.work.span_track_visits += 1;
                    }
                    match tracks.get(index) {
                        Some(TrackSize::Fixed(extent)) => covered = covered.saturating_add((*extent).max(0)),
                        _ => flexible += 1,
                    }
                }
                if flexible == 0 {
                    continue;
                }
                let deficit = measure(ctx, placement)?.saturating_sub(covered).max(0);
                let share = deficit / flexible;
                let remainder = deficit % flexible;
                let mut rank = 0;
                for index in span {
                    #[cfg(all(test, feature = "test-support"))]
                    {
                        self.work.span_track_visits += 1;
                    }
                    if !matches!(tracks.get(index), Some(TrackSize::Fixed(_))) {
                        let contribution = share + i32::from(rank < remainder);
                        self.extents[index] = self.extents[index].max(contribution);
                        rank += 1;
                    }
                }
            }
        }

        let extent = resolve_tracks_in_place(available, spacing, tracks, &mut self.extents)?;
        // Each nonnegative prefix fits within the checked total. Keep only track extents here:
        // a gap after the last track could overflow even when the complete axis fits.
        let mut prefix = 0;
        for track in &mut self.extents {
            prefix += *track;
            *track = prefix;
        }
        Ok(extent)
    }

    /// Extent before a track boundary, excluding gaps.
    fn prefix(&self, end: usize) -> i32 {
        end.checked_sub(1).map_or(0, |index| self.extents[index])
    }

    /// Offset before a track, including gaps between it and the preceding tracks.
    fn offset(&mut self, index: usize, spacing: i32) -> i32 {
        #[cfg(all(test, feature = "test-support"))]
        {
            self.work.offset_lookups += 1;
        }
        self.prefix(index) + spacing * index as i32
    }

    /// Extent of a span, including only its internal gaps.
    fn span_extent(&self, span: Range<usize>, spacing: i32) -> i32 {
        self.prefix(span.end) - self.prefix(span.start) + spacing * (span.len() - 1) as i32
    }
}

/// Shared child-measurement surface used by Grid measurement and placement.
trait GridMeasureCtx {
    /// Returns nonnegative spacing shared by both axis solvers.
    fn spacing(&self) -> i32;
    /// Returns a child preference or the unchanged service failure.
    fn measure_child(&mut self, index: usize, constraints: Constraints) -> Result<Dimensioni, NcStatus>;
}

impl GridMeasureCtx for MeasureCtx<'_> {
    /// Reads the appearance revision installed for this measurement pass.
    fn spacing(&self) -> i32 {
        self.skin().metrics().spacing.max(0)
    }

    /// Forwards failures without replacing missing geometry with zero.
    fn measure_child(&mut self, index: usize, constraints: Constraints) -> Result<Dimensioni, NcStatus> {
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
    fn measure_child(&mut self, index: usize, constraints: Constraints) -> Result<Dimensioni, NcStatus> {
        ContainerLayoutCtx::measure_child(self, index, constraints)
    }
}

impl ContainerWidget for Grid {
    /// Measures with the same solver used to place children under an exact allocation.
    fn measure(&mut self, ctx: &mut MeasureCtx<'_>, constraints: Constraints) -> Result<Dimensioni, NcStatus> {
        self.layout
            .solve(ctx, constraints, &self.column_tracks, &self.row_tracks, &self.items.placements)
    }

    /// Submits child rectangles only after both axes have resolved successfully.
    fn place(&mut self, ctx: &mut ContainerLayoutCtx<'_>, rect: Recti) -> Result<(), NcStatus> {
        let constraints = Constraints::bounded(Dimensioni::new(rect.width, rect.height));
        self.layout
            .solve(ctx, constraints, &self.column_tracks, &self.row_tracks, &self.items.placements)?;
        let spacing = ctx.spacing();
        for placement in self.items.placements.iter().copied() {
            ctx.layout_child(placement.child_index, self.layout.child_rect(placement, rect, spacing))?;
        }
        Ok(())
    }
}

impl Widget for Grid {
    fn paint(&self, _ctx: &mut WidgetPaintCtx<'_>) {}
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

impl GridPlacement {
    /// Effective columns previously checked by placement admission.
    fn column_range(self) -> Range<usize> {
        self.column..self.column + self.column_span
    }

    /// Effective rows previously checked by placement admission.
    fn row_range(self) -> Range<usize> {
        self.row..self.row + self.row_span
    }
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

    /// Measures controlled content and records the solver's actual constraints.
    struct TestMetrics<F> {
        spacing: i32,
        measure: F,
    }

    impl<F> GridMeasureCtx for TestMetrics<F>
    where
        F: FnMut(usize, Constraints) -> Result<Dimensioni, NcStatus>,
    {
        fn spacing(&self) -> i32 {
            self.spacing
        }

        fn measure_child(&mut self, index: usize, constraints: Constraints) -> Result<Dimensioni, NcStatus> {
            (self.measure)(index, constraints)
        }
    }

    /// Content cannot change a fixed axis, even when every cell is occupied.
    #[test]
    fn fixed_grid_skips_contributions_and_preserves_overflow_boundaries() {
        let placements = grid_placements(&[GridSpan::ONE; 1024], 32, 32).unwrap();
        let tracks = [TrackSize::Fixed(24); 32];
        let mut metrics = TestMetrics {
            spacing: 2,
            measure: |_, _| panic!("fixed track measured child content"),
        };
        let mut layout = GridLayout::default();
        let constraints = Constraints::bounded(Dimensioni::new(500, 400));
        let desired = layout.solve(&mut metrics, constraints, &tracks, &tracks, &placements).unwrap();
        assert_eq!((desired.width, desired.height), (830, 830));
        assert_eq!(layout.columns.work.placement_visits, 0);
        assert_eq!(layout.rows.work.placement_visits, 0);
        let last = layout.child_rect(placements[1023], Recti::new(1, 2, 500, 400), 2);
        assert_eq!((last.x, last.y, last.width, last.height), (807, 808, 24, 24));
    }

    /// A clamped span contributes once per axis and receives its full resolved width for wrapping.
    #[test]
    fn grid_mixed_tracks_keep_extent_and_wrapped_height() {
        let columns = [TrackSize::Fixed(8), TrackSize::Content, TrackSize::Flex(1.0), TrackSize::Flex(1.0)];
        let placements = grid_placements(&[GridSpan::new(8, 1)], columns.len(), 1).unwrap();
        let mut layout = GridLayout::default();
        for (available, widths, span_width) in [
            (AvailableSpace::Unbounded, [8, 6, 5, 5], 30),
            (AvailableSpace::bounded(27), [8, 6, 4, 3], 27),
            (AvailableSpace::bounded(0), [8, 6, 0, 0], 20),
        ] {
            let mut offered = Vec::new();
            let mut metrics = TestMetrics {
                spacing: 2,
                measure: |index, constraints: Constraints| {
                    offered.push((index, constraints));
                    let height = constraints.width.bound().map_or(0, |width| 60 - width);
                    Ok(Dimensioni::new(30, height))
                },
            };
            let constraints = Constraints::new(available, AvailableSpace::Unbounded);
            let desired = layout.solve(&mut metrics, constraints, &columns, &[], &placements).unwrap();
            assert_eq!((desired.width, desired.height), (span_width, 60 - span_width));
            assert_eq!(
                offered,
                [
                    (0, Constraints::unbounded()),
                    (0, Constraints::new(AvailableSpace::bounded(span_width), AvailableSpace::Unbounded))
                ]
            );
            for (index, width) in widths.into_iter().enumerate() {
                assert_eq!(layout.columns.span_extent(index..index + 1, 2), width);
            }
            let child = layout.child_rect(placements[0], Recti::new(10, 20, 0, 0), 2);
            assert_eq!((child.x, child.y, child.width, child.height), (10, 20, span_width, 60 - span_width));
        }
    }

    /// Different children may share track contributions even when their rectangles are disjoint.
    #[test]
    fn grid_keeps_the_per_track_maximum_for_tall_spans() {
        let placements = grid_placements(&[GridSpan::new(1, 3), GridSpan::ONE, GridSpan::new(1, 2)], 2, 3).unwrap();
        let columns = [TrackSize::Fixed(12), TrackSize::Content];
        let rows = [TrackSize::Fixed(4), TrackSize::Content, TrackSize::Content];
        let mut calls = Vec::new();
        let mut metrics = TestMetrics {
            spacing: 2,
            measure: |index, constraints: Constraints| {
                calls.push((index, constraints.width.bound()));
                Ok([Dimensioni::new(0, 21), Dimensioni::new(8, 0), Dimensioni::new(10, 19)][index])
            },
        };
        let mut layout = GridLayout::default();
        let desired = layout.solve(&mut metrics, Constraints::unbounded(), &columns, &rows, &placements).unwrap();
        assert_eq!((desired.width, desired.height), (24, 25));
        assert_eq!(calls, [(1, None), (2, None), (0, Some(12)), (2, Some(10))]);
        let last = layout.child_rect(placements[2], Recti::new(0, 0, 24, 25), 2);
        assert_eq!((last.x, last.y, last.width, last.height), (14, 6, 10, 19));
    }

    /// A fixed span makes no request. A bounded Flex span still observes failures.
    #[test]
    fn grid_skips_fixed_spans_inside_a_mixed_axis() {
        use neocogi_com_sdk::NC_E_INVALID_ARG;
        let placements = grid_placements(&[GridSpan::ONE; 2], 2, 1).unwrap();
        let columns = [TrackSize::Fixed(3), TrackSize::Flex(1.0)];
        let rows = [TrackSize::Fixed(2)];
        let mut metrics = TestMetrics {
            spacing: 1,
            measure: |index, constraints| {
                assert_eq!(index, 1);
                assert_eq!(constraints, Constraints::unbounded());
                Err(NC_E_INVALID_ARG)
            },
        };
        let mut layout = GridLayout::default();
        assert_eq!(
            layout
                .solve(&mut metrics, Constraints::bounded(Dimensioni::new(20, 20)), &columns, &rows, &placements)
                .err(),
            Some(NC_E_INVALID_ARG)
        );
    }

    /// The last track can start at the maximum representable offset. A terminal gap would overflow.
    #[test]
    fn grid_prefix_allows_exact_maximum_and_reports_axis_overflow() {
        use neocogi_com_sdk::NC_E_OUT_OF_RANGE;
        let placements = grid_placements(&[GridSpan::ONE; 2], 2, 1).unwrap();
        let mut metrics = TestMetrics {
            spacing: 1,
            measure: |_, _| panic!("fixed track measured child content"),
        };
        let mut layout = GridLayout::default();
        let mut columns = [TrackSize::Fixed(i32::MAX - 1), TrackSize::Fixed(0)];
        let rows = [TrackSize::Fixed(1)];
        let desired = layout.solve(&mut metrics, Constraints::unbounded(), &columns, &rows, &placements).unwrap();
        assert_eq!((desired.width, desired.height), (i32::MAX, 1));
        let last = layout.child_rect(placements[1], Recti::new(0, 0, 1, 1), 1);
        assert_eq!((last.x, last.y, last.width, last.height), (i32::MAX, 0, 0, 1));
        columns[0] = TrackSize::Fixed(i32::MAX);
        assert_eq!(
            layout.solve(&mut metrics, Constraints::unbounded(), &columns, &rows, &placements).err(),
            Some(NC_E_OUT_OF_RANGE)
        );
    }

    /// Each axis stops at the first failing child in placement order and retries from clean minima.
    #[test]
    fn grid_solver_preserves_child_errors_and_rebuilds_after_failure() {
        use neocogi_com_sdk::NC_E_OUT_OF_RANGE;
        let placements = grid_placements(&[GridSpan::ONE; 4], 2, 2).unwrap();
        let tracks = [TrackSize::Content; 2];
        for fail_at_bounded_width in [false, true] {
            let mut calls = Vec::new();
            let mut metrics = TestMetrics {
                spacing: 0,
                measure: |index, constraints: Constraints| {
                    let bounded = constraints.width.bound().is_some();
                    calls.push((index, bounded));
                    if index == 1 && bounded == fail_at_bounded_width {
                        return Err(NC_E_OUT_OF_RANGE);
                    }
                    Ok(Dimensioni::new(200, 300))
                },
            };
            let mut layout = GridLayout::default();
            assert_eq!(
                layout.solve(&mut metrics, Constraints::unbounded(), &tracks, &tracks, &placements).err(),
                Some(NC_E_OUT_OF_RANGE)
            );
            let expected: &[_] = if fail_at_bounded_width {
                &[(0, false), (1, false), (2, false), (3, false), (0, true), (1, true)]
            } else {
                &[(0, false), (1, false)]
            };
            assert_eq!(calls.as_slice(), expected);
            let mut retry = TestMetrics {
                spacing: 0,
                measure: |_, _| Ok(Dimensioni::new(4, 6)),
            };
            let desired = layout.solve(&mut retry, Constraints::unbounded(), &tracks, &tracks, &placements).unwrap();
            assert_eq!((desired.width, desired.height), (8, 12));
        }
    }

    /// The reported workload makes linear solver visits and uses no new allocations on a real re-solve.
    #[test]
    fn grid_content_work_scales_with_placements_and_reuses_warm_workspace() {
        use crate::test_allocator::AllocationMeasurement;
        for count in [128, 256, 512, 1024] {
            let placements = grid_placements(&vec![GridSpan::ONE; count], 1, count).unwrap();
            let columns = [TrackSize::Content];
            let mut layout = GridLayout::default();
            let mut metrics = TestMetrics {
                spacing: 2,
                measure: |_, _| Ok(Dimensioni::new(12, 8)),
            };
            layout.solve(&mut metrics, Constraints::unbounded(), &columns, &[], &placements).unwrap();
            let allocation = Recti::new(0, 0, 300, 300);
            let measured = AllocationMeasurement::begin();
            let desired = layout.solve(&mut metrics, Constraints::bounded(Dimensioni::new(300, 300)), &columns, &[], &placements);
            let mut last = allocation;
            for placement in placements.iter().copied() {
                last = layout.child_rect(placement, allocation, 2);
            }
            let allocations = measured.finish();
            assert_eq!(allocations.events, 0);
            let desired = desired.unwrap();
            assert_eq!((desired.width, desired.height), (12, count as i32 * 10 - 2));
            assert_eq!(last.y, (count as i32 - 1) * 10);
            for axis in [&layout.columns, &layout.rows] {
                assert_eq!(axis.work.placement_visits, count);
                assert_eq!(axis.work.span_track_visits, 2 * count);
                assert_eq!(axis.work.offset_lookups, count);
            }
        }
    }
}
