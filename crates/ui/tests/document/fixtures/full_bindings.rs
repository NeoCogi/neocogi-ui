// Generated optional widget fields from a validated UI document.
/// Checked widget fields expose their own getters and setters.
/// Resolve a new Form after replacement; old handles observe widget closure.
pub struct Form {
    /// Authored widget "root"; the concrete COM interface is checked when binding.
    pub widget_root: neocogi_ui::Widget<neocogi_ui::LinearAbi>,
    /// Authored widget "button"; the concrete COM interface is checked when binding.
    pub widget_button: neocogi_ui::Widget<neocogi_ui::ButtonAbi>,
    /// Authored widget "check"; the concrete COM interface is checked when binding.
    pub widget_check: neocogi_ui::Widget<neocogi_ui::CheckboxAbi>,
    /// Authored widget "text"; the concrete COM interface is checked when binding.
    pub widget_text: neocogi_ui::Widget<neocogi_ui::TextboxAbi>,
    /// Authored widget "slider"; the concrete COM interface is checked when binding.
    pub widget_slider: neocogi_ui::Widget<neocogi_ui::SliderAbi>,
    /// Authored widget "scroll"; the concrete COM interface is checked when binding.
    pub widget_scroll: neocogi_ui::Widget<neocogi_ui::ScrollbarAbi>,
    /// Authored widget "split"; the concrete COM interface is checked when binding.
    pub widget_split: neocogi_ui::Widget<neocogi_ui::SplitViewAbi>,
    /// Authored widget "combo"; the concrete COM interface is checked when binding.
    pub widget_combo: neocogi_ui::Widget<neocogi_ui::ComboAbi>,
    /// Authored widget "disclosure"; the concrete COM interface is checked when binding.
    pub widget_disclosure: neocogi_ui::Widget<neocogi_ui::DisclosureAbi>,
}
/// Resolves concrete fields after construction has installed every receiver.
pub fn bind(
    component: &neocogi_ui::document::Component,
) -> Result<Form, neocogi_com_sdk::NcStatus> {
    let form = Form {
        widget_root: component.widget::<neocogi_ui::LinearAbi>("root")?,
        widget_button: component.widget::<neocogi_ui::ButtonAbi>("button")?,
        widget_check: component.widget::<neocogi_ui::CheckboxAbi>("check")?,
        widget_text: component.widget::<neocogi_ui::TextboxAbi>("text")?,
        widget_slider: component.widget::<neocogi_ui::SliderAbi>("slider")?,
        widget_scroll: component.widget::<neocogi_ui::ScrollbarAbi>("scroll")?,
        widget_split: component.widget::<neocogi_ui::SplitViewAbi>("split")?,
        widget_combo: component.widget::<neocogi_ui::ComboAbi>("combo")?,
        widget_disclosure: component.widget::<neocogi_ui::DisclosureAbi>("disclosure")?,
    };
    Ok(form)
}
