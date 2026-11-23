//! Application-value adapters over COM serialization, independent of JSON syntax.
//!
//! Generated geometry, colors, metrics and palettes use their canonical IDL
//! codecs. Only native paths, shared section ownership and named role keys need
//! local traversal. The SDK owns framing, containers, diagnostics and parsing.
use super::*;
use crate::authoring::role_keys::{ReadMap, WriteMap};
use neocogi_com_sdk::{
    NcStatus,
    serialization::{Deserializer, Serializer},
};

/// Borrows a native resource path while requiring its portable UTF-8 representation.
struct NativePath<'a>(&'a Path);
impl ComSerialize for NativePath<'_> {
    /// Non-UTF-8 paths fail before a format receives any lossy replacement text.
    fn com_serialize(&self, writer: &mut Serializer<'_>) -> Result<(), NcStatus> {
        self.0
            .to_str()
            .ok_or_else(|| writer.error("resource path must be UTF-8"))?
            .com_serialize(writer)
    }
}

impl ComSerialize for ThemeDocument {
    /// Saves concrete values; shared ownership and reference counts never enter the document.
    fn com_serialize(&self, writer: &mut Serializer<'_>) -> Result<(), NcStatus> {
        writer.begin_record(6)?;
        writer.field("schema_version")?;
        self.schema_version.com_serialize(writer)?;
        writer.field("name")?;
        self.name.com_serialize(writer)?;
        writer.field("fonts")?;
        writer.serialize_option(self.fonts.as_deref())?;
        writer.field("icons")?;
        writer.serialize_option(self.icons.as_deref())?;
        writer.field("skin")?;
        self.skin.as_ref().com_serialize(writer)?;
        writer.field("appearances")?;
        self.appearances.as_ref().com_serialize(writer)?;
        writer.end_record()
    }
}
impl ComDeserialize for ThemeDocument {
    /// Acquires fresh owned sections and applies concrete defaults only to omitted optional recipes.
    fn com_deserialize(reader: &mut Deserializer<'_>) -> Result<Self, NcStatus> {
        reader.record(6, |fields| {
            Ok(Self {
                schema_version: fields.read_field("schema_version")?.ok_or_else(|| fields.error("missing schema_version"))?,
                name: fields.read_field("name")?.ok_or_else(|| fields.error("missing name"))?,
                fonts: fields.read_field::<Option<FontCatalogDocument>>("fonts")?.flatten().map(Arc::new),
                icons: fields.read_field::<Option<IconCatalogDocument>>("icons")?.flatten().map(Arc::new),
                skin: Arc::new(fields.read_field("skin")?.unwrap_or_default()),
                appearances: Arc::new(fields.read_field("appearances")?.unwrap_or_default()),
            })
        })
    }
}

impl ComDeserialize for FontCatalogDocument {
    /// Keeps the original catalog fields required while accepting older recipes without a document title.
    fn com_deserialize(reader: &mut Deserializer<'_>) -> Result<Self, NcStatus> {
        reader.record(8, |fields| {
            Ok(Self {
                texture_width: fields.read_field("texture_width")?.ok_or_else(|| fields.error("missing field"))?,
                texture_height: fields.read_field("texture_height")?.ok_or_else(|| fields.error("missing field"))?,
                body: fields.read_field("body")?.ok_or_else(|| fields.error("missing field"))?,
                small: fields.read_field("small")?.ok_or_else(|| fields.error("missing field"))?,
                title: fields.read_field("title")?.ok_or_else(|| fields.error("missing field"))?,
                heading: fields.read_field("heading")?.ok_or_else(|| fields.error("missing field"))?,
                mono: fields.read_field("mono")?.ok_or_else(|| fields.error("missing field"))?,
                document_title: fields.read_field::<Option<FontDocument>>("document_title")?.flatten(),
            })
        })
    }
}

