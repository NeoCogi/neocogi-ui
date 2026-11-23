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

//! Header widget for the runtime-owned combo-box composite.
//!
//! This leaf owns widget lifecycle, font selection, and header interaction. Semantic state lives in
//! the core-owned `IChoiceMenu` also used by the ordinary widget-backed popup; all mutation crosses
//! that public typed boundary through an exclusive receiver rather than shared interior mutability.

use crate::nodes::ControlRole;
use std::borrow::Cow;

use super::*;

/// Contract-defined visible fallback for a combo with no committed selection.
pub(crate) const DEFAULT_COMBO_PLACEHOLDER: &str = "Select…";

/// One-shot construction input for a [`Combo`].
pub struct ComboParameters {
    /// Font used for the current label.
    pub font: FontRef,
    /// Base widget options.
    pub opt: WidgetOption,
}

impl crate::nodes::LeafWidget for Combo {
    fn measure(&self, style: &Skin, atlas: &AtlasHandle, constraints: Constraints) -> Dimensioni {
        self.preferred_size_widget(style, atlas, constraints)
    }
}

impl ComboParameters {
    /// Creates combo parameters with default widget options.
    pub const fn new() -> Self {
        Self {
            font: FontRef::Role(FontRole::Body),
            opt: WidgetOption::FRAME,
        }
    }
}

impl Default for ComboParameters {
    fn default() -> Self {
        Self::new()
    }
}

#[neocogi_com_sdk::com_object(neocogi_ui::abi::nodes::Combo, ownership = exclusive)]
/// Concrete retained combo and dynamically constructible COM object.
pub struct Combo {
    /// Core-owned hierarchy, popup lifecycle, committed selection, and user event source.
    menu: ComPtr<IChoiceMenuAbi>,
    /// Header-only fallback displayed when the generalized choice menu has no selection.
    placeholder: String,
    /// Initialization-only font.
    font: FontRef,
    /// Private menu facts, promoted only during this composite's dispatch scope.
    events: crate::nodes::widget_object::CompositeEvents,
    /// Drops after private children/inboxes so their receivers are released first.
    runtime: crate::nodes::widget_object::WidgetRuntime,
}

impl Combo {
    /// Combines typed semantic state with already bound common widget runtime resources.
    pub(crate) fn from_runtime(
        runtime: crate::nodes::widget_object::WidgetRuntime,
        parameters: ComboParameters,
        menu: ComPtr<IChoiceMenuAbi>,
        placeholder: String,
        events: crate::nodes::widget_object::CompositeEvents,
    ) -> Self {
        Self {
            runtime,
            menu,
            placeholder,
            font: parameters.font,
            events,
        }
    }

    /// Resolves the authoritative header label and retains failures for public observation.
    fn resolve_label(&self) -> Result<Cow<'_, str>, NcStatus> {
        match self.menu.selection()? {
            ChoiceSelection::Selected(_) => Ok(Cow::Owned(self.menu.selected_label()?.to_string()?)),
            ChoiceSelection::None => Ok(Cow::Borrowed(&self.placeholder)),
        }
    }

    /// Keeps paint usable when the provider cannot supply the header label.
    fn paint_label(&self) -> Cow<'_, str> {
        self.resolve_label().unwrap_or_else(|_| Cow::Borrowed(&self.placeholder))
    }

    /// Reconstructs the header border box used as the popup's exact outer-width anchor.
    fn popup_anchor(&self, ctx: &WidgetUpdateCtx<'_>) -> neocogi_ui::abi::core::Rect {
        // Traversal intentionally gives widgets their content rectangle. Recover this control's
        // border box with the same normal-state insets used by measurement and layout, including
        // the valid unframed case without introducing theme-dependent pixel constants.
        let options = self.runtime.state.requested_flags().expect("a mounted combo update has readable common state");
        let options = WidgetOption::from_bits_retain(u32::from(options.raw()));
        let insets = if options.intersects(WidgetOption::FRAME) {
            crate::nodes::frame::normal_frame_visual(ctx.skin(), self.frame_appearance_role())
                .patch
                .insets
                .normalized()
        } else {
            crate::nodes::SliceInsets::ZERO
        };
        let header = crate::nodes::frame::outer_from_content(ctx.screen_content_rect(), insets);
        neocogi_ui::abi::core::Rect {
            x: header.x,
            y: header.y,
            width: header.width,
            height: header.height,
        }
    }
}

