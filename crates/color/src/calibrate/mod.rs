//! Calibration of a display (hw-probe): colours that are shown and measured, what the display makes of codes (`model`), the LUT that makes of it what it should be, and how far it
//! is from that. Light is XYZ of the CIE 1931 observer (2 degrees) in cd/m², as probes say it.
//!
//! What a display should be: the primaries and the white of its space (BT.709-6 table 1, BT.2020-2 table 1, SMPTE EG 432-1 for P3 with D65: `Gamut::primaries`), and the curve of
//! its codes: for a gamma of 2.4 that of BT.1886 (annex 1, with the black that the display has), for the others the curve of the space between black and white.
//! How far: CIEDE2000 (ISO/CIE 11664-6) of CIE L*a*b* (ISO/CIE 11664-4) against the white that it should have.
pub mod files;
mod model;
mod simulated;
pub use model::Model;
pub use simulated::Simulated;

use crate::chart::Chart;
use crate::matrix::{Mat3, Xy, white_xyz};
use crate::space::{Category, ColorSpace, SpaceDef, find_space};
use crate::transfer::Transfer;
use pn_base::*;
use serde::{Deserialize, Serialize};

pub type Light = [f64; 3];

/// Something that says how much light of which colour a display gives.
pub trait Probe: Send {
    fn name(&self) -> String;
    /// The light of what the display shows now. `sent`: the codes that it was sent (after the LUT, where one is tried), for those that know the display by them.
    fn read(&mut self, sent: [f64; 3]) -> Result<Light>;
}
/// A colour that is shown: codes from 0 to 1 of the space that is calibrated.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    pub name: String,
    pub code: [f64; 3],
}
/// What was measured of a colour.
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reading {
    pub code: [f64; 3],
    pub light: Light,
}
/// How many colours are measured.
pub const SETS: [&str; 3] = ["quick", "standard", "fine"];
/// Colours that are the same.
const SAME: f64 = 1e-6;
/// Readings of this far are of a patch: half a code of 8 bits, as programs round to.
pub const NEAR: f64 = 0.002;

