//! COM reconstruction and explicit authored snapshots, independent from file transport.
use crate::document::{*, build::Construction};
use neocogi_ui_contracts::serialization::Formats;
use neocogi_com_sdk::serialization::Limits as BinaryLimits;
use neocogi_com_sdk::{ComPtr, IUnknown, NcStatus, NcGuid, NcBytes, INcBytesAbi, NcCopyFromBufferOffset, NC_E_INVALID_ARG, NC_E_NOT_FOUND, NC_E_OUT_OF_RANGE};
use neocogi_com_sdk::persistence::{ObjectRecord, IPersistable};
use neocogi_ui::{Ui, Widget, OwnedWidget, IWidgetAbi, IWindowAbi, ITextureAbi};
use std::collections::BTreeMap;
use neocogi_ui::Mountable;

/// Recipe identity describes the authored component schema, never a runtime instance.
pub const DOCUMENT_TYPE: NcGuid = neocogi_com_sdk::guid_from_qualified_name("neocogi.ui.authored-component");

/// Caller-supplied renderer-compatible image capabilities, indexed by portable logical keys.
#[derive(Clone, Default)]
pub struct Resources {
    /// Resources are retained while loading and by widgets that actually use them.
    pub(crate) images: BTreeMap<String, ComPtr<ITextureAbi>>,
}
impl Resources {
    /// Starts with no external images; fonts and icons come from the UI asset bundle.
    pub fn new() -> Self {
        Self::default()
    }
    /// Adds an image without silently replacing a previous key.
    pub fn insert_image(&mut self, key: impl Into<String>, image: ComPtr<ITextureAbi>) -> Result<(), NcStatus> {
        let key = key.into();
        if key.is_empty() || self.images.contains_key(&key) {
            return Err(NC_E_INVALID_ARG);
        }
        self.images.insert(key, image);
        Ok(())
    }
}
/// Binary limits permit a complete typed document inside one COM initialization record.
fn limits() -> neocogi_com_sdk::persistence::Limits {
    neocogi_com_sdk::persistence::Limits {
        binary: BinaryLimits {
            bytes: MAX_BYTES,
            elements: MAX_BYTES,
            // The COM NCB provider has a fixed 128-value scope stack.
            depth: 128,
            values: 1_000_000,
        },
        objects: 1,
        depth: 1,
    }
}
impl Document {
    /// Validates both bounded provider encodings and structural constraints.
    /// The owning COM writer may buffer output; no widget or resource is constructed.
    pub fn validate_binary(&self, formats: &Formats) -> Result<(), String> {
        self.validate_binary_with_text_reserve(formats, 0)
    }

    /// Reserves additional UTF-8 payload bytes without changing collection shape.
    /// The selected provider checks both the inner value and its byte-vector envelope.
    /// This uses bounded temporary buffers, including the reserved state bytes.
    pub fn validate_binary_with_text_reserve(&self, formats: &Formats, additional_bytes: usize) -> Result<(), String> {
        let record = self.binary_record(formats, additional_bytes)?;
        formats.validate_ncb(&record, limits().binary).map_err(|error| error.to_string())
    }

    /// Creates the single canonical persistence envelope after bounded inner encoding.
    fn binary_record(&self, formats: &Formats, additional_bytes: usize) -> Result<ObjectRecord, String> {
        self.admit_payload(
            limits()
                .binary
                .bytes
                .min(limits().binary.values)
                .checked_sub(additional_bytes)
                .ok_or("UI document exceeds the binary byte limit")?,
        )?;
        self.validate()?;
        let mut state = formats.ncb(limits().binary).serialize(self).map_err(|error| error.to_string())?;
        let reserved = state
            .len()
            .checked_add(additional_bytes)
            .filter(|size| *size <= limits().binary.bytes)
            .ok_or("UI document exceeds the binary byte limit")?;
        state.resize(reserved, 0);
        Ok(ObjectRecord {
            type_id: DOCUMENT_TYPE.to_uuid_bytes(),
            schema_version: VERSION,
            state,
            children: vec![],
        })
    }

    /// Saves one complete provider-checked envelope; failures publish no output.
    pub fn to_binary(&self, formats: &Formats) -> Result<Vec<u8>, String> {
        formats
            .ncb(limits().binary)
            .serialize(&self.binary_record(formats, 0)?)
            .map_err(|error| error.to_string())
    }
    /// Reads portable bytes independently of widget creation or renderer services.
    pub fn from_binary(formats: &Formats, bytes: &[u8]) -> Result<Self, String> {
        let record: ObjectRecord = formats.ncb(limits().binary).deserialize(bytes).map_err(|error| error.to_string())?;
        if record.type_id != DOCUMENT_TYPE.to_uuid_bytes() || record.schema_version != VERSION || !record.children.is_empty() {
            return Err("Unsupported UI component recipe or revision".into());
        }
        let document: Self = formats.ncb(limits().binary).deserialize(&record.state).map_err(|error| error.to_string())?;
        document.validate()?;
        Ok(document)
    }
}

