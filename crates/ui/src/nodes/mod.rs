//! Independently deployable built-in node implementations and standard UI compositions.
//!
//! The core UI plugin owns retained traversal, windows, command menus, and choice-menu popup
//! policy. This plugin owns `UiFactory`, every concrete built-in node class, and the standard file
//! picker composition. Binding crosses only generated COM contracts; it never receives core
//! runtime storage, root identifiers, or implementation callbacks.

#![deny(missing_docs)]
// `clippy::pedantic` is useful as an occasional review tool for this crate, but these categories
// are intentionally outside the local lint profile. The UI/rendering path performs many bounded
// pixel/UV casts, internal modules use crate preludes heavily, and the retained public API
// should not grow `#[must_use]` or pedantic doc-section noise mechanically.
#![allow(
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::module_name_repetitions,
    clippy::must_use_candidate,
    clippy::similar_names,
    clippy::struct_field_names,
    clippy::too_many_arguments,
    clippy::wildcard_imports
)]

// Compile the nodes-owned authoring guide without publishing a second API module.
#[cfg(doctest)]
mod guide_doctests {
    #[doc = include_str!("../../docs/nodes/WIDGETS.md")]
    mod widgets {}
}

mod container;
/// Concrete COM containers and their own semantic layout policies.
pub mod containers;
mod dialogs;
mod factory;
#[cfg(feature = "font-dialog")]
mod font_dialog;
mod layout_client;
#[cfg(all(test, feature = "test-support"))]
mod test_support;
mod widget;
mod widget_object;
/// Concrete COM leaf controls and their semantic algorithms.
pub mod widgets;

pub use factory::UiFactory;
pub use containers::{Disclosure, Form, Grid, Linear, ScrollArea, WindowScrollArea, SplitView};
pub use widgets::{Button, Checkbox, ColorSwatch, Combo, ListBox, ListItem, Number, Scrollbar, Slider, TextArea, TextBlock, Textbox};
#[allow(unused_imports)]
pub(crate) use neocogi_ui::support::prelude::*;
pub(crate) use neocogi_ui::support::{assets, boundary, frame, input_contract, layout, math, render, text_layout};
pub(crate) use neocogi_ui::support::{
    AvailableSpace, Change, Constraints, KeyboardAction, KeyboardBehavior, TextWrap, TrackSize, UiInputEvent, WidgetOption, WidgetPaintCtx, WidgetUpdateCtx,
};
pub(crate) use neocogi_ui::abi::core::LayoutParticipation as ChildParticipation;
pub(crate) use container::{ContainerLayoutCtx, ContainerWidget, MeasureCtx};
pub(crate) use containers::{ScrollComposition, ScrollModel, ScrollParts};
pub(crate) use frame::frame_contract;
pub(crate) use widgets::{
    ButtonParameters, CheckboxParameters, ColorSwatchParameters, ComboParameters, DecimalPrecision, ListBoxParameters, ListItemParameters, NumberParameters,
    SliderParameters, Real, ScrollbarAxis, ScrollbarParameters, TextBlockParameters, TextboxParameters,
};
#[cfg(all(test, feature = "test-support"))]
pub(crate) use neocogi_ui::support::widget_context;

/// Binds this package's concrete built-in nodes to a core runtime for static tests and monoliths.
///
/// Dynamic deployments acquire `neocogi.ui`, call its `nodes()` getter and use the generated `NodesPluginFactory`
/// instead. This helper performs the same typed binding without a loader and does not make the
/// core runtime object expose or construct `UiFactory`.
pub fn bind_builtin_nodes(runtime: neocogi_com_sdk::ComPtr<neocogi_ui::abi::core::UiRuntimeAbi>) -> Result<neocogi_ui::Ui, neocogi_com_sdk::NcStatus> {
    let factory = UiFactory::bind(runtime.as_com_ref())?;
    neocogi_ui::Ui::from_interfaces(runtime, factory)
}

use neocogi_com_sdk::{ComPtr, ComRef, NcStatus};
use neocogi_ui::abi::core::UiRuntimeAbi;
use neocogi_ui::abi::nodes::{NodesPluginFactory, UiFactoryAbi};

#[neocogi_com_sdk::com_object(neocogi_ui::abi::nodes::NodesPluginFactory)]
/// Stateless activation root that binds concrete nodes to one independently created core runtime.
struct NodesPluginFactoryObject;

impl NodesPluginFactory for NodesPluginFactoryObject {
    /// Captures only public host, choice-menu, resource, and window capabilities from the runtime.
    fn bind(&self, runtime: ComRef<'_, UiRuntimeAbi>) -> Result<ComPtr<UiFactoryAbi>, NcStatus> {
        UiFactory::bind(runtime)
    }

    /// Creates an independently owned chooser over existing runtime and renderer capabilities.
    fn create_font_dialog(
        &self,
        runtime: ComRef<'_, UiRuntimeAbi>,
        factory: ComRef<'_, UiFactoryAbi>,
        owner: ComRef<'_, neocogi_ui::IWindowAbi>,
        target: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::abi::nodes::FontDialogTarget>,
        textures: ComRef<'_, neocogi_platform_contracts::render::abi::ITextureFactoryAbi>,
    ) -> Result<neocogi_com_sdk::ComBox<neocogi_ui::abi::nodes::IFontDialogAbi>, NcStatus> {
        #[cfg(feature = "font-dialog")]
        {
            font_dialog::create(runtime, factory, owner, target.to_owned()?.editor, textures)
        }
        #[cfg(not(feature = "font-dialog"))]
        {
            let _ = (runtime, factory, owner, target, textures);
            Err(neocogi_com_sdk::NC_E_NOT_FOUND)
        }
    }
}

/// Acquires one owned root; object construction remains on its typed methods.
pub(crate) fn factory() -> Result<neocogi_com_sdk::ComPtr<neocogi_ui::abi::nodes::NodesPluginFactoryAbi>, neocogi_com_sdk::NcStatus> {
    NodesPluginFactoryObject::from_value(NodesPluginFactoryObject).query()
}

// Static consumers call `plugin_descriptor` directly. Only a final dynamic artifact
// exposes the loader entrypoint, avoiding duplicate exports in monolithic applications.
pub(crate) use widget::{Widget, LeafWidget, WidgetFillOption};

// This unit-test executable owns one runtime; normal library builds never embed it.
#[cfg(all(test, feature = "test-support"))]
extern crate neocogi_com_host as _;
