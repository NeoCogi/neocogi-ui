//! Original Windows 95 combo arrow mask, authored at its native seven-by-four pixel size.
use std::{error::Error, fs::File, io::BufWriter, path::PathBuf};

/// White mask pixels take their final normal/disabled color from the combo-indicator role.
fn arrow_pixels() -> [u8; 7 * 4 * 4] {
    let mut pixels = [0; 7 * 4 * 4];
    for y in 0..4 {
        for x in y..7 - y {
            let offset = (y * 7 + x) * 4;
            pixels[offset..offset + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    pixels
}

/// Writes the native mask without rescaling or copying artwork from a reference screenshot.
fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--output-dir")) {
        return Err("usage: neocogi-windows-95-combo-export --output-dir <existing-directory>".into());
    }
    let directory = PathBuf::from(args.next().ok_or("--output-dir requires a directory")?);
    if args.next().is_some() || !directory.is_dir() {
        return Err("provide one existing output directory".into());
    }
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(directory.join("icon-expand-down.png"))?), 7, 4);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&arrow_pixels())?;
    Ok(())
}