impl Combo {
    /// Measures the widest possible header label so selection changes remain paint-only.
    fn preferred_size_widget(&self, style: &Skin, atlas: &AtlasHandle, _constraints: Constraints) -> Dimensioni {
        let padding = style.metrics().combo_padding.normalized();
        let mut text_w = text_size(style, atlas, &self.font, &self.placeholder).width.max(0);
        let count = self.menu.choice_count().ok().and_then(|count| usize::try_from(count).ok()).unwrap_or(0);
        for ordinal in 0..count {
            let ordinal = u64::try_from(ordinal).expect("usize fits the generated u64 choice ordinal on supported targets");
            if let Ok(label) = self.menu.choice_label(ordinal).and_then(|text| text.to_string()) {
                text_w = text_w.max(text_size(style, atlas, &self.font, &label).width.max(0));
            }
        }
        let indicator = atlas.get_icon_size(style.resolve_icon_role(atlas, crate::nodes::IconRole::ExpandDown));
        let indicator_width = combo_indicator_width(style, indicator.width);
        let font_height = atlas.get_font_height(style.resolve_font(atlas, &self.font)) as i32;
        let spacing = style.metrics().combo_indicator_spacing;
        let label_height = font_height.max(0).saturating_add(padding.vertical_extent());
        let button_height = indicator.height.max(0).saturating_add(spacing.saturating_mul(2));
        let height = label_height.max(button_height);
        let width = padding.horizontal_extent().saturating_add(text_w).saturating_add(indicator_width).saturating_add(spacing);
        Dimensioni::new(width, height)
    }

    /// Converts header activation into one private popup-state-machine transition.
    fn update_widget(&mut self, ctx: &mut WidgetUpdateCtx<'_>, input: Option<&UiInputEvent>) -> Result<(), neocogi_com_sdk::NcStatus> {
        if let Some(action) = ctx.action(input, self.keyboard_behavior()) {
            let anchor = self.popup_anchor(ctx);
            match action {
                KeyboardAction::Activate => {
                    self.menu.toggle_at(anchor)?;
                }
                KeyboardAction::Expand => {
                    self.menu.show_at(anchor)?;
                }
                KeyboardAction::Collapse => {
                    self.menu.hide()?;
                }
                KeyboardAction::Decrease | KeyboardAction::Increase => {}
            }
        }
        Ok(())
    }

    /// Paints the combo header from already-committed retained state.
    fn paint_widget(&self, ctx: &mut WidgetPaintCtx<'_>) {
        let header = ctx.local_rect();
        let indicator_id = ctx.skin().resolve_icon_role(ctx.atlas(), crate::nodes::IconRole::ExpandDown);
        let icon_width = ctx.atlas().get_icon_size(indicator_id).width;
        let indicator = combo_indicator_rect(ctx.skin(), header, icon_width);

        let mut text_rect = header;
        text_rect.width = indicator.x.saturating_sub(header.x);
        let font = ctx.skin().resolve_font(ctx.atlas(), &self.font);
        let display_text = self.paint_label();
        let color = ctx.control_content_color(ControlRole::Combo);
        ctx.draw_padded_text_with_font(font, &display_text, text_rect, color, ctx.options(), ctx.skin().metrics().combo_padding);

        let indicator_content = ctx.draw_control(ControlRole::ComboIndicator, indicator);
        let icon_color = ctx.control_content_color(ControlRole::ComboIndicator);
        if icon_color.a != 0 && let Some(indicator_content) = indicator_content {
            // Native-size artwork must stay inside its face even in a narrow or short field.
            ctx.with_clip(indicator, |ctx| ctx.draw_icon(indicator_id, indicator_content, icon_color));
        }
    }
}

/// Resolves the theme's dedicated combo button width without changing legacy icon-sized themes.
fn combo_indicator_width(style: &Skin, icon_width: i32) -> i32 {
    let authored = style.metrics().combo_indicator_width;
    if authored > 0 { authored } else { icon_width.max(0) }
}

/// Places the button inside the field with equal top, bottom, and trailing clearance.
fn combo_indicator_rect(style: &Skin, header: Recti, icon_width: i32) -> Recti {
    let width = header.width.max(0);
    let height = header.height.max(0);
    let button_width = combo_indicator_width(style, icon_width).min(width);
    // Release spacing before reducing the face width or collapsing its height.
    let gap = style.metrics().combo_indicator_spacing.min(width - button_width).min((height - 1).max(0) / 2);
    rect(
        header.x.saturating_add(width - gap - button_width),
        header.y.saturating_add(gap),
        button_width,
        height - 2 * gap,
    )
}

