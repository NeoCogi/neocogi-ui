//
// Copyright 2023-Present (c) Raja Lehtihet & Wael El Oraiby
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

//! Semantic UI appearance, typography, resources, and resolved skin configuration.

mod appearance;
mod bundle;
mod icons;
/// Resolves editor backdrop and automatic highlight ink from the current theme.
pub(crate) mod contrast;
mod palette;
mod resources;
mod skin;
mod typography;

pub use appearance::{FrameRole, Visual};
pub use neocogi_ui::{ChromeState, ControlState, MenuState, PointerState, SurfaceState};
pub use bundle::SkinBundle;
pub use bundle::SkinInstallError;
pub use crate::support::render::{Color, color};
pub use icons::{IconRef, IconRole};
pub use palette::FlatPalette;
pub use resources::ResourceCatalog;
pub use neocogi_ui::abi::core::{
    AssetChrome, AssetMetrics, CaptionBankOrder, CaptionPlacement, CaptionSide, ChromeRole, ControlRole, MenuRole, SurfaceRole, TitleAlignment,
};
pub use skin::Skin;
pub use skin::SkinRevision;
pub use typography::{FontRef, FontRole};
