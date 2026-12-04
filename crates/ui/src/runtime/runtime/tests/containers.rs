//! Independent container policy exercises the same boundary available to a separate plugin.
use super::*;
mod grid;
use neocogi_com_sdk::NC_E_OUT_OF_RANGE;
use neocogi_ui::com::widget::WidgetState;

/// Disclosure placement must remain finite even when its structural header consumes the panel.
#[test]
fn disclosure_tiny_allocations_survive_initial_layout_resize_and_keyboard_expansion() {
    for style in [DisclosureStyle::Header, DisclosureStyle::Tree] {
        for populated in [false, true] {
            for initially_expanded in [false, true] {
                let mut data = crate::runtime::test_support::test_asset_data_with_font_sizes(&[("body", 10)]);
                data.tables.metrics.spacing = 3;
                data.tables.metrics.indent = 20;
                let source = data.into_bundle().unwrap();
                let gfx = crate::runtime::test_support::gfx_factory(crate::runtime::test_support::host_runtime());
                let value = create_runtime_value(source.as_com_ref(), gfx.as_com_ref()).unwrap();
                let storage = value.storage.clone();
                let mut runtime: ComPtr<UiRuntimeAbi> = Runtime::from_value(value).query().unwrap();
                runtime
                    .set_render_host(
                        neocogi_ui::gfx::testing::host().as_com_ref(),
                        neocogi_ui::gfx::testing::framebuffer().as_com_ref(),
                    )
                    .unwrap();
                let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
                let owner = ui.widgets().disclosure("ab", style, initially_expanded).unwrap();
                let mut disclosure = owner.handle();
                let mut body = disclosure.body().unwrap();
                if populated {
                    let (leaf, _) = recorded_leaf(&runtime);
                    body.insert(0, leaf, LinearEdge::new(LayoutTrack::Fixed { extent: 33 })).unwrap();
                }
                let view = disclosure.node_interface().unwrap().query::<IContainerLayoutAbi>().unwrap().children().unwrap();
                let identity = view.query::<IUnknown>().unwrap().as_raw().object as usize;
                let children = storage.factory.children.borrow().get(&identity).unwrap().upgrade().unwrap();
                let window = ui.window("tiny", Rect { x: 20, y: 20, width: 1, height: 1 }, owner).unwrap();
                window
                    .set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE)
                    .unwrap();
                runtime.update(SIZE).unwrap();

                // Expand the real interactive header while it has only one drawable pixel.
                if !initially_expanded {
                    for key in [KeyCode::Tab, KeyCode::ArrowRight] {
                        runtime
                            .input(
                                UiInput::Key(KeyStroke {
                                    key,
                                    action: neocogi_ui::KeyAction::Pressed { repeat: false },
                                    modifiers: 0,
                                }),
                                NcCopyFromBufferOffset::new(0, &[]),
                            )
                            .unwrap();
                        runtime.update(SIZE).unwrap();
                    }
                    assert!(disclosure.expanded().unwrap());
                }
                window.set_rect(Rect { x: 20, y: 20, width: 100, height: 100 }).unwrap();
                runtime.update(SIZE).unwrap();
                let header_height = children.committed_allocations()[0].height;
                assert!(header_height > 1);
                let indent = if style == DisclosureStyle::Tree { 20 } else { 0 };
                let render_fixture = crate::runtime::test_support::headless::Headless::standard();
                for expanded in [true, false, true] {
                    disclosure.set_expanded(expanded).unwrap();
                    for (width, height) in [
                        (100, 100),
                        (1, 1),
                        (0, 0),
                        (19, header_height + 2),
                        (20, header_height + 3),
                        (21, header_height + 4),
                        (100, 100),
                    ] {
                        window.set_rect(Rect { x: 20, y: 20, width, height }).unwrap();
                        runtime.update(SIZE).unwrap();
                        let allocations = children.committed_allocations();
                        let rect = allocations[0];
                        assert_eq!((rect.x, rect.y, rect.width, rect.height), (0, 0, width, header_height.min(height)));
                        if expanded {
                            let rect = allocations[1];
                            assert_eq!(
                                (rect.x, rect.y, rect.width, rect.height),
                                (
                                    indent,
                                    header_height.min(height) + 3,
                                    (width - indent).max(0),
                                    (height - header_height.min(height) - 3).max(0)
                                )
                            );
                        }
                        runtime.render(SIZE, render_fixture.renderer.as_com_ref()).unwrap();
                    }
                }
            }
        }
    }
}

/// Deliberately retained service/token pairs probe expiry after their real nested invocation.
type RetainedScopes = Rc<RefCell<Vec<(ComPtr<ILayoutServiceAbi>, LayoutScope)>>>;

/// Optional adversarial action entered from a real generated mount or owner Drop.
type TopologyProbe = Box<dyn FnOnce() -> Result<(), NcStatus>>;

/// Provider results that can otherwise replace an admitted child's failure.
#[derive(Clone, Copy)]
enum FailedChildOutput {
    Success,
    LaterError,
    InvalidGeometry,
}

/// Shared observations deliberately retain services and both active and expired authority tokens.
#[derive(Default)]
struct ContainerProbe {
    /// Optional direct leaf probe receives each active parent scope for deliberate reentry.
    leaf_probe: RefCell<Option<Rc<WidgetProbe>>>,
    /// All scopes from every nested container, used to test restoration and stale-token rejection.
    scopes: RetainedScopes,
    /// Actual policy invocations, independent of node-cache hits.
    measures: Cell<usize>,
    /// Actual placement invocations, including a failed partial pass.
    placements: Cell<usize>,
    /// Tracks which providers were reached while collecting widget changes.
    change_reads: Cell<usize>,
    /// Most recent generated placement input and own widget callback state.
    placement_size: Cell<Option<Size>>,
    /// Logical child extent returned by the generated layout service.
    child_content_size: Cell<Option<Size>>,
    /// Own content geometry observed by the ordinary update callback.
    update: Cell<Option<WidgetUpdate>>,
    /// Own content geometry observed by the paint callback.
    paint: Cell<Option<WidgetPaint>>,
    /// Insets every assigned child relative to this policy's content origin.
    padding: Cell<i32>,
    /// Optionally overrides the fixed 30-pixel row in a placement probe.
    slot_height: Cell<Option<i32>>,
    /// Observes another capability after the first child returns to this generated provider.
    after_first_place: RefCell<Option<Box<dyn Fn()>>>,
    /// Optional one-shot operation before measuring any children.
    measure_probe: RefCell<Option<TopologyProbe>>,
    /// Optional one-shot operation while this placement's token is active.
    place_probe: RefCell<Option<TopologyProbe>>,
    /// One provider-private placement dependency consumed before settling the enclosing pass.
    child_placement_changed: Cell<bool>,
    /// Injects malformed complete placement after its children have returned.
    invalid_geometry: Cell<bool>,
    /// Permits probing an Active child that has never received an allocation.
    omit_placement: Cell<bool>,
    /// Injects a fallible preferred-size call.
    fail_measure: Cell<bool>,
    /// Injects failure after placing children, before publishing parent geometry.
    fail_place: Cell<bool>,
    /// Overrides what the enclosing provider returns after a real failed child call.
    failed_child_output: Cell<Option<FailedChildOutput>>,
    failed_child_overrides: Cell<u32>,
    child_failure: Cell<Option<NcStatus>>,
    /// Demonstrates responsive parent-controlled subtree participation.
    hidden: Cell<bool>,
    /// Releases the private writer during placement to verify synchronous subtree destruction.
    abandon: Cell<bool>,
    abandon_then_mask: Cell<bool>,
    /// Optional reentrant edit attempted inside mount validation's foreign call.
    mount_edit: RefCell<Option<WeakComBox<IChildrenEditorAbi>>>,
    /// Records actual input policy and delivery when enabled.
    input: Cell<bool>,
    /// Declines an eligible event so it can bubble to an ancestor.
    decline_input: Cell<bool>,
    /// Opts this fixture into the runtime focus and Tab policy.
    keyboard: Cell<u16>,
    /// One filter error and a later update error distinguish failure precedence.
    filter_failure: Cell<Option<NcStatus>>,
    update_failure: Cell<Option<NcStatus>>,
    /// Optional one-shot mutation before descendant event delivery.
    update_probe: RefCell<Option<TopologyProbe>>,
    /// Reenters update during foreign attachment before the child store is returned.
    mount_update: RefCell<Option<ComPtr<UiRuntimeAbi>>>,
    /// Can refuse the mount without taking the offered owner's claim.
    mount_probe: RefCell<Option<TopologyProbe>>,
    /// Attempts a public operation while ownership is being destroyed synchronously.
    drop_probe: RefCell<Option<TopologyProbe>>,
    /// Events observed by the foreign input filter.
    filtered: RefCell<Vec<WidgetEvent>>,
    /// Routed events delivered through IWidget.
    delivered: RefCell<Vec<WidgetEvent>>,
}

#[com_object(interfaces(IWidget, IContainerLayout), ownership = exclusive)]
/// A custom container owns its common state, private editor and concrete layout policy inline.
struct TestContainer {
    /// Exactly the same static lifetime helper available to independent component authors.
    state: WidgetState,
    /// Private topology authority; IContainerLayout only publishes the distinct read-only view.
    editor: Option<ComBox<IChildrenEditorAbi>>,
    /// Test-only state with no parent or runtime ownership cycle.
    probe: Rc<ContainerProbe>,
}
impl TestContainer {
    /// Borrows no editor cell across a COM call.
    fn editor(&self) -> Result<WeakComBox<IChildrenEditorAbi>, NcStatus> {
        self.editor.as_ref().map(ComBox::downgrade).ok_or(UI_E_CLOSED)
    }
    /// Checks retained tokens before recording the current invocation for later rejection.
    fn observe(&self, scope: LayoutScope, layout: ComRef<'_, ILayoutServiceAbi>) {
        let old_scopes = self.probe.scopes.borrow().clone();
        for (service, old) in old_scopes {
            assert_eq!(service.child_count(old), Err(UI_E_EXPIRED_SCOPE));
        }
        self.probe.scopes.borrow_mut().push((layout.try_add_ref().unwrap(), scope));
        let leaf = self.probe.leaf_probe.borrow().clone();
        if let Some(leaf) = leaf {
            *leaf.parent_layout.borrow_mut() = Some((layout.try_add_ref().unwrap(), scope));
        }
    }
}
impl Drop for TestContainer {
    fn drop(&mut self) {
        let probe = self.probe.drop_probe.borrow_mut().take();
        if let Some(probe) = probe {
            assert_eq!(probe(), Ok(()));
        }
    }
}

impl IWidget for TestContainer {
    /// Common authority carries no runtime tree pointer.
    fn host(&self) -> Result<ComPtr<IWidgetHostAbi>, NcStatus> {
        self.state.host().try_add_ref()
    }
    /// Attachment must reject nested edge edits before committing the mount-once claim.
    fn mount(&mut self) -> Result<(), NcStatus> {
        let editor = self.probe.mount_edit.borrow().clone();
        if let Some(editor) = editor {
            assert_eq!(editor.clear(), Err(UI_E_BUSY));
        }
        let runtime = self.probe.mount_update.borrow_mut().take();
        if let Some(runtime) = runtime {
            assert_eq!(runtime.update(SIZE), Err(UI_E_BUSY));
        }
        let probe = self.probe.mount_probe.borrow_mut().take();
        if let Some(probe) = probe {
            probe()?;
        }
        self.state.mount()
    }
    /// This geometry-only container leaves pointer targeting to enabled descendants.
    fn properties(&self) -> Result<WidgetProperties, NcStatus> {
        Ok(WidgetProperties {
            options: self.state.requested_flags()?,
            keyboard: self.probe.keyboard.get(),
            frame: WidgetFrame::Panel,
        })
    }
    /// Reads the requested configuration without including transient runtime policy.
    fn requested_flags(&self) -> Result<WidgetOptions, NcStatus> {
        self.state.requested_flags()
    }
    /// Common option changes share the same sticky invalidation as built-in widgets.
    fn replace_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
        self.state.replace_flags(flags)
    }
    /// Sets current requested bits through the same widget-owned mutation authority.
    fn set_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
        self.state.set_flags(flags)
    }
    /// Clears requested bits without copying effective properties back into settings.
    fn clear_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
        self.state.clear_flags(flags)
    }
    /// This fixture's layout inputs change through setters only.
    fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, _text: NcCopyFromBufferOffset<'_, u8>) -> Result<GeometryChange, NcStatus> {
        self.state.writable()?;
        self.probe.update.set(Some(state));
        if let Some(probe) = self.probe.update_probe.take() {
            probe()?;
        }
        if self.probe.input.get() {
            self.probe.delivered.borrow_mut().push(event);
        }
        match self.probe.update_failure.take() {
            Some(status) => Err(status),
            None => Ok(GeometryChange::NoChange),
        }
    }
    /// Returns sticky setter changes without exporting its concrete state.
    fn take_change(&mut self) -> Result<GeometryChange, NcStatus> {
        self.probe.change_reads.set(self.probe.change_reads.get() + 1);
        self.state.take_change()
    }
    /// The fixture has no surface geometry; actual leaf children exercise the renderer.
    fn paint(&mut self, _scope: PaintScope, state: WidgetPaint, _painter: ComRef<'_, IPainterAbi>) -> Result<(), NcStatus> {
        self.state.readable()?;
        self.probe.paint.set(Some(state));
        Ok(())
    }
}
impl IContainerLayout for TestContainer {
    /// The runtime authenticates this stable host-issued identity before mounting the container.
    fn children(&self) -> Result<ComPtr<IChildrenAbi>, NcStatus> {
        self.editor()?.view()
    }
    /// A simple test column probes read-only phases, nested authority and measured leaf reuse.
    fn measure(&mut self, scope: LayoutScope, bounds: LayoutLimits, layout: ComRef<'_, ILayoutServiceAbi>) -> Result<Size, NcStatus> {
        self.state.readable()?;
        self.observe(scope, layout);
        self.probe.measures.set(self.probe.measures.get() + 1);
        if let Some(probe) = self.probe.measure_probe.take() {
            probe()?;
        }
        assert_eq!(self.editor()?.clear(), Err(UI_E_BUSY));
        assert_eq!(layout.set_participation(scope, 0, LayoutParticipation::Active), Err(UI_E_BUSY));
        assert_eq!(layout.child_content_size(scope, 0), Err(UI_E_BUSY));
        if self.probe.fail_measure.get() {
            return Err(self.probe.child_failure.get().unwrap_or(NC_E_INVALID_ARG));
        }
        let count = layout.child_count(scope)?;
        assert_eq!(self.editor()?.view()?.child_count()?, count);
        let mut size = Size::default();
        for index in 0..count {
            assert!(self.editor()?.view()?.child(index).is_ok());
            let child = match layout.measure_child(scope, index, bounds) {
                Err(error) if let Some(output) = self.probe.failed_child_output.get() => {
                    assert_eq!(index, 0);
                    assert_eq!(layout.measure_child(scope, 1, bounds), Err(error));
                    self.probe.failed_child_overrides.set(self.probe.failed_child_overrides.get() + 1);
                    return match output {
                        FailedChildOutput::Success => Ok(Size { width: 10, height: 10 }),
                        FailedChildOutput::LaterError => Err(NC_E_OUT_OF_RANGE),
                        FailedChildOutput::InvalidGeometry => Ok(Size { width: -1, height: 10 }),
                    };
                }
                result => result?,
            };
            // A nested container's newer token must restore this parent token on return.
            assert_eq!(layout.child_count(scope)?, count);
            size.width = size.width.max(child.width);
            size.height += child.height;
        }
        Ok(size)
    }
    /// Places children through exact copied rectangles, then publishes one complete viewport result.
    fn place(&mut self, scope: LayoutScope, content: Size, layout: ComRef<'_, ILayoutServiceAbi>) -> Result<ContainerGeometry, NcStatus> {
        self.observe(scope, layout);
        self.probe.placements.set(self.probe.placements.get() + 1);
        self.probe.placement_size.set(Some(content));
        if let Some(probe) = self.probe.place_probe.take() {
            probe()?;
        }
        if self.probe.omit_placement.get() {
            return Ok(ContainerGeometry::new(content));
        }
        let count = layout.child_count(scope)?;
        let padding = self.probe.padding.get();
        let slot_height = self.probe.slot_height.get().unwrap_or(30);
        for index in 0..count {
            let participation = if self.probe.hidden.get() {
                LayoutParticipation::Hidden
            } else {
                LayoutParticipation::Active
            };
            layout.set_participation(scope, index, participation)?;
            if index == 0 && self.probe.child_placement_changed.take() {
                layout.child_placement_changed(scope, index)?;
            }
            let rect = Rect {
                x: padding,
                y: padding + index as i32 * slot_height,
                width: (content.width - padding * 2).max(0),
                height: slot_height,
            };
            match layout.place_child(scope, index, rect) {
                Err(error) if let Some(output) = self.probe.failed_child_output.get() => {
                    assert_eq!(index, 0);
                    assert_eq!(layout.place_child(scope, 1, rect), Err(error));
                    self.probe.failed_child_overrides.set(self.probe.failed_child_overrides.get() + 1);
                    let mut geometry = ContainerGeometry::new(content);
                    return match output {
                        FailedChildOutput::Success => Ok(geometry),
                        FailedChildOutput::LaterError => Err(NC_E_OUT_OF_RANGE),
                        FailedChildOutput::InvalidGeometry => {
                            geometry.viewport.width = -1;
                            Ok(geometry)
                        }
                    };
                }
                result => { result?; }
            }
            assert_eq!(layout.child_count(scope)?, count);
            let content_size = layout.child_content_size(scope, index)?;
            assert!(content_size.height >= 0);
            self.probe.child_content_size.set(Some(content_size));
            if index == 0 && let Some(observe) = self.probe.after_first_place.borrow().as_ref() {
                observe();
            }
        }
        if self.probe.abandon.get() {
            let view = self.editor()?.view()?;
            let child = view.child(0)?;
            let editor = self.editor.take();
            drop(editor);
            assert_eq!(view.child_count(), Err(UI_E_CLOSED));
            assert_eq!(child.properties(), Err(neocogi_com_sdk::NC_E_DROPPED));
            if self.probe.abandon_then_mask.get() {
                assert_eq!(layout.place_child(scope, 0, Rect::default()), Err(UI_E_CLOSED));
                return Err(NC_E_OUT_OF_RANGE);
            }
        }
        if self.probe.fail_place.get() {
            return Err(self.probe.child_failure.get().unwrap_or(NC_E_INVALID_ARG));
        }
        let mut geometry = ContainerGeometry::new(content);
        if self.probe.invalid_geometry.get() {
            geometry.viewport.width = -1;
        }
        Ok(geometry)
    }
    /// Concrete application policy can filter an event after geometric target selection.
    fn accepts_event(&self, event: WidgetEvent, _text: NcCopyFromBufferOffset<'_, u8>) -> Result<bool, NcStatus> {
        if self.probe.input.get() {
            self.probe.filtered.borrow_mut().push(event);
        }
        match self.probe.filter_failure.take() {
            Some(status) => Err(status),
            None => Ok(self.probe.input.get() && !self.probe.decline_input.get()),
        }
    }
}

