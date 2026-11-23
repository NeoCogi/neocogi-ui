//! Writer's color commands own the popup and apply only a final typed edit.
use neocogi_com_sdk::{ComPtr, ComRef, NcStatus, WeakComBox};
use neocogi_ui_contracts::{events::{EventMessage, EventOrigin, IEventReceiverAbi}, *};

use super::app::{append, column, label, row};

/// The style attribute selected by the invoking toolbar icon.
#[derive(Clone, Copy)]
pub(super) enum ColorTarget {
    /// Text and underline ink.
    Foreground,
    /// Inline text-cell fill.
    Background,
}

impl ColorTarget {
    /// Maps the two Writer tool buttons to their own saved colors.
    fn index(self) -> usize {
        match self { Self::Foreground => 0, Self::Background => 1 }
    }

    /// The visible popup title and channel-specific reset caption.
    fn labels(self) -> (&'static str, &'static str) {
        match self {
            Self::Foreground => ("Text Color", "Use Theme Color"),
            Self::Background => ("Text Highlight Color", "No Highlight"),
        }
    }

    /// Converts a chosen RGBA or semantic reset into one inline edit.
    fn change(self, rgba: Option<u32>) -> TextStyleChange {
        match self {
            Self::Foreground => TextStyleChange::SetForeground(rgba.map_or(TextForeground::Theme, TextForeground::Rgba)),
            Self::Background => TextStyleChange::SetBackground(rgba.map_or(TextBackground::None, TextBackground::Rgba)),
        }
    }
}

/// Default foreground and highlighter colors for Writer's first openings.
pub(super) const DEFAULT_COLORS: [u32; 2] = [u32::from_le_bytes([67, 217, 184, 255]), u32::from_le_bytes([255, 227, 140, 255])];

/// A fresh picker tree and its application-level footer commands.
struct Session {
    /// Only the selected foreground/background attribute is changed by this popup.
    target: ColorTarget,
    /// Owns the mounted popup until accepted or dismissed.
    popup: ComPtr<IPopupAbi>,
    /// Public draft getter on the reusable library widget.
    picker: WeakComBox<ColorPickerAbi>,
    /// Reset, Cancel, Apply in retained traversal order.
    buttons: [WeakComBox<ButtonAbi>; 3],
    /// Identifies the target or reports a failed attempt to apply formatting.
    heading: TextBlockWidget,
}

/// Holds two command identities and at most one live popup.
pub(super) struct WriterColors {
    /// Mounted toolbar buttons own the color seed indicators.
    triggers: [ButtonWidget; 2],
    /// The next popup starts at the last explicitly applied value for its channel.
    seeds: [u32; 2],
    /// Picker draft state is released with its popup on every termination path.
    session: Option<Session>,
}

impl WriterColors {
    /// Starts with two mounted button handles and independent defaults.
    pub(super) fn new(triggers: [ButtonWidget; 2]) -> Self {
        Self { triggers, seeds: DEFAULT_COLORS, session: None }
    }

    /// Opens a fresh widget popup exactly beside the action's mounted trigger.
    pub(super) fn open(&mut self, ui: &Ui, owner: &ComPtr<IWindowAbi>, queue: ComRef<'_, IEventReceiverAbi>, target: ColorTarget) -> Result<(), NcStatus> {
        self.close()?;
        let trigger = self.triggers[target.index()].node_interface()?;
        let (title, reset) = target.labels();
        let mut shell = column(ui)?;
        let mut header = label(ui, title)?;
        header.as_interface_mut().set_font_role(FontRole::Heading)?;
        let heading = header.handle();
        append(&mut shell, header, LayoutTrack::Content)?;
        let draft = ui.widgets().color_picker(self.seeds[target.index()], None)?;
        let picker = draft.as_interface().downgrade();
        append(&mut shell, draft, LayoutTrack::Flex { weight: 1. })?;
        let mut footer = row(ui)?;
        let mut buttons = Vec::with_capacity(3);
        for caption in [reset, "Cancel", "Apply"] {
            let button = ui.widgets().button_with_queue(caption, Some(queue))?;
            buttons.push(button.as_interface().downgrade());
            append(&mut footer, button, LayoutTrack::Content)?;
        }
        let buttons = buttons.try_into().expect("three Writer footer commands");
        append(&mut shell, footer, LayoutTrack::Content)?;
        let mut popup = ui.popup_with_queue(owner.as_com_ref(), title, shell, Some(queue)).map_err(|(error, _)| error)?;
        if let Err(error) = popup.show_anchored_to(trigger.as_com_ref(), PopupSide::Below) {
            popup.close()?;
            return Err(error);
        }
        self.session = Some(Session { target, popup, picker, buttons, heading });
        Ok(())
    }

    /// Drops identities before closing the tree so queued dismissals cannot affect a later session.
    pub(super) fn close(&mut self) -> Result<(), NcStatus> {
        if let Some(mut session) = self.session.take() {
            session.popup.close()?;
        }
        Ok(())
    }

    /// Handles typed messages from only the current popup and its three footer controls.
    pub(super) fn handle(&mut self, owner: &ComPtr<IWindowAbi>, editor: &mut RichTextAreaWidget, message: &EventMessage) -> Result<bool, NcStatus> {
        let Some(session) = self.session.as_mut() else { return Ok(false) };
        match &message.origin {
            EventOrigin::Service(origin) if origin.same_object(&session.popup.downgrade()?) => {
                if message.query::<IPopupDismissedEventAbi>()?.is_some() {
                    self.close()?;
                }
                Ok(true)
            }
            EventOrigin::Widget(origin) if origin.is_alive() => {
                let Some(index) = session.buttons.iter().position(|button| button.same_object(origin)) else { return Ok(false) };
                if message.query::<IActivatedEventAbi>()?.is_none() { return Ok(true) }
                let rgba = match index {
                    0 => None,
                    1 => { self.close()?; return Ok(true) }
                    _ => match session.picker.value()? {
                        ColorPickerValue::Rgba(rgba) => Some(rgba),
                        ColorPickerValue::InvalidHex => return Ok(true),
                    },
                };
                let target = session.target;
                let focus = editor.node_interface()?;
                match editor.as_interface_mut().apply_style_change(target.change(rgba)) {
                    Ok(()) => {}
                    Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE) => {
                        session.heading.set_text("Selection exceeds the style limit")?;
                        return Ok(true);
                    }
                    Err(error) => return Err(error),
                }
                self.close()?;
                if let Some(rgba) = rgba {
                    self.seeds[target.index()] = rgba;
                    self.triggers[target.index()].as_interface_mut().set_color_indicator(rgba)?;
                }
                // A tiny fit can leave a usable toolbar above a fully clipped editor.
                // The accepted document edit and next color remain valid in that case.
                match owner.focus_widget(focus.as_com_ref()) {
                    Ok(()) | Err(UI_E_POLICY) => {}
                    Err(error) => return Err(error),
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
