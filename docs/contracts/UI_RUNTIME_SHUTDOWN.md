# UI context shutdown and individual window removal

`Ui::close()` / `UiRuntime::close()` is the application's decision to terminate
one UI context. It synchronously drops the context's mounted widget trees and
private runtime resources. It does not run per-window removal operations, post
window/popup lifecycle notifications, or dispatch pending application work.
The process itself may continue, including with other UI contexts.

| Operation | Ownership and notification contract |
| --- | --- |
| `IWindow::close()` while the runtime is live | Remove the selected window family and its widget owners. Publish `IWindowDestroyedEvent` for removed windows. Complete destruction even if posting fails, then report the delivery error. |
| `IPopup::close()` while the runtime is live | Remove the selected popup subtree; ordinary active-popup dismissal can publish `IPopupDismissedEvent`. Retain normal delivery error handling. |
| Managed modal controller release | At an idle update boundary, remove the modal and its owned popups through ordinary surface removal. Complete this reconciliation before routing later input. |
| `Ui::close()` | Preflight the complete mounted tree and issued child collections, then consume the runtime context through ordinary Drop. No `Destroyed`, dismissal or synthetic cancellation is emitted by runtime teardown. |
| Final runtime owner Drop | Release the owned context through the same ordinary field destruction, without lifecycle notifications. If explicit shutdown already consumed it, nothing is destroyed twice. |

