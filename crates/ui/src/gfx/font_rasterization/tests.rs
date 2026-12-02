//! Exercise the generated rasterizer and sheet ABI with independently owned outputs.
use super::*;
use neocogi_com_sdk::NcOutputBuffer;
use neocogi_platform_contracts::render::abi::rgba_bytes;

const REGULAR: &[u8] = include_bytes!("../../../tests/package-inputs/assets/NORMAL.ttf");
const BOLD: &[u8] = include_bytes!("../../../tests/package-inputs/assets/BOLD.ttf");
const SPECIMEN: &[u8] = b"The quick brown fox jumps over the lazy dog.";
const PANE: Size = Size { width: 480, height: 72 };
const PIXELS: f32 = 16. * 96. / 72.;

/// Assembles the two bundled TrueType faces into one collection for index verification.
fn collection() -> Vec<u8> {
    let mut collection = b"ttcf\0\x01\0\0\0\0\0\x02\0\0\0\0\0\0\0\0".to_vec();
    for (index, face) in [REGULAR, BOLD].into_iter().enumerate() {
        collection.resize(collection.len().next_multiple_of(4), 0);
        let start = collection.len();
        collection[12 + index * 4..16 + index * 4].copy_from_slice(&(start as u32).to_be_bytes());
        collection.extend_from_slice(face);
        let tables = u16::from_be_bytes([face[4], face[5]]);
        // Table directories address the complete collection.
        for table in 0..usize::from(tables) {
            let field = start + 20 + table * 16;
            let offset = u32::from_be_bytes(collection[field..field + 4].try_into().unwrap());
            collection[field..field + 4].copy_from_slice(&(offset + start as u32).to_be_bytes());
        }
    }
    collection
}

/// Uses one successful ABI call and returns the caller-owned coverage.
fn preview(service: &ComPtr<IFontRasterizerAbi, ThreadSafe>, bytes: &[u8], index: u32, pixels: f32, size: Size) -> Vec<u8> {
    let mut output = NcOutputBuffer::new();
    service
        .preview(
            NcCopyFromBufferOffset::new(0, bytes),
            index,
            pixels,
            size,
            NcCopyFromBufferOffset::new(0, SPECIMEN),
            output.output(0, (size.width * size.height) as usize),
        )
        .unwrap();
    assert_eq!(output.len(), (size.width * size.height) as usize);
    output.into_vec()
}

#[test]
fn shared_worker_renders_exact_collection_faces_and_fractional_sizes() {
    let factory = crate::gfx::factory().unwrap();
    let service = factory.font_rasterizer().unwrap();
    drop(factory);
    std::thread::spawn(move || {
        let fonts = collection();
        let regular = preview(&service, &fonts, 0, PIXELS, PANE);
        let bold = preview(&service, &fonts, 1, PIXELS, PANE);
        assert_eq!(regular, preview(&service, REGULAR, 0, PIXELS, PANE));
        assert_eq!(bold, preview(&service, BOLD, 0, PIXELS, PANE));
        assert_ne!(regular, bold);
        assert_ne!(regular, preview(&service, REGULAR, 0, PIXELS.floor(), PANE));
        let small = Size { width: 16, height: 16 };
        assert!(preview(&service, REGULAR, 0, MAX_PIXELS, small).iter().any(|&alpha| alpha != 0));

        let indexed = service.latin_sheet(NcCopyFromBufferOffset::new(0, &fonts), 1, PIXELS).unwrap();
        drop(fonts);
        let standalone = service.latin_sheet(NcCopyFromBufferOffset::new(0, BOLD), 0, PIXELS).unwrap();
        let info = indexed.info().unwrap();
        assert_eq!(info, standalone.info().unwrap());
        assert!((0..=info.line_height).contains(&info.baseline));
        let mut glyphs = NcOutputBuffer::new();
        let mut expected = NcOutputBuffer::new();
        indexed.glyphs(glyphs.output(0, info.glyph_count as usize)).unwrap();
        standalone.glyphs(expected.output(0, info.glyph_count as usize)).unwrap();
        assert_eq!(glyphs.as_slice(), expected.as_slice());
        assert!(glyphs.windows(2).all(|pair| pair[0].scalar < pair[1].scalar));
        assert!(glyphs.iter().any(|glyph| glyph.scalar == u32::from('é') && glyph.rect.width > 0));
        let mut actual_pixels = NcOutputBuffer::new();
        let mut expected_pixels = NcOutputBuffer::new();
        let bytes = rgba_bytes(info.size).unwrap();
        indexed.pixels(actual_pixels.output(0, bytes)).unwrap();
        standalone.pixels(expected_pixels.output(0, bytes)).unwrap();
        assert_eq!(actual_pixels.as_slice(), expected_pixels.as_slice());
        assert!(actual_pixels.as_chunks::<4>().0.iter().any(|pixel| pixel[3] > 0));
        assert_eq!(indexed.glyphs(glyphs.output(1, info.glyph_count as usize)), Err(NC_E_INVALID_ARG));
        assert!(glyphs.is_empty());
    })
    .join()
    .unwrap();
}

#[test]
fn invalid_inputs_leave_no_published_preview() {
    let service = crate::gfx::factory().unwrap().font_rasterizer().unwrap();
    let count = (PANE.width * PANE.height) as usize;
    let mut output = NcOutputBuffer::new();
    service
        .preview(
            NcCopyFromBufferOffset::new(0, REGULAR),
            0,
            PIXELS,
            PANE,
            NcCopyFromBufferOffset::new(0, SPECIMEN),
            output.output(0, count),
        )
        .unwrap();
    for (offset, face, size, pixels, text, capacity) in [
        (1, 0, PANE, PIXELS, SPECIMEN, count),
        (0, 2, PANE, PIXELS, SPECIMEN, count),
        (0, 0, Size { width: 513, height: PANE.height }, PIXELS, SPECIMEN, count),
        (0, 0, PANE, f32::NAN, SPECIMEN, count),
        (0, 0, PANE, PIXELS, &[0xff][..], count),
        (0, 0, PANE, PIXELS, SPECIMEN, count - 1),
    ] {
        assert_eq!(
            service.preview(
                NcCopyFromBufferOffset::new(offset, REGULAR),
                face,
                pixels,
                size,
                NcCopyFromBufferOffset::new(0, text),
                output.output(0, capacity),
            ),
            Err(NC_E_INVALID_ARG)
        );
        assert!(output.is_empty());
    }
    assert!(matches!(
        service.latin_sheet(NcCopyFromBufferOffset::new(0, &[]), 0, PIXELS),
        Err(NC_E_INVALID_ARG)
    ));
}
