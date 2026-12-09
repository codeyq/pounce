//! What is built and as light as the sky behind it, a lighthouse or a steeple, is taken for a cloud by its colours. But a cloud goes over into the sky somewhere; what is built ends
//! at an edge all around, has another colour than the sky beside it, and straight sides.
use super::look::Small;
use crate::frames::Picture;
use rayon::prelude::*;

/// Parts of a place of the small picture, to a side.
const K: usize = 4;
/// How much changes at an edge at least, and how many times as much as mostly changes in the sky.
const EDGE: f32 = 0.035;
const NOISE: f32 = 3.5;
/// How large a piece is at least (parts) and at most (as a share of the photo); how much of what is around it has to be sky; how far its colour is from that.
const LEAST: usize = 80;
const MOST: f32 = 0.08;
const SKY: f32 = 0.2;
const OTHER: f32 = 0.06;
/// Parts around a piece that are its edge, and those that are looked at.
const RIM: u32 = 4;
const AROUND: u32 = 10;
const BESIDE: f32 = 8.0;
/// How many rows a straight side has at least, how far from the line it may be (parts), and how much of it has to be as near.
const ROWS: usize = 12;
const OFF: f32 = 1.5;
const NEAR: f32 = 0.8;
/// How many rows a side may be lost for, upwards and down to the ground.
const LOST: [i64; 2] = [16, 60];