/// Context-bound loader uses existing COM reconstruction and trusted widget factories.
pub struct Loader {
    /// Immutable construction capabilities; receivers belong to individual load attempts.
    services: Services,
    /// External image resources used by this loader's construction attempts.
    resources: Resources,
}
impl Loader {
    /// Binds construction services; application receivers are supplied separately to each construction attempt.
    /// The parent window is needed only for controls that own popups. Grid ceilings
    /// belong to this host policy, not the document; every compiled Grid uses them.
    pub fn new(
        formats: &Formats,
        ui: Ui,
        parent: Option<ComPtr<IWindowAbi>>,
        resources: Resources,
        grid_limits: neocogi_ui::GridLimits,
    ) -> Result<Self, NcStatus> {
        Self::new_with_custom(formats, ui, parent, resources, crate::document::CustomWidgetRegistry::new(), grid_limits)
    }
    /// Binds trusted custom COM factories alongside the ordinary built-in constructors.
    pub fn new_with_custom(
        formats: &Formats,
        ui: Ui,
        parent: Option<ComPtr<IWindowAbi>>,
        resources: Resources,
        custom: crate::document::CustomWidgetRegistry,
        grid_limits: neocogi_ui::GridLimits,
    ) -> Result<Self, NcStatus> {
        Ok(Self {
            services: Services::new(formats, ui, parent, custom, grid_limits)?,
            resources,
        })
    }
    /// Validates typed source and constructs directly, without a binary persistence round trip.
    pub fn compile(&self, document: &Document) -> Result<Component, String> {
        self.compile_with_events(document, EventBindings::new())
    }
    /// Checks binary saveability and custom payload budgets before cloning the
    /// recipe. Receiver validation then precedes construction of any widget.
    pub fn compile_with_events(&self, document: &Document, events: EventBindings) -> Result<Component, String> {
        self.services.compile_with_events(document, &self.resources, events)
    }
    /// Decodes external or embedded binary data before using the same typed construction routine.
    pub fn load(&self, bytes: &[u8]) -> Result<Component, NcStatus> {
        self.load_with_events(bytes, EventBindings::new())
    }
    /// Decodes persistence data separately from this attempt's live application receivers.
    pub fn load_with_events(&self, bytes: &[u8], events: EventBindings) -> Result<Component, NcStatus> {
        let document = Document::from_binary(&self.services.formats, bytes).map_err(|_| NC_E_INVALID_ARG)?;
        self.services
            .custom
            .validate_document(&self.services.formats, &document)
            .map_err(|_| NC_E_INVALID_ARG)?;
        self.services.construct(document, &self.resources, events)
    }
}

/// Compiled document recipe and typed lookups, independent of mounted widget lifetime.
/// Dropping this result destroys its unmounted root; weak lookups cannot retain it.
/// successful attachment transfers the root owner into the tree.
pub struct Component {
    /// Same format capabilities retained by the loaded recipe for later metadata changes.
    formats: Formats,
    /// Unmounted root is moved exactly once into its parent. The metadata index
    /// below contains observers only and never prolongs a mounted subtree.
    root_owner: Option<OwnedWidget<IWidgetAbi>>,
    /// Canonical owner retained for authored snapshots and optional capabilities.
    object: ComPtr<IUnknown>,
    /// Cached root/widget lookup projection avoids repeated discovery.
    interface: ComPtr<contracts::IUiComponentAbi>,
}
impl Component {
    /// Atomically replaces name/output aliases without reconstructing live state.
    /// Independently supplied components may decline this optional capability. Callers must
    /// prove resources/bindings are unchanged; this validates the exact authored constructor tree.
    pub fn replace_metadata(&mut self, document: &Document) -> Result<(), NcStatus> {
        let bytes = document.to_binary(&self.formats).map_err(|_| NC_E_INVALID_ARG)?;
        self.object
            .query::<contracts::IUiComponentMetadataAbi>()?
            .replace_metadata(NcCopyFromBufferOffset::new(0, &bytes))
    }
    /// Transfers the root into a window/container; repeated transfers fail.
    /// A rejected insertion returns it; the caller decides whether to retry or drop it.
    pub fn take_root(&mut self) -> Result<OwnedWidget<IWidgetAbi>, NcStatus> {
        self.root_owner.take().ok_or(neocogi_com_sdk::NC_E_CLOSED)
    }
    /// Observes the actual root without owning it. Use take_root to transfer it for mounting.
    pub fn root(&self) -> Result<Widget<IWidgetAbi>, NcStatus> {
        Ok(Widget::from_interface(self.interface.root()?))
    }
    /// Resolves an authored child and checks its requested concrete COM interface.
    pub fn widget<I: neocogi_com_sdk::ComInterface>(&self, name: &str) -> Result<Widget<I>, NcStatus> {
        let base = self.interface.widget(NcCopyFromBufferOffset::new(0, name.as_bytes()))?;
        Ok(Widget::from_interface(base.query()?))
    }
    /// Saves authored defaults; preview interaction and widget setters never rewrite them.
    pub fn save(&self, runtime: &neocogi_com_sdk::RuntimeHandle) -> Result<Vec<u8>, NcStatus> {
        neocogi_com_sdk::persistence::snapshot_with_limits(runtime, self.object.as_com_ref(), limits())
    }
}

