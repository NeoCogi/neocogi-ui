//! UI/GFX integration acceptance against the platform's public contracts and explicit diagnostics.
#[cfg(all(test, target_arch = "wasm32"))]
mod browser_input;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod native;

/// This test executable explicitly owns its process runtime.
#[cfg(test)]
fn host_runtime() -> neocogi_com_sdk::RuntimeHandle {
    neocogi_com_host::initialize_runtime()
}
