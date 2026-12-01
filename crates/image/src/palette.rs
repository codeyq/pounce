//! Few colours that stand for many: a palette from the colours of a picture (variance cut, then refined), and pictures mapped to it.
//! Colours are sRGB codes; green counts most, as eyes do.
const BITS: u32 = 6;
const SIDE: usize = 1 << BITS;
const WEIGHT: [f32; 3] = [1.0, 1.5, 0.75];

/// How a colour that is not in the palette is made from those that are.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Dither {
    None,
    /// A fixed pattern: still areas stay still.
    Ordered,
    /// Error diffusion: the finest gradients.
    #[default]
    Diffusion,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub colors: Vec<[u8; 3]>,
    weighted: Vec<[f32; 3]>,
    /// Nearest colour by the upper bits; 0 = not looked up yet, else index + 1.
    near: Vec<u16>,
}
fn weigh(c: [u8; 3]) -> [f32; 3] {
    [c[0] as f32 * WEIGHT[0], c[1] as f32 * WEIGHT[1], c[2] as f32 * WEIGHT[2]]
}
fn dist(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}
/// Colours of one bin of the histogram: how many, and their mean.
#[derive(Copy, Clone)]
struct Bin {
    n: f32,
    c: [f32; 3],
}
struct Cut {
    from: usize,
    to: usize,
    /// Spread along the axis that is spread most.
    spread: f32,
    axis: usize,
}
fn measure(b: &[Bin], from: usize, to: usize) -> Cut {
    let (mut n, mut s, mut q) = (0f64, [0f64; 3], [0f64; 3]);
    for x in &b[from..to] {
        n += x.n as f64;
        for i in 0..3 {
            s[i] += x.n as f64 * x.c[i] as f64;
            q[i] += x.n as f64 * (x.c[i] as f64).powi(2);
        }
    }
    let var: [f64; 3] = std::array::from_fn(|i| q[i] - s[i] * s[i] / n.max(1.0));
    let axis = (0..3).fold(0, |m, i| if var[i] > var[m] { i } else { m });
    // few but different colours (a small logo) have their say as well
    Cut { from, to, spread: if to - from > 1 { (var[axis] / n.max(1.0).sqrt()) as f32 } else { -1.0 }, axis }
}
impl Palette {
    /// At most `most` (2 to 256) colours for the opaque pixels (alpha ≥ 128) of an RGBA picture.
    pub fn of(rgba: &[u8], most: usize) -> Palette {
        let most = most.clamp(2, 256);
        if let Some(c) = exact(rgba, most) {
            return Palette::new(c);
        }
        let mut hist: Vec<[u32; 4]> = vec![[0; 4]; 1 << 18];
        for p in rgba.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128) {
            let k = (p[0] as usize >> 2) << 12 | (p[1] as usize >> 2) << 6 | p[2] as usize >> 2;
            let h = &mut hist[k];
            *h = [h[0] + 1, h[1] + p[0] as u32, h[2] + p[1] as u32, h[3] + p[2] as u32];
        }
        let mean = |h: &[u32; 4], i: usize| h[i + 1] as f32 / h[0] as f32 * WEIGHT[i];
        let mut bins: Vec<Bin> = hist.iter().filter(|h| h[0] > 0).map(|h| Bin { n: h[0] as f32, c: std::array::from_fn(|i| mean(h, i)) }).collect();
        let mut cuts = vec![measure(&bins, 0, bins.len())];
        while cuts.len() < most {
            let Some(k) = (0..cuts.len()).filter(|k| cuts[*k].spread > 0.0).max_by(|a, b| cuts[*a].spread.total_cmp(&cuts[*b].spread)) else { break };
            let c = cuts.swap_remove(k);
            let part = &mut bins[c.from..c.to];
            part.sort_unstable_by(|a, b| a.c[c.axis].total_cmp(&b.c[c.axis]));
            // where the two halves are spread least
            let total: (f64, f64) = part.iter().fold((0.0, 0.0), |s, x| (s.0 + x.n as f64, s.1 + x.n as f64 * x.c[c.axis] as f64));
            let (mut n, mut s, mut best, mut at) = (0f64, 0f64, f64::MIN, 1);
            for (i, x) in part.iter().enumerate().take(part.len() - 1) {
                n += x.n as f64;
                s += x.n as f64 * x.c[c.axis] as f64;
                let between = s * s / n + (total.1 - s).powi(2) / (total.0 - n).max(1.0);
                if between > best {
                    (best, at) = (between, i + 1)
                }
            }
            let mid = c.from + at;
            cuts.push(measure(&bins, c.from, mid));
            cuts.push(measure(&bins, mid, c.to));
        }
        let center = |b: &[Bin]| -> [f32; 3] {
            let n: f64 = b.iter().map(|x| x.n as f64).sum();
            std::array::from_fn(|i| (b.iter().map(|x| x.n as f64 * x.c[i] as f64).sum::<f64>() / n.max(1.0)) as f32)
        };
        let mut seeds: Vec<[f32; 3]> = cuts.iter().map(|c| center(&bins[c.from..c.to])).collect();
        seeds.sort_unstable_by(|a, b| a[1].total_cmp(&b[1]).then(a[0].total_cmp(&b[0])).then(a[2].total_cmp(&b[2])));
        for _ in 0..2 {
            let mut sum = vec![[0f64; 4]; seeds.len()];
            for x in &bins {
                let k = nearest(&seeds, &x.c);
                sum[k][3] += x.n as f64;
                (0..3).for_each(|i| sum[k][i] += x.n as f64 * x.c[i] as f64);
            }
            for (s, v) in seeds.iter_mut().zip(&sum).filter(|(_, v)| v[3] > 0.0) {
                *s = std::array::from_fn(|i| (v[i] / v[3]) as f32)
            }
        }
        Palette::new(seeds.iter().map(|s| std::array::from_fn(|i| (s[i] / WEIGHT[i]).round().clamp(0.0, 255.0) as u8)).collect())
    }
    fn new(colors: Vec<[u8; 3]>) -> Palette {
        let colors = if colors.is_empty() { vec![[0; 3]] } else { colors };
        Palette { weighted: colors.iter().map(|c| weigh(*c)).collect(), colors, near: vec![0; SIDE * SIDE * SIDE] }
    }
    fn nearest(&mut self, c: [i32; 3]) -> usize {
        let c = c.map(|v| v.clamp(0, 255) as u8);
        let k = c.iter().fold(0, |k, v| k << BITS | (*v >> (8 - BITS)) as usize);
        if self.near[k] == 0 {
            // the middle of the cell, so that the answer does not depend on who asks first
            let mid = c.map(|v| (v >> (8 - BITS) << (8 - BITS)) | 1 << (7 - BITS));
            self.near[k] = nearest(&self.weighted, &weigh(mid)) as u16 + 1;
        }
        let i = self.near[k] as usize - 1;
        // few colours: cells are larger than the differences between them
        if self.colors.len() <= 16 || self.colors[i] == c { if self.colors[i] == c { i } else { nearest(&self.weighted, &weigh(c)) } } else { i }
    }
    /// Indices of the pixels; transparent ones (alpha < 128) get `clear`.
    pub fn map(&mut self, rgba: &[u8], w: usize, dither: Dither, clear: u8) -> Vec<u8> {
        let h = rgba.len() / 4 / w.max(1);
        let mut out = vec![clear; w * h];
        let exact = self.colors.len() < 256 && rgba.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128).all(|p| self.colors.contains(&[p[0], p[1], p[2]]));
        match if exact { Dither::None } else { dither } {
            Dither::None => {
                for (o, p) in out.iter_mut().zip(rgba.as_chunks::<4>().0).filter(|(_, p)| p[3] >= 128) {
                    *o = if exact { self.colors.iter().position(|c| *c == [p[0], p[1], p[2]]).unwrap_or(0) } else { self.nearest([p[0] as i32, p[1] as i32, p[2] as i32]) } as u8
                }
            }
            Dither::Ordered => {
                // about half the distance between neighbours of an even palette
                let step = (255.0 / (self.colors.len() as f32).cbrt()) as i32 / 2;
                for (i, (o, p)) in out.iter_mut().zip(rgba.as_chunks::<4>().0).enumerate().filter(|(_, (_, p))| p[3] >= 128) {
                    let t = BAYER[i / w % 8][i % w % 8] as i32 * 2 - 63;
                    let add = t * step / 128;
                    *o = self.nearest([p[0] as i32 + add, p[1] as i32 + add, p[2] as i32 + add]) as u8
                }
            }
            Dither::Diffusion => {
                let mut err = [vec![[0i32; 3]; w + 2], vec![[0i32; 3]; w + 2]];
                for y in 0..h {
                    let (a, b) = err.split_at_mut(1);
                    let (now, next) = if y % 2 == 0 { (&mut a[0], &mut b[0]) } else { (&mut b[0], &mut a[0]) };
                    next.fill([0; 3]);
                    for k in 0..w {
                        // back and forth, so that the error does not drift to one side
                        let (x, f) = if y % 2 == 0 { (k, 1) } else { (w - 1 - k, -1i32) };
                        let p: [u8; 4] = std::array::from_fn(|c| rgba[(y * w + x) * 4 + c]);
                        if p[3] < 128 {
                            continue;
                        }
                        let want: [i32; 3] = std::array::from_fn(|c| p[c] as i32 + now[x + 1][c] / 16);
                        let i = self.nearest(want);
                        out[y * w + x] = i as u8;
                        for c in 0..3 {
                            // what overshoots by far would leave a trail
                            let e = (want[c] - self.colors[i][c] as i32).clamp(-64, 64);
                            let at = |d: i32| (x as i32 + 1 + d * f) as usize;
                            now[at(1)][c] += e * 7;
                            next[at(-1)][c] += e * 3;
                            next[at(0)][c] += e * 5;
                            next[at(1)][c] += e;
                        }
                    }
                }
            }
        }
        out
    }
}
fn nearest(p: &[[f32; 3]], c: &[f32; 3]) -> usize {
    let mut best = (f32::MAX, 0);
    for (i, x) in p.iter().enumerate() {
        let d = dist(x, c);
        if d < best.0 {
            best = (d, i)
        }
    }
    best.1
}
/// All colours, when there are no more than `most`, in the order of their values.
fn exact(rgba: &[u8], most: usize) -> Option<Vec<[u8; 3]>> {
    let mut seen = std::collections::BTreeSet::new();
    let mut last = None;
    for p in rgba.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128) {
        let c = [p[0], p[1], p[2]];
        if last != Some(c) {
            last = Some(c);
            if seen.insert(c) && seen.len() > most {
                return None;
            }
        }
    }
    Some(seen.into_iter().collect())
}
const BAYER: [[u8; 8]; 8] = [
    [0, 32, 8, 40, 2, 34, 10, 42],
    [48, 16, 56, 24, 50, 18, 58, 26],
    [12, 44, 4, 36, 14, 46, 6, 38],
    [60, 28, 52, 20, 62, 30, 54, 22],
    [3, 35, 11, 43, 1, 33, 9, 41],
    [51, 19, 59, 27, 49, 17, 57, 25],
    [15, 47, 7, 39, 13, 45, 5, 37],
    [63, 31, 55, 23, 61, 29, 53, 21],
];
