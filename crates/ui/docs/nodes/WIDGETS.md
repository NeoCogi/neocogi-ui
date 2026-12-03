# Built-in widgets and containers

The concrete Rust classes, factory, and standard file picker live in `crates/ui` and
deploy through `neocogi.ui`. Core retains only shared node contracts and the
engine that mounts their COM capabilities; it contains no built-in implementation catalog.

Applications use `neocogi_ui::Ui::widgets()` to construct independent COM objects.
Factories return `OwnedWidget<C>`; a thin `Widget<C>` client holds a cached weak projection, with no copied semantic
state or native widget wrapper. Each callable widget class requires `IWidget` and
the one applicable shared layout protocol. The class's concrete Rust allocation
supplies common options, lifecycle, update, measurement, painting, editing, and
optional event families.

Controls that require a structural owner at construction use their dedicated `Ui`
method. In particular, `Ui::combo_box_with_queue` creates a header together with its private
selection-menu popup after receiving the popup's owning window.

## Construction and ownership

```rust,no_run
use neocogi_ui::{CrossSize, FlowDirection, IWindowAbi,
    LayoutTrack, LinearEdge, Rect, Ui};
use neocogi_com_sdk::{ComPtr, ComRef, NcStatus};
fn install(ui: &Ui, queue: ComRef<'_, neocogi_ui::events::IEventReceiverAbi>) -> Result<ComPtr<IWindowAbi>, NcStatus> {
    let checkbox = ui.widgets().checkbox_with_queue("Enable preview", false, Some(queue))?;
    let mut column = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch)?;
    column.insert(0, checkbox, LinearEdge::new(LayoutTrack::Content)).map_err(|(status, _candidate)| status)?;
    ui.window("Settings", Rect { x: 40, y: 40, width: 260, height: 120 }, column).map_err(|(status, _candidate)| status)
}
```

Successful attachment consumes the exclusive widget owner. Rejection returns
`(status, original_owner)` for retry. These fresh-construction examples explicitly
discard a returned candidate when abandoning construction; forwarding providers
must instead return it to their caller. Attachment never returns a mounted child. Capture `owner.handle()` first
when a form needs later editing access. Nodes cannot be reparented or mounted
twice. Removing an owner rejects new calls and destroys the subtree once any
already admitted call returns. Retained weak handles report `NC_E_DROPPED`; they
cannot preserve live resources. Generic widget close no longer exists.

## Controls and standard events

| Client | Purpose | Event interface |
| --- | --- | --- |
| `Button` | Text/image action | `IActivatedEvent` |
| `Checkbox` | Boolean choice | `ICheckboxChangedEvent` |
| `Combo` | Optional selection and runtime-owned choice popup | `IChoiceChangedEvent` |
| `ListBox` | Activatable label/image | `IActivatedEvent` |
| `ListItem` | Activatable text/icon row | `IActivatedEvent` |
| `Slider`, `Number` | Numeric controls | `INumericChangedEvent` |
| `Textbox`, `TextArea` | UTF-8 editors | `ITextChangedEvent`, `ITextSubmittedEvent` |
| `IRichTextArea` | UTF-8 editor with inline formatting | `IRichTextChangedEvent` |
| `Scrollbar` | Horizontal/vertical range | `IScrollbarChangedEvent` |
| `TextBlock` | Read-only text with explicit wrapping | None |
| `ColorSwatch` | Color preview and optional label | None |

Each emitting class owns one event port initialized from its factory's
`EventBinding` argument. The receiver is fixed before publication;
there is no later attachment operation.
`ui_event_sources!` lists the immutable interfaces a class emits.
Use `*_unobserved` constructors when no events are needed.
Events own the value captured at the interaction. Ordinary programmatic setters
remain silent. The [events guide](../runtime/EVENTS.md) describes delivery; exact interfaces and
shared capabilities are documented in `neocogi-ui`, concrete
classes in `neocogi-ui`, and clients in the facade's API reference.

Combo boxes retain a selection-menu hierarchy but no generic application payload.
`Ui::combo_box_with_queue(parent, items, ChoiceSelection::None, queue)` is the flat convenience: it
assigns each label an ID equal to its ordinal, displays the `Select…` fallback, and
allows `set_placeholder` to replace that fallback. `Ui::combo_menu_with_queue` instead consumes
the NCIDL-generated core `ChoiceMenuEntry` preorder sequence and `MenuTextRange` values,
so submenus and stable application-defined leaf IDs cross COM without a handwritten
parallel structure. Every branch declares its direct-child count; invalid UTF-8
ranges, empty or malformed branches, duplicate IDs, excessive nesting, and unknown
selected IDs reject the complete candidate atomically. `selection()` and changed
events return that same generated `ChoiceSelection`. Domain data remains in the
application and is mapped from the committed stable ID rather than reconstructed
from a display string. File-dialog rows likewise retain exact native paths
independently of lossy UTF-8 display labels.

