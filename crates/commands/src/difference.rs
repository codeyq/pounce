//! How far two pictures are apart, in numbers. Every figure is that of its definition, over every pixel: CIEDE2000 (CIE 142, Sharma et al. 2005),
//! PSNR over the code values of R, G and B, SSIM of the luma code values (Wang et al. 2004: Gaussian window of 11 × 11 with σ 1.5, K1 0.01, K2 0.03,
//! only where the whole window lies in the picture), the earth mover's distance of the histograms. The tests hold them against numbers of an
//! implementation that was written separately.
use pn_base::*;
use pn_color::{self as pc, ColorSpace, Mat3, Transfer};
use pn_media::Image;
use rayon::prelude::*;

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct DeltaE {
    pub mean: f64,
    pub max: f64,
    /// Means of the ninths of the picture, top left first.
    pub zones: [[f64; 3]; 3],
}
/// Leaves what a display shows and a file of whole numbers holds: codes from 0 to 1. Linear and camera spaces go beyond them.
pub fn shown(i: &mut Image) {
    let bounded =
        pc::find_space(&i.color_space).is_none_or(|d| d.cat == pc::Category::Display || matches!(d.space.tf, Transfer::Pq | Transfer::Hlg));
    if bounded {
        // what is no number stays none
        i.px.par_iter_mut().for_each(|p| p[..3].iter_mut().filter(|v| v.is_finite()).for_each(|v| *v = v.clamp(0.0, 1.0)))
    }
}
/// Both pictures have the same size, and numbers everywhere.
pub fn comparable(a: &Image, b: &Image) -> Result<()> {
    ensure!((a.w, a.h) == (b.w, b.h), "images differ in size: {}x{} vs {}x{}", a.w, a.h, b.w, b.h);
    ensure!(a.w > 0 && a.h > 0, "the pictures have no pixels");
    for (name, i) in [("a", a), ("b", b)] {
        ensure!(i.px.len() == i.w as usize * i.h as usize, "{name} has {} pixels, not {}x{}", i.px.len(), i.w, i.h);
        let n = i.px.par_iter().filter(|p| !p[..3].iter().all(|v| v.is_finite())).count();
        ensure!(n == 0, "{name} has {n} pixels without a value (not a number, or infinite): they have no distance to anything");
    }
    Ok(())
}

