//! Versioned plugin descriptor text through the supplied COM JSON provider.
//!
//! Contracts own metadata and semantic validation. This module owns its text boundary, so the
//! contracts crate never depends on the UI implementation or duplicates a text codec.
use super::Limits;
use neocogi_ui_contracts::design::{DesignWidgetManifest, MAX_DESIGN_DESCRIPTOR_BYTES};

/// Encodes validated metadata within the catalog's complete byte ceiling.
/// The canonical version is declared by the contracts; older catalog revisions are not accepted.
pub fn encode(formats: &neocogi_ui_contracts::serialization::Formats, manifest: &DesignWidgetManifest) -> Result<Vec<u8>, String> {
    manifest.validate()?;
    super::to_vec_with_limits(
        formats,
        manifest,
        Limits {
            bytes: MAX_DESIGN_DESCRIPTOR_BYTES,
            ..super::limits()
        },
    )
    .map_err(|error| error.to_string())
}
/// Decodes bounded owned metadata and validates every graph/path before registry publication.
pub fn decode(formats: &neocogi_ui_contracts::serialization::Formats, bytes: &[u8]) -> Result<DesignWidgetManifest, String> {
    let manifest: DesignWidgetManifest = super::from_slice_with_limits(
        formats,
        bytes,
        Limits {
            bytes: MAX_DESIGN_DESCRIPTOR_BYTES,
            ..super::limits()
        },
    )
    .map_err(|error| error.to_string())?;
    manifest.validate()?;
    Ok(manifest)
}

#[cfg(test)]
#[path = "catalog_tests.rs"]
mod tests;