## Containers and child edits

| Client | Geometry policy |
| --- | --- |
| `Linear` | Row/column direction with content, fixed or weighted tracks |
| `Grid` | Explicit rows, columns and spans |
| `SplitView` | Two panes separated by a draggable, keyboard-adjustable divider |
| `Disclosure` | Actual header/body widgets with expansion-controlled participation |
| `ScrollArea` | A single replaceable content root with composed scrollbars |
| `TextArea` | An actual editor with scrolling; its editor role cannot be replaced |
| `IRichTextArea` | One editable container with two fixed scrollbar children |

Each container exclusively owns its child editor and actual child owners.
Concrete edge metadata lives with its layout policy. A topology operation returns
`Result<(), (NcStatus, Owner)>` for insertion/replacement. Failure preserves
existing topology and returns the unchanged candidate;
success publishes matching metadata and drops removed owners. Destruction has no
recoverable status, and there is no `finish()` or separate cleanup outcome.

`SplitView` owns both panes and the divider's geometry and gesture state in one
concrete container. Its implementation belongs to nodes; core supplies the existing
`IWidget`/`IContainerLayout`, child ownership, capture, focus, and clipping protocols.
There is no split-specific core routing or editor-side drag callback.

```rust,no_run
use neocogi_ui::{SplitAxis, SplitOptions, OwnedWidget, SplitViewAbi, Ui};
use neocogi_com_sdk::NcStatus;
fn split(ui: &Ui) -> Result<OwnedWidget<SplitViewAbi>, NcStatus> {
    let mut split = ui.widgets().split_view_unobserved(SplitOptions {
        axis: SplitAxis::Horizontal, // Left/right panes and a vertical handle.
        position: 320, minimum_first: 200, minimum_second: 240, handle_width: 8,
    })?;
    split.insert(0, ui.widgets().textbox_unobserved("Inspector")?).map_err(|(status, _candidate)| status)?;
    split.insert(1, ui.widgets().textbox_unobserved("Preview")?).map_err(|(status, _candidate)| status)?;
    Ok(split)
}
```

Zero panes leave an empty container; one pane fills it; two enable the divider.
Inserting a third pane rejects and returns the unchanged candidate. Replace/remove
drop the affected owner through the ordinary topology transaction.
`SplitAxis::Vertical` places the first pane above the second. Positions and minima
are pixels along the movement axis. The requested position survives temporary
allocation clamping; when both minima cannot fit, they compress proportionally.
The handle uses normal button appearance with a small grip, and `handle_width`
controls its visible and interactive thickness. Tab focuses it; the corresponding
arrow keys move it by eight pixels. Capture loss cancels dragging. `ISplitChangedEvent`
reports user changes only; `set_settings()` and window resizing are silent.

The structural children of a composed control are real, distinct COM objects, not
second representations of the parent. For example, `TextArea` is the scrolling
root and owns one `TextEditor` content child; the child alone owns the text buffer,
cursor, font, and text-event sources. `ScrollArea` similarly owns a transform
surface and two actual scrollbar children. `ScrollArea` and `TextArea` retain independent widget
frames and control padding in every location, including as a window root.

Use `WindowScrollArea` for a window's scrolling content. It inherits the ordinary content and
scrolling capabilities and reuses the same topology builder, scalar model, bar resolver, real
scrollbars, and wheel/reveal behavior. It owns its skin-selected viewport margins, frame policy,
corner reservation, and corner presentation. There is no embedded second ScrollArea widget.
The skin's `window_scroll_layout` chooses independent framing or integration for this component
in every theme; applications choose its semantic role once and never switch widget classes by theme.

`IWindowContentLayout` is the explicit boundary between the window and its specialized content.
Before measurement the window supplies padding intent and actual resize availability; the component
returns padding ownership and geometry invalidation. The window then uses normal node policy and
layout. Generic nodes and `ILayoutService` carry no window-specific state. During painting the
component chooses corner layers from its actual committed scrollbar visibility and current window
activation/availability. The window owns the shared corner rectangle, skin-art recording, and resize
gestures. Inactive Mac windows with bars show a flat corner; those without bars keep the ordinary frame.

