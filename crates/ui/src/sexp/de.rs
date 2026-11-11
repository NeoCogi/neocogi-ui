//! Serde borrows one bounded syntax tree; its owner drops that tree once after decoding.
//! Plain strings can borrow source text; escaped text is copied into the requested owned value.
use super::{
    Error, Location,
    parse::{Kind, Node},
};
use serde::de::{self, DeserializeSeed, EnumAccess, IntoDeserializer, VariantAccess, Visitor};
use std::borrow::Cow;

impl<'de> IntoDeserializer<'de, Error> for &Node<'de> {
    type Deserializer = Self;
    fn into_deserializer(self) -> Self {
        self
    }
}

/// Visits source-borrowed text directly. Decoded escape storage belongs to the temporary syntax
/// tree, so it is exposed only through visit_str, which cannot return a borrow of that storage.
fn text<'de, V: Visitor<'de>>(value: &Cow<'de, str>, visitor: V) -> Result<V::Value, Error> {
    match value {
        Cow::Borrowed(value) => visitor.visit_borrowed_str(*value),
        Cow::Owned(value) => visitor.visit_str(value),
    }
}

impl<'de> Node<'de> {
    /// Checks the four exact integer representations without coercing floats or text. Numeric
    /// visitors avoid retaining the general dispatcher's map, list, and enum implementations.
    fn integer<V: Visitor<'de>>(&self, visitor: V) -> Result<V::Value, Error> {
        let result = match &self.kind {
            Kind::Signed(value) => match i64::try_from(*value) {
                Ok(value) => visitor.visit_i64(value),
                Err(_) => visitor.visit_i128(*value),
            },
            Kind::Unsigned(value) => match u64::try_from(*value) {
                Ok(value) => visitor.visit_u64(value),
                Err(_) => visitor.visit_u128(*value),
            },
            _ => Err(Error::new("expected an integer")),
        };
        result.map_err(|error: Error| error.at(self.location))
    }
    /// Floating targets additionally admit integer source tokens, as Serde numeric visitors do.
    fn floating<V: Visitor<'de>>(&self, visitor: V) -> Result<V::Value, Error> {
        match &self.kind {
            Kind::Float(value) => visitor.visit_f64(*value).map_err(|error: Error| error.at(self.location)),
            _ => self.integer(visitor),
        }
    }
}

/// Primitive widths share bounded numeric dispatch without instantiating deserialize_any.
macro_rules! integers {
    ($($method:ident),* $(,)?) => {$(
        fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> { self.integer(visitor) }
    )*};
}

