//! Admission for ordinary window rectangles and their manager-derived edits.

use crate::runtime::{Recti, Vec2i, boundary::copied_rect};
use neocogi_com_sdk::{NC_E_OUT_OF_RANGE, NcStatus};
use neocogi_ui::geometry::COORDINATE_LIMIT;

/// An ordinary outer allocation whose origin and maximum edges fit the UI coordinate domain.
#[derive(Clone, Copy)]
pub(crate) struct WindowRect(Recti);

impl WindowRect {
    /// Validates caller geometry before attachment or a rectangle edit.
    pub(crate) fn new(rect: neocogi_ui::Rect) -> Result<Self, NcStatus> {
        neocogi_ui::geometry::rectangle(rect)?;
        Ok(Self(Recti::new(rect.x, rect.y, rect.width, rect.height)))
    }

    /// Checks a manager-owned projection before it can become ordinary window geometry.
    pub(super) fn checked(rect: Recti) -> Result<Self, NcStatus> {
        Self::new(copied_rect(rect))
    }

    /// Returns the validated rectangle in the native traversal representation.
    pub(super) fn native(self) -> Recti {
        self.0
    }

    /// Moves by the requested delta while preserving the complete previously admitted extent.
    pub(super) fn moved(self, delta: Vec2i) -> Self {
        let mut rect = self.0;
        rect.x = rect.x.saturating_add(delta.x).clamp(-COORDINATE_LIMIT, COORDINATE_LIMIT - rect.width);
        rect.y = rect.y.saturating_add(delta.y).clamp(-COORDINATE_LIMIT, COORDINATE_LIMIT - rect.height);
        Self(rect)
    }

    /// Fits requested and minimum extents into the geometric remainder at the retained origin.
    pub(super) fn resized(self, width: Option<(i32, i32)>, height: Option<(i32, i32)>) -> Result<Self, NcStatus> {
        let mut rect = self.0;
        if let Some((requested, minimum)) = width {
            rect.width = Self::extent(rect.x, requested, minimum)?;
        }
        if let Some((requested, minimum)) = height {
            rect.height = Self::extent(rect.y, requested, minimum)?;
        }
        Ok(Self(rect))
    }

    /// Fits a temporary compact or measuring height to the current origin.
    pub(super) fn with_height(self, height: i32) -> Self {
        let mut rect = self.0;
        rect.height = height.clamp(0, COORDINATE_LIMIT - rect.y);
        Self(rect)
    }

    /// Recovers a saved expanded height, moving a compact window up if needed.
    pub(super) fn restore_height(self, height: i32) -> Self {
        let mut rect = self.0;
        let height = height.clamp(0, 2 * COORDINATE_LIMIT);
        rect.y = rect.y.min(COORDINATE_LIMIT - height);
        rect.height = height;
        Self(rect)
    }

    /// Refuses a minimum the caller cannot satisfy without moving the anchored edge.
    fn extent(origin: i32, requested: i32, minimum: i32) -> Result<i32, NcStatus> {
        let available = COORDINATE_LIMIT - origin;
        let minimum = minimum.max(0);
        if minimum > available {
            return Err(NC_E_OUT_OF_RANGE);
        }
        Ok(requested.clamp(minimum, available))
    }
}
