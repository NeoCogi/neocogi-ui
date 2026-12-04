//! Real generated painter calls prove the runtime's private slot/revocation boundary.
use super::*;
use neocogi_platform::gpu::{command::Command};

/// Installs ordinary imported UI assets, identical to the non-GPU painter tests.
fn assets() -> super::super::SharedAssets {
    let bundle = crate::runtime::SkinBundle::from_atlas(crate::runtime::test_support::test_atlas());
    let source = crate::runtime::test_support::assets::export_bundle(&bundle).unwrap();
    let imported = crate::runtime::assets::ImportedAssets::read(source.as_com_ref(), None).unwrap();
    std::rc::Rc::new(std::cell::RefCell::new(std::rc::Rc::new(imported)))
}

/// A wide allocation has only its right 30-by-40 area visible in the committed client.
fn recorder(frames: std::rc::Rc<gpu::Frames>, invocation: u64) -> neocogi_com_sdk::LocalCom<Recorder> {
    let value = Recorder::new(
        assets(),
        frames,
        std::num::NonZeroU64::new(invocation).unwrap(),
        PaintContext {
            display_list: crate::runtime::render::DisplayList::new(),
            content_rect: crate::runtime::Recti::new(100, 200, 80, 60),
            screen_clip: crate::runtime::Recti::new(150, 220, 30, 40),
            view: None,
            gpu_error: None,
        },
    );
    Recorder::into_local(value)
}
/// Caller-provided broad geometry cannot redefine the visible-client root.
fn scope(invocation: u64) -> PaintScope {
    PaintScope {
        invocation,
        clip: Rect { x: 0, y: 0, width: 1000, height: 1000 },
    }
}

/// Reserve order at begin, preserve trusted visible fitting, and revoke an escaped finished facade.
#[test]
fn committed_views_keep_their_original_position_and_visible_client_root() {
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
    let frames = std::rc::Rc::new(gpu::Frames::default());
    frames.install(device.broker());
    let frame = frames.begin().unwrap();
    let local = recorder(frames, 1);
    let mut painter: ComPtr<IPainterAbi> = local.query().unwrap();
    let mut view = painter.begin_render_view(scope(1), resources.as_com_ref()).unwrap();
    let info = view.info().unwrap();
    assert_eq!(info.root, Rect { x: 50, y: 20, width: 30, height: 40 });
    assert_eq!(info.viewport, Rect { x: 0, y: 0, width: 30, height: 40 });
    // Ordinary output occurs before finish but remains after the position reserved at begin.
    painter.fill(scope(1), Rect { x: 50, y: 20, width: 30, height: 40 }, 0xff112233).unwrap();
    view.clear_color(0xff556677).unwrap();
    view.finish().unwrap();
    local.try_borrow_mut().unwrap().harvest().unwrap();
    let context = local.try_borrow_mut().unwrap().finish(1).unwrap();
    assert_eq!(context.display_list.ops.len(), 2);
    let crate::runtime::render::display_list::DrawKind::GpuView { block: Some(ref owner) } = context.display_list.ops[0].kind else {
        panic!("view reordered");
    };
    let block = device.block_snapshot(owner.as_com_ref()).unwrap();
    assert_eq!(block.root().target, Rect { x: 150, y: 220, width: 30, height: 40 });
    assert!(matches!(
        block.commands()[1],
        Command::ClearColor {
            rgba: 0xff556677,
            clip: Rect { x: 150, y: 220, width: 30, height: 40 },
            ..
        }
    ));
    assert_eq!(view.clear_color(0), Err(RENDER_E_EXPIRED));
    frame.finish().unwrap();
}

