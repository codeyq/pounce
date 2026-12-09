//! Highlights, shadows, whites and blacks of a photograph (`tone_seen` of a node). What a slider makes of a tone is said by what is seen of it, in codes of sRGB, for a picture that a camera made
//! and for camera RAW alike; and it grows evenly with the slider, as it is seen. Highlights and shadows go by how bright it is around a place, up to its edges (`fx::photo::around`), so what is
//! in there keeps its contrast; whites and blacks go by the tone that comes of it. Camera RAW has more above white than is seen: what its rendering presses into the last codes lies far apart in
//! its light. Highlights and whites below 0 spread it, up to where the file ends, and that stays white.
use crate::zones::{FIRST, N, SPAN};
use pn_color::*;
use std::sync::LazyLock;

/// Tones as they are seen.
const SEEN: [f64; 24] = [0., 2., 5., 10., 15., 20., 25., 30., 40., 50., 60., 80., 100., 120., 140., 160., 180., 200., 215., 230., 240., 248., 252., 255.];
/// What they are at -100 and at 100 of each slider (`Slider`).
const AT: [[[f64; 24]; 2]; 4] = [
    [
        [0., 2., 5., 10., 15., 20., 25., 30., 40., 50., 60., 80., 99., 115., 130., 143., 154., 165., 180., 199., 216., 235., 245., 255.],
        [0., 2., 5., 10., 15., 20., 25., 30., 40., 50., 60., 80., 101., 125., 150., 176., 199., 219., 230., 241., 247.5, 251.5, 253.5, 255.],
    ],
    [
        [0., 0.6, 1.8, 4., 7., 10.5, 14., 17.5, 26., 35., 45., 67., 92., 116., 139., 160., 180., 200., 215., 230., 240., 248., 252., 255.],
        [0., 5.5, 13.5, 26., 37., 46., 54., 61., 73., 82.5, 90.5, 103.5, 115.5, 127.5, 142.5, 160., 180., 200., 215., 230., 240., 248., 252., 255.],
    ],
    [
        [0., 2., 5., 10., 15., 20., 25., 30., 40., 50., 60., 80., 100., 118.5, 136.5, 153., 168.5, 183., 193.5, 204., 211., 216.5, 219.5, 222.],
        [0., 2., 5., 10., 15., 20., 25., 30., 40., 50., 60., 80., 100., 122., 145.5, 172., 203., 237., 262., 284., 297., 306., 310., 313.],
    ],
    [
        [0., 0.3, 0.8, 2., 4., 7., 11., 15.5, 26., 37.5, 49.5, 73., 97.2, 119., 140., 160., 180., 200., 215., 230., 240., 248., 252., 255.],
        [0., 7., 15.5, 25.5, 33., 39., 44.5, 49.5, 58., 65.5, 72.5, 87., 102.8, 121., 140.2, 160., 180., 200., 215., 230., 240., 248., 252., 255.],
    ],
];
#[derive(Copy, Clone, PartialEq)]
enum Slider {
    Highlights,
    Shadows,
    Whites,
    Blacks,
}
/// How far all four are moved, -1 to 1: highlights, shadows, whites, blacks.
pub(crate) type Moved = [f32; 4];

