//! Native, bounded S-expression text with Serde support.
//!
//! Lists are `(1 "two")`, records `(record (field value))`, maps `(map (key value))`,
//! and enums `(enum Variant payload)`. `unit`, `nil`, and `(some value)` distinguish unit,
//! absence, and presence. Booleans are `#t`/`#f`; characters use `(char "λ")` and byte
//! strings `(bytes "00ff")`. Semicolon comments extend to the end of the line.
//!
//! ```
//! use serde::{Deserialize, Serialize};
//! #[derive(Debug, PartialEq, Serialize, Deserialize)]
//! struct Label { text: String, enabled: bool }
//! let label: Label = neocogi_ui::sexp::from_str(
//!     r#"(record (text "Hello") (enabled #t))"#,
//! )?;
//! let source = neocogi_ui::sexp::to_string_pretty(&label)?;
//! assert_eq!(neocogi_ui::sexp::from_str::<Label>(&source)?, label);
//! # Ok::<(), neocogi_ui::sexp::Error>(())
//! ```
//!
//! Syntax is independent of UI validation and live object ownership. No JSON translation,
//! evaluator, symbol interning, reflective registry, or runtime capability encoding is involved.
//! Typed Serde reads dispatch directly to their corresponding syntax kinds; named records use
//! associations rather than positional lists. Self-describing reads remain available to Serde's
//! tagged and untagged buffering. Decoding borrows one temporary syntax tree, while returned
//! borrows refer only to the caller's unescaped source text.
use serde::{Deserialize, Serialize};
use std::fmt;

/// Validated S-expression transport for plugin design descriptors.
pub mod catalog;

mod de;
mod parse;
mod ser;

/// Limits applied independently to each complete parse or serialization.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Maximum source or encoded UTF-8 bytes, including comments and formatting.
    pub max_bytes: usize,
    /// Maximum expression depth; a scalar root occupies one level.
    pub max_depth: usize,
    /// Maximum expression nodes, including map keys and enum payloads.
    pub max_nodes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bytes: 16 * 1024 * 1024,
            max_depth: 256,
            max_nodes: 1_000_000,
        }
    }
}

/// Canonical whitespace selected for encoding and exact byte accounting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    /// Separate values with spaces only.
    Compact,
    /// Put record fields and map entries on indented lines; scalar lists remain compact.
    Pretty,
}

/// Start of a source expression; offsets and columns count UTF-8 bytes, starting at zero and one.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Location {
    /// Zero-based byte offset from the beginning of the source.
    pub offset: usize,
    /// One-based source line.
    pub line: usize,
    /// One-based byte column within the source line.
    pub column: usize,
}

/// A syntax, type, admission, or allocation error; failed encodes return no partial document.
/// The diagnostic is boxed so every generated Serde result carries only one error pointer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Error {
    /// Owned only on failure; successful decoding never allocates diagnostic storage.
    detail: Box<Diagnostic>,
}

/// Failure details kept outside the result values carried through typed visitors.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Diagnostic {
    /// Explanation independent of where the failure was observed.
    message: String,
    /// Source position, absent for serialization and custom errors not yet attached to a value.
    location: Option<Location>,
}
impl Error {
    /// Creates an unlocated diagnostic at an internal or Serde boundary.
    fn new(message: impl Into<String>) -> Self {
        Self {
            detail: Box::new(Diagnostic { message: message.into(), location: None }),
        }
    }
    /// Retains the innermost available position when propagating through enclosing values.
    fn at(mut self, location: Location) -> Self {
        if self.detail.location.is_none() {
            self.detail.location = Some(location);
        }
        self
    }
    /// Borrows the explanation without formatted location text.
    pub fn message(&self) -> &str {
        &self.detail.message
    }
    /// Returns the offending expression's start when parsing or decoding supplied a location.
    pub fn location(&self) -> Option<Location> {
        self.detail.location
    }
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.detail.message)?;
        if let Some(location) = self.detail.location {
            write!(f, " at line {}, column {} (byte {})", location.line, location.column, location.offset)?;
        }
        Ok(())
    }
}
impl std::error::Error for Error {}
impl serde::ser::Error for Error {
    fn custom<T: fmt::Display>(message: T) -> Self {
        Self::new(message.to_string())
    }
}
impl serde::de::Error for Error {
    fn custom<T: fmt::Display>(message: T) -> Self {
        Self::new(message.to_string())
    }
}

/// Decodes one complete expression with default limits, rejecting trailing input.
pub fn from_str<'de, T: Deserialize<'de>>(source: &'de str) -> Result<T, Error> {
    from_slice(source.as_bytes())
}
/// Decodes UTF-8 text; unescaped strings can borrow directly from the caller's source.
pub fn from_slice<'de, T: Deserialize<'de>>(source: &'de [u8]) -> Result<T, Error> {
    from_slice_with_limits(source, Limits::default())
}
/// Decodes with explicit budgets before parsing or allocating the syntax tree.
/// The tree is borrowed during decoding and dropped once here; returned values own escaped text.
pub fn from_slice_with_limits<'de, T: Deserialize<'de>>(source: &'de [u8], limits: Limits) -> Result<T, Error> {
    let syntax = parse::parse(source, limits)?;
    T::deserialize(&syntax)
}
/// Encodes compact text under the default limits.
pub fn to_vec<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, Error> {
    to_vec_with_limits(value, Limits::default(), Format::Compact)
}
/// Encodes readable text under the default limits.
pub fn to_vec_pretty<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>, Error> {
    to_vec_with_limits(value, Limits::default(), Format::Pretty)
}
/// Encodes compact UTF-8 text under the default limits.
pub fn to_string<T: Serialize + ?Sized>(value: &T) -> Result<String, Error> {
    Ok(String::from_utf8(to_vec(value)?).expect("the S-expression writer emits UTF-8"))
}
/// Encodes readable UTF-8 text under the default limits.
pub fn to_string_pretty<T: Serialize + ?Sized>(value: &T) -> Result<String, Error> {
    Ok(String::from_utf8(to_vec_pretty(value)?).expect("the S-expression writer emits UTF-8"))
}
/// Counts exactly the selected encoding without materializing the output buffer.
/// User-provided Serde implementations remain responsible for their own allocations and termination.
pub fn encoded_len<T: Serialize + ?Sized>(value: &T, limits: Limits, format: Format) -> Result<usize, Error> {
    ser::encode(value, limits, format, None)
}
/// Counts before allocating, then checks the budget before every append. No truncated output escapes.
pub fn to_vec_with_limits<T: Serialize + ?Sized>(value: &T, limits: Limits, format: Format) -> Result<Vec<u8>, Error> {
    let length = encoded_len(value, limits, format)?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(length)
        .map_err(|_| Error::new("S-expression output allocation failed"))?;
    ser::encode(value, limits, format, Some(&mut bytes))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests;
