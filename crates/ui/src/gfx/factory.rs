//! Graphics service owned by the consolidated UI implementation.
//!
//! The plugin deliberately groups PNG normalization, font rasterization, and
//! atlas packing because they share one bounded pixel pipeline. Skin schemas and
//! appearance-selection policy live in the sibling Skin service.

#![deny(missing_docs)]

#[cfg(feature = "builder")]
use neocogi_ui::gfx::AssetLoaderObject;
use neocogi_ui::gfx::{AssetPublisherObject, GfxCompositorObject, PngDecoderObject};
use neocogi_com_sdk::{ComPtr, NcStatus, ThreadSafe};
use neocogi_ui_contracts::gfx::abi::*;

/// Stateless activation root for cohesive CPU graphics construction services.
#[neocogi_com_sdk::com_object(neocogi_ui_contracts::gfx::abi::GfxPluginFactory)]
struct GfxPluginFactoryObject;

impl GfxPluginFactory for GfxPluginFactoryObject {
    /// Creates a decoder whose mutable diagnostic history belongs to the returned object.
    fn png_decoder(&self) -> Result<ComPtr<PngDecoderAbi>, NcStatus> {
        PngDecoderObject::from_value(PngDecoderObject::default()).query()
    }

    /// Creates an atlas builder when this deployment includes native font construction.
    fn asset_loader(&self) -> Result<ComPtr<AssetLoaderAbi>, NcStatus> {
        #[cfg(feature = "builder")]
        {
            AssetLoaderObject::from_value(AssetLoaderObject::default()).query()
        }
        #[cfg(not(feature = "builder"))]
        {
            Err(neocogi_com_sdk::NC_E_NOT_FOUND)
        }
    }

    /// Creates the narrow revision publisher available with or without native atlas construction.
    fn asset_publisher(&self) -> Result<ComPtr<AssetPublisherAbi>, NcStatus> {
        AssetPublisherObject::from_value(AssetPublisherObject::default()).query()
    }

    /// Imports one validated resource revision into an independently mutable compositor.
    fn create_compositor(&self, assets: neocogi_com_sdk::ComRef<'_, IAssetBundleAbi>) -> Result<ComPtr<GfxCompositorAbi>, NcStatus> {
        GfxCompositorObject::create(assets)
    }

    /// Acquires a stateless CPU service whose generated pointer can move to a worker.
    fn font_rasterizer(&self) -> Result<ComPtr<IFontRasterizerAbi, ThreadSafe>, NcStatus> {
        #[cfg(feature = "font-rasterization")]
        {
            super::font_rasterization::FontRasterizer::acquire()
        }
        #[cfg(not(feature = "font-rasterization"))]
        {
            Err(neocogi_com_sdk::NC_E_NOT_FOUND)
        }
    }
}

/// Acquires one owned root; object construction remains on its typed methods.
pub(crate) fn factory() -> Result<neocogi_com_sdk::ComPtr<neocogi_ui_contracts::gfx::abi::GfxPluginFactoryAbi>, neocogi_com_sdk::NcStatus> {
    GfxPluginFactoryObject::from_value(GfxPluginFactoryObject).query()
}
