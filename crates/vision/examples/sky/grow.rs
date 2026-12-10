//! Makes decisions (`pn_vision::sky::trees`) of rows of numbers: what both examples that make them have in common. The same rows make the same decisions.
use pn_vision::sky::trees::{DEEP, Forest, Tree};
use rayon::prelude::*;

/// Numbers by chance, always the same.
#[derive(Clone)]
pub struct Dice(pub u64);
impl Dice {
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn of(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.next()
    }
    pub fn is(&mut self, p: f64) -> bool {
        self.next() < p
    }
    pub fn pick(&mut self, n: usize) -> usize {
        ((self.next() * n as f64) as usize).min(n - 1)
    }
}
const BINS: usize = 64;
/// Rows of numbers in bins, and what each of them is.
pub struct Rows {
    x: Vec<Vec<u8>>,
    pub y: Vec<f32>,
    w: Vec<f32>,
    cuts: Vec<Vec<f32>>,
}
impl Rows {
    pub fn new(x: Vec<Vec<f32>>, y: Vec<f32>, w: Vec<f32>) -> Rows {
        let cuts: Vec<Vec<f32>> = x
            .par_iter()
            .map(|c| {
                let mut v: Vec<f32> = c.iter().step_by((c.len() / 20_000).max(1)).copied().collect();
                v.sort_by(f32::total_cmp);
                let mut q: Vec<f32> = (1..BINS).map(|k| v[(k * v.len() / BINS).min(v.len() - 1)]).collect();
                q.dedup();
                q
            })
            .collect();
        let x = x.par_iter().zip(&cuts).map(|(c, q)| c.iter().map(|v| q.partition_point(|t| *v > *t) as u8).collect()).collect();
        Rows { x, y, w, cuts }
    }
}
/// `calm`: how little a few rows may say; `some`: the share of the columns that a tree may ask, and `seed` which they are.
pub fn forest(r: &Rows, trees: usize, rate: f32, calm: f64, some: f64, seed: u64) -> Forest {
    let n = r.y.len();
    let mut f = vec![0f32; n];
    let mut out = vec![];
    for t in 0..trees {
        let (g, hs): (Vec<f32>, Vec<f32>) = (0..n).into_par_iter().map(|i| { let p = 1.0 / (1.0 + (-f[i]).exp()); ((r.y[i] - p) * r.w[i], (p * (1.0 - p)).max(1e-4) * r.w[i]) }).unzip();
        let mut leaf = vec![0u8; n];
        let mut asks = [(0u16, 0f32); DEEP];
        // (a part of the columns for every tree: they are less alike)
        let mut d = Dice(t as u64 * 31 + 7 + seed * 1_000_003);
        let cols: Vec<usize> = (0..r.x.len()).filter(|_| d.is(some)).collect();
        for level in 0..DEEP {
            let leaves = 1 << level;
            let best = cols
                .par_iter()
                .map(|c| {
                    let mut hist = vec![[0f64; 2]; leaves * BINS];
                    let x = &r.x[*c];
                    for i in 0..n {
                        let k = &mut hist[leaf[i] as usize * BINS + x[i] as usize];
                        k[0] += g[i] as f64;
                        k[1] += hs[i] as f64
                    }
                    let mut gain = vec![0f64; BINS];
                    for l in 0..leaves {
                        let row = &hist[l * BINS..(l + 1) * BINS];
                        let (tg, th) = row.iter().fold((0.0, 0.0), |a, v| (a.0 + v[0], a.1 + v[1]));
                        let (mut lg, mut lh) = (0.0, 0.0);
                        for b in 0..BINS - 1 {
                            lg += row[b][0];
                            lh += row[b][1];
                            let (rg, rh) = (tg - lg, th - lh);
                            gain[b] += lg * lg / (lh + calm) + rg * rg / (rh + calm) - tg * tg / (th + calm)
                        }
                    }
                    let (b, v) = gain.iter().enumerate().take(r.cuts[*c].len()).fold((0, -1.0), |a, (b, v)| if *v > a.1 { (b, *v) } else { a });
                    (v, *c, b)
                })
                .reduce(|| (-1.0, 0, 0), |a, b| if b.0 > a.0 || b.0 == a.0 && b.1 < a.1 { b } else { a });
            let (_, c, b) = best;
            asks[level] = (c as u16, r.cuts[c][b]);
            let x = &r.x[c];
            leaf.par_iter_mut().enumerate().for_each(|(i, l)| *l |= ((x[i] as usize > b) as u8) << level);
        }
        let mut sum = [[0f64; 2]; 1 << DEEP];
        for i in 0..n {
            sum[leaf[i] as usize][0] += g[i] as f64;
            sum[leaf[i] as usize][1] += hs[i] as f64
        }
        let says: [f32; 1 << DEEP] = std::array::from_fn(|l| (rate as f64 * sum[l][0] / (sum[l][1] + calm)) as f32);
        f.par_iter_mut().zip(&leaf).for_each(|(v, l)| *v += says[*l as usize]);
        out.push(Tree { asks, says })
    }
    Forest(out)
}