/// A curve through points that rises as they do, and no more than they do (F. N. Fritsch, J. Butland: A method for constructing local monotone piecewise cubic interpolants, 1984).
struct Curve {
    x: Vec<f64>,
    y: Vec<f64>,
    slope: Vec<f64>,
}
impl Curve {
    fn new(x: Vec<f64>, y: Vec<f64>) -> Curve {
        let n = x.len();
        let part = |i: usize| (x[i + 1] - x[i], (y[i + 1] - y[i]) / (x[i + 1] - x[i]));
        let slope = (0..n)
            .map(|i| match i {
                0 => part(0).1,
                i if i == n - 1 => part(n - 2).1,
                i => {
                    let ((ha, a), (hb, b)) = (part(i - 1), part(i));
                    if a * b <= 0.0 { 0.0 } else { 3.0 * (ha + hb) / ((2.0 * hb + ha) / a + (hb + 2.0 * ha) / b) }
                }
            })
            .collect();
        Curve { x, y, slope }
    }
    /// Beyond its ends it goes on as the light does.
    fn at(&self, q: f64) -> f64 {
        let n = self.x.len();
        if q <= self.x[0] || q >= self.x[n - 1] {
            let k = if q <= self.x[0] { 0 } else { n - 1 };
            return self.y[k] + q - self.x[k];
        }
        let i = self.x.partition_point(|x| *x <= q) - 1;
        let h = self.x[i + 1] - self.x[i];
        let t = (q - self.x[i]) / h;
        let (t2, t3) = (t * t, t * t * t);
        (2.0 * t3 - 3.0 * t2 + 1.0) * self.y[i] + (t3 - 2.0 * t2 + t) * h * self.slope[i] + (3.0 * t2 - 2.0 * t3) * self.y[i + 1] + (t3 - t2) * h * self.slope[i + 1]
    }
}
/// Whites below 0: how much of its way down a tone is left, so that white, where the file has nothing, stays nearly that (the sun; a lamp) and what lies just below comes apart.
static LEFT: LazyLock<Curve> = LazyLock::new(|| Curve::new(vec![0., 200., 215., 230., 240., 248., 252., 255.], vec![0., 0., 0.05, 0.115, 0.2, 0.38, 0.55, 0.79]));
static CURVES: LazyLock<Vec<[Curve; 2]>> = LazyLock::new(|| AT.iter().map(|s| s.map(|y| Curve::new(SEEN.to_vec(), y.to_vec()))).collect());
/// What the rendering does to grey light.
static RENDERED: LazyLock<Tonescale> = LazyLock::new(|| {
    let c = Drt::Pounce2.character();
    Tonescale::with(100.0, c.contrast, c.mid_nits)
});

