//! Transforms and intra prediction (8.3, 8.5). A plane is a slice of samples; a block lies at `at`, its lines are `s` samples apart.
use crate::tables::CHROMA_DC422;

/// Coefficients are bounded well beyond what a valid stream has, so that no sum of a transform overflows.
pub const LIMIT: i32 = 1 << 20;

#[inline(always)]
fn put(p: &mut u16, add: i32, max: i32) {
    *p = (*p as i32 + add).clamp(0, max) as u16
}
/// 8.5.12.2, by rows and by columns; (8-354).
pub fn add4(p: &mut [u16], at: usize, s: usize, c: &mut [i32; 16], max: i32) {
    for r in c.as_chunks_mut::<4>().0 {
        let (e0, e1, e2, e3) = (r[0] + r[2], r[0] - r[2], (r[1] >> 1) - r[3], r[1] + (r[3] >> 1));
        *r = [e0 + e3, e1 + e2, e1 - e2, e0 - e3];
    }
    for x in 0..4 {
        let (e0, e1, e2, e3) = (c[x] + c[8 + x], c[x] - c[8 + x], (c[4 + x] >> 1) - c[12 + x], c[4 + x] + (c[12 + x] >> 1));
        for (y, v) in [e0 + e3, e1 + e2, e1 - e2, e0 - e3].into_iter().enumerate() {
            put(&mut p[at + y * s + x], (v + 32) >> 6, max);
        }
    }
}
/// A block of which only the DC is there.
pub fn add_dc(p: &mut [u16], at: usize, s: usize, n: usize, dc: i32, max: i32) {
    let v = (dc + 32) >> 6;
    for y in 0..n {
        p[at + y * s..][..n].iter_mut().for_each(|p| put(p, v, max));
    }
}
/// (8-358) to (8-381), and (8-382) to (8-405).
#[inline(always)]
fn line8(d: [i32; 8]) -> [i32; 8] {
    let e = [
        d[0] + d[4],
        -d[3] + d[5] - d[7] - (d[7] >> 1),
        d[0] - d[4],
        d[1] + d[7] - d[3] - (d[3] >> 1),
        (d[2] >> 1) - d[6],
        -d[1] + d[7] + d[5] + (d[5] >> 1),
        d[2] + (d[6] >> 1),
        d[3] + d[5] + d[1] + (d[1] >> 1),
    ];
    let f = [e[0] + e[6], e[1] + (e[7] >> 2), e[2] + e[4], e[3] + (e[5] >> 2), e[2] - e[4], (e[3] >> 2) - e[5], e[0] - e[6], e[7] - (e[1] >> 2)];
    [f[0] + f[7], f[2] + f[5], f[4] + f[3], f[6] + f[1], f[6] - f[1], f[4] - f[3], f[2] - f[5], f[0] - f[7]]
}
/// 8.5.13.2; (8-406).
pub fn add8(p: &mut [u16], at: usize, s: usize, c: &mut [i32; 64], max: i32) {
    for r in c.as_chunks_mut::<8>().0 {
        *r = line8(*r);
    }
    for x in 0..8 {
        let g = line8(std::array::from_fn(|y| c[y * 8 + x]));
        for (y, v) in g.into_iter().enumerate() {
            put(&mut p[at + y * s + x], (v + 32) >> 6, max);
        }
    }
}
/// The sixteen DC of a macroblock, by the place of their block (8-320); `ls` is LevelScale(qp % 6, 0, 0).
pub fn dc16(c: &mut [i32; 16], ls: i32, qp: i32) {
    for r in c.as_chunks_mut::<4>().0 {
        let (a, b, e, f) = (r[0] + r[1], r[0] - r[1], r[2] + r[3], r[2] - r[3]);
        *r = [a + e, a - e, b - f, b + f];
    }
    for x in 0..4 {
        let (a, b, e, f) = (c[x] + c[4 + x], c[x] - c[4 + x], c[8 + x] + c[12 + x], c[8 + x] - c[12 + x]);
        for (y, v) in [a + e, a - e, b - f, b + f].into_iter().enumerate() {
            c[y * 4 + x] = scale_dc(v, ls, qp);
        }
    }
}
/// (8-321), (8-322); of chroma in 4:2:2 (8-328), (8-329) with qPDC. (The edition of 2024 prints qP in (8-328): its shift would be below zero there.)
fn scale_dc(v: i32, ls: i32, qp: i32) -> i32 {
    let (v, s) = (v as i64 * ls as i64, qp / 6);
    let v = if s >= 6 { v << (s - 6) } else { (v + (1 << (5 - s))) >> (6 - s) };
    v.clamp(-LIMIT as i64, LIMIT as i64) as i32
}
/// The four DC of chroma in 4:2:0, as they come: (8-304), (8-324), (8-326).
pub fn dc420(c: &[i32; 8], ls: i32, qp: i32) -> [i32; 8] {
    let f = [c[0] + c[1] + c[2] + c[3], c[0] - c[1] + c[2] - c[3], c[0] + c[1] - c[2] - c[3], c[0] - c[1] - c[2] + c[3]];
    let mut o = [0; 8];
    for (o, f) in o.iter_mut().zip(f) {
        *o = (((f as i64 * ls as i64) << (qp / 6)) >> 5).clamp(-LIMIT as i64, LIMIT as i64) as i32;
    }
    o
}
/// The eight DC of chroma in 4:2:2, as they come; two in a line are what comes of it. `qp` is that of the DC (3 above that of the rest): (8-305), (8-325).
pub fn dc422(levels: &[i32; 8], ls: i32, qp: i32) -> [i32; 8] {
    // one column of c
    let column = |j: usize| -> [i32; 4] {
        let c: [i32; 4] = std::array::from_fn(|i| levels[CHROMA_DC422[i][j] as usize]);
        [c[0] + c[1] + c[2] + c[3], c[0] + c[1] - c[2] - c[3], c[0] - c[1] - c[2] + c[3], c[0] - c[1] + c[2] - c[3]]
    };
    let (a, b) = (column(0), column(1));
    std::array::from_fn(|k| {
        let f = if k % 2 == 0 { a[k / 2] + b[k / 2] } else { a[k / 2] - b[k / 2] };
        scale_dc(f, ls, qp)
    })
}
/// What is there around a block that is predicted.
#[derive(Copy, Clone, Debug, Default)]
pub struct Around {
    pub left: bool,
    pub top: bool,
    pub corner: bool,
    /// Above, to the right.
    pub right: bool,
}
/// A mode that needs what is not there.
pub struct Missing;
type Done = Result<(), Missing>;
fn ask(there: bool) -> Done {
    if there { Ok(()) } else { Err(Missing) }
}
fn fill(p: &mut [u16], at: usize, s: usize, w: usize, h: usize, f: impl Fn(usize, usize) -> i32) {
    for y in 0..h {
        for (x, p) in p[at + y * s..][..w].iter_mut().enumerate() {
            *p = f(x, y) as u16;
        }
    }
}
/// The directions that blocks of 4 (8.3.1.2.4 to 8.3.1.2.9) and of 8 (8.3.2.2.5 to 8.3.2.2.10) have in common. `e` is the edge from the lowest sample on the left over the corner (at `n`) to the last one
/// above on the right.
fn directional(p: &mut [u16], at: usize, s: usize, n: usize, mode: u8, e: &[i32; 25]) {
    let z = n as i32;
    let v = |i: i32| e[(z + i) as usize];
    // above: t(x) = p[x, -1], l(y) = p[-1, y], both with -1 the corner
    let t = |x: i32| v(x + 1);
    let l = |y: i32| v(-(y + 1));
    let two = |a: i32, b: i32| (a + b + 1) >> 1;
    let three = |a: i32, b: i32, c: i32| (a + 2 * b + c + 2) >> 2;
    // along the edge, around its place i
    let round = |i: i32| three(v(i - 1), v(i), v(i + 1));
    let last = 2 * z - 1;
    fill(p, at, s, n, n, |x, y| {
        let (x, y) = (x as i32, y as i32);
        match mode {
            // down left
            3 => three(t(x + y), t((x + y + 1).min(last)), t((x + y + 2).min(last))),
            // down right
            4 => round(x - y),
            // vertical right: by zVR
            5 => match 2 * x - y {
                k if k >= 0 && k % 2 == 0 => two(t(x - (y >> 1) - 1), t(x - (y >> 1))),
                k if k >= 0 => three(t(x - (y >> 1) - 2), t(x - (y >> 1) - 1), t(x - (y >> 1))),
                -1 => three(l(0), l(-1), t(0)),
                _ => three(l(y - 2 * x - 1), l(y - 2 * x - 2), l(y - 2 * x - 3)),
            },
            // horizontal down: by zHD
            6 => match 2 * y - x {
                k if k >= 0 && k % 2 == 0 => two(l(y - (x >> 1) - 1), l(y - (x >> 1))),
                k if k >= 0 => three(l(y - (x >> 1) - 2), l(y - (x >> 1) - 1), l(y - (x >> 1))),
                -1 => three(l(0), l(-1), t(0)),
                _ => three(t(x - 2 * y - 1), t(x - 2 * y - 2), t(x - 2 * y - 3)),
            },
            // vertical left
            7 if y % 2 == 0 => two(t(x + (y >> 1)), t(x + (y >> 1) + 1)),
            7 => three(t(x + (y >> 1)), t(x + (y >> 1) + 1), t(x + (y >> 1) + 2)),
            // horizontal up
            _ => {
                let m = z - 1;
                // zHU
                match x + 2 * y {
                    k if k > 2 * m - 1 => l(m),
                    k if k == 2 * m - 1 => three(l(m - 1), l(m), l(m)),
                    k if k % 2 == 0 => two(l(y + (x >> 1)), l(y + (x >> 1) + 1)),
                    _ => three(l(y + (x >> 1)), l(y + (x >> 1) + 1), l(y + (x >> 1) + 2)),
                }
            }
        }
    });
}
/// Vertical, horizontal, DC; the others are directional.
fn block(p: &mut [u16], at: usize, s: usize, n: usize, mode: u8, e: &[i32; 25], a: Around, bits: u32) -> Done {
    let sum = |from: usize, to: usize| e[from..to].iter().sum::<i32>();
    let k = n.trailing_zeros();
    match mode {
        0 => {
            ask(a.top)?;
            fill(p, at, s, n, n, |x, _| e[n + 1 + x]);
        }
        1 => {
            ask(a.left)?;
            fill(p, at, s, n, n, |_, y| e[n - 1 - y]);
        }
        2 => {
            let v = match (a.left, a.top) {
                (true, true) => (sum(0, n) + sum(n + 1, 2 * n + 1) + n as i32) >> (k + 1),
                (true, false) => (sum(0, n) + n as i32 / 2) >> k,
                (false, true) => (sum(n + 1, 2 * n + 1) + n as i32 / 2) >> k,
                _ => 1 << (bits - 1),
            };
            fill(p, at, s, n, n, |_, _| v);
        }
        3 | 7 => {
            ask(a.top)?;
            directional(p, at, s, n, mode, e);
        }
        8 => {
            ask(a.left)?;
            directional(p, at, s, n, mode, e);
        }
        4..=6 => {
            ask(a.left && a.top && a.corner)?;
            directional(p, at, s, n, mode, e);
        }
        _ => return Err(Missing),
    }
    Ok(())
}
/// The edge of a block: the left from below, the corner, above and above on the right (there: else the last one above again).
fn edge(p: &[u16], at: usize, s: usize, n: usize, a: Around) -> [i32; 25] {
    let mut e = [0; 25];
    if a.left {
        for y in 0..n {
            e[n - 1 - y] = p[at + y * s - 1] as i32;
        }
    }
    if a.corner {
        e[n] = p[at - s - 1] as i32;
    }
    if a.top {
        let w = if a.right { 2 * n } else { n };
        for (e, p) in e[n + 1..].iter_mut().zip(&p[at - s..][..w]) {
            *e = *p as i32;
        }
        if !a.right {
            let last = e[2 * n];
            e[2 * n + 1..=3 * n].fill(last);
        }
    }
    e
}
/// 8.3.1.2.
pub fn four(p: &mut [u16], at: usize, s: usize, mode: u8, a: Around, bits: u32) -> Done {
    let e = edge(p, at, s, 4, a);
    block(p, at, s, 4, mode, &e, a, bits)
}
/// Blocks of 8 are predicted from an edge that was smoothed (8.3.2.2.1).
pub fn eight(p: &mut [u16], at: usize, s: usize, mode: u8, a: Around, bits: u32) -> Done {
    let e = edge(p, at, s, 8, a);
    let three = |a: i32, b: i32, c: i32| (a + 2 * b + c + 2) >> 2;
    let mut f = e;
    if a.top {
        f[9] = if a.corner { three(e[8], e[9], e[10]) } else { (3 * e[9] + e[10] + 2) >> 2 };
        for x in 10..24 {
            f[x] = three(e[x - 1], e[x], e[x + 1]);
        }
        f[24] = (e[23] + 3 * e[24] + 2) >> 2;
    }
    if a.left {
        f[7] = if a.corner { three(e[8], e[7], e[6]) } else { (3 * e[7] + e[6] + 2) >> 2 };
        for y in 1..7 {
            f[7 - y] = three(e[8 - y], e[7 - y], e[6 - y]);
        }
        f[0] = (e[1] + 3 * e[0] + 2) >> 2;
    }
    if a.corner {
        f[8] = match (a.left, a.top) {
            (true, true) => three(e[7], e[8], e[9]),
            (false, true) => (3 * e[8] + e[9] + 2) >> 2,
            (true, false) => (3 * e[8] + e[7] + 2) >> 2,
            _ => e[8],
        };
    }
    block(p, at, s, 8, mode, &f, a, bits)
}
/// 8.3.3.
pub fn sixteen(p: &mut [u16], at: usize, s: usize, mode: u8, a: Around, bits: u32) -> Done {
    let max = (1 << bits) - 1;
    let left = |p: &[u16], y: usize| p[at + y * s - 1] as i32;
    match mode {
        0 => {
            ask(a.top)?;
            let t: [u16; 16] = std::array::from_fn(|x| p[at - s + x]);
            fill(p, at, s, 16, 16, |x, _| t[x] as i32);
        }
        1 => {
            ask(a.left)?;
            let l: [i32; 16] = std::array::from_fn(|y| left(p, y));
            fill(p, at, s, 16, 16, |_, y| l[y]);
        }
        2 => {
            let t = if a.top { p[at - s..][..16].iter().map(|v| *v as i32).sum() } else { 0 };
            let l = if a.left { (0..16).map(|y| left(p, y)).sum() } else { 0 };
            let v = match (a.left, a.top) {
                (true, true) => (t + l + 16) >> 5,
                (false, false) => 1 << (bits - 1),
                _ => (t + l + 8) >> 4,
            };
            fill(p, at, s, 16, 16, |_, _| v);
        }
        3 => {
            ask(a.left && a.top && a.corner)?;
            let corner = p[at - s - 1] as i32;
            let t = |x: i32| if x < 0 { corner } else { p[at - s + x as usize] as i32 };
            let l = |y: i32| if y < 0 { corner } else { left(p, y as usize) };
            let h: i32 = (0..8).map(|i| (i + 1) * (t(8 + i) - t(6 - i))).sum();
            let v: i32 = (0..8).map(|i| (i + 1) * (l(8 + i) - l(6 - i))).sum();
            let (o, b, c) = (16 * (l(15) + t(15)), (5 * h + 32) >> 6, (5 * v + 32) >> 6);
            fill(p, at, s, 16, 16, |x, y| ((o + b * (x as i32 - 7) + c * (y as i32 - 7) + 16) >> 5).clamp(0, max));
        }
        _ => return Err(Missing),
    }
    Ok(())
}
/// A plane of chroma, 8 wide and 8 or 16 high (8.3.4). `groups`: which fours of lines have something on the left.
#[expect(clippy::too_many_arguments)]
pub fn chroma(p: &mut [u16], at: usize, s: usize, height: usize, mode: u8, a: Around, groups: &[bool; 4], bits: u32) -> Done {
    let max = (1 << bits) - 1;
    let left = |p: &[u16], y: usize| p[at + y * s - 1] as i32;
    match mode {
        0 => {
            for (bx, by) in (0..height / 4).flat_map(|y| [(0, y), (1, y)]) {
                let t = |p: &[u16]| p[at - s + bx * 4..][..4].iter().map(|v| *v as i32).sum::<i32>();
                let l = |p: &[u16]| (0..4).map(|y| left(p, by * 4 + y)).sum::<i32>();
                let above_first = bx > 0 && by == 0;
                let beside = groups[by];
                let both = beside && a.top && ((bx == 0 && by == 0) || (bx > 0 && by > 0));
                let v = if both {
                    (t(p) + l(p) + 4) >> 3
                } else {
                    match (beside, a.top) {
                        (_, true) if above_first || !beside => (t(p) + 2) >> 2,
                        (true, _) => (l(p) + 2) >> 2,
                        (false, true) => (t(p) + 2) >> 2,
                        _ => 1 << (bits - 1),
                    }
                };
                fill(p, at + by * 4 * s + bx * 4, s, 4, 4, |_, _| v);
            }
        }
        1 => {
            ask(a.left)?;
            let l: [i32; 16] = std::array::from_fn(|y| if y < height { left(p, y) } else { 0 });
            fill(p, at, s, 8, height, |_, y| l[y]);
        }
        2 => {
            ask(a.top)?;
            let t: [u16; 8] = std::array::from_fn(|x| p[at - s + x]);
            fill(p, at, s, 8, height, |x, _| t[x] as i32);
        }
        3 => {
            ask(a.left && a.top && a.corner)?;
            let corner = p[at - s - 1] as i32;
            let t = |x: i32| if x < 0 { corner } else { p[at - s + x as usize] as i32 };
            let l = |y: i32| if y < 0 { corner } else { left(p, y as usize) };
            let tall = if height == 16 { 4 } else { 0 };
            let h: i32 = (0..4).map(|i| (i + 1) * (t(4 + i) - t(2 - i))).sum();
            let v: i32 = (0..4 + tall).map(|i| (i + 1) * (l(4 + tall + i) - l(2 + tall - i))).sum();
            let o = 16 * (l(height as i32 - 1) + t(7));
            let (b, c) = ((34 * h + 32) >> 6, ((if tall > 0 { 5 } else { 34 }) * v + 32) >> 6);
            fill(p, at, s, 8, height, |x, y| ((o + b * (x as i32 - 3) + c * (y as i32 - 3 - tall) + 16) >> 5).clamp(0, max));
        }
        _ => return Err(Missing),
    }
    Ok(())
}
