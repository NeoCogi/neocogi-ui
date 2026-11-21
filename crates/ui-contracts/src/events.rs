//! Immutable COM event snapshots and deferred application dispatch.
//! One common receiver serves every widget kind. The inbox owns each event as
//! `ComBox<IEventAbi>` until its handler queries derived event interfaces.
//!
//! The walkthrough below uses an initialized, otherwise empty UI. Its keyboard
//! input exercises actual activation, then removal with an application event queued.
//! The runtime regression compiles this exact source file and executes it against
//! the production core and node providers.
#![doc = concat!("```no_run\n", include_str!("../docs/button_events.rs"), "\n```")]

/// Owned application fixtures for integration tests, without borrowed callback adapters.
#[cfg(feature = "test-support")]
pub mod testing;

mod dispatcher;
pub use dispatcher::{ApplyOutcome, Dispatcher, MessageProcessor};
mod origin;
pub use origin::EventOriginOwner;

/// COM event interfaces, owned messages and common channel construction.
pub use neocogi_ui_contracts::abi::core::{
    EventBinding, EventMessage, EventOrigin, IErrorEvent, IErrorEventAbi, IEvent, IEventAbi, IEventReceiver, IEventReceiverAbi, EventPort, error,
};
/// Complete generated companion surface for providers using the UI event import path.
pub use neocogi_ui_contracts::abi::core::{
    IEventVTable, IEventVtblFor, IEventWrapper, IErrorEventVTable, IErrorEventVtblFor, IErrorEventWrapper, IEventReceiverVTable, IEventReceiverVtblFor,
    IEventReceiverWrapper,
};
/// Built-in immutable snapshot constructors return the sole COM event owner.
pub use neocogi_ui_contracts::abi::core::events::*;
/// Concrete control snapshot constructors use the same IEvent root.
pub use neocogi_ui_contracts::abi::nodes::events::*;
/// Selection is widget state shared with event getters, rather than an event wrapper.
pub use neocogi_ui_contracts::abi::core::{ChoiceSelection, EVENT_DISPATCH_LIMIT};

mod channel;
pub use channel::channel;
#[cfg(test)]
mod binding_tests;
