//! Dynamically linked widget-construction shorthand over concrete COM contracts.

use neocogi_ui::abi::core::*;
use neocogi_ui::abi::nodes::*;
use neocogi_com_sdk::{ComPtr, ComRef, NcCopyFromBufferOffset, NcStatus, com_object};
use std::rc::Rc;

/// Public-COM services and one shared imported resource cache used by all standard node products.
pub(crate) struct NodeServices {
    /// Non-owning tree authority used by every concrete node allocation.
    pub(crate) host: ComPtr<IWidgetHostAbi>,
    /// One imported asset cache shared across products from this bound factory.
    pub(crate) resources: crate::nodes::widget_object::SharedAssets,
    /// Core-owned selection-menu construction used by Combo without private runtime access.
    pub(crate) choices: ComPtr<IChoiceMenusAbi>,
    /// Public window capability used by standard mounted compositions such as FileDialog.
    pub(crate) windows: ComPtr<IWindowManagerAbi>,
}

impl NodeServices {
    /// Imports one initial resource revision and captures every public service required by built-ins.
    pub(crate) fn bind(runtime: ComRef<'_, UiRuntimeAbi>) -> Result<Rc<Self>, NcStatus> {
        let construction = runtime.construction_host()?;
        let host = construction.host()?;
        host.check_open()?;
        let source = host.assets()?;
        let resources = Rc::new(std::cell::RefCell::new(crate::nodes::assets::ImportedAssets::read(source.as_com_ref(), None)?));
        Ok(Rc::new(Self {
            host,
            resources,
            choices: runtime.try_add_ref()?.query()?,
            windows: runtime.try_add_ref()?.query()?,
        }))
    }
}

#[com_object(neocogi_ui::abi::nodes::UiFactory)]
/// Dynamically linked construction shorthand retaining its products' host and one asset value.
pub struct UiFactory {
    /// Cohesive typed dependencies captured once when this provider binds to a runtime.
    services: Rc<NodeServices>,
}

impl UiFactory {
    /// Binds the independently deployed node provider through public core COM capabilities only.
    pub fn bind(runtime: ComRef<'_, UiRuntimeAbi>) -> Result<ComPtr<UiFactoryAbi>, NcStatus> {
        let services = NodeServices::bind(runtime)?;
        let value = Self { services };
        Ok(Self::from_value(value).query().expect("UiFactory declares its callable class contract"))
    }
}

impl IConstructionHost for UiFactory {
    /// Returns the exact host used by every product without retaining a UI tree.
    fn host(&self) -> Result<ComPtr<IWidgetHostAbi>, NcStatus> {
        self.services.host.check_open()?;
        Ok(self.services.host.clone())
    }
}

impl IFileDialogs for UiFactory {
    /// Creates the standard picker as an eventful mounted composite owned by the nodes plugin.
    fn create(
        &self,
        parent: ComRef<'_, IWindowAbi>,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::WeakComBox<IFileDialogAbi>, NcStatus> {
        crate::nodes::dialogs::create(self.services.clone(), parent, events.to_owned()?.into_queue())
    }
}

impl neocogi_ui::abi::nodes::UiFactory for UiFactory {
    /// Validates complete text and wrapping before constructing the fixed scroll/editor composition.
    fn create_text_area(
        &self,
        input: NcCopyFromBufferOffset<'_, u8>,
        wrapping: TextWrapping,
        scrolling: bool,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<TextAreaAbi>, NcStatus> {
        crate::nodes::TextArea::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            input,
            wrapping,
            scrolling,
            events.to_owned()?.into_queue(),
        )
    }

    /// Validates the complete styled document before constructing the widget.
    fn create_rich_text_area(
        &self,
        text: NcCopyFromBufferOffset<'_, u8>,
        style_spans: NcCopyFromBufferOffset<'_, TextStyleSpan>,
        paragraph_alignments: NcCopyFromBufferOffset<'_, ParagraphAlignment>,
        wrapping: TextWrapping,
        scrolling: bool,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<IRichTextAreaAbi>, NcStatus> {
        crate::nodes::widgets::RichTextArea::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            text, style_spans, paragraph_alignments, wrapping, scrolling, events.to_owned()?.into_queue(),
        )
    }

    /// Validates text and presentation before constructing either fixed structural child.
    fn create_disclosure(
        &self,
        label: NcCopyFromBufferOffset<'_, u8>,
        style: DisclosureStyle,
        expanded: bool,
    ) -> Result<neocogi_com_sdk::ComBox<DisclosureAbi>, NcStatus> {
        crate::nodes::Disclosure::create_com(self.services.host.clone(), self.services.resources.clone(), label, style, expanded)
    }

    /// Composes real bars and a transform container around validated application content.
    fn create_scroll_area(
        &self,
        content: neocogi_com_sdk::ComBox<IWidgetAbi>,
        enabled: bool,
    ) -> Result<neocogi_com_sdk::ComBox<ScrollAreaAbi>, (NcStatus, neocogi_com_sdk::ComBox<IWidgetAbi>)> {
        crate::nodes::ScrollArea::create_com(self.services.host.clone(), self.services.resources.clone(), content, enabled)
    }

    /// Constructs the explicit window-content component using the common scroll engine.
    fn create_window_scroll_area(
        &self,
        content: neocogi_com_sdk::ComBox<IWidgetAbi>,
        enabled: bool,
    ) -> Result<neocogi_com_sdk::ComBox<WindowScrollAreaAbi>, (NcStatus, neocogi_com_sdk::ComBox<IWidgetAbi>)> {
        crate::nodes::WindowScrollArea::create_com(self.services.host.clone(), self.services.resources.clone(), content, enabled)
    }

