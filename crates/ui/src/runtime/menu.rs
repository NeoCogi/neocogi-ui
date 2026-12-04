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

//! Compact declarative window menus.
//!
//! A menu bar is consumed into one manager-owned surface for the bar and one surface for each popup.
//! Each [`MenuSurface`] is a concrete one-level container whose row values are its direct children;
//! it measures, hit-tests, anchors, and paints those children from the same data. There is no
//! per-row widget subtree, interaction node, or three-cell presentation tree. Keyboard focus is the
//! manager's active surface identity plus that container's selected direct-child slot.

use std::fmt;

use neocogi_ui::support::text_layout::content_height;
use neocogi_ui::support::scroll::{ScrollbarAxis, ScrollbarGeometry, ScrollbarPart, ScrollbarStyle, paint_scrollbar, scrollbar_max_scroll};
use crate::runtime::math::clamp_i64_to_i32;
use crate::runtime::math::RectExt;
use crate::runtime::{
    AtlasHandle, Color, Dimensioni, FontRef, FontRole, MenuRole, MenuState, MouseButton, Recti, Skin, UiInputEvent, Vec2i, WidgetOption, WidgetPaintCtx,
};

#[cfg(all(test, feature = "test-support"))]
mod tests;

/// Smallest marker column that can contain the atlas-independent radio fallback.
const MIN_MARKER_COLUMN_WIDTH: i32 = 3;

/// Initial presentation cap used by the authoritative core model and its installed panels.
pub(crate) const DEFAULT_CHOICE_VISIBLE_ITEMS: u32 = 10;

/// Visual state displayed in the optional marker gutter of one menu item.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum MenuItemMark {
    /// The item has no persistent marker role.
    None,
    /// A checkable item whose boolean controls check-glyph visibility.
    Checked(bool),
    /// A radio item whose boolean controls selection-marker visibility.
    Radio(bool),
}

/// One-shot construction input for a concrete menu item.
#[derive(Clone)]
pub struct MenuItemParameters {
    /// Initial user-visible label.
    pub label: String,
    /// Whether the item initially accepts pointer or keyboard submission.
    pub enabled: bool,
    /// Initial check or radio presentation.
    pub mark: MenuItemMark,
    /// Presentation-only accelerator text aligned at the right edge.
    pub shortcut_hint: Option<String>,
    /// Font used by both the label and accelerator text.
    pub font: FontRef,
}

impl MenuItemParameters {
    /// Creates an enabled, unmarked item without a shortcut hint.
    pub fn new(label: impl Into<String>) -> Self {
        // Keep defaults explicit so adding a field cannot silently change the public constructor.
        Self {
            label: label.into(),
            enabled: true,
            mark: MenuItemMark::None,
            shortcut_hint: None,
            font: FontRef::Role(FontRole::Body),
        }
    }

    /// Replaces the initial enabled state.
    #[cfg(all(test, feature = "test-support"))]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        // Builder methods mutate only the not-yet-shared declaration value.
        self.enabled = enabled;
        self
    }

    /// Makes the item initially disabled.
    #[cfg(all(test, feature = "test-support"))]
    pub const fn disabled(self) -> Self {
        // Delegate to the general builder so initialization has one implementation.
        self.enabled(false)
    }

    /// Adds presentation-only accelerator text such as `Ctrl+O`.
    ///
    /// This does not register a keyboard shortcut or submit the item from keyboard input.
    #[cfg(all(test, feature = "test-support"))]
    pub fn shortcut_hint(mut self, shortcut_hint: impl Into<String>) -> Self {
        // Store display text only; application shortcut policy remains outside menu presentation.
        self.shortcut_hint = Some(shortcut_hint.into());
        self
    }
}

/// Failure reported when a [`Ui`](crate::runtime::Ui) cannot resolve one menu-item capability.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum MenuItemAccessError {
    /// The item is unmounted, belongs to another UI manager, or has been destroyed.
    UnknownItem,
}

impl fmt::Display for MenuItemAccessError {
    /// Describes why the requested menu-item capability could not be resolved.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Keep the message independent of private item identities: those values are intentionally
        // process-local implementation details and would not help an application recover.
        match self {
            Self::UnknownItem => f.write_str("the menu item is unmounted, destroyed, or belongs to another Context"),
        }
    }
}

/// Marks menu-item lookup failures as leaf errors with no lower-level cause.
///
/// Resolution is a direct identity lookup, so every failure is completely represented by this
/// enum rather than wrapping a backend, allocation, or transport error.
impl std::error::Error for MenuItemAccessError {}

/// Verifies the complete public formatting and error-chain contract for menu-item lookup errors.
#[cfg(all(test, feature = "test-support"))]
mod menu_item_access_error_tests {
    use super::MenuItemAccessError;

    /// Confirms that the error remains usable through the standard error trait.
    fn assert_standard_error<T: std::error::Error>() {}

    /// Covers the stable diagnostic text for every concrete lookup failure.
    #[test]
    fn display_describes_every_variant() {
        // Keep the expected text next to the sole variant so adding another failure requires an
        // explicit message instead of inheriting an opaque debug representation.
        let cases = [(
            MenuItemAccessError::UnknownItem,
            "the menu item is unmounted, destroyed, or belongs to another Context",
        )];

        for (error, expected) in cases {
            assert_eq!(error.to_string(), expected);
        }
    }

    /// Covers the standard error implementation and this leaf error's empty source chain.
    #[test]
    fn error_contract_has_no_hidden_source() {
        // Menu-item lookup performs no fallible lower-level operation, so exposing a fabricated
        // source would make callers infer a causal error that does not exist.
        assert_standard_error::<MenuItemAccessError>();
        let error = MenuItemAccessError::UnknownItem;
        assert!(std::error::Error::source(&error).is_none());
    }
}

/// Process-unique identity for one concrete actionable menu item.
///
/// The value is allocated with the declaration and moves unchanged into its eventual menu surface.
/// It is separate from submission delivery, so releasing or reusing an event-port allocation cannot
/// redirect later presentation access through [`crate::runtime::Ui::menu_item`].
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
#[repr(transparent)]
pub(crate) struct MenuItemId(
    /// Shared non-reused value hidden behind the menu-item-specific type boundary.
    crate::runtime::identity::ProcessUniqueId,
);

impl MenuItemId {
    /// Allocates one item key that cannot collide across Contexts or later declarations.
    fn allocate() -> Self {
        // Allocate before constructing either the record or handle so both receive the exact same
        // immutable identity at their sole pairing boundary.
        Self(crate::runtime::identity::ProcessUniqueId::allocate())
    }
}

/// Concrete semantic record owned by a declaration and then by exactly one menu surface.
pub(crate) struct MenuItemRecord {
    /// COM-origin capability retained by the semantic row owner until removal.
    /// The capability points back only weakly, so this introduces no ownership cycle.
    pub(crate) origin: Option<neocogi_com_sdk::ComPtr<neocogi_ui::abi::core::IMenuItemAbi>>,
    /// Process-unique identity preserved across the declaration-to-surface ownership transfer.
    id: MenuItemId,
    /// Mutable presentation and interaction values stored without a second mirror type.
    pub(crate) parameters: MenuItemParameters,
    /// Installed concrete activation receiver; no pending messages belong to the item.
    pub(crate) submitted_event: neocogi_ui::abi::core::EventPort,
}

/// Uniquely owned declaration value for one actionable menu row.
///
/// Move this value into [`Menu::item`]. Keep the separately returned [`MenuItemHandle`] when the
/// application needs to change live presentation state after mounting into a surface.
pub struct MenuItem {
    /// Sole semantic owner until this declaration moves into a manager-owned menu surface.
    pub(crate) record: MenuItemRecord,
}

impl MenuItem {
    /// Creates one uniquely owned item declaration and its non-owning application capability.
    pub fn create(parameters: MenuItemParameters, queue: Option<neocogi_ui::abi::core::EventPort>) -> (MenuItemHandle, Self) {
        // The record owns its optional destination through declaration-to-surface transfer;
        // its handle needs only the stable identity used for checked lookup.
        let id = MenuItemId::allocate();
        let submitted_event = queue.unwrap_or_default();
        let handle = MenuItemHandle::new(id);
        let item = Self {
            record: MenuItemRecord {
                id,
                parameters,
                submitted_event,
                origin: None,
            },
        };
        (handle, item)
    }
}

