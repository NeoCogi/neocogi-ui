# COM widget and application contracts

These are the author-facing rules for the component architecture defined in
[COM_DESIGN.md](../architecture/COM_DESIGN.md). The contract crate contains fixed interfaces and
values; the application-facing Rust facade contains typed conveniences. Neither
exposes implementation state through `Any`, untyped properties, or native Rust GPU
objects.

## Linking and ownership

Native applications link the typed contracts/clients and own one `neocogi-com-host` runtime. A dynamic assembly loads one UI library and the selected Platform library; the UI root returns runtime, node, GFX and optional Skin factories. A monolith links the same static SDK implementations and registers their descriptors directly. Browser builds use static registration. Runtime access is passed through bootstrap; plugins link no separate host implementation. Loaded code remains mapped for process lifetime; hot unloading is unsupported.

Shared services use `ComPtr`; widgets use one non-clonable `ComBox`. Containers
consume child owners. Application fields retain cached `WeakComBox` observers,
which cannot prolong a removed value. Dropping the owner rejects new calls;
Drop waits for admitted calls and completes provider destruction before returning. Final destruction releases
ordinary fields without a generic widget close callback or recoverable teardown
result. It must not submit GPU work or invoke application behavior. See
[exclusive ownership](EXCLUSIVE_WIDGET_OWNERSHIP.md).

Initially each widget mounts once, under one parent in one runtime. Attachment checks duplicate membership, cycles, and owner compatibility before publishing an edit. Container track/span settings belong to the parent-child relationship. Do not place them in a generic widget property map. Foreign-runtime widgets and foreign-renderer resources are errors, even if their numerical IDs happen to match.

IDs are scoped to their owner. A static counter compiled into several shared libraries is several counters. Do not assume it provides process-wide identity. All valid COM projections carry the same allocation address; table addresses identify dispatch views. Compare retained or live-borrowed allocations with `ComRef::same_object`. Strong ancestor owners preserve identity during persistence capture. Exact interface queries may retain their selected table and do not canonicalize dispatch-view equality.

Default UI and GPU pointers are thread-local. Atomic reference counts do not make UI methods, OS windows, or GPU contexts thread-safe. Do not strengthen a threading marker without the corresponding implementation guarantee, including final destruction on another thread.

Replaceable shared service slots must end their local borrow before calling a
foreign retention or release method. The runtime's clipboard slot uses a local
`Rc<ComPtr<_>>` snapshot: selecting that owner admits the lookup, and outgoing
COM retention runs afterward. A retention callback may replace the installed
clipboard or close the runtime; the admitted lookup still returns its selected
service, while later calls observe the replacement or closure. Incoming borrowed
clipboard services still require fallible shared retention; exclusive owners
cannot be installed through a borrowed interface.

## Update, measurement, and external state

The update result describes geometry: preferred measurement or child-placement inputs changed, or they did not. It is not a generic "something happened" flag. A widget may emit an event, change hover/focus painting, or update a paint cache while reporting no geometry change.

The runtime has additional independent invalidation sources:

- Programmatic setters record sticky geometry changes. Several edits before update may coalesce, but the change must survive until the runtime observes it.
- A different measurement constraint, including a resize, invalidates the corresponding cached measurement.
- A skin/font/atlas revision can change glyph, border, icon, padding, or other measurement inputs.
- Child insertion/removal and parent-owned track/span changes invalidate ancestor measurement and placement.
- A descendant's pending change must be collected before accepting a parent's cached result, including when that descendant's update was skipped.

Widget authors must report changes honestly. A no-change result cannot detect mutations to application-owned state read behind a separate shared reference. If a model, shared string, image geometry, font choice, or other external input changes without going through a widget setter, the author must explicitly synchronize the widget and request geometry invalidation before relying on layout. The runtime does not inspect arbitrary user state or infer its dependencies.

For example, changing a button from "Save" to "Save all documents" changes its preferred width. Its setter marks geometry dirty. Changing only a caret blink phase normally affects paint and does not change preferred size. A model containing the button's future text changing elsewhere is invisible until the application applies the new label or explicitly invalidates its measurement.

Do not rely on hidden, clipped, disabled, or otherwise ineligible widgets receiving an update call on every application frame. Update eligibility follows routing/traversal policy, not a timer service. Keep required model synchronization in application code, and carry its geometry invalidation until the runtime collects it. A widget returning no change does not suppress descendant updates or automatically certify the entire subtree's cache.

Call the runtime's update/synchronization operation after programmatic changes and resize before using layout results or rendering. Painting is observational: it may update private rendering caches, but it must not change semantic state, topology, focus/capture, measurement inputs, or publish application-coordination events. A missing or invalidated update commit causes rendering to report that update is required.

Measurement constraints and allocated rectangles have different meanings. Unbounded is different from bounded zero. A child reports desired size under constraints; the parent then assigns an exact rectangle. Children must not silently reapply a sizing policy to that final allocation.

## Borrowed calls, paint, and layout

Generated interfaces have one safe calling convention. `ComPtr<IFooAbi>`,
`ComBox<IFooAbi>`, `WeakComBox<IFooAbi>` and `ComRef<'_, IFooAbi>` lend the generated
`IFooWrapper` view, so callers use
`pointer.method()` without importing an interface-specific extension trait.
Derived client views dereference through their declared base views for inherited
method lookup. An owned base projection still requires checked `QueryInterface`;
method lookup alone never manufactures another COM reference.

`ComRef` borrows a live interface for a call. A consumer accepting a generic
borrow must use `try_add_ref()` when retaining shared ownership and propagate
failure. There is no infallible borrowed `add_ref()` convenience. A caller already
holding a `ComPtr` clones that proven shared owner; an exclusive borrow returns
`NC_E_INVALID_ARG` from fallible acquisition. Exclusive widgets reject shared retention. Capture weak
identities from `ComBox::downgrade`, `ComBox::query_weak`, or an existing
`WeakComBox`; a generic borrow does not establish an exclusive lifetime layout. A generic `ComRef` therefore
does not promise a non-retainable Rust borrow. Never create a COM
implementation containing a stack `&mut Painter`, borrowed child storage, a
native frame borrow, or a borrowed application `&mut State` and assume a ComRef
prevents it escaping.

Paint/layout services own their storage and issue invocation tokens. The static `Painter<'a>`/layout convenience wrapper hides the token from ordinary drawing calls, but the implementation checks it on every ABI operation. The token expires on every exit, including errors. An old token never becomes valid again in a later frame. Retaining the object remains memory-safe and retaining its expired authority does not permit further painting/layout.

Scoped layout permits a container to measure/place its indexed children. It does not permit topology edits during layout or unrestricted access to the runtime tree. Recursive child calls restore the enclosing scope correctly before continuing the parent. Applications and plugins must not fabricate authority or treat an invocation token as a durable resource identifier.

Use `&mut self` for methods that change object state and store that state in ordinary fields. The generated object-wide call gate permits overlapping shared calls and returns `NC_E_BUSY` for conflicting mutable or recursive entry before it creates a Rust reference. Interior mutability is reserved for genuinely shared infrastructure such as runtime registries and asset caches; release those short borrows before calling an external widget, container, painter, or application handler. Panics are implementation faults and follow the COM abort policy; they are not converted into recoverable statuses.

The same rule applies outside COM objects. Event-loop drivers and other values
with one clear owner use `&mut self` and ordinary fields. `Cell` or `RefCell` is
appropriate only when an interface requires shared observation, ownership is
genuinely shared, or state must be detached before a reentrant foreign call; the
field comment must name that constraint.

## Typed events and application state

A persistent `events::Dispatcher<Processor>` owns ordinary application state and a
standard `std::sync::mpsc::Receiver<Processor::Message>`. Use `events::channel()` or implement the common `IEventReceiver`, and pass
the same projection when constructing observed widgets. Implement `MessageProcessor::handle(&mut self, message)`
with ordinary matching and retain the dispatcher's checked `IApplicationDispatcher`
projection across frames.

`MessageProcessor` defines the behavior and owns its ordinary state; `Dispatcher`
owns that processor and its mailbox. The UI runtime schedules synchronous delivery
through the existing mutable gate. These names describe message processing and
ownership without imposing model/view/controller roles.

```rust
let (queue, messages) = neocogi_ui::events::channel();
let button = ui.widgets().button_with_queue("Open", Some(queue.as_com_ref()))?;
let picker = ui.file_dialog_with_queue(window.as_com_ref(), Some(queue.as_com_ref()))?;
let app = neocogi_ui::events::Dispatcher::into_local(
    neocogi_ui::events::Dispatcher::new(processor, messages),
);
let owner = app.query::<IApplicationDispatcherAbi>()?;
// Repeat these two calls each frame, retaining app and owner.
ui.update_with_events(drawable_size, owner.as_com_ref())?;
ui.render(drawable_size, renderer.as_com_ref())?;
```

The processor owns everything its deferred behavior needs. Use `app.try_borrow()` or
`try_borrow_mut()` for typed local access between updates; release those guards
before dispatch. They use the same COM borrow gate as foreign interface calls,
without an interface query or a second mutable state container. Frame dispatch
borrows an existing capability and creates no callback/revocation adapter.
The demo host performs this setup automatically for `Host::run(state, receiver)`.

