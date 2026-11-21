//! Shared phase execution for concrete built-in COM classes.
//!
//! Concrete widget types own their semantic fields directly. [`WidgetRuntime`] contains only the
//! common host, lifecycle, option, and resource machinery required by every class.
use crate::nodes::boundary::text;
use neocogi_ui::abi::core::*;
use neocogi_ui::abi::nodes::ContentIcon;
use neocogi_com_sdk::{ComPtr, NcCopyFromBufferOffset, NcStatus, NC_E_BUSY, NC_E_INVALID_ARG};
use std::{cell::RefCell, rc::Rc};
use neocogi_ui::com::widget::WidgetState;
use crate::nodes::WidgetOption;

/// Private semantic algorithms reused by each statically known built-in class.
pub(crate) trait WidgetAlgorithm: crate::nodes::Widget {
    /// Adds concrete state-dependent routing policy to the common caller-authored options.
    fn effective_options(&self, options: WidgetOption) -> WidgetOption {
        options
    }
}

/// One provider-local asset cache shared by independent concrete COM allocations.
/// Factory products refresh this cache once per installed host revision. Unlike semantic widget
/// fields, the cache has multiple owners, so one object's `&mut self` cannot exclusively own it.
pub(crate) type SharedAssets = Rc<RefCell<crate::nodes::assets::ImportedAssets>>;

/// Common non-semantic state embedded directly in every concrete widget COM allocation.
///
/// This helper deliberately has no type parameter and cannot contain a widget implementation. It
/// owns only cross-cutting COM lifecycle and host-backed rendering resources. Concrete structs such
/// as `Button` keep their label, font, interaction state, and event sources as ordinary fields.
pub(crate) struct WidgetRuntime {
    /// Attachment authority, options, and sticky geometry invalidation; ComBox owns lifetime.
    pub(crate) state: WidgetState,
    /// The one imported asset value used by this widget's semantic phases.
    resources: SharedAssets,
}

impl WidgetRuntime {
    /// Binds a newly constructed concrete widget to its host without storing semantic state.
    pub(crate) fn new(host: ComPtr<IWidgetHostAbi>, options: WidgetOption) -> Result<Self, NcStatus> {
        host.check_mutation()?;
        let source = host.assets()?;
        let resources = Rc::new(RefCell::new(crate::nodes::assets::ImportedAssets::read(source.as_com_ref(), None)?));
        Ok(Self {
            state: WidgetState::new(host, WidgetOptions::from_raw(options.bits() as u16)),
            resources,
        })
    }

    /// Binds a factory product to a provider-shared cache that follows host revision replacement.
    pub(crate) fn from_shared(host: ComPtr<IWidgetHostAbi>, options: WidgetOption, resources: SharedAssets) -> Result<Self, NcStatus> {
        host.check_mutation()?;
        Ok(Self {
            state: WidgetState::new(host, WidgetOptions::from_raw(options.bits() as u16)),
            resources,
        })
    }

    /// Selects an independent import or an explicitly shared provider cache for composite construction.
    pub(crate) fn for_resources(host: ComPtr<IWidgetHostAbi>, options: WidgetOption, resources: Option<&SharedAssets>) -> Result<Self, NcStatus> {
        match resources {
            Some(resources) => Self::from_shared(host, options, resources.clone()),
            None => Self::new(host, options),
        }
    }

    /// Follows the host's installed immutable revision for every class and factory product.
    /// Provider callbacks run without a cache borrow and may complete sibling refreshes.
    /// Publish only a still-current candidate; a newer host revision returns Busy for
    /// bounded retry, and an already-published matching sibling import wins unchanged.
    pub(crate) fn resources(&mut self) -> Result<SharedAssets, NcStatus> {
        let source = self.state.host().assets()?;
        let basis = {
            let current = self.resources.borrow();
            if current.source().as_raw().object == source.as_raw().object {
                return Ok(self.resources.clone());
            }
            current.catalog()
        };
        // Only immutable local prerequisites cross the borrow boundary. Import may
        // execute foreign getters and reenter another allocation sharing this cache.
        let replacement = crate::nodes::assets::ImportedAssets::read(source.as_com_ref(), Some(&basis))?;
        if self.state.host().assets()?.as_raw().object != source.as_raw().object {
            // A provider installed a third revision. Keep any nested publication and
            // let the next call import the current host, rather than publishing stale data.
            return Err(NC_E_BUSY);
        }
        let discarded = {
            let mut current = self.resources.borrow_mut();
            if current.source().as_raw().object == source.as_raw().object {
                replacement
            } else {
                core::mem::replace(&mut *current, replacement)
            }
        };
        // Neither a losing candidate nor retired COM owners may Release under a
        // cache borrow: destruction can itself call a distinct sibling.
        drop(discarded);
        Ok(self.resources.clone())
    }

