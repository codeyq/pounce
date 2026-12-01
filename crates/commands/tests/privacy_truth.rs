//! What is covered, by where it is: plates and faces whose places in every frame are written by the test, so that neither the reader nor the detector that looks
//! for them says whether they are covered. And what `check` says of it, beside the truth: it passes only what is covered in every frame, and of frames that it
//! did not look at it says nothing.
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_vision::geom::{self, Mat3, P2};
use rayon::prelude::*;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

const N: usize = 30;
const W: usize = 960;
const H: usize = 540;
fn dir() -> PathBuf {
    let d = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap().join("target/scratch/privacy-truth");
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn call(app: &Arc<App>, tool: &str, a: Value) -> Value {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
// ------------------------------------------------------------------ plates
/// A plate as a picture of its own, light with dark letters, and where each letter is (in units of the plate).
struct Plate {
    w: usize,
    h: usize,
    px: Vec<f32>,
    letters: Vec<[f64; 4]>,
}
fn plate() -> Plate {
    let app = App::new(Engine::new());
    call(&app, "timeline", json!({"op": "create", "name": "Plate", "rate": "25", "size": [1280, 320]}));
    let g = call(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}))["video"][0].as_str().unwrap().replace("clip:", "generator:");
    call(&app, "param_set", json!({"target": g, "values": {"color": "#F4F4F0"}}));
    call(&app, "title", json!({"op": "add", "text": "B 7390 TZ", "at": 0, "dur": "1", "values": {"font": "Helvetica Bold", "size": 180, "color": "#101010", "position": [0.5, 0.5]}}));
    let s = app.project().active().unwrap().clone();
    let i = pn_gpu::autorelease(|| app.engine.render_frame(&s, Time::ZERO, &pn_render::RenderOpts::new(1280, 320))).unwrap();
    let dark = |x: usize, y: usize| i.px[y * 1280 + x][1] < 0.4;
    let (xs, ys): (Vec<usize>, Vec<usize>) = ((0..1280).filter(|x| (0..320).any(|y| dark(*x, y))).collect(), (0..320).filter(|y| (0..1280).any(|x| dark(x, *y))).collect());
    let (x0, x1, y0, y1) = (xs[0] - 30, xs[xs.len() - 1] + 31, ys[0] - 26, ys[ys.len() - 1] + 27);
    let (w, h) = (x1 - x0, y1 - y0);
    let px = (0..w * h).map(|k| i.px[(y0 + k / w) * 1280 + x0 + k % w][1]).collect();
    let mut letters: Vec<[f64; 4]> = vec![];
    let mut from = xs[0];
    for k in 0..xs.len() {
        if k + 1 == xs.len() || xs[k + 1] > xs[k] + 1 {
            letters.push([(from - x0) as f64 / w as f64, 26.0 / h as f64, (xs[k] + 1 - x0) as f64 / w as f64, 1.0 - 26.0 / h as f64]);
            from = xs.get(k + 1).copied().unwrap_or(0);
        }
    }
    // (two of them may touch)
    assert!(letters.len() >= 6, "{letters:?}");
    Plate { w, h, px, letters }
}
/// How a plate stands: its middle, its width (all in shares of the picture's width), how it is tilted, and how far it is turned away.
#[derive(Clone, Copy)]
struct Stand {
    at: P2,
    width: f64,
    tilt: f64,
    turn: f64,
}
/// Units of the plate -> pixels of the picture.
fn onto(s: &Stand, ratio: f64) -> Mat3 {
    let (hw, hh) = (s.width * W as f64 / 2.0, s.width * W as f64 / 2.0 * ratio);
    let (sn, cs) = s.turn.sin_cos();
    let corner = |u: f64, v: f64| -> P2 {
        // seen from six widths away
        let (x, z) = (u * hw * cs, u * hw * sn);
        let k = 1.0 / (1.0 + z / (hw * 12.0));
        let (x, y) = (x * k, v * hh * k);
        let (a, b) = s.tilt.sin_cos();
        [s.at[0] * W as f64 + x * b - y * a, s.at[1] * W as f64 + x * a + y * b]
    };
    let [a, b, c, d] = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
    // unit square -> quad
    let (dx1, dx2, sx) = (b[0] - c[0], d[0] - c[0], a[0] - b[0] + c[0] - d[0]);
    let (dy1, dy2, sy) = (b[1] - c[1], d[1] - c[1], a[1] - b[1] + c[1] - d[1]);
    let det = dx1 * dy2 - dx2 * dy1;
    let (g, h) = ((sx * dy2 - dx2 * sy) / det, (dx1 * sy - sx * dy1) / det);
    Mat3([b[0] - a[0] + g * b[0], d[0] - a[0] + h * d[0], a[0], b[1] - a[1] + g * b[1], d[1] - a[1] + h * d[1], a[1], g, h, 1.0])
}
/// Where the camera looks, in pixels: a hand that holds it.
fn hand(i: usize) -> P2 {
    let t = i as f64 / 25.0;
    [26.0 * (t * 15.1).sin() + 11.0 * (t * 27.0 + 1.0).sin(), 18.0 * (t * 13.3 + 2.0).sin() + 8.0 * (t * 31.0).sin()]
}
/// Plates by name: where each is at frame i.
fn ways() -> Vec<(&'static str, fn(usize) -> (Stand, P2))> {
    fn t(i: usize) -> f64 {
        i as f64 / (N - 1) as f64
    }
    fn s(x: f64, y: f64) -> Stand {
        Stand { at: [x, y], width: 0.17, tilt: 0.0, turn: 0.0 }
    }
    vec![
        ("stands", |_| (s(0.62, 0.33), [0.0; 2])),
        ("slow", |i| (s(0.25 + 0.3 * t(i), 0.3), [0.0; 2])),
        ("fast", |i| (s(0.06 + 0.88 * t(i), 0.28), [0.0; 2])),
        ("faster and faster", |i| (s(0.08 + 0.84 * t(i) * t(i), 0.3 + 0.1 * t(i)), [0.0; 2])),
        ("goes off and stops", |i| (s(0.2 + 0.5 * ((i as f64 - 11.0) / 7.0).clamp(0.0, 1.0), 0.3), [0.0; 2])),
        ("handheld", |i| {
            let h = hand(i);
            (s(0.5 + h[0] / W as f64, 0.28 + h[1] / W as f64), h)
        }),
        ("turns away", |i| (Stand { at: [0.35 + 0.3 * t(i), 0.3], width: 0.2, tilt: 0.12 * t(i), turn: 0.85 * t(i) }, [0.0; 2])),
        ("comes near", |i| (Stand { at: [0.45 + 0.1 * t(i), 0.3], width: 0.1 + 0.32 * t(i) * t(i), tilt: 0.0, turn: 0.0 }, [0.0; 2])),
        ("comes in and leaves", |i| (s(-0.06 + 1.12 * t(i), 0.24), [0.0; 2])),
    ]
}
/// The picture of frame i, before it is a film.
fn street(p: &Plate, s: &Stand, cam: P2) -> Vec<u8> {
    let back = geom::inverse(&onto(s, p.h as f64 / p.w as f64));
    let mut out = vec![0u8; W * H * 3];
    out.par_chunks_mut(W * 3).enumerate().for_each(|(y, row)| {
        for x in 0..W {
            let mut sum = [0.0f64; 3];
            for (dx, dy) in [(0.17, 0.33), (0.67, 0.17), (0.33, 0.83), (0.83, 0.67)] {
                let q = [x as f64 + dx, y as f64 + dy];
                let (u, v) = (q[0] - cam[0], q[1] - cam[1]);
                let g = 0.36 + 0.07 * (u * 0.021 + 0.4).sin() * (v * 0.017).cos() + 0.05 * (u * 0.063 + v * 0.041).sin() + 0.02 * (u * 0.21 - v * 0.17).sin();
                let mut c = [g * 0.92, g, g * 1.06];
                let m = geom::apply(&back, q);
                if (0.0..1.0).contains(&m[0]) && (0.0..1.0).contains(&m[1]) {
                    let k = p.px[((m[1] * p.h as f64) as usize).min(p.h - 1) * p.w + ((m[0] * p.w as f64) as usize).min(p.w - 1)] as f64;
                    c = [k; 3];
                }
                (0..3).for_each(|i| sum[i] += c[i] / 4.0);
            }
            (0..3).for_each(|i| row[x * 3 + i] = (sum[i].clamp(0.0, 1.0) * 255.0).round() as u8);
        }
    });
    out
}
fn filmed(name: &str, frame: impl Fn(usize) -> Vec<u8>, fmt: &str) -> Option<PathBuf> {
    let out = dir().join(format!("{}-2.mp4", name.replace(' ', "-")));
    if out.is_file() {
        return Some(out);
    }
    let tmp = dir().join(format!("tmp-{}-{}.mp4", name.replace(' ', "-"), std::process::id()));
    let mut c = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", fmt, "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-crf", "15", "-g", "25", "-pix_fmt", "yuv420p"])
        .arg(&tmp)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let mut pipe = c.stdin.take()?;
    for i in 0..N {
        pipe.write_all(&frame(i)).ok()?;
    }
    drop(pipe);
    c.wait().ok()?.success().then_some(())?;
    std::fs::rename(&tmp, &out).ok()?;
    Some(out)
}
// ------------------------------------------------------------------ what is left to be seen
struct Grey {
    w: usize,
    h: usize,
    px: Vec<f32>,
}
impl Grey {
    fn at(&self, p: P2) -> Option<f32> {
        let (x, y) = (p[0] - 0.5, p[1] - 0.5);
        if x < 0.0 || y < 0.0 || x >= (self.w - 1) as f64 || y >= (self.h - 1) as f64 {
            return None;
        }
        let (i, j, u, v) = (x as usize, y as usize, (x - x.floor()) as f32, (y - y.floor()) as f32);
        let q = |a: usize, b: usize| self.px[(j + b) * self.w + i + a];
        Some((q(0, 0) * (1.0 - u) + q(1, 0) * u) * (1.0 - v) + (q(0, 1) * (1.0 - u) + q(1, 1) * u) * v)
    }
}
fn shown(app: &Arc<App>, i: usize) -> Grey {
    let s = app.project().active().unwrap().clone();
    let m = pn_gpu::autorelease(|| app.engine.render_frame(&s, s.rate.from_frame(i as i64), &pn_render::RenderOpts::new(W as u32, H as u32))).unwrap();
    Grey { w: W, h: H, px: m.px.iter().map(|p| 0.25 * p[0] + 0.6 * p[1] + 0.15 * p[2]).collect() }
}
const GX: usize = 20;
const GY: usize = 28;
/// How much of the drawing that a part of the picture had is still there: 1 = all of it, 0 = none. None: it is not in the picture, or there was none.
fn kept(was: &Grey, now: &Grey, place: &dyn Fn(f64, f64) -> P2) -> Option<f32> {
    let take = |g: &Grey| -> Option<Vec<f32>> { (0..GX * GY).map(|k| g.at(place(((k % GX) as f64 + 0.5) / GX as f64, ((k / GX) as f64 + 0.5) / GY as f64))).collect() };
    // without what is as large as half of it: strokes, not light
    let fine = |v: Vec<f32>| -> Vec<f32> {
        (0..GX * GY)
            .map(|k| {
                let (x, y) = (k % GX, k / GX);
                let (mut s, mut n) = (0.0, 0.0);
                for b in y.saturating_sub(3)..(y + 4).min(GY) {
                    for a in x.saturating_sub(3)..(x + 4).min(GX) {
                        s += v[b * GX + a];
                        n += 1.0;
                    }
                }
                v[k] - s / n
            })
            .collect()
    };
    let (o, c) = (fine(take(was)?), fine(take(now)?));
    let e: f32 = o.iter().map(|x| x * x).sum();
    (e / o.len() as f32 > 0.02 * 0.02).then(|| o.iter().zip(&c).map(|(a, b)| a * b).sum::<f32>() / e)
}
/// More than this is seen. Through mosaics and blurs up to 0.6 of a letter was measured, now and then, where blocks happen to lie on its strokes; of letters of
/// which an edge of the cover leaves something, 0.8.
const SEEN: f32 = 0.7;
/// More than this, on the average of six frames, can be made out through the cover: 0.25 at most was measured where blocks are two fifths of a letter high, 0.35
/// where they are a fifth.
const MADE_OUT: f32 = 0.3;
#[derive(Default, Debug, Clone)]
struct Truth {
    /// Letters, or parts of faces, that were there to be seen, over all frames.
    there: usize,
    /// Those that still are: frame, part.
    open: Vec<(usize, usize, f32)>,
    /// How much is left, on the average of each frame that has something.
    mean: Vec<(usize, f32)>,
    /// The largest share of the picture that is another one.
    most: f32,
}
/// What a clip shows with its covers, against what it shows without them, at the places that the test knows.
fn truth(was: &[Grey], now: &[Grey], parts: &dyn Fn(usize) -> Vec<Box<dyn Fn(f64, f64) -> P2>>) -> Truth {
    let mut t = Truth::default();
    for i in 0..N {
        let (mut sum, mut n) = (0.0, 0);
        for (k, p) in parts(i).iter().enumerate() {
            let Some(x) = kept(&was[i], &now[i], &**p) else { continue };
            t.there += 1;
            (sum, n) = (sum + x, n + 1);
            if x > SEEN {
                t.open.push((i, k, x));
            }
        }
        if n > 0 {
            t.mean.push((i, sum / n as f32));
        }
        t.most = t.most.max(was[i].px.iter().zip(&now[i].px).filter(|(a, b)| (*a - *b).abs() > 0.03).count() as f32 / (W * H) as f32);
    }
    t
}
fn frames(t: &Truth) -> Vec<usize> {
    let mut v: Vec<usize> = t.open.iter().map(|x| x.0).collect();
    v.dedup();
    v
}
struct Rig {
    app: Arc<App>,
    clip: String,
    was: Vec<Grey>,
}
impl Rig {
    fn new(file: PathBuf) -> Rig {
        set_cache_dir(Some(dir().join("cache")));
        let app = App::new(Engine::new());
        call(&app, "media_import", json!({"paths": [file]}));
        let m = *app.project().media.keys().next().unwrap();
        call(&app, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{m}")]}));
        let clip = format!("clip:{}", app.project().active().unwrap().video[0].clips[0].id);
        let was = (0..N).map(|i| shown(&app, i)).collect();
        Rig { app, clip, was }
    }
    fn now(&self) -> Vec<Grey> {
        (0..N).map(|i| shown(&self.app, i)).collect()
    }
    fn check(&self, kind: &str, step: i64) -> Value {
        call(&self.app, "privacy", json!({"op": "check", "clips": [self.clip], "kinds": [kind], "step": step}))
    }
    /// Covers that are closed for three frames: what somebody may do to them, or a fault of them.
    fn closed(&self, from: usize) {
        let s = self.app.project().active_sequence;
        let id: Id = self.clip[5..].parse().unwrap();
        self.app
            .engine
            .doc
            .edit("closed", "", |p| {
                let r = p.seq(s).unwrap().rate;
                let c = p.clip_mut(s, id)?;
                let start = c.key_origin;
                let g = Arc::make_mut(c.grade.as_mut().unwrap());
                let sc = schemas::window();
                for n in g.nodes.iter_mut().filter(|n| n.label.starts_with("Privacy: ")) {
                    for w in &mut n.windows {
                        let hold = |f: usize, v: f32| Keyframe::new(start + r.from_frame(f as i64), v).with(Interp::Hold);
                        w.params.set_keys(sc, "opacity", vec![hold(0, 100.0), hold(from, 0.0), hold(from + 3, 100.0)])?;
                    }
                }
                Ok(())
            })
            .unwrap();
    }
}
/// What is there is covered, in at most one part of a hundred it is not; what `check` says of it is true.
fn judge(name: &str, kind: &str, file: PathBuf, parts: &dyn Fn(usize) -> Vec<Box<dyn Fn(f64, f64) -> P2>>, bad: &mut Vec<String>) {
    let r = Rig::new(file);
    let plain = truth(&r.was, &r.was, parts);
    assert!(plain.there >= N && plain.open.len() == plain.there, "{name}: the measure sees what is not covered: {} of {}", plain.open.len(), plain.there);
    let f = call(&r.app, "privacy", json!({"op": "find", "clips": [r.clip], "kinds": [kind]}));
    if f["entries"].as_array().is_none_or(|e| e.is_empty()) {
        bad.push(format!("{name}: nothing was found"));
        return;
    }
    call(&r.app, "privacy", json!({"op": "apply", "review": f["review"]}));
    let t = truth(&r.was, &r.now(), parts);
    let through = t.mean.windows(6).map(|w| (w.iter().map(|x| x.1).sum::<f32>() / 6.0, w[0].0)).fold((0.0f32, 0), |a, b| if b.0 > a.0 { b } else { a });
    println!(
        "{kind} {name}: {} parts in {N} frames, {} of them seen ({:.1} %) in frames {:?}; through the cover {:.2} from frame {}; up to {:.0} % of the picture is another",
        t.there,
        t.open.len(),
        t.open.len() as f32 * 100.0 / t.there as f32,
        frames(&t),
        through.0,
        through.1,
        t.most * 100.0
    );
    if t.open.len() * 100 > t.there {
        bad.push(format!("{name}: {} of {} parts are seen: {:?}", t.open.len(), t.there, &t.open[..t.open.len().min(12)]));
    } else if through.0 > MADE_OUT {
        bad.push(format!("{name}: it can be made out through the cover ({:.2}) from frame {} on", through.0, through.1));
    }
    if t.most > 0.4 {
        bad.push(format!("{name}: {:.0} % of the picture is covered", t.most * 100.0));
    }
    // what it says of itself: never that it is covered when it is seen, and of what is simple that it is covered
    let all = r.check(kind, 1);
    if all["pass"] == true && !t.open.is_empty() || all["pass"] != true && t.open.is_empty() && ["stands", "slow"].contains(&name) {
        bad.push(format!("{name}: {} parts are seen in frames {:?} and the check says pass {}: {}", t.open.len(), frames(&t), all["pass"], all.to_string().chars().take(300).collect::<String>()));
    }
    // of frames that it did not look at it says nothing
    let few = r.check(kind, 5);
    if few["pass"] == true {
        bad.push(format!("{name}: {} of {N} frames were looked at and the check says pass", few["pictures_looked_at"]));
    }
    // covers that are closed for three frames in the middle
    r.closed(N / 2);
    let t = truth(&r.was, &r.now(), parts);
    let want: Vec<usize> = (N / 2..N / 2 + 3).filter(|i| !parts(*i).is_empty()).collect();
    assert!(want.len() == 3 && want.iter().all(|i| frames(&t).contains(i)), "{name}: the covers were closed in {want:?}, and seen is {:?}", frames(&t));
    let shut = r.check(kind, 1);
    if shut["pass"] == true {
        bad.push(format!("{name}: uncovered in frames {:?} and the check says pass", frames(&t)));
    }
    r.app.engine.shutdown(false);
}
/// (ai-privacy) Number plates that stand, go, go off, turn, come near, go out of the picture, before a camera that stands or is held by hand.
#[test]
fn plates_are_covered_where_they_are() {
    let p = plate();
    let mut bad = vec![];
    for (name, way) in ways() {
        let Some(file) = filmed(&format!("plate {name}"), |i| { let (s, cam) = way(i); street(&p, &s, cam) }, "rgb24") else { return skips::missing("ffmpeg") };
        let parts = |i: usize| -> Vec<Box<dyn Fn(f64, f64) -> P2>> {
            let (s, _) = way(i);
            let m = onto(&s, p.h as f64 / p.w as f64);
            p.letters
                .iter()
                .map(|l| {
                    let l = *l;
                    Box::new(move |u: f64, v: f64| geom::apply(&m, [l[0] + (l[2] - l[0]) * u, l[1] + (l[3] - l[1]) * v])) as Box<dyn Fn(f64, f64) -> P2>
                })
                .collect()
        };
        judge(name, "plates", file, &parts, &mut bad);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
// ------------------------------------------------------------------ faces
fn heads() -> Vec<(&'static str, fn(usize) -> Place)> {
    fn t(i: usize) -> f32 {
        i as f32 / (N - 1) as f32
    }
    fn p(x: f32, y: f32, size: f32, yaw: f32) -> Place {
        Place { who: Person { yaw, ..Person::cast(0) }, head: [x, y], size }
    }
    vec![
        ("slow", |i| p(0.3 + 0.25 * t(i), 0.45, 0.17, 0.0)),
        ("fast", |i| p(0.1 + 0.8 * t(i), 0.45, 0.17, 0.0)),
        ("goes off and stops", |i| p(0.2 + 0.5 * ((i as f32 - 11.0) / 7.0).clamp(0.0, 1.0), 0.45, 0.16, 0.0)),
        ("handheld", |i| {
            let h = hand(i);
            p(0.5 + h[0] as f32 / W as f32, 0.45 + h[1] as f32 / H as f32, 0.17, 0.0)
        }),
        ("turns the head", |i| p(0.45 + 0.1 * t(i), 0.45, 0.2, 0.75 * (t(i) * 6.3).sin())),
        ("comes near", |i| p(0.5, 0.45, 0.09 + 0.24 * t(i) * t(i), 0.0)),
        ("comes in and leaves", |i| p(-0.05 + 1.1 * t(i), 0.45, 0.17, 0.0)),
    ]
}
/// Where the eyes are, seen by making them another colour: middle of both and how far they are apart, in pixels. None: not both in the picture.
fn eyes(p: &Place) -> Option<(P2, f64)> {
    let (w, h) = (W as u32 / 2, H as u32 / 2);
    let mark = |iris: [f32; 3]| portrait(w, h, &[Place { who: Person { iris, ..p.who }, ..*p }], 1.0).bgra;
    let (a, b) = (mark([0.0, 0.0, 0.0]), mark([1.0, 0.0, 1.0]));
    let v: Vec<P2> = (0..(w * h) as usize).filter(|k| (a[k * 4] as i32 - b[k * 4] as i32).abs() > 40).map(|k| [(k % w as usize) as f64 * 2.0 + 1.0, (k / w as usize) as f64 * 2.0 + 1.0]).collect();
    let (lo, hi) = (v.iter().map(|q| q[0]).fold(f64::MAX, f64::min), v.iter().map(|q| q[0]).fold(f64::MIN, f64::max));
    // both of them
    let mid = (lo + hi) / 2.0;
    let (l, r): (Vec<&P2>, Vec<&P2>) = v.iter().partition(|q| q[0] < mid);
    if l.len() < 2 || r.len() < 2 || hi - lo < 0.2 * p.size as f64 * H as f64 {
        return None;
    }
    let m = |v: &[&P2]| [v.iter().map(|q| q[0]).sum::<f64>() / v.len() as f64, v.iter().map(|q| q[1]).sum::<f64>() / v.len() as f64];
    let (l, r) = (m(&l), m(&r));
    Some(([(l[0] + r[0]) / 2.0, (l[1] + r[1]) / 2.0], r[0] - l[0]))
}
/// (ai-privacy) Faces that go, go off, turn, come near, go out of the picture, before a camera that stands or is held by hand.
#[test]
fn faces_are_covered_where_they_are() {
    let mut bad = vec![];
    for (name, way) in heads() {
        let Some(file) = filmed(&format!("face {name}"), |i| portrait(W as u32, H as u32, &[way(i)], 1.0).bgra, "bgra") else { return skips::missing("ffmpeg") };
        let at: Vec<Option<(P2, f64)>> = (0..N).map(|i| eyes(&way(i))).collect();
        let parts = |i: usize| -> Vec<Box<dyn Fn(f64, f64) -> P2>> {
            let Some((c, d)) = at[i] else { return vec![] };
            let r = way(i).size as f64 * H as f64;
            // the eyes with their brows, and all of it to the mouth
            [(0.0, 0.26 * r), (0.3 * r, 0.6 * r)]
                .into_iter()
                .map(|(down, hh)| Box::new(move |u: f64, v: f64| [c[0] + (u * 2.0 - 1.0) * d * 0.95, c[1] + down + (v * 2.0 - 1.0) * hh]) as Box<dyn Fn(f64, f64) -> P2>)
                .collect()
        };
        judge(name, "faces", file, &parts, &mut bad);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
