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

//! Manager-owned window state, chrome geometry, and root lifecycle handles.
//!
//! Window chrome is not an application widget. [`super::WindowManager`] owns its state directly,
//! resolves chrome input before retained content routing, and records chrome around the application
//! display list. The retained [`crate::runtime::Node`] stored for a window therefore represents only the
//! application-authored content tree.

use crate::runtime::{ChromeRole, ChromeState, ControlRole, ControlState, MenuRole, MenuState, PointerState, SurfaceRole, SurfaceState};

use std::fmt;

use crate::runtime::math::RectExt;
use crate::runtime::render::Painter;
use crate::runtime::{
    AssetChrome, AtlasHandle, CaptionBankOrder, CaptionPlacement, CaptionSide, Dimensioni, FontId, Recti, Skin, TitleAlignment, Vec2i, WidgetOption,
    WindowOption,
};

/// Decodes the canonical packed RGBA convention for transient root-chrome painting.
fn packed_color(value: u32) -> crate::runtime::Color {
    let [r, g, b, a] = value.to_le_bytes();
    crate::runtime::Color { r, g, b, a }
}

/// Whether the theme declares any resize-grip artwork in its complete interaction ladder.
///
/// This is independent of the current focus/activation state: hiding a Mac grip on an inactive
/// window must not move its resize target. Flat cells are visible only on authored nonzero slices
/// (or a visible center); image patches declare artwork unless their tint is fully transparent.
/// UI metadata intentionally does not retain image pixels, so image alpha is not scanned here.
fn has_resize_grip_artwork(style: &Skin) -> bool {
    use crate::runtime::{NinePatchCell, NinePatchContent};
    [
        ControlState::Enabled(PointerState::Normal),
        ControlState::Enabled(PointerState::Hovered),
        ControlState::Enabled(PointerState::Pressed),
        ControlState::Focused(PointerState::Normal),
        ControlState::Focused(PointerState::Hovered),
        ControlState::Focused(PointerState::Pressed),
        ControlState::Disabled,
    ]
    .into_iter()
    .any(|state| {
        let patch = style.control(ControlRole::ResizeGrip, state).patch;
        let insets = patch.insets.normalized();
        match patch.content {
            NinePatchContent::Image { image } => image.tint.a != 0 && (patch.center_visible || insets.horizontal_extent() > 0 || insets.vertical_extent() > 0),
            NinePatchContent::Flat { cells } => [
                (cells.top_left, insets.left > 0 && insets.top > 0),
                (cells.top, insets.top > 0),
                (cells.top_right, insets.right > 0 && insets.top > 0),
                (cells.left, insets.left > 0),
                (cells.center, patch.center_visible),
                (cells.right, insets.right > 0),
                (cells.bottom_left, insets.left > 0 && insets.bottom > 0),
                (cells.bottom, insets.bottom > 0),
                (cells.bottom_right, insets.right > 0 && insets.bottom > 0),
            ]
            .into_iter()
            .any(|(cell, used)| used && matches!(cell, NinePatchCell::Color { color } if color.a != 0)),
        }
    })
}

/// Active pointer gesture owned by manager-rendered window chrome.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(super) enum RootInteraction {
    /// No title or resize gesture is active.
    None,
    /// The title surface owns an in-progress move gesture.
    Moving,
    /// One resize edge or corner owns an in-progress geometry gesture.
    Resizing(RootResizeAxis),
    /// One caption button owns a press until the matching primary-button release.
    Caption(RootCaptionButton),
}

/// Window axes changed by one manager-owned resize region.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(super) enum RootResizeAxis {
    /// Right edge changes only window width.
    Width,
    /// Bottom edge changes only window height.
    Height,
    /// Bottom-right corner changes width and height together.
    Both,
}

/// Concrete manager-owned caption button selected by hit testing and capture.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(super) enum RootCaptionButton {
    /// Toggles the window between its full and skin-sized compact heights.
    Minimize,
    /// Maximizes a normal window or restores a currently maximized window.
    Maximize,
    /// Hides the window and emits a close request.
    Close,
}

/// Stable lookup identity; the manager or declaration owns all presentation and delivery state.
#[derive(Clone)]
pub struct WindowHandle {
    /// Process-unique identity; never reused or derived from a receiver allocation.
    id: super::RootId,
}
impl WindowHandle {
    /// Captures the identity allocated by the sole semantic owner.
    pub(super) fn new(id: super::RootId) -> Self {
        Self { id }
    }
    /// Selects the authoritative record without retaining its owner.
    pub(crate) const fn id(&self) -> super::RootId {
        self.id
    }
}
impl fmt::Debug for WindowHandle {
    /// Keeps the private process-local key out of public diagnostics.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WindowHandle").finish_non_exhaustive()
    }
}

/// Window-chrome region selected by a pointer press.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(super) enum RootChromePart {
    /// Movable title surface excluding the close button.
    Title,
    /// One optional caption button.
    Caption(RootCaptionButton),
    /// One resize edge or the bottom-right corner.
    Resize(RootResizeAxis),
}

/// Immutable manager interaction snapshot consumed while recording one root's chrome.
#[derive(Copy, Clone)]
pub(super) struct RootChromeVisualState {
    /// Topmost chrome part under the pointer, if this root owns hover.
    pub(super) hovered: Option<RootChromePart>,
    /// Active chrome capture committed by the latest pointer event.
    pub(super) interaction: RootInteraction,
    /// Whether the maximize button currently represents restoration.
    pub(super) maximized: bool,
    /// Complete corner layers selected by the content component for this paint invocation.
    pub(super) corner: neocogi_ui::abi::core::WindowCornerStyle,
}

impl RootChromeVisualState {
    /// Returns a noninteractive snapshot for transient chrome with no caption or resize controls.
    pub(super) const fn idle() -> Self {
        // Application popups reuse the frame recorder but never own movable or resizable chrome.
        Self {
            hovered: None,
            interaction: RootInteraction::None,
            maximized: false,
            corner: neocogi_ui::abi::core::WindowCornerStyle::Hidden,
        }
    }

    /// Resolves one interactive chrome part's hover and press into pointer state.
    fn part_pointer_state(self, part: RootChromePart) -> PointerState {
        let hovered = self.hovered == Some(part);
        let captured = match (self.interaction, part) {
            (RootInteraction::Moving, RootChromePart::Title) => true,
            (RootInteraction::Resizing(active), RootChromePart::Resize(part)) => active == part,
            (RootInteraction::Caption(active), RootChromePart::Caption(part)) => active == part,
            (RootInteraction::None | RootInteraction::Moving | RootInteraction::Resizing(_) | RootInteraction::Caption(_), _) => false,
        };
        // As with widgets, a captured pointer outside its originating part is no longer visually
        // pressed even though release routing remains captured by the manager.
        // Window activation and availability are resolved at the family boundary. This helper
        // supplies only the pointer branch used by interactive caption and resize controls.
        if captured && hovered {
            PointerState::Pressed
        } else if hovered {
            PointerState::Hovered
        } else {
            PointerState::Normal
        }
    }
}

/// Complete derived geometry for one manager-owned root surface.
#[derive(Copy, Clone, Debug, Default)]
pub(super) struct RootChromeGeometry {
    /// Framed or unframed client rectangle inside the outer root rectangle.
    pub(super) client: Recti,
    /// Optional title allocation in screen coordinates.
    pub(super) title: Option<Recti>,
    /// Optional root-owned menu bar directly below the title and across the complete client width.
    pub(super) menu_bar: Option<Recti>,
    /// Optional close-button allocation overlaying the title.
    pub(super) close: Option<Recti>,
    /// Optional minimize-button allocation overlaying the title.
    pub(super) minimize: Option<Recti>,
    /// Optional maximize-or-restore-button allocation overlaying the title.
    pub(super) maximize: Option<Recti>,
    /// Application-content allocation after title and padding are removed.
    pub(super) body: Recti,
    /// Optional right-edge width-resize allocation.
    pub(super) resize_right: Option<Recti>,
    /// Optional bottom-edge height-resize allocation.
    pub(super) resize_bottom: Option<Recti>,
    /// Optional bottom-right two-axis resize hit allocation, including the outer frame corner.
    pub(super) resize_corner: Option<Recti>,
    /// Corner-artwork allocation independent of resize hits; may cover authored inner frame pixels.
    pub(super) resize_grip: Option<Recti>,
    /// Smallest valid outer size under the current chrome policy.
    pub(super) minimum_outer: Dimensioni,
    /// Intrinsic outer size produced from a measured application child.
    pub(super) intrinsic_outer: Dimensioni,
}

/// Concrete semantic frame family used by root geometry and chrome painting.
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub(super) enum RootFrameKind {
    /// Ordinary independent or structurally owned window chrome.
    Window,
    /// Modal dialog chrome with independently themed base and active states.
    Dialog,
    /// Transient application popup chrome shared with compact popup-menu panels.
    Popup,
}

/// One derived caption recipe shared by minimum sizing and committed screen geometry.
#[derive(Copy, Clone, Debug)]
struct CaptionLayout {
    /// Square control size after applying the recipe and title-height limit.
    extent: i32,
    /// Pixels between the title top and every caption control.
    top_inset: i32,
    /// Pixels between the title's leading side and its first caption bank.
    leading_inset: i32,
    /// Pixels between the title's trailing side and its first caption bank.
    trailing_inset: i32,
}

impl RootFrameKind {
    /// Returns the structural client inset associated with this frame family.
    fn structural_insets(self, style: &Skin) -> crate::runtime::SliceInsets {
        // Windows and dialogs retain the dedicated resize-border metric because their decorative
        // corner artwork may be much larger. Popups do not resize, so their semantic patch insets
        // directly define both the visible black outline and the content rectangle behind it.
        match self {
            Self::Window | Self::Dialog => style.metrics().window_border.normalized(),
            Self::Popup => style.menu(MenuRole::Popup, MenuState::Normal).patch.insets.normalized(),
        }
    }
}

impl RootChromeGeometry {
    /// Classifies a screen-space point in interaction-priority order.
    pub(super) fn hit_test(self, point: crate::runtime::Vec2i) -> Option<RootChromePart> {
        // Specialized controls overlap title/body geometry and therefore take priority.
        if self.close.is_some_and(|rect| rect.contains_point(point)) {
            Some(RootChromePart::Caption(RootCaptionButton::Close))
        } else if self.maximize.is_some_and(|rect| rect.contains_point(point)) {
            Some(RootChromePart::Caption(RootCaptionButton::Maximize))
        } else if self.minimize.is_some_and(|rect| rect.contains_point(point)) {
            Some(RootChromePart::Caption(RootCaptionButton::Minimize))
        } else if self.resize_corner.is_some_and(|rect| rect.contains_point(point)) {
            Some(RootChromePart::Resize(RootResizeAxis::Both))
        } else if self.resize_right.is_some_and(|rect| rect.contains_point(point)) {
            Some(RootChromePart::Resize(RootResizeAxis::Width))
        } else if self.resize_bottom.is_some_and(|rect| rect.contains_point(point)) {
            Some(RootChromePart::Resize(RootResizeAxis::Height))
        } else if self.title.is_some_and(|rect| rect.contains_point(point)) {
            Some(RootChromePart::Title)
        } else {
            None
        }
    }