`IWidget` still has no close operation. Its single `ComBox` owner and normal
field destruction determine widget and descendant lifetime. Logical window
capabilities can remain allocated after their widgets are gone. Their operations
report `NC_E_CLOSED`; calls through weak observers of destroyed widget owners
report `NC_E_DROPPED`. The precise status and concurrent ownership rules remain in
[COM lifetime errors](https://github.com/NeoCogi/neocogi-com/blob/v0.4.0/docs/contracts/COM_LIFETIME_ERRORS.md).

Individual window removal preflights the idle family and reserves the terminal
event destinations before committing. The topology permit covers owner destruction,
so destructors cannot edit another collection while family topology is changing.
The runtime removes the family from its mount membership and settles retained targets before
posting popup dismissal followed by Destroyed in root traversal order. The
runtime keeps the logical event origins live through delivery. A receiver can
observe expired widget owners while receiving a fact from that logical service.
All selected receipts are attempted and the first failure is returned. Terminal
receipts are posted once for the committed removal. A lifecycle receiver that
delegates live actions to a widget-owned inbox must handle terminal facts
independently of that inbox.

## Acceptance and commit boundary

The runtime is thread-local. Before changing terminal state, `close()` acquires
the existing exclusive context transaction and checks every mounted widget tree
for active calls. It also uses the runtime's existing weak view registry to detect
checked-out child collections, including containers that have not been mounted.
Logically closed collections are skipped. Their former editor can no longer
publish children. A busy context, widget or child transaction rejects shutdown
before teardown. The transaction restores the live context on failure and leaves
lifecycle notifications pending with their ordinary owners.

After preflight, shutdown:

1. Publishes the existing runtime closed state before invoking destructors.
2. Takes the checked-out context out of its transaction and drops it. Ordinary
   ownership releases the private compositor, complete surface forest, pending raw
   input, display-list resources and choice-menu controller storage. Widget Drop
   releases descendants, private inboxes, queued payloads and producer-held queues.
3. Clears retained surface identities and weak bookkeeping, releases the installed
   clipboard reference, and returns success. Caller-owned capabilities and immutable
   resources may remain allocated through their own references.

There is no recoverable event-delivery step after commitment because shutdown
never invokes the lifecycle `post` operations. A repeated close returns success
without repeating destruction or notifications. There is no new flag, queue,
observer registration, lock or widget lifetime state machine. Existing COM
admission and synchronous Drop obligations still apply to custom implementations;
this contract does not turn arbitrary user destructor code into fallible cleanup.

```mermaid
flowchart TD
    A[Application calls Ui.close] --> C{Already closed?}
    C -->|yes| OK[Return success]
    C -->|no| P{Context, mounted trees and child transactions idle?}
    P -->|no| B[Return Busy; preserve context]
    P -->|yes| S[Publish runtime closed state]
    S --> D[Drop owned context and widget trees]
    D --> R[Release retained bookkeeping and clipboard]
    R --> OK
```

## Application requests and queued facts

A final notification is useful when an individual window disappears while the UI
continues to run. The application can update its surviving state. Whole-context
shutdown is a different decision: the application has already accepted teardown
and must settle any required application requests before calling it.

For example, an application that requires a file-picker cancellation completion
should call `picker.cancel()` and process that completion before shutting down the
UI. Runtime shutdown does not manufacture completion results for abandoned
requests. It also does not invoke their pending handlers.

Already-posted application facts remain in application-owned queues. Shutdown
cannot retract them. Pending messages inside a destroyed widget's private inbox
are dropped with that inbox; pending raw UI input is dropped with the context.
An application's independent queue remains under application control.

```rust,ignore
// Individual removal: lifecycle delivery remains part of this operation.
window.close()?;

// Whole-context teardown: the application settles required requests first.
settle_application_requests()?;
ui.close()?; // Drops the trees without posting per-window terminal events.
```

An application dispatcher may call `ui.close()` after widget calls have returned.
That close succeeds, and the enclosing UI update then returns `NC_E_CLOSED` at its
next open-state check. It cannot commit a frame for a terminated context. Later
application messages remain queued and can be handled separately by the
application. A widget attempting to destroy its own active tree still receives
Busy and must leave the decision to its behavioral parent.

## Managed modal lifetime

`IModalWindows::create_managed_dialog` attaches an exclusive controller's weak
identity to the modal. Releasing that controller during a callback can leave
the modal mounted until the callback returns. When the relevant tree is idle,
the runtime removes the abandoned modal, releases its popups, and restores the
ordinary input scope. A private modal queue must remain usable through removal.
Ordinary lifecycle delivery errors still surface from update after the removal
commits. Runtime shutdown drops these associations with the forest.

## Why the previous implementation was changed

Commit `c79ea351` introduced synchronous lifecycle-error collection and collected
it at individual window/popup and update boundaries. Whole-runtime close reused
ordinary surface removal, generated terminal events, and omitted collection of
one of the resulting error slots. The September 30 audits reproduced an error
returned by `window.close()` but lost by `ui.close()`.

The initial recommendation was to collect that additional error. The subsequent
contract decision explicitly separates ordinary removal from terminal context
shutdown. Therefore the correction removes the notifications themselves from
shutdown instead of expanding error finalization. Individual removal still uses
its existing error policy.

The previous shutdown also retained an empty context and its private compositor
until final runtime release. Consuming that existing owner now releases those
resources immediately. The temporary per-surface list, surface-removal loop and
separate choice-menu clearing helpers are gone. The transaction's sole added
operation transfers its owned value out, leaving the existing optional slot empty.
No alternate tree ownership representation or suppression flag is needed.

## Acceptance coverage

[Real runtime regressions](../../crates/ui/src/runtime/runtime/tests/shutdown.rs)
exercise the public generated COM entry points and actual built-in/composite
widgets. They cover independent roots, child windows, hidden dialogs, nested
widgets and an active popup; both accepting and rejecting lifecycle receivers;
queued private-payload destruction; retained weak/strong observations; repeated
close; final runtime Drop; busy rejection and successful retry; immediate private
compositor release; and shutdown from root application dispatch. The
[reload tests](../../crates/ui/src/runtime/runtime/tests/retained/reload_slots.rs)
also verify that a retiring child cannot close the runtime during a detached
slot replacement. The new generation remains accepted until a later ordinary
shutdown reaches an idle boundary.

The individual-window regression still rejects `Destroyed`, observes the exact
error after destruction, and verifies an unrelated surviving window remains
usable. The terminal tests preserve an earlier application `Hidden` fact while
proving shutdown adds no new lifecycle posts. Before the implementation change,
three of the first five new tests failed: explicit shutdown still posted terminal
facts and retained its private context. Individual removal and final runtime Drop
already matched their intended contracts.