/// Creates a custom container without any access to retained Node or runtime storage.
fn container(runtime: &ComPtr<UiRuntimeAbi>, scopes: RetainedScopes) -> (ComBox<IWidgetAbi>, WeakComBox<IChildrenEditorAbi>, Rc<ContainerProbe>) {
    let host = button(runtime).host().unwrap();
    let editor = host.create_children().unwrap();
    let probe = Rc::new(ContainerProbe { scopes, ..ContainerProbe::default() });
    let editor_view = editor.downgrade();
    let widget = TestContainer::into_box(TestContainer {
        state: WidgetState::new(host, WidgetOptions::NO_INTERACT),
        editor: Some(editor),
        probe: probe.clone(),
    })
    .query()
    .unwrap();
    (widget, editor_view, probe)
}

/// Installs a headless fixture with independent, nonzero insets on all frame edges.
fn framed_runtime() -> ComPtr<UiRuntimeAbi> {
    let mut data = crate::runtime::test_support::test_asset_data_with_font_sizes(&[("body", 10)]);
    data.tables.metrics.padding = 0;
    for role in [SurfaceRole::Panel, SurfaceRole::GenericFrame] {
        let visuals = &mut data.tables.surfaces.to_mut()[role.raw() as usize];
        let insets = Insets::new(4, 3, 2, 1);
        visuals.normal.insets = insets;
        visuals.disabled.insets = insets;
    }
    let assets = data.into_bundle().unwrap();
    crate::runtime::test_support::runtime_from_assets(assets.as_com_ref()).unwrap()
}

/// Generated layout and widget callbacks share finite dimensions across empty and restored frames.
#[test]
fn framed_com_placement_preserves_axes_and_gates_unplaced_descendants() {
    let runtime = framed_runtime();
    let (root, editor, probe) = container(&runtime, Rc::default());
    let mut root = root;
    root.replace_flags(WidgetOptions::FRAME).unwrap();
    probe.input.set(true);
    probe.padding.set(5);
    probe.omit_placement.set(true);
    let (child, leaf) = recorded_leaf(&runtime);
    editor.insert(0, child.into_interface()).unwrap();
    let window = mount(&runtime, root).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE).unwrap();
    let (renderer, _) = renderer();

    let input = |event| runtime.input(event, NcCopyFromBufferOffset::new(0, &[])).unwrap();
    let key = |key| input(UiInput::Key(KeyStroke { key, action: neocogi_ui::KeyAction::Pressed { repeat: false }, modifiers: 0 }));
    let outside = Point { x: RECT.x + 8, y: RECT.y + 8 };
    let inside = Point { x: RECT.x + 9, y: RECT.y + 8 };
    let outer_border = Point { x: RECT.x + 1, y: RECT.y + 1 };
    for (width, height, content) in [(80, 4, Size { width: 74, height: 0 }), (6, 40, Size { width: 0, height: 36 })] {
        window.set_rect(Rect { width, height, ..RECT }).unwrap();
        runtime.update(SIZE).unwrap();
        key(KeyCode::Tab);
        key(KeyCode::Space);
        input(UiInput::Down { position: outer_border, buttons: 1 });
        input(UiInput::Up { position: outer_border, buttons: 1 });
        runtime.update(SIZE).unwrap();
        runtime.render(SIZE, renderer.as_com_ref()).unwrap();

        assert_eq!(probe.placement_size.get(), Some(content));
        let rect = Rect { x: 0, y: 0, width: content.width, height: content.height };
        let update = probe.update.get().unwrap();
        let paint = probe.paint.get().unwrap();
        assert_eq!(update.rect, rect);
        assert_eq!(paint.rect, rect);
        assert_eq!(update.clip.width * update.clip.height, 0);
        assert_eq!(paint.clip.width * paint.clip.height, 0);
        assert!(probe.filtered.borrow().is_empty());
        assert!(leaf.painters.borrow().is_empty());
        assert!(!leaf.latest.get().unwrap().focused);
        assert!(leaf.events.borrow().iter().all(|event| matches!(event, WidgetEvent::None)));
    }

    probe.omit_placement.set(false);
    window.set_rect(Rect { width: 80, height: 40, ..RECT }).unwrap();
    runtime.update(SIZE).unwrap();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    assert_eq!(probe.placement_size.get(), Some(Size { width: 74, height: 36 }));
    assert_eq!(leaf.latest.get().unwrap().screen, Rect { x: inside.x, y: inside.y, width: 64, height: 30 });
    assert_eq!(leaf.painters.borrow().len(), 1);

    let content_origin = Point { x: RECT.x + 4, y: RECT.y + 3 };
    input(UiInput::Down { position: content_origin, buttons: 1 });
    input(UiInput::Up { position: content_origin, buttons: 1 });
    runtime.update(SIZE).unwrap();
    for events in [&probe.filtered, &probe.delivered] {
        assert!(events.borrow().iter().any(|event| matches!(event, WidgetEvent::Down { position, .. } if *position == Point::default())));
    }

    input(UiInput::Down { position: outside, buttons: 1 });
    input(UiInput::Up { position: outside, buttons: 1 });
    runtime.update(SIZE).unwrap();
    assert!(!leaf.events.borrow().iter().any(|event| matches!(event, WidgetEvent::Down { .. })));
    input(UiInput::Down { position: inside, buttons: 1 });
    runtime.update(SIZE).unwrap();
    assert!(leaf.events.borrow().iter().any(|event| matches!(event, WidgetEvent::Down { position, .. } if *position == Point::default())));
    assert!(leaf.latest.get().unwrap().active);
    assert!(leaf.latest.get().unwrap().focused);

    window.set_rect(Rect { width: 80, height: 4, ..RECT }).unwrap();
    runtime.update(SIZE).unwrap();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    assert!(leaf.events.borrow().contains(&WidgetEvent::FocusLost));
    assert!(leaf.events.borrow().contains(&WidgetEvent::CaptureLost));
    assert_eq!(leaf.painters.borrow().len(), 1);
    input(UiInput::Up { position: inside, buttons: 1 });
    window.set_rect(Rect { width: 80, height: 40, ..RECT }).unwrap();
    runtime.update(SIZE).unwrap();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    assert_eq!(leaf.latest.get().unwrap().screen.x, inside.x);
    assert_eq!(leaf.latest.get().unwrap().screen.y, inside.y);
    assert_eq!(leaf.painters.borrow().len(), 2);
}

/// A zero visible viewport still lets a provider place children and report their errors.
#[test]
fn empty_framed_viewport_propagates_child_placement_failure() {
    let runtime = framed_runtime();
    let (mut root, editor, parent) = container(&runtime, Rc::default());
    root.set_flags(WidgetOptions::FRAME).unwrap();
    let (child, _, child_probe) = container(&runtime, Rc::default());
    editor.insert(0, child).unwrap();
    let window = mount(&runtime, root).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE).unwrap();
    window.set_rect(Rect { width: 80, height: 4, ..RECT }).unwrap();

    child_probe.fail_place.set(true);
    assert_eq!(runtime.update(SIZE), Err(NC_E_INVALID_ARG));
    assert_eq!(parent.placement_size.get(), Some(Size { width: 74, height: 0 }));
    assert_eq!(child_probe.placements.get(), 1);
    child_probe.fail_place.set(false);
    runtime.update(SIZE).unwrap();
    assert!(child_probe.placements.get() > 1);
}

/// Logical leaf size survives even when adding frame insets saturates its outer preference.
#[test]
fn framed_leaf_child_content_size_preserves_the_unsaturated_measurement() {
    struct WideContent;
    impl neocogi_ui::LeafContent for WideContent {
        fn measure(&self, _: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: i32::MAX, height: 12 })
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    let runtime = framed_runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let (root, editor, probe) = container(&runtime, Rc::default());
    let child = ui.widgets().leaf(WideContent, WidgetOptions::FRAME).unwrap();
    editor.insert(0, child.into_interface()).unwrap();
    let window = mount(&runtime, root).unwrap();
    window.set_rect(Rect { width: 80, height: 40, ..RECT }).unwrap();

    ui.update(SIZE).unwrap();
    assert_eq!(probe.child_content_size.get().unwrap().width, i32::MAX);
}

/// A separately framed ScrollSurface composes its inset with its parent's frame and scroll delta.
#[test]
fn framed_scroll_surface_keeps_its_viewport_fixed_while_children_scroll() {
    let runtime = framed_runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let (content, leaf) = recorded_leaf(&runtime);
    let area = ui.widgets().scroll_area(content, true).unwrap();
    let mut scroll = area.handle();
    let branch = scroll.node_interface().unwrap().query::<IContainerLayoutAbi>().unwrap();
    let mut surface = branch.children().unwrap().child(0).unwrap();
    surface.set_flags(WidgetOptions::FRAME).unwrap();
    let rect = Rect { width: 80, height: 60, ..RECT };
    let window = ui.window("framed scroll surface", rect, area).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE).unwrap();
    runtime.update(SIZE).unwrap();
    let before = leaf.latest.get().unwrap();
    assert_eq!((before.screen.x, before.screen.y), (rect.x + 8, rect.y + 6));
    assert_eq!((before.clip.x, before.clip.y, before.clip.width), (0, 0, 68));
    assert!(scroll.info().unwrap().maximum.x >= 6);

    scroll.set_offset(Point { x: 6, y: 0 }).unwrap();
    runtime.update(SIZE).unwrap();
    let after = leaf.latest.get().unwrap();
    assert_eq!((after.screen.x, after.screen.y), (before.screen.x - 6, before.screen.y));
    assert_eq!((after.clip.x, after.clip.y), (before.clip.x + 6, before.clip.y));
    assert_eq!((after.clip.width, after.clip.height), (before.clip.width, before.clip.height));
}

/// Nested independent policies restore parent scopes; removal closes the one authoritative subtree.
#[test]
fn nested_container_layout_scopes_expire_and_teardown_closes_descendants() {
    let runtime = runtime();
    let history = Rc::default();
    let (parent, parent_editor, parent_probe) = container(&runtime, Rc::clone(&history));
    let (child, child_editor, child_probe) = container(&runtime, Rc::clone(&history));
    let leaf_owner = button(&runtime);
    let mut leaf = leaf_owner.downgrade();
    child_editor.insert(0, leaf_owner.query::<IWidgetAbi>().unwrap()).unwrap();
    parent_editor.insert(0, child).unwrap();
    let child_view = child_editor.view().unwrap();
    let window = mount(&runtime, parent).unwrap();
    runtime.update(SIZE).unwrap();
    assert!(parent_probe.measures.get() > 0 && child_probe.measures.get() > 0);
    assert!(parent_probe.placements.get() > 0 && child_probe.placements.get() > 0);
    let (renderer, _) = renderer();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    for (service, scope) in history.borrow().iter() {
        assert_eq!(service.child_count(*scope), Err(UI_E_EXPIRED_SCOPE));
        assert_eq!(service.child_placement_changed(*scope, 0), Err(UI_E_EXPIRED_SCOPE));
    }
    // Setter collection reaches descendants through the actual stored tree.
    leaf.set_label(NcCopyFromBufferOffset::new(0, b"a changed descendant")).unwrap();
    assert_eq!(
        runtime.render(SIZE, renderer.as_com_ref()).map_err(|error| error.status),
        Err(UI_E_UPDATE_REQUIRED)
    );
    runtime.update(SIZE).unwrap();
    window.close().unwrap();
    assert_eq!(child_view.child_count(), Err(UI_E_CLOSED));
    assert_eq!(leaf.label().unwrap_err(), neocogi_com_sdk::NC_E_DROPPED);
}

/// Cyclic edges, aliased collections and reentrant mount edits fail before consuming legitimate ownership.
#[test]
fn container_topology_rejects_cycles_and_reentrant_edits_without_retaining_owners() {
    let runtime = runtime();
    let (a, a_editor, _) = container(&runtime, Rc::default());
    let (b, b_editor, _) = container(&runtime, Rc::default());
    let observed = a.downgrade();
    a_editor.insert(0, b).unwrap();
    // B's editor is executing inside A's subtree. Rejection must return A
    // through that call before the application can decide to mount or drop it.
    let (status, a) = b_editor.insert(0, a).unwrap_err();
    assert_eq!(status, UI_E_OWNER);
    assert!(observed.is_alive());
    assert_eq!(a_editor.view().unwrap().child_count(), Ok(1));
    assert_eq!(b_editor.view().unwrap().child_count(), Ok(0));
    drop(a);
    assert!(!observed.is_alive());
    assert_eq!(a_editor.view().unwrap_err(), neocogi_com_sdk::NC_E_DROPPED);
    assert_eq!(b_editor.view().unwrap_err(), neocogi_com_sdk::NC_E_DROPPED);
    let (a, _, a_probe) = container(&runtime, Rc::default());
    let (b, b_editor, _) = container(&runtime, Rc::default());
    *a_probe.mount_edit.borrow_mut() = Some(b_editor);
    let window = mount(&runtime, a).unwrap();
    runtime.update(SIZE).unwrap();
    window.close().unwrap();
    drop(b);
}

/// Failed preferred sizes and partial child placement both force a fresh successful layout before rendering.
#[test]
fn failed_container_layout_retries_without_caching_failed_parent_geometry() {
    let runtime = runtime();
    let (root, editor, probe) = container(&runtime, Rc::default());
    let leaf = button(&runtime);
    editor.insert(0, leaf.query::<IWidgetAbi>().unwrap()).unwrap();
    let _window = mount(&runtime, root).unwrap();
    // A later root must not receive speculative geometry after an earlier root fails.
    let (later_root, _later_editor, later_probe) = container(&runtime, Rc::default());
    let _later_window = mount(&runtime, later_root).unwrap();
    probe.fail_measure.set(true);
    assert_eq!(runtime.update(SIZE), Err(NC_E_INVALID_ARG));
    assert_eq!(later_probe.measures.get(), 0);
    assert_eq!(later_probe.placements.get(), 0);
    let failed_measures = probe.measures.get();
    probe.fail_measure.set(false);
    probe.fail_place.set(true);
    assert_eq!(runtime.update(SIZE), Err(NC_E_INVALID_ARG));
    assert!(probe.measures.get() > failed_measures);
    assert_eq!(later_probe.measures.get(), 0);
    assert_eq!(later_probe.placements.get(), 0);
    let failed_placements = probe.placements.get();
    probe.fail_place.set(false);
    runtime.update(SIZE).unwrap();
    assert!(probe.placements.get() > failed_placements);
    assert!(later_probe.measures.get() > 0);
    assert!(later_probe.placements.get() > 0);
    let (renderer, _) = renderer();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
}

/// Destroying the exclusive writer expires views and destroys children when traversal unwinds.
#[test]
fn final_child_writer_release_during_layout_closes_retained_descendants() {
    assert_final_child_writer_release_during_layout(false);
}

/// A previously valid index reaches the closed collection and settles ahead of the provider's result.
#[test]
fn layout_scope_keeps_closed_checkout_failure_after_final_writer_release() {
    assert_final_child_writer_release_during_layout(true);
}

fn assert_final_child_writer_release_during_layout(mask_failure: bool) {
    let runtime = runtime();
    let (root, editor, probe) = container(&runtime, Rc::default());
    let leaf_owner = button(&runtime);
    let leaf = leaf_owner.downgrade();
    editor.insert(0, leaf_owner.query::<IWidgetAbi>().unwrap()).unwrap();
    let view = editor.view().unwrap();
    drop(editor);
    let window = mount(&runtime, root).unwrap();
    probe.abandon.set(true);
    probe.abandon_then_mask.set(mask_failure);
    assert_eq!(runtime.update(SIZE), Err(UI_E_CLOSED));
    assert_eq!(view.child_count(), Err(UI_E_CLOSED));
    assert_eq!(leaf.label().unwrap_err(), neocogi_com_sdk::NC_E_DROPPED);
    // Child ownership was released; ordinary window removal remains valid.
    window.close().unwrap();
}

