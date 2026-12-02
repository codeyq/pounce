//! What is attached to something that moves stays on it (title-track, comp-tracker, comp-planar, fx-masking): a made picture whose motion is known.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Arc;

const W: usize = 1280;
const H: usize = 720;
const N: usize = 48;
type M = [f64; 9];
fn apply(m: &M, p: [f64; 2]) -> [f64; 2] {
    let w = m[6] * p[0] + m[7] * p[1] + m[8];
    [(m[0] * p[0] + m[1] * p[1] + m[2]) / w, (m[3] * p[0] + m[4] * p[1] + m[5]) / w]
}
fn inverse(m: &M) -> M {
    let c = |a: usize, b: usize, c: usize, d: usize| m[a] * m[d] - m[b] * m[c];
    let det = m[0] * c(4, 5, 7, 8) - m[1] * c(3, 5, 6, 8) + m[2] * c(3, 4, 6, 7);
    [c(4, 5, 7, 8), -c(1, 2, 7, 8), c(1, 2, 4, 5), -c(3, 5, 6, 8), c(0, 2, 6, 8), -c(0, 2, 3, 5), c(3, 4, 6, 7), -c(0, 1, 6, 7), c(0, 1, 3, 4)].map(|x| x / det)
}
/// The thing in frame `i`, in pixels: it wanders, turns, grows.
fn similar(i: usize) -> M {
    let t = i as f64;
    let (k, a) = (1.0 + 0.004 * t, (0.35 * t).to_radians());
    let (c, s) = (k * a.cos(), k * a.sin());
    let o = [W as f64 * 0.5, H as f64 * 0.5];
    let d = [2.2 * t, 14.0 * (t * 0.12).sin()];
    [c, -s, o[0] + d[0] - c * o[0] + s * o[1], s, c, o[1] + d[1] - s * o[0] - c * o[1], 0.0, 0.0, 1.0]
}
/// A flat thing that also turns away.
fn plane(i: usize) -> M {
    let mut m = similar(i);
    m[6] = 2.4e-6 * i as f64;
    m[7] = -1.6e-6 * i as f64;
    m
}
fn texture(x: f64, y: f64) -> f64 {
    let h = |ix: i64, iy: i64| {
        let mut v = (ix.wrapping_mul(374_761_393) ^ iy.wrapping_mul(668_265_263)) as u64;
        v = (v ^ (v >> 13)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        ((v >> 40) & 0xffff) as f64 / 65535.0
    };
    let n = |x: f64, y: f64| {
        let (fx, fy) = (x.floor(), y.floor());
        let (u, v) = (x - fx, y - fy);
        let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
        let (i, j) = (fx as i64, fy as i64);
        let a = h(i, j) + (h(i + 1, j) - h(i, j)) * u;
        let b = h(i, j + 1) + (h(i + 1, j + 1) - h(i, j + 1)) * u;
        a + (b - a) * v
    };
    0.12 + 0.45 * n(x / 37.0, y / 37.0) + 0.25 * n(x / 11.0 + 9.0, y / 11.0) + 0.12 * n(x / 5.0, y / 5.0 + 3.0)
}
/// The unit square onto four corners: top left, top right, bottom left, bottom right.
fn quad(q: [[f64; 2]; 4]) -> M {
    let [a, b, d, c] = q;
    let (dx1, dy1, dx2, dy2) = (b[0] - c[0], b[1] - c[1], d[0] - c[0], d[1] - c[1]);
    let (sx, sy) = (a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]);
    let det = dx1 * dy2 - dx2 * dy1;
    let (g, h) = ((sx * dy2 - dx2 * sy) / det, (dx1 * sy - sx * dy1) / det);
    [b[0] - a[0] + g * b[0], d[0] - a[0] + h * d[0], a[0], b[1] - a[1] + g * b[1], d[1] - a[1] + h * d[1], a[1], g, h, 1.0]
}
struct Rig(Arc<App>, Id);
/// A clip of a texture that moves by `m`, made with a software encoder.
fn rig(name: &str, m: fn(usize) -> M) -> Option<Rig> {
    covered(name, m, |_, _| None)
}
/// The same; in the frames `behind` a wall stands before all of it.
fn rig_behind(name: &str, m: fn(usize) -> M, behind: std::ops::Range<usize>) -> Option<Rig> {
    covered(name, m, move |i, _| behind.contains(&i).then_some(90.0 / 255.0))
}
/// The same with something in front: what it is in a frame at a pixel.
fn covered(name: &str, m: fn(usize) -> M, front: impl Fn(usize, [f64; 2]) -> Option<f64>) -> Option<Rig> {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/comp_track");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}-{}.mp4", std::process::id()));
    let Ok(mut child) = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-preset", "fast", "-crf", "8", "-pix_fmt", "yuv420p"])
        .arg(&path)
        .stdin(Stdio::piped())
        .spawn()
    else {
        pn_base::skips::missing("ffmpeg");
        return None;
    };
    let mut pipe = child.stdin.take().unwrap();
    for i in 0..N {
        let inv = inverse(&m(i));
        let rows: Vec<u8> = (0..W * H)
            .map(|k| {
                let at = [(k % W) as f64 + 0.5, (k / W) as f64 + 0.5];
                let p = apply(&inv, at);
                let v = front(i, at).unwrap_or_else(|| texture(p[0], p[1]));
                (v.clamp(0.0, 1.0) * 255.0).round() as u8
            })
            .collect();
        pipe.write_all(&rows).unwrap();
    }
    drop(pipe);
    assert!(child.wait().unwrap().success());
    let app = App::new(Engine::new());
    let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
    call("media_import", json!({"paths": [path.to_string_lossy()]}));
    let media = *app.engine.doc.snapshot().media.keys().next().unwrap();
    call("timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{media}")]}));
    let seq = app.engine.doc.snapshot().active().unwrap().clone();
    assert_eq!((seq.width as usize, seq.height as usize, seq.rate), (W, H, FrameRate::new(25, 1)));
    let clip = seq.video[0].clips[0].id;
    Some(Rig(app, clip))
}
impl Rig {
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.0.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn no(&self, tool: &str, a: Value) -> String {
        format!("{:#}", self.0.call(&Ctx::none(), tool, a.clone()).err().unwrap_or_else(|| panic!("{tool} {a} was done")))
    }
    fn seq(&self) -> SequenceRef {
        self.0.engine.doc.snapshot().active().unwrap().clone()
    }
}
fn at(i: usize) -> Time {
    FrameRate::new(25, 1).from_frame(i as i64)
}
/// Where a place of the thing in frame 0 is in frame `i`, in pixels.
fn moved(m: fn(usize) -> M, from: usize, i: usize, p: [f64; 2]) -> [f64; 2] {
    apply(&m(i), apply(&inverse(&m(from)), p))
}