/// Stable lookup identity; the manager or declaration owns all presentation and delivery state.
#[derive(Clone)]
pub struct MenuItemHandle {
    /// Process-unique identity; never reused or derived from a receiver allocation.
    id: MenuItemId,
}
impl MenuItemHandle {
    /// Captures the identity allocated by the sole semantic owner.
    fn new(id: MenuItemId) -> Self {
        Self { id }
    }
    /// Selects the authoritative record without retaining its owner.
    pub(crate) const fn id(&self) -> MenuItemId {
        self.id
    }
}
impl fmt::Debug for MenuItemHandle {
    /// Keeps the private process-local key out of public diagnostics.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MenuItemHandle").finish_non_exhaustive()
    }
}

/// Complete declarative menu bar installed intrinsically into one window.
pub struct MenuBar {
    /// Top-level menus retained in left-to-right heading order.
    menus: Vec<Menu>,
}

impl MenuBar {
    /// Creates a bar from uniquely owned top-level menu descriptions.
    pub fn new(menus: impl IntoIterator<Item = Menu>) -> Result<Self, neocogi_com_sdk::NcStatus> {
        let mut remaining = neocogi_ui::MAX_MENU_ENTRIES;
        let mut result = Vec::new();
        for menu in menus {
            remaining = remaining.checked_sub(1).ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
            visit_menu(&menu, 2, &mut remaining)?;
            result.push(menu);
        }
        Ok(Self { menus: result })
    }

    /// Transfers the uniquely owned top-level declarations to window registration.
    pub(crate) fn into_menus(self) -> Vec<Menu> {
        // The manager consumes this vector directly into forest nodes without an intermediate
        // compiled hierarchy or numeric menu namespace.
        self.menus
    }
}

/// One menu declaration used as a bar heading, submenu, or standalone popup menu.
pub struct Menu {
    /// User-visible heading/submenu label, or diagnostic name for a standalone popup menu.
    pub(crate) label: String,
    /// Ordered logical entries transferred into compact popup leaves.
    pub(crate) entries: Vec<MenuEntry>,
}

impl Menu {
    /// Creates an empty menu with the supplied heading, submenu label, or popup name.
    pub fn new(label: impl Into<String>) -> Self {
        // Entries remain declaration data until a window or standalone popup consumes the menu.
        Self { label: label.into(), entries: Vec::new() }
    }

    /// Validates the sole tree before registration or an append; no mirrored count is retained.
    pub(crate) fn validate_limits(&self) -> Result<usize, neocogi_com_sdk::NcStatus> {
        let mut remaining = neocogi_ui::MAX_MENU_ENTRIES;
        visit_menu(self, 1, &mut remaining)?;
        Ok(neocogi_ui::MAX_MENU_ENTRIES - remaining)
    }

    /// Separates the parent-facing label from the rows consumed by one popup surface.
    pub(crate) fn into_parts(self) -> (String, Vec<MenuEntry>) {
        // Moving both values lets the manager install labels and rows without cloning declaration
        // strings or retaining a second recursive topology.
        (self.label, self.entries)
    }
}

/// Counts authoritative rows with a bounded recursion depth before descending into each branch.
fn visit_menu(menu: &Menu, depth: usize, remaining: &mut usize) -> Result<(), neocogi_com_sdk::NcStatus> {
    if depth > neocogi_ui::MAX_MENU_DEPTH {
        return Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE);
    }
    for entry in &menu.entries {
        *remaining = remaining.checked_sub(1).ok_or(neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
        if let MenuEntry::Submenu(child) = entry {
            visit_menu(child, depth + 1, remaining)?;
        }
    }
    Ok(())
}

/// One ordered logical row in a declarative menu.
pub(crate) enum MenuEntry {
    /// Application-authored actionable item.
    Item(MenuItem),
    /// Selection-oriented leaf used by combo and other choice-menu composites.
    Choice {
        /// Stable semantic identity independent from label or tree position.
        id: u64,
        /// Immutable label snapshot replaced with the complete owning choice model.
        label: String,
    },
    /// Explicit visual rule.
    Separator,
    /// Recursively owned child menu opened from this row.
    Submenu(Menu),
}

/// Compact runtime representation of one bar heading or popup row.
pub(crate) enum MenuSlot {
    /// Concrete live item record owned directly by this row.
    Item(MenuItemRecord),
    /// One stable leaf choice in a selection-oriented popup menu.
    Choice {
        /// Identity published to the owning composite when this leaf is activated.
        id: u64,
        /// Immutable display snapshot replaced atomically with the choice model.
        label: String,
        /// Whether pointer and keyboard input may activate this choice.
        enabled: bool,
    },
    /// Non-interactive visual rule.
    Separator,
    /// Label whose child popup is resolved from the surface forest's direct edges.
    Branch {
        /// Immutable user-visible branch label.
        label: String,
    },
}

/// Policy attached to a compact menu surface independently of its popup placement.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
enum MenuMode {
    /// Ordinary application commands publish their individual item events.
    Commands,
    /// A choice menu retains its committed value separately from transient input targets.
    Choices {
        /// Last value committed by the owner; absence is never confused with leaf zero.
        committed: Option<u64>,
        /// Leaf submitted during the current input sweep, consumed at the next checked boundary.
        submitted: Option<u64>,
    },
}

/// Semantic action produced by pointer or keyboard interaction with one menu slot.
pub(crate) enum MenuAction {
    /// Open, toggle, or replace the child attached to this local branch slot.
    OpenSlot(usize),
    /// Replace the open child with the hovered branch while menu hot-tracking is active.
    HoverOpenSlot(usize),
    /// Close the open child branch after hovering a direct non-branch sibling.
    HoverCloseChild,
    /// Submit one enabled row and close the active path in the manager.
    SubmitSlot(usize),
}

/// A compact row's full content position; aggregate heights never narrow to screen units.
#[derive(Clone, Copy, Eq, PartialEq)]
struct MenuRowBounds {
    /// Local horizontal position, including the panel inset.
    x: i32,
    /// Full vertical position before viewport translation.
    y: i64,
    /// Allocated row width, excluding the scrollbar gutter.
    width: i32,
    /// Measured positive row height.
    height: i32,
}

impl MenuRowBounds {
    /// Builds one retained row value without a second geometry tree.
    fn new(x: i32, y: impl Into<i64>, width: i32, height: i32) -> Self {
        Self { x, y: y.into(), width, height }
    }

    /// Narrows only after subtracting the full-content scroll offset.
    fn local_rect(self, offset: i64, origin_y: i32) -> Recti {
        Recti::new(self.x, clamp_i64_to_i32(self.y - offset + i64::from(origin_y)), self.width, self.height)
    }
}

/// Exclusive menu gesture ownership; row activation and scrollbar drag are distinct.
#[derive(Clone, Copy, Default)]
enum MenuCapture {
    /// No physical gesture belongs to this menu.
    #[default]
    None,
    /// Swallow the remaining tail of a press-only row gesture.
    Row,
    /// Drag from the initial pointer/offset, avoiding accumulated snapping error.
    Scrollbar {
        /// Initial pointer in the menu's local coordinates.
        start: Vec2i,
        /// Full content offset at the beginning of this physical drag.
        offset: i64,
    },
    /// One arrow button owns pressed artwork through release without becoming a thumb drag.
    ScrollbarButton(ScrollbarPart),
}

/// Shared output of menu measurement, hit testing, anchoring, and paint geometry.
#[derive(Default)]
struct MenuSurfaceLayout {
    /// Preferred content extent.
    size: Dimensioni,
    /// Heading or row rectangles in declaration order.
    slots: Vec<MenuRowBounds>,
    /// Width before the shared control-text region in popup rows.
    marker_width: i32,
    /// Intrinsic popup row width before an owner may constrain its exact horizontal extent.
    intrinsic_row_width: i32,
    /// Popup panel chrome measured in the same style revision as the rows.
    insets: crate::runtime::SliceInsets,
    /// Cross-axis scrollbar width, reserved only for actual overflow.
    scrollbar_width: i32,
    /// Arrow and scroll-box policy captured with the measured row geometry.
    scroll_style: ScrollbarStyle,
}

