//! Catalog producers and consumers share validation and text-admission rules.
use super::catalog::{decode, encode};
use crate::design::*;
use neocogi_com_sdk::serialization::Limits;

fn test_formats() -> crate::serialization::Formats {
    crate::serialization::Formats::new(neocogi_com_serialization::factory().as_com_ref()).unwrap()
}

fn unguarded_json_to_vec<T: neocogi_com_sdk::ComSerialize + ?Sized>(formats: &crate::serialization::Formats, value: &T) -> Result<Vec<u8>, String> {
    formats
        .json(Limits { depth: 128, ..Limits::default() })
        .serialize(value)
        .map_err(|error| error.to_string())
}

/// Every admitted shape fits the entire wire envelope; named graph traversal stays separate.
#[test]
fn expression_admission_round_trips_complete_envelopes_through_the_guarded_codec() {
    let formats = test_formats();
    for nodes in 1..=70 {
        for form in 0..3 {
            let mut expression = DesignValueType::Scalar("u32".into());
            for index in 1..nodes {
                expression = if form == 0 || (form == 2 && index % 2 == 0) {
                    DesignValueType::Array(Box::new(expression), 1)
                } else {
                    DesignValueType::Sequence(Box::new(expression))
                };
            }
            for envelope in 0..3 {
                let mut manifest = counter_manifest(&formats);
                let field = DesignField {
                    name: "value".into(),
                    ty: expression.clone(),
                };
                match envelope {
                    0 => manifest.interface.events[0].fields = vec![field],
                    1 => manifest.interface.values[0].shape = DesignShape::Struct(vec![field]),
                    2 => {
                        manifest.interface.values[0].shape = DesignShape::Enum(vec![DesignVariant {
                            name: "Value".into(),
                            tag: 0,
                            fields: vec![field],
                        }])
                    }
                    _ => unreachable!(),
                }
                let unguarded = unguarded_json_to_vec(&formats, &manifest);
                if nodes <= MAX_DESIGN_EXPRESSION_NODES {
                    let bytes = encode(&formats, &manifest).unwrap();
                    assert_eq!(decode(&formats, &bytes).unwrap(), manifest, "nodes={nodes} form={form} envelope={envelope}");
                } else {
                    assert!(encode(&formats, &manifest).is_err());
                    if let Ok(bytes) = unguarded {
                        assert!(decode(&formats, &bytes).is_err());
                    }
                }
            }
        }
    }
}

/// Transport, display and catalog validation must retain weak field ownership.
#[test]
fn weak_capability_metadata_round_trips_without_becoming_a_strong_object() {
    let formats = test_formats();
    let weak = DesignValueType::from(&neocogi_com_sdk::idl_metadata::ValueType::WeakObject("example.Service"));
    assert_eq!(weak.to_string(), "WeakComPtr<example.Service>");
    assert_ne!(weak, DesignValueType::Object("example.Service".into()));
    let bytes = unguarded_json_to_vec(&formats, &weak).unwrap();
    assert_eq!(formats.json(Limits { depth: 128, ..Limits::default() }).deserialize::<DesignValueType>(&bytes).unwrap(), weak);
    let widget = DesignValueType::from(&neocogi_com_sdk::idl_metadata::ValueType::WeakBoxObject("example.Widget"));
    assert_eq!(widget.to_string(), "WeakComBox<example.Widget>");
    assert_ne!(widget, DesignValueType::WeakObject("example.Widget".into()));
    let bytes = unguarded_json_to_vec(&formats, &widget).unwrap();
    assert_eq!(formats.json(Limits { depth: 128, ..Limits::default() }).deserialize::<DesignValueType>(&bytes).unwrap(), widget);
    let mut manifest = counter_manifest(&formats);
    let DesignShape::Enum(variants) = &mut manifest.interface.values[0].shape else {
        panic!("event enum")
    };
    variants[0].fields.push(DesignField { name: "source".into(), ty: weak });
    variants[0].fields.push(DesignField { name: "widget".into(), ty: widget });
    manifest.validate().unwrap();
    manifest.version = 10;
    assert!(manifest.validate().is_err(), "the old catalog cannot describe exclusive weak ownership");
}