    /// Returns one caption rectangle without exposing field-selection branches to input or paint.
    pub(super) const fn caption(self, button: RootCaptionButton) -> Option<Recti> {
        // The enum-to-field mapping is exhaustive, so adding a caption kind cannot silently skip
        // geometry in either the manager interaction or rendering path.
        match button {
            RootCaptionButton::Minimize => self.minimize,
            RootCaptionButton::Maximize => self.maximize,
            RootCaptionButton::Close => self.close,
        }
    }

    /// Removes every resize region while retaining frame, caption, and body geometry.
    pub(super) fn without_resize(mut self) -> Self {
        // Maximized roots stay otherwise identical but cannot start a resize until restored.
        self.resize_right = None;
        self.resize_bottom = None;
        self.resize_corner = None;
        self.resize_grip = None;
        self
    }
}

/// Derives chrome, body, minimum, and intrinsic geometry from one outer rectangle.
pub(super) fn root_chrome_geometry(
    outer: Recti,
    child_intrinsic: Dimensioni,
    menu_intrinsic: Option<Dimensioni>,
    name: &str,
    options: WindowOption,
    frame_kind: RootFrameKind,
    style: &Skin,
    atlas: &AtlasHandle,
) -> RootChromeGeometry {
    // Application-body insets belong to root chrome rather than the descendant layout tree.
    // NO_PADDING remains a per-window structural override and never alters widget padding.
    let content_insets = if options.intersects(WindowOption::NO_PADDING) {
        crate::runtime::SliceInsets::ZERO
    } else {
        style.metrics().window_content_insets.normalized()
    };
    let title_height = root_titlebar_height(style, atlas);
    let frame = if options.intersects(WindowOption::FRAME) {
        frame_kind.structural_insets(style)
    } else {
        crate::runtime::SliceInsets::ZERO
    };
    // Each pair of frame cells contributes independently to its outer axis.
    let horizontal_frame_extent = frame.horizontal_extent();
    let vertical_frame_extent = frame.vertical_extent();
    let horizontal_content_extent = content_insets.horizontal_extent();
    let vertical_content_extent = content_insets.vertical_extent();
    // Title text and caption controls still use the ordinary widget metric for internal breathing
    // room; changing application-body insets must not collapse title composition.
    let title_padding_extent = style.metrics().padding.max(0).saturating_mul(2);
    let menu_width = menu_intrinsic.map(|size| size.width.max(0)).unwrap_or(0);
    let menu_height = menu_intrinsic.map(|size| size.height.max(0)).unwrap_or(0);
    let auto_width = options.intersects(WindowOption::AUTO_WIDTH);
    let auto_height = options.intersects(WindowOption::AUTO_HEIGHT);
    let mut minimum_width = if auto_width { 1 } else { 96 }.max(menu_width);
    let mut minimum_height = if auto_height { 1 } else { 64 };
    let title_extent = if options.intersects(WindowOption::NO_TITLE) { 0 } else { title_height };
    if !options.intersects(WindowOption::NO_TITLE) {
        // The title minimum retains enough room for text, padding, and every enabled caption button.
        let close_count = i32::from(!options.intersects(WindowOption::NO_CLOSE));
        let caption = root_caption_layout(style.window_chrome(), title_height, frame);
        let enabled_buttons = [
            (RootCaptionButton::Close, close_count),
            (RootCaptionButton::Maximize, i32::from(options.intersects(WindowOption::MAXIMIZE_BUTTON))),
            (RootCaptionButton::Minimize, i32::from(options.intersects(WindowOption::MINIMIZE_BUTTON))),
        ];
        let leading_count = enabled_buttons
            .iter()
            .filter(|(button, _)| caption_side(style.window_chrome(), *button) == CaptionSide::Leading)
            .map(|(_, count)| *count)
            .sum::<i32>();
        let trailing_count = enabled_buttons
            .iter()
            .filter(|(button, _)| caption_side(style.window_chrome(), *button) == CaptionSide::Trailing)
            .map(|(_, count)| *count)
            .sum::<i32>();
        let inner_spacing = style.window_chrome().inner_spacing.max(0);
        let leading_width = caption.extent.saturating_mul(leading_count).saturating_add(if leading_count > 0 {
            inner_spacing.saturating_add(caption.leading_inset)
        } else {
            0
        });
        let trailing_width = caption.extent.saturating_mul(trailing_count).saturating_add(if trailing_count > 0 {
            inner_spacing.saturating_add(caption.trailing_inset)
        } else {
            0
        });
        let caption_width = match style.window_chrome().title_alignment {
            TitleAlignment::Leading => leading_width.saturating_add(trailing_width),
            TitleAlignment::Centered => {
                // Centered titles reserve equal space using the larger actual button bank.
                leading_width.max(trailing_width).saturating_mul(2)
            }
            _ => unreachable!("canonical validation accepts only declared title alignments"),
        };
        let title_font = style.resolve_font_role(atlas, crate::runtime::FontRole::Title);
        let title_minimum_width = atlas
            .get_text_size(title_font, name)
            .width
            .saturating_add(caption_width)
            .saturating_add(title_padding_extent);
        minimum_width = minimum_width.max(title_minimum_width);
    }
    // Title and menu are chrome siblings outside application padding. Retain enough client height
    // for both plus the body's two padding edges even when the application child measures empty.
    minimum_height = minimum_height.max(title_extent.saturating_add(menu_height).saturating_add(vertical_content_extent));
    // The frame contributes one border on every outer edge.
    let minimum_outer = Dimensioni::new(
        minimum_width.saturating_add(horizontal_frame_extent),
        minimum_height.saturating_add(vertical_frame_extent),
    );
    // Intrinsic width compares full-width menu chrome with the independently padded application
    // child. Intrinsic height stacks title, menu, and body before the structural frame is added.
    let intrinsic_outer = Dimensioni::new(
        child_intrinsic
            .width
            .saturating_add(horizontal_content_extent)
            .max(menu_width)
            .saturating_add(horizontal_frame_extent)
            .max(minimum_outer.width),
        child_intrinsic
            .height
            .saturating_add(vertical_content_extent)
            .saturating_add(title_extent)
            .saturating_add(menu_height)
            .saturating_add(vertical_frame_extent)
            .max(minimum_outer.height),
    );

    // Shared frame geometry supplies the client rectangle used by both paint and layout.
    let client = crate::runtime::ui_node::frame::frame_geometry_with_insets(outer, frame).content_or_empty();
    let title =
        (!options.intersects(WindowOption::NO_TITLE)).then(|| Recti::new(client.x, client.y, client.width.max(0), title_height.min(client.height.max(0))));
    let (close, maximize, minimize) = if let Some(title) = title {
        let caption = root_caption_layout(style.window_chrome(), title.height, frame);
        let extent = caption.extent;
        let button_y = title.y.saturating_add(caption.top_inset);
        // Each field independently selects its bank. The order below runs from each bank's outer
        // edge inward, leaving the close control first and swapping only the other two roles.
        let mut leading_x = title.x.saturating_add(caption.leading_inset.min(title.width));
        let mut trailing_x = title.x.saturating_add(title.width.saturating_sub(caption.trailing_inset.min(title.width)));
        let mut allocate = |button| match caption_side(style.window_chrome(), button) {
            CaptionSide::Leading => allocate_leading_caption(&mut leading_x, trailing_x, button_y, extent),
            CaptionSide::Trailing => allocate_trailing_caption(leading_x, button_y, extent, &mut trailing_x),
            _ => unreachable!("canonical validation accepts only declared caption sides"),
        };
        let close = (!options.intersects(WindowOption::NO_CLOSE)).then(|| allocate(RootCaptionButton::Close));
        let (maximize, minimize) = match style.window_chrome().bank_order {
            CaptionBankOrder::MaximizeThenMinimize => {
                let maximize = options.intersects(WindowOption::MAXIMIZE_BUTTON).then(|| allocate(RootCaptionButton::Maximize));
                let minimize = options.intersects(WindowOption::MINIMIZE_BUTTON).then(|| allocate(RootCaptionButton::Minimize));
                (maximize, minimize)
            }
            CaptionBankOrder::MinimizeThenMaximize => {
                let minimize = options.intersects(WindowOption::MINIMIZE_BUTTON).then(|| allocate(RootCaptionButton::Minimize));
                let maximize = options.intersects(WindowOption::MAXIMIZE_BUTTON).then(|| allocate(RootCaptionButton::Maximize));
                (maximize, minimize)
            }
            _ => unreachable!("canonical validation accepts only declared caption bank orders"),
        };
        (close, maximize, minimize)
    } else {
        (None, None, None)
    };
    let mut body = client;
    if let Some(title) = title {
        // Remaining chrome and application content begin immediately below the title allocation.
        body.y = body.y.saturating_add(title.height);
        body.height = body.height.saturating_sub(title.height).max(0);
    }
    let menu_bar = menu_intrinsic.map(|_| {
        // Menus are chrome, not application content: span the unpadded client and consume their
        // measured height before any body inset is applied.
        let height = menu_height.min(body.height.max(0));
        let rect = Recti::new(body.x, body.y, body.width.max(0), height);
        body.y = body.y.saturating_add(height);
        body.height = body.height.saturating_sub(height).max(0);
        rect
    });
    // Apply the independent four-edge body inset only after all root-owned chrome has consumed its
    // authoritative rectangles. The checked helper returns an empty body for undersized windows.
    body = crate::runtime::ui_node::frame::frame_geometry_with_insets(body, content_insets).content_or_empty();
    body.width = body.width.max(0);
    body.height = body.height.max(0);
    let (resize_right, resize_bottom, resize_corner, resize_grip) = if !options.intersects(WindowOption::AUTO_SIZE | WindowOption::NO_RESIZE) {
        // Edge hit thickness follows the configured window border and remains one pixel for an
        // unframed or zero-width flat style. Only a theme with grip artwork reserves the larger
        // interior resize target; a transparent grip leaves client input with its widgets.
        let right_thickness = frame.right.max(1).min(outer.width.max(0));
        let bottom_thickness = frame.bottom.max(1).min(outer.height.max(0));
        let corner_size = style
            .metrics()
            .scrollbar_size
            .max(right_thickness)
            .max(bottom_thickness)
            .max(1)
            .min(outer.width.max(0))
            .min(outer.height.max(0));
        let far_x = outer.x.saturating_add(outer.width);
        let far_y = outer.y.saturating_add(outer.height);
        let legacy_corner = Recti::new(far_x.saturating_sub(corner_size), far_y.saturating_sub(corner_size), corner_size, corner_size);
        let overlap = style.metrics().resize_grip_frame_overlap.min(frame.right).min(frame.bottom).max(0);
        let (corner, grip) = if overlap > 0 {
            // The client determines where a theme's scrollbar-sized grow box begins. Its art can
            // replace only the authored inner frame pixels; the remaining outside edge stays
            // owned by the window-frame patch. The hit area includes that outside edge.
            let client_far_x = client.x.saturating_add(client.width);
            let client_far_y = client.y.saturating_add(client.height);
            let grip_x = client_far_x.saturating_sub(style.metrics().scrollbar_size.max(0)).max(outer.x);
            let grip_y = client_far_y.saturating_sub(style.metrics().scrollbar_size.max(0)).max(outer.y);
            let grip_right = client_far_x.saturating_add(overlap).min(far_x);
            let grip_bottom = client_far_y.saturating_add(overlap).min(far_y);
            let grip = Recti::new(
                grip_x,
                grip_y,
                grip_right.saturating_sub(grip_x).max(0),
                grip_bottom.saturating_sub(grip_y).max(0),
            );
            let corner = Recti::new(grip_x, grip_y, far_x.saturating_sub(grip_x).max(0), far_y.saturating_sub(grip_y).max(0));
            (corner, grip)
        } else {
            (legacy_corner, legacy_corner.positive_intersection(client).unwrap_or_default())
        };
        // Keep corner painting independent of mouse geometry: an integrated scrolling window may
        // still need its flat scroll-corner patch even when the grip role has no artwork.
        let corner = if has_resize_grip_artwork(style) {
            corner
        } else {
            Recti::new(
                far_x.saturating_sub(right_thickness),
                far_y.saturating_sub(bottom_thickness),
                right_thickness,
                bottom_thickness,
            )
        };
        let right = Recti::new(
            far_x.saturating_sub(right_thickness),
            outer.y,
            right_thickness,
            outer.height.saturating_sub(corner.height).max(0),
        );
        let bottom = Recti::new(
            outer.x,
            far_y.saturating_sub(bottom_thickness),
            outer.width.saturating_sub(corner.width).max(0),
            bottom_thickness,
        );
        (Some(right), Some(bottom), Some(corner), Some(grip))
    } else {
        (None, None, None, None)
    };
    RootChromeGeometry {
        client,
        title,
        menu_bar,
        close,
        minimize,
        maximize,
        body,
        resize_right,
        resize_bottom,
        resize_corner,
        resize_grip,
        minimum_outer,
        intrinsic_outer,
    }
}