/// Manager-owned concrete presentation for one complete menu bar or popup.
pub(crate) struct MenuSurface {
    /// Bar headings or popup rows owned directly by this surface.
    rows: Vec<MenuSlot>,
    /// Whether leaf activation publishes a command or reports a typed choice to its owner.
    mode: MenuMode,
    /// Whether rows flow vertically and paint popup-only marker and arrow decoration.
    popup: bool,
    /// Slot currently under the pointer, or `None` when no logical row is hovered.
    ///
    /// Absence is represented structurally so no valid future slot index can collide with an
    /// out-of-band sentinel value.
    hovered_slot: Option<usize>,
    /// Direct child selected while this menu container is the active keyboard surface.
    ///
    /// Pointer hover stays independent so closing the scope can restore ordinary hover rendering
    /// without reconstructing either state from the other.
    keyboard_slot: Option<usize>,
    /// Slot whose child popup belongs to the active path, or `None` when this surface has no open
    /// child.
    ///
    /// This is paint-only state: popup ownership and the authoritative active path remain in the
    /// window manager.
    open_slot: Option<usize>,
    /// Whether this surface consumed the current left-button gesture.
    ///
    /// The manager uses this exhaustive gesture state to keep drag/release away from application trees.
    /// Pointer actions remain press-only, while manager-owned keyboard selection is independent.
    capture: MenuCapture,
    /// Single full-content offset, independent of the screen coordinate domain.
    offset_y: i64,
    /// Committed local row clip; excludes panel chrome and scrollbar gutter.
    viewport: Recti,
    /// Single committed track/range mapping; absent when no usable track is required.
    scrollbar: Option<ScrollbarGeometry>,
    /// Installed choice policy; commands have no item-count cap.
    max_visible_items: Option<u32>,
    /// Reveal is requested by navigation/open, never by an ordinary repaint.
    reveal_pending: bool,
    /// Selected row as of the most recent placed geometry, independent of measurement caches.
    placed_candidate: Option<(usize, MenuRowBounds)>,
    /// Screen-space content rectangle assigned during the latest layout commit.
    rect: Recti,
    /// Screen-space viewport clip shared by hit testing and paint.
    clip: Recti,
    /// Latest local geometry shared by update, anchoring, and paint.
    geometry: MenuSurfaceLayout,
}

/// The placement-dependent menu state that can be restored without touching its row model.
pub(crate) struct MenuPlacement {
    /// Screen rectangle and its inherited clip.
    rect: Recti,
    clip: Recti,
    /// Local row viewport and mapping to the scrollbar.
    viewport: Recti,
    scrollbar: Option<ScrollbarGeometry>,
    offset_y: i64,
    /// A successful placement consumes a reveal request and may revoke a gesture.
    reveal_pending: bool,
    placed_candidate: Option<(usize, MenuRowBounds)>,
    capture: MenuCapture,
    hovered_slot: Option<usize>,
}

impl MenuSurface {
    /// Copies placed values before an enclosing layout proposes a new allocation.
    pub(crate) fn placement(&self) -> MenuPlacement {
        MenuPlacement {
            rect: self.rect,
            clip: self.clip,
            viewport: self.viewport,
            scrollbar: self.scrollbar,
            offset_y: self.offset_y,
            reveal_pending: self.reveal_pending,
            placed_candidate: self.placed_candidate,
            capture: self.capture,
            hovered_slot: self.hovered_slot,
        }
    }

    /// Restores placed projections without callbacks or rebuilding rows.
    pub(crate) fn restore_placement(&mut self, next: MenuPlacement) {
        self.rect = next.rect;
        self.clip = next.clip;
        self.viewport = next.viewport;
        self.scrollbar = next.scrollbar;
        self.offset_y = next.offset_y;
        self.reveal_pending = next.reveal_pending;
        self.placed_candidate = next.placed_candidate;
        self.capture = next.capture;
        self.hovered_slot = next.hovered_slot;
    }
    /// Creates one compact concrete presentation surface.
    pub(crate) fn new(rows: Vec<MenuSlot>, popup: bool) -> Self {
        debug_assert!(
            rows.len() <= neocogi_ui::MAX_MENU_ENTRIES,
            "menu rows were admitted before surface construction"
        );
        // Geometry and transient pointer state begin empty and become authoritative during layout.
        Self {
            rows,
            mode: MenuMode::Commands,
            popup,
            hovered_slot: None,
            keyboard_slot: None,
            open_slot: None,
            capture: MenuCapture::None,
            offset_y: 0,
            viewport: Recti::default(),
            scrollbar: None,
            max_visible_items: None,
            reveal_pending: false,
            placed_candidate: None,
            rect: Recti::default(),
            clip: Recti::default(),
            geometry: MenuSurfaceLayout::default(),
        }
    }

    /// Creates a selection-oriented popup over the same row geometry and submenu policy.
    pub(crate) fn choices(rows: Vec<MenuSlot>, committed: Option<u64>) -> Self {
        let mut surface = Self::new(rows, true);
        surface.mode = MenuMode::Choices { committed, submitted: None };
        surface.max_visible_items = Some(DEFAULT_CHOICE_VISIBLE_ITEMS);
        surface.reveal_pending = true;
        surface.keyboard_slot = surface
            .rows
            .iter()
            .position(|row| matches!(row, MenuSlot::Choice { id, enabled: true, .. } if Some(*id) == committed));
        surface
    }

    /// Replaces a complete choice snapshot while preserving unrelated pointer and keyboard state.
    pub(crate) fn replace_choices(&mut self, rows: Vec<MenuSlot>, committed: Option<u64>) -> bool {
        let MenuMode::Choices { committed: current, submitted } = &mut self.mode else {
            return false;
        };
        *current = committed;
        *submitted = None;
        self.rows = rows;
        self.hovered_slot = None;
        self.keyboard_slot = self
            .rows
            .iter()
            .position(|row| matches!(row, MenuSlot::Choice { id, enabled: true, .. } if Some(*id) == committed));
        self.geometry = MenuSurfaceLayout::default();
        self.placed_candidate = None;
        self.capture = MenuCapture::None;
        self.reveal_pending = true;
        true
    }

    /// Takes one leaf submission after routing has released every surface and input borrow.
    pub(crate) fn take_choice_submission(&mut self) -> Option<u64> {
        match &mut self.mode {
            MenuMode::Choices { submitted, .. } => submitted.take(),
            MenuMode::Commands => None,
        }
    }

    /// Resets a choice popup's transient input targets from its committed value before reopening.
    pub(crate) fn prepare_choices(&mut self) -> bool {
        let MenuMode::Choices { committed, .. } = self.mode else { return false };
        self.hovered_slot = None;
        self.keyboard_slot = self
            .rows
            .iter()
            .position(|row| matches!(row, MenuSlot::Choice { id, enabled: true, .. } if Some(*id) == committed));
        self.capture = MenuCapture::None;
        self.reveal_pending = true;
        if self.keyboard_slot.is_none() {
            self.focus_first();
        }
        true
    }

    /// Returns the local committed leaf slot after choice preparation, if this surface owns it.
    pub(crate) fn committed_choice_slot(&self) -> Option<usize> {
        let MenuMode::Choices { committed: Some(committed), .. } = self.mode else {
            return None;
        };
        self.rows
            .iter()
            .position(|row| matches!(row, MenuSlot::Choice { id, enabled: true, .. } if *id == committed))
    }

    /// Resolves choice emphasis with pointer hover, keyboard focus, and commitment in that order.
    fn highlighted_choice_slot(&self) -> Option<usize> {
        let MenuMode::Choices { committed, .. } = self.mode else { return None };
        match (self.hovered_slot, self.keyboard_slot, committed) {
            (Some(slot), _, _) | (None, Some(slot), _) => Some(slot),
            (None, None, Some(id)) => self
                .rows
                .iter()
                .position(|row| matches!(row, MenuSlot::Choice { id: candidate, .. } if *candidate == id)),
            (None, None, None) => None,
        }
    }