/// A nested scope fixes both coordinate mappings. Reset can only restore this subroot.
#[test]
fn narrowed_gpu_scope_uses_only_its_intersection_and_empty_leaves_no_slot() {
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
    let frames = std::rc::Rc::new(gpu::Frames::default());
    frames.install(device.broker());
    let frame = frames.begin().unwrap();
    let local = recorder(frames, 1);
    let mut interface: ComPtr<IPainterAbi> = local.query().unwrap();
    let wide = PaintScope {
        invocation: 1,
        clip: Rect {
            x: -100,
            y: -100,
            width: i32::MAX,
            height: i32::MAX,
        },
    };
    // The wide translated far edge exceeds i32, but the intersection is small and positive.
    let mut broad = interface.begin_render_view(wide, resources.as_com_ref()).unwrap();
    assert_eq!(broad.info().unwrap().root, Rect { x: 50, y: 20, width: 30, height: 40 });
    broad.cancel().unwrap();
    let painter = neocogi_ui::Painter::from_call(interface.as_com_ref(), wide);
    let outer = painter.clipped(Rect { x: 53, y: 22, width: 10, height: 10 }).unwrap();
    let narrowed = Rect { x: 55, y: 25, width: 5, height: 5 };
    let mut inner = outer.clipped(narrowed).unwrap();
    let mut view = inner.begin_render_view(resources.as_com_ref()).unwrap().unwrap();
    let info = view.info().unwrap();
    assert_eq!(info.root, narrowed);
    assert_eq!(info.viewport, Rect { x: 0, y: 0, width: 5, height: 5 });
    assert_eq!(info.clip, info.viewport);
    view.push_view(Rect { x: 1, y: 1, width: 3, height: 3 }).unwrap();
    view.push_clip(Rect { x: 0, y: 0, width: 2, height: 2 }).unwrap();
    view.clear_color(0xff112233).unwrap();
    view.reset().unwrap();
    assert_eq!(view.info().unwrap().viewport, info.viewport);
    view.clear_color(0xff445566).unwrap();
    view.finish().unwrap();

    // A valid empty scope still harvests and expires a preceding finished view.
    let mut empty = outer.clipped(Rect { x: 10, y: 10, width: 1, height: 1 }).unwrap();
    assert!(empty.begin_render_view(resources.as_com_ref()).unwrap().is_none());
    assert_eq!(view.clear_color(0), Err(RENDER_E_EXPIRED));
    let raw_empty = PaintScope { invocation: 1, clip: Rect::default() };
    assert_eq!(
        interface.begin_render_view(raw_empty, resources.as_com_ref()).err(),
        Some(UI_E_EMPTY_PAINT_SCOPE)
    );
    let context = local.try_borrow_mut().unwrap().finish(1).unwrap();
    assert_eq!(
        context.display_list.ops.len(),
        2,
        "only the cancelled broad and finished narrow views reserved slots"
    );
    let crate::runtime::render::display_list::DrawKind::GpuView { block: Some(owner) } = &context.display_list.ops[1].kind else {
        panic!("the narrowed view must remain in painter order");
    };
    let block = device.block_snapshot(owner.as_com_ref()).unwrap();
    let target = Rect { x: 155, y: 225, width: 5, height: 5 };
    assert_eq!(block.root().target, target);
    assert!(matches!(block.commands()[0], Command::ClearDepth { clip, .. } if clip == target));
    let clips = block
        .commands()
        .iter()
        .filter_map(|command| match command {
            Command::ClearColor { clip, .. } => Some(*clip),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(clips, [Rect { x: 156, y: 226, width: 2, height: 2 }, target]);
    frame.finish().unwrap();
}

/// Unfinished work cannot disappear after a failed new begin; payload retires and error stays sticky.
#[test]
fn unhandled_view_failure_rejects_the_whole_invocation_even_if_the_widget_retries() {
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
    let frames = std::rc::Rc::new(gpu::Frames::default());
    frames.install(device.broker());
    let frame = frames.begin().unwrap();
    let local = recorder(frames, 1);
    let mut painter: ComPtr<IPainterAbi> = local.query().unwrap();
    let mut escaped = painter.begin_render_view(scope(1), resources.as_com_ref()).unwrap();
    escaped.clear_color(0xff556677).unwrap();
    let empty = PaintScope { invocation: 1, clip: Rect::default() };
    assert_eq!(painter.begin_render_view(empty, resources.as_com_ref()).err(), Some(RENDER_E_STATE));
    assert_eq!(painter.begin_render_view(scope(1), resources.as_com_ref()).err(), Some(RENDER_E_STATE));
    assert_eq!(local.try_borrow_mut().unwrap().harvest(), Err(RENDER_E_STATE));
    assert_eq!(escaped.clear_color(0), Err(RENDER_E_EXPIRED));
    assert_eq!(device.recording_usage(resources.as_com_ref()).unwrap().0, 0);
    drop(frame); // Abort is legal and must not submit a native frame.
}

/// Client destruction releases its shell; only host harvesting decides whether work was finished.
#[test]
fn dropped_and_cancelled_rejections_remain_sticky_at_the_host_harvest_boundary() {
    for (reject, cancel) in [(false, false), (true, false), (true, true)] {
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
        let frames = std::rc::Rc::new(gpu::Frames::default());
        frames.install(device.broker());
        let frame = frames.begin().unwrap();
        let local = recorder(frames, 1);
        let mut painter: ComPtr<IPainterAbi> = local.query().unwrap();
        let mut view = painter.begin_render_view(scope(1), resources.as_com_ref()).unwrap();
        view.clear_color(0xff112233).unwrap();
        if reject {
            assert_eq!(view.clear_depth(f32::NAN), Err(NC_E_INVALID_ARG));
        }
        if cancel {
            view.cancel().unwrap();
        }
        drop(view);
        let usage = device.recording_usage(resources.as_com_ref()).unwrap();
        assert_eq!(usage.1, 0);
        assert_eq!(usage.0 > 0, !reject);
        assert_eq!(local.try_borrow_mut().unwrap().harvest(), Err(RENDER_E_STATE));
        assert_eq!(device.recording_usage(resources.as_com_ref()).unwrap(), (0, 0));
        assert_eq!(painter.begin_render_view(scope(1), resources.as_com_ref()).err(), Some(RENDER_E_STATE));
        assert_eq!(local.try_borrow_mut().unwrap().harvest(), Err(RENDER_E_STATE));
        drop(frame);
    }
}

/// Cancel is explicit abandonment, while a later token never revives a previous painter identity.
#[test]
fn cancelled_views_are_empty_and_retained_painters_cannot_join_a_later_widget() {
    let device = neocogi_platform::gpu::testing::device(
        neocogi_platform::render::compiler::CompilerObject::from_value(
            neocogi_platform::render::compiler::CompilerObject::new(neocogi_platform_contracts::render::shader::ShaderTarget::Wgsl).unwrap(),
        )
        .query()
        .unwrap(),
    );
    let domain = device
        .create_group(
            RenderGroupLimits {
                frame_draws: 2,
                ..RenderGroupLimits::default()
            },
            device.surface_target(RenderSurfaceKind::Framebuffer).unwrap(),
            RenderGroupPermissions::default(),
        )
        .unwrap();
    let resources = domain.resources().unwrap();
    let frames = std::rc::Rc::new(gpu::Frames::default());
    frames.install(device.broker());
    let frame = frames.begin().unwrap();
    let first = recorder(frames.clone(), 1);
    let mut old: ComPtr<IPainterAbi> = first.query().unwrap();
    let mut view = old.begin_render_view(scope(1), resources.as_com_ref()).unwrap();
    view.cancel().unwrap();
    first.try_borrow_mut().unwrap().harvest().unwrap();
    let context = first.try_borrow_mut().unwrap().finish(1).unwrap();
    assert!(matches!(
        context.display_list.ops[0].kind,
        crate::runtime::render::display_list::DrawKind::GpuView { block: None }
    ));
    let second = recorder(frames.clone(), 2);
    assert_eq!(old.begin_render_view(scope(2), resources.as_com_ref()).err(), Some(UI_E_EXPIRED_SCOPE));
    let mut next: ComPtr<IPainterAbi> = second.query().unwrap();
    let mut view = next.begin_render_view(scope(2), resources.as_com_ref()).unwrap();
    view.finish().unwrap();
    second.try_borrow_mut().unwrap().harvest().unwrap();
    second.try_borrow_mut().unwrap().finish(2).unwrap();
    let third = recorder(frames, 3);
    let mut exhausted: ComPtr<IPainterAbi> = third.query().unwrap();
    assert_eq!(
        exhausted.begin_render_view(scope(3), resources.as_com_ref()).err(),
        Some(neocogi_com_sdk::NC_E_OUT_OF_RANGE)
    );
    assert!(third.try_borrow_mut().unwrap().finish(3).unwrap().display_list.is_empty());
    frame.finish().unwrap();
}

/// Real COM calls distinguish rejected geometry from successful absence and share integer/fractional output.
#[test]
fn bounded_ui_geometry_rejects_before_publication_and_keeps_fractional_drawing() {
    let local = recorder(std::rc::Rc::default(), 1);
    let mut painter: ComPtr<IPainterAbi> = local.query().unwrap();
    let s = scope(1);
    let point = Point { x: 60, y: 30 };
    let far = Point { x: i32::MIN, y: 30 };
    assert_eq!(painter.stroke_line(s, far, point, 2, 0xffffffff), Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE));
    assert_eq!(
        painter.stroke_line_f32(s, PaintPoint { x: 1e20, y: 30.0 }, PaintPoint { x: 60.0, y: 30.0 }, 2.0, 0xffffffff),
        Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE)
    );
    assert_eq!(
        painter.fill_polygon(s, NcCopyFromBufferOffset::new(0, &[point, far, Point { x: 70, y: 35 }]), 0xffffffff),
        Err(neocogi_com_sdk::NC_E_OUT_OF_RANGE)
    );
    assert_eq!(painter.stroke_line(s, point, point, -1, 0xffffffff), Err(NC_E_INVALID_ARG));
    assert_eq!(local.try_borrow().unwrap().context.as_ref().unwrap().display_list.ops.len(), 0);
    painter.stroke_line(s, Point { x: 50, y: 30 }, Point { x: 70, y: 30 }, 2, 0xffffffff).unwrap();
    painter
        .stroke_line_f32(s, PaintPoint { x: 50.5, y: 35.0 }, PaintPoint { x: 70.5, y: 35.0 }, 1.5, 0xffffffff)
        .unwrap();
    painter
        .fill_polygon(
            s,
            NcCopyFromBufferOffset::new(0, &[Point { x: 50, y: 20 }, Point { x: 60, y: 20 }, Point { x: 50, y: 25 }]),
            0xffffffff,
        )
        .unwrap();
    let context = local.try_borrow_mut().unwrap().finish(1).unwrap();
    assert!(!context.display_list.ops.is_empty());
    let vertices = context.display_list.solid_geometry.triangles()[2..4].iter().flat_map(|t| t.vertices());
    let ys: Vec<_> = vertices.map(|v| v.position.y).collect();
    assert_eq!(
        ys.iter().copied().fold(f32::NEG_INFINITY, f32::max) - ys.iter().copied().fold(f32::INFINITY, f32::min),
        1.5
    );
    assert_eq!(
        painter.stroke_line(PaintScope { invocation: 1, ..s }, far, point, 2, 0),
        Err(UI_E_EXPIRED_SCOPE)
    );
}

