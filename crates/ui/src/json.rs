//! Bounded UI JSON documents through the published COM JSON provider.
//!
//! The SDK owns parsing, writing, typed traversal, limits and diagnostics. UI
//! values implement `ComSerialize`/`ComDeserialize`; this module selects their
//! format and the UI's maximum traversal depth. It contains no syntax codec.
use neocogi_com_sdk::{ComDeserialize, ComSerialize};
use neocogi_ui_contracts::serialization::Formats;
pub use neocogi_com_sdk::serialization::{Error, Limits};

/// Validated plugin catalog documents with their independent byte policy.
pub mod catalog;

/// Maximum traversal policy shared by editable UI documents and theme recipes.
/// The provider also enforces its own finite JSON syntax depth and node budgets.
pub fn limits() -> Limits {
    Limits { depth: 128, ..Limits::default() }
}

/// Reads a complete owned value and rejects trailing or unconsumed input.
pub fn from_slice<T: ComDeserialize>(formats: &Formats, bytes: &[u8]) -> Result<T, Error> {
    from_slice_with_limits(formats, bytes, limits())
}

/// Reads one UTF-8 document using the same owning COM source as byte input.
pub fn from_str<T: ComDeserialize>(formats: &Formats, source: &str) -> Result<T, Error> {
    from_slice(formats, source.as_bytes())
}

/// Applies the caller's byte, collection, value and depth bounds symmetrically.
pub fn from_slice_with_limits<T: ComDeserialize>(formats: &Formats, bytes: &[u8], limits: Limits) -> Result<T, Error> {
    formats.json(limits).deserialize(bytes)
}

/// Emits the supplied COM provider's canonical compact JSON representation.
pub fn to_vec<T: ComSerialize + ?Sized>(formats: &Formats, value: &T) -> Result<Vec<u8>, Error> {
    to_vec_with_limits(formats, value, limits())
}

/// Commits output only after the complete typed value satisfies all provider bounds.
pub fn to_vec_with_limits<T: ComSerialize + ?Sized>(formats: &Formats, value: &T, limits: Limits) -> Result<Vec<u8>, Error> {
    formats.json(limits).serialize(value)
}

/// Returns caller-owned UTF-8 text from the same canonical COM encoding.
pub fn to_string<T: ComSerialize + ?Sized>(formats: &Formats, value: &T) -> Result<String, Error> {
    String::from_utf8(to_vec(formats, value)?).map_err(|_| Error::new(neocogi_com_sdk::NC_E_INVALID_ARG, "JSON output is not UTF-8"))
}
