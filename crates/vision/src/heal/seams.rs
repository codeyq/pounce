//! Where two areas of a patchwork meet, the seam is moved to where both copies say the same, in parts of cells: so that it runs along the joints of a pavement and
//! between the lines of a cornice, and not straight along the cells (Kwatra, Schödl, Essa, Turk, Bobick, "Graphcut textures: image and video synthesis using graph
//! cuts", SIGGRAPH 2003). Every part near a seam may take the way of a cell near it; which one is a cut through a graph for each way (alpha expansion: Boykov,
//! Veksler, Zabih, "Fast approximate energy minimization via graph cuts", PAMI 23 (2001)).
use super::areas::{Grid, Way};
use super::cut::Cut;
use super::fill::Img;

/// How many cells away a part may take a way from.
const NEAR: i32 = 2;
/// Where nothing can be copied from.
const NEVER: f32 = 1e4;
/// What a part costs that leaves the way of its cell: where both are as good, the seam stays where the cells had it.
const LEAVE: f32 = 0.002;
/// What every step of a seam costs: of two that are as good, the shorter.
const STEP: f32 = 0.003;
/// Parts near seams, at most: a larger patchwork keeps the seams of its cells.
const MOST: usize = 600_000;

/// The way of every part of a cell (`k` parts a side, as `fine` has them) in the hole: `of` that of every cell, `light` how much lighter every cell is than where it
/// comes from (powers of e). Empty: nothing was changed.
pub fn seams(g: &Grid, of: &[Option<Way>], light: &[[f32; 3]], fine: &Img, k: i32) -> Vec<Option<Way>> {
    let (w, h) = (g.img.w as i32, g.img.h as i32);
    let (fw, fh) = (w * k, h * k);
    if k < 2 || fine.w as i32 != fw || fine.h as i32 != fh {
        return vec![];
    }
    // the ways there are
    let mut ways: Vec<Way> = of.iter().flatten().copied().collect();
    ways.sort_unstable();
    ways.dedup();
    if ways.len() < 2 {
        return vec![];
    }
    let label: Vec<Option<u32>> = of.iter().map(|s| s.map(|s| ways.binary_search(&s).unwrap_or(0) as u32)).collect();
    // what each cell near a seam may take, and how much lighter each of those is there (as a factor of code values)
    let factor = |l: [f32; 3]| l.map(|v| (v / 2.2).exp());
    let mut may: Vec<Vec<(u32, [f32; 3])>> = vec![vec![]; (w * h) as usize];
    for c in 0..w * h {
        let Some(own) = label[c as usize] else { continue };
        let (x, y) = (c % w, c / w);
        let mut v: Vec<(u32, [f32; 3], i32)> = vec![(own, factor(light[c as usize]), 0)];
        for b in -NEAR..=NEAR {
            for a in -NEAR..=NEAR {
                let (u, q) = (x + a, y + b);
                if u < 0 || q < 0 || u >= w || q >= h {
                    continue;
                }
                let n = (q * w + u) as usize;
                let Some(l) = label[n] else { continue };
                let d = a * a + b * b;
                match v.iter_mut().find(|e| e.0 == l) {
                    Some(e) if e.2 > d => (e.1, e.2) = (factor(light[n]), d),
                    Some(_) => {}
                    None => v.push((l, factor(light[n]), d)),
                }
            }
        }
        if v.len() > 1 {
            may[c as usize] = v.into_iter().map(|e| (e.0, e.1)).collect()
        }
    }
    let cell = |f: i32| (f % fw / k) + (f / fw / k) * w;
    // the parts that may change
    let mut node = vec![u32::MAX; (fw * fh) as usize];
    let mut at: Vec<i32> = vec![];
    for c in (0..w * h).filter(|c| !may[*c as usize].is_empty()) {
        let (x, y) = (c % w * k, c / w * k);
        for b in 0..k {
            for a in 0..k {
                let f = (y + b) * fw + x + a;
                node[f as usize] = at.len() as u32;
                at.push(f)
            }
        }
    }
    if at.is_empty() || at.len() > MOST {
        return vec![];
    }
    at.sort_unstable();
    at.iter().enumerate().for_each(|(i, f)| node[*f as usize] = i as u32);
    let mut now: Vec<u32> = at.iter().map(|f| label[cell(*f) as usize].unwrap_or(0)).collect();
    // the way of a part, wherever it is (none: outside the hole)
    let of_part = |f: i32, now: &[u32]| -> Option<u32> { let n = node[f as usize]; if n != u32::MAX { Some(now[n as usize]) } else { label[cell(f) as usize] } };
    // how much lighter way `l` is at the cell of part `f`
    let lit = |f: i32, l: u32| -> [f32; 3] {
        let c = cell(f);
        if let Some(e) = may[c as usize].iter().find(|e| e.0 == l) {
            return e.1;
        }
        if label[c as usize] == Some(l) { factor(light[c as usize]) } else { [1.0; 3] }
    };
    // what way `l` lays on part `t`, in the light of part `f`
    let copy = |t: i32, f: i32, l: u32| -> Option<[f32; 3]> {
        let s = ways[l as usize];
        let (x, y) = (t % fw + s[0], t / fw + s[1]);
        if x < 0 || y < 0 || x >= fw || y >= fh || g.taken[((y / k) * w + x / k) as usize] {
            return None;
        }
        let (c, m) = (fine.px[(y * fw + x) as usize], lit(f, l));
        Some([c[0] * m[0], c[1] * m[1], c[2] * m[2]])
    };
    let differ = |a: [f32; 3], b: [f32; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
    let near = |f: i32| -> [i32; 4] {
        let (x, y) = (f % fw, f / fw);
        [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(a, b)| if x + a < 0 || y + b < 0 || x + a >= fw || y + b >= fh { -1 } else { f + b * fw + a })
    };
    // what a part costs on its own: whether there is anything there, and how it meets what is around the hole
    let alone = |f: i32, l: u32| -> f32 {
        if copy(f, f, l).is_none() {
            return NEVER;
        }
        let mut c = if label[cell(f) as usize] == Some(l) { 0.0 } else { LEAVE };
        for t in near(f) {
            if t < 0 || label[cell(t) as usize].is_some() || g.hole[cell(t) as usize] {
                continue;
            }
            c += match copy(t, f, l) {
                Some(v) => differ(v, fine.px[t as usize]) * 2.0,
                None => 0.5,
            }
        }
        c
    };
    // what it costs that two parts beside each other have these ways
    let pair = |f: i32, t: i32, a: u32, b: u32| -> f32 {
        if a == b {
            return 0.0;
        }
        match (copy(f, f, a), copy(f, f, b), copy(t, t, a), copy(t, t, b)) {
            (Some(p), Some(q), Some(r), Some(s)) => differ(p, q) + differ(r, s) + STEP,
            _ => 1.0,
        }
    };
    let n = at.len();
    let mut cut_of: Vec<Vec<u32>> = vec![vec![]; ways.len()];
    for (i, f) in at.iter().enumerate() {
        for e in &may[cell(*f) as usize] {
            cut_of[e.0 as usize].push(i as u32)
        }
    }
    let mut order: Vec<u32> = (0..ways.len() as u32).filter(|l| !cut_of[*l as usize].is_empty()).collect();
    // (of the parts of the way that is tried: which one of them each is)
    let mut local = vec![(u32::MAX, 0u32); n];
    for turn in 0..2 {
        if turn % 2 == 1 {
            order.reverse()
        }
        let mut changed = false;
        for a in &order {
            let set = &cut_of[*a as usize];
            if set.len() < 2 {
                continue;
            }
            set.iter().enumerate().for_each(|(j, i)| local[*i as usize] = (*a, j as u32));
            let of_set = |t: i32| if t < 0 || node[t as usize] == u32::MAX { u32::MAX } else { let (b, j) = local[node[t as usize] as usize]; if b == *a { j } else { u32::MAX } };
            let links: Vec<[u32; 4]> = set.iter().map(|i| near(at[*i as usize]).map(of_set)).collect();
            let mut c = Cut::new(links);
            let mut gain = vec![0f32; set.len()];
            for (j, i) in set.iter().enumerate() {
                let (f, l) = (at[*i as usize], now[*i as usize]);
                let mut e = (alone(f, *a) - alone(f, l)).clamp(-NEVER, NEVER);
                for (d, t) in near(f).into_iter().enumerate() {
                    if t < 0 {
                        continue;
                    }
                    let q = c.near[j][d];
                    if q == u32::MAX {
                        // what lies beside it stays as it is
                        if let Some(o) = of_part(t, &now) {
                            e += pair(f, t, *a, o) - pair(f, t, l, o)
                        }
                    } else if d == 0 || d == 2 {
                        let o = now[set[q as usize] as usize];
                        let (e00, e01, e10) = (pair(f, t, l, o), pair(f, t, l, *a), pair(f, t, *a, o));
                        e += e10 - e00;
                        c.cost(q as usize, -e10);
                        c.pair(j, d, (e01 + e10 - e00).max(0.0), 0.0)
                    }
                }
                gain[j] = e;
                c.cost(j, e)
            }
            let v = c.solve();
            if !v.iter().any(|x| *x) {
                continue;
            }
            // what it costs before and after, of what changes and what lies beside it
            let price = |now: &[u32]| -> f32 {
                let mut s = 0.0;
                for (j, i) in set.iter().enumerate() {
                    if !v[j] {
                        continue;
                    }
                    let f = at[*i as usize];
                    let l = now[*i as usize];
                    s += alone(f, l);
                    for t in near(f) {
                        if t < 0 {
                            continue;
                        }
                        let Some(o) = of_part(t, now) else { continue };
                        // (a pair of two that change is counted twice: both times alike)
                        s += pair(f, t, l, o)
                    }
                }
                s
            };
            let was = price(&now);
            let mut new = now.clone();
            set.iter().zip(&v).filter(|x| *x.1).for_each(|(i, _)| new[*i as usize] = *a);
            if price(&new) < was - 1e-5 {
                now = new;
                changed = true
            }
        }
        if !changed {
            break;
        }
    }
    let mut out: Vec<Option<Way>> = (0..fw * fh).map(|f| label[cell(f) as usize].map(|l| ways[l as usize])).collect();
    at.iter().zip(&now).for_each(|(f, l)| out[*f as usize] = Some(ways[*l as usize]));
    out
}