/// Creates a custom leaf with copied geometry observations and no frame inset to obscure its assigned rectangle.
fn recorded_leaf(runtime: &ComPtr<UiRuntimeAbi>) -> (neocogi_ui::OwnedWidget<IWidgetAbi>, Rc<WidgetProbe>) {
    let mut button = button(runtime);
    button.replace_flags(WidgetOptions::NONE).unwrap();
    let probe = Rc::new(WidgetProbe::default());
    let object = RetainingWidget::into_box(RetainingWidget {
        button,
        runtime: runtime.clone(),
        probe: probe.clone(),
    });
    (neocogi_ui::OwnedWidget::from_interface(object.query().unwrap()), probe)
}

/// An active parent token rejects direct reentry while its service method owns the frame for a leaf call.
#[test]
fn layout_service_rejects_direct_reentry_without_holding_an_interior_borrow() {
    let runtime = runtime();
    let (root, editor, probe) = container(&runtime, Rc::default());
    let (leaf, leaf_probe) = recorded_leaf(&runtime);
    *probe.leaf_probe.borrow_mut() = Some(leaf_probe.clone());
    editor.insert(0, leaf.into_interface()).unwrap();
    let window = mount(&runtime, root).unwrap();
    runtime.update(SIZE).unwrap();
    assert!(leaf_probe.measures.get() > 0);
    let (service, scope) = leaf_probe.parent_layout.borrow().clone().unwrap();
    assert_eq!(service.child_count(scope), Err(UI_E_EXPIRED_SCOPE));
    window.close().unwrap();
}

/// The production Linear class preserves exact/flexible tracks without a redundant container interface.
#[test]
fn builtin_linear_reuses_track_resolution_and_validates_edges_before_mounting() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let row_owner = ui.widgets().linear(FlowDirection::LeftToRight, CrossSize::Stretch).unwrap();
    let mut row = row_owner.handle();
    let (first_owner, a) = recorded_leaf(&runtime);
    let first = first_owner.handle();
    let (second, b) = recorded_leaf(&runtime);
    let (third, c) = recorded_leaf(&runtime);
    let invalid = LinearEdge::new(LayoutTrack::Flex { weight: f32::NAN });
    let (status, first_owner) = row.insert(0, first_owner, invalid).unwrap_err();
    assert_eq!(status, NC_E_INVALID_ARG);
    assert!(first.as_interface().is_alive());
    assert_eq!(a.closes.get(), 0);
    row.insert(0, first_owner, LinearEdge::new(LayoutTrack::Fixed { extent: 40 })).unwrap();
    row.insert(1, second, LinearEdge::new(LayoutTrack::Flex { weight: 1.0 })).unwrap();
    row.insert(2, third, LinearEdge::new(LayoutTrack::Flex { weight: 2.0 })).unwrap();
    let common = row.node_interface().unwrap();
    assert_eq!(common.query::<IContainerAbi>().unwrap_err(), neocogi_com_sdk::NC_E_NOINTERFACE);
    assert_eq!(
        common.query::<IUnknown>().unwrap().as_raw().object,
        row.as_interface().clone().query::<IUnknown>().unwrap().as_raw().object
    );
    assert_eq!(
        row.children().unwrap().query::<IChildrenEditorAbi>().unwrap_err(),
        neocogi_com_sdk::NC_E_NOINTERFACE
    );
    let window = ui.window("Linear", RECT, row_owner).unwrap();
    runtime.update(SIZE).unwrap();
    let (first_rect, second_rect, third_rect) = (a.latest.get().unwrap().screen, b.latest.get().unwrap().screen, c.latest.get().unwrap().screen);
    assert_eq!(first_rect.width, 40);
    assert!(first_rect.x < second_rect.x && second_rect.x < third_rect.x);
    // Indivisible pixels go to the earlier flexible track; doubling that
    // rounded first share can differ from the remaining share by two pixels.
    assert!(second_rect.width > 0);
    assert!((third_rect.width - second_rect.width * 2).abs() <= 2);
    assert_eq!((first_rect.y, first_rect.height), (third_rect.y, third_rect.height));
    row.set_direction(FlowDirection::RightToLeft).unwrap();
    runtime.update(SIZE).unwrap();
    assert!(a.latest.get().unwrap().screen.x > b.latest.get().unwrap().screen.x);
    assert!(b.latest.get().unwrap().screen.x > c.latest.get().unwrap().screen.x);
    assert_eq!(a.latest.get().unwrap().screen.width, 40);
    assert_eq!(row.edge(0).unwrap().main, LayoutTrack::Fixed { extent: 40 });
    assert_eq!(row.set_cross_size(CrossSize::Fixed { extent: -1 }), Err(NC_E_INVALID_ARG));
    assert_eq!(row.cross_size().unwrap(), CrossSize::Stretch);
    let (renderer, _) = renderer();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    window.close().unwrap();
    assert_eq!(a.closes.get(), 1);
    assert_eq!(b.closes.get(), 1);
    assert_eq!(c.closes.get(), 1);
}

/// The production Grid facade preserves span geometry and validates complete bulk replacements atomically.
#[test]
fn builtin_grid_reuses_span_placement_and_bulk_track_validation() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let columns = [LayoutTrack::Fixed { extent: 40 }, LayoutTrack::Fixed { extent: 60 }];
    let rows = [LayoutTrack::Fixed { extent: 20 }, LayoutTrack::Fixed { extent: 30 }];
    let grid_owner = ui
        .widgets()
        .grid(&columns, &rows, neocogi_ui::GridLimits { max_columns: 2, max_rows: 2 })
        .unwrap();
    let mut grid = grid_owner.handle();
    let (first_owner, a) = recorded_leaf(&runtime);
    let first = first_owner.handle();
    let (second, b) = recorded_leaf(&runtime);
    let (third, c) = recorded_leaf(&runtime);
    let (status, first_owner) = grid.insert(0, first_owner, GridExtent { columns: 0, rows: 1 }).unwrap_err();
    assert_eq!(status, NC_E_INVALID_ARG);
    assert!(first.as_interface().is_alive());
    assert_eq!(a.closes.get(), 0);
    grid.insert(0, first_owner, GridExtent { columns: 1, rows: 1 }).unwrap();
    grid.insert(1, second, GridExtent { columns: 1, rows: 1 }).unwrap();
    grid.insert(2, third, GridExtent { columns: 2, rows: 1 }).unwrap();
    assert_eq!(grid.columns().unwrap(), columns);
    assert_eq!(grid.rows().unwrap(), rows);
    let window = ui.window("Grid", RECT, grid_owner).unwrap();
    runtime.update(SIZE).unwrap();
    let (first_rect, second_rect, third_rect) = (a.latest.get().unwrap().screen, b.latest.get().unwrap().screen, c.latest.get().unwrap().screen);
    assert_eq!((first_rect.width, first_rect.height), (40, 20));
    assert_eq!((second_rect.width, second_rect.height), (60, 20));
    let gap = second_rect.x - first_rect.x - 40;
    assert!(gap >= 0);
    assert_eq!(
        (third_rect.x, third_rect.y, third_rect.width, third_rect.height),
        (first_rect.x, first_rect.y + 20 + gap, 100 + gap, 30)
    );
    assert_eq!(
        grid.set_columns(&[LayoutTrack::Content, LayoutTrack::Flex { weight: f32::INFINITY }]),
        Err(NC_E_INVALID_ARG)
    );
    assert_eq!(grid.columns().unwrap(), columns);
    grid.set_columns(&[LayoutTrack::Fixed { extent: 70 }, LayoutTrack::Fixed { extent: 20 }])
        .unwrap();
    runtime.update(SIZE).unwrap();
    assert_eq!(a.latest.get().unwrap().screen.width, 70);
    assert_eq!(c.latest.get().unwrap().screen.width, 90 + gap);
    let (renderer, _) = renderer();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    window.close().unwrap();
    assert_eq!(a.closes.get(), 1);
}

/// Exercise span exclusion through generated COM calls and actual screen layout.
#[test]
fn builtin_grid_spans_never_overlap_a_tall_previous_child() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let owner = ui
        .widgets()
        .grid(
            &[LayoutTrack::Fixed { extent: 30 }; 3],
            &[LayoutTrack::Fixed { extent: 20 }; 2],
            neocogi_ui::GridLimits { max_columns: 3, max_rows: 2 },
        )
        .unwrap();
    let mut grid = owner.handle();
    let mut probes = Vec::new();
    for (index, edge) in [
        GridExtent { columns: 1, rows: 1 },
        GridExtent { columns: 1, rows: 2 },
        GridExtent { columns: 1, rows: 1 },
        GridExtent { columns: 2, rows: 1 },
    ]
    .into_iter()
    .enumerate()
    {
        let (child, probe) = recorded_leaf(&runtime);
        grid.insert(index as u32, child, edge).unwrap();
        probes.push(probe);
    }
    let window = ui.window("span exclusion", RECT, owner).unwrap();
    runtime.update(SIZE).unwrap();
    let tall = probes[1].latest.get().unwrap().screen;
    let last = probes[3].latest.get().unwrap().screen;
    assert!(last.x >= tall.x + tall.width);
    assert_eq!(last.x, probes[2].latest.get().unwrap().screen.x);
    assert_eq!(last.width, 30); // Requested two columns clamp to one at the right edge.
    assert!(last.y > tall.y);
    window.close().unwrap();
}

/// Replacement commits matching metadata; reentrant edits are rejected before mutation.
#[test]
fn builtin_container_replacement_preserves_metadata_and_rejects_reentry() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let row_owner = ui.widgets().linear(FlowDirection::LeftToRight, CrossSize::Stretch).unwrap();
    let mut row = row_owner.handle();
    let (first, previous) = recorded_leaf(&runtime);

    row.insert(0, first, LinearEdge::new(LayoutTrack::Fixed { extent: 40 })).unwrap();
    let window = ui.window("replace", RECT, row_owner).unwrap();
    runtime.update(SIZE).unwrap();
    let (second, replacement) = recorded_leaf(&runtime);
    *replacement.clear_on_mount.borrow_mut() = Some(row.node_interface().unwrap());
    row.replace(0, second, LinearEdge::new(LayoutTrack::Fixed { extent: 90 })).unwrap();
    assert_eq!(replacement.clear_mount_result.get(), Some(Err(NC_E_BUSY)));
    assert_eq!(row.edge(0).unwrap().main, LayoutTrack::Fixed { extent: 90 });
    runtime.update(SIZE).unwrap();
    assert_eq!(replacement.latest.get().unwrap().screen.width, 90);
    assert_eq!(previous.closes.get(), 1);
    row.remove(0).unwrap();
    assert_eq!(row.children().unwrap().child_count().unwrap(), 0);
    runtime.update(SIZE).unwrap();
    window.close().unwrap();
}

/// Composed scrolling retains real bar identities and observes shared requests without relying on ordinary update callbacks.
#[test]
fn builtin_scroll_area_uses_real_children_and_shared_sticky_invalidation() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let text = format!("{}\n{}", "wide".repeat(80), "another line\n".repeat(50));
    let content_owner = ui.widgets().text_block(&text, TextWrapping::None).unwrap();
    let mut content = content_owner.handle();
    let scroll_owner = ui.widgets().scroll_area(content_owner, true).unwrap();
    let mut scroll = scroll_owner.handle();
    let root = scroll.node_interface().unwrap();
    assert_eq!(root.query::<IContainerAbi>().unwrap_err(), neocogi_com_sdk::NC_E_NOINTERFACE);
    let structural = root.query::<IContainerLayoutAbi>().unwrap().children().unwrap();
    assert_eq!(structural.child_count().unwrap(), 3);
    let mut horizontal = structural.child(1).unwrap().query::<ScrollbarAbi>().unwrap();
    let vertical = structural.child(2).unwrap().query::<ScrollbarAbi>().unwrap();
    assert_eq!(horizontal.range().unwrap().axis, ScrollAxis::Horizontal);
    assert_eq!(vertical.range().unwrap().axis, ScrollAxis::Vertical);
    let content_identity = content.node_interface().unwrap().query::<IUnknown>().unwrap();
    assert_eq!(
        scroll.content().unwrap().node_interface().unwrap().query::<IUnknown>().unwrap().as_raw().object,
        content_identity.as_raw().object
    );
    let window = ui.window("scroll", RECT, scroll_owner).unwrap();
    runtime.update(SIZE).unwrap();
    let info = scroll.info().unwrap();
    assert!(info.maximum.x > 0 && info.maximum.y > 0);
    assert!(info.viewport.width > 0 && info.viewport.height > 0);
    let (renderer, _) = renderer();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();

    // A request through a retained actual bar affects its containing viewport;
    // the parent collects its shared marker even before an eventless update.
    horizontal.set_offset(info.maximum.x / 2).unwrap();
    assert_eq!(scroll.info().unwrap().requested.x, info.maximum.x / 2);
    assert_eq!(
        runtime.render(SIZE, renderer.as_com_ref()).map_err(|error| error.status),
        Err(UI_E_UPDATE_REQUIRED)
    );
    runtime.update(SIZE).unwrap();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    scroll.scroll_to_end().unwrap();
    content.set_text(&format!("{text}{}", "extra line\n".repeat(50))).unwrap();
    runtime.update(SIZE).unwrap();
    let next = scroll.info().unwrap();
    assert_eq!(next.requested.y, next.maximum.y);
    assert!(next.maximum.y > info.maximum.y);
    assert_eq!(next.requested.x, info.maximum.x / 2);
    scroll.set_enabled(false).unwrap();
    runtime.update(SIZE).unwrap();
    let disabled = scroll.info().unwrap();
    assert!(!disabled.enabled);
    assert_eq!(disabled.requested, Point::default());
    assert_eq!(disabled.maximum, Point::default());
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    scroll.set_enabled(true).unwrap();
    let replacement_owner = ui.widgets().text_block("short replacement", TextWrapping::None).unwrap();
    let replacement = replacement_owner.handle();
    scroll.replace_content(replacement_owner).unwrap();
    assert_eq!(content.text(), Err(neocogi_com_sdk::NC_E_DROPPED));
    runtime.update(SIZE).unwrap();
    assert_eq!(scroll.info().unwrap().maximum, Point::default());
    assert_eq!(structural.child_count().unwrap(), 3);
    window.close().unwrap();
    assert_eq!(horizontal.range().unwrap_err(), neocogi_com_sdk::NC_E_DROPPED);
    assert_eq!(vertical.range().unwrap_err(), neocogi_com_sdk::NC_E_DROPPED);
    assert_eq!(replacement.text(), Err(neocogi_com_sdk::NC_E_DROPPED));
}

/// Explicit window content rejects nesting and popup attachment without consuming the candidate;
/// the same owner can then attach to a normal window and its observers expire with that window.
#[test]
fn window_scroll_area_attachment_rejects_wrong_parents_and_preserves_retry() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let content = ui.widgets().text_block(&"row\n".repeat(80), TextWrapping::None).unwrap();
    let owner = ui.widgets().window_scroll_area(content, true).unwrap();
    let observed = owner.handle();
    let mut column = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    let (status, owner) = column.insert(0, owner, LinearEdge::new(LayoutTrack::Content)).unwrap_err();
    assert_eq!(status, UI_E_POLICY);
    assert!(observed.as_interface().same_object(owner.handle().as_interface()));
    let (status, owner) = ui.widgets().scroll_area(owner, true).unwrap_err();
    assert_eq!(status, UI_E_POLICY);
    assert!(observed.as_interface().same_object(owner.handle().as_interface()));
    let parent = ui.window("owner", RECT, button(&runtime)).unwrap();
    let (status, owner) = ui.popup(parent.as_com_ref(), "invalid popup content", owner).unwrap_err();
    assert_eq!(status, UI_E_POLICY);
    assert!(observed.as_interface().same_object(owner.handle().as_interface()));
    let window = ui.child_window(parent.as_com_ref(), "window content", RECT, owner).unwrap();
    ui.update(SIZE).unwrap();
    assert!(observed.info().unwrap().maximum.y > 0);
    window.close().unwrap();
    assert_eq!(observed.info(), Err(neocogi_com_sdk::NC_E_DROPPED));
    parent.close().unwrap();
}

/// Generic scrolling widgets keep their own frame even as a direct root under an integrating
/// skin. Choosing WindowScrollArea is the sole declaration of window-content semantics.
#[test]
fn ordinary_scroll_area_root_is_independent_of_window_integration_policy() {
    let mut data = crate::runtime::test_support::test_asset_data_with_font_sizes(&[("body", 10)]);
    data.tables.metrics.window_scroll_layout = WindowScrollLayout::Integrated;
    data.tables.metrics.window_content_insets = Insets::new(3, 5, 7, 9);
    data.tables.metrics.padding = 11;
    let source = data.into_bundle().unwrap();
    let runtime = crate::runtime::test_support::runtime_from_assets(source.as_com_ref()).unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let content = ui.widgets().text_block(&"row\n".repeat(80), TextWrapping::None).unwrap();
    let ordinary = ui.widgets().scroll_area(content, true).unwrap();
    let ordinary_handle = ordinary.handle();
    assert!(matches!(
        ordinary_handle.node_interface().unwrap().query::<IWindowContentLayoutAbi>(),
        Err(neocogi_com_sdk::NC_E_NOINTERFACE)
    ));
    let window = ui.window("ordinary", RECT, ordinary).unwrap();
    let content = ui.widgets().text_block(&"row\n".repeat(80), TextWrapping::None).unwrap();
    let specialized = ui.widgets().window_scroll_area(content, true).unwrap();
    let specialized_handle = specialized.handle();
    let other = ui.window("specialized", RECT, specialized).unwrap();
    ui.update(SIZE).unwrap();
    assert!(
        ordinary_handle
            .node_interface()
            .unwrap()
            .properties()
            .unwrap()
            .options
            .contains(WidgetOptions::FRAME)
    );
    assert!(
        !specialized_handle
            .node_interface()
            .unwrap()
            .properties()
            .unwrap()
            .options
            .contains(WidgetOptions::FRAME)
    );
    assert!(specialized_handle.info().unwrap().viewport.width > ordinary_handle.info().unwrap().viewport.width);
    assert!(specialized_handle.info().unwrap().viewport.height > ordinary_handle.info().unwrap().viewport.height);
    window.close().unwrap();
    other.close().unwrap();
}

