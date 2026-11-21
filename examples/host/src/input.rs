//! Bounded, ordered observations shared by platform polling and host input delivery.

use neocogi_com_sdk::{ComPtr, NcCopyFromBufferOffset, NcStatus, NC_E_INVALID_ARG, com_object};
use neocogi_ui_contracts::abi::core::{MAX_PENDING_INPUT_EVENTS, MAX_PENDING_INPUT_TEXT_BYTES, UI_E_BUSY};
use neocogi_ui_contracts::{IInputSink, IInputSinkAbi, IInputSinkVtblFor, UiInput};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

/// One transition retained beyond the Platform callback and its borrowed text.
pub(super) struct Observation {
    /// Complete native input fact in polling order.
    pub(super) event: UiInput,
    /// Owned UTF-8 commit, empty for a nontext event.
    pub(super) text: String,
}

/// The intake gate closes only after a positive-size poll confirms actual overflow.
#[derive(Default)]
enum Intake {
    /// Valid observations fit within this update's remaining budget.
    #[default]
    Open,
    /// This poll exceeded the budget. The driver has yet to observe its drawable.
    LimitDuringPoll,
    /// Preserve the prefix and terminal cancellation until a successful update.
    Overflowed,
}

/// Budget for one UI update, including accepted observations already forwarded to UI.
#[derive(Default)]
pub(super) struct Observations {
    /// Accepted observations still owned by the host.
    pending: VecDeque<Observation>,
    /// All accepted transitions, including those the UI now owns.
    transitions: usize,
    /// All accepted text bytes, including those the UI now owns.
    text_bytes: usize,
    /// Whether the last forwarded transition already cancels input.
    forwarded_cancel: bool,
    /// Overflow is reported once, independent of how often a Busy frame is polled.
    intake: Intake,
}

impl Observations {
    /// Checks aggregate limits before retaining a copy. One slot is reserved for cancellation.
    fn push(&mut self, event: UiInput, text: &str) {
        if !matches!(self.intake, Intake::Open) {
            return;
        }
        if self.transitions >= MAX_PENDING_INPUT_EVENTS - 1 || text.len() > MAX_PENDING_INPUT_TEXT_BYTES - self.text_bytes {
            self.intake = Intake::LimitDuringPoll;
            return;
        }
        self.transitions += 1;
        self.text_bytes += text.len();
        self.pending.push_back(Observation { event, text: text.to_owned() });
    }

    /// Turns overflow into one terminal cancellation once the drawable can accept input.
    pub(super) fn complete_poll(&mut self) {
        if matches!(self.intake, Intake::LimitDuringPoll) {
            self.intake = Intake::Overflowed;
            self.cancel();
        }
    }

    /// Appends or coalesces cancellation, including a tail already forwarded to the UI.
    fn cancel(&mut self) {
        if self.pending.back().map_or(self.forwarded_cancel, |last| matches!(last.event, UiInput::Cancel)) {
            return;
        }
        debug_assert!(self.transitions < MAX_PENDING_INPUT_EVENTS);
        self.transitions += 1;
        self.pending.push_back(Observation { event: UiInput::Cancel, text: String::new() });
    }

    /// Discards undispatched input on a zero-size drawable. Its events never consume credit.
    pub(super) fn suspend(&mut self, entering: bool) {
        while let Some(observation) = self.pending.pop_front() {
            self.transitions -= 1;
            self.text_bytes -= observation.text.len();
        }
        // We may have provisionally hit the limit while the drawable was suspended.
        // Only overflow from a positive-size poll should close intake across updates.
        if matches!(self.intake, Intake::LimitDuringPoll) {
            self.intake = Intake::Open;
        }
        if entering {
            self.cancel();
        }
    }

    /// Transfers one observation out of the borrow before either consumer is called.
    pub(super) fn pop(&mut self) -> Option<Observation> {
        let observation = self.pending.pop_front()?;
        self.forwarded_cancel = matches!(observation.event, UiInput::Cancel);
        Some(observation)
    }

    /// A successful update has consumed every observation, so the next batch begins empty.
    pub(super) fn updated(&mut self) {
        debug_assert!(self.pending.is_empty());
        self.transitions = 0;
        self.text_bytes = 0;
        self.forwarded_cancel = false;
        self.intake = Intake::Open;
    }
}

#[com_object(interfaces(IInputSink))]
/// Local sink implementing Platform's shared `&self` callback. Its private buffer is never
/// borrowed while calling Platform, the application, or the UI.
struct PollInput {
    /// Same bounded buffer the driver drains after the synchronous poll.
    observations: Rc<RefCell<Observations>>,
}

/// Creates one sink borrowing the driver's local observations only during delivery.
pub(super) fn sink(observations: Rc<RefCell<Observations>>) -> Result<ComPtr<IInputSinkAbi>, NcStatus> {
    PollInput::from_value(PollInput { observations }).query()
}