#[test]
fn a_title_stays_on_what_moves() {
    let Some(r) = rig("title", similar) else { return };
    let t = r.ok("title", json!({"op": "add", "text": "Here", "at": "00:00:00:00", "dur": "00:00:01:22", "values": {"position": [0.5, 0.5]}}));
    let title: Id = t["clip"].as_str().unwrap()[5..].parse().unwrap();
    r.ok("param_set", json!({"target": format!("clip:{title}"), "values": {"position": [90, -60]}}));
    let mid = [0.5 * W as f64 + 90.0, 0.5 * H as f64 - 60.0];
    let o = r.ok("motion_track", json!({"op": "attach", "clip": format!("clip:{}", r.1), "follower": format!("clip:{title}"), "at": "00:00:00:00", "points": [[0.42, 0.36], [0.6, 0.36], [0.6, 0.62], [0.42, 0.62]]}));
    let (mut worst, mut turn, mut grow) = (0f64, 0f64, 0f64);
    let s = r.seq();
    let c = s.clip(title).unwrap();
    for i in 0..N {
        let lt = c.local_time(at(i));
        let v = c.video.value(schemas::clip_video(), "position", lt);
        let want = moved(similar, 0, i, mid);
        worst = worst.max((v[0] as f64 + W as f64 * 0.5 - want[0]).hypot(v[1] as f64 + H as f64 * 0.5 - want[1]));
        turn = turn.max((c.video.float(schemas::clip_video(), "rotation", lt) as f64 - 0.35 * i as f64).abs());
        grow = grow.max((c.video.value(schemas::clip_video(), "zoom", lt)[0] as f64 / (1.0 + 0.004 * i as f64) - 1.0).abs())
    }
    eprintln!("attached title: worst {worst:.2} px, {turn:.2} degrees, size {:.2} % ({})", grow * 100.0, o["keys"]);
    assert!(worst <= 1.5 && turn < 0.4 && grow < 0.01, "{worst} px {turn} {grow}");
    // one undo
    r.ok("history", json!({"op": "undo"}));
    assert!(!r.seq().clip(title).unwrap().video.animated("position"));
}
/// title-track: an offset moves it on the thing; without scale and rotation it only goes along; a graphic is attached like a title.
#[test]
fn an_attached_graphic_has_its_offset() {
    let Some(r) = rig("offset", similar) else { return };
    let outline = json!([[0.42, 0.36], [0.6, 0.36], [0.6, 0.62], [0.42, 0.62]]);
    let mid = [0.51, 0.49].map(|x| x);
    let worst = |id: Id, want: &dyn Fn(usize) -> [f64; 2]| {
        let s = r.seq();
        let c = s.clip(id).unwrap().clone();
        (0..N)
            .map(|i| {
                let v = c.video.value(schemas::clip_video(), "position", c.local_time(at(i)));
                let w = want(i);
                (v[0] as f64 + W as f64 * 0.5 - w[0]).hypot(v[1] as f64 + H as f64 * 0.5 - w[1])
            })
            .fold(0.0, f64::max)
    };
    let graphic = |track: &str| -> Id {
        let o = r.ok("generator", json!({"op": "add", "type": "shape", "at": "00:00:00:00", "dur": "00:00:01:22", "values": {"size": [120, 120]}}));
        let _ = track;
        o["clip"].as_str().unwrap()[5..].parse().unwrap()
    };
    // with all of the motion: a place of the thing that is the offset away
    let g = graphic("V2");
    r.ok("motion_track", json!({"op": "attach", "clip": format!("clip:{}", r.1), "follower": format!("clip:{g}"), "at": "00:00:00:00", "points": outline, "offset": [130, -70]}));
    let w = worst(g, &|i| moved(similar, 0, i, [0.5 * W as f64 + 130.0, 0.5 * H as f64 - 70.0]));
    eprintln!("graphic with an offset: worst {w:.2} px");
    assert!(w <= 1.5, "{w}");
    // only along with it: the offset stays what it is on the screen
    let g = graphic("V3");
    r.ok("motion_track", json!({"op": "attach", "clip": format!("clip:{}", r.1), "follower": format!("clip:{g}"), "at": "00:00:00:00", "points": outline, "offset": [130, -70], "scale": false, "rotate": false}));
    let from = [mid[0] * W as f64, mid[1] * H as f64];
    let w = worst(g, &|i| {
        let p = moved(similar, 0, i, from);
        [p[0] - from[0] + 0.5 * W as f64 + 130.0, p[1] - from[1] + 0.5 * H as f64 - 70.0]
    });
    let s = r.seq();
    let c = s.clip(g).unwrap();
    assert!(!c.video.animated("zoom") && !c.video.animated("rotation"));
    eprintln!("along with it: worst {w:.2} px");
    assert!(w <= 1.5, "{w}");
}
/// title-track, occlusion: while the thing is behind something, what is attached to it is not seen, and it is where the thing is when that comes back.
#[test]
fn what_is_attached_is_hidden_with_its_thing() {
    let Some(r) = rig_behind("hidden", similar, 18..27) else { return };
    let title = |r: &Rig, occlude: bool| -> Id {
        let t = r.ok("title", json!({"op": "add", "text": "Here", "at": "00:00:00:00", "dur": "00:00:01:22"}));
        let id: Id = t["clip"].as_str().unwrap()[5..].parse().unwrap();
        let o = r.ok("motion_track", json!({"op": "attach", "clip": format!("clip:{}", r.1), "follower": format!("clip:{id}"), "at": "00:00:00:00", "points": [[0.42, 0.36], [0.6, 0.36], [0.6, 0.62], [0.42, 0.62]], "occlude": occlude}));
        assert_eq!(o["hidden"].as_u64() > Some(0), occlude, "{o}");
        id
    };
    let (a, b) = (title(&r, true), title(&r, false));
    let s = r.seq();
    let opacity = |id: Id, i: usize| {
        let c = s.clip(id).unwrap();
        c.video.float(schemas::clip_video(), "opacity", c.local_time(at(i)))
    };
    let hidden: Vec<usize> = (0..N).filter(|i| opacity(a, *i) == 0.0).collect();
    eprintln!("hidden in {hidden:?}");
    assert!((19..26).all(|i| hidden.contains(&i)) && hidden.iter().all(|i| (17..29).contains(i)), "{hidden:?}");
    assert!((0..N).all(|i| opacity(b, i) == 100.0), "it is not hidden when that is not asked for");
    let c = s.clip(a).unwrap();
    for i in (0..17).chain(30..N) {
        let v = c.video.value(schemas::clip_video(), "position", c.local_time(at(i)));
        let want = moved(similar, 0, i, [0.5 * W as f64, 0.5 * H as f64]);
        let d = (v[0] as f64 + W as f64 * 0.5 - want[0]).hypot(v[1] as f64 + H as f64 * 0.5 - want[1]);
        assert!(d <= 1.5, "frame {i}: {d:.2} px");
    }
}
/// title-track, in the picture: where the ink of a title and of graphics is in every frame, against the place of the thing where it was at first; it is as large as the
/// thing has made it; what is hidden shows nothing at all. (The rest of the picture is switched off for it.)
#[test]
fn what_is_attached_is_seen_where_its_thing_is() {
    let Some(r) = rig_behind("seen", similar, 30..36) else { return };
    let outline = json!([[0.42, 0.36], [0.6, 0.36], [0.6, 0.62], [0.42, 0.62]]);
    let add = |tool: &str, a: Value| -> Id {
        let o = r.ok(tool, a);
        pn_commands::id_of(if o["clip"].is_string() { &o["clip"] } else { &o["video"][0] }).unwrap()
    };
    let list = [
        ("title", add("title", json!({"op": "add", "text": "X", "at": "00:00:00:00", "dur": "00:00:01:22", "values": {"size": 90, "position": [0.55, 0.45], "shadow": false}})), false),
        ("circle", add("place", json!({"source": {"kind": "generator", "generator": "shape/ellipse", "duration": "00:00:01:22", "params": {"size": [90, 90], "center": [0.44, 0.58]}}, "mode": "on_top", "at": "0"})), false),
        ("arrow", add("generator", json!({"op": "add", "type": "callout.box", "at": "00:00:00:00", "dur": "00:00:01:22", "values": {"anim": "none", "size": [120, 80], "center": [0.6, 0.6], "fill_opacity": 100}})), true),
    ];
    // the ink of one of them alone
    let ink = |id: Id, i: usize| -> Option<([f64; 2], f64)> {
        let mut p = Project::clone(&r.0.engine.doc.snapshot());
        let q = p.active_sequence;
        for (_, other, _) in &list {
            p.clip_mut(q, *other).unwrap().enabled = *other == id
        }
        p.clip_mut(q, r.1).unwrap().enabled = false;
        let p = Arc::new(p);
        let o = pn_render::RenderOpts { exact: true, transparent: true, ..pn_render::RenderOpts::new(W as u32, H as u32) };
        let px = Engine::with(Document::new(Project::clone(&p))).render_frame(p.seq(q).unwrap(), at(i), &o).unwrap().px;
        let (mut m, mut n) = ([0.0; 2], 0.0);
        for (k, c) in px.iter().enumerate() {
            let a = c[3] as f64;
            m = [m[0] + a * ((k % W) as f64 + 0.5), m[1] + a * ((k / W) as f64 + 0.5)];
            n += a
        }
        (n > 1.0).then(|| ([m[0] / n, m[1] / n], n))
    };
    let before: Vec<([f64; 2], f64)> = list.iter().map(|x| ink(x.1, 0).unwrap()).collect();
    for (_, id, hides) in &list {
        r.ok("motion_track", json!({"op": "attach", "clip": format!("clip:{}", r.1), "follower": format!("clip:{id}"), "at": "00:00:00:00", "points": outline, "occlude": hides}));
    }
    for ((name, id, hides), (first, area)) in list.iter().zip(before) {
        let ink = |i: usize| ink(*id, i);
        let (mut worst, mut grown, mut gone) = (0f64, 0f64, vec![]);
        for i in (0..N).step_by(3).chain([31, 32, 33]) {
            let Some((p, n)) = ink(i) else {
                gone.push(i);
                continue;
            };
            // (while the wall is there nothing can be followed: it goes on in a straight line)
            if (29..37).contains(&i) {
                continue;
            }
            let want = moved(similar, 0, i, first);
            worst = worst.max((p[0] - want[0]).hypot(p[1] - want[1]));
            grown = grown.max((n / area / (1.0 + 0.004 * i as f64).powi(2) - 1.0).abs());
        }
        eprintln!("{name}: {worst:.2} px at the worst, size off by {:.2} %, gone in {gone:?}", grown * 100.0);
        assert!(worst <= 1.5 && grown < 0.03, "{name}: {worst:.2} px, {grown:.3}");
        assert!(if *hides { [31, 32, 33].iter().all(|i| gone.contains(i)) && gone.iter().all(|i| (29..38).contains(i)) } else { gone.is_empty() }, "{name}: gone in {gone:?}");
    }
}
/// title-track: what is tracked already, a window of the grade or the outline of an effect, takes a title and a graphic along without being followed again: at most 1.5
/// px from where the thing is, also when the clip is zoomed and turned; where the outline is away (nothing was found) what is attached is hidden.
#[test]
fn what_is_tracked_takes_others_along() {
    let Some(r) = rig("taken", similar) else { return };
    let clip = format!("clip:{}", r.1);
    let w = r.window("circle");
    let title = r.ok("title", json!({"op": "add", "text": "Here", "at": "00:00:00:00", "dur": "00:00:01:22"}));
    let title = title["clip"].as_str().unwrap().to_string();
    assert!(r.no("motion_track", json!({"op": "attach", "target": w, "follower": title})).contains("follows nothing yet"));
    r.ok("motion_track", json!({"op": "run", "target": w, "at": "00:00:00:00"}));
    // how far the middle of a clip is from its place on the thing, over the frames
    let worst = |c: &str, from: usize, m: &dyn Fn(usize, [f64; 2]) -> [f64; 2]| -> (f64, f64) {
        let s = r.seq();
        let c = s.clip(c[5..].parse().unwrap()).unwrap().clone();
        let v = schemas::clip_video();
        let place = |i: usize| c.video.value(v, "position", c.local_time(at(i)));
        let p0 = place(from);
        let start = [p0[0] as f64 + W as f64 * 0.5, p0[1] as f64 + H as f64 * 0.5];
        (0..N).fold((0.0, 0.0), |(d, g), i| {
            let (p, want) = (place(i), m(i, start));
            let size = c.video.value(v, "zoom", c.local_time(at(i)))[0] as f64;
            (f64::max(d, (p[0] as f64 + W as f64 * 0.5 - want[0]).hypot(p[1] as f64 + H as f64 * 0.5 - want[1])), f64::max(g, (size / (1.0 + 0.004 * i as f64) - 1.0).abs()))
        })
    };
    r.ok("motion_track", json!({"op": "attach", "target": w, "follower": title, "at": "00:00:00:00", "offset": [60, -40]}));
    // (from where it was, and the offset)
    let begun = [W as f64 * 0.5 + 60.0, H as f64 * 0.5 - 40.0];
    let (d, g) = worst(&title, 0, &|i, _| moved(similar, 0, i, begun));
    eprintln!("with a window: {d:.2} px, {:.2} % of size", g * 100.0);
    assert!(d <= 1.5 && g < 0.01, "{d} {g}");
    r.ok("history", json!({"op": "undo"}));
    // only along with it
    r.ok("motion_track", json!({"op": "attach", "target": w, "clip": clip, "follower": title, "at": "00:00:00:00", "scale": false, "rotate": false}));
    let c = r.seq().clip(title[5..].parse().unwrap()).unwrap().clone();
    assert!(c.video.animated("position") && !c.video.animated("zoom") && !c.video.animated("rotation"));
    r.ok("history", json!({"op": "undo"}));
    assert!(r.no("motion_track", json!({"op": "attach", "target": w, "clip": title, "follower": title})).contains("not of the clip"));
    assert!(r.no("motion_track", json!({"op": "attach", "target": "track:V1", "follower": title})).contains("no track"));
    // the outline of an effect on a clip that is zoomed and turned
    r.ok("param_set", json!({"target": clip, "values": {"zoom": 1.2, "rotation": 8, "position": [25, -15]}}));
    let fx = r.ok("fx", json!({"op": "add", "target": clip, "type": "gaussian_blur"}))["fx"][0].as_str().unwrap().to_string();
    r.ok("mask", json!({"op": "add", "target": fx, "shape": "ellipse"}));
    r.ok("motion_track", json!({"op": "node", "target": fx, "at": "00:00:00:00"}));
    r.ok("motion_track", json!({"op": "attach", "target": fx, "follower": title, "at": "00:00:00:00"}));
    // a place on the screen is a place of the thing through the transform of the clip
    let (z, a) = (1.2f64, 8f64.to_radians());
    let out = |p: [f64; 2]| {
        let (x, y) = ((p[0] - W as f64 * 0.5) * z, (p[1] - H as f64 * 0.5) * z);
        [W as f64 * 0.5 + 25.0 + x * a.cos() - y * a.sin(), H as f64 * 0.5 - 15.0 + x * a.sin() + y * a.cos()]
    };
    let into = |p: [f64; 2]| {
        let (x, y) = (p[0] - W as f64 * 0.5 - 25.0, p[1] - H as f64 * 0.5 + 15.0);
        [W as f64 * 0.5 + (x * a.cos() + y * a.sin()) / z, H as f64 * 0.5 + (-x * a.sin() + y * a.cos()) / z]
    };
    let (d, g) = worst(&title, 0, &|i, _| out(moved(similar, 0, i, into([W as f64 * 0.5, H as f64 * 0.5]))));
    eprintln!("with an outline: {d:.2} px, {:.2} % of size", g * 100.0);
    assert!(d <= 1.5 && g < 0.01, "{d} {g}");
    r.ok("history", json!({"op": "undo"}));
    // away in the frames 20 to 24: hidden there
    let f: Id = fx[3..].parse().unwrap();
    let p = r.0.engine.doc.snapshot();
    let c = p.active().unwrap().clip(r.1).unwrap().clone();
    let keys = c.fx.iter().find(|e| e.id == f).unwrap().mask_params.keys("track_pos").unwrap().to_vec();
    drop(p);
    let mut keys: Vec<Keyframe> = keys.into_iter().filter(|k| !(c.local_time(at(20))..c.local_time(at(25))).contains(&k.t)).collect();
    let hold = |i: usize, v: [f32; 4]| Keyframe { interp: Interp::Hold, ..Keyframe::vec(c.local_time(at(i)), v) };
    let back = keys.iter().rfind(|k| k.t < c.local_time(at(20))).unwrap().v;
    keys.extend([hold(19, back), hold(20, [4.0, 4.0, 0.0, 0.0]), hold(25, back)]);
    keys.sort_by_key(|k| k.t);
    let v: Vec<Value> = keys.iter().map(|k| json!({"t": k.t.secs(), "v": [k.v[0], k.v[1]], "interp": if k.interp == Interp::Hold { "hold" } else { "linear" }})).collect();
    r.ok("mask", json!({"op": "place", "target": fx, "values": {"track_pos": {"keys": v}}}));
    r.ok("motion_track", json!({"op": "attach", "target": fx, "follower": title, "at": "00:00:00:00", "occlude": true}));
    let t = r.seq().clip(title[5..].parse().unwrap()).unwrap().clone();
    let hidden: Vec<usize> = (0..N).filter(|i| t.video.float(schemas::clip_video(), "opacity", t.local_time(at(*i))) == 0.0).collect();
    assert_eq!(hidden, (20..25).collect::<Vec<_>>());
}
#[test]
fn nodes_of_a_composition_follow_its_footage() {
    let Some(r) = rig("node", similar) else { return };
    let c = r.ok("comp", json!({"op": "create", "clips": [format!("clip:{}", r.1)]}))["comp"].as_str().unwrap().to_string();
    let m = r.ok("comp", json!({"op": "add", "comp": c, "kind": "mask.ellipse", "values": {"center": [0.5, 0.45], "size": [0.2, 0.3]}}))["node"].as_str().unwrap().to_string();
    let o = r.ok("motion_track", json!({"op": "node", "target": m, "at": "00:00:00:10"}));
    let p = r.0.engine.doc.snapshot();
    let n = p.comp(c[5..].parse().unwrap()).unwrap().find(m.rsplit('/').next().unwrap().parse().unwrap()).unwrap().clone();
    let k = n.schema().unwrap();
    let s = r.seq();
    let user = s.video[0].clips[0].clone();
    let mut worst = 0f64;
    for i in 0..N {
        let t = links::comp_time(&p, &user, at(i));
        let (c, d) = (n.params.value(k, "center", t), n.params.value(k, "track_pos", t));
        let got = [(c[0] + d[0]) as f64 * W as f64, (c[1] + d[1]) as f64 * H as f64];
        let want = moved(similar, 10, i, [0.5 * W as f64, 0.45 * H as f64]);
        worst = worst.max((got[0] - want[0]).hypot(got[1] - want[1]));
        let (a, z) = (n.params.float(k, "track_rotation", t) as f64, n.params.float(k, "track_scale", t) as f64);
        assert!((a - 0.35 * (i as f64 - 10.0)).abs() < 0.4 && (z - (1.0 + 0.004 * i as f64) / 1.04).abs() < 0.01, "{i}: {a} {z}");
    }
    eprintln!("tracked ellipse: worst {worst:.2} px ({})", o["keys"]);
    assert!(worst <= 1.5, "{worst}");
}
/// Strokes of a paint node stay on what they were painted on (comp-paint): as they are drawn.
#[test]
fn strokes_stay_on_what_they_were_painted_on() {
    let Some(r) = rig("strokes", similar) else { return };
    let c = r.ok("comp", json!({"op": "create", "clips": [format!("clip:{}", r.1)]}))["comp"].as_str().unwrap().to_string();
    let l = r.0.engine.doc.snapshot().comp(c[5..].parse().unwrap()).unwrap().nodes[0].id;
    let m = r.ok("comp", json!({"op": "add", "comp": c, "kind": "paint", "after": l, "values": {"color": "#ff0000", "width": 60, "softness": 0, "pressure_width": false}}))["node"].as_str().unwrap().to_string();
    let pts = [[0.42, 0.42], [0.55, 0.5]];
    r.ok("comp", json!({"op": "shape_add", "comp": c, "node": m, "shape": "path", "points": pts, "open": true}));
    let o = r.ok("motion_track", json!({"op": "node", "target": m, "at": "00:00:00:10"}));
    let s = r.seq();
    let mut worst = 0f64;
    for i in [0, 10, 24, 40, N - 1] {
        let img = r.0.engine.render_frame(&s, at(i), &pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(W as u32, H as u32) }).unwrap();
        // the footage is grey: what is red is the stroke
        let (mut n, mut x, mut y) = (0.0, 0.0, 0.0);
        for (k, c) in img.px.iter().enumerate() {
            let w = ((c[0] - c[1]).max(0.0) / 0.9).min(1.0) as f64;
            if w > 0.2 {
                n += w;
                x += w * ((k % W) as f64 + 0.5);
                y += w * ((k / W) as f64 + 0.5)
            }
        }
        let want: Vec<[f64; 2]> = pts.iter().map(|q| moved(similar, 10, i, [q[0] * W as f64, q[1] * H as f64])).collect();
        let mid = [(want[0][0] + want[1][0]) / 2.0, (want[0][1] + want[1][1]) / 2.0];
        worst = worst.max((x / n - mid[0]).hypot(y / n - mid[1]));
        // as wide as it has become: a line with round ends
        let (len, z) = ((want[0][0] - want[1][0]).hypot(want[0][1] - want[1][1]), (1.0 + 0.004 * i as f64) / 1.04);
        let d = 60.0 * H as f64 / 1080.0 * z;
        let area = len * d + std::f64::consts::PI * d * d / 4.0;
        assert!((n / area - 1.0).abs() < 0.05, "{i}: {n} px, not {area}");
    }
    eprintln!("tracked strokes: worst {worst:.2} px ({})", o["keys"]);
    assert!(worst <= 1.5, "{worst}");
}
#[test]
fn a_plane_follows_in_perspective() {
    let Some(r) = rig("plane", plane) else { return };
    let c = r.ok("comp", json!({"op": "create", "clips": [format!("clip:{}", r.1)]}))["comp"].as_str().unwrap().to_string();
    let n = r.ok("comp", json!({"op": "add", "comp": c, "kind": "plane"}))["node"].as_str().unwrap().to_string();
    let outline = json!([[0.3, 0.25], [0.7, 0.25], [0.7, 0.75], [0.3, 0.75]]);
    r.ok("motion_track", json!({"op": "node", "target": n, "at": "00:00:00:00", "points": outline}));
    let p = r.0.engine.doc.snapshot();
    let node = p.comp(c[5..].parse().unwrap()).unwrap().find(n.rsplit('/').next().unwrap().parse().unwrap()).unwrap().clone();
    let k = node.schema().unwrap();
    let mut worst = 0f64;
    for i in 0..N {
        let t = at(i);
        let q = ["top_left", "top_right", "bottom_left", "bottom_right"].map(|id| node.params.value(k, id, t));
        // the corners of the frame carry the plane: a place inside follows their homography
        let m = quad(q.map(|c| [c[0] as f64, c[1] as f64]));
        for (x, y) in [(0.3, 0.25), (0.7, 0.25), (0.7, 0.75), (0.3, 0.75), (0.5, 0.5)] {
            let g = apply(&m, [x, y]);
            let got = [g[0] * W as f64, g[1] * H as f64];
            let want = moved(plane, 0, i, [x * W as f64, y * H as f64]);
            worst = worst.max((got[0] - want[0]).hypot(got[1] - want[1]))
        }
    }
    eprintln!("plane: worst {worst:.2} px");
    assert!(worst <= 1.5, "{worst}");
}
/// fx-match-move: a layer on a tracked plane is where the plane is, blended as it is told; the plane held still stands still, and let go again the picture is
/// what it was.
#[test]
fn a_screen_is_replaced() {
    let Some(r) = rig("screen", plane) else { return };
    let clip = format!("clip:{}", r.1);
    let picture = |i: usize| {
        let s = r.seq();
        let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(W as u32, H as u32) };
        pn_gpu::autorelease(|| r.0.engine.render_frame(&s, at(i), &o)).unwrap().px
    };
    let frames = [0, 13, 30, N - 1];
    let bare: Vec<_> = frames.iter().map(|i| picture(*i)).collect();
    let c = r.ok("comp", json!({"op": "create", "clips": [clip]}))["comp"].as_str().unwrap().to_string();
    let add = |v: Value| {
        let mut a = v;
        (a["op"], a["comp"]) = (json!("add"), json!(c));
        r.ok("comp", a)["node"].as_str().unwrap().to_string()
    };
    let join = |from: &str, to: &str, port: &str| drop(r.ok("comp", json!({"op": "connect", "comp": c, "from": from, "to": to, "port": port})));
    let footage = {
        let p = r.0.engine.doc.snapshot();
        let g = p.comp(c[5..].parse().unwrap()).unwrap().clone();
        format!("{c}/{}", g.nodes.iter().find(|n| n.kind == "media").unwrap().id)
    };
    // a green card on the four corners of a thing in the footage
    let four = [[0.36, 0.3], [0.64, 0.3], [0.36, 0.68], [0.64, 0.68]];
    let card = add(json!({"kind": "gen.solid", "values": {"color": [0, 1, 0, 1]}, "to": 0}));
    let pin = add(json!({"kind": "corner_pin", "values": {"top_left": four[0], "top_right": four[1], "bottom_left": four[2], "bottom_right": four[3]}}));
    let merge = add(json!({"kind": "merge", "to": 0}));
    join(&card, &pin, "image");
    join(&footage, &merge, "bg");
    join(&pin, &merge, "fg");
    let outline = json!([four[0], four[1], four[3], four[2]]);
    r.ok("motion_track", json!({"op": "node", "target": pin, "at": "00:00:00:00", "points": outline}));
    for i in frames {
        let px = picture(i);
        let q = [0, 1, 3, 2].map(|k| moved(plane, 0, i, [four[k][0] * W as f64, four[k][1] * H as f64]));
        // moments of what is covered, against those of the polygon
        let (mut got, mut want) = ([0f64; 3], [0f64; 3]);
        for y in 0..H {
            for x in 0..W {
                let p = px[y * W + x];
                let w = ((p[1] - p[0]) as f64).clamp(0.0, 1.0);
                let n = (0..16).filter(|k| pn_vision::geom::inside(&q, [x as f64 + ((k % 4) as f64 + 0.5) / 4.0, y as f64 + ((k / 4) as f64 + 0.5) / 4.0])).count() as f64 / 16.0;
                for (m, w) in [(&mut got, w), (&mut want, n)] {
                    *m = [m[0] + w, m[1] + w * (x as f64 + 0.5), m[2] + w * (y as f64 + 0.5)]
                }
            }
        }
        let mid = |m: [f64; 3]| [m[1] / m[0], m[2] / m[0]];
        let (a, b) = (mid(got), mid(want));
        let rim: f64 = (0..4).map(|k| (q[k][0] - q[(k + 1) % 4][0]).hypot(q[k][1] - q[(k + 1) % 4][1])).sum();
        let (shift, edge) = ((a[0] - b[0]).hypot(a[1] - b[1]), (got[0] - want[0]).abs() / rim);
        // the corners as they are in the keyframes
        let p = r.0.engine.doc.snapshot();
        let n = p.comp(c[5..].parse().unwrap()).unwrap().find(pin.rsplit('/').next().unwrap().parse().unwrap()).unwrap().clone();
        let t = links::comp_time(&p, &r.seq().video[0].clips[0].clone(), at(i));
        let worst = ["top_left", "top_right", "bottom_left", "bottom_right"].iter().enumerate().fold(0f64, |w, (k, id)| {
            let v = n.params.value(n.schema().unwrap(), id, t);
            let want = moved(plane, 0, i, [four[k][0] * W as f64, four[k][1] * H as f64]);
            w.max((v[0] as f64 * W as f64 - want[0]).hypot(v[1] as f64 * H as f64 - want[1]))
        });
        eprintln!("frame {i}: the card is {shift:.2} px off, its edges {edge:.2}, its corners {worst:.2}");
        assert!(shift <= 1.0 && edge <= 1.0 && worst <= 1.0, "frame {i}: {shift} {edge} {worst}");
    }
    // blended: what lies there is multiplied by the colour of the card
    r.ok("param_set", json!({"target": card, "values": {"color": [1, 0.5, 0.5, 1]}}));
    r.ok("param_set", json!({"target": merge, "values": {"blend": "multiply"}}));
    let px = picture(13);
    let m = moved(plane, 0, 13, [0.5 * W as f64, 0.49 * H as f64]).map(|x| x as usize);
    let (p, b) = (px[m[1] * W + m[0]], bare[1][m[1] * W + m[0]]);
    assert!((p[0] - b[0]).abs() < 0.02 && p[1] < b[1] - 0.04, "{p:?} of {b:?}");
    // the plane held still, and let go again
    let hold = add(json!({"kind": "plane", "values": {"mode": "steady"}, "to": 0}));
    join(&footage, &hold, "image");
    r.ok("motion_track", json!({"op": "node", "target": hold, "at": "00:00:00:00", "points": outline}));
    let inner = |f: &dyn Fn(usize, usize)| (230..480).step_by(2).for_each(|y| (480..800).step_by(2).for_each(|x| f(x, y)));
    for (k, i) in frames.iter().enumerate().skip(1) {
        let px = picture(*i);
        // how far it lies from frame 0: the smallest difference over shifts
        let cost = |dx: f64, dy: f64| {
            let sum = std::cell::Cell::new(0f64);
            inner(&|x, y| {
                let (u, v) = (x as f64 + dx, y as f64 + dy);
                let (a, b, fx, fy) = (u.floor() as usize, v.floor() as usize, u.fract() as f32, v.fract() as f32);
                let g = |x: usize, y: usize| px[y * W + x][1];
                let s = (g(a, b) * (1.0 - fx) + g(a + 1, b) * fx) * (1.0 - fy) + (g(a, b + 1) * (1.0 - fx) + g(a + 1, b + 1) * fx) * fy;
                sum.set(sum.get() + ((s - bare[0][y * W + x][1]) as f64).powi(2))
            });
            sum.get()
        };
        let (mut best, mut moving) = ((f64::MAX, 0.0, 0.0), (f64::MAX, 0.0, 0.0));
        for a in -12..=12 {
            for b in -12..=12 {
                let (dx, dy) = (a as f64 * 0.25, b as f64 * 0.25);
                let c = cost(dx, dy);
                if c < best.0 {
                    best = (c, dx, dy)
                }
            }
        }
        // (the footage itself is elsewhere by then)
        for a in -60i32..=60 {
            let s = std::cell::Cell::new(0f64);
            inner(&|x, y| s.set(s.get() + ((bare[k][y * W + (x as i32 + a) as usize][1] - bare[0][y * W + x][1]) as f64).powi(2)));
            if s.get() < moving.0 {
                moving = (s.get(), a as f64, 0.0)
            }
        }
        eprintln!("frame {i}: held, {:.2} px from where it was; by itself {:.0}", best.1.hypot(best.2), moving.1);
        assert!(best.1.hypot(best.2) <= 1.0 && moving.1.abs() > 10.0, "frame {i}: {best:?} {moving:?}");
    }
    let free = add(json!({"kind": "plane", "values": {"mode": "follow"}, "to": 0}));
    join(&hold, &free, "image");
    let keys = |id: &str| r.ok("keyframe", json!({"op": "list", "target": hold, "param": id}));
    let _ = &keys;
    r.ok("motion_track", json!({"op": "node", "target": free, "at": "00:00:00:00", "points": outline, "loader": footage}));
    for (k, i) in frames.iter().enumerate() {
        let px = picture(*i);
        let q = [0, 1, 3, 2].map(|k| moved(plane, 0, *i, [four[k][0] * W as f64, four[k][1] * H as f64]));
        let (mut sum, mut n) = (0f64, 0f64);
        for y in (0..H).step_by(2) {
            for x in (0..W).step_by(2) {
                if pn_vision::geom::inside(&q, [x as f64, y as f64]) {
                    (sum, n) = (sum + ((px[y * W + x][1] - bare[k][y * W + x][1]) as f64).powi(2), n + 1.0)
                }
            }
        }
        let psnr = -10.0 * (sum / n).log10();
        eprintln!("frame {i}: held and let go, {psnr:.1} dB");
        assert!(psnr > 33.0, "frame {i}: {psnr}");
    }
}
#[test]
fn masks_of_effects_follow_the_picture() {
    let Some(r) = rig("mask", similar) else { return };
    let clip = format!("clip:{}", r.1);
    // the picture is smaller on the screen: the outlines lie on the picture
    r.ok("param_set", json!({"target": clip, "values": {"zoom": [0.6, 0.6], "position": [120, 30]}}));
    r.ok("fx", json!({"op": "add", "target": clip, "type": "invert"}));
    let fx = format!("fx:{}", r.seq().clip(r.1).unwrap().fx[0].id);
    r.ok("mask", json!({"op": "add", "target": fx, "shape": "path", "points": [[0.4, 0.3], [0.6, 0.3], [0.6, 0.6], [0.4, 0.6]], "feather": [0, 10]}));
    r.ok("motion_track", json!({"op": "node", "target": fx, "at": "00:00:00:00"}));
    let s = r.seq();
    let c = s.clip(r.1).unwrap();
    let e = &c.fx[0];
    let mut worst = 0f64;
    for i in 0..N {
        let t = c.local_time(at(i));
        let d = e.mask_params.value(schemas::window(), "track_pos", t);
        let want = moved(similar, 0, i, [0.5 * W as f64, 0.45 * H as f64]);
        worst = worst.max(((0.5 + d[0]) as f64 * W as f64 - want[0]).hypot((0.45 + d[1]) as f64 * H as f64 - want[1]))
    }
    eprintln!("mask of an effect: worst {worst:.2} px");
    assert!(worst <= 1.5, "{worst}");
    // and so it is on the screen: what is inverted lies about the place of the thing in the smaller, moved picture
    let picture = |i: usize| {
        let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(W as u32, H as u32) };
        let s = r.seq();
        pn_gpu::autorelease(|| r.0.engine.render_frame(&s, at(i), &o)).unwrap().px
    };
    let frames = [0usize, 20, N - 1];
    let on: Vec<_> = frames.iter().map(|i| picture(*i)).collect();
    r.ok("fx", json!({"op": "disable", "fx": fx}));
    for (k, i) in frames.iter().enumerate() {
        let off = picture(*i);
        let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
        for j in 0..H {
            for u in 0..W {
                let d = ((on[k][j * W + u][1] - off[j * W + u][1]).abs() > 0.02) as u8 as f64;
                (x, y, n) = (x + d * (u as f64 + 0.5), y + d * (j as f64 + 0.5), n + d)
            }
        }
        // the middle of the outline, then where the clip has that place of its picture
        let q = moved(similar, 0, *i, [0.5 * W as f64, 0.45 * H as f64]);
        let want = [640.0 + 120.0 + (q[0] - 640.0) * 0.6, 360.0 + 30.0 + (q[1] - 360.0) * 0.6];
        let off = (x / n - want[0]).hypot(y / n - want[1]);
        let size = (1.0 + 0.004 * *i as f64) * 0.6;
        let area = 0.2 * W as f64 * 0.3 * H as f64 * size * size;
        eprintln!("frame {i}: {off:.2} px on the screen, {:.3} of its area", n / area);
        assert!(off <= 2.5 && (n / area - 1.0).abs() < 0.12, "frame {i}: {off:.2} px, {n:.0} of {area:.0}");
    }
    r.ok("fx", json!({"op": "enable", "fx": fx}));
    assert!(r.ok("mask", json!({"op": "get", "target": fx}))["shapes"].as_array().unwrap().len() == 1);
}
/// Outlines of effects of tracks and of the timeline lie in its frame and move in its time: one clip after the other, on whatever the clip does to its
/// picture. Those of a group follow nothing, and it is said.
#[test]
fn masks_of_effects_of_tracks_and_timelines_follow_a_clip() {
    let Some(r) = rig("trackmask", similar) else { return };
    let clip = format!("clip:{}", r.1);
    r.ok("param_set", json!({"target": clip, "values": {"zoom": [0.6, 0.6], "position": [120, 30]}}));
    // the place on the screen of a place in the picture, pixels
    let (sw, sh) = (r.seq().width as f64, r.seq().height as f64);
    let screen = |p: [f64; 2]| {
        let k = sw / W as f64;
        [(p[0] - 0.5 * W as f64) * 0.6 * k + 0.5 * sw + 120.0, (p[1] - 0.5 * H as f64) * 0.6 * k + 0.5 * sh + 30.0]
    };
    let mid = screen([0.5 * W as f64, 0.45 * H as f64]);
    let half = [0.06 * sw, 0.09 * sh];
    let outline: Vec<[f64; 2]> = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].iter().map(|q| [(mid[0] + q[0] * half[0]) / sw, (mid[1] + q[1] * half[1]) / sh]).collect();
    let track = format!("track:{}", r.seq().video[0].id);
    for target in [track.as_str(), "timeline"] {
        let fx = r.ok("fx", json!({"op": "add", "target": target, "type": "invert"}))["fx"][0].as_str().unwrap().to_string();
        assert!(r.no("motion_track", json!({"op": "node", "target": fx, "at": "00:00:00:00"})).contains("no outlines"));
        r.ok("mask", json!({"op": "add", "target": fx, "shape": "path", "points": outline}));
        let moved_by = |i: usize| -> f64 {
            let s = r.seq();
            let id: Id = fx[3..].parse().unwrap();
            let e = s.picture_fx().find(|e| e.id == id).unwrap();
            let d = e.mask_params.value(schemas::window(), "track_pos", at(i));
            let want = screen(moved(similar, 0, i, [0.5 * W as f64, 0.45 * H as f64]));
            ((mid[0] + d[0] as f64 * sw) - want[0]).hypot((mid[1] + d[1] as f64 * sh) - want[1])
        };
        // the first half, then the second from a frame of the first: what was followed stays
        let o = r.ok("motion_track", json!({"op": "node", "target": fx, "at": "00:00:00:00", "to": "00:00:00:24"}));
        assert_eq!(o["clip"], clip.as_str(), "{o}");
        let first: Vec<f64> = (0..24).map(moved_by).collect();
        let keys = |t: Time| -> Vec<Keyframe> {
            let s = r.seq();
            let id: Id = fx[3..].parse().unwrap();
            s.picture_fx().find(|e| e.id == id).unwrap().mask_params.keys("track_pos").map(|k| k.iter().filter(|k| k.t < t).copied().collect()).unwrap_or_default()
        };
        let (before, half_way) = (keys(at(22)), moved_by(40));
        r.ok("motion_track", json!({"op": "node", "target": fx, "at": "00:00:00:23", "direction": "forward", "clip": clip}));
        assert!(before.len() > 2 && keys(at(22)) == before, "{target}: {before:?} {:?}", keys(at(22)));
        let worst = (0..N).map(moved_by).fold(0.0, f64::max);
        eprintln!("mask of an effect of {target}: worst {worst:.2} px, first half {:.2}, before the second {half_way:.2}", first.iter().copied().fold(0.0, f64::max));
        assert!(worst <= 1.5 && half_way > 6.0, "{target}: {worst} {half_way}");
        // and so it is on the screen: an outline of the frame, whatever the clip below does with its picture
        let picture = |i: usize| {
            let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(W as u32, H as u32) };
            let s = r.seq();
            pn_gpu::autorelease(|| r.0.engine.render_frame(&s, at(i), &o)).unwrap().px
        };
        for i in [0usize, 30, N - 1] {
            let on = picture(i);
            r.ok("fx", json!({"op": "disable", "fx": fx}));
            let off = picture(i);
            r.ok("fx", json!({"op": "enable", "fx": fx}));
            let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
            for j in 0..H {
                for u in 0..W {
                    let d = ((on[j * W + u][1] - off[j * W + u][1]).abs() > 0.02) as u8 as f64;
                    (x, y, n) = (x + d * (u as f64 + 0.5), y + d * (j as f64 + 0.5), n + d)
                }
            }
            let want = screen(moved(similar, 0, i, [0.5 * W as f64, 0.45 * H as f64]));
            let beside = (x / n - want[0]).hypot(y / n - want[1]);
            let size = 1.0 + 0.004 * i as f64;
            let area = 4.0 * half[0] * half[1] * size * size;
            eprintln!("{target}, frame {i}: {beside:.2} px on the screen, {:.3} of its area", n / area);
            assert!(beside <= 2.5 && (n / area - 1.0).abs() < 0.15, "{target}, frame {i}: {beside:.2} px, {n:.0} of {area:.0}");
        }
        r.ok("fx", json!({"op": "disable", "fx": fx}));
    }
    // the effect of a group is not of one clip
    let group = r.ok("grade_group", json!({"op": "add", "clips": [clip], "name": "All"}))["group"].as_str().unwrap().to_string();
    let fx = r.ok("fx", json!({"op": "add", "target": group, "type": "gaussian_blur"}))["fx"][0].as_str().unwrap().to_string();
    r.ok("mask", json!({"op": "add", "target": fx, "shape": "ellipse"}));
    assert!(r.no("motion_track", json!({"op": "node", "target": fx, "at": "00:00:00:00"})).contains("effect of a group"));
    // and where there is no footage nothing can be followed
    let t = r.seq().picture_fx().last().unwrap().id;
    r.ok("edit", json!({"op": "delete", "clips": [clip]}));
    let no = r.no("motion_track", json!({"op": "node", "target": format!("fx:{t}"), "at": "00:00:00:05"}));
    assert!(no.contains("no footage under") && no.contains("clip"), "{no}");
}
/// A flat thing that turns away a lot.
fn tilting(i: usize) -> M {
    let mut m = similar(i);
    m[6] = 6e-6 * i as f64;
    m[7] = -4e-6 * i as f64;
    m
}
/// Corners of the windows below, in parts of the frame.
const CORNERS: [[f64; 2]; 4] = [[0.35, 0.28], [0.62, 0.28], [0.62, 0.68], [0.35, 0.68]];
impl Rig {
    fn window(&self, shape: &str) -> String {
        let v = match shape {
            "polygon" => json!({"op": "window_add", "clip": format!("clip:{}", self.1), "shape": shape, "points": CORNERS, "values": {"softness": [0, 0, 0, 0]}}),
            _ => json!({"op": "window_add", "clip": format!("clip:{}", self.1), "shape": shape, "values": {"center": [0.485, 0.48], "size": [0.135, 0.2], "softness": [0, 0, 0, 0]}}),
        };
        self.ok("grade_node", v)["window"].as_str().unwrap().to_string()
    }
    fn win(&self, w: &str) -> Window {
        let id: Id = w[7..].parse().unwrap();
        self.seq().clip(self.1).unwrap().grade.as_ref().unwrap().nodes.iter().flat_map(|n| &n.windows).find(|w| w.id == id).unwrap().clone()
    }
    /// How far the corners of a window are from where the plane has them, over the frames: (mean, worst), pixels. `from`: where it was put.
    fn off(&self, w: &str, m: fn(usize) -> M, from: usize, frames: std::ops::Range<usize>) -> (f64, f64) {
        let win = self.win(w);
        let c = self.seq().clip(self.1).unwrap().clone();
        let (mut sum, mut worst, n) = (0.0, 0f64, frames.len() * 4);
        for i in frames {
            let t = pn_vision::geom::Tracked::of(&win, c.local_time(at(i)), W as f64 / H as f64);
            let h = t.matrix();
            for k in CORNERS {
                let q = pn_vision::geom::apply(&h, [k[0] * W as f64 / H as f64, k[1]]);
                let want = moved(m, from, i, [k[0] * W as f64, k[1] * H as f64]);
                let d = (q[0] * H as f64 - want[0]).hypot(q[1] * H as f64 - want[1]);
                sum += d;
                worst = worst.max(d)
            }
        }
        (sum / n as f64, worst)
    }
}
/// color-tracking: a window of a grade on a thing that turns away: at most 1 px in the mean and 3 px anywhere, in the numbers and in the picture.
#[test]
fn a_window_of_a_grade_follows_in_perspective() {
    let Some(r) = rig("window", tilting) else { return };
    for shape in ["linear", "polygon"] {
        let w = r.window(shape);
        let o = r.ok("motion_track", json!({"op": "run", "target": w, "model": "planar", "at": "00:00:00:00"}));
        assert_eq!(o["written"], json!(["position", "scale", "rotation", "perspective"]), "{o}");
        assert!(o["error_px"].as_f64().unwrap() <= 0.33 && o["keys"]["track_persp"].as_u64() > Some(1), "{o}");
        let (mean, worst) = r.off(&w, tilting, 0, 0..N);
        eprintln!("{shape}: {mean:.2} px, worst {worst:.2} ({})", o["keys"]);
        assert!(mean <= 1.0 && worst <= 3.0, "{shape}: {mean} {worst}");
        // the mask that is drawn
        let s = r.seq();
        let (clip, node) = (r.1, s.clip(r.1).unwrap().grade.as_ref().unwrap().nodes[0].id);
        for i in [0, 20, N - 1] {
            let opts = pn_render::RenderOpts { key: Some((clip, node)), ..pn_render::RenderOpts::new(W as u32, H as u32) };
            let img = pn_gpu::autorelease(|| r.0.engine.render_frame(&s, at(i), &opts)).unwrap();
            let q = CORNERS.map(|k| moved(tilting, 0, i, [k[0] * W as f64, k[1] * H as f64]));
            let (mut wrong, mut area) = (0, 0);
            for y in 0..H {
                for x in 0..W {
                    let inside = pn_vision::geom::inside(&q, [x as f64 + 0.5, y as f64 + 0.5]);
                    area += inside as usize;
                    wrong += ((img.px[y * W + x][0] > 0.5) != inside) as usize
                }
            }
            let rim: f64 = (0..4).map(|k| (q[k][0] - q[(k + 1) % 4][0]).hypot(q[k][1] - q[(k + 1) % 4][1])).sum();
            assert!(area > 30_000 && (wrong as f64) < rim, "{shape}, frame {i}: {wrong} pixels are wrong along {rim:.0}");
        }
        // shift, size and angle alone do not hold it
        let o = r.ok("motion_track", json!({"op": "clear", "target": w}));
        assert!(o["rev"].is_number() && pn_vision::geom::Tracked::of(&r.win(&w), Time::ZERO, 1.0).plain() && !r.win(&w).params.animated("track_persp"));
        let o = r.ok("motion_track", json!({"op": "run", "target": w, "at": "00:00:00:00"}));
        assert_eq!(o["written"], json!(["position", "scale", "rotation"]), "{o}");
        assert!(r.off(&w, tilting, 0, 0..N).1 > 6.0, "{:?}", r.off(&w, tilting, 0, 0..N));
        r.ok("grade_node", json!({"op": "window_remove", "window": w}));
    }
}
/// Tracked in pieces, from the middle both ways, and on with another model: what was tilted stays where it is and goes on from there.
#[test]
fn a_tilted_window_is_tracked_on() {
    let Some(r) = rig("window-on", tilting) else { return };
    let w = r.window("linear");
    r.ok("motion_track", json!({"op": "run", "target": w, "model": "planar", "at": "00:00:00:00", "to": "00:00:00:24", "direction": "forward"}));
    let first = r.win(&w);
    let o = r.ok("motion_track", json!({"op": "run", "target": w, "model": "planar", "at": "00:00:00:23", "direction": "forward"}));
    assert_eq!(o["frames"], N - 23, "{o}");
    let (mean, worst) = r.off(&w, tilting, 0, 0..N);
    eprintln!("in two pieces: {mean:.2} px, worst {worst:.2}");
    assert!(mean <= 1.0 && worst <= 3.0, "{mean} {worst}");
    // what was there before stays
    let c = r.seq().clip(r.1).unwrap().clone();
    for i in 0..23 {
        let t = |w: &Window| pn_vision::geom::Tracked::of(w, c.local_time(at(i)), W as f64 / H as f64).matrix();
        let (a, b) = (t(&first), t(&r.win(&w)));
        for k in CORNERS {
            let p = [k[0] * W as f64 / H as f64, k[1]];
            assert!(pn_vision::geom::dist(pn_vision::geom::apply(&a, p), pn_vision::geom::apply(&b, p)) * (H as f64) < 0.5, "frame {i}")
        }
    }
    // the last frames again as shift, size and angle: they begin where the window is, tilted as it is there
    r.ok("motion_track", json!({"op": "run", "target": w, "model": "region", "at": "00:00:01:15", "direction": "forward"}));
    assert!(r.off(&w, tilting, 0, 38..41).1 < 0.3, "{:?}", r.off(&w, tilting, 0, 38..41));
    // (a thing that turns on is more than that: about a pixel for every frame)
    let off = r.off(&w, tilting, 0, 41..N);
    assert!(off.1 <= 8.0 && r.win(&w).params.animated("track_persp"), "{off:?}");
    // the position alone: shape and size stay as they were
    let before = r.win(&w);
    r.ok("motion_track", json!({"op": "run", "target": w, "model": "planar", "at": "00:00:01:15", "direction": "forward", "write": ["position"]}));
    assert!(before.params.keys("track_persp") == r.win(&w).params.keys("track_persp") && before.params.keys("track_scale") == r.win(&w).params.keys("track_scale"));
    let now = r.off(&w, tilting, 0, 38..N);
    assert!(now.0 <= off.0 + 0.5, "{now:?} {off:?}");
    // from the middle both ways
    let w = r.window("polygon");
    r.ok("motion_track", json!({"op": "run", "target": w, "model": "planar", "at": "30f"}));
    let (mean, worst) = r.off(&w, tilting, 30, 0..N);
    eprintln!("from the middle: {mean:.2} px, worst {worst:.2}");
    assert!(mean <= 1.0 && worst <= 3.0, "{mean} {worst}");
    // what was not measured is not written
    let e = r.0.call(&Ctx::none(), "motion_track", json!({"op": "run", "target": r.window("circle"), "model": "region", "at": "0f", "write": ["perspective"]})).err().unwrap();
    assert!(format!("{e:#}").contains("model=planar"), "{e:#}");
}
/// The middle of what is covered, pixels.
struct Err2 {
    mean: f64,
    worst: f64,
}
fn over(n: std::ops::Range<usize>, f: impl Fn(usize) -> f64) -> Err2 {
    let v: Vec<f64> = n.map(f).collect();
    Err2 { mean: v.iter().sum::<f64>() / v.len() as f64, worst: v.iter().copied().fold(0.0, f64::max) }
}
/// A thing that turns a lot while it moves.
fn turning(i: usize) -> M {
    let a = (2.2 * i as f64).to_radians();
    let (c, s) = (a.cos(), a.sin());
    let o = [0.4 * W as f64, 0.45 * H as f64];
    let d = [3.0 * i as f64, 10.0 * (i as f64 * 0.15).sin()];
    [c, -s, o[0] + d[0] - c * o[0] + s * o[1], s, c, o[1] + d[1] - s * o[0] - c * o[1], 0.0, 0.0, 1.0]
}
/// comp-tracker: places, several at once, are followed to half a pixel in the mean; patterns follow the look of what they are on.
#[test]
fn patterns_are_followed_to_half_a_pixel() {
    for (name, m) in [("points", similar as fn(usize) -> M), ("points-turning", turning)] {
        let Some(r) = rig(name, m) else { return };
        let places = [[0.40, 0.45], [0.52, 0.40], [0.45, 0.6], [0.6, 0.55], [0.36, 0.3]];
        let o = r.ok("motion_track", json!({"op": "point", "clip": format!("clip:{}", r.1), "points": places, "at": "00:00:00:00", "direction": "forward", "every": 1}));
        for (n, p) in places.iter().enumerate() {
            let row = &o["points"][n];
            assert_eq!(row["path"].as_array().unwrap().len(), N, "{row}");
            let e = over(0..N, |i| {
                let q = &row["path"][i]["p"];
                let want = moved(m, 0, i, [p[0] * W as f64, p[1] * H as f64]);
                (q[0].as_f64().unwrap() * W as f64 - want[0]).hypot(q[1].as_f64().unwrap() * H as f64 - want[1])
            });
            eprintln!("{name} {p:?}: mean {:.3}, worst {:.3}", e.mean, e.worst);
            assert!(e.mean <= 0.5, "{name} {p:?}: {} {}", e.mean, e.worst);
        }
    }
    // what it looks like becomes something else while it moves: patterns that follow are held, the first pattern alone is not
    let Some(r) = covered("points-changing", similar, changing) else { return };
    let places = [[0.40, 0.45], [0.45, 0.6], [0.6, 0.55]];
    let track = |adapt: &str| r.ok("motion_track", json!({"op": "point", "clip": format!("clip:{}", r.1), "points": places, "at": "00:00:00:00", "direction": "forward", "every": 1, "adapt": adapt}));
    let held = |o: &Value| -> Vec<f64> { (0..places.len()).map(|n| o["points"][n]["confidence"].as_f64().unwrap()).collect() };
    let off = |o: &Value, n: usize| {
        over(0..o["points"][n]["path"].as_array().unwrap().len(), |i| {
            let q = &o["points"][n]["path"][i]["p"];
            let want = moved(similar, 0, i, [places[n][0] * W as f64, places[n][1] * H as f64]);
            (q[0].as_f64().unwrap() * W as f64 - want[0]).hypot(q[1].as_f64().unwrap() * H as f64 - want[1])
        })
    };
    let (follows, first) = (track("change"), track("never"));
    for n in 0..places.len() {
        let (a, b) = (off(&follows, n), off(&first, n));
        eprintln!("changing {:?}: follows {:.3}/{:.3} ({}), the first only {:.3}/{:.3} ({})", places[n], a.mean, a.worst, held(&follows)[n], b.mean, b.worst, held(&first)[n]);
        assert!(a.mean <= 0.5, "{} {}", a.mean, a.worst);
    }
    let sum = |v: Vec<f64>| v.iter().sum::<f64>();
    assert!(sum(held(&first)) < sum(held(&follows)) - 0.8, "{:?} {:?}", held(&first), held(&follows));
}
/// In every frame anew, a pattern is held whatever it becomes: in the end it is wholly another one. The first pattern alone is lost, everywhere.
#[test]
fn a_pattern_may_become_anything() {
    let Some(r) = covered("points-other", similar, becoming) else { return };
    let places = [[0.40, 0.45], [0.52, 0.40], [0.45, 0.6], [0.6, 0.55], [0.36, 0.3]];
    for adapt in ["every", "change", "never"] {
        let o = r.ok("motion_track", json!({"op": "point", "clip": format!("clip:{}", r.1), "points": places, "at": "00:00:00:00", "direction": "forward", "every": 1, "adapt": adapt}));
        let mut all = vec![];
        for (n, p) in places.iter().enumerate() {
            let e = over(0..N, |i| {
                let q = &o["points"][n]["path"][i]["p"];
                let want = moved(similar, 0, i, [p[0] * W as f64, p[1] * H as f64]);
                (q[0].as_f64().unwrap() * W as f64 - want[0]).hypot(q[1].as_f64().unwrap() * H as f64 - want[1])
            });
            let held = o["points"][n]["confidence"].as_f64().unwrap();
            eprintln!("{adapt} {p:?}: {:.3}/{:.3} ({held})", e.mean, e.worst);
            all.push((held, e.mean, e.worst))
        }
        match adapt {
            // (what it becomes has no place of its own: it is where it was, within the share that is another one)
            "every" => assert!(all.iter().all(|a| a.0 > 0.9 && a.1 <= 2.5 && a.2 <= 5.0), "{all:?}"),
            "change" => assert!(all.iter().filter(|a| a.0 > 0.5).count() >= 3, "{all:?}"),
            _ => assert!(all.iter().all(|a| a.0 == 0.0 && a.1 > 5.0), "{all:?}"),
        }
    }
    let e = r.0.call(&Ctx::none(), "motion_track", json!({"op": "point", "clip": format!("clip:{}", r.1), "points": places, "adapt": "sometimes"})).err().map(|e| format!("{e:#}")).unwrap_or_default();
    assert!(e.contains("every"), "{e}");
}
fn becoming(i: usize, at: [f64; 2]) -> Option<f64> {
    let q = apply(&inverse(&similar(i)), at);
    let a = i as f64 / (N - 1) as f64;
    Some(texture(q[0], q[1]) * (1.0 - a) + texture(q[0] + 4000.0, q[1] + 2500.0) * a)
}
/// The thing of `similar` that becomes another one, half of it.
fn changing(i: usize, at: [f64; 2]) -> Option<f64> {
    let q = apply(&inverse(&similar(i)), at);
    let a = 0.55 * i as f64 / (N - 1) as f64;
    Some(texture(q[0], q[1]) * (1.0 - a) + texture(q[0] + 4000.0, q[1] + 2500.0) * a)
}
/// Several patterns make one motion: match move, stabilise, a corner pin on four of them, and any parameter that a track is written into.
#[test]
fn patterns_move_pictures_and_parameters() {
    let Some(r) = rig("patterns", similar) else { return };
    let c = r.ok("comp", json!({"op": "create", "clips": [format!("clip:{}", r.1)]}))["comp"].as_str().unwrap().to_string();
    let add = |kind: &str, v: Value| r.ok("comp", json!({"op": "add", "comp": c, "kind": kind, "values": v}))["node"].as_str().unwrap().to_string();
    let node = |a: &str| {
        let p = r.0.engine.doc.snapshot();
        p.comp(c[5..].parse().unwrap()).unwrap().find(a.rsplit('/').next().unwrap().parse().unwrap()).unwrap().clone()
    };
    let user = r.seq().video[0].clips[0].clone();
    let time = |i: usize| links::comp_time(&r.0.engine.doc.snapshot(), &user, at(i));
    let places = json!([[0.4, 0.42], [0.58, 0.4], [0.6, 0.6], [0.42, 0.58]]);
    // what a transform does to a place of its input, in pixels
    let put = |n: &comp::CompNode, t: Time, p: [f64; 2]| -> [f64; 2] {
        let k = n.schema().unwrap();
        let (c, z, a) = (n.params.value(k, "center", t), n.params.value(k, "scale", t), (n.params.float(k, "rotation", t) as f64).to_radians());
        let pv = if k.def("pivot").is_some() { n.params.value(k, "pivot", t) } else { [0.5, 0.5, 0., 0.] };
        let (x, y) = ((p[0] - pv[0] as f64 * W as f64) * z[0] as f64, (p[1] - pv[1] as f64 * H as f64) * z[1] as f64);
        [c[0] as f64 * W as f64 + x * a.cos() - y * a.sin(), c[1] as f64 * H as f64 + x * a.sin() + y * a.cos()]
    };
    // match move: what is placed at the reference stays on the thing
    for kind in ["transform", "merge"] {
        let t = add(kind, json!({"center": [0.6, 0.45], "scale": 0.5, "rotation": 10}));
        r.ok("motion_track", json!({"op": "node", "target": t, "patterns": places, "at": "00:00:00:00"}));
        let n = node(&t);
        for p in [[0.5, 0.5], [0.2, 0.3], [0.9, 0.8]] {
            let p = [p[0] * W as f64, p[1] * H as f64];
            let first = put(&n, time(0), p);
            let e = over(0..N, |i| {
                let (got, want) = (put(&n, time(i), p), moved(similar, 0, i, first));
                (got[0] - want[0]).hypot(got[1] - want[1])
            });
            eprintln!("{kind} along {p:?}: mean {:.3}, worst {:.3}", e.mean, e.worst);
            assert!(e.mean <= 0.5, "{kind}: {} {}", e.mean, e.worst);
        }
    }
    // stabilise: the thing stands still in the picture that comes out, also from the middle and by an outline
    for (what, v) in [("patterns", json!({"patterns": places})), ("an outline", json!({"points": [[0.35, 0.3], [0.65, 0.3], [0.65, 0.7], [0.35, 0.7]]}))] {
        let t = add("transform", json!({}));
        let mut a = json!({"op": "node", "target": t, "steady": true, "at": "00:00:00:00"});
        a.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        r.ok("motion_track", a);
        let n = node(&t);
        for p in [[0.5, 0.5], [0.42, 0.45]] {
            let p = [p[0] * W as f64, p[1] * H as f64];
            let e = over(0..N, |i| {
                let got = put(&n, time(i), moved(similar, 0, i, p));
                (got[0] - p[0]).hypot(got[1] - p[1])
            });
            eprintln!("steady by {what} at {p:?}: mean {:.3}, worst {:.3}", e.mean, e.worst);
            assert!(e.mean <= 0.5, "steady by {what}: {} {}", e.mean, e.worst);
        }
    }
    // a corner pin on four patterns, clockwise
    let pin = add("corner_pin", json!({}));
    r.ok("motion_track", json!({"op": "node", "target": pin, "patterns": places, "at": "00:00:00:00"}));
    let n = node(&pin);
    for (id, p) in [("top_left", [0.4, 0.42]), ("top_right", [0.58, 0.4]), ("bottom_right", [0.6, 0.6]), ("bottom_left", [0.42, 0.58])] {
        let e = over(0..N, |i| {
            let got = n.params.value(n.schema().unwrap(), id, time(i));
            let want = moved(similar, 0, i, [p[0] * W as f64, p[1] * H as f64]);
            (got[0] as f64 * W as f64 - want[0]).hypot(got[1] as f64 * H as f64 - want[1])
        });
        eprintln!("corner {id}: mean {:.3}, worst {:.3}", e.mean, e.worst);
        assert!(e.mean <= 0.5, "{id}: {} {}", e.mean, e.worst);
    }
    // written into parameters: of a node, of a title, of a clip; a place, an angle, a size
    let one = r;
    let Some(r) = rig("exported", similar) else { return };
    let c = r.ok("comp", json!({"op": "create", "name": "over it"}))["comp"].as_str().unwrap().to_string();
    let user = r.ok("place", json!({"source": {"kind": "comp", "comp": c, "duration": "00:00:01:23"}, "mode": "on_top", "at": "00:00:00:00"}));
    let user: Id = user["video"][0].as_str().unwrap()[5..].parse().unwrap();
    let user = r.seq().clip(user).unwrap().clone();
    let add = |kind: &str, v: Value| r.ok("comp", json!({"op": "add", "comp": c, "kind": kind, "values": v}))["node"].as_str().unwrap().to_string();
    let node = |a: &str| {
        let p = r.0.engine.doc.snapshot();
        p.comp(c[5..].parse().unwrap()).unwrap().find(a.rsplit('/').next().unwrap().parse().unwrap()).unwrap().clone()
    };
    let time = |i: usize| links::comp_time(&r.0.engine.doc.snapshot(), &user, at(i));
    let k = add("control", json!({}));
    let s = add("shape", json!({}));
    let t = r.ok("title", json!({"op": "add", "text": "Here", "at": "00:00:00:00", "dur": "00:00:01:22"}))["clip"].as_str().unwrap().to_string();
    let o = r.ok("motion_track", json!({"op": "point", "clip": format!("clip:{}", r.1), "points": [[0.4, 0.42], [0.58, 0.4]], "at": "00:00:00:00", "export": {"position": format!("{k}.point"), "rotation": format!("{s}.rotation"), "scale": format!("{s}.scale"), "x": format!("{k}.a"), "y": format!("{k}.b")}}));
    assert_eq!(o["exported"].as_object().unwrap().len(), 5, "{o}");
    let (nk, ns) = (node(&k), node(&s));
    let mid = [0.49 * W as f64, 0.41 * H as f64];
    let e = over(0..N, |i| {
        let want = moved(similar, 0, i, mid);
        let t = time(i);
        let p = nk.params.value(nk.schema().unwrap(), "point", t);
        let (x, y) = (nk.params.float(nk.schema().unwrap(), "a", t) as f64, nk.params.float(nk.schema().unwrap(), "b", t) as f64);
        let d = (p[0] as f64 * W as f64 - want[0]).hypot(p[1] as f64 * H as f64 - want[1]);
        d.max((x * W as f64 - want[0]).hypot(y * H as f64 - want[1]))
    });
    assert!(e.mean <= 0.5, "exported place: {} {}", e.mean, e.worst);
    for i in [0, 20, N - 1] {
        let t = time(i);
        let (a, z) = (ns.params.float(ns.schema().unwrap(), "rotation", t) as f64, ns.params.float(ns.schema().unwrap(), "scale", t) as f64);
        assert!((a - 0.35 * i as f64).abs() < 0.35 && (z / (1.0 + 0.004 * i as f64) - 1.0).abs() < 0.006, "{i}: {a} {z}");
    }
    let o = r.ok("motion_track", json!({"op": "point", "clip": format!("clip:{}", r.1), "points": [[0.4, 0.42]], "at": "00:00:00:00", "export": {"position": format!("{t}.position")}}));
    assert!(o["exported"][format!("{t}.position")].as_u64() > Some(1), "{o}");
    let q = r.seq();
    let c2 = q.clip(t[5..].parse().unwrap()).unwrap();
    let e = over(0..N, |i| {
        let v = c2.video.value(schemas::clip_video(), "position", c2.local_time(at(i)));
        let want = moved(similar, 0, i, [0.4 * W as f64, 0.42 * H as f64]);
        (v[0] as f64 + W as f64 * 0.5 - want[0]).hypot(v[1] as f64 + H as f64 * 0.5 - want[1])
    });
    assert!(e.mean <= 0.6, "a clip's position: {} {}", e.mean, e.worst);
    // what cannot be says why, and nothing is written
    let before = r.0.engine.doc.snapshot();
    for (a, why) in [
        (json!({"op": "point", "clip": format!("clip:{}", r.1), "points": [[0.4, 0.42]], "at": "00:00:00:00", "export": {"rotation": format!("{s}.rotation")}}), "two or more"),
        (json!({"op": "point", "clip": format!("clip:{}", r.1), "points": [[0.4, 0.42]], "at": "00:00:00:00", "export": {"position": format!("{s}.rotation")}}), "one number"),
        (json!({"op": "point", "clip": format!("clip:{}", r.1), "points": [[0.4, 0.42]], "at": "00:00:00:00", "export": {"x": format!("{k}.point")}}), "is a place"),
        (json!({"op": "point", "clip": format!("clip:{}", r.1), "points": [[0.4, 0.42]], "at": "00:00:00:00", "export": {"x": format!("{k}.nothing")}}), "nothing"),
        (json!({"op": "node", "target": s, "patterns": places, "steady": true, "at": "00:00:00:00"}), "steady is for"),
        (json!({"op": "node", "target": pin, "patterns": [[0.5, 0.5]], "at": "00:00:00:00"}), "four patterns"),
        (json!({"op": "node", "target": pin, "patterns": places, "points": places, "at": "00:00:00:00"}), "not both"),
    ] {
        // (nodes of the first film stand in its composition)
        let of = if a["target"] == json!(pin) { &one } else { &r };
        let e = match of.0.call(&Ctx::none(), "motion_track", a.clone()) {
            Ok(o) => panic!("{a} should fail: {}", o.json),
            Err(e) => format!("{e:#}"),
        };
        assert!(e.contains(why), "{a}: {e}");
    }
    assert!(*r.0.engine.doc.snapshot() == *before);
}
/// comp-planar: a plane by each motion that it can make, its corners within a pixel in the mean; what holds less than the motion does is further off.
#[test]
fn planes_are_followed_by_their_motion() {
    fn shift(i: usize) -> M {
        [1.0, 0.0, 3.0 * i as f64, 0.0, 1.0, 12.0 * (i as f64 * 0.13).sin(), 0.0, 0.0, 1.0]
    }
    fn sheared(i: usize) -> M {
        let t = i as f64;
        let m = similar(i);
        let k = 0.003 * t;
        // along the picture, about its middle
        let o = H as f64 * 0.5;
        [m[0], m[1] + k * m[0], m[2] - k * m[0] * o, m[3], m[4] + k * m[3], m[5] - k * m[3] * o, 0.0, 0.0, 1.0]
    }
    let outline = json!([[0.3, 0.25], [0.7, 0.25], [0.7, 0.75], [0.3, 0.75]]);
    let corners = [(0.3, 0.25), (0.7, 0.25), (0.7, 0.75), (0.3, 0.75)];
    for (motion, m) in [("translation", shift as fn(usize) -> M), ("similarity", similar), ("affine", sheared), ("perspective", plane)] {
        let Some(r) = rig(&format!("motion-{motion}"), m) else { return };
        let off = |how: Option<&str>| -> Err2 {
            let mut a = json!({"op": "planar", "clip": format!("clip:{}", r.1), "points": outline, "at": "00:00:00:00", "every": 1});
            if let Some(h) = how {
                a["motion"] = json!(h)
            }
            let o = r.ok("motion_track", a);
            let path = o["path"].as_array().unwrap().clone();
            assert_eq!(path.len(), N);
            over(0..N * 4, |k| {
                let (i, c) = (k / 4, corners[k % 4]);
                let q = &path[i]["points"][k % 4];
                let want = moved(m, 0, i, [c.0 * W as f64, c.1 * H as f64]);
                (q[0].as_f64().unwrap() * W as f64 - want[0]).hypot(q[1].as_f64().unwrap() * H as f64 - want[1])
            })
        };
        for how in [Some(motion), None] {
            let e = off(how);
            eprintln!("{motion} by {how:?}: mean {:.3}, worst {:.3}", e.mean, e.worst);
            assert!(e.mean <= 1.0, "{motion} by {how:?}: {} {}", e.mean, e.worst);
        }
        if motion != "translation" {
            assert!(off(Some("translation")).mean > 2.0, "a shift is not all of it");
        }
        // the same for a node: the corners of a plane node
        let c = r.ok("comp", json!({"op": "create", "clips": [format!("clip:{}", r.1)]}))["comp"].as_str().unwrap().to_string();
        let n = r.ok("comp", json!({"op": "add", "comp": c, "kind": "plane"}))["node"].as_str().unwrap().to_string();
        r.ok("motion_track", json!({"op": "node", "target": n, "at": "00:00:00:00", "points": outline, "motion": motion}));
        let p = r.0.engine.doc.snapshot();
        let node = p.comp(c[5..].parse().unwrap()).unwrap().find(n.rsplit('/').next().unwrap().parse().unwrap()).unwrap().clone();
        let k = node.schema().unwrap();
        let e = over(0..N * 4, |x| {
            let (i, c) = (x / 4, corners[x % 4]);
            let q = ["top_left", "top_right", "bottom_left", "bottom_right"].map(|id| node.params.value(k, id, at(i)));
            let g = apply(&quad(q.map(|c| [c[0] as f64, c[1] as f64])), [c.0, c.1]);
            let want = moved(m, 0, i, [c.0 * W as f64, c.1 * H as f64]);
            (g[0] * W as f64 - want[0]).hypot(g[1] * H as f64 - want[1])
        });
        eprintln!("a plane node, {motion}: mean {:.3}, worst {:.3}", e.mean, e.worst);
        assert!(e.mean <= 1.0, "{motion}: {} {}", e.mean, e.worst);
    }
}
/// Something with a texture of its own comes down in front of the plane, and covers most of it.
fn edge(i: usize) -> f64 {
    0.55 + 6.0 * (i as f64 - FROM as f64) / W as f64
}
/// The frame that is followed from, in both directions.
const FROM: usize = 40;
fn crossing(i: usize, p: [f64; 2]) -> Option<f64> {
    let edge = edge(i) * W as f64;
    (p[0] < edge).then(|| texture((p[0] - edge) * 1.3 + 5000.0, (p[1] - 4.0 * i as f64) * 1.3 + 900.0))
}
/// With a mask for what lies in front, outlined by hand, keyed on a mask node or standing still, the plane is followed behind it; without one it is
/// carried away or lost for a while.
#[test]
fn a_plane_is_followed_behind_what_covers_it() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/comp_track");
    std::fs::create_dir_all(&dir).unwrap();
    let Some(r) = covered("covered", plane, crossing) else { return };
    let add = |c: &str, kind: &str, v: Value| r.ok("comp", json!({"op": "add", "comp": c, "kind": kind, "values": v}))["node"].as_str().unwrap().to_string();
    // the mask of it, in a composition of its own over the footage: a rectangle whose edge moves as it does
    let mask = |c: &str| {
        let at = |i: usize| json!([edge(i) - 0.295, 0.5]);
        let front = add(c, "mask.rect", json!({"center": at(0), "size": [0.305, 0.6]}));
        r.ok("keyframe", json!({"op": "add", "target": front, "param": "center", "at": "00:00:00:00", "value": at(0)}));
        r.ok("keyframe", json!({"op": "add", "target": front, "param": "center", "at": "00:00:01:22", "value": at(N - 1)}));
        front
    };
    let m = r.ok("comp", json!({"op": "create", "name": "in front"}))["comp"].as_str().unwrap().to_string();
    r.ok("place", json!({"source": {"kind": "comp", "comp": m, "duration": "00:00:01:23"}, "mode": "on_top", "at": "00:00:00:00"}));
    let front = mask(&m);
    let outline = json!([[0.34, 0.25], [0.7, 0.25], [0.7, 0.75], [0.34, 0.75]]);
    let corners = [(0.34, 0.25), (0.7, 0.25), (0.7, 0.75), (0.34, 0.75)];
    let off = |occluder: Option<Value>| -> Err2 {
        let mut a = json!({"op": "planar", "clip": format!("clip:{}", r.1), "points": outline, "at": "00:00:01:15", "every": 1});
        if let Some(o) = occluder {
            a["occluder"] = o
        }
        let o = r.ok("motion_track", a);
        let path = o["path"].as_array().unwrap().clone();
        over(0..path.len() * 4, |k| {
            let (i, c) = (k / 4, corners[k % 4]);
            let q = &path[i]["points"][k % 4];
            let want = moved(plane, FROM, i, [c.0 * W as f64, c.1 * H as f64]);
            (q[0].as_f64().unwrap() * W as f64 - want[0]).hypot(q[1].as_f64().unwrap() * H as f64 - want[1])
        })
    };
    let without = off(None);
    let with = off(Some(json!(front)));
    eprintln!("without {:.2}/{:.2}, with the mask {:.2}/{:.2}", without.mean, without.worst, with.mean, with.worst);
    assert!(with.mean <= 1.0, "{} {}", with.mean, with.worst);
    assert!(without.mean > 5.0, "it is carried away: {}", without.mean);
    // an outline that stays does as well where the thing in front stays in it
    let still = off(Some(json!([[0.0, 0.0], [0.6, 0.0], [0.6, 1.0], [0.0, 1.0]])));
    eprintln!("behind an outline that stays {:.2}/{:.2}", still.mean, still.worst);
    assert!(still.mean <= 1.0, "{} {}", still.mean, still.worst);
    // what is no mask is refused
    let n = add(&m, "plane", json!({}));
    for (o, why) in [(json!(n), "no outline"), (json!([[0.1, 0.1]]), "at least 3"), (json!("window:3"), "no mask node"), (json!(5), "no mask node")] {
        let a = json!({"op": "planar", "clip": format!("clip:{}", r.1), "points": outline, "at": "00:00:01:15", "occluder": o});
        match r.0.call(&Ctx::none(), "motion_track", a.clone()) {
            Ok(o) => panic!("{a} should fail: {}", o.json),
            Err(e) => assert!(format!("{e:#}").contains(why), "{a}: {e:#}"),
        }
    }
    // a node of the composition that the clip becomes takes it too
    let c = r.ok("comp", json!({"op": "create", "clips": [format!("clip:{}", r.1)]}))["comp"].as_str().unwrap().to_string();
    let (n, front) = (add(&c, "plane", json!({})), mask(&c));
    r.ok("motion_track", json!({"op": "node", "target": n, "at": "00:00:01:15", "points": outline, "occluder": front}));
    let p = r.0.engine.doc.snapshot();
    let node = p.comp(c[5..].parse().unwrap()).unwrap().find(n.rsplit('/').next().unwrap().parse().unwrap()).unwrap().clone();
    let k = node.schema().unwrap();
    let e = over(0..N * 4, |x| {
        let (i, c) = (x / 4, corners[x % 4]);
        let q = ["top_left", "top_right", "bottom_left", "bottom_right"].map(|id| node.params.value(k, id, at(i)));
        let g = apply(&quad(q.map(|c| [c[0] as f64, c[1] as f64])), [c.0, c.1]);
        let want = moved(plane, FROM, i, [c.0 * W as f64, c.1 * H as f64]);
        (g[0] * W as f64 - want[0]).hypot(g[1] * H as f64 - want[1])
    });
    eprintln!("a plane node behind it: mean {:.3}, worst {:.3}", e.mean, e.worst);
    assert!(e.mean <= 1.0, "{} {}", e.mean, e.worst);
}
/// color-roto: two points drive the position, the size and the angle of a window, frame by frame; one point its position alone.
#[test]
fn two_points_drive_a_window() {
    let Some(r) = rig("points", similar) else { return };
    let clip = r.1;
    let n = r.ok("grade_node", json!({"op": "add", "clip": format!("clip:{clip}")}))["node"].as_u64().unwrap();
    let centre = [0.45, 0.55];
    for points in [json!([[0.36, 0.47], [0.56, 0.62]]), json!([[0.45, 0.55]])] {
        let two = points.as_array().unwrap().len() == 2;
        let w = r.ok("grade_node", json!({"op": "window_add", "node": format!("node:{clip}/{n}"), "shape": "circle", "values": {"center": centre, "size": [0.1, 0.12]}}))["window"].as_str().unwrap().to_string();
        r.ok("motion_track", json!({"op": "run", "target": w, "model": "point", "points": points, "direction": "forward", "at": 0}));
        let s = r.seq();
        let g = s.clip(clip).unwrap().grade.clone().unwrap();
        let x = g.node(n).unwrap().windows.last().unwrap().clone();
        let sc = schemas::window();
        // what is followed: the window's own middle, as the things around it go (one point: where that point goes)
        let c = [centre[0] * W as f64, centre[1] * H as f64];
        for i in (1..N).step_by(3) {
            let to = moved(similar, 0, i, c);
            let (pos, scale, turn) = (x.params.value(sc, "track_pos", at(i)), x.params.float(sc, "track_scale", at(i)) as f64, x.params.float(sc, "track_rotation", at(i)) as f64);
            let off = [(pos[0] as f64 * W as f64 - (to[0] - c[0])).abs(), (pos[1] as f64 * H as f64 - (to[1] - c[1])).abs()];
            println!("frame {i}, two {two}: {:.2} px off", off[0].hypot(off[1]));
            assert!(off[0].hypot(off[1]) <= 1.0, "frame {i}, two {two}: {off:.2?} px off");
            if two {
                assert!((scale - (1.0 + 0.004 * i as f64)).abs() < 0.006 && (turn - 0.35 * i as f64).abs() < 0.5, "frame {i}: scale {scale:.4}, {turn:.2} degrees");
            } else {
                assert!(scale == 1.0 && turn == 0.0, "one point has no size and no angle: {scale} {turn}");
            }
        }
        r.ok("grade_node", json!({"op": "window_remove", "window": w}));
    }
}
/// fx-lens-flare: the lamp of a flare is put on a place that is tracked, and stays on it to a pixel, also where the picture of the clip is smaller on the
/// screen, turned and moved.
#[test]
fn a_flare_stays_on_its_lamp() {
    for (name, place) in [("flare", json!({})), ("flare-small", json!({"zoom": [0.6, 0.6], "position": [120, 30], "rotation": 12}))] {
        let Some(r) = rig(name, similar) else { return };
        let clip = format!("clip:{}", r.1);
        if place != json!({}) {
            r.ok("param_set", json!({"target": clip, "values": place}));
        }
        // a place of the thing in the first frame, as the picture has it and as the frame of the timeline shows it
        let p0 = [0.42 * W as f64, 0.46 * H as f64];
        let shown = |p: [f64; 2]| -> [f64; 2] {
            if place == json!({}) {
                return p;
            }
            let (s, c) = 12f64.to_radians().sin_cos();
            let (x, y) = ((p[0] - 640.0) * 0.6, (p[1] - 360.0) * 0.6);
            [640.0 + 120.0 + x * c - y * s, 360.0 + 30.0 + x * s + y * c]
        };
        let picture = |i: usize| {
            let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(W as u32, H as u32) };
            let s = r.seq();
            pn_gpu::autorelease(|| r.0.engine.render_frame(&s, at(i), &o)).unwrap().px
        };
        let frames = [0usize, 17, N - 1];
        let bare: Vec<_> = frames.iter().map(|i| picture(*i)).collect();
        let f = r.ok("fx", json!({"op": "add", "target": clip, "type": "lens_flare", "values": {"style": "anamorphic", "intensity": 60, "ghosts": 0, "streak": 0}}))["fx"][0].as_str().unwrap().to_string();
        let q = shown(p0);
        let o = r.ok("motion_track", json!({"op": "point", "clip": clip, "points": [[q[0] / W as f64, q[1] / H as f64]], "at": "00:00:00:00", "export": {"position": format!("{f}.position")}}));
        assert!(o["exported"][format!("{f}.position")].as_u64() > Some(1), "{o}");
        for (k, i) in frames.iter().enumerate() {
            let px = picture(*i);
            let want = shown(moved(similar, 0, *i, p0));
            // the top of the glare: the middle of what is added near it, looked for from its place on until it stands (a wide glow in a fixed window would
            // say "here" wherever it is)
            let (mut at, mut n) = (want, 0.0);
            for _ in 0..40 {
                let (mut x, mut y, mut w) = (0.0, 0.0, 0.0);
                for j in (at[1] as usize).saturating_sub(14)..(at[1] as usize + 15).min(H) {
                    for u in (at[0] as usize).saturating_sub(14)..(at[0] as usize + 15).min(W) {
                        let r = (u as f64 + 0.5 - at[0]).hypot(j as f64 + 0.5 - at[1]);
                        if r < 12.0 {
                            let d = ((px[j * W + u][1] as f64).powf(2.4) - (bare[k][j * W + u][1] as f64).powf(2.4)).max(0.0);
                            // the light below counts less than the top of it
                            let d = d * d * d * (1.0 - r / 12.0);
                            (x, y, w) = (x + d * (u as f64 + 0.5), y + d * (j as f64 + 0.5), w + d)
                        }
                    }
                }
                (at, n) = ([x / w, y / w], w)
            }
            let (x, y) = (at[0] * n, at[1] * n);
            let off = (x / n - want[0]).hypot(y / n - want[1]);
            eprintln!("{name}, frame {i}: the lamp is {off:.2} px beside its place ({n:.1})");
            assert!(n > 0.5 && off <= 1.0, "{name}, frame {i}: {off:.2} px ({n:.2})");
        }
    }
}