/// Invalid booleans reach the real generated ABI thunk as initialized wire storage. They cannot
/// reach the component's derived-layout mutation, and a later valid callback remains usable.
#[test]
fn window_scroll_area_rejects_malformed_window_facts_through_real_abi() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime).unwrap();
    let content = ui.widgets().text_block("content", TextWrapping::None).unwrap();
    let owner = ui.widgets().window_scroll_area(content, true).unwrap();
    let mut layout = owner.as_interface().query_weak::<IWindowContentLayoutAbi>().unwrap();
    let facts = WindowContentState { use_padding: true, resizable: true };
    for padding in [false, true] {
        let mut wire = neocogi_com_sdk::encode_inline(&facts).unwrap();
        if padding {
            wire.use_padding = 2;
        } else {
            wire.resizable = 2;
        }
        let raw = layout.as_raw();
        let mut output = core::mem::MaybeUninit::uninit();
        // SAFETY: the live COM object, complete initialized wire input and correctly typed writable
        // output meet the vtable contract. Only the boolean value domain is intentionally invalid.
        assert_eq!(
            unsafe { ((*raw.vtable).prepare_window)(raw.object, wire, output.as_mut_ptr()) },
            NC_E_INVALID_ARG
        );
    }
    assert_eq!(layout.prepare_window(facts).unwrap().padding, WindowPadding::Window);
}

/// Skin integration belongs to the explicit WindowScrollArea. Both axes reserve the actual
/// window corner, while NO_RESIZE removes that reservation without rewriting widget options.
#[test]
fn window_scroll_layout_follows_skin_and_actual_resize_availability() {
    use neocogi_ui_contracts::abi::core::WindowScrollLayout;
    for integrated in [false, true] {
        for resizable in [false, true] {
            for (horizontal, vertical) in [(false, false), (false, true), (true, false), (true, true)] {
                let mut data = crate::runtime::test_support::test_asset_data_with_font_sizes(&[("body", 10)]);
                data.tables.metrics.padding = 11;
                data.tables.metrics.window_content_insets = crate::runtime::SliceInsets::new(3, 5, 7, 9);
                data.tables.metrics.window_scroll_layout = if integrated {
                    WindowScrollLayout::Integrated
                } else {
                    WindowScrollLayout::Independent
                };
                data.tables.metrics.scrollbar_size = 16;
                data.tables.metrics.window_border = crate::runtime::SliceInsets::uniform(6);
                data.tables.metrics.resize_grip_frame_overlap = 4;
                let source = data.into_bundle().unwrap();
                let gfx = crate::runtime::test_support::gfx_factory(crate::runtime::test_support::host_runtime());
                let value = create_runtime_value(source.as_com_ref(), gfx.as_com_ref()).unwrap();
                let storage = value.storage.clone();
                let mut runtime: ComPtr<UiRuntimeAbi> = Runtime::from_value(value).query().unwrap();
                runtime
                    .set_render_host(
                        neocogi_ui::gfx::testing::host().as_com_ref(),
                        neocogi_ui::gfx::testing::framebuffer().as_com_ref(),
                    )
                    .unwrap();
                let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
                let line = if horizontal { "row".repeat(100) } else { "row".into() };
                let text = if vertical { format!("{line}\n").repeat(80) } else { line };
                let content = ui.widgets().text_block(&text, TextWrapping::None).unwrap();
                let owner = ui.widgets().window_scroll_area(content, true).unwrap();
                let scroll = owner.handle();
                let structural = scroll.node_interface().unwrap().query::<IContainerLayoutAbi>().unwrap().children().unwrap();
                let identity = structural.query::<IUnknown>().unwrap().as_raw().object as usize;
                let window = ui
                    .window("automatic window scroll", Rect { x: 0, y: 0, width: 200, height: 150 }, owner)
                    .unwrap();
                let options = WindowOptions::FRAME | WindowOptions::NO_TITLE | if resizable { WindowOptions::NONE } else { WindowOptions::NO_RESIZE };
                window.set_options(options).unwrap();
                ui.update(Size { width: 200, height: 150 }).unwrap();
                assert_eq!(window.snapshot().unwrap().options, options);
                assert!(scroll.requested_flags().unwrap().contains(WidgetOptions::FRAME));
                let children = storage.factory.children.borrow().get(&identity).unwrap().upgrade().unwrap();
                let allocations = children.committed_allocations();
                let view = allocations[0];
                let info = scroll.info().unwrap();
                assert_eq!(
                    info.visible_scrollbars,
                    match (horizontal, vertical) {
                        (false, false) => ScrollbarPresence::None,
                        (true, false) => ScrollbarPresence::Horizontal,
                        (false, true) => ScrollbarPresence::Vertical,
                        (true, true) => ScrollbarPresence::Both,
                    }
                );
                assert_eq!((info.maximum.x > 0, info.maximum.y > 0), (horizontal, vertical));
                if integrated {
                    assert_eq!((view.x, view.y), (3, 5));
                    assert_eq!(view.width, 200 - 12 - 3 - 7 - if vertical { 16 } else { 0 });
                    assert_eq!(view.height, 150 - 12 - 5 - 9 - if horizontal { 16 } else { 0 });
                    if vertical {
                        let bar = allocations[2];
                        assert_eq!(bar.y, 0);
                        assert_eq!(bar.y + bar.height, 150 - 12 - if horizontal || resizable { 16 } else { 0 });
                    }
                    if horizontal {
                        let bar = allocations[1];
                        assert_eq!(bar.x, 0);
                        assert_eq!(bar.x + bar.width, 200 - 12 - if vertical || resizable { 16 } else { 0 });
                    }
                } else {
                    assert!(view.x >= 11 && view.y >= 11, "ordinary widget padding and frame remain in effect");
                }
                window.close().unwrap();
            }
        }
    }
}

/// A scrolling root's window context cannot leak through its transform surface to nested content.
#[test]
fn integrated_window_scrolling_keeps_nested_scroll_frames_and_control_padding() {
    let mut data = crate::runtime::test_support::test_asset_data_with_font_sizes(&[("body", 10)]);
    data.tables.metrics.padding = 11;
    data.tables.metrics.window_content_insets = crate::runtime::SliceInsets::new(3, 5, 7, 9);
    data.tables.metrics.window_scroll_layout = neocogi_ui_contracts::abi::core::WindowScrollLayout::Integrated;
    let source = data.into_bundle().unwrap();
    let gfx = crate::runtime::test_support::gfx_factory(crate::runtime::test_support::host_runtime());
    let value = create_runtime_value(source.as_com_ref(), gfx.as_com_ref()).unwrap();
    let storage = value.storage.clone();
    let mut runtime: ComPtr<UiRuntimeAbi> = Runtime::from_value(value).query().unwrap();
    runtime
        .set_render_host(
            neocogi_ui::gfx::testing::host().as_com_ref(),
            neocogi_ui::gfx::testing::framebuffer().as_com_ref(),
        )
        .unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let content = ui.widgets().text_block(&"nested\n".repeat(80), TextWrapping::None).unwrap();
    let inner = ui.widgets().scroll_area(content, true).unwrap();
    let observed = inner.handle();
    let structural = observed.node_interface().unwrap().query::<IContainerLayoutAbi>().unwrap().children().unwrap();
    let identity = structural.query::<IUnknown>().unwrap().as_raw().object as usize;
    let outer = ui.widgets().window_scroll_area(inner, true).unwrap();
    let window = ui.window("nested independent scroll", RECT, outer).unwrap();
    ui.update(SIZE).unwrap();
    let children = storage.factory.children.borrow().get(&identity).unwrap().upgrade().unwrap();
    let view = children.committed_allocations()[0];
    assert_eq!((view.x, view.y), (11, 11), "nested panel places its surface inside content-local padding");
    window.close().unwrap();
}

/// Real layout, activation, and renderer vertices must agree when scrolling content gains or
/// loses bars. Inactive roots without bars must never retain a flat corner from an earlier frame.
#[test]
fn inactive_window_scroll_corner_tracks_live_bar_presence_through_rendering() {
    let atlas = crate::runtime::test_support::test_atlas();
    let mut skin = crate::runtime::test_support::test_skin(&atlas);
    skin.metrics_mut().window_scroll_layout = WindowScrollLayout::Integrated;
    skin.metrics_mut().window_border = crate::runtime::SliceInsets::uniform(6);
    skin.metrics_mut().resize_grip_frame_overlap = 4;
    skin.window_chrome_mut().show_without_activation = 0;
    let corner_color = crate::runtime::color(23, 67, 177, 255);
    crate::runtime::test_support::replace_chrome_patch(
        &mut skin,
        ChromeRole::WindowScrollCorner,
        crate::runtime::ChromeState::Base,
        crate::runtime::NinePatch::solid(corner_color),
    );
    let assets = crate::runtime::test_support::assets::export_bundle(&crate::runtime::SkinBundle::from_skin(skin)).unwrap();
    let runtime = crate::runtime::test_support::runtime_from_assets(assets.as_com_ref()).unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let content = ui.widgets().text_block("", TextWrapping::None).unwrap();
    let mut text = content.handle();
    let owner = ui.widgets().window_scroll_area(content, true).unwrap();
    let mut scroll = owner.handle();
    let window = ui.window("scrolling", Rect { x: 20, y: 20, width: 200, height: 150 }, owner).unwrap();
    window.set_options(WindowOptions::FRAME | WindowOptions::NO_TITLE).unwrap();
    let peer = ui
        .window("selected peer", Rect { x: 300, y: 20, width: 150, height: 150 }, button(&runtime))
        .unwrap();
    let (renderer, probe) = renderer();
    for (horizontal, vertical, enabled) in [
        (false, false, true),
        (false, true, true),
        (true, false, true),
        (true, true, true),
        (false, true, false),
        (false, true, true),
        (false, false, true),
    ] {
        let line = if horizontal { "width".repeat(100) } else { "row".into() };
        text.set_text(&if vertical { format!("{line}\n").repeat(80) } else { line }).unwrap();
        scroll.set_enabled(enabled).unwrap();
        for (position, inactive) in [(Point { x: 350, y: 70 }, true), (Point { x: 40, y: 50 }, false)] {
            for event in [
                UiInput::Pointer(position),
                UiInput::Down { position, buttons: 1 },
                UiInput::Up { position, buttons: 1 },
            ] {
                ui.input(event, "").unwrap();
            }
            ui.update(SIZE).unwrap();
            runtime.render(SIZE, renderer.as_com_ref()).unwrap();
            let presence = scroll.info().unwrap().visible_scrollbars;
            let colored_corner = probe
                .vertices
                .borrow()
                .iter()
                .any(|vertex| vertex.rgba == u32::from_le_bytes([23, 67, 177, 255]));
            assert_eq!(
                colored_corner,
                inactive && presence != ScrollbarPresence::None,
                "inactive={inactive}, horizontal={horizontal}, vertical={vertical}, enabled={enabled}, presence={presence:?}"
            );
        }
    }
    window.close().unwrap();
    peer.close().unwrap();
}

/// Nested wheel routing consumes movable inner scrolling and bubbles only after its range is exhausted.
#[test]
fn nested_com_scroll_areas_preserve_boundary_bubbling() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let text = ui.widgets().text_block(&"nested content\n".repeat(60), TextWrapping::None).unwrap();
    let inner_owner = ui.widgets().scroll_area(text, true).unwrap();
    let mut inner = inner_owner.handle();
    let tail = ui.widgets().text_block(&"outer content\n".repeat(60), TextWrapping::None).unwrap();
    let mut column = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    column.insert(0, inner_owner, LinearEdge::new(LayoutTrack::Fixed { extent: 110 })).unwrap();
    column.insert(1, tail, LinearEdge::new(LayoutTrack::Content)).unwrap();
    let outer_owner = ui.widgets().scroll_area(column, true).unwrap();
    let outer = outer_owner.handle();
    let window = ui.window("nested scroll", RECT, outer_owner).unwrap();
    runtime.update(SIZE).unwrap();
    assert!(inner.info().unwrap().maximum.y > 0);
    assert!(outer.info().unwrap().maximum.y > 0);
    runtime
        .input(UiInput::Pointer(Point { x: 100, y: 100 }), NcCopyFromBufferOffset::new(0, &[]))
        .unwrap();
    runtime
        .input(UiInput::Scroll(Point { x: 0, y: 20 }), NcCopyFromBufferOffset::new(0, &[]))
        .unwrap();
    runtime.update(SIZE).unwrap();
    assert!(inner.info().unwrap().requested.y > 0);
    assert_eq!(outer.info().unwrap().requested.y, 0);
    inner.scroll_to_end().unwrap();
    runtime.update(SIZE).unwrap();
    runtime
        .input(UiInput::Scroll(Point { x: 0, y: 20 }), NcCopyFromBufferOffset::new(0, &[]))
        .unwrap();
    runtime.update(SIZE).unwrap();
    let end = inner.info().unwrap();
    assert_eq!(end.requested.y, end.maximum.y);
    assert!(outer.info().unwrap().requested.y > 0);
    let (renderer, _) = renderer();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    window.close().unwrap();
}

/// Expansion input and retained child edits share real COM identities, including while the body is hidden.
#[test]
fn disclosure_com_header_controls_the_actual_body_without_a_parent_backpointer() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let disclosure_owner = ui.widgets().disclosure("Tree", DisclosureStyle::Tree, false).unwrap();
    let mut disclosure = disclosure_owner.handle();
    let mut header = disclosure.header().unwrap();
    let mut body = disclosure.body().unwrap();
    let root = disclosure.node_interface().unwrap();
    assert_eq!(root.query::<IContainerAbi>().unwrap_err(), neocogi_com_sdk::NC_E_NOINTERFACE);
    let children = root.query::<IContainerLayoutAbi>().unwrap().children().unwrap();
    assert_eq!(children.child_count().unwrap(), 2);
    assert_eq!(
        children.child(0).unwrap().query::<IUnknown>().unwrap().as_raw().object,
        header.node_interface().unwrap().query::<IUnknown>().unwrap().as_raw().object
    );
    assert_eq!(
        children.child(1).unwrap().query::<IUnknown>().unwrap().as_raw().object,
        body.node_interface().unwrap().query::<IUnknown>().unwrap().as_raw().object
    );
    let (leaf, probe) = recorded_leaf(&runtime);
    body.insert(0, leaf, LinearEdge::new(LayoutTrack::Fixed { extent: 33 })).unwrap();
    let window = ui.window("disclosure", RECT, disclosure_owner).unwrap();
    runtime.update(SIZE).unwrap();
    assert!(probe.latest.get().is_none());
    let (renderer, _) = renderer();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    // A single Tab reaches the real header. Right expands a tree even though
    // the header's preferred size and its ordinary update result do not change.
    for key in [KeyCode::Tab, KeyCode::ArrowRight] {
        runtime
            .input(
                UiInput::Key(KeyStroke {
                    key,
                    action: neocogi_ui::KeyAction::Pressed { repeat: false },
                    modifiers: 0,
                }),
                NcCopyFromBufferOffset::new(0, &[]),
            )
            .unwrap();
        runtime.update(SIZE).unwrap();
    }
    assert!(disclosure.expanded().unwrap());
    runtime.update(SIZE).unwrap();
    assert_eq!(probe.latest.get().unwrap().screen.height, 33);
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    disclosure.set_expanded(false).unwrap();
    assert_eq!(
        runtime.render(SIZE, renderer.as_com_ref()).map_err(|error| error.status),
        Err(UI_E_UPDATE_REQUIRED)
    );
    runtime.update(SIZE).unwrap();
    body.set_edge(0, LinearEdge::new(LayoutTrack::Fixed { extent: 61 })).unwrap();
    header.set_text("Longer tree label").unwrap();
    disclosure.set_expanded(true).unwrap();
    runtime.update(SIZE).unwrap();
    assert_eq!(probe.latest.get().unwrap().screen.height, 61);
    assert_eq!(header.text().unwrap(), "Longer tree label");
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    window.close().unwrap();
    assert_eq!(header.text(), Err(neocogi_com_sdk::NC_E_DROPPED));
    assert_eq!(body.children().unwrap_err(), neocogi_com_sdk::NC_E_DROPPED);
    assert_eq!(probe.closes.get(), 1);
}

