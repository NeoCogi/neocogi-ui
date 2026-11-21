// Generated optional widget fields from a validated UI document.
/// Checked widget fields expose their own getters and setters.
/// Resolve a new Form after replacement; old handles observe widget closure.
pub struct Form {
    /// Authored widget "root"; the concrete COM interface is checked when binding.
    pub widget_root: neocogi_ui::Widget<neocogi_ui::LinearAbi>,
    /// Authored widget "title"; the concrete COM interface is checked when binding.
    pub widget_title: neocogi_ui::Widget<neocogi_ui::TextBlockAbi>,
    /// Authored widget "save"; the concrete COM interface is checked when binding.
    pub widget_save: neocogi_ui::Widget<neocogi_ui::ButtonAbi>,
    /// Authored widget "extension"; the concrete COM interface is checked when binding.
    pub widget_extension: neocogi_ui::Widget<neocogi_ui_samples::abi::CounterAbi>,
}
/// Resolves concrete fields after construction has installed every receiver.
pub fn bind(
    component: &neocogi_ui::document::Component,
) -> Result<Form, neocogi_com_sdk::NcStatus> {
    let form = Form {
        widget_root: component.widget::<neocogi_ui::LinearAbi>("root")?,
        widget_title: component.widget::<neocogi_ui::TextBlockAbi>("title")?,
        widget_save: component.widget::<neocogi_ui::ButtonAbi>("save")?,
        widget_extension: component.widget::<neocogi_ui_samples::abi::CounterAbi>("extension")?,
    };
    Ok(form)
}