    /// Returns this surface's intrinsic menu extent and refreshes local slot geometry.
    pub(crate) fn measure(&mut self, style: &Skin, atlas: &AtlasHandle) -> Dimensioni {
        // Menus deliberately keep intrinsic row geometry. Root layout stretches only the bar's
        // assigned width, while popup outer auto-size consumes this exact preferred size. Moving
        // the old slot vector into the helper retains its allocation across committed layouts.
        let preserve_candidate = self.placed_candidate_visible();
        let slots = std::mem::take(&mut self.geometry.slots);
        self.geometry = if self.popup {
            layout_popup(&self.rows, style, atlas, self.panel_role(), slots)
        } else {
            layout_bar(&self.rows, style, atlas, slots)
        };
        if let Some(limit) = self.max_visible_items {
            // Branch artwork and text share one uniform choice-panel row height.
            let height = self.geometry.slots.iter().map(|row| row.height).max().unwrap_or(0);
            for (index, row) in self.geometry.slots.iter_mut().enumerate() {
                row.y = index as i64 * i64::from(height);
                row.height = height;
            }
            let visible = self.geometry.slots.len().min(limit as usize);
            self.geometry.size.height = clamp_i64_to_i32(visible as i64 * i64::from(height) + i64::from(self.geometry.insets.vertical_extent()));
        }
        if preserve_candidate && self.placed_candidate != self.measured_candidate() {
            self.reveal_pending = true;
        }
        self.geometry.size.width = self.width_for_height(self.geometry.size.height);
        self.geometry.size
    }

    /// Computes one local body and scrollbar gutter for both cascade fitting and layout.
    fn body_for_size(&self, size: Dimensioni) -> (Recti, i32) {
        let insets = self.geometry.insets;
        let body_height = size.height.saturating_sub(insets.vertical_extent()).max(0);
        let overflow = self.content_height() > i64::from(body_height);
        let gutter = if self.popup && overflow && body_height > 0 {
            self.geometry
                .scrollbar_width
                .min(size.width.saturating_sub(insets.horizontal_extent()).saturating_sub(1).max(0))
        } else {
            0
        };
        let body = if self.popup {
            Recti::new(
                insets.left,
                insets.top,
                size.width.saturating_sub(insets.horizontal_extent()).saturating_sub(gutter).max(0),
                body_height,
            )
        } else {
            Recti::new(0, 0, size.width.max(0), size.height.max(0))
        };
        (body, gutter)
    }

    /// A candidate allocation is usable when the same projection as layout admits a body.
    pub(crate) fn has_body_at_size(&self, size: Dimensioni) -> bool {
        let (body, _) = self.body_for_size(size);
        body.width > 0 && body.height > 0
    }

    /// Commits one screen-space allocation without changing intrinsic slot rectangles.
    pub(crate) fn layout(&mut self, rect: Recti, viewport: Recti) {
        // Slots remain local so the same cached values feed painting and relational anchors. The bar
        // may be wider than its headings; popup surfaces retain their measured intrinsic allocation.
        let previous_rect = self.rect;
        let previous_scrollbar = self.scrollbar;
        self.rect = rect;
        self.clip = viewport;
        let preserve_candidate = self.placed_candidate_visible();
        let previous_height = self.viewport.height;
        let (body, gutter) = self.body_for_size(Dimensioni::new(rect.width, rect.height));
        self.viewport = body;
        self.set_offset(self.offset_y);
        if std::mem::take(&mut self.reveal_pending) || (preserve_candidate && previous_height != self.viewport.height) {
            self.reveal_candidate();
        }
        self.scrollbar = (gutter > 0).then(|| {
            ScrollbarGeometry::new(
                ScrollbarAxis::Vertical,
                Recti::new(body.x.saturating_add(body.width), body.y, gutter, body.height),
                body.height,
                self.content_height(),
                self.offset_y,
                self.geometry.scroll_style,
            )
        });
        // A changed track/range invalidates this physical drag. The forest observes
        // the capture transition and consumes its remaining drag/release tail.
        let drag_geometry = |bar: ScrollbarGeometry| {
            let track = bar.track();
            (track.x, track.y, track.width, track.height, bar.thumb().height, bar.max_offset())
        };
        if matches!(self.capture, MenuCapture::Scrollbar { .. })
            && ((previous_rect.x, previous_rect.y) != (rect.x, rect.y) || previous_scrollbar.map(drag_geometry) != self.scrollbar.map(drag_geometry))
        {
            self.capture = MenuCapture::None;
        }
        self.placed_candidate = self.measured_candidate();
    }

    /// Installs presentation policy without rebuilding rows or disturbing selection/capture.
    pub(crate) fn set_visible_limit(&mut self, count: u32) -> bool {
        debug_assert!(count > 0, "the core state admits positive visible limits");
        if self.max_visible_items.is_none() || self.max_visible_items == Some(count) {
            return false;
        }
        self.max_visible_items = Some(count);
        true
    }

    /// Selects the shell appearance once for both layout and painting.
    fn panel_role(&self) -> MenuRole {
        if !self.popup {
            MenuRole::Bar
        } else if self.is_choice() {
            MenuRole::ChoicePopup
        } else {
            MenuRole::Popup
        }
    }

    /// Whether the creating trigger fixes this choice panel's outer width.
    pub(crate) fn is_choice(&self) -> bool {
        self.max_visible_items.is_some()
    }

    /// Full aggregate body height; no screen-sized cache truncates trailing rows.
    fn content_height(&self) -> i64 {
        self.geometry.slots.last().map_or(0, |row| row.y + i64::from(row.height))
    }

    /// Natural width plus a gutter iff this particular allocation actually overflows.
    pub(crate) fn width_for_height(&self, height: i32) -> i32 {
        if !self.popup {
            return self.geometry.size.width;
        }
        let body = height.saturating_sub(self.geometry.insets.vertical_extent()).max(0);
        self.geometry
            .intrinsic_row_width
            .saturating_add(self.geometry.insets.horizontal_extent())
            .saturating_add(if self.content_height() > i64::from(body) {
                self.geometry.scrollbar_width
            } else {
                0
            })
    }

    /// Fits complete choice rows, allowing a positive partial body only in a physically tiny frame.
    pub(crate) fn fit_height(&self, available: i32) -> i32 {
        let chrome = self.geometry.insets.vertical_extent();
        let body = available.saturating_sub(chrome).max(0);
        let row = self.geometry.slots.first().map_or(0, |row| row.height);
        if self.max_visible_items.is_some() && row > 0 && body >= row {
            chrome.saturating_add(body / row * row)
        } else {
            available.max(0)
        }
    }

    /// Smallest complete body needed before relaxing the preferred external line clearance.
    pub(crate) fn minimum_height(&self) -> i32 {
        self.rows
            .iter()
            .zip(&self.geometry.slots)
            .filter(|(entry, _)| !matches!(entry, MenuSlot::Separator))
            .map(|(_, row)| row.height)
            .min()
            .unwrap_or(0)
            .saturating_add(self.geometry.insets.vertical_extent())
    }

    /// Clamps and snaps one full-content offset. Painting cannot change this state.
    fn set_offset(&mut self, requested: i64) {
        let maximum = scrollbar_max_scroll(self.content_height(), i64::from(self.viewport.height));
        let mut offset = requested.clamp(0, maximum);
        if self.max_visible_items.is_some()
            && let Some(row) = self.geometry.slots.first()
            && row.height > 0
        {
            let step = i64::from(row.height);
            offset = (offset / step * step).min(maximum);
        }
        if offset != self.offset_y {
            self.hovered_slot = None;
        }
        self.offset_y = offset;
    }

    /// Whether the current candidate was fully visible before a geometry change.
    /// An offscreen candidate deliberately left behind by wheel input must not force reveal.
    fn placed_candidate_visible(&self) -> bool {
        self.viewport.height > 0
            && self.placed_candidate.is_some_and(|(slot, row)| {
                self.keyboard_slot == Some(slot) && row.y >= self.offset_y
                    && row.y + i64::from(row.height) <= self.offset_y + i64::from(self.viewport.height)
            })
    }

    /// Captures the selected row in the current measured layout for placement validation.
    fn measured_candidate(&self) -> Option<(usize, MenuRowBounds)> {
        let slot = self.keyboard_slot?;
        self.geometry.slots.get(slot).copied().map(|row| (slot, row))
    }

    /// Reveals a navigation target once, preserving wheel-only scrolling on later layouts.
    fn reveal_candidate(&mut self) {
        let Some(row) = self.keyboard_slot.and_then(|slot| self.geometry.slots.get(slot)).copied() else {
            return;
        };
        let bottom = row.y + i64::from(row.height);
        let visible_bottom = self.offset_y + i64::from(self.viewport.height);
        if row.y < self.offset_y {
            self.set_offset(row.y);
        } else if bottom > visible_bottom {
            self.set_offset(bottom - i64::from(self.viewport.height));
        }
    }

