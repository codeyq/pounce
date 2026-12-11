//! A dolly zoom: while the camera goes towards somebody or away from them the picture is made larger, so that they stay as they are and what is behind them seems to come or go.
use crate::reframe::{Interest, Kind, Sighting};

/// How large somebody is and where, frame by frame: the height of their face or body and its middle, 0..1 of the picture.
pub type Seen = (i64, f64, [f64; 2]);

/// The one who is seen the most: their face where it is seen nearly always, else all of them that is seen.
pub fn follow(seen: &[Sighting]) -> Vec<Seen> {
    let of = |s: &Sighting, k: Kind| s.interests.iter().filter(|i| i.kind == k).copied().collect::<Vec<Interest>>();
    let faces = seen.iter().filter(|s| !of(s, Kind::Face).is_empty()).count();
    let kind = if faces * 10 >= seen.len() * 7 { Kind::Face } else { Kind::Person };
    let area = |i: &Interest| i.bounds.w * i.bounds.h;
    let largest = seen.iter().enumerate().filter_map(|(n, s)| Some((n, of(s, kind).into_iter().max_by(|a, b| area(a).total_cmp(&area(b)))?)));
    let Some((at, first)) = largest.max_by(|a, b| area(&a.1).total_cmp(&area(&b.1))) else { return vec![] };
    let one = |s: &Sighting, i: &Interest| (s.frame, i.bounds.h as f64, [(i.bounds.x + i.bounds.w / 2.0) as f64, (i.bounds.y + i.bounds.h / 2.0) as f64]);
    // from there to both ends, always the one who is nearest to where they were
    let go = |list: &mut dyn Iterator<Item = &Sighting>| -> Vec<Seen> {
        let mut now = first;
        let mut out = vec![];
        for s in list {
            let far = |i: &Interest| {
                let d = (i.bounds.x + i.bounds.w / 2.0 - now.bounds.x - now.bounds.w / 2.0).hypot(i.bounds.y + i.bounds.h / 2.0 - now.bounds.y - now.bounds.h / 2.0);
                d + (i.bounds.h / now.bounds.h.max(1e-3)).ln().abs() * 0.3
            };
            if let Some(i) = of(s, kind).into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).filter(|i| far(i) < 0.3) {
                now = i;
                out.push(one(s, &i))
            }
        }
        out
    };
    let mut v = go(&mut seen[..at].iter().rev());
    v.reverse();
    v.push(one(&seen[at], &first));
    v.extend(go(&mut seen[at + 1..].iter()));
    v
}
/// A curve through what was seen: smooth, as a move of a camera is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Course {
    from: f64,
    half: f64,
    /// Of the logarithm of the size, and of the place: 1, t and t².
    size: [f64; 3],
    x: [f64; 3],
    y: [f64; 3],
}
fn parabola(t: &[f64], v: &[f64]) -> [f64; 3] {
    let mut w: Vec<f64> = vec![1.0; t.len()];
    let mut o = [0.0; 3];
    // (what is far off the first time counts for nothing the second time)
    for _ in 0..3 {
        let mut m = [[0f64; 4]; 3];
        for ((t, v), w) in t.iter().zip(v).zip(&w) {
            let p = [1.0, *t, t * t];
            for i in 0..3 {
                (0..3).for_each(|j| m[i][j] += w * p[i] * p[j]);
                m[i][3] += w * p[i] * v
            }
        }
        (0..3).for_each(|i| m[i][i] += 1e-9);
        for i in 0..3 {
            let k = (i..3).max_by(|a, b| m[*a][i].abs().total_cmp(&m[*b][i].abs())).unwrap_or(i);
            m.swap(i, k);
            for r in 0..3 {
                if r != i {
                    let f = m[r][i] / m[i][i];
                    (i..4).for_each(|c| m[r][c] -= f * m[i][c])
                }
            }
        }
        o = [0, 1, 2].map(|i| m[i][3] / m[i][i]);
        let off: Vec<f64> = t.iter().zip(v).map(|(t, v)| (o[0] + o[1] * t + o[2] * t * t - v).abs()).collect();
        let mut s = off.clone();
        s.sort_by(f64::total_cmp);
        let usual = s[s.len() / 2].max(1e-6);
        w = off.iter().map(|d| if *d > usual * 4.0 { 0.0 } else { 1.0 }).collect();
        if w.iter().sum::<f64>() < 4.0 {
            break;
        }
    }
    o
}
impl Course {
    /// None: too little was seen.
    pub fn of(seen: &[Seen]) -> Option<Course> {
        if seen.len() < 4 {
            return None;
        }
        let (a, b) = (seen[0].0 as f64, seen[seen.len() - 1].0 as f64);
        let half = ((b - a) / 2.0).max(1.0);
        let t: Vec<f64> = seen.iter().map(|s| (s.0 as f64 - a) / half - 1.0).collect();
        let on = |f: &dyn Fn(&Seen) -> f64| parabola(&t, &seen.iter().map(f).collect::<Vec<_>>());
        Some(Course { from: a, half, size: on(&|s| s.1.max(1e-3).ln()), x: on(&|s| s.2[0]), y: on(&|s| s.2[1]) })
    }
    /// Size and middle at a frame.
    pub fn at(&self, frame: i64) -> (f64, [f64; 2]) {
        // (no further than what was seen)
        let t = ((frame as f64 - self.from) / self.half - 1.0).clamp(-1.0, 1.0);
        let p = |c: &[f64; 3]| c[0] + c[1] * t + c[2] * t * t;
        (p(&self.size).exp(), [p(&self.x), p(&self.y)])
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Box2;
    #[test]
    fn somebody_is_followed_and_comes_nearer() {
        // a face that grows from 0.1 to 0.2 and moves, another one that stands, and one frame where nothing is seen
        let seen: Vec<Sighting> = (0..20).map(|i| {
            let k = i as f32 / 19.0;
            let h = 0.1 * 2f32.powf(k) * (1.0 + 0.02 * ((i * 7 % 5) as f32 - 2.0));
            let one = |x: f32, y: f32, h: f32| Interest { kind: Kind::Face, bounds: Box2::new(x - h / 2.0, y - h / 2.0, h, h), weight: 1.0 };
            Sighting { frame: i * 5, interests: if i == 9 { vec![] } else { vec![one(0.8, 0.5, 0.11), one(0.3 + 0.1 * k, 0.4, h)] } }
        }).collect();
        let v = follow(&seen);
        assert_eq!(v.len(), 19);
        let c = Course::of(&v).unwrap();
        for (f, h, x) in [(0, 0.1, 0.3), (47, 0.1 * 2f64.powf(47.0 / 95.0), 0.349), (95, 0.2, 0.4)] {
            let (a, p) = c.at(f);
            assert!((a / h - 1.0).abs() < 0.03 && (p[0] - x).abs() < 0.01, "{f}: {a} {p:?}");
        }
        assert!(Course::of(&v[..3]).is_none() && follow(&[]).is_empty());
    }
}