/// Multiline editing uses one real text leaf; its scroll/root capabilities cannot replace that fixed content.
#[test]
fn textarea_com_preserves_inherited_editing_caret_reveal_and_fixed_content_identity() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let mut area = ui.widgets().text_area_unobserved("a☃\r\nb\r", TextWrapping::None, true).unwrap();
    assert_eq!(area.text().unwrap(), "a☃\nb\n");
    let root = area.node_interface().unwrap();
    let identity = root.query::<IUnknown>().unwrap();
    let concrete = area.as_interface().downgrade();
    assert_eq!(concrete.query::<IUnknown>().unwrap().as_raw().object, identity.as_raw().object);
    assert_eq!(root.query::<ITextEditorAbi>().unwrap_err(), neocogi_com_sdk::NC_E_NOINTERFACE);
    assert_eq!(root.query::<ScrollAreaAbi>().unwrap_err(), neocogi_com_sdk::NC_E_NOINTERFACE);
    let mut scroll = area.scrolling().unwrap();
    assert_eq!(
        scroll.node_interface().unwrap().query::<IUnknown>().unwrap().as_raw().object,
        identity.as_raw().object
    );
    let structural = root.query::<IContainerLayoutAbi>().unwrap().children().unwrap();
    assert_eq!(structural.child_count().unwrap(), 3);
    let surface = structural.child(0).unwrap().query::<IContainerLayoutAbi>().unwrap();
    let editor = surface.children().unwrap().child(0).unwrap().query::<IMultilineEditorAbi>().unwrap();
    assert_ne!(editor.query::<IUnknown>().unwrap().as_raw().object, identity.as_raw().object);
    assert_eq!(editor.query::<TextAreaAbi>().unwrap_err(), neocogi_com_sdk::NC_E_NOINTERFACE);
    area.set_cursor(3).unwrap();
    assert_eq!(area.cursor().unwrap(), 1); // A byte inside the snowman clamps to its preceding scalar boundary.
    assert_eq!(editor.cursor().unwrap(), 1);
    let area_owner = area;
    let mut area = area_owner.handle();
    let window = ui.window("editor", RECT, area_owner).unwrap();
    runtime.update(SIZE).unwrap();
    let (renderer, probe) = renderer();
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    assert!(probe.calls.get() > 0);
    runtime
        .input(
            UiInput::Key(KeyStroke {
                key: KeyCode::Tab,
                action: neocogi_ui::KeyAction::Pressed { repeat: false },
                modifiers: 0,
            }),
            NcCopyFromBufferOffset::new(0, &[]),
        )
        .unwrap();
    runtime.update(SIZE).unwrap();
    runtime.input(UiInput::Text, NcCopyFromBufferOffset::new(0, "é".as_bytes())).unwrap();
    runtime.update(SIZE).unwrap();
    assert_eq!(area.text().unwrap(), "aé☃\nb\n");
    runtime
        .input(
            UiInput::Key(KeyStroke {
                key: KeyCode::Enter,
                action: neocogi_ui::KeyAction::Pressed { repeat: false },
                modifiers: 0,
            }),
            NcCopyFromBufferOffset::new(0, &[]),
        )
        .unwrap();
    runtime.update(SIZE).unwrap();
    assert_eq!(area.text().unwrap(), "aé\n☃\nb\n");

    let document = "a moderately long line of text\n".repeat(90);
    area.set_text(&document).unwrap();
    assert_eq!(
        runtime.render(SIZE, renderer.as_com_ref()).map_err(|error| error.status),
        Err(UI_E_UPDATE_REQUIRED)
    );
    runtime.update(SIZE).unwrap();
    assert!(scroll.info().unwrap().maximum.y > 0);
    assert_eq!(scroll.info().unwrap().requested.y, scroll.info().unwrap().maximum.y);
    // Cursor-only editing returns NoChange from the text algorithm, but caret
    // reveal marks the shared scroll model and produces current parent placement.
    area.set_cursor(0).unwrap();
    assert_eq!(
        runtime.render(SIZE, renderer.as_com_ref()).map_err(|error| error.status),
        Err(UI_E_UPDATE_REQUIRED)
    );
    runtime.update(SIZE).unwrap();
    assert_eq!(scroll.info().unwrap().requested.y, 0);
    assert_eq!(area.text().unwrap(), document);
    area.set_cursor(u64::MAX).unwrap();
    runtime.update(SIZE).unwrap();
    assert_eq!(area.cursor().unwrap(), document.len() as u64);
    assert_eq!(scroll.info().unwrap().requested.y, scroll.info().unwrap().maximum.y);
    area.set_wrapping(TextWrapping::Word).unwrap();
    area.set_font_role(FontRole::Mono).unwrap();
    runtime.update(SIZE).unwrap();
    assert_eq!(editor.wrapping().unwrap(), TextWrapping::Word);
    // The composed text area forwards the same policy to its editable child.
    area.set_wrapping(TextWrapping::WordOrCharacter).unwrap();
    assert_eq!(editor.wrapping().unwrap(), TextWrapping::WordOrCharacter);
    runtime.update(SIZE).unwrap();
    assert_eq!(area.set_wrapping(TextWrapping::from_raw(255)), Err(neocogi_com_sdk::NC_E_INVALID_TAG));
    runtime.render(SIZE, renderer.as_com_ref()).unwrap();
    scroll.set_enabled(false).unwrap();
    runtime.update(SIZE).unwrap();
    assert_eq!(scroll.info().unwrap().maximum, Point::default());
    window.close().unwrap();
    assert_eq!(area.text(), Err(neocogi_com_sdk::NC_E_DROPPED));
    assert_eq!(editor.cursor(), Err(neocogi_com_sdk::NC_E_DROPPED));
    assert_eq!(scroll.info().unwrap_err(), neocogi_com_sdk::NC_E_DROPPED);
}

/// Common frame policy remains observable on the actual header object and invalidates only on edits.
#[test]
fn disclosure_headers_use_the_common_frame_policy_for_both_variants() {
    for (style, frame, defaults) in [
        (DisclosureStyle::Header, WidgetFrame::Button, WidgetOptions::FRAME),
        (DisclosureStyle::Tree, WidgetFrame::Item, WidgetOptions::NONE),
    ] {
        let runtime = runtime();
        let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
        let disclosure = ui.widgets().disclosure("Header", style, false).unwrap();
        let mut header = disclosure.header().unwrap().node_interface().unwrap();
        assert_eq!(header.properties().unwrap().frame, frame);
        assert_eq!(header.properties().unwrap().options, defaults);
        let window = ui.window("framing", RECT, disclosure).unwrap();
        let (renderer, _) = renderer();
        // The common traversal supplies the frame once; the content algorithm consumes its
        // inset rectangle. A policy change must make render wait for the new measurement.
        header.replace_flags(WidgetOptions::NONE).unwrap();
        runtime.update(SIZE).unwrap();
        runtime.render(SIZE, renderer.as_com_ref()).unwrap();
        header.replace_flags(WidgetOptions::FRAME).unwrap();
        assert_eq!(header.properties().unwrap().options, WidgetOptions::FRAME);
        assert_eq!(
            runtime.render(SIZE, renderer.as_com_ref()).map_err(|error| error.status),
            Err(UI_E_UPDATE_REQUIRED)
        );
        runtime.update(SIZE).unwrap();
        runtime.render(SIZE, renderer.as_com_ref()).unwrap();
        header.replace_flags(WidgetOptions::FRAME).unwrap();
        assert_eq!(header.take_change().unwrap(), GeometryChange::NoChange);
        window.close().unwrap();
    }
}

/// Reentrant construction rejects a peer's child edits during the host transaction.
/// Rejection preserves that peer; dropping its owner later destroys it normally.
#[test]
fn reentrant_child_clear_rejection_preserves_the_parent_and_its_children() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let mut victim = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    let retained = ui.widgets().button_unobserved("retained descendant").unwrap();
    let retained_owner = retained;
    let retained = retained_owner.handle();
    victim.insert(0, retained_owner, LinearEdge::new(LayoutTrack::Flex { weight: 1.0 })).unwrap();
    let mut unrelated = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    let (candidate, probe) = recorded_leaf(&runtime);
    *probe.clear_on_mount.borrow_mut() = Some(victim.node_interface().unwrap());
    unrelated.insert(0, candidate, LinearEdge::new(LayoutTrack::Flex { weight: 1.0 })).unwrap();
    assert_eq!(probe.clear_mount_result.get(), Some(Err(UI_E_BUSY)));
    assert!(victim.node_interface().unwrap().properties().is_ok());
    assert_eq!(retained.label().unwrap(), "retained descendant");
    let observed = victim.handle();
    drop(victim);
    assert_eq!(retained.label(), Err(neocogi_com_sdk::NC_E_DROPPED));
    assert_eq!(observed.node_interface().unwrap().properties(), Err(neocogi_com_sdk::NC_E_DROPPED));
}

/// Retained weak views cannot postpone or repeat the child destructor.
#[test]
fn dropping_a_parent_destroys_its_child_once_despite_retained_weak_views() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let mut parent = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    let (child, probe) = recorded_leaf(&runtime);
    parent.insert(0, child, LinearEdge::new(LayoutTrack::Flex { weight: 1.0 })).unwrap();
    let observed = parent.node_interface().unwrap();
    drop(parent);
    assert_eq!(observed.properties(), Err(neocogi_com_sdk::NC_E_DROPPED));
    assert_eq!(probe.closes.get(), 1);
    drop(observed);
    assert_eq!(probe.closes.get(), 1);
}

/// A captured lifetime makes COM receiver release observable without invoking a
/// mapper or application handler during terminal cleanup.
struct QueueLifetime {
    /// Independent test log retained after every widget and queue is destroyed.
    released: std::sync::mpsc::Sender<&'static str>,
    /// Which widget owned this receiver's last reference.
    label: &'static str,
}
impl Drop for QueueLifetime {
    /// Captures must be released in descendant-first order exactly once.
    fn drop(&mut self) {
        let _ = self.released.send(self.label);
    }
}

/// Idle composite fields release child queues before the parent queue exactly once;
/// cloning or dropping weak observations never affects the unique owner.
#[test]
fn idle_composite_destruction_releases_child_and_parent_queues_once() {
    for explicit in [false, true] {
        let runtime = runtime();
        let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
        let (released, observations) = std::sync::mpsc::channel();
        let mut observed = Vec::new();
        let lifetime = QueueLifetime {
            released: released.clone(),
            label: "parent",
        };
        let (send, _receive) = std::sync::mpsc::channel::<()>();
        let queue = neocogi_ui::test_event_queue!(neocogi_ui::SplitViewAbi, (), send,
            |queue, _origin, _| { queue.lifetime.released.send("unexpected post").unwrap(); }, { lifetime: QueueLifetime = lifetime })
        .unwrap();
        let mut parent = ui
            .widgets()
            .split_view_with_queue(
                SplitOptions {
                    axis: SplitAxis::Horizontal,
                    position: 30,
                    minimum_first: 0,
                    minimum_second: 0,
                    handle_width: 4,
                },
                Some(queue.as_com_ref()),
            )
            .unwrap();
        drop(queue);
        let mut children = Vec::new();
        for label in ["first", "second"] {
            let lifetime = QueueLifetime { released: released.clone(), label };
            let (send, _receive) = std::sync::mpsc::channel::<()>();
            let queue = neocogi_ui::test_event_queue!(neocogi_ui::ButtonAbi, (), send,
            |queue, _origin, _| { queue.lifetime.released.send("unexpected post").unwrap(); }, { lifetime: QueueLifetime = lifetime })
            .unwrap();
            let child = ui.widgets().button_with_queue(label, Some(queue.as_com_ref())).unwrap();
            drop(queue);
            let observed = child.handle();
            parent.insert(children.len() as u32, child).unwrap();
            children.push(observed);
        }
        drop(parent.handle());
        assert!(observations.try_recv().is_err());
        if explicit {
            let window = ui.window("owned subtree", RECT, parent).unwrap();
            window.close().unwrap();
        } else {
            drop(parent);
        }
        observed.extend(observations.try_iter());
        assert_eq!(observed, ["first", "second", "parent"]);
        for child in &children {
            assert_eq!(child.label(), Err(neocogi_com_sdk::NC_E_DROPPED));
        }
        drop(children);
        observed.extend(observations.try_iter());
        assert_eq!(observed, ["first", "second", "parent"]);
    }
}

/// A real built-in container forwards rejection through its editor and restores
/// the typed facade. Neither ABI layer may destroy the offered ancestor.
#[test]
fn forwarded_cycle_rejection_returns_a_reusable_complete_tree() {
    let runtime = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime.clone()).unwrap();
    let mut a = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    let b = ui.widgets().linear(FlowDirection::TopToBottom, CrossSize::Stretch).unwrap();
    let mut b_observer = b.handle();
    let a_observer = a.handle();
    let edge = LinearEdge::new(LayoutTrack::Content);
    a.insert(0, b, edge).unwrap();
    let (status, a) = b_observer.insert(0, a, edge).unwrap_err();
    assert_eq!(status, UI_E_OWNER);
    assert_eq!(a.children().unwrap().child_count(), Ok(1));
    assert_eq!(b_observer.children().unwrap().child_count(), Ok(0));
    // Rejection has not spent A's mount-once claim. Publish the unchanged tree.
    let window = ui.window("returned ancestor", RECT, a).unwrap();
    runtime.update(SIZE).unwrap();
    window.close().unwrap();
    assert!(!a_observer.as_interface().is_alive());
    assert!(!b_observer.as_interface().is_alive());
}

/// Deterministic responsive leaf observed only through public COM authoring contracts.
struct ResponsiveScrollLeaf {
    /// Committed content height changes only during the ordinary update phase.
    height: i32,
    /// Test-owned next height permits truthful GeometryChange notification.
    requested: Rc<Cell<i32>>,
    /// Actual foreign measurement callbacks, independent of cached resolver probes.
    measures: Rc<Cell<usize>>,
    /// A normal failed query must leave the runtime able to retry.
    fail: Rc<Cell<bool>>,
}
impl neocogi_ui::LeafContent for ResponsiveScrollLeaf {
    /// Narrow responsive content fits its width; wide content has intrinsic overflow.
    fn measure(&self, limits: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
        self.measures.set(self.measures.get() + 1);
        if self.fail.get() {
            return Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE);
        }
        Ok(Size {
            width: if limits.width.kind == LimitKind::Finite && limits.width.extent < 100 {
                limits.width.extent
            } else {
                110
            },
            height: self.height,
        })
    }
    /// Layout invalidation follows the same production content-update boundary.
    fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
        if self.height != self.requested.get() {
            self.height = self.requested.get();
            Ok(GeometryChange::Changed)
        } else {
            Ok(GeometryChange::NoChange)
        }
    }
    /// Geometry-only regression has no draw operations.
    fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
        Ok(())
    }
}

/// The actual retained H/both/V/none cycle commits Both without aborting across COM.
#[test]
fn responsive_scroll_cycle_uses_chosen_geometry_and_retained_measurement_cache() {
    let mut data = neocogi_ui::support::test_support::test_asset_data_with_font_sizes(&[("body", 10)]);
    data.tables.metrics.padding = 0;
    data.tables.metrics.scrollbar_size = 10;
    let source = data.into_bundle().unwrap();
    let gfx = neocogi_ui::support::test_support::gfx_factory(crate::runtime::test_support::host_runtime());
    let runtime = crate::runtime::create_runtime_from_assets(source.as_com_ref(), gfx.as_com_ref()).unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(runtime).unwrap();
    let requested = Rc::new(Cell::new(80));
    let measures = Rc::new(Cell::new(0));
    let fail = Rc::new(Cell::new(false));
    let content = ui
        .widgets()
        .leaf(
            ResponsiveScrollLeaf {
                height: 80,
                requested: requested.clone(),
                measures: measures.clone(),
                fail: fail.clone(),
            },
            WidgetOptions::NONE,
        )
        .unwrap();
    let mut scroll = ui.widgets().scroll_area(content, true).unwrap();
    scroll.clear_flags(WidgetOptions::FRAME).unwrap();
    let mut observed = scroll.handle();
    let window = ui.window("responsive", Rect { x: 0, y: 0, width: 100, height: 100 }, scroll).unwrap();
    window
        .set_options(WindowOptions::NO_PADDING | WindowOptions::NO_TITLE | WindowOptions::NO_RESIZE)
        .unwrap();
    let size = Size { width: 100, height: 100 };
    ui.update(size).unwrap();
    let before = observed.info().unwrap();
    assert_eq!((before.viewport.width, before.viewport.height), (100, 90));
    assert_eq!((before.maximum.x, before.maximum.y), (10, 0));
    requested.set(95);
    ui.update(size).unwrap();
    let after = observed.info().unwrap();
    assert_eq!((after.viewport.width, after.viewport.height), (90, 90));
    assert_eq!((after.maximum.x, after.maximum.y), (0, 5));
    let warmed = measures.get();
    ui.update(size).unwrap();
    observed.scroll_to_end().unwrap();
    ui.update(size).unwrap();
    assert_eq!(measures.get(), warmed, "unchanged and offset-only passes reuse the authoritative cache");
    assert_eq!(observed.info().unwrap().requested.y, 5);
    requested.set(120);
    fail.set(true);
    assert_eq!(ui.update(size), Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE));
    fail.set(false);
    ui.update(size).unwrap();
    assert!(observed.info().unwrap().maximum.y > 5);
    window.close().unwrap();
}

