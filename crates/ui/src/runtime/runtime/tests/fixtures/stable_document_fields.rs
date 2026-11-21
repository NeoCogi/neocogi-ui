
#[cfg(test)]
#[deny(warnings)]
mod stable_document_fields {
    use neocogi_ui::document::{Document, Loader, Resources};
    use neocogi_ui::{ButtonAbi, GridLimits};

    #[allow(dead_code)]
    mod before {
        include!("before.rs");
    }

    #[allow(dead_code)]
    mod after {
        include!("after.rs");
    }

    /// The public field access expressions stay identical in both consumers.
    macro_rules! check_application {
        ($bindings:ident, $component:expr) => {{
            let component = &$component;
            let form = $bindings::bind(component)?;
            for (field, key, label) in [
                (form.widget_savez2ddraft, "save-draft", "Draft A"),
                (form.widget_savez5fdraft, "save_draft", "Draft B"),
                (form.widget_z53ave, "Save", "Capital"),
                (form.widget_z21zc3za90z7a, "!é0z", "UTF-8"),
                (form.widget_9, "9", "Digit"),
            ] {
                let expected = component.widget::<ButtonAbi>(key)?;
                assert!(field.as_interface().same_object(expected.as_interface()));
                assert_eq!(field.label()?, label);
            }
        }};
    }

    /// Compile both regenerated modules under strict lints and resolve their real COM widgets.
    #[test]
    fn exact_keys_survive_tree_edits() -> Result<(), Box<dyn std::error::Error>> {
        let asset_fixture = neocogi_ui::support::test_support::test_asset_data_with_font_sizes(&[("body", 12)]);
        let assets = asset_fixture.into_bundle()?;
        let gfx = neocogi_ui::support::test_support::gfx_factory(crate::host_runtime());
        let ui = neocogi_ui::nodes::bind_builtin_nodes(neocogi_ui::runtime::create_runtime_from_assets(assets.as_com_ref(), gfx.as_com_ref())?)?;
        let formats = crate::test_formats();
        let loader = Loader::new(&formats, ui, None, Resources::new(), GridLimits { max_columns: 64, max_rows: 256 })?;
        check_application!(before, loader.compile(&Document::from_json(&formats, include_bytes!("before.json"))?)?);
        check_application!(after, loader.compile(&Document::from_json(&formats, include_bytes!("after.json"))?)?);
        Ok(())
    }
}