Only direct window/dialog attachment is legal for WindowScrollArea. Containers and popups reject it
with `UI_E_POLICY` before consuming the candidate, preserving the same unmounted owner for retry.
Nested scroll areas remain ordinary ScrollArea widgets. Window options and requested widget flags
remain authoritative; `NO_PADDING` removes the content margin without rewriting either object.
Small typed state capabilities are shared only where
distinct roles must coordinate. A combo header and its compact choice-menu popup use one
runtime-private state allocation for shared UTF-8 text, generated preorder entries, optional stable
selection, and an explicit popup state machine. Its fields are ordinary values mutated through
exclusive interface receivers; pointer hover and keyboard candidate state remain solely in the
shared menu surfaces. The composition manager above `WindowManager` owns the association with a
generic popup handle. The surface forest contains menu values and popup ownership, never a second
combo widget, parent backpointer, or type-erased payload.

## Color picker

`WidgetFactory::color_picker` constructs a normal container with the saturation
and value square, hue and opacity strips, and an editable hex field. It uses
straight sRGB RGBA with red in the least significant byte. Hex accepts six
RGB digits or eight RGBA digits and an optional `#`. Six digits mean opaque.
Tab moves between the controls. Arrow keys adjust the focussed track and Shift
multiplies the step by ten.

Read `ColorPickerValue` on Apply. `InvalidHex` leaves the preview at the last
valid color until the user enters valid hex or uses a visual control.
`set_rgba` is silent and resets the hex draft even when the color is unchanged.
An observed picker sends `IColorChangedEvent` only for changed user RGBA bytes.
The enclosing application owns popup placement, Apply, Cancel and reset.

## Rich text editor

Construct the editor with `WidgetFactory::rich_text_area` and an ordered list of
`TextStyleSpan` records. Each record ends at an exclusive UTF-8 byte offset.
Its start comes from the preceding span or byte zero. Cover all bytes,
including LF, with scalar-aligned spans. Supply empty spans for empty text.
Pass an empty paragraph alignment list for all left, or one `ParagraphAlignment`
per LF-delimited paragraph including the final paragraph.
The editor accepts up to 256 KiB of text and 4,096 input style spans.
Construction and whole-document replacement require LF-normalized text so
caller-supplied offsets keep their meaning.

Each style specifies a theme role or a custom font registered in the same
editor, a foreground color, an optional inline background, and underline.
Use `IRichTextArea::apply_custom_font` to register a glyph sheet and apply it
as one edit. See [Fonts and typography](../runtime/TYPOGRAPHY.md) for the sheet
requirements and editor-local key lifetime. `TextBackground::None` exposes the themed
editor surface. An RGBA background colors visible character and space cells.
Inline backgrounds leave the text's original foreground intact. Temporary
selection exchanges the displayed foreground and background within each styled
span, including its underline. Translucent colors are composited against the
editor backdrop before the exchange. Image-backed theme fills use a
representative center sample. The selection never changes stored colors.
Themes can supply a selection appearance for spans that use the editor's
default colors. Windows 3.11 and Windows 95 use their blue fill and white ink.
Use `TextStyleChange` to apply one attribute to a selection or to
the text subsequently typed at a collapsed caret. The editor preserves
selection across focus moves so a toolbar can format it. A retained
`IRichTextSnapshot` captures text, style spans, paragraph alignment, and selection
together. Read each record count before allocating its exact-size output buffer.
`set_paragraph_alignment` applies Left, Center, or Right to the caret paragraph or
every paragraph containing a selected byte. An explicit LF belongs to the
preceding paragraph. Each wrapped row uses the final text viewport width.
Insertions inherit the starting paragraph's alignment. Joining paragraphs also
uses that paragraph's alignment.
Input-produced document changes post `IRichTextChangedEvent` under the
editor's public identity. Direct formatting and replacement calls are silent.

The widget owns its editor state and handles keyboard, committed IME text,
and plain-text clipboard input. The private Rust editing module stores
the before and after fragments of each edit. Undo and redo restore text,
styles, paragraph alignment, and the directed selection. Use `undo()` and
`redo()` on `IRichTextArea` for direct commands. They return false at the
ends of history and are silent. Combined history holds up to 64 edits and
1 MiB of fragment data. Snapshots share the three document buffers
independently. An edit copies a shared buffer before changing it.
Scrolling can be disabled independently of editing.
The full demo opens a separate **Rich Text** document window. Its icon toolbar
starts with Undo and Redo, followed by a separator, the font, foreground, and
underline controls, and another separator before the paragraph alignment group.
Text Color and Text Highlight Color show their next picker seed as a thin
stripe. Both use the shared palette popup. Apply commits the selected color once
and returns input to the editor. Reset restores themed foreground or clears the
highlight. The toolbar stays at the top as the editor resizes.
**Grid → Show Rich Text** reopens the same document after closing the window.

Hover over an icon or move focus to it with Tab to see its tooltip after
500 ms. Escape dismisses it. The tooltip follows the selected theme and
passes pointer input through to the document window.