/// Light (stops about middle grey) that is nearly black, and that is as good as white: below and above a slider does what it does there.
const LIGHT: (f64, f64) = (-5.0, 9.2);
const PICTURE: (f64, f64) = (-12.0, 4.0);
/// From here on (stops; highlights, whites) what the rendering presses together is spread, and where the file ends is seen as so light.
const SPREAD: [f64; 2] = [3.2, 2.6];
const WHITE: f64 = 250.0;
/// How much the rendering shows of a little colour that light of so many stops has (1: all of it): on the way to white less and less.
fn colour(x: f64) -> f64 {
    let (c, l) = (Drt::Pounce2.character(), 0.18 * x.exp2());
    let t = (RENDERED.plain(l) / 100.0).min(1.0);
    let slope = (RENDERED.plain(l * 1.01) / RENDERED.plain(l / 1.01)).ln() / (2.0 * 1.01f64.ln());
    let each = c.per_channel * t / (t + c.toe);
    (1.0 - each) * (1.0 - t.powf(c.white_power)) + each * slope
}
/// The code that is seen of light, so many stops about middle grey.
fn code(made: bool, x: f64) -> f64 {
    let l = 0.18 * x.exp2();
    Transfer::Srgb.encode(if made { l } else { RENDERED.plain(l) / 100.0 }) * 255.0
}
fn stops(made: bool, code: f64) -> f64 {
    let c = Transfer::Srgb.decode(if made { code.max(1e-3) } else { code.clamp(1e-3, 254.95) } / 255.0);
    (if made { c } else { RENDERED.plain_inv(c * 100.0) } / 0.18).max(1e-9).log2()
}
/// Tones of a picture that was made for a display, or of light.
struct Tones {
    made: bool,
    /// Stops at which the file ends: what is as bright is white, and nothing is known of it.
    end: f64,
    /// Of light: highlights and whites below 0, over stops.
    spread: [Option<Curve>; 2],
}
impl Tones {
    fn new(made: bool, end: f64, v: &Moved) -> Tones {
        let spread = |s: Slider| {
            if made || v[s as usize] >= 0.0 {
                return None;
            }
            let c = &CURVES[s as usize][0];
            let from = SPREAD[(s == Slider::Whites) as usize].min(end - 1.5).max(0.8);
            let last = end.max(from + 0.5);
            let mut x: Vec<f64> = (0..).map(|i| -6.0 + 0.125 * i as f64).take_while(|x| *x < from - 0.1).collect();
            x.push(from);
            let mut y: Vec<f64> = x.iter().map(|x| c.at(code(false, *x))).collect();
            let seen = code(false, last);
            let to = if s == Slider::Whites { c.at(seen) + 6.0 } else { seen.min(WHITE) }.max(y[y.len() - 1] + 1.0);
            let ends = |x: &[f64], y: &[f64], to: f64| Curve::new([x, &[last, last + 2.0]].concat(), [y, &[to, to + 2.5]].concat());
            let k = ends(&x, &y, to);
            if s == Slider::Highlights {
                return Some(k);
            }
            // (and what the file has nothing of stays nearly white)
            if last - 1.0 > from + 0.3 {
                x.push(last - 1.0);
                y.push(k.at(last - 1.0))
            }
            Some(ends(&x, &y, to.max(seen.min(WHITE) - 2.0)))
        };
        Tones { made, end, spread: [spread(Slider::Highlights), spread(Slider::Whites)] }
    }
    fn range(&self) -> (f64, f64) {
        if self.made { PICTURE } else { LIGHT }
    }
    /// What a tone is when a slider is moved, in stops.
    fn moved(&self, s: Slider, v: f32, x: f64) -> f64 {
        if v == 0.0 {
            return x;
        }
        let (lo, hi) = self.range();
        let q = x.clamp(lo, hi);
        let c = code(self.made, q);
        let curve = &CURVES[s as usize][(v > 0.0) as usize];
        let to = match (s, &self.spread) {
            (Slider::Highlights, [Some(k), _]) | (Slider::Whites, [_, Some(k)]) if v < 0.0 => k.at(q),
            // (what is white in the picture stays where exposure has put it; one code below it is as good as white: between two tones of the table it would not be)
            (Slider::Highlights, _) if v < 0.0 => {
                let k = 255.0 / (code(true, self.end).clamp(64.0, 255.0) - 1.0);
                curve.at(c * k) / k
            }
            (Slider::Whites, _) if v < 0.0 => {
                let to = curve.at(c);
                to + (c - to) * LEFT.at((c * 255.0 / code(true, self.end).clamp(64.0, 255.0)).min(254.99))
            }
            _ => curve.at(c),
        };
        x + stops(self.made, c + v.abs() as f64 * (to - c)) - stops(self.made, c)
    }
}
/// Four numbers for each of `zones::N` tones, as `NodeU::mixer[3].z` finds them (four floats each): the stops that highlights and shadows add to what is as bright around, those that whites and
/// blacks add to what came of that, `beside`, and how much is seen of the colour of light (`colour`, in stops; 0 of a picture). What comes back: where it ends then.
///
/// `beside` is of the first tone the stops at which the file ends; of the next 18 the matrices from the primaries of the node to those of a display and back; of two more from how many stops of red
/// on a yellow counts as bright, and from how many wholly; of all others (none of these is as dark) the stops that are seen of the tone.
pub(crate) fn bake(g: Gamut, made: bool, end: f32, v: &Moved, curves: &mut Vec<f32>) -> f32 {
    let end = end as f64;
    let to = g.to(Gamut::Rec709);
    let full = if made { end - 0.05 } else { stops(false, 238.0).min(end - 0.05) };
    let bright = [if made { full - 0.4 } else { stops(false, 205.0).min(full - 0.4) }, full];
    let mut beside = [end].into_iter().chain(to.0).chain(to.inverse().0).chain(bright);
    let first = Tones::new(made, end, v);
    let near = |x: f64| first.moved(Slider::Highlights, v[0], first.moved(Slider::Shadows, v[1], x));
    let then = Tones::new(made, near(end), v);
    let last = |x: f64| then.moved(Slider::Whites, v[2], then.moved(Slider::Blacks, v[3], x));
    let (lo, hi) = first.range();
    let at = |i: usize| FIRST as f64 + SPAN as f64 * i as f64 / (N - 1) as f64;
    let mut kept = [0f32; 3];
    for i in 0..N {
        let x = at(i);
        let beside = beside.next().unwrap_or_else(|| if made { x } else { (RENDERED.plain(0.18 * x.exp2()) / 18.0).log2() }) as f32;
        // (the same all the way below and above)
        if i == 0 || x > lo && x - (SPAN as f64 / (N - 1) as f64) < hi {
            kept = [(near(x) - x) as f32, (last(x) - x) as f32, if made { 0.0 } else { colour(x).max(0.01).log2() as f32 }]
        }
        curves.extend([kept[0], kept[1], beside, kept[2]])
    }
    last(near(end)) as f32
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Stops of a table at a tone, as the shader reads them.
    fn read(t: &[f32], k: usize, x: f32) -> f32 {
        let p = ((x - FIRST) * (N - 1) as f32 / SPAN).clamp(0.0, (N - 1) as f32);
        let i = (p as usize).min(N - 2);
        t[i * 4 + k] + (t[i * 4 + 4 + k] - t[i * 4 + k]) * (p - i as f32)
    }
    fn shown(made: bool, end: f32, v: Moved, c: f64) -> f64 {
        let mut t = vec![];
        bake(Gamut::Rec709, made, end, &v, &mut t);
        assert_eq!(t.len(), N * 4);
        let x = stops(made, c) as f32;
        let x = x + read(&t, 0, x);
        code(made, (x + read(&t, 1, x)) as f64)
    }
    /// What is seen is what is said, of a picture and of camera RAW; half of a slider is half of it.
    #[test]
    fn a_slider_does_what_is_said_of_it() {
        for (made, end) in [(true, 2.474), (false, 8.5)] {
            for s in 0..4 {
                for (k, v) in [(0, -1.0f32), (1, 1.0)] {
                    for (c, to) in SEEN.iter().zip(&AT[s][k]) {
                        // (above this camera RAW has more than is seen, and a picture is white or on the way to it: `LEFT`)
                        if *c < 2.0 || *c > if !made { 195.0 } else if s == 2 && v < 0.0 { 205.0 } else { 245.0 } || *to > 250.0 {
                            continue;
                        }
                        let of = |x: f32| shown(made, end, std::array::from_fn(|i| if i == s { x } else { 0.0 }), *c);
                        // (near the white of a picture the table is read a code further on: `moved`)
                        let most = if made && s == 0 && v < 0.0 && *c > 225.0 { 1.6 } else { 1.0 };
                        assert!((of(v) - to).abs() < most, "{made} {s} {v} {c}: {} not {to}", of(v));
                        assert!((of(v * 0.5) - 0.5 * (c + to)).abs() < most, "{made} {s} {v} {c}: {}", of(v * 0.5));
                    }
                }
            }
        }
    }
    /// However the four are moved no tone turns around, black stays black, and white in a picture stays white with highlights.
    #[test]
    fn tones_keep_their_order() {
        let all = [-1.0f32, -0.5, 0.0, 0.6, 1.0];
        for (made, end) in [(true, 2.474f32), (true, 1.6), (false, 3.4), (false, 6.0), (false, 8.5), (false, 10.8)] {
            for k in 0..625 {
                let v = [k % 5, k / 5 % 5, k / 25 % 5, k / 125].map(|i| all[i]);
                let mut t = vec![];
                let e = bake(Gamut::Rec709, made, end, &v, &mut t);
                let to = |x: f32| { let y = x + read(&t, 0, x); y + read(&t, 1, y) };
                let mut last = f32::MIN;
                for i in 0..=720 {
                    let y = to(-12.0 + i as f32 / 40.0);
                    assert!(y.is_finite() && y > last - 1e-4, "{made} {end} {v:?} at {}: {y} after {last}", -12.0 + i as f32 / 40.0);
                    last = y
                }
                // (beyond what is seen as white it is as good as that)
                assert!((e - to(end)).abs() < 0.03 || e.min(to(end)) > 8.0, "{made} {end} {v:?}: {e} {}", to(end));
                if v[2] == 0.0 && v[0] < 0.0 {
                    assert!(code(made, to(end) as f64) > code(made, end as f64).min(WHITE) - 1.5, "{made} {end} {v:?}: {}", code(made, to(end) as f64));
                }
            }
        }
    }
}