    /// Resolves one UTF-8 font name against this widget's exact current resource revision.
    pub(crate) fn named_font(&mut self, input: NcCopyFromBufferOffset<'_, u8>) -> Result<crate::nodes::FontRef, NcStatus> {
        self.state.writable()?;
        let name = text(input)?;
        let assets = self.resources()?;
        let font = assets.borrow().original().font_id(name).ok_or(neocogi_com_sdk::NC_E_NOT_FOUND)?;
        Ok(crate::nodes::FontRef::Named(font))
    }

    /// Resolves one UTF-8 icon name against this widget's exact current resource revision.
    pub(crate) fn named_icon(&mut self, input: NcCopyFromBufferOffset<'_, u8>) -> Result<crate::nodes::IconRef, NcStatus> {
        self.state.writable()?;
        let name = text(input)?;
        let assets = self.resources()?;
        let icon = assets.borrow().original().icon_id(name).ok_or(neocogi_com_sdk::NC_E_NOT_FOUND)?;
        Ok(crate::nodes::IconRef::Named(icon))
    }
}

/// Gives shared COM phase plumbing access to a concrete widget's non-semantic runtime field.
///
/// This is a statically dispatched internal Rust trait, not a COM interface or an alternate widget
/// representation. Each implementation returns the one `WidgetRuntime` physically stored beside
/// that widget's concrete fields.
pub(crate) trait HostedWidget: WidgetAlgorithm {
    /// Borrows common state for observational lifecycle checks.
    fn runtime(&self) -> &WidgetRuntime;
    /// Borrows common state exclusively for mutation, resource refresh, or rendering.
    fn runtime_mut(&mut self) -> &mut WidgetRuntime;
}

/// Commits one validated semantic font role on a concrete widget allocation.
pub(crate) fn set_direct_font_role<S: HostedWidget + FontState>(widget: &mut S, role: FontRole) -> Result<(), NcStatus> {
    widget.runtime().state.writable()?;
    let font = crate::nodes::FontRef::Role(local_font_role(role)?);
    if widget.font() != &font {
        widget.set_font(font);
        widget.runtime_mut().state.record_change(GeometryChange::Changed);
    }
    Ok(())
}

/// Resolves and commits one named font against the concrete widget's current host resources.
pub(crate) fn set_direct_named_font<S: HostedWidget + FontState>(widget: &mut S, name: NcCopyFromBufferOffset<'_, u8>) -> Result<(), NcStatus> {
    let font = widget.runtime_mut().named_font(name)?;
    if widget.font() != &font {
        widget.set_font(font);
        widget.runtime_mut().state.record_change(GeometryChange::Changed);
    }
    Ok(())
}

/// Commits one validated semantic icon on a concrete widget allocation.
pub(crate) fn set_direct_icon_role<S: HostedWidget + IconState>(widget: &mut S, icon: ContentIcon) -> Result<(), NcStatus> {
    widget.runtime().state.writable()?;
    if widget.set_icon(local_content_icon(icon)?) {
        widget.runtime_mut().state.record_change(GeometryChange::Changed);
    }
    Ok(())
}

/// Resolves and commits one named icon against the concrete widget's current host resources.
pub(crate) fn set_direct_named_icon<S: HostedWidget + IconState>(widget: &mut S, name: NcCopyFromBufferOffset<'_, u8>) -> Result<(), NcStatus> {
    let icon = widget.runtime_mut().named_icon(name)?;
    if widget.set_icon(Some(icon)) {
        widget.runtime_mut().state.record_change(GeometryChange::Changed);
    }
    Ok(())
}

pub(crate) use neocogi_ui::support::layout::available;

