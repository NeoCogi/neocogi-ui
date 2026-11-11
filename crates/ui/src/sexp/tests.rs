//! Round trips and adversarial syntax exercise the real Serde boundary.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
/// Representative record retains optional nesting and all variant shapes.
struct Values {
    text: String,
    flag: bool,
    optional: Option<Option<i32>>,
    variants: Vec<Case>,
    map: BTreeMap<i32, String>,
    unit: (),
    character: char,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
/// Serde external variant shapes use one explicit enum envelope.
enum Case {
    Empty,
    New(String),
    Pair(i32, bool),
    Fields { x: f32, y: f64 },
}

#[test]
fn serde_shapes_round_trip_in_both_formats() {
    let value = Values {
        text: "é 日本語\n\t\r\0\"\\\u{7f}".into(),
        flag: true,
        optional: Some(None),
        variants: vec![Case::Empty, Case::New("nil".into()), Case::Pair(-42, false), Case::Fields { x: 1.25, y: -0.0 }],
        map: BTreeMap::from([(1, "one".into()), (-2, "two".into())]),
        unit: (),
        character: 'λ',
    };
    for format in [Format::Compact, Format::Pretty] {
        let bytes = to_vec_with_limits(&value, Limits::default(), format).unwrap();
        assert_eq!(from_slice::<Values>(&bytes).unwrap(), value);
        assert_eq!(encoded_len(&value, Limits::default(), format).unwrap(), bytes.len());
    }
    assert_eq!(to_string(&Some(None::<u8>)).unwrap(), "(some nil)");
    assert_eq!(to_string(&()).unwrap(), "unit");
    assert_eq!(to_string(&Vec::<u8>::new()).unwrap(), "()");
}
#[test]
fn exact_integer_widths_and_float_special_values() {
    for value in [i128::MIN, -1, 0, i128::MAX] {
        assert_eq!(from_slice::<i128>(&to_vec(&value).unwrap()).unwrap(), value);
    }
    for value in [0, u64::MAX as u128, u128::MAX] {
        assert_eq!(from_slice::<u128>(&to_vec(&value).unwrap()).unwrap(), value);
    }
    assert!(from_str::<u8>("256").is_err());
    assert!(from_str::<u64>("-1").is_err());
    for value in [0.0, -0.0, f64::MIN_POSITIVE, f64::MAX, f64::INFINITY, f64::NEG_INFINITY] {
        assert_eq!(from_slice::<f64>(&to_vec(&value).unwrap()).unwrap().to_bits(), value.to_bits());
    }
    assert!(from_str::<f64>("+nan.0").unwrap().is_nan());
    assert!(from_str::<f64>("1e9999").is_err());
}
#[test]
fn comments_borrowing_errors_and_strict_arity() {
    let source = "; header\n\"日本語\" ; trailing comment";
    let borrowed: &str = from_str(source).unwrap();
    assert_eq!(borrowed.as_ptr(), source[10..].as_ptr());
    for source in [
        "",
        "(",
        ")",
        "1 2",
        "(some)",
        "(some 1 2)",
        "(enum)",
        "(enum X 1 2)",
        "(char \"\")",
        "(char \"ab\")",
        "(bytes \"0\")",
        "(bytes \"zz\")",
        "(map (a))",
        "(map (a 1 2))",
        "(record (x 1) (x 2))",
        "\"\\u{d800}\"",
        "\"\\u{110000}\"",
        "\"\\q\"",
        "\"line\nline\"",
    ] {
        assert!(from_str::<serde::de::IgnoredAny>(source).is_err(), "{source}");
    }
    let error = from_str::<Vec<u8>>("(1\n 256)").unwrap_err();
    assert_eq!(error.location(), Some(Location { offset: 4, line: 2, column: 2 }));
    assert!(from_slice::<String>(&[0xff]).is_err());
}
#[test]
fn byte_depth_and_node_limits_are_symmetric() {
    let value = vec!["\0\"é"; 3];
    for format in [Format::Compact, Format::Pretty] {
        let expected = to_vec_with_limits(&value, Limits::default(), format).unwrap();
        let exact = Limits {
            max_bytes: expected.len(),
            ..Limits::default()
        };
        assert_eq!(encoded_len(&value, exact, format).unwrap(), expected.len());
        assert_eq!(to_vec_with_limits(&value, exact, format).unwrap(), expected);
        let short = Limits { max_bytes: expected.len() - 1, ..exact };
        assert!(to_vec_with_limits(&value, short, format).is_err());
        assert!(from_slice_with_limits::<Vec<String>>(&expected, short).is_err());
    }
    let value = Some(Some(1u8));
    let encoded = to_vec(&value).unwrap();
    for (depth, nodes, valid) in [(3, 3, true), (2, 3, false), (3, 2, false), (0, 0, false)] {
        let limits = Limits {
            max_depth: depth,
            max_nodes: nodes,
            ..Limits::default()
        };
        assert_eq!(to_vec_with_limits(&value, limits, Format::Compact).is_ok(), valid);
        assert_eq!(from_slice_with_limits::<Option<Option<u8>>>(&encoded, limits).is_ok(), valid);
    }
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
/// Internally tagged variants are records consumed through Serde's buffering visitor.
enum Tagged {
    Named { name: String },
    Empty,
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
/// The data model supports Serde's owned content replay without a JSON bridge.
enum Untagged {
    Text(String),
    Record { value: i32 },
    External(Case),
}
#[test]
fn tagged_untagged_and_fixed_arrays_use_native_data() {
    for value in [Tagged::Named { name: "test".into() }, Tagged::Empty] {
        assert_eq!(from_slice::<Tagged>(&to_vec(&value).unwrap()).unwrap(), value);
    }
    for value in [
        Untagged::Text("test".into()),
        Untagged::Record { value: 42 },
        Untagged::External(Case::Pair(7, true)),
    ] {
        assert_eq!(from_slice::<Untagged>(&to_vec(&value).unwrap()).unwrap(), value);
    }
    assert_eq!(from_str::<[u8; 4]>("(0 127 128 255)").unwrap(), [0, 127, 128, 255]);
    assert!(from_str::<[u8; 4]>("(0 1 2)").is_err());
    assert!(from_str::<[u8; 4]>("(0 1 2 3 4)").is_err());
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
/// Adjacent tags must also survive the format's explicit enum/list distinction.
enum Adjacent {
    Empty,
    Pair(u8, String),
}
#[derive(Debug, PartialEq, Serialize, Deserialize)]
/// Transparent newtypes retain their concrete target schema without additional syntax.
struct Wrapped([i16; 2]);
#[test]
fn adjacent_tags_newtypes_and_unknown_fields() {
    for value in [Adjacent::Empty, Adjacent::Pair(7, "x".into())] {
        assert_eq!(from_slice::<Adjacent>(&to_vec(&value).unwrap()).unwrap(), value);
    }
    let value = Wrapped([-2, 3]);
    assert_eq!(from_slice::<Wrapped>(&to_vec(&value).unwrap()).unwrap(), value);
    for source in ["(record (unknown 1))", "(enum Empty 1)", "(enum Missing)", "(enum Pair (1 #t 3))"] {
        assert!(from_str::<Case>(source).is_err(), "{source}");
    }
    for source in [r#""\u {41}""#, r#""\u{41 }""#] {
        assert!(from_str::<String>(source).is_err(), "{source}");
    }
    let error = from_str::<[u8; 1]>("(1 2)").unwrap_err();
    assert_eq!(error.location().unwrap().offset, 0);
}

/// Byte-oriented Serde callers use the compact hexadecimal form, not a list of integers.
struct Bytes(Vec<u8>);
impl Serialize for Bytes {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bytes(&self.0)
    }
}
impl<'de> Deserialize<'de> for Bytes {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        /// Owns the decoded bytes because hexadecimal source cannot be borrowed as binary.
        struct ByteVisitor;
        impl<'de> serde::de::Visitor<'de> for ByteVisitor {
            type Value = Bytes;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("bytes")
            }
            fn visit_byte_buf<E: serde::de::Error>(self, value: Vec<u8>) -> Result<Bytes, E> {
                Ok(Bytes(value))
            }
        }
        d.deserialize_byte_buf(ByteVisitor)
    }
}
#[test]
fn byte_buffers_and_malformed_serializer_calls() {
    let value = Bytes(vec![0, 1, 127, 128, 255]);
    assert_eq!(to_string(&value).unwrap(), "(bytes \"00017f80ff\")");
    assert_eq!(from_slice::<Bytes>(&to_vec(&value).unwrap()).unwrap().0, value.0);
    /// An invalid custom producer may not return a successfully truncated map.
    struct MissingValue;
    impl Serialize for MissingValue {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            use serde::ser::SerializeMap;
            let mut map = s.serialize_map(Some(1))?;
            map.serialize_key("key")?;
            map.end()
        }
    }
    assert!(to_vec(&MissingValue).is_err());
}

