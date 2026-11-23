use super::*;
use neocogi_ui_contracts::gfx::AssetTables;

/// Consumer adapter keeping runtime rendering assertions outside asset production code.
struct TestTheme {
    /// Authored display name checked by theme selection tests.
    name: String,
    /// Native view imported through the real COM consumer boundary.
    bundle: neocogi_ui::support::SkinBundle,
}
impl TestTheme {
    /// Publishes one compiled result and imports it through the UI exactly once.
    fn new(theme: LoadedTheme) -> Self {
        let source = theme.data.into_bundle().unwrap();
        let imported = neocogi_ui::support::assets::ImportedAssets::read(source.as_com_ref(), None).unwrap();
        Self {
            name: theme.name,
            bundle: imported.bundle().clone(),
        }
    }
    /// Borrows the resolved runtime pair for measurement and patch assertions.
    fn bundle(&self) -> &neocogi_ui::support::SkinBundle {
        &self.bundle
    }
    /// Borrows the authored name retained independently of compilation inputs.
    fn name(&self) -> &str {
        &self.name
    }
}

/// Reproduces the tiny baseline fixture without loading external resource files.
fn test_atlas() -> AssetData {
    let mut names = String::from("body");
    let mut icons = Vec::new();
    let icon_names = IconRole::ALL.map(|role| role.canonical_name().expect("IconRole::ALL contains only declared IDL values"));
    for name in core::iter::once("white").chain(icon_names) {
        let first = names.len() as u32;
        names.push_str(name);
        icons.push(AssetIcon {
            name: AssetRange { first, count: name.len() as u32 },
            rect: Rect { x: 0, y: 0, width: 1, height: 1 },
        });
    }
    let glyphs = ['_', 'a', 'b']
        .map(|character| AssetGlyph {
            scalar: character as u32,
            offset_x: 0,
            offset_y: 0,
            advance_x: 8,
            advance_y: 0,
            rect: Rect { x: 0, y: 0, width: 1, height: 1 },
        })
        .to_vec();
    let mut data = AssetData {
        pixels: vec![255; 4].into(),
        tables: AssetTables {
            size: Size { width: 1, height: 1 },
            names: names.into_bytes().into(),
            fonts: vec![AssetFont {
                name: AssetRange { first: 0, count: 4 },
                glyphs: AssetRange { first: 0, count: 3 },
                line_size: 10,
                baseline: 8,
                font_size: 10,
            }]
            .into(),
            glyphs: glyphs.into(),
            icons: icons.into(),
            metrics: AssetMetrics::default(),
            chrome: neocogi_ui_contracts::appearance::default_chrome(),
            surfaces: vec![].into(),
            controls: vec![].into(),
            menus: vec![].into(),
            window_chrome: vec![].into(),
        },
    };
    // The same flat compiler supplies all omitted appearances in real theme construction.
    neocogi_ui_contracts::appearance::apply_flat(&mut data, Insets::uniform(1), &FlatPalette::default());
    data.validate().unwrap();
    data
}

/// A wire enum can carry any byte, so admission must reject undeclared caption policies.
#[test]
fn caption_placement_and_spacing_are_validated_before_bundle_publication() {
    let mut data = test_atlas();
    data.tables.chrome.bank_order = 2u8.into();
    assert_eq!(data.validate(), Err(neocogi_com_sdk::NC_E_INVALID_ARG));

    data.tables.chrome.bank_order = CaptionBankOrder::MaximizeThenMinimize;
    data.tables.chrome.placement = 2u8.into();
    assert_eq!(data.validate(), Err(neocogi_com_sdk::NC_E_INVALID_ARG));

    data.tables.chrome.placement = CaptionPlacement::OuterEqual;
    data.tables.chrome.edge_spacing = -1;
    assert_eq!(data.validate(), Err(neocogi_com_sdk::NC_E_INVALID_ARG));

    data.tables.chrome.edge_spacing = 2;
    data.tables.chrome.placement = CaptionPlacement::TitleCentered;
    assert_eq!(data.validate(), Ok(()));
}

/// Iterates generated visual fields only to compare complete producer output in tests.
fn appearance_visuals(tables: &AssetTables) -> impl Iterator<Item = &AssetVisual> {
    let surfaces = tables.surfaces.iter().flat_map(|values| [&values.normal, &values.disabled]);
    let controls = tables.controls.iter().flat_map(|values| {
        [
            &values.disabled,
            &values.enabled.normal,
            &values.enabled.hovered,
            &values.enabled.pressed,
            &values.focused.normal,
            &values.focused.hovered,
            &values.focused.pressed,
        ]
    });
    let menus = tables.menus.iter().flat_map(|values| {
        [
            &values.normal,
            &values.hovered,
            &values.pressed,
            &values.focused,
            &values.open,
            &values.disabled,
        ]
    });
    let chrome = tables.window_chrome.iter().flat_map(|values| [&values.base, &values.active, &values.disabled]);
    surfaces.chain(controls).chain(menus).chain(chrome)
}

/// Asserts exact portable output while interpreting only the generated patch union tag.
fn assert_data_equivalent(left: &AssetData, right: &AssetData) {
    assert_eq!(left.tables.size, right.tables.size);
    assert_eq!(left.pixels, right.pixels);
    assert_eq!(left.tables.fonts, right.tables.fonts);
    assert_eq!(left.tables.glyphs, right.tables.glyphs);
    assert_eq!(left.tables.icons, right.tables.icons);
    assert_eq!(left.tables.names, right.tables.names);
    assert_eq!(left.tables.metrics, right.tables.metrics);
    assert_eq!(left.tables.chrome, right.tables.chrome);
    let left_visuals = appearance_visuals(&left.tables).collect::<Vec<_>>();
    let right_visuals = appearance_visuals(&right.tables).collect::<Vec<_>>();
    assert_eq!(left_visuals.len(), right_visuals.len());
    for (left, right) in left_visuals.into_iter().zip(right_visuals) {
        assert_eq!(left.insets, right.insets);
        assert_eq!(left.center_visible, right.center_visible);
        assert_eq!(left.content_color, right.content_color);
        assert_eq!(left.patch, right.patch);
    }
}
use neocogi_ui_contracts::gfx::abi::{ChromeRole, ControlRole, MenuRole};
use std::fs;

/// Installs one repository-bundled theme through the same filesystem and PNG path as Context.
fn install_bundled_theme(relative_path: &str) -> (TestTheme, usize) {
    // Resolve from the Cargo manifest so tests remain independent of the process working dir.
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/package-inputs").join(relative_path);
    let loaded = load(&crate::test_formats(), path.as_path(), &test_atlas()).expect("bundled theme must load through the complete entry point");
    let loaded = TestTheme::new(loaded);
    let image_count = loaded
        .bundle()
        .atlas()
        .clone_icon_table()
        .iter()
        .filter(|(name, _)| name.starts_with("@neocogi-theme-image/"))
        .count();
    (loaded, image_count)
}

/// Executes a parsed test document through the same statically linked GFX services as `load`.
fn install_definition(document: ThemeDocument, base: &AssetData) -> LoadedTheme {
    // Schema-focused tests construct definitions from inline COM JSON, but they must not regain a
    // private native builder path merely for convenience.
    load_offline(document, base, &mut FileAssets).expect("test theme recipe must execute")
}

/// Verifies an embedded host can compile the same complete theme without filesystem access in
/// the loader itself.
#[test]
fn in_memory_theme_uses_the_supplied_asset_provider() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/package-inputs/themes/windows-95/theme.json");
    let definition = fs::read(&path).expect("read bundled theme definition for test");
    let loaded = load_bytes(&crate::test_formats(), path.as_path(), definition.as_slice(), &test_atlas(), &mut FileAssets)
        .expect("in-memory theme must resolve every asset through the supplied provider");
    let loaded = TestTheme::new(loaded);

    assert_eq!(loaded.name(), "Windows 95");
    assert!(
        loaded
            .bundle()
            .atlas()
            .clone_icon_table()
            .iter()
            .any(|(name, _)| name.starts_with("@neocogi-theme-image/"))
    );
}

/// Offline export and plugin-facing loading execute one recipe into byte-for-byte equivalent data.
#[test]
fn offline_and_supplied_gfx_entrypoints_publish_equivalent_complete_revisions() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/package-inputs/themes/windows-95/theme.json");
    let base = test_atlas();
    let offline = load(&crate::test_formats(), path.as_path(), &base).expect("offline entrypoint must execute the theme recipe");

    let base_bundle = base.clone().into_bundle().expect("test base must publish");
    let loader: ComPtr<AssetLoaderAbi> = AssetLoaderObject::from_value(AssetLoaderObject::default())
        .query()
        .expect("AssetLoaderObject declares AssetLoader");
    let publisher: ComPtr<AssetPublisherAbi> = AssetPublisherObject::from_value(AssetPublisherObject::default())
        .query()
        .expect("AssetPublisherObject declares AssetPublisher");
    let runtime_bundle = load_with_gfx(
        &crate::test_formats(),
        path.as_path(),
        base_bundle.as_com_ref(),
        loader.as_com_ref(),
        publisher.as_com_ref(),
    )
    .expect("plugin-facing entrypoint must execute the theme recipe");
    let runtime = AssetData::read(runtime_bundle.as_com_ref()).expect("runtime output must be canonical portable data");

    assert_eq!(offline.name(), "Windows 95");
    assert_data_equivalent(offline.data(), &runtime);
}

/// Failed resource execution retains the authored path, typed operation, status, and GFX detail.
#[test]
fn invalid_recipe_image_reports_the_shared_executor_diagnostic() {
    /// Deterministic source supplying bytes that cannot be decoded as PNG.
    struct InvalidImageSource;

    impl AssetSource for InvalidImageSource {
        /// Verifies the recipe resolved the relative path before requesting its contents.
        fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
            assert_eq!(path, Path::new("invalid-image.png"));
            Ok(b"not a png".to_vec())
        }
    }

    let definition = br#"{"schema_version":3,"name":"Invalid image","appearances":{"surface":{"$map":[["panel",{"normal":{"$some":{"patch":{"$some":{"$case":"Image","$value":{"path":"invalid-image.png"}}}}}}]]}}}"#;
    let mut base = test_atlas();
    base.tables.size = Size { width: 64, height: 64 };
    base.pixels = vec![255; 64 * 64 * 4].into();
    base.validate().expect("expanded test base must remain canonical");
    let error = match load_bytes(&crate::test_formats(), Path::new("theme.json"), definition, &base, &mut InvalidImageSource) {
        Ok(_) => panic!("invalid image bytes must fail in the common GFX executor"),
        Err(error) => error,
    };

    assert!(
        matches!(
            &error,
            ThemeLoadError::GfxBuild {
                operation: "image decoding",
                asset: Some(path),
                status: neocogi_com_sdk::NC_E_INVALID_ARG,
                diagnostic: Some(detail),
            } if path == Path::new("invalid-image.png") && !detail.is_empty()
        ),
        "unexpected executor diagnostic: {error:?}"
    );
}

