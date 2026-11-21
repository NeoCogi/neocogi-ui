//! Explicit format capabilities shared by authoring clients and native providers.
//!
//! This module owns no codec, loader or process registry. The final composition
//! supplies a static or dynamically acquired serialization root. Clones retain
//! its concrete format factories; every operation creates an independent session.
use neocogi_com_sdk::{ComPtr, ComRef, NcCopyFromBufferOffset, NcStatus};
use neocogi_com_sdk::serialization::{Error, Format, ISerializationFormatAbi, ISerializationPluginAbi, Limits, Serializer};

/// Owned NCB and JSON factories from one explicitly selected COM provider.
#[derive(Clone)]
pub struct Formats {
    /// Binary persistence factory; no implementation code is linked by this owner.
    ncb: ComPtr<ISerializationFormatAbi>,
    /// Editable document factory, retained independently of the selection root.
    json: ComPtr<ISerializationFormatAbi>,
}
impl Formats {
    /// Requires both named formats before publishing any usable context.
    pub fn new(provider: ComRef<'_, ISerializationPluginAbi>) -> Result<Self, NcStatus> {
        Ok(Self {
            ncb: provider.format(NcCopyFromBufferOffset::new(0, b"ncb"))?,
            json: provider.format(NcCopyFromBufferOffset::new(0, b"json"))?,
        })
    }
    /// Binds the supplied binary policy to an independently owned SDK facade.
    pub fn ncb(&self, limits: Limits) -> Format {
        Format::new(self.ncb.clone(), limits)
    }
    /// Commits a bounded binary document without copying its output into caller storage.
    /// The provider may buffer bytes internally; failure retains its owned diagnostic.
    pub fn validate_ncb<T: neocogi_com_sdk::ComSerialize + ?Sized>(&self, value: &T, limits: Limits) -> Result<(), Error> {
        let writer = self.ncb(limits).serializer()?;
        Serializer::new(writer.as_com_ref())
            .serialize(value)
            .map_err(|status| Error::capture(status, &writer))
    }
    /// Binds the supplied editable-document policy to the selected JSON factory.
    pub fn json(&self, limits: Limits) -> Format {
        Format::new(self.json.clone(), limits)
    }
}
