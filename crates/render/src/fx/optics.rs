//! Light of an aperture and of a lens, of what is bright in the picture, in light of the scene (fx-optics).
//! Diffraction: far from an opening (Fraunhofer) the light of a point is the squared magnitude of the Fourier transform of the opening (Goodman, "Introduction to
//! Fourier Optics", 3rd ed., 4.3); its scale grows with the wavelength. Straight blades throw a spike across each of their edges: an even number of them
//! as many spikes, an odd one twice as many. The light that leaves the middle of the pattern is taken from the point it came from: nothing is added.
//! Reflections: what is bright is mirrored through the middle of the lens and scaled by every pair of surfaces that reflects it, defocused and tinted
//! by them (a table of our own of each kind of lens); the light of each is a share of the light that makes it.
use super::*;
use std::sync::Mutex;

pub(super) static M: Module = Module::new("fx.optics", &[include_str!("optics.metal")]);

/// The wavelengths that red, green and blue stand for, nm: round numbers near the dominant wavelengths of the primaries of BT.709. The size of a pattern is of green.
const WAVES: [f64; 3] = [610.0, 550.0, 465.0];
/// Places of the pattern that are gathered at the most (of the light of each: the largest).
const TAPS: usize = 2048;
/// Radius of the pattern, in pixels of the picture it is gathered at.
const REACH: f64 = 40.0;

