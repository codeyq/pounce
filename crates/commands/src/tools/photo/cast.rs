//! A strong cast of a picture that a camera made: light that it was not balanced for, or balanced for wrongly. All of the picture has it, what is bright and what is dark, large faces and edges.
//! A sunset, a candle or a stage has coloured light too, and that is meant: it is told by what is in the picture, by how strong the colour is, and by much that is dark.
use pn_vision::frames::Picture;

/// How much of a picture's colour is one of its light.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum Cast {
    /// None that is seen.
    None,
    /// The colour of the light is meant.
    Light,
    /// Stops that red and blue have more than green.
    Strong([f64; 2]),
}
/// How surely something is there that is photographed for its light, 0 to 1: one in the dark, the sun when it rises or sets.
fn lit(p: &Picture) -> (f64, f64) {
    let all = pn_vision::apple::labels(p, 0.2).unwrap_or_default();
    let most = |words: &[&str]| all.iter().filter(|l| words.contains(&l.0.as_str())).fold(0.0, |m, l| f64::max(m, l.1 as f64));
    (most(&NIGHT), most(&["sunset_sunrise"]))
}
const NIGHT: [&str; 14] = ["night_sky", "moon", "aurora", "fireworks", "candle", "candlestick", "fire", "fireplace", "concert", "nightclub", "spotlight", "lantern", "jack_o_lantern", "lightning"];
/// How surely it is a photo of a night, of dusk or of a light in the dark.
pub(super) fn of_night(p: &Picture) -> f64 {
    use super::tone::ramp;
    let (night, sunset) = lit(p);
    ramp(0.25, 0.60, night).max(0.8 * ramp(0.30, 0.70, sunset))
}
/// Longest side of the picture that is judged.
const SIDE: usize = 360;
/// A cast is strong from here on (stops), and from there on (stops between red and blue) it is more than a camera is ever wrong by.
const STRONG: f64 = 0.42;
const MEANT: f64 = 1.75;
/// As much of it is taken out.
const SHARE: f64 = 0.9;
fn stops(c: [f64; 3]) -> [f64; 2] {
    let c = c.map(|v| v.max(1e-6).log2());
    [c[0] - c[1], c[2] - c[1]]
}
fn luma(c: &[f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}
fn blur(v: &[f32], w: usize, sigma: f32) -> Vec<f32> {
    let r = (3.0 * sigma).ceil() as i64;
    let k: Vec<f32> = (-r..=r).map(|i| (-0.5 * (i as f32 / sigma).powi(2)).exp()).collect();
    let sum: f32 = k.iter().sum();
    let pass = |v: &[f32], n: usize, at: &dyn Fn(usize) -> (usize, usize)| -> Vec<f32> {
        (0..v.len())
            .map(|i| {
                let (p, step) = at(i);
                (-r..=r).zip(&k).map(|(d, k)| v[i + (p as i64 + d).clamp(0, n as i64 - 1) as usize * step - p * step] * k).sum::<f32>() / sum
            })
            .collect()
    };
    let x = pass(v, w, &|i| (i % w, 1));
    pass(&x, v.len() / w, &|i| (i / w, w))
}
impl Cast {
    /// Of a picture in linear light of Rec.709, row by row.
    pub fn of(px: &[[f32; 3]], w: usize) -> Cast {
        let (px, w) = smaller(px, w);
        let h = px.len() / w.max(1);
        if w < 16 || h < 16 {
            return Cast::None;
        }
        let y: Vec<f32> = px.iter().map(luma).collect();
        let n = px.len() as f64;
        // where it is smooth: a sky has a colour of its own, and so have things of a strong one
        let log: Vec<f32> = y.iter().map(|v| v.max(1e-4).log2()).collect();
        let step: Vec<f32> = (0..px.len()).map(|i| { let (x, r) = (i % w, i / w); (log[r * w + (x + 1).min(w - 1)] - log[i]).abs().max((log[(r + 1).min(h - 1) * w + x] - log[i]).abs()) }).collect();
        let rough = blur(&step, w, 2.0);
        let says = |i: usize| {
            let c = px[i];
            let [r, g, b] = c.map(|v| v.max(1e-6).log2());
            let (warm, green) = (r - b, g - 0.5 * (r + b));
            c.iter().all(|v| v.is_finite() && (0.0006..0.94).contains(v)) && y[i] > 0.006 && !(warm < -0.5 && rough[i] < 0.06) && (-1.2..2.6).contains(&warm) && green.abs() < 0.9
        };
        let used: Vec<bool> = (0..px.len()).map(says).collect();
        let at: Vec<usize> = (0..px.len()).filter(|i| used[*i]).collect();
        let share = |of: &dyn Fn(usize) -> bool| (0..px.len()).filter(|i| of(*i)).count() as f64 / n;
        let warmth = |i: usize| (px[i][0].max(1e-6) / px[i][2].max(1e-6)).log2();
        if (at.len() as f64) < 0.3 * n {
            // (mostly orange and red: no white balance makes that of a grey)
            return if share(&|i| y[i] > 0.006 && warmth(i) > 2.6) > 0.4 { Cast::Light } else { Cast::None };
        }
        let mut sorted: Vec<f32> = at.iter().map(|i| y[*i]).collect();
        sorted.sort_by(f32::total_cmp);
        let part = |share: f64| sorted[((sorted.len() - 1) as f64 * share) as usize];
        let mean = |of: &dyn Fn(f32) -> bool, f: &dyn Fn(f64) -> f64, back: &dyn Fn(f64) -> f64| {
            let (mut s, mut k) = ([0f64; 3], 0.0);
            for i in at.iter().filter(|i| of(y[**i])) {
                (0..3).for_each(|c| s[c] += f(px[*i][c] as f64));
                k += 1.0
            }
            stops(s.map(|v| back(v / f64::max(k, 1.0))))
        };
        let same = |v: f64| v;
        let (p4, r4) = (|v: f64| v.powi(4), |v: f64| v.powf(0.25));
        // edges: what differs, differs by the colour of the light
        let soft: [Vec<f32>; 3] = std::array::from_fn(|k| blur(&px.iter().map(|c| c[k]).collect::<Vec<_>>(), w, 1.2));
        let mut e = [0f64; 3];
        for i in at.iter().filter(|i| **i % w + 1 < w && **i / w + 1 < h) {
            (0..3).for_each(|k| e[k] += ((soft[k][i + 1] - soft[k][*i]).powi(2) + (soft[k][i + w] - soft[k][*i]).powi(2)).powi(2) as f64)
        }
        // the mean of all, of what is lighter more than of what is dark, of the lightest, and of edges
        let all = [mean(&|_| true, &same, &same), mean(&|_| true, &p4, &r4), { let t = part(0.92); mean(&|v| v >= t, &same, &same) }, stops(e.map(r4))];
        let middle = |k: usize| { let mut v = all.map(|x| x[k]); v.sort_by(f64::total_cmp); 0.5 * (v[1] + v[2]) };
        let c = [middle(0), middle(1)];
        let much = c[0].hypot(c[1]);
        let apart = all.iter().fold(0f64, |m, x| m.max((x[0] - c[0]).hypot(x[1] - c[1])));
        // how much of it what is neither bright nor dark has, and what is dark
        let along = |x: [f64; 2]| (x[0] * c[0] + x[1] * c[1]) / (much * much).max(1e-9);
        let (lo, hi) = (part(0.3), part(0.8));
        let (mid, dark) = (along(mean(&|v| v > lo && v < hi, &f64::ln, &f64::exp)), along(mean(&|v| v < lo, &same, &same)));
        if much < STRONG {
            return Cast::None;
        }
        let gloom = share(&|i| y[i] < 0.0134) > 0.5 || share(&|i| y[i] > 0.214) < 0.07;
        let warm = c[0] - c[1];
        let code = |v: f32| (pn_color::Transfer::Srgb.encode(v.clamp(0.0, 1.0) as f64) * 255.0).round() as u8;
        let picture = || Picture::from_rgb(w as u32, h as u32, &px.iter().flat_map(|c| c.map(code)).collect::<Vec<u8>>());
        let meant = || { let l = lit(&picture()); l.0.max(l.1) > 0.3 };
        if gloom || warm.abs() > MEANT || meant() {
            return Cast::Light;
        }
        // (under warm light no sky is as blue as that)
        let blue = || warm > 0.7 && share(&|i| y[i] > 0.02 && warmth(i) < -1.7) > 0.05;
        if apart > 0.15 + 0.2 * much || !(-0.4..1.7).contains(&dark) || !(0.4..1.7).contains(&mid) || (c[0] + c[1]).abs() > 1.2 || blue() {
            return Cast::None;
        }
        Cast::Strong(c.map(|v| v * SHARE))
    }
}
/// Means of as many pixels as make it small enough.
fn smaller(px: &[[f32; 3]], w: usize) -> (Vec<[f32; 3]>, usize) {
    let h = px.len() / w.max(1);
    let k = (w.max(h) as f64 / SIDE as f64).round().max(1.0) as usize;
    let (nw, nh) = (w / k, h / k);
    let of = |i: usize| {
        let (x, y) = (i % nw * k, i / nw * k);
        let s = (0..k * k).fold([0f32; 3], |s, j| { let c = px[(y + j / k) * w + x + j % k]; std::array::from_fn(|n| s[n] + c[n]) });
        s.map(|v| v / (k * k) as f32)
    };
    if k == 1 { (px.to_vec(), w) } else { ((0..nw * nh).map(of).collect(), nw) }
}
