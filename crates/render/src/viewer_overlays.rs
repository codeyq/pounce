//! Data behind the viewer overlays, after docs/design/ui-spec.md C-46: false-color zones with their legend, aspect masks and safe areas.
use super::is_hdr;
use crate::{Rendering, shown_by};
use pn_color::*;
use serde::{Deserialize, Serialize};

// ------------------------------------------------------------------ false color
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FalseColor {
    /// Percent of the displayed signal (with PQ output: position on the PQ scale).
    #[default]
    Display,
    /// Stops around scene mid grey, found by inverting the display rendering of the picture.
    Stops,
    /// The same, with the last bands where the camera clips, and what they are in its own codes. Without a camera: stops.
    Camera,
}
/// One band of the legend, dark to bright. `lo` is inclusive.
#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    /// Luma code value (`FalseColor::Display`) or linear light relative to SDR white (`Stops`).
    pub lo: f32,
    pub hi: f32,
    /// sRGB; None = the picture's own luma shows.
    pub rgb: Option<[f32; 3]>,
    pub en: &'static str,
    pub zh: &'static str,
    /// Range as printed next to it: "38–42 %", "−0.5…+0.5".
    pub range: String,
}
/// (en, zh, color, percent from, stops from); every zone ends where the next begins.
const ZONES: [(&str, &str, Option<u32>, f32, f64); 11] = [
    ("Clipped black", "切黑", Some(0x4B2A6B), f32::NEG_INFINITY, f64::NEG_INFINITY),
    ("Near black", "近黑", Some(0x3D55B8), 0.0, -6.0),
    ("Deep shadow", "深暗", Some(0x3F86A8), 2.5, -4.0),
    ("Dark greys", "暗灰", None, 10.0, -2.0),
    ("Mid grey", "18 % 灰", Some(0x58B368), 38.0, -0.5),
    ("Middle greys", "中间灰", None, 42.0, 0.5),
    ("Skin", "肤色", Some(0xE7A0B4), 52.0, 1.0),
    ("Light greys", "亮灰", None, 58.0, 1.5),
    ("Highlight", "高光", Some(0xE6D15A), 78.0, 3.0),
    ("Near white", "近白", Some(0xEB8B3E), 90.0, 4.5),
    ("Clipped white", "切白", Some(0xE2463C), 99.0, 6.0),
];
const FAR: f32 = 1e9;
impl FalseColor {
    /// Zones of a picture, and whether their limits are linear light (true) or luma code values (false).
    pub fn zones(self, sp: ColorSpace, r: &Rendering) -> (Vec<Zone>, bool) {
        self.zones_of(sp, r, None)
    }
    /// Where the bands of a camera begin, in stops: it is clipped where its curve says that the sensor is, a stop below that near it, and its highlights begin two
    /// stops below, at three stops at the latest.
    pub fn bands(camera: Option<Transfer>) -> [f64; 11] {
        let mut st = ZONES.map(|z| z.4);
        if let Some(clip) = camera.filter(|t| t.is_log()).and_then(Transfer::sensor_clip) {
            let top = (clip / 0.18).log2();
            (st[10], st[9], st[8]) = (top, top - 1.0, (top - 2.0).min(3.0));
        }
        st
    }
    /// The zones of a picture that comes from a camera.
    pub fn zones_of(self, sp: ColorSpace, r: &Rendering, camera: Option<Transfer>) -> (Vec<Zone>, bool) {
        let stops = self != FalseColor::Display;
        let camera = camera.filter(|t| self == FalseColor::Camera && t.is_log() && t.sensor_clip().is_some());
        let bands = FalseColor::bands(camera);
        // the display scale of HDR is the position on the PQ scale, also for HLG
        let hlg = sp.tf == Transfer::Hlg && !stops;
        let drt = shown_by(r.drt, sp);
        let d = Rendering { drt, ..*r }.params(Gamut::Rec709, sp);
        let unit = if is_hdr(sp) { HDR_WHITE_NITS } else { 100.0 };
        // value where zone i begins; "0 and below" is clipped black, so near black begins half a 10-bit code above 0
        let from = |i: usize| -> f32 {
            let (_, _, _, pct, _) = ZONES[i];
            let st = bands[i];
            match (i, stops) {
                (0, _) => -FAR,
                (_, false) => {
                    let v = if i == 1 { 0.5 / 1023.0 } else { pct / 100.0 };
                    if hlg { (pq_to_nits(v as f64) / unit) as f32 } else { v }
                }
                (_, true) if drt == Drt::None => (0.18 * 2f64.powf(st)) as f32,
                (_, true) => (d.ts.fwd(0.18 * 2f64.powf(st)) / unit) as f32,
            }
        };
        let stop = |s: f64| {
            let s = (s * 10.0).round() / 10.0;
            if s > 0.0 { format!("+{s}") } else { format!("{s}").replace('-', "−") }
        };
        // what a stop is in the codes of the camera
        let code = |s: f64| camera.map(|t| (t.encode(0.18 * s.exp2()) * 100.0).round());
        let zones = (0..ZONES.len())
            .map(|i| {
                let (en, zh, rgb, pct, _) = ZONES[i];
                let (st, next) = (bands[i], ZONES.get(i + 1).map(|n| (n.0, n.1, n.2, n.3, bands[i + 1])));
                let range = match (next, stops) {
                    (Some(n), false) if i == 0 => format!("≤ {} %", n.3),
                    (Some(n), false) => format!("{pct}–{} %", n.3),
                    (None, false) => format!("≥ {pct} %"),
                    (Some(n), true) if i == 0 => format!("≤ {}", stop(n.4)),
                    (Some(n), true) => format!("{}…{}", stop(st), stop(n.4)),
                    (None, true) => format!("≥ {}", stop(st)),
                };
                let range = match (code(st), next.and_then(|n| code(n.4))) {
                    (Some(a), Some(b)) if i > 0 => format!("{range} · {a}–{b} %"),
                    (_, Some(b)) => format!("{range} · ≤ {b} %"),
                    (Some(a), None) => format!("{range} · ≥ {a} %"),
                    _ => range,
                };
                let rgb = rgb.map(|c| [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]);
                Zone { lo: from(i), hi: if next.is_some() { from(i + 1) } else { FAR }, rgb, en, zh, range }
            })
            .collect();
        (zones, stops || hlg)
    }
}

