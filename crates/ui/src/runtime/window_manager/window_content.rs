//! The window's explicit typed attachment to specialized content; generic nodes carry no window state.
use crate::abi::core::{GeometryChange, IWindowContentLayoutAbi, WindowContentState, WindowCornerStyle, WindowPadding};
use crate::runtime::Node;
use crate::runtime::ui_node::{HostState, Observation};
use neocogi_com_sdk::{NcStatus, WeakComBox, NC_E_INVALID_ARG};
use std::rc::Rc;

/// One observer of the actual content root, owned only by its containing window. The root retains
/// sole widget ownership; the host guard prevents foreign callbacks from changing other widgets.
pub struct WindowContentBinding {
    /// Callback capability on the exact root allocation offered for window attachment.
    layout: WeakComBox<IWindowContentLayoutAbi>,
    /// Phase authority owns no retained window/tree, so this cannot create an ownership cycle.
    host: Rc<HostState>,
}
impl WindowContentBinding {
    /// Captures a validated projection before the root's sole mount claim.
    pub(crate) fn new(layout: WeakComBox<IWindowContentLayoutAbi>, host: Rc<HostState>) -> Self {
        Self { layout, host }
    }

    /// Prepares local component layout, then reconciles its changed frame before measuring it.
    pub(super) fn prepare(&mut self, root: &mut Node, state: WindowContentState) -> Result<WindowPadding, NcStatus> {
        let prepared = {
            let _phase = Observation::begin(&self.host);
            self.layout.prepare_window(state)?
        };
        if !matches!(prepared.padding, WindowPadding::Window | WindowPadding::Content) {
            return Err(NC_E_INVALID_ARG);
        }
        match prepared.change {
            GeometryChange::NoChange => {}
            GeometryChange::Changed => {
                // The callback result is authoritative even for providers without a sticky
                // IWidget change marker. Refresh its frame policy before consuming the cache.
                root.data.mark_measurement_dirty();
                root.data.take_measurement_dirty()?;
                root.state.invalidate_measurement();
            }
            _ => return Err(NC_E_INVALID_ARG),
        }
        Ok(prepared.padding)
    }

    /// Consumes committed scrolling geometry without maintaining another copy in the window.
    pub(super) fn corner_style(&mut self, active: bool, enabled: bool) -> Result<WindowCornerStyle, NcStatus> {
        let _phase = Observation::begin(&self.host);
        let style = self.layout.corner_style(active, enabled)?;
        if matches!(
            style,
            WindowCornerStyle::Hidden | WindowCornerStyle::ResizeGrip | WindowCornerStyle::ScrollCorner | WindowCornerStyle::ScrollCornerWithGrip
        ) {
            Ok(style)
        } else {
            Err(NC_E_INVALID_ARG)
        }
    }
}
