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
        (
            neocogi_ui_native_artifacts::stage_library!("CARGO_CDYLIB_FILE_SERIALIZATION_LIBRARY_neocogi_com_serialization_dylib"),
            "nc.serialization",
        ),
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
        3 + usize::from(cfg!(feature = "extension")),
        "one UI, Platform and serialization library plus the selected extension"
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

/// Loaded NCB/JSON factories remain valid after dropping their shared selection root.
#[test]
fn loaded_serialization_supplies_both_formats_and_owned_diagnostics() {
    const CHILD: &str = "NEOCOGI_LOADED_SERIALIZATION_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = isolated_test("loaded_serialization_supplies_both_formats_and_owned_diagnostics", &[(CHILD, "1")]);
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    use neocogi_com::serialization::{Format, ISerializationPluginAbi, Limits};
    use neocogi_com::{ComSerialize, ComDeserialize, NcCopyFromBufferOffset};
    #[derive(Debug, PartialEq, ComSerialize, ComDeserialize)]
    struct State {
        revision: u32,
        label: String,
        values: Vec<i32>,
    }
    let runtime = host_runtime();
    neocogi_demo_plugins::register(runtime).unwrap();
    let provider = runtime
        .acquire_plugin_root::<ISerializationPluginAbi>(guid_from_qualified_name("nc.serialization"))
        .unwrap();
    let json = Format::new(provider.format(NcCopyFromBufferOffset::new(0, b"json")).unwrap(), Limits::default());
    let binary = Format::new(provider.default_format().unwrap(), Limits::default());
    drop(provider);
    let state = State {
        revision: 1,
        label: "COM JSON é".into(),
        values: vec![1, -2, 3],
    };
    for format in [&json, &binary] {
        let bytes = format.serialize(&state).unwrap();
        assert_eq!(format.deserialize::<State>(&bytes).unwrap(), state);
        assert!(format.deserialize::<State>(&bytes[..bytes.len() - 1]).is_err());
        let mut trailing = bytes;
        trailing.push(b'x');
        assert!(format.deserialize::<State>(&trailing).is_err());
    }
    let error = json.deserialize::<State>(br#"{"revision":1,"label":false,"values":[]}"#).unwrap_err();
    assert!(!error.to_string().is_empty());
    let state_bytes = binary.serialize(&state).unwrap();
    assert!(state_bytes.starts_with(b"NCB\x01"));
    persistence_fixture::round_trip(runtime, state_bytes);
}

/// Native dynamic startup cannot replace a missing serializer with linked code.
#[test]
fn missing_serialization_library_fails_without_a_static_fallback() {
    const CHILD: &str = "NEOCOGI_MISSING_SERIALIZATION_TEST";
    if std::env::var_os(CHILD).is_none() {
        let output = isolated_test("missing_serialization_library_fails_without_a_static_fallback", &[(CHILD, "1")]);
        assert!(!output.status.success(), "a required provider must fail startup");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("neocogi_com_serialization_dylib"),
            "{:?}",
            output
        );
        return;
    }
    let executable = std::env::current_exe().unwrap();
    let filename = neocogi_ui_native_artifacts::stage_library!("CARGO_CDYLIB_FILE_SERIALIZATION_LIBRARY_neocogi_com_serialization_dylib");
    std::fs::remove_file(executable.parent().unwrap().join("lib").join(filename)).unwrap();
    neocogi_demo_plugins::register(host_runtime()).unwrap();
    panic!("missing dynamic serialization unexpectedly registered");
}

/// Semantic state stays in this host; the selected DLL owns envelope encoding.
mod persistence_fixture {
    use neocogi_com::{ComPtr, ComRef, IUnknown, INcBytesAbi, NcBytes, NcCopyFromBufferOffset, NcGuid, NcStatus};
    use neocogi_com::persistence::*;
    /// Stable identity for one test-owned opaque byte recipe.
    const KIND: NcGuid = neocogi_com::guid_from_qualified_name("nc.tests.dynamic-serialization.state");

    #[neocogi_com::com_object(IPersistable)]
    /// Ordinary shared owner exercised through the host's real persistence table.
    struct Value {
        /// Opaque semantic initialization copied through the persistence ABI.
        bytes: Vec<u8>,
    }
    impl IPersistable for Value {
        fn type_id(&self) -> Result<NcGuid, NcStatus> {
            Ok(KIND)
        }
        fn schema_version(&self) -> Result<u32, NcStatus> {
            Ok(1)
        }
        fn save_state(&self) -> Result<ComPtr<INcBytesAbi>, NcStatus> {
            Ok(NcBytes::from_vec(self.bytes.clone()))
        }
        fn child_count(&self) -> Result<u32, NcStatus> {
            Ok(0)
        }
        fn child(&self, _: u32) -> Result<ComPtr<IUnknown>, NcStatus> {
            Err(neocogi_com::NC_E_OUT_OF_RANGE)
        }
    }
    #[neocogi_com::com_object(IPersistenceFactory)]
    /// Reconstruction accepts only this recipe's revision and empty child set.
    struct Factory;
    impl IPersistenceFactory for Factory {
        fn validate(&self, version: u32, bytes: NcCopyFromBufferOffset<'_, u8>, count: u32) -> Result<(), NcStatus> {
            if version == 1 && bytes.offset() == 0 && count == 0 {
                Ok(())
            } else {
                Err(neocogi_com::NC_E_INVALID_ARG)
            }
        }
        fn restore(&self, version: u32, bytes: NcCopyFromBufferOffset<'_, u8>, children: ComRef<'_, IObjectChildrenAbi>) -> Result<ComPtr<IUnknown>, NcStatus> {
            self.validate(version, bytes, children.count()?)?;
            Value::from_value(Value { bytes: bytes.as_slice().to_vec() }).query()
        }
    }
    /// Both snapshot and restore traverse host callbacks and the configured NCB provider.
    pub(super) fn round_trip(runtime: neocogi_com::Runtime, bytes: Vec<u8>) {
        let value: ComPtr<IUnknown> = Value::from_value(Value { bytes: bytes.clone() }).query().unwrap();
        let envelope = neocogi_com::persistence::snapshot(&runtime, value.as_com_ref()).unwrap();
        let mut registry = FactoryRegistry::new(&runtime).unwrap();
        registry.register(KIND, Factory::from_value(Factory).query().unwrap()).unwrap();
        let restored = registry.restore(&envelope).unwrap().query::<IPersistableAbi>().unwrap();
        use neocogi_com::INcBytesComPtrExt;
        assert_eq!(restored.save_state().unwrap().to_vec().unwrap(), bytes);
    }
}