impl Widget for Combo {
    fn frame_appearance_role(&self) -> FrameRole {
        // Combo headers use a distinct role so themes can separate them from command buttons.
        FrameRole::Control(ControlRole::Combo)
    }

    fn update(&mut self, ctx: &mut WidgetUpdateCtx<'_>, input: Option<&UiInputEvent>) -> Result<crate::nodes::Change, neocogi_com_sdk::NcStatus> {
        self.update_widget(ctx, input)?;

        // Popup coordination is deferred; the header retains the same geometry.
        Ok(crate::nodes::Change::NoChange)
    }

    fn paint(&self, ctx: &mut WidgetPaintCtx<'_>) {
        self.paint_widget(ctx);
    }

    fn keyboard_behavior(&self) -> KeyboardBehavior {
        KeyboardBehavior::TAB_STOP | KeyboardBehavior::ACTIVATE_ENTER | KeyboardBehavior::ACTIVATE_SPACE | KeyboardBehavior::POPUP
    }
}

impl crate::nodes::widget_object::WidgetAlgorithm for Combo {}

impl crate::nodes::widget_object::HostedWidget for Combo {
    /// Borrows common lifecycle and resource state without a second combo representation.
    fn runtime(&self) -> &crate::nodes::widget_object::WidgetRuntime {
        &self.runtime
    }

    /// Exclusively borrows common lifecycle and resource state for a COM mutation or phase.
    fn runtime_mut(&mut self) -> &mut crate::nodes::widget_object::WidgetRuntime {
        &mut self.runtime
    }
}
impl crate::nodes::widget_object::FontState for Combo {
    /// Measurement and paint read this same existing font selection.
    fn font(&self) -> &FontRef {
        &self.font
    }
    /// The common COM helper validates ownership before installing this field.
    fn set_font(&mut self, font: FontRef) {
        self.font = font;
    }
}
use crate::nodes::widget_object::{HostedWidget, direct_leaf_layout_impl, direct_widget_phase_impl, set_direct_font_role, set_direct_named_font};
use neocogi_ui::abi::core::{ChoiceMenuEntry, ChoiceSelection, FontRole, GeometryChange, IChoiceMenuAbi, IWidgetHostAbi};
use neocogi_ui::abi::nodes::ComboAbi;
use neocogi_com_sdk::{ComPtr, INcStringAbi, ComStringExt, NcCopyFromBufferOffset, NcStatus, NcString};

direct_widget_phase_impl!(Combo);
direct_leaf_layout_impl!(Combo);

impl Combo {
    /// Constructs the header around the typed state also retained by its composition controller.
    pub(crate) fn create_com(
        host: ComPtr<IWidgetHostAbi>,
        resources: crate::nodes::widget_object::SharedAssets,
        menu: ComPtr<IChoiceMenuAbi>,
        placeholder: String,
        events: crate::nodes::widget_object::CompositeEvents,
        queue: Option<ComPtr<neocogi_ui::events::IEventReceiverAbi>>,
    ) -> Result<neocogi_com_sdk::ComBox<ComboAbi>, NcStatus> {
        let parameters = crate::nodes::ComboParameters::new();
        let mut runtime = crate::nodes::widget_object::WidgetRuntime::for_resources(host, parameters.opt, Some(&resources))?;
        runtime.state = runtime.state.with_events(queue);
        Self::into_box(Self::from_runtime(runtime, parameters, menu, placeholder, events))
            .query()
            .map_err(|(status, _unpublished)| status)
    }
}

impl neocogi_ui::abi::nodes::Combo for Combo {
    /// Observes the core-owned row policy and preserves provider errors.
    fn max_visible_items(&self) -> Result<u32, NcStatus> {
        self.runtime().state.readable()?;
        self.menu.max_visible_items()
    }

    /// Admits mutation before forwarding and invalidates only a real policy edit.
    fn set_max_visible_items(&mut self, count: u32) -> Result<(), NcStatus> {
        self.runtime().state.writable()?;
        let previous = self.menu.max_visible_items()?;
        self.menu.set_max_visible_items(count)?;
        if previous != count {
            self.runtime_mut().state.record_change(GeometryChange::Changed);
        }
        Ok(())
    }

    /// Returns an explicit tagged optional position from the authoritative model.
    fn selection(&self) -> Result<ChoiceSelection, NcStatus> {
        self.runtime().state.readable()?;
        self.menu.selection()
    }