/// Supplies one complete stream for validation-boundary tests.
fn counter_manifest(formats: &crate::serialization::Formats) -> DesignWidgetManifest {
    let mut manifest = DesignWidgetManifest {
        version: DESIGN_DESCRIPTOR_VERSION,
        kind: "example.counter".into(),
        defaults: encode_settings(formats, &0i32).unwrap(),
        interface: DesignInterface {
            iid: [1; 16],
            signature: [2; 32],
            rust_abi: "example_contracts::CounterAbi".into(),
            values: vec![],
            events: vec![DesignEvent {
                qualified_name: "example.ICounterEvent".into(),
                iid: [2; 16],
                signature: [3; 32],
                fields: vec![DesignField {
                    name: "value".into(),
                    ty: DesignValueType::Named("example.CounterEvent".into()),
                }],
            }],
        },
    };
    manifest.interface.values.push(DesignType {
        qualified_name: "example.CounterEvent".into(),
        rust_type: "example_contracts::CounterEvent".into(),
        shape: DesignShape::Enum(vec![DesignVariant {
            name: "Activated".into(),
            tag: 0,
            fields: vec![],
        }]),
    });
    manifest
}

/// Event identities and getter graph edges are checked before editor use.
#[test]
fn event_interfaces_validate_identities_and_getters() {
    let formats = test_formats();
    let valid = counter_manifest(&formats);
    for corrupt in 0..7 {
        let mut manifest = valid.clone();
        match corrupt {
            0 => manifest.interface.events[0].qualified_name = "bad::event".into(),
            1 => manifest.interface.events[0].iid = [0; 16],
            2 => manifest.interface.events[0].signature = [0; 32],
            3 => manifest.interface.events.push(manifest.interface.events[0].clone()),
            4 => manifest.interface.events[0].fields[0].name = "0".into(),
            5 => {
                let field = manifest.interface.events[0].fields[0].clone();
                manifest.interface.events[0].fields.push(field);
            }
            6 => manifest.interface.events[0].fields[0].ty = DesignValueType::Named("example.Missing".into()),
            _ => unreachable!(),
        }
        assert!(encode(&formats, &manifest).is_err(), "corruption {corrupt}");
        assert!(decode(&formats, &unguarded_json_to_vec(&formats, &manifest).unwrap()).is_err());
    }
}

/// A copied catalog description retains typed metadata and checks defaults.
#[test]
fn manifest_round_trip_and_validation_guard_generated_bindings() {
    let formats = test_formats();
    let manifest = counter_manifest(&formats);
    assert_eq!(decode(&formats, &encode(&formats, &manifest).unwrap()).unwrap(), manifest);
    let mut invalid = manifest.clone();
    invalid.version += 1;
    assert!(encode(&formats, &invalid).is_err());
    invalid = manifest.clone();
    invalid.interface.rust_abi = "example_contracts::CounterAbi; panic!()".into();
    assert!(encode(&formats, &invalid).is_err());
    invalid = manifest.clone();
    invalid.interface.signature = [0; 32];
    assert!(encode(&formats, &invalid).is_err());
    invalid = manifest.clone();
    invalid.defaults.resize(MAX_SETTINGS_BYTES + 1, 0);
    assert!(encode(&formats, &invalid).is_err());
}

