//! Explicit window-content scrolling, sharing the ordinary scroll engine and structural children.
use super::scroll_area::{ScrollComposition, ScrollModel, ScrollParts};
use crate::nodes::{FrameRole, Skin, SliceInsets, UiInputEvent, Widget, WidgetOption, WidgetPaintCtx, WidgetUpdateCtx};
use crate::nodes::widget_object::{HostedWidget, SharedAssets, WidgetRuntime, direct_container_layout_impl, direct_scrolling_impl, direct_widget_phase_impl};
use neocogi_com_sdk::{ComBox, ComPtr, NcStatus, WeakComBox};
use neocogi_ui::abi::core::*;
use neocogi_ui::abi::nodes::{ScrollArea, WindowScrollAreaAbi};
use std::rc::Rc;

/// Derived window placement; it is recomputed from skin and actual window facts before measurement.
#[derive(Clone, Copy, PartialEq)]
enum Placement {
    /// The window applies its margins and this component retains its ordinary panel frame.
    Independent,
    /// This component owns viewport margins and any actual window-resize corner reservation.
    Integrated { padding: SliceInsets, reserve_corner: bool },
}

/// A concrete window-content component with one scrolling model and the same three children as
/// ScrollArea. It owns no second ScrollArea widget, window backpointer, or parallel scroll state.
#[neocogi_com_sdk::com_object(neocogi_ui::abi::nodes::WindowScrollArea, ownership = exclusive)]
pub struct WindowScrollArea {
    /// Lifecycle and resource authority shared by the concrete class's phase methods.
    runtime: WidgetRuntime,
    /// Exclusive owner of the transform surface and both real scrollbar children.
    editor: ComBox<IChildrenEditorAbi>,
    /// Private writer for the transform surface's one application child.
    content: WeakComBox<IChildrenEditorAbi>,
    /// One engine used by layout, wheel input, public requests, and the actual scrollbar controls.
    model: Rc<ScrollModel>,
    /// Window-derived inputs remain local to this specialized component.
    placement: Placement,
}

impl WindowScrollArea {
    /// Uses the common topology builder and preserves the exact content owner on every rejection.
    pub(crate) fn create_com(
        host: ComPtr<IWidgetHostAbi>,
        resources: SharedAssets,
        content: ComBox<IWidgetAbi>,
        enabled: bool,
    ) -> Result<ComBox<WindowScrollAreaAbi>, (NcStatus, ComBox<IWidgetAbi>)> {
        let (runtime, parts) = ScrollParts::build(host, content, enabled, Some(&resources))?;
        let value = Self {
            runtime,
            editor: parts.editor,
            content: parts.content,
            model: parts.model,
            placement: Placement::Independent,
        };
        Ok(Self::into_box(value).query().expect("WindowScrollArea declares its callable class contract"))
    }
}

impl Widget for WindowScrollArea {
    fn take_shared_change(&self) -> bool {
        self.take_scroll_change()
    }
    fn frame_appearance_role(&self) -> FrameRole {
        self.scroll_frame_role()
    }
    fn update(&mut self, _: &mut WidgetUpdateCtx<'_>, input: Option<&UiInputEvent>) -> Result<crate::nodes::Change, NcStatus> {
        Ok(self.update_scroll(input))
    }
    fn paint(&self, ctx: &mut WidgetPaintCtx<'_>) {
        self.paint_scroll(ctx);
    }
}

impl ScrollComposition for WindowScrollArea {
    fn scroll_model(&self) -> &ScrollModel {
        &self.model
    }
    fn scroll_editor(&self) -> neocogi_com_sdk::ComRef<'_, neocogi_ui::abi::core::IChildrenEditorAbi> {
        self.editor.as_com_ref()
    }

    fn viewport_insets(&self, skin: &Skin) -> SliceInsets {
        match self.placement {
            Placement::Independent => SliceInsets::uniform(skin.metrics().padding.max(0)),
            Placement::Integrated { padding, .. } => padding,
        }
    }
    fn reserve_corner(&self) -> bool {
        matches!(self.placement, Placement::Integrated { reserve_corner: true, .. })
    }
}

impl crate::nodes::widget_object::WidgetAlgorithm for WindowScrollArea {
    fn effective_options(&self, options: WidgetOption) -> WidgetOption {
        let options = self.scroll_options(options);
        match self.placement {
            Placement::Independent => options,
            Placement::Integrated { .. } => options & !WidgetOption::FRAME,
        }
    }
}
impl HostedWidget for WindowScrollArea {
    fn runtime(&self) -> &WidgetRuntime {
        &self.runtime
    }
    fn runtime_mut(&mut self) -> &mut WidgetRuntime {
        &mut self.runtime
    }
}

direct_widget_phase_impl!(WindowScrollArea);
direct_container_layout_impl!(WindowScrollArea);
direct_scrolling_impl!(WindowScrollArea);

impl ScrollArea for WindowScrollArea {
    /// Returns the sole content child without exposing structural editing authority.
    fn content(&self) -> Result<WeakComBox<IWidgetAbi>, NcStatus> {
        self.runtime.state.readable()?;
        self.content.view()?.child(0)
    }
    /// Replaces only application content, preserving the component and the common scroll engine.
    fn replace_content(&mut self, content: ComBox<IWidgetAbi>) -> Result<(), (NcStatus, ComBox<IWidgetAbi>)> {
        if let Err(status) = self.runtime.state.writable() {
            return Err((status, content));
        }
        self.content.replace(0, content)
    }
}
impl neocogi_ui::abi::nodes::WindowScrollArea for WindowScrollArea {}

impl IWindowContentLayout for WindowScrollArea {
    /// Layout may update this component's derived inputs while the host prevents semantic edits.
    fn prepare_window(&mut self, state: WindowContentState) -> Result<WindowContentLayout, NcStatus> {
        self.runtime.state.readable()?;
        let resources = self.runtime.resources()?;
        let resources = resources.borrow();
        let metrics = resources.bundle().skin().metrics();
        let (placement, padding) = match metrics.window_scroll_layout {
            WindowScrollLayout::Independent => (Placement::Independent, WindowPadding::Window),
            WindowScrollLayout::Integrated => (
                Placement::Integrated {
                    padding: if state.use_padding {
                        metrics.window_content_insets
                    } else {
                        SliceInsets::ZERO
                    },
                    reserve_corner: state.resizable,
                },
                WindowPadding::Content,
            ),
            _ => unreachable!("installed metrics have a validated window scrolling policy"),
        };
        let change = if placement == self.placement {
            GeometryChange::NoChange
        } else {
            self.placement = placement;
            self.runtime.state.record_change(GeometryChange::Changed);
            GeometryChange::Changed
        };
        Ok(WindowContentLayout { padding, change })
    }

    /// Actual participating children decide whether the window owns a scrolling corner this frame.
    fn corner_style(&mut self, active: bool, enabled: bool) -> Result<WindowCornerStyle, NcStatus> {
        self.runtime.state.readable()?;
        let resources = self.runtime.resources()?;
        let resources = resources.borrow();
        let show_inactive = resources.bundle().skin().window_chrome().show_without_activation == 1;
        let scroll_corner = self.reserve_corner() && self.model.com_info().visible_scrollbars != ScrollbarPresence::None;
        Ok(crate::support::scroll::window_corner_style(show_inactive, active, enabled, scroll_corner))
    }
}