/// Returns the configured edge for one concrete manager-owned caption button.
fn caption_side(chrome: &AssetChrome, button: RootCaptionButton) -> CaptionSide {
    // Exhaustive semantic mapping keeps geometry, title reservation, hit testing, and paint on the
    // same three recipe fields without indexing or string dispatch.
    match button {
        RootCaptionButton::Close => chrome.close_side,
        RootCaptionButton::Minimize => chrome.minimize_side,
        RootCaptionButton::Maximize => chrome.maximize_side,
    }
}

/// Resolves the selected edge reference once for both caption bank sizing and placement.
fn root_caption_layout(chrome: &AssetChrome, title_height: i32, frame: crate::runtime::SliceInsets) -> CaptionLayout {
    let height = title_height.max(0);
    let spacing = chrome.edge_spacing.max(0);
    let minimum = chrome.minimum_extent.max(0);
    match chrome.placement {
        CaptionPlacement::TitleCentered => {
            let extent = height.saturating_sub(spacing.saturating_mul(2)).max(minimum).min(height);
            let top_inset = height.saturating_sub(extent) / 2;
            // Frame cells already provide some outer clearance. Add only the missing side pixels
            // when the title-centered face has more clearance above than beside it.
            let outer_top = frame.top.saturating_add(top_inset);
            CaptionLayout {
                extent,
                top_inset,
                leading_inset: outer_top.saturating_sub(frame.left).max(0),
                trailing_inset: outer_top.saturating_sub(frame.right).max(0),
            }
        }
        CaptionPlacement::OuterEqual => {
            // The top and side frame cells already separate captions from the outer window edge.
            // Raise insufficient authored clearance to the thickest relevant frame edge so the
            // control stays inside the title; a minimum extent can still limit exact equality.
            let clearance = spacing.max(frame.top).max(frame.left).max(frame.right);
            let extent = height
                .saturating_add(frame.top)
                .saturating_sub(clearance.saturating_mul(2))
                .max(minimum)
                .min(height);
            let top_inset = clearance.saturating_sub(frame.top).min(height.saturating_sub(extent));
            CaptionLayout {
                extent,
                top_inset,
                leading_inset: clearance.saturating_sub(frame.left),
                trailing_inset: clearance.saturating_sub(frame.right),
            }
        }
        _ => unreachable!("canonical validation accepts only declared caption placements"),
    }
}

/// Removes one square caption allocation from the remaining leading title span.
fn allocate_leading_caption(leading_x: &mut i32, trailing_x: i32, y: i32, extent: i32) -> Recti {
    // Saturating arithmetic mirrors trailing allocation and collapses safely when banks meet.
    let remaining = trailing_x.saturating_sub(*leading_x).max(0);
    let width = extent.min(remaining);
    let rect = Recti::new(*leading_x, y, width, extent);
    *leading_x = leading_x.saturating_add(width);
    rect
}

/// Removes one square caption allocation from the remaining trailing title span.
fn allocate_trailing_caption(leading_x: i32, y: i32, extent: i32, trailing_x: &mut i32) -> Recti {
    // Saturating arithmetic keeps tiny or extreme programmed windows total while preserving exact
    // ordinary pixel geometry.
    let remaining = trailing_x.saturating_sub(leading_x).max(0);
    let width = extent.min(remaining);
    *trailing_x = trailing_x.saturating_sub(width);
    Recti::new(*trailing_x, y, width, extent)
}

/// Returns the title-text allocation after reserving the selected layout's caption banks.
fn root_title_text_rect(title: Recti, geometry: RootChromeGeometry, chrome: &AssetChrome) -> Recti {
    let title_end = title.x.saturating_add(title.width);
    let (leading_bank_end, trailing_bank_start) = root_caption_bank_edges(geometry, chrome);
    let inner_spacing = chrome.inner_spacing.max(0);
    let leading_end = leading_bank_end
        .map(|edge| edge.saturating_add(inner_spacing).min(title_end))
        .unwrap_or(title.x);
    let trailing_start = trailing_bank_start
        .map(|edge| edge.saturating_sub(inner_spacing).max(title.x))
        .unwrap_or(title_end);
    match chrome.title_alignment {
        TitleAlignment::Leading => {
            // Leading text consumes the exact gap remaining between independently selected banks.
            Recti::new(leading_end, title.y, trailing_start.saturating_sub(leading_end).max(0), title.height)
        }
        TitleAlignment::Centered => {
            // Centered text reserves the larger actual bank and its inner gap on both sides of the
            // complete title, so an asymmetric button arrangement cannot shift the label.
            let leading_reserve = leading_end.saturating_sub(title.x).max(0);
            let trailing_reserve = title_end.saturating_sub(trailing_start).max(0);
            let reserve = leading_reserve.max(trailing_reserve).min(title.width.max(0) / 2);
            Recti::new(
                title.x.saturating_add(reserve),
                title.y,
                title.width.saturating_sub(reserve.saturating_mul(2)).max(0),
                title.height,
            )
        }
        _ => unreachable!("canonical validation accepts only declared title alignments"),
    }
}

/// Centers title glyphs within the drawable title rows while retaining full-width bank spacing.
fn root_title_text_position(
    style: &Skin,
    atlas: &AtlasHandle,
    font: FontId,
    name: &str,
    text: Recti,
    title_content: Option<Recti>,
    options: WidgetOption,
) -> Vec2i {
    let content = title_content.unwrap_or(text);
    let drawable = Recti::new(text.x, content.y, text.width, content.height);
    let mut position = crate::runtime::ui_node::text_layout::control_text_position_with_font(style, atlas, font, name, drawable, options);
    let line_height = atlas.get_font_height(font) as i32;
    if (content.y != text.y || content.height != text.height) && content.height >= line_height {
        // A one-pixel remainder belongs below the glyphs only when the title has no reserved
        // separator. With an authored content cell, round the free space to the nearest pixel.
        // This moves the Mac title above its two separator rows without moving Windows 3.11,
        // whose one excluded row leaves an odd three-pixel free span around this font.
        position.y = content.y.saturating_add(content.height.saturating_sub(line_height).saturating_add(1) / 2);
    }
    position
}

/// Returns the innermost edge of each non-empty caption bank.
fn root_caption_bank_edges(geometry: RootChromeGeometry, chrome: &AssetChrome) -> (Option<i32>, Option<i32>) {
    let captions = [
        (RootCaptionButton::Close, geometry.close),
        (RootCaptionButton::Maximize, geometry.maximize),
        (RootCaptionButton::Minimize, geometry.minimize),
    ];
    let leading_end = captions
        .iter()
        .filter(|(button, _)| caption_side(chrome, *button) == CaptionSide::Leading)
        .filter_map(|(_, caption)| *caption)
        .map(|caption| caption.x.saturating_add(caption.width))
        .max();
    let trailing_start = captions
        .iter()
        .filter(|(button, _)| caption_side(chrome, *button) == CaptionSide::Trailing)
        .filter_map(|(_, caption)| *caption)
        .map(|caption| caption.x)
        .min();
    (leading_end, trailing_start)
}

/// Returns unstriped fields between the title artwork and each populated caption bank.
fn root_caption_bank_spacing_rects(title_content: Recti, geometry: RootChromeGeometry, chrome: &AssetChrome) -> [Option<Recti>; 2] {
    let spacing = chrome.inner_spacing.max(0);
    if spacing == 0 || !title_content.has_positive_area() {
        return [None, None];
    }
    let (leading_end, trailing_start) = root_caption_bank_edges(geometry, chrome);
    let leading = leading_end
        .map(|edge| Recti::new(edge, title_content.y, spacing, title_content.height))
        .and_then(|rect| rect.positive_intersection(title_content));
    let trailing = trailing_start
        .map(|edge| Recti::new(edge.saturating_sub(spacing), title_content.y, spacing, title_content.height))
        .and_then(|rect| rect.positive_intersection(title_content));
    [leading, trailing]
}

