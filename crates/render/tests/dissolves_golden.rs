//! Where a transition is, in frames of a timeline: the middle of every frame of it, the first one as far from the clip that leaves as the last one is
//! from the clip that comes, wherever the cut lies and whatever the length is. What lies on frames is where it always was.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

const W: u32 = 192;
const H: u32 = 108;
/// Where the two clips meet, frames.
const CUT: i64 = 60;
const CODE: f32 = 1.0 / 1023.0;
const PLACES: [(&str, f32); 3] = [("start", 0.0), ("center", 0.5), ("end", 1.0)];
fn rates() -> [FrameRate; 4] {
    [FrameRate::new(24, 1), FrameRate::new(25, 1), FrameRate::new(30000, 1001), FrameRate::new(60000, 1001)]
}
/// Two clips of 60 frames, of two cameras, with this on their cut.
struct Film {
    p: ProjectRef,
    s: SequenceRef,
}
impl Film {
    fn new(rate: FrameRate, output: &str, t: Option<Transition>) -> Film {
        let f = |n: i64| rate.from_frame(n);
        let mut p = Project::default();
        p.color.output = output.into();
        if output == "pq" {
            p.color.peak_nits = 1000.0;
        }
        let [a, mut b] = [("/a", "slog3-sgamut3cine"), ("/b", "rec709")].map(|(path, space)| {
            let v = VideoStream {
                width: W,
                height: H,
                coded_w: W,
                coded_h: H,
                par: 1.0,
                rate,
                frames: 900,
                duration: f(900),
                bit_depth: 10,
                chroma: 444,
                ..Default::default()
            };
            let info = MediaInfo { duration: f(900), color_space: space.into(), range_hint: -1, video: vec![v], ..Default::default() };
            let media = p.add_media(MediaItem { name: path.into(), path: path.into(), info, ..Default::default() });
            Clip { id: p.new_id(), media, dur: f(CUT), src_in: f(100), ..Default::default() }
        });
        (b.start, b.head) = (f(CUT), t);
        let t = Track { id: p.new_id(), clips: vec![Arc::new(a), Arc::new(b)], ..Default::default() };
        let s = p.add_sequence(Sequence { width: W, height: H, rate, video: vec![Arc::new(t)], ..Default::default() });
        let p = Arc::new(p);
        let s = p.seq(s).unwrap().clone();
        Film { p, s }
    }
    fn plan(&self, n: i64) -> Plan {
        Plan::build(&self.p, &self.s, self.s.rate.from_frame(n), &opts(W, H))
    }
    fn at(&self, n: i64) -> Pic {
        render_plan(&self.plan(n), &pictures)
    }
    /// The frames that are in the transition, with their progress.
    fn progress(&self) -> Vec<(i64, f32)> {
        (0..2 * CUT)
            .filter_map(|n| match self.plan(n).items.first() {
                Some(Item::Transition { progress, .. }) => Some((n, *progress)),
                _ => None,
            })
            .collect()
    }
}
fn pictures(n: &Need) -> Option<FrameRef> {
    Some(scene_frame(if n.path == "/a" { Scene::Portrait } else { Scene::Vista }, W as usize, H as usize))
}
fn dissolve(rate: FrameRate, n: i64, align: f32) -> Transition {
    Transition { kind: "cross_dissolve".into(), dur: rate.from_frame(n), align, ..Default::default() }
}
fn off(got: &Pic, want: impl Fn(usize) -> [f32; 3]) -> f32 {
    let mut worst = 0.0f32;
    for (i, c) in got.px.iter().enumerate() {
        let w = want(i);
        (0..3).for_each(|k| worst = worst.max((c[k] - w[k]).abs()));
    }
    worst
}
/// As many frames as it is long, each at its middle.
#[test]
fn every_frame_of_a_transition_is_at_its_middle() {
    let mut bad = vec![];
    for rate in rates() {
        for n in 1..=31i64 {
            for align in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                let film = Film::new(rate, "rec709", Some(dissolve(rate, n, align)));
                let got = film.progress();
                let d = got.iter().enumerate().map(|(k, x)| (x.1 as f64 - (k as f64 + 0.5) / n as f64).abs()).fold(0.0, f64::max);
                let run = got.windows(2).all(|w| w[1].0 == w[0].0 + 1);
                let turned = got.iter().zip(got.iter().rev()).all(|(x, y)| (x.1 as f64 + y.1 as f64 - 1.0).abs() < 1e-5);
                if got.len() as i64 != n || !run || d > 1e-5 || !turned {
                    bad.push(format!(
                        "{rate:?}, {n} frames at {align}: {} of them, off by {d:.4}, the last is at {:.4}",
                        got.len(),
                        got.last().map_or(0.0, |x| x.1)
                    ));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} of 620 cases:\n{}", bad.len(), bad.join("\n"));
}
/// A transition that begins on a frame has the progress it always had, to the bit.
#[test]
fn what_begins_on_a_frame_does_not_move() {
    let mut seen = 0;
    for rate in rates() {
        for n in 1..=31i64 {
            for align in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
                let t = dissolve(rate, n, align);
                let t0 = rate.from_frame(CUT) - t.dur.mul_f64(align as f64);
                if rate.snap_down(t0) != t0 {
                    continue;
                }
                seen += 1;
                let half = rate.frame_dur().0 as f64 * 0.5;
                for (k, p) in Film::new(rate, "rec709", Some(t.clone())).progress() {
                    let was = (((rate.from_frame(k) - t0).0 as f64 + half) / t.dur.0 as f64) as f32;
                    assert!(p.to_bits() == was.clamp(0.0, 1.0).to_bits(), "{rate:?}, {n} frames at {align}, frame {k}: {p}, was {was}");
                }
            }
        }
    }
    assert!(seen > 300, "{seen}");
}
/// At odd lengths the middle frame is exactly half of each clip; at even lengths the two middle frames lie on either side of it, as far one as the
/// other, and add up to the two clips. So does every other frame with its counterpart.
#[test]
fn the_middle_of_a_dissolve_is_half_of_each() {
    let (mut half, mut pair) = (0.0f32, 0.0f32);
    for rate in rates() {
        for output in ["rec709", "pq"] {
            let cut = Film::new(rate, output, None);
            let (a, b) = (cut.at(10), cut.at(100));
            assert!(psnr(&a, &b) < 30.0, "the two must differ for this test");
            for n in [1i64, 2, 3, 4, 5, 12, 13, 24, 25, 30, 31] {
                for (place, align) in PLACES {
                    let film = Film::new(rate, output, Some(dissolve(rate, n, align)));
                    let first = CUT - (n as f64 * align as f64 + 1e-4) as i64;
                    let what = || format!("{output}, {rate:?}, {n} frames, {place}");
                    assert!(film.at(first - 1).px == a.px && film.at(first + n).px == b.px, "{}: it is as long as it says", what());
                    if n % 2 == 1 {
                        let d = off(&film.at(first + n / 2), |i| std::array::from_fn(|c| (a.px[i][c] + b.px[i][c]) * 0.5));
                        half = half.max(d);
                        assert!(d < CODE, "{}: the middle is off by {} of 1023", what(), d / CODE);
                    }
                    for k in [(n - 1) / 2, (n - 1) / 4] {
                        let (x, y) = (film.at(first + k), film.at(first + n - 1 - k));
                        let d = off(&x, |i| std::array::from_fn(|c| a.px[i][c] + b.px[i][c] - y.px[i][c]));
                        pair = pair.max(d);
                        assert!(
                            d < CODE,
                            "{}: frames {k} and {} add up to {} of 1023 more or less than the clips",
                            what(),
                            n - 1 - k,
                            d / CODE
                        );
                    }
                    // the first and the last frame are a dissolve, not a clip
                    assert!(film.at(first).px != a.px && film.at(first + n - 1).px != b.px, "{}", what());
                }
            }
        }
    }
    println!(
        "cross dissolve: the middle frame is off by {:.2} of 1023 at most, two frames that belong together by {:.2}",
        half / CODE,
        pair / CODE
    );
}