To add optional help to a Button, query its `ITooltip` interface and call
`set_tooltip_text` with a borrowed `INcString`. The Button retains a
reference. Set an empty string to clear the help. The runtime reads and lays
out plain text when a tooltip is ready to show.

## Standard font chooser

`Ui::font_dialog` binds the opt-in `font-dialog` service to the caller's node
factory, parent window, rich editor, and texture factory. The rich editor must
be mounted in that window's content tree, including through nested containers.
The controller observes the editor, runtime, and node factory weakly. Keep the
runtime and factory alive to open the chooser or refresh its theme. Register
the packaged fallback faces while idle before calling `open`. The controller
owns those bytes, discovers installed outline fonts on Linux, and resolves the
exact face and point size. Apply uses the bytes behind a matching ready preview.
Early confirmation resolves the selected face once on the worker.

Call `before_update` after installing a new theme and before routing input.
Call `settle` when the application dispatcher would otherwise be idle. Each
call consumes at most one private event or completes pending scroll, editing,
or dismissal work. Call `after_update` after layout on the renderer owner to
schedule or publish the latest preview or chosen glyph sheet. The worker owns
its CPU data. Texture creation and the undoable Writer command happen on the
controller's thread. Cancellation discards pending work and restores editor
focus after the modal closes. Dropping the controller during traversal schedules
removal of its modal and owned popups at the next safe update boundary. The
runtime completes that removal before routing later input, and the modal's
private queue remains connected through removal.

## Geometry and external state

Setters retain a sticky geometry change when measurement or placement inputs change.
`update` returns CHANGED for the same reason; painting-only changes and event emission
alone may return NO_CHANGE. Returning NO_CHANGE cannot erase a prior setter's marker.
Resize constraints, topology and installed asset revisions invalidate independently.
Call `ui.update` or `ui.update_with_events` after edits and before rendering.

Widgets skipped by hidden/clipped-tree update policy cannot report an unseen external
change. Authors must synchronize such data through an authorized setter, arrange a
later truthful update, and schedule any needed frame explicitly. Painting must not
mutate semantic state or emit coordination events. The full obligations are in
[COM_AUTHORS.md](../../../../docs/contracts/COM_AUTHORS.md#update-measurement-and-external-state).

## Custom widgets and containers

A local leaf can implement the static `LeafContent` trait and call
`ui.widgets().leaf(content, options)`. Its concrete content remains inline in one
COM object; the helper shares common lifecycle and bounded paint/input validation.
A widget with custom editing interfaces implements those declared COM interfaces
and composes `WidgetState` directly. The common `IWidget` contract exposes
`replace_flags`, `set_flags`, and `clear_flags` over current requested
`WidgetOptions`; delegate them to that shared state. Effective `properties()`
may add transient behavior flags and must not be copied back as requested flags.

The [independent extension](../../../../examples/ui-extension) demonstrates a real
constructible `Counter: IWidget + ILeafLayout`, standard activation events, and an
`IInset: IContainer` using `IChildrenEditor` and bounded `ILayoutService` calls.
The host activates the extension factory and calls its typed `counter` method
with an `IWidgetHost` constructor argument. Neither widget imports the UI implementation,
native atlas IDs, tree borrows, GPU contexts or backend callbacks.
Custom drawing uses the painter's solid geometry/image methods or a scoped generic
GPU view. Clients own their encoded streams, shaders and pipeline descriptions;
[GPU rendering](https://github.com/NeoCogi/neocogi-platform/blob/master/docs/contracts/GPU_RENDERING.md) defines the bounds and lifetime rules.

External controls use the same constructor contract: one
`EventBinding`, with emitted interfaces advertised through `ui_event_sources!`.
The application creates the common receiver before calling the custom factory;
producers retain that receiver and a weak public origin. No inherited interface adds another port.
Dispatch consumes local messages and never consults a class registry.

## Native text input and cancellation

Committed text travels separately from logical key strokes. After updating, the host
projects `ui.text_input_area()` to the platform's IME/composition area. Focus loss
cancels active pointer/key interactions; platform integrations own composition and
clipboard delivery. These responsibilities, physical scaling and browser limitations
are documented in [COM_AUTHORS.md](../../../../docs/contracts/COM_AUTHORS.md) and
[WEB.md](../../../../docs/guides/WEB.md).

Built-in container algorithms use `Result` for measurement and placement, including
all indexed child operations. A failed child operation stops the algorithm and
returns its original status through `IContainerLayout`; it never supplies a zero
preference as a substitute. Parent geometry is published only on success. Child
placements completed before a failure are derived state and are recomputed on a
subsequent layout attempt. Track measurement remains allocation-free, while grid
and linear placement retain their reusable buffers across attempts.