/// A narrowed facade clip remains a virtual-content request and never expands the visible target.
#[test]
fn painter_facade_clips_large_virtual_content_after_scroll_translation() {
    let local = recorder(std::rc::Rc::default(), 1);
    {
        let mut owner = local.try_borrow_mut().unwrap();
        let context = owner.context.as_mut().unwrap();
        context.content_rect = crate::runtime::Recti::new(100, -500_000, 80, 500_100);
        context.screen_clip = crate::runtime::Recti::new(100, 0, 80, 100);
    }
    let painter: ComPtr<IPainterAbi> = local.query().unwrap();
    let scope = PaintScope {
        invocation: 1,
        clip: Rect { x: 0, y: 500_000, width: 80, height: 100 },
    };
    let facade = neocogi_ui::Painter::from_call(painter.as_com_ref(), scope);
    let mut clipped = facade.clipped(Rect { x: 0, y: 500_020, width: 20, height: 20 }).unwrap();
    clipped.fill(Rect { x: 0, y: 500_020, width: 20, height: 20 }, 0xffffffff).unwrap();
    let context = local.try_borrow_mut().unwrap().finish(1).unwrap();
    let clip = context.display_list.ops[0].clip;
    assert_eq!((clip.x, clip.y, clip.width, clip.height), (100, 20, 20, 20));
}

