//! Actual generated modules and sample metadata are compiled as ordinary Rust.
extern crate self as neocogi_ui_samples;
extern crate alloc;
#[path = "../package-inputs/sample/abi/mod.rs"]
pub mod abi;
use neocogi_ui::UiEventSource;
use neocogi_ui::document::Document;

#[rustfmt::skip]
#[allow(dead_code)]
#[path = "fixtures/full_bindings.rs"]
mod full;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "fixtures/empty_bindings.rs"]
mod empty;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "fixtures/custom_bindings.rs"]
mod custom;

/// Refresh fixtures only when explicitly requested; normal runs compare the
/// freshly generated source with the source compiled into this test binary.
fn fixture(actual: String, filename: &str, compiled: &str) {
    if std::env::var_os("NC_UPDATE_BINDINGS_FIXTURES").is_some() {
        std::fs::write(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/document/fixtures").join(filename),
            actual,
        )
        .unwrap();
    } else {
        assert_eq!(actual, compiled);
    }
}

/// Exact fixture equality keeps the compiled artifact synchronized with the generator's output.
#[test]
fn generated_bindings_compile_for_every_public_contract_and_escaped_name() {
    let document = Document::from_json(&crate::test_formats(), include_bytes!("fixtures/bindings.ui.json")).unwrap();
    fixture(
        document.rust_bindings(&crate::test_formats()).unwrap(),
        "full_bindings.rs",
        include_str!("fixtures/full_bindings.rs"),
    );
}

/// Empty documents still produce valid optional fields and a callable binding function.
#[test]
fn empty_public_contract_generates_a_valid_module() {
    let document = Document::from_json(&crate::test_formats(), include_bytes!("fixtures/empty.ui.json")).unwrap();
    fixture(
        document.rust_bindings(&crate::test_formats()).unwrap(),
        "empty_bindings.rs",
        include_str!("fixtures/empty_bindings.rs"),
    );
}

/// Generated custom fields and catalog event metadata use the actual COM interface.
#[test]
fn custom_widget_contract_generates_checked_field_and_direct_event_binding() {
    use neocogi_com_sdk::{NcStatus, NC_E_INVALID_ARG};
    use neocogi_ui::{IWidgetAbi, Ui, OwnedWidget};
    use neocogi_ui::document::{Child, CustomWidgetFactory, CustomWidgetRegistry, Edge, Node, Track, WidgetSpec};
    use std::rc::Rc;

    /// Test provider names the IDL-generated COM description, not a duplicate event schema.
    struct CounterFactory {
        /// Designer-visible constructor defaults.
        defaults: Vec<u8>,
    }
    impl CustomWidgetFactory for CounterFactory {
        /// Copies the generated projection and typed constructor defaults.
        fn manifest(&self) -> Result<neocogi_ui::document::design::DesignWidgetManifest, String> {
            neocogi_ui::document::design::DesignWidgetManifest::from_source(
                "example.button",
                self.defaults.clone(),
                &neocogi_ui_samples::abi::CounterAbi::EVENT_SOURCE,
            )
        }
        /// Binding generation never constructs a live widget.
        fn create(&self, _: &Ui, _: &[u8], _: Option<neocogi_com_sdk::ComPtr<neocogi_ui::events::IEventReceiverAbi>>) -> Result<OwnedWidget<IWidgetAbi>, NcStatus> {
            Err(NC_E_INVALID_ARG)
        }
    }
    let mut registry = CustomWidgetRegistry::new();
    registry
        .register(Rc::new(CounterFactory {
            defaults: neocogi_ui::document::design::encode_settings(&crate::test_formats(), "Custom").unwrap(),
        }))
        .unwrap();
    let mut document = Document::new("custom");
    document.root.children.push(Child {
        edge: Edge::Linear { main: Track::Content, cross: None },
        node: Node::new("extension", registry.default_spec("example.button").unwrap()),
    });
    fixture(
        document.rust_bindings_with(&crate::test_formats(), &registry).unwrap(),
        "custom_bindings.rs",
        include_str!("fixtures/custom_bindings.rs"),
    );
    assert_eq!(
        Document::from_json(&crate::test_formats(), &document.to_json(&crate::test_formats()).unwrap()).unwrap(),
        document
    );
    assert_eq!(
        Document::from_binary(&crate::test_formats(), &document.to_binary(&crate::test_formats()).unwrap()).unwrap(),
        document
    );
    let events: Vec<_> = neocogi_ui_samples::abi::CounterAbi::EVENT_SOURCE
        .events
        .iter()
        .map(|event| neocogi_ui::document::design::DesignEvent::from_idl(event).unwrap())
        .collect();
    assert_eq!(
        events.iter().map(|event| event.qualified_name.as_str()).collect::<Vec<_>>(),
        ["neocogi.ui.core.IActivatedEvent", "neocogi.demo.ICounterChangedEvent"]
    );
    assert_eq!(events[1].fields[0].name, "value");
    assert_eq!(events[1].fields[0].ty, neocogi_ui::document::design::DesignValueType::Scalar("u32".into()));
    assert!(document.rust_bindings(&crate::test_formats()).unwrap_err().contains("not registered"));
    let WidgetSpec::Custom { settings, .. } = &mut document.root.children.last_mut().unwrap().node.widget else {
        unreachable!()
    };
    settings.resize(neocogi_ui::document::design::MAX_SETTINGS_BYTES + 1, 0);
    assert!(
        registry
            .validate_document(&crate::test_formats(), &document)
            .unwrap_err()
            .contains("byte limit")
    );
}

