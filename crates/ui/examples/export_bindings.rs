//! Generates a Rust binding module from an authored COM JSON document for application integration.
use neocogi_ui::document::Document;

/// Accepts one source path and writes only generated code to stdout for explicit redirection.
fn main() -> Result<(), String> {
    let path = std::env::args_os().nth(1).ok_or("Usage: export_bindings document.ui.json")?;
    let formats = neocogi_ui::serialization::Formats::new(neocogi_com_serialization::factory().as_com_ref()).map_err(|error| error.to_string())?;
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    print!("{}", Document::from_json(&formats, &bytes)?.rust_bindings(&formats)?);
    Ok(())
}