/// Converts the callable text-wrapping vocabulary into the concrete layout policy.
pub(crate) fn local_wrap(wrap: TextWrapping) -> Result<crate::nodes::TextWrap, NcStatus> {
    match wrap {
        TextWrapping::None => Ok(crate::nodes::TextWrap::None),
        TextWrapping::Word => Ok(crate::nodes::TextWrap::Word),
        TextWrapping::WordOrCharacter => Ok(crate::nodes::TextWrap::WordOrCharacter),
        _ => Err(neocogi_com_sdk::NC_E_INVALID_ARG),
    }
}

/// Implements the shared COM lifecycle and update/paint phases for one concrete widget type.
///
/// The generated methods access only the concrete object's [`WidgetRuntime`] field through
/// [`HostedWidget`]. Semantic update and paint execute directly on `$name`; there is no contained
/// algorithm object, erased payload, or secondary widget identity.
macro_rules! direct_widget_phase_impl {
    ($name:ty) => {
        impl neocogi_ui::abi::core::IWidget for $name {
            /// Returns the runtime authority without retaining a tree or parent.
            fn host(&self) -> Result<neocogi_com_sdk::ComPtr<neocogi_ui::abi::core::IWidgetHostAbi>, neocogi_com_sdk::NcStatus> {
                let runtime = <$name as crate::nodes::widget_object::HostedWidget>::runtime(self);
                runtime.state.host().try_add_ref()
            }

            /// Claims this concrete allocation's only attachment after host validation.
            fn mount(&mut self) -> Result<(), neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self).state.mount()
            }

            /// Copies routing and frame policy from the concrete widget and its common options.
            fn properties(&self) -> Result<neocogi_ui::abi::core::WidgetProperties, neocogi_com_sdk::NcStatus> {
                let runtime = <$name as crate::nodes::widget_object::HostedWidget>::runtime(self);
                let options = runtime.state.requested_flags()?;
                Ok(neocogi_ui::abi::core::WidgetProperties {
                    options: neocogi_ui::abi::core::WidgetOptions::from_raw(
                        <$name as crate::nodes::widget_object::WidgetAlgorithm>::effective_options(
                            self,
                            crate::nodes::WidgetOption::from_bits_retain(u32::from(options.raw())),
                        )
                        .bits() as u16,
                    ),
                    keyboard: crate::nodes::Widget::keyboard_behavior(self).bits(),
                    frame: crate::nodes::frame_contract(crate::nodes::Widget::frame_appearance_role(self)),
                })
            }

            /// Reads the constructor/setter state, excluding algorithm-derived policy bits.
            fn requested_flags(&self) -> Result<neocogi_ui::abi::core::WidgetOptions, neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self)
                    .state
                    .requested_flags()
            }
            /// Replaces requested flags using the concrete widget's one common state.
            fn replace_flags(&mut self, flags: neocogi_ui::abi::core::WidgetOptions) -> Result<(), neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self)
                    .state
                    .replace_flags(flags)
            }

            /// Sets selected requested bits without overwriting unrelated application settings.
            fn set_flags(&mut self, flags: neocogi_ui::abi::core::WidgetOptions) -> Result<(), neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self)
                    .state
                    .set_flags(flags)
            }

            /// Clears selected requested bits without persisting behavior-derived options.
            fn clear_flags(&mut self, flags: neocogi_ui::abi::core::WidgetOptions) -> Result<(), neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self)
                    .state
                    .clear_flags(flags)
            }

            /// Runs copied input directly against this concrete widget's semantic fields.
            fn update(
                &mut self,
                state: neocogi_ui::abi::core::WidgetUpdate,
                event: neocogi_ui::abi::core::WidgetEvent,
                text: neocogi_com_sdk::NcCopyFromBufferOffset<'_, u8>,
            ) -> Result<neocogi_ui::abi::core::GeometryChange, neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self).state.writable()?;
                state.validate()?;
                let input = crate::nodes::input_contract::local_event(event, text)?;
                let assets = <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self).resources()?;
                let assets = assets.borrow();
                let mut ctx = crate::nodes::WidgetUpdateCtx::new_with_content_geometry(
                    crate::nodes::boundary::local_rect(state.screen),
                    crate::nodes::math::RectExt::translated(
                        crate::nodes::boundary::local_rect(state.clip),
                        crate::nodes::Vec2i::new(state.screen.x, state.screen.y),
                    ),
                    assets.bundle().skin(),
                    assets.bundle().atlas(),
                    state.in_hover_root,
                    state.hovered,
                    state.focused,
                    state.effective_focus_tenure(),
                    state.clicked,
                    state.active,
                    crate::nodes::MouseButton::from_bits(u32::from(state.mouse_buttons)).ok_or(neocogi_com_sdk::NC_E_INVALID_ARG)?,
                    crate::nodes::Modifiers::from_bits(state.modifiers).ok_or(neocogi_com_sdk::NC_E_INVALID_ARG)?,
                );
                // Providers record committed geometry before fallible event work.
                // Errors propagate directly; the update context owns no shadow status.
                let change = crate::nodes::Widget::update(self, &mut ctx, input.as_ref())?;
                Ok(match change {
                    crate::nodes::Change::Changed => neocogi_ui::abi::core::GeometryChange::Changed,
                    crate::nodes::Change::NoChange => neocogi_ui::abi::core::GeometryChange::NoChange,
                })
            }

            /// Drains sticky common and explicitly shared semantic geometry changes together.
            fn take_change(&mut self) -> Result<neocogi_ui::abi::core::GeometryChange, neocogi_com_sdk::NcStatus> {
                let shared = crate::nodes::Widget::take_shared_change(self);
                let common = <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self)
                    .state
                    .take_change()?;
                // Collection consumes markers, it does not announce a new mutation.
                Ok(if shared {
                    neocogi_ui::abi::core::GeometryChange::Changed
                } else {
                    common
                })
            }

            /// Paints semantic fields directly into the runtime-owned scoped frame context.
            fn paint(
                &mut self,
                scope: neocogi_ui::abi::core::PaintScope,
                state: neocogi_ui::abi::core::WidgetPaint,
                painter: neocogi_com_sdk::ComRef<'_, neocogi_ui::abi::core::IPainterAbi>,
            ) -> Result<(), neocogi_com_sdk::NcStatus> {
                state.validate()?;
                // Reading options performs the one lifecycle check required by
                // the complete paint invocation. Repeating it before the same
                // immutable state read would cross the host COM boundary twice.
                let options = <$name as crate::nodes::widget_object::HostedWidget>::runtime(self)
                    .state
                    .requested_flags()?;
                let assets = <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self).resources()?;
                let assets = assets.borrow();
                let mut ctx = crate::nodes::WidgetPaintCtx::new_scoped(
                    crate::nodes::boundary::local_rect(state.rect),
                    crate::nodes::boundary::local_rect(state.clip),
                    assets.bundle().skin(),
                    assets.bundle().atlas(),
                    state.enabled,
                    state.hovered,
                    state.focused,
                    state.clicked,
                    state.active,
                    state.window_active,
                    crate::nodes::WidgetOption::from_bits_retain(u32::from(options.raw())),
                    scope,
                    painter,
                );
                crate::nodes::Widget::paint(self, &mut ctx);
                ctx.finish()
            }
        }
    };
}

