//! Independently compiled catalog with two kinds sharing the same interface and settings schema.
use neocogi_com_sdk::{ComBox, ComPtr, ComRef, NcCopyFromBufferOffset, NcOutputWriter, NcStatus, NcValueRef, NC_E_INVALID_ARG, NC_E_NOT_FOUND, NC_E_OUT_OF_RANGE};
use neocogi_ui::document::design::{DesignWidgetManifest, decode_settings, encode_settings};
use neocogi_ui_contracts::abi::core::{IWidgetAbi, IWidgetHostAbi};
use neocogi_ui_contracts::abi::document::{IDesignSettingsEditor, IDesignSettingsEditorAbi, IDesignSettingsEditorVtblFor, IDesignWidgetCatalog, IDesignWidgetCatalogAbi, IDesignWidgetCatalogVtblFor};
use neocogi_ui_contracts::serialization::Formats;
use neocogi_ui_contracts::{ButtonAbi, Ui, UiEventSource, UiFactoryAbi, WidgetFactory, events::EventBinding};

/// Reads the stable output once the complete, initialized target can fit it.
fn write_snapshot(mut output: NcOutputWriter<'_, u8>, bytes: &[u8]) -> Result<u32, NcStatus> {
    if output.offset() != 0 {
        return Err(NC_E_INVALID_ARG);
    }
    if output.capacity() >= bytes.len() {
        output.extend_from_slice(bytes)?;
    }
    u32::try_from(bytes.len()).map_err(|_| NC_E_OUT_OF_RANGE)
}

/// One ordinal in an immutable catalog.
struct Kind {
    /// Distinguishes products that have the same ABI and settings type.
    label: &'static str,
    /// Complete descriptor bytes frozen for this catalog lifetime.
    descriptor: Vec<u8>,
}

#[neocogi_com_sdk::com_object(interfaces(IDesignSettingsEditor), ownership = exclusive)]
/// Each editor snapshots the selected kind independently from the runtime widget.
struct Editor {
    /// Transfers the ordinary inspector widget exactly once.
    view: Option<ComBox<IWidgetAbi>>,
    /// Encoded provider-owned draft used to verify ordinal selection.
    snapshot: Vec<u8>,
}
impl IDesignSettingsEditor for Editor {
    fn take_view(&mut self) -> Result<ComBox<IWidgetAbi>, NcStatus> {
        self.view.take().ok_or(NC_E_NOT_FOUND)
    }

    fn settings(&self, output: NcOutputWriter<'_, u8>) -> Result<u32, NcStatus> {
        write_snapshot(output, &self.snapshot)
    }
}

#[neocogi_com_sdk::com_object(interfaces(IDesignWidgetCatalog))]
/// The two construction entry points use the same immutable kind table.
struct Catalog {
    /// Runtime-bound factory for genuine Button products.
    widgets: WidgetFactory,
    /// Selected provider for typed constructor and draft data.
    formats: Formats,
    /// Ordinal-to-kind mapping for this exact object.
    kinds: [Kind; 2],
}
impl Catalog {
    /// Resolves the same ordinal and private schema for constructor and inspector.
    fn draft(&self, index: u32, source: NcCopyFromBufferOffset<'_, u8>) -> Result<String, NcStatus> {
        let kind = self.kinds.get(index as usize).ok_or(NC_E_OUT_OF_RANGE)?;
        if source.offset() != 0 {
            return Err(NC_E_INVALID_ARG);
        }
        let settings: String = decode_settings(&self.formats, source.as_slice()).map_err(|_| NC_E_INVALID_ARG)?;
        Ok(format!("{} {settings}", kind.label))
    }
}
impl IDesignWidgetCatalog for Catalog {
    fn widget_count(&self) -> Result<u32, NcStatus> {
        Ok(self.kinds.len() as u32)
    }

    fn describe(&self, index: u32, output: NcOutputWriter<'_, u8>) -> Result<u32, NcStatus> {
        let kind = self.kinds.get(index as usize).ok_or(NC_E_OUT_OF_RANGE)?;
        write_snapshot(output, &kind.descriptor)
    }

    fn create_widget(
        &self,
        index: u32,
        _: ComRef<'_, IWidgetHostAbi>,
        settings: NcCopyFromBufferOffset<'_, u8>,
        events: NcValueRef<'_, EventBinding>,
    ) -> Result<ComBox<IWidgetAbi>, NcStatus> {
        let draft = self.draft(index, settings)?;
        let queue = events.to_owned()?.into_queue();
        self.widgets
            .button_with_queue(&draft, queue.as_ref().map(ComPtr::as_com_ref))?
            .into_interface()
            .query()
            .map_err(|(status, _)| status)
    }

    fn create_editor(
        &self,
        index: u32,
        _: ComRef<'_, UiFactoryAbi>,
        settings: NcCopyFromBufferOffset<'_, u8>,
    ) -> Result<ComBox<IDesignSettingsEditorAbi>, NcStatus> {
        let draft = self.draft(index, settings)?;
        let view = self.widgets.button_with_queue(&draft, None)?.into_interface().query().map_err(|(status, _)| status)?;
        let snapshot = encode_settings(&self.formats, &draft).map_err(|_| NC_E_INVALID_ARG)?;
        Editor::into_box(Editor { view: Some(view), snapshot }).query().map_err(|(status, _)| status)
    }
}

/// Constructs a frozen catalog. A revision override exercises older external descriptors.
pub fn catalog(
    ui: &Ui,
    formats: &Formats,
    kinds: [(&'static str, &'static str); 2],
    last_revision: u32,
) -> ComPtr<IDesignWidgetCatalogAbi> {
    let build_kind = |(kind, label), revision| {
        let settings = encode_settings(formats, "settings").unwrap();
        let mut manifest = DesignWidgetManifest::from_source(kind, settings, &ButtonAbi::EVENT_SOURCE).unwrap();
        manifest.version = revision;
        Kind { label, descriptor: neocogi_ui::json::to_vec(formats, &manifest).unwrap() }
    };
    Catalog::from_value(Catalog {
        widgets: ui.widgets().clone(),
        formats: formats.clone(),
        kinds: [
            build_kind(kinds[0], neocogi_ui::document::design::DESIGN_DESCRIPTOR_VERSION),
            build_kind(kinds[1], last_revision),
        ],
    })
    .query()
    .unwrap()
}
