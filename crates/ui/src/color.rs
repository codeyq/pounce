//! UI colors: sRGB-encoded, straight alpha, extended range (values below 0 or above 1 reach wide gamut and EDR).

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}
pub const fn rgb(hex: u32) -> Color {
    Color::hex(hex)
}
/// 0xRRGGBB with separate alpha 0..1.
pub const fn rgba(hex: u32, a: f32) -> Color {
    let c = Color::hex(hex);
    Color { a, ..c }
}
impl Color {
    pub const CLEAR: Color = Color { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    pub const WHITE: Color = Color::gray(1.0);
    pub const BLACK: Color = Color::gray(0.0);
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Color {
        Color { r, g, b, a }
    }
    /// 0xRRGGBB.
    pub const fn hex(h: u32) -> Color {
        Color { r: (h >> 16 & 255) as f32 / 255.0, g: (h >> 8 & 255) as f32 / 255.0, b: (h & 255) as f32 / 255.0, a: 1.0 }
    }
    pub const fn gray(v: f32) -> Color {
        Color { r: v, g: v, b: v, a: 1.0 }
    }
    pub const fn white(a: f32) -> Color {
        Color { r: 1.0, g: 1.0, b: 1.0, a }
    }
    pub const fn black(a: f32) -> Color {
        Color { r: 0.0, g: 0.0, b: 0.0, a }
    }
    pub const fn alpha(self, a: f32) -> Color {
        Color { a, ..self }
    }
    /// Multiply alpha.
    pub fn fade(self, k: f32) -> Color {
        Color { a: self.a * k, ..self }
    }
    pub fn mix(self, o: Color, t: f32) -> Color {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Color { r: l(self.r, o.r), g: l(self.g, o.g), b: l(self.b, o.b), a: l(self.a, o.a) }
    }
    /// Composite self over an opaque background.
    pub fn over(self, bg: Color) -> Color {
        bg.mix(self.alpha(1.0), self.a).alpha(1.0)
    }
    pub fn lum(self) -> f32 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }
    pub fn is_clear(self) -> bool {
        self.a <= 0.0
    }
    /// Readable ink for text on top of this color.
    pub fn ink(self) -> Color {
        if self.contrast(Color::BLACK) >= self.contrast(Color::WHITE) { Color::gray(0.06) } else { Color::WHITE }
    }
    /// WCAG contrast ratio.
    pub fn contrast(self, o: Color) -> f32 {
        let l = |c: Color| {
            let f = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
            0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
        };
        let (a, b) = (l(self) + 0.05, l(o) + 0.05);
        if a > b { a / b } else { b / a }
    }
    /// h, s, v in 0..1.
    pub fn from_hsv(h: f32, s: f32, v: f32) -> Color {
        let h = h.rem_euclid(1.0) * 6.0;
        let f = |n: f32| {
            let k = (n + h).rem_euclid(6.0);
            v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
        };
        Color { r: f(5.0), g: f(3.0), b: f(1.0), a: 1.0 }
    }
    pub fn to_hsv(self) -> [f32; 3] {
        let (mx, mn) = (self.r.max(self.g).max(self.b), self.r.min(self.g).min(self.b));
        let d = mx - mn;
        if d <= 0.0 {
            return [0.0, 0.0, mx];
        }
        let h = if mx == self.r {
            ((self.g - self.b) / d).rem_euclid(6.0)
        } else if mx == self.g {
            (self.b - self.r) / d + 2.0
        } else {
            (self.r - self.g) / d + 4.0
        };
        [h / 6.0, if mx > 0.0 { d / mx } else { 0.0 }, mx]
    }
    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
    pub fn from_array(c: [f32; 4]) -> Color {
        Color { r: c[0], g: c[1], b: c[2], a: c[3] }
    }
    /// "RRGGBB" (or "RRGGBBAA" when translucent), clamped to 0..1.
    pub fn to_hex(self) -> String {
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        if self.a >= 1.0 {
            format!("{:02X}{:02X}{:02X}", q(self.r), q(self.g), q(self.b))
        } else {
            format!("{:02X}{:02X}{:02X}{:02X}", q(self.r), q(self.g), q(self.b), q(self.a))
        }
    }
    /// "#rgb", "#rrggbb", "rrggbbaa".
    pub fn parse_hex(s: &str) -> Option<Color> {
        // (a Chinese keyboard makes full-width characters, G-43)
        let s: String = s.trim().chars().map(|c| if ('！'..='～').contains(&c) { char::from_u32(c as u32 - 0xfee0).unwrap_or(c) } else { c }).collect();
        let s = s.trim_start_matches('#');
        if !s.bytes().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        let v = u32::from_str_radix(s, 16).ok()?;
        Some(match s.len() {
            3 => Color::hex((((v >> 8) & 15) * 0x110000) | (((v >> 4) & 15) * 0x1100) | ((v & 15) * 0x11)),
            6 => Color::hex(v),
            8 => Color { a: (v & 255) as f32 / 255.0, ..Color::hex(v >> 8) },
            _ => return None,
        })
    }
    /// Half-float RGBA for the GPU.
    pub(crate) fn half(self) -> [u16; 4] {
        [f16(self.r), f16(self.g), f16(self.b), f16(self.a)]
    }
}
/// f32 → IEEE half, clamped to the finite range.
pub(crate) fn f16(x: f32) -> u16 {
    let b = x.to_bits();
    let s = (b >> 16 & 0x8000) as u16;
    let a = b & 0x7fff_ffff;
    if a >= 0x477f_e000 {
        s | 0x7bff
    } else if a < 0x3880_0000 {
        s | (f32::from_bits(a) * 16_777_216.0 + 0.5) as u16
    } else {
        s | ((a - 0x3800_0000 + 0x1000) >> 13) as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hex_and_hsv() {
        assert_eq!(Color::hex(0x1e2d3c).to_hex(), "1E2D3C");
        assert_eq!(Color::parse_hex("#fff").unwrap(), Color::WHITE);
        assert_eq!(Color::parse_hex("11223344").unwrap().to_hex(), "11223344");
        assert!(Color::parse_hex("#12345").is_none() && Color::parse_hex("xyz").is_none());
        for h in [0xff0000u32, 0x00ff00, 0x3366cc, 0x808080, 0xd4da5b] {
            let c = Color::hex(h);
            let [a, b, v] = c.to_hsv();
            assert_eq!(Color::from_hsv(a, b, v).to_hex(), c.to_hex());
        }
    }
    #[test]
    fn half_floats() {
        for (v, h) in [(0.0, 0u16), (1.0, 0x3c00), (0.5, 0x3800), (-2.0, 0xc000), (65504.0, 0x7bff), (1e9, 0x7bff)] {
            assert_eq!(f16(v), h, "{v}");
        }
        assert_eq!(f16(1.0 / 255.0), 0x1c04);
    }
}