#[test]
fn records_reject_unknown_fields_and_limits_bound_adversarial_syntax() {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    /// A unit field also checks that ignored/unknown source cannot be silently reinterpreted.
    struct Empty {}
    assert!(from_str::<Empty>("(record (unknown unit))").is_err());
    let deep = format!("{}unit{}", "(some ".repeat(300), ")".repeat(300));
    assert!(from_str::<serde::de::IgnoredAny>(&deep).unwrap_err().message().contains("depth limit"));
    let wide = "(unit unit unit unit)";
    assert!(
        from_slice_with_limits::<serde::de::IgnoredAny>(wide.as_bytes(), Limits { max_nodes: 4, ..Limits::default() })
            .unwrap_err()
            .message()
            .contains("node limit")
    );
    for value in [f32::from_bits(1), f32::MIN_POSITIVE, f32::MAX, -0.0] {
        assert_eq!(from_slice::<f32>(&to_vec(&value).unwrap()).unwrap().to_bits(), value.to_bits());
    }
}

#[test]
fn display_text_is_admitted_before_materializing_output() {
    /// Display can generate arbitrarily long strings; the writer must stop it at the budget.
    struct LongText;
    impl std::fmt::Display for LongText {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            for _ in 0..1000 {
                f.write_str("\n\"é")?;
            }
            Ok(())
        }
    }
    impl Serialize for LongText {
        fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
            s.collect_str(self)
        }
    }
    let limits = Limits { max_bytes: 16, ..Limits::default() };
    assert!(encoded_len(&LongText, limits, Format::Compact).unwrap_err().message().contains("byte limit"));
    assert!(to_vec_with_limits(&LongText, limits, Format::Compact).is_err());
}
