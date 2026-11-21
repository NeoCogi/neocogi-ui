//! Compile and execute generated message delivery through real COM entry points.
#[path = "package-inputs/com_dependencies.rs"]
mod com_dependencies;

#[path = "support/event_support.rs"]
mod event_support;
use std::{fs, path::Path, process::Command};
use neocogi_idl::{parse_module};

/// Proves concrete numeric/string/object messages, decoding failures and ownership.
#[test]
fn concrete_messages_cross_com_and_acquire_consumer_ownership() {
    let source = r#"
        extern neocogi.ui.core; use neocogi.ui.core::{EventBinding, IEvent};
        interface ICancelledEvent: IEvent {}
        interface IAcceptedEvent: IEvent { fn token(&self) -> Result<ComPtr<IToken>>; }
        interface IToken { fn value(&self) -> Result<u32>; }
        struct NumberChanged { value: f32, checked: bool }
        struct TextChanged { text: String, cursor: u64 }
        struct TextEnvelope { changed: TextChanged }
        enum Completion { Accepted { token: ComPtr<IToken> }, Cancelled }
        enum Notice { Ready, Done }
        struct Batch { values: Vec<u32> }
        struct BoolBatch { flags: Vec<bool> }
        struct TextPair { left: String, right: String }
        struct Tree { enabled: bool, children: Vec<Tree> }
        struct Shapes { optional: Option<NumberChanged>, flags: [bool; 3] }
        struct NestedBatch { values: Vec<NumberChanged> }
        interface IValidate {
            fn tree(&mut self, value: &Tree) -> Result<()>;
            fn shapes(&mut self, value: &Shapes) -> Result<()>;
            fn batch(&mut self, value: &NestedBatch) -> Result<()>;
        }
        interface IProducerFactory { fn create(&self, events: &EventBinding) -> Result<ComPtr<IProducer>>; }
        interface IProducer { fn emit(&mut self) -> Result<()>; }
        interface IMessageInput { fn accept(&mut self, value: &Completion) -> Result<()>; }
        enum EditorEvent {
            /// Captured edit, before any completion from the same input.
            Changed(TextChanged),
            /// Captured completion through the same stream identity.
            Completed,
        }
        interface EditorFactory { fn create(&self, events: &EventBinding) -> Result<ComPtr<Editor>>; }
        interface Editor {
            fn emit(&mut self) -> Result<()>;
        }
        interface Editors { fn create(&self) -> Result<ComPtr<Editor>>; }
    "#;
    let consumer = parse_module(
        Path::new("example/consumer.ncidl"),
        r#"
        extern example.messages;
        use example.messages::Completion;
        interface IForward { fn accept(&mut self, value: &Completion) -> Result<()>; }
    "#,
    )
    .unwrap();
    let graph = event_support::resolve(vec![parse_module(Path::new("example/messages.ncidl"), source).unwrap(), consumer]).unwrap();
    let option = graph
        .module("example.messages")
        .unwrap()
        .source
        .declarations()
        .iter()
        .find(|declaration| {
            declaration
                .specialization
                .as_ref()
                .is_some_and(|instance| instance.template.segments.last().is_some_and(|name| name == "Option"))
        })
        .unwrap();
    let generated = generate_rust(&graph, "example.messages").unwrap() + &format!("\npub use {} as OptionalNumber;\n", option.name);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let project = tempfile::tempdir().unwrap();
    fs::create_dir(project.path().join("src")).unwrap();
    fs::write(
        project.path().join("Cargo.toml"),
        format!(
            "[package]\nname='message-proof'\nversion='0.0.0'\nedition='2024'\n[workspace]\n[dependencies]\n{0}neocogi-ui-contracts={{path={1:?}}}\n",
            com_dependencies::dependency("neocogi-com-sdk", &["std", "macros"]),
            root.join("crates/ui-contracts"),
        ),
    )
    .unwrap();
    // The imported-output module has no local message declaration. Compile it too,
    // so allocation imports and cross-crate receiver paths are checked by rustc.
    let consumer = generate_rust(&graph, "example.consumer").unwrap();
    fs::write(project.path().join("src/consumer.rs"), consumer).unwrap();
    // Compile the same imported output through a nested Rust location. This
    // checks concrete receiver ABI paths as well as ordinary authored imports.
    let mut paths = event_support::paths();
    paths.insert("neocogi.ui.core", "neocogi_ui_contracts::abi::core").unwrap();
    paths.insert("example.messages", "example_messages_contracts::relocated").unwrap();
    let relocated = neocogi_idl::generate::generate_rust_with_paths(&graph, "example.consumer", &paths).unwrap();
    fs::write(project.path().join("src/relocated_consumer.rs"), relocated).unwrap();

    fs::write(
        project.path().join("src/lib.rs"),
        // Compiler diagnostics are errors even when Cargo itself reports benign
        // registry-resolution notices in an extracted-package qualification.
        String::from("#![deny(warnings)]\n")
            + &generated
            + "\nextern crate self as example_messages_contracts;\npub mod consumer;\npub mod relocated { pub use super::*; }\npub mod relocated_consumer;\n"
            + include_str!("fixtures/messages.rs"),
    )
    .unwrap();
    let output = Command::new("cargo")
        .args(["test", "--offline", "--manifest-path"])
        .arg(project.path().join("Cargo.toml"))
        .env(
            "CARGO_TARGET_DIR",
            std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| root.join("target").into_os_string()),
        )
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Generated names are real declarations and cannot shadow authored contracts.
#[test]
fn removed_observer_syntax_is_rejected() {
    for invalid in [
        "#[observer] interface Empty {}",
        "#[observer] interface Many { first: TextChanged; second: TextChanged; }",
        "#[observer] #[threading(shared)] interface Shared { changed: TextChanged; }",
        "#[observer] interface Editor { changed: TextChanged; } interface EditorObserver {}",
        "interface EditorObserver {} #[observer] interface Editor { changed: TextChanged; }",
    ] {
        let source = format!("struct TextChanged {{ text: String }} {invalid}");
        assert!(parse_module(Path::new("example/observers.ncidl"), &source).is_err(), "{invalid}");
    }
}