/// A raw readable COM buffer uses the same first-invalid-coordinate rule as native recording.
#[test]
fn colored_triangle_errors_use_scope_and_budget_before_vertex_order() {
    use neocogi_com_sdk::NC_E_OUT_OF_RANGE;
    use neocogi_platform_contracts::render::abi::MAX_DRAW_INPUT_BYTES;

    let local = recorder(std::rc::Rc::default(), 1);
    let mut painter: ComPtr<IPainterAbi> = local.query().unwrap();
    let mut vertices = [ColoredVertex { x: 50.0, y: 20.0, rgba: 0x01020304 }; 3];
    let bytes = core::mem::size_of_val(&vertices);
    local
        .try_borrow_mut()
        .unwrap()
        .context
        .as_mut()
        .unwrap()
        .display_list
        .reserve_draw(MAX_DRAW_INPUT_BYTES - 2 * bytes, 0)
        .unwrap();

    vertices[0].x = 131_073.0;
    vertices[2].x = f32::NAN;
    let empty = PaintScope { invocation: 1, clip: Rect::default() };
    assert_eq!(
        painter.colored_triangles(scope(2), NcCopyFromBufferOffset::new(0, &vertices)),
        Err(UI_E_EXPIRED_SCOPE)
    );
    assert_eq!(
        painter.colored_triangles(empty, NcCopyFromBufferOffset::new(0, &vertices)),
        Err(NC_E_OUT_OF_RANGE)
    );
    vertices[0].x = 50.0;
    assert_eq!(
        painter.colored_triangles(empty, NcCopyFromBufferOffset::new(0, &vertices)),
        Err(NC_E_INVALID_ARG)
    );
    assert_eq!(
        painter.colored_triangles(empty, NcCopyFromBufferOffset::new(0, &vertices)),
        Err(NC_E_OUT_OF_RANGE)
    );

    let context = local.try_borrow_mut().unwrap().finish(1).unwrap();
    assert!(context.display_list.is_empty());
    assert_eq!(context.display_list.ops.capacity(), 0);
    assert_eq!(context.display_list.solid_geometry.triangle_capacity(), 0);
}