    /// Copies a resolved label and preserves the status of any failed provider observation.
    fn display_text(&self) -> Result<ComPtr<INcStringAbi>, NcStatus> {
        self.runtime().state.readable()?;
        Ok(NcString::from_utf8_str(&self.resolve_label()?))
    }

    /// Returns the exact number of labels in the authoritative sequence.
    fn choice_count(&self) -> Result<u64, NcStatus> {
        self.runtime().state.readable()?;
        self.menu.choice_count()
    }

    /// Copies one checked leaf label without exposing shared-model storage.
    fn choice_label(&self, ordinal: u64) -> Result<ComPtr<INcStringAbi>, NcStatus> {
        self.runtime().state.readable()?;
        self.menu.choice_label(ordinal)
    }

    /// Validates and copies a complete candidate before changing any live model field.
    fn replace_menu(
        &mut self,
        menu_text: NcCopyFromBufferOffset<'_, u8>,
        entries: NcCopyFromBufferOffset<'_, ChoiceMenuEntry>,
        selection: ChoiceSelection,
    ) -> Result<(), NcStatus> {
        self.runtime().state.writable()?;
        self.menu.replace(menu_text, entries, selection)?;
        self.runtime_mut().state.record_change(GeometryChange::Changed);
        Ok(())
    }

    /// Silently changes selection with strict range validation and truthful geometry invalidation.
    fn set_selection(&mut self, selection: ChoiceSelection) -> Result<(), NcStatus> {
        self.runtime().state.writable()?;
        self.menu.set_selection(selection)?;
        // Header measurement reserves the widest label, so changing only selection is paint-only.
        self.runtime_mut().state.record_change(GeometryChange::NoChange);
        Ok(())
    }

    /// Copies the fallback independently of whether the header currently needs it.
    fn placeholder(&self) -> Result<ComPtr<INcStringAbi>, NcStatus> {
        self.runtime().state.readable()?;
        Ok(NcString::from_utf8_str(&self.placeholder))
    }

    /// Validates a complete fallback before mutating model state.
    fn set_placeholder(&mut self, placeholder: NcCopyFromBufferOffset<'_, u8>) -> Result<(), NcStatus> {
        self.runtime().state.writable()?;
        if placeholder.offset() != 0 {
            return Err(neocogi_com_sdk::NC_E_INVALID_ARG);
        }
        let placeholder = std::str::from_utf8(placeholder.as_slice()).map_err(|_| neocogi_com_sdk::NC_E_INVALID_ARG)?;
        if self.placeholder != placeholder {
            self.placeholder.clear();
            self.placeholder.push_str(placeholder);
            self.runtime_mut().state.record_change(GeometryChange::Changed);
        }
        Ok(())
    }

    /// Validates a semantic font role before changing the Combo's measurement input.
    fn set_font_role(&mut self, role: FontRole) -> Result<(), NcStatus> {
        set_direct_font_role(self, role)
    }

    /// Resolves one exact named font before replacing the Combo's selection.
    fn set_named_font(&mut self, name: NcCopyFromBufferOffset<'_, u8>) -> Result<(), NcStatus> {
        set_direct_named_font(self, name)
    }
}

/// Menu input is private; applications observe the public combo identity.
impl neocogi_ui::abi::core::IWidgetDispatcher for Combo {
    /// Relays one immutable menu snapshot without copying its payload.
    fn dispatch_next(&mut self) -> Result<bool, NcStatus> {
        self.events.dispatch_next(&mut self.runtime.state)
    }
}

#[cfg(all(test, feature = "test-support"))]
mod provider_tests {
    use super::*;
    use crate::nodes::test_support::algorithm::Algorithm;
    use neocogi_ui::abi::core::{IChoiceMenu, IChoiceMenuVtblFor};

    /// Explicit widths reserve room for native combo buttons; zero preserves icon sizing.
    #[test]
    fn indicator_width_uses_theme_metric_or_icon_fallback() {
        let atlas = crate::support::test_support::test_atlas();
        let mut style = crate::support::test_support::test_skin(&atlas);
        assert_eq!(combo_indicator_width(&style, 9), 9);
        style.metrics_mut().combo_indicator_width = 21;
        assert_eq!(combo_indicator_width(&style, 9), 21);
    }