impl ComSerialize for FontDocument {
    /// Uses the same named recipe fields without copying native path storage.
    fn com_serialize(&self, writer: &mut Serializer<'_>) -> Result<(), NcStatus> {
        writer.begin_record(2)?;
        writer.field("path")?;
        NativePath(&self.path).com_serialize(writer)?;
        writer.field("size")?;
        self.size.com_serialize(writer)?;
        writer.end_record()
    }
}
impl ComDeserialize for FontDocument {
    /// Converts validated owned UTF-8 into the caller's native path representation.
    fn com_deserialize(reader: &mut Deserializer<'_>) -> Result<Self, NcStatus> {
        reader.record(2, |fields| {
            Ok(Self {
                path: PathBuf::from(fields.read_field::<String>("path")?.ok_or_else(|| fields.error("missing path"))?),
                size: fields.read_field("size")?.ok_or_else(|| fields.error("missing size"))?,
            })
        })
    }
}
impl ComSerialize for IconDocument {
    /// Emits one portable path without serializing native platform representation bytes.
    fn com_serialize(&self, writer: &mut Serializer<'_>) -> Result<(), NcStatus> {
        writer.begin_record(1)?;
        writer.field("path")?;
        NativePath(&self.path).com_serialize(writer)?;
        writer.end_record()
    }
}
impl ComDeserialize for IconDocument {
    /// Missing, duplicate and unknown fields remain provider errors.
    fn com_deserialize(reader: &mut Deserializer<'_>) -> Result<Self, NcStatus> {
        reader.record(1, |fields| {
            Ok(Self {
                path: PathBuf::from(fields.read_field::<String>("path")?.ok_or_else(|| fields.error("missing path"))?),
            })
        })
    }
}

impl ComSerialize for AppearanceCatalogDocument {
    /// Keeps category-local role names while using the SDK's ordinary map representation.
    fn com_serialize(&self, writer: &mut Serializer<'_>) -> Result<(), NcStatus> {
        writer.begin_record(4)?;
        writer.field("surface")?;
        WriteMap(&self.surface).com_serialize(writer)?;
        writer.field("control")?;
        WriteMap(&self.control).com_serialize(writer)?;
        writer.field("menu")?;
        WriteMap(&self.menu).com_serialize(writer)?;
        writer.field("chrome")?;
        WriteMap(&self.chrome).com_serialize(writer)?;
        writer.end_record()
    }
}
impl ComDeserialize for AppearanceCatalogDocument {
    /// Sparse categories default to empty maps; unknown or duplicate keys reject atomically.
    fn com_deserialize(reader: &mut Deserializer<'_>) -> Result<Self, NcStatus> {
        reader.record(4, |fields| {
            Ok(Self {
                surface: fields.read_field::<ReadMap<_, _>>("surface")?.map_or_else(BTreeMap::new, |map| map.0),
                control: fields.read_field::<ReadMap<_, _>>("control")?.map_or_else(BTreeMap::new, |map| map.0),
                menu: fields.read_field::<ReadMap<_, _>>("menu")?.map_or_else(BTreeMap::new, |map| map.0),
                chrome: fields.read_field::<ReadMap<_, _>>("chrome")?.map_or_else(BTreeMap::new, |map| map.0),
            })
        })
    }
}