// ------------------------------------------------------------------ CIEDE2000
/// Code values → CIE L*a*b* (D65).
pub struct Lab {
    space: ColorSpace,
    to_xyz: Mat3,
    luma: [f64; 3],
}
impl Lab {
    /// Display light of a registry space. SDR: white is 1. PQ and HLG: white is 203 nits (BT.2408), HLG on its nominal display of 1000 nits. Linear
    /// and camera spaces: white is 1.
    pub fn of(id: &str) -> Lab {
        let space = pc::space(id);
        Lab { space, to_xyz: pc::bradford(space.gamut.white(), pc::D65).mul(&space.gamut.to_xyz()), luma: space.gamut.luma() }
    }
    pub fn at(&self, p: [f32; 4]) -> [f64; 3] {
        let mut l = [p[0], p[1], p[2]].map(|x| self.space.tf.decode(x as f64));
        if self.space.tf == Transfer::Hlg {
            l = pc::hlg_light(l, self.luma).map(|n| n / pc::HDR_WHITE_NITS)
        }
        let x = self.to_xyz.apply(l);
        let w = pc::white_xyz(pc::D65);
        let [fx, fy, fz] = std::array::from_fn(|i| {
            let t = x[i] / w[i];
            if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 }
        });
        [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
    }
}
/// CIEDE2000 of two colours in L*a*b*, kL = kC = kH = 1.
pub fn de2000(a: [f64; 3], b: [f64; 3]) -> f64 {
    const K: f64 = 6103515625.0; // 25^7
    let (c1, c2) = (a[1].hypot(a[2]), b[1].hypot(b[2]));
    let cm = (c1 + c2) / 2.0;
    let g = 0.5 * (1.0 - (cm.powi(7) / (cm.powi(7) + K)).sqrt());
    let (a1, a2) = (a[1] * (1.0 + g), b[1] * (1.0 + g));
    let (c1, c2) = (a1.hypot(a[2]), a2.hypot(b[2]));
    let h = |x: f64, y: f64| if x == 0.0 && y == 0.0 { 0.0 } else { y.atan2(x).to_degrees().rem_euclid(360.0) };
    let (h1, h2) = (h(a1, a[2]), h(a2, b[2]));
    let (dl, dc) = (b[0] - a[0], c2 - c1);
    let mut dh = h2 - h1;
    if c1 * c2 == 0.0 {
        dh = 0.0
    } else if dh > 180.0 {
        dh -= 360.0
    } else if dh < -180.0 {
        dh += 360.0
    }
    let dhh = 2.0 * (c1 * c2).sqrt() * (dh / 2.0).to_radians().sin();
    let (lm, cm) = ((a[0] + b[0]) / 2.0, (c1 + c2) / 2.0);
    let hm = if c1 * c2 == 0.0 {
        h1 + h2
    } else if (h1 - h2).abs() <= 180.0 {
        (h1 + h2) / 2.0
    } else if h1 + h2 < 360.0 {
        (h1 + h2 + 360.0) / 2.0
    } else {
        (h1 + h2 - 360.0) / 2.0
    };
    let t = 1.0 - 0.17 * (hm - 30.0).to_radians().cos() + 0.24 * (2.0 * hm).to_radians().cos() + 0.32 * (3.0 * hm + 6.0).to_radians().cos()
        - 0.20 * (4.0 * hm - 63.0).to_radians().cos();
    let dt = 30.0 * (-((hm - 275.0) / 25.0).powi(2)).exp();
    let rc = 2.0 * (cm.powi(7) / (cm.powi(7) + K)).sqrt();
    let sl = 1.0 + 0.015 * (lm - 50.0).powi(2) / (20.0 + (lm - 50.0).powi(2)).sqrt();
    let (sc, sh) = (1.0 + 0.045 * cm, 1.0 + 0.015 * cm * t);
    let rt = -(2.0 * dt).to_radians().sin() * rc;
    ((dl / sl).powi(2) + (dc / sc).powi(2) + (dhh / sh).powi(2) + rt * (dc / sc) * (dhh / sh)).max(0.0).sqrt()
}
/// Of every pixel: its difference (CIE 1976, the distance in L*a*b*) of the other picture's.
pub fn each(a: &Image, b: &Image) -> Vec<f64> {
    let (la, lb) = (Lab::of(&a.color_space), Lab::of(&b.color_space));
    a.px.par_iter().zip(b.px.par_iter()).map(|(p, q)| { let (x, y) = (la.at(*p), lb.at(*q)); ((x[0] - y[0]).powi(2) + (x[1] - y[1]).powi(2) + (x[2] - y[2]).powi(2)).sqrt() }).collect()
}
pub fn delta_e(a: &Image, b: &Image) -> DeltaE {
    let (la, lb) = (Lab::of(&a.color_space), Lab::of(&b.color_space));
    let same = la.space == lb.space;
    let (w, h) = (a.w as usize, a.h as usize);
    // sums of rows, added up in their order: the same figure whatever the number of threads
    let rows: Vec<([f64; 3], f64)> =
        a.px.par_chunks(w)
            .zip(b.px.par_chunks(w))
            .map(|(p, q)| {
                let (mut s, mut max) = ([0f64; 3], 0f64);
                for (x, (p, q)) in p.iter().zip(q).enumerate() {
                    if same && p[..3] == q[..3] {
                        continue;
                    }
                    let d = de2000(la.at(*p), lb.at(*q));
                    s[x * 3 / w] += d;
                    max = max.max(d)
                }
                (s, max)
            })
            .collect();
    let mut o = DeltaE::default();
    let mut sums = [[0f64; 3]; 3];
    for (y, (s, m)) in rows.iter().enumerate() {
        for (z, s) in sums[y * 3 / h].iter_mut().zip(s) {
            *z += s
        }
        o.max = o.max.max(*m)
    }
    // how many rows or columns belong to each third
    let third = |n: usize| -> [f64; 3] { std::array::from_fn(|k| (0..n).filter(|i| i * 3 / n == k).count() as f64) };
    let (nx, ny) = (third(w), third(h));
    o.mean = sums.iter().flatten().sum::<f64>() / (w * h) as f64;
    o.zones = std::array::from_fn(|y| std::array::from_fn(|x| if nx[x] * ny[y] > 0.0 { sums[y][x] / (nx[x] * ny[y]) } else { 0.0 }));
    o
}