/// Producers and COM consumers must apply the same complete binding-path grammar.
#[test]
fn rust_binding_paths_share_com_policy_and_report_the_metadata_field() {
    let formats = test_formats();
    for prefix in ["example_contracts", "example_contracts::r#type", "::example_contracts::r#gen"] {
        let mut manifest = counter_manifest(&formats);
        manifest.interface.rust_abi = format!("{prefix}::CounterAbi");
        manifest.interface.values[0].rust_type = format!("{prefix}::CounterEvent");
        assert_eq!(decode(&formats, &encode(&formats, &manifest).unwrap()).unwrap(), manifest);
    }
    for path in [
        "api::type::Event",
        "api::match",
        "api::async",
        "api::gen",
        "api::",
        "api::::Event",
        "crate::design::Event",
        "api::r#self",
        "api::Event<u32>",
        "api::Event; panic!()",
        "api::Évent",
        "api ::Event",
        &"a".repeat(neocogi_com_sdk::NC_DESCRIPTOR_RUST_PATH_MAX_LEN + 1),
    ] {
        let reason = neocogi_com_sdk::validate_rust_path(path).unwrap_err().to_string();
        for (field, is_interface) in [("interface.rust_abi", true), ("interface.values[0].rust_type", false)] {
            let mut manifest = counter_manifest(&formats);
            match is_interface {
                true => manifest.interface.rust_abi = path.into(),
                false => manifest.interface.values[0].rust_type = path.into(),
            }
            let error = encode(&formats, &manifest).unwrap_err();
            assert!(error.contains("example.counter") && error.contains(field) && error.contains(&reason), "{error}");
            let forged = unguarded_json_to_vec(&formats, &manifest).unwrap();
            assert_eq!(decode(&formats, &forged).unwrap_err(), error);
        }
    }
}

/// Logical names are graph identities; only explicit Rust bindings become source.
#[test]
fn logical_names_do_not_use_rust_keyword_rules() {
    let formats = test_formats();
    let mut manifest = counter_manifest(&formats);
    manifest.interface.events[0].fields[0].ty = DesignValueType::Named("example.type".into());
    manifest.interface.values[0].qualified_name = "example.type".into();
    manifest.interface.values[0].rust_type = "example_contracts::r#type".into();
    manifest.validate().unwrap();
}

/// Both NCB directions admit exactly the same byte boundary and reject trailing data.
#[test]
fn settings_encoding_and_decoding_share_the_exact_byte_boundary() {
    let formats = test_formats();
    let overhead = encode_settings(&formats, "").unwrap().len();
    let text = "x".repeat(MAX_SETTINGS_BYTES - overhead);
    let bytes = encode_settings(&formats, text.as_str()).unwrap();
    assert_eq!(bytes.len(), MAX_SETTINGS_BYTES);
    assert_eq!(decode_settings::<String>(&formats, &bytes).unwrap(), text);
    assert!(encode_settings(&formats, (text + "x").as_str()).is_err());
    let mut excessive = bytes;
    excessive.push(0);
    assert!(decode_settings::<String>(&formats, &excessive).is_err());
    assert!(decode_settings::<bool>(&formats, &[2]).is_err());
}

/// Catalog COM JSON text has its own output ceiling, including expansion of opaque bytes.
#[test]
fn oversized_descriptor_is_rejected_before_output_materialization() {
    let formats = test_formats();
    let mut manifest = counter_manifest(&formats);
    manifest.defaults = vec![255; MAX_DESIGN_DESCRIPTOR_BYTES];
    assert!(encode(&formats, &manifest).is_err());
    assert!(decode(&formats, &unguarded_json_to_vec(&formats, &manifest).unwrap()).is_err());
}

/// The text transport rejects retired JSON and enforces the exact complete descriptor ceiling.
#[test]
fn catalog_text_has_exact_limits_and_no_json_fallback() {
    let formats = test_formats();
    assert!(decode(&formats, br#"{"version":12}"#).is_err());
    let mut manifest = counter_manifest(&formats);
    let available = MAX_DESIGN_DESCRIPTOR_BYTES - encode(&formats, &manifest).unwrap().len();
    manifest.kind.push_str(&"x".repeat(available));
    let exact = encode(&formats, &manifest).unwrap();
    assert_eq!(exact.len(), MAX_DESIGN_DESCRIPTOR_BYTES);
    assert_eq!(decode(&formats, &exact).unwrap(), manifest);
    manifest.kind.push('x');
    assert!(encode(&formats, &manifest).is_err());
    let mut excessive = exact;
    excessive.push(b' ');
    assert!(decode(&formats, &excessive).is_err());
}
