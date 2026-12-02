//
// Copyright 2022-Present (c) Raja Lehtihet & Wael El Oraiby
//
// Redistribution and use in source and binary forms, with or without
// modification, are permitted provided that the following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice,
// this list of conditions and the following disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice,
// this list of conditions and the following disclaimer in the documentation
// and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors
// may be used to endorse or promote products derived from this software without
// specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
// AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
// IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
// ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE
// LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
// CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
// SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
// INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
// CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
// ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
// POSSIBILITY OF SUCH DAMAGE.
//
// -----------------------------------------------------------------------------
// Ported to rust from https://github.com/rxi/microui/ and the original license
//
// Copyright (c) 2020 rxi
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the "Software"), to
// deal in the Software without restriction, including without limitation the
// rights to use, copy, modify, merge, publish, distribute, sublicense, and/or
// sell copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
// FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS
// IN THE SOFTWARE.
//
//! Suzanne owns its vertex layout, shaders and camera; the renderer executes only generic commands.
use super::{camera::Camera, graphics::*, obj_loader::MeshData, view3d::View3D};
use neocogi_com_sdk::ComBox;
use neocogi_platform_contracts::render::buffer::{TypedGpuBuffer, TypedGpuBufferDesc, TypedGpuBufferFactory};
use neocogi_platform_contracts::render::{
    source::{Bytes, PipelineDesc},
};

/// This client's explicit GPU byte stride, unrelated to Rust or generated record layout.
const STRIDE: u32 = 32;
/// Host wheel deltas are physical pixels; a standard 30-pixel wheel line matches
/// one W/S half-unit zoom step, while smaller trackpad deltas retain proportional motion.
const MESH_WHEEL_DISTANCE_SCALE: f32 = 0.5 / 30.;
/// Portable column-major camera inputs owned entirely by this example's shader.
const SHADER: &str = r#"
(module
  (struct Camera (pvm mat4) (view_model mat4))
  (uniform camera Camera vertex 0)
  (struct V
    (position vec4 (builtin position))
    (normal vec3 (location 0)) (original vec3 (location 1))
    (light vec3 (location 2)) (uv vec2 (location 3)))
  (vertex vs ((position vec3 (location 0)) (normal vec3 (location 1)) (uv vec2 (location 2)))
    (returns V)
    (var clip (* (. camera pvm) (vec4 position 1.0)))
    ; rs-math3d uses [-1,1] depth; the portable renderer uses [0,1].
    (set (. clip z) (* (+ (. clip z) (. clip w)) 0.5))
    (return (V clip
      (normalize (. (* (. camera view_model) (vec4 normal 0.0)) xyz)) normal
      (normalize (. (* (. camera pvm) (vec4 1.0 0.0 0.0 1.0)) xyz)) uv)))
  (fragment fs ((v V)) (returns vec4 (location 0))
    (let intensity (max (dot (normalize (. v light)) (normalize (. v normal))) 0.0))
    (let base (+ (* (. v original) 0.9) (* (vec3 (. v uv) 0.0) 0.1)))
    (return (vec4 (+ (* base intensity) (vec3 0.1)) 1.0))))
"#;

