//! (ai-privacy) Screens whose places are known in every frame, however they and the camera move: what they show is measured in the finished picture against
//! those places, not against what a detector finds; and a check that says "pass" must be right.
#[path = "../../vision/tests/common/displays.rs"]
mod displays;
use displays::{Room, Screen, Shows};
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

const W: usize = 1280;
const H: usize = 720;
const FRAMES: usize = 40;
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
fn call(app: &Arc<App>, tool: &str, a: Value) -> Value {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
struct Scene {
    name: &'static str,
    room: Room,
    /// The screens of a frame.
    at: Box<dyn Fn(f32) -> Vec<Screen> + Sync>,
    /// Something that stands in front: x0, x1 as shares.
    post: Option<[f32; 2]>,
}
fn one(x: f32, y: f32, w: f32, h: f32, frame: f32, turn: f32, away: f32, shows: Shows) -> Screen {
    Screen { c: [x * W as f32, y * H as f32], size: [w, h], frame, turn, away, shows, light: 1.0 }
}
fn scenes() -> Vec<Scene> {
    let s = |name, room, at: Box<dyn Fn(f32) -> Vec<Screen> + Sync>| Scene { name, room, at, post: None };
    let k = |t: f32| t / (FRAMES - 1) as f32;
    vec![
        s("a monitor stands", Room::Wall, Box::new(|_| vec![one(0.5, 0.45, 480.0, 280.0, 13.0, 0.0, 0.0, Shows::Page)])),
        s("the camera pans", Room::Street, Box::new(move |t| vec![one(0.2 + 0.55 * k(t), 0.45, 420.0, 250.0, 12.0, 0.0, 0.05, Shows::Table)])),
        s("handheld", Room::Wall, Box::new(|t| vec![one(0.5 + 0.02 * (t * 0.7).sin(), 0.45 + 0.025 * (t * 0.5 + 1.0).cos(), 440.0, 260.0, 12.0, 1.5 * (t * 0.4).sin(), 0.05, Shows::Page)])),
        s("comes near", Room::Wall, Box::new(move |t| vec![one(0.45 + 0.05 * k(t), 0.48, 200.0 + 320.0 * k(t), 120.0 + 190.0 * k(t), 6.0 + 9.0 * k(t), 0.0, 0.0, Shows::Night)])),
        s("turns away", Room::Street, Box::new(move |t| vec![one(0.5, 0.45, 430.0 - 120.0 * k(t), 260.0, 12.0, 0.0, 0.5 * k(t), Shows::Page)])),
        s("a telephone in the hand", Room::Street, Box::new(|t| vec![one(0.45 + 0.03 * (t * 0.3).sin(), 0.5 + 0.02 * (t * 0.45).cos(), 180.0, 370.0, 11.0, 8.0 * (t * 0.2).sin(), 0.05, Shows::Chat)])),
        s("goes out of the picture", Room::Wall, Box::new(move |t| vec![one(0.6 + 0.65 * k(t), 0.45, 360.0, 220.0, 11.0, 0.0, 0.0, Shows::Table)])),
        s("in the dark", Room::Dark, Box::new(move |t| vec![one(0.35 + 0.2 * k(t), 0.5, 460.0, 270.0, 12.0, 0.0, 0.0, Shows::Film)])),
        s("two of them", Room::Wall, Box::new(move |t| vec![one(0.24 + 0.03 * (t * 0.2).sin(), 0.42, 330.0, 200.0, 10.0, 0.0, 0.0, Shows::Page), one(0.72 - 0.08 * k(t), 0.5, 340.0, 210.0, 10.0, 0.0, 0.0, Shows::Chat)])),
        Scene { post: Some([0.5, 0.56]), ..s("behind a post", Room::Street, Box::new(move |t| vec![one(0.25 + 0.5 * k(t), 0.45, 320.0, 200.0, 10.0, 0.0, 0.0, Shows::Page)])) },
    ]
}
fn drawn(s: &Scene, f: usize) -> Vec<u8> {
    let mut px = displays::drawn(W as u32, H as u32, s.room, &(s.at)(f as f32), f as f32);
    if let Some([a, b]) = s.post {
        for y in 0..H {
            for x in (a * W as f32) as usize..(b * W as f32) as usize {
                let o = (y * W + x) * 3;
                px[o..o + 3].copy_from_slice(&[70, 66, 60]);
            }
        }
    }
    px
}
fn movie(name: &str, draw: impl Fn(usize) -> Vec<u8>) -> Option<PathBuf> {
    let dir = root().join("target/scratch/privacy");
    std::fs::create_dir_all(&dir).ok()?;
    let out = dir.join(format!("{}-{}.mp4", name.replace(' ', "-"), std::process::id()));
    let mut c = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-crf", "14", "-g", "25", "-pix_fmt", "yuv420p"])
        .arg(&out)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let mut pipe = c.stdin.take()?;
    for f in 0..FRAMES {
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
    fn check(&self) -> Value {
        call(&self.app, "privacy", json!({"op": "check", "clips": [self.clip], "kinds": ["screens"]}))
    }
}
/// Parts of a screen, six by five, and points of each (in points of the picture).
fn parts(s: &Screen) -> Vec<Vec<(i32, i32)>> {
    (0..30)
        .map(|i| {
            let (a, b) = ((i % 6) as f32 / 6.0, (i / 6) as f32 / 5.0);
            let mut v = vec![];
            for q in 0..24 {
                for p in 0..24 {
                    let c = s.point(a + (p as f32 + 0.5) / 24.0 / 6.0, b + (q as f32 + 0.5) / 24.0 / 5.0);
                    v.push((c[0].floor() as i32, c[1].floor() as i32));
                }
            }
            v
        })
        .collect()
}
/// What is fine in a list of points: their differences from the mean of their neighbours in it (24 in a line).
fn fine(v: &[f32]) -> Vec<f32> {
    let n = 24usize;
    (0..v.len())
        .map(|k| {
            let (x, y) = (k % n, k / n);
            let (mut sum, mut m) = (0.0, 0.0);
            for j in y.saturating_sub(3)..(y + 4).min(n) {
                for i in x.saturating_sub(3)..(x + 4).min(n) {
                    sum += v[j * n + i];
                    m += 1.0;
                }
            }
            v[k] - sum / m
        })
        .collect()
}
fn spread(v: &[f32]) -> f32 {
    let m = v.iter().sum::<f32>() / v.len().max(1) as f32;
    (v.iter().map(|x| (x - m) * (x - m)).sum::<f32>() / v.len().max(1) as f32).sqrt()
}
/// (parts that show something, parts of which the finished picture still shows it)
fn open(plain: &[f32], now: &[f32], list: &[Screen], post: Option<[f32; 2]>) -> (usize, usize) {
    let (mut there, mut shown) = (0, 0);
    let hidden = |x: i32| post.is_some_and(|[a, b]| x as f32 >= a * W as f32 - 2.0 && x as f32 <= b * W as f32 + 2.0);
    for p in list.iter().flat_map(parts) {
        // at the edge of the picture or behind something: no part
        if p.iter().any(|q| q.0 < 0 || q.1 < 0 || q.0 >= W as i32 || q.1 >= H as i32 || hidden(q.0)) {
            continue;
        }
        let at = |v: &[f32]| fine(&p.iter().map(|q| v[q.1 as usize * W + q.0 as usize]).collect::<Vec<_>>());
        let (a, b) = (at(plain), at(now));
        let was = spread(&a);
        if was < 0.02 {
            continue;
        }
        there += 1;
        // how much of it is left: what is the same in both
        let same = a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>() / a.iter().map(|x| x * x).sum::<f32>();
        shown += (same > 0.3) as usize;
    }
    (there, shown)
}
/// A cover that lies beside what it covers.
fn shifted(f: &Film, by: f32) {
    let seq = f.app.project().active().unwrap().id;
    let edit = |p: &mut Project| {
        let clip: u64 = f.clip[5..].parse().unwrap();
        let c = p.seq_mut(seq).unwrap().clip_mut(clip).unwrap();
        let g = Arc::make_mut(c.grade.as_mut().unwrap());
        for w in g.nodes.iter_mut().filter(|n| n.label.starts_with("Privacy: ")).flat_map(|n| &mut n.windows) {
            let sc = pn_model::schemas::window();
            let c = w.params.get(sc, sc.defs.iter().position(|d| d.id == "center").unwrap(), Time::ZERO);
            w.params.set(sc, "center", [c[0] + by, c[1], 0.0, 0.0], None)?;
        }
        Ok(())
    };
    f.app.engine.doc.edit("shift", "", edit).unwrap();
}
/// At most one part of a hundred is missed over all scenes, and none in the plain ones; nothing is covered that is not about a screen; a check says pass when
/// and only when nothing is seen.
#[test]
fn what_screens_show_is_covered_wherever_they_go() {
    let only = std::env::var("PRIVACY_SCENE").ok();
    let (mut lines, mut missed, mut all, mut lies, mut refused) = (vec![], 0, 0, vec![], vec![]);
    for s in scenes().iter().filter(|s| only.as_deref().is_none_or(|o| s.name.contains(o))) {
        let Some(file) = movie(s.name, |f| drawn(s, f)) else { return skips::missing("ffmpeg") };
        let f = film(file);
        let plain: Vec<Vec<f32>> = (0..FRAMES).map(|k| f.seen(k)).collect();
        let count = |now: &dyn Fn(usize) -> Vec<f32>| {
            let (mut there, mut shown, mut frames) = (0, 0, vec![]);
            for k in 0..FRAMES {
                let (a, b) = open(&plain[k], &now(k), &(s.at)(k as f32), s.post);
                (there, shown) = (there + a, shown + b);
                if b > 0 {
                    frames.push(k)
                }
            }
            (there, shown, frames)
        };
        let (there, shown, _) = count(&|k| plain[k].clone());
        assert!(there == shown && there > 200, "{}: {shown} of {there}", s.name);
        if ["a monitor stands", "in the dark"].contains(&s.name) {
            let o = f.check();
            assert!(o["pass"] == json!(false) && o["screens_found"].as_u64().unwrap() as usize >= FRAMES * 9 / 10, "{}: uncovered: {o}", s.name);
        }
        let r = call(&f.app, "privacy", json!({"op": "find", "clips": [f.clip], "kinds": ["screens"]}));
        let entries: Vec<&str> = r["entries"].as_array().unwrap().iter().map(|e| e["entry"].as_str().unwrap()).collect();
        assert!(!entries.is_empty() && entries.iter().all(|e| e.starts_with("screen:")), "{}: {r}", s.name);
        call(&f.app, "privacy", json!({"op": "apply", "review": r["review"]}));
        let covered: Vec<Vec<f32>> = (0..FRAMES).map(|k| f.seen(k)).collect();
        let (_, left, frames) = count(&|k| covered[k].clone());
        let k = FRAMES / 2;
        let changed = plain[k].iter().zip(&covered[k]).filter(|(a, b)| (*a - *b).abs() > 0.04).count() as f32;
        let own: f32 = (s.at)(k as f32).iter().map(|x| x.size[0] * x.size[1]).sum();
        let o = f.check();
        lines.push(format!("{:<24} {left} of {there} parts in {frames:?}; covered {:.2} of its size; check: pass {} found {} not judged {}; {entries:?}", s.name, changed / own, o["pass"], o["screens_found"], o["not_judged"]));
        eprintln!("{}", lines.last().unwrap());
        assert!(changed < 2.6 * own, "{}: {changed} points for {own}", s.name);
        (missed, all) = (missed + left, all + there);
        if o["pass"] == true && left > 0 {
            lies.push((s.name, left));
        }
        if o["pass"] == false && left == 0 {
            refused.push((s.name, o["screens"].clone(), o["not_judged"].clone()));
        }
        // a cover beside it is no cover
        if ["a monitor stands", "the camera pans", "handheld"].contains(&s.name) {
            shifted(&f, 0.3);
            let o = f.check();
            assert!(o["pass"] == false && o["screens_found"].as_u64().unwrap() as usize > FRAMES / 2, "{}: a cover beside it: {o}", s.name);
        }
        let _ = std::fs::remove_file(&f.file);
        f.app.engine.shutdown(false);
    }
    println!("{}\n{missed} of {all} parts\nnot passed although covered: {refused:?}", lines.join("\n"));
    assert!(lies.is_empty(), "the check says pass and is wrong: {lies:?}\n{}", lines.join("\n"));
    assert!(missed * 100 <= all, "{missed} of {all} parts\n{}", lines.join("\n"));
    for n in ["a monitor stands", "the camera pans", "handheld", "comes near", "turns away", "in the dark", "two of them", "behind a post"] {
        assert!(!refused.iter().any(|w| w.0 == n), "{n}: {refused:?}");
        assert!(!lines.iter().any(|l| l.starts_with(n) && !l.contains(" 0 of ")), "{n}: {}", lines.join("\n"));
    }
}
/// What stays visible on purpose stays, the kinds go together, and a review says which screen is meant.
#[test]
fn a_screen_stays_visible_on_purpose() {
    let s = &scenes()[8];
    let Some(file) = movie("kept", |f| drawn(s, f)) else { return skips::missing("ffmpeg") };
    let f = film(file);
    let r = call(&f.app, "privacy", json!({"op": "find", "clips": [f.clip], "kinds": ["screens", "faces"], "step": 2}));
    let e = r["entries"].as_array().unwrap();
    assert_eq!(e.len(), 2, "{r}");
    let left = |x: &Value| x["seen"][0]["best"]["box"][0].as_f64().unwrap() < 0.4;
    let (keep, hide) = if left(&e[0]) { (&e[0], &e[1]) } else { (&e[1], &e[0]) };
    let o = call(&f.app, "privacy", json!({"op": "apply", "review": r["review"], "exclude": [keep["entry"]]}));
    assert_eq!(o["entries"], json!([hide["entry"]]));
    let (a, b) = (f.seen(10), f.app.project());
    assert!(!b.active().unwrap().video[0].clips[0].grade.as_ref().unwrap().nodes.iter().all(|n| !n.label.contains("screen:")));
    let list = call(&f.app, "privacy", json!({"op": "list"}));
    assert_eq!(list["clips"][0]["covered"], json!([hide["entry"]]));
    call(&f.app, "privacy", json!({"op": "remove", "clips": [f.clip]}));
    let plain = f.seen(10);
    let two = (s.at)(10.0);
    let (there, shown) = open(&plain, &a, &two[..1], None);
    assert!(shown == there && there > 5, "the one on the left is seen: {shown} of {there}");
    assert_eq!(open(&plain, &a, &two[1..], None).1, 0, "the one on the right is not");
    // what is no kind is said
    let no = f.app.call(&Ctx::none(), "privacy", json!({"op": "find", "clips": [f.clip], "kinds": ["windows"]})).map(|o| o.json).unwrap_err();
    assert!(format!("{no:#}").contains("screens"), "{no:#}");
    let _ = std::fs::remove_file(&f.file);
}