impl ComSerialize for PatchDocument {
    /// Concrete enum cases preserve image-only fields and generated color/geometry codecs.
    fn com_serialize(&self, writer: &mut Serializer<'_>) -> Result<(), NcStatus> {
        match self {
            Self::Solid { color } => {
                writer.begin_variant(0, "Solid")?;
                writer.begin_record(1)?;
                writer.field("color")?;
                color.com_serialize(writer)?;
            }
            Self::Framed { border, center } => {
                writer.begin_variant(1, "Framed")?;
                writer.begin_record(2)?;
                writer.field("border")?;
                border.com_serialize(writer)?;
                writer.field("center")?;
                center.com_serialize(writer)?;
            }
            Self::Flat { cells } => {
                writer.begin_variant(2, "Flat")?;
                writer.begin_record(1)?;
                writer.field("cells")?;
                cells.com_serialize(writer)?;
            }
            Self::Image { path, source_insets, tint } => {
                writer.begin_variant(3, "Image")?;
                writer.begin_record(3)?;
                writer.field("path")?;
                NativePath(path).com_serialize(writer)?;
                writer.field("source_insets")?;
                source_insets.com_serialize(writer)?;
                writer.field("tint")?;
                tint.com_serialize(writer)?;
            }
        }
        writer.end_record()?;
        writer.end_variant()
    }
}
impl ComDeserialize for PatchDocument {
    /// Requires each case's concrete payload, retaining omitted image overrides as inheritance.
    fn com_deserialize(reader: &mut Deserializer<'_>) -> Result<Self, NcStatus> {
        let case = reader.variant(&["Solid", "Framed", "Flat", "Image"])?;
        reader.value(|reader| match case {
            0 => reader.record(1, |fields| {
                Ok(Self::Solid {
                    color: fields.read_field("color")?.ok_or_else(|| fields.error("missing color"))?,
                })
            }),
            1 => reader.record(2, |fields| {
                Ok(Self::Framed {
                    border: fields.read_field("border")?.ok_or_else(|| fields.error("missing border"))?,
                    center: fields.read_field("center")?.ok_or_else(|| fields.error("missing center"))?,
                })
            }),
            2 => reader.record(1, |fields| {
                Ok(Self::Flat {
                    cells: fields.read_field("cells")?.ok_or_else(|| fields.error("missing cells"))?,
                })
            }),
            3 => reader.record(3, |fields| {
                Ok(Self::Image {
                    path: PathBuf::from(fields.read_field::<String>("path")?.ok_or_else(|| fields.error("missing path"))?),
                    source_insets: fields.read_field("source_insets")?.flatten(),
                    tint: fields.read_field("tint")?.flatten(),
                })
            }),
            _ => Err(reader.error("unknown patch case")),
        })
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;

    /// Missing generated fields inherit their canonical IDL defaults without mirror records.
    #[test]
    fn generated_metrics_and_palette_keep_their_defaults() {
        let value: ThemeSkinDocument = crate::json::from_str(
            &crate::test_formats(),
            r#"{"metrics":{"padding":7},"palette":{"text":{"r":1,"g":2,"b":3,"a":4}}}"#,
        )
        .unwrap();
        let mut expected = ThemeSkinDocument::default();
        expected.metrics.padding = 7;
        expected.palette.text = Color { r: 1, g: 2, b: 3, a: 4 };
        assert_eq!(value, expected);
    }

    /// The builtin parser and typed generated codecs reject ambiguous or malformed fields.
    #[test]
    fn generated_records_reject_duplicates_unknown_fields_and_bad_channels() {
        for source in [
            r#"{"metrics":{"padding":1,"padding":2}}"#,
            r#"{"metrics":{"unknown":1}}"#,
            r#"{"palette":{"text":{"r":256,"g":0,"b":0,"a":255}}}"#,
            r#"{"palette":{"text":{"r":0,"g":0,"b":0}}}"#,
            r#"{"fallback_frame_insets":{"left":1}}"#,
        ] {
            assert!(crate::json::from_str::<ThemeSkinDocument>(&crate::test_formats(), source).is_err(), "{source}");
        }
    }

    /// Closed named roles are typed map keys, so invalid names and duplicates never publish.
    #[test]
    fn named_role_maps_reject_invalid_and_duplicate_keys() {
        for source in [
            r#"{"control":{"$map":[["button",{}],["button",{}]]}}"#,
            r#"{"control":{"$map":[["buton",{}]]}}"#,
        ] {
            assert!(crate::json::from_str::<AppearanceCatalogDocument>(&crate::test_formats(), source).is_err());
        }
        let value: AppearanceCatalogDocument = crate::json::from_str(&crate::test_formats(), r#"{"control":{"$map":[["button",{}]]}}"#).unwrap();
        assert_eq!(value.control.len(), 1);
        assert!(value.control.contains_key(&ControlRole::Button));
        assert_eq!(
            crate::json::from_slice::<AppearanceCatalogDocument>(&crate::test_formats(), &crate::json::to_vec(&crate::test_formats(), &value).unwrap())
                .unwrap(),
            value
        );
    }

    /// Local path adapters and anonymous enum payload scopes work with both supplied formats.
    #[test]
    fn every_patch_round_trips_through_com_json_and_ncb() {
        let color = Color { r: 1, g: 2, b: 3, a: 255 };
        for patch in [
            PatchDocument::Solid { color },
            PatchDocument::Framed { border: color, center: color },
            PatchDocument::Flat { cells: [color; 9] },
            PatchDocument::Image {
                path: "images/été.png".into(),
                source_insets: Some(SliceInsets::uniform(2)),
                tint: Some(color),
            },
        ] {
            let json = crate::json::to_vec(&crate::test_formats(), &patch).unwrap();
            assert_eq!(crate::json::from_slice::<PatchDocument>(&crate::test_formats(), &json).unwrap(), patch);
            let binary = neocogi_com_serialization::ncb::to_vec(&patch).unwrap();
            assert_eq!(neocogi_com_serialization::ncb::from_slice::<PatchDocument>(&binary).unwrap(), patch);
        }
    }

    /// Shared section identity stays local; reading produces an equal independently owned recipe.
    #[test]
    fn shared_sections_use_values_and_the_current_json_schema() {
        let original = ThemeDocument::new("COM JSON");
        let bytes = original.to_bytes(&crate::test_formats()).unwrap();
        let restored = ThemeDocument::from_bytes(&crate::test_formats(), Path::new("theme.json"), &bytes).unwrap();
        assert_eq!(original, restored);
        assert!(!Arc::ptr_eq(&original.skin, &restored.skin));
        assert!(!Arc::ptr_eq(&original.appearances, &restored.appearances));
        assert!(ThemeDocument::from_bytes(&crate::test_formats(), Path::new("theme.json"), br#"{"schema_version":2,"name":"Old"}"#).is_err());
    }

    /// Raw IDL integers remain portable values; the theme boundary enforces its closed domain.
    #[test]
    fn unknown_numeric_layout_values_reject_before_resource_lookup() {
        for scrollbar in [true, false] {
            let mut document = ThemeDocument::new("Invalid layout");
            let location = if scrollbar {
                document.skin_mut().metrics.scrollbar_mode = ScrollbarMode::from_raw(255);
                "skin.metrics.scrollbar_mode"
            } else {
                document.skin_mut().metrics.window_scroll_layout = WindowScrollLayout::from_raw(255);
                "skin.metrics.window_scroll_layout"
            };
            assert!(matches!(document.to_bytes(&crate::test_formats()), Err(ThemeLoadError::InvalidValue { location: actual, .. }) if actual == location));
            // Bypass document validation through ordinary value traversal to model external input.
            let bytes = crate::json::to_vec(&crate::test_formats(), &document).unwrap();
            assert!(matches!(ThemeDocument::from_bytes(&crate::test_formats(), Path::new("theme.json"), &bytes),
                Err(ThemeLoadError::InvalidValue { location: actual, .. }) if actual == location));
        }
    }

    /// Portable JSON paths cannot silently replace bytes from a native non-UTF-8 filename.
    #[cfg(unix)]
    #[test]
    fn non_utf8_native_paths_report_the_original_com_diagnostic() {
        use std::os::unix::ffi::OsStringExt;
        let icon = IconDocument {
            path: std::ffi::OsString::from_vec(vec![b'a', 255]).into(),
        };
        let error = crate::json::to_vec(&crate::test_formats(), &icon).unwrap_err();
        assert_eq!(error.status, neocogi_com_sdk::NC_E_INVALID_ARG);
        assert!(error.message.contains("UTF-8"));
        assert!(!error.path.is_empty());
    }
}
