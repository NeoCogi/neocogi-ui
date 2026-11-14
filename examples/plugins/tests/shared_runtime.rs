//! Cargo builds the probe independently and the host calls it only through the C ABI.
#![cfg(not(target_arch = "wasm32"))]
extern crate self as probe_bindings;
#[allow(dead_code, reason = "the host uses ABI clients; only the separate DLL implements this trait")]
#[path = "runtime-probe/interface.rs"]
mod interface;
use interface::IRegistryProbeAbi;
use neocogi_com::guid_from_qualified_name;

use neocogi_platform_contracts::build::layout as profile;
use std::path::Path;

/// Compiler staging emits only the adjacent probe filename into this test host.
const PROBE: &str = neocogi_ui_native_artifacts::stage_library!("CARGO_CDYLIB_FILE_RUNTIME_PROBE_nc_cargo_runtime_probe");

/// Calls discovery in the actual separately linked DLLs, including the null-output contract.
/// No implementation Rust dependency or copied fixture descriptor can satisfy this regression.
#[test]
fn final_libraries_export_their_real_descriptors() {
    let root = profile::output_root(Some(Path::new(env!("OUT_DIR"))), std::env::var_os("NEOCOGI_NATIVE_OUTPUT_DIR").map(Into::into)).unwrap();
    let renderer = if cfg!(feature = "vulkan") {
        "neocogi.platform.vulkan"
    } else if cfg!(feature = "wgpu") {
        "neocogi.platform.wgpu"
    } else {
        "neocogi.platform.glow"
    };
    let providers = [
        (neocogi_ui_native_artifacts::stage_library!("CARGO_CDYLIB_FILE_UI_LIBRARY_nc_ui"), "neocogi.ui"),
        (
            neocogi_ui_native_artifacts::stage_library!("CARGO_CDYLIB_FILE_PLATFORM_LIBRARY_nc_platform"),
            renderer,
        ),
        #[cfg(feature = "extension")]
        (
            neocogi_ui_native_artifacts::stage_library!("CARGO_CDYLIB_FILE_EXTENSION_LIBRARY_nc_ui_extension"),
            "neocogi.example.ui-extension",
        ),
    ];
    for (filename, name) in providers {
        // SAFETY: trusted Cargo-built final roots; the library remains mapped until every
        // borrowed descriptor field has been inspected and no COM objects are acquired here.
        unsafe {
            let library = libloading::Library::new(root.join("lib").join(filename)).unwrap();
            let discovery = library
                .get::<neocogi_com::NcGetPluginDescriptor>(neocogi_com::NC_GET_PLUGIN_DESCRIPTOR_SYMBOL.as_bytes())
                .unwrap();
            assert_eq!(discovery(std::ptr::null_mut()), neocogi_com::NC_E_POINTER);
            let mut descriptor = std::ptr::null();
            assert_eq!(discovery(&mut descriptor), neocogi_com::NC_OK);
            assert!(!descriptor.is_null());
            assert_eq!((*descriptor).plugin_id, guid_from_qualified_name(name), "{filename}");
        }
    }
}