/// The light of a point through an aperture: n×n, the middle at n/2, summing to one. `per`: bins of it from the middle to the first dark ring of
/// the round opening that is as wide as between the blades.
struct Pattern {
    n: usize,
    per: f64,
    /// Summed: (n+1)², the sum of all bins above and left of a corner.
    sat: Vec<f64>,
}
impl Pattern {
    /// The light that falls into a rectangle of bins (x0, y0, x1, y1), places from the corner of the grid.
    fn within(&self, r: [f64; 4]) -> f64 {
        let n = self.n as f64;
        let at = |x: f64, y: f64| -> f64 {
            let (x, y) = (x.clamp(0.0, n), y.clamp(0.0, n));
            let (i, j) = ((x.floor() as usize).min(self.n - 1), (y.floor() as usize).min(self.n - 1));
            let (a, b) = (x - i as f64, y - j as f64);
            let s = |i: usize, j: usize| self.sat[j * (self.n + 1) + i];
            (s(i, j) * (1.0 - a) + s(i + 1, j) * a) * (1.0 - b) + (s(i, j + 1) * (1.0 - a) + s(i + 1, j + 1) * a) * b
        };
        at(r[2], r[3]) - at(r[0], r[3]) - at(r[2], r[1]) + at(r[0], r[1])
    }
}
/// How much of a cell of the opening is open: blades as half planes whose normals stand at `rotation` + (k + ½) of a turn by `blades`, rounded toward the
/// circle between them.
fn opening(n: usize, d: f64, blades: u32, round: f64, rotation: f64) -> Vec<f64> {
    let r = d * 0.5;
    let inner = r * (std::f64::consts::PI / blades as f64).cos();
    let normals: Vec<(f64, f64)> = (0..blades).map(|k| (rotation + (k as f64 + 0.5) * std::f64::consts::TAU / blades as f64).sin_cos()).map(|(s, c)| (c, s)).collect();
    let mid = n as f64 * 0.5;
    let mut v = vec![0.0; n * n];
    let lo = (mid - r - 2.0).floor().max(0.0) as usize;
    let hi = ((mid + r + 2.0).ceil() as usize).min(n);
    for j in lo..hi {
        for i in lo..hi {
            let mut open = 0;
            for s in 0..16 {
                let (x, y) = (i as f64 + (s % 4) as f64 * 0.25 + 0.125 - mid, j as f64 + (s / 4) as f64 * 0.25 + 0.125 - mid);
                let poly = normals.iter().map(|(a, b)| x * a + y * b).fold(f64::MIN, f64::max) - inner;
                let circle = x.hypot(y) - inner;
                open += ((poly * (1.0 - round) + circle * round) < 0.0) as u32
            }
            v[j * n + i] = open as f64 / 16.0
        }
    }
    v
}
/// In place, length a power of two.
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j)
        }
    }
    let mut len = 2;
    while len <= n {
        let a = -std::f64::consts::TAU / len as f64;
        let (ws, wc) = a.sin_cos();
        for s in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0, 0.0);
            for k in 0..len / 2 {
                let (p, q) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[q] * cr - im[q] * ci, re[q] * ci + im[q] * cr);
                (re[q], im[q]) = (re[p] - tr, im[p] - ti);
                re[p] += tr;
                im[p] += ti;
                (cr, ci) = (cr * wc - ci * ws, cr * ws + ci * wc)
            }
        }
        len <<= 1
    }
}
/// The pattern of an aperture, made once for each (they are kept: a few, the last used).
fn pattern(blades: u32, round: f64, rotation: f64, reach: f64) -> Arc<Pattern> {
    type Kept = Mutex<Vec<((u32, u64, u64, u64), Arc<Pattern>)>>;
    static KEPT: Kept = Mutex::new(Vec::new());
    // as wide an opening as the pattern needs to reach so far (in rings), the grid twice as wide (Nyquist of the squared transform)
    let d = (2.44 * reach * 1.12).ceil().clamp(24.0, 400.0);
    let key = (blades, round.to_bits(), rotation.to_bits(), d.to_bits());
    if let Some((_, p)) = KEPT.lock().unwrap().iter().find(|x| x.0 == key) {
        return p.clone();
    }
    let n = ((2.0 * d) as usize).next_power_of_two().max(256);
    let mut re = opening(n, d, blades, round, rotation);
    let mut im = vec![0.0; n * n];
    let (mut rr, mut ri) = (vec![0.0; n], vec![0.0; n]);
    for j in 0..n {
        rr.copy_from_slice(&re[j * n..(j + 1) * n]);
        ri.copy_from_slice(&im[j * n..(j + 1) * n]);
        fft(&mut rr, &mut ri);
        re[j * n..(j + 1) * n].copy_from_slice(&rr);
        im[j * n..(j + 1) * n].copy_from_slice(&ri);
    }
    for i in 0..n {
        for j in 0..n {
            (rr[j], ri[j]) = (re[j * n + i], im[j * n + i])
        }
        fft(&mut rr, &mut ri);
        for j in 0..n {
            (re[j * n + i], im[j * n + i]) = (rr[j], ri[j])
        }
    }
    // squared, the middle in the middle, summing to one
    let h = n / 2;
    let mut psf = vec![0.0; n * n];
    for j in 0..n {
        for i in 0..n {
            psf[((j + h) % n) * n + (i + h) % n] = re[j * n + i].powi(2) + im[j * n + i].powi(2)
        }
    }
    let total: f64 = psf.iter().sum();
    let mut sat = vec![0.0; (n + 1) * (n + 1)];
    for j in 0..n {
        let mut row = 0.0;
        for i in 0..n {
            row += psf[j * n + i] / total;
            sat[(j + 1) * (n + 1) + i + 1] = sat[j * (n + 1) + i + 1] + row
        }
    }
    let inner = d * (std::f64::consts::PI / blades as f64).cos();
    let p = Arc::new(Pattern { n, per: 1.22 * n as f64 / inner, sat });
    let mut k = KEPT.lock().unwrap();
    k.push((key, p.clone()));
    if k.len() > 6 {
        k.remove(0);
    }
    p
}
/// A place of the pattern: offset in gathered pixels, then the light of red, green and blue that falls there.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Tap {
    at: [f32; 4],
    w: [f32; 4],
}
pub(crate) fn diffraction(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let amount = p.pct("amount");
    if amount <= 0.0 {
        return Ok(t.clone());
    }
    let (w, h) = (t.width(), t.height());
    let (size, reach) = ((p.f("size") * c.px).max(0.05) as f64, (p.f("reach") * c.px).max(1.0) as f64);
    let pat = pattern(p.i("blades").clamp(3, 16) as u32, p.pct("roundness").clamp(0.0, 1.0) as f64, p.rad("rotation") as f64, reach / size);
    // the pattern is gathered at a size where it reaches so many pixels
    let d = (reach / REACH).ceil().max(1.0);
    let r = (reach / d).ceil() as i32;
    let spread = p.pct("dispersion").clamp(0.0, 1.0) as f64;
    let scale = WAVES.map(|l| 1.0 + spread * (l / WAVES[1] - 1.0));
    let mid = pat.n as f64 * 0.5;
    let mut taps: Vec<Tap> = vec![];
    for y in -r..=r {
        for x in -r..=r {
            // (the middle stays where it is; the pattern is round, as far as it reaches)
            if x == 0 && y == 0 || x * x + y * y > r * r {
                continue;
            }
            let w: [f64; 3] = std::array::from_fn(|k| {
                // bins of a pixel of the picture, of this colour
                let b = pat.per / (size * scale[k]);
                let at = |v: i32, o: f64| mid + (v as f64 + o) * d * b;
                pat.within([at(x, -0.5), at(y, -0.5), at(x, 0.5), at(y, 0.5)])
            });
            if w.iter().any(|v| *v > 1e-12) {
                taps.push(Tap { at: [x as f32, y as f32, 0.0, 0.0], w: [w[0] as f32, w[1] as f32, w[2] as f32, 0.0] })
            }
        }
    }
    let lum = |t: &Tap| 0.2126 * t.w[0] + 0.7152 * t.w[1] + 0.0722 * t.w[2];
    taps.sort_by(|a, b| lum(b).total_cmp(&lum(a)));
    taps.truncate(TAPS);
    let moved: [f32; 3] = std::array::from_fn(|k| taps.iter().map(|t| t.w[k]).sum());
    let level = p.f("threshold").max(0.0) * c.white();
    let (lw, lh) = (w.div_ceil(d as u32), h.div_ceil(d as u32));
    let high = c.pass(&M, "op_down").ins(&[t]).u(&[[level, d as f32, 0.0, 0.0]]).at(lw, lh, fmt::RGBA32F)?;
    let spread = c.pass(&M, "op_spread").ins(&[&high]).u(&[[taps.len() as f32, 0.0, 0.0, 0.0]]).data(&taps).at(lw, lh, fmt::RGBA32F)?;
    // (no more than all of the light of a highlight leaves it)
    let k = moved.map(|m| amount.min(1.0 / m.max(1e-9)));
    let u = [[level, 0.0, 0.0, 0.0], [moved[0] * k[0], moved[1] * k[1], moved[2] * k[2], 0.0], [lw as f32 * d as f32 / w as f32, lh as f32 * d as f32 / h as f32, 0.0, 0.0], [k[0], k[1], k[2], 0.0]];
    c.pass(&M, "op_diffract").ins(&[t, &spread]).u(&u).out(t)
}
/// A reflection: where it lies on the line through the middle (1: the light itself, -1: mirrored), how far it is blurred (0 to 2: a share of the height
/// of 1.2, 3 and 6 per cent), its share of the light, its tint.
type Element = (f32, u8, f32, [f32; 3]);
/// Tables of our own: a lens of round glasses, one of a squeezing front (its blur twice as wide as high), one without coatings (more and warmer reflections).
const LENSES: [(f32, &[Element]); 3] = [
    (1.0, &[(-0.55, 0, 0.010, [0.6, 0.8, 1.0]), (-1.1, 1, 0.006, [1.0, 0.7, 0.4]), (-1.6, 2, 0.004, [0.5, 1.0, 0.6]), (0.42, 0, 0.008, [0.9, 0.6, 1.0]), (0.75, 1, 0.005, [1.0, 0.9, 0.5]), (1.4, 2, 0.003, [0.6, 0.7, 1.0])]),
    (2.0, &[(-0.6, 0, 0.012, [0.3, 0.6, 1.0]), (-1.25, 1, 0.008, [0.4, 0.7, 1.0]), (0.5, 1, 0.008, [0.5, 0.8, 1.0]), (1.3, 2, 0.005, [0.3, 0.5, 1.0])]),
    (1.0, &[(-0.4, 0, 0.020, [1.0, 0.8, 0.6]), (-0.85, 1, 0.015, [1.0, 0.6, 0.4]), (-1.35, 1, 0.010, [0.9, 0.9, 0.7]), (-2.0, 2, 0.006, [1.0, 0.7, 0.5]), (0.3, 0, 0.015, [1.0, 0.9, 0.7]), (0.65, 1, 0.010, [0.8, 0.9, 1.0]), (1.15, 2, 0.007, [1.0, 0.75, 0.5])]),
];
/// Blur of the levels of a reflection: shares of the height of the frame (standard deviations).
const BLURS: [f32; 3] = [0.012, 0.03, 0.06];
/// The table of a kind of lens: place, blur (share of the height), share of the light, how much wider than high its blur is, tint.
pub fn reflections_of(lens: usize) -> Vec<(f32, f32, f32, f32, [f32; 3])> {
    LENSES.get(lens).map_or(vec![], |(wide, l)| l.iter().map(|e| (e.0, BLURS[e.1 as usize], e.2, *wide, e.3)).collect())
}
pub(crate) fn reflections(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let amount = p.pct("amount");
    let (wide, lens) = LENSES[p.i("lens").clamp(0, 2) as usize];
    if amount <= 0.0 {
        return Ok(t.clone());
    }
    let (w, h) = (t.width(), t.height());
    let level = p.f("threshold").max(0.0) * c.white();
    // what is bright, at a quarter of the size, blurred as each level wants
    let d = 4.0f32;
    let (lw, lh) = (w.div_ceil(4), h.div_ceil(4));
    let high = c.pass(&M, "op_down").ins(&[t]).u(&[[level, d, 0.0, 0.0]]).at(lw, lh, fmt::RGBA32F)?;
    let size = p.pct("size").max(0.05);
    let blurred = BLURS.iter().map(|b| blur::gaussian_edge(c, &high, b * h as f32 * size / d * wide, b * h as f32 * size / d, blur::Edge::Transparent)).collect::<Result<Vec<_>>>()?;
    let tint = c.linear_color(p.v("color"));
    let spread = p.pct("spread");
    let elements: Vec<[[f32; 4]; 2]> = lens.iter().map(|e| [[(e.0 * spread).abs().max(0.05) * e.0.signum(), e.1 as f32, e.2, 0.0], [e.3[0] * tint[0], e.3[1] * tint[1], e.3[2] * tint[2], 0.0]]).collect();
    let mid = p.v("center");
    let u = [[mid[0], mid[1], amount, elements.len() as f32], [p.pct("dispersion") * 0.04, lw as f32 * d / w as f32, lh as f32 * d / h as f32, 0.0]];
    c.pass(&M, "op_reflect").ins(&[t, &blurred[0], &blurred[1], &blurred[2]]).u(&u).data(&elements).out(t)
}
