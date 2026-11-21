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
#![deny(missing_docs)]
// `clippy::pedantic` is useful as an occasional review tool for this crate, but these categories
// are intentionally outside the local lint profile. The UI/rendering path performs many bounded
// pixel/UV casts, internal modules use crate preludes heavily, and the retained public API
// should not grow `#[must_use]` or pedantic doc-section noise mechanically.
#![allow(
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::missing_errors_doc,
    clippy::missing_panics_doc,
    clippy::module_name_repetitions,
    clippy::must_use_candidate,
    clippy::similar_names,
    clippy::struct_field_names,
    clippy::too_many_arguments,
    clippy::wildcard_imports
)]
//! Retained core UI runtime, window policy, and scoped COM services.
//!
//! Applications can use `neocogi-ui-contracts` without selecting this implementation.
//! Each retained COM node owns the widget capabilities used for routing, layout and painting.
//! The engine releases traversal borrows before the application's channel consumer runs,
//! then commits its geometry edits before processing the next input event.
//!
//! Measurement caches are invalidated by truthful update results, changed setters, constraints,
//! topology and installed resource revisions. Rendering observes the last complete commit and
//! rejects stale geometry before acquiring a native frame. Author obligations, deployment and
//! independent extension examples are documented in the workspace's `docs/contracts/COM_AUTHORS.md`,
//! `docs/guides/COM_NATIVE.md` and `examples/ui-extension`.

// Compile the Rust examples in standalone guides as part of `cargo test --doc` without publishing
// duplicate guide modules in the normal API reference.
#[cfg(doctest)]
mod guide_doctests {
    #[doc = include_str!("../../docs/runtime/ARCHITECTURE.md")]
    mod architecture {}
    #[doc = include_str!("../../docs/runtime/BACKENDS.md")]
    mod backends {}
    #[doc = include_str!("../../docs/runtime/LAYOUT.md")]
    mod layout {}
    #[doc = include_str!("../../docs/runtime/EVENTS.md")]
    mod events {}
    #[doc = include_str!("../../docs/runtime/MENUS.md")]
    mod menus {}
    #[doc = include_str!("../../docs/runtime/SKINNING.md")]
    mod skinning {}
    #[doc = include_str!("../../docs/runtime/TYPOGRAPHY.md")]
    mod typography {}
}

pub use neocogi_ui::support::{assets, atlas, image, theme};
use neocogi_ui::support::{boundary, math};
#[cfg(all(test, feature = "test-support"))]
#[path = "assets/tests.rs"]
mod asset_tests;
mod choice_menu;
use neocogi_ui::support::identity;
#[path = "runtime/mod.rs"]
mod engine;
mod input;
mod menu;
pub mod render;
mod runtime_context;
#[cfg(all(test, feature = "test-support"))]
mod test_support;
mod ui_node;
mod window_manager;

/// Provider-neutral resource, geometry and backend imports; one definition lives in support.
pub use neocogi_ui::support::prelude;

pub use atlas::{AtlasHandle, FontId, IconId};
pub(crate) use window_manager::{PopupHandle, Window, WindowHandle, WindowOption};
pub(crate) use menu::{Menu, MenuBar, MenuItem, MenuItemAccessError, MenuItemHandle, MenuItemMark, MenuItemParameters};
pub use image::{ImageError, ImageSource, ImageStorageError, MAX_DECODED_RGBA_BYTES, load_image_bytes};
pub use input::{Key, KeyEvent, KeyState, Modifiers, MouseButton};
pub use math::{expand_rect, rect, vec2};
pub use render::{NinePatch, NinePatchCell, NinePatchCells, NinePatchContent, NinePatchImage, SliceInsets, TextureError};
pub use theme::{
    AssetChrome, AssetMetrics, CaptionBankOrder, CaptionPlacement, CaptionSide, ChromeRole, ChromeState, Color, ControlRole, ControlState, FlatPalette,
    FontRef, FontRole, FrameRole, IconRef, IconRole, MenuRole, MenuState, PointerState, ResourceCatalog, Skin, SkinBundle, SurfaceRole, SurfaceState,
    TitleAlignment, Visual, color,
};
pub(crate) use theme::SkinInstallError;
pub(crate) use ui_node::{
    AvailableSpace, Change, ChildParticipation, Children, Constraints, KeyboardBehavior, Node, UiInputEvent, WidgetOption, WidgetPaintCtx, WidgetUpdateCtx,
};

#[allow(unused_imports)]
pub(crate) use rs_math3d::{
    Box3f, Color4b, CrossProduct, Dimension, Dimensioni, RealVector, Mat4f, Quat, Quatf, Rect, Recti, Vec2f, Vec2i, Vec3f, Vec4f, Vector, Vector3, color4b,
    ortho4,
};
pub(crate) use render::geometry::UNCLIPPED_RECT;
pub(crate) use ui_node::UiRuntime;
pub use engine::{Runtime, create_runtime_from_assets};
#[cfg(feature = "test-support")]
pub use engine::testing;

/// Stateless process entry that creates independent retained UI runtimes.
#[neocogi_com_sdk::com_object(neocogi_ui::abi::core::UiPluginFactory)]
struct UiPluginFactoryObject;

impl neocogi_ui::abi::core::UiPluginFactory for UiPluginFactoryObject {
    /// Imports the complete revision and privately creates a compositor before publishing a UI.
    fn create_runtime(
        &self,
        assets: neocogi_com_sdk::ComRef<'_, neocogi_ui::abi::core::IAssetBundleAbi>,
        gfx: neocogi_com_sdk::ComRef<'_, neocogi_ui_contracts::gfx::abi::GfxPluginFactoryAbi>,
    ) -> Result<neocogi_com_sdk::ComPtr<neocogi_ui::abi::core::UiRuntimeAbi>, neocogi_com_sdk::NcStatus> {
        // The same constructor enforces ownership for direct Rust and deployed COM callers.
        create_runtime_from_assets(assets, gfx)
    }
}

/// Acquires one owned root; object construction remains on its typed methods.
pub(crate) fn factory() -> Result<neocogi_com_sdk::ComPtr<neocogi_ui::abi::core::UiPluginFactoryAbi>, neocogi_com_sdk::NcStatus> {
    UiPluginFactoryObject::from_value(UiPluginFactoryObject).query()
}

// Static consumers call `plugin_descriptor` directly. Only a final dynamic artifact
// exposes the loader entrypoint, avoiding duplicate exports in monolithic applications.

// This unit-test executable owns one runtime; normal library builds never embed it.
#[cfg(all(test, feature = "test-support"))]
extern crate neocogi_com_host as _;

/// Independently generated protocol used by runtime persistence tests.
#[cfg(all(test, feature = "test-support"))]
pub mod test_composition {
    include!(env!("IDL_NC_TESTS_COMPOSITION_ROOT"));
}
