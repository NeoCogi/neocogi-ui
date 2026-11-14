//! Bounded UI JSON documents through the published COM JSON provider.
//!
//! The SDK owns parsing, writing, typed traversal, limits and diagnostics. UI
//! values implement `ComSerialize`/`ComDeserialize`; this module selects their
//! format and the UI's maximum traversal depth. It contains no syntax codec.
use neocogi_com::{ComDeserialize, ComSerialize, serialization::Format};
pub use neocogi_com::serialization::{Error, Limits};

/// Validated plugin catalog documents with their independent byte policy.
pub mod catalog;

/// Maximum traversal policy shared by editable UI documents and theme recipes.
/// The provider also enforces its own finite JSON syntax depth and node budgets.
pub fn limits() -> Limits {
    Limits { depth: 128, ..Limits::default() }
}

/// Constructs an independent format factory without registering a host or plugin.
fn format(limits: Limits) -> Format {
    Format::new(neocogi_com_serialization::json::factory(), limits)
}

/// Reads a complete owned value and rejects trailing or unconsumed input.
pub fn from_slice<T: ComDeserialize>(bytes: &[u8]) -> Result<T, Error> {
    from_slice_with_limits(bytes, limits())
}

/// Reads one UTF-8 document using the same owning COM source as byte input.
pub fn from_str<T: ComDeserialize>(source: &str) -> Result<T, Error> {
    from_slice(source.as_bytes())
}

/// Applies the caller's byte, collection, value and depth bounds symmetrically.
pub fn from_slice_with_limits<T: ComDeserialize>(bytes: &[u8], limits: Limits) -> Result<T, Error> {
    format(limits).deserialize(bytes)
}

/// Emits the supplied COM provider's canonical compact JSON representation.
pub fn to_vec<T: ComSerialize + ?Sized>(value: &T) -> Result<Vec<u8>, Error> {
    to_vec_with_limits(value, limits())
}

/// Commits output only after the complete typed value satisfies all provider bounds.
pub fn to_vec_with_limits<T: ComSerialize + ?Sized>(value: &T, limits: Limits) -> Result<Vec<u8>, Error> {
    format(limits).serialize(value)
}

/// Returns caller-owned UTF-8 text from the same canonical COM encoding.
pub fn to_string<T: ComSerialize + ?Sized>(value: &T) -> Result<String, Error> {
    String::from_utf8(to_vec(value)?).map_err(|_| Error::new(neocogi_com::NC_E_INVALID_ARG, "JSON output is not UTF-8"))
}
