//! Stabilised clips: the picture is sampled exactly where the analysis says, in every way a layer can be drawn.
mod common;
use common::*;
use pn_base::*;
use pn_color::Mat3;
use pn_model::*;
use pn_render::*;
use pn_vision::camera::{CameraPath, Model, Motion};
use pn_vision::stabilize::{self, Settings, Stabilization};
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 640;
const H: u32 = 360;
const MEDIA: u64 = 0x1234_5678_9abc_def0;
const N: i64 = 120;

/// A hand-held camera.
fn shaken(model: Model, readout: f64) -> Stabilization {
    let motion = (0..N)
        .map(|i| {
            let t = i as f64;
            let (x, y, r) = (0.030 * (t * 1.9).sin(), 0.022 * (t * 2.3 + 1.0).sin(), 0.010 * (t * 1.3).cos());
            let mut m = Mat3([r.cos(), -r.sin(), x, r.sin(), r.cos(), y, 0.0, 0.0, 1.0]);
            if model == Model::Perspective {
                (m.0[6], m.0[7]) = (0.004 * (t * 1.1).sin(), 0.003 * (t * 1.7).cos())
            }
            Motion { m: if i == 0 { Mat3::ID } else { m }, confidence: 1.0, cut: false, sigma: 0.0, depth: None }
        })
        .collect();
    let path = CameraPath { first: 0, aspect: W as f64 / H as f64, model, readout, motion };
    Stabilization::new(MEDIA, 0, FrameRate::new(24, 1), path, Settings { model, ..Default::default() }).unwrap()
}
/// Keeps an analysis where a clip with the returned settings looks for it.
fn file(name: &str, s: &Stabilization) -> Stabilize {
    set_cache_dir(Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vision/steady")));
    let x =
        Stabilize { first: hash64(name.as_bytes(), std::process::id() as u64) as i64 & 0xffff_ffff, last: i64::MAX, ..Default::default() };
    let m = if s.settings().model == Model::Perspective { StabModel::Perspective } else { StabModel::Similarity };
    let x = Stabilize { model: m, measured: m, ..x };
    std::fs::create_dir_all(place(&x).parent().unwrap()).unwrap();
    s.save(&place(&x)).unwrap();
    x
}
fn place(x: &Stabilize) -> PathBuf {
    stabilize::file(MEDIA, 0, x)
}
/// Red tells the place along x, green along y.
fn map() -> Pic {
    Pic::from_fn(W as usize, H as usize, |x, y, _, _| [x * H as f32 / W as f32, y, 0.5, 1.0])
}
struct Shot {
    setup: Setup,
    o: RenderOpts,
}
impl Shot {
    fn new(set: Option<&Stabilize>) -> Shot {
        let mut setup = Setup::new(W, H);
        setup.clip.stabilization = set.cloned().map(Box::new);
        let m = setup.clip.media;
        Arc::make_mut(setup.p.media.get_mut(&m).unwrap()).info.fingerprint = MEDIA;
        Shot { setup, o: RenderOpts { transparent: true, ..opts(W, H) } }
    }
    fn with(mut self, values: serde_json::Value) -> Shot {
        for (k, x) in values.as_object().unwrap() {
            self.setup.clip.video.set_json(schemas::clip_video(), k, x, None).unwrap()
        }
        self
    }
    fn at(self, t: Time) -> (Pic, RenderInfo) {
        let (p, q) = self.setup.build();
        let pic = map();
        let rate = q.rate;
        let f = move |n: &Need| Some(frame_idx(&pic, rate.to_frame(n.about())));
        render_info(&Plan::build(&p, &q, t, &self.o), &f)
    }
}
/// Largest distance between where the picture was sampled and where it should have been, pixels.
fn error(p: &Pic, want: impl Fn([f64; 2]) -> [f64; 2]) -> f64 {
    let mut worst = 0.0f64;
    // means of small blocks: the code values are coarser than the tolerance
    for by in (0..H as usize - 8).step_by(8) {
        for bx in (0..W as usize - 8).step_by(8) {
            let (mut got, mut truth) = ([0.0; 2], [0.0; 2]);
            for (i, j) in (0..64).map(|k| (bx + k % 8, by + k / 8)) {
                let v = p.at(i, j);
                let w = want([(i as f64 + 0.5) / W as f64, (j as f64 + 0.5) / H as f64]);
                for c in 0..2 {
                    got[c] += v[c] as f64 / 64.0;
                    truth[c] += w[c] / 64.0
                }
            }
            worst = worst.max(((got[0] - truth[0]) * W as f64).hypot((got[1] - truth[1]) * H as f64));
        }
    }
    worst
}
fn apply(m: &Mat3, p: [f64; 2]) -> [f64; 2] {
    let v = m.apply([p[0], p[1], 1.0]);
    [v[0] / v[2], v[1] / v[2]]
}
/// `m`: 257 rows.
fn rows(m: &[Mat3], p: [f64; 2]) -> [f64; 2] {
    let mut q = apply(&m[128], p);
    for _ in 0..4 {
        q = apply(&m[(q[1].clamp(0.0, 1.0) * 256.0).round() as usize], p)
    }
    q
}

#[test]
fn every_frame_is_sampled_through_its_own_matrix() {
    for (name, model) in [("similarity", Model::Similarity), ("perspective", Model::Perspective)] {
        let s = shaken(model, 0.0);
        let path = file(name, &s);
        for i in [0, 1, 17, 63, 119] {
            let (p, info) = Shot::new(Some(&path)).at(FrameRate::new(24, 1).from_frame(i));
            assert!(info.warnings.is_empty(), "{:?}", info.warnings);
            let m = s.transform(i, 1.0, 0.0);
            let e = error(&p, |u| apply(&m, u));
            assert!(e < 0.35, "{name} {i}: {e}");
            // automatic zoom: no border anywhere
            assert!(p.px.iter().all(|c| c[3] > 0.999), "{name} {i}: the border shows");
        }
        let _ = std::fs::remove_file(place(&path));
    }
}
#[test]
fn strength_zoom_and_crop_work_on_the_stabilised_picture() {
    let s = shaken(Model::Similarity, 0.0);
    let path = file("values", &s);
    // the frame that is moved most
    let off = |i: &i64| (apply(&s.transform(*i, 1.0, 1.0), [0.5, 0.5])[0] - 0.5).abs();
    let n = (0..N).max_by(|a, b| off(a).total_cmp(&off(b))).unwrap();
    let t = FrameRate::new(24, 1).from_frame(n);
    let shot = |v: serde_json::Value| Shot::new(Some(&path)).with(v).at(t).0;
    // nothing at strength 0
    assert!(shot(serde_json::json!({"stab_strength": 0.0})).px == Shot::new(None).at(t).0.px);
    let half = shot(serde_json::json!({"stab_strength": 50.0}));
    let m = s.transform(n, 0.5, 0.0);
    assert!(error(&half, |u| apply(&m, u)) < 0.35);
    // an explicit zoom shows what is there and nothing else
    let open = shot(serde_json::json!({"stab_zoom": 1.0}));
    let m = s.transform(n, 1.0, 1.0);
    let (mut inside, mut outside) = (0, 0);
    for y in 0..H as usize {
        for x in 0..W as usize {
            let q = apply(&m, [(x as f64 + 0.5) / W as f64, (y as f64 + 0.5) / H as f64]);
            let px = (q[0].min(1.0 - q[0]) * W as f64).min(q[1].min(1.0 - q[1]) * H as f64);
            let a = open.at(x, y)[3];
            if px > 1.0 {
                assert!(a > 0.99, "{x} {y}: {a}");
                inside += 1
            } else if px < -1.0 {
                assert!(a < 0.01, "{x} {y}: {a}");
                outside += 1
            }
        }
    }
    assert!(inside > 100_000 && outside > 100, "{inside} {outside}");
    // the crop stands still: 64 px of the left side of the stabilised picture
    for i in [10, 31] {
        let p = Shot::new(Some(&path)).with(serde_json::json!({"crop": [64, 0, 0, 0]})).at(FrameRate::new(24, 1).from_frame(i)).0;
        assert!((0..H as usize).all(|y| p.at(62, y)[3] < 0.01 && p.at(66, y)[3] > 0.99), "{i}");
    }
    let _ = std::fs::remove_file(place(&path));
}
#[test]
fn rolling_shutter_is_straightened_row_by_row() {
    let s = shaken(Model::Similarity, 0.7);
    assert!(s.rolling_shutter());
    let path = file("rolling", &s);
    let (mut worst, mut plain) = (0.0f64, 0.0f64);
    for i in [12, 40, 77] {
        let p = Shot::new(Some(&path)).at(FrameRate::new(24, 1).from_frame(i)).0;
        let (m, middle) = (s.rows(i, 1.0, 0.0, 257), s.transform(i, 1.0, 0.0));
        worst = worst.max(error(&p, |u| rows(&m, u)));
        plain = plain.max(error(&p, |u| apply(&middle, u)));
        assert!(p.px.iter().all(|c| c[3] > 0.99));
    }
    assert!(worst < 0.4 && plain > 3.0 * worst, "{worst} px, without rows {plain} px");
    let _ = std::fs::remove_file(place(&path));
}
#[test]
fn blended_frames_keep_their_own_matrices() {
    let s = shaken(Model::Similarity, 0.0);
    let path = file("blend", &s);
    let mut shot = Shot::new(Some(&path));
    (shot.setup.clip.speed, shot.setup.clip.retime) = (0.5, RetimeMode::Blend);
    let p = shot.at(FrameRate::new(24, 1).from_frame(41)).0;
    let (a, b) = (s.transform(20, 1.0, 0.0), s.transform(21, 1.0, 0.0));
    let mean = |u| {
        let (x, y) = (apply(&a, u), apply(&b, u));
        [(x[0] + y[0]) * 0.5, (x[1] + y[1]) * 0.5]
    };
    // two ramps mixed in light are not exactly the mean ramp; each frame through the other's matrix would be far off
    let (e, one, other) = (error(&p, mean), error(&p, |u| apply(&a, u)), error(&p, |u| apply(&b, u)));
    assert!(one > 5.0 && other > 5.0, "the frames must differ for this test: {one} {other}");
    assert!(e < 0.2 * one.min(other), "{e} {one} {other}");
    let _ = std::fs::remove_file(place(&path));
}
#[test]
fn graphs_with_several_passes_see_the_same_picture() {
    let s = shaken(Model::Similarity, 0.3);
    let path = file("staged", &s);
    let t = FrameRate::new(24, 1).from_frame(25);
    let graded = |id: &str, v: f32| {
        let mut shot = Shot::new(Some(&path));
        let mut n = Node { id: 1, ..Default::default() };
        n.params.set_f(schemas::node(), id, v).unwrap();
        shot.setup.clip.grade = Some(Arc::new(Grade { nodes: vec![n], output: 1, ..Default::default() }));
        shot.at(t)
    };
    // the smallest change each way: one program, and passes
    let ((one, i1), (many, i2)) = (graded("exposure", 0.001), graded("sharpen", 0.01));
    assert!(i1.warnings.is_empty() && i2.warnings.is_empty() && i2.passes > i1.passes, "{i1:?} {i2:?}");
    assert!(psnr(&one, &many) > 46.0, "{}", psnr(&one, &many));
    let _ = std::fs::remove_file(place(&path));
}
#[test]
fn a_missing_analysis_is_said_and_the_picture_stays() {
    let t = FrameRate::new(24, 1).from_frame(5);
    let lost = Stabilize { first: 77, ..Default::default() };
    let (p, info) = Shot::new(Some(&lost)).at(t);
    assert!(info.warnings.iter().any(|w| w.contains("measured again")), "{:?}", info.warnings);
    assert!(p.px == Shot::new(None).at(t).0.px);
    // an analysis of other footage is refused
    let mut s = shaken(Model::Similarity, 0.0);
    s.fingerprint = 1;
    let path = file("other", &s);
    s.save(&place(&path)).unwrap();
    let info = Shot::new(Some(&path)).at(t).1;
    assert!(info.warnings.iter().any(|w| w.contains("other media")), "{:?}", info.warnings);
    // a file that is written again is read again
    shaken(Model::Similarity, 0.0).save(&place(&path)).unwrap();
    std::fs::File::open(place(&path)).unwrap().set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5)).unwrap();
    assert!(Shot::new(Some(&path)).at(t).1.warnings.is_empty());
    let _ = std::fs::remove_file(place(&path));
}