    /// Equal clearance is stable across heights and width modes, and yields in a small field.
    #[test]
    fn combo_indicator_shares_one_gap_on_three_edges() {
        let atlas = crate::support::test_support::test_atlas();
        let mut style = crate::support::test_support::test_skin(&atlas);
        let placed = |style: &Skin, width, height| {
            let button = combo_indicator_rect(style, rect(11, 17, width, height), 24);
            (button.x, button.y, button.width, button.height)
        };
        assert_eq!(placed(&style, 64, 29), (49, 19, 24, 25));
        assert_eq!(placed(&style, 64, 70), (49, 19, 24, 66));
        assert_eq!(placed(&style, 2, 28), (11, 17, 2, 28));
        assert_eq!(placed(&style, 64, 2), (51, 17, 24, 2));
        style.metrics_mut().combo_indicator_width = 24;
        assert_eq!(placed(&style, 64, 29), (49, 19, 24, 25));
        style.metrics_mut().combo_indicator_width = 16;
        style.metrics_mut().combo_indicator_spacing = 0;
        assert_eq!(placed(&style, 64, 29), (59, 17, 16, 29));
    }

    /// The header measures with its own insets and leaves ordinary control padding unrelated.
    #[test]
    fn header_measurement_uses_independent_padding_and_indicator_width() {
        let combo = Algorithm::new(WidgetOption::NONE, |runtime| {
            let menu = FailingChoice::from_value(FailingChoice::default()).query::<IChoiceMenuAbi>().unwrap();
            Combo::from_runtime(
                runtime,
                ComboParameters::new(),
                menu,
                "aa".into(),
                crate::nodes::widget_object::CompositeEvents::new(false).0,
            )
        });
        let atlas = crate::support::test_support::test_atlas();
        let mut style = crate::support::test_support::test_skin(&atlas);
        style.metrics_mut().padding = 14;
        style.metrics_mut().combo_indicator_width = 16;
        style.metrics_mut().combo_indicator_spacing = 2;
        style.metrics_mut().combo_padding = crate::support::SliceInsets { left: 2, top: 1, right: 3, bottom: 4 };
        let size = combo.preferred_size_widget(&style, &atlas, Constraints::unbounded());
        let font = style.resolve_font(&atlas, &FontRef::Role(FontRole::Body));
        assert_eq!(size.width, atlas.get_text_size(font, "aa").width + 23);
        assert_eq!(size.height, atlas.get_font_height(font) as i32 + 5);

        style.metrics_mut().combo_indicator_width = 0;
        let size = combo.preferred_size_widget(&style, &atlas, Constraints::unbounded());
        // The fixture uses a 1×1 arrow and reserves the same spacing in either width mode.
        assert_eq!(size.width, atlas.get_text_size(font, "aa").width + 5 + 1 + 2);
        assert_eq!(size.height, 15);
    }

