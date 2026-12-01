//! Low-chroma reference ramps for hue curves, qualifiers and wheels (C-27, C-30, C-31): Y' 0.55, |C| 0.14.
use crate::color::Color;
use crate::core::Ui;
use pn_base::Rect;

const Y: f32 = 0.55;
const C: f32 = 0.14;
/// Lightest grey of a ramp (#8A).
const GREY: f32 = 138.0 / 255.0;

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Ramp {
    /// HSV hue order, red at 0.
    Hue,
    /// Black to a middle grey: white would be the brightest thing beside the picture.
    Grey,
    /// Grey to chroma at a hue (0..1).
    Chroma(f32),
    /// Black to a color.
    To(Color),
}
/// Low-chroma color of an HSV hue (0..1).
pub fn hue_color(h: f32) -> Color {
    chroma_color(h, 1.0)
}
fn chroma_color(h: f32, k: f32) -> Color {
    let c = Color::from_hsv(h.rem_euclid(1.0), 1.0, 1.0);
    let y = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let (cb, cr) = ((c.b - y) / 1.8556, (c.r - y) / 1.5748);
    let s = C * k / (cb * cb + cr * cr).sqrt().max(1e-6);
    let (cb, cr) = (cb * s, cr * s);
    Color { r: Y + 1.5748 * cr, g: Y - 0.1873 * cb - 0.4681 * cr, b: Y + 1.8556 * cb, a: 1.0 }
}
impl Ramp {
    pub fn color(self, t: f32) -> Color {
        match self {
            Ramp::Hue => hue_color(t),
            Ramp::Grey => Color { r: t * GREY, g: t * GREY, b: t * GREY, a: 1.0 },
            Ramp::Chroma(h) => chroma_color(h, t),
            Ramp::To(c) => Color { r: c.r * t, g: c.g * t, b: c.b * t, a: 1.0 },
        }
    }
    pub fn paint(self, ui: &mut Ui, r: Rect, radius: f32, vertical: bool) {
        let n = if self == Ramp::Hue { 24 } else { 1 };
        let stops: Vec<(f32, Color)> = (0..=n).map(|i| (i as f32 / n as f32, self.color(i as f32 / n as f32))).collect();
        ui.draw.gradient(r, radius, vertical, &stops);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ramps_have_constant_luma() {
        for i in 0..24 {
            let c = hue_color(i as f32 / 24.0);
            let y = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
            assert!((y - Y).abs() < 2e-3, "{i} {y}");
        }
        // Red is red.
        let c = hue_color(0.0);
        assert!(c.r > c.g && c.r > c.b);
        assert_eq!(Ramp::Grey.color(1.0).r, GREY);
    }
}