    /// Validates both policies before creating a container and its host-owned child store.
    fn create_linear(&self, direction: FlowDirection, cross: CrossSize) -> Result<neocogi_com_sdk::ComBox<LinearAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::Linear::create_com(self.services.host.clone(), self.services.resources.clone(), direction, cross)
    }

    /// Validates sizing before allocating the split container and its sole child editor.
    fn create_split_view(
        &self,
        settings: SplitOptions,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<SplitViewAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::SplitView::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            settings,
            events.to_owned()?.into_queue(),
        )
    }

    /// Creates the fixed-coordinate container through the same host as other nodes.
    fn create_form(&self, size: Size) -> Result<neocogi_com_sdk::ComBox<FormAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::Form::create_com(self.services.host.clone(), self.services.resources.clone(), size)
    }

    /// Validates complete typed track sequences before allocating Grid state.
    fn create_grid(
        &self,
        columns: NcCopyFromBufferOffset<'_, LayoutTrack>,
        rows: NcCopyFromBufferOffset<'_, LayoutTrack>,
        limits: GridLimits,
    ) -> Result<neocogi_com_sdk::ComBox<GridAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::Grid::create_com(self.services.host.clone(), self.services.resources.clone(), columns, rows, limits)
    }

    /// Validates complete checkbox initialization before allocating its COM identity.
    fn create_checkbox(
        &self,
        checked: bool,
        label: NcCopyFromBufferOffset<'_, u8>,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<CheckboxAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::Checkbox::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            checked,
            label,
            events.to_owned()?.into_queue(),
        )
    }

    /// Validates complete textbox initialization before allocating its COM identity.
    fn create_textbox(
        &self,
        input: NcCopyFromBufferOffset<'_, u8>,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<TextboxAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::Textbox::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            input,
            events.to_owned()?.into_queue(),
        )
    }

    /// Validates text and wrapping before allocating the display object's identity.
    fn create_text_block(&self, input: NcCopyFromBufferOffset<'_, u8>, wrapping: TextWrapping) -> Result<neocogi_com_sdk::ComBox<TextBlockAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::TextBlock::create_com(self.services.host.clone(), self.services.resources.clone(), input, wrapping)
    }

    /// Validates every arithmetic field before allocating a slider identity.
    fn create_slider(
        &self,
        options: SliderOptions,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<SliderAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::Slider::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            options,
            events.to_owned()?.into_queue(),
        )
    }

    /// Validates every arithmetic field before allocating a number identity.
    fn create_number(
        &self,
        options: NumberOptions,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<NumberAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::Number::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            options,
            events.to_owned()?.into_queue(),
        )
    }

    /// Binds the window-independent selector to the same host and resources as its children.
    fn create_color_picker(&self, rgba: u32, events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>) -> Result<neocogi_com_sdk::ComBox<ColorPickerAbi>, NcStatus> {
        crate::nodes::widgets::color_picker::Picker::create(self.services.host.clone(), self.services.resources.clone(), rgba, events.to_owned()?.into_queue())
    }

    /// Validates the label before allocating a color swatch with copied RGBA state.
    fn create_color_swatch(&self, rgba: u32, label: NcCopyFromBufferOffset<'_, u8>) -> Result<neocogi_com_sdk::ComBox<ColorSwatchAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::ColorSwatch::create_com(self.services.host.clone(), self.services.resources.clone(), rgba, label)
    }

    /// Validates the label before allocating a standalone list-row identity.
    fn create_list_item(
        &self,
        label: NcCopyFromBufferOffset<'_, u8>,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<ListItemAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::ListItem::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            label,
            events.to_owned()?.into_queue(),
        )
    }

    /// Validates the label before allocating a button-like list entry.
    fn create_list_box(
        &self,
        label: NcCopyFromBufferOffset<'_, u8>,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<ListBoxAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::ListBox::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            label,
            events.to_owned()?.into_queue(),
        )
    }

    /// Validates axis and range arithmetic before allocating the scrollbar.
    fn create_scrollbar(
        &self,
        range: ScrollRange,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<ScrollbarAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::Scrollbar::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            range,
            events.to_owned()?.into_queue(),
        )
    }

    /// Constructs a complete Button in one call through its concrete class implementation.
    fn create_button(
        &self,
        label: NcCopyFromBufferOffset<'_, u8>,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<ButtonAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        crate::nodes::Button::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            label,
            events.to_owned()?.into_queue(),
        )
    }

    /// Binds the concrete combo model to this factory's live window-owning runtime.
    fn create_combo_box(
        &self,
        parent: ComRef<'_, IWindowAbi>,
        menu_text: NcCopyFromBufferOffset<'_, u8>,
        entries: NcCopyFromBufferOffset<'_, ChoiceMenuEntry>,
        selection: ChoiceSelection,
        events: neocogi_com_sdk::NcValueRef<'_, neocogi_ui::events::EventBinding>,
    ) -> Result<neocogi_com_sdk::ComBox<ComboAbi>, NcStatus> {
        self.services.host.check_mutation()?;
        let queue = events.to_owned()?.into_queue();
        let (inbox, receiver) = crate::nodes::widget_object::CompositeEvents::new(queue.is_some());
        let binding = neocogi_ui::events::EventBinding::from_queue(receiver.as_ref().map(ComPtr::as_com_ref))?;
        let menu = self
            .services
            .choices
            .create_choice_menu(parent, menu_text, entries, selection, neocogi_com_sdk::NcValueRef::new(&binding)?)?;
        crate::nodes::Combo::create_com(
            self.services.host.clone(),
            self.services.resources.clone(),
            menu,
            crate::nodes::widgets::DEFAULT_COMBO_PLACEHOLDER.to_owned(),
            inbox,
            queue,
        )
    }
}
