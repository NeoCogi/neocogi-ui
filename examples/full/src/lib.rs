//! Full demo application using the static facade and concrete local COM widgets.
mod app;
mod camera;
mod falloff;
mod font_dialog;
mod graphics;
mod grid;
mod mesh;
mod obj_loader;
mod painter_demo;
mod style_editor;
mod view3d;
mod writer_colors;

#[cfg(test)]
mod viewport_test_support;

/// Runs the complete demo through the same facade on native and browser deployments.
pub fn run(runtime: neocogi_com_sdk::RuntimeHandle) -> Result<(), neocogi_demo_host::HostError> {
    app::run(runtime)
}

/// Initializes the selected implementation owned by this test executable.
#[cfg(test)]
pub(crate) fn host_runtime() -> neocogi_com_sdk::RuntimeHandle {
    neocogi_com_host::initialize_runtime()
}