pub(crate) use direct_widget_phase_impl;

/// Implements intrinsic COM measurement directly on one concrete leaf widget.
macro_rules! direct_leaf_layout_impl {
    ($name:ty) => {
        impl neocogi_ui::abi::core::ILeafLayout for $name {
            /// Measures the concrete semantic fields against one owned host-resource snapshot.
            fn measure(
                &mut self,
                bounds: neocogi_ui::abi::core::LayoutLimits,
                _metrics: neocogi_com_sdk::ComRef<'_, neocogi_ui::abi::core::ITextMetricsAbi>,
            ) -> Result<neocogi_ui::abi::core::Size, neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self).state.readable()?;
                let constraints = crate::nodes::Constraints::new(
                    crate::nodes::widget_object::available(bounds.width)?,
                    crate::nodes::widget_object::available(bounds.height)?,
                );
                let assets = <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self).resources()?;
                let assets = assets.borrow();
                let size = crate::nodes::LeafWidget::measure(self, assets.bundle().skin(), assets.bundle().atlas(), constraints);
                Ok(neocogi_ui::abi::core::Size {
                    width: size.width.max(0),
                    height: size.height.max(0),
                })
            }
        }
    };
}

pub(crate) use direct_leaf_layout_impl;

/// Implements scoped layout directly on a concrete container allocation.
macro_rules! direct_container_layout_impl {
    ($name:ty) => {
        impl neocogi_ui::abi::core::IContainerLayout for $name {
            /// Returns the read-only view paired with this concrete container's private writer.
            fn children(&self) -> Result<neocogi_com_sdk::ComPtr<neocogi_ui::abi::core::IChildrenAbi>, neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self).state.readable()?;
                self.editor.view()
            }

            /// Measures the concrete container against the caller's scoped child service.
            fn measure(
                &mut self,
                scope: neocogi_ui::abi::core::LayoutScope,
                bounds: neocogi_ui::abi::core::LayoutLimits,
                service: neocogi_com_sdk::ComRef<'_, neocogi_ui::abi::core::ILayoutServiceAbi>,
            ) -> Result<neocogi_ui::abi::core::Size, neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self).state.readable()?;
                let constraints = crate::nodes::layout_client::constraints(bounds)?;
                let layout = crate::nodes::layout_client::ScopedLayout::new(scope, service)?;
                let assets = <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self).resources()?;
                let assets = assets.borrow();
                let mut ctx = crate::nodes::MeasureCtx::scoped(assets.bundle().skin(), assets.bundle().atlas(), layout);
                let size = crate::nodes::ContainerWidget::measure(self, &mut ctx, constraints)?;
                Ok(neocogi_ui::abi::core::Size {
                    width: size.width.max(0),
                    height: size.height.max(0),
                })
            }

            /// Places the concrete container and returns only its copied child geometry.
            fn place(
                &mut self,
                scope: neocogi_ui::abi::core::LayoutScope,
                rect: neocogi_ui::abi::core::Rect,
                service: neocogi_com_sdk::ComRef<'_, neocogi_ui::abi::core::ILayoutServiceAbi>,
            ) -> Result<neocogi_ui::abi::core::ContainerGeometry, neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self).state.readable()?;
                if rect.width < 0 || rect.height < 0 {
                    return Err(neocogi_com_sdk::NC_E_INVALID_ARG);
                }
                let layout = crate::nodes::layout_client::ScopedLayout::new(scope, service)?;
                let assets = <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self).resources()?;
                let assets = assets.borrow();
                let mut ctx = crate::nodes::ContainerLayoutCtx::scoped(
                    assets.bundle().skin(),
                    assets.bundle().atlas(),
                    crate::nodes::boundary::local_rect(rect),
                    layout,
                );
                crate::nodes::ContainerWidget::place(self, &mut ctx, crate::nodes::boundary::local_rect(rect))?;
                Ok(ctx.geometry())
            }

            /// Applies the concrete container's post-target event filtering policy.
            fn accepts_event(
                &self,
                event: neocogi_ui::abi::core::WidgetEvent,
                text: neocogi_com_sdk::NcCopyFromBufferOffset<'_, u8>,
            ) -> Result<bool, neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self).state.readable()?;
                let event = crate::nodes::input_contract::local_event(event, text)?;
                Ok(event.is_some_and(|event| crate::nodes::ContainerWidget::accepts_event(self, &event)))
            }
        }
    };
}

