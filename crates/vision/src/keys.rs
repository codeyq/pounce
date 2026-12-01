//! Dense per-frame results -> few editable keyframes with a guaranteed error.
use pn_base::{FrameRate, Time};
use pn_media::VideoSource;
use pn_model::{Clip, Interp, Keyframe};

/// Keys through some of the samples such that every sample is reproduced to within `tol` (per component) by the evaluation the renderer uses.
/// Segments are straight where that is enough and otherwise one cubic in time (a Bezier segment with handles at 1/3 and 2/3), so that a smooth
/// motion needs a handful of keys and stays editable. The components of one key share their timing, as everywhere in the model.
pub fn fit_keys<const N: usize>(t: &[Time], v: &[[f64; N]], tol: [f64; N]) -> Vec<Keyframe> {
    let n = t.len().min(v.len());
    let mut out = vec![];
    let mut i = 0;
    while i + 1 < n {
        // longest segment from i: grow geometrically, then narrow down
        let mut good = (i + 1, Some([1.0 / 3.0, 2.0 / 3.0]));
        let (mut step, mut bad) = (2, n);
        while i + step < n {
            match segment(&t[i..=i + step], &v[i..=i + step], tol) {
                Some(e) => good = (i + step, e),
                None => {
                    bad = i + step;
                    break;
                }
            }
            step *= 2;
        }
        if bad == n && good.0 < n - 1 {
            match segment(&t[i..], &v[i..], tol) {
                Some(e) => good = (n - 1, e),
                None => bad = n - 1,
            }
        }
        while bad > good.0 + 1 {
            let mid = (good.0 + bad) / 2;
            match segment(&t[i..=mid], &v[i..=mid], tol) {
                Some(e) => good = (mid, e),
                None => bad = mid,
            }
        }
        let mut k = linear(t[i], &v[i]);
        if let Some([y1, y2]) = good.1.filter(|y| (y[0] - 1.0 / 3.0).abs() > 1e-9 || (y[1] - 2.0 / 3.0).abs() > 1e-9) {
            k.interp = Interp::Bezier;
            k.ease = [1.0 / 3.0, y1 as f32, 2.0 / 3.0, y2 as f32];
        }
        out.push(k);
        i = good.0;
    }
    if n > 0 {
        out.push(linear(t[n - 1], &v[n - 1]));
    }
    out
}
/// Some(handles) when one segment reproduces all samples, straight if possible; Some(None) never occurs, the option mirrors `fit_keys`.
fn segment<const N: usize>(t: &[Time], v: &[[f64; N]], tol: [f64; N]) -> Option<Option<[f64; 2]>> {
    let m = t.len() - 1;
    let span = ((t[m] - t[0]).0 as f64).max(1.0);
    let d: [f64; N] = std::array::from_fn(|c| v[m][c] - v[0][c]);
    let fits = |y: [f64; 2]| {
        (1..m).all(|k| {
            let x = (t[k] - t[0]).0 as f64 / span;
            let e = 3.0 * (1.0 - x) * (1.0 - x) * x * y[0] + 3.0 * (1.0 - x) * x * x * y[1] + x * x * x;
            (0..N).all(|c| (v[0][c] + d[c] * e - v[k][c]).abs() <= tol[c])
        })
    };
    let straight = [1.0 / 3.0, 2.0 / 3.0];
    if fits(straight) {
        return Some(Some(straight));
    }
    // least squares for the two handles, every component weighted by its tolerance
    let energy: f64 = (0..N).map(|c| (d[c] / tol[c].max(1e-12)).powi(2)).sum();
    if energy < 1e-9 {
        return None;
    }
    let (mut a, mut b, mut c2, mut r1, mut r2) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for k in 1..m {
        let x = (t[k] - t[0]).0 as f64 / span;
        let (b1, b2, b3) = (3.0 * (1.0 - x) * (1.0 - x) * x, 3.0 * (1.0 - x) * x * x, x * x * x);
        let want: f64 = (0..N).map(|c| d[c] * (v[k][c] - v[0][c] - d[c] * b3) / tol[c].max(1e-12).powi(2)).sum();
        a += energy * b1 * b1;
        b += energy * b1 * b2;
        c2 += energy * b2 * b2;
        r1 += b1 * want;
        r2 += b2 * want;
    }
    // a single sample does not settle two handles: of all that go through it, the straightest
    let pull = 1e-6 * (a + c2);
    (a, c2) = (a + pull, c2 + pull);
    (r1, r2) = (r1 + pull * straight[0], r2 + pull * straight[1]);
    let det = a * c2 - b * b;
    if det <= 0.0 {
        return None;
    }
    let y = [(r1 * c2 - r2 * b) / det, (a * r2 - b * r1) / det];
    // the handles are stored as f32 and shown in the editor: absurd ones are refused
    (y.iter().all(|v| v.is_finite() && v.abs() < 50.0) && fits(y)).then_some(Some(y))
}
/// The samples a clip shows: (clip-local key time, source frame) for every frame of its timeline placement. Follows speed, reverse, freeze and
/// remapping, because it asks the clip instead of inverting its retiming.
pub fn clip_frames(clip: &Clip, rate: FrameRate, src: &dyn VideoSource) -> Vec<(Time, i64)> {
    let (a, b) = (rate.to_frame(clip.start), if clip.dur.0 > 0 { rate.to_frame(clip.end() - Time(1)) } else { rate.to_frame(clip.start) });
    (a..=b)
        .map(|f| {
            let t = rate.from_frame(f).max(clip.start);
            (clip.local_time(t), src.frame_at(clip.source_time(t)))
        })
        .collect()
}
pub(crate) fn linear(t: Time, v: &[f64]) -> Keyframe {
    let mut k = [0f32; 4];
    for (o, x) in k.iter_mut().zip(v) {
        *o = *x as f32;
    }
    Keyframe::vec(t, k)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn worst<const N: usize>(t: &[Time], v: &[[f64; N]], k: &[Keyframe]) -> f64 {
        t.iter()
            .zip(v)
            .map(|(t, v)| {
                let e = pn_model::eval_keys(k, *t, false);
                (0..N).map(|c| (e[c] as f64 - v[c]).abs()).fold(0.0, f64::max)
            })
            .fold(0.0, f64::max)
    }
    #[test]
    fn keys_respect_the_bound_and_are_few() {
        let t: Vec<Time> = (0..300).map(|i| FrameRate::new(24, 1).from_frame(i)).collect();
        let x = |i: usize| i as f64;
        let curve: Vec<[f64; 1]> = (0..300).map(|i| [(x(i) * 0.03).sin() * 100.0]).collect();
        for (tol, most) in [(0.1, 26), (0.5, 18), (2.0, 13)] {
            let k = fit_keys(&t, &curve, [tol]);
            assert!(worst(&t, &curve, &k) <= tol * 1.001, "{tol}: {}", worst(&t, &curve, &k));
            assert!(k.len() <= most, "{tol}: {} keys", k.len());
            assert_eq!((k[0].t, k.last().unwrap().t), (t[0], t[299]));
        }
        // a corner in the motion is kept, and the rest of it stays two straight segments
        let bend: Vec<[f64; 2]> = (0..300).map(|i| [x(i), if i < 150 { 0.0 } else { (x(i) - 150.0) * 0.5 }]).collect();
        let k = fit_keys(&t, &bend, [0.05; 2]);
        assert!(k.len() <= 4 && worst(&t, &bend, &k) <= 0.0501, "{}", k.len());
        // a straight line needs its ends only, noise within the bound does not create keys
        let line: Vec<[f64; 2]> = (0..300).map(|i| [x(i), -2.0 * x(i)]).collect();
        assert_eq!(fit_keys(&t, &line, [1e-3; 2]).len(), 2);
        let noisy: Vec<[f64; 1]> = (0..300).map(|i| [x(i) + 0.04 * ((x(i) * 12.9898).sin() * 43758.5453).fract()]).collect();
        assert_eq!(fit_keys(&t, &noisy, [0.1]).len(), 2);
        // an ease is not a polynomial of time, but near one: the search must not stop at the first bent stretch of two frames
        let ease = |i: usize| {
            let x = i as f64 / 299.0;
            [0.5 * x * x * x / (x * x * x + (1.0 - x).powi(3))]
        };
        let eased: Vec<[f64; 1]> = (0..300).map(ease).collect();
        let k = fit_keys(&t, &eased, [1e-4]);
        assert!(k.len() <= 14 && worst(&t, &eased, &k) <= 1.001e-4, "{}", k.len());
        // degenerate input
        assert!(fit_keys::<1>(&[], &[], [1.0]).is_empty());
        assert_eq!(fit_keys(&t[..1], &curve[..1], [1.0]).len(), 1);
        assert_eq!(fit_keys(&t, &vec![[7.0]; 300], [1e-6]).len(), 2);
    }
    #[test]
    fn retimed_clips_are_followed() {
        struct Src(pn_model::VideoStream);
        impl VideoSource for Src {
            fn info(&self) -> &pn_model::VideoStream {
                &self.0
            }
            fn frame_count(&self) -> i64 {
                1000
            }
            fn frame_at(&self, t: Time) -> i64 {
                FrameRate::new(30, 1).to_frame(t).clamp(0, 999)
            }
            fn frame_pts(&self, i: i64) -> Time {
                FrameRate::new(30, 1).from_frame(i)
            }
            fn try_get(&self, _: i64) -> Option<pn_media::FrameRef> {
                None
            }
            fn get(&self, _: i64) -> pn_base::Result<pn_media::FrameRef> {
                pn_base::bail!("none")
            }
            fn request(&self, _: i64, _: pn_media::Priority, _: Box<dyn FnOnce(pn_base::Result<pn_media::FrameRef>) + Send>) {}
            fn hint(&self, _: u64, _: i64, _: i32, _: u32, _: u32) {}
            fn is_hardware(&self) -> bool {
                false
            }
        }
        let (src, r) = (Src(Default::default()), FrameRate::new(30, 1));
        let base = Clip { start: r.from_frame(100), dur: r.from_frame(10), src_in: r.from_frame(50), ..Default::default() };
        let frames = |c: &Clip| clip_frames(c, r, &src).iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(frames(&base), (50..60).collect::<Vec<_>>());
        assert_eq!(clip_frames(&base, r, &src)[3].0, r.from_frame(3));
        assert_eq!(frames(&Clip { speed: 2.0, ..base.clone() }), (0..10).map(|i| 50 + 2 * i).collect::<Vec<_>>());
        assert_eq!(frames(&Clip { reverse: true, ..base.clone() }), (50..60).rev().collect::<Vec<_>>());
        assert_eq!(frames(&Clip { freeze: true, ..base.clone() }), vec![50; 10]);
        // trimming the head moves the key origin, not the content
        let trimmed =
            Clip { start: r.from_frame(104), dur: r.from_frame(6), src_in: r.from_frame(54), key_origin: r.from_frame(4), ..base };
        assert_eq!(clip_frames(&trimmed, r, &src)[0], (r.from_frame(4), 54));
    }
}
