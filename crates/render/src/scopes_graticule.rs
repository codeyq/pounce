//! Scales, targets and labels of the scopes as plain data in fractions of the plot (x right, y down), after docs/design/ui-spec.md C-40..C-45.
use super::{Scale, Scope, ScopeStyle, ycbcr};
use crate::text_ffi::{Face, Pen};
use crate::{Rendering, shown_by};
use pn_color::*;
use std::sync::OnceLock;

/// Role of a graticule element; the UI maps it to its own tokens, baked images use `color`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Level {
    Minor,
    Major,
    /// Reference white, mid grey.
    Reference,
    /// Legal limits, display peak.
    Limit,
    Skin,
    /// Output gamut.
    Strong,
    Rec709,
    P3,
    Rec2020,
    Luma,
    Red,
    Green,
    Blue,
    Cyan,
    Magenta,
    Yellow,
}
const fn hex(c: u32) -> [f32; 4] {
    [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0, 1.0]
}
/// Scope background.
pub(super) const GROUND: [f32; 4] = hex(0x0A0A0A);
const TEXT: [f32; 4] = hex(0x9A9A9A);
/// Space between parade panes, points.
pub(super) const PANE_GAP: f32 = 4.0;
impl Level {
    /// sRGB.
    pub fn color(self) -> [f32; 4] {
        hex(match self {
            Level::Minor => 0x2E2E2E,
            Level::Major => 0x4E4E4E,
            Level::Reference => 0x7D7D7D,
            Level::Limit => 0xB07A34,
            Level::Skin => 0xB08C76,
            Level::Strong => 0xEAEAEA,
            Level::Rec709 => 0x9A9A9A,
            Level::P3 => 0xBDBDBD,
            Level::Rec2020 => 0x7D7D7D,
            Level::Luma => 0xDADADA,
            Level::Red => 0xF86B62,
            Level::Green => 0x5BCD72,
            Level::Blue => 0x5D9BF7,
            Level::Cyan => 0x5AC7D2,
            Level::Magenta => 0xCD7DCA,
            Level::Yellow => 0xE7BF57,
        })
    }
    /// sRGB of a label that belongs to it.
    pub fn text_color(self) -> [f32; 4] {
        match self {
            Level::Minor | Level::Major | Level::Reference | Level::Rec709 | Level::P3 | Level::Rec2020 => TEXT,
            l => l.color(),
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    pub pts: Vec<[f32; 2]>,
    pub closed: bool,
    pub level: Level,
    /// Points; 0 = hairline.
    pub width: f32,
    /// Dash and gap in points.
    pub dash: Option<[f32; 2]>,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// Corner brackets of a square.
    Box,
    Cross,
}
/// A marker of fixed size in points, centred on `at`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Mark {
    pub at: [f32; 2],
    pub size: f32,
    pub kind: MarkKind,
    pub level: Level,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Label {
    pub at: [f32; 2],
    pub text: String,
    /// Which point of the text box sits at `at` (0 = left/top … 1 = right/bottom).
    pub align: [f32; 2],
    /// Extra shift in points.
    pub offset: [f32; 2],
    pub level: Level,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graticule {
    pub paths: Vec<Path>,
    pub marks: Vec<Mark>,
    pub labels: Vec<Label>,
}
impl Graticule {
    fn line(&mut self, a: [f32; 2], b: [f32; 2], level: Level) {
        self.paths.push(Path { pts: vec![a, b], closed: false, level, width: 0.0, dash: None })
    }
    fn label(&mut self, at: [f32; 2], text: impl Into<String>, align: [f32; 2], offset: [f32; 2], level: Level) {
        self.labels.push(Label { at, text: text.into(), align, offset, level })
    }
    /// Lines and marks into a plot rectangle in pixels, `k` pixels per point.
    pub(super) fn paint(&self, p: &Pen, r: [f32; 4], k: f32) {
        let at = |q: [f32; 2]| [r[0] + q[0] * r[2], r[1] + q[1] * r[3]];
        for l in &self.paths {
            let pts: Vec<[f32; 2]> = l.pts.iter().map(|q| at(*q)).collect();
            p.poly_dashed(&pts, l.closed, (l.width * k).max(0.75), l.dash.map(|d| d.map(|v| v * k)), l.level.color());
        }
        for m in &self.marks {
            let ([x, y], h) = (at(m.at), 0.5 * m.size * k);
            match m.kind {
                MarkKind::Cross => {
                    p.line([x - h, y], [x + h, y], k, m.level.color());
                    p.line([x, y - h], [x, y + h], k, m.level.color());
                }
                MarkKind::Box => {
                    let c = h * 0.6;
                    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                        let (cx, cy) = (x + sx * h, y + sy * h);
                        p.poly_dashed(&[[cx - sx * c, cy], [cx, cy], [cx, cy - sy * c]], false, k, None, m.level.color());
                    }
                }
            }
        }
    }
    /// Labels of the same plot.
    pub(super) fn letter(&self, p: &Pen, r: [f32; 4], k: f32) {
        let (face, size) = (Face::ui(500, 10.0 * k), 10.0 * k);
        for l in &self.labels {
            let (x, y) = (r[0] + l.at[0] * r[2] + l.offset[0] * k, r[1] + l.at[1] * r[3] + l.offset[1] * k);
            p.text(&l.text, x, y + size * 0.71 * (1.0 - l.align[1]), &face, l.level.text_color(), l.align[0]);
        }
    }
}
/// Half of the chroma range a vectorscope shows.
pub fn vector_half_range(zoom: f32) -> f32 {
    0.55 / zoom.clamp(1.0, 4.0)
}
/// Vectorscope position (fractions of the square, y down) of a chroma pair.
pub fn vector_at(zoom: f32, cb: f32, cr: f32) -> [f32; 2] {
    let h = vector_half_range(zoom);
    [0.5 + 0.5 * cb / h, 0.5 - 0.5 * cr / h]
}
/// The chroma pair at a place of a vectorscope (fractions of its square, y down).
pub fn vector_value(zoom: f32, at: [f32; 2]) -> [f32; 2] {
    let h = vector_half_range(zoom);
    [(at[0] - 0.5) * 2.0 * h, (0.5 - at[1]) * 2.0 * h]
}
/// Hue and saturation of a chroma pair as a vectorscope has them: degrees from +Cb towards +Cr (red 103, skin 123), and per cent of the circle
/// (0.5). No hue where there is no colour.
pub fn vector_hue(c: [f32; 2]) -> Option<[f32; 2]> {
    let s = c[0].hypot(c[1]);
    (s > 0.002).then(|| [c[1].atan2(c[0]).to_degrees().rem_euclid(360.0), s * 200.0])
}
/// Direction of skin tones on a vectorscope: degrees from +Cb towards +Cr.
pub const SKIN_ANGLE: f32 = 123.0;

// ------------------------------------------------------------------ scales
/// Position of a signal value on waveforms: 0 = top, 1 = bottom.
pub fn waveform_y(st: &ScopeStyle, v: f64) -> f32 {
    ((st.range[1] as f64 - v) / (st.range[1] - st.range[0]) as f64) as f32
}
/// Signal value at a height: the inverse of `waveform_y`.
pub fn waveform_value(st: &ScopeStyle, y: f32) -> f64 {
    st.range[1] as f64 - y as f64 * (st.range[1] - st.range[0]) as f64
}
/// Where a picture pixel shows up in a scope of `w`×`h` points: one point per trace, fractions of the plot. `x` is its place in the picture's
/// width (0..1), `c` its code values.
pub fn locate(kind: Scope, st: &ScopeStyle, sp: ColorSpace, peak: f32, c: [f64; 3], x: f32, w: f32, h: f32) -> Vec<[f32; 2]> {
    let t = ycbcr(sp, c);
    let square = |p: [f32; 2]| {
        let size = w.min(h);
        vec![[((p[0] - 0.5) * size + 0.5 * w) / w, ((p[1] - 0.5) * size + 0.5 * h) / h]]
    };
    let panes = |v: &[f64]| -> Vec<[f32; 2]> {
        let n = kind.panes();
        let gap = if n > 1 { PANE_GAP } else { 0.0 };
        let pw = (w - gap * (n - 1) as f32) / n as f32;
        v.iter().enumerate().map(|(i, v)| [((i % n) as f32 * (pw + gap) + x * pw) / w, waveform_y(st, *v)]).collect()
    };
    match kind {
        Scope::Waveform | Scope::ColorWaveform => panes(&[t[0]]),
        Scope::RgbOverlay | Scope::RgbParade => panes(&c),
        Scope::YrgbParade => panes(&[t[0], c[0], c[1], c[2]]),
        Scope::YcbcrParade => panes(&[t[0], t[1] + 0.5, t[2] + 0.5]),
        Scope::Vectorscope => square(vector_at(st.zoom, t[1] as f32, t[2] as f32)),
        Scope::VectorscopeHls => {
            let p = hls_vector(c);
            square(vector_at(st.zoom, p[0], p[1]))
        }
        Scope::Histogram => c.iter().map(|v| [1.0 - waveform_y(st, *v), 1.0]).collect(),
        Scope::Cie1931 | Scope::Cie1976 => {
            let uv = kind == Scope::Cie1976;
            let z = sp.gamut.to_xyz().apply(crate::viewer::display_linear(sp, peak, c));
            let sum = z[0] + z[1] + z[2];
            if sum < 1e-6 {
                return vec![];
            }
            let p = [(z[0] / sum) as f32, (z[1] / sum) as f32];
            vec![CieView::new(uv, w, h).at(if uv { xy_to_uv(p) } else { p })]
        }
    }
}
/// Neutral signal value of a display luminance.
pub fn signal_of_nits(sp: ColorSpace, peak: f32, nits: f64) -> f64 {
    match sp.tf {
        Transfer::Pq => nits_to_pq(nits),
        Transfer::Hlg => hlg_oetf(hlg_scene([nits; 3], peak.clamp(100.0, 10000.0) as f64, sp.gamut.luma())[0]),
        t => t.encode(nits / 100.0),
    }
}
/// One line of a scale.
#[derive(Clone, Debug, PartialEq)]
pub struct Tick {
    /// Signal value.
    pub v: f64,
    pub text: Option<String>,
    pub level: Level,
}
/// Lines and labels of a vertical scale.
pub fn ticks(scale: Scale, sp: ColorSpace, r: &Rendering) -> Vec<Tick> {
    let (peak, white) = (r.peak, r.white as f64);
    let t = |v: f64, text: String, level| Tick { v, text: Some(text), level };
    let codes = |list: &[i32], black: i32, span: f64, limits: [i32; 2]| -> Vec<Tick> {
        list.iter()
            .map(|c| t((c - black) as f64 / span, c.to_string(), if limits.contains(c) { Level::Limit } else { Level::Minor }))
            .collect()
    };
    match scale {
        Scale::Auto if sp.tf == Transfer::Pq => ticks(Scale::Nits, sp, r),
        Scale::Auto | Scale::Percent => (0..=10)
            .map(|i| Tick {
                v: i as f64 / 10.0,
                text: (i % 2 == 0).then(|| (i * 10).to_string()),
                level: if i % 10 == 0 { Level::Major } else { Level::Minor },
            })
            .collect(),
        // a line and its number at every ten
        Scale::Ire => (0..=10).map(|i| t(i as f64 / 10.0, (i * 10).to_string(), if i % 10 == 0 { Level::Major } else { Level::Minor })).collect(),
        Scale::Code10 => codes(&[64, 128, 256, 384, 512, 640, 768, 896, 940, 1023], 64, 876.0, [64, 940]),
        Scale::Code8 => codes(&[16, 32, 64, 96, 128, 160, 192, 224, 235, 255], 16, 219.0, [16, 235]),
        Scale::Full10 => codes(&[0, 128, 256, 384, 512, 640, 768, 896, 1023], 0, 1023.0, [0, 1023]),
        Scale::Nits => {
            let list: &[f64] = match sp.tf {
                Transfer::Pq => &[0.0, 0.1, 1.0, 10.0, 48.0, 100.0, 203.0, 400.0, 1000.0, 2000.0, 4000.0, 10000.0],
                Transfer::Hlg => &[0.0, 1.0, 10.0, 48.0, 100.0, 203.0, 400.0, 1000.0, 2000.0],
                _ => &[0.0, 1.0, 5.0, 10.0, 20.0, 40.0, 60.0, 80.0, 100.0],
            };
            let hdr = matches!(sp.tf, Transfer::Pq | Transfer::Hlg);
            let mut v: Vec<f64> = list.to_vec();
            for n in [peak as f64, white] {
                if hdr && !v.contains(&n) {
                    v.push(n);
                }
            }
            if sp.tf == Transfer::Hlg {
                v.retain(|n| *n <= peak as f64);
            }
            v.sort_by(f64::total_cmp);
            v.into_iter()
                .map(|n| {
                    let level = if hdr && n == peak as f64 {
                        Level::Limit
                    } else if hdr && n == white {
                        Level::Reference
                    } else if n == 0.0 || !hdr && n == 100.0 {
                        Level::Major
                    } else {
                        Level::Minor
                    };
                    // five digits do not fit into the label gutter
                    let text = match n {
                        n if n >= 10000.0 => "10k".to_string(),
                        n if n > 0.0 && n < 1.0 => n.to_string(),
                        n => format!("{n:.0}"),
                    };
                    t(signal_of_nits(sp, peak, n), text, level)
                })
                .collect()
        }
        Scale::Stops => {
            let drt = shown_by(r.drt, sp);
            let d = Rendering { drt, ..*r }.params(Gamut::Rec709, sp);
            (-6..=6)
                .map(|s| {
                    let x = 0.18 * 2f64.powi(s);
                    let v = if drt == Drt::None { sp.tf.encode(x) } else { signal_of_nits(sp, peak, d.ts.fwd(x)) };
                    t(
                        v,
                        if s > 0 { format!("+{s}") } else { s.to_string().replace('-', "−") },
                        if s == 0 { Level::Reference } else { Level::Minor },
                    )
                })
                .collect()
        }
    }
}
/// Ticks whose labels would touch a more important or earlier one lose their label. Positions in points along the axis.
fn thin_out(mut v: Vec<(Tick, f32)>, gap: f32) -> Vec<(Tick, f32)> {
    let rank = |l: Level| matches!(l, Level::Limit | Level::Reference | Level::Major) as u8;
    let mut order: Vec<usize> = (0..v.len()).filter(|&i| v[i].0.text.is_some()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(rank(v[i].0.level)));
    let mut kept: Vec<f32> = vec![];
    for i in order {
        if kept.iter().any(|k| (k - v[i].1).abs() < gap) {
            v[i].0.text = None;
        } else {
            kept.push(v[i].1);
        }
    }
    v
}

// ------------------------------------------------------------------ CIE
/// CIE 1931 2° color matching functions, 380..=700 nm every 5 nm.
const CMF: [[f32; 3]; 65] = [
    [0.001368, 0.000039, 0.006450],
    [0.002236, 0.000064, 0.010550],
    [0.004243, 0.000120, 0.020050],
    [0.007650, 0.000217, 0.036210],
    [0.014310, 0.000396, 0.067850],
    [0.023190, 0.000640, 0.110200],
    [0.043510, 0.001210, 0.207400],
    [0.077630, 0.002180, 0.371300],
    [0.134380, 0.004000, 0.645600],
    [0.214770, 0.007300, 1.039050],
    [0.283900, 0.011600, 1.385600],
    [0.328500, 0.016840, 1.622960],
    [0.348280, 0.023000, 1.747060],
    [0.348060, 0.029800, 1.782600],
    [0.336200, 0.038000, 1.772110],
    [0.318700, 0.048000, 1.744100],
    [0.290800, 0.060000, 1.669200],
    [0.251100, 0.073900, 1.528100],
    [0.195360, 0.090980, 1.287640],
    [0.142100, 0.112600, 1.041900],
    [0.095640, 0.139020, 0.812950],
    [0.057950, 0.169300, 0.616200],
    [0.032010, 0.208020, 0.465180],
    [0.014700, 0.258600, 0.353300],
    [0.004900, 0.323000, 0.272000],
    [0.002400, 0.407300, 0.212300],
    [0.009300, 0.503000, 0.158200],
    [0.029100, 0.608200, 0.111700],
    [0.063270, 0.710000, 0.078250],
    [0.109600, 0.793200, 0.057250],
    [0.165500, 0.862000, 0.042160],
    [0.225750, 0.914850, 0.029840],
    [0.290400, 0.954000, 0.020300],
    [0.359700, 0.980300, 0.013400],
    [0.433450, 0.994950, 0.008750],
    [0.512050, 1.000000, 0.005750],
    [0.594500, 0.995000, 0.003900],
    [0.678400, 0.978600, 0.002750],
    [0.762100, 0.952000, 0.002100],
    [0.842500, 0.915400, 0.001800],
    [0.916300, 0.870000, 0.001650],
    [0.978600, 0.816300, 0.001400],
    [1.026300, 0.757000, 0.001100],
    [1.056700, 0.694900, 0.001000],
    [1.062200, 0.631000, 0.000800],
    [1.045600, 0.566800, 0.000600],
    [1.002600, 0.503000, 0.000340],
    [0.938400, 0.441200, 0.000240],
    [0.854450, 0.381000, 0.000190],
    [0.751400, 0.321000, 0.000100],
    [0.642400, 0.265000, 0.000050],
    [0.541900, 0.217000, 0.000030],
    [0.447900, 0.175000, 0.000020],
    [0.360800, 0.138200, 0.000010],
    [0.283500, 0.107000, 0.0],
    [0.218700, 0.081600, 0.0],
    [0.164900, 0.061000, 0.0],
    [0.121200, 0.044580, 0.0],
    [0.087400, 0.032000, 0.0],
    [0.063600, 0.023200, 0.0],
    [0.046770, 0.017000, 0.0],
    [0.032900, 0.011920, 0.0],
    [0.022700, 0.008210, 0.0],
    [0.015840, 0.005723, 0.0],
    [0.011359, 0.004102, 0.0],
];
/// CIE 1931 xy → CIE 1976 u'v'.
pub fn xy_to_uv(p: [f32; 2]) -> [f32; 2] {
    let d = -2.0 * p[0] + 12.0 * p[1] + 3.0;
    [4.0 * p[0] / d, 9.0 * p[1] / d]
}
/// Spectral locus as chromaticities (closed by the purple line).
pub fn locus(uv: bool) -> Vec<[f32; 2]> {
    static L: OnceLock<[Vec<[f32; 2]>; 2]> = OnceLock::new();
    L.get_or_init(|| {
        let xy: Vec<[f32; 2]> = CMF
            .iter()
            .map(|c| {
                let s = c[0] + c[1] + c[2];
                [c[0] / s, c[1] / s]
            })
            .collect();
        let uv = xy.iter().map(|p| xy_to_uv(*p)).collect();
        [xy, uv]
    })[uv as usize]
        .clone()
}
/// Mapping between chromaticities and the plot.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct CieView {
    /// Chromaticity at the bottom-left corner and size of one pixel.
    pub x0: f32,
    pub y0: f32,
    pub per_px: f32,
    w: f32,
    h: f32,
}
impl CieView {
    pub fn new(uv: bool, w: f32, h: f32) -> CieView {
        let (x, y) = if uv { ([-0.02, 0.66], [-0.02, 0.62]) } else { ([-0.02, 0.78], [-0.02, 0.88]) };
        let per_px = ((x[1] - x[0]) / w).max((y[1] - y[0]) / h);
        CieView { x0: (x[0] + x[1] - per_px * w) * 0.5, y0: (y[0] + y[1] - per_px * h) * 0.5, per_px, w, h }
    }
    /// Chromaticity → fractions of the plot, y down.
    pub fn at(&self, c: [f32; 2]) -> [f32; 2] {
        [(c[0] - self.x0) / self.per_px / self.w, 1.0 - (c[1] - self.y0) / self.per_px / self.h]
    }
}

// ------------------------------------------------------------------ all scopes
/// The graticule of a scope drawn `w`×`h` points large.
pub fn graticule(kind: Scope, st: &ScopeStyle, sp: ColorSpace, r: &Rendering, w: f32, h: f32) -> Graticule {
    let mut g = Graticule::default();
    match kind {
        Scope::Vectorscope | Scope::VectorscopeHls => vector(&mut g, kind, st, sp, w, h),
        Scope::Cie1931 | Scope::Cie1976 => cie(&mut g, kind == Scope::Cie1976, sp, w, h),
        Scope::Histogram => {
            let v = ticks(st.scale, sp, r).into_iter().map(|t| {
                let x = 1.0 - waveform_y(st, t.v);
                (t, x * w)
            });
            for (t, x) in thin_out(v.filter(|t| (0.0..=w).contains(&t.1)).collect(), 22.0) {
                g.line([x / w, 0.0], [x / w, 1.0], t.level);
                if let Some(s) = t.text {
                    g.label([x / w, 1.0], s, [0.5, 0.0], [0.0, 5.0], t.level);
                }
            }
        }
        _ => {
            let panes = kind.panes();
            let gap = if panes > 1 { PANE_GAP } else { 0.0 };
            let pw = (w - gap * (panes - 1) as f32) / panes as f32;
            let v = ticks(st.scale, sp, r).into_iter().map(|t| {
                let y = waveform_y(st, t.v);
                (t, y * h)
            });
            for (t, y) in thin_out(v.filter(|t| (0.0..=h).contains(&t.1)).collect(), 11.0) {
                g.line([0.0, y / h], [1.0, y / h], t.level);
                if let Some(s) = t.text {
                    g.label([0.0, y / h], s, [1.0, 0.5], [-4.0, 0.0], t.level);
                }
            }
            let names: &[(&str, Level)] = match kind {
                Scope::YrgbParade => &[("Y", Level::Luma), ("R", Level::Red), ("G", Level::Green), ("B", Level::Blue)],
                Scope::RgbParade => &[("R", Level::Red), ("G", Level::Green), ("B", Level::Blue)],
                Scope::YcbcrParade => &[("Y", Level::Luma), ("Cb", Level::Blue), ("Cr", Level::Red)],
                _ => &[],
            };
            for (i, (n, l)) in names.iter().enumerate() {
                let x0 = i as f32 * (pw + gap) / w;
                g.label([x0, 0.0], *n, [0.0, 0.0], [4.0, 3.0], *l);
                // zero chroma
                if kind == Scope::YcbcrParade && i > 0 {
                    let y = waveform_y(st, 0.5);
                    g.line([x0, y], [x0 + pw / w, y], Level::Reference);
                }
            }
        }
    }
    g
}
fn vector(g: &mut Graticule, kind: Scope, st: &ScopeStyle, sp: ColorSpace, w: f32, h: f32) {
    // the scope is a centred square
    let size = w.min(h);
    let place = |p: [f32; 2]| [((p[0] - 0.5) * size + 0.5 * w) / w, ((p[1] - 0.5) * size + 0.5 * h) / h];
    let at = |cb: f32, cr: f32| place(vector_at(st.zoom, cb, cr));
    let polar = |r: f32, deg: f32| at(r * deg.to_radians().cos(), r * deg.to_radians().sin());
    let half = vector_half_range(st.zoom);
    for (r, level) in [(0.125, Level::Minor), (0.25, Level::Minor), (0.375, Level::Minor), (0.5, Level::Major)] {
        if r <= half {
            g.paths.push(Path { pts: (0..120).map(|i| polar(r, i as f32 * 3.0)).collect(), closed: true, level, width: 0.0, dash: None });
        }
    }
    let r = half.min(0.5);
    g.line(at(-r, 0.0), at(r, 0.0), Level::Minor);
    g.line(at(0.0, -r), at(0.0, r), Level::Minor);
    g.line(at(0.0, 0.0), polar(r, SKIN_ANGLE), Level::Skin);
    let targets = [
        ("R", [1., 0., 0.], Level::Red),
        ("Ye", [1., 1., 0.], Level::Yellow),
        ("G", [0., 1., 0.], Level::Green),
        ("Cy", [0., 1., 1.], Level::Cyan),
        ("B", [0., 0., 1.], Level::Blue),
        ("Mg", [1., 0., 1.], Level::Magenta),
    ];
    // saturation is 100 % at every amplitude: one ring of targets
    let hls = kind == Scope::VectorscopeHls;
    let sizes: &[(f64, f32)] = if hls {
        &[(1.0, 9.0)]
    } else if st.only_75 {
        &[(0.75, 7.0)]
    } else {
        &[(0.75, 7.0), (1.0, 9.0)]
    };
    for (n, c, level) in targets {
        for &(amp, size) in sizes {
            let [cb, cr] = if hls { hls_vector(c) } else { chroma(sp, c.map(|v| v * amp)) };
            if cb.abs() > half || cr.abs() > half {
                continue;
            }
            g.marks.push(Mark { at: at(cb, cr), size, kind: MarkKind::Box, level });
            if hls || amp < 1.0 {
                let m = cb.hypot(cr);
                // outside of the 75 % box on the same spoke
                g.label(at(cb, cr), n, [0.5, 0.5], [13.0 * cb / m, -13.0 * cr / m], level);
            }
        }
    }
}
fn chroma(sp: ColorSpace, c: [f64; 3]) -> [f32; 2] {
    let t = ycbcr(sp, c);
    [t[1] as f32, t[2] as f32]
}
/// Direction of red on the HLS vectorscope, degrees (as on the Y'CbCr one).
const RED_ANGLE: f64 = 103.0;
/// Position of a color on the HLS vectorscope: hue as direction, saturation as radius 0..0.5.
pub fn hls_vector(c: [f64; 3]) -> [f32; 2] {
    let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = mx - mn;
    if d < 1e-5 {
        return [0.0; 2];
    }
    let h = if mx == c[0] {
        (c[1] - c[2]) / d
    } else if mx == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    };
    let s = 0.5 * (d / (1.0 - (mx + mn - 1.0).abs()).max(1e-4)).min(1.0);
    let a = (h * 60.0 + RED_ANGLE).to_radians();
    [(s * a.cos()) as f32, (s * a.sin()) as f32]
}
fn cie(g: &mut Graticule, uv: bool, sp: ColorSpace, w: f32, h: f32) {
    let v = CieView::new(uv, w, h);
    let conv = |p: Xy| {
        let p = [p.0 as f32, p.1 as f32];
        if uv { xy_to_uv(p) } else { p }
    };
    for i in 0..=8 {
        let t = i as f32 / 10.0;
        let (a, b) = (v.at([t, 0.0]), v.at([0.0, t]));
        if (0.0..=1.0).contains(&a[0]) {
            g.line([a[0], 0.0], [a[0], 1.0], Level::Minor);
            g.label([a[0], 1.0], format!("{t:.1}"), [0.5, 1.0], [0.0, -3.0], Level::Minor);
        }
        if (0.0..=1.0).contains(&b[1]) && i > 0 {
            g.line([0.0, b[1]], [1.0, b[1]], Level::Minor);
            g.label([0.0, b[1]], format!("{t:.1}"), [0.0, 0.5], [4.0, 0.0], Level::Minor);
        }
    }
    let triangle = |gm: Gamut| {
        let (r, gr, b, _) = gm.primaries();
        [r, gr, b].iter().map(|p| v.at(conv(*p))).collect::<Vec<_>>()
    };
    g.paths.push(Path { pts: locus(uv).into_iter().map(|p| v.at(p)).collect(), closed: true, level: Level::Major, width: 1.0, dash: None });
    // named at their green corner; on the 1976 diagram the red corners are further apart
    let name_at = |gm: Gamut| v.at(conv(if uv { gm.primaries().0 } else { gm.primaries().1 }));
    let (align, offset) = if uv { ([0.5, 1.0], [0.0, -4.0]) } else { ([1.0, 1.0], [-3.0, -2.0]) };
    for (n, gm, level, dash) in [
        ("709", Gamut::Rec709, Level::Rec709, None),
        ("P3", Gamut::P3D65, Level::P3, Some([6.0, 3.0])),
        ("2020", Gamut::Rec2020, Level::Rec2020, Some([2.0, 3.0])),
    ] {
        let own = gm == sp.gamut;
        if !own {
            g.paths.push(Path { pts: triangle(gm), closed: true, level, width: 1.0, dash });
        }
        g.label(name_at(gm), n, align, offset, if own { Level::Strong } else { level });
    }
    g.paths.push(Path { pts: triangle(sp.gamut), closed: true, level: Level::Strong, width: 1.5, dash: None });
    g.marks.push(Mark { at: v.at(conv(D65)), size: 7.0, kind: MarkKind::Cross, level: Level::Strong });
    g.label(v.at(conv(D65)), "D65", [0.0, 0.0], [6.0, 3.0], Level::Reference);
}
/// Room a scope needs around its plot (left, top, right, bottom) in points.
pub fn margins(kind: Scope) -> [f32; 4] {
    match kind {
        Scope::Vectorscope | Scope::VectorscopeHls | Scope::Cie1931 | Scope::Cie1976 => [6.0, 8.0, 6.0, 8.0],
        Scope::Histogram => [14.0, 8.0, 14.0, 22.0],
        _ => [34.0, 8.0, 6.0, 8.0],
    }
}