pub(crate) use direct_container_layout_impl;

/// Static typography access implemented only by semantic states which own a font.
pub(crate) trait FontState: WidgetAlgorithm {
    /// Borrows the actual stable font selection used by measurement and paint.
    fn font(&self) -> &crate::nodes::FontRef;
    /// Replaces that same selection after the resource owner validates it.
    fn set_font(&mut self, font: crate::nodes::FontRef);
}

/// Static access to the adjacent visual stored by a button or list row.
pub(crate) trait IconState: WidgetAlgorithm {
    /// Replaces the visual while retaining label/font state; reports an actual visual change.
    fn set_icon(&mut self, icon: Option<crate::nodes::IconRef>) -> bool;
}

/// Implements shared scrolling calls directly on a concrete fixed-composition class.
macro_rules! direct_scrolling_impl {
    ($name:ty) => {
        impl neocogi_ui::abi::core::IScrolling for $name {
            /// Reads one coherent snapshot from the scalar model shared with both scrollbar children.
            fn info(&self) -> Result<neocogi_ui::abi::core::ScrollInfo, neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self).state.readable()?;
                Ok(self.model.com_info())
            }

            /// Records a sticky nonnegative request for the next concrete placement.
            fn set_offset(&mut self, offset: neocogi_ui::abi::core::Point) -> Result<(), neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self).state.writable()?;
                self.model.set_offset(crate::nodes::Vec2i::new(offset.x, offset.y));
                <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self)
                    .state
                    .record_change(neocogi_ui::abi::core::GeometryChange::Changed);
                Ok(())
            }

            /// Changes wheel and scrollbar participation through the shared scalar model.
            fn set_enabled(&mut self, enabled: bool) -> Result<(), neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self).state.writable()?;
                self.model.set_enabled(enabled);
                <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self)
                    .state
                    .record_change(neocogi_ui::abi::core::GeometryChange::Changed);
                Ok(())
            }

            /// Preserves an end request until placement installs the freshly measured range.
            fn scroll_to_end(&mut self) -> Result<(), neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self).state.writable()?;
                self.model.scroll_to_end();
                <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self)
                    .state
                    .record_change(neocogi_ui::abi::core::GeometryChange::Changed);
                Ok(())
            }

            /// Validates one content-local rectangle before changing either requested axis.
            fn reveal(&mut self, rect: neocogi_ui::abi::core::Rect) -> Result<(), neocogi_com_sdk::NcStatus> {
                <$name as crate::nodes::widget_object::HostedWidget>::runtime(self).state.writable()?;
                if rect.x < 0 || rect.y < 0 || rect.width < 0 || rect.height < 0 {
                    return Err(neocogi_com_sdk::NC_E_INVALID_ARG);
                }
                self.model.reveal(crate::nodes::boundary::local_rect(rect));
                <$name as crate::nodes::widget_object::HostedWidget>::runtime_mut(self)
                    .state
                    .record_change(neocogi_ui::abi::core::GeometryChange::Changed);
                Ok(())
            }
        }
    };
}

