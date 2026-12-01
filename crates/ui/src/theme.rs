//! Design tokens of docs/design/ui-spec.md section 2. Names follow the spec: `bg.panel` is `bg_panel`, `text.1` is `text_1`.
use crate::color::{Color, rgb, rgba};
use crate::core::anim::Motion;
use crate::render::Shadow;
use crate::text::{Family, Font};
use std::sync::OnceLock;

macro_rules! theme {
    ($( $(#[$m:meta])* $name:ident = $val:expr ),* $(,)?) => {
        /// All colors of the interface. Get one with `Theme::get`; `ui.theme` holds the current one.
        #[derive(Clone, Debug, PartialEq)]
        pub struct Theme { $( $(#[$m])* pub $name: Color, )* }
        impl Theme {
            fn base() -> Theme { Theme { $( $name: $val, )* } }
            /// (token name with underscores, color) of every token.
            pub fn tokens(&self) -> Vec<(&'static str, Color)> { vec![ $( (stringify!($name), self.$name), )* ] }
        }
    };
}
theme! {
    // 2.2 surfaces
    bg_black = rgb(0x000000),
    bg_scope = rgb(0x0A0A0A),
    bg_app = rgb(0x0E0E0E),
    bg_well = rgb(0x141414),
    bg_surround = rgb(0x161616),
    bg_pressed = rgb(0x181818),
    bg_lane = rgb(0x1A1A1A),
    bg_panel = rgb(0x1E1E1E),
    bg_stripe = rgb(0x222222),
    bg_header = rgb(0x242424),
    bg_popover = rgb(0x282828),
    bg_raised = rgb(0x2B2B2B),
    bg_sel_dim = rgb(0x303030),
    bg_hover = rgb(0x363636),
    bg_sel = rgb(0x3E3E3E),
    bg_on = rgb(0x484848),
    surround_10 = rgb(0x595959),
    surround_18 = rgb(0x767676),
    // 2.3 lines
    line_gap = rgb(0x0E0E0E),
    line_soft = rgb(0x2A2A2A),
    line_firm = rgb(0x404040),
    line_strong = rgb(0x6A6A6A),
    fill_rest = rgb(0x8A8A8A),
    scroll_rest = rgb(0x5A5A5A),
    scroll_hover = rgb(0x7A7A7A),
    hist_fill = rgb(0x262626),
    spec_fill = rgb(0x202020),
    resp_fill = rgb(0x2A2A2A),
    // 2.4 text
    text_1 = rgb(0xEAEAEA),
    text_2 = rgb(0xBDBDBD),
    text_3 = rgb(0x9A9A9A),
    text_4 = rgb(0x757575),
    text_inv = rgb(0x141414),
    // 2.5 accent
    accent = rgb(0xD4DA5B),
    accent_hi = rgb(0xE6EB8C),
    accent_lo = rgb(0xA9AE46),
    accent_dim = rgb(0x858A44),
    /// Accent 12 % on bg.panel.
    accent_12 = rgb(0x343525),
    /// Accent 24 % on bg.panel: drop targets, text selection.
    accent_24 = rgb(0x4A4B2D),
    // 2.6 selection
    sel_edge = rgb(0xF2F2F2),
    sel_fill = rgb(0xE2E2E2),
    // 2.7 semantic
    ok = rgb(0x5DBB92),
    warn = rgb(0xF0A13C),
    err = rgb(0xF2695F),
    info = rgb(0x8FB2D0),
    ok_wash = rgb(0x304039),
    warn_wash = rgb(0x483B2B),
    err_wash = rgb(0x483231),
    info_wash = rgb(0x383E43),
    // 2.10 channels
    ch_y = rgb(0xDADADA),
    ch_r = rgb(0xF86B62),
    ch_g = rgb(0x5BCD72),
    ch_b = rgb(0x5D9BF7),
    ch_c = rgb(0x5AC7D2),
    ch_m = rgb(0xCD7DCA),
    ch_ye = rgb(0xE7BF57),
    // 2.11 graticule
    grat_2 = rgb(0x2E2E2E),
    grat_1 = rgb(0x4E4E4E),
    grat_text = rgb(0x9A9A9A),
    grat_limit = rgb(0xB07A34),
    grat_skin = rgb(0xB08C76),
    grat_ref = rgb(0x7D7D7D),
    // 2.12 meters
    meter_lo = rgb(0x6FA58A),
    meter_mid = rgb(0xD3B64C),
    meter_hi = rgb(0xEA8C3C),
    meter_clip = rgb(0xF2564B),
    meter_hold = rgb(0xF2F2F2),
    meter_lo_dim = rgb(0x425F50),
    meter_mid_dim = rgb(0x79692E),
    meter_hi_dim = rgb(0x855226),
    meter_clip_dim = rgb(0x8A342E),
    // 2.13 on-screen controls
    osc_line = rgb(0xF2F2F2),
    osc_casing = rgba(0x000000, 0.7),
    osc_guide = rgba(0xF2F2F2, 0.55),
    osc_mask = rgba(0x000000, 0.5),
    // translucent overlays used by several components
    scrim = rgba(0x000000, 0.5),
    plate = rgba(0x000000, 0.6),
    plate_drag = rgba(0x000000, 0.75),
    swatch_edge = rgba(0xFFFFFF, 0.1),
    checker_0 = rgb(0x767676),
    checker_1 = rgb(0x595959),
}

/// Colors of one clip type (2.8).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ClipColors {
    pub head: Color,
    pub body: Color,
    pub edge: Color,
    pub ink: Color,
}
const fn clip(h: u32, b: u32, e: u32, i: u32) -> ClipColors {
    ClipColors { head: rgb(h), body: rgb(b), edge: rgb(e), ink: rgb(i) }
}
pub const CLIP_VIDEO: ClipColors = clip(0x566984, 0x3B4A60, 0x788CA9, 0xA8C0E2);
pub const CLIP_AUDIO: ClipColors = clip(0x374E42, 0x1E3027, 0x587063, 0xA7C7B5);
pub const CLIP_TITLE: ClipColors = clip(0x5C4E60, 0x3D3240, 0x7F7083, 0xC9B6CF);
pub const CLIP_GENERATOR: ClipColors = clip(0x534022, 0x33250C, 0x756142, 0xD2BA96);
pub const CLIP_ADJUSTMENT: ClipColors = clip(0x676767, 0x494949, 0x8A8A8A, 0xBEBEBE);
pub const CLIP_COMPOUND: ClipColors = clip(0x815D4C, 0x5D4033, 0xA6806E, 0xDDB4A0);
pub const CLIP_MULTICAM: ClipColors = clip(0x1D4446, 0x0B2C2E, 0x3E6567, 0x96C9CB);
pub const CLIP_SUBTITLE: ClipColors = clip(0x3C3C5A, 0x24233B, 0x5C5D7D, 0xB8BAE1);

/// User label (2.9).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LabelColor {
    pub id: &'static str,
    pub zh: &'static str,
    pub en: &'static str,
    pub chip: Color,
    pub head: Color,
}
const fn lab(id: &'static str, zh: &'static str, en: &'static str, c: u32, h: u32) -> LabelColor {
    LabelColor { id, zh, en, chip: rgb(c), head: rgb(h) }
}
pub const LABELS: [LabelColor; 16] = [
    lab("orange", "橙", "Orange", 0xF18336, 0x85573A),
    lab("apricot", "杏", "Apricot", 0xEAAF8B, 0x7B5B48),
    lab("yellow", "黄", "Yellow", 0xF0C13E, 0x75612D),
    lab("lime", "青柠", "Lime", 0x8ED55C, 0x516D40),
    lab("olive", "橄榄", "Olive", 0x888C40, 0x4E5028),
    lab("green", "绿", "Green", 0x53AF65, 0x3F6945),
    lab("teal", "青", "Teal", 0x42B2AE, 0x356E6C),
    lab("navy", "藏青", "Navy", 0x466FBD, 0x364D76),
    lab("blue", "蓝", "Blue", 0x50A2E3, 0x396588),
    lab("purple", "紫", "Purple", 0x8E5EC7, 0x55426F),
    lab("violet", "紫罗兰", "Violet", 0xAC9EEB, 0x645C86),
    lab("pink", "粉", "Pink", 0xEF93BC, 0x835267),
    lab("tan", "棕黄", "Tan", 0xB19367, 0x6B5B43),
    lab("beige", "米", "Beige", 0xDDD0B0, 0x6A6352),
    lab("brown", "棕", "Brown", 0xAB7145, 0x65452E),
    lab("chocolate", "巧克力", "Chocolate", 0x886154, 0x5D4740),
];

/// Variant of the theme.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeOpts {
    /// Grey accent (1.3).
    pub neutral: bool,
    /// Increased contrast (8.1).
    pub contrast: bool,
    /// The window is not active: accent becomes accent.lo.
    pub inactive: bool,
}
impl Theme {
    pub fn get(o: ThemeOpts) -> &'static Theme {
        static ALL: OnceLock<[Theme; 8]> = OnceLock::new();
        let all = ALL.get_or_init(|| {
            std::array::from_fn(|i| Theme::make(ThemeOpts { neutral: i & 1 != 0, contrast: i & 2 != 0, inactive: i & 4 != 0 }))
        });
        &all[o.neutral as usize | (o.contrast as usize) << 1 | (o.inactive as usize) << 2]
    }
    fn make(o: ThemeOpts) -> Theme {
        let mut t = Theme::base();
        if o.neutral {
            t.accent = rgb(0xDADADA);
            t.accent_hi = rgb(0xF2F2F2);
            t.accent_lo = rgb(0xB4B4B4);
            t.accent_dim = rgb(0x8C8C8C);
            t.accent_12 = rgb(0x353535);
            t.accent_24 = rgb(0x4B4B4B);
        }
        if o.contrast {
            t.line_soft = rgb(0x3C3C3C);
            t.line_firm = rgb(0x6A6A6A);
            t.line_strong = rgb(0x9A9A9A);
            t.text_3 = rgb(0xBDBDBD);
            t.text_4 = rgb(0x9A9A9A);
        }
        if o.inactive {
            t.accent = t.accent_lo;
        }
        t
    }
    /// One text level brighter: text on hover, selection and engaged fills (2.4 promotion rule).
    pub fn promote(&self, c: Color) -> Color {
        if c == self.text_2 || c == self.text_1 {
            self.text_1
        } else if c == self.text_3 {
            self.text_2
        } else if c == self.text_4 {
            self.text_3
        } else if c == self.accent {
            self.accent_hi
        } else {
            c
        }
    }
    pub fn promote_if(&self, c: Color, on: bool) -> Color {
        if on { self.promote(c) } else { c }
    }
    /// Flattened semantic wash for banners and badges.
    pub fn wash(&self, semantic: Color) -> Color {
        if semantic == self.ok {
            self.ok_wash
        } else if semantic == self.warn {
            self.warn_wash
        } else if semantic == self.err {
            self.err_wash
        } else {
            self.info_wash
        }
    }
}

// ------------------------------------------------------------------ 2.14 motion
/// Hover fill and focus ring leaving.
pub const M_OUT: Motion = Motion::Linear(0.080);
/// Menus, popovers, tooltips appearing.
pub const M_POP: Motion = Motion::Curve(0.090, [0.16, 1.0, 0.3, 1.0]);
pub const M_PUPIL: Motion = Motion::Curve(0.120, [0.16, 1.0, 0.3, 1.0]);
pub const M_SHEET: Motion = Motion::Curve(0.160, [0.16, 1.0, 0.3, 1.0]);
pub const M_LEAVE: Motion = Motion::Curve(0.090, [0.4, 0.0, 1.0, 1.0]);
pub const M_SCROLL: Motion = Motion::Curve(0.160, [0.16, 1.0, 0.3, 1.0]);
pub const M_SETTLE: Motion = Motion::Curve(0.140, [0.16, 1.0, 0.3, 1.0]);

// ------------------------------------------------------------------ 2.15 typography
const fn t(size: f32, lh: f32, bl: f32, weight: u16) -> Font {
    Font { family: Family::Ui, size, weight, tab: false, colon: false, tracking: 0.0, lh, bl }
}
const fn n(size: f32, lh: f32, bl: f32) -> Font {
    Font { family: Family::Ui, size, weight: 500, tab: true, colon: true, tracking: 0.0, lh, bl }
}
/// Badges, ruler labels, captions.
pub const T10: Font = t(10.0, 14.0, 11.0, 400);
/// Body: labels, values, menus, buttons, list rows.
pub const T11: Font = t(11.0, 16.0, 12.0, 400);
pub const T12: Font = t(12.0, 16.0, 12.5, 400);
pub const T13: Font = t(13.0, 18.0, 14.0, 600);
pub const T15: Font = t(15.0, 20.0, 15.5, 600);
pub const T20: Font = t(20.0, 26.0, 20.5, 600);
/// Numbers: tabular figures, centered colons.
pub const N10: Font = n(10.0, 14.0, 11.0);
pub const N11: Font = n(11.0, 16.0, 12.0);
pub const N13: Font = n(13.0, 18.0, 14.0);
pub const N18: Font = n(18.0, 24.0, 18.5);
pub const N28: Font = n(28.0, 34.0, 27.5);
/// Code, logs, paths in error details.
pub const MONO: Font = Font { family: Family::Mono, ..T11 };

// ------------------------------------------------------------------ 2.16 radii and elevation
pub const R2: f32 = 2.0;
pub const R3: f32 = 3.0;
pub const R4: f32 = 4.0;
pub const R6: f32 = 6.0;
pub const R10: f32 = 10.0;
pub const E1: Shadow = Shadow { dx: 0.0, dy: 4.0, blur: 16.0, spread: 0.0, color: Color::black(0.45) };
pub const E2: Shadow = Shadow { dx: 0.0, dy: 12.0, blur: 40.0, spread: 0.0, color: Color::black(0.55) };
pub const E3: Shadow = Shadow { dx: 0.0, dy: 6.0, blur: 12.0, spread: 0.0, color: Color::black(0.40) };

// ------------------------------------------------------------------ 2.17 dimensions
pub mod dim {
    pub const TOP: f32 = 40.0;
    pub const BOTTOM: f32 = 30.0;
    pub const GUTTER: f32 = 1.0;
    pub const HEADER: f32 = 28.0;
    pub const TOOL: f32 = 36.0;
    pub const ROW: f32 = 24.0;
    pub const ROW_S: f32 = 20.0;
    pub const ROW_L: f32 = 32.0;
    pub const CTL_S: f32 = 18.0;
    pub const CTL: f32 = 22.0;
    pub const CTL_L: f32 = 28.0;
    pub const RULER: f32 = 28.0;
    pub const OVERVIEW: f32 = 18.0;
    pub const TIP: f32 = 22.0;
    /// Panel content padding.
    pub const PAD: f32 = 10.0;
    pub const PAD_V: f32 = 8.0;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neutral_greys_and_contrast() {
        let t = Theme::get(ThemeOpts::default());
        for (n, c) in t.tokens() {
            if n.starts_with("bg_")
                || n.starts_with("line_")
                || n.starts_with("text_")
                || n.starts_with("sel_")
                || n.starts_with("surround")
                || n.starts_with("osc_")
            {
                assert!(c.r == c.g && c.g == c.b, "{n} is tinted");
            }
        }
        let near = |a: f32, b: f32| assert!((a - b).abs() < 0.02, "{a} {b}");
        near(t.text_1.contrast(t.bg_panel), 13.86);
        near(t.text_3.contrast(t.bg_panel), 5.92);
        near(t.accent.contrast(t.bg_panel), 11.10);
        assert_eq!(t.promote(t.text_4), t.text_3);
        assert_ne!(Theme::get(ThemeOpts { neutral: true, ..Default::default() }).accent, t.accent);
        assert_eq!(Theme::get(ThemeOpts { inactive: true, ..Default::default() }).accent, t.accent_lo);
    }
}
