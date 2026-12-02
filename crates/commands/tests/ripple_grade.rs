//! color-ripple: the last change of one grade done to others (the same values, as much more, as many times as much), and a node put behind them.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig(Arc<App>);
impl Rig {
    /// Clips 51 to 55, one second each; 54 is on a second track.
    fn new() -> Rig {
        let mut p = Project { next_id: 1000, ..Default::default() };
        let clip = |id: Id, at: i64| Arc::new(Clip { id, kind: ClipKind::Generator, generator: "solid".into(), start: Time::SECOND * at, dur: Time::SECOND, key_origin: Time::from_secs(id as f64 * 0.04), ..Default::default() });
        let one = Track { id: 5, clips: vec![clip(51, 0), clip(52, 1), clip(53, 2), clip(55, 3)], ..Default::default() };
        let two = Track { id: 6, clips: vec![clip(54, 0)], ..Default::default() };
        let id = p.add_sequence(Sequence { name: "T".into(), width: 320, height: 180, rate: FrameRate::new(25, 1), video: vec![Arc::new(one), Arc::new(two)], ..Default::default() });
        p.active_sequence = id;
        Rig(App::new(Engine::with(Document::new(p))))
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.0.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn err(&self, tool: &str, a: Value) -> String {
        let before = self.0.engine.doc.position();
        match self.0.call(&Ctx::none(), tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} should fail: {}", o.json),
            Err(e) => {
                assert_eq!(self.0.engine.doc.position(), before, "{tool} {a} was refused and did something");
                format!("{e:#}")
            }
        }
    }
    fn set(&self, clip: Id, values: Value) {
        self.ok("param_set", json!({"target": format!("node:{clip}/1"), "values": values}));
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.0.engine.doc.snapshot().active().unwrap().clip(id).unwrap().clone()
    }
    fn grade(&self, id: Id) -> Arc<Grade> {
        self.clip(id).grade.clone().unwrap()
    }
    fn vec(&self, clip: Id, node: usize, param: &str) -> [f32; 4] {
        let g = self.grade(clip);
        g.nodes[node].params.value(g.nodes[node].schema(), param, Time::ZERO)
    }
    fn f(&self, clip: Id, param: &str) -> f32 {
        self.vec(clip, 0, param)[0]
    }
    fn ripple(&self, mode: &str, clips: &[Id]) -> Value {
        self.ok("grade", json!({"op": "ripple", "from": "clip:51", "clips": clips.iter().map(|c| format!("clip:{c}")).collect::<Vec<_>>(), "mode": mode}))
    }
    fn undo(&self) {
        assert!(self.0.engine.doc.undo())
    }
}
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= 2e-6 * b.abs().max(1.0)
}
/// What every mode does to every number of a node: the value of the source, as much more, as many times as much; of what was not changed nothing.
#[test]
fn a_change_is_done_exactly() {
    let r = Rig::new();
    let s = schemas::node();
    let mut tested = 0;
    // (the number of a kept curve is none of its values)
    for d in s.defs.iter().filter(|d| d.ty.comps() > 0 && !d.ty.discrete() && d.id != pn_model::shapes::CURVES) {
        let n = d.ty.comps();
        let at = |share: f32, c: usize| {
            let (lo, hi) = (d.smin.max(d.min), d.smax.min(d.max));
            lo + (hi - lo) * (share + 0.031 * c as f32)
        };
        let v = |share: f32| -> [f32; 4] { std::array::from_fn(|c| if c < n { at(share, c) } else { 0.0 }) };
        let (old, new, other, third) = (v(0.31), { let mut x = v(0.37); if n > 2 { x[1] = v(0.31)[1] }; x }, v(0.53), v(0.11));
        let json_of = |x: [f32; 4]| if n == 1 { json!(x[0]) } else { json!(x[..n]) };
        let mut p = Project::clone(&r.0.engine.doc.snapshot());
        // (through the model, so that nothing is rounded on the way)
        let sid = p.active_sequence;
        for (clip, x) in [(51, old), (52, other), (53, third)] {
            pn_model::edit::mutate_grade(&mut p, sid, clip, |g| g.nodes[0].params.set(s, d.id, x, None)).unwrap();
            let rest = if clip == 51 { 0.4 } else { 0.7 };
            pn_model::edit::mutate_grade(&mut p, sid, clip, |g| g.nodes[0].params.set(s, if d.id == "contrast" { "pivot" } else { "contrast" }, [rest, 0.0, 0.0, 0.0], None)).unwrap();
        }
        let app = App::new(Engine::with(Document::new(p)));
        let r = Rig(app);
        r.set(51, json!({d.id: json_of(new)}));
        let new = r.vec(51, 0, d.id);
        let untouched = if d.id == "contrast" { "pivot" } else { "contrast" };
        for mode in ["exact", "offset", "percentage"] {
            if mode == "percentage" && (0..n).any(|c| old[c] == 0.0) {
                continue;
            }
            let o = r.ok("grade", json!({"op": "ripple", "from": "clip:51", "clips": ["clip:52", "clip:53"], "mode": mode}));
            for (clip, was) in [(52, other), (53, third)] {
                let is = r.vec(clip, 0, d.id);
                for c in 0..n {
                    let want = match mode {
                        "exact" => new[c],
                        "offset" => was[c] + (new[c] - old[c]),
                        _ => was[c] * (new[c] / old[c]),
                    };
                    let held = want.clamp(d.min, d.max);
                    assert!(near(is[c], held), "{} {mode} of {clip} [{c}]: {is:?} from {was:?}, source {old:?} to {new:?}", d.id);
                    if mode == "offset" && (want - held).abs() > 1e-3 {
                        assert!(o["at_limit"].to_string().contains(d.id), "{} {o}", d.id)
                    }
                }
                assert!(r.f(clip, untouched) == 0.7, "{}: {untouched} of {clip} was changed as well", d.id);
                assert!(r.grade(clip).nodes.len() == 1);
            }
            // the source stays, and all of it is one step
            assert_eq!(r.vec(51, 0, d.id), new);
            r.undo();
            assert!((0..n).all(|c| r.vec(52, 0, d.id)[c] == other[c] && r.vec(53, 0, d.id)[c] == third[c]), "{}", d.id);
        }
        tested += 1;
    }
    assert!(tested > 40, "{tested}");
    // what stops at a limit is said
    r.set(51, json!({"exposure": 1.0}));
    r.set(52, json!({"exposure": 11.5}));
    r.set(53, json!({"exposure": 3.0}));
    r.set(51, json!({"exposure": 2.0}));
    let o = r.ripple("offset", &[52, 53]);
    assert!(r.f(52, "exposure") == 12.0 && r.f(53, "exposure") == 4.0 && o["at_limit"] == json!([{"clip": "clip:52", "params": ["exposure"]}]), "{o}");
    // a clip that was where the source was is where the source is: to the last bit
    for (a, b) in [(0.1f32, 0.3f32), (1.7, -0.9), (0.333_333_34, 2.9)] {
        for mode in ["offset", "percentage"] {
            r.set(51, json!({"exposure": a}));
            r.set(52, json!({"exposure": a}));
            r.set(51, json!({"exposure": b}));
            r.ripple(mode, &[52]);
            assert_eq!(r.f(52, "exposure").to_bits(), r.f(51, "exposure").to_bits(), "{mode} {a} {b}");
        }
    }
}
/// A free curve and a motion path keep their shape where their values are scaled: in a smaller timeline as well as by a percentage.
#[test]
fn handles_are_scaled_with_their_values() {
    let r = Rig::new();
    for (t, v) in [(0.0, [0.0, 0.0]), (0.4, [100.0, 40.0]), (0.8, [60.0, 10.0])] {
        r.ok("keyframe", json!({"op": "add", "target": "clip:51", "param": "position", "at": t, "value": v}));
    }
    r.ok("keyframe", json!({"op": "ease", "target": "clip:51", "param": "position", "at": 0, "interp": "path", "handles": {"out": [0, 80], "in": [-20, 60]}}));
    r.ok("keyframe", json!({"op": "ease", "target": "clip:51", "param": "position", "at": 0.4, "interp": "spline", "ease": [0.3, 0, 0.6, 0], "handles": {"out": [30, -50], "in": [4, 70]}}));
    let at = |share: f64| {
        let c = r.clip(51);
        let t = c.key_origin + Time::from_secs(0.8 * share);
        c.video.value(schemas::clip_video(), "position", t)
    };
    let walk = || (0..=20).map(|i| at(i as f64 / 20.0)).collect::<Vec<_>>();
    let was = walk();
    assert!(was.iter().any(|p| p[1] > 50.0), "{was:?}");
    let t = r.0.engine.doc.snapshot().active_sequence;
    r.ok("timeline", json!({"op": "settings", "timeline": format!("timeline:{t}"), "values": {"size": [160, 90]}}));
    for (a, b) in walk().iter().zip(&was) {
        assert!((a[0] - b[0] * 0.5).abs() < 0.02 && (a[1] - b[1] * 0.5).abs() < 0.02, "{a:?} was {b:?}")
    }
}
/// Which change is the last one.
#[test]
fn the_last_change_is_found() {
    let r = Rig::new();
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "clips": ["clip:52"]}));
    assert!(e.contains("no last change"), "{e}");
    r.set(51, json!({"exposure": 0.5, "tint": 3.0}));
    // the first change makes the first node: what is not the default is the change
    let o = r.ripple("exact", &[52]);
    assert!(r.f(52, "exposure") == 0.5 && r.f(52, "tint") == 3.0, "{o}");
    assert_eq!(o["change"][0]["params"]["exposure"], json!({"was": 0, "is": 0.5}), "{o}");
    assert!(o["step"].as_str().is_some_and(|s| !s.is_empty()) && o["clips"] == json!(["clip:52"]) && o["mode"] == "exact", "{o}");
    r.set(51, json!({"contrast": 1.3}));
    // changes of other clips, of names and of places in the graph are none of its grade
    r.set(53, json!({"exposure": 2.0}));
    let n = r.grade(51).nodes[0].id;
    r.ok("grade_node", json!({"op": "set", "node": format!("node:51/{n}"), "values": {"label": "Base"}}));
    r.ok("grade_node", json!({"op": "move", "clip": "clip:51", "positions": {n.to_string(): [40, 50]}}));
    r.ok("marker", json!({"op": "add", "at": 1}));
    let o = r.ripple("exact", &[53]);
    assert!(r.f(53, "contrast") == 1.3 && r.f(53, "exposure") == 2.0 && r.f(53, "tint") == 0.0, "only the last change: {o}");
    // again, to others: the ripple itself changed nothing of the source
    r.ripple("exact", &[55]);
    assert!(r.f(55, "contrast") == 1.3 && r.f(55, "exposure") == 0.0);
    // what was undone is no change
    r.set(51, json!({"saturation": 0.4}));
    r.undo();
    r.ripple("exact", &[54]);
    assert!(r.f(54, "contrast") == 1.3 && r.f(54, "saturation") == 1.0);
    // of one node: its last change, whatever came after it
    let m = r.ok("grade_node", json!({"op": "add", "clip": "clip:51"}))["node"].as_u64().unwrap();
    r.ok("param_set", json!({"target": format!("node:51/{m}"), "values": {"hue": 12.0}}));
    let o = r.ok("grade", json!({"op": "ripple", "node": format!("node:51/{n}"), "clips": ["clip:52"]}));
    assert!(r.f(52, "contrast") == 1.3 && o["change"][0]["node"] == json!(format!("node:51/{n}")), "{o}");
    // of two nodes in one step only the one that is named
    r.ok("batch", json!({"ops": [
        {"tool": "param_set", "args": {"target": format!("node:51/{n}"), "values": {"temp": 7.0}}},
        {"tool": "param_set", "args": {"target": format!("node:51/{m}"), "values": {"tint": 9.0}}}]}));
    r.ok("grade", json!({"op": "ripple", "from": "clip:51", "node": n, "clips": ["clip:53"]}));
    assert!(r.f(53, "temp") == 7.0 && r.grade(53).nodes.len() == 1);
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:52", "node": format!("node:51/{n}"), "clips": ["clip:53"]}));
    assert!(e.contains("node is of clip:51 and from is clip:52"), "{e}");
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "node": 99999, "clips": ["clip:53"]}));
    assert!(e.contains("99999"), "{e}");
    // nobody says whose: of these clips the one that was changed last
    r.set(55, json!({"tint": 11.0}));
    r.set(54, json!({"temp": -3.0}));
    let o = r.ok("grade", json!({"op": "ripple", "clips": ["clip:53", "clip:55"]}));
    assert!(r.f(53, "tint") == 11.0 && r.f(53, "temp") == 7.0 && o["from"] == "clip:55", "{o}");
    r.ok("param_set", json!({"targets": ["node:53/1", "node:55/1"], "values": {"contrast": 0.9}}));
    let e = r.err("grade", json!({"op": "ripple", "clips": ["clip:53", "clip:55", "clip:54"]}));
    assert!(e.contains("of several of these clips (clip:53, clip:55)") && e.contains("from"), "{e}");
    let e = r.err("grade", json!({"op": "ripple", "clips": ["clip:53"], "mode": "append"}));
    assert!(e.contains("whose node"), "{e}");
    let e = r.err("grade", json!({"op": "ripple", "clips": ["clip:53"], "node": n}));
    assert!(e.contains(&format!("node {n}: of which clip")), "{e}");
    // a clip that came with its grade has no change of it
    r.ok("edit", json!({"op": "copy", "clips": ["clip:51"]}));
    r.ok("edit", json!({"op": "paste", "at": 20}));
    let copy = r.0.engine.doc.snapshot().active().unwrap().video.iter().flat_map(|t| &t.clips).map(|c| c.id).max().unwrap();
    assert!(r.clip(copy).grade.is_some());
    let e = r.err("grade", json!({"op": "ripple", "from": format!("clip:{copy}"), "clips": ["clip:53"]}));
    assert!(e.contains("no last change"), "{e}");
}
/// Switches, choices, curves, windows, LUTs and the transform are what they are; what has no difference is refused.
#[test]
fn what_is_no_number_is_taken_as_it_is() {
    let r = Rig::new();
    for c in [51, 52, 53] {
        r.set(c, json!({"exposure": c as f64 / 100.0}));
    }
    for mode in ["exact", "offset", "percentage"] {
        r.set(51, json!({"qual_on": true, "qual_mode": "rgb", "nr_frames": 2}));
        if mode == "percentage" {
            // (0 frames of noise reduction has no percentage)
            let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "clips": ["clip:52"], "mode": mode}));
            assert!(e.contains("nr_frames was 0") && e.contains("offset"), "{e}");
            r.undo();
            r.set(51, json!({"qual_on": true, "qual_mode": "rgb"}));
        }
        r.ripple(mode, &[52]);
        assert!(r.f(52, "qual_on") == 1.0 && r.f(52, "qual_mode") == r.f(51, "qual_mode") && r.f(52, "qual_mode") > 0.0, "{mode}");
        assert!(mode == "percentage" || r.f(52, "nr_frames") == 2.0, "{mode}");
        r.undo();
        r.undo();
    }
    // off and on
    let node = |c: Id| format!("node:{c}/{}", r.grade(c).nodes[0].id);
    r.ok("grade_node", json!({"op": "set", "node": node(51), "values": {"enabled": false}}));
    r.ripple("offset", &[52]);
    assert!(!r.grade(52).nodes[0].enabled && r.grade(53).nodes[0].enabled);
    r.ok("grade_node", json!({"op": "set", "node": node(51), "values": {"enabled": true}}));
    r.ripple("exact", &[52]);
    assert!(r.grade(52).nodes[0].enabled);
    // one curve of several
    r.ok("grade", json!({"op": "set_curve", "node": node(52), "curve": "r", "points": [[0, 0], [0.4, 0.5], [1, 1]]}));
    r.ok("grade", json!({"op": "set_curve", "node": node(51), "curve": "y", "points": [[0, 0], [0.5, 0.6], [1, 1]]}));
    for mode in ["offset", "percentage"] {
        let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "clips": ["clip:52"], "mode": mode}));
        assert!(e.contains("a curve") && e.contains("mode=exact"), "{e}");
    }
    r.ripple("exact", &[52]);
    let g = r.grade(52);
    assert!(g.nodes[0].curves.y == r.grade(51).nodes[0].curves.y && g.nodes[0].curves.r.len() == 3 && g.nodes[0].params.value(schemas::node(), "exposure", Time::ZERO)[0] == 0.52);
    // a LUT and how much of it
    r.ok("grade_node", json!({"op": "set", "node": node(51), "values": {"lut": "builtin:teal_orange", "lut_mix": 0.8}}));
    r.ripple("exact", &[52]);
    assert!(r.grade(52).nodes[0].lut == r.grade(51).nodes[0].lut && !r.grade(52).nodes[0].lut.is_empty() && r.grade(52).nodes[0].lut_mix == 0.8);
    r.ok("grade_node", json!({"op": "set", "node": node(52), "values": {"lut_mix": 0.5}}));
    r.ok("grade_node", json!({"op": "set", "node": node(51), "values": {"lut_mix": 0.6}}));
    r.ripple("offset", &[52]);
    assert!(near(r.grade(52).nodes[0].lut_mix, 0.3), "{}", r.grade(52).nodes[0].lut_mix);
    r.ripple("percentage", &[52]);
    assert!(near(r.grade(52).nodes[0].lut_mix, 0.3 * 0.75), "{}", r.grade(52).nodes[0].lut_mix);
    // the look of the clip: only what was changed of it
    r.ok("grade", json!({"op": "pipeline", "clips": ["clip:52"], "mode": "bypass"}));
    r.ok("grade", json!({"op": "look", "clips": ["clip:51"], "lut": "builtin:teal_orange", "mix": 0.4}));
    r.ripple("exact", &[52]);
    let p = r.grade(52).pipeline.clone();
    assert!(p.mode == PipelineMode::Bypass && p.look == r.grade(51).pipeline.look && !p.look.is_empty() && p.look_mix == 0.4, "{p:?}");
}
#[test]
fn windows_follow() {
    let r = Rig::new();
    let node = |c: Id| format!("node:{c}/{}", r.grade(c).nodes[0].id);
    for c in [51, 52, 53] {
        r.set(c, json!({"exposure": 0.1}));
        r.ok("grade_node", json!({"op": "window_add", "node": node(c), "shape": "circle", "values": {"size": [0.2, 0.1 + c as f64 / 1000.0], "softness": [20, 20, 20, 20]}}));
    }
    let win = |c: Id, i: usize| r.grade(c).nodes[0].windows[i].clone();
    let size = |c: Id| win(c, 0).params.value(schemas::window(), "size", Time::ZERO);
    let was = size(52);
    let soft = win(52, 0).params.value(schemas::window(), "softness", Time::ZERO);
    r.ok("grade_node", json!({"op": "window_set", "clip": "clip:51", "window": win(51, 0).id, "values": {"size": [0.3, 0.151]}, "invert": true}));
    r.ripple("offset", &[52]);
    assert!(near(size(52)[0], was[0] + 0.1) && near(size(52)[1], was[1]) && win(52, 0).invert, "{:?} {was:?}", size(52));
    assert!(win(52, 0).params.value(schemas::window(), "softness", Time::ZERO) == soft && soft[0] != 0.0 && win(52, 0).id != win(51, 0).id);
    r.ripple("percentage", &[53]);
    assert!(near(size(53)[0], 0.3) && win(53, 0).invert);
    // a window that is new comes with an id of its own, behind those that are there
    r.ok("grade_node", json!({"op": "window_add", "node": node(51), "shape": "polygon", "points": [[0.1, 0.1], [0.9, 0.1], [0.5, 0.8]]}));
    let before = win(52, 0);
    r.ripple("exact", &[52, 53]);
    assert!(r.grade(52).nodes[0].windows.len() == 2 && win(52, 0) == before && win(52, 1).points == win(51, 1).points);
    let ids: std::collections::BTreeSet<Id> = [51, 52, 53].iter().flat_map(|c| r.grade(*c).nodes[0].windows.iter().map(|w| w.id).collect::<Vec<_>>()).collect();
    assert_eq!(ids.len(), 6);
    // its outline
    r.ok("grade_node", json!({"op": "window_set", "clip": "clip:51", "window": win(51, 1).id, "points": [[0.2, 0.1], [0.9, 0.1], [0.5, 0.8]]}));
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "clips": ["clip:52"], "mode": "offset"}));
    assert!(e.contains("outline of a window"), "{e}");
    // a clip without that window is left out, and that is said
    r.set(55, json!({"exposure": 0.3}));
    let o = r.ripple("exact", &[52, 55]);
    assert!(win(52, 1).points[0][0] == 0.2 && o["clips"] == json!(["clip:52"]), "{o}");
    assert!(o["skipped"][0]["clip"] == "clip:55" && o["skipped"][0]["why"].as_str().unwrap().contains("no window 2"), "{o}");
    // taken away: there is no telling which one of the others is meant, be it the last one
    r.ok("grade_node", json!({"op": "window_remove", "clip": "clip:51", "window": win(51, 1).id}));
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "clips": ["clip:52"]}));
    assert!(e.contains("taken away"), "{e}");
    r.ok("grade_node", json!({"op": "window_remove", "clip": "clip:51", "window": win(51, 0).id}));
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "clips": ["clip:52"]}));
    assert!(e.contains("taken away"), "{e}");
}
#[test]
fn keyframes_follow_the_heads_of_their_clips() {
    let r = Rig::new();
    let key = |clip: Id, at: f64, v: f64| r.ok("keyframe", json!({"op": "add", "target": format!("node:{clip}/1"), "param": "exposure", "at": at, "value": v}));
    r.set(51, json!({"exposure": 0.1}));
    r.set(52, json!({"exposure": 0.2}));
    key(51, 0.0, 1.0);
    key(51, 0.4, 2.0);
    // what moves has no one difference
    for mode in ["offset", "percentage"] {
        let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "clips": ["clip:52"], "mode": mode}));
        assert!(e.contains("exposure moves") && e.contains("mode=exact"), "{e}");
    }
    r.ripple("exact", &[52]);
    let keys = |c: Id| -> Vec<(i64, f32)> {
        let k = r.clip(c);
        r.grade(c).nodes[0].params.keys("exposure").map(|v| v.iter().map(|x| (rate().to_frame_round(x.t - k.key_origin), x.v[0])).collect()).unwrap_or_default()
    };
    fn rate() -> FrameRate {
        FrameRate::new(25, 1)
    }
    assert!(keys(52) == keys(51) && keys(52).len() == 2, "{:?} {:?}", keys(51), keys(52));
    // a target that moves keeps its movement: every keyframe of it is as much more, free curves as many times as much
    key(53, 2.0, 1.0);
    key(53, 2.6, 3.0);
    r.ok("keyframe", json!({"op": "ease", "target": "node:53/1", "param": "exposure", "at": 2.0, "interp": "spline", "ease": [0.25, 0, 0.6, 0], "handles": {"out": 0.5, "in": -0.75}}));
    r.set(55, json!({"exposure": 0.5}));
    r.set(55, json!({"exposure": 0.75}));
    let was = r.grade(53).nodes[0].params.keys("exposure").unwrap().clone();
    let o = r.ok("grade", json!({"op": "ripple", "from": "clip:55", "clips": ["clip:53"], "mode": "offset"}));
    let is = r.grade(53).nodes[0].params.keys("exposure").unwrap().clone();
    assert!(is.len() == 2 && is.iter().zip(was.iter()).all(|(a, b)| near(a.v[0], b.v[0] + 0.25) && a.h == b.h && a.t == b.t && a.interp == b.interp), "{is:?} {was:?} {o}");
    r.undo();
    r.ok("grade", json!({"op": "ripple", "from": "clip:55", "clips": ["clip:53"], "mode": "percentage"}));
    let is = r.grade(53).nodes[0].params.keys("exposure").unwrap().clone();
    for (a, b) in is.iter().zip(was.iter()) {
        assert!(near(a.v[0], b.v[0] * 1.5) && near(a.h[0][0], b.h[0][0] * 1.5) && near(a.h[1][0], b.h[1][0] * 1.5), "{a:?} {b:?}")
    }
    let between = |k: &[Keyframe]| (0..=10).map(|i| pn_model::params::eval_keys(k, k[0].t + Time::from_secs(0.06 * i as f64), false)[0]).collect::<Vec<_>>();
    assert!(between(&is).iter().zip(between(&was)).all(|(a, b)| (a - b * 1.5).abs() < 1e-4), "{:?} {:?}", between(&is), between(&was));
    // what an expression makes is left out
    r.ok("link", json!({"op": "set", "target": "node:52/1.exposure", "expression": "0.5"}));
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:55", "clips": ["clip:52"], "mode": "offset"}));
    assert!(e.contains("expression"), "{e}");
}
#[test]
fn what_has_no_counterpart_is_refused_or_said() {
    let r = Rig::new();
    let ripple = |mode: &str| json!({"op": "ripple", "from": "clip:51", "clips": ["clip:52"], "mode": mode});
    r.set(51, json!({"exposure": 0.5}));
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "clips": ["clip:51"]}));
    assert!(e.contains("is where the change is"), "{e}");
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "clips": ["clip:52"], "mode": "managed"}));
    assert!(e.contains("exact, offset, percentage or append"), "{e}");
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "clips": ["clip:52"], "group": "group:9"}));
    assert!(e.contains("clips or group"), "{e}");
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:51", "group": "group:9"}));
    assert!(e.contains("no group:9"), "{e}");
    // from 0 to something is no percentage (the exposure was)
    let e = r.err("grade", ripple("percentage"));
    assert!(e.contains("exposure was 0") && e.contains("offset"), "{e}");
    // nodes
    let n = r.ok("grade_node", json!({"op": "add", "clip": "clip:51"}))["node"].as_u64().unwrap();
    let e = r.err("grade", ripple("exact"));
    assert!(e.contains("mode=append"), "{e}");
    r.ok("param_set", json!({"target": format!("node:51/{n}"), "values": {"tint": 4.0}}));
    let e = r.err("grade", ripple("exact"));
    assert!(e.contains("no node 2") && e.contains("clip:52"), "{e}");
    r.ok("grade_node", json!({"op": "remove", "clip": "clip:51", "node": n}));
    assert!(r.err("grade", ripple("exact")).contains("added, removed or connected"));
    r.ok("grade", json!({"op": "disable", "clips": ["clip:51"]}));
    assert!(r.err("grade", ripple("exact")).contains("op=disable"));
    r.ok("grade", json!({"op": "reset", "clips": ["clip:51"]}));
    assert!(r.err("grade", ripple("exact")).contains("op=reset"));
    r.set(53, json!({"exposure": 0.2}));
    r.ok("grade_node", json!({"op": "add", "clip": "clip:53"}));
    r.ok("grade", json!({"op": "apply", "from": "clip:53", "clips": ["clip:51"]}));
    assert!(r.err("grade", ripple("exact")).contains("op=apply"));
    // a node by its label where the number is of another kind, or of none
    let g = r.grade(51);
    r.ok("grade_node", json!({"op": "set", "node": format!("node:51/{}", g.nodes[1].id), "values": {"label": "Skin"}}));
    r.set(52, json!({"exposure": 0.4}));
    let m = r.ok("grade_node", json!({"op": "add", "clip": "clip:52", "kind": "fx", "fx": "gaussian_blur"}))["node"].as_u64().unwrap();
    let k = r.ok("grade_node", json!({"op": "add", "clip": "clip:52"}))["node"].as_u64().unwrap();
    r.ok("param_set", json!({"target": format!("node:51/{}", g.nodes[1].id), "values": {"tint": 5.0}}));
    assert!(r.err("grade", ripple("exact")).contains("no node 2 of that kind"));
    r.ok("grade_node", json!({"op": "set", "node": format!("node:52/{k}"), "values": {"label": "Skin"}}));
    r.ripple("exact", &[52]);
    let g = r.grade(52);
    let tint = |n: Id| g.node(n).unwrap().params.find("tint").map(|v| v.v[0]);
    assert!(tint(k) == Some(5.0) && tint(m).is_none() && tint(g.nodes[0].id).is_none());
    // what is locked stays, and then nothing is done
    r.ok("track", json!({"op": "set", "track": "V2", "values": {"locked": true}}));
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:53", "clips": ["clip:55", "clip:54"], "mode": "append"}));
    assert!(e.contains("locked"), "{e}");
    assert!(r.clip(55).grade.is_none());
}
#[test]
fn a_group_follows() {
    let r = Rig::new();
    r.ok("grade_group", json!({"op": "add", "clips": ["clip:51", "clip:53", "clip:54"], "name": "Night"}));
    let g = r.clip(51).group;
    for c in [52, 53, 54] {
        r.set(c, json!({"exposure": 1.0}));
    }
    r.set(51, json!({"exposure": 0.5}));
    r.set(51, json!({"exposure": 0.25}));
    let o = r.ok("grade", json!({"op": "ripple", "from": "clip:51", "group": format!("group:{g}"), "mode": "percentage"}));
    assert_eq!(([51, 52, 53, 54].map(|c| r.f(c, "exposure"))), [0.25, 1.0, 0.5, 0.5], "{o}");
    let o = r.ok("grade", json!({"op": "ripple", "node": "node:51/1", "group": g, "mode": "append"}));
    assert_eq!(([51, 52, 53, 54].map(|c| r.grade(c).nodes.len())), [1, 1, 2, 2], "{o}");
    // (from outside of it)
    r.set(52, json!({"tint": 6.0}));
    r.ok("grade", json!({"op": "ripple", "from": "clip:52", "group": g}));
    assert_eq!(([51, 53, 54].map(|c| r.f(c, "tint"))), [6.0, 6.0, 6.0]);
}
#[test]
fn a_node_goes_behind_the_others() {
    let r = Rig::new();
    r.set(51, json!({"exposure": 0.5}));
    let n = r.ok("grade_node", json!({"op": "add", "clip": "clip:51"}))["node"].as_u64().unwrap();
    let m = r.ok("grade_node", json!({"op": "add", "clip": "clip:51"}))["node"].as_u64().unwrap();
    let node = |n: Id| format!("node:51/{n}");
    r.ok("param_set", json!({"target": node(n), "values": {"tint": 4.0}}));
    r.ok("grade_node", json!({"op": "set", "node": node(n), "values": {"label": "Green"}}));
    r.ok("grade_node", json!({"op": "window_add", "node": node(n), "shape": "circle"}));
    r.ok("keyframe", json!({"op": "add", "target": node(n), "param": "hue", "at": 0.2, "value": 10.0}));
    r.ok("param_set", json!({"target": node(m), "values": {"saturation": 0.5}}));
    r.set(52, json!({"contrast": 1.5}));
    let first = r.grade(52).nodes[0].id;
    // the named one
    let o = r.ok("grade", json!({"op": "ripple", "node": node(n), "clips": ["clip:52", "clip:53"], "mode": "append"}));
    let g = r.grade(52);
    let x = g.node(g.output).unwrap();
    assert!(g.nodes.len() == 2 && x.inputs == [first] && x.label == "Green" && x.id != n && x.windows.len() == 1 && x.windows[0].id != r.grade(51).node(n).unwrap().windows[0].id, "{g:?}");
    assert!(o["made"][0] == json!(format!("node:52/{}", x.id)) && o["node"] == json!(node(n)), "{o}");
    let by = x.params.keys("hue").unwrap()[0].t - r.clip(52).key_origin;
    assert_eq!(FrameRate::new(25, 1).to_frame_round(by), 5, "its keyframes stand as far from the head of its clip");
    assert_eq!(x.params.value(schemas::node(), "tint", Time::ZERO)[0], 4.0);
    assert_eq!(g.nodes[0].params.value(schemas::node(), "contrast", Time::ZERO)[0], 1.5);
    // a clip without a grade gets this node and no empty one before it
    let g = r.grade(53);
    assert!(g.nodes.len() == 1 && g.output == g.nodes[0].id && g.nodes[0].inputs == [0] && g.nodes[0].label == "Green");
    // no node is named: the last one
    r.ripple("append", &[52]);
    let g = r.grade(52);
    let x = g.node(g.output).unwrap();
    assert!(g.nodes.len() == 3 && x.params.value(schemas::node(), "saturation", Time::ZERO)[0] == 0.5);
    r.undo();
    assert_eq!(r.grade(52).nodes.len(), 2);
    // a node that only joins others is nothing by itself; a key from another node does not come along
    let k = r.ok("grade_node", json!({"op": "add", "clip": "clip:51", "connect": "parallel"}));
    let mixer = r.grade(51).nodes.iter().find(|n| n.kind == NodeType::Parallel).map(|n| n.id).unwrap_or_else(|| panic!("{k}"));
    let e = r.err("grade", json!({"op": "ripple", "node": node(mixer), "clips": ["clip:52"], "mode": "append"}));
    assert!(e.contains("joins or splits"), "{e}");
    r.ok("grade_node", json!({"op": "connect", "clip": "clip:51", "from": n, "to": m, "key": true}));
    let o = r.0.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "grade", json!({"op": "ripple", "node": node(m), "clips": ["clip:52"], "mode": "append"})).unwrap().json;
    let g = r.grade(52);
    assert!(g.node(g.output).unwrap().key_in == 0 && o.to_string().contains("had its key from another node"), "{o}");
    let e = r.err("grade", json!({"op": "ripple", "from": "clip:55", "clips": ["clip:52"], "mode": "append"}));
    assert!(e.contains("has no grade"), "{e}");
}
