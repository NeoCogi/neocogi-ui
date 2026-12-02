//! Generated concrete built-in widget and container COM contracts.
//!
//! Shared node, layout, popup, and host protocols remain in `neocogi.ui.core`.
//! This module owns concrete class and factory identities only.

#![deny(missing_docs)]

include!(env!("IDL_NEOCOGI_UI_NODES"));

/// Maximum combined encoded bytes in the chooser's registered fallback faces.
pub const FONT_DIALOG_MAX_SOURCE_BYTES: usize = 16 * 1024 * 1024;

mod helpers;

pub mod events;

// Event publication is UI authoring policy, separate from callable IDL ABI.
neocogi_ui_contracts::abi::core::ui_event_sources! {
    TextBlockAbi => [];
    ButtonAbi => [neocogi_ui_contracts::abi::core::IActivatedEventAbi];
    SplitViewAbi => [ISplitChangedEventAbi];
    TextboxAbi => [neocogi_ui_contracts::abi::core::ITextChangedEventAbi, neocogi_ui_contracts::abi::core::ITextSubmittedEventAbi];
    CheckboxAbi => [ICheckboxChangedEventAbi];
    SliderAbi => [INumericChangedEventAbi];
    NumberAbi => [INumericChangedEventAbi];
    ListItemAbi => [neocogi_ui_contracts::abi::core::IActivatedEventAbi];
    ListBoxAbi => [neocogi_ui_contracts::abi::core::IActivatedEventAbi];
    ScrollbarAbi => [IScrollbarChangedEventAbi];
    TextAreaAbi => [neocogi_ui_contracts::abi::core::ITextChangedEventAbi, neocogi_ui_contracts::abi::core::ITextSubmittedEventAbi];
    ColorPickerAbi => [neocogi_ui_contracts::abi::core::IColorChangedEventAbi];
    IRichTextAreaAbi => [IRichTextChangedEventAbi];
    ComboAbi => [neocogi_ui_contracts::abi::core::IChoiceChangedEventAbi];
}