/// Verifies missing state patches remain state-specific flat fallbacks after palette replacement.
#[test]
fn omitted_patch_states_use_theme_flat_colors() {
    let document = ThemeDocument::parse_for_test(
        r#"{"schema_version":3,"name":"Flat only","skin":{"palette":{"button":{"r":1,"g":2,"b":3,"a":255},"button_hovered":{"r":4,"g":5,"b":6,"a":255},"disabled_background":{"r":7,"g":8,"b":9,"a":255}}},"appearances":{"control":{"$map":[["button",{"insets":{"$some":{"left":2,"top":2,"right":2,"bottom":2}}}]]}}}"#,
    )
    .expect("test definition must match the strict schema");
    let loaded = install_definition(document, &test_atlas());
    let loaded = TestTheme::new(loaded);

    let normal = loaded
        .bundle()
        .skin()
        .control(ControlRole::Button, ControlState::Enabled(PointerState::Normal))
        .patch;
    let hovered = loaded
        .bundle()
        .skin()
        .control(ControlRole::Button, ControlState::Enabled(PointerState::Hovered))
        .patch;
    let disabled = loaded.bundle().skin().control(ControlRole::Button, ControlState::Disabled).patch;
    assert_eq!(normal.insets.left, 2);
    assert!(matches!(
        normal.content,
        neocogi_ui::support::NinePatchContent::Flat { cells }
            if matches!(cells.center, neocogi_ui::support::NinePatchCell::Color { color } if color.r == 1)
    ));
    assert!(matches!(
        hovered.content,
        neocogi_ui::support::NinePatchContent::Flat { cells }
            if matches!(cells.center, neocogi_ui::support::NinePatchCell::Color { color } if color.r == 4)
    ));
    assert!(matches!(
        disabled.content,
        neocogi_ui::support::NinePatchContent::Flat { cells }
            if matches!(cells.center, neocogi_ui::support::NinePatchCell::Color { color } if (color.r, color.g, color.b) == (7, 8, 9))
    ));
}

/// Verifies one state can replace text and glyph color without supplying background artwork.
#[test]
fn state_content_color_override_does_not_require_a_patch() {
    let document = ThemeDocument::parse_for_test(
        r#"{"schema_version":3,"name":"Content-color states","skin":{"palette":{"menu_foreground":{"r":1,"g":2,"b":3,"a":255}}},"appearances":{"menu":{"$map":[["item",{"hovered":{"$some":{"content_color":{"$some":{"r":250,"g":251,"b":252,"a":255}}}},"disabled":{"$some":{"content_color":{"$some":{"r":90,"g":91,"b":92,"a":255}}}}}]]}}}"#,
    )
    .expect("content-color-only states must match the strict schema");
    let loaded = install_definition(document, &test_atlas());
    let loaded = TestTheme::new(loaded);

    let normal = loaded.bundle().skin().menu(MenuRole::Item, MenuState::Normal).content_color;
    let hovered = loaded.bundle().skin().menu(MenuRole::Item, MenuState::Hovered).content_color;
    let disabled = loaded.bundle().skin().menu(MenuRole::Item, MenuState::Disabled).content_color;
    assert_eq!((normal.r, normal.g, normal.b, normal.a), (1, 2, 3, 255));
    assert_eq!((hovered.r, hovered.g, hovered.b, hovered.a), (250, 251, 252, 255));
    assert_eq!((disabled.r, disabled.g, disabled.b, disabled.a), (90, 91, 92, 255));
}

/// Verifies a solid patch is resource-free and covers every cell while retaining role geometry.
#[test]
fn solid_patch_compiles_without_rebuilding_the_atlas() {
    let document = ThemeDocument::parse_for_test(
        r#"{"schema_version":3,"name":"Solid panel","appearances":{"surface":{"$map":[["panel",{"insets":{"$some":{"left":2,"top":3,"right":4,"bottom":5}},"normal":{"$some":{"patch":{"$some":{"$case":"Solid","$value":{"color":{"r":11,"g":22,"b":33,"a":255}}}}}}}]]}}}"#,
    )
    .expect("solid patch must match the strict tagged schema");
    let base = test_atlas();
    let loaded = install_definition(document, &base);
    assert_eq!(loaded.data.pixels, base.pixels);
    assert_eq!(loaded.data.tables.icons, base.tables.icons);
    let loaded = TestTheme::new(loaded);
    let patch = loaded.bundle().skin().surface(SurfaceRole::Panel, SurfaceState::Normal).patch;

    assert_eq!((patch.insets.left, patch.insets.top, patch.insets.right, patch.insets.bottom), (2, 3, 4, 5));
    assert!(matches!(
        patch.content,
        neocogi_ui::support::NinePatchContent::Flat { cells }
            if matches!(cells.top_left, neocogi_ui::support::NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == (11, 22, 33, 255))
                && matches!(cells.center, neocogi_ui::support::NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == (11, 22, 33, 255))
    ));
}

/// Shadow offsets and appearance states survive COM JSON persistence and real bundle publication.
#[test]
fn window_shadow_recipe_preserves_offset_and_inactive_transparency() {
    let document = ThemeDocument::from_bytes(&crate::test_formats(),
        Path::new("theme.json"),
        br#"{"schema_version":3,"name":"Outside shadow","skin":{"window_chrome":{"shadow_offset":{"x":-2,"y":3}}},"appearances":{"chrome":{"$map":[["window_shadow",{"active":{"$some":{"patch":{"$some":{"$case":"Solid","$value":{"color":{"r":0,"g":0,"b":0,"a":255}}}}}}}]]}}}"#,
    )
    .unwrap();
    assert_eq!(
        ThemeDocument::from_bytes(
            &crate::test_formats(),
            Path::new("theme.json"),
            &document.to_bytes(&crate::test_formats()).unwrap()
        )
        .unwrap(),
        document
    );
    let loaded = TestTheme::new(install_definition(document, &test_atlas()));
    let style = loaded.bundle().skin();
    let offset = style.window_chrome().shadow_offset;
    assert_eq!((offset.x, offset.y), (-2, 3));
    for state in [ChromeState::Base, ChromeState::Active, ChromeState::Disabled] {
        let neocogi_ui::support::NinePatchContent::Flat { cells } = style.chrome(ChromeRole::WindowShadow, state).patch.content else {
            panic!("shadow recipe uses a flat patch")
        };
        match state {
            ChromeState::Active => assert!(matches!(cells.center, neocogi_ui::support::NinePatchCell::Color { color } if color.a == 255 && color.r == 0)),
            ChromeState::Base | ChromeState::Disabled => assert!(matches!(cells.center, neocogi_ui::support::NinePatchCell::Empty)),
        }
    }
}