/// Registration observed/changed inside the DLL must be the host's same process catalog.
#[test]
fn cargo_host_and_plugin_share_one_runtime_catalog() {
    // Cargo adds native dependency directories to its loader environment. The
    // child must also start directly, before main, without that hidden support.
    if std::env::var_os("NEOCOGI_DIRECT_RUNTIME_TEST").is_none() {
        let output = isolated_test("cargo_host_and_plugin_share_one_runtime_catalog", &[("NEOCOGI_DIRECT_RUNTIME_TEST", "1")]);
        assert!(
            output.status.success(),
            "direct host startup/ABI calls failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    neocogi_demo_plugins::register(host_runtime()).unwrap();
    let runtime = host_runtime();
    let renderer = if cfg!(feature = "vulkan") {
        "neocogi.platform.vulkan"
    } else if cfg!(feature = "wgpu") {
        "neocogi.platform.wgpu"
    } else {
        "neocogi.platform.glow"
    };
    let catalog = runtime.plugins().unwrap();
    assert!(catalog.iter().any(|plugin| plugin.plugin_id == guid_from_qualified_name(renderer)));
    assert_eq!(
        catalog.iter().filter(|plugin| plugin.qualified_name.starts_with("neocogi.platform.")).count(),
        1
    );
    assert!(
        !catalog.iter().any(|plugin| plugin.qualified_name == "neocogi.shader.compiler"),
        "the renderer owns its compiler; no separate compiler provider is deployed"
    );
    let count = catalog.len();
    // Re-loading the exact Cargo artifacts must reuse the first registrations.
    neocogi_demo_plugins::register(host_runtime()).unwrap();
    assert_eq!(runtime.plugins().unwrap().len(), count);
    assert_eq!(
        count,
        2 + usize::from(cfg!(feature = "extension")),
        "one UI library plus Platform and the selected extension"
    );
    // SAFETY: Cargo supplies this trusted, independently compiled test DLL.
    let executable = std::env::current_exe().unwrap();
    let id = unsafe { runtime.load_plugin_library(executable.parent().unwrap().join("lib").join(PROBE)) };
    let probe = runtime.acquire_plugin_root::<IRegistryProbeAbi>(id).unwrap();
    assert_eq!(probe.catalog_len().unwrap() as usize, count + 1);
    probe.publish_marker().unwrap();
    let marker = guid_from_qualified_name("nc.tests.cargo.marker");
    assert!(runtime.plugin_info(marker).unwrap().is_some());
    assert_eq!(probe.catalog_len().unwrap() as usize, count + 2);
    drop(probe);
    // Dropping the acquired root does not unmap its code or static registration.
    let retained = runtime.acquire_plugin_root::<IRegistryProbeAbi>(marker).unwrap();
    assert_eq!(retained.catalog_len().unwrap() as usize, count + 2);
}

/// The loaded Platform owns audio without opening video, and streams outlive its root.
#[test]
fn loaded_platform_exposes_builtin_audio_with_typed_pcm() {
    use neocogi_platform_contracts::{audio::*, render::platform::PlatformAbi};
    const CHILD: &str = "NEOCOGI_LOADED_AUDIO_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = isolated_test(
            "loaded_platform_exposes_builtin_audio_with_typed_pcm",
            &[(CHILD, "1"), ("SDL_AUDIODRIVER", "dummy"), ("SDL_VIDEODRIVER", "deliberately-invalid")],
        );
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let runtime = host_runtime();
    neocogi_demo_plugins::register(runtime).unwrap();
    let backend = if cfg!(feature = "vulkan") {
        "vulkan"
    } else if cfg!(feature = "wgpu") {
        "wgpu"
    } else {
        "glow"
    };
    let platform = runtime
        .acquire_plugin_root::<PlatformAbi>(guid_from_qualified_name(&format!("neocogi.platform.{backend}")))
        .unwrap();
    let capabilities = platform.audio_capabilities().unwrap();
    assert_eq!(capabilities.info().unwrap().backend, AudioBackend::Sdl);
    assert!(capabilities.supported_pcm_types().unwrap().contains(&PcmType::FixedPoint(16, 8)));
    let config = AudioConfig {
        format: PcmFormat {
            sample_type: PcmType::FixedPoint(16, 8),
            byte_order: PcmByteOrder::LittleEndian,
        },
        ..AudioConfig::stereo()
    };
    let mut request = platform.open_audio(AudioDirection::Playback, config).unwrap();
    assert_eq!(request.poll().unwrap(), AudioOpenState::Ready);
    assert_eq!(request.take_capture().err(), Some(neocogi_com::NC_E_NOINTERFACE));
    let mut playback = request.take_playback().unwrap();
    assert_eq!(request.poll().unwrap(), AudioOpenState::Taken);
    drop((platform, request, capabilities));
    playback.write_f32(&[0.25, -0.25]).unwrap();
    let info = playback.info().unwrap();
    assert_eq!(info.config, config);
    assert!(matches!(info.queue, AudioQueueInfo::Playback { queued_frames: 1, .. }));
    playback.close().unwrap();
}

/// Runs one test from a relocated executable with its exact adjacent libraries.
/// The child inherits no Cargo loader search paths and starts outside the checkout.
fn isolated_test(name: &str, environment: &[(&str, &str)]) -> std::process::Output {
    let executable = std::env::current_exe().unwrap();
    let root = profile::output_root(Some(Path::new(env!("OUT_DIR"))), std::env::var_os("NEOCOGI_NATIVE_OUTPUT_DIR").map(Into::into)).unwrap();
    let temporary = tempfile::tempdir().unwrap();
    let before = temporary.path().join("before");
    let after = temporary.path().join("relocated");
    std::fs::create_dir_all(before.join("lib")).unwrap();
    let filename = executable.file_name().unwrap();
    std::fs::copy(&executable, before.join(filename)).unwrap();
    for entry in std::fs::read_dir(root.join("lib")).unwrap() {
        let source = entry.unwrap().path();
        if source.is_file() {
            std::fs::copy(&source, before.join("lib").join(source.file_name().unwrap())).unwrap();
        }
    }
    std::fs::rename(before, &after).unwrap();
    std::process::Command::new(after.join(filename))
        .args(["--exact", name, "--nocapture"])
        .current_dir(temporary.path())
        .envs(environment.iter().copied())
        .env_remove("LD_LIBRARY_PATH")
        .env_remove("DYLD_LIBRARY_PATH")
        .env_remove("DYLD_FALLBACK_LIBRARY_PATH")
        .output()
        .unwrap()
}

/// Initializes the selected implementation owned by this test executable.
#[cfg(test)]
fn host_runtime() -> neocogi_com::Runtime {
    // SAFETY: this explicit host owns the complete immutable process-lived graph.
    unsafe { neocogi_com::Runtime::__from_host_api(neocogi_com_host::initialize_process()) }.expect("compatible test host")
}