    /// Binary searches the sole ordered row geometry for paint and pointer traversal.
    fn visible_slots(&self) -> std::ops::Range<usize> {
        let start = self.geometry.slots.partition_point(|row| row.y + i64::from(row.height) <= self.offset_y);
        let end = self
            .geometry
            .slots
            .partition_point(|row| row.y < self.offset_y + i64::from(self.viewport.height));
        start..end
    }

    /// Moves by one viewport through eligible rows without allocating a filtered model.
    pub(crate) fn page_keyboard_focus(&mut self, forward: bool) -> bool {
        let Some(current) = self.keyboard_slot else { return self.focus_first() };
        let position = self.geometry.slots.get(current).map_or(0, |row| row.y);
        let target = if forward {
            position + i64::from(self.viewport.height)
        } else {
            position - i64::from(self.viewport.height)
        };
        let mut candidate = current;
        if forward {
            for slot in current + 1..self.rows.len() {
                if Self::slot_accepts_keyboard(&self.rows[slot]) {
                    candidate = slot;
                }
                if self.geometry.slots[slot].y >= target && candidate != current {
                    break;
                }
            }
        } else {
            for slot in (0..current).rev() {
                if Self::slot_accepts_keyboard(&self.rows[slot]) {
                    candidate = slot;
                }
                if self.geometry.slots[slot].y <= target && candidate != current {
                    break;
                }
            }
        }
        self.focus_slot(candidate)
    }

    /// Returns whether this concrete surface owns a menu pointer gesture.
    pub(crate) fn has_capture(&self) -> bool {
        !matches!(self.capture, MenuCapture::None)
    }

    /// Returns whether one screen point lies in this surface's allocated and clipped region.
    pub(crate) fn contains(&self, point: Vec2i) -> bool {
        self.rect.contains_point(point) && self.clip.contains_point(point)
    }

    /// A finite empty body can retain navigation/dismissal intent but cannot activate an item.
    pub(crate) fn accepts_activation(&self) -> bool {
        self.viewport.translated(Vec2i::new(self.rect.x, self.rect.y)).positive_intersection(self.clip).is_some()
    }

    /// Clears only pointer hover while retaining any active press capture.
    pub(crate) fn clear_pointer_hover(&mut self) {
        // The manager resets menu hover before routing every pointer event because a persistent bar
        // does not receive events aimed at the application body that shares its root surface.
        self.hovered_slot = None;
    }

    /// Clears hover and capture without changing the forest-derived open highlight.
    pub(crate) fn clear_pointer_targets(&mut self) -> MouseButton {
        // Open state is synchronized separately from active forest edges and must survive ordinary
        // hover loss until the manager commits a different popup path.
        let buttons = self.pointer_gesture_buttons();
        self.clear_pointer_hover();
        self.capture = MenuCapture::None;
        buttons
    }

    /// Compact menu gestures own only the primary button.
    pub(crate) fn pointer_gesture_buttons(&self) -> MouseButton {
        if self.has_capture() { MouseButton::LEFT } else { MouseButton::NONE }
    }

    /// Clears this surface's keyboard selection without changing pointer or open-path state.
    pub(crate) fn clear_keyboard_target(&mut self) {
        // WindowManager calls this across every menu surface when its single menu scope ends.
        self.keyboard_slot = None;
    }

    /// Selects the first enabled item or branch in declaration order.
    pub(crate) fn focus_first(&mut self) -> bool {
        // Separators and disabled items remain visible but are never keyboard landing points.
        self.reveal_pending = true;
        self.keyboard_slot = self.rows.iter().position(Self::slot_accepts_keyboard);
        self.keyboard_slot.is_some()
    }

    /// Selects the last enabled item or branch in declaration order.
    pub(crate) fn focus_last(&mut self) -> bool {
        // Reverse position preserves the original slot index without allocating a filtered list.
        self.reveal_pending = true;
        self.keyboard_slot = self.rows.iter().rposition(Self::slot_accepts_keyboard);
        self.keyboard_slot.is_some()
    }

    /// Moves selection by one eligible slot with wrapping.
    pub(crate) fn move_keyboard_focus(&mut self, forward: bool) -> bool {
        let count = self.rows.len();
        if count == 0 {
            self.keyboard_slot = None;
            return false;
        }

        // Inspect at most every row once. Starting just beyond the current slot gives stable wrap
        // behavior, while a missing selection starts at the direction-appropriate edge.
        let start = match (self.keyboard_slot, forward) {
            (Some(slot), true) => (slot + 1) % count,
            (Some(0), false) => count - 1,
            (Some(slot), false) => slot - 1,
            (None, true) => 0,
            (None, false) => count - 1,
        };
        for offset in 0..count {
            let slot = if forward {
                (start + offset) % count
            } else {
                (start + count - offset) % count
            };
            if Self::slot_accepts_keyboard(&self.rows[slot]) {
                self.keyboard_slot = Some(slot);
                self.reveal_pending = true;
                return true;
            }
        }
        self.keyboard_slot = None;
        false
    }

    /// Selects one exact enabled item or branch, usually after returning from its child popup.
    pub(crate) fn focus_slot(&mut self, slot: usize) -> bool {
        // Validate the row role at the concrete owner boundary so manager topology cannot install
        // selection on a separator or disabled item.
        let selectable = self.rows.get(slot).is_some_and(Self::slot_accepts_keyboard);
        self.keyboard_slot = selectable.then_some(slot);
        self.reveal_pending = selectable;
        selectable
    }

    /// Returns the currently selected keyboard slot.
    pub(crate) const fn keyboard_slot(&self) -> Option<usize> {
        self.keyboard_slot
    }

    /// Returns the selected slot only when it owns a submenu branch.
    pub(crate) fn keyboard_branch_slot(&self) -> Option<usize> {
        let slot = self.keyboard_slot?;
        matches!(self.rows.get(slot), Some(MenuSlot::Branch { .. })).then_some(slot)
    }

    /// Selects the action for the keyboard row without posting or committing a choice.
    pub(crate) fn activate_keyboard_slot(&self) -> Option<MenuAction> {
        self.activation(self.keyboard_slot?)
    }

    /// Decodes the same enabled row for pointer and keyboard submission.
    fn activation(&self, slot: usize) -> Option<MenuAction> {
        match self.rows.get(slot)? {
            MenuSlot::Branch { .. } => Some(MenuAction::OpenSlot(slot)),
            MenuSlot::Choice { enabled: true, .. } => Some(MenuAction::SubmitSlot(slot)),
            MenuSlot::Item(item) if item.parameters.enabled => Some(MenuAction::SubmitSlot(slot)),
            _ => None,
        }
    }

    /// Submits a row after the manager has closed its retained path.
    pub(crate) fn submit_slot(&mut self, slot: usize) -> Result<(), neocogi_com_sdk::NcStatus> {
        match self.rows.get_mut(slot) {
            Some(MenuSlot::Choice { id, enabled: true, .. }) => {
                let MenuMode::Choices { submitted, .. } = &mut self.mode else {
                    unreachable!("choice rows belong to a choice menu");
                };
                *submitted = Some(*id);
                Ok(())
            }
            Some(MenuSlot::Item(item)) if item.parameters.enabled => {
                neocogi_ui::abi::core::events::activated().and_then(|event| item.submitted_event.post(event))
            }
            _ => unreachable!("submission must name the chosen enabled row"),
        }
    }

    /// Returns whether one slot may participate in menu keyboard traversal.
    fn slot_accepts_keyboard(slot: &MenuSlot) -> bool {
        match slot {
            MenuSlot::Branch { .. } => true,
            MenuSlot::Item(item) => item.parameters.enabled,
            MenuSlot::Choice { enabled, .. } => *enabled,
            MenuSlot::Separator => false,
        }
    }