impl Component {
    /// Restore the unmounted root on failure so a failed reload can be retried.
    fn try_mount<R>(
        &mut self,
        operation: impl FnOnce(neocogi_com_sdk::ComBox<IWidgetAbi>) -> Result<R, (NcStatus, neocogi_com_sdk::ComBox<IWidgetAbi>)>,
    ) -> Result<R, NcStatus> {
        let root = self.take_root()?.into_interface();
        match operation(root) {
            Ok(value) => Ok(value),
            Err((status, root)) => {
                self.root_owner = Some(OwnedWidget::from_interface(root));
                Err(status)
            }
        }
    }
}
impl Mountable for Component {
    /// Release the recipe on successful transfer; return the full component on failure.
    fn with_mount<R>(
        mut self,
        operation: impl FnOnce(neocogi_com_sdk::ComBox<IWidgetAbi>) -> Result<R, (NcStatus, neocogi_com_sdk::ComBox<IWidgetAbi>)>,
    ) -> Result<R, (NcStatus, Self)> {
        self.try_mount(operation).map_err(|status| (status, self))
    }
}
impl Mountable for &mut Component {
    /// Preserve recipe/lookups and restore the root before returning a rejected borrow.
    fn with_mount<R>(
        self,
        operation: impl FnOnce(neocogi_com_sdk::ComBox<IWidgetAbi>) -> Result<R, (NcStatus, neocogi_com_sdk::ComBox<IWidgetAbi>)>,
    ) -> Result<R, (NcStatus, Self)> {
        self.try_mount(operation).map_err(|status| (status, self))
    }
}