/// Returns a title height large enough for the configured title font and padding.
fn root_titlebar_height(style: &Skin, atlas: &AtlasHandle) -> i32 {
    // The style value acts as a minimum rather than allowing text to escape a too-short title.
    let title_font = style.resolve_font_role(atlas, crate::runtime::FontRole::Title);
    let font_height = atlas.get_font_height(title_font) as i32;
    let vertical_padding = (style.metrics().padding.max(0) / 2).max(1);
    let text_height = font_height.saturating_add(vertical_padding.saturating_mul(2));
    style.metrics().title_height.max(text_height)
}

/// Resolves window, dialog, or popup artwork while preserving each family's frame geometry.
fn root_frame_patch(style: &Skin, frame_kind: RootFrameKind, active: bool, enabled: bool) -> crate::runtime::NinePatch {
    // Each root kind's base frame artwork is the visual corner-span authority for both of its
    // activation variants. Keeping the ordinary, dialog, and popup families independent allows a
    // classic theme to combine long L-shaped window corners, a thick dialog outline, and a compact
    // black transient frame without geometry or artwork leaking between them.
    // Structural client and resize thickness lives in Skin::window_border, so long transparent L
    // corners do not enlarge the client inset. Matching active visual insets still prevents focus
    // changes from moving or scaling the corner art itself.
    match frame_kind {
        RootFrameKind::Window | RootFrameKind::Dialog => {
            let role = match frame_kind {
                RootFrameKind::Window => ChromeRole::WindowFrame,
                RootFrameKind::Dialog => ChromeRole::DialogFrame,
                RootFrameKind::Popup => unreachable!("popup frame was excluded by the outer match"),
            };
            let visual_insets = style.chrome(role, ChromeState::Base).patch.insets;
            style.chrome(role, ChromeState::from_window(enabled, active)).patch.with_insets(visual_insets)
        }
        RootFrameKind::Popup => {
            let state = if enabled { MenuState::Normal } else { MenuState::Disabled };
            style.menu(MenuRole::Popup, state).patch
        }
    }
}

/// Resolves the noninteractive fill painted below one complete root surface.
fn root_background_patch(style: &Skin, frame_kind: RootFrameKind, enabled: bool) -> crate::runtime::NinePatch {
    // Ordinary windows and modal dialogs share the window surface because both consume the same
    // client-area palette value. Popup windows remain menu surfaces: their menu patch supplies the
    // structural inset as well as the fill shared with compact popup menus.
    let patch = match frame_kind {
        RootFrameKind::Window | RootFrameKind::Dialog => {
            let state = if enabled { SurfaceState::Normal } else { SurfaceState::Disabled };
            style.surface(SurfaceRole::Window, state).patch
        }
        RootFrameKind::Popup => {
            let state = if enabled { MenuState::Normal } else { MenuState::Disabled };
            style.menu(MenuRole::Popup, state).patch
        }
    };

    // Root background painting needs only the stretchable center. Flattening destination insets
    // also covers transparent pixels below decorative frame artwork without drawing a second edge.
    patch.with_insets(crate::runtime::SliceInsets::ZERO)
}

/// Records the optional external shadow, then the root surface behind content and chrome.
pub(super) fn record_root_background(
    display_list: &mut crate::runtime::render::DisplayList,
    viewport: Recti,
    rect: Recti,
    options: WindowOption,
    style: &Skin,
    frame_kind: RootFrameKind,
    active: bool,
    enabled: bool,
) -> Result<(), neocogi_com_sdk::NcStatus> {
    // Chrome uses a screen-space painter because it is outside the retained application tree.
    let mut painter = Painter::screen_space(display_list, viewport);
    // A shadow belongs behind the complete surface. Its translated rectangle may extend past
    // the window while remaining clipped to the inherited viewport; layout and input keep rect.
    // Zero displacement is the opt-out for themes that do not request an external decoration.
    let offset = style.window_chrome().shadow_offset;
    if options.intersects(WindowOption::FRAME) && frame_kind != RootFrameKind::Popup && (offset.x != 0 || offset.y != 0) {
        let shadow = style
            .chrome(ChromeRole::WindowShadow, ChromeState::from_window(enabled, active && enabled))
            .patch;
        painter.nine_patch(
            Recti::new(rect.x.saturating_add(offset.x), rect.y.saturating_add(offset.y), rect.width, rect.height),
            shadow,
        )?;
    }
    // Pointer interaction and activation belong to chrome, not the application background.
    // Explicit root disabling is the only transition that selects another surface state.
    let _ = crate::runtime::ui_node::frame::paint_internal_frame(&mut painter, rect, root_background_patch(style, frame_kind, enabled))?;
    Ok(())
}

/// Records the noninteractive pointer in the gap reserved for a widget-anchored popup.
/// The fitted side can differ from the request. Tiny or overlapping placements omit the pointer.
pub(super) fn record_popup_pointer(
    list: &mut crate::runtime::render::DisplayList, clip: Recti, popup: Recti, anchor: Recti,
    preferred: neocogi_ui::abi::core::PopupSide, style: &Skin, enabled: bool,
) -> Result<(), neocogi_com_sdk::NcStatus> {
    use crate::runtime::{NinePatchCell, NinePatchContent};
    use neocogi_ui::abi::core::{Point, PopupSide};
    let depth = super::roots::POPUP_POINTER;
    let horizontal = matches!(preferred, PopupSide::Left | PopupSide::Right);
    // Work in cross/forward coordinates so flipping and edge clearance share one calculation.
    let (across, forward, breadth, length, trigger_across, trigger_length, trigger_forward, trigger_depth) = if horizontal {
        (popup.y, popup.x, popup.height, popup.width, anchor.y, anchor.height, anchor.x, anchor.width)
    } else {
        (popup.x, popup.y, popup.width, popup.height, anchor.x, anchor.width, anchor.y, anchor.height)
    };
    if breadth < 2 * depth + 2 || length <= 0 {
        return Ok(());
    }
    let end = forward.saturating_add(length);
    let trigger_end = trigger_forward.saturating_add(trigger_depth);
    let (tip, base) = if forward.saturating_sub(trigger_end) >= depth {
        (forward.saturating_sub(depth), forward.saturating_add(1))
    } else if trigger_forward.saturating_sub(end) >= depth {
        (end.saturating_add(depth), end.saturating_sub(1))
    } else {
        return Ok(());
    };
    let center = trigger_across.saturating_add(trigger_length / 2).clamp(across.saturating_add(depth), across.saturating_add(breadth.saturating_sub(depth)));
    let point = |a, f| if horizontal { Point { x: f, y: a } } else { Point { x: a, y: f } };
    let points = [point(center - depth, base), point(center, tip), point(center + depth, base)];
    let visual = style.menu(MenuRole::Popup, if enabled { MenuState::Normal } else { MenuState::Disabled });
    let (fill, border) = match visual.patch.content {
        NinePatchContent::Flat { cells } => {
            let color = |cell| match cell { NinePatchCell::Color { color } => color, NinePatchCell::Empty => visual.content_color };
            (color(cells.center), color(cells.top))
        }
        // Image-backed themes have no sampled CPU pixels. Their popup foreground provides a visible cue.
        NinePatchContent::Image { .. } => (visual.content_color, visual.content_color),
    };
    let mut painter = Painter::screen_space(list, clip);
    painter.fill_integer_polygon(&points, fill)?;
    let vector = |p: Point| rs_math3d::Vec2f::new(p.x as f32, p.y as f32);
    painter.stroke_line(vector(points[0]), vector(points[1]), 1., border)?;
    painter.stroke_line(vector(points[1]), vector(points[2]), 1., border)
}

/// Records the frame border, title, and resize visuals that must appear above child content.
pub(super) fn record_root_overlay(
    display_list: &mut crate::runtime::render::DisplayList,
    viewport: Recti,
    outer: Recti,
    options: WindowOption,
    name: &str,
    geometry: RootChromeGeometry,
    style: &Skin,
    atlas: &AtlasHandle,
    frame_kind: RootFrameKind,
    active: bool,
    enabled: bool,
    visual: RootChromeVisualState,
) -> Result<(), neocogi_com_sdk::NcStatus> {
    // Reuse committed geometry so hit-testing and painting cannot disagree within one UI commit.
    let mut painter = Painter::screen_space(display_list, viewport);
    // Explicit disabling wins over activation. Pointer interaction is reserved for caption and
    // resize controls and cannot enter the chrome family.
    let chrome_active = active && enabled;
    let chrome_state = ChromeState::from_window(enabled, chrome_active);
    // The theme's activation visibility policy applies to caption faces and the resize grip,
    // including untitled windows. Pointer states still select the visible control's artwork.
    let controls_visible = match style.window_chrome().show_without_activation {
        0 => chrome_active,
        1 => true,
        _ => unreachable!("canonical validation accepts only boolean chrome flags"),
    };
    if options.intersects(WindowOption::FRAME) {
        // The semantic surface already filled the root before application content. Draw only the
        // frame's eight decorative cells here so its image center can never become a hidden second
        // source of window background color.
        painter.nine_patch(outer, root_frame_patch(style, frame_kind, chrome_active, enabled).without_center())?;
    }
    if let Some(title) = geometry.title {
        let title_visual = style.chrome(ChromeRole::Title, chrome_state);
        let title_content = crate::runtime::ui_node::frame::paint_internal_frame(&mut painter, title, title_visual.patch)?;
        let title_backdrop = match (chrome_active, style.window_chrome().has_backdrop) {
            (true, 1) => Some((packed_color(style.window_chrome().backdrop_rgba), style.window_chrome().backdrop_padding)),
            (false, _) | (true, 0) => None,
            (true, _) => unreachable!("canonical validation accepts only boolean chrome flags"),
        };
        if let (Some((backdrop, _)), Some(title_content)) = (title_backdrop, title_content) {
            // Clear the inner side of each populated caption bank before painting its controls.
            // The same title color used behind the label makes the gap part of the title field.
            for spacing in root_caption_bank_spacing_rects(title_content, geometry, style.window_chrome())
                .into_iter()
                .flatten()
            {
                painter.fill_rect(spacing, backdrop)?;
            }
        }
        let text = root_title_text_rect(title, geometry, style.window_chrome());
        if text.width > 0 && text.height > 0 {
            let color = title_visual.content_color;
            let options = match style.window_chrome().title_alignment {
                TitleAlignment::Leading => crate::runtime::WidgetOption::NONE,
                TitleAlignment::Centered => crate::runtime::WidgetOption::ALIGN_CENTER,
                _ => unreachable!("canonical validation accepts only declared title alignments"),
            };
            let title_font = style.resolve_font_role(atlas, crate::runtime::FontRole::Title);
            let position = root_title_text_position(style, atlas, title_font, name, text, title_content, options);
            if let Some((backdrop, horizontal_padding)) = title_backdrop
                && let Some(title_content) = title_content
            {
                // Keep the backdrop inside the title patch's content cell. Fixed patch rows such
                // as Platinum's lower shadow and black separator must remain uninterrupted beneath
                // the label. Horizontal alignment still uses the complete title allocation.
                let measured = atlas.get_text_size(title_font, name);
                let horizontal_padding = horizontal_padding.max(0);
                let desired_label = Recti::new(
                    position.x.saturating_sub(horizontal_padding),
                    title_content.y,
                    measured.width.saturating_add(horizontal_padding.saturating_mul(2)),
                    title_content.height,
                );
                if let Some(label) = desired_label
                    .positive_intersection(text)
                    .and_then(|label| label.positive_intersection(title_content))
                {
                    painter.fill_rect(label, backdrop)?;
                }
            }
            painter.with_clip(text, |painter| painter.text(title_font, name, position, color))?;
        }
        if controls_visible {
            // The activation-specific recipe flag controls presentation and matches pointer hit
            // testing without overloading the interaction state used to paint the button itself.
            for button in [RootCaptionButton::Minimize, RootCaptionButton::Maximize, RootCaptionButton::Close] {
                if let Some(rect) = geometry.caption(button) {
                    paint_caption_button(&mut painter, rect, button, style, atlas, chrome_active, enabled, visual)?;
                }
            }
        }
    }
    paint_window_corner(&mut painter, geometry.resize_grip, style, chrome_state, visual)?;
    Ok(())
}

