//! key-curves: every command that changes keyframes leaves the axes of a vector their own. A timeline whose every vector moves (of the picture, its grade, its window, its
//! effect and the place of that, a title, a generator, the style of subtitles, an effect of a track, the sizing of the timeline) is made four times:
//!
//! * one list of keyframes for every vector, and the same separated: after any command both are the same at 200 times, to the bit of what is drawn;
//! * every axis with times and ways of its own, and one list that does the same (close keyframes): after any command that changes no way, the same, closely.
//!
//! Where they cannot be the same the table says why. After it, undo gives back the project that was.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Copy, Clone, PartialEq, Debug)]
enum How {
    Whole,
    Apart,
    Own,
    Close,
}
fn secs(t: f64) -> Time {
    Time::from_secs(t)
}
/// Every vector of a table gets keyframes, from `o` on.
fn animate(p: &mut ParamSet, s: &ParamSchema, o: Time, how: How) {
    for (n, d) in s.defs.iter().enumerate().filter(|(_, d)| d.ty.comps() > 1 && d.id != "unused") {
        let (lo, hi) = (d.smin.max(d.min), d.smax.min(d.max));
        let v = |j: usize| -> [f32; 4] { std::array::from_fn(|c| if c < d.ty.comps() { lo + (hi - lo) * (0.3 + 0.1 * ((n * 7 + j * (3 + c * 2) + c) % 5) as f32) } else { 0.0 }) };
        let h = |x: f32| -> [f32; 4] { std::array::from_fn(|c| if c < d.ty.comps() { (hi - lo) * x * if c % 2 == 0 { 1.0 } else { -0.5 } } else { 0.0 }) };
        let k = |t: f64, j: usize, i: Interp| Keyframe { interp: i, ..Keyframe::vec(o + secs(t), v(j)) };
        let keys = vec![
            Keyframe { ease: [0.9, 0.0, 0.1, 1.0], ..k(0.2, 0, Interp::Bezier) },
            Keyframe { ease: [0.3, 0.0, 0.6, 1.0], h: [h(0.04), h(-0.05)], ..k(0.92, 1, Interp::Spline) },
            k(1.72, 2, Interp::Hold),
            k(2.2, 3, Interp::Linear),
            k(2.84, 4, Interp::Linear),
        ];
        p.set_keys(s, d.id, keys).unwrap();
        if how == How::Whole {
            continue;
        }
        p.separate(s, d.id).unwrap();
        if how == How::Apart {
            continue;
        }
        p.change_keys(s, d.id, |c, l| {
            let mut l = l.to_vec();
            match c.unwrap() {
                1 => {
                    l.iter_mut().for_each(|k| k.t += secs(0.12));
                    (l[0].interp, l[0].ease, l[2].interp) = (Interp::Linear, EASE_DEFAULT, Interp::Linear)
                }
                2 => {
                    l.remove(3);
                    l[0].ease = [0.1, 0.0, 0.2, 1.0]
                }
                3 => l.truncate(2),
                _ => {}
            }
            Ok(l)
        })
        .unwrap();
        if how == How::Close {
            p.unite_close(s, d.id).unwrap();
        }
    }
}
struct Film {
    k: Kit,
    _home: Home,
    /// The recording that moves, one that does not, a generator that moves, a title that moves.
    a: Id,
    b: Id,
    t: Id,
    n: Id,
    w: Id,
    f: Id,
    media: Value,
    #[allow(dead_code)]
    g: Id,
    /// A node of the other recording.
    m: Id,
    s: Id,
}
fn film(how: How, name: &str) -> Option<Film> {
    let (_home, k) = (Home::new(), empty(&format!("axes-kept-{name}-{how:?}")));
    let m = k.ok("media_import", json!({"paths": [movie()?]}))["imported"][0]["id"].clone();
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    let place = |x: Value| -> Id { pn_commands::id_of(&k.ok("place", json!({"source": x, "mode": "append"}))["video"][0]).unwrap() };
    let a = place(json!({"media": m, "in": "20f", "duration": "80f", "audio": false}));
    let b = place(json!({"media": m, "in": "120f", "duration": "80f", "audio": false}));
    let g = place(json!({"kind": "generator", "generator": "gradient", "duration": "80f"}));
    let t = place(json!({"kind": "title", "text": "Axes", "duration": "80f"}));
    let clip = |c: Id| format!("clip:{c}");
    let n = k.ok("grade_node", json!({"op": "add", "clip": clip(a)}))["node"].as_u64().unwrap();
    let mm = k.ok("grade_node", json!({"op": "add", "clip": clip(b)}))["node"].as_u64().unwrap();
    let w = pn_commands::id_of(&k.ok("grade_node", json!({"op": "window_add", "node": format!("node:{a}/{n}"), "shape": "linear"}))["window"]).unwrap();
    k.ok("fx", json!({"op": "add", "target": clip(a), "type": "vignette"}));
    k.ok("fx", json!({"op": "add", "target": "track:V1", "type": "vignette"}));
    k.ok("subtitle", json!({"op": "add", "text": "one", "at": 0, "dur": 2}));
    let f = k.p().active().unwrap().clip(a).unwrap().fx[0].id;
    let s = k.p().active().unwrap().id;
    k.app.engine.doc.edit("They move", "", |p| {
        let s = p.seq_mut(s)?;
        for t in s.video.iter_mut().chain(&mut s.subs) {
            let t = Arc::make_mut(t);
            t.fx.iter_mut().for_each(|e| animate(&mut e.params, schemas::video_fx(&e.kind).unwrap(), Time::ZERO, how));
            if t.kind == TrackKind::Subtitle {
                animate(&mut t.style, schemas::title(), Time::ZERO, how);
                continue;
            }
            for c in t.clips.iter_mut().filter(|c| c.id != b) {
                let c = Arc::make_mut(c);
                animate(&mut c.video, schemas::clip_video(), Time::ZERO, how);
                match c.kind {
                    ClipKind::Title => animate(&mut c.gen_params, schemas::title(), Time::ZERO, how),
                    ClipKind::Generator => animate(&mut c.gen_params, schemas::generator(&c.generator).unwrap(), Time::ZERO, how),
                    _ => {}
                }
                for e in &mut c.fx {
                    animate(&mut e.params, schemas::video_fx(&e.kind).unwrap(), Time::ZERO, how);
                    animate(&mut e.mask_params, schemas::window(), Time::ZERO, how);
                }
                if let Some(g) = &mut c.grade {
                    for n in &mut Arc::make_mut(g).nodes {
                        animate(&mut n.params, schemas::node(), Time::ZERO, how);
                        n.windows.iter_mut().for_each(|w| animate(&mut w.params, schemas::window(), Time::ZERO, how));
                    }
                }
            }
        }
        animate(&mut s.sizing, schemas::output_sizing(), Time::ZERO, how);
        Ok(())
    }).unwrap();
    Some(Film { k, _home, a, b, g, t, n, w, f, m: mm, s, media: m })
}
type Seen = BTreeMap<String, (Vec<[f32; 4]>, bool)>;
/// What every parameter of every object is at 200 times, by the place of the object; and whether axes have keyframes of their own.
fn seen(p: &Project) -> Seen {
    let mut out = Seen::new();
    let mut add = |at: &str, s: Option<&'static ParamSchema>, set: &ParamSet, (a, b): (Time, Time)| {
        let Some(s) = s else { return };
        for (i, d) in s.defs.iter().enumerate().filter(|(_, d)| d.ty != ParamType::Str && set.find(d.id).is_some()) {
            let v = (0..200).map(|j| set.get(s, i, a + Time(mul_div_floor((b - a).0, j, 199)))).collect();
            out.insert(format!("{at} {}", d.id), (v, set.split(d.id)));
        }
    };
    for (n, s) in p.sequences.values().enumerate() {
        let all = (Time::ZERO, s.duration().max(secs(4.0)));
        add(&format!("T{n} sizing"), Some(schemas::output_sizing()), &s.sizing, all);
        for e in s.picture_fx() {
            add(&format!("T{n} fx"), schemas::video_fx(&e.kind), &e.params, all);
        }
        for t in s.tracks() {
            let tn = format!("T{n}.{}", s.track_label(t.id));
            add(&format!("{tn} style"), Some(schemas::title()), &t.style, all);
            for (m, c) in t.clips.iter().enumerate() {
                let (cn, o) = (format!("{tn}.{m}"), c.key_origin);
                let span = (o - secs(0.2), o + c.dur + secs(0.2));
                add(&format!("{cn} video"), Some(schemas::clip_video()), &c.video, span);
                add(&format!("{cn} audio"), Some(schemas::clip_audio()), &c.audio, span);
                let own = match c.kind {
                    ClipKind::Title => Some(schemas::title()),
                    ClipKind::Generator => schemas::generator(&c.generator),
                    _ => None,
                };
                add(&format!("{cn} own"), own, &c.gen_params, span);
                for (i, e) in c.fx.iter().enumerate() {
                    add(&format!("{cn} fx{i}"), schemas::video_fx(&e.kind), &e.params, span);
                    add(&format!("{cn} place{i}"), Some(schemas::window()), &e.mask_params, span);
                }
                for (v, g) in c.grade.iter().chain(&c.versions).enumerate() {
                    for (i, x) in g.nodes.iter().enumerate() {
                        add(&format!("{cn} node{v}.{i}"), Some(x.schema()), &x.params, span);
                        for (j, w) in x.windows.iter().enumerate() {
                            add(&format!("{cn} window{v}.{i}.{j}"), Some(schemas::window()), &w.params, span);
                        }
                    }
                }
            }
        }
    }
    out
}
/// Where two are further apart than that: what, by how much of the range of the parameter's values.
fn apart(a: &Seen, b: &Seen, tol: f32) -> Vec<String> {
    let mut out = vec![];
    for k in a.keys().chain(b.keys().filter(|k| !a.contains_key(*k))) {
        match (a.get(k), b.get(k)) {
            (Some(x), Some(y)) => {
                let most = x.0.iter().flatten().fold(1.0f32, |m, v| m.max(v.abs()));
                // (a moment at which one of them jumps may be at the other side of it)
                let off = x.0.iter().zip(&y.0).map(|(p, q)| (0..4).map(|c| (p[c] - q[c]).abs()).fold(0.0, f32::max) / most).enumerate().filter(|d| d.1 > tol).collect::<Vec<_>>();
                if let Some(worst) = off.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
                    let (p, q) = (x.0[worst.0], y.0[worst.0]);
                    out.push(format!("{k}: {} of 200 times, at {} {p:?} and {q:?}", off.len(), worst.0))
                }
            }
            (x, _) => out.push(format!("{k}: {}", if x.is_some() { "gone" } else { "new" })),
        }
    }
    out
}
/// Why a command may do another thing to axes than to the whole, or give them one list.
#[derive(Copy, Clone)]
enum May {
    /// The same, always.
    No,
    /// With ways of their own each axis is changed by its own keyframes: the same only where these are those of the whole.
    Ways(#[allow(dead_code)] &'static str),
    /// These parameters depend on others between their keyframes: the same only where the keyframes are.
    But(&'static [&'static str], #[allow(dead_code)] &'static str),
    /// One list is what the command makes, of these parameters.
    One(&'static [&'static str], #[allow(dead_code)] &'static str),
}
struct Case {
    what: &'static str,
    may: May,
    run: fn(&Film) -> Vec<(&'static str, Value)>,
}
fn case(what: &'static str, may: May, run: fn(&Film) -> Vec<(&'static str, Value)>) -> Case {
    Case { what, may, run }
}
fn clip(c: Id) -> String {
    format!("clip:{c}")
}
fn table() -> Vec<Case> {
    use May::*;
    const NEAR: &str = "what is done depends on the keyframes next to it, and every axis has its own";
    vec![
        // ---- keyframe
        case("keyframe add, whole, where it is", Ways("an eased stretch is cut as it is, a line is not bent"), |f| vec![("keyframe", json!({"op": "add", "target": clip(f.a), "param": "position", "at": "10f"}))]),
        case("keyframe add, whole, a value", Ways(NEAR), |f| vec![("keyframe", json!({"op": "add", "target": clip(f.a), "param": "position", "at": "30f", "value": [7, 9]}))]),
        case("keyframe add, shaped", Ways(NEAR), |f| vec![("keyframe", json!({"op": "add", "target": clip(f.a), "param": "position", "at": "10f", "value": [7, 9], "ease": [0.8, 0, 0.1, 1]}))]),
        case("keyframe add, of a node", Ways(NEAR), |f| vec![("keyframe", json!({"op": "add", "target": format!("node:{}/{}", f.a, f.n), "at": "50f"}))]),
        case("keyframe add, of a node, eased", Ways(NEAR), |f| vec![("keyframe", json!({"op": "add", "target": format!("node:{}/{}", f.a, f.n), "at": "51f", "interp": "bezier"}))]),
        case("keyframe remove", Ways(NEAR), |f| vec![("keyframe", json!({"op": "remove", "target": clip(f.a), "param": "position", "at": "23f"}))]),
        case("keyframe remove, of a node", Ways(NEAR), |f| vec![("keyframe", json!({"op": "remove", "target": format!("node:{}/{}", f.a, f.n), "at": "23f"}))]),
        case("keyframe clear", No, |f| vec![("keyframe", json!({"op": "clear", "target": clip(f.a), "param": "position", "at": "30f"}))]),
        case("keyframe clear, of a node", No, |f| vec![("keyframe", json!({"op": "clear", "target": format!("node:{}/{}", f.a, f.n), "at": "30f"}))]),
        case("keyframe move", Ways(NEAR), |f| vec![("keyframe", json!({"op": "move", "target": clip(f.a), "param": "position", "at": "23f", "to": "30f"}))]),
        case("keyframe ease", Ways(NEAR), |f| vec![("keyframe", json!({"op": "ease", "target": clip(f.a), "param": "position", "at": "5f", "ease": [0.1, 0.5, 0.9, 1.2]}))]),
        case("keyframe ease, a preset", Ways(NEAR), |f| vec![("keyframe", json!({"op": "ease", "target": clip(f.a), "param": "position", "at": "5f", "preset": "back_out"}))]),
        case("keyframe smooth", Ways(NEAR), |f| vec![("keyframe", json!({"op": "smooth", "target": clip(f.a), "param": "position"}))]),
        case("keyframe loop", Ways("every axis repeats its own"), |f| vec![("keyframe", json!({"op": "loop", "target": clip(f.a), "param": "position", "mode": "ping_pong"}))]),
        case("keyframe edit", Ways(NEAR), |f| vec![("keyframe", json!({"op": "edit", "edits": [{"target": clip(f.a), "param": "position", "at": "23f", "to": "27f", "v": [3, 4]}, {"target": clip(f.a), "param": "zoom", "at": "5f", "copy": true, "to": "9f"}, {"target": clip(f.a), "param": "anchor", "at": "43f", "remove": true}]}))]),
        case("keyframe edit, a new one", Ways(NEAR), |f| vec![("keyframe", json!({"op": "edit", "edits": [{"target": clip(f.a), "param": "position", "at": "30f", "add": true}]}))]),
        case("keyframe scale", Ways(NEAR), |f| vec![("keyframe", json!({"op": "scale", "factor": 1.5, "around": "start", "edits": [{"target": clip(f.a), "param": "position", "at": "43f"}, {"target": clip(f.a), "param": "position", "at": "55f"}]}))]),
        case("keyframe record", Ways("behind the move every axis goes on from its own keyframe"), |f| vec![("keyframe", json!({"op": "record", "target": clip(f.a), "param": "position", "points": (10..30).map(|i| json!([i as f64 / 25.0, [i as f64 * 3.0, (i * i) as f64 * 0.1]])).collect::<Vec<_>>()}))]),
        case("keyframe separate", No, |f| vec![("keyframe", json!({"op": "separate", "target": clip(f.a), "param": "position"}))]),
        // ---- values
        case("param_set at a time", Ways(NEAR), |f| vec![("param_set", json!({"target": clip(f.a), "at": "30f", "values": {"position": [11, -7], "zoom": [2, 2]}}))]),
        case("param_set add and mul", No, |f| vec![("param_set", json!({"target": clip(f.a), "values": {"position": {"add": [10, -5]}, "zoom": {"mul": 0.8}}}))]),
        case("param_set add, of a node and a window", No, |f| vec![("param_set", json!({"target": format!("node:{}/{}", f.a, f.n), "values": {"gain": {"add": 0.05}}})), ("param_set", json!({"target": format!("window:{}", f.w), "values": {"center": {"add": [0.02, 0.01]}}}))]),
        case("param_set, off and on", No, |f| vec![("param_set", json!({"target": clip(f.a), "values": {"position": {"enabled": false}}})), ("param_set", json!({"target": clip(f.a), "values": {"position": {"enabled": true}}}))]),
        case("param_set, a value", One(&["position"], "a value has no keyframes"), |f| vec![("param_set", json!({"target": clip(f.a), "values": {"position": [1, 2]}}))]),
        case("param_set, other keyframes", One(&["position"], "all keyframes are given"), |f| vec![("param_set", json!({"target": clip(f.a), "values": {"position": {"keys": [{"t": 0, "v": [1, 2]}, {"t": 1, "v": [5, 6]}]}}}))]),
        // ---- editing
        case("edit split", No, |f| vec![("edit", json!({"op": "split", "clips": [clip(f.a), clip(f.a)], "at": "33f"}))]),
        case("edit split and join", No, |f| vec![("edit", json!({"op": "split", "at": "33f"})), ("edit", json!({"op": "join", "clips": [clip(f.a)]}))]),
        case("edit delete, with what follows", No, |f| vec![("edit", json!({"op": "ripple_delete", "from": "20f", "to": "40f"}))]),
        case("edit move", No, |f| vec![("edit", json!({"op": "move", "clips": [clip(f.t)], "dt": 2}))]),
        case("edit duplicate", No, |f| vec![("edit", json!({"op": "duplicate", "clips": [clip(f.a)], "dt": 20}))]),
        case("edit copy and paste", No, |f| vec![("edit", json!({"op": "copy", "clips": [clip(f.a), clip(f.t)]})), ("edit", json!({"op": "paste", "at": "400f"}))]),
        case("edit freeze", No, |f| vec![("edit", json!({"op": "freeze", "clips": [clip(f.a)], "at": "30f", "dur": "20f"}))]),
        case("edit paste_attributes, with keyframes", No, |f| vec![("edit", json!({"op": "copy", "clips": [clip(f.a)]})), ("edit", json!({"op": "paste_attributes", "clips": [clip(f.b)], "keyframes": "with"}))]),
        case("edit paste_attributes, only keyframes", No, |f| vec![("edit", json!({"op": "copy", "clips": [clip(f.a)]})), ("edit", json!({"op": "paste_attributes", "clips": [clip(f.b)], "keyframes": "only"}))]),
        case("edit paste_attributes, without keyframes", No, |f| vec![("edit", json!({"op": "copy", "clips": [clip(f.a)]})), ("edit", json!({"op": "paste_attributes", "clips": [clip(f.b)], "keyframes": "without"}))]),
        case("edit remove_attributes, only keyframes", No, |f| vec![("edit", json!({"op": "remove_attributes", "clips": [clip(f.a)], "what": ["video", "grade", "effects"], "keyframes": "only"}))]),
        case("trim ripple, head", No, |f| vec![("trim", json!({"op": "ripple", "clip": clip(f.a), "edge": "head", "delta": "20f"}))]),
        case("trim ripple, tail", No, |f| vec![("trim", json!({"op": "ripple", "clip": clip(f.a), "edge": "tail", "delta": "-20f"}))]),
        case("trim roll", No, |f| vec![("trim", json!({"op": "roll", "clip": clip(f.a), "edge": "tail", "delta": "-12f"}))]),
        case("trim slip", No, |f| vec![("trim", json!({"op": "slip", "clip": clip(f.a), "delta": "10f"}))]),
        case("trim slide", No, |f| vec![("trim", json!({"op": "slide", "clip": clip(f.b), "delta": "10f"}))]),
        case("speed set", No, |f| vec![("speed", json!({"op": "set", "clips": [clip(f.a)], "percent": 200}))]),
        case("speed set, slow", No, |f| vec![("speed", json!({"op": "set", "clips": [clip(f.a)], "percent": 40}))]),
        case("speed backwards", No, |f| vec![("speed", json!({"op": "set", "clips": [clip(f.a)], "percent": -100}))]),
        case("speed backwards, of a title", No, |f| vec![("trim", json!({"op": "resize", "clip": clip(f.t), "edge": "tail", "delta": "-10f"}))]),
        case("speed ramp", No, |f| vec![("speed", json!({"op": "ramp", "clip": clip(f.a), "preset": "hero"}))]),
        case("speed freeze", No, |f| vec![("speed", json!({"op": "freeze", "clip": clip(f.a), "at": "30f"}))]),
        case("compound create", No, |f| vec![("compound", json!({"op": "create", "clips": [clip(f.a), clip(f.b)], "name": "C", "force": true}))]),
        case("compound create and decompose", No, |f| vec![("compound", json!({"op": "create", "clips": [clip(f.a), clip(f.b)], "name": "C", "force": true})), ("compound", json!({"op": "decompose", "clip": "$0.clip"}))]),
        case("track duplicate", No, |_| vec![("track", json!({"op": "duplicate", "track": "V1"}))]),
        case("timeline duplicate", No, |f| vec![("timeline", json!({"op": "duplicate", "timeline": format!("timeline:{}", f.s), "name": "Copy"}))]),
        // ---- another size of the frame
        case("project_settings, twice the size", No, |_| vec![("project_settings", json!({"op": "set", "values": {"timeline_size": [1280, 720]}}))]),
        case("project_settings, upright", But(&["center"], "what lies on a picture that moves is where that is at the keyframes alone (and that is said)"), |_| vec![("project_settings", json!({"op": "set", "values": {"timeline_size": [360, 640]}}))]),
        case("variant create, upright", But(&["center"], "what lies on a picture that moves is where that is at the keyframes alone"), |_| vec![("fx", json!({"op": "clear", "target": "track:V1"})), ("variant", json!({"op": "create", "shape": "9:16"}))]),
        case("variant create, square", But(&["center"], "what lies on a picture that moves is where that is at the keyframes alone"), |_| vec![("fx", json!({"op": "clear", "target": "track:V1"})), ("variant", json!({"op": "create", "shape": "1:1"}))]),
        // ---- presets, copies of grades and effects
        case("library save and apply, a section", No, |f| vec![("trim", json!({"op": "ripple", "clip": clip(f.a), "edge": "head", "delta": "15f"})), ("library", json!({"op": "save", "from": clip(f.a), "kind": "section", "section": "transform", "name": "s"})), ("library", json!({"op": "apply", "keys": ["$1.key"], "clips": [clip(f.b)]}))]),
        case("library save and apply, effects", No, |f| vec![("trim", json!({"op": "ripple", "clip": clip(f.a), "edge": "head", "delta": "15f"})), ("library", json!({"op": "save", "from": clip(f.a), "kind": "fx", "name": "e"})), ("fx", json!({"op": "add", "target": clip(f.b), "type": "$1.key"}))]),
        case("library save and apply, of the same clip", No, |f| vec![("library", json!({"op": "save", "from": clip(f.a), "kind": "section", "section": "crop", "name": "c"})), ("library", json!({"op": "apply", "keys": ["$0.key"], "clips": [clip(f.b)]}))]),
        case("fx copy", No, |f| vec![("fx", json!({"op": "copy", "fx": format!("fx:{}", f.f), "clips": [clip(f.b)]}))]),
        case("grade copy and apply", No, |f| vec![("grade", json!({"op": "copy", "clip": clip(f.a)})), ("grade", json!({"op": "apply", "clips": [clip(f.b)]}))]),
        case("grade_node copy and paste", No, |f| vec![("grade_node", json!({"op": "copy", "node": format!("node:{}/{}", f.a, f.n)})), ("grade_node", json!({"op": "paste", "node": format!("node:{}/{}", f.b, f.m)}))]),
        case("grade_node copy_to", No, |f| vec![("grade_node", json!({"op": "copy_to", "from": format!("node:{}/{}", f.a, f.n), "targets": [format!("node:{}/{}", f.b, f.m)]}))]),
        case("grade_node copy_to, without keyframes", No, |f| vec![("grade_node", json!({"op": "copy_to", "from": format!("node:{}/{}", f.a, f.n), "targets": [format!("node:{}/{}", f.b, f.m)], "keyframes": "without"}))]),
        case("grade_node copy_to, only keyframes", No, |f| vec![("grade_node", json!({"op": "copy_to", "from": format!("node:{}/{}", f.a, f.n), "targets": [format!("node:{}/{}", f.b, f.m)], "keyframes": "only"}))]),
        case("grade_node duplicate", No, |f| vec![("grade_node", json!({"op": "duplicate", "node": format!("node:{}/{}", f.a, f.n)}))]),
        case("grade_node window_duplicate", No, |f| vec![("grade_node", json!({"op": "window_duplicate", "window": format!("window:{}", f.w)}))]),
        case("grade_node window_convert", One(&["softness", "center", "size"], "an outline of points has the mean of the four, and stands still"), |f| vec![("grade_node", json!({"op": "window_convert", "window": format!("window:{}", f.w), "at": "30f"}))]),
        case("grade_version add", No, |f| vec![("grade_version", json!({"op": "add", "clips": [clip(f.a)], "name": "two"}))]),
        case("grade_group add", No, |f| vec![("grade_group", json!({"op": "add", "clips": [clip(f.a), clip(f.b)], "name": "g"}))]),
        // ---- moves that are made
        case("pan_zoom set", Ways("the way of the first keyframe of each axis is kept"), |f| vec![("param_set", json!({"target": clip(f.a), "values": {"anchor": null, "rotation": 0, "pitch": 0, "yaw": 0}})), ("pan_zoom", json!({"op": "set", "clips": [clip(f.a)], "preset": "zoom_in"}))]),
        case("pan_zoom swap", Ways("the way of the first keyframe of each axis is kept"), |f| vec![("param_set", json!({"target": clip(f.a), "values": {"anchor": null, "rotation": 0, "pitch": 0, "yaw": 0}})), ("pan_zoom", json!({"op": "swap", "clips": [clip(f.a)]}))]),
        case("pan_zoom set, another way", One(&["position", "zoom"], "the move is new, its way is given"), |f| vec![("param_set", json!({"target": clip(f.a), "values": {"anchor": null}})), ("pan_zoom", json!({"op": "set", "clips": [clip(f.a)], "preset": "zoom_in", "ease": "ease_in"}))]),
        case("pan_zoom clear", No, |f| vec![("param_set", json!({"target": clip(f.a), "values": {"anchor": null}})), ("pan_zoom", json!({"op": "clear", "clips": [clip(f.a)]}))]),
        case("fx collage with a move", One(&["position", "zoom", "opacity", "crop"], "its place and its move are new"), |f| vec![("fx", json!({"op": "collage", "clips": [clip(f.a), clip(f.b)], "values": {"layout": "2x2", "anim": "slide"}}))]),
        case("link", No, |f| vec![("link", json!({"op": "set", "target": format!("clip:{}.anchor", f.a), "expression": format!("@clip:{}.position", f.a)})), ("link", json!({"op": "remove", "target": format!("clip:{}.anchor", f.a)}))]),
        case("keyframe join", But(&["position"], "one list, straight where the axes did not go alike"), |f| vec![("keyframe", json!({"op": "separate", "target": clip(f.a), "param": "position"})), ("keyframe", json!({"op": "join", "target": clip(f.a), "param": "position"}))]),
        case("crop set at a time", Ways(NEAR), |f| vec![("crop", json!({"op": "set", "clips": [clip(f.a)], "left": "1px", "right": "2px", "top": "3px", "bottom": "4px", "at": "30f"}))]),
        case("crop aspect at a time", Ways(NEAR), |f| vec![("crop", json!({"op": "aspect", "clips": [clip(f.a)], "ratio": "2.39:1", "at": "30f"}))]),
        case("nudge clips", No, |f| vec![("nudge", json!({"op": "clips", "clips": [clip(f.t)], "by": "3f"}))]),
        case("nudge cuts", No, |f| vec![("nudge", json!({"op": "cuts", "cuts": [format!("clip:{}.tail", f.a)], "by": "-3f", "how": "ripple"}))]),
        case("duration set", No, |f| vec![("duration", json!({"op": "set", "clips": [clip(f.a)], "length": "1.5s"}))]),
        case("duration set, at another speed", No, |f| vec![("duration", json!({"op": "set", "clips": [clip(f.a)], "length": "1.5s", "keep": "source"}))]),
        case("speed curve", No, |f| vec![("speed", json!({"op": "curve", "clip": clip(f.a), "keys": [{"t": 0, "percent": 100}, {"t": 2, "percent": 150}]}))]),
        case("replace clip", No, |f| vec![("replace", json!({"op": "clip", "clip": clip(f.a), "source": {"media": f.media, "in": "100f", "out": "180f"}}))]),
        case("take add", No, |f| vec![("take", json!({"op": "add", "clip": clip(f.a), "media": [f.media], "in": "4"}))]),
        case("still grab and apply", No, |f| vec![("still", json!({"op": "grab", "clip": clip(f.a), "at": "20f"})), ("still", json!({"op": "apply", "id": "$0.id", "clips": [clip(f.b)]}))]),
        case("subtitle convert", No, |_| vec![("subtitle", json!({"op": "convert", "into": "titles", "track": "S1"}))]),
        case("title template_save and template_apply", No, |f| vec![("title", json!({"op": "template_save", "clip": clip(f.t), "name": "t", "overwrite": true})), ("title", json!({"op": "template_apply", "name": "t", "at": "400f"}))]),
        case("sizing save and apply", No, |f| vec![("sizing", json!({"op": "save", "target": format!("node:{}/{}", f.a, f.n), "name": "s", "overwrite": true})), ("sizing", json!({"op": "apply", "target": format!("node:{}/{}", f.b, f.m), "name": "s"}))]),
        case("fx reset", One(&["center", "color", "amount"], "it is as a new one"), |f| vec![("fx", json!({"op": "reset", "fx": format!("fx:{}", f.f)}))]),
        case("grade_version add and select", No, |f| vec![("grade_version", json!({"op": "add", "clips": [clip(f.a)], "name": "two"})), ("param_set", json!({"target": format!("node:{}/{}", f.a, f.n), "values": {"gain": {"add": 0.02}}}))]),
        case("grade ripple", No, |f| vec![("grade_node", json!({"op": "copy", "node": format!("node:{}/{}", f.a, f.n)})), ("grade_node", json!({"op": "paste", "node": format!("node:{}/{}", f.b, f.m)})), ("param_set", json!({"target": format!("node:{}/{}", f.a, f.n), "values": {"saturation": 70}})), ("grade", json!({"op": "ripple", "from": clip(f.a), "clips": [clip(f.b)], "mode": "offset"}))]),
        case("project save", No, |f| vec![("project", json!({"op": "save_as", "path": f.k.dir.join("saved.pounce")}))]),
        case("compound split", No, |f| vec![("edit", json!({"op": "move", "clips": [clip(f.t)], "to": "0f", "dtrack": 1})), ("edit", json!({"op": "split", "at": "20f"}))]),
        case("crop reset", One(&["crop"], "it is as a new one"), |f| vec![("param_set", json!({"target": clip(f.a), "values": {"crop": null}}))]),
        // ---- (the judge's) other timelines, other shapes, other rates
        case("edit copy and paste into a larger timeline", No, |f| vec![("edit", json!({"op": "copy", "clips": [clip(f.a), clip(f.t), clip(f.g)]})), ("timeline", json!({"op": "create", "name": "Big", "rate": "25", "size": [1280, 720]})), ("edit", json!({"op": "paste", "at": "0"}))]),
        case("edit copy and paste into an upright timeline", But(&["center"], "as of project_settings, upright"), |f| vec![("edit", json!({"op": "copy", "clips": [clip(f.a)]})), ("timeline", json!({"op": "create", "name": "Tall", "rate": "25", "size": [360, 640]})), ("edit", json!({"op": "paste", "at": "0"}))]),
        case("edit copy and paste at another rate", No, |f| vec![("edit", json!({"op": "copy", "clips": [clip(f.t), clip(f.g)]})), ("timeline", json!({"op": "create", "name": "Fast", "rate": "60000/1001", "size": [640, 360]})), ("edit", json!({"op": "paste", "at": "0"}))]),
        case("undo and redo of a trim and a split", No, |f| vec![("trim", json!({"op": "ripple", "clip": clip(f.a), "edge": "head", "delta": "9f"})), ("edit", json!({"op": "split", "clips": [clip(f.a)], "at": "33f"})), ("history", json!({"op": "undo"})), ("history", json!({"op": "redo"}))]),
    ]
}
/// The project without what differs from run to run.
fn text(p: &Project) -> String {
    serde_json::to_string(&p.sequences).unwrap() + &serde_json::to_string(&p.groups).unwrap()
}
fn done(f: &Film, c: &Case) -> Result<Seen> {
    let mut made: Vec<Value> = vec![];
    for (tool, a) in (c.run)(f) {
        let mut t = a.to_string();
        for (i, m) in made.iter().enumerate() {
            for key in ["key", "clip", "id"] {
                if let Some(x) = m[key].as_str().map(str::to_string).or(m[key].as_u64().map(|n| n.to_string())) {
                    t = t.replace(&format!("${i}.{key}"), &x)
                }
            }
        }
        made.push(f.k.run(tool, serde_json::from_str(&t)?).with_context(|| format!("{tool} {t}"))?)
    }
    Ok(seen(&f.k.p()))
}
fn all(hows: [How; 2], tol: f32, name: &str, check: impl Fn(&Case, &Seen, &Seen, &Seen) -> Vec<String>) {
    let (Some(x), Some(y)) = (film(hows[0], name), film(hows[1], name)) else { return };
    let start = [seen(&x.k.p()), seen(&y.k.p())];
    let off = apart(&start[0], &start[1], tol);
    assert!(off.is_empty(), "they are not the same to begin with: {off:#?}");
    assert!(start[1].values().filter(|v| v.1).count() + start[0].values().filter(|v| v.1).count() > 40);
    let mut bad = vec![];
    for c in table() {
        let mut got = vec![];
        for f in [&x, &y] {
            let (was, at) = (text(&f.k.p()), f.k.app.engine.doc.position().0);
            match done(f, &c) {
                Ok(s) => got.push(s),
                Err(e) => bad.push(format!("{}: {e:#}", c.what)),
            }
            while f.k.app.engine.doc.position().0 > at {
                assert!(f.k.app.engine.doc.undo(), "{}", c.what)
            }
            if text(&f.k.p()) != was {
                bad.push(format!("{}: undo does not give back what was", c.what))
            }
        }
        if let [p, q] = &got[..] {
            // (a command that fails on both is none that was tried)
            if *p == start[0] && *q == start[1] && !["keyframe separate", "param_set, off and on", "edit split and join", "edit move", "compound create and decompose", "speed freeze", "speed ramp", "grade_group add", "link", "replace clip", "take add", "project save", "nudge cuts", "keyframe join"].contains(&c.what) {
                bad.push(format!("{}: nothing happened", c.what))
            }
            bad.extend(check(&c, p, q, &start[1]).into_iter().map(|w| format!("{}: {w}", c.what)))
        }
    }
    for b in &bad {
        println!("{b}")
    }
    assert!(bad.is_empty(), "{} of them", bad.len());
}
/// Parameters that a command gives one list, or none.
fn one(c: &Case, k: &str) -> bool {
    matches!(c.may, May::One(l, _) | May::But(l, _) if l.iter().any(|x| k.ends_with(&format!(" {x}"))))
}
#[test]
fn the_same_keyframes_on_every_axis_are_those_of_the_whole() {
    all([How::Whole, How::Apart], 1e-4, "same", |c, p, q, _| {
        let mut out = apart(p, q, 1e-4);
        // and the axes have theirs still
        out.extend(q.iter().filter(|(k, v)| !v.1 && moves(&v.0) && !one(c, k) && vector(&v.0)).map(|(k, _)| format!("{k}: one list for all axes")));
        out
    });
}
#[test]
fn ways_of_their_own_are_kept() {
    all([How::Close, How::Own], 4e-3, "own", |c, p, q, _| {
        let mut out = match c.may {
            May::Ways(_) => vec![],
            May::But(l, _) => apart(p, q, 6e-3).into_iter().filter(|w| !l.iter().any(|x| w.contains(&format!(" {x}:")))).collect(),
            _ => apart(p, q, 6e-3),
        };
        out.extend(q.iter().filter(|(k, v)| !v.1 && moves(&v.0) && !one(c, k) && vector(&v.0)).map(|(k, _)| format!("{k}: one list for all axes")));
        // of what was not touched nothing changes, whatever is done to the rest
        if matches!(c.may, May::Ways(_)) {
            let touched = ["position", "zoom", "anchor"];
            let mine = |s: &Seen| s.iter().filter(|(k, _)| !k.starts_with("T0.V1.0") || k.contains(" fx0") || k.contains(" place0")).filter(|(k, _)| !touched.iter().any(|t| k.ends_with(t))).map(|(k, v)| (k.clone(), v.clone())).collect::<Seen>();
            out.extend(apart(&mine(p), &mine(q), 6e-3))
        }
        out
    });
}
fn moves(v: &[[f32; 4]]) -> bool {
    v.windows(2).any(|w| w[0] != w[1])
}
fn vector(v: &[[f32; 4]]) -> bool {
    v.iter().any(|v| v[1..].iter().any(|x| *x != 0.0))
}
fn place(k: &Kit, c: Id, frames: std::ops::Range<i64>) -> Vec<[f32; 4]> {
    let p = k.p();
    let q = p.active().unwrap();
    frames.map(|f| { let t = q.rate.from_frame(f); let c = q.tracks().flat_map(|t| &t.clips).find(|x| x.id == c || x.contains(t) && c == 0).unwrap(); c.video.value(schemas::clip_video(), "position", c.local_time(t)) }).collect()
}
/// Two parts of a clip that became different (an axis of one of them has another keyframe, the axes of one have their own) are one clip again, with what each does.
#[test]
fn parts_that_differ_in_an_axis_are_joined() {
    for (how, op) in [(How::Own, "keyframe"), (How::Apart, "keyframe"), (How::Whole, "separate")] {
        let Some(f) = film(how, "joined") else { return };
        // (what is a path, a text or a setting keeps parts apart: the place alone moves here)
        let (k, a) = (&f.k, f.a);
        k.ok("edit", json!({"op": "split", "clips": [clip(a)], "at": "33f"}));
        let right = k.p().active().unwrap().video[0].clips[1].id;
        if op == "separate" {
            k.ok("keyframe", json!({"op": "separate", "target": clip(right), "param": "position"}));
        }
        k.ok("keyframe", json!({"op": "edit", "edits": [{"target": clip(right), "param": "position_y", "at": "60f", "add": true, "v": 33}]}));
        let was = place(k, 0, 0..80);
        k.ok("edit", json!({"op": "join", "clips": [clip(a)]}));
        let now = place(k, 0, 0..80);
        let x = k.p().active().unwrap().video[0].clips[0].clone();
        assert!(x.id == a && x.dur == secs(3.2) && x.video.split("position"), "{how:?}");
        for (n, (p, q)) in was.iter().zip(&now).enumerate() {
            assert!((0..2).all(|c| (p[c] - q[c]).abs() < 0.02), "{how:?} frame {n}: {p:?} {q:?}");
        }
        assert!(was.iter().any(|p| p[1] == 33.0));
        // an axis that stands at another number on the other side is a setting: two parts, and it says so
        k.ok("edit", json!({"op": "split", "clips": [clip(a)], "at": "33f"}));
        let right = k.p().active().unwrap().video[0].clips[1].id;
        for (c, v) in [(a, 5.0), (right, 9.0)] {
            k.ok("param_set", json!({"target": clip(c), "values": {"anchor": {"axes": [{"keys": [{"t": 0, "v": 1}, {"t": 2, "v": 2}]}, v]}}}));
        }
        assert!(k.no("edit", json!({"op": "join", "clips": [clip(a)]})).contains("different settings"), "{how:?}");
    }
}
/// A move that was recorded: of an axis by its name, or of one of them alone, the other has nothing of it.
#[test]
fn a_move_is_recorded_on_an_axis() {
    let Some(f) = film(How::Own, "recorded") else { return };
    let (k, c) = (&f.k, clip(f.a));
    let lists = || k.p().active().unwrap().clip(f.a).unwrap().video.axes("position").unwrap().to_vec();
    let was = lists();
    let hand = |v: &dyn Fn(i64) -> Value| (10..30).map(|i| json!([i as f64 / 25.0, v(i)])).collect::<Vec<_>>();
    for (a, said) in [
        (json!({"op": "record", "target": c, "param": "position_x", "points": hand(&|i| json!(i * i))}), "by its name"),
        (json!({"op": "record", "target": c, "param": "position", "points": hand(&|i| json!([i * i, null]))}), "the other is not named"),
        (json!({"op": "record", "target": c, "param": "position", "points": hand(&|i| json!({"x": i * i}))}), "the one is named"),
    ] {
        k.ok("keyframe", a);
        let now = lists();
        assert_eq!(now[1], was[1], "{said}");
        let x = &now[0];
        assert!(x.iter().filter(|k| k.t >= secs(0.4) && k.t <= secs(1.16)).count() > 3 && x.iter().any(|k| k.v[0] == 841.0), "{said}: {x:?}");
        assert_eq!(x.iter().filter(|k| k.t > secs(1.2)).collect::<Vec<_>>(), was[0].iter().filter(|k| k.t > secs(1.2)).collect::<Vec<_>>(), "{said}");
        assert!(k.app.engine.doc.undo());
    }
    // of the whole both have it
    k.ok("keyframe", json!({"op": "record", "target": c, "param": "position", "points": hand(&|i| json!([i * i, -i]))}));
    assert!(lists()[1].iter().any(|k| k.v[0] == -29.0));
}
/// What keeps keyframes as a text: a preset of values has none of the axes (as it has none of the whole), and keyframes of axes are no keyframe at a time.
#[test]
fn axes_are_keyframes_where_keyframes_are_looked_for() {
    let Some(f) = film(How::Own, "texts") else { return };
    let k = &f.k;
    let key = k.ok("library", json!({"op": "save", "from": clip(f.t), "kind": "title", "name": "t"}))["key"].as_str().unwrap().to_string();
    let shelf = pn_engine::library::shelf();
    let o = shelf.own(&key).unwrap();
    assert!(o.values.values().all(|v| v.get("axes").is_none() && v.get("keys").is_none()), "{:?}", o.values);
    // a look of captions too
    let key = k.ok("library", json!({"op": "save", "from": "track:S1", "kind": "caption", "name": "c"}))["key"].as_str().unwrap().to_string();
    let shelf = pn_engine::library::shelf();
    assert!(shelf.own(&key).unwrap().values.values().all(|v| v.get("axes").is_none() && v.get("keys").is_none()));
    let e = k.no("param_set", json!({"target": clip(f.a), "at": "20f", "values": {"position": {"axes": [1, 2]}}}));
    assert!(e.contains("leave at out"), "{e}");
    // with keyframes set by themselves, a value of axes is that value: no key comes before it
    k.ok("keyframe", json!({"op": "auto", "on": true}));
    k.ok("param_set", json!({"target": clip(f.b), "at": "90f", "values": {"position": {"x": 3, "y": 4}}}));
    k.ok("keyframe", json!({"op": "auto", "on": false}));
    assert!(k.p().active().unwrap().clip(f.b).unwrap().video.animated("position"));
}

/// A parameter that is made by an expression is that, at every moment, whatever keyframes its axes had; and one that is read has the ways of its axes.
#[test]
fn a_link_reads_axes_and_takes_their_place() {
    let Some(f) = film(How::Own, "linked") else { return };
    let k = &f.k;
    k.ok("link", json!({"op": "set", "target": format!("clip:{}.anchor", f.a), "expression": format!("@clip:{}.position", f.a)}));
    let p = k.p();
    let q = p.active().unwrap();
    let c = q.clip(f.a).unwrap();
    let s = schemas::clip_video();
    let d = s.def("anchor").unwrap();
    for n in 0..80 {
        let t = q.rate.from_frame(n);
        let (x, said) = pn_model::links::resolved(&p, q, c, t).unwrap();
        assert!(said.is_empty(), "{said:?}");
        let (want, got) = (c.video.value(s, "position", c.local_time(t)), x.video.value(s, "anchor", c.local_time(t)));
        assert!((0..2).all(|i| (want[i].clamp(d.min, d.max) - got[i]).abs() < 0.01), "frame {n}: {got:?} for {want:?}");
    }
}