    /// Routes one pointer event and returns a concrete manager action plus consumption state.
    pub(crate) fn route_pointer(&mut self, input: &UiInputEvent, hot_tracking: bool) -> MenuRoute {
        let Some(position) = input.position() else {
            return MenuRoute::unhandled();
        };
        let inside = self.rect.contains_point(position) && self.clip.contains_point(position);
        if !inside && !self.has_capture() {
            self.hovered_slot = None;
            return MenuRoute::unhandled();
        }

        let local = Vec2i::new(position.x.saturating_sub(self.rect.x), position.y.saturating_sub(self.rect.y));
        if let UiInputEvent::Scroll { delta, .. } = input {
            if delta.y != 0 && self.popup {
                let step = self.geometry.slots.first().map_or(1, |row| row.height.max(1));
                let movement = if self.max_visible_items.is_some() {
                    // Platform deltas are normalized pixel distances; a nonzero small delta
                    // still advances one complete choice row, preserving the existing sign.
                    let rows = (i64::from(delta.y).unsigned_abs() / step as u64).max(1) as i64;
                    rows * i64::from(step) * i64::from(delta.y.signum())
                } else {
                    i64::from(delta.y)
                };
                self.set_offset(self.offset_y.saturating_add(movement));
            }
            self.hovered_slot = self
                .viewport
                .contains_point(local)
                .then(|| {
                    self.visible_slots()
                        .find(|&slot| self.local_slot_rect(slot).is_some_and(|row| row.contains_point(local)))
                })
                .flatten();
            return MenuRoute::handled(None);
        }
        if let MenuCapture::Scrollbar { start, offset } = self.capture {
            match input {
                UiInputEvent::MouseMove { .. } | UiInputEvent::MouseDrag { .. } => {
                    if let Some(bar) = self.scrollbar {
                        self.set_offset(offset.saturating_add(bar.drag_delta(Vec2i::new(local.x.saturating_sub(start.x), local.y.saturating_sub(start.y)))));
                    }
                }
                UiInputEvent::MouseUp { button, .. } if button.intersects(MouseButton::LEFT) => self.capture = MenuCapture::None,
                _ => {}
            }
            self.hovered_slot = None;
            return MenuRoute::handled(None);
        }
        if let Some(bar) = self.scrollbar
            && inside
            && bar.bounds().contains_point(local)
        {
            self.hovered_slot = None;
            if matches!(input, UiInputEvent::MouseDown { button, .. } if button.intersects(MouseButton::LEFT)) {
                if let Some(part) = bar.part_at(local) {
                    match part {
                        ScrollbarPart::StartButton | ScrollbarPart::EndButton => {
                            let step = i64::from(self.geometry.slots.first().map_or(1, |row| row.height.max(1)));
                            self.set_offset(bar.arrow_offset(part, self.offset_y, step));
                            self.capture = MenuCapture::ScrollbarButton(part);
                        }
                        ScrollbarPart::Thumb => self.capture = MenuCapture::Scrollbar { start: local, offset: self.offset_y },
                        ScrollbarPart::TrackBefore | ScrollbarPart::TrackAfter => {
                            self.set_offset(bar.track_offset(part, local, self.offset_y));
                            self.capture = MenuCapture::Row;
                        }
                    }
                }
            } else if matches!(input, UiInputEvent::MouseUp { button, .. } if button.intersects(MouseButton::LEFT)) {
                self.capture = MenuCapture::None;
            }
            return MenuRoute::handled(None);
        }
        let slot = (inside && self.viewport.contains_point(local))
            .then(|| {
                self.visible_slots()
                    .find(|&slot| self.local_slot_rect(slot).is_some_and(|row| row.contains_point(local)))
            })
            .flatten();
        self.hovered_slot = slot;
        if matches!(self.mode, MenuMode::Commands)
            && self.keyboard_slot.is_some()
            && let Some(slot) = slot
            && self.rows.get(slot).is_some_and(Self::slot_accepts_keyboard)
        {
            // Pointer movement inside an active keyboard scope updates the same visible selection
            // without making pointer hover the persistent source of keyboard state.
            self.keyboard_slot = Some(slot);
        }

        // Hover never opens a closed bar. Once a menu path exists, however, the complete bar
        // and popup ancestry enter one hot-tracking scope: sibling headings replace the top-level
        // popup, submenu branches extend or replace the path, and ordinary sibling rows close a
        // now-unrelated child branch. Moving outside menu entries intentionally emits no action so
        // application widgets and the travel corridor between a parent row and child remain inert.
        if hot_tracking && matches!(input, UiInputEvent::MouseMove { .. } | UiInputEvent::MouseDrag { .. }) {
            let action = slot.and_then(|slot| match self.rows.get(slot)? {
                MenuSlot::Branch { .. } if self.open_slot != Some(slot) => Some(MenuAction::HoverOpenSlot(slot)),
                MenuSlot::Item(_) | MenuSlot::Choice { .. } | MenuSlot::Separator if self.open_slot.is_some() => Some(MenuAction::HoverCloseChild),
                MenuSlot::Branch { .. } | MenuSlot::Item(_) | MenuSlot::Choice { .. } | MenuSlot::Separator => None,
            });
            if action.is_some() {
                return MenuRoute::handled(action);
            }
        }

        // Only the left press commits policy. Capture keeps the remainder of that physical gesture
        // out of the application tree even when popup closure removes this surface from traversal.
        if matches!(input, UiInputEvent::MouseDown { button, .. } if button.intersects(MouseButton::LEFT)) {
            self.capture = MenuCapture::Row;
            let action = slot.and_then(|slot| self.activation(slot));
            return MenuRoute::handled(action);
        }
        if matches!(input, UiInputEvent::MouseUp { button, .. } if button.intersects(MouseButton::LEFT)) {
            self.capture = MenuCapture::None;
        }
        MenuRoute::handled(None)
    }

