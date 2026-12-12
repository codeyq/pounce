//! Of what the system takes for one thing, the one at a place. Things that stand together in front of the background (two flowers on one stem, a flower and
//! its leaves) come as one; where they meet they are narrower than the thing pressed on is thick. What lies beyond such a narrow place and is itself thick
//! and large is another thing, and goes; what is thin (a stem, a handle, a wheel) goes to whichever thing it is nearer to, within the mask.
use super::Mask;
use std::collections::VecDeque;

/// A narrow place is narrower than so much of how thick the thing is where it was pressed on.
const NARROW: f32 = 0.5;
/// Another thing is at least so large beside the one pressed on (a tail, a wheel on a fork, a head on a neck are smaller).
const LARGE: f32 = 0.5;
/// Thinner than so many pixels nothing is told apart.
const LEAST: f32 = 2.0;

/// How far every place of a mask is from its edge, in pixels (3-4 chamfer).
fn depth(on: &[bool], w: usize, h: usize) -> Vec<f32> {
    let mut d: Vec<f32> = on.iter().map(|o| if *o { f32::MAX } else { 0.0 }).collect();
    let at = |d: &[f32], x: i64, y: i64| if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 { 0.0 } else { d[y as usize * w + x as usize] };
    for y in 0..h as i64 {
        for x in 0..w as i64 {
            let i = y as usize * w + x as usize;
            if d[i] > 0.0 {
                d[i] = d[i].min(at(&d, x - 1, y) + 3.0).min(at(&d, x, y - 1) + 3.0).min(at(&d, x - 1, y - 1) + 4.0).min(at(&d, x + 1, y - 1) + 4.0)
            }
        }
    }
    for y in (0..h as i64).rev() {
        for x in (0..w as i64).rev() {
            let i = y as usize * w + x as usize;
            if d[i] > 0.0 {
                d[i] = d[i].min(at(&d, x + 1, y) + 3.0).min(at(&d, x, y + 1) + 3.0).min(at(&d, x + 1, y + 1) + 4.0).min(at(&d, x - 1, y + 1) + 4.0)
            }
        }
    }
    d.iter().map(|v| v / 3.0).collect()
}
/// Pieces that hang together: the number of each place's (0: none), and how large each is.
fn pieces(on: &[bool], w: usize, h: usize) -> (Vec<u32>, Vec<usize>) {
    let mut of = vec![0u32; w * h];
    let mut size = vec![0usize];
    for s in 0..w * h {
        if !on[s] || of[s] != 0 {
            continue;
        }
        let n = size.len() as u32;
        let mut q = VecDeque::from([s]);
        of[s] = n;
        let mut k = 0;
        while let Some(i) = q.pop_front() {
            k += 1;
            let (x, y) = (i % w, i / w);
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if nx < w && ny < h && on[ny * w + nx] && of[ny * w + nx] == 0 {
                    of[ny * w + nx] = n;
                    q.push_back(ny * w + nx)
                }
            }
        }
        size.push(k)
    }
    (of, size)
}
/// The thing at a place (0..1) of a mask: other things that hang on it by a narrow place are taken away. A place outside it leaves it as it is.
pub fn one_at(m: &Mask, p: [f32; 2]) -> Mask {
    let (w, h) = (m.w as usize, m.h as usize);
    let i = ((p[1] * h as f32) as usize).min(h.saturating_sub(1)) * w + ((p[0] * w as f32) as usize).min(w.saturating_sub(1));
    one(m, |on, d, of| if on[i] { Some((of[i], d[i])) } else { None })
}
/// The thing of a mask that is the one of `was` (a mask of the frame before, of the same size): the piece that has most of it.
pub fn one_like(m: &Mask, was: &Mask) -> Mask {
    if (m.w, m.h) != (was.w, was.h) {
        return m.clone();
    }
    one(m, |on, d, of| {
        // (how thick it was: the deepest of it that is still there)
        let thick = (0..on.len()).filter(|i| on[*i] && was.v[*i] > 127).map(|i| d[i]).fold(0.0, f32::max);
        let mut votes: std::collections::HashMap<u32, usize> = Default::default();
        (0..on.len()).filter(|i| of[*i] != 0 && was.v[*i] > 127).for_each(|i| *votes.entry(of[i]).or_default() += 1);
        votes.into_iter().max_by_key(|v| v.1).map(|v| (v.0, thick))
    })
}
/// `which`: of the places that are on, how deep they are and the piece of each at the depth that it is cut at, the piece that is meant and how thick it is.
fn one(m: &Mask, which: impl Fn(&[bool], &[f32], &[u32]) -> Option<(u32, f32)>) -> Mask {
    let (w, h) = (m.w as usize, m.h as usize);
    let on: Vec<bool> = m.v.iter().map(|v| *v > 127).collect();
    let d = depth(&on, w, h);
    // the piece is found where it is cut: first how thick the thing is
    let Some((_, thick)) = which(&on, &d, &vec![1; w * h]) else { return m.clone() };
    let r = NARROW * thick;
    if r < LEAST {
        return m.clone();
    }
    let core: Vec<bool> = d.iter().map(|v| *v > r).collect();
    let (of, size) = pieces(&core, w, h);
    if size.len() <= 2 {
        return m.clone();
    }
    let Some((own, _)) = which(&core, &d, &of) else { return m.clone() };
    if own == 0 {
        return m.clone();
    }
    let gone: Vec<bool> = (0..size.len()).map(|k| k != 0 && k as u32 != own && size[k] as f32 >= LARGE * size[own as usize] as f32).collect();
    if !gone.iter().any(|g| *g) {
        return m.clone();
    }
    // every place of the mask goes to the piece that is nearest within it
    let mut near = of.clone();
    let mut q: VecDeque<usize> = (0..w * h).filter(|i| near[*i] != 0).collect();
    while let Some(i) = q.pop_front() {
        let (x, y) = (i % w, i / w);
        for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
            if nx < w && ny < h && m.v[ny * w + nx] > 0 && near[ny * w + nx] == 0 {
                near[ny * w + nx] = near[i];
                q.push_back(ny * w + nx)
            }
        }
    }
    Mask { w: m.w, h: m.h, v: m.v.iter().zip(&near).map(|(v, n)| if gone[*n as usize] { 0 } else { *v }).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn drawn(w: u32, h: u32, f: impl Fn(f32, f32) -> bool) -> Mask {
        Mask { w, h, v: (0..w * h).map(|i| if f((i % w) as f32, (i / w) as f32) { 255 } else { 0 }).collect() }
    }
    /// Two discs on a thin stem: the one pressed on stays, the other goes, the stem is shared.
    #[test]
    fn two_on_a_stem_are_two() {
        let m = drawn(200, 100, |x, y| (x - 50.0).hypot(y - 50.0) < 30.0 || (x - 150.0).hypot(y - 50.0) < 28.0 || ((y - 50.0).abs() < 2.0 && x > 50.0 && x < 150.0));
        let o = one_at(&m, [0.25, 0.5]);
        assert!(o.at([0.25, 0.5]) > 0.9 && o.at([0.75, 0.5]) < 0.1 && o.at([0.4, 0.5]) > 0.9, "{} {}", o.at([0.75, 0.5]), o.at([0.4, 0.5]));
        let was = one_at(&m, [0.75, 0.5]);
        assert!(was.at([0.75, 0.5]) > 0.9 && was.at([0.25, 0.5]) < 0.1);
        assert_eq!(one_like(&m, &was).v, was.v);
    }
    /// A body with a head on a neck that is not narrow, a disc with a small bump, a ring: each stays whole.
    #[test]
    fn one_thing_stays_whole() {
        let body = drawn(200, 100, |x, y| ((x - 80.0) / 50.0).powi(2) + ((y - 60.0) / 30.0).powi(2) < 1.0 || (x - 150.0).hypot(y - 35.0) < 18.0 || ((y - 45.0).abs() < 12.0 && x > 110.0 && x < 150.0));
        assert_eq!(one_at(&body, [0.4, 0.6]).v, body.v);
        let bump = drawn(200, 100, |x, y| (x - 80.0).hypot(y - 50.0) < 35.0 || (x - 125.0).hypot(y - 50.0) < 8.0);
        assert_eq!(one_at(&bump, [0.4, 0.5]).v, bump.v);
        let ring = drawn(200, 100, |x, y| { let r = (x - 100.0).hypot(y - 50.0); r > 30.0 && r < 36.0 });
        assert_eq!(one_at(&ring, [100.0 / 200.0, 17.0 / 100.0]).v, ring.v);
    }
}
