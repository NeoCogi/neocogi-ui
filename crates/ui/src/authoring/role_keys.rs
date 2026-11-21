//! Typed appearance names carried by the COM JSON provider's ordinary map protocol.
use neocogi_com_sdk::{
    ComDeserialize, ComSerialize, NcStatus,
    serialization::{Deserializer, Serializer},
};
use std::collections::BTreeMap;

/// Canonical asset-document names for one finite generated role domain.
pub(super) trait DocumentKey: Sized {
    /// Accepted names, in the same order used by `from_index`.
    const NAMES: &'static [&'static str];
    /// Returns a canonical spelling, rejecting unknown raw ABI enum values.
    fn name(&self) -> Option<&'static str>;
    /// Resolves a checked name index into the concrete generated role.
    fn from_index(index: u32) -> Option<Self>;
}

/// Borrows an existing role map without cloning its values or changing its runtime key type.
pub(super) struct WriteMap<'a, K, V>(pub &'a BTreeMap<K, V>);
impl<K: DocumentKey, V: ComSerialize> ComSerialize for WriteMap<'_, K, V> {
    /// Maps canonical generated names through the supplied format's typed key protocol.
    fn com_serialize(&self, writer: &mut Serializer<'_>) -> Result<(), NcStatus> {
        writer.begin_map(self.0.len())?;
        for (key, value) in self.0 {
            key.name().ok_or_else(|| writer.error("unknown appearance role"))?.com_serialize(writer)?;
            value.com_serialize(writer)?;
        }
        writer.end_map()
    }
}

/// Owns a decoded map while converting its checked named keys to canonical runtime roles.
pub(super) struct ReadMap<K, V>(pub BTreeMap<K, V>);
impl<K: DocumentKey + Ord, V: ComDeserialize> ComDeserialize for ReadMap<K, V> {
    /// The SDK bounds the map and rejects duplicate typed keys before publication.
    fn com_deserialize(reader: &mut Deserializer<'_>) -> Result<Self, NcStatus> {
        let entries = reader.map::<Name<K>, V>()?;
        Ok(Self(entries.into_iter().map(|(Name(role), value)| (role, value)).collect()))
    }
}

/// A transient named key; it never becomes the application's stored map representation.
#[derive(Eq, PartialEq, Ord, PartialOrd)]
struct Name<K>(K);
impl<K: DocumentKey> ComDeserialize for Name<K> {
    /// Resolves the owned UTF-8 key through the generated closed name table.
    fn com_deserialize(reader: &mut Deserializer<'_>) -> Result<Self, NcStatus> {
        let name = String::com_deserialize(reader)?;
        let index = K::NAMES
            .iter()
            .position(|candidate| *candidate == name)
            .ok_or_else(|| reader.error("unknown appearance role"))?;
        K::from_index(index as u32)
            .map(Self)
            .ok_or_else(|| reader.error("invalid appearance role table"))
    }
}
