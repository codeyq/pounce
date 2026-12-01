//! (ai-privacy) Plates and heads whose places are known in every frame, however they move: what is covered is measured against those places, not against
//! what a detector finds, and a check that says "pass" must be right.
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use rayon::prelude::*;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

const W: usize = 960;
const H: usize = 540;
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
fn call(app: &Arc<App>, tool: &str, a: Value) -> Value {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
/// A plate as a picture: brightness, and where its signs are.
struct Sign {
    w: usize,
    h: usize,
    px: Vec<f32>,
    /// x0, x1, y0, y1 of what is written, as shares.
    ink: [f32; 4],
}
fn sign(text: &str) -> Sign {
    let app = App::new(Engine::new());
    call(&app, "timeline", json!({"op": "create", "name": "S", "rate": "25", "size": [640, 150]}));
    let g = call(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}))["video"][0].as_str().unwrap().replace("clip:", "generator:");
    call(&app, "param_set", json!({"target": g, "values": {"color": "#F0F0EC"}}));
    call(&app, "title", json!({"op": "add", "text": text, "at": 0, "dur": "1", "values": {"font": "Helvetica Bold", "size": 750, "color": "#101010", "position": [0.5, 0.5]}}));
    let s = app.project().active().unwrap().clone();
    let i = pn_gpu::autorelease(|| app.engine.render_frame(&s, Time::ZERO, &pn_render::RenderOpts::new(640, 150))).unwrap();
    let px: Vec<f32> = i.px.iter().map(|p| p[1]).collect();
    let (w, h) = (i.w as usize, i.h as usize);
    let dark = |x: usize, y: usize| px[y * w + x] < 0.4;
    let xs: Vec<usize> = (0..w).filter(|x| (0..h).any(|y| dark(*x, y))).collect();
    let ys: Vec<usize> = (0..h).filter(|y| (0..w).any(|x| dark(x, *y))).collect();
    let (x0, x1, y0, y1) = (xs[0], xs[xs.len() - 1] + 1, ys[0], ys[ys.len() - 1] + 1);
    assert!(x1 - x0 > 250 && y1 - y0 > 40 && x0 > 4 && x1 + 4 < w, "{x0} {x1} {y0} {y1}");
    // a margin around what is written
    let m = (y1 - y0) / 3;
    let (a, b, c, d) = (x0.saturating_sub(m), (x1 + m).min(w), y0.saturating_sub(m), (y1 + m).min(h));
    let (sw, sh) = (b - a, d - c);
    Sign {
        w: sw,
        h: sh,
        px: (0..sw * sh).map(|k| px[(c + k / sw) * w + a + k % sw]).collect(),
        ink: [(x0 - a) as f32 / sw as f32, (x1 - a) as f32 / sw as f32, (y0 - c) as f32 / sh as f32, (y1 - c) as f32 / sh as f32],
    }
}
/// Where a plate is: its middle in pixels, its height, how it is turned (degrees).
#[derive(Copy, Clone)]
struct Pose {
    c: [f32; 2],
    h: f32,
    turn: f32,
}
fn pose(x: f32, y: f32, h: f32, turn: f32) -> Pose {
    Pose { c: [x * W as f32, y * H as f32], h, turn }
}
type Way = Box<dyn Fn(f32) -> Option<Pose> + Sync>;
struct Scene {
    name: &'static str,
    frames: usize,
    plates: Vec<(usize, Way)>,
    light: f32,
    noise: f32,
    shutter: f32,
    /// Something that stands in front: x0, x1 as shares.
    post: Option<[f32; 2]>,
}
fn scene(name: &'static str, frames: usize, plates: Vec<(usize, Way)>) -> Scene {
    Scene { name, frames, plates, light: 1.0, noise: 0.0, shutter: 0.0, post: None }
}
fn shake(t: f32, a: f32) -> [f32; 2] {
    [a * ((t * 1.9).sin() + 0.6 * (t * 4.7 + 1.0).sin()), a * ((t * 2.3 + 0.5).sin() + 0.5 * (t * 5.3).cos())]
}
fn scenes() -> Vec<Scene> {
    let s = |n: f32, t: f32| t / n;
    vec![
        // the one of QA: 31 pixels from frame to frame
        scene("fast", 25, vec![(0, Box::new(move |t| Some(pose(0.1 + 0.8 * s(24.0, t), 0.5, 46.0, 0.0))))]),
        scene("through the edges", 30, vec![(0, Box::new(move |t| Some(pose(-0.15 + 1.3 * s(29.0, t), 0.45, 46.0, 0.0))))]),
        scene("faster and faster", 25, vec![(0, Box::new(move |t| Some(pose(0.15 + 0.75 * s(24.0, t).powi(2), 0.3 + 0.3 * s(24.0, t), 42.0, 0.0))))]),
        scene("slow", 30, vec![(1, Box::new(move |t| Some(pose(0.35 + 0.1 * s(29.0, t), 0.6, 52.0, 0.0))))]),
        scene("handheld", 40, vec![(0, Box::new(|t| { let d = shake(t, 9.0); Some(pose(0.5 + d[0] / W as f32, 0.5 + d[1] / H as f32, 48.0, 1.5 * (t * 1.3).sin())) }))]),
        scene("turning and nearer", 30, vec![(1, Box::new(move |t| Some(pose(0.4 + 0.2 * s(29.0, t), 0.5, 34.0 + 40.0 * s(29.0, t), -14.0 + 28.0 * s(29.0, t)))))]),
        scene("several", 30, vec![
            (0, Box::new(move |t| Some(pose(0.1 + 0.75 * s(29.0, t), 0.3, 42.0, 0.0)))),
            (1, Box::new(move |t| Some(pose(0.9 - 0.75 * s(29.0, t), 0.42, 42.0, 0.0)))),
            (2, Box::new(move |t| Some(pose(0.5 + 0.1 * (t * 0.3).sin(), 0.75, 50.0, 0.0)))),
        ]),
        Scene { light: 0.22, noise: 0.025, ..scene("night", 30, vec![(2, Box::new(move |t| Some(pose(0.2 + 0.5 * s(29.0, t), 0.55, 50.0, 0.0))))]) },
        Scene { shutter: 0.5, ..scene("blurred", 25, vec![(0, Box::new(move |t| Some(pose(0.15 + 0.6 * s(24.0, t), 0.5, 50.0, 0.0))))]) },
        Scene { post: Some([0.46, 0.58]), ..scene("behind a post", 40, vec![(1, Box::new(move |t| Some(pose(0.15 + 0.7 * s(39.0, t), 0.5, 46.0, 0.0))))]) },
        scene("away", 30, vec![(1, Box::new(move |t| Some(pose(0.5 + 0.1 * s(29.0, t), 0.6 - 0.1 * s(29.0, t), 60.0 - 40.0 * s(29.0, t), 0.0))))]),
    ]
}
/// One picture: what is behind, the plates with their blur, what stands in front, the light and its noise.
fn drawn(s: &Scene, signs: &[Sign], f: usize) -> Vec<u8> {
    let mut lum: Vec<f32> = (0..W * H)
        .into_par_iter()
        .map(|k| {
            let (x, y) = ((k % W) as f32, (k / W) as f32);
            0.36 + 0.05 * ((x * 0.013).sin() * (y * 0.021).cos()) + if (x as usize / 90 + y as usize / 60) % 7 == 0 { 0.06 } else { 0.0 } - 0.08 * y / H as f32
        })
        .collect();
    const PARTS: usize = 8;
    for (which, way) in &s.plates {
        let g = &signs[*which];
        // what it covers, and how bright it is there, over the time that the shutter is open
        let mut add: Vec<(f32, f32)> = vec![(0.0, 0.0); W * H];
        let parts = if s.shutter > 0.0 { PARTS } else { 1 };
        for q in 0..parts {
            let t = f as f32 + if parts > 1 { s.shutter * (q as f32 / (parts - 1) as f32 - 0.5) } else { 0.0 };
            let Some(p) = way(t) else { continue };
            let k = p.h / g.h as f32;
            let (sn, cs) = p.turn.to_radians().sin_cos();
            add.par_iter_mut().enumerate().for_each(|(i, a)| {
                let (dx, dy) = ((i % W) as f32 + 0.5 - p.c[0], (i / W) as f32 + 0.5 - p.c[1]);
                let (u, v) = ((cs * dx + sn * dy) / k + g.w as f32 / 2.0, (-sn * dx + cs * dy) / k + g.h as f32 / 2.0);
                if u < 0.0 || v < 0.0 || u >= g.w as f32 || v >= g.h as f32 {
                    return;
                }
                // the mean of what falls on one point
                let n = (1.0 / k).ceil().clamp(1.0, 6.0) as i32;
                let mut m = 0.0;
                for j in 0..n {
                    for i in 0..n {
                        let o = |q: i32| ((q as f32 + 0.5) / n as f32 - 0.5) / k;
                        let (x, y) = ((u + o(i)).clamp(0.0, g.w as f32 - 1.0) as usize, (v + o(j)).clamp(0.0, g.h as f32 - 1.0) as usize);
                        m += g.px[y * g.w + x];
                    }
                }
                a.0 += 1.0 / parts as f32;
                a.1 += m / (n * n) as f32 / parts as f32;
            });
        }
        lum.par_iter_mut().zip(&add).for_each(|(l, a)| *l = *l * (1.0 - a.0) + a.1);
    }
    if let Some(p) = s.post {
        lum.par_iter_mut().enumerate().for_each(|(i, l)| {
            if (p[0]..p[1]).contains(&((i % W) as f32 / W as f32)) {
                *l = 0.22 + 0.03 * ((i / W) as f32 * 0.2).sin()
            }
        });
    }
    let mut r = 0x9E37_79B9u32 ^ (f as u32 * 7919 + 1);
    lum.iter()
        .flat_map(|l| {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            let v = ((l * s.light + s.noise * ((r % 1000) as f32 / 500.0 - 1.0)).clamp(0.0, 1.0) * 255.0).round() as u8;
            [v, v, v]
        })
        .collect()
}
fn movie(name: &str, frames: usize, format: &str, draw: impl Fn(usize) -> Vec<u8>) -> Option<PathBuf> {
    let dir = root().join("target/scratch/privacy");
    std::fs::create_dir_all(&dir).ok()?;
    let out = dir.join(format!("{}-{}.mp4", name.replace(' ', "-"), std::process::id()));
    let mut c = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", format, "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-crf", "14", "-g", "25", "-pix_fmt", "yuv420p"])
        .arg(&out)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let mut pipe = c.stdin.take()?;
    for f in 0..frames {
        pipe.write_all(&draw(f)).ok()?;
    }
    drop(pipe);
    c.wait().ok()?.success().then_some(out)
}
struct Film {
    app: Arc<App>,
    clip: String,
    file: PathBuf,
}
fn film(file: PathBuf) -> Film {
    set_cache_dir(Some(root().join("target/scratch/privacy/cache")));
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [file]}));
    let m = *app.project().media.keys().next().unwrap();
    call(&app, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{m}")]}));
    let clip = format!("clip:{}", app.project().active().unwrap().video[0].clips[0].id);
    Film { app, clip, file }
}
impl Film {
    fn seen(&self, f: usize) -> Vec<f32> {
        let s = self.app.project().active().unwrap().clone();
        let i = pn_gpu::autorelease(|| self.app.engine.render_frame(&s, s.rate.from_frame(f as i64), &pn_render::RenderOpts::new(W as u32, H as u32))).unwrap();
        i.px.iter().map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]).collect()
    }
    fn check(&self, kind: &str) -> Value {
        call(&self.app, "privacy", json!({"op": "check", "clips": [self.clip], "kinds": [kind]}))
    }
}
fn spread(v: &[f32]) -> f32 {
    let m = v.iter().sum::<f32>() / v.len().max(1) as f32;
    (v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len().max(1) as f32).sqrt()
}
/// Parts of something (points of the picture, a list for each) that can be seen in `plain` and that `shown` still shows.
fn bare(plain: &[f32], shown: &[f32], parts: &[Vec<(i32, i32)>], floor: f32) -> (usize, usize) {
    let (mut there, mut open) = (0, 0);
    for p in parts {
        let k: Vec<usize> = p.iter().filter(|q| q.0 >= 0 && q.1 >= 0 && q.0 < W as i32 && q.1 < H as i32).map(|q| q.1 as usize * W + q.0 as usize).collect();
        // cut off by the edge: no sign
        if k.len() * 2 < p.len() {
            continue;
        }
        let was = spread(&k.iter().map(|i| plain[*i]).collect::<Vec<_>>());
        if was < floor {
            continue;
        }
        there += 1;
        open += (spread(&k.iter().map(|i| shown[*i] - plain[*i]).collect::<Vec<_>>()) < 0.35 * was) as usize;
    }
    (there, open)
}
/// The signs of a plate at a pose: nine parts of what is written.
fn cells(g: &Sign, p: &Pose) -> Vec<Vec<(i32, i32)>> {
    let k = p.h / g.h as f32;
    let (sn, cs) = p.turn.to_radians().sin_cos();
    (0..9)
        .map(|i| {
            let mut v = vec![];
            for b in 0..14 {
                for a in 0..14 {
                    let u = g.ink[0] + (g.ink[1] - g.ink[0]) * (i as f32 + (a as f32 + 0.5) / 14.0) / 9.0;
                    let w = g.ink[2] + (g.ink[3] - g.ink[2]) * (b as f32 + 0.5) / 14.0;
                    let (x, y) = ((u - 0.5) * g.w as f32 * k, (w - 0.5) * g.h as f32 * k);
                    v.push(((p.c[0] + cs * x - sn * y).floor() as i32, (p.c[1] + sn * x + cs * y).floor() as i32));
                }
            }
            v
        })
        .collect()
}
/// A cover that lies beside what it covers: every key of its middle is moved.
fn shifted(f: &Film, by: f32) {
    let seq = f.app.project().active().unwrap().id;
    f.app
        .engine
        .doc
        .edit("shift", "", |p| {
            let clip: u64 = f.clip[5..].parse().unwrap();
            let s = p.seq_mut(seq).unwrap();
            let c = s.clip_mut(clip).unwrap();
            let g = Arc::make_mut(c.grade.as_mut().unwrap());
            for n in g.nodes.iter_mut().filter(|n| n.label.starts_with("Privacy: ")) {
                for w in &mut n.windows {
                    let sc = pn_model::schemas::window();
                    let c = w.params.get(sc, sc.defs.iter().position(|d| d.id == "center").unwrap(), Time::ZERO);
                    w.params.set(sc, "center", [c[0] + by, c[1], 0.0, 0.0], None)?;
                }
            }
            Ok(())
        })
        .unwrap();
}
#[test]
fn plates_are_covered_wherever_they_go() {
    let signs: Vec<Sign> = ["B 7390 TZ", "KX 45 21", "AB 123 CD"].iter().map(|t| sign(t)).collect();
    let only = std::env::var("PRIVACY_SCENE").ok();
    let (mut lines, mut bad_all, mut all, mut lies, mut wrong) = (vec![], 0, 0, vec![], vec![]);
    for s in scenes().iter().filter(|s| only.as_deref().is_none_or(|o| s.name.contains(o))) {
        let Some(file) = movie(s.name, s.frames, "rgb24", |f| drawn(s, &signs, f)) else { return skips::missing("ffmpeg") };
        let f = film(file);
        let plain: Vec<Vec<f32>> = (0..s.frames).map(|k| f.seen(k)).collect();
        // what can be read of each plate in each frame, uncovered
        let floor = 0.25 * spread(&signs[0].px) * s.light;
        let frames = |shown: &dyn Fn(usize) -> Vec<f32>| -> (usize, Vec<usize>) {
            let (mut there, mut open) = (0, vec![]);
            for k in 0..s.frames {
                let now = shown(k);
                let (mut t, mut o) = (0, 0);
                for (which, way) in &s.plates {
                    if let Some(p) = way(k as f32) {
                        let r = bare(&plain[k], &now, &cells(&signs[*which], &p), floor);
                        (t, o) = (t + r.0, o + r.1);
                    }
                }
                there += (t > 0) as usize;
                if o > 0 {
                    open.push(k)
                }
            }
            (there, open)
        };
        let (there, open) = frames(&|k| plain[k].clone());
        assert!(there == open.len() && there * 10 >= s.frames * 8, "{}: {there} of {} frames show a plate", s.name, s.frames);
        if ["fast", "night", "blurred"].contains(&s.name) {
            assert_eq!(f.check("plates")["pass"], json!(false), "{}: uncovered", s.name);
        }
        let r = call(&f.app, "privacy", json!({"op": "find", "clips": [f.clip], "kinds": ["plates"]}));
        call(&f.app, "privacy", json!({"op": "apply", "review": r["review"]}));
        let shown: Vec<Vec<f32>> = (0..s.frames).map(|k| f.seen(k)).collect();
        let (_, open) = frames(&|k| shown[k].clone());
        // no more than that: the rest of the picture is as it was
        let k = s.frames / 2;
        let changed = plain[k].iter().zip(&shown[k]).filter(|(a, b)| (*a - *b).abs() > 0.03).count() as f32;
        let own: f32 = s.plates.iter().filter_map(|(w, way)| way(k as f32).map(|p| p.h * p.h * signs[*w].w as f32 / signs[*w].h as f32)).sum();
        assert!(changed < 9.0 * own, "{}: {changed} points for {own}", s.name);
        let o = f.check("plates");
        eprintln!("{} done", s.name);
        lines.push(format!("{:<20} {:>2} of {there} frames show some of it {open:?}; check: pass {} found {} not judged {} {}; entries {}", s.name, open.len(), o["pass"], o["plates_found"], o["frames_not_judged"], o["not_judged"], r["entries"].as_array().unwrap().len()));
        (bad_all, all) = (bad_all + open.len(), all + there);
        if o["pass"] == true && !open.is_empty() {
            lies.push(s.name)
        }
        if o["pass"] == false && open.is_empty() {
            wrong.push((s.name, o["plates"].clone(), o["not_judged"].clone()))
        }
        // a cover beside it is no cover
        if ["fast", "slow", "handheld"].contains(&s.name) {
            shifted(&f, 0.2);
            let now: Vec<Vec<f32>> = (0..s.frames).map(|k| f.seen(k)).collect();
            let (_, open) = frames(&|k| now[k].clone());
            let o = f.check("plates");
            let n = o["plates_found"].as_u64().unwrap() as usize;
            lines.push(format!("{:<20} a cover beside it: {} frames, {n} found", s.name, open.len()));
            assert!(o["pass"] == false && open.len() > 5 && n * 10 >= open.len() * 9, "{}: a cover beside it, {} frames: {o}", s.name, open.len());
        }
        let _ = std::fs::remove_file(&f.file);
        f.app.engine.shutdown(false);
    }
    println!("{}\n{bad_all} of {all} frames\nnot passed although covered: {wrong:?}", lines.join("\n"));
    assert!(lies.is_empty(), "the check says pass and is wrong: {lies:?}\n{}", lines.join("\n"));
    assert!(bad_all * 100 <= all, "{bad_all} of {all}\n{}", lines.join("\n"));
    // the plain ones are known to be covered
    for n in ["fast", "slow", "handheld"] {
        assert!(!wrong.iter().any(|w| w.0 == n), "{n}: {wrong:?}");
    }
}
#[test]
fn heads_are_covered_wherever_they_go() {
    const N: usize = 30;
    let (mut lines, mut bad_all, mut all, mut lies) = (vec![], 0, 0, vec![]);
    type Head = fn(usize) -> [f32; 2];
    let ways: [(&str, Head); 4] = [
        ("head fast", |i| [0.1 + 0.8 * i as f32 / 29.0, 0.45]),
        ("head through the edges", |i| [-0.1 + 1.2 * i as f32 / 29.0, 0.45]),
        ("head handheld", |i| { let d = shake(i as f32, 9.0); [0.5 + d[0] / W as f32, 0.45 + d[1] / H as f32] }),
        ("head slow", |i| [0.45 + 0.1 * i as f32 / 29.0, 0.45]),
    ];
    for (name, way) in ways {
        let at = |i: usize| vec![Place { who: Person { yaw: 0.2, ..Person::cast(0) }, head: way(i), size: 0.16 }];
        let Some(file) = movie(name, N, "bgra", |i| portrait(W as u32, H as u32, &at(i), 1.0).bgra) else { return skips::missing("ffmpeg") };
        let f = film(file);
        let plain: Vec<Vec<f32>> = (0..N).map(|k| f.seen(k)).collect();
        // eyes, nose and mouth: the middle of the head
        let parts = |k: usize| -> Vec<Vec<(i32, i32)>> {
            let (c, r) = (way(k), 0.16 * H as f32);
            (0..9)
                .map(|q| {
                    let (x, y) = (c[0] * W as f32 + ((q % 3) as f32 - 1.0) * r * 0.36, c[1] * H as f32 + ((q / 3) as f32 - 1.0) * r * 0.36);
                    (0..196).map(|p| ((x + ((p % 14) as f32 / 13.0 - 0.5) * r * 0.36) as i32, (y + ((p / 14) as f32 / 13.0 - 0.5) * r * 0.36) as i32)).collect()
                })
                .collect()
        };
        let count = |shown: &dyn Fn(usize) -> Vec<f32>| -> (usize, Vec<usize>) {
            let mut v = (0, vec![]);
            for k in 0..N {
                let (t, o) = bare(&plain[k], &shown(k), &parts(k), 0.03);
                v.0 += (t >= 3) as usize;
                if t >= 3 && o >= 2 {
                    v.1.push(k)
                }
            }
            v
        };
        let (there, open) = count(&|k| plain[k].clone());
        assert!(there == open.len() && there * 10 >= N * 8, "{name}: {there}");
        let r = call(&f.app, "privacy", json!({"op": "find", "clips": [f.clip]}));
        call(&f.app, "privacy", json!({"op": "apply", "review": r["review"]}));
        let shown: Vec<Vec<f32>> = (0..N).map(|k| f.seen(k)).collect();
        let (_, open) = count(&|k| shown[k].clone());
        let o = f.check("faces");
        lines.push(format!("{name:<24} {} of {there} frames {open:?}; check: pass {} found {} not judged {} {}", open.len(), o["pass"], o["faces_found"], o["frames_not_judged"], o["not_judged"]));
        (bad_all, all) = (bad_all + open.len(), all + there);
        if o["pass"] == true && !open.is_empty() {
            lies.push(name)
        }
        let _ = std::fs::remove_file(&f.file);
        f.app.engine.shutdown(false);
    }
    println!("{}\n{bad_all} of {all} frames", lines.join("\n"));
    assert!(lies.is_empty(), "{lies:?}\n{}", lines.join("\n"));
    assert!(bad_all * 100 <= all, "{bad_all} of {all}\n{}", lines.join("\n"));
}