    /// Paints the complete bar or popup from the geometry shared with measurement and hit testing.
    pub(crate) fn paint(
        &mut self,
        display_list: &mut crate::runtime::render::DisplayList,
        style: &Skin,
        atlas: &AtlasHandle,
        window_active: bool,
        enabled: bool,
    ) -> Result<(), neocogi_com_sdk::NcStatus> {
        // Reuse the concrete built-in paint services without retaining a `Widget`, node identity, or
        // runtime. This keeps control text and atlas clipping exactly aligned with other controls.
        let mut ctx = WidgetPaintCtx::new_with_content_geometry(
            self.rect,
            display_list,
            self.clip,
            style,
            atlas,
            enabled,
            self.hovered_slot.is_some(),
            false,
            false,
            self.has_capture(),
            window_active,
            crate::runtime::WidgetOption::NONE,
        );
        // One uninterrupted semantic panel and one slot loop replace container, row, and cell
        // paint passes while allowing every row state to select its own PNG.
        let style = ctx.skin().clone();
        let panel_role = self.panel_role();
        let choice = self.is_choice();
        let text_padding = if choice {
            style.metrics().combo_row_padding
        } else {
            let padding = style.metrics().padding.max(0);
            crate::runtime::SliceInsets {
                left: padding,
                top: 0,
                right: padding,
                bottom: 0,
            }
        };
        let panel_state = if enabled { MenuState::Normal } else { MenuState::Disabled };
        let _ = ctx.draw_menu_state(panel_role, panel_state, ctx.local_rect());
        ctx.with_clip(self.viewport, |ctx| {
            for slot in self.visible_slots() {
                let entry = &self.rows[slot];
                let row = self.local_slot_rect(slot).expect("visible row has intrinsic geometry");
                match entry {
                    MenuSlot::Item(item) => {
                        let hovered = self.hovered_slot == Some(slot);
                        let focused = self.keyboard_slot == Some(slot);
                        let state = MenuState::from_interaction(enabled && item.parameters.enabled, false, hovered, focused, self.has_capture() && hovered);
                        // Check and radio state already has a dedicated marker glyph. The row appearance
                        // follows interaction without treating persistent marker data as selection.
                        let role = if choice { MenuRole::ChoiceItem } else { MenuRole::Item };
                        let _ = ctx.draw_menu_state(role, state, row);
                        let marker = Recti::new(row.x, row.y, self.geometry.marker_width.max(0), row.height);
                        let text = text_region(row, self.geometry.marker_width);
                        // Text, marks, and shortcut hints resolve the same semantic role and exact
                        // interaction state as the row background.
                        let color = ctx.menu_content_color(role, state);
                        paint_item_marker(ctx, marker, item.parameters.mark, color);
                        let font = style.resolve_font(ctx.atlas(), &item.parameters.font);
                        // Both strings share one clip so control padding is applied exactly once.
                        ctx.draw_padded_text_with_font(font, &item.parameters.label, text, color, WidgetOption::NONE, text_padding);
                        if let Some(hint) = &item.parameters.shortcut_hint {
                            ctx.draw_padded_text_with_font(font, hint, text, color, WidgetOption::ALIGN_RIGHT, text_padding);
                        }
                    }
                    MenuSlot::Choice { label, enabled: choice_enabled, .. } => {
                        let hovered = self.hovered_slot == Some(slot);
                        // Hover applies only while the pointer lies over a row. Keyboard navigation
                        // supersedes the committed value until the scope ends; otherwise the selected
                        // leaf remains visibly emphasized when the pointer leaves the popup.
                        let focused = self.highlighted_choice_slot() == Some(slot);
                        let state = MenuState::from_interaction(enabled && *choice_enabled, false, hovered, focused, self.has_capture() && hovered);
                        let role = if choice { MenuRole::ChoiceItem } else { MenuRole::Item };
                        let _ = ctx.draw_menu_state(role, state, row);
                        let text = text_region(row, self.geometry.marker_width);
                        let font = style.resolve_font(ctx.atlas(), &FontRef::Role(FontRole::Body));
                        let color = ctx.menu_content_color(role, state);
                        ctx.draw_padded_text_with_font(font, label, text, color, WidgetOption::NONE, text_padding);
                    }
                    MenuSlot::Separator => paint_separator(ctx, row),
                    MenuSlot::Branch { label } => {
                        let hovered = self.hovered_slot == Some(slot);
                        let focused = self.keyboard_slot == Some(slot);
                        let state = MenuState::from_interaction(enabled, self.open_slot == Some(slot), hovered, focused, self.has_capture() && hovered);
                        let role = if choice {
                            MenuRole::ChoiceItem
                        } else if self.popup {
                            MenuRole::Item
                        } else {
                            MenuRole::Title
                        };
                        let _ = ctx.draw_menu_state(role, state, row);
                        // Bar headings use their full slot; popup branches reserve the marker gutter.
                        let text = if self.popup { text_region(row, self.geometry.marker_width) } else { row };
                        let font = style.resolve_font(ctx.atlas(), &FontRef::Role(FontRole::Body));
                        let color = ctx.menu_content_color(role, state);
                        ctx.draw_padded_text_with_font(font, label, text, color, WidgetOption::NONE, text_padding);
                        if self.popup {
                            paint_submenu_arrow(ctx, text, color, if choice { text_padding.right } else { style.metrics().padding.max(1) });
                        }
                    }
                }
            }
        });
        if let Some(bar) = self.scrollbar {
            let pressed = match self.capture {
                MenuCapture::Scrollbar { .. } => Some(ScrollbarPart::Thumb),
                MenuCapture::ScrollbarButton(part) => Some(part),
                MenuCapture::None | MenuCapture::Row => None,
            };
            paint_scrollbar(&mut ctx, bar, pressed);
        }
        ctx.finish()
    }

    /// Resolves one local slot into screen coordinates for popup anchoring and diagnostics.
    pub(crate) fn slot_rect(&self, slot: usize) -> Option<Recti> {
        let bounds = self.local_slot_rect(slot)?;
        if self.popup
            && (self.viewport.height <= 0
                || bounds.y < self.viewport.y
                || i64::from(bounds.y) + i64::from(bounds.height) > i64::from(self.viewport.y) + i64::from(self.viewport.height))
        {
            return None;
        }
        Some(Recti::new(
            self.rect.x.saturating_add(bounds.x),
            self.rect.y.saturating_add(bounds.y),
            bounds.width,
            bounds.height,
        ))
    }

    /// Resolves an intrinsic row against the exact placed viewport shared by paint and hit tests.
    fn local_slot_rect(&self, slot: usize) -> Option<Recti> {
        let mut rect = self.geometry.slots.get(slot)?.local_rect(self.offset_y, self.viewport.y);
        if self.popup {
            rect.width = self.viewport.width;
        }
        Some(rect)
    }

    /// Outer border box, used instead of a gutter-shrunken row edge for submenu attachment.
    pub(crate) fn outer_rect(&self) -> Recti {
        self.rect
    }

    /// Replaces the paint-only child highlight derived from active forest edges.
    pub(crate) fn set_open_slot(&mut self, slot: Option<usize>) {
        self.open_slot = slot;
    }

    /// Returns a manager-owned item record through its stable typed capability.
    pub(crate) fn item(&self, handle: &MenuItemHandle) -> Option<&MenuItemRecord> {
        // Stable value comparison remains valid after every old event Weak has disappeared and its
        // former allocation address becomes eligible for reuse.
        self.rows.iter().find_map(|row| match row {
            MenuSlot::Item(item) if handle.id() == item.id => Some(item),
            MenuSlot::Item(_) | MenuSlot::Choice { .. } | MenuSlot::Separator | MenuSlot::Branch { .. } => None,
        })
    }

    /// Returns mutable manager-owned item state through its stable typed capability.
    pub(crate) fn item_mut(&mut self, handle: &MenuItemHandle) -> Option<&mut MenuItemRecord> {
        // The mutable path uses the same immutable ID relation as read access, so event connection
        // state and endpoint allocation never influence which record is lent.
        self.rows.iter_mut().find_map(|row| match row {
            MenuSlot::Item(item) if handle.id() == item.id => Some(item),
            MenuSlot::Item(_) | MenuSlot::Choice { .. } | MenuSlot::Separator | MenuSlot::Branch { .. } => None,
        })
    }
}

/// Concrete pointer-routing result produced without a retained widget node.
pub(crate) struct MenuRoute {
    /// Whether the menu surface occluded or captured this pointer event.
    pub(crate) handled: bool,
    /// Optional semantic action for the manager to apply after releasing the surface borrow.
    pub(crate) action: Option<MenuAction>,
}

impl MenuRoute {
    /// Constructs a result for an event outside a non-captured menu surface.
    fn unhandled() -> Self {
        Self { handled: false, action: None }
    }

    /// Constructs a consumed result with an optional pointer-produced semantic action.
    fn handled(action: Option<MenuAction>) -> Self {
        Self { handled: true, action }
    }
}

/// Computes horizontal heading slots for one persistent bar surface.
fn layout_bar(headings: &[MenuSlot], style: &Skin, atlas: &AtlasHandle, mut slots: Vec<MenuRowBounds>) -> MenuSurfaceLayout {
    // An explicitly empty bar is inert and consumes no application-content height. Keeping this
    // edge case in the shared geometry function also prevents paint and hit testing from disagreeing.
    slots.clear();
    if headings.is_empty() {
        return MenuSurfaceLayout {
            size: Dimensioni::default(),
            slots,
            marker_width: 0,
            intrinsic_row_width: 0,
            ..MenuSurfaceLayout::default()
        };
    }

    // Headings use one body font and retain intrinsic widths even when the bar stretches.
    let padding = style.metrics().padding.max(1);
    let font_choice = FontRef::Role(FontRole::Body);
    let font = style.resolve_font(atlas, &font_choice);
    let check = style.resolve_icon_role(atlas, crate::runtime::IconRole::Check);
    let preferred_height = content_height(style, atlas, &font_choice, atlas.get_icon_size(check).height);
    let mut x = 0_i32;
    slots.reserve(headings.len());
    for heading in headings {
        let MenuSlot::Branch { label, .. } = heading else {
            // Construction keeps this impossible while accepting one shared compact slot type.
            debug_assert!(false, "a menu bar can contain only branch slots");
            continue;
        };
        let width = atlas.get_text_size(font, label).width.max(0).saturating_add(padding.saturating_mul(2));
        slots.push(MenuRowBounds::new(x, 0, width, preferred_height));
        x = x.saturating_add(width);
    }
    MenuSurfaceLayout {
        size: Dimensioni::new(x, preferred_height),
        slots,
        marker_width: 0,
        intrinsic_row_width: 0,
        ..MenuSurfaceLayout::default()
    }
}