pub fn near(a: [f64; 3], b: [f64; 3], by: f64) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() <= by)
}
/// What a code is called.
pub fn name(c: [f64; 3]) -> String {
    let p = |x: f64| {
        let v = (x * 1000.0).round() / 10.0;
        if v.fract() == 0.0 { format!("{v:.0}") } else { format!("{v:.1}") }
    };
    let top = c[0].max(c[1]).max(c[2]);
    let lit = c.map(|x| x == top);
    let pure = c.iter().all(|x| *x == top || *x == 0.0);
    let hue = match lit {
        [true, true, true] => "Grey",
        [true, false, false] => "Red",
        [false, true, false] => "Green",
        [false, false, true] => "Blue",
        [false, true, true] => "Cyan",
        [true, false, true] => "Magenta",
        [true, true, false] => "Yellow",
        _ => "",
    };
    match (top, pure) {
        (0.0, _) => "Black".into(),
        (1.0, true) if hue == "Grey" => "White".into(),
        (_, true) => format!("{hue} {} %", p(top)),
        _ => format!("{} / {} / {} %", p(c[0]), p(c[1]), p(c[2])),
    }
}
/// The colours that say what a display does: white and black first (a display warms up), its greys, each of its colours alone, and a grid of all.
pub fn patches(set: &str) -> Vec<Patch> {
    let (greys, ramp, grid) = match set {
        "fine" => (32, 16, 9),
        "standard" => (20, 10, 5),
        _ => (10, 8, 3),
    };
    let mut codes: Vec<[f64; 3]> = vec![[1.0; 3], [0.0; 3]];
    codes.extend((1..greys).rev().map(|i| [i as f64 / greys as f64; 3]));
    for c in 0..3 {
        codes.extend((1..=ramp).rev().map(|i| std::array::from_fn(|k| if k == c { i as f64 / ramp as f64 } else { 0.0 })))
    }
    let g = |i: usize| i as f64 / (grid - 1) as f64;
    for i in 0..grid * grid * grid {
        codes.push([g(i % grid), g(i / grid % grid), g(i / grid / grid)])
    }
    named(codes)
}
/// The colours that a calibrated display is looked at with: greys, its colours and those between them, and the 24 of a colour chart (`chart`), as codes of the space.
pub fn checks(sp: ColorSpace) -> Vec<Patch> {
    let mut codes: Vec<[f64; 3]> = vec![[1.0; 3], [0.0; 3]];
    codes.extend((1..10).rev().map(|i| [i as f64 / 10.0; 3]));
    for top in [1.0, 0.75] {
        for m in [1, 2, 4, 6, 5, 3u32] {
            codes.push(std::array::from_fn(|k| if m >> k & 1 == 1 { top } else { 0.0 }))
        }
    }
    let mut v = named(codes);
    if let Some(c) = Chart::named("colorchecker") {
        let light = c.light(sp.gamut, sp.gamut.white());
        v.extend(light.iter().enumerate().map(|(i, l)| Patch { name: format!("Chart {}", i + 1), code: l.map(|x| (sp.tf.encode(x.max(0.0)).clamp(0.0, 1.0) * 1e6).round() / 1e6) }))
    }
    v
}
fn named(codes: Vec<[f64; 3]>) -> Vec<Patch> {
    let mut v: Vec<Patch> = vec![];
    for c in codes {
        if !v.iter().any(|p| near(p.code, c, SAME)) {
            v.push(Patch { name: name(c), code: c })
        }
    }
    v
}
/// What a display should be.
#[derive(Clone, Debug)]
pub struct Target {
    pub space: &'static SpaceDef,
    /// Light of white, in cd/m².
    pub white: f64,
    /// Of black: the display's own, with the colour that it has (no code has less).
    pub black: Light,
}
impl Target {
    /// Why a space is none that a display is calibrated to.
    pub fn space(id: &str) -> Result<&'static SpaceDef> {
        let d = find_space(id).with_context(|| format!("{id} is no colour space"))?;
        ensure!(d.cat == Category::Display && !matches!(d.space.tf, Transfer::Pq | Transfer::Hlg | Transfer::Dcdm | Transfer::Rec709Oetf | Transfer::Linear), "a display is calibrated for SDR (Rec.709, Rec.2020, P3, sRGB), and the output of the project is {}: set one of them first", d.name);
        Ok(d)
    }
    pub fn new(space: &'static SpaceDef, white: f64, black: Light) -> Target {
        Target { space, white, black: black.map(|x| x.clamp(0.0, white * 0.5)) }
    }
    /// Of one channel, as a share of white.
    fn curve(&self, v: f64) -> f64 {
        let b = self.black[1] / self.white;
        if self.space.space.tf == Transfer::Gamma24 {
            // BT.1886 annex 1: L = a (V + b)^2.4, with a and b of the light of white and black
            let r = b.powf(1.0 / 2.4);
            return ((1.0 - r) * v.clamp(0.0, 1.0) + r).powf(2.4);
        }
        b + (1.0 - b) * self.space.space.tf.decode(v.clamp(0.0, 1.0))
    }
    /// What a code should be.
    pub fn light(&self, code: [f64; 3]) -> Light {
        let b = self.black[1] / self.white;
        let l = self.space.space.gamut.to_xyz().apply(code.map(|v| self.curve(v) - b));
        std::array::from_fn(|i| l[i] * self.white + self.black[i])
    }
    /// CIE L*a*b* against the white that it should have.
    pub fn lab(&self, l: Light) -> [f64; 3] {
        lab(l, white_xyz(self.space.space.gamut.white()).map(|x| x * self.white))
    }
    /// How far light is from what the code should be.
    pub fn off(&self, r: &Reading) -> f64 {
        crate::de2000(self.lab(self.light(r.code)), self.lab(r.light))
    }
}
/// f of CIE L*a*b* (ISO/CIE 11664-4).
pub(crate) fn f(t: f64) -> f64 {
    if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 }
}
pub(crate) fn lab_of(v: [f64; 3]) -> [f64; 3] {
    [116.0 * v[1] - 16.0, 500.0 * (v[0] - v[1]), 200.0 * (v[1] - v[2])]
}
pub fn lab(l: Light, white: Light) -> [f64; 3] {
    lab_of(std::array::from_fn(|i| f(l[i].max(0.0) / white[i])))
}
/// Chromaticity (x, y).
pub fn xy(l: Light) -> Xy {
    let s = l[0] + l[1] + l[2];
    if s > 0.0 { (l[0] / s, l[1] / s) } else { (0.0, 0.0) }
}
/// Y, x, y as XYZ.
pub fn from_yxy(v: [f64; 3]) -> Light {
    if v[2] > 0.0 { [v[0] * v[1] / v[2], v[0], v[0] * (1.0 - v[1] - v[2]) / v[2]] } else { [0.0, v[0], 0.0] }
}
/// The correlated colour temperature of a white. Source: McCamy 1992, "Correlated color temperature as an explicit function of chromaticity coordinates", Color Research
/// and Application 17, 142-144; within 2 K of the exact one from 2856 to 6504 K.
pub fn cct((x, y): Xy) -> f64 {
    let n = (x - 0.3320) / (0.1858 - y);
    ((449.0 * n + 3525.0) * n + 6823.3) * n + 5520.33
}
/// What readings say of a display, against what it should be.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Summary {
    pub colours: usize,
    pub mean: f64,
    pub max: f64,
    /// The one that is the farthest.
    pub worst: [f64; 3],
    /// cd/m².
    pub white: f64,
    pub black: f64,
    pub white_xy: Xy,
    pub kelvin: f64,
    /// Of the greys from a tenth to nine tenths, where there are at least three.
    pub gamma: Option<f64>,
}
/// None without a white.
pub fn summary(t: &Target, r: &[Reading]) -> Option<Summary> {
    let at = |c: f64| mean(r, [c; 3]);
    let white = at(1.0)?;
    let black = at(0.0).unwrap_or_default();
    let off: Vec<f64> = r.iter().map(|x| t.off(x)).collect();
    let far = (0..off.len()).max_by(|a, b| off[*a].total_cmp(&off[*b]))?;
    let greys: Vec<(f64, f64)> = r
        .iter()
        .filter(|x| x.code[0] == x.code[1] && x.code[1] == x.code[2] && (0.0999..=0.9001).contains(&x.code[0]))
        .map(|x| (x.code[0].ln(), (x.light[1] - black[1]) / (white[1] - black[1])))
        .filter(|x| x.1 > 0.0)
        .map(|x| (x.0, x.1.ln()))
        .collect();
    let gamma = (greys.len() >= 3).then(|| greys.iter().map(|g| g.0 * g.1).sum::<f64>() / greys.iter().map(|g| g.0 * g.0).sum::<f64>());
    Some(Summary { colours: r.len(), mean: off.iter().sum::<f64>() / off.len() as f64, max: off[far], worst: r[far].code, white: white[1], black: black[1], white_xy: xy(white), kelvin: cct(xy(white)), gamma })
}
/// What was measured of a colour, all its readings together.
pub fn mean(r: &[Reading], code: [f64; 3]) -> Option<Light> {
    let v: Vec<Light> = r.iter().filter(|x| near(x.code, code, SAME)).map(|x| x.light).collect();
    (!v.is_empty()).then(|| std::array::from_fn(|i| v.iter().map(|l| l[i]).sum::<f64>() / v.len() as f64))
}
/// A reading that can be one: numbers, no light below none (a little, which probes say of black), none above what displays have.
pub fn sensible(l: Light) -> Result<Light> {
    ensure!(l.iter().all(|x| x.is_finite() && (-0.5..=30000.0).contains(x)), "a reading is X, Y and Z in cd/m², from 0 to 30000, not {l:?}");
    Ok(l.map(|x| x.max(0.0)))
}
/// Whether readings say enough to correct a display; what is missing otherwise.
pub fn lacks(r: &[Reading]) -> Vec<&'static str> {
    let has = |c: [f64; 3]| mean(r, c).is_some();
    let ramp = |k: usize| r.iter().filter(|x| (0..3).all(|i| (x.code[i] > 0.0) == (i == k))).count();
    let mut v = vec![];
    for (is, n) in [(has([1.0; 3]), "white"), (has([0.0; 3]), "black"), (has([1.0, 0.0, 0.0]) && ramp(0) >= 3, "red"), (has([0.0, 1.0, 0.0]) && ramp(1) >= 3, "green"), (has([0.0, 0.0, 1.0]) && ramp(2) >= 3, "blue")] {
        if !is {
            v.push(n)
        }
    }
    v
}
/// The primaries of a display and its white as a matrix, for those who describe one.
pub(crate) fn matrix(p: [Xy; 3], w: Xy) -> Mat3 {
    crate::matrix::rgb_to_xyz(p[0], p[1], p[2], w)
}