/// Ownership-bearing messages cannot silently become copied fields or method values.
#[test]
fn owned_message_fields_do_not_weaken_plain_abi_rules() {
    for use_site in [
        "interface IWrong { fn take(&self, value: TextChanged) -> Result<()>; }",
        "interface IWrong { fn get(&self) -> Result<TextChanged>; }",
    ] {
        let source = format!("struct TextChanged {{ text: String }} {use_site}");
        let module = parse_module(Path::new("example/messages.ncidl"), &source).unwrap();
        assert!(event_support::resolve(vec![module]).is_err(), "{use_site}");
    }
}

/// Nested messages preserve finite inline layout; ordinary copied values still
/// reject them, and ownership cycles fail before Rust code generation.
#[test]
fn nested_message_layouts_reject_inline_cycles() {
    for source in [
        "struct Loop { value: Loop }",
        "struct First { next: Second } struct Second { next: First }",
    ] {
        let error = event_support::resolve(vec![parse_module(Path::new("example/messages.ncidl"), source).unwrap()])
            .unwrap_err()
            .to_string();
        assert!(error.contains("recursive copied-value layout"), "{error}");
    }
}

/// All ordinary aggregate fields participate in recursive conversion without annotations.
#[test]
fn nested_records_and_aggregate_sequences_resolve_uniformly() {
    let source = r#"
        struct Inner { checked: bool }
        struct Outer { nested: Inner, values: Vec<Inner>, option: Option<Inner> }
        struct Tree { children: Vec<Tree> }
        interface IUse { fn accept(&self, value: &Outer) -> Result<()>; }
    "#;
    let graph = event_support::resolve(vec![parse_module(Path::new("example/values.ncidl"), source).unwrap()]).unwrap();
    assert!(graph.values().definitions["example.values.Inner"].copied);
    assert!(!graph.values().definitions["example.values.Outer"].copied);
    let source = generate_rust(&graph, "example.values").unwrap();
    assert!(source.contains("unsafe impl ::neocogi_com_sdk::ComValue for Outer"));
    assert!(!source.contains("::neocogi_com_sdk::com_value("));
}

/// Inline option recursion is just as infinite as an ordinary recursive field.
#[test]
fn optional_cycles_and_removed_message_annotation_are_rejected() {
    let source = "struct StillInvalid { child: Option<StillInvalid> }";
    assert!(
        event_support::resolve(vec![parse_module(Path::new("example/values.ncidl"), source).unwrap()])
            .unwrap_err()
            .to_string()
            .contains("recursive copied-value layout")
    );
    assert!(parse_module(Path::new("example/values.ncidl"), "#[message] struct Gone { value: bool }").is_err());
}

/// Standalone fixtures consume the shipped common receiver from its owning crate.
fn generate_rust(graph: &neocogi_idl::ResolvedModules, module: &str) -> Result<String, neocogi_idl::GenerateError> {
    let mut paths = event_support::paths();
    if graph.module("neocogi.ui.core").is_some() {
        paths.insert("neocogi.ui.core", "neocogi_ui_contracts::abi::core").unwrap();
    }
    neocogi_idl::generate::generate_rust_with_paths(graph, module, &paths)
}