/// Registry registration rejects an advertised getter missing from its value graph.
#[test]
fn custom_factory_cannot_omit_its_event_getter_value_graph() {
    use neocogi_com_sdk::{NcStatus, NC_E_INVALID_ARG, idl_metadata::InterfaceMetadata};
    use neocogi_ui::{IWidgetAbi, Ui, OwnedWidget};
    use neocogi_ui::document::{CustomWidgetFactory, CustomWidgetRegistry};
    use std::rc::Rc;

    /// Fabricated metadata omits reachable value definitions for the declared event getters.
    static HIDDEN_EVENT: InterfaceMetadata = InterfaceMetadata {
        rust_abi: "neocogi_ui_samples::abi::ICounterChangedEventAbi",
        methods: &[neocogi_com_sdk::idl_metadata::MethodMetadata {
            name: "value",
            receiver: neocogi_com_sdk::NcAbiReceiver::Shared,
            parameters: &[],
            returns: neocogi_com_sdk::idl_metadata::MethodType::Value(neocogi_com_sdk::idl_metadata::ValueType::Named("example.Missing")),
        }],
        values: &[],
        ..neocogi_ui_samples::abi::ICounterChangedEventAbi::IDL_INTERFACE
    };
    /// UI publication requires values reachable only through event getters as well.
    static HIDDEN: neocogi_ui::EventSourceMetadata = neocogi_ui::EventSourceMetadata {
        interface: &neocogi_ui_samples::abi::CounterAbi::IDL_INTERFACE,
        events: &[&HIDDEN_EVENT],
    };
    /// A provider whose advertised source metadata disagrees with the COM descriptor.
    struct HiddenFactory;
    impl CustomWidgetFactory for HiddenFactory {
        /// The deliberately inconsistent metadata fails during static conversion.
        fn manifest(&self) -> Result<neocogi_ui::document::design::DesignWidgetManifest, String> {
            neocogi_ui::document::design::DesignWidgetManifest::from_source("hidden.counter", vec![], &HIDDEN)
        }
        /// Registration rejects this provider before construction is possible.
        fn create(&self, _: &Ui, _: &[u8], _: Option<neocogi_com_sdk::ComPtr<neocogi_ui::events::IEventReceiverAbi>>) -> Result<OwnedWidget<IWidgetAbi>, NcStatus> {
            Err(NC_E_INVALID_ARG)
        }
    }
    assert!(
        CustomWidgetRegistry::new()
            .register(Rc::new(HiddenFactory))
            .unwrap_err()
            .contains("Missing value definition")
    );
}

#[rustfmt::skip]
#[allow(dead_code)]
#[path = "fixtures/shared_bindings.rs"]
mod shared;
#[rustfmt::skip]
#[allow(dead_code)]
#[path = "fixtures/eventless_bindings.rs"]
mod eventless;

