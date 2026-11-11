# S-expression text

`neocogi_ui::sexp` owns parsing and writing. Serde supplies the typed mapping; the codec never
converts through JSON, evaluates symbols, or encodes live COM capabilities. Application models
and their semantic validation remain authoritative.

| Serde shape | Canonical text |
| --- | --- |
| bool | `#t`, `#f` |
| signed/unsigned integer | decimal, up to i128/u128 |
| float | decimal with a fraction/exponent; `+inf.0`, `-inf.0`, `+nan.0` |
| string | `"UTF-8 text"` |
| char | `(char "λ")` |
| unit / unit struct | `unit` |
| absent option | `nil` |
| present option | `(some value)` |
| sequence, tuple, tuple struct | `(value ...)` |
| struct | `(record (field value) ...)` |
| map with arbitrary typed keys | `(map (key value) ...)` |
| unit enum variant | `(enum Variant)` |
| newtype enum variant | `(enum Variant value)` |
| tuple enum variant | `(enum Variant (value ...))` |
| struct enum variant | `(enum Variant (record (field value) ...))` |
| newtype struct | its inner value |
| byte-oriented Serde buffer | `(bytes "00ff")` |

Record field and enum names may be bare or quoted. Ordinary strings are always quoted by the
writer; bare symbols decode as text and are never evaluated. Lists do not infer associations.
`()` is an empty list, distinct from both `unit` and `nil`. Record field names must be unique.
Domain map visitors can impose stronger key rules, including rejecting duplicate role names.
Serde's internally tagged, adjacently tagged, untagged, renamed, and flattened forms use the
same native data model; no Rust type names or process-local pointers enter the source.

ASCII whitespace separates tokens. `;` starts a comment through the end of its line. Strings
escape `\"`, `\\`, `\n`, `\r`, `\t`, `\0`, and `\u{hex}` (one to six hex digits naming one Unicode
scalar). Literal ASCII control bytes, surrogate escapes, malformed numbers, unmatched delimiters,
incorrect tagged-form arity, invalid UTF-8, and trailing expressions are errors. Nonfinite
floating values require the explicit spellings above; a decimal exponent overflow is rejected.
Application-specific finite/range constraints apply after decoding.

`from_str` and `from_slice` decode exactly one complete value. Unescaped strings may borrow the
caller's input; decoded escapes and hexadecimal bytes require owned storage. Errors include
one-based line and byte column and a zero-based byte offset when source is available.
`to_vec`, `to_string` and their `_pretty` variants emit compact or readable canonical text.
Pretty mode indents record fields and map entries while keeping scalar lists compact.

`Limits` defaults to 16 MiB, 256 expression levels and 1,000,000 syntax nodes. Every parser node is
admitted before recursion; input size is checked before UTF-8 parsing or syntax allocation.
Map keys and enum payloads count as expressions; structural field/variant names do not.
`encoded_len` counts the actual selected formatting and escaping without storing output.
`to_vec_with_limits` counts before allocating, then checks every append and allocation against
the same byte ceiling. Display text is escaped as it streams rather than first materialized.
Failed calls expose no partial document. Custom Serde implementations remain responsible for
their own allocation behavior and termination. Hash-map iteration order is the producer's policy;
use ordered maps for deterministic source.

## Plugin catalogs

`sexp::catalog::encode` and `decode` are the validated text boundary for
`neocogi_ui_contracts::design::DesignWidgetManifest` revision 13. They enforce the existing 64 KiB
complete descriptor ceiling and call the contracts-owned graph, identity, Rust-path and settings
validator in both directions. Metadata types stay in contracts, which never depends on UI.
Plugin providers can link the UI crate without runtime features to use this codec. Catalog
length-query/copy and replace-on-success registry publication remain unchanged. Old JSON payloads
are rejected; opaque plugin-owned settings remain their separately versioned NCB bytes.
