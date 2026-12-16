//! Display rendering transform: scene linear -> display linear.
//! Michaelis–Menten tonescale (the ACES 2.0 family), smooth distance-based gamut compression in display primaries, and a blend of per-channel and
//! hue-preserving tone mapping. In gamut by construction, no creases, path to white for every hue, exact for any display peak.
use crate::aces2::Aces2;
use crate::matrix::*;
use crate::space::*;
use crate::transfer::*;
use std::sync::Arc;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Drt {
    None,
    Pounce,
    Filmic,
    /// The tone scale of ACES 2.0 with the colours of a rendering of Pounce.
    Aces,
    /// The output transform of ACES 2.0 as published (`aces2`).
    Aces2,
    /// The brightness and the colourfulness of `Pounce`, with the hue of the light.
    Hue,
    /// `Pounce`, but colourful light keeps its hue and more of its colour. What new projects begin with.
    Pounce2,
}
impl Drt {
    pub fn parse(s: &str) -> Drt {
        match s {
            "none" => Drt::None,
            "filmic" => Drt::Filmic,
            "aces" => Drt::Aces,
            "aces2" => Drt::Aces2,
            "hue" => Drt::Hue,
            "pounce2" => Drt::Pounce2,
            _ => Drt::Pounce,
        }
    }
}

/// Scene light -> display light of a neutral. `f = m2 (x / (x + s2))^g`, toe `f² / (f + t1)`, shoulder `y / √(1 + k y²)`, all in units of 100 nits.
/// SDR (and ACES) is the Michaelis–Menten curve of ACES 2.0 (D. Siragusano), which reaches the peak by itself (k = 0). HDR is the system curve of
/// BT.2100 (gamma 1.2) through reference white, rolled off into the peak of the display (s2 far beyond any light, so the fraction is a power).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Tonescale {
    pub n: f64,
    pub g: f64,
    pub t1: f64,
    pub s2: f64,
    pub m2: f64,
    pub k: f64,
    /// Power of the light before the curve (`contrast`); what it is about is in `s2`.
    pub p: f64,
    /// How a picture of a camera that clips goes to white.
    pub shoulder: Option<Shoulder>,
}
/// The way to display white of a camera that clips: in display code over stops a straight line or a falling parabola, so highlights are never
/// steeper than what is below them, and white is reached where the camera clips and not before.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Shoulder {
    /// Scene light where it leaves the plain curve, with its value and slope: display code (gamma 2.4), per stop.
    pub from: f64,
    pub code: f64,
    pub slope: f64,
    /// Code = `code + slope d - bend d²`, d stops above `from`, at most `stops`.
    pub bend: f64,
    pub stops: f64,
    /// Scene light at which the camera clips.
    pub clip: f64,
}
impl Shoulder {
    fn at(&self, x: f64) -> f64 {
        let d = (x / self.from).log2().min(self.stops);
        (self.code + d * (self.slope - self.bend * d)).min(1.0).powf(2.4)
    }
}
/// Scene light that the SDR curve turns into display white.
const SDR_HIT: f64 = 128.0;
impl Tonescale {
    pub fn new(peak: f64) -> Tonescale {
        Tonescale::with(peak, 1.15, 10.013)
    }
    /// g: contrast, mid: nits of 18 % grey at 100-nit peak.
    pub fn with(peak: f64, g: f64, mid: f64) -> Tonescale {
        let (n, nr, c, wg, t1, r_min, r_max) = (peak, 100.0, 0.18, 0.14, 0.04, SDR_HIT, 896.0);
        let r_hit = r_min + (r_max - r_min) * ((n / nr).ln() / (10000.0f64 / 100.0).ln());
        let m0 = n / nr;
        let m1 = 0.5 * (m0 + (m0 * (m0 + 4.0 * t1)).sqrt());
        let u = ((r_hit / m1) / ((r_hit / m1) + 1.0)).powf(g);
        let m = m1 / u;
        let wi = (n / 100.0).log2();
        let ct = mid / nr * (1.0 + wi * wg);
        let gip = 0.5 * (ct + (ct * (ct + 4.0 * t1)).sqrt());
        let k = (gip / m).powf(1.0 / g);
        let gipp2 = -(m1 * k) / (k - 1.0);
        let w2 = c / gipp2;
        let s2 = w2 * m1;
        let u2 = ((r_hit / m1) / ((r_hit / m1) + w2)).powf(g);
        Tonescale { n, g, t1, s2, m2: m1 / u2, k: 0.0, p: 1.0, shoulder: None }
    }
    /// Diffuse white (1.0) is `white` nits and 18 % grey a gamma of `g` below it (1.2: 26 nits for 203, BT.2408), whatever the peak. A display must
    /// leave room above white: it is at most 0.8 of the peak.
    pub fn hdr(peak: f64, white: f64, g: f64) -> Tonescale {
        let (t1, s2) = (0.002, 1e4);
        let (p, w) = (peak / 100.0, (white / 100.0).min(0.8 * peak / 100.0));
        let y = w / (1.0 - (w / p).powi(2)).sqrt();
        let f = 0.5 * (y + (y * (y + 4.0 * t1)).sqrt());
        Tonescale { n: peak, g, t1, s2, m2: f * (1.0 + s2).powf(g), k: p.powi(-2), p: 1.0, shoulder: None }
    }
    /// Of light `about (x / about)^k`: `x / (x + s2)` becomes `x^k / (x^k + s2 about^(k − 1))`.
    fn power(self, k: f64, about: f64) -> Tonescale {
        if k == 1.0 { self } else { Tonescale { p: k, s2: self.s2 * about.powf(k - 1.0), ..self } }
    }
    /// Light at which the camera clips becomes display white. Up to diffuse white the curve is that of every camera (so they match there) when the
    /// camera has room above it; D-Log M and HLG have less than two stops, which no falling slope can bridge from there: they leave the plain curve
    /// at its steepest place (a stop above grey) at the earliest and are within 0.007 of it at diffuse white.
    pub fn clip(self, clip: f64) -> Tonescale {
        /// What a tangent has to spare at the clipping point: how much the shoulder bends.
        const SPARE: f64 = 0.012;
        let code = |x: f64| (self.plain(x) / self.n).max(0.0).powf(1.0 / 2.4);
        let slope = |x: f64| (code(x * 1.001) - code(x / 1.001)) / (2.0 * 1.001f64.log2());
        let room = |x: f64| code(x) + slope(x) * (clip / x).log2() - 1.0;
        let halve = |mut lo: f64, mut hi: f64, ok: &dyn Fn(f64) -> bool| {
            for _ in 0..14 {
                let m = (lo * hi).sqrt();
                if ok(m) { lo = m } else { hi = m }
            }
            lo
        };
        // below its steepest place the plain curve bends the other way
        let steepest = (0..=20).map(|i| 0.18 * (i as f64 * 0.1).exp2()).map(|x| (slope(x), x)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
        if clip <= steepest {
            return self;
        }
        let mut from = if room(1.0) >= SPARE { 1.0 } else { halve(steepest, 1.0, &|x| room(x) >= SPARE) };
        let full = |x: f64| code(x) + 0.5 * slope(x) * (clip / x).log2() < 1.0;
        if from == 1.0 && !full(1.0) {
            // so much room that a parabola from here would be level before the end
            from = halve(clip, 1.0, &full)
        }
        let (v, m, stops) = (code(from), slope(from), (clip / from).log2());
        let bend = ((v + m * stops - 1.0) / (stops * stops)).max(0.0);
        // what cannot reach white before the camera clips goes on in a straight line
        let stops = if bend > 0.0 { stops } else { (1.0 - v) / m };
        Tonescale { shoulder: Some(Shoulder { from, code: v, slope: m, bend, stops, clip }), ..self }
    }
    /// The curve without the shoulder of a camera.
    pub fn plain(&self, x: f64) -> f64 {
        let x = x.max(0.0);
        let x = if self.p == 1.0 { x } else { x.powf(self.p) };
        let f = self.m2 * (x / (x + self.s2)).powf(self.g);
        let y = f * f / (f + self.t1);
        y / (1.0 + self.k * y * y).sqrt() * 100.0
    }
    /// scene linear -> nits
    pub fn fwd(&self, x: f64) -> f64 {
        match self.shoulder {
            Some(s) if x > s.from => s.at(x) * self.n,
            _ => self.plain(x),
        }
    }
    /// nits -> scene linear
    pub fn inv(&self, nits: f64) -> f64 {
        let h = nits.clamp(0.0, self.n * 0.999_999) / 100.0;
        if let Some(s) = self.shoulder {
            let up = (h * 100.0 / self.n).powf(1.0 / 2.4) - s.code;
            if up > 0.0 {
                let d = 2.0 * up / (s.slope + (s.slope * s.slope - 4.0 * s.bend * up).max(0.0).sqrt());
                return s.from * d.exp2();
            }
        }
        self.plain_inv(nits)
    }
    /// The inverse of `plain`.
    pub fn plain_inv(&self, nits: f64) -> f64 {
        let h = nits.clamp(0.0, self.n * 0.999_999) / 100.0;
        let h = h / (1.0 - self.k * h * h).sqrt();
        let f = 0.5 * (h + (h * (h + 4.0 * self.t1)).sqrt());
        let r = (f / self.m2).powf(1.0 / self.g);
        let x = self.s2 * r / (1.0 - r).max(1e-9);
        if self.p == 1.0 { x } else { x.powf(1.0 / self.p) }
    }
}
/// Small purity reduction toward neutral with a controllable direction per primary; neutral stays neutral.
/// `r[c]` = share of primary c that leaks into the other two, `rot[c]` = how that share is split (0.5 all to the next channel, -0.5 all to the previous).
pub fn inset(r: [f64; 3], rot: [f64; 3]) -> Mat3 {
    let mut m = [0.0; 9];
    for c in 0..3 {
        let (a, b) = ((c + 1) % 3, (c + 2) % 3);
        m[c * 3 + c] = 1.0 - r[c];
        m[a * 3 + c] = r[c] * (0.5 + rot[c]);
        m[b * 3 + c] = r[c] * (0.5 - rot[c]);
    }
    for i in 0..3 {
        let sum: f64 = m[i * 3..i * 3 + 3].iter().sum();
        for x in &mut m[i * 3..i * 3 + 3] {
            *x /= sum;
        }
    }
    Mat3(m)
}

/// Character of a rendering: how strongly highlights follow the per-channel (film-like) or the hue-preserving path.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Character {
    /// 0 = hue preserving, 1 = per channel.
    pub per_channel: f64,
    /// Display light (1 = peak) at which half of the per-channel share is reached: in the toe it would turn every colour to the nearest primary.
    pub toe: f64,
    /// Exponent of the path to white of the hue-preserving branch (higher = later).
    pub white_power: f64,
    /// Blues: how much more green than red they get when the gamut is compressed, and how much earlier green goes to white than red. Without it
    /// they turn violet on the way (the Abney effect of additive white).
    pub blue: (f64, f64),
    /// Start of gamut compression as a fraction of the gamut boundary distance.
    pub threshold: f64,
    /// Saturation of scene light around its luminance.
    pub saturation: f64,
    pub contrast: f64,
    pub mid_nits: f64,
    pub inset: ([f64; 3], [f64; 3]),
    /// Diffuse white and grey of HDR follow the project's reference white, and SDR white is where the camera clips. Otherwise the curve is that of
    /// the standard, whatever the source and the graphics in the picture.
    pub adapts: bool,
}
impl Drt {
    pub fn character(self) -> Character {
        // blue leaks mostly into green so that bright blues travel through cyan-ish white instead of purple
        let base = Character {
            per_channel: 0.42,
            toe: 0.05,
            white_power: 3.0,
            blue: (1.0, 0.6),
            threshold: 0.86,
            saturation: 1.08,
            contrast: 1.15,
            mid_nits: 11.1,
            inset: ([0.012, 0.012, 0.03], [0.0, 0.0, -0.40]),
            adapts: true,
        };
        match self {
            Drt::Filmic => {
                Character { per_channel: 0.85, white_power: 2.6, contrast: 1.32, mid_nits: 10.4, threshold: 0.82, saturation: 1.0, ..base }
            }
            Drt::Aces | Drt::Aces2 => {
                Character { per_channel: 0.25, white_power: 2.2, threshold: 0.88, saturation: 1.0, mid_nits: 10.013, adapts: false, ..base }
            }
            _ => base,
        }
    }
}

