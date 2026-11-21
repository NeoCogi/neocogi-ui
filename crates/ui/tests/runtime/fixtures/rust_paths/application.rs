//! Compiles optional form fields using both spellings of the relocated contract path.
#[allow(dead_code)]
mod absolute;
#[allow(dead_code)]
mod plain;

#[cfg(test)]
mod tests {
    use super::*;
    use path_contracts::r#type::{CounterAbi, CounterChanged, CounterEvent, ICounterEventAbi};

    /// Both field projections resolve to the same real ABI type across Cargo packages.
    #[test]
    fn raw_and_absolute_bindings_share_types_and_getter_values() {
        let _: fn(&plain::Form) -> &neocogi_ui_contracts::Widget<CounterAbi> = |form| &form.widget_counter;
        let _: fn(&absolute::Form) -> &neocogi_ui_contracts::Widget<CounterAbi> = |form| &form.widget_counter;
        let snapshot = path_contracts::r#type::changed(CounterEvent::Changed(CounterChanged { value: 42 })).unwrap();
        let event = snapshot.query_weak::<ICounterEventAbi>().unwrap();
        assert!(matches!(event.value().unwrap(), CounterEvent::Changed(value) if value.value == 42));
    }
}

// The fixture final executable explicitly owns its process runtime.
extern crate neocogi_com_host as _;

#[cfg(test)]
mod catalog_behavior {
    use neocogi_com_sdk::{ComStringExt, NcOutputBuffer};
    use neocogi_ui::document::{CustomWidgetRegistry, Document, Loader, Node, Resources, WidgetSpec, design, editor_settings};
    use neocogi_ui::{ButtonAbi, GridLimits};

    /// A revised provider object must be discovered explicitly, with the old snapshot intact.
    #[test]
    fn stable_catalog_ordinals_bind_widgets_and_editors() {
        let runtime = neocogi_com_host::initialize_runtime();
        let assets = neocogi_ui::support::test_support::test_asset_data_with_font_sizes(&[("body", 12)]).into_bundle().unwrap();
        let gfx = neocogi_ui::support::test_support::gfx_factory(runtime);
        let ui = neocogi_ui::nodes::bind_builtin_nodes(neocogi_ui::runtime::create_runtime_from_assets(assets.as_com_ref(), gfx.as_com_ref()).unwrap()).unwrap();
        let formats = neocogi_ui::serialization::Formats::new(neocogi_com_serialization::factory().as_com_ref()).unwrap();
        let kinds = [("catalog.alpha", "Alpha"), ("catalog.beta", "Beta")];
        let catalog = path_contracts::catalog_kinds::catalog(&ui, &formats, kinds, design::DESIGN_DESCRIPTOR_VERSION);

        for index in 0..catalog.widget_count().unwrap() {
            let mut first = NcOutputBuffer::<u8>::new();
            let required = catalog.describe(index, first.output(0, 0)).unwrap() as usize;
            assert!(first.is_empty());
            assert_eq!(catalog.describe(index, first.output(0, required - 1)).unwrap() as usize, required);
            assert!(first.is_empty(), "short output stays uninitialized");
            assert_eq!(catalog.describe(index, first.output(0, required)).unwrap() as usize, required);
            let mut repeated = NcOutputBuffer::<u8>::new();
            assert_eq!(catalog.describe(index, repeated.output(0, required)).unwrap() as usize, required);
            assert_eq!(&*first, &*repeated);
        }

        let mut original = CustomWidgetRegistry::new();
        original.register_catalog(&formats, catalog).unwrap();
        let mut revised = CustomWidgetRegistry::new();
        let invalid = path_contracts::catalog_kinds::catalog(&ui, &formats, kinds, 12);
        assert!(revised.register_catalog(&formats, invalid).is_err());
        assert_eq!(revised.kinds().count(), 0, "a failing final record rejects the entire catalog");
        let reordered = path_contracts::catalog_kinds::catalog(
            &ui,
            &formats,
            [("catalog.beta", "New Beta"), ("catalog.alpha", "New Alpha")],
            design::DESIGN_DESCRIPTOR_VERSION,
        );
        assert!(original.register_catalog(&formats, reordered.clone()).unwrap_err().contains("Duplicate"));
        revised.register_catalog(&formats, reordered).unwrap();

        for (registry, expected) in [(&original, ["Alpha settings", "Beta settings"]), (&revised, ["New Alpha settings", "New Beta settings"])] {
            let loader = Loader::new_with_custom(&formats, ui.clone(), None, Resources::new(), registry.clone(), GridLimits { max_columns: 64, max_rows: 256 }).unwrap();
            for ((kind, _), expected) in kinds.into_iter().zip(expected) {
                let spec = registry.default_spec(kind).unwrap();
                let WidgetSpec::Custom { settings, .. } = &spec else { unreachable!() };
                let editor = registry.create_editor(kind, &ui, settings).unwrap().unwrap();
                let mut editor_view = editor.downgrade();
                let view = editor_view.take_view().unwrap().query::<ButtonAbi>().unwrap();
                assert_eq!(view.label().unwrap().to_string().unwrap(), expected);
                assert_eq!(design::decode_settings::<String>(&formats, &editor_settings(&editor_view).unwrap()).unwrap(), expected);

                let mut document = Document::new("catalog");
                document.root = Node::new("chosen", spec);
                document.outputs.clear();
                let component = loader.compile(&document).unwrap();
                assert_eq!(component.widget::<ButtonAbi>("chosen").unwrap().label().unwrap(), expected);
            }
        }
    }
}
