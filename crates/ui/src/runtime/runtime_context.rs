//! Retained-state owner shared by production and tests, paired with a GFX compositor.
//!
//! Painting records semantic commands; submission crosses the independently owned GFX boundary.
//! The runtime checks foreign widget failures between these phases before submitting any frame.

use crate::runtime::{
    Dimensioni, Recti, SkinBundle,
    choice_menu::{ChoiceMenuManager, ChoiceWork, IChoiceMenuStateAbi},
    window_manager::{PopupHandle, WindowManager},
};
use neocogi_com_sdk::{ComPtr, ComRef, NcStatus};
use neocogi_ui_contracts::gfx::abi::GfxCompositorAbi;
use neocogi_platform_contracts::render::abi::{IRendererAbi, IRenderHostAbi, IRenderSurfaceAbi, RenderError, Size};

/// Production UI state with no renderer executor or render-stream implementation.
/// Shutdown drops this owner directly after idle preflight. Field destruction releases
/// the compositor, complete surface forest, queued raw input and private menu controllers
/// without executing ordinary window-removal operations or posting lifecycle facts.
pub(crate) struct RuntimeContext {
    /// Private GFX executor created for this runtime; never exposed or shared with another UI.
    /// Only this context changes its resources and frame state through exclusive calls.
    compositor: ComPtr<GfxCompositorAbi>,
    /// Trusted native retirement capability, never lent to widgets or exposed by public getters.
    /// Kept with the matching compositor binding so completed camera slots retire before paint.
    render_host: Option<ComPtr<IRenderHostAbi>>,
    /// Authoritative retained windows, nodes, input, layout, and semantic display list.
    pub(crate) window_manager: WindowManager,
    /// Composition-layer ownership for core choice-menu state and popup handles.
    choice_menus: ChoiceMenuManager,
}

impl RuntimeContext {
    /// Publish matching private maintenance/GFX authority only after the candidate session prepares.
    pub(crate) fn bind_render_host(&mut self, host: ComRef<'_, IRenderHostAbi>, surface: ComRef<'_, IRenderSurfaceAbi>) -> Result<(), RenderError> {
        let retained = host.try_add_ref()?;
        self.compositor.bind_render_host(host, surface)?;
        self.render_host = Some(retained);
        Ok(())
    }

    /// Retire completed native owners before widget paint uploads into persistent buffer slots.
    /// Preserve the operation's owned status/text; a failure prevents recording or submission.
    pub(crate) fn maintain_render_host(&self) -> Result<(), RenderError> {
        match &self.render_host {
            Some(host) => host.maintain(),
            None => Ok(()),
        }
    }

    /// Adopts a fresh compositor and the exact resource revision used to construct it.
    /// Callers must move an independent session here, never clone another runtime's executor.
    pub(crate) fn new(compositor: ComPtr<GfxCompositorAbi>, bundle: SkinBundle) -> Self {
        Self {
            compositor,
            render_host: None,
            window_manager: WindowManager::new(bundle),
            choice_menus: ChoiceMenuManager::default(),
        }
    }

    /// Registers one core choice-menu composition without teaching the root forest about headers.
    pub(crate) fn register_choice_menu(&mut self, state: ComPtr<IChoiceMenuStateAbi>, popup: PopupHandle, observed_revision: u64) {
        self.choice_menus.register(state, popup, observed_revision);
    }

    /// Synchronizes typed choice-menu intent with generic popup operations through exclusive ownership.
    pub(crate) fn sync_choice_menus(&mut self) -> Result<bool, NcStatus> {
        self.choice_menus.sync(&mut self.window_manager)
    }

    /// Gives a new choice model the coordinator's notification without retaining the context.
    pub(crate) fn choice_work(&self) -> std::rc::Rc<ChoiceWork> {
        self.choice_menus.work.clone()
    }

    /// Reports unconsumed choice edits without querying any widget or COM object.
    pub(crate) fn choice_work_pending(&self) -> bool {
        self.choice_menus.work.pending()
    }

    /// Returns the focused editor's committed drawable rectangle, when one exists.
    pub(crate) fn text_input_area(&self) -> Result<Option<Recti>, NcStatus> {
        if !self.frame_ready(None)? {
            return Ok(None);
        }
        self.window_manager.text_input_area()
    }

    /// Shares the same fallible committed observation for render and IME.
    fn frame_ready(&self, dimensions: Option<Dimensioni>) -> Result<bool, NcStatus> {
        if self.choice_work_pending() {
            return Ok(false);
        }
        self.window_manager.frame_ready(dimensions)
    }

    /// Validates the complete retained frame before renderer or compositor maintenance.
    pub(crate) fn check_render(&self, size: Size) -> Result<(), NcStatus> {
        let dimensions = Dimensioni::new(size.width, size.height);
        if !self.frame_ready(Some(dimensions))? {
            return Err(neocogi_ui::abi::core::UI_E_UPDATE_REQUIRED);
        }
        Ok(())
    }

    /// Records a frame admitted by `check_render` with the same engine checkout.
    pub(crate) fn paint(&mut self, size: Size) -> Result<(), NcStatus> {
        self.window_manager.paint(Dimensioni::new(size.width, size.height))
    }

    /// Releases commands and their resource references after a rejected paint phase.
    pub(crate) fn discard_paint(&mut self) {
        self.window_manager.display_list_mut().clear();
    }

    /// Submits a successfully checked paint phase through the real GFX compositor.
    pub(crate) fn submit(&mut self, size: Size, clear: u32, renderer: ComRef<'_, IRendererAbi>) -> Result<(), RenderError> {
        // Clone the cheap immutable atlas handle before mutably borrowing the display list.
        let atlas = self.window_manager.skin_bundle().atlas().clone();
        crate::runtime::render::compositor::submit(self.window_manager.display_list_mut(), &atlas, &mut self.compositor, renderer, size, clear)
    }

    /// Installs the copied resource revision in the GFX owner before UI publishes its projection.
    pub(crate) fn install_compositor_assets(&mut self, source: ComRef<'_, neocogi_ui_contracts::gfx::abi::IAssetBundleAbi>) -> Result<(), RenderError> {
        self.compositor.install_assets(source)
    }
}