/// Generated painter calls can recover from either cold allocation failure and from a warm
/// triangle append that rolls back when it cannot allocate its required new draw command.
#[test]
fn colored_triangle_allocation_failure_preserves_previous_ranges_and_allows_retry() {
    use crate::runtime::render::display_list::DrawKind;
    use crate::test_allocator::AllocationMeasurement;
    use neocogi_com_sdk::NC_E_OUT_OF_MEMORY;
    use std::num::NonZeroUsize;

    for (needs_triangle_growth, denied_request) in [(true, 1), (true, 2), (false, 1)] {
        let local = recorder(std::rc::Rc::default(), 1);
        let mut painter: ComPtr<IPainterAbi> = local.query().unwrap();
        let scope = scope(1);
        let vertices = [
            ColoredVertex { x: 50.0, y: 20.0, rgba: 0x01020304 },
            ColoredVertex { x: 52.0, y: 20.0, rgba: 0x05060708 },
            ColoredVertex { x: 50.0, y: 22.0, rgba: 0x090a0b0c },
        ];
        painter.colored_triangles(scope, NcCopyFromBufferOffset::new(0, &vertices)).unwrap();
        let (op_capacity, triangle_capacity) = {
            let current = local.try_borrow_mut().unwrap();
            let list = &current.context.as_ref().unwrap().display_list;
            assert_eq!(list.ops.len(), 1);
            (list.ops.capacity(), list.solid_geometry.triangle_capacity())
        };
        for _ in 1..op_capacity {
            painter.fill(scope, scope.clip, 0xff010203).unwrap();
        }
        let copies = if needs_triangle_growth { triangle_capacity } else { 1 };
        assert!(needs_triangle_growth || triangle_capacity > 1);
        let batch = vertices.repeat(copies);

        let measurement = AllocationMeasurement::begin_denying(NonZeroUsize::new(denied_request).unwrap());
        let result = painter.colored_triangles(scope, NcCopyFromBufferOffset::new(0, &batch));
        let counts = measurement.finish();
        assert_eq!(result, Err(NC_E_OUT_OF_MEMORY));
        assert_eq!(counts.denied, 1);
        assert_eq!(counts.events as usize, denied_request - 1);

        {
            let current = local.try_borrow_mut().unwrap();
            let list = &current.context.as_ref().unwrap().display_list;
            assert_eq!(list.ops.len(), op_capacity);
            assert_eq!(list.solid_geometry.triangles().len(), 1);
            assert_eq!(list.solid_geometry.triangle_capacity(), triangle_capacity);
            assert!(matches!(&list.ops[0].kind, DrawKind::SolidTriangles { triangles } if triangles.as_range() == (0..1)));
            if denied_request == 2 {
                assert!(list.ops.capacity() > op_capacity);
            } else {
                assert_eq!(list.ops.capacity(), op_capacity);
            }
        }

        painter.colored_triangles(scope, NcCopyFromBufferOffset::new(0, &batch)).unwrap();
        let context = local.try_borrow_mut().unwrap().finish(1).unwrap();
        let list = &context.display_list;
        assert_eq!(list.ops.len(), op_capacity + 1);
        assert_eq!(list.solid_geometry.triangles().len(), 1 + copies);
        assert!(matches!(&list.ops[op_capacity].kind, DrawKind::SolidTriangles { triangles } if triangles.as_range() == (1..1 + copies)));
    }
}