/// Two clips of one stabilised shot with a wipe on their cut: A shows source frames 16..40 and, behind the cut, 40..46; B 90..114 and 84..90 before it.
struct Cut {
    p: ProjectRef,
    s: SequenceRef,
}
impl Cut {
    fn new(set: &Stabilize, frames: i64, missing: &str, kind: &str) -> Cut {
        let rate = FrameRate::new(24, 1);
        let mut setup = Setup::new(W, H);
        let m = setup.clip.media;
        let media = Arc::make_mut(setup.p.media.get_mut(&m).unwrap());
        media.info.fingerprint = MEDIA;
        (media.info.video[0].frames, media.info.video[0].duration, media.info.duration) =
            (frames, rate.from_frame(frames), rate.from_frame(frames));
        let schema = schemas::transition(kind).unwrap();
        let mut tr = Transition { kind: kind.into(), dur: rate.from_frame(12), ..Default::default() };
        tr.params.set_json(schema, "missing", &serde_json::json!(missing), None).unwrap();
        let clip = |id, start, src: i64, dur| Clip {
            id,
            media: m,
            start: rate.from_frame(start),
            dur: rate.from_frame(dur),
            src_in: rate.from_frame(src),
            stabilization: Some(Box::new(set.clone())),
            ..Default::default()
        };
        let (a, mut b) = (clip(801, 0, 16, 24), clip(802, 24, 90, 24));
        b.head = Some(tr);
        let t = Track { id: 803, clips: vec![Arc::new(a), Arc::new(b)], ..Default::default() };
        let id = setup.p.add_sequence(Sequence { width: W, height: H, rate, video: vec![Arc::new(t)], ..Default::default() });
        let p = Arc::new(setup.p);
        let s = p.seq(id).unwrap().clone();
        Cut { p, s }
    }
    /// The picture at a frame, and the source frame each clip was asked for.
    fn at(&self, n: i64, q: Quality, only: Option<Id>) -> (Pic, RenderInfo, [i64; 2]) {
        let o = RenderOpts { transparent: true, quality: q, only, ..opts(W, H) };
        let plan = Plan::build(&self.p, &self.s, self.s.rate.from_frame(n), &o);
        let of = |id| plan.needs.iter().find(|n| n.clip == id).map_or(-1, |n| self.s.rate.to_frame(n.about()));
        let asked = [of(801), of(802)];
        let (pic, rate) = (map(), self.s.rate);
        let f = move |n: &Need| Some(frame_idx(&pic, rate.to_frame(n.about())));
        let (p, info) = render_info(&plan, &f);
        (p, info, asked)
    }
}
/// The error of a part of the picture, pixels: columns `x0..x1` in eighths of the width.
fn part(p: &Pic, (x0, x1): (usize, usize), m: &Mat3) -> f64 {
    let mut q = p.clone();
    let w = W as usize;
    for y in 0..H as usize {
        for x in (0..w).filter(|x| !(x0 * w / 8..x1 * w / 8).contains(x)) {
            let u = apply(m, [(x as f64 + 0.5) / W as f64, (y as f64 + 0.5) / H as f64]);
            q.px[y * w + x] = [u[0] as f32, u[1] as f32, 0.5, 1.0];
        }
    }
    error(&q, |u| apply(m, u))
}
/// Inside a transition a stabilised clip is sampled where it is sampled alone: every frame through its own matrix, the frames beyond the clip's ends
/// too, and those that stand in for missing media through the one of the frame that is shown.
#[test]
fn transitions_keep_clips_steady() {
    let s = shaken(Model::Similarity, 0.0);
    let path = file("transition", &s);
    let (mut alone, mut inside) = (0.0f64, 0.0f64);
    let cut = Cut::new(&path, 2400, "freeze", "wipe");
    for q in [Quality::Draft, Quality::High] {
        for n in 18..30 {
            let (p, info, [a, b]) = cut.at(n, q, None);
            assert!(info.warnings.is_empty(), "{:?}", info.warnings);
            assert_eq!([a, b], [16 + n, 66 + n]);
            // B has come from the left: what is surely its side and what is surely A's
            let k = (n - 18) as f64 / 12.0;
            let edge = k * 8.0;
            let (l, r) = ((edge - 0.5).floor() as usize, (edge + 1.7).ceil() as usize);
            if l >= 1 {
                inside = inside.max(part(&p, (0, l), &s.transform(b, 1.0, 0.0)));
            }
            if r <= 7 {
                inside = inside.max(part(&p, (r, 8), &s.transform(a, 1.0, 0.0)));
            }
            assert!(p.px.iter().all(|c| c[3] > 0.999), "{n}: the border shows");
        }
        for (n, id, src) in [(10, 801, 26), (23, 801, 39), (24, 802, 90), (40, 802, 106)] {
            let p = cut.at(n, q, Some(id)).0;
            alone = alone.max(error(&p, |u| apply(&s.transform(src, 1.0, 0.0), u)));
        }
    }
    // the other frame's matrix would be far off
    let (p, _, [a, _]) = cut.at(20, Quality::High, None);
    let wrong = part(&p, (4, 8), &s.transform(a + 1, 1.0, 0.0));
    println!("stabilised clips: alone {alone:.3} px, inside a wipe {inside:.3} px, through the next frame's matrix {wrong:.1} px");
    assert!(alone < 0.35 && inside < 0.35 && inside < alone + 0.1, "alone {alone}, inside {inside}");
    assert!(wrong > 3.0, "the frames must differ for this test: {wrong}");
    // media that ends at the cut: frames that run backwards, or again, are steadied as what they are
    for missing in ["bounce", "repeat", "freeze"] {
        let short = Cut::new(&path, 40, missing, "wipe");
        let mut seen = vec![];
        let mut worst = 0.0f64;
        for n in 24..28 {
            let (p, info, [a, _]) = short.at(n, Quality::High, None);
            assert!(info.warnings.is_empty(), "{:?}", info.warnings);
            seen.push(a);
            let r = ((n - 18) as f64 / 12.0 * 8.0 + 1.7).ceil() as usize;
            if r <= 7 {
                worst = worst.max(part(&p, (r, 8), &s.transform(a, 1.0, 0.0)));
            }
        }
        println!("{missing}: source frames {seen:?}, {worst:.3} px");
        assert!(seen.iter().all(|i| (0..40).contains(i)) && worst < 0.35, "{missing}: {seen:?} {worst}");
        assert_eq!(seen.windows(2).all(|w| w[0] == w[1]), missing == "freeze", "{missing}: {seen:?}");
    }
    let _ = std::fs::remove_file(place(&path));
}
/// Frames that nobody measured are said, and shown through the nearest one that was.
#[test]
fn a_transition_beyond_what_was_measured_is_said() {
    let full = shaken(Model::Similarity, 0.0);
    let mut motion = full.path.motion.clone();
    motion.truncate(40);
    let path = CameraPath { motion, ..(*full.path).clone() };
    let s = Stabilization::new(MEDIA, 0, FrameRate::new(24, 1), path, *full.settings()).unwrap();
    let set = file("unmeasured", &s);
    let cut = Cut::new(&set, 2400, "freeze", "wipe");
    // A alone is measured; behind the cut it is not
    assert!(cut.at(20, Quality::High, Some(801)).1.warnings.is_empty());
    let (p, info, [a, _]) = cut.at(25, Quality::High, None);
    assert!(a == 41 && !s.covers(a) && info.warnings.iter().any(|w| w.contains("not measured")), "{a} {:?}", info.warnings);
    let e = part(&p, (7, 8), &s.transform(39, 1.0, 0.0));
    assert!(e < 0.35, "{e}");
    let _ = std::fs::remove_file(place(&set));
}
