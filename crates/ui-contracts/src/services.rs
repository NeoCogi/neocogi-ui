//! Typed activation of the consolidated UI library's independently owned services.
use crate::abi::{core::UiPluginFactoryAbi, nodes::NodesPluginFactoryAbi, library::UiLibraryFactoryAbi};
use crate::{gfx::abi::GfxPluginFactoryAbi, appearance::skin::SkinPluginFactoryAbi};
use neocogi_com_sdk::{ComPtr, NcGuid, NcStatus, RuntimeHandle, guid_from_qualified_name};

/// Sole implementation identity for linked and dynamically loaded UI libraries.
pub const LIBRARY_PLUGIN_ID: NcGuid = guid_from_qualified_name("neocogi.ui");

/// Acquires both formats from the serialization provider registered by this host.
/// Missing providers are errors; this helper never loads or registers a fallback.
pub fn serialization(runtime: RuntimeHandle) -> Result<crate::serialization::Formats, NcStatus> {
    let provider = runtime.acquire_plugin_root::<neocogi_com_sdk::serialization::ISerializationPluginAbi>(guid_from_qualified_name("nc.serialization"))?;
    crate::serialization::Formats::new(provider.as_com_ref())
}

/// Acquires the canonical root; registration remains the final application's responsibility.
pub fn library(runtime: RuntimeHandle) -> Result<ComPtr<UiLibraryFactoryAbi>, NcStatus> {
    runtime.acquire_plugin_root(LIBRARY_PLUGIN_ID)
}
/// Acquires a retained-runtime factory, or NC_E_NOT_FOUND when UI implementation is disabled.
pub fn ui(runtime: RuntimeHandle) -> Result<ComPtr<UiPluginFactoryAbi>, NcStatus> {
    library(runtime)?.ui()
}
/// Acquires a built-in-node factory, or NC_E_NOT_FOUND when UI implementation is disabled.
pub fn nodes(runtime: RuntimeHandle) -> Result<ComPtr<NodesPluginFactoryAbi>, NcStatus> {
    library(runtime)?.nodes()
}
/// Acquires a graphics factory, or NC_E_NOT_FOUND when graphics implementation is disabled.
pub fn gfx(runtime: RuntimeHandle) -> Result<ComPtr<GfxPluginFactoryAbi>, NcStatus> {
    library(runtime)?.gfx()
}
/// Acquires an appearance factory, or NC_E_NOT_FOUND when appearance implementation is disabled.
pub fn skin(runtime: RuntimeHandle) -> Result<ComPtr<SkinPluginFactoryAbi>, NcStatus> {
    library(runtime)?.skin()
}