/// Complete transform from linear node RGB to an encoded display color space. The result is inside the display gamut by construction:
/// gamut compression leaves no negative component, and both tone-mapping branches stay within 0..peak.
#[derive(Clone, Debug)]
pub struct DrtParams {
    pub drt: Drt,
    /// node linear RGB -> display linear RGB (with the inset and the saturation folded in when a DRT is active)
    pub to_display: Mat3,
    /// Compression scale per channel (distance at which the curve reaches the boundary is `limit`).
    pub rgc_scale: [f64; 3],
    pub ch: Character,
    /// Green (share of blue) that keeps Rec.709 blue a blue in this gamut.
    pub green: f64,
    pub ts: Tonescale,
    pub peak: f64,
    /// nits represented by linear 1.0 of `out.tf`
    pub scale: f64,
    pub out: ColorSpace,
    /// A rendering that gives every colour the hue of its light back.
    pub hue: Option<HueOf>,
    /// One that does so with colourful light alone.
    pub vivid: Option<Vivid>,
    /// Against that of the look.
    pub contrast: f64,
    /// ACES 2.0: `to_display` goes to AP1.
    pub aces: Option<Arc<Aces2>>,
    /// Light above white of a photograph.
    pub above: Option<Above>,
    /// Blue goes to white later still (`Vivid::blue`): of photographs that were made to look as their cameras showed them.
    pub late_blue: bool,
}
/// A photograph on an HDR display is the one that an SDR display shows, to the last colour, up to half of its white. From there on its highlights keep the contrast
/// that they have at that place instead of being pressed into white: in display code over stops a straight line. So what is nearly white stays at white, and what the
/// SDR picture has at its white (a lamp, the sun on water, clouds) lies above it. Film (`Tonescale::hdr`) is graded for its display; a photograph is developed for
/// white, and by that curve a white wall of it would have four times its light.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Above {
    /// Scene light where it begins, with its display code (gamma 2.4, 1 = white) and what a stop more adds to it.
    pub from: f64,
    pub code: f64,
    pub slope: f64,
    /// How much of it there is: 0 none, 1 all of it, 2 twice as many stops.
    pub share: f64,
}
/// Times white that a photograph is at most: it is made for a display of 1000 nits.
pub const ABOVE_MOST: f64 = HLG_PEAK / HDR_WHITE_NITS;
impl Above {
    /// How many times as much light there is of scene light `x` as in SDR, where it has `sdr` (1 = white).
    pub fn gain(&self, x: f64, sdr: f64) -> f64 {
        if x <= self.from || sdr <= 0.0 {
            return 1.0;
        }
        let l = (self.code + self.slope * (x / self.from).log2()).powf(2.4);
        (l / sdr).max(1.0).powf(self.share).min(ABOVE_MOST / sdr)
    }
}
/// Where hue is told from: OKLab (B. Ottosson, 2020), of linear light through three cones.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct HueOf {
    /// Cones of the light (node linear RGB) and of the picture (display linear RGB); white is 1, 1, 1.
    pub light: Mat3,
    pub shown: Mat3,
}
/// The cones of OKLab by XYZ (D65), and what their cube roots are made into: lightness and two opponents.
const CONES: Mat3 = Mat3([0.8189330101, 0.3618667424, -0.1288597137, 0.0329845436, 0.9293118715, 0.0361456387, 0.0482003018, 0.2643662691, 0.6338517070]);
const OPPONENTS: Mat3 = Mat3([0.2104542553, 0.7936177850, -0.0040720468, 1.9779984951, -2.4285922050, 0.4505937099, 0.0259040371, 0.7827717662, -0.8086757660]);
/// The inverse of the two opponents' rows: roots of the cones per unit of a and of b.
const ROOTS: [[f64; 3]; 2] = [[0.3963377774, -0.1055613458, -0.0894841775], [0.2158037573, -0.0638541728, -1.2914855480]];
/// From this share of what the display can show of a hue on, colours come nearer to its boundary without reaching it.
pub const HUE_KNEE: f64 = 0.9;
/// Steps in which the boundary is found (20 in the shader, whose numbers end there), and the widest chroma per lightness that is looked at.
pub const HUE_STEPS: usize = 40;
pub const HUE_WIDEST: f64 = 1.5;
impl HueOf {
    fn new(from: Gamut, out: Gamut) -> HueOf {
        let mut shown = CONES.mul(&out.to_xyz());
        for r in shown.0.chunks_mut(3) {
            let sum: f64 = r.iter().sum();
            r.iter_mut().for_each(|x| *x /= sum);
        }
        HueOf { light: shown.mul(&from.to(out)), shown }
    }
    /// `o` (display linear 0..1) with the lightness and the chroma that it has and the hue of `light`; where the display cannot show as much of that
    /// hue, less chroma.
    fn kept(&self, light: [f64; 3], o: [f64; 3]) -> [f64; 3] {
        let lab = |m: &Mat3, v: [f64; 3]| OPPONENTS.apply(m.apply(v).map(f64::cbrt));
        let ([l, a, b], [whole, ha, hb]) = (lab(&self.shown, o), lab(&self.light, light));
        let (c, h) = (a.hypot(b), ha.hypot(hb));
        if l <= 1e-6 || c <= 0.0 || h <= 1e-6 * whole.abs() {
            return o;
        }
        // the light of a channel along this hue, in lightness cubed: a cubic of the chroma per lightness
        let root: [f64; 3] = std::array::from_fn(|i| (ROOTS[0][i] * ha + ROOTS[1][i] * hb) / h);
        let back = self.shown.inverse();
        let (k1, k2, k3) = (back.apply(root), back.apply(root.map(|x| x * x)), back.apply(root.map(|x| x * x * x)));
        let at = |s: f64| -> [f64; 3] { std::array::from_fn(|i| 1.0 + s * (3.0 * k1[i] + s * (3.0 * k2[i] + s * k3[i]))) };
        let (cube, top) = (l * l * l, 1.0 / (l * l * l));
        let (mut lo, mut hi) = (0.0, HUE_WIDEST);
        for _ in 0..HUE_STEPS {
            let m = 0.5 * (lo + hi);
            if at(m).iter().all(|p| *p >= 0.0 && *p <= top) { lo = m } else { hi = m }
        }
        let x = c / l / lo.max(1e-9);
        let x = if x > HUE_KNEE { HUE_KNEE + (1.0 - HUE_KNEE) * (1.0 - (-(x - HUE_KNEE) / (1.0 - HUE_KNEE)).exp()) } else { x };
        at(x * lo).map(|p| (p * cube).clamp(0.0, 1.0))
    }
}
/// What `Pounce2` does with colourful light: the picture has its hue (OKLab, as in `HueOf`) and goes to white later. What is brighter than white paper has more and more of
/// the hue that `Pounce` gives it. Light that is not colourful is as in `Pounce`, to the bit: greys, skin, most of a sky.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Vivid {
    /// Linear node RGB -> linear RGB of the display -> cones.
    pub light: Mat3,
    pub shown: Mat3,
}
/// Colourful is light by its chroma per lightness: not at all up to the first (skin has 0.05 to 0.12), wholly from the second on (the orange of a chart has 0.22).
pub const VIVID: [f64; 2] = [0.12, 0.22];
/// From this light of the display on (1: its peak; white paper is there) the hue comes nearer to that of `Pounce`, which it has at the peak.
pub const VIVID_NEAR: f64 = 0.5;
/// How much more the power of its way to white is then.
pub const VIVID_LATER: f64 = 3.0;
/// With `late_blue`: the hue of skies in OKLab (260°: cosine and sine), from where on one is near it (30° to either side), the chroma per lightness with which it begins and at which
/// it is whole, and how much more the power is then. Cameras show a sky that is bright and strong at once; what is paler has none of it.
pub const BLUE: [f64; 2] = [-0.17364817766693, -0.98480775301221];
pub const BLUE_NEAR: f64 = 0.86602540378444;
pub const BLUE_FROM: [f64; 2] = [0.02, 0.2];
pub const BLUE_LATER: f64 = 6.0;
/// Light of the brightest channel (display RGB of the scene, grey 0.18) that the tone of each channel takes at most, smoothly: there `a` times the
/// share of a channel is what makes it white, and of light thousands of times above white a share next to nothing would make it white at once where the
/// gamut compression gives none (a step). Below a tenth of it the light is the same to a part in 10⁷; SDR is white from 128 on.
pub const PER_CHANNEL_LIGHT: f64 = 400.0;
/// How sharply light comes to `PER_CHANNEL_LIGHT`.
pub const PER_CHANNEL_POWER: f64 = 6.0;
/// The light that the tone of each channel takes of `a`: `a` far below `PER_CHANNEL_LIGHT`, at most that far above it.
pub fn per_channel_light(a: f64) -> f64 {
    bounded(a, PER_CHANNEL_LIGHT)
}
/// `a` far below `most`, `most` far above it, smoothly.
pub(crate) fn bounded(a: f64, most: f64) -> f64 {
    let x = (a / most).min(1e6); // (as the GPU, whose floats have no sixth power of more)
    most * x / (1.0 + x.powf(PER_CHANNEL_POWER)).powf(1.0 / PER_CHANNEL_POWER)
}
/// A channel has at least about half of this share of the brightest one: what the display cannot show has the hue of what it shows instead.
pub const VIVID_FLOOR: f64 = 0.01;
/// From this share of the way from grey to what the display can show on, colours come nearer to it without reaching it.
pub const VIVID_KNEE: f64 = 0.9;
fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
impl Vivid {
    fn new(from: Gamut, out: Gamut) -> Vivid {
        Vivid { light: from.to(out), shown: HueOf::new(out, out).shown }
    }
    /// The hue of light (a direction) and how colourful it is, 0 to 1; and how much it is the blue of skies.
    fn of(&self, light: [f64; 3]) -> ([f64; 2], f64, f64) {
        let d = self.light.apply(light);
        let top = d[0].max(d[1]).max(d[2]);
        if top <= 0.0 {
            return ([0.0; 2], 0.0, 0.0);
        }
        let floor = |x: f64| 0.5 * (x + (x * x + VIVID_FLOOR * VIVID_FLOOR).sqrt());
        let [l, a, b] = OPPONENTS.apply(self.shown.apply(d.map(|x| floor(x / top))).map(f64::cbrt));
        let c = a.hypot(b);
        let x = (c / l - VIVID[0]) / (VIVID[1] - VIVID[0]);
        let near = (a * BLUE[0] + b * BLUE[1]) / c.max(1e-9);
        let blue = smooth((near - BLUE_NEAR) / (1.0 - BLUE_NEAR)) * smooth((c / l - BLUE_FROM[0]) / (BLUE_FROM[1] - BLUE_FROM[0]));
        if x > 0.0 { ([a / c, b / c], smooth(x), blue) } else { ([0.0; 2], 0.0, blue) }
    }
    /// `o` (display linear 0..1) with the lightness and the chroma that it has, turned to `hue` by `share`; what is then outside of the display goes towards grey.
    fn turned(&self, o: [f64; 3], hue: [f64; 2], share: f64) -> [f64; 3] {
        let [l, a, b] = OPPONENTS.apply(self.shown.apply(o).map(f64::cbrt));
        let c = a.hypot(b);
        if l <= 1e-6 || c <= 1e-6 * l {
            return o;
        }
        let (x, y) = (a / c + (hue[0] - a / c) * share, b / c + (hue[1] - b / c) * share);
        let s = c / l / x.hypot(y).max(1e-6);
        let p = self.shown.inverse().apply(std::array::from_fn(|i| (1.0 + s * (ROOTS[0][i] * x + ROOTS[1][i] * y)).powi(3)));
        let (grey, room) = (l * l * l, (1.0 / (l * l * l) - 1.0).max(1e-6));
        let far = p.iter().fold(0.0f64, |m, p| m.max(1.0 - p));
        let k = if far > VIVID_KNEE { (1.0 - (1.0 - VIVID_KNEE) * (-(far - VIVID_KNEE) / (1.0 - VIVID_KNEE)).exp()) / far } else { 1.0 };
        let k = k.min(1.0 / p.iter().fold(1.0f64, |m, p| m.max((p - 1.0) / room)));
        p.map(|p| (grey * (1.0 + (p - 1.0) * k)).clamp(0.0, 1.0))
    }
}
/// Smooth distance compression exponent.
pub const RGC_POWER: f64 = 1.2;
fn compress(d: f64, thr: f64, scale: f64) -> f64 {
    if d <= thr {
        return d;
    }
    let x = (d - thr) / scale;
    thr + scale * x / (1.0 + x.powf(RGC_POWER)).powf(1.0 / RGC_POWER)
}
/// Scale that maps distance `limit` exactly onto the gamut boundary (1.0).
pub fn compress_scale(thr: f64, limit: f64) -> f64 {
    (limit - thr) / (((1.0 - thr) / (limit - thr)).powf(-RGC_POWER) - 1.0).powf(1.0 / RGC_POWER)
}
/// Saturation around the luminance of `g`.
fn saturate(g: Gamut, s: f64) -> Mat3 {
    let l = g.luma();
    Mat3(std::array::from_fn(|i| l[i % 3] * (1.0 - s) + if i % 4 == 0 { s } else { 0.0 }))
}
/// PQ or HLG.
pub fn is_hdr(s: ColorSpace) -> bool {
    matches!(s.tf, Transfer::Pq | Transfer::Hlg)
}
impl DrtParams {
    pub fn new(drt: Drt, from: Gamut, out: ColorSpace, peak_nits: f64) -> DrtParams {
        let hdr = is_hdr(out);
        let peak = if hdr { peak_nits.clamp(100.0, 10000.0) } else { 100.0 };
        let ch = drt.character();
        let m = from.to(out.gamut);
        let shape = saturate(out.gamut, ch.saturation).mul(&inset(ch.inset.0, ch.inset.1));
        let to_display = if drt == Drt::None { m } else { shape.mul(&m) };
        // how far real camera colors (Rec.2020 boundary with some margin) reach outside this display gamut, per channel
        let mut limit = [1.15f64; 3];
        let reach = shape.mul(&Gamut::Rec2020.to(out.gamut));
        for p in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [1., 1., 0.], [0., 1., 1.], [1., 0., 1.]] {
            let d = reach.apply(p);
            let a = d[0].max(d[1]).max(d[2]);
            for c in 0..3 {
                limit[c] = limit[c].max((a - d[c]) / a * 1.04);
            }
        }
        let rgc_scale = limit.map(|l| compress_scale(ch.threshold, l.min(1.9)));
        let b = shape.mul(&Gamut::Rec709.to(out.gamut)).apply([0.0, 0.0, 1.0]);
        let d = (b[2] - b[0]) / b[2];
        let green = ch.blue.0 * (d - compress(d, ch.threshold, rgc_scale[0]));
        let ts = Tonescale::with(peak, ch.contrast, ch.mid_nits);
        let hue = (drt == Drt::Hue).then(|| HueOf::new(from, out.gamut));
        let vivid = (drt == Drt::Pounce2).then(|| Vivid::new(from, out.gamut));
        let aces = (drt == Drt::Aces2).then(|| Aces2::of(peak, out.gamut));
        let to_display = if aces.is_some() { from.to(Gamut::Ap1) } else { to_display };
        let scale = if hdr { HDR_WHITE_NITS } else { 100.0 };
        let p = DrtParams { drt, to_display, rgc_scale, ch, green, ts, peak, scale, out, hue, vivid, contrast: 1.0, aces, above: None, late_blue: false };
        p.white(HDR_WHITE_NITS)
    }
    /// Colours stay in `limit`, which the gamut of the output holds (ACES 2.0 alone: its output transforms are made for one).
    pub fn limited(mut self, limit: Option<Gamut>) -> DrtParams {
        if let (Some(_), Some(g)) = (&self.aces, limit) {
            self.aces = Some(Aces2::of(self.peak, g))
        }
        self
    }
    /// The light of the scene (node RGB) that becomes `light` (display linear, 1 = peak). Exact for what the rendering can show.
    pub fn unrender(&self, light: [f64; 3]) -> Option<[f64; 3]> {
        let a = self.aces.as_ref()?;
        let rgb = self.out.gamut.to(a.limit).apply(light.map(|x| x * self.peak / 100.0));
        Some(self.to_display.inverse().apply(a.inverse(rgb, self.contrast)))
    }
    /// More or less contrast than the look has (1): light goes through a power about 18 % grey before the tone, with a reference white (HDR) about that white, so that
    /// what it turns about keeps its light and the slope there is as many times as steep. Before `white` and `clip`.
    pub fn contrast(mut self, k: f64) -> DrtParams {
        self.contrast = k;
        self.ts = self.ts.power(k, self.pivot());
        self
    }
    fn pivot(&self) -> f64 {
        if is_hdr(self.out) && self.ch.adapts { 1.0 } else { 0.18 }
    }
    /// Reference white of an HDR timeline, nits: graphics, SDR pictures and diffuse white of scene light are at this level (BT.2408: 203).
    pub fn white(mut self, nits: f64) -> DrtParams {
        if is_hdr(self.out) && self.ch.adapts {
            self.ts = Tonescale::hdr(self.peak, nits, 1.2 * self.ch.contrast / Drt::Pounce.character().contrast).power(self.contrast, self.pivot());
        }
        self
    }
    /// Light at which the camera clips, if known: the white of an SDR picture. In HDR clipped light is far above white anyway.
    pub fn clip(mut self, light: Option<f64>) -> DrtParams {
        if let (Some(x), false, true) = (light, is_hdr(self.out), self.ch.adapts) {
            self.ts = self.ts.clip(x);
        }
        self
    }
    /// The rendering of SDR on a PQ display: white at `white` nits, and `share` of the light above it. (`self` is of an SDR output with the gamut of `out`.)
    pub fn above(mut self, out: ColorSpace, white: f64, share: f64) -> DrtParams {
        let code = |x: f64| (self.ts.plain(x) / self.ts.n).powf(1.0 / 2.4);
        let from = self.ts.plain_inv(0.5 * self.ts.n);
        let slope = (code(from * 1.001) - code(from / 1.001)) / (2.0 * 1.001f64.log2());
        self.above = Some(Above { from, code: code(from), slope, share });
        (self.out, self.scale) = (out, white);
        self
    }
    pub fn late_blue(mut self, yes: bool) -> DrtParams {
        self.late_blue = yes;
        self
    }
    /// linear node RGB -> display linear 0..1 (1 = peak).
    pub fn render(&self, v: [f64; 3]) -> [f64; 3] {
        let d = self.to_display.apply(v);
        if let Some(a) = &self.aces {
            let top = self.peak / 100.0;
            return a.limit.to(self.out.gamut).apply(a.forward(d, self.contrast).map(|x| x.clamp(0.0, top) / top)).map(|x| x.clamp(0.0, 1.0));
        }
        let a = d[0].max(d[1]).max(d[2]);
        if a <= 0.0 {
            return [0.0; 3];
        }
        let ch = &self.ch;
        let mut n: [f64; 3] = std::array::from_fn(|c| (1.0 - compress((a - d[c]) / a, ch.threshold, self.rgc_scale[c])).max(0.0));
        let blue = (n[2] - n[0].max(n[1])).clamp(0.0, 1.0).powi(3);
        n[1] += self.green * blue;
        let t = (self.ts.plain(a) / self.peak).min(1.0);
        let (hue, vivid, sky) = self.vivid.map_or(([0.0; 2], 0.0, 0.0), |x| x.of(v));
        let sky = if self.late_blue { sky } else { 0.0 };
        let w = t.powf(ch.white_power + VIVID_LATER * vivid + BLUE_LATER * sky);
        // (of `t³` that is `t √t`, to the bit)
        let soon = if vivid > 0.0 || sky > 0.0 { w.sqrt() } else { t * t.sqrt() };
        let w = [w, w + ch.blue.1 * blue * (soon - w), w];
        let k = ch.per_channel * t / (t + ch.toe).max(1e-9);
        // a camera's shoulder is brightness alone: hue and purity are those of the light, the same for every camera
        let top = (self.ts.fwd(a) / self.peak).min(1.0);
        let gain = top / t.max(1e-9);
        // and what has clipped in all channels is white, whatever tint the encoder or a balance has left in it
        let all = self.ts.shoulder.map_or(0.0, |s| {
            let x = ((d[0].min(d[1]).min(d[2]) / s.clip - 0.75) / 0.23).clamp(0.0, 1.0);
            x * x * (3.0 - 2.0 * x)
        });
        let lit = per_channel_light(a);
        let o = std::array::from_fn(|c| {
            let pc = self.ts.plain(lit * n[c]) / self.peak;
            let hp = n[c] * t;
            let hp = hp + (t - hp) * w[c];
            let o = (hp + (pc - hp) * k) * gain;
            (o + (top - o) * all).clamp(0.0, 1.0)
        });
        match (&self.hue, &self.vivid) {
            (Some(h), _) => h.kept(v, o),
            (_, Some(x)) if vivid > 0.0 => x.turned(o, hue, vivid * (1.0 - smooth((t - VIVID_NEAR) / (1.0 - VIVID_NEAR)))),
            _ => o,
        }
    }
    /// linear node RGB -> light of the display.
    pub fn nits(&self, v: [f64; 3]) -> [f64; 3] {
        let o = self.render(v);
        let Some(u) = &self.above else { return o.map(|x| x * self.peak) };
        let d = self.to_display.apply(v);
        let k = self.scale * u.gain(d[0].max(d[1]).max(d[2]), self.top(d));
        o.map(|x| x * k)
    }
    /// What the brightest channel of display RGB becomes (1 = peak).
    fn top(&self, d: [f64; 3]) -> f64 {
        (self.ts.fwd(d[0].max(d[1]).max(d[2])) / self.peak).min(1.0)
    }
    /// linear node-space RGB -> encoded display RGB.
    pub fn apply(&self, v: [f64; 3]) -> [f64; 3] {
        if self.drt == Drt::None {
            return self.to_display.apply(v).map(|x| self.out.tf.encode(x));
        }
        let nits = self.nits(v);
        match self.out.tf {
            Transfer::Pq => nits.map(nits_to_pq),
            Transfer::Hlg => {
                // the peak of HLG is that of white: saturated light reaches less, the system gamma takes the rest
                let e = hlg_scene(nits, self.peak, self.out.gamut.luma());
                let m = e[0].max(e[1]).max(e[2]).max(1.0);
                e.map(|x| hlg_oetf(x / m))
            }
            t => nits.map(|n| t.encode(n / self.scale)),
        }
    }
}
/// The nominal display of HLG (BT.2100), and the one its pictures are converted to PQ for (BT.2408).
pub const HLG_PEAK: f64 = 1000.0;
/// Light of an HLG signal (linear, 1 = its reference white, RGB of luminance weights `luma`) -> nits on the nominal display.
pub fn hlg_light(v: [f64; 3], luma: [f64; 3]) -> [f64; 3] {
    let e = v.map(|x| x * HLG_WHITE);
    let y = (e[0] * luma[0] + e[1] * luma[1] + e[2] * luma[2]).max(1e-7);
    let k = HLG_PEAK * y.powf(hlg_gamma(HLG_PEAK) - 1.0);
    e.map(|x| x * k)
}
/// Highlights of a picture made for `from` nits on a display of `to` nits: the EETF of BT.2408 annex 5 on the largest component, black at 0.
/// Nothing is brighter than the display (super-whites).
pub fn eetf(nits: [f64; 3], from: f64, to: f64) -> [f64; 3] {
    let m = nits[0].max(nits[1]).max(nits[2]);
    if to >= from || m <= 0.0 {
        let k = (to / m.max(1e-9)).min(1.0);
        return nits.map(|n| n * k);
    }
    let top = nits_to_pq(from);
    let (e, max) = (nits_to_pq(m) / top, nits_to_pq(to) / top);
    let ks = 1.5 * max - 0.5;
    if e <= ks {
        return nits;
    }
    let t = ((e - ks) / (1.0 - ks)).min(1.0);
    let (t2, t3) = (t * t, t * t * t);
    let o = (2.0 * t3 - 3.0 * t2 + 1.0) * ks + (t3 - 2.0 * t2 + t) * (1.0 - ks) + (3.0 * t2 - 2.0 * t3) * max;
    let k = pq_to_nits(o * top) / m;
    nits.map(|n| n * k)
}
/// SDR in HDR with its highlights stretched: method A of BT.2446-1, from SDR of 100 nits to `white` nits. 100 % is at `white` exactly, black at black;
/// in between a picture is as bright as on a display of SDR and rises to it. Source: ITU-R BT.2446-1, method A (its steps 1 to 3, solved for the other way).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Expansion {
    pub white: f64,
    /// The two perceptual scales.
    pub sdr: f64,
    pub hdr: f64,
}
impl Expansion {
    pub fn new(white: f64) -> Expansion {
        let rho = |l: f64| 1.0 + 32.0 * (l / 10_000.0).powf(1.0 / 2.4);
        Expansion { white, sdr: rho(100.0), hdr: rho(white) }
    }
    /// Display light 0..1 of SDR -> share of `white`.
    pub fn at(&self, l: f64) -> f64 {
        if l <= 0.0 || l >= 1.0 {
            return l;
        }
        let y = (1.0 + (self.sdr - 1.0) * l.powf(1.0 / 2.4)).ln() / self.sdr.ln();
        // the knee of the method the other way round: 1.077 p up to 0.7399, a parabola up to 0.9909, then (1 + p) / 2
        let p = if y < 1.077 * 0.7399 {
            y / 1.077
        } else if y < 0.5 * (1.0 + 0.9909) {
            (2.7811 - (2.7811f64.powi(2) - 4.0 * 1.151 * (0.6302 + y)).max(0.0).sqrt()) / (2.0 * 1.151)
        } else {
            2.0 * y - 1.0
        };
        (((self.hdr.ln() * p).exp() - 1.0) / (self.hdr - 1.0)).powf(2.4)
    }
}
/// What light means that is shown without being rendered: that of pictures which were made for a display.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Meant {
    /// Light of a display: 1 is so many nits.
    Nits(f64),
    /// SDR whose highlights are stretched to a white of HDR.
    Stretched(Expansion),
    /// Light of an HLG signal (1 = its reference white), on this display as the signal says; on one of PQ as on the nominal display.
    Hlg,
    /// HDR that SDR shows by BT.2408: made for so many nits, its reference white at that of SDR where `white` nits are it; of HLG or not.
    InSdr { made: f64, white: f64, hlg: bool },
}
/// The reference of `drt_convert` (color.metal), as far as what it shows.
#[derive(Copy, Clone, Debug)]
pub struct Converted {
    pub to_display: Mat3,
    pub out: ColorSpace,
    /// Nits of its white (SDR: 100).
    pub peak: f64,
    pub light: Meant,
}
impl Converted {
    /// linear RGB -> display linear 0..1 (1 = peak).
    pub fn render(&self, v: [f64; 3]) -> [f64; 3] {
        let (l, luma) = (self.to_display.apply(v), self.out.gamut.luma());
        let nits = match self.light {
            Meant::Nits(n) => l.map(|x| x * n),
            Meant::Stretched(x) => {
                let m = l[0].max(l[1]).max(l[2]);
                l.map(|c| c * x.white * if m > 0.0 { x.at(m) / m } else { 1.0 })
            }
            Meant::Hlg if self.out.tf == Transfer::Hlg => {
                let e = l.map(|x| x * HLG_WHITE);
                let y = (e[0] * luma[0] + e[1] * luma[1] + e[2] * luma[2]).max(1e-7);
                e.map(|x| x * self.peak * y.powf(hlg_gamma(self.peak) - 1.0))
            }
            Meant::Hlg => eetf(hlg_light(l, luma), HLG_PEAK, self.peak),
            Meant::InSdr { made, white, hlg } => {
                let k = 100.0 / white;
                let n = if hlg { hlg_light(l, luma) } else { l.map(|x| x * HDR_WHITE_NITS) };
                eetf(n.map(|x| x.max(0.0) * k), made * k, 100.0)
            }
        };
        nits.map(|n| (n / self.peak).clamp(0.0, 1.0))
    }
}
/// Display nits -> HLG scene light (0..1) through the luminance-based inverse OOTF of BT.2100.
pub fn hlg_scene(nits: [f64; 3], peak: f64, luma: [f64; 3]) -> [f64; 3] {
    let e = nits.map(|n| n.max(0.0) / peak);
    let y = (e[0] * luma[0] + e[1] * luma[1] + e[2] * luma[2]).max(1e-7);
    let k = y.powf(1.0 / hlg_gamma(peak) - 1.0);
    e.map(|x| x * k)
}
/// HLG system gamma: BT.2100 inside 400..2000 nits, the BT.2408 extension outside.
pub fn hlg_gamma(peak: f64) -> f64 {
    if (400.0..=2000.0).contains(&peak) { 1.2 + 0.42 * (peak / 1000.0).log10() } else { 1.2 * 1.111f64.powf((peak / 1000.0).log2()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tonescale_anchor_and_inverse() {
        let t = Tonescale::new(100.0);
        assert!((t.fwd(0.18) - 10.013).abs() < 0.02, "{}", t.fwd(0.18));
        assert!((t.fwd(128.0) - 100.0).abs() < 0.05, "{}", t.fwd(128.0));
        for p in [100.0, 1000.0, 4000.0] {
            let t = Tonescale::new(p);
            for x in [0.001, 0.01, 0.18, 1.0, 5.0, 20.0] {
                let y = t.inv(t.fwd(x));
                assert!((y / x - 1.0).abs() < 1e-6, "{p} {x} {y}")
            }
        }
        assert!((Tonescale::new(1000.0).fwd(0.18) - 14.5).abs() < 0.6);
    }
    /// A photograph in HDR is the one of SDR up to half of its white, white paper stays white, what SDR has at its white lies above it, and nothing turns around.
    #[test]
    fn photographs_above_white() {
        let hdr = space("p3d65-pq");
        for clip in [None, Some(12.5)] {
            let sdr = DrtParams::new(Drt::Pounce, Gamut::DavinciWide, ColorSpace { tf: Transfer::Gamma24, ..hdr }, 100.0).clip(clip);
            let (none, all) = (sdr.clone().above(hdr, 203.0, 0.0), sdr.clone().above(hdr, 203.0, 1.0));
            let of = |p: &DrtParams, v: [f64; 3]| p.apply(v).map(|c| pq_to_nits(c) / 203.0);
            let (mut last, mut seen) = (0.0, [0.0; 2]);
            for i in 0..140 {
                let x = 0.002 * 1.07f64.powi(i);
                for v in [[x; 3], [x, 0.6 * x, 0.4 * x], [0.3 * x, 0.5 * x, x]] {
                    let (a, n, h) = (sdr.render(v), of(&none, v), of(&all, v));
                    let top = a.iter().fold(0.0, |m: f64, c| m.max(*c));
                    assert!((0..3).all(|c| (a[c] - n[c]).abs() < 1e-4), "{v:?}: {a:?} {n:?}");
                    assert!(top > 0.5 || (0..3).all(|c| (a[c] - h[c]).abs() < 1e-4), "{v:?}: {a:?} {h:?}");
                }
                let (a, h) = (sdr.render([x; 3])[1], of(&all, [x; 3])[1]);
                assert!(h >= last && h >= a - 1e-6, "{x}: {h} after {last}");
                last = h;
                for (s, at) in seen.iter_mut().zip([0.85, 0.99]) {
                    if a < at {
                        *s = h
                    }
                }
            }
            println!("clips at {clip:?}: what SDR has at 0.85 and 0.99 of white is at {:.2} and {:.2}, the most {last:.2}", seen[0], seen[1]);
            assert!(seen[0] < 1.1 && seen[1] > 1.2 && last > 1.5, "{seen:?} {last}");
        }
    }
    #[test]
    fn neutral_and_monotone() {
        for (o, pk) in [("rec709", 100.0), ("pq", 1000.0), ("hlg", 1000.0), ("display-p3", 100.0)] {
            for d in [Drt::Pounce, Drt::Pounce2, Drt::Filmic, Drt::Aces] {
                let p = DrtParams::new(d, Gamut::DavinciWide, space(o), pk);
                let mut last = -1.0;
                for i in 0..200 {
                    let x = 0.0005 * 1.06f64.powi(i);
                    let v = p.apply([x; 3]);
                    assert!((v[0] - v[1]).abs() < 1e-4 && (v[1] - v[2]).abs() < 1e-4, "{o} {d:?} {v:?}");
                    assert!(v[0] >= last - 1e-9);
                    last = v[0];
                    assert!((0.0..=1.0001).contains(&v[0]))
                }
            }
        }
    }
    /// Reference white, grey and peak of HDR (BT.2408): 203 and 26 nits on every display that has room for them, 1.0 at the project's white.
    #[test]
    fn hdr_is_anchored_at_reference_white() {
        for peak in [400.0, 600.0, 1000.0, 4000.0, 10000.0] {
            for out in ["pq", "hlg", "p3d65-pq"] {
                let p = DrtParams::new(Drt::Pounce, Gamut::Rec2020, space(out), peak);
                let at = |x: f64| p.render([x; 3]).map(|v| v * peak)[1];
                assert!((at(1.0) - 203.0).abs() < 0.2, "{out} {peak}: {}", at(1.0));
                assert!((at(0.18) - 26.0).abs() < if peak < 600.0 { 4.5 } else { 1.6 }, "{out} {peak}: {}", at(0.18));
                assert!(at(1e4) > 0.995 * peak && at(1e4) <= peak);
                assert!((p.clone().white(100.0).render([1.0; 3])[0] * peak - 100.0).abs() < 0.1);
            }
        }
        // like HLG cameras up to diffuse white, then rolled off instead of clipped; near black it is a little darker
        let p = DrtParams::new(Drt::Pounce, Gamut::Rec2020, space("pq"), 1000.0);
        for (x, tol) in [(0.02, 0.2), (0.09, 0.05), (0.18, 0.03), (0.5, 0.03), (1.0, 0.01)] {
            let (a, b) = (p.render([x; 3])[1] * 1000.0, hlg_light([x; 3], Gamut::Rec2020.luma())[1]);
            assert!((a / b - 1.0).abs() < tol, "{x}: {a} against {b}");
        }
        assert!((hlg_light([1.0; 3], Gamut::Rec2020.luma())[0] - 203.0).abs() < 0.5);
        // the standard stays the standard
        let aces = DrtParams::new(Drt::Aces, Gamut::Rec2020, space("pq"), 1000.0).white(203.0).render([1.0; 3])[0] * 1000.0;
        assert!((aces - 106.56).abs() < 0.2, "{aces}");
        for peak in [400.0, 1000.0, 4000.0] {
            let t = Tonescale::hdr(peak, 203.0, 1.2);
            for x in [0.001, 0.01, 0.18, 1.0, 5.0] {
                assert!((t.inv(t.fwd(x)) / x - 1.0).abs() < 1e-6, "{peak} {x}")
            }
        }
    }
    fn code(p: &DrtParams, x: f64) -> f64 {
        p.apply([x; 3])[1]
    }
    /// Spaces of cameras that clip, and where. (Protune ends at 0.95: no slope that does not rise gets to white from grey in two stops.)
    fn cameras() -> Vec<(&'static str, ColorSpace, f64)> {
        SPACES.iter().filter_map(|d| Some((d.id, d.space, d.space.tf.sensor_clip().filter(|c| *c > 3.4)?))).collect()
    }
    /// What the sensor of a camera cannot see beyond is white, and up to diffuse white all cameras are rendered alike: exactly when there is room
    /// above it, within 0.008 (two 8-bit codes) for those that clip two stops over it.
    #[test]
    fn clipped_light_is_white_for_every_camera() {
        assert!(cameras().len() > 8);
        for (id, s, clip) in cameras() {
            let plain = DrtParams::new(Drt::Pounce, s.gamut, space("rec709"), 100.0);
            let p = plain.clone().clip(Some(clip));
            assert!(code(&p, clip) > 0.9985 && code(&p, clip * 1.2) > 0.9985, "{id}: {}", code(&p, clip));
            assert!(code(&p, clip * 0.5) < 0.97, "{id}: white a stop early, {}", code(&p, clip * 0.5));
            for i in 0..=100 {
                let x = i as f64 * 0.01;
                let tol = if clip > 5.0 || x < 0.36 { 1e-9 } else { 0.008 };
                assert!((code(&p, x) - code(&plain, x)).abs() < tol, "{id} {x}: {} {}", code(&p, x), code(&plain, x));
            }
            assert!((code(&p, 0.18) - 0.40).abs() < 0.002, "{id}");
            let mut last = 0.0;
            for i in 0..2000 {
                let x = 0.01 * 1.0045f64.powi(i);
                let v = code(&p, x);
                assert!(v >= last - 1e-9 && v <= 1.0, "{id} {i}");
                last = v;
                if x < clip * 0.98 {
                    assert!((p.ts.inv(p.ts.fwd(x)) / x - 1.0).abs() < 1e-3, "{id} {x}: {}", p.ts.inv(p.ts.fwd(x)));
                }
            }
        }
        assert_eq!(Transfer::LogC4.sensor_clip(), None);
        assert_eq!(Transfer::Linear.sensor_clip(), None);
    }
    /// N-2: from its steepest place in the midtones every curve only gets flatter, whatever the camera, its exposure and the rendering.
    #[test]
    fn shoulders_never_get_steeper() {
        let mut clips: Vec<(String, f64)> = cameras().iter().map(|c| (c.0.to_string(), c.2)).collect();
        clips.extend([0.2, 0.5, 1.0, 1.9, 3.0, 5.2, 7.0, 24.0, 48.0, 100.0].map(|c| (format!("clip {c}"), c)));
        for (id, clip) in clips {
            for d in [Drt::Pounce, Drt::Filmic] {
                let p = DrtParams::new(d, Gamut::Rec709, space("rec709"), 100.0).clip(Some(clip));
                let slope = |x: f64| (code(&p, x * 1.01) - code(&p, x / 1.01)) / (2.0 * 1.01f64.log2());
                let mut top = f64::MAX;
                let mut x = 0.36;
                while x < clip / 1.02 {
                    let v = slope(x);
                    assert!(v < top + 1.5e-3 && v > -1e-9, "{id} {d:?}: {v:.4} per stop at {x:.2} after {top:.4}");
                    top = top.min(v);
                    x *= 1.05;
                }
                assert!(code(&p, clip.max(3.5) * 1.01) > if clip > 3.4 { 0.9985 } else { 0.9 }, "{id} {d:?}");
            }
        }
    }
    /// Bright warm light keeps its colour up to where the camera clips (D-Log M: sun on clouds), and what is clipped in all channels is white.
    #[test]
    fn highlights_keep_their_colour() {
        for (id, s, clip) in cameras() {
            let plain = DrtParams::new(Drt::Pounce, Gamut::Rec709, space("rec709"), 100.0);
            let p = plain.clone().clip(Some(clip));
            let chroma = |p: &DrtParams, a: f64| {
                let o = oklab(p.render([a, a * 0.78, a * 0.5]));
                o[1].hypot(o[2])
            };
            let mut last = f64::MAX;
            for i in 0..=20 {
                let a = 1.2 * (clip / 1.2).powf(i as f64 / 20.0) * 0.999;
                let (with, without) = (chroma(&p, a), chroma(&plain, a));
                assert!(with > without * 0.999 && with < last + 1e-4, "{id} {a:.2}: {with} after {last}, {without} without the shoulder");
                last = with;
            }
            // near the clip: 0.022 with the knee that was here
            if id == "dlogm" {
                assert!(chroma(&p, 2.88) > 0.029, "{}", chroma(&p, 2.88));
            }
            assert!(p.apply([clip * 1.01; 3]).iter().all(|v| *v > 0.9985), "{id}");
            let tinted = p.apply([clip * 1.03, clip, clip * 0.95]);
            assert!(tinted.iter().all(|v| *v > 0.998), "{id}: {tinted:?}");
            // the shoulder is brightness: hue and purity are those of any other camera
            for c in [[2.5, 1.9, 1.2], [0.9, 0.6, 0.45], [0.3, 0.6, 2.9], [3.5, 0.4, 0.3]] {
                let (a, b) = (p.render(c), plain.render(c));
                let top = |v: [f64; 3]| v[0].max(v[1]).max(v[2]);
                (0..3).for_each(|i| assert!((a[i] / top(a) - b[i] / top(b)).abs() < 1e-9, "{id} {c:?}: {a:?} {b:?}"));
            }
            assert!(s.tf.sensor_clip() == Some(clip));
        }
    }
    fn oklab(rgb709: [f64; 3]) -> [f64; 3] {
        let z = Gamut::Rec709.to_xyz().apply(rgb709);
        let m1 = Mat3([
            0.8189330101,
            0.3618667424,
            -0.1288597137,
            0.0329845436,
            0.9293118715,
            0.0361456387,
            0.0482003018,
            0.2643662691,
            0.6338517070,
        ]);
        let m2 = Mat3([
            0.2104542553,
            0.7936177850,
            -0.0040720468,
            1.9779984951,
            -2.4285922050,
            0.4505937099,
            0.0259040371,
            0.7827717662,
            -0.8086757660,
        ]);
        m2.apply(m1.apply(z).map(|x| x.cbrt()))
    }
    /// Hue of the picture against the hue of the scene, degrees in OKLab, and the chroma of the picture.
    fn drift(p: &DrtParams, c: [f64; 3], ev: f64) -> (f64, f64) {
        let hue = |v: [f64; 3]| {
            let o = oklab(v);
            (o[2].atan2(o[1]).to_degrees(), o[1].hypot(o[2]))
        };
        let (a, b) = (hue(c), hue(p.out.gamut.to(Gamut::Rec709).apply(p.render(c.map(|x| x * ev.exp2())))));
        ((b.0 - a.0 + 180.0).rem_euclid(360.0) - 180.0, b.1)
    }
    #[test]
    fn hues_hold_from_toe_to_shoulder() {
        for (out, peak) in [("rec709", 100.0), ("display-p3", 100.0), ("pq", 1000.0)] {
            let p = DrtParams::new(Drt::Pounce, Gamut::Rec709, space(out), peak);
            for ev in -3..=6 {
                let of = |c| drift(&p, c, ev as f64);
                // skin: light, medium, dark
                for c in [[0.60, 0.40, 0.30], [0.36, 0.22, 0.155], [0.11, 0.062, 0.042]] {
                    if ev <= if peak > 100.0 { 3 } else { 4 } {
                        assert!(of(c).0.abs() < 3.0, "{out} skin {c:?} {ev}: {:?}", of(c));
                    }
                }
                // pure blue was 10 to 21 degrees towards violet
                assert!(of([0.0, 0.0, 0.18]).0.abs() < if ev <= 4 { 8.0 } else { 13.0 }, "{out} blue {ev}: {:?}", of([0.0, 0.0, 0.18]));
                // orange in the toe was 17 degrees towards red
                if ev <= 0 {
                    assert!(of([0.18, 0.09, 0.0]).0.abs() < 9.5, "{out} orange {ev}: {:?}", of([0.18, 0.09, 0.0]));
                }
            }
        }
    }
    /// Every colour stays within the codes of the display, also where HLG has less room than PQ (bright saturated light).
    #[test]
    fn nothing_leaves_the_display() {
        for d in [Drt::Pounce, Drt::Pounce2, Drt::Filmic, Drt::Aces] {
            for (out, peak) in [("rec709", 100.0), ("display-p3", 100.0), ("dcdm", 100.0), ("pq", 400.0), ("pq", 4000.0), ("hlg", 1000.0), ("hlg", 400.0)] {
                let p = DrtParams::new(d, Gamut::DavinciWide, space(out), peak);
                for i in 0..4096 {
                    let c = [i & 15, i >> 4 & 15, i >> 8].map(|k| if k == 0 { -0.1 } else { 0.001 * 2f64.powf(k as f64) });
                    let v = p.apply(c);
                    assert!(v.iter().all(|x| (0.0..=1.0 + 1e-9).contains(x)), "{d:?} {out} {peak}: {c:?} is {v:?}");
                }
            }
        }
    }
    #[test]
    fn highlights_keep_to_the_display() {
        assert_eq!(eetf([100.0, 50.0, 0.0], 1000.0, 1000.0), [100.0, 50.0, 0.0]);
        assert_eq!(eetf([1600.0, 800.0, 0.0], 1000.0, 1000.0), [1000.0, 500.0, 0.0]);
        for (x, want) in [(100.0, 100.0), (400.0, 400.0), (600.0, 556.1), (1000.0, 600.0)] {
            let v = eetf([x, x * 0.5, 0.0], 1000.0, 600.0);
            assert!((v[0] - want).abs() < 0.1 && (v[1] * 2.0 - v[0]).abs() < 1e-9, "{x}: {v:?}");
        }
    }
    #[test]
    fn bright_saturated_goes_toward_white() {
        let sat = |v: [f64; 3]| {
            let (a, b) = (v[0].max(v[1]).max(v[2]), v[0].min(v[1]).min(v[2]));
            (a - b) / a
        };
        for d in [Drt::Pounce, Drt::Pounce2] {
            let p = DrtParams::new(d, Gamut::Rec2020, space("rec709"), 100.0);
            for c in [[1.0, 0.05, 0.05], [0.05, 1.0, 0.05], [0.05, 0.05, 1.0], [1.0, 0.6, 0.05]] {
                let (a, b) = (p.apply(c.map(|x| x * 0.5)), p.apply(c.map(|x| x * 60.0)));
                assert!(sat(b) < sat(a) * 0.9, "{d:?} {c:?} {a:?} {b:?}");
            }
        }
    }
    /// Light of any number that a file of floats may hold, every channel alone, above and below zero: the colour that it has at a million, where every tone is at its top.
    #[test]
    fn enormous_light_is_a_colour() {
        for d in [Drt::Pounce, Drt::Pounce2, Drt::Filmic, Drt::Aces, Drt::Aces2, Drt::Hue] {
            for (out, peak) in [("rec709", 100.0), ("pq", 1000.0), ("hlg", 1000.0)] {
                let p = DrtParams::new(d, Gamut::DavinciWide, space(out), peak).clip(Transfer::SLog3.sensor_clip());
                for c in [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, -0.4, 0.2], [-1.0, 0.3, -0.2], [-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]] {
                    let same = p.apply(c.map(|x| x * 1e6));
                    for e in 3..=39 {
                        let k = if e == 39 { 3e38 } else { 10f64.powi(e) };
                        let v = p.apply(c.map(|x| x * k));
                        assert!(v.iter().all(|x| (0.0..=1.0 + 1e-9).contains(x)), "{d:?} {out}: {c:?} times {k:e} is {v:?}");
                        assert!(e < 6 || (0..3).all(|i| (v[i] - same[i]).abs() < 1e-3), "{d:?} {out}: {c:?} times {k:e} is {v:?} and {same:?} at a million");
                    }
                }
            }
        }
        // (PQ has no light from code 1.985 on: it stays at the most that it has before, and is a number)
        assert!([1.5, 1.9, 1.98, 1.99, 2.5, 100.0, 1e30].windows(2).all(|w| pq_to_nits(w[0]) <= pq_to_nits(w[1]) && pq_to_nits(w[1]).is_finite()));
    }
}