impl<'de> de::Deserializer<'de> for &Node<'de> {
    type Error = Error;
    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let location = self.location;
        let result = (|| match &self.kind {
            Kind::Unit => visitor.visit_unit(),
            Kind::None => visitor.visit_none(),
            Kind::Some(value) => visitor.visit_some(value.as_ref()),
            Kind::Bool(value) => visitor.visit_bool(*value),
            Kind::Signed(value) => match i64::try_from(*value) {
                Ok(value) => visitor.visit_i64(value),
                Err(_) => visitor.visit_i128(*value),
            },
            Kind::Unsigned(value) => match u64::try_from(*value) {
                Ok(value) => visitor.visit_u64(value),
                Err(_) => visitor.visit_u128(*value),
            },
            Kind::Float(value) => visitor.visit_f64(*value),
            Kind::Text(value) => text(value, visitor),
            Kind::Char(value) => visitor.visit_char(*value),
            Kind::Bytes(value) => visitor.visit_byte_buf(value.clone()),
            Kind::List(values) => {
                let mut access = de::value::SeqDeserializer::new(values.iter());
                let result = visitor.visit_seq(&mut access)?;
                access.end()?;
                Ok(result)
            }
            Kind::Map(values) => {
                let mut access = de::value::MapDeserializer::new(values.iter().map(|(key, value)| (key, value)));
                let result = visitor.visit_map(&mut access)?;
                access.end()?;
                Ok(result)
            }
            // Serde's internally tagged/untagged buffering uses strings and single-key maps
            // for external variants. Concrete enum decoding below retains explicit syntax.
            Kind::Enum(name, None) => text(name, visitor),
            Kind::Enum(name, Some(value)) => {
                let key = Node { kind: Kind::Text(name.clone()), location };
                let mut access = de::value::MapDeserializer::new(std::iter::once((&key, value.as_ref())));
                let result = visitor.visit_map(&mut access)?;
                access.end()?;
                Ok(result)
            }
        })();
        result.map_err(|error: Error| error.at(location))
    }
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let result = match &self.kind {
            Kind::None => visitor.visit_none(),
            Kind::Some(value) => visitor.visit_some(value.as_ref()),
            _ => Err(Error::new("expected nil or (some value)")),
        };
        result.map_err(|error: Error| error.at(self.location))
    }
    fn deserialize_enum<V: Visitor<'de>>(self, _: &'static str, _: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        let location = self.location;
        let result = match &self.kind {
            Kind::Enum(name, payload) => visitor.visit_enum(Variant {
                name,
                payload: payload.as_deref(),
                location,
            }),
            _ => Err(Error::new("expected (enum Variant [payload])")),
        };
        result.map_err(|error: Error| error.at(location))
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(self, _: &'static str, visitor: V) -> Result<V::Value, Error> {
        let location = self.location;
        visitor.visit_newtype_struct(self).map_err(|error: Error| error.at(location))
    }
    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }
    integers!(
        deserialize_i8,
        deserialize_i16,
        deserialize_i32,
        deserialize_i64,
        deserialize_i128,
        deserialize_u8,
        deserialize_u16,
        deserialize_u32,
        deserialize_u64,
        deserialize_u128
    );
    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.floating(visitor)
    }
    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.floating(visitor)
    }
    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let result = match &self.kind {
            Kind::Bool(value) => visitor.visit_bool(*value),
            _ => Err(Error::new("expected #t or #f")),
        };
        result.map_err(|error: Error| error.at(self.location))
    }
    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let result = match &self.kind {
            Kind::Char(value) => visitor.visit_char(*value),
            Kind::Text(value) => text(value, visitor),
            _ => Err(Error::new("expected a character")),
        };
        result.map_err(|error: Error| error.at(self.location))
    }
    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let result = match &self.kind {
            Kind::Text(value) => text(value, visitor),
            _ => Err(Error::new("expected text")),
        };
        result.map_err(|error: Error| error.at(self.location))
    }
    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_str(visitor)
    }
    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_str(visitor)
    }
    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let result = match &self.kind {
            Kind::Bytes(value) => visitor.visit_byte_buf(value.clone()),
            _ => Err(Error::new("expected a byte string")),
        };
        result.map_err(|error: Error| error.at(self.location))
    }
    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_bytes(visitor)
    }
    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let result = match &self.kind {
            Kind::Unit => visitor.visit_unit(),
            _ => Err(Error::new("expected unit")),
        };
        result.map_err(|error: Error| error.at(self.location))
    }
    fn deserialize_unit_struct<V: Visitor<'de>>(self, _: &'static str, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_unit(visitor)
    }
    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let location = self.location;
        let result = (|| match &self.kind {
            Kind::List(values) => {
                let mut access = de::value::SeqDeserializer::new(values.iter());
                let result = visitor.visit_seq(&mut access)?;
                access.end()?;
                Ok(result)
            }
            _ => Err(Error::new("expected a list")),
        })();
        result.map_err(|error: Error| error.at(location))
    }
    fn deserialize_tuple<V: Visitor<'de>>(self, _: usize, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_seq(visitor)
    }
    fn deserialize_tuple_struct<V: Visitor<'de>>(self, _: &'static str, _: usize, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_seq(visitor)
    }
    // Large schemas reuse nested record visitors. Inlining this boundary duplicates those
    // visitors in their parents; keeping it shared measurably reduces the min-size artifact.
    #[inline(never)]
    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let location = self.location;
        let result = (|| match &self.kind {
            Kind::Map(values) => {
                let mut access = de::value::MapDeserializer::new(values.iter().map(|(key, value)| (key, value)));
                let result = visitor.visit_map(&mut access)?;
                access.end()?;
                Ok(result)
            }
            _ => Err(Error::new("expected a record or map")),
        })();
        result.map_err(|error: Error| error.at(location))
    }
    fn deserialize_struct<V: Visitor<'de>>(self, _: &'static str, _: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        self.deserialize_map(visitor)
    }
}

/// One explicitly tagged enum borrowing the same syntax tree as its parent decoder.
struct Variant<'a, 'de> {
    /// Authored variant name, not an interned or runtime type identifier.
    name: &'a Cow<'de, str>,
    /// Absent only for a unit variant.
    payload: Option<&'a Node<'de>>,
    /// Reports arity mismatches at the enum expression.
    location: Location,
}
impl<'a, 'de> EnumAccess<'de> for Variant<'a, 'de> {
    type Error = Error;
    type Variant = Self;
    fn variant_seed<V: DeserializeSeed<'de>>(self, seed: V) -> Result<(V::Value, Self), Error> {
        let name = seed.deserialize(&Node {
            kind: Kind::Text((*self.name).clone()),
            location: self.location,
        })?;
        Ok((name, self))
    }
}
impl<'de> VariantAccess<'de> for Variant<'_, 'de> {
    type Error = Error;
    fn unit_variant(self) -> Result<(), Error> {
        if self.payload.is_none() {
            Ok(())
        } else {
            Err(Error::new("unit variant has a payload").at(self.location))
        }
    }
    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Error> {
        let value = self.payload.ok_or_else(|| Error::new("variant requires a payload").at(self.location))?;
        seed.deserialize(value)
    }
    fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, Error> {
        let value = self.payload.ok_or_else(|| Error::new("tuple variant requires a payload").at(self.location))?;
        de::Deserializer::deserialize_tuple(value, len, visitor)
    }
    fn struct_variant<V: Visitor<'de>>(self, fields: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        let value = self.payload.ok_or_else(|| Error::new("struct variant requires a payload").at(self.location))?;
        de::Deserializer::deserialize_struct(value, "", fields, visitor)
    }
}
