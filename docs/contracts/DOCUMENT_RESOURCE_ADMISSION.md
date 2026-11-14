# UI document resource admission

A typed UI document must be saveable under the existing binary persistence policy
before the loader clones it or constructs any widget. This applies equally to
built-in widgets, local custom factories and custom factories discovered through
COM. A failed candidate leaves the published component and its generation intact.
The caller still owns any input it allocated before calling these APIs.

## One binary policy in both directions

The binary codec retains symmetric accounting and NCB-v1 bytes. COM 0.3.0-alpha.1 uses
the builtin serialization protocol and a fixed 128-value scope stack. The document
policy now states that effective ceiling explicitly; authored ownership depth
remains 32. Both limits must pass independently.

| Budget | Current document policy | Meaning |
| --- | --- | --- |
| Encoded bytes | 16 MiB | Complete NCB encoding, including framing |
| Immediate elements | 16,777,216 | Entries in any one collection |
| Cumulative values | 1,000,000 | Every scalar/container visited in that encoding |
| Value depth | 128 | Values along a root-to-leaf serialization path |
| Persistent objects | 1 | One authored recipe, with no persistent child records |
| Authored nodes | 4,096 | Widget and container nodes including the root |
| Authored depth | 32 | Nodes along an ownership path including the root |

Binary limits apply independently to the inner typed document and the outer
`ObjectRecord`. The outer state is `Vec<u8>`: each byte is a collection element
and a value. It is not an implicit blob. For the current leaf record, 21 values
belong to the envelope itself, leaving at most 999,979 state bytes under the
million-value budget. Other inner limits must also pass. Thus the 16 MiB ceiling
is not a promise that a 16 MiB document can be saved.

These are per-document admission rules, not a limit on the application's total
number of forms or widgets. They do not cap renderer allocations, plugin-internal
state, image assets, live widget edits or the caller's already allocated storage.
Grid geometry continues to use its separate constructor-selected policy.

## Admission before copying

`Document::validate_binary(&formats)` checks borrowed raw payload and ownership
bounds, validates the authored tree, and asks the selected COM NCB provider to
encode both the typed document and its canonical `ObjectRecord` envelope.
`CustomWidgetRegistry::validate_document(&formats, document)` additionally checks
registered custom schemas. All admission completes before the loader clones the
recipe or calls a widget constructor. Rejected candidates preserve publication.

The raw check counts borrowed UTF-8 and opaque settings bytes without copying
fields or allocating proportional buffers. It is a conservative lower bound,
not a second wire-size formula: fields, framing, escaping and exact cumulative
budgets remain the provider's responsibility. Custom settings are checked against
their own ceiling during this traversal. Ownership depth and node counts bound
its recursion before structural indexes are built.

The owning provider API can buffer bounded temporary output during exact checks;
it does not expose the static codec's allocation-free measurement helper.
`validate_binary_with_text_reserve(&formats, additional_bytes)` reserves bounded
state bytes and submits the actual canonical envelope to that same provider.
No local parser, NCB writer or static measuring codec is linked into UI/contracts.

`Document::to_binary(&formats)` uses this same bounded inner and outer encoding.
Only a complete successful document is returned. Validation does not grant
permission to change data after admission or bypass subsequent provider checks.

`Document::validate()` remains structural validation, including the custom-settings
transport bound. It does not imply binary saveability or available factories.
`Document::from_json`/`to_json` preserve their separate source-format byte policy;
a structurally valid JSON source can exceed binary persistence capacity. Compilation,
binary export and the designer's accepted-edit path reject that source explicitly.

## JSON, catalog descriptions and constructor settings

`neocogi_ui::json` selects the supplied COM JSON format. The SDK owns syntax,
compact output, bounded document sessions and immutable diagnostics. Appends are
admitted against the selected byte ceiling; failed calls expose no partial
JSON document. JSON does not provide an allocation-free measurement pass.
NCB admission and live-object construction admission remain separate contracts.

| Representation | Limit and scope |
| --- | --- |
| Editable document JSON | 16 MiB per input/output document; output uses the SDK's compact formatting |
| Catalog description | 64 KiB compact JSON per widget-kind description |
| Custom constructor settings | 64 KiB NCB snapshot per widget, with COM value/element/depth budgets |

Metadata and settings have separate ceilings. A custom node's opaque settings
length is checked before cloning or any provider call. Static custom factories
follow the same size policy as COM-discovered factories. The host cannot interpret
a private plugin schema; the provider validates revision and semantics before
constructing the candidate widget.

`encode_settings` and `decode_settings` use the same NCB limits. The decoder checks
incoming size before parsing; providers apply it to direct COM calls as well as
loader requests. Editor snapshots and construction share one typed provider codec.
The constructor still checks the receiver independently. Settings are stored as
`Vec<u8>` collections inside the document, not as an exempt binary blob.

Counting includes field names, syntax, UTF-8, indentation and escaping. For example,
a Rust newline occupies one byte, but its JSON escape occupies two. Summing string
lengths or using compact size to admit pretty output is incorrect. Recursive authored
trees/type expressions are structurally validated before traversal through the COM provider.

## Designer state and portable resources

Authoring clients use the selected COM provider's bounded JSON writer.
Before accepting a revision they check binary saveability and compact JSON capacity.
Portable asset names can lengthen existing image-key strings, so both representations
reserve that potential growth before history/preview publication. Binary reservation
charges additional inner bytes and their outer state-vector values; JSON reservation
uses a conservative upper bound on extra escaped bytes.

`validate_binary_with_text_reserve` supports this one shape-preserving transformation:
existing string contents may grow by at most the supplied UTF-8 byte count. It does not
cover new fields, nodes, variants or collections. Such changes require validating the
new document. Reservation does not establish the semantic validity of future names
or custom-settings contents; the designer uses it only for portable image keys.
Overflow and impossible raw payload growth reject before copying input. Exact
inner/outer provider checks may allocate bounded temporary output.

Previously accepted oversized source is no longer accepted for construction or editor
publication merely because it fits JSON. The original binary limits are deliberately
retained. Existing published state remains usable after rejection; callers may correct
the draft and retry. Binary saveability is not a guarantee of available memory, assets,
compatible custom providers or successful rendering.

## History and acceptance

`cf01e4a0` established bounded document input. `c363630b` removed an unnecessary
binary round trip from typed preparation but left structural validation without
its former persistence admission. `5c4187fa` added COM property transport with a
post-encoding check. `81e71ccf`/`15159eae` addressed designer saveability locally,
leaving separate public entry points and counting implementations.

The correction retains direct typed construction and shared binary policies. It
moves admission ahead of copies, consolidates JSON accounting, and uses exact
serialization rather than reinstating serialize/decode round trips or exempting
byte vectors. No new crate, type erasure, mutable shared state, or wire format is
needed.

Regression coverage includes independent exact/one-short byte, value, element and
depth boundaries; real envelope decoding; allocation fault injection during binary
measurement/output; escaped and aggregate JSON; opaque settings byte budgets;
real COM catalog constructor call counts; measured rejected-export/compile allocations;
exact-boundary component saving; failed reload preservation; portable image-key growth;
and independent-plugin calls with malformed and oversized settings.

The plugin-editor revision replaces the historical property JSON transport with
opaque NCB snapshots. Earlier JSON-property tests cited in the history describe that retired
representation; current regressions exercise symmetric NCB settings budgets.
