//! Serde consumes owned syntax nodes; only unescaped source text is borrowed.
use super::{
    Error, Location,
    parse::{Kind, Node},
};
use serde::de::{self, DeserializeSeed, EnumAccess, IntoDeserializer, VariantAccess, Visitor};
use std::borrow::Cow;

impl<'de> IntoDeserializer<'de, Error> for Node<'de> {
    type Deserializer = Self;
    fn into_deserializer(self) -> Self {
        self
    }
}

/// Visits text without copying a borrowed source slice.
fn text<'de, V: Visitor<'de>>(value: Cow<'de, str>, visitor: V) -> Result<V::Value, Error> {
    match value {
        Cow::Borrowed(value) => visitor.visit_borrowed_str(value),
        Cow::Owned(value) => visitor.visit_string(value),
    }
}

impl<'de> de::Deserializer<'de> for Node<'de> {
    type Error = Error;
    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let location = self.location;
        let result = (|| match self.kind {
            Kind::Unit => visitor.visit_unit(),
            Kind::None => visitor.visit_none(),
            Kind::Some(value) => visitor.visit_some(*value),
            Kind::Bool(value) => visitor.visit_bool(value),
            Kind::Signed(value) => match i64::try_from(value) {
                Ok(value) => visitor.visit_i64(value),
                Err(_) => visitor.visit_i128(value),
            },
            Kind::Unsigned(value) => match u64::try_from(value) {
                Ok(value) => visitor.visit_u64(value),
                Err(_) => visitor.visit_u128(value),
            },
            Kind::Float(value) => visitor.visit_f64(value),
            Kind::Text(value) => text(value, visitor),
            Kind::Char(value) => visitor.visit_char(value),
            Kind::Bytes(value) => visitor.visit_byte_buf(value),
            Kind::List(values) => {
                let mut access = de::value::SeqDeserializer::new(values.into_iter());
                let result = visitor.visit_seq(&mut access)?;
                access.end()?;
                Ok(result)
            }
            Kind::Map(values) => {
                let mut access = de::value::MapDeserializer::new(values.into_iter());
                let result = visitor.visit_map(&mut access)?;
                access.end()?;
                Ok(result)
            }
            // Serde's internally tagged/untagged buffering uses strings and single-key maps
            // for external variants. Concrete enum decoding below retains explicit syntax.
            Kind::Enum(name, None) => text(name, visitor),
            Kind::Enum(name, Some(value)) => {
                let key = Node { kind: Kind::Text(name), location };
                let mut access = de::value::MapDeserializer::new(std::iter::once((key, *value)));
                let result = visitor.visit_map(&mut access)?;
                access.end()?;
                Ok(result)
            }
        })();
        result.map_err(|error: Error| error.at(location))
    }
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        let result = match self.kind {
            Kind::None => visitor.visit_none(),
            Kind::Some(value) => visitor.visit_some(*value),
            _ => Err(Error::new("expected nil or (some value)")),
        };
        result.map_err(|error: Error| error.at(self.location))
    }
    fn deserialize_enum<V: Visitor<'de>>(self, _: &'static str, _: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        let location = self.location;
        let result = match self.kind {
            Kind::Enum(name, payload) => visitor.visit_enum(Variant { name, payload, location }),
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
    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf
        unit unit_struct seq tuple tuple_struct map struct identifier
    }
}

/// One explicitly tagged enum, split by Serde into its name and selected payload.
struct Variant<'de> {
    /// Authored variant name, not an interned or runtime type identifier.
    name: Cow<'de, str>,
    /// Absent only for a unit variant.
    payload: Option<Box<Node<'de>>>,
    /// Reports arity mismatches at the enum expression.
    location: Location,
}
impl<'de> EnumAccess<'de> for Variant<'de> {
    type Error = Error;
    type Variant = Self;
    fn variant_seed<V: DeserializeSeed<'de>>(self, seed: V) -> Result<(V::Value, Self), Error> {
        let name = seed.deserialize(Node {
            kind: Kind::Text(self.name.clone()),
            location: self.location,
        })?;
        Ok((name, self))
    }
}
impl<'de> VariantAccess<'de> for Variant<'de> {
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
        seed.deserialize(*value)
    }
    fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, Error> {
        let value = self.payload.ok_or_else(|| Error::new("tuple variant requires a payload").at(self.location))?;
        de::Deserializer::deserialize_tuple(*value, len, visitor)
    }
    fn struct_variant<V: Visitor<'de>>(self, fields: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        let value = self.payload.ok_or_else(|| Error::new("struct variant requires a payload").at(self.location))?;
        de::Deserializer::deserialize_struct(*value, "", fields, visitor)
    }
}