/// Verifies image-only data cannot exist beside or inside the wrong patch alternative.
#[test]
fn patch_variants_reject_meaningless_field_combinations() {
    let invalid_states = [
        (r#"{"source_insets":{"$some":{"left":1,"top":1,"right":1,"bottom":1}}}"#, "source_insets"),
        (
            r#"{"patch":{"$some":{"$case":"Solid","$value":{"color":{"r":1,"g":2,"b":3,"a":255},"path":"unused.png"}}}}"#,
            "path",
        ),
        (
            r#"{"patch":{"$some":{"$case":"Image","$value":{"tint":{"$some":{"r":255,"g":255,"b":255,"a":255}}}}}}"#,
            "path",
        ),
    ];

    for (state, rejected_field) in invalid_states {
        let source =
            format!(r#"{{"schema_version":3,"name":"Invalid patch","appearances":{{"surface":{{"$map":[["panel",{{"normal":{{"$some":{state}}}}}]]}}}}}}"#);
        let error = match ThemeDocument::parse_for_test(&source) {
            Ok(_) => panic!("meaningless `{rejected_field}` combination must be rejected"),
            Err(error) => error,
        };
        assert!(
            matches!(&error, ThemeLoadError::DefinitionSyntax { source, .. } if source.path.contains("appearances") && source.status == neocogi_com_sdk::NC_E_INVALID_ARG),
            "diagnostic must identify `{rejected_field}`: {error}"
        );
    }
}

/// Verifies the strict schema rejects misspelled fields instead of silently ignoring them.
#[test]
fn unknown_json_fields_are_rejected() {
    let error = match ThemeDocument::parse_for_test(r#"{"schema_version":3,"name":"Broken","appearences":{}}"#) {
        Ok(_) => panic!("misspelled root field must be rejected"),
        Err(error) => error,
    };
    assert!(matches!(error, ThemeLoadError::DefinitionSyntax { source, .. } if source.message.contains("unconsumed record fields")));
}

/// Verifies the loader accepts exactly the current schema without maintaining compatibility branches.
#[test]
fn a_different_theme_schema_is_not_accepted_as_a_compatibility_format() {
    let error = match ThemeDocument::parse_for_test(r#"{"schema_version":99,"name":"Future"}"#) {
        Ok(_) => panic!("a future schema must not enter the current compiler"),
        Err(error) => error,
    };

    // An exact version check keeps parsing deterministic without aliases or migration code.
    assert!(matches!(
        error,
        ThemeLoadError::UnsupportedSchema {
            expected: THEME_SCHEMA_VERSION,
            actual: 99,
        }
    ));
}

/// Verifies the removed composition feature cannot silently return through a permissive root.
#[test]
fn extends_is_rejected_as_an_unknown_schema_field() {
    let error = match ThemeDocument::parse_for_test(r#"{"schema_version":3,"name":"Child","extends":"parent.json"}"#) {
        Ok(_) => panic!("a parent link must not be accepted by the single-file schema"),
        Err(error) => error,
    };

    // Explicit rejection distinguishes removal from accidentally ignoring the obsolete field.
    assert!(matches!(error, ThemeLoadError::DefinitionSyntax { source, .. } if source.message.contains("unconsumed record fields")));
}

/// Verifies misspelled appearance keys are rejected directly by the concrete role enum.
#[test]
fn unknown_appearance_role_key_is_rejected_during_decode() {
    let error = match ThemeDocument::parse_for_test(r#"{"schema_version":3,"name":"Broken role","appearances":{"control":{"$map":[["buton",{}]]}}}"#) {
        Ok(_) => panic!("an unknown control role must not enter theme compilation"),
        Err(error) => error,
    };

    assert!(
        matches!(error, ThemeLoadError::DefinitionSyntax { source, .. } if source.message.contains("unknown appearance role") && source.path.contains("control"))
    );
}

/// Verifies a declared font catalog is complete rather than silently borrowing a missing role
/// from whichever atlas happened to be active while the theme was loaded.
#[test]
fn font_catalog_requires_all_five_original_roles() {
    let error = match ThemeDocument::parse_for_test(
        r#"{"schema_version":3,"name":"Incomplete fonts","fonts":{"$some":{"texture_width":512,"texture_height":256,"body":{"path":"body.ttf","size":12},"small":{"path":"body.ttf","size":10},"title":{"path":"title.ttf","size":12},"heading":{"path":"body.ttf","size":18}}}}"#,
    ) {
        Ok(_) => panic!("missing mono role must violate the strict font schema"),
        Err(error) => error,
    };
    assert!(matches!(error, ThemeLoadError::DefinitionSyntax { source, .. } if source.path.contains("mono") && source.message.contains("missing field")));
}

/// An older catalog rebuild keeps the document title name required by a newer base bundle.
#[test]
fn old_font_recipe_preserves_a_base_document_title() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/package-inputs/themes/windows-95/theme.json");
    let mut document = ThemeDocument::read(&crate::test_formats(), &path).unwrap();
    document.fonts_mut().unwrap().document_title = None;
    let base = crate::support::test_support::test_asset_data_with_font_sizes(&[("body", 12), ("document_title", 24)]);
    let loaded = install_definition(document, &base);
    let base = base.into_bundle().unwrap();
    let original = crate::support::assets::ImportedAssets::read(base.as_com_ref(), None).unwrap();
    let revision = loaded.data.into_revision(base.as_com_ref()).unwrap();
    let imported = crate::support::assets::ImportedAssets::read(revision.as_com_ref(), Some(&original.catalog())).unwrap();
    let atlas = imported.bundle().atlas();
    assert_eq!(atlas.get_font_size(atlas.font_id("document_title").unwrap()), 18);
}

/// Verifies a theme-owned semantic icon set is complete rather than mixing unrelated base
/// artwork into whichever roles the document forgot to declare.
#[test]
fn icon_catalog_requires_every_semantic_role() {
    let error = match ThemeDocument::parse_for_test(
        r#"{"schema_version":3,"name":"Incomplete icons","icons":{"$some":{"close":{"path":"close.png"},"expand":{"path":"expand.png"},"collapse":{"path":"collapse.png"},"check":{"path":"check.png"},"expand_down":{"path":"expand-down.png"},"open_folder":{"path":"open-folder.png"},"closed_folder":{"path":"closed-folder.png"}}}}"#,
    ) {
        Ok(_) => panic!("missing file icon role must violate the strict icon schema"),
        Err(error) => error,
    };
    assert!(matches!(error, ThemeLoadError::DefinitionSyntax { source, .. } if source.path.contains("file") && source.message.contains("missing field")));
}

/// A dedicated combo part may replace its face and glyph color without changing command buttons.
#[test]
fn combo_indicator_artwork_is_independent_of_button_states() {
    let document = ThemeDocument::parse_for_test(
        r#"{"schema_version":3,"name":"Combo indicator role","skin":{"metrics":{"combo_indicator_width":20}},"appearances":{"control":{"$map":[["button",{"enabled":{"normal":{"$some":{"patch":{"$some":{"$case":"Solid","$value":{"color":{"r":10,"g":20,"b":30,"a":255}}}}}}}}],["combo_indicator",{"enabled":{"normal":{"$some":{"content_color":{"$some":{"r":0,"g":0,"b":0,"a":0}},"patch":{"$some":{"$case":"Solid","$value":{"color":{"r":40,"g":50,"b":60,"a":255}}}}}}}}]]}}}"#,
    )
    .unwrap();
    let loaded = TestTheme::new(install_definition(document, &test_atlas()));
    let style = loaded.bundle().skin();
    let state = ControlState::Enabled(PointerState::Normal);
    assert_eq!(style.metrics().combo_indicator_width, 20);
    assert_eq!(style.control(ControlRole::ComboIndicator, state).content_color.a, 0);
    let neocogi_ui::support::NinePatchContent::Flat { cells: indicator } = style.control(ControlRole::ComboIndicator, state).patch.content else {
        panic!("the combo part uses its authored solid patch");
    };
    let neocogi_ui::support::NinePatchContent::Flat { cells: button } = style.control(ControlRole::Button, state).patch.content else {
        panic!("the command button retains its separate patch");
    };
    assert!(matches!(indicator.center, neocogi_ui::support::NinePatchCell::Color { color } if color.r == 40));
    assert!(matches!(button.center, neocogi_ui::support::NinePatchCell::Color { color } if color.r == 10));
}

/// Verifies the bundled Windows theme and every original PNG install through the public schema.
#[test]
fn bundled_windows_95_theme_reuses_shared_png_regions() {
    let (loaded, images) = install_bundled_theme("themes/windows-95/theme.json");
    assert_eq!(loaded.name(), "Windows 95");
    assert_eq!(images, 10, "each shared PNG path must be baked exactly once");
    assert_eq!(loaded.bundle().skin().window_chrome().minimized_content_height, 2);
    assert_eq!(loaded.bundle().skin().window_chrome().edge_spacing, 2);
    assert_eq!(loaded.bundle().skin().window_chrome().placement, CaptionPlacement::TitleCentered);
    assert_eq!(loaded.bundle().skin().window_chrome().bank_order, CaptionBankOrder::MaximizeThenMinimize);
    assert_eq!(loaded.bundle().skin().metrics().scrollbar_mode, ScrollbarMode::EndButtonsProportional);
    assert_eq!(loaded.bundle().skin().metrics().combo_indicator_width, 16);
    for state in [
        ControlState::Enabled(PointerState::Normal),
        ControlState::Enabled(PointerState::Hovered),
        ControlState::Enabled(PointerState::Pressed),
        ControlState::Focused(PointerState::Normal),
        ControlState::Focused(PointerState::Hovered),
        ControlState::Focused(PointerState::Pressed),
        ControlState::Disabled,
    ] {
        let arrow = loaded.bundle().skin().control(ControlRole::ScrollbarArrow, state);
        let button = loaded.bundle().skin().control(ControlRole::Button, state);
        let (neocogi_ui::support::NinePatchContent::Image { image: arrow_image }, neocogi_ui::support::NinePatchContent::Image { image: button_image }) =
            (arrow.patch.content, button.patch.content)
        else {
            panic!("Windows 95 arrow and button states must use baked artwork");
        };
        assert_eq!(
            arrow_image.icon, button_image.icon,
            "themes without arrow artwork reuse button artwork in every state"
        );
        let indicator = loaded.bundle().skin().control(ControlRole::ComboIndicator, state);
        let neocogi_ui::support::NinePatchContent::Image { image: indicator_image } = indicator.patch.content else {
            panic!("Win95 combo indicators have dedicated button states");
        };
        let button_state = match state {
            ControlState::Enabled(PointerState::Pressed) | ControlState::Focused(PointerState::Pressed) => ControlState::Enabled(PointerState::Pressed),
            _ => ControlState::Enabled(PointerState::Normal),
        };
        let expected = loaded.bundle().skin().control(ControlRole::Button, button_state).patch;
        let neocogi_ui::support::NinePatchContent::Image { image: expected } = expected.content else {
            panic!("button face artwork");
        };
        assert_eq!(
            indicator_image.icon, expected.icon,
            "Win95 combo arrows keep their own focus and hover treatment"
        );
        assert_eq!(arrow.patch.insets.left, button.patch.insets.left);
        assert_eq!(arrow.content_color.r, button.content_color.r);
    }
    for state in [
        ControlState::Enabled(PointerState::Normal),
        ControlState::Enabled(PointerState::Hovered),
        ControlState::Enabled(PointerState::Pressed),
        ControlState::Focused(PointerState::Normal),
        ControlState::Focused(PointerState::Hovered),
        ControlState::Focused(PointerState::Pressed),
        ControlState::Disabled,
    ] {
        let patch = loaded.bundle().skin().control(ControlRole::ResizeGrip, state).patch;
        let neocogi_ui::support::NinePatchContent::Flat { cells } = patch.content else {
            panic!("Win95 has no resize-grip artwork");
        };
        assert!(
            [
                cells.top_left,
                cells.top,
                cells.top_right,
                cells.left,
                cells.center,
                cells.right,
                cells.bottom_left,
                cells.bottom,
                cells.bottom_right
            ]
            .iter()
            .all(|cell| matches!(cell, neocogi_ui::support::NinePatchCell::Empty))
        );
    }
    let atlas = loaded.bundle().atlas();
    assert_eq!((atlas.width(), atlas.height()), (512, 256));
    assert_eq!(
        atlas.clone_font_table().len(),
        FontRole::COUNT,
        "the bundled theme supplies every semantic font role"
    );
    assert_eq!(atlas.get_font_size(atlas.font_id("heading").unwrap()), 18);
    let insets = loaded.bundle().skin().chrome(ChromeRole::WindowFrame, ChromeState::Base).patch.insets;
    assert_eq!((insets.left, insets.top, insets.right, insets.bottom), (4, 4, 4, 4));
    assert!(matches!(
        loaded.bundle().skin().control(ControlRole::Button, ControlState::Disabled).patch.content,
        neocogi_ui::support::NinePatchContent::Image { .. }
    ));
    assert!(matches!(
        loaded.bundle().skin().chrome(ChromeRole::DialogFrame, ChromeState::Active).patch.content,
        neocogi_ui::support::NinePatchContent::Image { .. }
    ));
    // Caption marks sit on gray button faces, so they use control black rather than white title
    // text. The disabled mark uses the palette's gray disabled control text.
    for role in [
        ControlRole::CloseButton,
        ControlRole::MinimizeButton,
        ControlRole::MaximizeButton,
        ControlRole::RestoreButton,
    ] {
        for state in [
            ControlState::Enabled(PointerState::Normal),
            ControlState::Enabled(PointerState::Hovered),
            ControlState::Enabled(PointerState::Pressed),
        ] {
            let color = loaded.bundle().skin().control(role, state).content_color;
            assert_eq!((color.r, color.g, color.b, color.a), (0, 0, 0, 255));
        }
        let color = loaded.bundle().skin().control(role, ControlState::Disabled).content_color;
        assert_eq!((color.r, color.g, color.b, color.a), (128, 128, 128, 255));
    }
    let title_color = loaded.bundle().skin().chrome(ChromeRole::Title, ChromeState::Active).content_color;
    assert_eq!((title_color.r, title_color.g, title_color.b, title_color.a), (255, 255, 255, 255));
    for state in [ControlState::Focused(PointerState::Normal), ControlState::Focused(PointerState::Hovered)] {
        let disclosure = loaded.bundle().skin().control(ControlRole::Item, state).patch;
        assert!(matches!(
            disclosure.content,
            neocogi_ui::support::NinePatchContent::Flat { cells }
                if matches!(cells.center, neocogi_ui::support::NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == (0, 0, 128, 255))
        ));
        let content_color = loaded.bundle().skin().control(ControlRole::Item, state).content_color;
        assert_eq!((content_color.r, content_color.g, content_color.b, content_color.a), (255, 255, 255, 255));
    }
}

/// The Windows 95 combo uses a white recessed field and a separate sixteen-pixel gray arrow.
#[test]
fn bundled_windows_95_combo_separates_field_from_indicator() {
    let (loaded, _) = install_bundled_theme("themes/windows-95/theme.json");
    let skin = loaded.bundle().skin();
    let atlas = loaded.bundle().atlas();
    assert_eq!(skin.metrics().combo_indicator_width, 16);
    let arrow = atlas.get_icon_size(skin.resolve_icon_role(atlas, IconRole::ExpandDown));
    assert_eq!((arrow.width, arrow.height), (7, 4));
    let input = skin.control(ControlRole::TextInput, ControlState::Enabled(PointerState::Normal)).patch;
    let neocogi_ui::support::NinePatchContent::Image { image: input } = input.content else {
        panic!("recessed input artwork");
    };
    for state in [
        ControlState::Enabled(PointerState::Normal),
        ControlState::Enabled(PointerState::Hovered),
        ControlState::Enabled(PointerState::Pressed),
        ControlState::Focused(PointerState::Normal),
        ControlState::Focused(PointerState::Hovered),
        ControlState::Focused(PointerState::Pressed),
    ] {
        let field = skin.control(ControlRole::Combo, state);
        let neocogi_ui::support::NinePatchContent::Image { image } = field.patch.content else {
            panic!("combo field artwork");
        };
        assert_eq!(image.icon, input.icon, "focus and pointer states keep the field white");
        assert_eq!(
            (field.content_color.r, field.content_color.g, field.content_color.b, field.content_color.a),
            (0, 0, 0, 255)
        );
    }
}

/// The Windows 3.11 combo field stays white while its dropdown button keeps button states.
#[test]
fn bundled_windows_311_combo_separates_field_from_indicator() {
    let (loaded, _) = install_bundled_theme("themes/windows-3.11/theme.json");
    let style = loaded.bundle().skin();
    assert_eq!(style.metrics().combo_indicator_width, 16);
    let dropdown = loaded
        .bundle()
        .atlas()
        .get_icon_size(style.resolve_icon_role(loaded.bundle().atlas(), IconRole::ExpandDown));
    assert_eq!((dropdown.width, dropdown.height), (7, 7));
    for state in [
        ControlState::Enabled(PointerState::Normal),
        ControlState::Enabled(PointerState::Hovered),
        ControlState::Enabled(PointerState::Pressed),
        ControlState::Focused(PointerState::Normal),
        ControlState::Focused(PointerState::Hovered),
        ControlState::Focused(PointerState::Pressed),
        ControlState::Disabled,
    ] {
        let field = style.control(ControlRole::Combo, state).patch;
        let input = style.control(ControlRole::TextInput, state).patch;
        let indicator = style.control(ControlRole::ComboIndicator, state).patch;
        let button = style.control(ControlRole::Button, state).patch;
        assert_eq!((field.insets.left, field.insets.top, field.insets.right, field.insets.bottom), (1, 1, 1, 1));
        let (neocogi_ui::support::NinePatchContent::Image { image: field_image }, neocogi_ui::support::NinePatchContent::Image { image: input_image }) =
            (field.content, input.content)
        else {
            panic!("combo and input fields use their authored image patches");
        };
        let (neocogi_ui::support::NinePatchContent::Image { image: indicator_image }, neocogi_ui::support::NinePatchContent::Image { image: button_image }) =
            (indicator.content, button.content)
        else {
            panic!("the unauthored combo indicator reuses the button artwork");
        };
        assert_ne!(field_image.icon, input_image.icon);
        assert_eq!(indicator_image.icon, button_image.icon);
    }
}

/// The shipped theme must override a large inherited glyph before the real retained layout
/// measures its combo; checking the indicator width alone misses the oversized-header defect.
#[test]
fn bundled_windows_311_combo_measures_twenty_two_pixels_with_large_base_dropdown() {
    let mut base = test_atlas();
    base.tables.size = Size { width: 24, height: 24 };
    base.pixels = vec![255; 24 * 24 * 4].into();
    let names = &base.tables.names;
    let dropdown = base
        .tables
        .icons
        .to_mut()
        .iter_mut()
        .find(|icon| &names[icon.name.first as usize..(icon.name.first + icon.name.count) as usize] == b"expand_down")
        .unwrap();
    dropdown.rect = Rect { x: 0, y: 0, width: 24, height: 24 };
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/package-inputs/themes/windows-3.11/theme.json");
    let source = load(&crate::test_formats(), &path, &base).unwrap().into_data().into_bundle().unwrap();
    let registry = neocogi_com_host::initialize_runtime();
    let gfx = crate::support::test_support::gfx_factory(registry);
    let runtime = crate::runtime::create_runtime_from_assets(source.as_com_ref(), gfx.as_com_ref()).unwrap();
    let ui = crate::nodes::bind_builtin_nodes(runtime).unwrap();
    let owner = ui
        .widgets()
        .linear(neocogi_ui::FlowDirection::TopToBottom, neocogi_ui::CrossSize::Stretch)
        .unwrap();
    let mut column = owner.handle();
    let window = ui.window("compact combo", Rect { x: 0, y: 0, width: 260, height: 80 }, owner).unwrap();
    window
        .set_options(
            neocogi_ui::WindowOptions::AUTO_SIZE
                | neocogi_ui::WindowOptions::NO_TITLE
                | neocogi_ui::WindowOptions::NO_RESIZE
                | neocogi_ui::WindowOptions::NO_PADDING,
        )
        .unwrap();
    let combo = ui
        .combo_box_unobserved(window.as_com_ref(), &["Apple"], neocogi_ui::ChoiceSelection::Selected(0))
        .unwrap();
    column.insert(0, combo, neocogi_ui::LinearEdge::new(neocogi_ui::LayoutTrack::Content)).unwrap();
    ui.update(Size { width: 300, height: 100 }).unwrap();
    assert_eq!(window.snapshot().unwrap().rect.height, 22);
    window.close().unwrap();
}

/// Verifies the earlier Windows theme keeps its period title colors inside black frames.
#[test]
fn bundled_windows_311_theme_draws_black_framed_white_and_blue_titles() {
    let (loaded, images) = install_bundled_theme("themes/windows-3.11/theme.json");
    assert_eq!(loaded.name(), "Windows 3.11 for Workgroups");
    assert_eq!(images, 13, "only referenced role-state artwork is baked into the theme atlas");
    assert_eq!(loaded.bundle().skin().window_chrome().minimized_content_height, 2);
    assert_eq!(loaded.bundle().skin().window_chrome().edge_spacing, 0);
    assert_eq!(loaded.bundle().skin().window_chrome().placement, CaptionPlacement::TitleCentered);
    assert_eq!(loaded.bundle().skin().window_chrome().bank_order, CaptionBankOrder::MaximizeThenMinimize);
    assert_eq!(loaded.bundle().skin().metrics().scrollbar_mode, ScrollbarMode::EndButtonsFixed);
    let insets = loaded.bundle().skin().chrome(ChromeRole::WindowFrame, ChromeState::Base).patch.insets;
    assert_eq!((insets.left, insets.top, insets.right, insets.bottom), (23, 23, 23, 23));
    let border = loaded.bundle().skin().metrics().window_border;
    assert_eq!((border.left, border.top, border.right, border.bottom), (4, 4, 4, 4));
    let content = loaded.bundle().skin().metrics().window_content_insets;
    assert_eq!(
        (content.left, content.top, content.right, content.bottom),
        (2, 2, 2, 2),
        "the period theme leaves a narrow application margin inside root chrome"
    );
    let window_surface = loaded.bundle().skin().surface(SurfaceRole::Window, SurfaceState::Normal).patch;
    assert!(matches!(
        window_surface.content,
        neocogi_ui::support::NinePatchContent::Flat { cells }
            if matches!(cells.center, neocogi_ui::support::NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == (255, 255, 255, 255))
    ));
    // Ordinary windows retain their long L-corner bitmap. Only modal dialogs use the uniform
    // four-pixel blue focus frame visible around period Windows 3.11 dialog boxes.
    assert!(matches!(
        loaded.bundle().skin().chrome(ChromeRole::WindowFrame, ChromeState::Active).patch.content,
        neocogi_ui::support::NinePatchContent::Image { .. }
    ));
    let dialog_frame = loaded.bundle().skin().chrome(ChromeRole::DialogFrame, ChromeState::Active).patch;
    assert_eq!(
        (
            dialog_frame.insets.left,
            dialog_frame.insets.top,
            dialog_frame.insets.right,
            dialog_frame.insets.bottom,
        ),
        (4, 4, 4, 4)
    );
    assert!(matches!(
        dialog_frame.content,
        neocogi_ui::support::NinePatchContent::Flat { cells }
            if matches!(cells.top, neocogi_ui::support::NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == (0, 0, 170, 255))
                && matches!(cells.center, neocogi_ui::support::NinePatchCell::Empty)
    ));
    let menu_popup = loaded.bundle().skin().menu(MenuRole::Popup, MenuState::Normal).patch;
    assert_eq!(
        (menu_popup.insets.left, menu_popup.insets.top, menu_popup.insets.right, menu_popup.insets.bottom),
        (1, 1, 1, 1)
    );
    assert!(matches!(
        menu_popup.content,
        neocogi_ui::support::NinePatchContent::Flat { cells }
            if matches!(cells.top, neocogi_ui::support::NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == (0, 0, 0, 255))
                && matches!(cells.center, neocogi_ui::support::NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == (255, 255, 255, 255))
    ));
    // The outer Windows frame already supplies the title's top, left, and right black edges.
    // The title patch contributes only the missing one-pixel bottom edge, avoiding a doubled
    // line where the two patches meet while leaving themes without framed titles unchanged.
    for (state, expected_center) in [
        (ChromeState::Base, (255, 255, 255, 255)),
        (ChromeState::Active, (0, 0, 170, 255)),
        (ChromeState::Disabled, (255, 255, 255, 255)),
    ] {
        let patch = loaded.bundle().skin().chrome(ChromeRole::Title, state).patch;
        assert_eq!((patch.insets.left, patch.insets.top, patch.insets.right, patch.insets.bottom), (0, 0, 0, 1));
        assert!(matches!(
            patch.content,
            neocogi_ui::support::NinePatchContent::Flat { cells }
                if matches!(cells.top, neocogi_ui::support::NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == (0, 0, 0, 255))
                    && matches!(cells.center, neocogi_ui::support::NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == expected_center)
        ));
    }
    // Base Windows 3.11 titles are white and require black text, while active blue titles use
    // white text. Pointer interaction is not a representable chrome state.
    let base = loaded.bundle().skin().chrome(ChromeRole::Title, ChromeState::Base).content_color;
    let active = loaded.bundle().skin().chrome(ChromeRole::Title, ChromeState::Active).content_color;
    assert_eq!((base.r, base.g, base.b, base.a), (0, 0, 0, 255));
    assert_eq!((active.r, active.g, active.b, active.a), (255, 255, 255, 255));
    let disabled_title = loaded.bundle().skin().chrome(ChromeRole::Title, ChromeState::Disabled).content_color;
    assert_eq!((disabled_title.r, disabled_title.g, disabled_title.b, disabled_title.a), (125, 125, 125, 255));
    let minimize = loaded
        .bundle()
        .skin()
        .control(ControlRole::MinimizeButton, ControlState::Enabled(PointerState::Normal));
    assert_eq!(
        (
            minimize.content_color.r,
            minimize.content_color.g,
            minimize.content_color.b,
            minimize.content_color.a
        ),
        (0, 0, 0, 255),
        "the caption control's content color drives its manager-owned semantic symbol"
    );
    // Disabling must preserve the raised caption face authored by the theme. Letting these
    // roles fall back to their flat palette appearance would combine a one-pixel black frame
    // with the role's three-pixel visual insets and produce an incorrect heavy black square.
    for role in [
        ControlRole::CloseButton,
        ControlRole::MinimizeButton,
        ControlRole::MaximizeButton,
        ControlRole::RestoreButton,
    ] {
        let normal = loaded.bundle().skin().control(role, ControlState::Enabled(PointerState::Normal)).patch;
        let disabled = loaded.bundle().skin().control(role, ControlState::Disabled).patch;
        assert!(matches!(
            (normal.content, disabled.content),
            (neocogi_ui::support::NinePatchContent::Image { image: normal }, neocogi_ui::support::NinePatchContent::Image { image: disabled })
                if normal.icon == disabled.icon
        ));
    }
    let selected_text = loaded.bundle().skin().menu(MenuRole::Item, MenuState::Hovered).content_color;
    assert_eq!((selected_text.r, selected_text.g, selected_text.b, selected_text.a), (255, 255, 255, 255));
    let slider_normal = loaded
        .bundle()
        .skin()
        .control(ControlRole::SliderTrack, ControlState::Enabled(PointerState::Normal))
        .patch;
    let slider_focused = loaded
        .bundle()
        .skin()
        .control(ControlRole::SliderTrack, ControlState::Focused(PointerState::Normal))
        .patch;
    assert!(matches!(
        (slider_normal.content, slider_focused.content),
        (neocogi_ui::support::NinePatchContent::Image { image: normal }, neocogi_ui::support::NinePatchContent::Image { image: focused })
            if normal.icon == focused.icon
    ));
    for state in [
        ControlState::Enabled(PointerState::Hovered),
        ControlState::Enabled(PointerState::Pressed),
        ControlState::Focused(PointerState::Normal),
        ControlState::Focused(PointerState::Hovered),
        ControlState::Focused(PointerState::Pressed),
    ] {
        // Combo popup choices and tree rows share the semantic Item visual. Its complete
        // interaction ladder carries both blue selection art and contrasting text.
        assert!(matches!(
            loaded.bundle().skin().control(ControlRole::Item, state).patch.content,
            neocogi_ui::support::NinePatchContent::Image { .. }
        ));
        let content_color = loaded.bundle().skin().control(ControlRole::Item, state).content_color;
        assert_eq!((content_color.r, content_color.g, content_color.b, content_color.a), (255, 255, 255, 255));
    }
}

/// The Mac popup face and paired-arrow part use distinct native-sized images and state artwork.
#[test]
fn bundled_mac_os_9_combo_uses_native_paired_arrow_artwork() {
    let (loaded, _) = install_bundled_theme("themes/mac-os-9/theme.json");
    let skin = loaded.bundle().skin();
    let atlas = loaded.bundle().atlas();
    assert_eq!(skin.metrics().combo_indicator_width, 20);
    let field = skin.control(ControlRole::Combo, ControlState::Enabled(PointerState::Normal));
    assert_eq!(
        (
            field.patch.insets.left,
            field.patch.insets.top,
            field.patch.insets.right,
            field.patch.insets.bottom
        ),
        (2, 2, 2, 2)
    );
    let neocogi_ui::support::NinePatchContent::Image { image: shell } = field.patch.content else {
        panic!("the Mac combo shell is authored bitmap art");
    };
    let shell_size = atlas.get_icon_size(shell.icon);
    assert_eq!((shell_size.width, shell_size.height), (5, 20));
    let mut indicator_icons = Vec::new();
    for state in [
        ControlState::Enabled(PointerState::Normal),
        ControlState::Enabled(PointerState::Hovered),
        ControlState::Enabled(PointerState::Pressed),
        ControlState::Focused(PointerState::Normal),
        ControlState::Focused(PointerState::Pressed),
        ControlState::Disabled,
    ] {
        let indicator = skin.control(ControlRole::ComboIndicator, state);
        assert_eq!(indicator.content_color.a, 0, "the native bitmap contains both arrows");
        let neocogi_ui::support::NinePatchContent::Image { image } = indicator.patch.content else {
            panic!("the Mac combo indicator uses dedicated bitmap art");
        };
        let size = atlas.get_icon_size(image.icon);
        assert_eq!((size.width, size.height), (20, 16));
        indicator_icons.push(image.icon);
    }
    assert_eq!(indicator_icons[0], indicator_icons[1]);
    assert_eq!(indicator_icons[0], indicator_icons[3]);
    assert_ne!(indicator_icons[0], indicator_icons[2]);
    assert_eq!(indicator_icons[2], indicator_icons[4]);
    assert_ne!(indicator_icons[0], indicator_icons[5]);
}

/// Verifies the bundled Mac theme installs its semantic resources and asymmetric Platinum
/// chrome geometry together with the generated state artwork.
#[test]
fn bundled_mac_os_9_theme_reuses_shared_png_regions() {
    let (loaded, images) = install_bundled_theme("themes/mac-os-9/theme.json");
    assert_eq!(loaded.name(), "Mac OS 9");
    assert_eq!(images, 45, "each shared PNG path must be baked exactly once");
    let chrome = loaded.bundle().skin().window_chrome();
    assert_eq!(chrome.title_alignment, TitleAlignment::Centered);
    assert_eq!(chrome.close_side, CaptionSide::Leading);
    assert_eq!(chrome.edge_spacing, 3);
    assert_eq!(chrome.placement, CaptionPlacement::TitleCentered);
    assert_eq!(chrome.bank_order, CaptionBankOrder::MinimizeThenMaximize);
    assert_eq!(chrome.inner_spacing, 4);
    assert_eq!(chrome.minimized_content_height, 2);
    assert_eq!(chrome.show_without_activation, 0);
    assert_eq!((chrome.shadow_offset.x, chrome.shadow_offset.y), (1, 1));
    for state in [ChromeState::Base, ChromeState::Active, ChromeState::Disabled] {
        let shadow = loaded.bundle().skin().chrome(ChromeRole::WindowShadow, state).patch;
        let neocogi_ui::support::NinePatchContent::Flat { cells } = shadow.content else {
            panic!("Mac shadow is independent flat artwork")
        };
        match state {
            ChromeState::Active => assert!(matches!(cells.center,
                neocogi_ui::support::NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == (0, 0, 0, 255))),
            ChromeState::Base | ChromeState::Disabled => assert!(matches!(cells.center, neocogi_ui::support::NinePatchCell::Empty)),
        }
    }
    let mut flat_corner_icon = None;
    for state in [ChromeState::Base, ChromeState::Disabled] {
        let patch = loaded.bundle().skin().chrome(ChromeRole::WindowScrollCorner, state).patch;
        let neocogi_ui::support::NinePatchContent::Image { image } = patch.content else {
            panic!("inactive scrolling windows have a flat corner asset");
        };
        let size = loaded.bundle().atlas().get_icon_size(image.icon);
        assert_eq!((size.width, size.height), (20, 20));
        if let Some(icon) = flat_corner_icon {
            assert_eq!(icon, image.icon);
        }
        flat_corner_icon = Some(image.icon);
    }
    let active_corner = loaded.bundle().skin().chrome(ChromeRole::WindowScrollCorner, ChromeState::Active).patch;
    let neocogi_ui::support::NinePatchContent::Flat { cells } = active_corner.content else {
        panic!("selected resize controls supply their own artwork");
    };
    assert!(matches!(cells.center, neocogi_ui::support::NinePatchCell::Empty));
    assert_eq!(loaded.bundle().skin().metrics().title_height, 20);
    assert_eq!(loaded.bundle().skin().metrics().scrollbar_mode, ScrollbarMode::TrailingButtonsProportional);
    assert_eq!(loaded.bundle().skin().metrics().combo_indicator_width, 20);
    assert_eq!(loaded.bundle().skin().metrics().resize_grip_frame_overlap, 4);
    assert_eq!(
        loaded.bundle().skin().metrics().window_scroll_layout,
        neocogi_ui_contracts::gfx::abi::WindowScrollLayout::Integrated
    );
    for (role, expected_size) in [
        (FontRole::Body, 12),
        (FontRole::Small, 10),
        (FontRole::Title, 12),
        (FontRole::Heading, 18),
        (FontRole::Mono, 13),
        (FontRole::DocumentTitle, 24),
    ] {
        let font = loaded.bundle().skin().resolve_font_role(loaded.bundle().atlas(), role);
        assert_eq!(loaded.bundle().atlas().get_font_size(font), expected_size);
    }
    for (role, expected_size) in [
        (IconRole::Close, (9, 9)),
        (IconRole::Expand, (9, 9)),
        (IconRole::Collapse, (9, 9)),
        (IconRole::Check, (11, 11)),
        (IconRole::ExpandDown, (9, 9)),
        (IconRole::OpenFolder, (16, 16)),
        (IconRole::ClosedFolder, (16, 16)),
        (IconRole::File, (16, 16)),
    ] {
        let icon = loaded.bundle().skin().resolve_icon_role(loaded.bundle().atlas(), role);
        let size = loaded.bundle().atlas().get_icon_size(icon);
        assert_eq!((size.width, size.height), expected_size);
    }
    let content = loaded.bundle().skin().metrics().window_content_insets;
    assert_eq!(
        (content.left, content.top, content.right, content.bottom),
        (4, 4, 4, 4),
        "ordinary Platinum windows separate their controls from the inner frame on all sides"
    );
    let insets = loaded.bundle().skin().chrome(ChromeRole::WindowFrame, ChromeState::Base).patch.insets;
    assert_eq!((insets.left, insets.top, insets.right, insets.bottom), (6, 22, 6, 6));
    let border = loaded.bundle().skin().metrics().window_border;
    assert_eq!(
        (border.left, border.top, border.right, border.bottom),
        (6, 2, 5, 5),
        "the full six-layer trailing frame shares its inner keyline with the client; the shadow stays outside"
    );
    let active_title = loaded.bundle().skin().chrome(ChromeRole::Title, ChromeState::Active).patch;
    let neocogi_ui::support::NinePatchContent::Image { image: active_title_image } = active_title.content else {
        panic!("Mac OS 9 active title must use baked artwork");
    };
    let active_title_size = loaded.bundle().atlas().get_icon_size(active_title_image.icon);
    assert_eq!((active_title_size.width, active_title_size.height), (8, 20));
    assert_eq!(
        (
            active_title.insets.left,
            active_title.insets.top,
            active_title.insets.right,
            active_title.insets.bottom,
        ),
        (0, 0, 0, 2),
        "the centered label must not overwrite the title's lower shadow and black separator"
    );
    assert_eq!(
        (
            active_title_image.source_insets.left,
            active_title_image.source_insets.top,
            active_title_image.source_insets.right,
            active_title_image.source_insets.bottom,
        ),
        (0, 0, 0, 2)
    );
    let active_frame = loaded.bundle().skin().chrome(ChromeRole::WindowFrame, ChromeState::Active).patch;
    let neocogi_ui::support::NinePatchContent::Image { image: active_frame_image } = active_frame.content else {
        panic!("Mac OS 9 active frame must use baked title-and-body artwork");
    };
    let active_frame_size = loaded.bundle().atlas().get_icon_size(active_frame_image.icon);
    assert_eq!((active_frame_size.width, active_frame_size.height), (13, 29));
    // Push buttons and checkboxes deliberately own different source geometry. Verifying their
    // baked sizes prevents later theme edits from collapsing both controls back onto the same
    // generic frame merely because both expose the same typed interaction states.
    let button = loaded.bundle().skin().control(ControlRole::Button, ControlState::Enabled(PointerState::Normal));
    let neocogi_ui::support::NinePatchContent::Image { image: button_image } = button.patch.content else {
        panic!("Mac OS 9 buttons must use baked artwork");
    };
    let button_size = loaded.bundle().atlas().get_icon_size(button_image.icon);
    assert_eq!((button_size.width, button_size.height), (17, 17));
    let arrow_icons = [
        ControlState::Enabled(PointerState::Normal),
        ControlState::Enabled(PointerState::Hovered),
        ControlState::Enabled(PointerState::Pressed),
        ControlState::Focused(PointerState::Normal),
        ControlState::Focused(PointerState::Hovered),
        ControlState::Focused(PointerState::Pressed),
        ControlState::Disabled,
    ]
    .map(|state| {
        let visual = loaded.bundle().skin().control(ControlRole::ScrollbarArrow, state);
        let neocogi_ui::support::NinePatchContent::Image { image } = visual.patch.content else {
            panic!("Mac OS 9 arrow faces must use their own baked state artwork");
        };
        image.icon
    });
    assert_ne!(arrow_icons[0], button_image.icon);
    assert_eq!(arrow_icons[0], arrow_icons[1]);
    assert_eq!(arrow_icons[0], arrow_icons[3]);
    assert_eq!(arrow_icons[2], arrow_icons[5]);
    assert_ne!(arrow_icons[0], arrow_icons[2]);
    assert_ne!(arrow_icons[0], arrow_icons[6]);
    let disabled_arrow_color = loaded
        .bundle()
        .skin()
        .control(ControlRole::ScrollbarArrow, ControlState::Disabled)
        .content_color;
    assert_eq!(
        (disabled_arrow_color.r, disabled_arrow_color.g, disabled_arrow_color.b, disabled_arrow_color.a),
        (136, 136, 136, 255)
    );
    let track_icon = |state| {
        let patch = loaded.bundle().skin().control(ControlRole::ScrollbarTrack, state).patch;
        let neocogi_ui::support::NinePatchContent::Image { image } = patch.content else {
            panic!("Mac OS 9 scrollbar tracks must use baked shaft artwork");
        };
        image.icon
    };
    assert_eq!(
        track_icon(ControlState::Enabled(PointerState::Normal)),
        track_icon(ControlState::Focused(PointerState::Pressed))
    );
    assert_ne!(track_icon(ControlState::Enabled(PointerState::Normal)), track_icon(ControlState::Disabled));
    let thumb_normal = loaded
        .bundle()
        .skin()
        .control(ControlRole::ScrollbarThumb, ControlState::Enabled(PointerState::Normal));
    let thumb_pressed = loaded
        .bundle()
        .skin()
        .control(ControlRole::ScrollbarThumb, ControlState::Enabled(PointerState::Pressed));
    let thumb_focused = loaded
        .bundle()
        .skin()
        .control(ControlRole::ScrollbarThumb, ControlState::Focused(PointerState::Normal));
    let [thumb_normal, thumb_pressed, thumb_focused] = [thumb_normal, thumb_pressed, thumb_focused].map(|visual| {
        let neocogi_ui::support::NinePatchContent::Image { image } = visual.patch.content else {
            panic!("Mac OS 9 scrollbar thumb states must use baked artwork");
        };
        image.icon
    });
    assert_ne!(thumb_normal, button_image.icon, "the scroll indicator has its own accent artwork");
    assert_ne!(thumb_normal, thumb_pressed, "pressing the indicator darkens its accent");
    assert_eq!(thumb_normal, thumb_focused, "focusing the indicator retains the period accent");
    for state in [
        ControlState::Enabled(PointerState::Normal),
        ControlState::Enabled(PointerState::Hovered),
        ControlState::Enabled(PointerState::Pressed),
        ControlState::Focused(PointerState::Normal),
        ControlState::Focused(PointerState::Hovered),
        ControlState::Focused(PointerState::Pressed),
    ] {
        let color = loaded.bundle().skin().control(ControlRole::ScrollbarThumb, state).content_color;
        assert_eq!((color.r, color.g, color.b, color.a), (0, 0, 0, 255));
    }
    assert_eq!(
        loaded
            .bundle()
            .skin()
            .control(ControlRole::ScrollbarThumb, ControlState::Disabled)
            .content_color
            .a,
        0
    );
    let thumb_size = loaded.bundle().atlas().get_icon_size(thumb_normal);
    assert_eq!((thumb_size.width, thumb_size.height), (17, 17));
    let disabled_thumb = loaded.bundle().skin().control(ControlRole::ScrollbarThumb, ControlState::Disabled).patch;
    let disabled_button = loaded.bundle().skin().control(ControlRole::Button, ControlState::Disabled).patch;
    assert!(
        matches!(
            (disabled_thumb.content, disabled_button.content),
            (neocogi_ui::support::NinePatchContent::Image { image: thumb }, neocogi_ui::support::NinePatchContent::Image { image: button })
                if thumb.icon == button.icon
        ),
        "disabled scroll indicators return to the neutral control face"
    );
    let checkbox = loaded
        .bundle()
        .skin()
        .control(ControlRole::Checkbox, ControlState::Enabled(PointerState::Normal));
    let pressed_checkbox = loaded
        .bundle()
        .skin()
        .control(ControlRole::Checkbox, ControlState::Enabled(PointerState::Pressed));
    let focused_checkbox = loaded
        .bundle()
        .skin()
        .control(ControlRole::Checkbox, ControlState::Focused(PointerState::Normal));
    let disabled_checkbox = loaded.bundle().skin().control(ControlRole::Checkbox, ControlState::Disabled);
    let [checkbox_image, pressed_checkbox_image, focused_checkbox_image, disabled_checkbox_image] =
        [checkbox, pressed_checkbox, focused_checkbox, disabled_checkbox].map(|visual| {
            let neocogi_ui::support::NinePatchContent::Image { image } = visual.patch.content else {
                panic!("Mac OS 9 checkbox states must use baked artwork");
            };
            image
        });
    let checkbox_size = loaded.bundle().atlas().get_icon_size(checkbox_image.icon);
    assert_eq!((checkbox_size.width, checkbox_size.height), (13, 13));
    assert_ne!(checkbox_image.icon, pressed_checkbox_image.icon);
    assert_ne!(checkbox_image.icon, focused_checkbox_image.icon);
    assert_ne!(checkbox_image.icon, disabled_checkbox_image.icon);
    assert!(matches!(
        loaded.bundle().skin().chrome(ChromeRole::DialogFrame, ChromeState::Active).patch.content,
        neocogi_ui::support::NinePatchContent::Image { .. }
    ));

    // Base and active chrome retain their independently authored frame bitmaps without a
    // pointer-state path that could select one from the other.
    let normal_frame = loaded.bundle().skin().chrome(ChromeRole::WindowFrame, ChromeState::Base).patch;
    let active_frame = loaded.bundle().skin().chrome(ChromeRole::WindowFrame, ChromeState::Active).patch;
    assert!(matches!(
        (normal_frame.content, active_frame.content),
        (neocogi_ui::support::NinePatchContent::Image { image: normal }, neocogi_ui::support::NinePatchContent::Image { image: active })
            if normal.icon != active.icon
    ));

    // Complete Mac caption faces suppress the manager-owned semantic symbol through their
    // ordinary transparent content color. Pressed artwork remains a distinct image for feedback.
    let close_visual = loaded
        .bundle()
        .skin()
        .control(ControlRole::CloseButton, ControlState::Enabled(PointerState::Normal));
    let close_pressed_visual = loaded
        .bundle()
        .skin()
        .control(ControlRole::CloseButton, ControlState::Enabled(PointerState::Pressed));
    assert_eq!(close_visual.content_color.a, 0);
    assert_eq!(close_pressed_visual.content_color.a, 0);
    let (neocogi_ui::support::NinePatchContent::Image { image: close_image }, neocogi_ui::support::NinePatchContent::Image { image: pressed_image }) =
        (close_visual.patch.content, close_pressed_visual.patch.content)
    else {
        panic!("Mac OS 9 close states must use baked artwork");
    };
    let close_size = loaded.bundle().atlas().get_icon_size(close_image.icon);
    assert_eq!((close_size.width, close_size.height), (14, 14));
    assert_ne!(close_image.icon, pressed_image.icon);
    for role in [
        ControlRole::CloseButton,
        ControlRole::MinimizeButton,
        ControlRole::MaximizeButton,
        ControlRole::RestoreButton,
    ] {
        let image_for = |state| {
            let visual = loaded.bundle().skin().control(role, state);
            assert_eq!(visual.content_color.a, 0, "complete caption artwork suppresses the fallback symbol");
            let neocogi_ui::support::NinePatchContent::Image { image } = visual.patch.content else {
                panic!("every Mac caption state must use baked artwork");
            };
            let size = loaded.bundle().atlas().get_icon_size(image.icon);
            assert_eq!(
                (size.width, size.height),
                (14, 14),
                "caption artwork must not stretch inside its fourteen-pixel allocation"
            );
            image.icon
        };
        let normal = image_for(ControlState::Enabled(PointerState::Normal));
        assert_eq!(normal, image_for(ControlState::Enabled(PointerState::Hovered)));
        assert_eq!(normal, image_for(ControlState::Focused(PointerState::Normal)));
        assert_eq!(normal, image_for(ControlState::Focused(PointerState::Hovered)));
        let pressed = image_for(ControlState::Enabled(PointerState::Pressed));
        assert_eq!(pressed, image_for(ControlState::Focused(PointerState::Pressed)));
        let disabled = image_for(ControlState::Disabled);
        assert_ne!(normal, pressed);
        assert_ne!(normal, disabled);
        assert_ne!(pressed, disabled);
    }

    // Platinum selection uses black rows with white content text, while the popup itself retains
    // its authored one-pixel black and beveled frame.
    let menu_popup = loaded.bundle().skin().menu(MenuRole::Popup, MenuState::Normal).patch;
    let neocogi_ui::support::NinePatchContent::Image { image: menu_popup_image } = menu_popup.content else {
        panic!("Mac OS 9 popup must use baked artwork");
    };
    let menu_popup_size = loaded.bundle().atlas().get_icon_size(menu_popup_image.icon);
    assert_eq!((menu_popup_size.width, menu_popup_size.height), (7, 7));
    let selected_text = loaded.bundle().skin().menu(MenuRole::Item, MenuState::Hovered).content_color;
    assert_eq!((selected_text.r, selected_text.g, selected_text.b, selected_text.a), (255, 255, 255, 255));
    for state in [ControlState::Enabled(PointerState::Hovered), ControlState::Enabled(PointerState::Pressed)] {
        // Enabled list items and tree disclosures inherit the palette's flat black selection
        // background. Their foreground must remain readable before the control gains focus.
        let visual = loaded.bundle().skin().control(ControlRole::Item, state);
        assert!(matches!(
            visual.patch.content,
            neocogi_ui::support::NinePatchContent::Flat { cells }
                if matches!(cells.center, neocogi_ui::support::NinePatchCell::Color { color }
                    if (color.r, color.g, color.b, color.a) == (0, 0, 0, 255))
        ));
        assert_eq!(
            (visual.content_color.r, visual.content_color.g, visual.content_color.b, visual.content_color.a),
            (255, 255, 255, 255)
        );
    }
    for state in [
        ControlState::Focused(PointerState::Normal),
        ControlState::Focused(PointerState::Hovered),
        ControlState::Focused(PointerState::Pressed),
    ] {
        // Focused items use the theme's image-backed selection face and the same contrasting
        // foreground as the inherited enabled selection states above.
        assert!(matches!(
            loaded.bundle().skin().control(ControlRole::Item, state).patch.content,
            neocogi_ui::support::NinePatchContent::Image { .. }
        ));
        let content_color = loaded.bundle().skin().control(ControlRole::Item, state).content_color;
        assert_eq!((content_color.r, content_color.g, content_color.b, content_color.a), (255, 255, 255, 255));
    }
}

/// Migration and serialization must preserve every shipped resource reference and compiled pixel.
#[test]
fn shipped_documents_round_trip_without_anchoring_authored_paths() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/package-inputs/themes");
    let base = test_atlas().into_bundle().unwrap();
    let loader: ComPtr<AssetLoaderAbi> = AssetLoaderObject::from_value(AssetLoaderObject::default()).query().unwrap();
    let publisher: ComPtr<AssetPublisherAbi> = AssetPublisherObject::from_value(AssetPublisherObject::default()).query().unwrap();
    for name in ["windows-3.11", "windows-95", "mac-os-9"] {
        let path = root.join(name).join("theme.json");
        let document = ThemeDocument::from_bytes(&crate::test_formats(), &path, &fs::read(&path).unwrap()).unwrap();
        assert_eq!(document.schema_version, THEME_SCHEMA_VERSION);
        assert!(document.fonts.as_ref().unwrap().body.path.is_relative());
        let before = document.clone();
        let bytes = document.to_bytes(&crate::test_formats()).unwrap();
        let reopened = ThemeDocument::from_bytes(&crate::test_formats(), &path, &bytes).unwrap();
        assert_eq!(document, reopened);
        let original = document
            .compile(&path, base.as_com_ref(), loader.as_com_ref(), publisher.as_com_ref(), &mut FileAssets)
            .unwrap();
        let restored = reopened
            .compile(&path, base.as_com_ref(), loader.as_com_ref(), publisher.as_com_ref(), &mut FileAssets)
            .unwrap();
        assert_data_equivalent(
            &AssetData::read(original.as_com_ref()).unwrap(),
            &AssetData::read(restored.as_com_ref()).unwrap(),
        );
        assert_eq!(document, before, "compilation must not resolve paths in the editable document");
    }
}