/// The colours of a picture, so many places wide and high, each the mean of what is there.
fn colours(p: &Picture, w: usize, h: usize) -> Vec<[f32; 3]> {
    let (kx, ky) = (p.w as f32 / w as f32, p.h as f32 / h as f32);
    let v: Vec<[f32; 3]> = (0..w * h)
        .into_par_iter()
        .map(|i| {
            let span = |x: usize, k: f32, n: u32| { let a = ((x as f32 * k) as usize).min(n as usize - 1); (a, (((x + 1) as f32 * k) as usize).clamp(a + 1, (n as usize).max(a + 1))) };
            let ((x0, x1), (y0, y1)) = (span(i % w, kx, p.w), span(i / w, ky, p.h));
            let mut t = [0u32; 3];
            for y in y0..y1 { for x in x0..x1 { let q = (y * p.w as usize + x) * 4; (0..3).for_each(|k| t[k] += p.bgra[q + 2 - k] as u32) } }
            t.map(|v| v as f32 / (255 * (x1 - x0) * (y1 - y0)) as f32)
        })
        .collect();
    // (with those beside each)
    (0..w * h)
        .into_par_iter()
        .map(|i| {
            let (x, y) = (i % w, i / w);
            let (mut t, mut n) = ([0f32; 3], 0.0);
            for b in y.saturating_sub(1)..=(y + 1).min(h - 1) { for a in x.saturating_sub(1)..=(x + 1).min(w - 1) { let k = if a == x { 2.0 } else { 1.0 } * if b == y { 2.0 } else { 1.0 }; n += k; (0..3).for_each(|q| t[q] += v[b * w + a][q] * k) } }
            t.map(|v| v / n)
        })
        .collect()
}
fn apart(a: &[f32; 3], b: &[f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}
/// The two straight sides of a piece, that go up: where they are in every row y, as [a, b] of a y + b.
fn straight(v: &[usize], w: usize) -> Option<[[f32; 2]; 2]> {
    let mut ends: std::collections::BTreeMap<usize, (usize, usize)> = Default::default();
    v.iter().for_each(|i| { let (x, e) = (i % w, ends.entry(i / w).or_insert((usize::MAX, 0))); *e = (e.0.min(x), e.1.max(x)) });
    let side = |f: &dyn Fn(&(usize, usize)) -> usize| -> Option<[f32; 2]> {
        let mut at: Vec<(f32, f32)> = ends.iter().map(|(y, e)| (*y as f32, f(e) as f32)).collect();
        let many = at.len();
        let (mut a, mut b) = (0.0, 0.0);
        // (what is far from the line is left out when it is laid again)
        for turn in 0..4 {
            let n = at.len() as f32;
            let m = at.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
            let v = at.iter().fold((0.0, 0.0), |s, p| (s.0 + (p.0 - m.0).powi(2), s.1 + (p.0 - m.0) * (p.1 - m.1)));
            (a, b) = (v.1 / v.0.max(1e-3), m.1 - v.1 / v.0.max(1e-3) * m.0);
            if turn < 3 {
                let mut off: Vec<f32> = at.iter().map(|p| (p.1 - a * p.0 - b).abs()).collect();
                let k = off.len() * 4 / 5;
                let most = off.select_nth_unstable_by(k.min(n as usize - 1), f32::total_cmp).1.max(OFF);
                at.retain(|p| (p.1 - a * p.0 - b).abs() <= most)
            }
        }
        let near = ends.iter().filter(|(y, e)| (f(e) as f32 - a * **y as f32 - b).abs() <= OFF).count();
        (a.abs() < 0.6 && near as f32 >= NEAR * many as f32).then_some([a, b])
    };
    if ends.len() < ROWS { return None }
    Some([side(&|e| e.0)?, side(&|e| e.1)?])
}
/// The pieces of the sky (places of the small picture) that are something built. `sure`: how surely each place is sky.
pub fn find(p: &Picture, s: &Small, sure: &[f32]) -> Vec<Vec<usize>> {
    let (w, h) = (s.w * K, s.h * K);
    let c = colours(p, w, h);
    let sky = |i: usize| sure[i / w / K * s.w + i % w / K] > 0.5;
    let light = |c: &[f32; 3]| c.iter().fold(0.0, |a: f32, b| a.max(*b));
    // (a step in the dark is a smaller number)
    let step = |a: usize, b: usize| apart(&c[a], &c[b]) / (0.15 + 0.85 * light(&c[a]).max(light(&c[b])));
    let edge: Vec<f32> = (0..w * h).into_par_iter().map(|i| { let (x, y) = (i % w, i / w); step(i - (x > 0) as usize, i + (x + 1 < w) as usize).max(step(i - w * (y > 0) as usize, i + w * (y + 1 < h) as usize)) }).collect();
    let mut all: Vec<f32> = (0..w * h).filter(|i| sky(*i)).map(|i| edge[i]).collect();
    if all.len() < 1000 {
        return vec![];
    }
    let mid = all.len() / 2;
    let most = (NOISE * *all.select_nth_unstable_by(mid, f32::total_cmp).1).max(EDGE);
    // (with what is beside it: a narrow way is none)
    let edge: Vec<f32> = (0..w * h).into_par_iter().map(|i| { let (x, y) = (i % w, i / w); let mut m = 0f32; for b in y.saturating_sub(1)..=(y + 1).min(h - 1) { for a in x.saturating_sub(1)..=(x + 1).min(w - 1) { m = m.max(edge[b * w + a]) } } m }).collect();
    // what hangs together without an edge
    let mut of = vec![u32::MAX; w * h];
    let mut parts: Vec<Vec<usize>> = vec![];
    for i in 0..w * h {
        if of[i] != u32::MAX || !sky(i) || edge[i] >= most {
            continue;
        }
        let n = parts.len() as u32;
        let mut v = vec![i];
        of[i] = n;
        let mut at = 0;
        while at < v.len() {
            super::photo::beside(v[at], w, h, |j| if of[j] == u32::MAX && sky(j) && edge[j] < most { of[j] = n; v.push(j) });
            at += 1
        }
        parts.push(v)
    }
    let large = all.len() / 50;
    let mut order: Vec<usize> = (0..parts.len()).filter(|n| parts[*n].len() >= LEAST && (parts[*n].len() as f32) < MOST * (w * h) as f32).collect();
    order.sort_by_key(|n| std::cmp::Reverse(parts[*n].len()));
    let mut out = vec![];
    for n in order.into_iter().take(40) {
        let v = &parts[n];
        // outwards from its edge, each place with the one it came from
        let mut seen: std::collections::HashMap<usize, (u32, usize)> = Default::default();
        let mut todo: std::collections::VecDeque<usize> = Default::default();
        for i in v {
            super::photo::beside(*i, w, h, |j| if of[j] != n as u32 && !seen.contains_key(&j) { seen.insert(j, (1, *i)); todo.push_back(j) })
        }
        while let Some(i) = todo.pop_front() {
            let (d, from) = seen[&i];
            if d < AROUND {
                super::photo::beside(i, w, h, |j| if of[j] != n as u32 && !seen.contains_key(&j) { seen.insert(j, (d + 1, from)); todo.push_back(j) })
            }
        }
        let is_sky = |i: usize| of[i] != u32::MAX && of[i] != n as u32 && parts[of[i] as usize].len() > large;
        let (mut all, mut some, mut far) = (0.0, 0.0, 0.0);
        for (i, (d, from)) in &seen {
            if *d > RIM {
                all += 1.0;
                if is_sky(*i) { some += 1.0; far += apart(&c[*i], &c[*from]) }
            }
        }
        // (what the photo cuts off at a side may be anything: the rim of a scan)
        let x = v.iter().fold([w, h, 0, 0], |b, i| [b[0].min(i % w), b[1].min(i / w), b[2].max(i % w + 1), b[3].max(i / w + 1)]);
        let Some(sides) = straight(v, w).filter(|_| x[0] > 1 && x[1] > 1 && x[2] + 1 < w && some >= SKY * all && far >= OTHER * some) else { continue };
        // (the lit side of a tower ends at the other one: both of its sides have to be in the sky)
        let beside = |k: usize, by: f32| (x[1]..x[3]).filter(|y| { let q = sides[k][0] * *y as f32 + sides[k][1] + by; q >= 0.0 && q < w as f32 && is_sky(y * w + q as usize) }).count() as f32 / (x[3] - x[1]) as f32;
        if beside(0, -BESIDE) < SKY || beside(1, BESIDE) < SKY {
            continue;
        }
        let mut many = std::collections::HashMap::<usize, usize>::new();
        for i in v.iter().copied().chain(seen.iter().filter(|(i, (d, _))| *d <= RIM && !is_sky(**i)).map(|x| *x.0)) { *many.entry(i / w / K * s.w + i % w / K).or_default() += 1 }
        // above and below it goes on between its sides, as long as they are seen: other pieces of it may be as light as the cloud beside them
        for (from, way, most) in [(x[1] as i64 - 1, -1i64, LOST[0]), (x[3] as i64, 1, LOST[1])] {
            let (mut y, mut lost, mut last) = (from, 0, from);
            let at = |k: usize, y: i64| sides[k][0] * y as f32 + sides[k][1];
            while y >= 0 && y < h as i64 && lost <= most && at(1, y) - at(0, y) > 4.0 {
                let [l, r] = [0, 1].map(|k| { let q = at(k, y) as i64; let [a, b] = [q - 4, q + 4].map(|q| y as usize * w + q.clamp(0, w as i64 - 1) as usize); apart(&c[a], &c[b]) });
                // (both, or one by far: clouds have edges too)
                let seen = l.min(r) > OTHER || l.max(r) > 3.0 * OTHER;
                if seen { (lost, last) = (0, y) } else { lost += 1 }
                y += way
            }
            let (lo, hi) = if way < 0 { (last, from) } else { (from, last) };
            for y in lo.max(0)..=hi.min(h as i64 - 1) {
                for q in (at(0, y).floor() as i64).max(0)..=(at(1, y).ceil() as i64).min(w as i64 - 1) { *many.entry(y as usize / K * s.w + q as usize / K).or_default() += 1 }
            }
        }
        out.push(many.into_iter().filter(|x| x.1 * 2 >= K * K).map(|x| x.0).collect())
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::look::small;
    const W: u32 = 1200;
    const H: u32 = 800;
    fn view(f: impl Fn(f32, f32) -> [f32; 3]) -> (Picture, Vec<f32>) {
        let rgb: Vec<u8> = (0..W * H).flat_map(|i| f((i % W) as f32 + 0.5, (i / W) as f32 + 0.5).map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)).collect();
        let p = Picture::from_rgb(W, H, &rgb);
        let s = small(&p);
        // (all that is light above the ground was taken for sky)
        let sure = (0..s.w * s.h).map(|i| (s.c[i].iter().sum::<f32>() > 1.2 && i / s.w < s.h * 3 / 4) as u8 as f32).collect();
        (p, sure)
    }
    fn sky(y: f32) -> [f32; 3] {
        let k = y / H as f32;
        [0.40 + 0.3 * k, 0.62 + 0.2 * k, 0.90]
    }
    /// A white tower with dark bands is none of the sky, from the band that is found down to the ground and up to its top; nothing beside it and above it is taken out.
    #[test]
    fn a_white_tower_is_none_of_it() {
        let half = |y: f32| 40.0 + (y - 120.0) * 0.06;
        let tower = |x: f32, y: f32| y > 120.0 && (x - 640.0).abs() < half(y);
        let (p, sure) = view(|x, y| if y > 600.0 { [0.1, 0.2, 0.08] } else if tower(x, y) { if (y / 80.0) as i32 % 2 == 0 { [0.06; 3] } else { [0.96, 0.96, 0.95] } } else if x > 700.0 && (y - 340.0).abs() < 60.0 { let k = (1.0 - ((x - 760.0) / 90.0).powi(2) - ((y - 340.0) / 60.0).powi(2)).clamp(0.0, 1.0); let s = sky(y); [0, 1, 2].map(|q| s[q] + (0.95 - s[q]) * k) } else { sky(y) });
        let s = small(&p);
        let mut out = vec![false; s.w * s.h];
        find(&p, &s, &sure).into_iter().flatten().for_each(|i| out[i] = true);
        let (mut missed, mut wrong, mut all) = (0, 0, 0);
        for i in 0..s.w * s.h {
            let k = W as f32 / s.w as f32;
            let (x, y) = (((i % s.w) as f32 + 0.5) * k, ((i / s.w) as f32 + 0.5) * k);
            let far = (x - 640.0).abs() - half(y);
            if sure[i] > 0.5 && tower(x, y) && far < -k { all += 1; missed += !out[i] as usize }
            if sure[i] > 0.5 && out[i] && (far > k * 1.5 || y < 120.0 - k * 4.0) { wrong += 1 }
        }
        assert!(all > 100 && missed * 10 < all, "{missed} of {all} places of the tower are sky");
        assert!(wrong == 0, "{wrong} places of the sky are not")
    }
    /// Of a tower that is lit from one side both halves go, or none of them does: here the one has the colour of the sky.
    #[test]
    fn a_tower_is_not_cut_in_half() {
        let (p, sure) = view(|x, y| if y > 600.0 { [0.1, 0.2, 0.08] } else if y > 250.0 && (x - 640.0).abs() < 40.0 { if x < 640.0 { [0.97, 0.93, 0.85] } else if x > 674.0 || y < 257.0 { [0.5, 0.5, 0.5] } else { sky(y) } } else { sky(y) });
        let s = small(&p);
        let mut out = vec![false; s.w * s.h];
        find(&p, &s, &sure).into_iter().flatten().for_each(|i| out[i] = true);
        let k = W as f32 / s.w as f32;
        let of = |from: f32, to: f32| { let all: Vec<usize> = (0..s.w * s.h).filter(|i| { let (x, y) = (((i % s.w) as f32 + 0.5) * k, ((i / s.w) as f32 + 0.5) * k); (from..to).contains(&x) && (300.0..560.0).contains(&y) }).collect(); all.iter().filter(|i| out[**i]).count() as f32 / all.len() as f32 };
        let (left, right) = (of(606.0, 634.0), of(646.0, 670.0));
        assert!((left - right).abs() < 0.1, "{left} of the one half and {right} of the other")
    }
    /// White clouds stay, also those with an edge, and so does what a branch shuts in.
    #[test]
    fn clouds_and_gaps_are_sky() {
        let cloud = |x: f32, y: f32| [(300.0, 200.0, 120.0), (420.0, 230.0, 90.0), (200.0, 240.0, 80.0)].iter().map(|c| (1.0 - ((x - c.0).hypot(y - c.1) - c.2) / 14.0).clamp(0.0, 1.0)).fold(0.0, f32::max);
        let branch = |x: f32, y: f32| ((x - 800.0).hypot(y - 250.0) - 110.0).abs() < 9.0 || (y - 250.0 - (x - 800.0) * 0.3).abs() < 8.0 && x > 700.0;
        let (p, sure) = view(|x, y| if y > 600.0 || branch(x, y) { [0.1, 0.12, 0.08] } else { let (k, s) = (cloud(x, y), sky(y)); [0, 1, 2].map(|q| s[q] + (0.97 - s[q]) * k) });
        assert!(find(&p, &small(&p), &sure).is_empty())
    }
}
