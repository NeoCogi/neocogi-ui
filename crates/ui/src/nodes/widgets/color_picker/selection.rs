//! Straight sRGB color and continuous selector coordinates.

/// One draft color. HSV retains gesture intent even at the black and gray boundaries.
#[derive(Clone, Copy)]
pub(super) struct Draft {
    /// Canonical straight RGBA, including RGB when alpha is zero.
    pub(super) rgba: [u8; 4],
    /// Unit position on the hue strip. Both endpoints are red.
    pub(super) hue: f32,
    /// Unit saturation along the plane's horizontal axis.
    pub(super) saturation: f32,
    /// Unit value along the plane's vertical axis, measured from black.
    pub(super) value: f32,
    /// Whether the current hex textbox is a valid candidate for Apply.
    pub(super) valid_hex: bool,
}

impl Draft {
    /// Seeds an achromatic color with zero latent hue and saturation.
    pub(super) fn new(rgba: u32) -> Self {
        let mut draft = Self { rgba: [0; 4], hue: 0., saturation: 0., value: 0., valid_hex: true };
        draft.seed(rgba);
        draft
    }

    /// Projects exact incoming RGB bytes to HSV, preserving undefined coordinates.
    pub(super) fn seed(&mut self, rgba: u32) {
        self.rgba = rgba.to_le_bytes();
        let [r, g, b, _] = self.rgba.map(|value| f32::from(value) / 255.);
        let max = r.max(g).max(b);
        let delta = max - r.min(g).min(b);
        self.value = max;
        if max > 0. {
            self.saturation = delta / max;
        }
        if delta > 0. {
            let sector = if max == r { (g - b) / delta } else if max == g { 2. + (b - r) / delta } else { 4. + (r - g) / delta };
            self.hue = (sector / 6.).rem_euclid(1.);
        }
        self.valid_hex = true;
    }

    /// Quantizes only RGB after a visual hue or plane adjustment.
    pub(super) fn recolor(&mut self) {
        let hue = hue_rgb(self.hue);
        for (component, hue_component) in self.rgba[..3].iter_mut().zip(hue) {
            let rgb = self.value * (1. - self.saturation + self.saturation * hue_component);
            *component = (rgb * 255.).round() as u8;
        }
        self.valid_hex = true;
    }

    /// Formats the current value canonically, omitting an opaque alpha byte.
    pub(super) fn hex(self) -> String {
        let [r, g, b, a] = self.rgba;
        if a == 255 { format!("#{r:02X}{g:02X}{b:02X}") } else { format!("#{r:02X}{g:02X}{b:02X}{a:02X}") }
    }
}

/// Returns the sRGB channels at full saturation and value for one turn around the hue strip.
pub(super) fn hue_rgb(hue: f32) -> [f32; 3] {
    let sector = hue.rem_euclid(1.) * 6.;
    let rising = sector.fract();
    let falling = 1. - rising;
    match sector as u8 {
        0 => [1., rising, 0.],
        1 => [falling, 1., 0.],
        2 => [0., 1., rising],
        3 => [0., falling, 1.],
        4 => [rising, 0., 1.],
        _ => [1., 0., falling],
    }
}

/// Accepts only complete RGB or RGBA hex text. Six digits mean opaque.
pub(super) fn parse_hex(text: &str) -> Option<u32> {
    let bytes = text.strip_prefix('#').unwrap_or(text).as_bytes();
    if !matches!(bytes.len(), 6 | 8) || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let [mut r, mut g, mut b, mut a] = [0, 0, 0, 255];
    for (pair, channel) in bytes.as_chunks::<2>().0.iter().zip([&mut r, &mut g, &mut b, &mut a]) {
        *channel = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(u32::from_le_bytes([r, g, b, a]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The displayed, selected and typed colors share the straight byte convention.
    #[test]
    fn color_picker_hex_and_hsv_preserve_exact_color() {
        let transparent = u32::from_le_bytes([0xfe, 0xdc, 0xba, 0]);
        assert_eq!(parse_hex("#fedcba00"), Some(transparent));
        assert_eq!(parse_hex("#123456"), Some(u32::from_le_bytes([0x12, 0x34, 0x56, 255])));
        for invalid in ["", "#abc", "#-1234567", "#G01111", "😀abc", " 123456"] {
            assert_eq!(parse_hex(invalid), None);
        }
        let mut draft = Draft::new(transparent);
        assert_eq!(draft.hex(), "#FEDCBA00");
        draft.recolor();
        assert_eq!(u32::from_le_bytes(draft.rgba), transparent);
        draft.hue = 0.;
        draft.saturation = 0.5;
        draft.value = 0.5;
        draft.recolor();
        assert_eq!(draft.rgba, [128, 64, 64, 0]);
        draft.seed(0);
        assert_eq!((draft.saturation, draft.value), (0.5, 0.));
        assert_eq!(hue_rgb(0.), hue_rgb(1.));
    }
}