/// Exercise the cold and warmed allocation counts through the generated painter for both
/// a small application batch and a large batch whose capacity growth runs preflight.
#[test]
fn colored_triangle_com_recording_reuses_warmed_capacity_for_small_and_large_batches() {
    use crate::test_allocator::AllocationMeasurement;

    for triangles in [1, 8192] {
        let local = recorder(std::rc::Rc::default(), 1);
        let mut painter: ComPtr<IPainterAbi> = local.query().unwrap();
        let vertices = [
            ColoredVertex { x: 50.0, y: 20.0, rgba: 0x01020304 },
            ColoredVertex { x: 52.0, y: 20.0, rgba: 0x05060708 },
            ColoredVertex { x: 50.0, y: 22.0, rgba: 0x090a0b0c },
        ]
        .repeat(triangles);
        let paint_scope = scope(1);
        let buffer = NcCopyFromBufferOffset::new(0, &vertices);
        let cold = AllocationMeasurement::begin();
        painter.colored_triangles(paint_scope, buffer).unwrap();
        assert_eq!(cold.finish().events, 2, "cold recording grows both vectors");

        let warm = AllocationMeasurement::begin();
        for _ in 0..32 {
            local.try_borrow_mut().unwrap().context.as_mut().unwrap().display_list.clear();
            painter.colored_triangles(paint_scope, buffer).unwrap();
        }
        let warmed = warm.finish();
        assert_eq!(warmed.events, 0);
        assert_eq!(warmed.deallocations, 0);
        let context = local.try_borrow_mut().unwrap().finish(1).unwrap();
        assert_eq!(context.display_list.ops.len(), 1);
        assert_eq!(context.display_list.solid_geometry.triangles().len(), triangles);
    }
}