/// A newly visible track routes the first queued press using its placed participation.
#[test]
fn managed_scrollbar_uses_placed_eligibility_for_first_press_and_zero_range() {
    struct Content { responsive: bool }
    impl neocogi_ui::LeafContent for Content {
        fn measure(&self, limits: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            let height = if !self.responsive { 170 } else if limits.width.extent >= 100 { 101 } else { 90 };
            Ok(Size { width: 80, height })
        }
        fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    for responsive in [false, true] {
        let mut data = crate::runtime::test_support::test_asset_data_with_font_sizes(&[("body", 10)]);
        data.tables.metrics.padding = 0;
        data.tables.metrics.scrollbar_size = 12;
        let source = data.into_bundle().unwrap();
        let gfx = crate::runtime::test_support::gfx_factory(crate::runtime::test_support::host_runtime());
        let value = create_runtime_value(source.as_com_ref(), gfx.as_com_ref()).unwrap();
        let storage = value.storage.clone();
        let rt: ComPtr<UiRuntimeAbi> = Runtime::from_value(value).query().unwrap();
        let ui = neocogi_ui::nodes::bind_builtin_nodes(rt).unwrap();
        let leaf = ui.widgets().leaf(Content { responsive }, WidgetOptions::NONE).unwrap();
        let mut scroll = ui.widgets().scroll_area(leaf, true).unwrap();
        scroll.clear_flags(WidgetOptions::FRAME).unwrap();
        let mut observable = scroll.handle();
        let view = observable.node_interface().unwrap().query::<IContainerLayoutAbi>().unwrap().children().unwrap();
        let identity = view.query::<IUnknown>().unwrap().as_raw().object as usize;
        let branch = storage.factory.children.borrow().get(&identity).unwrap().upgrade().unwrap();
        let mut vertical = view.child(2).unwrap();
        let mut range = vertical.query::<neocogi_ui::abi::nodes::ScrollbarAbi>().unwrap();
        let initial_range = range.range().unwrap();
        assert_eq!(range.set_lengths(20, 100), Err(UI_E_POLICY));
        assert_eq!(range.range(), Ok(initial_range));
        let initial = Rect { x: 0, y: 0, width: 100, height: 200 };
        let window = ui.window("first track press", initial, scroll).unwrap();
        window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE).unwrap();
        let size = Size { width: 100, height: 200 };
        ui.update(size).unwrap();
        assert_eq!(observable.info().unwrap().visible_scrollbars, ScrollbarPresence::None);
        assert_eq!(branch.test_checkout().get(2).unwrap().state.participation(), crate::runtime::ChildParticipation::Hidden);

        let press = || {
            let position = Point { x: 94, y: 94 };
            ui.input(UiInput::Down { position, buttons: 1 }, "").unwrap();
            ui.input(UiInput::Up { position, buttons: 1 }, "").unwrap();
            ui.update(size).unwrap();
        };
        window.set_rect(Rect { height: 100, ..initial }).unwrap();
        press();
        let after = observable.info().unwrap();
        assert_eq!(after.visible_scrollbars, ScrollbarPresence::Vertical);
        assert_eq!((after.viewport.width, after.viewport.height), (88, 100));
        if responsive {
            assert_eq!((after.requested.y, after.maximum.y), (0, 0));
            assert_eq!(branch.test_checkout().get(2).unwrap().state.participation(), crate::runtime::ChildParticipation::Disabled);
        } else {
            assert_eq!(after.maximum.y, 70);
            assert!(after.requested.y > 0);
            assert_eq!(branch.test_checkout().get(2).unwrap().state.participation(), crate::runtime::ChildParticipation::Active);
            let applied = range.range().unwrap();
            observable.set_offset(Point { x: 0, y: 180 }).unwrap();
            assert_eq!(observable.info().unwrap().requested.y, 180);
            assert_eq!(range.range(), Ok(applied));
            vertical.set_flags(WidgetOptions::NO_INTERACT).unwrap();
            observable.set_offset(Point { x: 0, y: 0 }).unwrap();
            press();
            assert_eq!(observable.info().unwrap().requested.y, 0);
            assert!(vertical.requested_flags().unwrap().contains(WidgetOptions::NO_INTERACT));
        }
    }
}

/// Enclosing provider failure keeps scrollbar ranges, requests and allocated nodes on one old attempt.
#[test]
fn enclosing_placement_failure_preserves_public_scroll_snapshot_and_exact_retry() {
    struct Tall;
    impl neocogi_ui::LeafContent for Tall {
        fn measure(&self, _: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
            Ok(Size { width: 50, height: 300 })
        }
        fn update(&mut self, _: WidgetUpdate, _: WidgetEvent, _: &str) -> Result<GeometryChange, NcStatus> {
            Ok(GeometryChange::NoChange)
        }
        fn paint(&mut self, _: WidgetPaint, _: &mut neocogi_ui::Painter<'_>) -> Result<(), NcStatus> {
            Ok(())
        }
    }

    for failure in ["invalid parent", "later sibling"] {
        let (rt, storage) = runtime_with_child_store_access();
        let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
        let content = ui.widgets().leaf(Tall, WidgetOptions::NONE).unwrap();
        let mut owner = ui.widgets().scroll_area(content, true).unwrap();
        owner.clear_flags(WidgetOptions::FRAME).unwrap();
        let mut observed = owner.handle();
        let (mut parent, editor, probe) = container(&rt, Rc::default());
        parent.replace_flags(WidgetOptions::NONE).unwrap();
        probe.slot_height.set(Some(100));
        editor.insert(0, owner.into_interface().query::<IWidgetAbi>().unwrap()).unwrap();
        let (later, _, later_probe) = container(&rt, Rc::default());
        editor.insert(1, later).unwrap();
        let window = mount(&rt, parent).unwrap();
        window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE).unwrap();
        window.set_rect(Rect { height: 300, ..RECT }).unwrap();
        ui.update(SIZE).unwrap();
        observed.set_offset(Point { x: 0, y: 120 }).unwrap();
        ui.update(SIZE).unwrap();
        let before = observed.info().unwrap();
        assert_eq!((before.requested.y, before.maximum.y, before.viewport.height), (120, 210, 90));
        let states = Rc::new(RefCell::new(Vec::new()));
        let observations = states.clone();
        let observer = observed.clone();
        *probe.after_first_place.borrow_mut() = Some(Box::new(move || observations.borrow_mut().push(observer.info().unwrap())));
        probe.slot_height.set(Some(250));
        probe.invalid_geometry.set(failure == "invalid parent");
        later_probe.fail_place.set(failure == "later sibling");
        later_probe.child_failure.set(Some(NC_E_OUT_OF_RANGE));
        window.set_rect(Rect { height: 301, ..RECT }).unwrap();

        let expected = if failure == "invalid parent" { NC_E_INVALID_ARG } else { NC_E_OUT_OF_RANGE };
        assert_eq!(ui.update(SIZE), Err(expected));
        assert_eq!(*states.borrow(), [before]);
        assert_eq!(observed.info(), Ok(before));
        let children = hold_child_checkout(&storage, &editor);
        assert_eq!(children.get(0).unwrap().state.layout().allocation.height, 100);
        drop(children);

        // Commit an unrelated pass while the scroll subtree is hidden, then retry its exact edit.
        window.set_visibility(Visibility::Hidden).unwrap();
        let (independent, _, _) = container(&rt, Rc::default());
        let _other = mount(&rt, independent).unwrap();
        ui.update(SIZE).unwrap();
        assert_eq!(observed.info(), Ok(before));
        probe.invalid_geometry.set(false);
        later_probe.fail_place.set(false);
        window.set_visibility(Visibility::Visible).unwrap();
        ui.update(SIZE).unwrap();
        let after = observed.info().unwrap();
        assert_eq!((after.requested.y, after.maximum.y, after.viewport.height), (60, 60, 240));
        assert!(states.borrow().iter().all(|&state| state == before));
    }
}

/// A retained token used during an independent runtime's update keeps its original layout outcome.
#[test]
fn nested_runtime_commit_cannot_publish_an_outer_layout_candidate() {
    let (outer, storage) = runtime_with_child_store_access();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(outer.clone()).unwrap();
    let content = ui.widgets().text_block(&"carriage\n".repeat(50), TextWrapping::None).unwrap();
    let scroll = ui.widgets().scroll_area(content, true).unwrap();
    let observed = scroll.handle();
    let scopes = RetainedScopes::default();
    let (root, children, parent_probe) = container(&outer, scopes.clone());
    children.insert(0, scroll.into_interface().query::<IWidgetAbi>().unwrap()).unwrap();
    let window = mount(&outer, root).unwrap();
    outer.update(SIZE).unwrap();
    let previous = observed.info().unwrap();

    let nested = runtime();
    let (root, _, nested_probe) = container(&nested, Rc::default());
    let _nested_window = mount(&nested, root).unwrap();
    let nested_placed = Rc::new(Cell::new(false));
    let visited = nested_placed.clone();
    *nested_probe.measure_probe.borrow_mut() = Some(Box::new(move || {
        let (layout, scope) = scopes.borrow().last().unwrap().clone();
        layout.place_child(scope, 0, Rect { x: 0, y: 0, width: 100, height: 120 })?;
        visited.set(true);
        Ok(())
    }));
    *parent_probe.place_probe.borrow_mut() = Some(Box::new(move || {
        nested.update(SIZE)?;
        assert!(nested_placed.get());
        assert_eq!(observed.info(), Ok(previous));
        Err(NC_E_OUT_OF_RANGE)
    }));
    window.set_rect(Rect { height: RECT.height + 1, ..RECT }).unwrap();
    assert_eq!(outer.update(SIZE), Err(NC_E_OUT_OF_RANGE));
    let checkout = hold_child_checkout(&storage, &children);
    assert_eq!(checkout.get(0).unwrap().state.layout().allocation.height, 30);
}

/// Placement may release a managed controller after the pre-layout liveness check.
#[test]
fn layout_retirement_settles_before_the_next_dispatcher_visit() {
    use std::sync::mpsc::Receiver;

    #[com_object(interfaces(IApplicationDispatcher), ownership = exclusive)]
    struct RetireDuringPlacement {
        controller: Option<ComBox<IModalControllerAbi>>,
        window: ComPtr<IWindowAbi>,
        placement: Rc<ContainerProbe>,
        retired: WeakComBox<IWidgetAbi>,
        inbox: Receiver<neocogi_ui::events::EventMessage>,
        checked: Rc<Cell<bool>>,
    }

    impl IApplicationDispatcher for RetireDuringPlacement {
        fn input_boundary(&mut self, _: InputBoundary) -> Result<(), NcStatus> {
            Ok(())
        }
        fn dispatch_next(&mut self) -> Result<ApplicationDispatch, NcStatus> {
            if let Some(controller) = self.controller.take() {
                *self.placement.place_probe.borrow_mut() = Some(Box::new(move || {
                    drop(controller);
                    Ok(())
                }));
                self.window.set_rect(Rect { height: RECT.height + 1, ..RECT })?;
                return Ok(ApplicationDispatch::PendingChangesApplied);
            }
            if !self.checked.replace(true) {
                assert!(!self.retired.is_alive());
                let receipt = self.inbox.try_recv().unwrap();
                assert!(receipt.query::<IWindowDestroyedEventAbi>()?.is_some());
            }
            Ok(ApplicationDispatch::Idle)
        }
    }

    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let (root, _, placement) = container(&rt, Rc::default());
    let window = mount(&rt, root).unwrap();
    let (queue, inbox) = neocogi_ui::events::channel();
    let (controller, retired) = super::tooltips::hidden_dialog(&ui, &rt, window.as_com_ref(), queue.as_com_ref());
    ui.update(SIZE).unwrap();
    assert!(retired.is_alive());
    let checked = Rc::new(Cell::new(false));
    let driver = RetireDuringPlacement { controller: Some(controller), window, placement, retired, inbox, checked: checked.clone() };
    let dispatcher = RetireDuringPlacement::into_box(driver).query::<IApplicationDispatcherAbi>().unwrap();
    ui.update_with_events(SIZE, dispatcher.as_com_ref()).unwrap();
    assert!(checked.get());
}

/// A new measurement can be retained after an abort without validating the old placement.
#[test]
fn same_allocation_retries_placement_after_new_skin_measurement_survives_an_abort() {
    let (rt, _) = runtime_with_child_store_access();
    let mut rt = rt;
    rt.set_render_host(
        neocogi_ui::gfx::testing::host().as_com_ref(),
        neocogi_ui::gfx::testing::framebuffer().as_com_ref(),
    ).unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let content = ui.widgets().text_block(&"line\n".repeat(70), TextWrapping::None).unwrap();
    let mut scroll = ui.widgets().scroll_area(content, true).unwrap();
    scroll.clear_flags(WidgetOptions::FRAME).unwrap();
    let observed = scroll.handle();
    let (parent, editor, probe) = container(&rt, Rc::default());
    probe.slot_height.set(Some(100));
    editor.insert(0, scroll.into_interface().query::<IWidgetAbi>().unwrap()).unwrap();
    let _first = mount(&rt, parent).unwrap();
    let (later, _, failing) = container(&rt, Rc::default());
    let _later = mount(&rt, later).unwrap();
    rt.update(SIZE).unwrap();
    let previous = observed.info().unwrap();
    assert_eq!(previous.viewport.height, 90);

    let base = rt.assets().unwrap();
    let mut data = neocogi_ui::assets::AssetData::read(base.as_com_ref()).unwrap();
    data.tables.metrics.padding = 1;
    let assets = data.into_revision(base.as_com_ref()).unwrap();
    rt.install_assets(assets.as_com_ref()).unwrap();
    failing.fail_place.set(true);
    assert_eq!(rt.update(SIZE), Err(NC_E_INVALID_ARG));
    assert_eq!(observed.info(), Ok(previous));
    failing.fail_place.set(false);
    rt.update(SIZE).unwrap();
    assert_eq!(observed.info().unwrap().viewport.height, 98);
}

/// A provider's one-shot dependency invalidation remains effective after a later root fails.
#[test]
fn one_shot_child_placement_invalidation_survives_an_enclosing_abort() {
    let (rt, storage) = runtime_with_child_store_access();
    let (parent, children, probe) = container(&rt, Rc::default());
    let (nested, content, nested_probe) = container(&rt, Rc::default());
    content.insert(0, button(&rt).query::<IWidgetAbi>().unwrap()).unwrap();
    children.insert(0, nested).unwrap();
    let first = mount(&rt, parent).unwrap();
    let (later, _, failing) = container(&rt, Rc::default());
    let last = mount(&rt, later).unwrap();
    rt.update(SIZE).unwrap();
    let leaf_x = || hold_child_checkout(&storage, &content).get(0).unwrap().state.layout().allocation.x;
    assert_eq!(leaf_x(), 0);

    nested_probe.padding.set(4);
    probe.child_placement_changed.set(true);
    first.set_rect(Rect { x: RECT.x + 1, ..RECT }).unwrap();
    last.set_rect(Rect { x: RECT.x + 1, ..RECT }).unwrap();
    failing.fail_place.set(true);
    assert_eq!(rt.update(SIZE), Err(NC_E_INVALID_ARG));
    assert_eq!(leaf_x(), 0);
    assert!(!probe.child_placement_changed.get());

    failing.fail_place.set(false);
    rt.update(SIZE).unwrap();
    assert_eq!(leaf_x(), 4);
}

