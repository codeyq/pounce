//! key-basic, key-interp, as commands: keys of numbers, colours and places of everything that has them, and what lies between, at a thousand times.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
struct Kit {
    app: Arc<App>,
    s: Id,
}
/// V1: a clip 11 at half speed whose picture begins at 4 s, from frame 100, with an effect and a grade with a window; V2: a title 12 and a colour 13; A1:
/// sound 14.
fn kit() -> Kit {
    let mut p = Project { next_id: 5000, ..Default::default() };
    let d = f(5000);
    let info = MediaInfo {
        duration: d,
        video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 5000, par: 1.0, ..Default::default() }],
        audio: vec![AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() }],
        ..Default::default()
    };
    let media = p.add_media(MediaItem { name: "a".into(), path: "/no/a.mov".into(), info, offline: true, ..Default::default() });
    let node = Node { id: 400, windows: vec![Window { id: 450, ..Default::default() }], ..Default::default() };
    let a = Clip {
        id: 11,
        media,
        start: f(100),
        dur: f(600),
        src_in: f(100),
        speed: 0.5,
        fx: vec![Effect::new(333, "gaussian_blur")],
        grade: Some(Arc::new(Grade { nodes: vec![node], ..Default::default() })),
        ..Default::default()
    };
    let mut t = Clip { id: 12, kind: ClipKind::Title, start: f(100), dur: f(600), ..Default::default() };
    t.gen_params.set_text("text", "Hello");
    let g = Clip { id: 13, kind: ClipKind::Generator, generator: "solid".into(), start: f(800), dur: f(600), ..Default::default() };
    let s = Clip { id: 14, media, start: f(100), dur: f(600), ..Default::default() };
    let track = |id, kind, v: Vec<Clip>| Arc::new(Track { id, kind, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    let s = p.add_sequence(Sequence {
        name: "EP01".into(),
        rate: R,
        width: 1920,
        height: 1080,
        video: vec![track(1, TrackKind::Video, vec![a]), track(2, TrackKind::Video, vec![t, g])],
        audio: vec![track(3, TrackKind::Audio, vec![s])],
        ..Default::default()
    });
    p.active_sequence = s;
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, s }
}
impl Kit {
    fn run(&self, a: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), "keyframe", a).map(|o| o.json)
    }
    fn ok(&self, a: Value) -> Value {
        self.run(a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
    }
    fn bytes(&self) -> String {
        serde_json::to_string(&*self.app.project()).unwrap()
    }
    /// The parameters behind an address, and the time of their keys at a time of the timeline.
    fn at<T>(&self, target: &str, t: Time, read: impl Fn(&ParamSet, Time) -> T) -> T {
        let p = self.app.project();
        let q = p.seq(self.s).unwrap();
        let clip = |i: Id| q.clip(i).unwrap().clone();
        match target {
            "clip:11" => read(&clip(11).video, clip(11).local_time(t)),
            "title:12" => read(&clip(12).gen_params, clip(12).local_time(t)),
            "generator:13" => read(&clip(13).gen_params, clip(13).local_time(t)),
            "clip:14" => read(&clip(14).audio, clip(14).local_time(t)),
            "fx:333" => read(&clip(11).fx[0].params, clip(11).local_time(t)),
            "node:11/400" => read(&clip(11).grade.as_ref().unwrap().nodes[0].params, clip(11).local_time(t)),
            "window:450" => read(&clip(11).grade.as_ref().unwrap().nodes[0].windows[0].params, clip(11).local_time(t)),
            "A1" => read(&q.audio[0].audio, t),
            _ => panic!("{target}"),
        }
    }
    fn value(&self, target: &str, s: &ParamSchema, id: &str, t: Time) -> [f32; 4] {
        self.at(target, t, |p, t| p.value(s, id, t))
    }
    /// (frame of the timeline, value) of the keys.
    fn keys(&self, target: &str, id: &str, from: Time) -> Vec<(i64, [f32; 4])> {
        let zero = self.at(target, from, |_, t| t);
        self.at(target, from, |p, _| p.keys(id).map(|k| k.iter().map(|k| (R.to_frame_round(from + (k.t - zero)), k.v)).collect()).unwrap_or_default())
    }
}
fn list() -> Vec<(&'static str, &'static ParamSchema, &'static str, i64)> {
    use schemas::*;
    vec![
        ("clip:11", clip_video(), "opacity", 100),
        ("clip:11", clip_video(), "rotation", 100),
        ("clip:11", clip_video(), "position", 100),
        ("clip:11", clip_video(), "zoom", 100),
        ("title:12", title(), "size", 100),
        ("title:12", title(), "color", 100),
        ("title:12", title(), "position", 100),
        ("generator:13", generator("solid").unwrap(), "color", 800),
        ("clip:14", clip_audio(), "volume", 100),
        ("fx:333", video_fx("gaussian_blur").unwrap(), "radius", 100),
        ("node:11/400", node(), "lift", 100),
        ("node:11/400", node(), "temp", 100),
        ("window:450", window(), "center", 100),
        ("A1", track_audio(), "volume", 100),
    ]
}
/// Three values of a parameter, each component another, inside its limits.
fn values(d: &ParamDef) -> [[f32; 4]; 3] {
    let n = d.ty.comps();
    std::array::from_fn(|i| {
        std::array::from_fn(|c| if c < n { d.smin + (d.smax - d.smin) * ([0.3, 0.85, 0.45][i] + [0.0, -0.1, 0.05, 0.1][c]) } else { 0.0 })
    })
}
fn cubic(p: [f64; 4], t: f64) -> f64 {
    let r = 1.0 - t;
    p[0] * r * r * r + 3.0 * p[1] * r * r * t + 3.0 * p[2] * r * t * t + p[3] * t * t * t
}
/// Between two times of the timeline: a point of the curve of CSS, or the line, at each of a thousand places.
fn between(k: &Kit, (target, s, id): (&str, &ParamSchema, &str), (a, b): ((i64, [f32; 4]), (i64, [f32; 4])), ease: Option<[f32; 4]>) {
    let d = s.def(id).unwrap();
    for i in 0..1000 {
        let p = i as f64 / 1000.0;
        let (x, y) = match ease {
            Some(e) => (cubic([0.0, e[0] as f64, e[2] as f64, 1.0], p), cubic([0.0, e[1] as f64, e[3] as f64, 1.0], p)),
            None => (p, p),
        };
        let t = Time(f(a.0).0 + ((f(b.0) - f(a.0)).0 as f64 * x).round() as i64);
        let got = k.value(target, s, id, t);
        for c in 0..d.ty.comps() {
            // beyond the limits of the parameter there is nothing: a curve that goes there stays at them
            let want = (a.1[c] as f64 + (b.1[c] - a.1[c]) as f64 * y).clamp(d.min as f64, d.max as f64);
            let range = (a.1[c].abs().max(b.1[c].abs()) + (b.1[c] - a.1[c]).abs()) as f64;
            assert!((got[c] as f64 - want).abs() <= 2e-6 * range, "{target}.{id}[{c}] at {x} of the time: {}, not {want}", got[c]);
        }
    }
}
/// Numbers, colours and places of clips, titles, generators, effects, nodes, windows and tracks: made, moved, listed and taken away by command; between
/// them is what the formulas say; one step takes each back.
#[test]
fn keys_of_everything() {
    let k = kit();
    let empty = k.bytes();
    for (target, s, id, first) in list() {
        let d = s.def(id).unwrap_or_else(|| panic!("{id}"));
        let v = values(d);
        let at = [first + 20, first + 120, first + 300];
        let secs = |n: i64| f(n).secs();
        let value = |v: [f32; 4]| if d.ty.comps() == 1 { json!(v[0]) } else { json!(v[..d.ty.comps()]) };
        let name = format!("{target}.{id}");
        let same = |got: &[(i64, [f32; 4])], want: &[(i64, [f32; 4])]| {
            assert_eq!(got.iter().map(|k| k.0).collect::<Vec<_>>(), want.iter().map(|k| k.0).collect::<Vec<_>>(), "{name}");
            for (g, w) in got.iter().zip(want) {
                assert!((0..d.ty.comps()).all(|c| (g.1[c] - w.1[c]).abs() <= 1e-4 * (d.smax - d.smin)), "{name}: {g:?}, not {w:?}")
            }
        };
        let mut steps = vec![k.bytes()];
        let mut step = |a: Value| {
            k.ok(a);
            steps.push(k.bytes());
        };
        for i in [1, 0, 2] {
            step(json!({"op": "add", "target": target, "param": id, "at": secs(at[i]), "value": value(v[i])}))
        }
        let have = k.keys(target, id, f(first));
        same(&have, &[(at[0], v[0]), (at[1], v[1]), (at[2], v[2])]);
        between(&k, (target, s, id), (have[0], have[1]), None);
        between(&k, (target, s, id), (have[1], have[2]), None);
        // the list says the same
        let o = k.ok(json!({"op": "list", "target": target, "param": id}));
        assert_eq!(o["value"]["keys"].as_array().map(|k| k.len()), Some(3), "{name}: {o}");
        // the one in the middle goes behind the last
        step(json!({"op": "move", "target": target, "param": id, "at": secs(at[1]), "to": secs(first + 420)}));
        let have = k.keys(target, id, f(first));
        same(&have, &[(at[0], v[0]), (at[2], v[2]), (first + 420, v[1])]);
        between(&k, (target, s, id), (have[0], have[1]), None);
        between(&k, (target, s, id), (have[1], have[2]), None);
        // where there is none, nothing is taken away or moved
        let was = k.bytes();
        for a in [json!({"op": "remove", "at": secs(at[1])}), json!({"op": "move", "at": secs(at[1]), "to": secs(at[2])}), json!({"op": "ease", "at": secs(at[1]), "interp": "hold"})] {
            let mut a = a;
            (a["target"], a["param"]) = (json!(target), json!(id));
            assert!(k.run(a.clone()).is_err(), "{name}: {a}");
        }
        assert_eq!(k.bytes(), was);
        step(json!({"op": "remove", "target": target, "param": id, "at": secs(at[2])}));
        let have = k.keys(target, id, f(first));
        same(&have, &[(at[0], v[0]), (first + 420, v[1])]);
        between(&k, (target, s, id), (have[0], have[1]), None);
        // all of them: what it was at the first stays
        step(json!({"op": "clear", "target": target, "param": id, "at": secs(at[0])}));
        assert!(k.keys(target, id, f(first)).is_empty());
        let still = k.value(target, s, id, f(first + 333));
        assert!((0..d.ty.comps()).all(|c| (still[c] - v[0][c]).abs() <= 1e-4 * (d.smax - d.smin)), "{name}: {still:?}");
        steps.pop();
        for was in steps.into_iter().rev() {
            assert!(k.app.engine.doc.undo());
            assert!(k.bytes() == was, "{name}: one step each");
        }
    }
    assert_eq!(k.bytes(), empty);
}
/// Shapes by command, for one key and for many of several parameters at once: hold, linear, the three eases, curves of one's own, free handles; each
/// segment has its own, and only those that are named change.
#[test]
fn shapes_of_one_or_many() {
    let k = kit();
    let own = [0.2f32, -0.4, 0.3, 1.6];
    let shapes: [(&str, Option<[f32; 4]>); 5] = [
        ("linear", None),
        ("bezier", Some([0.42, 0.0, 1.0, 1.0])),
        ("bezier", Some([0.0, 0.0, 0.58, 1.0])),
        ("bezier", Some([0.42, 0.0, 0.58, 1.0])),
        ("bezier", Some(own)),
    ];
    let secs = |n: i64| f(n).secs();
    let frames = |first: i64| -> Vec<i64> { (0..6).map(|i| first + 10 + i * 90).collect() };
    for (target, s, id, first) in list() {
        let d = s.def(id).unwrap();
        let v = values(d);
        let at = frames(first);
        for (i, n) in at.iter().enumerate() {
            let x = v[i % 3];
            k.ok(json!({"op": "add", "target": target, "param": id, "at": secs(*n), "value": if d.ty.comps() == 1 { json!(x[0]) } else { json!(x[..d.ty.comps()]) }}));
        }
        for (i, (interp, ease)) in shapes.iter().enumerate() {
            let mut a = json!({"op": "ease", "target": target, "param": id, "at": secs(at[i]), "interp": interp});
            if let Some(e) = ease {
                a["ease"] = json!(e)
            }
            k.ok(a);
        }
        let have = k.keys(target, id, f(first));
        for (i, (_, ease)) in shapes.iter().enumerate() {
            between(&k, (target, s, id), (have[i], have[i + 1]), *ease)
        }
        // held: to the last moment
        k.ok(json!({"op": "ease", "target": target, "param": id, "at": secs(at[2]), "interp": "hold"}));
        for i in 0..1000 {
            let t = Time(f(at[2]).0 + (f(at[3]) - f(at[2])).0 * i / 1000);
            assert_eq!(k.value(target, s, id, t), have[2].1, "{target}.{id}");
        }
        assert_eq!(k.value(target, s, id, f(at[3]) - Time(2)), have[2].1);
        between(&k, (target, s, id), (have[1], have[2]), shapes[1].1);
        between(&k, (target, s, id), (have[3], have[4]), shapes[3].1);
    }
    // many at once, of many parameters, as one step: the first, third and fifth key of each
    let was = k.bytes();
    let mut edits = vec![];
    for (target, _, id, first) in list() {
        for i in [0, 2, 4] {
            edits.push(json!({"target": target, "param": id, "at": secs(frames(first)[i]), "interp": "bezier", "ease": own}))
        }
    }
    k.ok(json!({"op": "edit", "edits": edits}));
    for (target, s, id, first) in list() {
        let have = k.keys(target, id, f(first));
        for i in 0..5 {
            between(&k, (target, s, id), (have[i], have[i + 1]), if i % 2 == 0 { Some(own) } else { shapes[i].1 })
        }
    }
    assert!(k.app.engine.doc.undo());
    assert!(k.bytes() == was, "one step");
    // handles of its own, in units of the value: a cubic against the time of the handles
    let (target, s, id) = ("clip:11", schemas::clip_video(), "position");
    let (at, have) = (frames(100), k.keys("clip:11", "position", f(100)));
    k.ok(json!({"op": "ease", "target": target, "param": id, "at": secs(at[1]), "interp": "spline", "ease": [0.25, 0, 0.6, 0], "handles": {"out": [300, -50], "in": [40, 700]}}));
    for i in 0..1000 {
        let p = i as f64 / 1000.0;
        let x = cubic([0.0, 0.25, 0.6f32 as f64, 1.0], p);
        let got = k.value(target, s, id, Time(f(at[1]).0 + ((f(at[2]) - f(at[1])).0 as f64 * x).round() as i64));
        for (c, (out, into)) in [(300.0, 40.0), (-50.0, 700.0)].into_iter().enumerate() {
            let (a, b) = (have[1].1[c] as f64, have[2].1[c] as f64);
            let want = cubic([a, a + out, b + into, b], p);
            assert!((got[c] as f64 - want).abs() < 5e-3, "{c} at {x}: {}, not {want}", got[c]);
        }
    }
    // a file holds all of it
    let p = k.app.project();
    let back: Project = serde_json::from_slice(&serde_json::to_vec(&*p).unwrap()).unwrap();
    assert!(serde_json::to_value(&back).unwrap() == serde_json::to_value(&*p).unwrap());
}