pub(crate) use direct_scrolling_impl;

pub(crate) use neocogi_ui::support::boundary::local_font_role;

/// Converts the finite public content-icon vocabulary into concrete semantic state.
pub(super) fn local_content_icon(icon: ContentIcon) -> Result<Option<crate::nodes::IconRef>, NcStatus> {
    let role = match icon {
        ContentIcon::None => return Ok(None),
        ContentIcon::Close => crate::nodes::IconRole::Close,
        ContentIcon::Expand => crate::nodes::IconRole::Expand,
        ContentIcon::Collapse => crate::nodes::IconRole::Collapse,
        ContentIcon::Check => crate::nodes::IconRole::Check,
        ContentIcon::ExpandDown => crate::nodes::IconRole::ExpandDown,
        ContentIcon::OpenFolder => crate::nodes::IconRole::OpenFolder,
        ContentIcon::ClosedFolder => crate::nodes::IconRole::ClosedFolder,
        ContentIcon::File => crate::nodes::IconRole::File,
        _ => return Err(NC_E_INVALID_ARG),
    };
    Ok(Some(crate::nodes::IconRef::Role(role)))
}

/// Private shared editing hook over each algorithm's authoritative concrete image content.
pub(crate) trait ImageState {
    /// Receives only a validated owned image, with no caller buffer or native identifier.
    fn set_image(&mut self, image: Option<neocogi_ui::Image>, fit_width: bool) -> bool;
}

/// Sole private inbox owned by a composite which republishes child facts as its own.
/// Children receive only the sending COM capability; neither it nor the upstream
/// widget host exposes scope control. Runtime dispatch selects the composite origin.
pub(crate) struct CompositeEvents {
    /// Absent observation needs neither an extra receiver nor a private channel.
    messages: Option<std::sync::mpsc::Receiver<neocogi_ui::events::EventMessage>>,
}
impl CompositeEvents {
    /// Prepares a private channel only when the public composite is observed.
    pub(crate) fn new(observed: bool) -> (Self, Option<neocogi_com_sdk::ComPtr<neocogi_ui::events::IEventReceiverAbi>>) {
        let (queue, messages) = if observed {
            let (queue, messages) = neocogi_ui::events::channel();
            (Some(queue), Some(messages))
        } else {
            (None, None)
        };
        (Self { messages }, queue)
    }

    /// Transfers at most one captured snapshot under the composite's owner scope.
    /// The queue is private to this composition; public lifetime belongs to its owner.
    /// Rejected delivery leaves the semantic transition committed, as direct posts do.
    pub(crate) fn dispatch_next(&mut self, state: &mut neocogi_ui::com::widget::WidgetState) -> Result<bool, neocogi_com_sdk::NcStatus> {
        state.writable()?;
        let Some(message) = self.messages.as_ref().and_then(|messages| messages.try_recv().ok()) else {
            return Ok(false);
        };
        state.post(message.event)?;
        Ok(true)
    }
}