Use `app.downgrade()?` when another local owner needs a non-owning link to the
processor. It returns `WeakLocalCom<Dispatcher<Processor>>`; `upgrade()?` returns
an optional strong local owner without borrowing the value. The promoted owner's
`try_borrow` methods enforce the same gate, and final strong release expires the
weak handle. Concrete local types stay inside Rust; IDL transports shared weak
interface references as `WeakComPtr<I>`. See [typed local ownership](https://github.com/NeoCogi/neocogi-com/blob/v0.4.0/crates/com/README.md).

For coalesced publication, implement `MessageProcessor::apply_pending_changes` (or the
host's `AppState::apply_pending_changes`) and return `ApplyOutcome::ChangesApplied`
only after consuming pending work. Return `NothingPending` on an idle call. The
hook runs when no message is available, including after sender disconnection,
and can run several times per update. It runs under the same mutable gate with no
traversal borrow. Geometry edits still need ordinary notifications; renderer work
belongs after the completed update. An error preserves already committed edits;
the processor decides whether an uncompleted request remains available for retry.

The generated `IApplicationDispatcher` v1 returns `ApplicationDispatch`:
`MessageHandled`, `PendingChangesApplied`, or `Idle`. Applied pending changes
request another private-dispatch/layout pass even without a geometry notification.
This distinction avoids treating a newly posted child message as an idle boundary.

The same v1 interface also provides `input_boundary(InputBoundary)` for ordered Begin/End
bookkeeping around one actually consumed input and its settled messages. Keep
geometry edits and new raw input outside this hook. If commands are decoded
later, retain markers in their event FIFO and copy each command's input identity
before consuming subsequent markers. Native polling is not this ownership boundary.
See the [dispatch contract](WIDGET_EVENT_DISPATCH.md) for failures and budget rules.

Separate dialogs can bind their same protocol to different application destinations.
When reusing one dialog across requests, request identity remains application/domain
policy; binding does not manufacture an invocation ID absent from the protocol.

Declare cross-COM facts as immutable interfaces derived from `IEvent`; pass the
common `EventBinding` into the factory. The behavioral parent creates its receiver
before construction. Ordinary widgets retain that receiver in `WidgetState` and post
through their existing host; the runtime supplies the current weak origin. See
[owner-scoped origins](WIDGET_EVENT_ORIGINS.md) for authority, composite forwarding
and producers that must also emit outside widget dispatch.
Exclusive widgets use `#[com_object(Contract, ownership = exclusive)]`; shared services
retain the default ownership policy. No later binding operation exists.

Construct the concrete snapshot and move it into `state.post(event)` through
mutable producer state. Unobserved instances discard the owner immediately.
Native update algorithms return errors directly, and record committed geometry
before fallible snapshot/delivery work. For recoverable domain failures, the common
`events::error(status, message)` reports through the same queue and source stack;
transport failures still propagate a status. See the
[failure contract](UI_EVENT_INTERFACES.md#reported-failures).

| Event interface | Producers | Captured data |
| --- | --- | --- |
| `IActivatedEvent` | Buttons, list rows, menu commands | Marker; source identity is in the envelope |
| `ICheckboxChangedEvent` | Checkbox | Checked state |
| `INumericChangedEvent` | Slider, Number | Finite value |
| `IScrollbarChangedEvent` | Scrollbar | Nonnegative offset |
| `ITextChangedEvent`, `ITextSubmittedEvent` | Textbox, TextArea | Immutable text; changed also carries byte cursor |
| `IChoiceChangedEvent` | Combo | `ChoiceSelection` |
| `IFileAcceptedEvent`, `IFileCancelledEvent` | FileDialog | Exact native path or cancellation |

Commit state before constructing and posting the `ComBox` snapshot. Posting is
mutable and consumes a concrete event; an absent destination drops it immediately. The receiver captures only the weak origin and event owner;
application behavior reads getters after the emitting call releases its mutable gate.
Built-in constructors validate domains. A consumer must check domain restrictions it
relies on when reading an independently implemented event.

`ui_event_sources!` advertises the emitted interfaces. `UiEventSource::EVENT_SOURCE.events` describes
their identities and actual getters; catalog registration validates the reachable
value graph. The loader checks observable keys before construction and the advertised
interface after it. See [event metadata](UI_EVENT_METADATA.md).

`*_with_queue` passes `IEventReceiver`; `*_unobserved` chooses permanent non-delivery.
There is no later attachment API. Windows, popups, menus, built-ins and plugins use
this same construction discipline. Widget destruction releases its receiver.
Shared window/popup/menu services can use `EventPort::close`. Queued facts survive
source removal. The standard channel returns `NC_E_CLOSED` with the event owner
on disconnection; other receivers choose their own capacity/error policy. Delivery
errors do not roll back committed state. See [COM event objects](UI_EVENT_INTERFACES.md).

Behavioral composites bind their children to queues targeting a private typed
channel, then own the receiver and model as fields of the concrete widget.
Advertise optional `IWidgetDispatcher` on the same exclusive allocation, implement
its `dispatch_next(&mut self)`, and mount the actual widget.
There is no separate event-owner identity or second mount/retire lifecycle.
Mutate local fields through `&mut self`; call distinct children through COM.
Passive structural containers such as `ScrollArea` omit `IWidgetDispatcher`
and need no inbox merely because they have children. Removing a subtree drops its exclusive owner and stops new dispatch. An admitted
call returns before its own value is destroyed; no close retry queue is needed.

The runtime schedules widgets automatically, including in `Ui::update`.
It settles child messages and layout before dispatching an application message,
then settles any resulting private work before continuing. Authors need no private
dispatch loop, child registry or update-cycle object. The [events guide](../../crates/ui/docs/runtime/EVENTS.md)
defines the full descendant-first schedule, destination ownership, work budget,
reentrancy and failure rules. Posting does not itself request a platform frame.
Layout/paint remain observational, and asset installation belongs after update.

The same transport serves ordinary-Cargo plugins and static monoliths. Plugin
descriptor and runtime table ABIs remain v1. Generated bindings depend on COM
alone; regenerate contracts and rebuild consumers together after wire changes.

Layout settlement does not repeat a widget's ordinary behavior for the same input.
Requests such as caret reveal, made after an editor's ordinary update, remain pending
until its next eligible update; hidden editors retain those requests. Authors must
distinguish geometry invalidation from behavior that needs another update and retain
such requests explicitly. Shared external state still requires explicit synchronization.

The [events guide](../../crates/ui/docs/runtime/EVENTS.md) gives a complete small example;
the [independent extension](../../examples/ui-extension) exercises the same generated
protocol through both ordinary-Cargo plugins and static monoliths.

## Paths, buffers, resources, and errors

An immutable COM string is UTF-8 display text. It is not a native filesystem path. Native path capabilities distinguish Unix bytes from Windows UTF-16 code units, and the static facade converts those to `Path`/`PathBuf`. Preserve exact native selection independently of its potentially lossy display label. Directory reads and asset replacement validate their complete input before publishing a new live state.

Copy buffers are typed, borrowed for one call, and define explicit offset/count semantics. A whole-string replacement requires offset zero, validates UTF-8, and copies before returning. Validate bounds and overflow before writes or allocations. Immutable returned snapshots own their storage and release through their producer's COM reference counting.

The complete resource, replacement and authoring contract is documented in [COM_ASSETS.md](COM_ASSETS.md). Obtain the current bundle through `IWidgetHost::assets` and refresh any independent widget cache when its identity changes. Logical asset metadata and font tables may be cached per immutable bundle revision. Do not introduce a COM call per glyph or per vertex. Rendering crosses the boundary in complete, ordered frames of sealed generic blocks; resource references are typed capabilities with validated renderer ownership. Preserve source ordering across ordinary UI geometry and sealed scoped graphics blocks.

Native GPU integrations belong in the same platform/render plugin as their backend. Rust `wgpu::RenderPass`, `CommandEncoder`, Ash owners, SDL windows, and `Rc<glow::Context>` do not become ABI-safe because the application facade is generic. Keep native execution local and expose typed generic graphics resources, binding commands and bounded primitive draws through the generated COM contracts. Application geometry, camera and material semantics belong to the client. OS-window/context lifetime must cover GPU resource destruction.

A frame finishes explicitly and reports submission/presentation errors. Dropping an unfinished frame abandons it. A successful upload/replacement is published only after validation and backend preparation succeed. On failure, the previous valid bundle remains active. NcStatus reports the recoverable failure category; preserve useful backend diagnostics through the documented diagnostic capability.


Window capabilities expose current manager state through copied snapshots. A child inherits its family root's fixed layer; changing a managed child/dialog layer fails. Hiding a parent excludes its structural family, and showing it restores child-local visibility intent without reopening modal dialogs. Popups have a distinct interface, obey the active owner's modal policy, and retain their definition when hidden. Explicit close destroys the corresponding subtree; retained weak widget handles expire. Parent capabilities are authenticated by their manager-owned COM identity before a widget's mount-once claim is committed. Unknown option bits, malformed visibility/clip tags, invalid dimensions and invalid fixed layers are rejected before mutation.

## Widget class descriptions and shared protocols

Declare each concrete produced control as an IDL class, for example
`Button: IWidget + ILeafLayout`. Put its control-specific editing methods on
that class and its construction parameters on a factory method. Keep an interface only when unrelated classes need
the same independently queryable protocol. The implementation uses
`#[com_object(Button)]` on the concrete Rust widget type and stores its semantic
fields directly beside the common runtime helper; it
does not declare a matching `IButton` or repeat a list of projections.

Query `IWidget` when an API needs the common node protocol and `ILeafLayout` when
the layout runtime needs leaf measurement. Those projections preserve the class
identity and refer to the same allocation and state. The static facade hides these
checked projections from application code. IDL class definitions across crates should
name protocol supertraits through their module path when needed so generated
companion types resolve together.

Use the generated `UiFactory` as the typed construction surface. The core plugin's root creates
`UiRuntime`; the separately activated nodes plugin returns `NodesPluginFactory`, whose typed
`bind(&UiRuntime)` method creates `UiFactory`. `UiRuntime::construction_host()` returns only the core
`IConstructionHost`, allowing binding and facade construction to authenticate the exact host
identity without making core expose a concrete nodes projection. Do not model construction as a
redundant `IUiFactory`, class-ID lookup, or private runtime pointer. Hosts call typed generated
methods, and `Ui::from_interfaces` rejects a factory bound to a different runtime.

## Common state, input and node ownership

Each concrete widget embeds one private `WidgetRuntime`. That non-generic helper
contains `neocogi_ui::com::widget::WidgetState` plus host-backed resource and
rendering machinery; it cannot store a semantic widget implementation. `WidgetState`
owns the host authority, common options, mount-once claim and
sticky geometry flag. Neither helper owns a runtime tree, application callback, or
additional widget allocation. Concrete class contracts require `IWidget`, whose
protocol includes host/mount, effective properties, requested flag mutations,
update, take_change, and paint. Leaf measurement remains the shared `ILeafLayout` protocol. Button
activation and button-specific styling live directly on `Button`; no
activation-only, style-only, or lifetime interface is required for that class.

`WidgetState` contains plain fields. Mutating contract methods receive `&mut self`,
and the generated COM object provides the exclusivity needed to reach them. Do not
wrap ordinary widget fields in `RefCell<Option<T>>`, temporarily remove the value,
or add a second implementation-level busy flag; those mechanisms duplicate the
receiver contract and make state flow harder to follow.

A semantic setter checks `state.writable()` before borrowing its data, validates
all replacement inputs, commits atomically, and calls
`state.record_change(GeometryChange::Changed)` when measurement/placement inputs
actually differ. Common flags use `state.replace_flags`, `state.set_flags`, and
`state.clear_flags`. These operate on the current requested value stored inside
the widget, with `&mut self`; they never restore a construction snapshot or copy
effective properties back into requested state. Return the
update's own geometry result; NO_CHANGE must never erase a prior setter marker.
The runtime collects markers across the authoritative forest, including hidden
surfaces and descendants, before using measurement caches. Hidden/clipped widgets
still skip their ordinary update; authors must not rely on that update to notice
externally shared mutations or to flush a setter's pending marker.

`replace_flags(flags)` replaces the entire requested bitset, clearing omitted
bits. `set_flags(flags)` adds selected bits; `clear_flags(flags)` removes selected
bits. All three reject unknown bits before mutation, including unknown clear-mask
bits. Actual changes mark geometry dirty; no-ops neither add a marker nor erase
an earlier one. Lifetime and mutation-phase checks apply even to no-ops.

`WidgetState::requested_flags()` exposes requested configuration to the concrete
implementation. `IWidget::properties().options` reports effective behavior and
may add transient mouse-wheel or participation flags. It is an observation, not
a configuration snapshot to feed back into a mutation. Custom widgets implement
all three methods through their same common state, as shown in the independent
[UI extension](../../examples/ui-extension/src/lib.rs). Window-specific
`WindowOptions` remain a distinct interface contract.

The app queues raw input and then updates explicitly:

```rust,ignore
ui.input(UiInput::Key(KeyStroke {
    key: KeyCode::Tab, action: KeyAction::Pressed { repeat: false }, modifiers: 0,
}), "")?;
ui.input(UiInput::Text, "complete Unicode commit ☃")?;
ui.update(drawable_size)?;
ui.render(drawable_size, renderer.as_com_ref())?;
```

UiInput uses drawable coordinates and carries no invented drag or pointer delta.
The runtime preserves queue order, computes held state/deltas, selects recipients
and localizes WidgetEvent pointer payloads to content coordinates. Modifier bits
are Alt=1, Ctrl=2, Shift=4, Super=8; printable logical keys are separate from text
commits. Function keys use numbers 1–24. Key-repeat is valid only on presses.
A cancel event clears held/focus/capture state in order; widgets must also handle
an eventless update with changed focus/active snapshots. Update every visible
widget even when it received no routed event: animation, shared-state
synchronization and editor focus-loss commits can change geometry then.

Widget update implementations call `decode_widget_event(event, text)` before
using input. This checks the ABI tag, complete UTF-8 with offset zero, key and
button values, and the rule that only Text has a nonempty text argument. A text
borrow expires on return; copy it if it must be retained. WidgetUpdate is an
owned snapshot of content geometry, clipping, interaction and the runtime's
shared semantic action. It contains no painter or pointer into the runtime.
Its `focused` field is `true` only for the runtime's sole active keyboard focus
owner (never on an inactive, modal-blocked, or menu-suspended surface). When a
widget loses keyboard focus or pointer capture without a matching physical
release, the runtime delivers a targeted `WidgetEvent::FocusLost` or
`WidgetEvent::CaptureLost` directly to that widget before later dispatch or
input, even if its owning surface is hidden or behind a modal. Widgets use
`FocusLost` to reset transient edit state and cancel pending clipboard receipts.
Properties are refreshed after update even when geometry is unchanged, so
mode-dependent focus/text-input policy is visible to the next routed event.

The runtime takes ownership of its retained context for each transaction and restores it
on every return path. No runtime RefCell guard spans a foreign call. Reentrant
runtime operations receive BUSY while the slot is occupied; ordinary peer
widget setters remain available during update. Measurement, painting and
property/change observation reject mutation through the common host authority.
Explicit topology mutations respect observational phases. Removal drops owners;
weak handles then report expiration. An active traversal owns its temporary child
sequence without retaining a RefCell borrow across foreign calls. If the editor
is destroyed, that sequence is dropped when traversal unwinds; the invalidated
layout result must not be submitted as a valid frame.

A failed measurement does not publish a zero-size preference. The runtime reports
the component error, leaves the node and its ancestor path dirty, and retries on
a later update. Widget authors should return an error for temporarily unavailable
measurement inputs and resume returning a valid nonnegative size after recovery.
Do not return a fabricated successful size to hide a failed resource lookup.

## Built-in editing and painting

Built-in leaf and container classes are their concrete semantic allocations.
Concrete `Textbox`, `TextBlock`, `Slider`, and `Number` operations live directly
on their callable class projections. Shared protocols such as
`ITextContent` and `ITextEditor` remain only where independently handled internal
content needs the same behavior. Every call edits the same state used by input,
measurement, and painting.

Linear and Grid keep their topology edits and parent-owned relationship metadata
on their concrete class projections. They require `IContainerLayout` only for
the runtime's shared measurement and placement protocol; `IContainer` remains a
reusable protocol for independently defined domain containers.

A Textbox removes CR and LF during construction, replacement and committed text
input. Its cursor is a byte offset at a Unicode scalar boundary, not a glyph,
grapheme or visual column. Replacing text moves the cursor to the end even if
normalization leaves the text unchanged; that cursor-only operation does not
invalidate measurement. TextBlock normalizes CR/CRLF to LF. Word wrapping breaks
at ASCII spaces and keeps an oversized word intact. These are explicit existing
policies, not promises of grapheme editing or a full Unicode line-break engine.

Numeric constructors validate finite values, finite ascending slider spans,
nonnegative steps and precision through `f32::DIGITS`. Setters reject nonfinite
values; sliders clamp valid values to their range. Checkbox checked state, swatch
color, scrollbar offset/range and button center-fill selection affect paint only.
Programmatic setters do not manufacture user-originated events. Label, font,
icon, wrapping and numeric-label changes retain a sticky geometry marker.

Button and ListBox expose `set_image(texture, fit_width)` directly on their
interface contracts. The operation
retains an immutable `ITexture`, validates its positive dimensions once and then
commits the edit. A failed dimension query leaves the previous content intact;
recursive image editing during that query reports BUSY. Measurement and paint
use the immutable size and do not call back into the image. Image setters dirty
geometry but emit no activation. `clear_image` preserves the label and font;
selecting a button icon replaces its image, and selecting an image replaces its
icon. A retained widget can retain its image after logical window closure; clear
the image before removal, or remove the widget owner to release it.

Width fitting preserves aspect ratio using the allocated content width. Ordinary
inline placement uses the source dimensions bounded by available width/height,
matching the existing control layout policy. Images always use white tint,
independently of the theme's label foreground. For example:

```rust,ignore
let images = host.renderer.query::<ITextureFactoryAbi>()?;
let image = images.create_texture(size, NcCopyFromBufferOffset::new(0, &rgba))?;
let mut button = host.ui.widgets().button_unobserved("Preview")?;
button.set_image(image.as_com_ref(), true)?;
// The button owns a reference; this local image reference may now be dropped.
```

Font and icon capabilities select semantic roles or resolve an exact named
resource once in the widget's runtime bundle. Unknown names leave the previous
selection intact. Normal measurement and painting retain stable resolved
identities and perform no COM calls per glyph. FillStates controls unframed
button center fill; the outer FRAME option remains owned by retained traversal.

Call `WidgetUpdate::validate()` or `WidgetPaint::validate()` before consuming a
copied phase snapshot, and decode event/text input with `decode_widget_event`.
Painting receives effective clipping, enabled/hover/focus/press state and logical
window activation as copied values. It has no mutable runtime context.

Every `IPainter` operation has a mutable receiver. A widget therefore uses a
mutable `Painter` facade while recording, and neocogi-com rejects conflicting or
reentrant access through another retained projection. The concrete recorder owns
ordinary invocation and frame-context fields; it does not use interior-mutable
slots to simulate mutation through `&self`.

Each widget paint invocation receives a distinct painter COM identity. On return,
that identity permanently loses its frame context. Retaining it and supplying a
later widget's valid invocation number cannot restore authority. Display-list
allocations move through these contexts and remain reusable across frames.
Hosts obtain the platform clipboard with `IPlatformWindow::clipboard()` and
delegate that separate identity to UI services. Its QueryInterface surface does
not include the window, renderer or resource factories.

`IPainter::triangles` remains available for custom widgets that already own a
complete local atlas batch. The input offset is zero, its length is a multiple
of three, and every position and UV component is finite. Built-in classes do not
pre-expand their visuals through that path. They issue compact frame, icon, text,
and image operations, which the runtime appends to its one display list and
expands during the single final renderer pass.


## UI coordinate arithmetic

Visible UI coordinates use bounded integer pixels at the API: every admitted position
lies in `[-131072, 131072]`. Window/popup rectangles and visible clips validate
their maximum edges as well as their origins and nonnegative extents. A rectangle
or stroke width may span 262144 pixels between the two limits. Drawable dimensions are positive and at most
131072 per axis. Host pointer positions and scroll input are checked before enqueueing;
rejected geometry does not publish a partial window edit or input transition.
The window manager applies this same rectangle domain to published caption moves,
resizes, maximize and restore, and intrinsic sizing. Moving clamps the origin
while preserving the extent. A resize or auto-sized axis keeps its origin and
caps the extent at the remaining coordinate range. If a required minimum cannot
fit there, the operation returns `NC_E_OUT_OF_RANGE`. Caption-managed size modes
own the allocation until ordinary sizing resumes. Expanding a compact window
preserves its saved height and shifts its origin upward only as far as needed.
Localized pointer differences can span both ends of the domain and remain wide until
conversion to the existing integer event records.

The shared `neocogi_ui::geometry` policy uses rs-math3d 0.21.0. Integer pixels convert
exactly to `Fixed<i32, 6>`. Explicit fractional drawing inputs round once to its
1/64-pixel grid, nearest with ties to even, after validating the original finite
value and range. `Fixed<i64, 12>` working vectors/rectangles retain products of two
admitted coordinates exactly, including polygon winding at large origins. Geometry
uses the library's checked vector, rectangle and scalar operations. UI hit regions
remain half-open, even though the math library also offers inclusive containment.

`Painter::stroke_line` and `fill_polygon` take existing integer `Point` values;
`stroke_line_f32` and `fill_polygon_f32` explicitly accept fractional `PaintPoint`
values. Colored and atlas triangle inputs are fractional drawing inputs too.
Their positions enter the same checked fixed-point domain; colors and UVs retain
their own representations. UI geometry, translation and stroke expansion complete
before final positions convert to the renderer's f32 vertices. Nonfinite or negative
width/extent inputs return `NC_E_INVALID_ARG`; excess coordinate/representation range
returns `NC_E_OUT_OF_RANGE`. Complete external batches validate before publication.
Primitive coordinate admission is independent of clipping: a small clip cannot
make huge line/polygon/triangle inputs legal.

Document lengths, cumulative menu positions, scroll offsets and virtual content
measurement are not visible coordinate limits. Semantic text/frame/image rectangles,
text-run origins and `PaintScope.clip` requests may describe those virtual contents;
they use checked wide fixed arithmetic and cannot enlarge the runtime-owned visible
screen clip. Their integer metadata must not be rejected merely for describing
invisible content before scroll projection. Keep their existing wide domains,
subtract offsets before selecting visible geometry, and narrow only the resulting
visible position. Shared scroll ratios retain i128 intermediates when multiplying
wide content by a finite track. Retained integer pixel records are boundary/cache
values; common rectangle, hit and intersection arithmetic uses checked wide fixed
values without saturated float-to-integer visibility bounds.

Flex weights are dimensionless f32 configuration, converted to positive S51.12
working values before layout. Nonfinite/nonpositive weights are invalid; a weight
that overflows or rounds to zero is out of range. Linear/Grid propagate checked
summary errors rather than distributing a fabricated remainder. Final cumulative
pixel ceilings operate on exact integer ratios of the fixed weights, so thirds
still distribute `[1, 1, 1]` across three pixels. Numeric control model values keep
their independent floating-point range; their projection into pixel geometry uses
checked fixed-point arithmetic.

Independent 2D scenes and 3D rendering through `IRenderView` retain f32 vertices,
matrices, quaternions and shader uniforms. UI supplies their bounded viewport and
protected clip, without converting their world coordinates to UI coordinates. A
scene position anchoring a UI control is projected first, then admitted into UI
geometry. Any transform that determines widget placement, clipping or widget hit
testing belongs to fixed-point UI math. The current painter has no matrix-transform
operation; this contract does not add one or change generic renderer commands.

## Local custom leaves and solid drawing

The Skin service's `StyleCompiler` class supports typed palette and metric editors.
`compiler.derive_style(base, metrics, PaletteEdit::Preserve.into())` keeps the base
theme artwork; `PaletteEdit::Flat(palette)` compiles complete flat appearance tables.
Both return a new immutable bundle in the current catalog without installing it
or changing the retained tree. Call `ui.install_assets(candidate)` through
a mutable `Ui` reference to publish it through the same validation and GPU preparation
as any other revision.
Invalid metrics or unknown palette tags leave the installed resources unchanged.
The shared `Color` and `FlatPalette` records are plain contract values; they carry
no renderer or parser implementation. `Ui` and `WidgetFactory` clones retain their
existing COM projections. Event handlers may prepare a candidate through shared access;
the host installs it through a mutable `Ui` reference after dispatch returns.

Derived styles use the ordinary portable bundle publication/install path, including
its pixel copy and renderer preparation. This API does not promise a palette-only
fast path. Applications should derive once per committed edit rather than every
animation frame, and preserve image-backed artwork when only metrics are edited.

`WidgetFactory::leaf(content, options)` stores a concrete `LeafContent` inline in
one COM allocation implementing `IWidget` and `ILeafLayout`. Its common state
supplies the same mount-once, closure, options and sticky invalidation rules as
built-ins. Content methods use static Rust dispatch; there is no second widget
tree or erased application value. Use a direct COM class with `WidgetState` when
the component also needs its own public editing interfaces.

Content is stored directly in the COM allocation. Widget phases receive an
ordinary mutable object reference, while the adapter may call a content method
with the narrower receiver declared by `LeafContent`. Recursive entry through any
projection returns `NC_E_BUSY` while that outer mutable COM phase is active. A
failed update records a conservative geometry change
because application code may have partly changed its model. Successful updates
must still report CHANGED truthfully. The external state, hidden-widget and
skipped-update obligations above apply equally to this helper. Animation that
changes only drawing can return NO_CHANGE.

`Painter::colored_triangles` takes widget-local positions and packed RGBA colors.
The runtime checks the paint scope and frame budgets before inspecting coordinates.
The buffer starts at offset zero and contains a multiple of three vertices. The
first invalid position determines the coordinate error, checked in vertex order
and independently of clipping. A malformed or over-budget call leaves the retained
commands and triangle storage unchanged, including capacity. Admitted attempts
consume frame budget even when coordinate validation or allocation fails. Allocation
failure returns `NC_E_OUT_OF_MEMORY` and leaves prior commands and geometry intact.
The runtime supplies the atlas white pixel when executing the batch.

Integer `stroke_line`/`fill_polygon` and explicit fractional
`stroke_line_f32`/`fill_polygon_f32` share the checked fixed-point geometry path
described above. Line widths are nonnegative. Polygon filling requires a simple
boundary in order, with no self-intersection.

`let inner = painter.clipped(rect)?;` creates a borrowed painter value with a
narrower clip. Commands issued through `inner` intersect that clip with the real
widget clip; commands issued through the original painter keep the original clip.
There is no mutable clip stack, callback, or restoration operation. The copied
scope still expires after the widget paint call, including scopes or raw painter
interfaces retained by a component. Negative extents are rejected and empty clips
draw nothing. Coordinates remain content-local after clipping.

## Container topology and edge metadata

An independently implemented container exposes `IWidget` and `IContainerLayout`
on one COM object. It exposes exactly one layout family: adding `ILeafLayout`
to that object is rejected. Obtain a private `IChildrenEditor` from the widget's
host during construction, retain it in the container, and return its `IChildren`
view from `IContainerLayout::children`. That view's canonical identity must stay
unchanged for the container's lifetime. The runtime accepts only collections
issued by that exact host. One collection can belong to only one mounted
container. Arbitrary look-alike collection objects and shared collections are
rejected before attachment.

The view and editor deliberately have different COM identities over one actual
child sequence. Querying the view cannot recover edit authority. Expose concrete
editing methods that keep Linear tracks, Grid spans or application-specific edge
metadata synchronized; do not return the private editor to callers who are not
responsible for that metadata. Child references do not transfer tree ownership.
Widgets have one `ComBox` owner. Container insertion consumes it; application
fields keep cached `WeakComBox` projections. The container exclusively owns its
`IChildrenEditor`; retaining a view cannot preserve removed children. Dropping the
owner releases ordinary child and queue fields. `IWidget::close`, `Closed` widget
state, and `ChildEditResult` no longer exist.

`WidgetState` tracks `Unmounted | Mounted` only. A failed consuming insertion or
replacement destroys its candidate but leaves existing topology unchanged.
Indices, host identity, layout capabilities, collection ownership and prospective
cycles are checked before a claim commits. Reentrant topology edits during
attachment validation return `UI_E_BUSY`. Children cannot be detached for reuse.

A successful editor call returns `Ok(())`. Prepare fallible metadata work before
that call and publish the validated metadata after it. Destruction has no
recoverable status and cannot turn a committed replacement into an error:

```rust
let edge = validate_edge(edge)?;
self.editor.replace(index, child)?; // Consumes ComBox<IWidget>.
self.edges[index as usize] = edge;  // Publish matching validated metadata.
Ok(())
```

Owner removal rejects new calls before concrete destruction. An admitted child
can finish after its parent is destroyed; waiting could deadlock self-removal.
Use ordinary `Drop` for local cleanup. The full thread and ABI contract is in
[exclusive ownership](EXCLUSIVE_WIDGET_OWNERSHIP.md).

## Scoped container layout

`IContainerLayout::measure` and `place` receive an `ILayoutService` and a
`LayoutScope`. The service owns the active child sequence. It never stores a
borrowed runtime node, mutable tree reference, or pointer to the caller's stack.
The container receives indexed operations and copied geometry only. The provided
scope is valid for that synchronous call; retaining the COM service does not
extend the scope. Tokens never wrap or become valid again.

Measurement permits `child_count` and `measure_child` only. Placement also permits
exact child allocation, copied content-extent reads, responsive participation and
explicit reporting of a changed child placement dependency. Placement-only calls
during measurement return `UI_E_BUSY`. A valid zero constraint remains different
from an unbounded constraint. Preferred child sizes include each child's own
frame. The container resolves tracks and relationships before passing an exact
rectangle to `place_child`; the runtime does not reinterpret that policy.

`IContainerLayout::place` receives the finite content `Size`. The runtime
subtracts the frame insets and clamps each axis independently. An outer
allocation of `80 × 4` with insets left 4, top 3, right 2, and bottom 1
gives the provider a size of `74 × 0`.

Child positions passed to `ILayoutService::place_child`, descendant viewports,
event filtering, update, and paint share **content-local coordinates** with
`(0, 0)` at the inset origin. The runtime applies the frame inset to child
positions and the viewport. It applies any provider scroll translation to the
children while the viewport stays fixed.

An empty axis still allows placement. A disclosure can remain expanded and
assign a body at its ordinary indent even when the body has zero width or
height. Child participation changes and layout failures still take effect.
The runtime rejects negative dimensions. Widget update and paint state expose
the finite content dimensions and an empty clip when content has no area.

Nested child containers receive a fresh token. Their parent's token returns
`UI_E_EXPIRED_SCOPE` while the child token is active, then becomes valid again
when the child call returns. Direct reentry while a service method temporarily
owns its frame returns `UI_E_BUSY`. After the overall invocation ends, every
method rejects the old scope, including empty or otherwise harmless reads. All
success and failure paths restore the parent frame and authority.

Use the scoped service for child layout access. The separate `IChildren` view can
report its stable copied count while a layout owns the sequence, but `child(index)`
returns `UI_E_BUSY` then. A built-in algorithm validates the scoped count before
running, so an access error cannot be mistaken for an empty child sequence while
its edge metadata still contains entries.

Placement returns one `ContainerGeometry` with a logical content extent,
viewport, scroll translation, and overflow propagation policy. Both its logical
extent and `child_content_size` exclude the corresponding node's frame. When
folding child overflow into its parent, the runtime projects the logical extent
from the child's leading frame insets and includes the outer allocation. Logical
overflow may contribute even when the viewport is empty.

The runtime clips the viewport to the assigned content and publishes the result
after the call succeeds. Ordinary descendant paint, input and focus require a
positive effective viewport and allocation. Newly attached or dirty descendants
can still receive eventless update, and revoked focus or capture still receives its
targeted loss event. `HIDDEN` preserves ownership while gating ordinary update,
paint, input, focus, and descendant overflow. `DISABLED` preserves update and paint
while excluding input. Setter-change collection visits hidden owned descendants.

Managed scrollbars take their ordinary eligibility from their parent's
placement. An absent track is hidden. A visible zero-range track paints in the
disabled state, and a visible positive-range track can receive input in the
same update that places it. Requested widget flags still apply. The parent
owns managed lengths, so a direct `set_lengths` on a managed bar returns
`UI_E_POLICY`. A standalone scrollbar owns its range and eligibility.

Within the packaged runtime, ScrollArea, WindowScrollArea, TextArea, and RichTextArea
publish their managed ranges, applied translation, viewport, and retained
node allocations through the manager's enclosing layout result. A parent can
read a child's proposed extent through its active layout service. A scrolling observer
reads the most recent successful placement and any explicit scroll request.
A failed enclosing placement leaves the preceding range and viewport intact,
and the request remains available for the next attempt. An offset request
received after a candidate has been prepared remains pending without changing
that candidate's derived range. Disabling scrolling
still resets its public ranges and viewport synchronously. A separately
implemented layout service has authority over its own publication contract.
RichTextArea settles its rows, visual-column preference, and caret reveal
with its scroll placement. Plain TextArea wraps navigation and paint with the
same content width used for measurement, including nested frame insets. It
retains the wider allocation for horizontal scrolling.

Window rectangles, chrome, and menu viewports computed by layout share the
same enclosing result. An aborted geometry segment preserves the previous
menu gesture and any unconsumed request for a popup's initial focus.
Menu retry compares a selected row with its last placed bounds after a
metric change, so a previously visible row still receives its reveal.
When layout selects a required popup dismissal, the runtime settles the
checked geometry and the dismissal before proceeding to later surfaces.

Report every changed measurement or placement dependency through a truthful
update result or sticky setter marker. This includes shared scrolling offsets,
responsive participation policy, expanded/collapsed state, and layout inputs
changed indirectly by another object. `child_placement_changed` is for an
already active placement pass whose descendant depends on shared state despite
receiving the same rectangle; it does not replace the writer's responsibility to
request the initial layout. Independent plugins must honor these same ownership,
phase and invalidation rules.

The first failure from an admitted child operation settles the current layout
invocation before the enclosing provider's returned status or geometry. Further
admitted child work on that invocation reports the same failure before entering
a child. Scope, phase, and argument rejection before child execution keeps its
own status. A failed child measurement cannot become a cached zero preference. Failed
container measurement and placement retain invalidation and require a successful
retry before rendering. An implementation may have placed some children before
an error, but that partial pass is never a valid renderable frame. Restore owned
semantic state on all error paths and do not retain references obtained from
short local context wrappers after returning through COM.

## Composed controls and indirect invalidation

A composed control owns ordinary COM children. It shares explicit scalar data
only where two of those children need the same state. ScrollArea's viewport and
its real scrollbars share offset/range data; Disclosure's header and layout share
expansion data. TextArea's actual editor requests caret reveal through that same
scroll model. These models hold no parent widget, runtime, application, or installed COM
receiver reference. A child must not need to upgrade a weak parent handle to
perform an ordinary edit.

Composition does not reinstate the removed wrapper design. The registered outer
interface still owns its own runtime, topology, and outer behavior directly. Each child
is a separately targetable retained role with its own identity. Do not introduce a
generic core containing the outer class's algorithm, or duplicate a child's state
on the parent merely to make forwarding convenient.

The public capabilities preserve each composition's structural roles:

- The `ScrollArea` class permits replacing its one application content root and
  requires the shared `IScrolling` protocol. It does not expose `IContainer`
  methods that could remove the transform surface or either scrollbar.
- The `Disclosure` class returns its actual text header and actual Linear body.
  Edit body children through the returned Linear capability, and edit the label
  or header options through the returned text capability. The fixed header/body
  pair itself cannot be removed through a generic container interface.
- The `TextArea` class is the composed root. Its direct editing calls forward to
  one actual editor child. Querying this root for `IScrolling` returns the same
  outer identity; querying it for the `ScrollArea` class projection fails. There
  is no operation that replaces its fixed editor with
  arbitrary content. The child exposes `IMultilineEditor`, has its own ordinary
  widget identity, and is the composition's single keyboard Tab stop.

For example, a static client can edit actual child capabilities without mirroring
plugin state:

```rust
let mut section = ui.widgets().disclosure("Details", DisclosureStyle::Tree, false)?;
let mut body = section.body()?;
let editor_owner = ui.widgets().text_area_unobserved("first line\nsecond line", TextWrapping::Word, true)?;
let mut editor = editor_owner.handle();
body.insert(0, editor_owner, LinearEdge::new(LayoutTrack::Content))?;
section.header()?.set_text("Editable details")?;
section.set_expanded(true)?;
editor.set_cursor(0)?;
// Synchronize geometry and pending caret reveal before rendering.
ui.update(drawable_size)?;
```

`Changed | NoChange` from an ordinary update does not automatically detect changes
in shared models. In particular, clicking a disclosure header need not change the
header's own preferred size, and moving a text cursor need not change text size.
Nevertheless, expansion and caret reveal can change an ancestor's placement.
The writer of that shared model must retain a sticky notification, and the
owning layout widget must collect it through `take_change`. That notification
must survive skipped updates, collapsed ancestors, and intermediate render
preflight checks. The built-in models do this explicitly; independent plugins
must supply the same discipline for their own shared data.

A requested scroll offset may temporarily exceed the previous maximum. Placement
clamps it against freshly measured content. This lets `scroll_to_end` accompany a
content replacement without losing the new end to the old range. `ScrollInfo`
therefore distinguishes current requests from the last installed ranges and
viewport. Programmatic setters are silent: they do not fabricate user events.
Scrollbar thumb, inverse drag and centered-track mapping share the support
implementation across providers. Its content range uses wide integers independently
of finite screen tracks; products widen before division. Existing public node
scrollbar ranges retain their i32 domain and widen exactly at that helper boundary.

The standalone scrollbar offset setter clamps immediately to its installed range.
Disabling a scroll composite clears its requests and ranges and changes the
structural children's participation on the next placement.

TextArea normalizes CRLF and lone CR to LF. Cursor offsets count UTF-8 bytes and
clamp to the preceding Unicode scalar boundary. Word wrapping breaks at ASCII
spaces and preserves an oversized word as one span. Text replacement, including
a text-identical replacement, requests caret reveal; so does cursor positioning.
These setters conservatively invalidate geometry because reveal can move the
viewport even when text dimensions are unchanged. Font and wrapping changes also
reset the preferred visual column and request reveal. Visible ordinary updates
resolve those pending requests; hidden editors retain them until eligible again.
Widget/application writers must run update before rendering after these edits.

Destroying a composite releases its child owners. Retained header, body, editor
and bar observers report expiration; they cannot preserve or remount a subtree.
Observers never transfer topology authority.

## Combo and compact menus

Create a combo through `Ui::combo_box_with_queue(parent, items, selection, queue)`, not the ordinary
widget factory. The runtime needs the parent up front because it constructs one
private popup definition with a real structural owner at the same time as the
unmounted header. The caller then inserts the returned `ComboWidget` into that
window's retained tree. The popup capability, row presentation, and coordination
events are deliberately not exposed.

The control owns its display labels and represents the committed stable leaf ID with
the NCIDL-generated `ChoiceSelection`. `ChoiceSelection::None` is not leaf zero: it
renders the runtime-owned `Select…` fallback unless `set_placeholder` replaces it.
The facade consumes and returns that generated contract type directly instead of
declaring a parallel Rust selection record. The flat `combo_box` and `replace_items`
helpers assign IDs equal to item ordinals. `combo_menu` and `replace_menu` accept the
generated core `ChoiceMenuEntry` preorder model and shared UTF-8 text directly, allowing
arbitrary stable IDs and nested submenus without another handwritten public tree:

```rust,no_run
use neocogi_ui::{ChoiceMenuEntry, ChoiceSelection, MenuTextRange};

let text = "FruitAppleBanana";
let entries = [
    ChoiceMenuEntry::Submenu {
        label: MenuTextRange { first: 0, count: 5 },
        children: 2,
    },
    ChoiceMenuEntry::Choice {
        id: 100,
        label: MenuTextRange { first: 5, count: 5 },
    },
    ChoiceMenuEntry::Choice {
        id: 200,
        label: MenuTextRange { first: 10, count: 6 },
    },
];
let combo = ui.combo_menu_with_queue(window.as_com_ref(), text, &entries,
    ChoiceSelection::Selected(100), Some(queue.as_com_ref()))?;
```

Every submenu is followed immediately by its declared number of direct children;
nested descendants follow their owning child branch. Construction and replacement
atomically reject malformed counts, empty branches, invalid UTF-8 ranges, duplicate
leaf IDs, nesting beyond 32 branches, or an unknown selected ID. Programmatic edits
remain silent; `IChoiceChangedEvent::selection()` returns the captured `ChoiceSelection`
only after a pointer or keyboard choice commits. Display labels remain independently
available through `choice_label` and `display_text`; generic application data is
mapped from the committed stable ID.

Opening restores the retained submenu path containing the committed leaf and copies
that leaf into the transient keyboard candidate. The popup paints pointer hover,
then keyboard candidate, then committed selection: leaving the rows therefore
restores the keyboard/committed fallback. Arrows move only the candidate, Enter or a
row press commits, and Escape/outside dismissal preserves the prior selection.

Popup placement uses the header's complete outer border box rather than its inset
content rectangle. Core prefers below, flips above when that provides more usable
space, and fits within the owning surface's permitted clip. Width matches the
header when the frame permits it; narrow frames can shift or reduce that width.
Ordinary windows permit their popups across the drawable, while clipped child
owners inherit their ancestors' content clipping.

Every menu tree admits at most 64 entries and eight panel levels, counting its
root as level one. Branch headings and separators count toward the same total as
items; the root's diagnostic label is not an entry. The limit applies to command
bars, context menus, choice menus and Combo definitions, across all descendants.
The 65th entry or a ninth level returns `NC_E_OUT_OF_RANGE` before declaration,
model, selection or live forest mutation. Documents validate the same Combo limit.
Presentation row caps do not increase this fixed model limit.

Combo and IChoiceMenu expose `max_visible_items` and `set_max_visible_items`.
The default is ten complete direct rows per panel. The count must be positive;
zero fails without mutation, and a large count never allocates by the cap or
reduces the accepted model. Branches and disabled rows occupy space; descendants
count only in their own panel. Every nested choice panel inherits the same limit.
The core model owns this value; Combo forwards it without a second copy. A live
count edit silently reflows the installed hierarchy without rebuilding it or
changing selection. Replacement preserves the limit. Call `ui.update` to commit
semantic-model edits; the Combo wrapper also supplies normal sticky invalidation.

```rust,ignore
let combo = ui.combo_box_unobserved(window.as_com_ref(), &labels,
    ChoiceSelection::None)?;
combo.handle().set_max_visible_items(8)?;
// Insert combo through the parent's ordinary child collection, then update.
```

Available frame height can further reduce the visible count. Selection panels
normalize their rows to one measured text/artwork height and snap scrolling to
complete rows. Command/context menus keep measured variable row heights and
separators; their panels use available-height scrolling without an arbitrary
count cap. Menu bars retain horizontal heading layout. A scrollbar occupies its
own gutter, excluded from row text, artwork, hit testing and submenu attachment.
The complete row model remains owned by one compact surface; paint/hit traversal
selects a visible range from wide content coordinates before screen translation.
Cumulative positions and offsets use i64, shared ratio products use i128, and only
final visible rectangles narrow into the screen domain.

Placement prefers one body-font line of external vertical frame clearance. The
margin can shrink if necessary to keep one complete row usable; hard clipping
never relaxes. A physically tiny frame can show a clipped positive body, even
if it must overlap the trigger. A finite zero inherited clip stays empty and
cannot capture or activate a row. The global drawable still requires positive
dimensions under the existing runtime contract.

Wheel input over a menu is consumed at its limits and cannot activate a row or
scroll content behind it. Thumb capture remains with that menu until release or
cancellation, including outside its rectangle. Arrows, Home/End and PageUp/PageDown
move and reveal the transient candidate; reveal is requested by navigation/open,
not ordinary repaint, so it does not undo wheel scrolling. Scrolling alone does
not open a newly exposed branch. A parent scroll reanchors its child while the
trigger is fully visible, otherwise dismissing that child suffix. Physical
left/right flipping does not change logical submenu navigation.

The header and composition manager share one runtime-private typed state capability.
That allocation owns ordinary text, generated preorder entries, stable selection,
placeholder, revision, and lifecycle fields; every mutation has an exclusive
`&mut self` receiver. The manager associates it with a generic `PopupHandle`, while
the root forest receives only compact choice-menu values and ordinary relational
submenu edges. No generic Rust payload, `Any`, `Rc<RefCell<_>>` semantic model,
public popup handle, or mirrored menu tree crosses the boundary. Applications map
the committed stable ID back to their domain values.

Menus retain their compact representation: one surface owns direct row values,
with no synthetic widget tree per row. The runtime exposes `IMenus` alongside its
interface and window manager. A root `MenuBuilder` owns one native declaration;
child builders address append-only submenus inside it. Keep the root alive until
mounting. Dropping an unconsumed root expires its child builders and row sources.
Only root builders can be mounted, in their creating runtime, once. Failed owner,
shape or destination validation leaves the complete declaration usable.

```rust
let menus = ui.menus()?;
let bar = menus.create("")?;
let file = bar.submenu("File")?;
let menu_queue = app_queue.query::<neocogi_ui::events::IEventReceiverAbi>()?;
let open = file.item_with_queue("Open", Some(menu_queue.as_com_ref()))?;
open.set_shortcut_hint("Ctrl+O")?; // Presentation text, not a shortcut binding.
open.set_mark(MenuMark::Checked { checked: false })?;
file.separator()?;
file.submenu("Recent")?.item("Document")?;
menus.attach_bar(window.as_com_ref(), &bar)?;
// The actual compact rows now belong exclusively to the manager's forest.
open.set_label("Open file")?;
```

A bar's direct entries must be submenus. `attach_bar` installs one intrinsic bar
on a window; trying to attach another reports `UI_E_POLICY`. Dynamic bar
replacement is not exposed. For an ordinary standalone popup, build a root with
items/separators/submenus and call `menus.popup(window, &builder)`, then use the
returned `IPopup` capability's `show()` method for current-pointer placement or
`show_at(anchor)` for a retained requested rectangle. Its displayed allocation is
fitted to the permitted frame without overwriting that request. `show_anchored`
accepts a complete trigger box and a generated `PopupSide`; core chooses that side
or its opposite and fits the allocation. Default automatic axes measure content;
fixed axes retain the popup size last requested with `show_at`, independently of
the trigger's dimensions. Rectangle anchors are snapshots, not widget bindings;
resubmit one to reposition an open popup while preserving valid state. Resize and
clip changes refit from the original request without drift.

General widget popups receive a finite final body allocation. Applications choose
which content scrolls by composing an existing ScrollArea, allowing fixed search
boxes, headers and footers. Core never silently wraps arbitrary popup content in
an outer scroller. Its hide/close methods retain their ordinary transient-lifetime
behavior. Successful mounting consumes declarations;
subsequent builder appends report `UI_E_CLOSED`.

Menu item interfaces resolve the same native row before and after that transfer.
They expose label, enabled state, check/radio role, hint and validated font
selection. Retaining an item keeps its COM projection allocated without keeping
a menu surface alive. Closing its popup/window makes further edits report
`UI_E_CLOSED` and ends its activation source. Radio-group exclusivity, command
shortcuts and application actions remain application policy; presentation edits
are silent and do not implement those behaviors implicitly.

F10 and an unchorded Alt tap enter a window's bar; arrows navigate headings and
submenus, skipping disabled rows and separators. Enter/Space submits the selected
row and closes the active path, restoring ordinary application focus. A shown
standalone menu starts with no row selected: Down selects its first actionable
row before Enter. Submission emits the shared `IActivatedEvent` marker. The
envelope identifies the source independently of its editable display label.
All destinations preserve their consumer's emission-order FIFO.

## Native paths and standard file pickers

`NativePath` owns an immutable `INativePath` snapshot. Its `unit_count` counts
Unix bytes or Windows UTF-16 code units, excluding any trailing terminator.
The two copy methods validate their exact requested ranges before writing and
reject a mismatched encoding. Unix invalid UTF-8 and Windows unpaired surrogates
are preserved. Decoding a different platform encoding is an error. `display()`
is explicitly display-only UTF-8; two distinct native names may produce identical
replacement-character labels and must remain distinct selections.

The native picker is a UI-owned COM component containing actual COM buttons,
textboxes, list rows, Linear containers and scrolling composites. Its internal
private inbox owns child messages and its ordinary mutable model consumes them
through optional `IWidgetDispatcher::dispatch_next`. Its public `IFileDialog`, widget and layout
projections share one COM allocation and borrow gate; the root Linear value is
embedded directly. Dropping client handles leaves a mounted picker alive.
Removing its owner disconnects its private inbox after admitted calls return; it
does not post a new completion during destruction. A picker handle is weak. The
static facade depends only on contracts and COM support; Rust model state never
crosses the ABI.

Construct the component with its completion queue, then open it from an ordinary
application handler:

```rust
let completions = app_queue.query::<neocogi_ui::events::IEventReceiverAbi>()?;
let mut picker = ui.file_dialog_with_queue(window.as_com_ref(), Some(completions.as_com_ref()))?;
let mut request = FileDialogRequest::new(native_directory);
request.title = "Choose a document".to_owned();
picker.open(&request)?;
ui.update_with_events(drawable_size, owner.as_com_ref())?;
```

The common queue receives an owned `IFileAcceptedEvent` or `IFileCancelledEvent`.
The handler queries the accepted interface and calls `neocogi_com_sdk::path::decode`
on its `path()` result when it needs a host-native `PathBuf`. Cancellation is a
separate marker interface; display text is never reconstructed as a lookup key.
Acceptance is lexical: application code decides whether the path must exist or
have a particular type before using it. A selected row retains its exact native
path while the filename field displays a possibly lossy basename. A real user
filename edit clears that selection; a programmatic display update does not.
Leading and trailing spaces are filename content. An unedited lossy directory
field still denotes the committed native directory; a real path edit makes its
UTF-8 text authoritative for the next navigation request.

The picker validates the title and then the rectangle using the same admission
rules as ordinary windows. A rejected title or rectangle leaves the modal,
request, selection and queues intact and returns before either native path is
decoded. With a valid title, rectangle and decodable paths, the picker reports
`UI_E_BUSY` if a request is already active.

Once the request and full directory candidate are valid, opening the picker
checks modal eligibility and dismisses the active popup before publishing the
modal. If the popup receiver refuses `IPopupDismissedEvent`, the caller receives
its status. The popup stays dismissed and the hidden picker stays idle with its
prior listing, selection and presentation. Idle cancellation returns `false`.
Retrying on the same picker can publish the validated request normally.

The standard file picker and font chooser use `IModalWindows` on the supplied
runtime identity. A runtime that supports either constructor must expose that
projection along with `IWindowManager`.

Directory reads are synchronous and transactional. Every directory entry and
metadata lookup must succeed before either new column is published. Broken
symlinks and unreadable entries reject the whole candidate. A failed initial
open reports `UI_E_IO` (-1008), leaves the picker idle with its prior listing,
and exposes the OS error through `diagnostic()`. Failed navigation displays its
diagnostic while preserving the previous native directory, rows and selected
path. Successful navigation replaces only dynamic content; fixed controls and
scroll models remain, with offsets clamped against the new content on layout.
Browser targets have no native filesystem access; native directory operations
there report the platform's unsupported-operation error rather than presenting
a fabricated filesystem picker.

The private inbox preserves emission order across its child controls and participates
in descendant-first runtime passes. It shares the update's finite work budget with
application consumption. Navigation rebuilds rows inside the same mutable update
that handles the navigation message. Application
callbacks may open an already prepared picker through its ordinary interface;
the following layout establishes its modal scope before later queued input.
The picker maps its window's lifecycle output into its private queue. Use its
constructor-bound completion receiver for application outcomes. Its private
window receives the picker's sole lifecycle receiver during construction; no
operation can install another receiver later. The returned window remains
available for ordinary geometry, visibility and destruction operations.

Cancellation hides the reusable modal and completes one active request. Reopening
before a previously queued Hidden notification is delivered does not cancel the
new visible request. Hiding an active modal or its owner queues lifecycle cancellation; explicit picker close cancels before removing its owner. Destroying the window or
runtime disconnects the picker without synthesizing a cancellation event.

Each completion is already a committed request outcome in the consumer's inbox.
Dispatcher/runtime destruction or remapping cannot erase those outcomes.
An active request is abandoned during owner destruction; explicit cancellation
settles it while still alive. An already completed request is not completed again. Failed consumers consume the attempted outcome and preserve
unattempted successors. This is the same ownership rule as every other output;
there is no separate finished/terminal queue. No producer retains application state.

## Complete frames, images and application GPU work

`IRenderer::render` prepares and explicitly finishes one complete frame synchronously.
There is no cloneable COM frame or borrowed native render-pass object. UI records translated
semantic operations in painter order. Each nine-patch crosses into the retained GFX compositor
as one closed typed operation; GFX owns its source lookup, nine-cell expansion, visibility,
final clipping, and atlas batching alongside text and icon expansion. It then publishes the owned
`IRenderStream`. A retained stream/token expires
on success and failure, including indexed block queries.

UI atlas triangle recording requires each UV coordinate to be in `[0, 1]`. It reports
`NC_E_INVALID_ARG` before adding any part of an invalid batch, so the widget can record
a fallback in the same invocation. Direct GFX calls enforce the same sampling domain.
GFX validates foreign geometry before classifying its visibility. Triangles fully
inside the effective clip retain their vertices directly; triangles wholly outside
one clip edge are discarded. Other triangles use attribute-preserving polygon
clipping, including triangles whose vertices are all outside but enclose the clip.
Fully visible atlas/image rectangles keep their original UV endpoints; only partial
intersections interpolate them. These are private CPU paths with the same ordered
renderer stream and COM contracts.

Text resolves its operation/viewport intersection once for the whole run. UTF-8,
font and buffer validation still applies to invisible text; empty or zero-area
runs keep their existing no-geometry behavior. Solid geometry reuses the white
tile cached when the current immutable resource revision was installed.

A stream contains only ordered weak observers of sealed generic graphics blocks.
GFX owns the UI shader, `RenderVertex` layout, tessellation, atlas selection and
image sampling. It encodes explicit vertex bytes and bindings using the same resource
and command vocabulary as client widgets. The renderer receives no UI vertices,
batch tags, implicit atlas or application-specific draw objects. GFX limits its CPU
output to 16M vertices and 1M UI batches; the renderer independently limits a complete
frame to 1M blocks and validates the envelope and each immutable root.

The backend detaches its complete mutable state before calling a foreign stream.
Native rendering, uploads and resource creation reject overlapping preparation or
execution with `UI_E_BUSY`. All block authentication and foreign access finish before
native target acquisition. A final pass checks every domain gate, because a later
foreign callback can close an earlier domain. Preparation failure releases all partial
snapshots and allows retry. Explicit finish reports execution failure and suppresses
failed-frame presentation. Immediate GL work may already have executed: abandonment
is not GPU rollback, and native device/surface loss may require a replacement renderer.

Create immutable images through the chosen renderer's `ITextureFactory`. Uploads
must have offset zero and exactly width*height*4 RGBA bytes, with positive dimensions
satisfying the common image validation/allocation policy. Publication follows a
successful upload. `ITexture::size` reports immutable source dimensions; a painter's
destination rectangle changes scaling without changing that image. No public native
texture ID is accepted across COM.

`Painter::texture` draws the complete source. `texture_region` accepts an explicit
normalized `TextureRegion`: finite, ordered edges in `[0, 1]`. Destination clipping
interpolates within that source region. Built-in paint forwarding preserves ordered
atlas/image boundaries and cropped source coordinates through the same executor;
it releases queued image references on forwarding errors and after completed
frames. Native captures retain the shared immutable image allocation through completion.

Resources belong to one native window/renderer instance, even when two instances
use the same GPU API. The native plugin authenticates canonical COM identity against
its own weak registry; a matching ABI or a claimed numeric owner does not prove
membership. Foreign images, factories and graphics blocks fail device authentication.
The UI's frame API returns `RenderError` with the original operation status and
owned preparation or native-driver detail. Its COM `render_result` method returns
an `IRenderOutcome` for this invocation. Error text survives later operations and
device destruction; callers never query a shared renderer diagnostic.

An image keeps its native allocation and physical device/context alive after the
public window is released, without retaining the driver facade or input routes.
Prepared and submitted draws retain actual native images until their completion
requirements are satisfied. Final COM release removes registry authentication
before the address can be reused. Final native backing release sends an owned
retirement packet; frame/pre-admission/explicit maintenance and shutdown drain it
after actual completion owners release. Idle release waits for maintenance. If
the receiver is already gone, the failed send returns that same owned packet for
safe cleanup with its physical lifetime guard. GL cleanup selects the owning
context. Destruction adds no draw or presentation; driver maintenance may flush
and fence already-issued immediate work. Packets and physical cores retain no
driver/domain/source-version/sender back-edge. Plugins remain loaded for the
process lifetime; hot unloading is unsupported.

The trusted host creates a resource group through `IRenderResourceGroupFactory::create_client`.
It keeps the exclusive controller and delegates only `domain.resources()` to widgets.
Factories and GPU resources have separate COM identities from the native window,
renderer and host controls. Cloning a factory shares the domain and its budgets.
Controller close/drop gates subsequent creation and recording without invalidating
already admitted native work.

GPU resources use exclusive `ComBox` owners and weak renderer observations. Public
owner expiry prevents a later draw from capturing that resource; earlier draws retain
private immutable versions through execution/completion. A weak lifetime check is
neither a callback nor a GPU completion signal. Pipelines retain their shader artifacts
independently of public shader owners.

Create static buffers with complete encoded initial data. Dynamic buffers preserve
unselected bytes; streamed buffers reserve three replacement slots and clear
unwritten bytes on each upload. Retain these public owners across frames and use
synchronous `upload` calls before recording their consuming draws. A pinned slot
cannot be overwritten: Busy leaves its published contents unchanged and must not
trigger unbounded fallback allocation. Native maintenance retires completed owners.
Uniform bindings select a Uniform-role buffer, a 256-byte-aligned offset and the
exact reflected block length. Ordinary image capabilities remain immutable;
Texture-role GPU buffers use tightly packed row-major RGBA bytes.

Native completion, abandonment and maintenance follow the canonical
[GPU lifecycle contract](https://github.com/NeoCogi/neocogi-platform/blob/master/docs/contracts/GPU_RENDERING.md#immutable-native-preparation-data-and-identity).
Public owner expiry alone never establishes that the driver has finished using
an allocation. Maintenance may fence or flush work already issued, including on
frame destruction; it adds neither a draw nor presentation.

`Painter::begin_render_view(resources)` uses the intersection of the painter's scope
and the committed visible client. A nonempty intersection reserves an exact painter-order
position and returns `Ok(Some(view))`. `RenderViewInfo.root` reports that intersection
in widget-content coordinates. The initial viewport and clip start at zero in view-local
coordinates and have the narrowed extent. Nested viewports and clips use the Platform's
view-local rules. Reset restores the narrowed initial viewport and clip.
The raw COM call reports `UI_E_EMPTY_PAINT_SCOPE` for a valid empty intersection.
The Rust painter returns `Ok(None)` and reserves no position or session for that request.
Starting another view or requesting an empty view first harvests any previous view.

Bind pipelines, explicit byte streams, sampled textures and persistent uniform buffer
ranges, then issue primitive draws and call `finish`. Explicit cancellation of healthy
recording contributes nothing. Client Drop preserves unfinished or rejected state.
Unfinished or rejected work fails the paint invocation, including after a later empty
request. Paint return permanently revokes retained facades.

Vertex/index buffers and uniforms use explicitly encoded bytes with declared layouts.
The renderer defines no mesh vertex, material or camera model. Suzanne's matrices and
lighting belong to the [example](../../examples/full/src/mesh.rs); the
[smoke widget](../../examples/smoke/src/gpu.rs) uses a separate programmable pipeline.
Graphics resource changes affect paint; measurement or routing changes still require
conservative invalidation and the ordinary widget update contract.

[GPU_RENDERING.md](https://github.com/NeoCogi/neocogi-platform/blob/master/docs/contracts/GPU_RENDERING.md) specifies the shader profile, typed source helpers,
version capture, resource/work quotas and native admission boundary. No COM graphics
method lends an active GL context, Vulkan command buffer, WGPU encoder or render pass.

## Platform input and native composition

`UiRuntime: IInputSink` exposes the same ordered input queue through inherited
calls or a separately retained input projection. Cache that projection once in
the host loop. `IPlatformWindow::poll(destination)` borrows it only for the
synchronous call; the platform never owns an application input destination.
An application interceptor can implement `IInputSink` as a concrete COM class,
retain the runtime input projection and forward accepted events explicitly.

Drain `PollStatus::Event` until `IDLE`; `CLOSE` requests host shutdown. A failed
input delivery consumes the attempted event and preserves later queued events.
Do not replay the failed event automatically: a destination may have committed
part of its work before returning an error. Recursive polling of the same window
returns `UI_E_BUSY`, including during delivery. Native queues are per-window;
process quit is broadcast. Consecutive pointer motion may be coalesced within one
window's queue, but a button/key/text transition always separates motion runs.

After draining, read `size()`, call `update`/`update_with_events`, synchronize
`text_input(ui.text_input_area()?)`, and render. A changed physical size triggers
measurement through the ordinary update contract. Skip rendering zero-sized
or minimized drawables. Pointer positions and IME rectangles use physical
pixels, including captured positions outside the drawable; the platform converts
logical SDL or CSS coordinates at its own boundary.

The demo host runs its application `frame()` callback after platform polling and
before one `update_with_events()` call. Frame edits, input handlers, nested
component messages and their resulting layout changes settle before rendering.
Work that a handler defers to `frame()`, such as installing a prepared theme,
runs on the following frame. Nested event delivery itself completes within the
current update; nesting does not add a frame of delay per level.

`text_input_area()` reports only committed editable focus. Pending input,
geometry edits and removed focus must not expose stale rectangles. It is a
placement hint, not editor content or an editable text buffer. Synchronize it
after successful updates. Repeated activation preserves an in-progress native
composition. SDL's process-wide IME is controlled only by the focused native
window, so synchronizing an unfocused window cannot disable another's editor.

Focus and popup anchor requests distinguish an unavailable tree from a missing
or ineligible widget. A required child checkout can fail with `UI_E_BUSY` or
`UI_E_CLOSED`. An unavailable editable rectangle likewise returns the checkout
status, while a successful lookup can return `TextInputArea::None`.

An admitted window or popup edit can commit its visibility or lifetime before
surviving widget focus can be validated. A failed checkout returns its status
without forgetting the surviving surface's focus hint. The runtime validates
that hint before resuming ordinary input. A selected dismissal is still
attempted after an admitted hide even if focus validation fails first.

`KeyStroke` carries a complete modifier snapshot and a `KeyAction`: presses
carry their repeat flag, and releases carry no repeat payload. `KeyCode::Character`
contains a validated Unicode scalar; `KeyCode::Function` contains 1 through 24. They never synthesize committed text. SDL TextInput and the DOM text
commit are authoritative, including complete Unicode strings; composition
previews remain platform-owned. Widget/app authors must not insert key scalars
again on the text path. Focus/capture cancellation is queued in input order and
resets held state. Fractional wheel motion is accumulated in physical pixels;
focus cancellation discards the previous gesture's remainder.


## Rejected exclusive arguments

An owning parameter has an ownership-bearing error, generated by IDL and checked
by the typed IDL backend. Do not replace it with `NcStatus` in a forwarding method:

```rust,ignore
fn insert(&mut self, child: ComBox<IWidgetAbi>)
    -> Result<(), (NcStatus, ComBox<IWidgetAbi>)> {
    if let Err(status) = self.validate_destination() {
        return Err((status, child));
    }
    self.editor.insert(0, child)
}
```

Finish fallible preparation before accepting a child. A method returning an error
must return that same untouched owner; it must not destroy or replace it. This
also lets an application retry a rejected widget without rebuilding it:

```rust,ignore
match row.insert(0, button, edge) {
    Ok(()) => {},
    Err((status, button)) => {
        report(status);
        // The call has finished. The application chooses retry or destruction.
        drop(button);
    },
}
```

Generated COM adapters reserve their conversion scratch before calling a method
that can accept an owner. Such methods require a finite maximum cost for copied
results and converted writable buffers; the maximum must fit before dispatch.
Your implementation still prepares its own fallible work before committing.
Completion does not allocate replacement buffers, and all converted outputs are
validated before any is published. Direct numeric buffers remain in-place.
[Prepared output completion](https://github.com/NeoCogi/neocogi-com/blob/v0.4.0/docs/contracts/COM_OUTPUT_COMPLETION.md) explains the IDL/Rust
contract, its conservative enum limit, and failure-injection tests.

Fresh private builders may deliberately discard returned candidates after a
failed ABI call, provided those candidates cannot own an active receiver. There
is no implicit tuple-to-status conversion that would hide that decision. See
[ABI v3](https://github.com/NeoCogi/neocogi-com/blob/v0.4.0/docs/abi-v3.md) for wire slots, forwarding, multiple inputs
and the requirement to return valid output after accepting ownership.

For construction code that deliberately abandons failed candidates, convert to
`ComBox<IWidgetAbi>` before the shared insertion/window-building body. Borrow the
parent's existing generated client view for both owning and weak facade storage.
The full demo and shared layout samples use `neocogi_ui_samples::append` this way.
There is no reason to query a rejected owner back to Button, Linear, or another
concrete interface merely to destroy it. Keep the typed facade operation when the
caller needs the original typed owner for retry, and keep ownership-bearing errors
through every forwarding provider.

## Copied output getters

An IDL `&mut [T]` or `&mut Slice<T>` produces fresh values; it is not a mutable
input. Providers implement `NcOutputWriter<'_, T>`, write using `push` or
`extend_from_slice`, and never read destination contents. Generated callers pass
`NcOutputBuffer<T>::output(offset, capacity)` and read its published `as_slice()`
after success. Short results expose only their initialized prefix. A true
transformation takes a distinct `&[T]` input and output argument. See
[the complete contract](https://github.com/NeoCogi/neocogi-com/blob/v0.4.0/docs/contracts/COM_OUTPUT_BUFFERS.md) for forwarding, allocation-free
identity storage, failure semantics, wire validation, and ABI v3.

Private content created by `WidgetFactory::dispatching_leaf` receives a borrowed
`LeafDispatchContext` in `DispatchingLeafContent::dispatch_next`. After committing
any preferred-size input, call `context.geometry_changed()` before a later fallible
operation or return. This updates the inline wrapper's sticky marker and notifies
its host in one operation. A later `LeafContent::update` result is too late to
repair hit testing for the next already queued input. Failed helper callbacks
also retain conservative invalidation; passive leaves advertise no dispatcher.


## Responsive ScrollArea content

Leaf/container measurements may respond to offered width and need not be monotone.
ScrollArea starts with retained scrollbar presence to reuse the ordinary exact-key
measurement cache. It follows the four possible presence states to a fixed point,
or commits the union of every state in the actual repeated cycle. Cycle resolution
is terminal: extra bars can remain for responsive content without a fixed point.
A transient prefix does not add axes to that union. At most four distinct masks
are probed; candidate measurements never place children. Final chosen geometry
still passes through normal runtime placement/cache rules exactly once, with
clamped ranges/offsets. An unchanged retained fast path may skip foreign placement
callbacks. Failed measurements propagate normally and leave layout retryable.

### Pre-release declaration baseline

COM/IDL 0.4.0 derives compatibility from declaration structure; declaration-version
attributes are deprecated and ignored. Workspace-authored declarations omit them.
Rebuild all generated providers and consumers together when a declaration changes.
The SDK-derived structural fingerprint distinguishes incompatible contracts.
Package versions and persistent file schema revisions remain separate contracts.