// ------------------------------------------------------------------ code values
/// Mean squared error of R, G and B.
pub fn mse(a: &Image, b: &Image) -> f64 {
    let w = a.w as usize;
    let row = |(p, q): (&[[f32; 4]], &[[f32; 4]])| -> f64 {
        p.iter().zip(q).map(|(p, q)| (0..3).map(|c| (p[c] as f64 - q[c] as f64).powi(2)).sum::<f64>()).sum()
    };
    let rows: Vec<f64> = a.px.par_chunks(w).zip(b.px.par_chunks(w)).map(row).collect();
    rows.iter().sum::<f64>() / (a.px.len() * 3) as f64
}
/// Decibels below the peak, code value 1. None: the pictures are the same.
pub fn psnr(a: &Image, b: &Image) -> Option<f64> {
    let m = mse(a, b);
    (m > 0.0).then(|| -10.0 * m.log10())
}
/// Weights of the luma that belongs to a space, as the scopes have them.
fn weights(i: &Image) -> [f64; 3] {
    pn_render::scopes::luma_weights(pc::space(&i.color_space))
}
fn luma(k: &[f64; 3], p: &[f32; 4]) -> f64 {
    k[0] * p[0] as f64 + k[1] * p[1] as f64 + k[2] * p[2] as f64
}
const WINDOW: usize = 11;
const SIGMA: f64 = 1.5;
/// None: the window does not fit into the picture.
pub fn ssim(a: &Image, b: &Image) -> Option<f64> {
    let (w, h) = (a.w as usize, a.h as usize);
    if w < WINDOW || h < WINDOW {
        return None;
    }
    let mut g: [f64; WINDOW] = std::array::from_fn(|i| (-((i as f64 - (WINDOW / 2) as f64).powi(2)) / (2.0 * SIGMA * SIGMA)).exp());
    let sum: f64 = g.iter().sum();
    g.iter_mut().for_each(|x| *x /= sum);
    let (ka, kb) = (weights(a), weights(b));
    let (ow, oh) = (w - WINDOW + 1, h - WINDOW + 1);
    // what one row of both pictures adds to every window: means, squares and the product, across
    let across = |y: usize| -> Vec<[f64; 5]> {
        let row: Vec<[f64; 5]> = (a.px[y * w..(y + 1) * w].iter().zip(&b.px[y * w..(y + 1) * w]))
            .map(|(p, q)| {
                let (p, q) = (luma(&ka, p), luma(&kb, q));
                [p, q, p * p, q * q, p * q]
            })
            .collect();
        (0..ow).map(|x| std::array::from_fn(|k| g.iter().zip(&row[x..x + WINDOW]).map(|(g, v)| g * v[k]).sum())).collect()
    };
    const BAND: usize = 32;
    const C1: f64 = 0.01 * 0.01;
    const C2: f64 = 0.03 * 0.03;
    let bands: Vec<f64> = (0..oh.div_ceil(BAND))
        .into_par_iter()
        .map(|k| {
            let (y0, y1) = (k * BAND, ((k + 1) * BAND).min(oh));
            let rows: Vec<Vec<[f64; 5]>> = (y0..y1 + WINDOW - 1).map(across).collect();
            let mut s = 0.0;
            for y in 0..y1 - y0 {
                for x in 0..ow {
                    let mut m = [0f64; 5];
                    for (g, r) in g.iter().zip(&rows[y..y + WINDOW]) {
                        for (m, v) in m.iter_mut().zip(&r[x]) {
                            *m += g * v
                        }
                    }
                    let [ma, mb, aa, bb, ab] = m;
                    let (va, vb, c) = (aa - ma * ma, bb - mb * mb, ab - ma * mb);
                    s += ((2.0 * ma * mb + C1) * (2.0 * c + C2)) / ((ma * ma + mb * mb + C1) * (va + vb + C2))
                }
            }
            s
        })
        .collect();
    Some(bands.iter().sum::<f64>() / (ow * oh) as f64)
}
/// Counters of Y, R, G and B by 10-bit code, what is out of range in the end bins, as the scopes count.
pub fn histogram(i: &Image) -> Vec<[u64; 4]> {
    let k = weights(i);
    let bin = |v: f64| (v * 1023.0 + 0.5).floor().clamp(0.0, 1023.0) as usize;
    let count = |px: &[[f32; 4]]| {
        let mut h = vec![[0u64; 4]; 1024];
        for p in px {
            h[bin(luma(&k, p))][0] += 1;
            for c in 0..3 {
                h[bin(p[c] as f64)][c + 1] += 1
            }
        }
        h
    };
    let add = |mut a: Vec<[u64; 4]>, b: Vec<[u64; 4]>| {
        a.iter_mut().flatten().zip(b.iter().flatten()).for_each(|(a, b)| *a += b);
        a
    };
    i.px.par_chunks(1 << 16).map(count).reduce(|| vec![[0; 4]; 1024], add)
}
/// How far the tones of a would have to move, on average, to stand as those of b do: the earth mover's distance of the histograms of Y, R, G and B
/// in code values (0 = the same histogram, 1 = all black against all white). Where the tones are in the picture plays no part.
pub fn histogram_distance(a: &Image, b: &Image) -> [f64; 4] {
    let (x, y) = (histogram(a), histogram(b));
    let (nx, ny) = (a.px.len() as f64, b.px.len() as f64);
    let (mut cx, mut cy, mut d) = ([0u64; 4], [0u64; 4], [0f64; 4]);
    // behind the last bin both have all
    for (p, q) in x.iter().zip(&y).take(1023) {
        for c in 0..4 {
            cx[c] += p[c];
            cy[c] += q[c];
            d[c] += (cx[c] as f64 / nx - cy[c] as f64 / ny).abs()
        }
    }
    d.map(|d| d / 1023.0)
}
/// Grey where the pictures agree; b − a, fourfold.
pub fn image(a: &Image, b: &Image) -> Image {
    let one = |(p, q): (&[f32; 4], &[f32; 4])| -> [f32; 4] {
        let d = |c: usize| (0.5 + (q[c] - p[c]) * 4.0).clamp(0.0, 1.0);
        [d(0), d(1), d(2), 1.0]
    };
    // numbers as grey, not colours of the space the pictures are in
    Image { w: a.w, h: a.h, px: a.px.iter().zip(&b.px).map(one).collect(), color_space: "srgb".into() }
}
#[cfg(test)]
#[path = "difference_tests.rs"]
mod tests;