    #[neocogi_com_sdk::com_object(interfaces(IChoiceMenu))]
    /// A valid alternate provider makes configuration failures observable across COM.
    struct FailingChoice {
        /// Fixed failure injection needs no shared mutation or test-only production path.
        read_error: Option<NcStatus>,
        /// Result observed when resolving the header's committed identity.
        selection: Result<ChoiceSelection, NcStatus>,
        /// Independently controlled label result, consulted only for a selected leaf.
        label: Result<&'static str, NcStatus>,
    }
    impl Default for FailingChoice {
        /// Starts with an empty menu and reports a missing selected label if asked.
        fn default() -> Self {
            Self {
                read_error: None,
                selection: Ok(ChoiceSelection::None),
                label: Err(neocogi_com_sdk::NC_E_NOT_FOUND),
            }
        }
    }
    impl IChoiceMenu for FailingChoice {
        /// Either returns its installed policy or an explicit observation failure.
        fn max_visible_items(&self) -> Result<u32, NcStatus> {
            self.read_error.map_or(Ok(10), Err)
        }
        /// Fails independently after a successful observation, without changing policy.
        fn set_max_visible_items(&mut self, _: u32) -> Result<(), NcStatus> {
            Err(neocogi_com_sdk::NC_E_NOT_FOUND)
        }
        /// Exposes absence, a committed leaf, or the exact provider failure.
        fn selection(&self) -> Result<ChoiceSelection, NcStatus> {
            self.selection
        }
        /// Returns the fixture's independent label or its configured failure.
        fn selected_label(&self) -> Result<ComPtr<INcStringAbi>, NcStatus> {
            self.label.map(NcString::from_utf8_str)
        }
        /// Configuration failure is independent of its empty choice hierarchy.
        fn choice_count(&self) -> Result<u64, NcStatus> {
            Ok(0)
        }
        /// No ordinal is valid in the empty fixture.
        fn choice_label(&self, _: u64) -> Result<ComPtr<INcStringAbi>, NcStatus> {
            Err(neocogi_com_sdk::NC_E_INVALID_ARG)
        }
        /// Model edits are outside this provider's deliberately limited test contract.
        fn replace(&mut self, _: NcCopyFromBufferOffset<'_, u8>, _: NcCopyFromBufferOffset<'_, ChoiceMenuEntry>, _: ChoiceSelection) -> Result<(), NcStatus> {
            Err(neocogi_com_sdk::NC_E_INVALID_ARG)
        }
        /// No nonempty selection is supported by this fixture.
        fn set_selection(&mut self, _: ChoiceSelection) -> Result<(), NcStatus> {
            Err(neocogi_com_sdk::NC_E_INVALID_ARG)
        }
        /// This empty test model cannot open a popup.
        fn show_at(&mut self, _: neocogi_ui::abi::core::Rect) -> Result<(), NcStatus> {
            Ok(())
        }
        /// There is no open branch to dismiss.
        fn hide(&mut self) -> Result<(), NcStatus> {
            Ok(())
        }
        /// Empty-model toggles leave it closed.
        fn toggle_at(&mut self, _: neocogi_ui::abi::core::Rect) -> Result<(), NcStatus> {
            Ok(())
        }
        /// Retiring this configuration fixture owns no forest resources.
        fn close(&mut self) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    /// Both dependencies and the Combo entrypoints are real COM objects with ordinary call gates.
    #[test]
    fn visible_limit_preserves_alternate_provider_errors() {
        for read_error in [Some(neocogi_com_sdk::NC_E_INVALID_ARG), None] {
            let mut combo = Algorithm::new(WidgetOption::NONE, |runtime| {
                let menu = FailingChoice::from_value(FailingChoice { read_error, ..Default::default() })
                    .query::<IChoiceMenuAbi>()
                    .unwrap();
                Combo::from_runtime(
                    runtime,
                    ComboParameters::new(),
                    menu,
                    String::new(),
                    crate::nodes::widget_object::CompositeEvents::new(false).0,
                )
            })
            .map(|value| Combo::into_box(value).query::<ComboAbi>().unwrap());
            if let Some(status) = read_error {
                assert_eq!(combo.max_visible_items(), Err(status));
                assert_eq!(combo.set_max_visible_items(5), Err(status));
            } else {
                assert_eq!(combo.max_visible_items(), Ok(10));
                assert_eq!(combo.set_max_visible_items(5), Err(neocogi_com_sdk::NC_E_NOT_FOUND));
                assert_eq!(combo.max_visible_items(), Ok(10));
            }
        }
    }

    /// Generated public calls retain errors while the same provider's paint result stays usable.
    #[test]
    fn display_text_preserves_provider_errors_and_exact_labels() {
        use neocogi_com_sdk::{NC_E_BUSY, NC_E_NOT_FOUND};

        const PLACEHOLDER: &str = "Choose a label";
        let selected = Ok(ChoiceSelection::Selected(7));
        for (selection, label, public, painted) in [
            (Ok(ChoiceSelection::None), Err(NC_E_NOT_FOUND), Ok(PLACEHOLDER), PLACEHOLDER),
            (selected, Ok("αβ"), Ok("αβ"), "αβ"),
            (selected, Ok(""), Ok(""), ""),
            (Err(NC_E_BUSY), Ok("ignored"), Err(NC_E_BUSY), PLACEHOLDER),
            (selected, Err(NC_E_NOT_FOUND), Err(NC_E_NOT_FOUND), PLACEHOLDER),
        ] {
            let combo = Algorithm::new(WidgetOption::NONE, |runtime| {
                let menu = FailingChoice::from_value(FailingChoice { selection, label, ..Default::default() })
                    .query::<IChoiceMenuAbi>()
                    .unwrap();
                Combo::from_runtime(
                    runtime,
                    ComboParameters::new(),
                    menu,
                    PLACEHOLDER.into(),
                    crate::nodes::widget_object::CompositeEvents::new(false).0,
                )
            });
            assert_eq!(combo.paint_label(), painted);
            let combo = combo.map(|value| Combo::into_box(value).query::<ComboAbi>().unwrap());
            assert_eq!(combo.display_text().and_then(|text| text.to_string()), public.map(str::to_owned));
        }
    }
}