/// Two buttons share one concrete receiver implementation; no widget needs a mapper.
#[test]
fn form_fields_need_no_queue_or_handler_generation() {
    let document = Document::from_json(&crate::test_formats(), include_bytes!("fixtures/shared.ui.json")).unwrap();
    let source = document.rust_bindings(&crate::test_formats()).unwrap();
    assert!(!source.contains("FormQueue"));
    assert!(!source.contains("impl neocogi_ui::events::IEventReceiver"));
    assert!(!source.contains("bindings.insert::<"));
    assert!(source.contains("widget_first_1"));
    assert!(source.contains("widget_second_2"));
    fixture(source, "shared_bindings.rs", include_str!("fixtures/shared_bindings.rs"));
}

/// A form with no emitting widgets needs neither a dummy queue nor mapper allocation.
#[test]
fn eventless_form_compiles_without_a_queue_object() {
    let mut document = Document::new("eventless");
    document.root = neocogi_ui::document::Node::new(
        "label",
        neocogi_ui::document::WidgetSpec::TextBlock {
            text: "read only".into(),
            wrapping: neocogi_ui::document::Wrapping::None,
        },
    );
    document.outputs.clear();
    let source = document.rust_bindings(&crate::test_formats()).unwrap();
    assert!(!source.contains("struct FormQueue"));
    fixture(source, "eventless_bindings.rs", include_str!("fixtures/eventless_bindings.rs"));
}

#[rustfmt::skip]
#[allow(dead_code)]
#[path = "fixtures/alias_bindings.rs"]
mod alias;

/// Optional fields accept Rust reexports; event revisions are checked on actual event queries.
#[test]
fn form_fields_allow_rust_aliases_and_independent_event_revisions() {
    use neocogi_ui::document::{CustomWidgetFactory, CustomWidgetRegistry, Node, WidgetSpec};
    use neocogi_ui::document::design::DesignWidgetManifest;
    use std::rc::Rc;

    /// Pure metadata fixture; no widget is constructed during source generation.
    struct Catalog(DesignWidgetManifest);
    impl CustomWidgetFactory for Catalog {
        /// Returns one checked descriptor with alternate public reexport paths.
        fn manifest(&self) -> Result<DesignWidgetManifest, String> {
            Ok(self.0.clone())
        }
        /// Construction is deliberately unavailable in this generator-only test.
        fn create(
            &self,
            _: &neocogi_ui::Ui,
            _: &[u8],
            _: Option<neocogi_com_sdk::ComPtr<neocogi_ui::events::IEventReceiverAbi>>,
        ) -> Result<neocogi_ui::OwnedWidget<neocogi_ui::IWidgetAbi>, neocogi_com_sdk::NcStatus> {
            Err(neocogi_com_sdk::NC_E_INVALID_ARG)
        }
    }
    let mut metadata = DesignWidgetManifest::from_source("alias.button", vec![], &neocogi_ui::ButtonAbi::EVENT_SOURCE).unwrap();
    metadata.interface.rust_abi = "neocogi_ui_contracts::abi::nodes::ButtonAbi".into();
    for value in &mut metadata.interface.values {
        value.rust_type = value.rust_type.replace("neocogi_ui::abi::nodes::", "neocogi_ui_contracts::abi::nodes::");
    }
    let mut registry = CustomWidgetRegistry::new();
    registry.register(Rc::new(Catalog(metadata.clone()))).unwrap();
    let mut document = Document::from_json(&crate::test_formats(), include_bytes!("fixtures/shared.ui.json")).unwrap();
    document.root.children[1].node = Node::new(
        "alias",
        WidgetSpec::Custom {
            kind: "alias.button".into(),
            settings: vec![],
        },
    );
    let source = document.rust_bindings_with(&crate::test_formats(), &registry).unwrap();
    assert!(!source.contains("impl neocogi_ui::events::IEventReceiver"));
    fixture(source, "alias_bindings.rs", include_str!("fixtures/alias_bindings.rs"));

    // Event revisions negotiate against actual event objects when queried, not
    // against the widget constructor's common receiver.
    metadata.interface.events[0].signature[0] ^= 1;
    let mut alternate = CustomWidgetRegistry::new();
    alternate.register(Rc::new(Catalog(metadata))).unwrap();
}

// This final integration-test executable owns one embedded runtime.
extern crate neocogi_com_host as _;

/// Explicit static provider owned only by this test executable.
fn test_formats() -> neocogi_ui_contracts::serialization::Formats {
    neocogi_ui_contracts::serialization::Formats::new(neocogi_com_serialization::factory().as_com_ref()).unwrap()
}
