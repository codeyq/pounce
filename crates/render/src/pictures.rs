//! Exposure and contrast of photographs that their camera made into pictures (`keep_hue` of a node, albums alone). Their tones change as those of camera RAW do that is
//! rendered: white stays white, black black, and what lies between moves. The hue of a colour stays; it gets paler towards white and richer with contrast.
use pn_base::*;
use pn_color::*;
use std::sync::LazyLock;

/// Stops about middle grey that the table covers, the last one is display white; rows of it.
pub const LOW: f32 = -14.0;
pub const ROWS: usize = 256;
const WHITE: f64 = 1.0;
/// What the rendering does to grey light, and the light that a picture is taken for; its white has as much as `pn_color::shown` gives it.
static TONES: LazyLock<Tonescale> = LazyLock::new(|| {
    let c = Drt::Pounce.character();
    Tonescale::with(100.0, c.contrast, c.mid_nits)
});
/// What a display that has light above white shows more of it (a picture that brought such light along).
static ABOVE: LazyLock<Above> = LazyLock::new(|| {
    let code = |x: f64| (TONES.plain(x) / 100.0).powf(1.0 / 2.4);
    let from = TONES.plain_inv(50.0);
    Above { from, code: code(from), slope: (code(from * 1.001) - code(from / 1.001)) / (2.0 * 1.001f64.log2()), share: 1.0 }
});
fn shown(light: f64, above: bool) -> f64 {
    let y = TONES.plain(light) / 100.0;
    if above { y * ABOVE.gain(light, y) } else { y }
}
fn light(shown: f64, above: bool) -> f64 {
    if above && shown > 0.5 {
        return ABOVE.from * ((shown.powf(1.0 / 2.4) - ABOVE.code) / ABOVE.slope).exp2();
    }
    TONES.inv(shown * 100.0).min(pn_color::shown::WHITE)
}
/// Times white that a picture has at most.
fn most(above: bool) -> f64 {
    if above { ABOVE_MOST } else { WHITE }
}
/// Light of a picture (1: white) after so many stops and so much contrast, about `pivot` (light of a scene). `above`: it has light above white, and so has the display.
pub fn tone(y: f64, stops: f64, contrast: f64, pivot: f64, above: bool) -> f64 {
    let log = Transfer::DavinciIntermediate;
    let about = log.encode(pivot);
    let edit = |y: f64| {
        let x = light(y, above);
        let to = log.decode((log.encode(x * stops.exp2()) - about) * contrast + about).max(0.0);
        (shown(to, above) / shown(x, above).max(1e-12)).max(1e-6)
    };
    // less contrast takes nothing from white: it is given back on the way there
    let back = if contrast < 1.0 {
        let k = ((y / 0.18).log2() / (WHITE / 0.18).log2()).clamp(0.0, 1.0);
        edit_white(contrast, pivot, above).powf(-k * k)
    } else {
        1.0
    };
    (y * edit(y) * back).min(most(above).max(y))
}
/// The exposure that makes light of a picture so many stops lighter as it is seen.
pub fn stops(y: f64, more: f64) -> f64 {
    let (mut a, mut b) = (-6.0, 6.0);
    for _ in 0..40 {
        let m = 0.5 * (a + b);
        if (tone(y, m, 1.0, 0.18, false) / y.max(1e-9)).log2() < more { a = m } else { b = m }
    }
    0.5 * (a + b)
}
/// What so little contrast alone leaves of white.
fn edit_white(contrast: f64, pivot: f64, above: bool) -> f64 {
    let log = Transfer::DavinciIntermediate;
    let (x, about) = (light(WHITE, above), log.encode(pivot));
    shown(log.decode((log.encode(x) - about) * contrast + about).max(0.0), above) / shown(x, above)
}
/// How much of the way goes channel by channel (the darkest and the brightest, the one between keeps its place), then to Rec.709 and back, then stops for `ROWS` tones, how many rows a stop
/// has, and what it has at most.
pub fn bake(g: Gamut, stops: f32, contrast: f32, pivot: f32, above: bool, curves: &mut Vec<f32>) -> usize {
    let at = curves.len();
    // (with little contrast the darkest channel of a deep colour is noise)
    let x = ((contrast - 0.3) / 0.7).clamp(0.0, 1.0);
    curves.push(0.5 * x * x * (3.0 - 2.0 * x));
    let to = g.to(Gamut::Rec709);
    curves.extend(to.0.iter().chain(&to.inverse().0).map(|v| *v as f32));
    let top = (most(above) / 0.18).log2();
    if (stops, contrast) == (0.0, 1.0) {
        // (its colours stay inside, and nothing else)
        curves.extend([0.0; ROWS])
    } else {
        curves.extend((0..ROWS).map(|i| {
            let y = 0.18 * (LOW as f64 + (top - LOW as f64) * i as f64 / (ROWS - 1) as f64).exp2();
            (tone(y, stops as f64, contrast as f64, pivot as f64, above) / y).log2() as f32
        }))
    }
    curves.extend([((ROWS - 1) as f64 / (top - LOW as f64)) as f32, most(above) as f32]);
    at
}
#[cfg(test)]
mod tests {
    use super::*;
    /// No tone turns around, black and white stay, and nothing that is not asked for changes.
    #[test]
    fn tones_of_a_picture_keep_their_order() {
        let steps: Vec<f64> = (0..=255).map(|i| Transfer::Srgb.decode(i as f64 / 255.0)).collect();
        for (e, k) in [(-3.0, 1.0), (-1.0, 1.0), (1.0, 1.0), (3.0, 1.0), (0.0, 0.0), (0.0, 0.4), (0.0, 0.8), (0.0, 1.3), (0.0, 2.0), (1.0, 1.6), (-1.0, 0.6)] {
            let v: Vec<f64> = steps.iter().map(|y| tone(*y, e, k, 0.18, false)).collect();
            assert!(v.windows(2).all(|w| w[1] >= w[0] - 1e-9), "{e} {k}");
            assert!(v[0] < 1e-6 && v[255] > if e < -1.0 || e < 0.0 && k < 1.0 { 0.6 } else { 0.9 }, "{e} {k}: {} {}", v[0], v[255]);
        }
        assert!(steps.iter().all(|y| (tone(*y, 0.0, 1.0, 0.18, false) - y).abs() < 1e-9));
        // with light above white: below half of it as without, and none of it stays where it was
        let more: Vec<f64> = (0..=255).map(|i| (i as f64 / 255.0 * ABOVE_MOST.log2() * 2.0 - ABOVE_MOST.log2()).exp2()).collect();
        for (e, k) in [(-1.0, 1.0), (0.0, 0.8), (0.0, 1.3), (0.0, 1.0)] {
            assert!(steps.iter().filter(|y| **y < 0.25).all(|y| (tone(*y, e, k, 0.18, true) - tone(*y, e, k, 0.18, false)).abs() < 0.02), "{e} {k}");
            assert!(more.windows(2).all(|w| tone(w[1], e, k, 0.18, true) >= tone(w[0], e, k, 0.18, true) - 1e-9), "{e} {k}");
        }
        assert!(more.iter().all(|y| (tone(*y, 0.0, 1.0, 0.18, true) / y - 1.0).abs() < 1e-6));
        assert!(more.iter().filter(|y| **y > 1.2).all(|y| tone(*y, -1.0, 1.0, 0.18, true) < 0.9 * y), "{:?}", more.iter().map(|y| tone(*y, -1.0, 1.0, 0.18, true) / y).collect::<Vec<_>>());
    }
}