/// Authored recipe and typed lookup capabilities, with ordinary COM reference ownership.
/// This metadata only observes widgets. Component owns an unmounted root separately;
/// transfer into the tree makes recipe lifetime independent. Failed construction
/// or publication destroys the candidate owner even when observers were retained.
#[neocogi_com_sdk::com_object(interfaces(contracts::IUiComponent, contracts::IUiComponentMetadata, neocogi_com_sdk::persistence::IPersistable))]
struct Loaded {
    /// Persistence provider outlives the metadata and every save operation.
    formats: Formats,
    /// Exact authored values; intentionally independent of live interactive state.
    document: Document,
    /// Real tree root, attached only when the host commits the candidate.
    root: Widget<IWidgetAbi>,
    /// Authored widget keys cache weak projections for checked application queries.
    nodes: BTreeMap<String, crate::document::build::LoadedNode>,
}
impl contracts::IUiComponentMetadata for Loaded {
    /// Complete validation precedes the single source assignment and never edits the live tree.
    fn replace_metadata(&mut self, bytes: NcCopyFromBufferOffset<'_, u8>) -> Result<(), NcStatus> {
        if bytes.offset() != 0 {
            return Err(NC_E_INVALID_ARG);
        }
        self.root.node_interface()?.host()?.check_mutation()?;
        let document = Document::from_binary(&self.formats, bytes.as_slice()).map_err(|_| NC_E_INVALID_ARG)?;
        if document.version != self.document.version || !self.document.root.matches_recipe(&document.root) {
            return Err(NC_E_INVALID_ARG);
        }
        document
            .validate_output_eligibility(|key| {
                self.nodes
                    .get(key)
                    .map(|node| node.eventful)
                    .ok_or_else(|| format!("Missing constructed node {key}"))
            })
            .map_err(|_| NC_E_INVALID_ARG)?;
        self.document.name = document.name;
        self.document.outputs = document.outputs;
        Ok(())
    }
}
impl contracts::IUiComponent for Loaded {
    /// Shares the mountable widget identity without copying its state.
    fn root(&self) -> Result<neocogi_com_sdk::WeakComBox<IWidgetAbi>, NcStatus> {
        self.root.node_interface()
    }
    /// Resolves only widgets authored in this component; concrete type checks follow by QueryInterface.
    fn widget(&self, name: NcCopyFromBufferOffset<'_, u8>) -> Result<neocogi_com_sdk::WeakComBox<IWidgetAbi>, NcStatus> {
        if name.offset() != 0 {
            return Err(NC_E_INVALID_ARG);
        }
        let name = std::str::from_utf8(name.as_slice()).map_err(|_| NC_E_INVALID_ARG)?;
        self.nodes.get(name).ok_or(NC_E_NOT_FOUND)?.widget.node_interface()
    }
}
impl IPersistable for Loaded {
    /// Identifies the explicit authored-component factory.
    fn type_id(&self) -> Result<NcGuid, NcStatus> {
        Ok(DOCUMENT_TYPE)
    }
    /// Reject incompatible schema revisions rather than silently reinterpreting bytes.
    fn schema_version(&self) -> Result<u32, NcStatus> {
        Ok(VERSION)
    }
    /// Saves typed constructor data instead of transient widget memory.
    fn save_state(&self) -> Result<ComPtr<INcBytesAbi>, NcStatus> {
        Ok(NcBytes::from_vec(
            self.formats.ncb(limits().binary).serialize(&self.document).map_err(|_| NC_E_INVALID_ARG)?,
        ))
    }
    /// The complete private tree belongs to this component's typed initialization.
    fn child_count(&self) -> Result<u32, NcStatus> {
        Ok(0)
    }
    /// No separately published persistent child components are defined by this schema.
    fn child(&self, _: u32) -> Result<ComPtr<IUnknown>, NcStatus> {
        Err(NC_E_OUT_OF_RANGE)
    }
}

/// Stable construction authority shared by both public loading entry points and reload.
pub(super) struct Services {
    /// Explicit factories supplied at loader construction.
    formats: Formats,
    /// Runtime-bound widget construction authority.
    ui: Ui,
    /// Window owner for combo popups, absent for detached standalone forms.
    parent: Option<ComPtr<IWindowAbi>>,
    /// Trusted custom widget construction authority, separate from serialized document data.
    custom: crate::document::CustomWidgetRegistry,
    /// Immutable host policy shared by every built-in Grid in each candidate.
    grid_limits: neocogi_ui::GridLimits,
}
impl Services {
    /// Validates and retains the capabilities shared by every construction attempt.
    pub(super) fn new(
        formats: &Formats,
        ui: Ui,
        parent: Option<ComPtr<IWindowAbi>>,
        custom: CustomWidgetRegistry,
        grid_limits: neocogi_ui::GridLimits,
    ) -> Result<Self, NcStatus> {
        grid_limits.validate()?;
        Ok(Self { formats: formats.clone(), ui, parent, custom, grid_limits })
    }

    /// Returns the bound runtime capability that will own every retained child.
    pub(super) fn widget_host(&self) -> Result<ComPtr<neocogi_ui::IWidgetHostAbi>, NcStatus> {
        self.ui.widgets().host()
    }

    /// Checks typed saveability before copying and borrows the attempt's image map.
    pub(super) fn compile_with_events(&self, document: &Document, resources: &Resources, events: EventBindings) -> Result<Component, String> {
        self.custom.validate_document(&self.formats, document)?;
        self.construct(document.clone(), resources, events).map_err(|error| error.to_string())
    }

    /// Builds the checked widget tree with one cleanup guard until ownership transfers.
    fn construct(&self, document: Document, resources: &Resources, events: EventBindings) -> Result<Component, NcStatus> {
        events.validate(&document, &self.custom)?;
        let mut construction = Construction {
            ui: &self.ui,
            grid_limits: self.grid_limits,
            custom: &self.custom,
            parent: self.parent.as_ref(),
            resources,
            nodes: BTreeMap::new(),
            events,
        };
        let root = construction.build(&document.root)?;
        let object = Loaded::from_value(Loaded {
            formats: self.formats.clone(),
            document,
            root: root.handle(),
            nodes: construction.nodes,
        });
        Ok(Component {
            formats: self.formats.clone(),
            interface: object.query()?,
            object,
            root_owner: Some(root),
        })
    }
}

/// Validates binary persistence limits through the public document API.
#[cfg(all(test, feature = "test-support"))]
mod tests;
