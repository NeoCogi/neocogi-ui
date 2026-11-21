//! Independently compiled DLL proving Cargo compositions share one runtime authority.
extern crate self as nc_cargo_runtime_probe;
#[path = "../interface.rs"]
pub mod interface;
use interface::{IRegistryProbe, IRegistryProbeAbi};
use neocogi_com_sdk::{ComPtr, NcStatus, RuntimeHandle, com_object};

#[com_object(interface::IRegistryProbe)]
/// Probe retains access supplied by its acquiring host, never an implementation.
struct Probe {
    /// Every observation and nested registration dispatches into that host.
    runtime: RuntimeHandle,
}

impl IRegistryProbe for Probe {
    fn catalog_len(&self) -> Result<u32, NcStatus> {
        Ok(self.runtime.plugins()?.len() as u32)
    }
    fn publish_marker(&self) -> Result<(), NcStatus> {
        // SAFETY: marker metadata is static in this DLL, which the runtime pinned
        // when it registered the probe before the host could acquire this object.
        unsafe { self.runtime.register_plugin_descriptor(marker::plugin_descriptor()) }
    }
}

#[neocogi_com_sdk::plugin(name = "nc.tests.cargo.runtime-probe")]
/// Acquires an ordinary service, without an IDL factory construction role.
fn acquire(runtime: ::neocogi_com_sdk::RuntimeHandle) -> Result<ComPtr<IRegistryProbeAbi>, NcStatus> {
    Probe::from_value(Probe { runtime }).query()
}

/// Process-lived marker metadata using the probe's exact acquisition contract.
mod marker {
    /// Static descriptor is pinned together with this DLL's root registration.
    static DESCRIPTOR: neocogi_com_sdk::NcPluginDescriptor = neocogi_com_sdk::NcPluginDescriptor {
        plugin_id: neocogi_com_sdk::guid_from_qualified_name("nc.tests.cargo.marker"),
        qualified_name: neocogi_com_sdk::NcStaticUtf8::from_static("nc.tests.cargo.marker"),
        ..*super::plugin_descriptor()
    };
    /// Lends marker metadata without acquiring an object.
    pub(super) fn plugin_descriptor() -> &'static neocogi_com_sdk::NcPluginDescriptor {
        &DESCRIPTOR
    }
}