/// Computes vertical popup rows and one shared marker/text split.
fn layout_popup(rows: &[MenuSlot], style: &Skin, atlas: &AtlasHandle, panel_role: MenuRole, mut slots: Vec<MenuRowBounds>) -> MenuSurfaceLayout {
    // The selected command/choice shell owns the only outer frame. Choice rows measure with their
    // own text insets; command menus retain ordinary control spacing and marker geometry.
    slots.clear();
    slots.reserve(rows.len());
    let panel_insets = style.menu(panel_role, MenuState::Normal).patch.insets.normalized();
    let choice = panel_role == MenuRole::ChoicePopup;
    let row_padding = style.metrics().combo_row_padding.normalized();
    let padding = style.metrics().padding.max(1);
    let mut label_width = 0_i32;
    let mut trailing_width = 0_i32;
    let mut marker = false;
    let mut y = 0_i64;
    for entry in rows {
        let height = match entry {
            MenuSlot::Item(item) => {
                let font = style.resolve_font(atlas, &item.parameters.font);
                label_width = label_width.max(atlas.get_text_size(font, &item.parameters.label).width.max(0));
                trailing_width = trailing_width.max(
                    item.parameters
                        .shortcut_hint
                        .as_deref()
                        .map(|hint| atlas.get_text_size(font, hint).width.max(0))
                        .unwrap_or(0),
                );
                // False check/radio values retain their role so toggling never moves adjacent text.
                marker |= !matches!(item.parameters.mark, MenuItemMark::None);
                content_height(
                    style,
                    atlas,
                    &item.parameters.font,
                    atlas.get_icon_size(style.resolve_icon_role(atlas, crate::runtime::IconRole::Check)).height,
                )
            }
            MenuSlot::Choice { label, .. } => {
                let font_choice = FontRef::Role(FontRole::Body);
                let font = style.resolve_font(atlas, &font_choice);
                label_width = label_width.max(atlas.get_text_size(font, label).width.max(0));
                (atlas.get_font_height(font) as i32).max(0).saturating_add(row_padding.vertical_extent())
            }
            MenuSlot::Separator => style.metrics().spacing.max(3),
            MenuSlot::Branch { label, .. } => {
                let font_choice = FontRef::Role(FontRole::Body);
                let font = style.resolve_font(atlas, &font_choice);
                label_width = label_width.max(atlas.get_text_size(font, label).width.max(0));
                let arrow = atlas.get_icon_size(style.resolve_icon_role(atlas, crate::runtime::IconRole::Expand));
                trailing_width = trailing_width.max(arrow.width.max(0));
                // Include arrow height as well as check height to avoid vertical glyph clipping.
                let visual_height = if choice {
                    arrow.height
                } else {
                    arrow
                        .height
                        .max(atlas.get_icon_size(style.resolve_icon_role(atlas, crate::runtime::IconRole::Check)).height)
                };
                if choice {
                    (atlas.get_font_height(font) as i32)
                        .max(visual_height)
                        .max(0)
                        .saturating_add(row_padding.vertical_extent())
                } else {
                    content_height(style, atlas, &font_choice, visual_height)
                }
            }
        };
        slots.push(MenuRowBounds::new(panel_insets.left, y, 0, height));
        y += i64::from(height);
    }

    let marker_width = if marker {
        // Radio marks use a drawn fallback, so reserve a usable column even if the check icon is empty.
        atlas
            .get_icon_size(style.resolve_icon_role(atlas, crate::runtime::IconRole::Check))
            .width
            .max(MIN_MARKER_COLUMN_WIDTH)
            .saturating_add(padding)
    } else {
        0
    };
    // Labels and right-aligned hints/arrows share a text clip. Three paddings reserve left inset,
    // inter-content gap, and right inset whenever trailing content exists.
    let text_width = if trailing_width > 0 {
        label_width.saturating_add(trailing_width).saturating_add(if choice {
            row_padding.horizontal_extent().saturating_add(row_padding.right)
        } else {
            padding.saturating_mul(3)
        })
    } else {
        label_width.saturating_add(if choice { row_padding.horizontal_extent() } else { padding.saturating_mul(2) })
    };
    let row_width = marker_width.saturating_add(text_width);
    let preferred_width = row_width.saturating_add(panel_insets.horizontal_extent());
    // Complete widths in place after the shared intrinsic maximum is known; no second vector is needed.
    for slot in &mut slots {
        slot.width = row_width;
    }
    MenuSurfaceLayout {
        size: Dimensioni::new(preferred_width, clamp_i64_to_i32(y + i64::from(panel_insets.vertical_extent()))),
        slots,
        marker_width,
        intrinsic_row_width: row_width,
        insets: panel_insets,
        scrollbar_width: style.metrics().scrollbar_size.max(0),
        scroll_style: ScrollbarStyle::from_metrics(style.metrics()),
    }
}

/// Returns the shared label/shortcut/arrow region inside one popup row.
fn text_region(row: Recti, marker_width: i32) -> Recti {
    // Both text alignments receive this rectangle so padding is applied exactly once.
    Recti::new(
        row.x.saturating_add(marker_width),
        row.y,
        row.width.saturating_sub(marker_width).max(0),
        row.height,
    )
}

/// Places one visual vertically centered at a region's inset right edge.
fn trailing_rect(bounds: Recti, size: Dimensioni, inset: i32) -> Recti {
    // Saturating horizontal arithmetic keeps malformed theme metrics from wrapping coordinates.
    Recti::new(
        bounds.x.saturating_add(bounds.width).saturating_sub(inset).saturating_sub(size.width),
        bounds.y.saturating_add((bounds.height - size.height) / 2),
        size.width,
        size.height,
    )
}

/// Paints one live check or radio indicator.
fn paint_item_marker(ctx: &mut WidgetPaintCtx<'_>, bounds: Recti, mark: MenuItemMark, color: Color) {
    // Hidden boolean values retain marker layout width but record no visual primitive.
    match mark {
        MenuItemMark::None | MenuItemMark::Checked(false) | MenuItemMark::Radio(false) => {}
        MenuItemMark::Checked(true) => {
            let icon_id = ctx.skin().resolve_icon_role(ctx.atlas(), crate::runtime::IconRole::Check);
            let size = ctx.atlas().get_icon_size(icon_id);
            ctx.draw_icon(icon_id, trailing_rect(bounds, size, 0), color);
        }
        MenuItemMark::Radio(true) => {
            // The atlas has no radio glyph. Center its fallback square in the check-icon column,
            // excluding the leading gutter padding represented by the wider `bounds` rectangle.
            let check_width = ctx
                .atlas()
                .get_icon_size(ctx.skin().resolve_icon_role(ctx.atlas(), crate::runtime::IconRole::Check))
                .width
                .max(MIN_MARKER_COLUMN_WIDTH);
            let available = check_width.min(bounds.height.max(0));
            let extent = (available / 3).max(1).min(available);
            let column_x = bounds.x.saturating_add(bounds.width).saturating_sub(check_width);
            let indicator = Recti::new(
                column_x.saturating_add((check_width - extent) / 2),
                bounds.y.saturating_add((bounds.height - extent) / 2),
                extent,
                extent,
            );
            ctx.draw_rect(indicator, color);
        }
    }
}

/// Paints one right-facing submenu arrow in the shared text region.
fn paint_submenu_arrow(ctx: &mut WidgetPaintCtx<'_>, bounds: Recti, color: Color, padding: i32) {
    // Align the glyph with the right padding used by right-aligned shortcut text.
    let icon_id = ctx.skin().resolve_icon_role(ctx.atlas(), crate::runtime::IconRole::Expand);
    let size = ctx.atlas().get_icon_size(icon_id);
    let icon = trailing_rect(bounds, size, padding);
    ctx.draw_icon(icon_id, icon, color);
}

/// Paints one centered subdued separator rule.
fn paint_separator(ctx: &mut WidgetPaintCtx<'_>, row: Recti) {
    // Keep horizontal breathing room and derive low contrast from the menu content color.
    let padding = ctx.skin().metrics().padding.max(1);
    let rule = Recti::new(
        row.x.saturating_add(padding),
        row.y.saturating_add(row.height / 2),
        row.width.saturating_sub(padding.saturating_mul(2)).max(0),
        1,
    );
    let mut color = ctx.menu_content_color(MenuRole::Popup, MenuState::Normal);
    color.a = ((u16::from(color.a) * 45) / 100).max(1) as u8;
    ctx.draw_rect(rule, color);
}