/// Records already-selected corner layers in the shared window allocation. Content components
/// choose the presentation; this renderer owns no scrollbar/layout inference or duplicate state.
fn paint_window_corner(
    painter: &mut Painter<'_>,
    corner: Option<Recti>,
    style: &Skin,
    chrome: ChromeState,
    visual: RootChromeVisualState,
) -> Result<(), neocogi_com_sdk::NcStatus> {
    use neocogi_ui::abi::core::WindowCornerStyle;
    let Some(corner) = corner.filter(|rect| rect.width > 0 && rect.height > 0) else {
        return Ok(());
    };
    if matches!(visual.corner, WindowCornerStyle::ScrollCorner | WindowCornerStyle::ScrollCornerWithGrip) {
        let patch = style.chrome(ChromeRole::WindowScrollCorner, chrome).patch;
        let _ = crate::runtime::ui_node::frame::paint_internal_frame(painter, corner, patch)?;
    }
    if matches!(visual.corner, WindowCornerStyle::ResizeGrip | WindowCornerStyle::ScrollCornerWithGrip) {
        let state = ControlState::Enabled(visual.part_pointer_state(RootChromePart::Resize(RootResizeAxis::Both)));
        let patch = style.control(ControlRole::ResizeGrip, state).patch;
        let _ = crate::runtime::ui_node::frame::paint_internal_frame(painter, corner, patch)?;
    }
    Ok(())
}