/// One client's resource collection; no corresponding semantic object exists in the renderer.
struct Geometry {
    /// Persistent restricted factory, safe to use during ordinary widget updates.
    resources: ComPtr<IRenderResourcesAbi>,
    /// Exclusive owners define public lifetime; draws capture private immutable versions.
    vertices: TypedGpuBuffer<[f32; 8]>,
    /// Separate index role remains portable to WebGL 2.
    indices: TypedGpuBuffer<u32>,
    /// Streamed camera elements retain earlier draws until their backing storage retires.
    uniform: TypedGpuBuffer<[f32; 32]>,
    /// Explicit encoded layout and this example's programmable shading.
    pipeline: ComBox<IGpuPipelineAbi>,
    /// Complete triangle-list index extent.
    index_count: u32,
}
impl Geometry {
    /// Authors packed scalar arrays through the canonical typed factory.
    /// Shader layout remains this client's responsibility; the factory checks element ranges.
    fn new(resources: ComRef<'_, IRenderResourcesAbi>, vertices: Vec<[f32; 8]>, indices: Vec<u32>) -> Result<Self, RenderError> {
        let factory = TypedGpuBufferFactory::new(resources.try_add_ref()?);
        let vertex = factory.create_static(TypedGpuBufferDesc::Vertex { element_count: vertices.len() as u64 }, &vertices)?;
        let index_count = indices.len().try_into().map_err(|_| neocogi_com_sdk::NC_E_OUT_OF_RANGE)?;
        let index = factory.create_static(TypedGpuBufferDesc::Index { element_count: indices.len() as u64 }, &indices)?;
        let code = Bytes::source(SHADER.as_bytes().to_vec());
        let vs = resources.create_shader(GpuShaderStage::Vertex, code.as_com_ref(), NcCopyFromBufferOffset::new(0, b"vs"))?;
        let fs = resources.create_shader(GpuShaderStage::Fragment, code.as_com_ref(), NcCopyFromBufferOffset::new(0, b"fs"))?;
        let descriptor = PipelineDesc {
            state: GpuPipelineInfo {
                depth_compare: GpuCompare::LessEqual,
                depth_write: true,
                ..GpuPipelineInfo::default()
            },
            vertex_buffers: vec![GpuVertexBufferLayout {
                slot: 0,
                stride: STRIDE,
                step: GpuStepMode::Vertex,
            }],
            attributes: vec![
                GpuVertexAttribute {
                    location: 0,
                    slot: 0,
                    format: GpuVertexFormat::Float32x3,
                    offset: 0,
                },
                GpuVertexAttribute {
                    location: 1,
                    slot: 0,
                    format: GpuVertexFormat::Float32x3,
                    offset: 12,
                },
                GpuVertexAttribute {
                    location: 2,
                    slot: 0,
                    format: GpuVertexFormat::Float32x2,
                    offset: 24,
                },
            ],
            bindings: vec![GpuShaderBinding {
                stage: GpuShaderStage::Vertex,
                slot: 0,
                kind: GpuBindingKind::Uniform(128),
            }],
        }
        .source()?;
        let pipeline = resources.create_pipeline(descriptor.as_com_ref(), vs.as_com_ref(), fs.as_com_ref())?;
        let uniform = factory.create_streamed(TypedGpuBufferDesc::Uniform { element_count: 1 })?;
        Ok(Self {
            resources: resources.try_add_ref()?,
            vertices: vertex,
            indices: index,
            uniform,
            pipeline,
            index_count,
        })
    }
}

/// Concrete camera behavior and GPU owners stay with the example's widget.
pub(super) struct Suzanne {
    /// The same final visible client drives pointer mapping and camera projection.
    view: View3D,
    /// Restricted GPU objects; this value has no renderer, window or host controller capability.
    geometry: Geometry,
}
impl Suzanne {
    /// The trusted application grants a factory; the widget never receives the common renderer.
    pub(super) fn new(resources: ComRef<'_, IRenderResourcesAbi>) -> Result<Self, neocogi_demo_host::HostError> {
        let bytes = neocogi_demo_assets::suzanne_obj().map_err(|e| neocogi_demo_host::HostError::Message(format!("load Suzanne OBJ failed: {e}")))?;
        Self::from_bytes(resources, &bytes)
    }