/// Per-state overrides and independent flat cells survive serialization and reach real GFX records.
#[test]
fn complete_visual_fields_round_trip_and_override_only_the_selected_state() {
    let mut document = ThemeDocument::new("All visual channels");
    let cells = core::array::from_fn(|index| Color { r: index as u8 + 1, g: 20, b: 30, a: 255 });
    document.appearances_mut().control.insert(
        ControlRole::Button,
        ControlAppearanceDocument {
            insets: Some(Insets::uniform(2)),
            enabled: PointerAppearanceDocument {
                normal: Some(VisualOverrideDocument {
                    insets: Some(Insets::uniform(3)),
                    center_visible: Some(false),
                    content_color: Some(Color { r: 90, g: 80, b: 70, a: 255 }),
                    patch: Some(PatchDocument::Flat { cells }),
                }),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    let bytes = document.to_bytes(&crate::test_formats()).unwrap();
    let restored = ThemeDocument::from_bytes(&crate::test_formats(), Path::new("theme.json"), &bytes).unwrap();
    assert_eq!(document, restored);
    let compiled = install_definition(restored, &test_atlas());
    let control = compiled.data.tables.controls[ControlRole::Button.raw() as usize];
    assert_eq!(control.enabled.normal.insets, Insets::uniform(3));
    assert_eq!(control.enabled.hovered.insets, Insets::uniform(2));
    assert_eq!(control.enabled.normal.center_visible, 0);
    assert_eq!(control.enabled.hovered.center_visible, 1);
    assert_eq!(control.enabled.normal.content_color, rgba(Color { r: 90, g: 80, b: 70, a: 255 }));
    assert_eq!(
        control.enabled.normal.patch,
        AssetPatch::Flat {
            top_left: rgba(cells[0]),
            top: rgba(cells[1]),
            top_right: rgba(cells[2]),
            left: rgba(cells[3]),
            center: rgba(cells[4]),
            right: rgba(cells[5]),
            bottom_left: rgba(cells[6]),
            bottom: rgba(cells[7]),
            bottom_right: rgba(cells[8]),
        }
    );
    assert!(document.appearances.control[&ControlRole::Button].enabled.hovered.is_none());
}

/// Invalid editable geometry remains parseable and fails before any provider or source work.
#[test]
fn invalid_geometry_wins_before_missing_assets_across_theme_compilers() {
    use std::{cell::Cell, rc::Rc};

    /// Loader records an attempted build even when the caller would have masked its failure.
    #[neocogi_com_sdk::com_object(neocogi_ui_contracts::gfx::abi::AssetLoader)]
    struct CountingLoader(Rc<Cell<usize>>);
    impl AssetLoader for CountingLoader {
        fn create_builder(
            &self,
            _: Size,
            _: ComRef<'_, neocogi_platform_contracts::render::platform::INativePathAbi>,
        ) -> Result<ComPtr<IAssetBuilderAbi>, NcStatus> {
            self.0.set(self.0.get() + 1);
            Err(neocogi_com_sdk::NC_E_INVALID_ARG)
        }
        fn derive_builder(&self, _: Size, _: ComRef<'_, IAssetBundleAbi>, _: AssetDeriveOptions) -> Result<ComPtr<IAssetBuilderAbi>, NcStatus> {
            self.0.set(self.0.get() + 1);
            Err(neocogi_com_sdk::NC_E_INVALID_ARG)
        }
    }
    impl IGfxDiagnostics for CountingLoader {
        fn diagnostic(&self) -> Result<ComPtr<neocogi_com_sdk::INcStringAbi>, NcStatus> {
            Err(neocogi_com_sdk::NC_E_NOT_FOUND)
        }
    }

    /// Counts every attempt to open the deliberately missing image.
    #[derive(Default)]
    struct MissingAssets(usize);
    impl AssetSource for MissingAssets {
        fn read(&mut self, _: &Path) -> io::Result<Vec<u8>> {
            self.0 += 1;
            Err(io::ErrorKind::NotFound.into())
        }
    }

    let mut document = ThemeDocument::new("Invalid theme");
    let normal = VisualOverrideDocument {
        insets: Some(Insets { left: -1, ..Insets::ZERO }),
        patch: Some(PatchDocument::Image {
            path: "missing.png".into(),
            source_insets: None,
            tint: None,
        }),
        ..Default::default()
    };
    document.appearances_mut().surface.insert(
        SurfaceRole::Panel,
        SurfaceAppearanceDocument {
            normal: Some(normal),
            ..Default::default()
        },
    );
    let formats = crate::test_formats();
    let path = Path::new("theme.json");
    let bytes = document.to_bytes(&formats).unwrap();
    let document = ThemeDocument::from_bytes(&formats, path, &bytes).unwrap();

    let data = test_atlas();
    let base = data.clone().into_bundle().unwrap();
    let builder_calls = Rc::new(Cell::new(0));
    let loader: ComPtr<AssetLoaderAbi> = CountingLoader::from_value(CountingLoader(builder_calls.clone())).query().unwrap();
    // The static test implementation is the same publisher the COM ThemeLoader receives.
    let publisher: ComPtr<AssetPublisherAbi> = AssetPublisherObject::from_value(Default::default()).query().unwrap();
    let mut live = ThemeCompiler::new(base.clone(), loader.clone(), publisher.clone());
    let mut source = MissingAssets::default();
    let live_error = live.compile(&document, path, &mut source).unwrap_err();
    assert!(matches!(&live_error, ThemeLoadError::InvalidInsets { field: "state.insets", .. }));
    assert_eq!(source.0, 0);

    // Offline base publication would fail before any reads unless preflight happened first.
    let mut bad_base = data;
    bad_base.pixels.to_mut().clear();
    let offline = load_bytes(&formats, path, &bytes, &bad_base, &mut source).err().unwrap();
    assert_eq!(offline.to_string(), live_error.to_string());
    assert_eq!(source.0, 0);

    #[cfg(feature = "theme-json")]
    {
        use neocogi_ui_contracts::appearance::skin::{ISkinDiagnosticsAbi, ThemeLoaderAbi};
        use neocogi_ui::NativePath;

        let directory = tempfile::tempdir().unwrap();
        let theme_path = directory.path().join(path);
        std::fs::write(&theme_path, &bytes).unwrap();
        let service = crate::skin::ThemeLoaderObject::new(&formats, loader.as_com_ref(), publisher.as_com_ref()).unwrap();
        let service: ComPtr<ThemeLoaderAbi> = crate::skin::ThemeLoaderObject::from_value(service).query().unwrap();
        let path = NativePath::new(&theme_path);
        assert_eq!(
            service.load_theme(path.as_interface(), base.as_com_ref()).unwrap_err(),
            neocogi_com_sdk::NC_E_INVALID_ARG
        );
        let diagnostic = service.query::<ISkinDiagnosticsAbi>().unwrap().diagnostic().unwrap().to_string().unwrap();
        assert_eq!(diagnostic, live_error.to_string());
    }
    assert_eq!(builder_calls.get(), 0);
}

/// Authored oversized image slices survive compilation for the receiving GFX diagnostic.
#[test]
fn image_patch_compilation_preserves_oversized_slices_and_rejects_negative_components() {
    let path = PathBuf::from("panel.png");
    let images = BTreeMap::from([(path.clone(), 1)]);
    let oversized = Insets::uniform(i32::MAX);
    let patch = PatchDocument::Image {
        path: path.clone(),
        source_insets: Some(oversized),
        tint: None,
    };
    assert_eq!(
        patch.compile(&images, Insets::ZERO),
        AssetPatch::Image {
            icon: 1,
            source: oversized,
            tint: 0xffffffff
        }
    );
    // An omitted source inset inherits the validated destination request without shrinking it.
    let inherited = PatchDocument::Image {
        path: path.clone(),
        source_insets: None,
        tint: None,
    };
    assert_eq!(
        inherited.compile(&images, oversized),
        AssetPatch::Image {
            icon: 1,
            source: oversized,
            tint: 0xffffffff
        }
    );
    for source in [
        Insets { left: -1, ..Insets::ZERO },
        Insets { top: -1, ..Insets::ZERO },
        Insets { right: -1, ..Insets::ZERO },
        Insets { bottom: -1, ..Insets::ZERO },
    ] {
        let visual = VisualOverrideDocument {
            patch: Some(PatchDocument::Image {
                path: path.clone(),
                source_insets: Some(source),
                tint: None,
            }),
            ..Default::default()
        };
        assert!(matches!(
            validate_visual_geometry("panel", None, [(SurfaceState::Normal, Some(&visual))]),
            Err(ThemeLoadError::InvalidInsets { field: "source_insets", .. })
        ));
    }
}

/// Verifies the document and patch syntax examples against the published COM JSON provider.
#[test]
fn theme_guide_examples_parse_in_schema_three() {
    let guide = include_str!("../../../docs/runtime/THEMES.md");
    let mut json = guide
        .split(
            "```json
",
        )
        .skip(1)
        .map(|block| {
            block
                .split_once(
                    "
```",
                )
                .unwrap()
                .0
        });
    let formats = crate::test_formats();
    let theme = ThemeDocument::from_bytes(&formats, Path::new("theme.json"), json.next().unwrap().as_bytes()).unwrap();
    assert_eq!(theme.schema_version, 3);
    let patch: VisualOverrideDocument = crate::json::from_str(&formats, json.next().unwrap()).unwrap();
    assert!(matches!(patch.patch, Some(PatchDocument::Image { path, .. }) if path == Path::new("button-normal.png")));
}

/// Live appearance edits reuse resources; repeated rebuilds keep the stable application catalog.
#[test]
fn live_compiler_reuses_resources_and_never_accumulates_generated_images() {
    /// Counts actual I/O while preserving the real PNG/font compilation path.
    struct Source {
        reads: usize,
    }
    impl AssetSource for Source {
        /// Counts only resource requests, excluding the separately supplied document bytes.
        fn read(&mut self, path: &Path) -> io::Result<Vec<u8>> {
            self.reads += 1;
            FileAssets.read(path)
        }
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/package-inputs/themes/windows-95/theme.json");
    let mut document = ThemeDocument::from_bytes(&crate::test_formats(), &path, &fs::read(&path).unwrap()).unwrap();
    let base = test_atlas().into_bundle().unwrap();
    let loader = AssetLoaderObject::from_value(AssetLoaderObject::default()).query().unwrap();
    let publisher = AssetPublisherObject::from_value(AssetPublisherObject::default()).query().unwrap();
    let mut compiler = ThemeCompiler::new(base, loader, publisher);
    let mut source = Source { reads: 0 };
    let initial = compiler.compile(&document, &path, &mut source).unwrap();
    let reads = source.reads;
    assert!(reads > 0);
    document.skin_mut().metrics.padding += 1;
    let appearance = compiler.compile(&document, &path, &mut source).unwrap();
    assert_eq!(source.reads, reads, "appearance edits must not reread PNGs/fonts");
    assert_eq!(initial.image().unwrap().as_raw().object, appearance.image().unwrap().as_raw().object);
    assert_eq!(appearance.metrics().unwrap().padding, document.skin.metrics.padding);
    let icon_count = initial.info().unwrap().icons;
    for size in [11, 12, 11] {
        document.fonts_mut().unwrap().body.size = size;
        let rebuilt = compiler.compile(&document, &path, &mut source).unwrap();
        assert_eq!(rebuilt.info().unwrap().icons, icon_count);
        assert_ne!(rebuilt.image().unwrap().as_raw().object, initial.image().unwrap().as_raw().object);
    }
    let previous = source.reads;
    compiler.invalidate_resources();
    compiler.compile(&document, &path, &mut source).unwrap();
    assert!(source.reads > previous, "explicit source replacement invalidates the resource build");
}

/// Windows 95 choice colors cover every menu state without altering its command-popup artwork.
#[test]
fn bundled_windows_95_choice_list_has_its_own_frame_and_complete_state_ladder() {
    use neocogi_ui::support::{NinePatchCell, NinePatchContent};
    let (loaded, _) = install_bundled_theme("themes/windows-95/theme.json");
    let skin = loaded.bundle().skin();
    let padding = skin.metrics().combo_padding;
    assert_eq!((padding.left, padding.top, padding.right, padding.bottom), (2, 1, 2, 1));
    let padding = skin.metrics().combo_row_padding;
    assert_eq!((padding.left, padding.top, padding.right, padding.bottom), (1, 0, 1, 0));
    assert!(matches!(
        skin.menu(MenuRole::Popup, MenuState::Normal).patch.content,
        NinePatchContent::Image { .. }
    ));
    for state in [
        MenuState::Normal,
        MenuState::Hovered,
        MenuState::Pressed,
        MenuState::Focused,
        MenuState::Open,
        MenuState::Disabled,
    ] {
        let panel = skin.menu(MenuRole::ChoicePopup, state).patch;
        assert_eq!((panel.insets.left, panel.insets.top, panel.insets.right, panel.insets.bottom), (1, 1, 1, 1));
        let NinePatchContent::Flat { cells } = panel.content else {
            panic!("choice shell is a resource-free flat frame");
        };
        assert!(matches!(cells.top, NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == (0,0,0,255)));
        assert!(matches!(cells.center, NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == (255,255,255,255)));
        let row = skin.menu(MenuRole::ChoiceItem, state);
        let selected = !matches!(state, MenuState::Normal | MenuState::Disabled);
        let expected_background = if selected { (0, 0, 128, 255) } else { (255, 255, 255, 255) };
        let expected_text = if selected {
            (255, 255, 255, 255)
        } else if state == MenuState::Disabled {
            (128, 128, 128, 255)
        } else {
            (0, 0, 0, 255)
        };
        let NinePatchContent::Flat { cells } = row.patch.content else {
            panic!("choice rows use flat selection colors");
        };
        assert!(matches!(cells.center, NinePatchCell::Color { color } if (color.r, color.g, color.b, color.a) == expected_background));
        assert_eq!(
            (row.content_color.r, row.content_color.g, row.content_color.b, row.content_color.a),
            expected_text
        );
    }
}

/// Source-format documentation is executable, and retired JSON is never guessed by the reader.
#[test]
fn documented_theme_snippets_use_com_json() {
    let snippets = include_str!("../../../docs/runtime/THEMES.md")
        .split("```json\n")
        .skip(1)
        .map(|section| section.split("```").next().unwrap())
        .collect::<Vec<_>>();
    let document = ThemeDocument::from_bytes(&crate::test_formats(), Path::new("example.json"), snippets[0].as_bytes()).unwrap();
    assert_eq!(document.name, "Example");
    assert_eq!(document.skin.metrics.padding, 4);
    let visual: VisualOverrideDocument = crate::json::from_str(&crate::test_formats(), snippets[1]).unwrap();
    assert!(matches!(visual.patch, Some(PatchDocument::Image { .. })));
    assert!(ThemeDocument::from_bytes(&crate::test_formats(), Path::new("example.json"), br#"{"schema_version":2,"name":"Retired"}"#).is_err());
}

/// A source preflight rejects a borrowed oversize name before cloning an editable snapshot.
#[test]
fn oversized_theme_source_does_not_clone_the_rejected_name() {
    let mut document = ThemeDocument::new("small");
    document.name = "x".repeat(MAX_ASSET_PIXELS_BYTES + 1);
    let measurement = crate::test_allocator::AllocationMeasurement::begin();
    let rejected = document.to_bytes(&crate::test_formats());
    let allocations = measurement.finish();
    assert!(rejected.is_err());
    assert!(allocations.bytes < 16 * 1024, "rejection copied an oversize name: {allocations:?}");
}
