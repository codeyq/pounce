//! How much lighter every way of a patchwork is laid, everywhere in it: a smooth field over every area, with a step where two areas meet as large as the step
//! between what the two copies lay there, and as light as what is around the hole at its rim. So copies from places in other light go over into each other
//! at every seam and into what is around them, as in the gradient domain (Pérez, Gangnet, Blake, "Poisson image editing", SIGGRAPH 2003): the field between
//! seams and rim is a membrane (Farbman, Hoffer, Lipman, Cohen-Or, Lischinski, "Coordinates for instant image cloning", SIGGRAPH 2009).
//! It is solved in what is kept and laid: the light of every way in every block of cells, which the render lays between the blocks (`Mix`); the steps are
//! measured where parts of cells meet, as finely as the seams run.
use super::fill::Img;
use super::{Mix, Patches};

/// What is around a patchwork: the picture it was made of in parts of cells, and which cells of it are the hole and where nothing is taken from.
pub struct Around<'a> {
    pub fine: &'a Img,
    pub hole: &'a [bool],
    pub taken: &'a [bool],
    /// Cells of the picture across, and the cell where the patchwork begins.
    pub w: usize,
    pub at: [usize; 2],
}
/// How firmly the light of a block holds to its neighbours of the same way, against one place of a seam or rim (in a block of 16 parts a side).
const SMOOTH: f32 = 0.6;
/// How firmly a block holds to what it had without the steps of parts (it counts only where nothing else does).
const KEEP: f32 = 0.01;
/// Code values that light is looked up at.
const TABLE: usize = 4096;
/// The light of every way of every block (in the order of `Patches::blocks`): `was` what it had before (powers of e).
pub fn even(p: &Patches, a: &Around, was: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let k = p.part.max(1) as usize;
    let (w, h) = (p.w as usize, p.h as usize);
    let (fw, fh) = (w * k, h * k);
    let (big_w, big_h) = (a.fine.w as i64, a.fine.h as i64);
    if big_w != (a.w * k) as i64 || a.hole.len() != a.taken.len() || a.hole.len() != a.w * (big_h as usize / k) {
        return was.to_vec();
    }
    let cells = p.ways();
    let fine = p.fine();
    let parts: Vec<Option<[i16; 2]>> = match &fine {
        Some(f) => f.clone(),
        None => (0..fw * fh).map(|i| cells[i / fw / k * w + i % fw / k]).collect(),
    };
    // (without parts the render lays every cell in the light of the cell)
    let mix = Mix::new(p, if fine.is_some() { k } else { 1 });
    let n = mix.len();
    if n == 0 || n != was.len() {
        return was.to_vec();
    }
    let basis = |f: usize, s: [i16; 2]| if fine.is_some() { mix.at(f, s) } else { mix.at(f / fw / k * w + f % fw / k, s) };
    // the picture, as light (powers of e), at parts of the whole of what was looked at
    let table: Vec<f32> = (0..=TABLE).map(|i| super::areas::power(i as f32 / TABLE as f32)).collect();
    let power = |v: f32| { let x = v.clamp(0.0, 1.0) * TABLE as f32; let i = (x as usize).min(TABLE - 1); table[i] + (table[i + 1] - table[i]) * (x - i as f32) };
    let px = |i: usize| a.fine.px[i].map(power);
    let cell_of = |x: i64, y: i64| (y as usize / k) * a.w + x as usize / k;
    let inside = |x: i64, y: i64| x >= 0 && y >= 0 && x < big_w && y < big_h;
    let (ox, oy) = ((a.at[0] * k) as i64, (a.at[1] * k) as i64);
    // what way `s` lays at (x, y) of the whole, as the mean of the 3 × 3 parts around it, the same for every way at a place (none: there is not enough)
    let copy = |x: i64, y: i64, s: [i16; 2], b: Option<[i16; 2]>| -> Option<([f32; 3], [f32; 3])> {
        let (mut p, mut q, mut m) = ([0f32; 3], [0f32; 3], 0.0);
        for j in -1..=1 {
            for i in -1..=1 {
                let at = |s: [i16; 2]| -> Option<usize> {
                    let (u, v) = (x + i + s[0] as i64, y + j + s[1] as i64);
                    (inside(u, v) && !a.taken[cell_of(u, v)]).then(|| (v * big_w + u) as usize)
                };
                // (b: none, what is there, where it is not the hole)
                let other = match b {
                    Some(b) => at(b),
                    None => { let (u, v) = (x + i, y + j); (inside(u, v) && !a.hole[cell_of(u, v)]).then(|| (v * big_w + u) as usize) }
                };
                if let (Some(e), Some(f)) = (at(s), other) {
                    let (e, f) = (px(e), px(f));
                    (0..3).for_each(|c| (p[c], q[c]) = (p[c] + e[c], q[c] + f[c]));
                    m += 1.0
                }
            }
        }
        (m >= 3.0).then(|| (p.map(|v| v / m), q.map(|v| v / m)))
    };
    let luma = |c: [f32; 3]| 0.3 * c[0] + 0.55 * c[1] + 0.15 * c[2];
    // light makes things lighter and darker, hardly ever another colour: what differs in colour, or much, is another thing
    let firm = |t: &[f32; 3]| { let (m, c) = (t[1].abs() / 0.3, (t[0] - t[1]).abs().max((t[2] - t[1]).abs()) / 0.07); 1.0 / (1.0 + m.powi(4)) / (1.0 + c.powi(4)) };
    // every place of a seam and of the rim: the field of the one side less that of the other (none at the rim) is to be `d`
    let mut rows: Vec<Row> = vec![];
    for f in 0..fw * fh {
        let Some(s) = parts[f] else { continue };
        let (x, y) = ((f % fw) as i64, (f / fw) as i64);
        let (gx, gy) = (x + ox, y + oy);
        for (dx, dy) in [(1, 0), (0, 1), (-1, 0), (0, -1)] {
            let (u, v) = (x + dx, y + dy);
            let (gu, gv) = (gx + dx, gy + dy);
            let b = if u >= 0 && v >= 0 && (u as usize) < fw && (v as usize) < fh { parts[v as usize * fw + u as usize] } else { None };
            let row = match b {
                Some(b) if b != s && dx + dy > 0 => {
                    // (what both lay at both, the one less the other)
                    let (Some((ah, bh)), Some((at, bt))) = (copy(gx, gy, s, Some(b)), copy(gu, gv, s, Some(b))) else { continue };
                    let d: [f32; 3] = [0, 1, 2].map(|c| 0.5 * (bh[c] - ah[c] + bt[c] - at[c]));
                    Row::new(&basis(f, s), Some(&basis(v as usize * fw + u as usize, b)), d)
                }
                None if inside(gu, gv) && !a.hole[cell_of(gu, gv)] => {
                    let Some((c, o)) = copy(gu, gv, s, None) else { continue };
                    Row::new(&basis(f, s), None, [0, 1, 2].map(|i| o[i] - c[i]))
                }
                _ => continue,
            };
            if let Some(mut r) = row {
                (r.w, r.d) = (firm(&r.d), [luma(r.d); 3]);
                if r.w > 1e-3 {
                    rows.push(r)
                }
            }
        }
    }
    if rows.is_empty() {
        return was.to_vec();
    }
    // neighbouring blocks of the same way
    let (bn, bm) = mix.blocks();
    let mut ties: Vec<(u32, u32)> = vec![];
    let mut ways: Vec<[i16; 2]> = cells.iter().flatten().copied().collect();
    ways.sort_unstable();
    ways.dedup();
    for q in 0..bm {
        for u in 0..bn {
            for s in &ways {
                let Some(e) = mix.entry(u, q, *s) else { continue };
                for (a, b) in [(1, 0), (0, 1)] {
                    if let Some(o) = mix.entry(u + a, q + b, *s) {
                        ties.push((e, o))
                    }
                }
            }
        }
    }
    let smooth = SMOOTH * (k * super::BLOCK) as f32 / 16.0;
    // how light is solved, and the colours stay as the cells had them: the picture is laid before it is developed, and there a little colour becomes much
    let light: Vec<[f32; 3]> = was.iter().map(|c| [luma(*c); 3]).collect();
    let solved = solve(n, &rows, &ties, smooth, KEEP, &light);
    was.iter().zip(solved.iter().zip(&light)).map(|(c, (x, l))| c.map(|v| (v + x[0] - l[0]).clamp(-super::LIGHT, super::LIGHT))).collect()
}
/// A place where the field is told: the ways of blocks it is made of and how much (those of the other side less), what it is to be, and how much that counts.
struct Row {
    e: [(u32, f32); 8],
    n: usize,
    d: [f32; 3],
    w: f32,
}
impl Row {
    fn new(one: &[Option<(u32, f32)>; 4], other: Option<&[Option<(u32, f32)>; 4]>, d: [f32; 3]) -> Option<Row> {
        let mut r = Row { e: [(0, 0.0); 8], n: 0, d, w: 1.0 };
        for (e, a) in one.iter().flatten() {
            r.e[r.n] = (*e, *a);
            r.n += 1
        }
        if r.n == 0 {
            return None;
        }
        if let Some(o) = other {
            let n = r.n;
            for (e, a) in o.iter().flatten() {
                r.e[r.n] = (*e, -*a);
                r.n += 1
            }
            if r.n == n {
                return None;
            }
        }
        Some(r)
    }
    fn of(&self, x: &[[f32; 3]]) -> [f32; 3] {
        let mut v = [0f32; 3];
        for (e, a) in &self.e[..self.n] {
            (0..3).for_each(|c| v[c] += x[*e as usize][c] * a)
        }
        v
    }
}
/// The least squares of the rows, of `smooth` times the steps between ties and of `keep` times what differs from `was`: conjugate gradients with the diagonal
/// (Hestenes, Stiefel, "Methods of conjugate gradients for solving linear systems", 1952).
fn solve(n: usize, rows: &[Row], ties: &[(u32, u32)], smooth: f32, keep: f32, was: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let apply = |x: &[[f32; 3]]| -> Vec<[f32; 3]> {
        let mut y: Vec<[f32; 3]> = x.iter().map(|v| v.map(|v| v * keep)).collect();
        for r in rows {
            let v = r.of(x);
            for (e, a) in &r.e[..r.n] {
                (0..3).for_each(|c| y[*e as usize][c] += r.w * a * v[c])
            }
        }
        for (i, j) in ties {
            let (i, j) = (*i as usize, *j as usize);
            for c in 0..3 {
                let d = smooth * (x[i][c] - x[j][c]);
                y[i][c] += d;
                y[j][c] -= d
            }
        }
        y
    };
    let mut b: Vec<[f32; 3]> = was.iter().map(|v| v.map(|v| v * keep)).collect();
    let mut diag = vec![keep; n];
    for r in rows {
        for (e, a) in &r.e[..r.n] {
            (0..3).for_each(|c| b[*e as usize][c] += r.w * a * r.d[c]);
            diag[*e as usize] += r.w * a * a
        }
    }
    for (i, j) in ties {
        diag[*i as usize] += smooth;
        diag[*j as usize] += smooth
    }
    let mut x = was.to_vec();
    let ax = apply(&x);
    let mut r: Vec<[f32; 3]> = (0..n).map(|i| [0, 1, 2].map(|c| b[i][c] - ax[i][c])).collect();
    let mut z: Vec<[f32; 3]> = (0..n).map(|i| r[i].map(|v| v / diag[i])).collect();
    let mut p = z.clone();
    let dot = |a: &[[f32; 3]], b: &[[f32; 3]]| -> [f64; 3] { let mut s = [0f64; 3]; a.iter().zip(b).for_each(|(a, b)| (0..3).for_each(|c| s[c] += (a[c] * b[c]) as f64)); s };
    let mut rz = dot(&r, &z);
    let first = dot(&r, &r);
    for _ in 0..400 {
        let ap = apply(&p);
        let pap = dot(&p, &ap);
        let alpha = [0, 1, 2].map(|c| if pap[c] > 0.0 { (rz[c] / pap[c]) as f32 } else { 0.0 });
        for i in 0..n {
            for c in 0..3 {
                x[i][c] += alpha[c] * p[i][c];
                r[i][c] -= alpha[c] * ap[i][c]
            }
        }
        let rr = dot(&r, &r);
        if (0..3).all(|c| rr[c] <= first[c] * 1e-10 + 1e-14) {
            break;
        }
        z = (0..n).map(|i| r[i].map(|v| v / diag[i])).collect();
        let rz2 = dot(&r, &z);
        let beta = [0, 1, 2].map(|c| if rz[c] > 0.0 { (rz2[c] / rz[c]) as f32 } else { 0.0 });
        for i in 0..n {
            for c in 0..3 {
                p[i][c] = z[i][c] + beta[c] * p[i][c]
            }
        }
        rz = rz2
    }
    x
}
