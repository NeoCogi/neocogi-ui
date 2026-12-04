//! A retained single-child container whose topology writer stays local to its owner.
use neocogi_com_sdk::{ComBox, ComPtr, ComRef, NcCopyFromBufferOffset, NcStatus, NC_E_INVALID_ARG};
use neocogi_ui_contracts::abi::core::*;
use neocogi_ui_contracts::com::widget::WidgetState;

/// The mounted widget owns the editor. The reload helper reaches this concrete value
/// through a typed weak borrow and callers can query only the ordinary widget, layout,
/// and the editor's distinct read-only child view.
#[neocogi_com_sdk::com_object(interfaces(IWidget, IContainerLayout), ownership = exclusive)]
pub(super) struct SlotRoot {
    /// Common host affiliation, attachment and widget options.
    state: WidgetState,
    /// Holds the only owner of the retained child sequence and expires it at teardown.
    editor: ComBox<IChildrenEditorAbi>,
}

impl SlotRoot {
    /// Starts with an empty collection supplied by the selected runtime.
    pub(super) fn new(host: ComPtr<IWidgetHostAbi>) -> Result<Self, NcStatus> {
        let editor = host.create_children()?;
        Ok(Self {
            state: WidgetState::new(host, WidgetOptions::NO_INTERACT),
            editor,
        })
    }

    /// Publishes the sole candidate through the host's child transaction. The caller
    /// holds the slot's exclusive COM gate until the old owner has been destroyed.
    pub(super) fn publish(&mut self, child: ComBox<IWidgetAbi>) -> Result<(), (NcStatus, ComBox<IWidgetAbi>)> {
        match self.editor.view().and_then(|view| view.child_count()) {
            Ok(0) => self.editor.insert(0, child),
            Ok(1) => self.editor.replace(0, child),
            Ok(_) => Err((NC_E_INVALID_ARG, child)),
            Err(status) => Err((status, child)),
        }
    }
}

impl IWidget for SlotRoot {
    /// Supplies the same host that issued the private editor.
    fn host(&self) -> Result<ComPtr<IWidgetHostAbi>, NcStatus> {
        self.state.host().try_add_ref()
    }

    /// Claims attachment once through the ordinary widget state.
    fn mount(&mut self) -> Result<(), NcStatus> {
        self.state.mount()
    }

    /// Descendants have their own focus capabilities; the slot starts as a neutral surface.
    fn properties(&self) -> Result<WidgetProperties, NcStatus> {
        Ok(WidgetProperties {
            options: self.state.requested_flags()?,
            keyboard: 0,
            frame: WidgetFrame::Generic,
        })
    }

    /// Exposes only common widget options.
    fn requested_flags(&self) -> Result<WidgetOptions, NcStatus> {
        self.state.requested_flags()
    }

    /// Replaces the requested common flags through host mutation admission.
    fn replace_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
        self.state.replace_flags(flags)
    }

    /// Sets common flags while preserving other bits.
    fn set_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
        self.state.set_flags(flags)
    }

    /// Clears common flags while preserving other bits.
    fn clear_flags(&mut self, flags: WidgetOptions) -> Result<(), NcStatus> {
        self.state.clear_flags(flags)
    }

    /// Validates ordinary update input; child behavior belongs to retained traversal.
    fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, text: NcCopyFromBufferOffset<'_, u8>) -> Result<GeometryChange, NcStatus> {
        self.state.writable()?;
        state.validate()?;
        decode_widget_event(event, text)?;
        Ok(GeometryChange::NoChange)
    }

    /// Drains changes to common flags; the editor signals topology changes separately.
    fn take_change(&mut self) -> Result<GeometryChange, NcStatus> {
        self.state.take_change()
    }

    /// Retained traversal paints the child within its own scope.
    fn paint(&mut self, _: PaintScope, state: WidgetPaint, _: ComRef<'_, IPainterAbi>) -> Result<(), NcStatus> {
        state.validate()?;
        self.state.readable()
    }
}

impl IContainerLayout for SlotRoot {
    /// Returns the host-issued read-only identity without projecting the editor.
    fn children(&self) -> Result<ComPtr<IChildrenAbi>, NcStatus> {
        self.state.readable()?;
        self.editor.view()
    }

    /// One vertical flex track takes a finite height or its intrinsic height.
    /// Measure width against the resolved height for responsive descendants.
    fn measure(&mut self, scope: LayoutScope, bounds: LayoutLimits, layout: ComRef<'_, ILayoutServiceAbi>) -> Result<Size, NcStatus> {
        self.state.readable()?;
        bounds.width.validate()?;
        bounds.height.validate()?;
        if layout.child_count(scope)? == 0 {
            return Ok(Size::default());
        }
        let intrinsic = layout.measure_child(
            scope,
            0,
            LayoutLimits {
                width: bounds.width,
                height: AxisLimit { kind: LimitKind::Unbounded, extent: 0 },
            },
        )?;
        let height = if bounds.height.kind == LimitKind::Finite {
            bounds.height.extent
        } else {
            intrinsic.height
        };
        let responsive = layout.measure_child(
            scope,
            0,
            LayoutLimits {
                width: bounds.width,
                height: AxisLimit { kind: LimitKind::Finite, extent: height },
            },
        )?;
        Ok(Size { width: responsive.width, height })
    }

    /// Stretches the child to the slot's content rectangle and preserves overflow.
    fn place(&mut self, scope: LayoutScope, content: Size, layout: ComRef<'_, ILayoutServiceAbi>) -> Result<ContainerGeometry, NcStatus> {
        self.state.readable()?;
        if content.width < 0 || content.height < 0 {
            return Err(NC_E_INVALID_ARG);
        }
        let mut geometry = ContainerGeometry::new(content);
        if layout.child_count(scope)? == 0 {
            geometry.content = Size::default();
        } else {
            let limits = LayoutLimits {
                width: AxisLimit {
                    kind: LimitKind::Finite,
                    extent: content.width,
                },
                height: AxisLimit {
                    kind: LimitKind::Finite,
                    extent: content.height,
                },
            };
            let preferred = layout.measure_child(scope, 0, limits)?;
            layout.place_child(scope, 0, geometry.viewport)?;
            geometry.content.width = geometry.content.width.max(preferred.width);
        }
        Ok(geometry)
    }

    /// Preserves ordinary routing to the positioned child.
    fn accepts_event(&self, event: WidgetEvent, text: NcCopyFromBufferOffset<'_, u8>) -> Result<bool, NcStatus> {
        self.state.readable()?;
        let (event, _) = decode_widget_event(event, text)?;
        Ok(!matches!(event, WidgetEvent::None))
    }
}