/// A wall with a pattern of its own stands before most of the window and does not move (color-roto: features are left out and added by hand).
#[test]
fn features_are_left_out_and_added() {
    let wall = |_: usize, p: [f64; 2]| ((520.0..760.0).contains(&p[0]) && (250.0..470.0).contains(&p[1])).then(|| texture(p[0] * 1.7 + 4000.0, p[1] * 1.7) + 0.1);
    let Some(r) = covered("leave-out", similar, wall) else { return };
    let clip = r.1;
    let w = r.ok("grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": "circle", "values": {"center": [0.5, 0.5], "size": [0.14, 0.24]}}));
    let w = w["window"].as_str().unwrap().to_string();
    let win = || r.0.engine.doc.snapshot().active().unwrap().clip(clip).unwrap().grade.as_ref().unwrap().nodes.iter().flat_map(|n| &n.windows).next().unwrap().clone();
    let list = |a: Value| -> Vec<[f64; 2]> {
        let mut x = json!({"op": "features", "target": w, "at": "0f"});
        x.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        r.ok("motion_track", x)["features"].as_array().unwrap().iter().map(|v| [v["at"][0].as_f64().unwrap(), v["at"][1].as_f64().unwrap()]).collect()
    };
    let before = r.0.engine.doc.revision();
    let all = list(json!({}));
    let inside = |p: &[f64; 2]| (520.0..760.0).contains(&(p[0] * W as f64)) && (250.0..470.0).contains(&(p[1] * H as f64));
    assert!(all.len() > 60 && all.iter().filter(|p| inside(p)).count() > 20, "{}", all.len());
    assert_eq!(r.0.engine.doc.revision(), before, "looking changes nothing");
    // where the window should be: the thing behind the wall moves by `similar`
    let want = |i: usize| {
        let p = apply(&similar(i), [W as f64 / 2.0, H as f64 / 2.0]);
        [p[0] / W as f64 - 0.5, p[1] / H as f64 - 0.5]
    };
    let off = || {
        let w = win();
        (4..N).step_by(4).map(|i| {
            let v = w.params.value(schemas::window(), "track_pos", Time::from_secs(i as f64 / 25.0));
            ((v[0] as f64 - want(i)[0]) * W as f64).hypot((v[1] as f64 - want(i)[1]) * H as f64)
        }).fold(0.0, f64::max)
    };
    r.ok("motion_track", json!({"op": "run", "target": w, "at": "0f", "direction": "forward"}));
    let with_the_wall = off();
    r.ok("motion_track", json!({"op": "clear", "target": w}));
    // a click on each feature of the wall
    let out: Vec<Value> = all.iter().filter(|p| inside(p)).map(|p| json!([p[0], p[1], 0.03])).collect();
    let left = list(json!({"leave_out": out}));
    assert!(left.len() > 5 && left.iter().all(|p| !inside(p) || all.iter().filter(|q| inside(q)).all(|q| ((p[0] - q[0]) * W as f64 / H as f64).hypot(p[1] - q[1]) > 0.029)), "{left:?}");
    r.ok("motion_track", json!({"op": "run", "target": w, "at": "0f", "direction": "forward", "leave_out": out}));
    let without = off();
    println!("off by {with_the_wall:.2} px with the wall, {without:.2} px without it");
    assert!(without < 1.0 && with_the_wall > 4.0 * without, "{with_the_wall} {without}");
    // one more by hand, said to be so; not where there is nothing
    let o = r.ok("motion_track", json!({"op": "features", "target": w, "at": "0f", "leave_out": out, "add": [[0.2, 0.3]]}));
    let by: Vec<&Value> = o["features"].as_array().unwrap().iter().filter(|v| v["by_hand"] == true).collect();
    assert!(by.len() == 1 && (by[0]["at"][0].as_f64().unwrap() - 0.2).abs() < 1e-3, "{o}");
    for (a, why) in [
        (json!({"op": "features", "target": w, "at": "0f", "leave_out": [[0.5, 0.5, 1.0]]}), "too little texture"),
        (json!({"op": "features", "target": w, "at": "0f", "leave_out": [[0.5]]}), "[x, y, radius]"),
        (json!({"op": "run", "target": w, "at": "0f", "leave_out": [[0.5, 0.5, 9]]}), "radius"),
    ] {
        let e = r.no("motion_track", a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
}
/// What is left out goes where the window goes: a wheel on the thing that turns by itself is left out where it is in the first frame, and never counts.
#[test]
fn what_is_left_out_goes_along() {
    let wheel = |i: usize, at: [f64; 2]| {
        let p = apply(&inverse(&similar(i)), at);
        ((560.0..740.0).contains(&p[0]) && (270.0..450.0).contains(&p[1])).then(|| texture(p[0] * 1.7 + 4000.0 + 13.0 * i as f64, p[1] * 1.7 + 5.0 * i as f64) + 0.1)
    };
    let Some(r) = covered("leave-out-wheel", similar, wheel) else { return };
    let clip = r.1;
    let w = r.ok("grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": "circle", "values": {"center": [0.5, 0.5], "size": [0.13, 0.22]}}))["window"].as_str().unwrap().to_string();
    let out: Vec<Value> = (0..4).flat_map(|i| (0..4).map(move |j| json!([(577.0 + 48.0 * i as f64) / W as f64, (288.0 + 48.0 * j as f64) / H as f64, 0.055]))).collect();
    r.ok("motion_track", json!({"op": "run", "target": w, "at": "0f", "direction": "forward", "leave_out": out}));
    let win = r.0.engine.doc.snapshot().active().unwrap().clip(clip).unwrap().grade.as_ref().unwrap().nodes.iter().flat_map(|n| &n.windows).next().unwrap().clone();
    let off = (4..N)
        .step_by(4)
        .map(|i| {
            let p = apply(&similar(i), [W as f64 / 2.0, H as f64 / 2.0]);
            let v = win.params.value(schemas::window(), "track_pos", Time::from_secs(i as f64 / 25.0));
            ((v[0] as f64 - p[0] / W as f64 + 0.5) * W as f64).hypot((v[1] as f64 - p[1] / H as f64 + 0.5) * H as f64)
        })
        .fold(0.0, f64::max);
    println!("off by {off:.2} px");
    assert!(off < 1.0, "{off}");
}
/// color-roto: one frame of a track is corrected, the others stay.
#[test]
fn one_frame_of_a_track_is_corrected() {
    let Some(r) = rig("frame-mode", similar) else { return };
    let clip = r.1;
    let w = r.ok("grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": "circle", "values": {"center": [0.5, 0.5], "size": [0.1, 0.15]}}))["window"].as_str().unwrap().to_string();
    let win = || r.0.engine.doc.snapshot().active().unwrap().clip(clip).unwrap().grade.as_ref().unwrap().nodes.iter().flat_map(|n| &n.windows).next().unwrap().clone();
    let v = |id: &str, i: usize| win().params.value(schemas::window(), id, Time::from_secs(i as f64 / 25.0));
    r.ok("motion_track", json!({"op": "run", "target": w, "at": "0f", "direction": "forward"}));
    let (was, keys) = (win(), win().params.keys("track_pos").unwrap().len());
    let rev = r.0.engine.doc.revision();
    r.ok("motion_track", json!({"op": "frame_mode", "target": w, "at": "20f", "center": [0.7, 0.4], "factor": 1.5, "angle": 12}));
    assert_eq!(r.0.engine.doc.revision(), rev + 1, "one step");
    assert!((v("track_pos", 20)[0] - 0.2).abs() < 1e-3 && (v("track_pos", 20)[1] + 0.1).abs() < 1e-3, "{:?}", v("track_pos", 20));
    assert!((v("track_scale", 20)[0] - 1.5).abs() < 1e-4 && (v("track_rotation", 20)[0] - 12.0).abs() < 1e-4);
    // the measured keys are there as they were
    let now = win();
    assert!(now.params.keys("track_pos").unwrap().len() <= keys + 1);
    for k in was.params.keys("track_pos").unwrap().iter().filter(|k| k.t != Time::from_secs(0.8)) {
        assert!(now.params.keys("track_pos").unwrap().iter().any(|q| q.t == k.t && q.v == k.v), "{:?}", k.t);
    }
    r.0.engine.doc.undo();
    assert_eq!(win(), was);
    // without a track it comes from where it stood
    r.ok("motion_track", json!({"op": "clear", "target": w}));
    r.ok("motion_track", json!({"op": "frame_mode", "target": w, "at": "40f", "center": [0.9, 0.5]}));
    assert!((v("track_pos", 20)[0] - 0.2).abs() < 1e-3 && v("track_pos", 0)[0].abs() < 1e-6 && (v("track_pos", 40)[0] - 0.4).abs() < 1e-5, "{:?}", v("track_pos", 20));
    for (a, why) in [
        (json!({"op": "frame_mode", "target": w, "at": "40f"}), "needs center"),
        (json!({"op": "frame_mode", "target": w, "at": "40f", "factor": 0}), "factor"),
        (json!({"op": "frame_mode", "target": w, "at": "40f", "center": [0.5]}), "center"),
    ] {
        let e = r.no("motion_track", a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
}
