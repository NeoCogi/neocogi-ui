# COM JSON documents

`neocogi_ui::json` accepts `&neocogi_ui::serialization::Formats` from the
application composition. Native `dynamic` builds obtain it through
`services::serialization(runtime)` from `neocogi-com-serialization-dylib`.
Monolithic applications register the static provider before acquiring the same
capabilities. UI/contracts contain no codec implementation or fallback. Its helpers call `serialization::Format::{serialize,deserialize}`
using `ComSerialize` and `ComDeserialize`. The SDK provider owns syntax, traversal,
resource limits and diagnostics. UI contains no JSON parser, writer or Serde bridge.

| Concrete value | JSON representation |
| --- | --- |
| Record | Object with declared field names |
| Sequence, tuple, fixed array | Array |
| Absent option | `null` |
| Present option | `{"$some": value}` |
| Enum case | `{"$case": "Name"}` with optional `"$value"` |
| Typed map | `{"$map": [[key, value], ...]}` |
| Generated numerical enum/flags | Declared integer representation |

Case and field spellings follow their Rust/IDL declarations. Named records with
an explicit `Default` policy retain defaults for genuinely missing fields.
Unknown/unconsumed fields, duplicate object/map keys, malformed UTF-8, trailing
input and non-finite numbers reject. Successful writes use the provider's compact
canonical JSON; source files may contain ordinary JSON whitespace.

The UI helpers admit 16 MiB, 65,536 immediate collection entries, 1,000,000
logical values and 128 logical levels by default. The SDK also applies its
independent finite syntax limits. Document, theme and catalog APIs select their
own byte ceilings and perform semantic validation. Writers bound each append
and publish only a complete successful document; JSON output is not an
allocation-free measurement pass.

Errors are owned `neocogi_com::serialization::Error` values with the original
status, message, field/index path and available source coordinates. No Rust
error or parser object crosses a plugin boundary.

`json::catalog::{encode,decode}` validates descriptor revision 14 and its
64 KiB complete-byte limit before catalog publication. Generated contract values
remain in `neocogi-ui-contracts`. Opaque plugin settings and saved UI components
use the SDK's separate NCB-v1 codec.

See the [upstream serialization contract](https://github.com/NeoCogi/neocogi-com/blob/519cd2dc084a5e042b4d1b9d5b2669af5fa49dc1/docs/contracts/SERIALIZATION_FORMATS.md)
for the provider protocol, supported values and exact limit/diagnostic semantics.