    /// Completes decoding, framing and CPU packing before the first mesh-client factory call.
    fn from_bytes(resources: ComRef<'_, IRenderResourcesAbi>, bytes: &[u8]) -> Result<Self, neocogi_demo_host::HostError> {
        let prepare = || -> Result<_, String> {
            let mesh = MeshData::parse(bytes)?;
            let view = mesh_view(mesh.bounds())?;
            let (vertices, indices) = mesh_buffers(&mesh);
            Ok((view, vertices, indices))
        };
        let (view, vertices, indices) = prepare().map_err(|e| neocogi_demo_host::HostError::Message(format!("invalid Suzanne OBJ: {e}")))?;
        Ok(Self {
            view,
            geometry: Geometry::new(resources, vertices, indices)?,
        })
    }
}
impl LeafContent for Suzanne {
    /// Pointer focus, navigation and W/S text all belong to this viewport.
    const KEYBOARD: u16 = 1 | 2 | 256;
    /// Flex allocation determines the actual viewport; this minimum keeps it measurable.
    fn measure(&self, _: LayoutLimits, _: ComRef<'_, ITextMetricsAbi>) -> Result<Size, NcStatus> {
        Ok(Size { width: 80, height: 24 })
    }
    /// Applies orbit/zoom using the visible client; final projection capture belongs to paint.
    fn update(&mut self, state: WidgetUpdate, event: WidgetEvent, text: &str) -> Result<GeometryChange, NcStatus> {
        let rect = state.clip;
        if rect.width <= 0 || rect.height <= 0 {
            return Ok(GeometryChange::NoChange);
        }
        self.view.set_viewport(local_rect(rect));
        match event {
            WidgetEvent::Drag { position, delta, buttons } if buttons & 1 != 0 => {
                let p = point(position);
                self.view.update_drag(Vec2i::new(p.x.saturating_sub(delta.x), p.y.saturating_sub(delta.y)), p);
            }
            WidgetEvent::Scroll { delta, .. } => {
                let pixels = if delta.y != 0 { delta.y } else { delta.x };
                self.view.apply_scroll(pixels as f32 * MESH_WHEEL_DISTANCE_SCALE);
            }
            WidgetEvent::Key(key) if matches!(key.action, neocogi_ui_contracts::KeyAction::Pressed { .. }) => {
                let delta = match key.key {
                    KeyCode::ArrowLeft => Vec2i::new(-20, 0),
                    KeyCode::ArrowRight => Vec2i::new(20, 0),
                    KeyCode::ArrowUp => Vec2i::new(0, -20),
                    KeyCode::ArrowDown => Vec2i::new(0, 20),
                    _ => Vec2i::default(),
                };
                if delta.x != 0 || delta.y != 0 {
                    let center = Vec2i::new(rect.x + rect.width / 2, rect.y + rect.height / 2);
                    self.view
                        .update_drag(center, Vec2i::new(center.x.saturating_add(delta.x), center.y.saturating_add(delta.y)));
                }
            }
            WidgetEvent::Text => {
                for ch in text.chars() {
                    match ch {
                        'w' | 'W' => {
                            self.view.apply_scroll(-0.5);
                        }
                        's' | 'S' => {
                            self.view.apply_scroll(0.5);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        Ok(GeometryChange::NoChange)
    }

    /// Captures this widget's own shader inputs using the renderer view's committed client.
    fn paint(&mut self, _state: WidgetPaint, painter: &mut Painter<'_>) -> Result<(), NcStatus> {
        let Some(mut commands) = painter.begin_render_view(self.geometry.resources.as_com_ref())? else {
            return Ok(());
        };
        self.view.set_viewport(local_rect(commands.info()?.root));
        let uniforms = camera_values(&self.view.pvm(), &self.view.view_matrix());
        commands.bind_pipeline(self.geometry.pipeline.as_com_ref())?;
        commands.bind_vertex_buffer(0, self.geometry.vertices.as_gpu_buffer(), 0)?;
        commands.bind_index_buffer(self.geometry.indices.as_gpu_buffer(), GpuIndexFormat::U32, 0)?;
        self.geometry.uniform.upload(0, &[uniforms])?;
        commands.bind_uniform_buffer(GpuShaderStage::Vertex, 0, self.geometry.uniform.as_gpu_buffer(), 0, 128)?;
        commands.draw_indexed(self.geometry.index_count, 1, 0)?;
        commands.finish()
    }
}

/// Eight consecutive scalars declare this client's position, normal and UV layout.
/// Plain arrays use the SDK's existing GpuElement proof, without a local unsafe cast.
fn vertex_values(position: Vec3f, normal: Vec3f, uv: Vec2f) -> [f32; 8] {
    let [x, y, z] = position.to_array();
    let [nx, ny, nz] = normal.to_array();
    let [u, v] = uv.to_array();
    [x, y, z, nx, ny, nz, u, v]
}
/// Finalized typed elements keep unresolved OBJ indices out of GPU authoring.
fn mesh_buffers(mesh: &MeshData) -> (Vec<[f32; 8]>, Vec<u32>) {
    let vertices = mesh
        .vertices()
        .iter()
        .map(|vertex| vertex_values(vertex.position, vertex.normal, vertex.uv))
        .collect();
    (vertices, mesh.indices().to_vec())
}

/// Chooses finite framing/zoom/clips once from referenced extents using f64 intermediates.
/// Unsupported f32 scales/translations return an error; geometry is never implicitly rescaled.
fn mesh_view(bounds: Box3f) -> Result<View3D, String> {
    let low = bounds.min.map(f64::from);
    let high = bounds.max.map(f64::from);
    let wide_bounds = rs_math3d::Box3::new(&low, &high);
    let center = wide_bounds.center();
    let radius = wide_bounds.extent().length();
    let values = [radius * 2.5, radius * 4., radius * 20., radius * 0.01, radius * 24.].map(|n| n as f32);
    if !center.is_finite() || !values.iter().all(|n| n.is_finite() && *n > 0.) {
        return Err("unsupported camera bounds/scale".into());
    }
    let [minimum, distance, maximum, near, far] = values;
    let target = center.map(|value| value as f32);
    let camera = Camera::new(target, distance, Quatf::identity(), PI / 4., 1., near, far);
    // Validate actual f32 clip coverage at both zoom limits and the initial framing.
    // The f64 formulas above cannot detect precision lost when translated f32 matrices cancel.
    for d in [minimum, distance, maximum] {
        let candidate = Camera::new(target, d, Quatf::identity(), PI / 4., 1., near, far);
        if !candidate.is_usable() {
            return Err("unsupported camera scale/translation".into());
        }
        let pvm = *candidate.projection_matrix() * *candidate.view_matrix();
        for x in [bounds.min.x, bounds.max.x] {
            for y in [bounds.min.y, bounds.max.y] {
                for z in [bounds.min.z, bounds.max.z] {
                    let clip = pvm * Vec4f::new(x, y, z, 1.);
                    if !clip.is_finite() || clip.w <= 0. || clip.z.abs() >= clip.w || (d == distance && (clip.x.abs() >= clip.w || clip.y.abs() >= clip.w)) {
                        return Err("camera cannot represent mesh framing/clip coverage".into());
                    }
                }
            }
        }
    }
    View3D::new(camera, Dimensioni::new(1, 1), (minimum, maximum))
}
/// The shader consumes two column-major matrices with sixteen-byte column alignment.
fn camera_values(projection: &Mat4f, view: &Mat4f) -> [f32; 32] {
    let mut values = [0.; 32];
    values[..16].copy_from_slice(&projection.to_cols_array());
    values[16..].copy_from_slice(&view.to_cols_array());
    values
}

#[cfg(test)]
mod viewport_tests {
    use super::*;
    #[cfg(not(target_arch = "wasm32"))]
    use neocogi_platform::gpu::command::Command;

    /// Independently observes the encoded command payload at the COM boundary.
    #[cfg(not(target_arch = "wasm32"))]
    fn camera_bytes(projection: &Mat4f, view: &Mat4f) -> Vec<u8> {
        camera_values(projection, view).into_iter().flat_map(f32::to_le_bytes).collect()
    }

    /// Refuses every resource operation while counting actual COM calls before any allocation.
    #[neocogi_com_sdk::com_object(interfaces(IRenderResources))]
    struct UnreachableResources {
        /// This shared counter is required because COM resource factories use shared receivers.
        calls: std::rc::Rc<std::cell::Cell<usize>>,
    }
    impl UnreachableResources {
        /// A decoder failure must return before entering this independently observable boundary.
        fn reject<T>(&self) -> Result<T, NcStatus> {
            self.calls.set(self.calls.get() + 1);
            Err(neocogi_com_sdk::NC_E_INVALID_ARG)
        }
    }
    impl IRenderDriverBound for UnreachableResources {
        fn driver_identity(&self) -> Result<ComPtr<IRenderDriverIdentityAbi>, NcStatus> {
            self.reject()
        }
    }
    impl IRenderResources for UnreachableResources {
        fn create_static_buffer(&self, _: GpuBufferDesc, _: ComRef<'_, IGpuDataSourceAbi>) -> Result<ComBox<IGpuBufferAbi>, NcStatus> {
            self.reject()
        }
        fn create_dynamic_buffer(&self, _: GpuBufferDesc) -> Result<ComBox<IGpuBufferAbi>, NcStatus> {
            self.reject()
        }
        fn create_streamed_buffer(&self, _: GpuBufferDesc) -> Result<ComBox<IGpuBufferAbi>, NcStatus> {
            self.reject()
        }
        fn create_sampler(&self, _: GpuSamplerDesc) -> Result<ComBox<IGpuSamplerAbi>, NcStatus> {
            self.reject()
        }
        fn create_shader_result(
            &self,
            _: GpuShaderStage,
            _: ComRef<'_, IGpuDataSourceAbi>,
            _: NcCopyFromBufferOffset<'_, u8>,
        ) -> Result<ComBox<IShaderCreationResultAbi>, NcStatus> {
            self.reject()
        }
        fn create_pipeline(
            &self,
            _: ComRef<'_, IGpuPipelineSourceAbi>,
            _: ComRef<'_, IGpuShaderAbi>,
            _: ComRef<'_, IGpuShaderAbi>,
        ) -> Result<ComBox<IGpuPipelineAbi>, NcStatus> {
            self.reject()
        }
    }

    /// Real construction retains parser context and makes no mesh-client calls on malformed assets.
    #[test]
    fn invalid_asset_never_reaches_gpu_factory() {
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let resources: ComPtr<IRenderResourcesAbi> = UnreachableResources::from_value(UnreachableResources { calls: calls.clone() }).query().unwrap();
        for bytes in [
            b"\xff".as_slice(),
            b"v 0 0 0\nf 1 2 3".as_slice(),
            b"v 0 0 0\nv 1e-30 0 0\nv 0 1e-30 0\nf 1 2 3".as_slice(),
        ] {
            let error = match Suzanne::from_bytes(resources.as_com_ref(), bytes) {
                Err(error) => error,
                Ok(_) => panic!("invalid asset accepted"),
            };
            assert!(error.to_string().contains("invalid Suzanne OBJ:"));
            assert_eq!(calls.get(), 0);
        }
    }

    /// Production Suzanne geometry and tiny/large/translated bounds either frame meaningfully or
    /// return a useful setup error before upload; successful navigation retains finite matrices.
    #[test]
    fn finalized_mesh_framing_handles_numeric_boundaries() {
        let mesh = MeshData::parse(include_bytes!("../../../assets/suzanne.obj")).unwrap();
        let mut view = mesh_view(mesh.bounds()).unwrap();
        let (vertices, indices) = mesh_buffers(&mesh);
        assert_eq!(vertices.len(), mesh.vertices().len());
        assert!(indices.iter().all(|i| (*i as usize) < mesh.vertices().len()));
        view.set_viewport(Recti::new(10, 20, 800, 400));
        for scale in [1e-30, 1e-8, 1., 2e20] {
            for offset in [0., -3. * scale, 1e20] {
                let bounds = Box3f::new(&Vec3f::new(offset, -scale, -scale), &Vec3f::new(offset + scale, 0., 0.));
                match mesh_view(bounds) {
                    Ok(mut view) => {
                        for delta in [0.5, -0.5, f32::MAX, -f32::MAX] {
                            view.apply_scroll(delta);
                            view.set_viewport(Recti::new(2, 3, 320, 240));
                            view.update_drag(Vec2i::new(100, 100), Vec2i::new(101, 102));
                            for matrix in [view.pvm(), view.projection_matrix(), view.view_matrix()] {
                                assert!(matrix.col.iter().all(RealVector::is_finite));
                                assert_ne!(matrix.determinant(), 0.);
                            }
                        }
                    }
                    Err(error) => assert!(error.contains("camera")),
                }
            }
        }
        // This previously generated far<near on the first viewport resize.
        let tiny = Box3f::new(&Vec3f::zero(), &Vec3f::new(1e-8, 1e-8, 0.));
        assert!(mesh_view(tiny).is_ok());
    }

    /// Distinct named values pin the layout read by all three declared shader attributes.
    #[test]
    fn typed_vertex_elements_match_the_declared_shader_layout() {
        let values = vertex_values(Vec3f::new(1., 2., 3.), Vec3f::new(4., 5., 6.), Vec2f::new(7., 8.));
        assert_eq!(std::mem::size_of_val(&values), STRIDE as usize);
        assert_eq!(values, [1., 2., 3., 4., 5., 6., 7., 8.]);
    }

    /// Pixel wheel input shares the checked camera path with W/S without jumping to a limit.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn wheel_zoom_preserves_direction_pixel_scale_and_camera_limits() {
        let device = neocogi_platform::gpu::testing::device(
            neocogi_platform::render::compiler::CompilerObject::from_value(
                neocogi_platform::render::compiler::CompilerObject::new(neocogi_platform_contracts::render::shader::ShaderTarget::Wgsl).unwrap(),
            )
            .query()
            .unwrap(),
        );
        let domain = device
            .create_group(
                RenderGroupLimits::default(),
                device.surface_target(RenderSurfaceKind::Framebuffer).unwrap(),
                RenderGroupPermissions::default(),
            )
            .unwrap();
        let resources = domain.resources().unwrap();
        let asset = include_bytes!("../../../assets/suzanne.obj");
        let bounds = MeshData::parse(asset).unwrap().bounds();
        let mut widget = Suzanne::from_bytes(resources.as_com_ref(), asset).unwrap();
        let rect = Rect { x: 0, y: 0, width: 300, height: 200 };
        let mut state = crate::viewport_test_support::update_state(rect, rect);
        state.focused = false;
        for (delta, distance) in [
            (Point { x: 0, y: -30 }, -0.5),
            (Point { x: 0, y: 30 }, 0.5),
            (Point { x: -30, y: 0 }, -0.5),
            (Point { x: 30, y: 0 }, 0.5),
            (Point { x: 30, y: -30 }, -0.5),
            (Point { x: 0, y: 1 }, 1. / 60.),
            (Point { x: 0, y: -1 }, -1. / 60.),
            (Point { x: 0, y: 0 }, 0.),
            (Point { x: 0, y: i32::MAX }, f32::MAX),
            (Point { x: 0, y: i32::MIN }, -f32::MAX),
        ] {
            widget.view = mesh_view(bounds).unwrap();
            widget.view.set_viewport(local_rect(rect));
            let before = camera_bytes(&widget.view.pvm(), &widget.view.view_matrix());
            let mut reference = mesh_view(bounds).unwrap();
            reference.set_viewport(local_rect(rect));
            reference.apply_scroll(distance);
            widget
                .update(
                    state,
                    WidgetEvent::Scroll {
                        position: Point { x: 150, y: 100 },
                        delta,
                    },
                    "",
                )
                .unwrap();
            let actual = camera_bytes(&widget.view.pvm(), &widget.view.view_matrix());
            assert_eq!(actual, camera_bytes(&reference.pvm(), &reference.view_matrix()), "delta={delta:?}");
            assert_eq!(actual == before, distance == 0., "delta={delta:?}");
            if distance == -0.5 || distance == 0.5 {
                widget.view = mesh_view(bounds).unwrap();
                widget.update(state, WidgetEvent::Text, if distance < 0. { "W" } else { "S" }).unwrap();
                assert_eq!(actual, camera_bytes(&widget.view.pvm(), &widget.view.view_matrix()));
            }
            // Empty visible clients must never change navigation, even with captured input.
            let hidden = crate::viewport_test_support::update_state(rect, Rect::default());
            widget
                .update(
                    hidden,
                    WidgetEvent::Scroll {
                        position: Point { x: 150, y: 100 },
                        delta,
                    },
                    "",
                )
                .unwrap();
            assert_eq!(actual, camera_bytes(&widget.view.pvm(), &widget.view.view_matrix()));
        }
    }

    /// Final paint uses a real scoped view and captures the late visible aspect as generic uniforms.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn paint_captures_the_final_visible_aspect_and_skips_empty_clients() {
        let device = neocogi_platform::gpu::testing::device(
            neocogi_platform::render::compiler::CompilerObject::from_value(
                neocogi_platform::render::compiler::CompilerObject::new(neocogi_platform_contracts::render::shader::ShaderTarget::Wgsl).unwrap(),
            )
            .query()
            .unwrap(),
        );
        let domain = device
            .create_group(
                RenderGroupLimits::default(),
                device.surface_target(RenderSurfaceKind::Framebuffer).unwrap(),
                RenderGroupPermissions::default(),
            )
            .unwrap();
        let resources = domain.resources().unwrap();
        let mut bytes = Vec::new();
        for position in [Vec3f::new(-1., -1., 0.), Vec3f::new(1., -1., 0.), Vec3f::new(0., 1., 0.)] {
            bytes.push(vertex_values(position, Vec3f::new(0., 0., 1.), Vec2f::new(0., 0.)));
        }
        let mut widget = Suzanne {
            view: crate::grid::create_grid_view_3d(),
            geometry: Geometry::new(resources.as_com_ref(), bytes, vec![0, 1, 2]).unwrap(),
        };
        let full = Rect { x: 0, y: 0, width: 200, height: 100 };
        widget
            .update(crate::viewport_test_support::update_state(full, full), WidgetEvent::None, "")
            .unwrap();
        let earlier = widget.view.projection_matrix();
        let visible = Rect { x: 37, y: 23, width: 91, height: 57 };
        let (recorder, output) = crate::viewport_test_support::gpu_recorder(&device);
        let mut painter = Painter::from_call(recorder.as_com_ref(), PaintScope { invocation: 1, clip: visible });
        widget
            .paint(
                WidgetPaint {
                    rect: full,
                    clip: visible,
                    ..WidgetPaint::default()
                },
                &mut painter,
            )
            .unwrap();
        let mut reference = crate::grid::create_grid_view_3d();
        reference.set_viewport(local_rect(visible));
        assert_ne!(earlier.col[0].x, widget.view.projection_matrix().col[0].x);
        let mut session = output.borrow_mut().views.pop().unwrap();
        let owner = session.take_block().unwrap();
        output.borrow_mut().views.push(session);
        let block = device.block_snapshot(owner.as_com_ref()).unwrap();
        let Command::Draw(draw) = &block.commands()[1] else {
            panic!("missing generic draw");
        };
        assert_eq!(block.root().local, visible);
        assert_eq!(draw.uniforms[0].data.bytes(), camera_bytes(&reference.pvm(), &reference.view_matrix()));
        // Each paint call receives its own admitted clip through the painter.
        let mut empty_painter = Painter::from_call(recorder.as_com_ref(), PaintScope { invocation: 1, clip: Rect::default() });
        widget
            .paint(
                WidgetPaint {
                    rect: full,
                    clip: Rect::default(),
                    ..WidgetPaint::default()
                },
                &mut empty_painter,
            )
            .unwrap();
        assert_eq!(output.borrow().views.len(), 1);
        widget
            .update(
                crate::viewport_test_support::update_state(
                    Rect { x: 0, y: 0, width: i32::MAX, height: 1 },
                    Rect {
                        x: i32::MAX - 1,
                        y: 0,
                        width: 1,
                        height: 1,
                    },
                ),
                WidgetEvent::Key(KeyStroke {
                    key: KeyCode::ArrowRight,
                    action: neocogi_ui_contracts::KeyAction::Pressed { repeat: false },
                    modifiers: 0,
                }),
                "",
            )
            .unwrap();
        assert!(widget.view.pvm().col.iter().all(RealVector::is_finite));
    }
}