/// The surface journal restores ordinary window geometry and a menu thumb gesture on abort.
#[test]
fn failed_later_surface_preserves_earlier_window_and_menu_placement() {
    let (rt, storage) = runtime_with_child_store_access();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let text = ui.widgets().text_block("one", TextWrapping::None).unwrap();
    let mut editing = text.handle();
    let window = ui.window("first surface", RECT, text).unwrap();
    window.set_layer(0).unwrap();
    window.set_options(WindowOptions::AUTO_HEIGHT | WindowOptions::NO_TITLE).unwrap();
    let (later, _, failing) = container(&rt, Rc::default());
    let later = mount(&rt, later).unwrap();
    let menus = ui.menus().unwrap();
    let entries = menus.create("commands").unwrap();
    for _ in 0..40 {
        entries.item("long item").unwrap();
    }
    let mut popup = menus.popup(window.as_com_ref(), &entries).unwrap();
    popup.show_at(Rect { x: 70, y: 40, width: 90, height: 20 }).unwrap();
    ui.update(SIZE).unwrap();
    let before = window.snapshot().unwrap().rect;
    let popup_rect = || storage.context().unwrap().window_manager.test_popup_rects()[0];
    let before_popup = crate::runtime::boundary::copied_rect(popup_rect());
    let gesture = || storage.context().unwrap().window_manager.test_active_popup_gesture();
    let thumb = Point { x: before_popup.x + before_popup.width - 4, y: before_popup.y + 4 };
    ui.input(UiInput::Down { position: thumb, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(gesture().intersects(crate::runtime::MouseButton::LEFT));
    let tentative = Size { height: SIZE.height / 2, ..SIZE };

    editing.set_text("one\ntwo\nthree").unwrap();
    later.set_rect(Rect { x: RECT.x + 1, ..RECT }).unwrap();
    failing.fail_place.set(true);
    assert_eq!(ui.update(tentative), Err(NC_E_INVALID_ARG));
    assert_eq!(window.snapshot().unwrap().rect, before);
    assert_eq!(crate::runtime::boundary::copied_rect(popup_rect()), before_popup);
    assert!(gesture().intersects(crate::runtime::MouseButton::LEFT));

    failing.fail_place.set(false);
    ui.update(tentative).unwrap();
    assert!(window.snapshot().unwrap().rect.height > before.height);
    assert!(popup_rect().height < before_popup.height);
    assert!(gesture().is_empty());
}

/// A discarded popup placement leaves its one-shot focus request for the successful retry.
#[test]
fn later_surface_failure_does_not_consume_popup_initial_focus() {
    let (rt, storage) = runtime_with_child_store_access();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let parent = ui.window("owner", RECT, ui.widgets().button_unobserved("owner").unwrap()).unwrap();
    parent.set_layer(0).unwrap();
    let (later, _, failing) = container(&rt, Rc::default());
    let _later = mount(&rt, later).unwrap();
    let text = ui.widgets().textbox_unobserved("initial").unwrap();
    let editor = text.handle();
    let mut popup = ui.popup(parent.as_com_ref(), "edit", text).unwrap();
    popup.show_at(Rect { x: 70, y: 50, width: 150, height: 30 }).unwrap();
    let pending = || storage.context().unwrap().window_manager.test_popup_focus_pending();
    assert!(pending());
    failing.fail_place.set(true);
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
    assert!(pending());

    failing.fail_place.set(false);
    ui.input(UiInput::Text, "+").unwrap();
    ui.update(SIZE).unwrap();
    assert!(!pending());
    assert!(editor.text().unwrap().contains('+'));
}

/// Changed menu metrics must preserve reveal across abort only for a previously visible row.
#[test]
fn menu_reveals_previously_visible_selection_after_failed_metric_change() {
    for wheel_away in [false, true] {
        let (mut rt, storage) = runtime_with_child_store_access();
        rt.set_render_host(
            neocogi_ui::gfx::testing::host().as_com_ref(),
            neocogi_ui::gfx::testing::framebuffer().as_com_ref(),
        ).unwrap();
        let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
        let window = ui.window("owner", RECT, ui.widgets().button_unobserved("owner").unwrap()).unwrap();
        window.set_layer(0).unwrap();
        let (later, _, failing) = container(&rt, Rc::default());
        let _later = mount(&rt, later).unwrap();
        let menus = ui.menus().unwrap();
        let rows = menus.create("context").unwrap();
        for _ in 0..60 {
            rows.item("row").unwrap();
        }
        let mut popup = menus.popup(window.as_com_ref(), &rows).unwrap();
        popup.show_at(Rect { x: 70, y: 40, width: 100, height: 20 }).unwrap();
        ui.input(UiInput::Key(KeyStroke {
            key: KeyCode::End,
            action: neocogi_ui::KeyAction::Pressed { repeat: false },
            modifiers: 0,
        }), "").unwrap();
        ui.update(SIZE).unwrap();
        let visible = || storage.context().unwrap().window_manager.test_popup_selected_row_visible();
        assert!(visible());
        if wheel_away {
            let rect = storage.context().unwrap().window_manager.test_popup_rects()[0];
            ui.input(UiInput::Pointer(Point { x: rect.x + 5, y: rect.y + 5 }), "").unwrap();
            ui.input(UiInput::Scroll(Point { x: 0, y: -20000 }), "").unwrap();
            ui.update(SIZE).unwrap();
            assert!(!visible());
        }

        let base = rt.assets().unwrap();
        let mut data = neocogi_ui::assets::AssetData::read(base.as_com_ref()).unwrap();
        data.tables.metrics.padding = 14;
        let assets = data.into_revision(base.as_com_ref()).unwrap();
        rt.install_assets(assets.as_com_ref()).unwrap();
        failing.fail_place.set(true);
        assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
        failing.fail_place.set(false);
        ui.update(SIZE).unwrap();
        assert_eq!(visible(), !wheel_away);
    }
}

/// A late failure preserves the rich editor's previous scroll and retry reveals the caret.
#[test]
fn rich_editor_caret_reveal_survives_a_later_surface_failure() {
    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let body = "one two three four five six seven eight nine ten\n".repeat(45);
    let spans = [neocogi_ui::TextStyleSpan {
        end_byte: body.len() as u64,
        style: neocogi_ui::TextStyle {
            font: neocogi_ui::TextFont::Theme(neocogi_ui::FontRole::Body),
            foreground: neocogi_ui::TextForeground::Theme,
            background: neocogi_ui::TextBackground::None,
            underline: false,
        },
    }];
    let owner = ui.widgets().rich_text_area(&body, &spans, &[], TextWrapping::Word, true, None).unwrap();
    let mut editor = owner.handle();
    let scroll = editor.scrolling().unwrap();
    let window = ui.window("rich", RECT, owner).unwrap();
    window.set_layer(0).unwrap();
    let (later, _, failure) = container(&rt, Rc::default());
    let later = mount(&rt, later).unwrap();
    editor.as_interface_mut().set_selection(neocogi_ui::TextSelection { anchor_byte: 0, caret_byte: 0 }).unwrap();
    ui.update(SIZE).unwrap();
    let before = scroll.info().unwrap();
    assert_eq!(before.requested.y, 0);

    let end = body.len() as u64;
    editor.as_interface_mut().set_selection(neocogi_ui::TextSelection { anchor_byte: end, caret_byte: end }).unwrap();
    window.set_rect(Rect { width: 180, ..RECT }).unwrap();
    later.set_rect(Rect { x: RECT.x + 1, ..RECT }).unwrap();
    failure.fail_place.set(true);
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
    assert_eq!(scroll.info(), Ok(before));

    failure.fail_place.set(false);
    ui.update(SIZE).unwrap();
    let after = scroll.info().unwrap();
    assert!(after.viewport.width < before.viewport.width);
    assert!(after.maximum.y > before.maximum.y);
    assert_eq!(after.requested.y, after.maximum.y);
}

/// Down moves one viewport-wrapped row even when a long word creates horizontal overflow.
#[test]
fn plain_text_navigation_uses_viewport_wrap_with_wide_virtual_content() {
    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt).unwrap();
    let first = "W".repeat(200);
    let body = format!("{first}\n{}\nlast", "aa ".repeat(80));
    let area = ui.widgets().text_area_with_queue(&body, TextWrapping::Word, true, None).unwrap();
    let mut editor = area.handle();
    let scrolling = editor.scrolling().unwrap();
    let window = ui.window("plain", Rect { width: 120, ..RECT }, area).unwrap();
    let input_key = |key| {
        ui.input(UiInput::Key(KeyStroke { key, action: KeyAction::Pressed { repeat: false }, modifiers: 0 }), "").unwrap();
        ui.update(SIZE).unwrap();
    };
    input_key(KeyCode::Tab);
    let second = first.len() as u64 + 1;
    editor.as_interface_mut().set_cursor(second).unwrap();
    input_key(KeyCode::ArrowDown);
    assert!(scrolling.info().unwrap().maximum.x > 0);
    let cursor = editor.as_interface().cursor().unwrap();
    assert!(cursor > second && cursor < second + 80, "cursor at {cursor} must move one viewport-wrapped row");
    window.close().unwrap();
}

/// Both nested frames reduce the same width for measurement and editing.
#[test]
fn plain_text_wrap_includes_frames_on_its_surface_and_editor() {
    let rt = framed_runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let body = "aa ".repeat(15);
    let mut owner = ui.widgets().text_area_with_queue(&body, TextWrapping::Word, true, None).unwrap();
    owner.clear_flags(WidgetOptions::FRAME).unwrap();
    let mut editor = owner.handle();
    let view = owner.node_interface().unwrap().query::<IContainerLayoutAbi>().unwrap().children().unwrap();
    let mut surface = view.child(0).unwrap();
    surface.set_flags(WidgetOptions::FRAME).unwrap();
    let nested = surface.query::<IContainerLayoutAbi>().unwrap().children().unwrap();
    let mut text = nested.child(0).unwrap();
    let assets = rt.assets().unwrap();
    let imported = crate::runtime::assets::ImportedAssets::read(assets.as_com_ref(), None).unwrap();
    let atlas = imported.bundle().atlas();
    let skin = imported.bundle().skin();
    let font = skin.resolve_font(atlas, &crate::runtime::FontRef::Role(crate::runtime::FontRole::Body));
    let first_end = |width| crate::support::text_layout::build_text_lines(&body, crate::support::text_layout::TextWrap::Word, width, font, atlas)[0].end as u64;
    let (width, expected) = (50..=90).find_map(|width| {
        let constrained = first_end(width - 12);
        (constrained != first_end(width) && constrained != first_end(width - 6)).then_some((width, constrained))
    }).expect("fixture provides a boundary for both three-pixel frame edges");
    let (mut parent, children, probe) = container(&rt, Rc::default());
    parent.replace_flags(WidgetOptions::NONE).unwrap();
    probe.slot_height.set(Some(350));
    children.insert(0, owner.into_interface().query::<IWidgetAbi>().unwrap()).unwrap();
    let window = mount(&rt, parent).unwrap();
    window.set_rect(Rect { width, height: 350, ..RECT }).unwrap();
    window.set_options(WindowOptions::NO_TITLE | WindowOptions::NO_PADDING | WindowOptions::NO_RESIZE).unwrap();
    // Keep the selected window wide enough vertically that scrollbar fitting does not affect the
    // distinct one-frame and two-frame line-break controls.
    ui.update(SIZE).unwrap();
    assert_eq!(editor.scrolling().unwrap().info().unwrap().viewport.width, width);
    let key = |key| {
        ui.input(UiInput::Key(KeyStroke { key, action: KeyAction::Pressed { repeat: false }, modifiers: 0 }), "").unwrap();
        ui.input(UiInput::Key(KeyStroke { key, action: KeyAction::Released, modifiers: 0 }), "").unwrap();
        ui.update(SIZE).unwrap();
    };
    key(KeyCode::Tab);
    editor.as_interface_mut().set_cursor(0).unwrap();
    *probe.update_probe.borrow_mut() = Some(Box::new(move || text.set_flags(WidgetOptions::FRAME)));
    key(KeyCode::End);
    assert_eq!(editor.as_interface().cursor(), Ok(first_end(width - 6)));
    editor.as_interface_mut().set_cursor(0).unwrap();
    key(KeyCode::End);
    assert_eq!(editor.as_interface().cursor(), Ok(expected));
}

/// A refused dismissal consumes the outside press before the revealed filter can run.
#[test]
fn rejected_outside_press_settles_dismissal_and_filters_only_its_button() {
    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let (mut widget, _, probe) = container(&rt, Rc::default());
    widget.replace_flags(WidgetOptions::NONE).unwrap();
    probe.input.set(true);
    let window = mount(&rt, widget).unwrap();

    let dismissals = Rc::new(Cell::new(0));
    let (sender, _messages) = std::sync::mpsc::channel();
    let receiver = neocogi_ui::test_event_queue!(
        IPopupAbi, (), sender, |queue, _origin, event| {
            event.query_ref::<IPopupDismissedEventAbi>()?;
            queue.calls.set(queue.calls.get() + 1);
            Err::<(), _>(NC_E_INVALID_ARG)?;
        }, { calls: Rc<Cell<usize>> = dismissals.clone() }
    ).unwrap();
    let menus = ui.menus().unwrap();
    let builder = menus.create("Context").unwrap();
    builder.item("Action").unwrap();
    let mut popup = menus.popup_with_queue(window.as_com_ref(), &builder, Some(receiver.as_com_ref())).unwrap();
    popup.show_at(Rect { x: 180, y: 60, width: 20, height: 20 }).unwrap();
    ui.update(SIZE).unwrap();

    // The compact menu handles right down without capturing it. The failed outside left press
    // must leave that independent physical button available for delivery to the revealed body.
    ui.input(UiInput::Down { position: Point { x: 190, y: 68 }, buttons: 2 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(popup.visibility(), Ok(Visibility::Visible));
    probe.delivered.borrow_mut().clear();
    probe.filtered.borrow_mut().clear();

    let outside = Point { x: 70, y: 140 };
    let continuation = Point { x: 75, y: 145 };
    ui.input(UiInput::Down { position: outside, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Pointer(continuation), "").unwrap();
    ui.input(UiInput::Up { position: continuation, buttons: 3 }, "").unwrap();
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
    assert_eq!(popup.visibility(), Ok(Visibility::Hidden));
    assert_eq!(dismissals.get(), 1);
    assert!(probe.filtered.borrow().is_empty());
    assert!(probe.delivered.borrow().is_empty());

    ui.update(SIZE).unwrap();
    let delivered = probe.delivered.borrow();
    assert!(delivered.iter().any(|event| matches!(event, WidgetEvent::Drag { buttons: 2, .. })));
    assert!(delivered.iter().any(|event| matches!(event, WidgetEvent::Up { buttons: 2, .. })));
    assert!(!delivered.iter().any(|event| matches!(event, WidgetEvent::Drag { buttons, .. } | WidgetEvent::Up { buttons, .. } if buttons & 1 != 0)));
    assert_eq!(dismissals.get(), 1);
}

/// Filter rejection stops routing before bubbling and ordinary update, and abandons the press.
#[test]
fn container_filter_error_precedes_other_callbacks_and_retires_press() {
    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let (mut parent, editor, parent_probe) = container(&rt, Rc::default());
    let (mut child, _, child_probe) = container(&rt, Rc::default());
    parent.replace_flags(WidgetOptions::NONE).unwrap();
    child.replace_flags(WidgetOptions::NONE).unwrap();
    editor.insert(0, child).unwrap();
    parent_probe.input.set(true);
    child_probe.input.set(true);
    let _window = mount(&rt, parent).unwrap();
    ui.update(SIZE).unwrap();

    let pos = Point { x: 70, y: 57 };
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(child_probe.filtered.borrow().iter().any(|event| matches!(event, WidgetEvent::Move { .. })));
    parent_probe.filtered.borrow_mut().clear();
    parent_probe.delivered.borrow_mut().clear();
    child_probe.filtered.borrow_mut().clear();
    child_probe.delivered.borrow_mut().clear();
    child_probe.filter_failure.set(Some(NC_E_INVALID_ARG));
    parent_probe.update_failure.set(Some(neocogi_com_sdk::NC_E_OUT_OF_RANGE));

    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
    assert!(matches!(child_probe.filtered.borrow().as_slice(), [WidgetEvent::Down { buttons: 1, .. }]));
    assert!(child_probe.delivered.borrow().is_empty());
    assert!(parent_probe.filtered.borrow().is_empty());
    assert!(parent_probe.delivered.borrow().is_empty());

    // A later motion and release after rejected admission never reach the widgets. The first
    // retry can still encounter the deliberately separate ordinary update error.
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(UiInput::Up { position: pos, buttons: 1 }, "").unwrap();
    assert_eq!(ui.update(SIZE), Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE));
    ui.update(SIZE).unwrap();
    for probe in [&parent_probe, &child_probe] {
        assert!(!probe.delivered.borrow().iter().any(|event| matches!(event, WidgetEvent::Drag { .. } | WidgetEvent::Up { .. })));
    }

    // A non-GRAB_SCROLL child must not run its filter for wheel input. A fresh press rearms
    // that button, and a successful false result still bubbles to the structural ancestor.
    child_probe.filter_failure.set(Some(NC_E_INVALID_ARG));
    ui.input(UiInput::Scroll(Point { x: 0, y: 5 }), "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(child_probe.filter_failure.take(), Some(NC_E_INVALID_ARG));
    child_probe.decline_input.set(true);
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert!(parent_probe.delivered.borrow().iter().any(|event| matches!(event, WidgetEvent::Down { buttons: 1, .. })));

    // A release for a different button still runs the filter even when it hits the capture owner.
    ui.input(UiInput::Down { position: Point { x: 500, y: 300 }, buttons: 2 }, "").unwrap();
    ui.update(SIZE).unwrap();
    parent_probe.filter_failure.set(Some(NC_E_INVALID_ARG));
    ui.input(UiInput::Up { position: pos, buttons: 2 }, "").unwrap();
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));

    // The actual captured continuation bypasses the same failing policy.
    parent_probe.filter_failure.set(Some(NC_E_INVALID_ARG));
    ui.input(UiInput::Pointer(pos), "").unwrap();
    ui.input(UiInput::Up { position: pos, buttons: 1 }, "").unwrap();
    ui.update(SIZE).unwrap();
    assert_eq!(parent_probe.filter_failure.take(), Some(NC_E_INVALID_ARG));
    assert!(parent_probe.delivered.borrow().iter().any(|event| matches!(event, WidgetEvent::Up { buttons: 1, .. })));
}

/// Attachment callbacks cannot route input while their parent's child store is checked out.
#[test]
fn reentrant_child_mount_rejects_update_before_consuming_queued_press() {
    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let (mut parent, editor, parent_probe) = container(&rt, Rc::default());
    parent.replace_flags(WidgetOptions::NONE).unwrap();
    parent_probe.input.set(true);
    let _window = mount(&rt, parent).unwrap();
    ui.update(SIZE).unwrap();
    parent_probe.delivered.borrow_mut().clear();

    let pos = Point { x: 70, y: 57 };
    ui.input(UiInput::Down { position: pos, buttons: 1 }, "").unwrap();
    let (child, _, child_probe) = container(&rt, Rc::default());
    *child_probe.mount_update.borrow_mut() = Some(rt.clone());
    editor.insert(0, child).unwrap();
    assert!(child_probe.mount_update.borrow().is_none());
    assert!(parent_probe.delivered.borrow().is_empty());

    ui.update(SIZE).unwrap();
    assert!(parent_probe.delivered.borrow().iter().any(|event| matches!(event, WidgetEvent::Down { buttons: 1, .. })));
}

/// An outer COM layout provider cannot swallow a child error or continue to a sibling.
#[test]
fn layout_scope_keeps_first_child_failure_across_provider_results() {
    for measuring in [true, false] {
        for output in [FailedChildOutput::Success, FailedChildOutput::LaterError, FailedChildOutput::InvalidGeometry] {
            let rt = runtime();
            let (parent, editor, parent_probe) = container(&rt, Rc::default());
            let (child, _, child_probe) = container(&rt, Rc::default());
            let (sibling, _, sibling_probe) = container(&rt, Rc::default());
            child_probe.fail_measure.set(measuring);
            child_probe.fail_place.set(!measuring);
            child_probe.child_failure.set(Some(neocogi_com_sdk::NC_E_DROPPED));
            parent_probe.failed_child_output.set(Some(output));
            editor.insert(0, child).unwrap();
            editor.insert(1, sibling).unwrap();
            let _window = mount(&rt, parent).unwrap();

            assert_eq!(rt.update(SIZE), Err(neocogi_com_sdk::NC_E_DROPPED));
            assert_eq!(parent_probe.failed_child_overrides.get(), 1);
            if measuring {
                assert_eq!(sibling_probe.measures.get(), 0);
            }
            assert_eq!(sibling_probe.placements.get(), 0);
            child_probe.fail_measure.set(false);
            child_probe.fail_place.set(false);
            rt.update(SIZE).unwrap();
            assert!(sibling_probe.placements.get() > 0);
        }
    }
}

/// Starts a generated runtime with access to the private child store for fault injection.
fn runtime_with_child_store_access() -> (ComPtr<UiRuntimeAbi>, Rc<RuntimeStorage>) {
    let source = crate::runtime::test_support::test_asset_data_with_font_sizes(&[("body", 10)]).into_bundle().unwrap();
    let gfx = crate::runtime::test_support::gfx_factory(crate::runtime::test_support::host_runtime());
    let value = create_runtime_value(source.as_com_ref(), gfx.as_com_ref()).unwrap();
    let storage = value.storage.clone();
    let rt: ComPtr<UiRuntimeAbi> = Runtime::from_value(value).query().unwrap();
    (rt, storage)
}

/// Holds one native subtree checkout without installing a topology permit.
fn hold_child_checkout(storage: &RuntimeStorage, editor: &neocogi_com_sdk::WeakComBox<IChildrenEditorAbi>) -> crate::runtime::ui_node::child_store::ChildTransaction {
    let view = editor.view().unwrap();
    let identity = view.query::<IUnknown>().unwrap().as_raw().object as usize;
    let branch = storage.factory.children.borrow().get(&identity).unwrap().upgrade().unwrap();
    branch.test_checkout()
}

/// A failed collection stops before a later provider and preserves already drained ancestry for retry.
#[test]
fn dirty_collection_stops_at_busy_branch_and_retries_earlier_change() {
    let (rt, storage) = runtime_with_child_store_access();
    let (parent, editor, parent_probe) = container(&rt, Rc::default());
    let (first, first_editor, first_probe) = container(&rt, Rc::default());
    let (busy, busy_editor, _) = container(&rt, Rc::default());
    let (last, last_editor, last_probe) = container(&rt, Rc::default());
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let textbox = ui.widgets().textbox_unobserved("editable").unwrap();
    let textbox_handle = textbox.handle();
    last_editor.insert(0, textbox.into_interface().query::<IWidgetAbi>().unwrap()).unwrap();
    editor.insert(0, first).unwrap();
    editor.insert(1, busy).unwrap();
    editor.insert(2, last).unwrap();
    let window = mount(&rt, parent).unwrap();
    rt.update(SIZE).unwrap();
    let widget = textbox_handle.node_interface().unwrap();
    window.focus_widget(widget.as_com_ref()).unwrap();
    rt.update(SIZE).unwrap();
    let area = rt.text_input_area().unwrap();
    assert!(matches!(area, TextInputArea::Area(_)));

    let checkout = hold_child_checkout(&storage, &busy_editor);
    assert_eq!(rt.text_input_area(), Err(UI_E_BUSY));
    assert_eq!(window.focus_widget(widget.as_com_ref()), Err(UI_E_BUSY));
    // The previous observation may have marked a retry. Collection now also has an earlier
    // geometry mutation to drain before failing.
    let previous_change_reads = (first_probe.change_reads.get(), last_probe.change_reads.get());
    let previous_measures = (parent_probe.measures.get(), first_probe.measures.get());
    first_editor.insert(0, button(&rt).query::<IWidgetAbi>().unwrap()).unwrap();

    assert_eq!(rt.update(SIZE), Err(UI_E_BUSY));
    assert_eq!(first_probe.change_reads.get(), previous_change_reads.0 + 1);
    assert_eq!(last_probe.change_reads.get(), previous_change_reads.1);
    assert_eq!((parent_probe.measures.get(), first_probe.measures.get()), previous_measures);

    drop(checkout);
    rt.update(SIZE).unwrap();
    assert!(last_probe.change_reads.get() > previous_change_reads.1);
    assert!(parent_probe.measures.get() > previous_measures.0);
    assert!(first_probe.measures.get() > previous_measures.1);
    assert_eq!(rt.text_input_area(), Ok(area));
}

/// Popup hide owns the committed result, its mandatory receipt, and surviving focus on retry.
#[test]
fn popup_hide_settles_busy_survivor_focus_without_losing_its_receipt_or_restore_hint() {
    let (rt, storage) = runtime_with_child_store_access();
    let (parent, editor, _) = container(&rt, Rc::default());
    let (first, first_editor, _) = container(&rt, Rc::default());
    editor.insert(0, first).unwrap();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let textbox = ui.widgets().textbox_unobserved("survives").unwrap();
    let textbox_handle = textbox.handle();
    editor.insert(1, textbox.into_interface().query::<IWidgetAbi>().unwrap()).unwrap();
    let window = mount(&rt, parent).unwrap();
    rt.update(SIZE).unwrap();
    window.focus_widget(textbox_handle.node_interface().unwrap().as_com_ref()).unwrap();
    rt.update(SIZE).unwrap();
    let area = rt.text_input_area().unwrap();
    assert!(matches!(area, TextInputArea::Area(_)));

    let dismissals = Rc::new(Cell::new(0));
    let (sender, _) = std::sync::mpsc::channel();
    let receiver = neocogi_ui::test_event_queue!(
        IPopupAbi, (), sender, |queue, _origin, event| {
            event.query_ref::<IPopupDismissedEventAbi>()?;
            queue.calls.set(queue.calls.get() + 1);
            Err::<(), _>(NC_E_INVALID_ARG)?;
        }, { calls: Rc<Cell<usize>> = dismissals.clone() }
    ).unwrap();
    let mut popup = ui.popup_with_queue(window.as_com_ref(), "choice", ui.widgets().button_unobserved("action").unwrap(), Some(receiver.as_com_ref())).unwrap();
    popup.show_at(Rect { x: 180, y: 60, width: 20, height: 20 }).unwrap();
    rt.update(SIZE).unwrap();
    assert_eq!(rt.text_input_area(), Ok(TextInputArea::None));

    let checkout = hold_child_checkout(&storage, &first_editor);
    assert_eq!(popup.hide(), Err(UI_E_BUSY));
    assert_eq!(popup.visibility(), Ok(Visibility::Hidden));
    assert_eq!(dismissals.get(), 1);
    drop(checkout);

    rt.update(SIZE).unwrap();
    assert_eq!(rt.text_input_area(), Ok(area));
    assert_eq!(popup.hide(), Ok(()));
    assert_eq!(dismissals.get(), 1);
}

/// A rejected mount leaves the frame, focused sibling, and offered owner intact.
#[test]
fn topology_admission_rejects_engine_access_during_root_and_child_mounts() {
    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let (parent, children, _) = container(&rt, Rc::default());
    let textbox = ui.widgets().textbox_unobserved("kept").unwrap();
    let text = textbox.handle();
    children.insert(0, textbox.into_interface().query::<IWidgetAbi>().unwrap()).unwrap();
    let window = mount(&rt, parent).unwrap();
    let (other, _, _) = container(&rt, Rc::default());
    let other = mount(&rt, other).unwrap();
    window.raise().unwrap();
    rt.update(SIZE).unwrap();
    window.focus_widget(text.node_interface().unwrap().as_com_ref()).unwrap();
    ui.input(
        UiInput::Key(KeyStroke {
            key: KeyCode::End,
            action: neocogi_ui::KeyAction::Pressed { repeat: false },
            modifiers: 0,
        }),
        "",
    )
    .unwrap();
    rt.update(SIZE).unwrap();
    let area = rt.text_input_area().unwrap();
    assert!(matches!(area, TextInputArea::Area(_)));

    for as_root in [false, true] {
        let (widget, _, probe) = container(&rt, Rc::default());
        let identity = widget.as_com_ref().as_raw().object;
        let inner_rt = rt.clone();
        let focused = window.clone();
        let unrelated = other.clone();
        let (nested, _, _) = container(&rt, Rc::default());
        let manager = rt.query::<IWindowManagerAbi>().unwrap();
        *probe.mount_probe.borrow_mut() = Some(Box::new(move || {
            assert_eq!(focused.raise(), Err(UI_E_BUSY));
            assert_eq!(unrelated.close(), Err(UI_E_BUSY));
            assert_eq!(inner_rt.close(), Err(UI_E_BUSY));
            let identity = nested.as_com_ref().as_raw().object;
            let title = NcCopyFromBufferOffset::new(0, b"nested");
            let events = EventBinding::Unobserved;
            let unobserved = || neocogi_com_sdk::NcValueRef::new(&events).unwrap();
            let invalid = Rect { width: -1, ..RECT };
            let (status, nested) = manager.create_window(title, invalid, nested, unobserved()).unwrap_err();
            assert_eq!(status, NC_E_INVALID_ARG);
            assert_eq!(nested.as_com_ref().as_raw().object, identity);
            let (status, nested) = manager.create_window(title, RECT, nested, unobserved()).unwrap_err();
            assert_eq!(status, UI_E_BUSY);
            assert_eq!(nested.as_com_ref().as_raw().object, identity);
            assert_eq!(inner_rt.text_input_area(), Err(UI_E_BUSY));
            let (renderer, backend) = renderer();
            assert_eq!(inner_rt.render(SIZE, renderer.as_com_ref()).map_err(|error| error.status), Err(UI_E_BUSY));
            assert_eq!(backend.calls.get(), 0);
            assert_eq!(
                inner_rt.input(UiInput::Text, NcCopyFromBufferOffset::new(0, b"discarded")),
                Err(UI_E_BUSY)
            );
            Err(NC_E_OUT_OF_RANGE)
        }));

        let (error, returned) = if as_root {
            rt.query::<IWindowManagerAbi>()
                .unwrap()
                .create_window(
                    NcCopyFromBufferOffset::new(0, b"rejected"),
                    RECT,
                    widget,
                    neocogi_com_sdk::NcValueRef::new(&EventBinding::Unobserved).unwrap(),
                )
                .unwrap_err()
        } else {
            children.insert(1, widget).unwrap_err()
        };
        assert_eq!(error, NC_E_OUT_OF_RANGE);
        assert_eq!(returned.as_com_ref().as_raw().object, identity);
        assert_eq!(rt.text_input_area(), Ok(area));
        assert!(other.snapshot().is_ok());
        children.insert(1, returned).unwrap();
        children.remove(1).unwrap();
        rt.update(SIZE).unwrap();
        assert_eq!(rt.text_input_area(), Ok(area));
    }
    ui.input(UiInput::Text, "+").unwrap();
    rt.update(SIZE).unwrap();
    assert_eq!(text.text().unwrap(), "kept+");
}

/// Synchronous Drop can access a projection of its own store while the old count is still published.
#[test]
fn topology_admission_spans_replacement_removal_clear_and_final_writer_drop() {
    for operation in ["replace", "remove", "clear", "drop"] {
        let rt = runtime();
        let (parent, children, _) = container(&rt, Rc::default());
        let (control, _, _) = container(&rt, Rc::default());
        let window = mount(&rt, control).unwrap();
        let (child, _, probe) = container(&rt, Rc::default());
        let life = child.downgrade();
        children.insert(0, child).unwrap();
        let view = children.view().unwrap();
        let retained = view.clone();
        let unrelated = window.clone();
        *probe.drop_probe.borrow_mut() = Some(Box::new(move || {
            assert_eq!(unrelated.raise(), Err(UI_E_BUSY));
            if operation == "drop" {
                assert_eq!(retained.child_count(), Err(UI_E_CLOSED));
                assert_eq!(retained.child(0).unwrap_err(), UI_E_CLOSED);
            } else {
                assert_eq!(retained.child_count(), Ok(1));
                assert_eq!(retained.child(0).unwrap_err(), UI_E_BUSY);
            }
            Ok(())
        }));
        match operation {
            "replace" => children.replace(0, container(&rt, Rc::default()).0).unwrap(),
            "remove" => children.remove(0).unwrap(),
            "clear" => children.clear().unwrap(),
            "drop" => drop(parent),
            _ => unreachable!(),
        }
        assert!(!life.is_alive());
        assert!(probe.drop_probe.borrow().is_none());
        assert!(window.raise().is_ok());
        if operation != "drop" {
            assert_eq!(view.child_count(), Ok(u32::from(operation == "replace")));
        }
    }
}

/// Terminal shutdown wins over nested structural admission in a child destructor.
#[test]
fn topology_admission_preserves_closed_status_during_runtime_shutdown() {
    let rt = runtime();
    let choices = rt.query::<IChoiceMenusAbi>().unwrap();
    let (parent, children, _) = container(&rt, Rc::default());
    let (child, _, probe) = container(&rt, Rc::default());
    children.insert(0, child).unwrap();
    let window = mount(&rt, parent).unwrap();
    *probe.drop_probe.borrow_mut() = Some(Box::new(move || {
        assert_eq!(
            choices
                .create_choice_menu(
                    window.as_com_ref(),
                    NcCopyFromBufferOffset::new(0, &[]),
                    NcCopyFromBufferOffset::new(0, &[]),
                    ChoiceSelection::None,
                    neocogi_com_sdk::NcValueRef::new(&EventBinding::Unobserved).unwrap(),
                )
                .unwrap_err(),
            UI_E_CLOSED,
        );
        Ok(())
    }));
    rt.close().unwrap();
    assert!(probe.drop_probe.borrow().is_none());
}

/// Dropping a window root cannot edit an independent idle collection in the same factory.
#[test]
fn window_removal_fences_unrelated_children_edits_from_widget_drop() {
    let rt = runtime();
    let (survivor, editor, _) = container(&rt, Rc::default());
    let (child, _, _) = container(&rt, Rc::default());
    let child_life = child.downgrade();
    editor.insert(0, child).unwrap();
    let _survivor_window = mount(&rt, survivor).unwrap();
    let (root, _, probe) = container(&rt, Rc::default());
    let removed = mount(&rt, root).unwrap();
    let edit_from_drop = editor.clone();
    *probe.drop_probe.borrow_mut() = Some(Box::new(move || {
        assert_eq!(edit_from_drop.remove(0), Err(UI_E_BUSY));
        Ok(())
    }));
    removed.close().unwrap();
    assert!(probe.drop_probe.borrow().is_none());
    assert!(child_life.is_alive());
    editor.remove(0).unwrap();
    assert!(!child_life.is_alive());
}

/// Begin can reject a press before routing. Its continuation still excludes the abandoned bit.
#[test]
fn rejected_begin_retires_press_without_filter_or_delivery() {
    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let (mut widget, _, probe) = container(&rt, Rc::default());
    widget.replace_flags(WidgetOptions::NONE).unwrap();
    probe.input.set(true);
    let _window = mount(&rt, widget).unwrap();
    ui.update(SIZE).unwrap();
    probe.filtered.borrow_mut().clear();
    probe.delivered.borrow_mut().clear();

    let (_sender, messages) = std::sync::mpsc::channel();
    let app = neocogi_ui::events::testing::TestApp::new(0, messages, |_, ()| Ok(()))
        .with_input_boundary(|ends, boundary, _| match boundary {
            InputBoundary::Begin { event: WidgetEvent::Down { buttons: 1, .. } } => Err(NC_E_INVALID_ARG),
            InputBoundary::End => {
                *ends += 1;
                Ok(())
            }
            _ => Ok(()),
        });
    let point = Point { x: 70, y: 57 };
    ui.input(UiInput::Down { position: point, buttons: 1 }, "").unwrap();
    ui.input(UiInput::Pointer(point), "").unwrap();
    ui.input(UiInput::Up { position: point, buttons: 1 }, "").unwrap();
    assert_eq!(app.update(&ui, SIZE), Err(NC_E_INVALID_ARG));
    assert_eq!(*app.state(), 1);
    assert!(probe.filtered.borrow().is_empty());
    assert!(probe.delivered.borrow().is_empty());
    app.update(&ui, SIZE).unwrap();
    assert_eq!(*app.state(), 3);
    assert!(probe.filtered.borrow().is_empty());
    assert!(!probe.delivered.borrow().iter().any(|event| matches!(event, WidgetEvent::Drag { .. } | WidgetEvent::Up { .. })));
}

/// A focused container's policy failure propagates through direct text routing.
#[test]
fn focused_container_filter_error_stops_text_before_ordinary_update() {
    let rt = runtime();
    let ui = neocogi_ui::nodes::bind_builtin_nodes(rt.clone()).unwrap();
    let (mut widget, _, probe) = container(&rt, Rc::default());
    widget.replace_flags(WidgetOptions::NONE).unwrap();
    probe.input.set(true);
    probe.keyboard.set(crate::runtime::KeyboardBehavior::TAB_STOP.bits());
    let _window = mount(&rt, widget).unwrap();
    ui.input(
        UiInput::Key(KeyStroke { key: KeyCode::Tab, action: KeyAction::Pressed { repeat: false }, modifiers: 0 }),
        "",
    ).unwrap();
    ui.update(SIZE).unwrap();
    probe.filtered.borrow_mut().clear();
    probe.delivered.borrow_mut().clear();
    probe.filter_failure.set(Some(NC_E_INVALID_ARG));
    probe.update_failure.set(Some(neocogi_com_sdk::NC_E_OUT_OF_RANGE));

    ui.input(UiInput::Text, "focused").unwrap();
    assert_eq!(ui.update(SIZE), Err(NC_E_INVALID_ARG));
    assert!(matches!(probe.filtered.borrow().as_slice(), [WidgetEvent::Text]));
    assert!(probe.delivered.borrow().is_empty());
    assert_eq!(ui.update(SIZE), Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE));
}
