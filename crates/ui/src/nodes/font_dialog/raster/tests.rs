//! Exact face and size checks for the CPU work behind the packaged chooser.
use super::*;
use neocogi_ui_contracts::Size;

const REGULAR: &[u8] = include_bytes!("../../../../tests/package-inputs/assets/NORMAL.ttf");
const BOLD: &[u8] = include_bytes!("../../../../tests/package-inputs/assets/BOLD.ttf");
const SPECIMEN: &str = "The quick brown fox jumps over the lazy dog.";
const PANE: Size = Size { width: 480, height: 72 };
const PIXELS: f32 = 16. * 96. / 72.;

/// Relocates the two bundled TrueType directories into one collection.
fn collection() -> Vec<u8> {
    let mut bytes = b"ttcf\0\x01\0\0\0\0\0\x02\0\0\0\0\0\0\0\0".to_vec();
    for (index, face) in [REGULAR, BOLD].into_iter().enumerate() {
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        let start = bytes.len();
        bytes[12 + index * 4..16 + index * 4].copy_from_slice(&(start as u32).to_be_bytes());
        bytes.extend_from_slice(face);
        let tables = u16::from_be_bytes([face[4], face[5]]);
        for table in 0..usize::from(tables) {
            let field = start + 20 + table * 16;
            let offset = u32::from_be_bytes(bytes[field..field + 4].try_into().unwrap());
            bytes[field..field + 4].copy_from_slice(&(offset + start as u32).to_be_bytes());
        }
    }
    bytes
}

#[test]
fn collection_faces_and_fractional_sizes_reach_preview_and_writer() {
    let bytes = collection();
    let regular = load(&bytes, 0, PIXELS).unwrap();
    let bold = load(&bytes, 1, PIXELS).unwrap();
    let standalone = load(BOLD, 0, PIXELS).unwrap();
    let preview = |font, px| preview::rasterize(font, px, PANE, SPECIMEN).unwrap();
    assert_ne!(preview(&regular, PIXELS), preview(&bold, PIXELS));
    assert_eq!(preview(&bold, PIXELS), preview(&standalone, PIXELS));
    assert_ne!(preview(&regular, PIXELS), preview(&regular, PIXELS.floor()));

    let indexed = sheet::rasterize(&bold, PIXELS).unwrap();
    let expected = sheet::rasterize(&standalone, PIXELS).unwrap();
    assert_eq!(indexed.size, expected.size);
    assert_eq!(indexed.metrics, expected.metrics);
    assert_eq!(indexed.glyphs, expected.glyphs);
    assert_eq!(indexed.pixels, expected.pixels);
    assert!(indexed.glyphs.iter().any(|glyph| glyph.scalar == u32::from('é') && glyph.rect.width > 0));
    let tiny = Size { width: 16, height: 16 };
    assert!(preview::rasterize(&regular, MAX_PIXELS, tiny, SPECIMEN).unwrap().iter().any(|&alpha| alpha > 0));

    assert!(load(&bytes, 2, PIXELS).is_err());
    assert!(load(REGULAR, 0, f32::NAN).is_err());
}
