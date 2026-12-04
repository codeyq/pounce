//! Frames between frames, larger pictures and less noise by the system; repairs, removal, surfaces, skies, faces and lights of one's own, by command: each with
//! the footage that it is for, made here by a software encoder.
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
use std::process::{Command, Stdio};
use std::sync::Arc;

const W: u32 = 960;
const H: u32 = 540;
type Px = Vec<[f32; 4]>;
struct Rig {
    app: Arc<App>,
    dir: std::path::PathBuf,
    clip: String,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// A movie of `n` frames of `f` (BGRA) at 25 a second, and a clip of all of it.
    fn movie(name: &str, n: usize, f: impl Fn(usize) -> Vec<u8>) -> Option<Rig> {
        // what is found is this run's own
        static CACHE: std::sync::Once = std::sync::Once::new();
        CACHE.call_once(|| set_cache_dir(Some(std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/b_vision3/cache-{}", std::process::id())))));
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/b_vision3/{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("p.mp4");
        let Ok(mut child) = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-qp", "6", "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
            .arg(&file)
            .stdin(Stdio::piped())
            .spawn()
        else {
            pn_base::skips::missing("ffmpeg");
            return None;
        };
        let mut pipe = child.stdin.take().unwrap();
        for i in 0..n {
            pipe.write_all(&f(i)).unwrap()
        }
        drop(pipe);
        assert!(child.wait().unwrap().success());
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "T".into(), width: W, height: H, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, ..Default::default() })], ..Default::default() });
        let mut r = Rig { app: App::new(Engine::with(Document::new(p))), dir, clip: String::new() };
        let m = r.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
        r.clip = r.ok("place", json!({"source": {"media": m, "duration": format!("{n}f")}, "mode": "overwrite", "at": "0", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
        Some(r)
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value, String> {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        match self.call(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was done: {o}"),
            Err(e) => e,
        }
    }
    fn seq(&self) -> SequenceRef {
        self.app.engine.doc.snapshot().active().unwrap().clone()
    }
    fn clip(&self) -> ClipRef {
        self.seq().video[0].clips[0].clone()
    }
    /// Frame `i` of the timeline.
    fn picture(&self, i: i64) -> Px {
        let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(W, H) };
        pn_gpu::autorelease(|| self.app.engine.render_frame(&self.seq(), FrameRate::new(25, 1).from_frame(i), &o)).unwrap().px
    }
    fn fx(&self, kind: &str, v: Value) -> String {
        self.ok("fx", json!({"op": "add", "target": self.clip, "type": kind, "values": v}))["fx"][0].as_str().unwrap().to_string()
    }
    fn steps(&self) -> usize {
        self.app.engine.doc.history().len()
    }
    fn checked(&self) -> String {
        self.ok("project", json!({"op": "validate"})).to_string()
    }
}
fn far(a: [f32; 4], b: [f32; 4]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}
fn psnr(a: &Px, b: &Px, r: [usize; 4]) -> f64 {
    let (mut e, mut n) = (0.0, 0.0);
    for y in r[1]..r[1] + r[3] {
        for x in r[0]..r[0] + r[2] {
            let (p, q) = (a[y * W as usize + x], b[y * W as usize + x]);
            (0..3).for_each(|k| e += (p[k] as f64 - q[k] as f64).powi(2));
            n += 3.0
        }
    }
    -10.0 * (e / n).max(1e-9).log10()
}
const ALL: [usize; 4] = [0, 0, W as usize, H as usize];
fn hash(x: i64, y: i64, s: u64) -> f64 {
    let mut v = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ s.wrapping_mul(0x1656_67B1_9E37_79F9);
    v ^= v >> 29;
    v = v.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    v ^= v >> 32;
    (v & 0xffff) as f64 / 65535.0
}
fn noise(x: f64, y: f64, s: u64) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let f = |t: f64| t * t * (3.0 - 2.0 * t);
    let (u, v) = (f(x - i), f(y - j));
    let h = |a: i64, b: i64| hash(i as i64 + a, j as i64 + b, s);
    (h(0, 0) * (1.0 - u) + h(1, 0) * u) * (1.0 - v) + (h(0, 1) * (1.0 - u) + h(1, 1) * u) * v
}
fn paint(f: impl Fn(f64, f64) -> [f64; 3] + Sync) -> Vec<u8> {
    (0..H as usize)
        .into_par_iter()
        .flat_map_iter(|y| {
            let f = &f;
            (0..W as usize).flat_map(move |x| {
                let c = f(x as f64 + 0.5, y as f64 + 0.5);
                [c[2], c[1], c[0], 1.0].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
            })
        })
        .collect()
}
fn ground(x: f64, y: f64) -> [f64; 3] {
    let g = 0.2 + 0.4 * (0.5 * noise(x / 40.0, y / 40.0, 3) + 0.3 * noise(x / 15.0, y / 15.0, 4) + 0.2 * noise(x / 6.0, y / 6.0, 5));
    [g, g * 0.95, g * 0.85]
}

// ------------------------------------------------------------------ the frame processors by command
#[test]
fn frames_pictures_and_noise_are_set_by_command() {
    // (what is set for the cache is this test's own)
    let _home = pn_base::Home::new();
    let Some(r) = Rig::movie("system", 8, |i| paint(|x, y| ground(x - 6.0 * i as f64, y))) else { return };
    // between frames
    let n = r.steps();
    r.ok("speed", json!({"op": "quality", "clips": [r.clip], "mode": "ml"}));
    assert!(r.clip().retime == RetimeMode::Ml && r.steps() == n + 1);
    r.ok("history", json!({"op": "undo"}));
    assert!(r.clip().retime == RetimeMode::Nearest);
    r.ok("param_set", json!({"target": r.clip, "values": {"retime": "ml"}}));
    assert!(r.clip().retime == RetimeMode::Ml);
    let v = r.ok("param_get", json!({"target": r.clip}));
    assert!(v.to_string().contains("\"retime\":\"ml\""), "{v}");
    // larger, and it is seen
    let was = r.picture(2);
    r.ok("param_set", json!({"target": r.clip, "values": {"upscale": "2x", "upscale_by": "own", "upscale_sharp": 80, "upscale_noise": 10, "zoom": [1.4, 1.4]}}));
    let a = r.picture(2);
    r.ok("param_set", json!({"target": r.clip, "values": {"upscale": "off"}}));
    assert!(psnr(&a, &r.picture(2), ALL) < 60.0);
    let e = r.no("param_set", json!({"target": r.clip, "values": {"upscale": "5x"}}));
    assert!(e.contains("2x"), "{e}");
    // kept with its clip as it is drawn, every frame of it
    r.ok("param_set", json!({"target": r.clip, "values": {"upscale": "2x", "upscale_by": "system"}}));
    r.app.engine.cache.pretend(|s| s.mode = pn_engine::cache::Mode::Off);
    std::fs::create_dir_all(r.dir.join("kept")).unwrap();
    r.ok("cache", json!({"op": "set", "mode": "manual", "scale": "full", "folder": r.dir.join("kept")}));
    let c = r.ok("cache", json!({"op": "render", "clips": [r.clip]}));
    assert!(c["rendered"].as_i64().unwrap() + c["were_there"].as_i64().unwrap() == 8 && c["failed"] == 0, "{c}");
    let c = r.ok("cache", json!({"op": "verify", "clips": [r.clip], "samples": 200}));
    assert_eq!((c["compared"].as_i64(), c["equal"].as_i64()), (Some(8), Some(8)), "{c}");
    r.ok("param_set", json!({"target": r.clip, "values": {"upscale": "off"}}));
    // noise of a node
    r.ok("grade_node", json!({"op": "add", "clip": r.clip}));
    let node = format!("node:{}/{}", r.clip.trim_start_matches("clip:"), r.clip().grade.as_ref().unwrap().nodes[0].id);
    r.ok("param_set", json!({"target": node, "values": {"nr_ml": 60}}));
    let x = r.clip().grade.as_ref().unwrap().nodes[0].params.f(schemas::node(), schemas::np::NR_ML, Time::ZERO);
    assert_eq!(x, 60.0);
    r.picture(3);
}

// ------------------------------------------------------------------ fx-restore-dust
#[test]
fn marks_are_stamped_away() {
    let mark = |i: usize, x: f64, y: f64| i == 4 && (x - 400.0).hypot(y - 300.0) < 11.0;
    let Some(r) = Rig::movie("stamp", 10, |i| paint(|x, y| if mark(i, x, y) { [0.02; 3] } else { ground(x - 4.0 * i as f64, y) })) else { return };
    let clean = |i: usize| -> Px { paint(|x, y| ground(x - 4.0 * i as f64, y)).chunks(4).map(|c| [c[2], c[1], c[0], c[3]].map(|v| v as f32 / 255.0)).collect() };
    let f = r.fx("dust", json!({"find": false}));
    let around = [380, 280, 40, 40];
    let bad = psnr(&r.picture(4), &clean(4), around);
    let n = r.steps();
    let o = r.ok("fx", json!({"op": "stamp", "fx": f, "at": "4f", "points": [[400.0 / 960.0, 300.0 / 540.0]], "radius": 0.026}));
    assert!(o["frame"] == 4 && o["stamps_in_frame"] == 1 && r.steps() == n + 1, "{o}");
    let good = psnr(&r.picture(4), &clean(4), around);
    println!("{bad:.1} -> {good:.1} dB");
    assert!(good > bad + 15.0 && good > 30.0);
    // on a clip that lies elsewhere the place is the one that is seen
    r.ok("history", json!({"op": "undo"}));
    r.ok("param_set", json!({"target": r.clip, "values": {"zoom": [1.5, 1.5], "rotation": 30}}));
    let (s, c) = 30f64.to_radians().sin_cos();
    let (u, v) = ((400.0 - 480.0) * 1.5, (300.0 - 270.0) * 1.5);
    let seen = [480.0 + u * c - v * s, 270.0 + u * s + v * c];
    let dark = |p: &Px| p[seen[1] as usize * W as usize + seen[0] as usize][1] < 0.08;
    assert!(dark(&r.picture(4)));
    r.ok("fx", json!({"op": "stamp", "fx": f, "at": "4f", "points": [[seen[0] / 960.0, seen[1] / 540.0]], "radius": 0.039}));
    assert!(!dark(&r.picture(4)));
    r.ok("param_set", json!({"target": r.clip, "values": {"zoom": [1, 1], "rotation": 0}}));
    assert!(psnr(&r.picture(4), &clean(4), around) > 30.0);
    // cut in two and slowed: the second part begins at frame 3, the mark is mended where it is seen
    r.ok("edit", json!({"op": "split", "clips": [r.clip], "at": "3f"}));
    let second = r.seq().video[0].clips[1].clone();
    let i = second.start;
    assert!(psnr(&r.picture(FrameRate::new(25, 1).to_frame(i) + 1), &clean(4), around) > 30.0);
    r.ok("speed", json!({"op": "set", "clips": [format!("clip:{}", second.id)], "percent": 50}));
    let at = FrameRate::new(25, 1).to_frame(r.seq().video[0].clips[1].start) + 2;
    let (slow, want) = (r.picture(at), clean(4));
    println!("slowed: {:.1} dB", psnr(&slow, &want, around));
    assert!(psnr(&slow, &want, around) > 28.0);
    // taken away again; nothing there says so; what is not for it
    let f2 = format!("fx:{}", r.seq().video[0].clips[1].fx[0].id);
    r.ok("fx", json!({"op": "stamp", "fx": f2, "at": format!("{at}f"), "points": [[400.0 / 960.0, 300.0 / 540.0]], "erase": true}));
    assert!(psnr(&r.picture(at), &want, around) < 24.0);
    let e = r.no("fx", json!({"op": "stamp", "fx": f2, "at": format!("{at}f"), "points": [[0.1, 0.1]], "erase": true}));
    assert!(e.contains("no stamp"), "{e}");
    let g = r.fx("vignette", json!({}));
    assert!(r.no("fx", json!({"op": "stamp", "fx": g, "points": [[0.1, 0.1]]})).contains("dust"));
    assert!(r.no("fx", json!({"op": "stamp", "fx": f, "points": []})).contains("points"));
    assert!(r.no("fx", json!({"op": "stamp", "fx": f, "points": [[0.5, 0.5]], "radius": 3})).contains("radius"));
}
#[test]
fn dead_pixels_are_found_in_the_clip() {
    let dead = [(200usize, 100usize), (201, 100), (700, 400)];
    let Some(r) = Rig::movie("dead", 12, |i| {
        let mut p = paint(|x, y| { let g = 0.3 + 0.15 * ((x - 7.0 * i as f64) * 0.02).sin() * (y * 0.03).cos(); [g, g, g] });
        dead.iter().for_each(|(x, y)| p[(y * W as usize + x) * 4..][..3].fill(255));
        p
    }) else { return };
    let f = r.fx("dead_pixels", json!({}));
    let n = r.steps();
    let o = r.ok("fx", json!({"op": "dead_pixels", "fx": f}));
    let got: Vec<(usize, usize)> = o["pixels"].as_array().unwrap().iter().map(|p| (p[0].as_f64().unwrap() as usize, p[1].as_f64().unwrap() as usize)).collect();
    println!("{got:?}");
    assert!(dead.iter().all(|d| got.contains(d)) && got.len() <= 5 && r.steps() == n + 1, "{got:?}");
    let p = r.picture(5);
    for (x, y) in dead {
        assert!(p[y * W as usize + x][1] < 0.7, "({x}, {y}) {:?}", p[y * W as usize + x])
    }
    r.ok("history", json!({"op": "undo"}));
    assert!(r.picture(5)[100 * W as usize + 200][1] > 0.8);
}
#[test]
fn bad_frames_are_replaced() {
    let Some(r) = Rig::movie("frames", 14, |i| paint(|x, y| if i == 5 || i == 6 || i == 10 { [0.9, 0.1, 0.8] } else { ground(x - 5.0 * i as f64, y) })) else { return };
    let clean = |i: usize| -> Px { paint(|x, y| ground(x - 5.0 * i as f64, y)).chunks(4).map(|c| [c[2], c[1], c[0], c[3]].map(|v| v as f32 / 255.0)).collect() };
    let n = r.steps();
    let o = r.ok("fx", json!({"op": "repair", "target": r.clip, "at": "5f", "to": "6f"}));
    assert!(o["frames"] == 2 && r.steps() == n + 1, "{o}");
    let d = [5usize, 6].map(|i| psnr(&r.picture(i as i64), &clean(i), ALL));
    println!("{d:.1?}");
    assert!(d.iter().all(|d| *d > 28.0), "{d:?}");
    // another place, by the same effect; the first one stays
    let o2 = r.ok("fx", json!({"op": "repair", "target": r.clip, "at": "10f", "by": "before"}));
    assert_eq!(o["fx"], o2["fx"]);
    assert!(psnr(&r.picture(10), &clean(9), ALL) > 28.0 && psnr(&r.picture(5), &clean(4), ALL) > 28.0);
    for i in [3i64, 4, 7, 9, 11] {
        assert!(psnr(&r.picture(i), &clean(i as usize), ALL) > 34.0, "{i}");
    }
    // back
    r.ok("fx", json!({"op": "repair", "target": o["fx"], "at": "5f", "to": "6f", "erase": true}));
    assert!(psnr(&r.picture(5), &clean(5), ALL) < 15.0 && psnr(&r.picture(10), &clean(9), ALL) > 28.0);
    assert!(r.no("fx", json!({"op": "repair", "target": r.clip, "at": "6f", "to": "5f"})).contains("before"));
    assert!(r.no("fx", json!({"op": "repair", "target": r.clip, "at": "90f"})).contains("outside"));
}

/// Where one side of a recording has no good frame that is said; where neither has, it is refused, and when it comes to be so later it is told by the checks and by the render.
#[test]
fn frames_without_a_good_one_are_said() {
    let Some(r) = Rig::movie("no-good", 12, |i| paint(|x, y| if i < 3 { [0.9, 0.1, 0.8] } else { ground(x - 4.0 * i as f64, y) })) else { return };
    let n = r.steps();
    let e = r.no("fx", json!({"op": "repair", "target": r.clip, "at": "0f", "to": "11f"}));
    assert!(e.contains("no good frame would be near"), "{e}");
    assert_eq!(r.steps(), n, "nothing was done");
    let o = r.ok("fx", json!({"op": "repair", "target": r.clip, "at": "0f", "to": "2f"}));
    assert!(o["note"].as_str().is_some_and(|s| s.contains("no good frame before them")), "{o}");
    let o2 = r.ok("fx", json!({"op": "repair", "target": r.clip, "at": "6f"}));
    assert!(o2.get("note").is_none(), "{o2}");
    assert!(!r.checked().contains("no good one near"), "{}", r.checked());
    // (until nothing else of the recording is left: the effect is on in all of it)
    r.ok("fx", json!({"op": "reset", "fx": o["fx"]}));
    r.ok("param_set", json!({"target": o["fx"], "values": {"active": true}}));
    assert!(r.checked().contains("no good one near"), "{}", r.checked());
    let was = r.picture(1);
    let bad = was.iter().filter(|c| c[0] > 0.6 && c[1] < 0.3 && c[2] > 0.6).count();
    assert!(bad > was.len() * 9 / 10, "nothing is made up: {bad}");
}

// ------------------------------------------------------------------ fx-object-removal
/// Somebody who walks through a picture that stands still is taken out of it by what the frames before and after show.
#[test]
fn a_person_is_taken_out() {
    let at = |i: usize| Place { who: Person::cast(1), head: [0.1 + 0.026 * i as f32, 0.4], size: 0.16 };
    let Some(r) = Rig::movie("remove", 30, |i| portrait(W, H, &[at(i)], 1.0).bgra) else { return };
    let bare: Px = portrait(W, H, &[], 1.0).bgra.chunks(4).map(|c| [c[2], c[1], c[0], c[3]].map(|v| v as f32 / 255.0)).collect();
    r.fx("remove", json!({"what": "people", "frames": 14, "looks": 4, "grow": 12}));
    assert!(r.checked().contains("people and things have not been found"), "{}", r.checked());
    let o = r.ok("mask", json!({"op": "make", "clip": r.clip}));
    assert!(o["made"].to_string().contains("people"), "{o}");
    assert!(!r.checked().contains("people and things have not been found"));
    assert_eq!(r.ok("mask", json!({"op": "make", "clip": r.clip}))["made"], json!([]), "not again");
    for i in [12usize, 16, 20] {
        let x = (at(i).head[0] * W as f32) as usize;
        let here = [x.saturating_sub(90), 120, 180, 400];
        let (got, with) = (r.picture(i as i64), portrait(W, H, &[at(i)], 1.0).bgra.chunks(4).map(|c| [c[2], c[1], c[0], c[3]].map(|v| v as f32 / 255.0)).collect::<Px>());
        let (a, b) = (psnr(&got, &bare, here), psnr(&with, &bare, here));
        println!("frame {i}: {b:.1} with the person, {a:.1} dB without");
        assert!(a > 30.0 && a > b + 12.0, "{a} {b}");
    }
}

// ------------------------------------------------------------------ fx-surface-track
fn cloth(u: f64, v: f64, t: f64) -> [f64; 2] {
    let p = t * 0.25;
    [280.0 + 380.0 * u + 9.0 * ((v * 5.0 + p).sin() - (v * 5.0).sin()) + 3.0 * t, 120.0 + 270.0 * v + 8.0 * ((u * 6.0 + p).sin() - (u * 6.0).sin())]
}
fn cloth_back(p: [f64; 2], t: f64) -> [f64; 2] {
    let mut q = [(p[0] - 280.0 - 3.0 * t) / 380.0, (p[1] - 120.0) / 270.0];
    for _ in 0..8 {
        let c = cloth(q[0], q[1], t);
        q = [q[0] + (p[0] - c[0]) / 380.0, q[1] + (p[1] - c[1]) / 270.0]
    }
    q
}
#[test]
fn a_graphic_stays_on_the_cloth() {
    let weave = |u: f64, v: f64| { let (x, y) = (u * 380.0, v * 270.0); let g = 0.25 + 0.4 * (0.5 * noise(x / 22.0, y / 22.0, 3) + 0.3 * noise(x / 9.0, y / 9.0, 4) + 0.2 * noise(x / 4.0, y / 4.0, 5)); [g, g * 0.8, g * 0.6] };
    let Some(r) = Rig::movie("cloth", 24, |i| paint(|x, y| { let q = cloth_back([x, y], i as f64); if (0.0..1.0).contains(&q[0]) && (0.0..1.0).contains(&q[1]) { weave(q[0], q[1]) } else { [0.1, 0.12, 0.15] } })) else { return };
    let corners: Vec<[f64; 2]> = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|c: [f64; 2]| { let p = cloth(c[0], c[1], 0.0); [p[0] / W as f64, p[1] / H as f64] }).to_vec();
    let n = r.steps();
    let o = r.ok("motion_track", json!({"op": "surface", "target": r.clip, "points": corners, "at": "0"}));
    assert!(r.steps() == n + 1 && o["fx"].as_str().is_some() && o["frames"] == 24, "{o}");
    // what lies on it: a red picture with a green left half
    let img = r.dir.join("g.png");
    let px = (0..W * H).map(|i| if i % W < W / 2 { [0.0, 1.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0, 1.0] }).collect();
    std::fs::write(&img, pn_media::encode_image(&pn_media::Image { w: W, h: H, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = r.ok("media_import", json!({"paths": [img]}))["imported"][0]["id"].clone();
    let g = r.ok("fx", json!({"op": "graphic", "fx": o["fx"], "source": m}));
    assert!(g["comp"].as_str().is_some(), "{g}");
    // whether the picture at a frame of the timeline shows the graphic where the cloth is in a frame of the recording
    let lies = |at: i64, source: f64, back: &dyn Fn([f64; 2]) -> [f64; 2]| -> (usize, usize) {
        let p = r.picture(at);
        let (mut right, mut all) = (0, 0);
        for j in 1..16 {
            for i in 1..16 {
                let (u, v) = (i as f64 / 16.0, j as f64 / 16.0);
                if (u - 0.5).abs() < 0.04 {
                    continue;
                }
                let q = back(cloth(u, v, source));
                let (x, y) = (q[0] as usize, q[1] as usize);
                if x >= W as usize || y >= H as usize {
                    continue;
                }
                let c = p[y * W as usize + x];
                all += 1;
                right += if u < 0.5 { c[1] > c[0] + 0.4 } else { c[0] > c[1] + 0.4 } as usize
            }
        }
        (right, all)
    };
    let same = |p: [f64; 2]| p;
    for i in [0i64, 8, 16, 23] {
        let (a, b) = lies(i, i as f64, &same);
        println!("frame {i}: {a} of {b}");
        assert!(a * 100 >= b * 97, "{a} of {b}");
        // the corners of the frame are as they were
        assert!(far(r.picture(i)[10 * W as usize + 10], [0.1, 0.12, 0.15, 1.0]) < 0.03);
    }
    // cut: the second part, and slowed to half
    r.ok("edit", json!({"op": "split", "clips": [r.clip], "at": "10f"}));
    let second = r.seq().video[0].clips[1].id;
    r.ok("speed", json!({"op": "set", "clips": [format!("clip:{second}")], "percent": 50}));
    let (a, b) = lies(10 + 8, 14.0, &same);
    println!("cut and slowed: {a} of {b}");
    assert!(a * 100 >= b * 97, "{a} of {b}");
    // turned and smaller
    r.ok("param_set", json!({"target": format!("clip:{second}"), "values": {"rotation": 20, "zoom": [0.8, 0.8]}}));
    let turned = |p: [f64; 2]| { let (s, c) = 20f64.to_radians().sin_cos(); let (x, y) = ((p[0] - 480.0) * 0.8, (p[1] - 270.0) * 0.8); [480.0 + x * c - y * s, 270.0 + x * s + y * c] };
    let (a, b) = lies(10 + 8, 14.0, &turned);
    println!("turned: {a} of {b}");
    assert!(a * 100 >= b * 97, "{a} of {b}");
    // nested
    let all: Vec<String> = r.seq().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
    r.ok("compound", json!({"op": "create", "clips": all, "name": "N"}));
    let (a, b) = lies(10 + 8, 14.0, &turned);
    println!("nested: {a} of {b}");
    assert!(a * 100 >= b * 97, "{a} of {b}");
    // what says no
    assert!(r.no("motion_track", json!({"op": "surface", "target": format!("clip:{}", r.seq().video[0].clips[0].id), "points": corners})).contains("compound"));
    assert!(!r.checked().contains("surfaces have not been followed"));
}
#[test]
fn what_cannot_be_followed_says_so() {
    let Some(r) = Rig::movie("flat", 6, |_| paint(|_, _| [0.4; 3])) else { return };
    let e = r.no("motion_track", json!({"op": "surface", "target": r.clip, "points": [[0.2, 0.2], [0.8, 0.2], [0.8, 0.8], [0.2, 0.8]], "at": "0"}));
    assert!(e.contains("too little to follow"), "{e}");
    let e = r.no("motion_track", json!({"op": "surface", "target": r.clip, "points": [[0.2, 0.2], [0.8, 0.2]], "at": "0"}));
    assert!(e.contains("four corners"), "{e}");
    let f = r.fx("surface", json!({}));
    assert!(r.no("fx", json!({"op": "graphic", "fx": f, "source": "media:99999"})).contains("there is no media:99999"));
    assert!(r.no("fx", json!({"op": "graphic", "fx": f, "source": "what"})).contains("comp:5"));
    assert!(r.clip().fx.iter().all(|e| e.comp == 0));
}

// ------------------------------------------------------------------ fx-sky, fx-relight
fn hills(x: f64) -> f64 {
    250.0 + 40.0 * (x / 140.0).sin()
}
#[test]
fn a_sky_is_found_and_replaced() {
    let Some(r) = Rig::movie("sky", 12, |i| paint(|x, y| if y < hills(x + 3.0 * i as f64) { let t = y / 300.0; [0.3 + 0.35 * t, 0.5 + 0.3 * t, 0.85 + 0.08 * t] } else { let g = ground(x + 3.0 * i as f64, y); [g[0] * 0.7, g[1], g[2] * 0.5] })) else { return };
    let f = r.fx("sky", json!({"top": [1, 0, 0, 1], "horizon": [1, 0, 0, 1], "clouds": 0, "relight": 0, "haze": 0}));
    assert!(r.checked().contains("the sky has not been found"));
    r.ok("mask", json!({"op": "make", "clip": r.clip}));
    assert!(!r.checked().contains("the sky has not been found"));
    for i in [0i64, 6, 11] {
        let p = r.picture(i);
        let (mut right, mut all) = (0, 0);
        for y in (0..H as usize).step_by(9) {
            for x in (0..W as usize).step_by(9) {
                let d = y as f64 - hills(x as f64 + 3.0 * i as f64);
                if d.abs() < 6.0 {
                    continue;
                }
                let c = p[y * W as usize + x];
                all += 1;
                right += ((c[0] > 0.8 && c[1] < 0.15) == (d < 0.0)) as usize
            }
        }
        println!("frame {i}: {right} of {all}");
        assert!(right * 100 >= all * 99, "{right} of {all}");
    }
    // by a composition (a medium), and back
    let img = r.dir.join("s.png");
    let px = (0..W * H).map(|_| [0.0, 0.9, 0.1, 1.0]).collect();
    std::fs::write(&img, pn_media::encode_image(&pn_media::Image { w: W, h: H, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = r.ok("media_import", json!({"paths": [img]}))["imported"][0]["id"].clone();
    r.ok("fx", json!({"op": "graphic", "fx": f, "source": m}));
    let c = r.picture(3)[20 * W as usize + 100];
    assert!(c[1] > 0.8 && c[0] < 0.2, "{c:?}");
    r.ok("fx", json!({"op": "graphic", "fx": f, "source": "none"}));
    assert!(r.picture(3)[20 * W as usize + 100][0] > 0.8);
    // as a window of a grade: the sky alone
    r.ok("fx", json!({"op": "clear", "target": r.clip}));
    let was = r.picture(3);
    r.ok("grade_node", json!({"op": "add", "clip": r.clip}));
    let node = format!("node:{}/{}", r.clip.trim_start_matches("clip:"), r.clip().grade.as_ref().unwrap().nodes[0].id);
    let o = r.ok("mask", json!({"op": "object", "clip": r.clip, "subject": "sky", "target": node}));
    assert!(o["covers"].as_f64().unwrap() > 0.35 && o["covers"].as_f64().unwrap() < 0.6, "{o}");
    r.ok("param_set", json!({"target": node, "values": {"exposure": -2}}));
    let now = r.picture(3);
    assert!(far(now[20 * W as usize + 100], was[20 * W as usize + 100]) > 0.2 && far(now[500 * W as usize + 100], was[500 * W as usize + 100]) < 0.01);
    // no sky, no window; faces are none
    let e = r.no("mask", json!({"op": "object", "clip": r.clip, "subject": "faces"}));
    assert!(e.contains("no window"), "{e}");
}
#[test]
fn lights_want_the_form_of_things() {
    let Some(r) = Rig::movie("light", 6, |i| portrait(W, H, &[Place { who: Person::cast(1), head: [0.4 + 0.01 * i as f32, 0.42], size: 0.22 }], 1.0).bgra) else { return };
    let was = r.picture(3);
    let f = r.fx("relight", json!({"ambient": 30, "type1": "point", "at1": [0.15, 0.3], "power1": 200}));
    assert!(r.checked().contains("have not been"));
    r.ok("mask", json!({"op": "make", "clip": r.clip}));
    assert!(!r.checked().contains("have not been"), "{}", r.checked());
    let lit = r.picture(3);
    // brighter on the side of the light
    let of = |p: &Px, x: usize| (200..260).map(|y| p[y * W as usize + x][1]).sum::<f32>() / 60.0;
    assert!(of(&lit, 60) / of(&was, 60) > of(&lit, 900) / of(&was, 900) * 1.15, "{} {}", of(&lit, 60) / of(&was, 60), of(&lit, 900) / of(&was, 900));
    r.ok("param_set", json!({"target": f, "values": {"view": "normals"}}));
    r.picture(3);
}

// ------------------------------------------------------------------ fx-face-retouch
#[test]
fn faces_are_found_and_followed() {
    let at = |i: usize| Place { who: Person::cast(1), head: [0.35 + 0.006 * i as f32, 0.42], size: 0.24 };
    let Some(r) = Rig::movie("face", 20, |i| portrait(W, H, &[at(i)], 1.0).bgra) else { return };
    let was: Vec<Px> = [2i64, 10, 18].map(|i| r.picture(i)).to_vec();
    r.fx("face", json!({"lips": [0.1, 0.1, 1.0, 1.0], "lips_amount": 100, "smooth": 60}));
    assert!(r.checked().contains("faces have not been found"));
    r.ok("mask", json!({"op": "make", "clip": r.clip}));
    assert!(!r.checked().contains("faces have not been found"));
    for (k, i) in [2usize, 10, 18].into_iter().enumerate() {
        let p = r.picture(i as i64);
        // what became blue lies at the mouth of the head, and goes with it
        let (mut n, mut x) = (0.0, 0.0);
        let mut beside = 0.0f32;
        let (hx, hy, s) = (at(i).head[0] * W as f32, at(i).head[1] * H as f32, 0.24 * H as f32);
        for q in 0..p.len() {
            let (a, b) = ((q % W as usize) as f32 + 0.5, (q / W as usize) as f32 + 0.5);
            let d = (p[q][2] - p[q][0]) - (was[k][q][2] - was[k][q][0]);
            if d > 0.12 {
                n += 1.0;
                x += a
            }
            if ((a - hx) / (1.5 * s)).hypot((b - hy) / (1.9 * s)) > 1.0 {
                beside = beside.max(far(p[q], was[k][q]))
            }
        }
        println!("frame {i}: {n} px at {:.1}, the head is at {hx:.1}; beside it {beside:.5}", x / n);
        assert!(n > 60.0 && (x / n - hx).abs() < 0.12 * s && beside == 0.0, "{n} {} {hx} {beside}", x / n);
    }
}

// ------------------------------------------------------------------ they go with their recording
/// What an effect makes of frame 14 of the recording is what it makes of it in the second part of a cut clip that is slowed to half, when that is turned and made
/// smaller (as the picture is), and inside of a compound.
fn follows(r: &Rig, name: &str, kind: &str, v: Value) {
    let plain = r.picture(14);
    r.fx(kind, v);
    r.ok("mask", json!({"op": "make", "clip": r.clip}));
    let want = r.picture(14);
    assert!(psnr(&plain, &want, ALL) < 45.0, "{name}: it is seen");
    r.ok("edit", json!({"op": "split", "clips": [r.clip], "at": "10f"}));
    let second = format!("clip:{}", r.seq().video[0].clips[1].id);
    r.ok("speed", json!({"op": "set", "clips": [second], "percent": 50}));
    let cut = psnr(&r.picture(18), &want, ALL);
    r.ok("param_set", json!({"target": second, "values": {"rotation": 20, "zoom": [0.8, 0.8]}}));
    let turned = r.picture(18);
    // the picture itself, turned by the book
    let (s, c) = 20f64.to_radians().sin_cos();
    let (mut e, mut n) = (0.0, 0.0);
    for y in 0..H as usize {
        for x in 0..W as usize {
            let (a, b) = ((x as f64 + 0.5 - W as f64 / 2.0) / 0.8, (y as f64 + 0.5 - H as f64 / 2.0) / 0.8);
            let q = [W as f64 / 2.0 + a * c + b * s - 0.5, H as f64 / 2.0 - a * s + b * c - 0.5];
            if q[0] < 8.0 || q[1] < 8.0 || q[0] > W as f64 - 9.0 || q[1] > H as f64 - 9.0 {
                continue;
            }
            let (i, j) = (q[0] as usize, q[1] as usize);
            let (fx, fy) = ((q[0] - i as f64) as f32, (q[1] - j as f64) as f32);
            for k in 0..3 {
                let at = |u: usize, v: usize| want[(j + v) * W as usize + i + u][k];
                let m = (at(0, 0) * (1.0 - fx) + at(1, 0) * fx) * (1.0 - fy) + (at(0, 1) * (1.0 - fx) + at(1, 1) * fx) * fy;
                e += (m as f64 - turned[y * W as usize + x][k] as f64).powi(2);
                n += 1.0
            }
        }
    }
    let turn = -10.0 * (e / n as f64).max(1e-9).log10();
    let all: Vec<String> = r.seq().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
    r.ok("compound", json!({"op": "create", "clips": all, "name": "N"}));
    let nested = psnr(&r.picture(18), &turned, ALL);
    println!("{name}: cut and slowed {cut:.1} dB, turned {turn:.1}, nested {nested:.1}");
    // (what is taken out: at half the speed the frames beside are half as far away, and show less of what was behind)
    assert!(cut > if kind == "remove" { 36.0 } else { 45.0 } && turn > 30.0 && nested > 45.0, "{name}: {cut} {turn} {nested}");
}
#[test]
fn what_is_found_goes_with_its_recording() {
    let at = |i: usize| Place { who: Person::cast(1), head: [0.3 + 0.012 * i as f32, 0.42], size: 0.22 };
    for (name, kind, v) in [
        ("face", "face", json!({"lips": [0.1, 0.1, 1.0, 1.0], "lips_amount": 100, "eyes_size": 80, "slim": 80})),
        ("removal", "remove", json!({"what": "people", "frames": 14, "looks": 4, "grow": 12})),
        ("light", "relight", json!({"ambient": 20, "type1": "point", "at1": [0.2, 0.3], "power1": 200})),
    ] {
        let Some(r) = Rig::movie(&format!("go-{kind}"), 24, |i| portrait(W, H, &[at(i)], 1.0).bgra) else { return };
        follows(&r, name, kind, v)
    }
    let Some(r) = Rig::movie("go-sky", 24, |i| paint(|x, y| if y < hills(x + 3.0 * i as f64) { let t = y / 300.0; [0.3 + 0.35 * t, 0.5 + 0.3 * t, 0.85 + 0.08 * t] } else { let g = ground(x + 3.0 * i as f64, y); [g[0] * 0.7, g[1], g[2] * 0.5] })) else { return };
    follows(&r, "sky", "sky", json!({"top": [0.9, 0.3, 0.1, 1], "horizon": [1, 0.7, 0.3, 1], "clouds": 60, "speed": 0, "relight": 60}));
}
