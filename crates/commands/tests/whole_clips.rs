//! A copy has all that its original has (edit-copy-paste, edit-duplicate): effects, parameters, keyframes, grade with its windows, curves, versions and
//! keyframes, sound, fades, transitions, labels and links, modulo ids; the originals are untouched. And what is lifted or extracted is on the
//! clipboard (edit-lift-extract).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::serialize::project_bytes;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
/// Ids of the project are beyond this, and nothing else is.
const FIRST: Id = 1_000_000_000;
fn f(n: i64) -> Time {
    R.from_frame(n)
}
struct Kit {
    app: Arc<App>,
    /// a and b: pictures with linked sound; a title above.
    clips: Vec<Id>,
    other: Id,
    dir: std::path::PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Kit {
    #[track_caller]
    fn call(&self, tool: &str, v: Value) -> Value {
        pn_gpu::autorelease(|| self.app.call(&Ctx::none(), tool, v.clone())).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn p(&self) -> ProjectRef {
        self.app.project()
    }
    /// The clips with these ids, wherever they are, as they are kept, from `base` on.
    fn told(&self, ids: &[Id], base: Time) -> Vec<Value> {
        let p = self.p();
        let all: Vec<(TrackKind, usize, Clip)> = p
            .sequences
            .values()
            .flat_map(|s| [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle].into_iter().flat_map(move |k| s.list(k).iter().enumerate().flat_map(move |(i, t)| t.clips.iter().map(move |c| (k, i, Clip::clone(c))))))
            .filter(|x| ids.contains(&x.2.id))
            .collect();
        assert_eq!(all.len(), ids.len());
        let mut all = all;
        all.sort_by_key(|x| (x.0 as u8, x.1, x.2.start));
        let mut seen = HashMap::new();
        let mut out = vec![];
        for (k, i, mut c) in all {
            c.start -= base;
            // the nodes of a version are its own, whatever they were copied from
            let versions: Vec<Value> = std::mem::take(&mut c.versions).iter().map(|v| renamed(&serde_json::to_value(&**v).unwrap(), &mut HashMap::new())).collect();
            out.push(json!([k as u8, i, renamed(&serde_json::to_value(&c).unwrap(), &mut seen), versions]));
        }
        out
    }
}
/// Every id is called by the order in which it is met first.
fn renamed(v: &Value, seen: &mut HashMap<Id, usize>) -> Value {
    let mut name = |i: Id| {
        let n = seen.len();
        *seen.entry(i).or_insert(n)
    };
    match v {
        Value::Number(n) => match n.as_u64().filter(|i| (FIRST..FIRST + 1_000_000).contains(i)) {
            Some(i) => json!(format!("#{}", name(i))),
            None => v.clone(),
        },
        Value::Array(a) => Value::Array(a.iter().map(|x| renamed(x, seen)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), renamed(x, seen))).collect()),
        Value::String(s) => {
            // "node:1000000012/…"
            let (mut out, mut digits) = (String::new(), String::new());
            for c in s.chars().chain(['\0']) {
                if c.is_ascii_digit() {
                    digits.push(c);
                    continue;
                }
                match digits.parse::<Id>().ok().filter(|i| (FIRST..FIRST + 1_000_000).contains(i)) {
                    Some(i) => out += &format!("#{}", name(i)),
                    None => out += &digits,
                }
                digits.clear();
                if c != '\0' {
                    out.push(c)
                }
            }
            json!(out)
        }
        v => v.clone(),
    }
}
/// Where two values differ first.
fn differ(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => x.keys().chain(y.keys()).find_map(|k| differ(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), &format!("{at}/{k}"))),
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().find_map(|(i, (a, b))| differ(a, b, &format!("{at}/{i}"))),
        _ => (a != b).then(|| format!("{at}: {a}, not {b}")),
    }
}
#[track_caller]
fn same(a: Vec<Value>, b: &[Value], what: &str) {
    if let Some(d) = differ(&json!(a), &json!(b), "") {
        panic!("{what}: {d}")
    }
}
/// The first number that a schema has, and half of its range.
fn number(s: &'static ParamSchema) -> (&'static str, f64, f64) {
    let d = s.defs.iter().find(|d| matches!(d.ty, ParamType::Float) && d.max > d.min).unwrap_or_else(|| panic!("{} has no number", s.id));
    (d.id, (d.min + (d.max - d.min) * 0.5) as f64, (d.min + (d.max - d.min) * 0.75) as f64)
}
fn kit(name: &str) -> Kit {
    let dir = std::env::temp_dir().join(format!("pn-whole-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project { next_id: FIRST, uuid: "here".into(), ..Default::default() };
    let d = R.from_frame(2000);
    let info = MediaInfo {
        duration: d,
        video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 2000, par: 1.0, ..Default::default() }],
        audio: vec![AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() }],
        ..Default::default()
    };
    let media = p.add_media(MediaItem { name: "m.mov".into(), path: "/m/m.mov".into(), info, offline: true, ..Default::default() });
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    let mut k = Kit { app, clips: vec![], other: 0, dir };
    let tl = |k: &Kit, n: &str| pn_commands::id_of(&k.call("timeline", json!({"op": "create", "name": n, "rate": "25", "size": [1920, 1080]}))["timeline"]).unwrap();
    k.other = tl(&k, "Other");
    tl(&k, "Main");
    let place = |k: &Kit, from: i64| k.call("place", json!({"source": {"media": format!("media:{media}"), "in": format!("{from}f"), "duration": "100f"}, "mode": "append"}));
    let (a, b) = (place(&k, 200), place(&k, 800));
    let id = |v: &Value| pn_commands::id_of(v).unwrap();
    let title = id(&k.call("title", json!({"op": "add", "text": "Name", "at": "10f", "dur": "60f", "track": "V2"}))["clip"]);
    let (av, aa, bv, ba) = (id(&a["video"][0]), id(&a["audio"][0]), id(&b["video"][0]), id(&b["audio"][0]));
    k.clips = vec![av, aa, bv, ba, title];
    let c = |i: Id| format!("clip:{i}");
    let key = |k: &Kit, target: String, param: &str, at: &str, v: Value, ease: &str| k.call("keyframe", json!({"op": "add", "target": target, "param": param, "at": at, "value": v, "interp": ease}));
    // the picture
    k.call("param_set", json!({"target": c(av), "values": {"zoom": [1.2, 1.2], "rotation": 7, "position": [30, -20], "blend": "screen"}}));
    for (at, v, e) in [("10f", 20, "bezier"), ("50f", 80, "linear"), ("90f", 60, "hold")] {
        key(&k, c(av), "opacity", at, json!(v), e);
    }
    key(&k, c(av), "position", "20f", json!([0, 0]), "bezier");
    key(&k, c(av), "position", "60f", json!([100, 40]), "bezier");
    k.call("crop", json!({"op": "set", "clips": [c(av)], "left": "10%", "soft": 12}));
    // effects
    for t in ["gaussian_blur", "sharpen", "vignette"] {
        k.call("fx", json!({"op": "add", "clips": [c(av)], "type": t}));
    }
    let fx: Vec<(Id, String)> = k.p().active().unwrap().clip(av).unwrap().fx.iter().map(|x| (x.id, x.kind.clone())).collect();
    for (i, t) in &fx {
        let (id, half, more) = number(schemas::video_fx(t).unwrap());
        key(&k, format!("fx:{i}"), id, "15f", json!(half), "linear");
        key(&k, format!("fx:{i}"), id, "70f", json!(more), "linear");
    }
    k.call("fx", json!({"op": "disable", "fx": format!("fx:{}", fx[1].0)}));
    // the grade
    k.call("grade", json!({"op": "cdl_set", "clips": [c(av)], "slope": [1.1, 1.0, 0.9], "offset": [0.01, 0.0, 0.0], "power": [1.0, 1.1, 1.0], "sat": 0.9}));
    k.call("grade", json!({"op": "set_curve", "clips": [c(av)], "curve": "y", "points": [[0, 0], [0.5, 0.6], [1, 1]]}));
    k.call("grade_node", json!({"op": "add", "clip": c(av)}));
    let g = k.p().active().unwrap().clip(av).unwrap().grade.clone().unwrap();
    let node = |i: usize| format!("node:{av}/{}", g.nodes[i].id);
    k.call("grade_node", json!({"op": "window_add", "clip": c(av), "node": node(1), "shape": "circle"}));
    k.call("param_set", json!({"target": node(1), "values": {"exposure": 0.5}}));
    key(&k, node(1), "gain", "30f", json!([1.2, 1.0, 1.0, 1.0]), "linear");
    key(&k, node(1), "gain", "80f", json!([1.0, 1.0, 1.1, 1.0]), "linear");
    k.call("grade_version", json!({"op": "add", "clips": [c(av)], "name": "Warm"}));
    k.call("param_set", json!({"target": node(0), "values": {"contrast": 1.2}}));
    // the sound
    k.call("param_set", json!({"target": c(aa), "values": {"volume": -6, "pan": 20}}));
    key(&k, c(aa), "volume", "10f", json!(-12), "linear");
    key(&k, c(aa), "volume", "40f", json!(-3), "linear");
    let eq = schemas::AUDIO_FX[0].id;
    k.call("fx", json!({"op": "add", "clips": [c(aa)], "type": eq}));
    let i = k.p().active().unwrap().clip(aa).unwrap().afx[0].id;
    let (id, half, _) = number(schemas::audio_fx(eq).unwrap());
    k.call("param_set", json!({"target": format!("fx:{i}"), "values": {id: half}}));
    // the rest of it
    k.call("fade", json!({"op": "set", "clips": [c(av), c(aa)], "in": "5f", "out": "7f", "linked": false}));
    k.call("transition", json!({"op": "set", "clips": [c(bv)], "edge": "head", "type": "cross_dissolve", "dur": "10f"}));
    k.call("edit", json!({"op": "label", "clips": [c(av)], "value": "pink"}));
    k.call("flag", json!({"op": "add", "clips": [c(av), c(bv)], "colors": ["blue", "lime"]}));
    k.call("speed", json!({"op": "set", "clips": [c(bv)], "percent": 150, "preserve_pitch": false, "ripple": false}));
    k.call("param_set", json!({"target": format!("title:{title}"), "values": {"size": 80, "color": "#ff8800"}}));
    key(&k, c(title), "opacity", "12f", json!(0), "linear");
    key(&k, c(title), "opacity", "30f", json!(100), "linear");
    k
}
/// It is as rich as it is meant to be: a test of nothing is none.
fn rich(k: &Kit) {
    let p = k.p();
    let q = p.active().unwrap();
    let [av, aa, bv, _, title] = k.clips[..] else { panic!() };
    let (a, s, b, t) = (q.clip(av).unwrap(), q.clip(aa).unwrap(), q.clip(bv).unwrap(), q.clip(title).unwrap());
    let g = a.grade.as_ref().unwrap();
    assert!(a.fx.len() == 3 && a.fx.iter().all(|x| x.params.any_animated()) && a.video.any_animated() && !a.fx[1].enabled);
    assert!(g.nodes.len() == 2 && g.nodes.iter().any(|n| !n.windows.is_empty()) && g.nodes.iter().any(|n| n.curves != Curves::default()) && g.nodes.iter().any(|n| n.params.any_animated()));
    assert!(s.audio.any_animated() && s.afx.len() == 1 && s.link == a.link && s.link != 0 && a.fade_in == f(5) && s.fade_out == f(7));
    assert!(b.speed == 1.5 && !b.preserve_pitch && a.label == LabelColor::Pink && a.flags.len() == 2 && t.video.any_animated());
    assert!(serde_json::to_string(&**b).unwrap().contains("cross_dissolve"));
}
#[test]
fn a_copy_has_all_that_its_original_has() {
    let k = kit("copy");
    rich(&k);
    let c: Vec<String> = k.clips.iter().map(|i| format!("clip:{i}")).collect();
    let want = k.told(&k.clips, Time::ZERO);
    let ids = |o: &Value| o["clips"].as_array().unwrap().iter().map(|i| pn_commands::id_of(i).unwrap()).collect::<Vec<Id>>();
    // pasted, by overwriting and by insertion, here and on another timeline
    k.call("edit", json!({"op": "copy", "clips": c, "linked": false}));
    for (timeline, mode, at) in [(0, "overwrite", 400), (0, "insert", 600), (k.other, "overwrite", 0), (k.other, "insert", 30)] {
        let bytes = project_bytes(&k.p(), None).unwrap();
        let mut a = json!({"op": "paste", "at": format!("{at}f"), "mode": mode});
        if timeline != 0 {
            a["timeline"] = json!(format!("timeline:{timeline}"))
        }
        let o = k.call("edit", a);
        let new = ids(&o);
        assert!(new.len() == 5 && new.iter().all(|i| !k.clips.contains(i)), "{o}");
        same(k.told(&new, f(at)), &want, &format!("{mode} at {at}"));
        same(k.told(&k.clips, Time::ZERO), &want, "the originals");
        let p = k.p();
        let media = |i: Id| p.sequences.values().find_map(|s| s.clip(i)).unwrap().media;
        assert!(new.iter().zip(&k.clips).all(|(x, _)| media(*x) == 0 || media(*x) == media(k.clips[0])));
        k.app.engine.doc.undo();
        assert!(project_bytes(&k.p(), None).unwrap() == bytes, "undo");
        k.app.engine.doc.redo();
    }
    // duplicated, in time and on other tracks
    for (dt, dtrack) in [(1000, 0), (1200, 1)] {
        let o = k.call("edit", json!({"op": "duplicate", "clips": c, "dt": format!("{dt}f"), "dtrack": dtrack, "linked": false}));
        let new = ids(&o);
        let mut moved = want.clone();
        moved.iter_mut().for_each(|x| x[1] = json!(x[1].as_i64().unwrap() + dtrack));
        same(k.told(&new, f(dt)), &moved, &format!("duplicate {dt} {dtrack}"));
        same(k.told(&k.clips, Time::ZERO), &want, "the originals");
    }
    // into another project, whose ids are others: what it needs comes along
    k.call("project", json!({"op": "new", "name": "there", "discard": true}));
    k.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
    let o = k.call("edit", json!({"op": "paste", "at": "50f"}));
    let new = ids(&o);
    let p = k.p();
    // (ids of that project are small numbers)
    assert_eq!(p.media.len(), 1);
    let there = |i: usize| Clip::clone(p.active().unwrap().clip(new[i]).unwrap());
    let all: Vec<Clip> = (0..5).map(there).collect();
    let a = all.iter().find(|c| c.label == LabelColor::Pink).unwrap();
    assert!(a.fx.len() == 3 && a.fx.iter().all(|x| x.params.any_animated()) && a.grade.as_ref().is_some_and(|g| g.nodes.len() == 2 && g.nodes.iter().any(|n| n.params.any_animated() && !n.windows.is_empty())));
    assert!(all.iter().any(|c| c.afx.len() == 1 && c.audio.any_animated()) && all.iter().any(|c| c.kind == ClipKind::Title && c.gen_params.text("text") == "Name" && c.video.any_animated()));
    assert!(pn_model::validate::validate(&p).is_empty(), "{:?}", pn_model::validate::validate(&p));
}
/// Lifted and extracted ranges are on the clipboard: pasted at the same place everything is as it was. A rehearsal and a refusal leave it alone.
#[test]
fn what_is_taken_out_is_on_the_clipboard() {
    let k = kit("lift");
    let shows = |k: &Kit| {
        let p = k.p();
        let q = p.active().unwrap();
        let n = R.to_frame_round(q.duration());
        q.tracks().map(|t| (0..n).map(|i| t.clips.iter().find(|c| c.start <= f(i) && f(i) < c.end()).map(|c| (c.media, c.kind, if c.kind == ClipKind::Media { c.source_time(f(i)) } else { c.local_time(f(i)) }, c.fx.len(), c.label))).collect::<Vec<_>>()).collect::<Vec<_>>()
    };
    let before = shows(&k);
    k.app.set_clipboard(Value::Null);
    k.call("edit", json!({"op": "lift", "from": "30f", "to": "130f", "dry_run": true}));
    assert!(k.app.clipboard().is_null(), "a rehearsal takes nothing");
    let e = k.app.call(&Ctx::none(), "edit", json!({"op": "lift", "from": "30f", "to": "20f"}));
    assert!(e.is_err() && k.app.clipboard().is_null(), "a refusal takes nothing");
    for (op, mode) in [("lift", "overwrite"), ("extract", "insert")] {
        k.call("edit", json!({"op": op, "from": "30f", "to": "130f"}));
        assert!(shows(&k) != before);
        assert_eq!(k.app.clipboard()["pounce"], "clips", "{op}: {}", k.app.clipboard());
        k.call("edit", json!({"op": "paste", "at": "30f", "mode": mode}));
        let after = shows(&k);
        let differs = before.iter().zip(&after).enumerate().find_map(|(t, (x, y))| x.iter().zip(y).position(|(a, b)| a != b).map(|i| format!("track {t} frame {i}: {:?}, not {:?}", y[i], x[i])));
        assert!(differs.is_none() && after.iter().map(Vec::len).eq(before.iter().map(Vec::len)), "{op}: {differs:?}");
        k.app.engine.doc.undo();
        k.app.engine.doc.undo();
        k.app.set_clipboard(Value::Null);
    }
    // an empty stretch leaves what is on the clipboard
    k.call("edit", json!({"op": "copy", "clips": [format!("clip:{}", k.clips[4])]}));
    let held = k.app.clipboard();
    k.call("edit", json!({"op": "insert_gap", "at": "200f", "dur": "50f"}));
    let _ = k.app.call(&Ctx::none(), "edit", json!({"op": "lift", "from": "210f", "to": "220f"}));
    assert_eq!(k.app.clipboard(), held);
}