impl IInputSink for PollInput {
    /// Validates the borrowed payload before copying. Aggregate overflow remains a
    /// successful sink call so Platform can continue servicing resize and close.
    fn input(&self, event: UiInput, text: NcCopyFromBufferOffset<'_, u8>) -> Result<(), NcStatus> {
        if text.offset() != 0 || text.len() > MAX_PENDING_INPUT_TEXT_BYTES || (!matches!(event, UiInput::Text) && !text.is_empty()) {
            return Err(NC_E_INVALID_ARG);
        }
        let text = std::str::from_utf8(text.as_slice()).map_err(|_| NC_E_INVALID_ARG)?;
        self.observations.try_borrow_mut().map_err(|_| UI_E_BUSY)?.push(event, text);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocogi_ui_contracts::Point;

    /// Exercise the actual generated sink call, including its borrowed byte transport.
    fn input(sink: &ComPtr<IInputSinkAbi>, event: UiInput, text: &[u8]) -> Result<(), NcStatus> {
        sink.input(event, NcCopyFromBufferOffset::new(0, text))
    }

    #[test]
    fn byte_overflow_keeps_one_prefix_and_one_terminal_cancellation() {
        let buffer = Rc::new(RefCell::new(Observations::default()));
        let sink = sink(buffer.clone()).unwrap();
        let full_commit = vec![b'a'; MAX_PENDING_INPUT_TEXT_BYTES];
        input(&sink, UiInput::Text, &full_commit).unwrap();
        input(&sink, UiInput::Text, b"rejected").unwrap();
        buffer.borrow_mut().complete_poll();
        for _ in 0..20 {
            input(&sink, UiInput::Text, b"busy frame").unwrap();
            buffer.borrow_mut().complete_poll();
        }
        let mut batch = buffer.borrow_mut();
        assert!(matches!(batch.pending.front().unwrap().event, UiInput::Text));
        assert_eq!(batch.pop().unwrap().text.as_bytes(), full_commit);
        assert!(matches!(batch.pop().unwrap().event, UiInput::Cancel));
        assert!(batch.pop().is_none());
        batch.updated();
        drop(batch);
        input(&sink, UiInput::Text, b"fresh").unwrap();
        assert_eq!(buffer.borrow_mut().pop().unwrap().text, "fresh");
    }

    #[test]
    fn forwarding_during_polling_keeps_event_credits_until_update() {
        let buffer = Rc::new(RefCell::new(Observations::default()));
        let sink = sink(buffer.clone()).unwrap();
        let moving = UiInput::Pointer(Point { x: 14, y: 8 });
        for _ in 0..MAX_PENDING_INPUT_EVENTS - 1 {
            input(&sink, moving, b"").unwrap();
            let mut batch = buffer.borrow_mut();
            batch.complete_poll();
            assert!(matches!(batch.pop().unwrap().event, UiInput::Pointer(_)));
        }
        input(&sink, moving, b"").unwrap();
        let mut batch = buffer.borrow_mut();
        batch.complete_poll();
        assert!(matches!(batch.pop().unwrap().event, UiInput::Cancel));
        batch.suspend(true);
        assert!(batch.pop().is_none(), "the already-forwarded Cancel uses the reserved slot");
        assert_eq!(batch.transitions, MAX_PENDING_INPUT_EVENTS);
        batch.updated();
    }

    #[test]
    fn ordinary_suspension_leaves_credit_for_the_first_restored_click() {
        let buffer = Rc::new(RefCell::new(Observations::default()));
        let sink = sink(buffer.clone()).unwrap();
        let position = Point { x: 14, y: 8 };
        input(&sink, UiInput::Text, b"discard on zero-size drawable").unwrap();
        {
            let mut batch = buffer.borrow_mut();
            batch.suspend(true);
            assert!(matches!(batch.pop().unwrap().event, UiInput::Cancel));
            assert_eq!(batch.transitions, 1);
            assert_eq!(batch.text_bytes, 0);
        }
        input(&sink, UiInput::Down { position, buttons: 1 }, b"").unwrap();
        input(&sink, UiInput::Up { position, buttons: 1 }, b"").unwrap();
        let mut batch = buffer.borrow_mut();
        batch.complete_poll();
        assert!(matches!(batch.pop().unwrap().event, UiInput::Down { .. }));
        assert!(matches!(batch.pop().unwrap().event, UiInput::Up { .. }));
        assert!(batch.pop().is_none());
    }

    #[test]
    fn invalid_single_payload_is_rejected_before_copy_or_overflow() {
        let buffer = Rc::new(RefCell::new(Observations::default()));
        let sink = sink(buffer.clone()).unwrap();
        let oversized = vec![b'a'; MAX_PENDING_INPUT_TEXT_BYTES + 1];
        for (event, text) in [(UiInput::Text, oversized.as_slice()), (UiInput::Text, &[0xff]), (UiInput::Cancel, b"extra")] {
            assert_eq!(input(&sink, event, text), Err(NC_E_INVALID_ARG));
        }
        let mut batch = buffer.borrow_mut();
        batch.complete_poll();
        assert_eq!(batch.transitions, 0);
        assert!(batch.pop().is_none());
    }
}