/// Records one stateful caption control and its manager-owned semantic symbol.
fn paint_caption_button(
    painter: &mut Painter<'_>,
    rect: Recti,
    button: RootCaptionButton,
    style: &Skin,
    atlas: &AtlasHandle,
    window_active: bool,
    window_enabled: bool,
    visual: RootChromeVisualState,
) -> Result<(), neocogi_com_sdk::NcStatus> {
    let role = match button {
        RootCaptionButton::Minimize => ControlRole::MinimizeButton,
        RootCaptionButton::Maximize if visual.maximized => ControlRole::RestoreButton,
        RootCaptionButton::Maximize => ControlRole::MaximizeButton,
        RootCaptionButton::Close => ControlRole::CloseButton,
    };
    let state = if !window_enabled {
        ControlState::Disabled
    } else if window_active {
        ControlState::Enabled(visual.part_pointer_state(RootChromePart::Caption(button)))
    } else {
        ControlState::Enabled(PointerState::Normal)
    };
    // Resolve the face and content color together so the caption consumes one ordinary control
    // visual. There is no independently selected glyph role or chrome-layout drawing flag.
    let appearance = style.control(role, state);
    let Some(content) = crate::runtime::ui_node::frame::paint_internal_frame(painter, rect, appearance.patch)? else {
        return Ok(());
    };
    let color = appearance.content_color;
    match button {
        RootCaptionButton::Close => {
            // Close retains the atlas icon already required by every Skin and test atlas.
            painter.icon(style.resolve_icon_role(atlas, crate::runtime::IconRole::Close), content, color)?;
        }
        RootCaptionButton::Minimize => {
            // A centered lower horizontal stroke supplies a deterministic flat fallback over either
            // flat or image-backed button art without adding required atlas roles.
            let width = (content.width / 2).max(1);
            let x = content.x.saturating_add(content.width.saturating_sub(width) / 2);
            let y = content.y.saturating_add((content.height.saturating_mul(2) / 3).max(0));
            painter.fill_rect(Recti::new(x, y, width, 1.min(content.height.max(0))), color)?;
        }
        RootCaptionButton::Maximize if visual.maximized => {
            // Two offset outlines communicate restoration while staying legible at classic bitmap
            // title sizes. Clipping in Painter handles tiny caption allocations safely.
            let size = (content.width.min(content.height) / 2).max(1);
            let back = Recti::new(content.x.saturating_add(size / 3), content.y, size, size);
            let front = Recti::new(content.x, content.y.saturating_add(size / 3), size, size);
            painter.stroke_rect(back, 1, color)?;
            painter.stroke_rect(front, 1, color)?;
        }
        RootCaptionButton::Maximize => {
            // One centered outline is the flat maximize glyph; themed PNGs remain the background.
            let size = (content.width.min(content.height) / 2).max(1);
            let x = content.x.saturating_add(content.width.saturating_sub(size) / 2);
            let y = content.y.saturating_add(content.height.saturating_sub(size) / 2);
            painter.stroke_rect(Recti::new(x, y, size, size), 1, color)?;
        }
    }
    Ok(())
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    //! Focused interaction-state tests for manager-owned chrome roles.

    use super::*;

    /// A shadow is a stateful paint operation below the surface, independent of the frame's
    /// layout and resize hit regions. Unframed roots, popups, and zero offsets opt out.
    #[test]
    fn window_shadow_uses_activation_and_paints_outside_unchanged_geometry() {
        let atlas = crate::runtime::test_support::test_atlas();
        let mut style = crate::runtime::test_support::test_skin(&atlas);
        let outer = Recti::new(20, 30, 80, 60);
        let viewport = Recti::new(0, 0, 200, 140);
        let record = |style: &Skin, kind, options, active, enabled| {
            let mut list = crate::runtime::render::DisplayList::default();
            record_root_background(&mut list, viewport, outer, options, style, kind, active, enabled).unwrap();
            list.debug_nine_patches()
        };
        let bounds = |rect: Recti| (rect.x, rect.y, rect.width, rect.height);
        assert_eq!(record(&style, RootFrameKind::Window, WindowOption::FRAME, true, true).len(), 1);
        for state in [ChromeState::Base, ChromeState::Active, ChromeState::Disabled] {
            let crate::runtime::NinePatchContent::Flat { cells } = style.chrome(ChromeRole::WindowShadow, state).patch.content else {
                panic!("default shadow must be transparent flat artwork")
            };
            assert!(matches!(cells.center, crate::runtime::NinePatchCell::Empty));
        }
        let geometry_for = |style: &Skin| {
            root_chrome_geometry(
                outer,
                Dimensioni::new(10, 10),
                None,
                "",
                WindowOption::FRAME,
                RootFrameKind::Window,
                style,
                &atlas,
            )
        };
        let before = geometry_for(&style);
        style.window_chrome_mut().shadow_offset = neocogi_ui::Point { x: 1, y: -1 };
        for (state, shade) in [(ChromeState::Base, 17), (ChromeState::Active, 31), (ChromeState::Disabled, 47)] {
            crate::runtime::test_support::replace_chrome_patch(
                &mut style,
                ChromeRole::WindowShadow,
                state,
                crate::runtime::NinePatch::solid(crate::runtime::color(shade, shade, shade, 255)),
            );
        }
        for kind in [RootFrameKind::Window, RootFrameKind::Dialog] {
            for active in [false, true] {
                for enabled in [false, true] {
                    let patches = record(&style, kind, WindowOption::FRAME, active, enabled);
                    assert_eq!(patches.len(), 2);
                    assert_eq!(bounds(patches[0].0), (21, 29, 80, 60));
                    assert_eq!(bounds(patches[0].1), bounds(viewport), "shadow must not be clipped to the window itself");
                    assert_eq!(bounds(patches[1].0), bounds(outer), "surface follows the shadow at its original allocation");
                    let crate::runtime::NinePatchContent::Flat { cells } = patches[0].2.content else {
                        panic!("test shadow is flat")
                    };
                    let crate::runtime::NinePatchCell::Color { color } = cells.center else {
                        panic!("test shadow has a visible center")
                    };
                    assert_eq!(
                        color.r,
                        if !enabled {
                            47
                        } else if active {
                            31
                        } else {
                            17
                        }
                    );
                }
            }
        }
        let after = geometry_for(&style);
        assert_eq!(bounds(before.client), bounds(after.client));
        assert_eq!(bounds(before.body), bounds(after.body));
        assert_eq!(before.resize_right.map(bounds), after.resize_right.map(bounds));
        assert_eq!(before.resize_bottom.map(bounds), after.resize_bottom.map(bounds));
        assert_eq!(before.resize_corner.map(bounds), after.resize_corner.map(bounds));
        assert_eq!(record(&style, RootFrameKind::Window, WindowOption::NONE, true, true).len(), 1);
        assert_eq!(record(&style, RootFrameKind::Popup, WindowOption::FRAME, true, true).len(), 1);
    }

    /// Verifies caption and resize capture select pressed art only over the originating region.
    #[test]
    fn chrome_visual_state_requires_matching_hover_for_pressed_art() {
        let close = RootChromePart::Caption(RootCaptionButton::Close);
        let right = RootChromePart::Resize(RootResizeAxis::Width);

        let close_pressed = RootChromeVisualState {
            hovered: Some(close),
            interaction: RootInteraction::Caption(RootCaptionButton::Close),
            maximized: false,
            corner: neocogi_ui::abi::core::WindowCornerStyle::Hidden,
        };
        assert_eq!(close_pressed.part_pointer_state(close), PointerState::Pressed);

        let close_outside = RootChromeVisualState {
            hovered: Some(RootChromePart::Title),
            interaction: RootInteraction::Caption(RootCaptionButton::Close),
            maximized: false,
            corner: neocogi_ui::abi::core::WindowCornerStyle::Hidden,
        };
        assert_eq!(close_outside.part_pointer_state(close), PointerState::Normal);

        let width_pressed = RootChromeVisualState {
            hovered: Some(right),
            interaction: RootInteraction::Resizing(RootResizeAxis::Width),
            maximized: false,
            corner: neocogi_ui::abi::core::WindowCornerStyle::Hidden,
        };
        assert_eq!(width_pressed.part_pointer_state(right), PointerState::Pressed);
    }

    /// Inactive roots without window scrollbars retain their plain frame while hiding the grip. Themes that show
    /// controls without activation keep their grip; availability and pointer artwork stay separate.
    #[test]
    fn resize_grip_obeys_window_control_activation_visibility() {
        let atlas = crate::runtime::test_support::test_atlas();
        let mut style = crate::runtime::test_support::test_skin(&atlas);
        let part = RootChromePart::Resize(RootResizeAxis::Both);
        let grip = Recti::new(54, 34, 20, 20);
        let geometry = RootChromeGeometry {
            resize_grip: Some(grip),
            ..RootChromeGeometry::default()
        };
        let states = [(PointerState::Normal, 17), (PointerState::Hovered, 31), (PointerState::Pressed, 47)];
        for (pointer, shade) in states {
            let state = ControlState::Enabled(pointer);
            let mut appearance = style.control(ControlRole::ResizeGrip, state);
            appearance.patch = crate::runtime::NinePatch::solid(crate::runtime::color(shade, shade, shade, 255));
            style.set_control(ControlRole::ResizeGrip, state, appearance);
        }
        for show_inactive in [false, true] {
            style.window_chrome_mut().show_without_activation = u8::from(show_inactive);
            for active in [false, true] {
                for enabled in [false, true] {
                    for (pointer, shade) in states {
                        let visual = RootChromeVisualState {
                            hovered: (pointer != PointerState::Normal).then_some(part),
                            interaction: if pointer == PointerState::Pressed {
                                RootInteraction::Resizing(RootResizeAxis::Both)
                            } else {
                                RootInteraction::None
                            },
                            maximized: false,
                            corner: crate::support::scroll::window_corner_style(show_inactive, active, enabled, false),
                        };
                        let mut display_list = crate::runtime::render::DisplayList::default();
                        record_root_overlay(
                            &mut display_list,
                            Recti::new(0, 0, 120, 100),
                            Recti::new(0, 0, 80, 60),
                            WindowOption::FRAME,
                            "",
                            geometry,
                            &style,
                            &atlas,
                            RootFrameKind::Window,
                            active,
                            enabled,
                            visual,
                        )
                        .unwrap();
                        let patches = display_list.debug_nine_patches();
                        let visible = enabled && (active || show_inactive);
                        assert_eq!(
                            patches.len(),
                            1 + usize::from(visible),
                            "active={active}, enabled={enabled}, show_inactive={show_inactive}"
                        );
                        // The window frame is always recorded, including when the grip is hidden.
                        assert!(!patches[0].2.center_visible);
                        if visible {
                            let (rect, _, patch) = patches[1];
                            assert_eq!((rect.x, rect.y, rect.width, rect.height), (54, 34, 20, 20));
                            let crate::runtime::NinePatchContent::Flat { cells } = patch.content else {
                                panic!("test grip is a solid patch")
                            };
                            let crate::runtime::NinePatchCell::Color { color } = cells.center else {
                                panic!("test grip has a colored center")
                            };
                            assert_eq!((color.r, color.g, color.b, color.a), (shade, shade, shade, 255));
                        }
                    }
                }
            }
        }
    }

    /// Corner ownership follows real bar presence independently of activation and resize marks.
    #[test]
    fn window_scroll_corner_uses_chrome_state_only_while_bars_and_corner_exist() {
        use neocogi_ui::abi::core::ScrollbarPresence;
        let atlas = crate::runtime::test_support::test_atlas();
        let mut style = crate::runtime::test_support::test_skin(&atlas);
        style.window_chrome_mut().show_without_activation = 0;
        for (state, shade) in [(ChromeState::Base, 17), (ChromeState::Active, 31), (ChromeState::Disabled, 47)] {
            crate::runtime::test_support::replace_chrome_patch(
                &mut style,
                ChromeRole::WindowScrollCorner,
                state,
                crate::runtime::NinePatch::solid(crate::runtime::color(shade, shade, shade, 255)),
            );
        }
        let mut grip = style.control(ControlRole::ResizeGrip, ControlState::Enabled(PointerState::Normal));
        grip.patch = crate::runtime::NinePatch::solid(crate::runtime::color(61, 61, 61, 255));
        style.set_control(ControlRole::ResizeGrip, ControlState::Enabled(PointerState::Normal), grip);
        for presence in [
            ScrollbarPresence::None,
            ScrollbarPresence::Horizontal,
            ScrollbarPresence::Vertical,
            ScrollbarPresence::Both,
        ] {
            for active in [false, true] {
                for enabled in [false, true] {
                    for resizable in [false, true] {
                        let geometry = RootChromeGeometry {
                            resize_grip: resizable.then_some(Recti::new(54, 34, 20, 20)),
                            ..RootChromeGeometry::default()
                        };
                        let mut list = crate::runtime::render::DisplayList::default();
                        let mut visual = RootChromeVisualState::idle();
                        visual.corner = crate::support::scroll::window_corner_style(false, active, enabled, presence != ScrollbarPresence::None);
                        record_root_overlay(
                            &mut list,
                            Recti::new(0, 0, 120, 100),
                            Recti::new(0, 0, 80, 60),
                            WindowOption::FRAME,
                            "",
                            geometry,
                            &style,
                            &atlas,
                            RootFrameKind::Window,
                            active,
                            enabled,
                            visual,
                        )
                        .unwrap();
                        let corner_visible = resizable && presence != ScrollbarPresence::None;
                        let grip_visible = resizable && active && enabled;
                        let patches = list.debug_nine_patches();
                        assert_eq!(patches.len(), 1 + usize::from(corner_visible) + usize::from(grip_visible));
                        if corner_visible {
                            let (rect, _, patch) = patches[1];
                            assert_eq!((rect.x, rect.y, rect.width, rect.height), (54, 34, 20, 20));
                            let crate::runtime::NinePatchContent::Flat { cells } = patch.content else {
                                panic!("flat corner")
                            };
                            let crate::runtime::NinePatchCell::Color { color } = cells.center else {
                                panic!("colored corner")
                            };
                            assert_eq!(
                                color.r,
                                if !enabled {
                                    47
                                } else if active {
                                    31
                                } else {
                                    17
                                }
                            );
                        }
                    }
                }
            }
        }
    }

    /// Verifies caption symbols use the control content color instead of a second appearance role.
    #[test]
    fn transparent_caption_content_color_suppresses_the_manager_owned_symbol() {
        let atlas = crate::runtime::test_support::test_atlas();
        let opaque = crate::runtime::test_support::test_skin(&atlas);
        let state = ControlState::Enabled(PointerState::Normal);
        let mut complete_face = opaque.clone();
        let mut visual = complete_face.control(ControlRole::CloseButton, state);
        visual.content_color.a = 0;
        complete_face.set_control(ControlRole::CloseButton, state, visual);

        let record_count = |style: &Skin| {
            // Paint the same face through the production helper. Only the ordinary content color
            // channel differs, so the opaque result must contain exactly one additional icon op.
            let mut display_list = crate::runtime::render::DisplayList::default();
            let mut painter = Painter::screen_space(&mut display_list, Recti::new(0, 0, 32, 32));
            paint_caption_button(
                &mut painter,
                Recti::new(4, 4, 16, 16),
                RootCaptionButton::Close,
                style,
                &atlas,
                true,
                true,
                RootChromeVisualState::idle(),
            )
            .unwrap();
            display_list.debug_operation_count()
        };

        assert_eq!(record_count(&opaque), record_count(&complete_face) + 1);
    }

    /// Verifies asymmetric Platinum caption banks still leave a symmetric title-label allocation.
    #[test]
    fn classic_mac_title_text_reserves_equal_leading_and_trailing_spans() {
        let title = Recti::new(20, 30, 160, 18);
        let geometry = RootChromeGeometry {
            title: Some(title),
            close: Some(Recti::new(20, 33, 12, 12)),
            maximize: Some(Recti::new(156, 33, 12, 12)),
            minimize: Some(Recti::new(168, 33, 12, 12)),
            ..RootChromeGeometry::default()
        };

        // The two-control trailing bank is twenty-four pixels wide, so the centered title must
        // reserve the same twenty-eight pixels, including the inner gap, even though the leading
        // bank contains only close. The resulting rectangle remains centered on the whole title.
        let chrome = crate::runtime::test_support::classic_mac_chrome(crate::runtime::color(0, 0, 0, 255));
        let text = root_title_text_rect(title, geometry, &chrome);
        assert_eq!((text.x, text.y, text.width, text.height), (48, 30, 104, 18));
        assert_eq!(
            text.x.saturating_mul(2).saturating_add(text.width),
            title.x.saturating_mul(2).saturating_add(title.width)
        );
    }

    /// Only the two-row Mac separator changes the title baseline for the bundled even-height font.
    #[test]
    fn title_text_uses_drawable_patch_rows_without_shifting_one_row_windows_separator() {
        let atlas = crate::runtime::test_support::test_atlas();
        let skin = crate::runtime::test_support::test_skin(&atlas);
        let font = skin.resolve_font_role(&atlas, crate::runtime::FontRole::Title);
        let title = Recti::new(20, 30, 100, 20);
        let position_for = |height| {
            root_title_text_position(
                &skin,
                &atlas,
                font,
                "Title",
                title,
                Some(Recti::new(title.x, title.y, title.width, height)),
                WidgetOption::ALIGN_CENTER,
            )
        };
        assert_eq!(atlas.get_font_height(font), 10);
        let windows_95 = position_for(20);
        let windows_311 = position_for(19);
        let mac_os_9 = position_for(18);
        assert_eq!(windows_311.y, windows_95.y);
        assert_eq!(mac_os_9.y, windows_95.y - 1);
        assert_eq!(mac_os_9.x, windows_95.x);
    }

    #[test]
    fn classic_mac_caption_banks_clear_symmetric_inner_title_gaps() {
        let title = Recti::new(20, 30, 160, 18);
        let content = Recti::new(20, 30, 160, 16);
        let geometry = RootChromeGeometry {
            title: Some(title),
            close: Some(Recti::new(20, 33, 12, 12)),
            minimize: Some(Recti::new(156, 33, 12, 12)),
            maximize: Some(Recti::new(168, 33, 12, 12)),
            ..RootChromeGeometry::default()
        };
        let chrome = crate::runtime::test_support::classic_mac_chrome(crate::runtime::color(0, 0, 0, 255));
        let [leading, trailing] = root_caption_bank_spacing_rects(content, geometry, &chrome);
        assert_eq!(leading.map(|rect| (rect.x, rect.y, rect.width, rect.height)), Some((32, 30, 4, 16)));
        assert_eq!(trailing.map(|rect| (rect.x, rect.y, rect.width, rect.height)), Some((152, 30, 4, 16)));
    }

    /// Verifies a centered label field cannot erase fixed title-patch separator rows.
    #[test]
    fn title_backdrop_stays_inside_the_title_patch_content_cell() {
        let atlas = crate::runtime::test_support::test_atlas();
        let backdrop = crate::runtime::color(17, 29, 43, 255);
        let mut style = crate::runtime::test_support::test_skin(&atlas);
        *style.window_chrome_mut() = crate::runtime::test_support::classic_mac_chrome(backdrop);
        crate::runtime::test_support::replace_chrome_patch(
            &mut style,
            ChromeRole::Title,
            ChromeState::Active,
            crate::runtime::NinePatch::framed(
                crate::runtime::SliceInsets::new(0, 0, 0, 2),
                crate::runtime::color(3, 5, 7, 255),
                Some(crate::runtime::color(11, 13, 15, 255)),
            ),
        );
        let title = Recti::new(10, 20, 100, 20);
        let geometry = RootChromeGeometry {
            title: Some(title),
            ..RootChromeGeometry::default()
        };
        let mut display_list = crate::runtime::render::DisplayList::default();
        record_root_overlay(
            &mut display_list,
            Recti::new(0, 0, 160, 100),
            Recti::new(0, 0, 120, 80),
            WindowOption::NONE,
            "ab",
            geometry,
            &style,
            &atlas,
            RootFrameKind::Window,
            true,
            true,
            RootChromeVisualState::idle(),
        )
        .unwrap();

        let backdrop_rects = display_list
            .debug_nine_patches()
            .into_iter()
            .filter_map(|(rect, _, patch)| {
                // Title clearing is a center-only semantic patch. Inspect that retained payload
                // without reimplementing the GFX compositor's cell partitioning in a UI test.
                let crate::runtime::NinePatchContent::Flat { cells } = patch.content else {
                    return None;
                };
                let crate::runtime::NinePatchCell::Color { color } = cells.center else {
                    return None;
                };
                ((color.r, color.g, color.b, color.a) == (backdrop.r, backdrop.g, backdrop.b, backdrop.a)).then_some(rect)
            })
            .collect::<Vec<_>>();
        assert_eq!(backdrop_rects.len(), 1);
        let rect = backdrop_rects[0];
        assert_eq!((rect.y, rect.height), (title.y, title.height - 2));
    }

    /// Verifies an unnamed mixed recipe drives geometry without a platform-layout branch.
    #[test]
    fn independent_caption_recipe_fields_support_mixed_banks_and_edge_spacing() {
        let atlas = crate::runtime::test_support::test_atlas();
        let mut skin = crate::runtime::test_support::test_skin(&atlas);
        skin.window_chrome_mut().placement = CaptionPlacement::TitleCentered;
        skin.window_chrome_mut().maximize_side = CaptionSide::Leading;
        skin.window_chrome_mut().edge_spacing = 2;
        skin.window_chrome_mut().minimum_extent = 2;
        let geometry = root_chrome_geometry(
            Recti::new(10, 20, 180, 110),
            Dimensioni::new(20, 20),
            None,
            "mixed",
            WindowOption::FRAME | WindowOption::MAXIMIZE_BUTTON,
            RootFrameKind::Window,
            &skin,
            &atlas,
        );
        let title = geometry.title.expect("the mixed recipe keeps a title allocation");
        let maximize = geometry.maximize.expect("the requested leading maximize button must exist");
        let close = geometry.close.expect("the default trailing close button must exist");

        // No built-in preset uses this combination: both banks share the same vertical extent,
        // while each side receives only the clearance missing from its structural frame.
        let frame = skin.metrics().window_border;
        let outer_top = frame.top + maximize.y - title.y;
        assert_eq!(maximize.x - title.x, outer_top.saturating_sub(frame.left).max(0));
        assert_eq!(title.x + title.width - close.x - close.width, outer_top.saturating_sub(frame.right).max(0));
        assert_eq!(maximize.width, title.height.saturating_sub(4));
        assert_eq!(close.width, maximize.width);
        assert_eq!(maximize.y.saturating_sub(title.y), 2);
        assert_eq!(
            title.y.saturating_add(title.height).saturating_sub(maximize.y.saturating_add(maximize.height)),
            2
        );
    }

    /// The flat default uses one outer-edge clearance for every visible side of its controls.
    #[test]
    fn default_captions_have_equal_outer_top_side_and_title_bottom_clearance() {
        let atlas = crate::runtime::test_support::test_atlas();
        let skin = crate::runtime::test_support::test_skin(&atlas);
        let outer = Recti::new(10, 20, 180, 110);
        let geometry = root_chrome_geometry(
            outer,
            Dimensioni::new(20, 20),
            None,
            "buttons",
            WindowOption::FRAME | WindowOption::MAXIMIZE_BUTTON | WindowOption::MINIMIZE_BUTTON,
            RootFrameKind::Window,
            &skin,
            &atlas,
        );
        let title = geometry.title.unwrap();
        let close = geometry.close.unwrap();
        let maximize = geometry.maximize.unwrap();
        let minimize = geometry.minimize.unwrap();
        assert_eq!(title.height, 24);
        assert_eq!(close.width, 21);
        assert_eq!(close.height, 21);
        assert_eq!(close.y - outer.y, 2);
        assert_eq!(outer.x + outer.width - close.x - close.width, 2);
        assert_eq!(title.y + title.height - close.y - close.height, 2);
        assert_eq!(maximize.x + maximize.width, close.x);
        assert_eq!(minimize.x + minimize.width, maximize.x);
        for button in [maximize, minimize] {
            assert_eq!((button.y, button.width, button.height), (close.y, close.width, close.height));
        }
        assert_eq!(
            geometry.hit_test(crate::runtime::Vec2i::new(close.x, close.y)),
            Some(RootChromePart::Caption(RootCaptionButton::Close))
        );
    }

    /// Outer clearance uses structural frame edges; unframed and asymmetric frames stay exact.
    #[test]
    fn outer_caption_clearance_tracks_frame_insets_and_both_caption_banks() {
        let atlas = crate::runtime::test_support::test_atlas();
        let mut skin = crate::runtime::test_support::test_skin(&atlas);
        let outer = Recti::new(10, 20, 180, 110);
        let unframed = root_chrome_geometry(
            outer,
            Dimensioni::new(20, 20),
            None,
            "unframed",
            WindowOption::empty(),
            RootFrameKind::Window,
            &skin,
            &atlas,
        );
        let unframed_close = unframed.close.unwrap();
        assert_eq!((unframed_close.width, unframed_close.y - outer.y), (20, 2));
        assert_eq!(outer.x + outer.width - unframed_close.x - unframed_close.width, 2);
        assert_eq!(
            unframed.title.unwrap().y + unframed.title.unwrap().height - unframed_close.y - unframed_close.height,
            2
        );

        skin.metrics_mut().window_border = crate::runtime::SliceInsets { left: 3, top: 2, right: 4, bottom: 1 };
        skin.window_chrome_mut().edge_spacing = 5;
        skin.window_chrome_mut().maximize_side = CaptionSide::Leading;
        let framed = root_chrome_geometry(
            outer,
            Dimensioni::new(20, 20),
            None,
            "asymmetric",
            WindowOption::FRAME | WindowOption::MAXIMIZE_BUTTON,
            RootFrameKind::Window,
            &skin,
            &atlas,
        );
        let title = framed.title.unwrap();
        let close = framed.close.unwrap();
        let maximize = framed.maximize.unwrap();
        assert_eq!((close.width, close.height, maximize.width, maximize.height), (16, 16, 16, 16));
        assert_eq!(close.y - outer.y, 5);
        assert_eq!(maximize.y - outer.y, 5);
        assert_eq!(outer.x + outer.width - close.x - close.width, 5);
        assert_eq!(maximize.x - outer.x, 5);
        assert_eq!(title.y + title.height - close.y - close.height, 5);
    }

    /// A thick frame raises effective clearance, and a cramped title never lets controls escape.
    #[test]
    fn outer_caption_clearance_respects_frame_and_minimum_extent_limits() {
        let mut chrome = neocogi_ui_contracts::appearance::default_chrome();
        chrome.edge_spacing = 0;
        let frame = crate::runtime::SliceInsets { left: 3, top: 1, right: 4, bottom: 0 };
        let ordinary = root_caption_layout(&chrome, 24, frame);
        assert_eq!(
            (ordinary.extent, ordinary.top_inset, ordinary.leading_inset, ordinary.trailing_inset),
            (17, 3, 1, 0)
        );
        assert_eq!(frame.top + ordinary.top_inset, 4);
        assert_eq!(frame.left + ordinary.leading_inset, 4);
        assert_eq!(frame.right + ordinary.trailing_inset, 4);
        assert_eq!(24 - ordinary.top_inset - ordinary.extent, 4);

        chrome.minimum_extent = 10;
        let cramped = root_caption_layout(&chrome, 3, frame);
        assert_eq!((cramped.extent, cramped.top_inset), (3, 0));
        assert!(cramped.top_inset + cramped.extent <= 3);
    }

    /// The classic Mac recipe keeps its deliberately sized bitmap face and title-internal gaps.
    #[test]
    fn classic_mac_caption_stays_title_centered_with_fourteen_pixel_face() {
        let atlas = crate::runtime::test_support::test_atlas();
        let mut skin = crate::runtime::test_support::test_skin(&atlas);
        skin.metrics_mut().title_height = 20;
        skin.metrics_mut().window_border = crate::runtime::SliceInsets { left: 6, top: 2, right: 6, bottom: 6 };
        *skin.window_chrome_mut() = crate::runtime::test_support::classic_mac_chrome(crate::runtime::Color { r: 0, g: 0, b: 0, a: 255 });
        let geometry = root_chrome_geometry(
            Recti::new(10, 20, 180, 110),
            Dimensioni::new(20, 20),
            None,
            "Classic",
            WindowOption::FRAME,
            RootFrameKind::Window,
            &skin,
            &atlas,
        );
        let title = geometry.title.unwrap();
        let close = geometry.close.unwrap();
        assert_eq!((close.width, close.height), (14, 14));
        assert_eq!(close.x, title.x);
        assert_eq!(close.y - title.y, 3);
        assert_eq!(title.y + title.height - close.y - close.height, 3);
    }

    /// An empty grip leaves every client pixel to widgets and keeps all border resize axes usable.
    #[test]
    fn transparent_grips_resize_only_through_the_outer_border() {
        let atlas = crate::runtime::test_support::test_atlas();
        let mut skin = crate::runtime::test_support::test_skin(&atlas);
        skin.metrics_mut().window_border = crate::runtime::SliceInsets::uniform(4);
        skin.metrics_mut().scrollbar_size = 16;
        for state in [
            ControlState::Enabled(PointerState::Normal),
            ControlState::Enabled(PointerState::Hovered),
            ControlState::Enabled(PointerState::Pressed),
            ControlState::Focused(PointerState::Normal),
            ControlState::Focused(PointerState::Hovered),
            ControlState::Focused(PointerState::Pressed),
            ControlState::Disabled,
        ] {
            let mut visual = skin.control(ControlRole::ResizeGrip, state);
            visual.patch = crate::runtime::NinePatch::solid(crate::runtime::color(0, 0, 0, 0));
            skin.set_control(ControlRole::ResizeGrip, state, visual);
        }
        assert!(!has_resize_grip_artwork(&skin));
        let geometry = root_chrome_geometry(
            Recti::new(10, 20, 180, 110),
            Dimensioni::new(20, 20),
            None,
            "Plain",
            WindowOption::FRAME,
            RootFrameKind::Window,
            &skin,
            &atlas,
        );
        let corner = geometry.resize_corner.unwrap();
        assert_eq!((corner.x, corner.y, corner.width, corner.height), (186, 126, 4, 4));
        // The old 16x16 corner contains a scrollbar down button. Check each affected pixel,
        // including transitions from one-axis border strips to their two-axis intersection.
        for y in 114..130 {
            for x in 174..190 {
                let expected = match (x >= 186, y >= 126) {
                    (true, true) => Some(RootChromePart::Resize(RootResizeAxis::Both)),
                    (true, false) => Some(RootChromePart::Resize(RootResizeAxis::Width)),
                    (false, true) => Some(RootChromePart::Resize(RootResizeAxis::Height)),
                    (false, false) => None,
                };
                assert_eq!(geometry.hit_test(Vec2i::new(x, y)), expected, "pixel ({x},{y})");
            }
        }
        assert!(geometry.resize_grip.is_some(), "scroll-corner painting keeps its independent allocation");
        let fixed = root_chrome_geometry(
            Recti::new(10, 20, 180, 110),
            Dimensioni::new(20, 20),
            None,
            "Fixed",
            WindowOption::FRAME | WindowOption::NO_RESIZE,
            RootFrameKind::Window,
            &skin,
            &atlas,
        );
        assert!(fixed.resize_corner.is_none());
    }

    /// State changes never move resize geometry, and hidden/zero-alpha cells declare no artwork.
    #[test]
    fn grip_artwork_presence_uses_all_states_and_effective_patch_visibility() {
        use crate::runtime::{NinePatch, NinePatchCells, NinePatchCell, NinePatchImage, SliceInsets};
        let atlas = crate::runtime::test_support::test_atlas();
        let mut skin = crate::runtime::test_support::test_skin(&atlas);
        let states = [
            ControlState::Enabled(PointerState::Normal),
            ControlState::Enabled(PointerState::Hovered),
            ControlState::Enabled(PointerState::Pressed),
            ControlState::Focused(PointerState::Normal),
            ControlState::Focused(PointerState::Hovered),
            ControlState::Focused(PointerState::Pressed),
            ControlState::Disabled,
        ];
        let mut visual = skin.control(ControlRole::ResizeGrip, states[0]);
        let transparent = NinePatch::solid(crate::runtime::color(0, 0, 0, 0));
        visual.patch = transparent;
        for state in states {
            skin.set_control(ControlRole::ResizeGrip, state, visual);
        }
        for state in states {
            visual.patch = NinePatch::solid(crate::runtime::color(0, 0, 0, 255));
            skin.set_control(ControlRole::ResizeGrip, state, visual);
            assert!(has_resize_grip_artwork(&skin), "visible artwork in {state:?} retains the interior grip");
            visual.patch = transparent;
            skin.set_control(ControlRole::ResizeGrip, state, visual);
            assert!(!has_resize_grip_artwork(&skin));
        }
        let icon = skin.resolve_icon_role(&atlas, crate::runtime::IconRole::Close);
        let zero_tint = NinePatch::image(
            SliceInsets::ZERO,
            NinePatchImage::new(icon, SliceInsets::ZERO, crate::runtime::color(255, 255, 255, 0)),
        );
        let hidden_center = NinePatch::solid(crate::runtime::color(0, 0, 0, 255)).without_center();
        let unused_slices = NinePatch::new(
            SliceInsets::ZERO,
            NinePatchCells::framed(NinePatchCell::color(crate::runtime::color(0, 0, 0, 255)), NinePatchCell::Empty),
        );
        for patch in [zero_tint, hidden_center, unused_slices] {
            visual.patch = patch;
            skin.set_control(ControlRole::ResizeGrip, states[0], visual);
            assert!(!has_resize_grip_artwork(&skin));
        }
        visual.patch = NinePatch::image(
            SliceInsets::ZERO,
            NinePatchImage::new(icon, SliceInsets::ZERO, crate::runtime::color(255, 255, 255, 255)),
        );
        skin.set_control(ControlRole::ResizeGrip, states[0], visual);
        assert!(has_resize_grip_artwork(&skin));
    }

    /// A themed grow box replaces only the inner frame corner, while its complete area resizes.
    #[test]
    fn grow_box_frame_overlap_keeps_outer_border_and_expands_corner_hit_area() {
        let atlas = crate::runtime::test_support::test_atlas();
        let mut skin = crate::runtime::test_support::test_skin(&atlas);
        skin.metrics_mut().window_border = crate::runtime::SliceInsets { left: 6, top: 2, right: 6, bottom: 6 };
        skin.metrics_mut().scrollbar_size = 16;
        let outer = Recti::new(10, 20, 180, 110);
        let geometry_for = |skin: &Skin| {
            root_chrome_geometry(
                outer,
                Dimensioni::new(20, 20),
                None,
                "Grow",
                WindowOption::FRAME,
                RootFrameKind::Window,
                skin,
                &atlas,
            )
        };
        let bounds = |rect: Option<Recti>| rect.map(|rect| (rect.x, rect.y, rect.width, rect.height));
        let legacy = geometry_for(&skin);
        assert_eq!(bounds(legacy.resize_grip), Some((174, 114, 10, 10)));
        assert_eq!(bounds(legacy.resize_corner), Some((174, 114, 16, 16)));

        skin.metrics_mut().resize_grip_frame_overlap = 4;
        let integrated = geometry_for(&skin);
        assert_eq!(bounds(integrated.resize_grip), Some((168, 108, 20, 20)));
        assert_eq!(bounds(integrated.resize_corner), Some((168, 108, 22, 22)));
        assert_eq!(
            integrated.hit_test(crate::runtime::Vec2i::new(168, 108)),
            Some(RootChromePart::Resize(RootResizeAxis::Both))
        );
        assert_eq!(
            integrated.hit_test(crate::runtime::Vec2i::new(189, 129)),
            Some(RootChromePart::Resize(RootResizeAxis::Both))
        );
        assert_eq!(
            integrated.resize_grip.unwrap().x + integrated.resize_grip.unwrap().width,
            outer.x + outer.width - 2
        );
        let maximized = integrated.without_resize();
        assert!(maximized.resize_corner.is_none());
        assert!(maximized.resize_grip.is_none());
    }

    /// Caption order is selected by the shared chrome record and preserves each semantic role.
    #[test]
    fn caption_bank_order_places_mac_windowshade_outside_zoom_and_keeps_windows_order() {
        let atlas = crate::runtime::test_support::test_atlas();
        let mut skin = crate::runtime::test_support::test_skin(&atlas);
        let options = WindowOption::FRAME | WindowOption::MAXIMIZE_BUTTON | WindowOption::MINIMIZE_BUTTON;
        let geometry_for = |skin: &Skin, options| {
            root_chrome_geometry(
                Recti::new(10, 20, 180, 110),
                Dimensioni::new(20, 20),
                None,
                "ordered",
                options,
                RootFrameKind::Window,
                skin,
                &atlas,
            )
        };
        let windows = geometry_for(&skin, options);
        let (close, maximize, minimize) = (windows.close.unwrap(), windows.maximize.unwrap(), windows.minimize.unwrap());
        assert_eq!(minimize.x + minimize.width, maximize.x);
        assert_eq!(maximize.x + maximize.width, close.x);

        *skin.window_chrome_mut() = crate::runtime::test_support::classic_mac_chrome(crate::runtime::color(0, 0, 0, 255));
        let mac = geometry_for(&skin, options);
        let (close, maximize, minimize) = (mac.close.unwrap(), mac.maximize.unwrap(), mac.minimize.unwrap());
        assert!(close.x < maximize.x);
        assert_eq!(maximize.x + maximize.width, minimize.x);
        let one_button = geometry_for(&skin, WindowOption::FRAME | WindowOption::MINIMIZE_BUTTON);
        assert_eq!(one_button.minimize.unwrap().x, minimize.x);
        assert!(one_button.maximize.is_none());
    }

    /// A period Windows 95 frame needs two title pixels beyond its four-pixel side rail.
    #[test]
    fn title_centered_captions_balance_outer_gaps_without_resizing_classic_faces() {
        let mut chrome = neocogi_ui_contracts::appearance::default_chrome();
        chrome.placement = CaptionPlacement::TitleCentered;
        chrome.edge_spacing = 2;
        let win95_frame = crate::runtime::SliceInsets { left: 4, top: 4, right: 4, bottom: 4 };
        let win95 = root_caption_layout(&chrome, 20, win95_frame);
        assert_eq!((win95.extent, win95.top_inset, win95.leading_inset, win95.trailing_inset), (16, 2, 2, 2));
        assert_eq!(win95_frame.top + win95.top_inset, win95_frame.right + win95.trailing_inset);

        chrome.edge_spacing = 3;
        let mac = root_caption_layout(&chrome, 20, crate::runtime::SliceInsets { left: 6, top: 2, right: 6, bottom: 6 });
        assert_eq!((mac.extent, mac.top_inset, mac.leading_inset, mac.trailing_inset), (14, 3, 0, 0));
        chrome.edge_spacing = 0;
        let win311 = root_caption_layout(&chrome, 20, win95_frame);
        assert_eq!((win311.extent, win311.top_inset, win311.leading_inset, win311.trailing_inset), (20, 0, 0, 0));
    }
}