// ------------------------------------------------------------------ masks and safe areas
/// Centred part of a frame (aspect `frame`) that has aspect `want`: x, y, w, h in fractions of the frame.
pub fn aspect_rect(frame: f32, want: f32) -> [f32; 4] {
    if want <= 0.0 || frame <= 0.0 || !want.is_finite() || !frame.is_finite() {
        return [0.0, 0.0, 1.0, 1.0];
    }
    if want > frame {
        let h = frame / want;
        [0.0, 0.5 - 0.5 * h, 1.0, h]
    } else {
        let w = want / frame;
        [0.5 - 0.5 * w, 0.0, w, 1.0]
    }
}
/// Common mask ratios (label, aspect).
pub const ASPECTS: [(&str, f32); 9] = [
    ("2.39", 2.39),
    ("2.00", 2.0),
    ("1.85", 1.85),
    ("1.78", 16.0 / 9.0),
    ("1.66", 5.0 / 3.0),
    ("1.33", 4.0 / 3.0),
    ("1:1", 1.0),
    ("4:5", 0.8),
    ("9:16", 9.0 / 16.0),
];
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SafeArea {
    /// SMPTE ST 2046-1 / EBU R 95: action 93 %, title (graphics) 90 %.
    Modern,
    /// Legacy 90 % action, 80 % title.
    Legacy,
    /// 4:3 protection of a wide frame with legacy title safe.
    CenterCut,
    /// Parts of a vertical frame not covered by player controls of short-video apps.
    Social,
    Thirds,
    /// Squares, 12 along the longer side.
    Grid,
    Diagonals,
    Center,
}
/// Fractions of the frame.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Shape {
    /// x, y, w, h.
    Rect([f32; 4]),
    /// x0, y0, x1, y1.
    Line([f32; 4]),
    /// Cross of 17 points.
    Cross([f32; 2]),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Guide {
    pub name: &'static str,
    pub shape: Shape,
}
/// Guides to draw over a frame of this aspect.
pub fn guides(kind: SafeArea, aspect: f32) -> Vec<Guide> {
    let rect = |name, r| Guide { name, shape: Shape::Rect(r) };
    let inset = |name, k: f32| rect(name, [0.5 - 0.5 * k, 0.5 - 0.5 * k, k, k]);
    let line = |l| Guide { name: "", shape: Shape::Line(l) };
    match kind {
        SafeArea::Modern => vec![inset("Action 93 %", 0.93), inset("Title 90 %", 0.90)],
        SafeArea::Legacy => vec![inset("Action 90 %", 0.90), inset("Title 80 %", 0.80)],
        SafeArea::CenterCut => {
            let r = aspect_rect(aspect, 4.0 / 3.0);
            let t = [r[0] + 0.1 * r[2], r[1] + 0.1 * r[3], 0.8 * r[2], 0.8 * r[3]];
            vec![rect("4:3", r), rect("4:3 title 80 %", t)]
        }
        SafeArea::Social => {
            let r = aspect_rect(aspect, 9.0 / 16.0);
            let at = |x0: f32, y0: f32, x1: f32, y1: f32| [r[0] + x0 * r[2], r[1] + y0 * r[3], (x1 - x0) * r[2], (y1 - y0) * r[3]];
            let s = crate::titles::title_safe(9.0 / 16.0);
            vec![rect("9:16", r), rect("Captions", at(s[0], s[1], s[2], s[3]))]
        }
        SafeArea::Thirds => {
            let t = [1.0 / 3.0, 2.0 / 3.0];
            t.iter().flat_map(|t| [line([*t, 0.0, *t, 1.0]), line([0.0, *t, 1.0, *t])]).collect()
        }
        SafeArea::Grid => {
            // counted from the centre so that both halves match
            let (sx, sy) = if aspect >= 1.0 { (1.0 / 12.0, aspect / 12.0) } else { (1.0 / 12.0 / aspect, 1.0 / 12.0) };
            let mut v = vec![];
            for i in -12..=12 {
                let (x, y) = (0.5 + i as f32 * sx, 0.5 + i as f32 * sy);
                if x > 1e-4 && x < 1.0 - 1e-4 {
                    v.push(line([x, 0.0, x, 1.0]));
                }
                if y > 1e-4 && y < 1.0 - 1e-4 {
                    v.push(line([0.0, y, 1.0, y]));
                }
            }
            v
        }
        SafeArea::Diagonals => vec![line([0.0, 0.0, 1.0, 1.0]), line([0.0, 1.0, 1.0, 0.0])],
        SafeArea::Center => vec![Guide { name: "", shape: Shape::Cross([0.5; 2]) }],
    }
}
