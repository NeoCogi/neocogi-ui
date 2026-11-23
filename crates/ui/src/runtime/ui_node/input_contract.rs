//! Host enqueue policy; shared event decoding lives in provider-independent presentation support.
use crate::runtime::boundary::text;
use neocogi_com_sdk::{NcCopyFromBufferOffset, NcStatus, NC_E_INVALID_ARG};
use neocogi_ui::abi::core::*;
pub(crate) use neocogi_ui::support::input_contract::{event, snapshot};
use neocogi_ui::support::input_contract::host_key;

/// Validates one host event before changing the queue, then reuses existing normalization.
pub(crate) fn enqueue(
    context: &mut crate::runtime::window_manager::WindowManager,
    event: UiInput,
    bytes: NcCopyFromBufferOffset<'_, u8>,
) -> Result<(), NcStatus> {
    let text = text(bytes)?;
    if !matches!(event, UiInput::Text) && !text.is_empty() {
        return Err(NC_E_INVALID_ARG);
    }
    if text.len() > MAX_PENDING_INPUT_TEXT_BYTES {
        return Err(NC_E_INVALID_ARG);
    }
    match event {
        UiInput::Pointer(p) | UiInput::Down { position: p, .. } | UiInput::Up { position: p, .. } | UiInput::Scroll(p) => {
            neocogi_ui::geometry::integer_point(crate::runtime::Vec2i::new(p.x, p.y))?;
        }
        _ => {}
    }
    match event {
        UiInput::Cancel => context.cancel_input(),
        UiInput::PointerLeft => context.pointer_left(),
        UiInput::Pointer(position) => context.mousemove(position.x, position.y),
        UiInput::Down { position, buttons } => context.mousedown(
            position.x,
            position.y,
            crate::runtime::MouseButton::from_bits(u32::from(buttons)).ok_or(NC_E_INVALID_ARG)?,
        ),
        UiInput::Up { position, buttons } => context.mouseup(
            position.x,
            position.y,
            crate::runtime::MouseButton::from_bits(u32::from(buttons)).ok_or(NC_E_INVALID_ARG)?,
        ),
        UiInput::Scroll(delta) => context.scroll(delta.x, delta.y),
        UiInput::Key(event) => context.key(host_key(event)?),
        UiInput::Text => context.text(text),
    }
    Ok(())
}
