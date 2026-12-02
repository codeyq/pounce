//! color-shared-nodes: one node in several clips of any timeline. A change of it in one clip is a change in all, in values and in the picture; it is locked,
//! made one clip's own again, called otherwise and listed with every place it stands in.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

struct Film {
    app: Arc<App>,
    /// Four clips of Film, two of Trailer, of one colour.
    c: Vec<Id>,
    film: Id,
    trailer: Id,
}
impl Film {
    fn new() -> Film {
        Film::sized([128, 72])
    }
    fn sized(second: [u32; 2]) -> Film {
        let app = App::new(Engine::new());
        let mut c = vec![];
        let mut t = vec![];
        for (name, n, size) in [("Film", 4, [128, 72]), ("Trailer", 2, second)] {
            let o = call(&app, "timeline", json!({"op": "create", "name": name, "rate": "25", "size": size})).unwrap();
            t.push(num(&o["timeline"]));
            for _ in 0..n {
                let o = call(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s", "params": {"color": [0.4, 0.3, 0.2, 1.0]}}, "mode": "append", "timeline": name})).unwrap();
                c.push(num(&o["video"][0]));
            }
        }
        call(&app, "timeline", json!({"op": "activate", "timeline": "Film"})).unwrap();
        Film { app, c, film: t[0], trailer: t[1] }
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        call(&self.app, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    /// Refused, and nothing changed.
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        let before = self.app.engine.doc.position();
        match call(&self.app, tool, a.clone()) {
            Ok(o) => panic!("{tool} {a}: {o}"),
            Err(e) => {
                assert_eq!(self.app.engine.doc.position(), before, "{a}");
                e
            }
        }
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.app.project().sequences.values().find_map(|s| s.clip(id).cloned()).unwrap()
    }
    fn timeline(&self, clip: Id) -> Id {
        self.app.project().sequences.values().find(|s| s.clip(clip).is_some()).unwrap().id
    }
    /// The node of a clip that is shared (the last one), and its address.
    fn node(&self, clip: Id) -> Node {
        let c = self.clip(clip);
        let g = c.grade.as_ref().unwrap();
        g.node(g.output).unwrap().clone()
    }
    fn addr(&self, clip: Id) -> String {
        format!("node:{clip}/{}", self.node(clip).id)
    }
    fn tl(&self, clip: Id) -> String {
        format!("timeline:{}", self.timeline(clip))
    }
    fn set(&self, clip: Id, v: Value) -> Value {
        self.ok("param_set", json!({"target": self.addr(clip), "values": v, "timeline": self.tl(clip)}))
    }
    fn f(&self, clip: Id, param: &str) -> f32 {
        self.node(clip).params.value(schemas::node(), param, Time::ZERO)[0]
    }
    /// The middle of the picture of a clip, so many frames after its head.
    fn pixel(&self, clip: Id, frame: i64) -> [f32; 3] {
        let p = self.app.project();
        let s = p.seq(self.timeline(clip)).unwrap().clone();
        let t = s.clip(clip).unwrap().start + FrameRate::new(25, 1).from_frame(frame);
        let i = pn_gpu::autorelease(|| self.app.engine.picture(&pn_render::Plan::build(&p, &s, t, &pn_render::RenderOpts::new(16, 9)))).unwrap().image;
        let q = i.px[16 * 4 + 8];
        [q[0], q[1], q[2]]
    }
    fn steps(&self) -> usize {
        self.app.engine.doc.position().0
    }
    /// Shared between clips 0, 1, 2 of Film and 4 of Trailer; 3 and 5 are graded by hand.
    fn shared(&self) -> String {
        self.ok("grade_node", json!({"op": "add", "clip": cid(self.c[0]), "label": "Skin"}));
        let a = self.addr(self.c[0]);
        let o = self.ok("grade_node", json!({"op": "share", "node": a, "clips": [cid(self.c[1]), cid(self.c[2])]}));
        assert_eq!(o["shared"], "Skin", "{o}");
        assert_eq!(o["nodes"].as_array().unwrap().len(), 2);
        let o = self.ok("grade_node", json!({"op": "share", "shared": "Skin", "clips": [cid(self.c[4])], "timeline": self.tl(self.c[4])}));
        assert_eq!(o["nodes"].as_array().unwrap().len(), 1);
        a
    }
    fn valid(&self) {
        let p = self.app.project();
        let e = pn_model::validate::validate(&p);
        assert!(e.is_empty(), "{e:?}");
        let mut seen = std::collections::BTreeSet::new();
        for c in p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips) {
            for n in c.grade.iter().flat_map(|g| &g.nodes) {
                assert!(seen.insert(n.id), "node {} is in two clips", n.id);
                n.windows.iter().for_each(|w| assert!(seen.insert(w.id), "window {} is in two clips", w.id));
            }
        }
    }
}
fn call(app: &App, tool: &str, a: Value) -> Result<Value, String> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:alice", ..Ctx::none() }, tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
}
fn num(v: &Value) -> Id {
    v.as_str().unwrap().rsplit(':').next().unwrap().parse().unwrap()
}
fn cid(c: Id) -> String {
    format!("clip:{c}")
}
fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
}
/// Values, curves, windows, a LUT, the name and the colour: what is done in any place is in every one, in this timeline and in the other, as one step; the
/// picture is that of a clip that was graded by hand with the same.
#[test]
fn a_change_in_one_clip_is_a_change_in_all() {
    let f = Film::new();
    f.shared();
    let (all, hand) = ([f.c[0], f.c[1], f.c[2], f.c[4]], f.c[3]);
    // (the hand-made one: its first node is one that does nothing, as in the others)
    f.ok("grade_node", json!({"op": "add", "clip": cid(hand)}));
    let plain = f.pixel(hand, 0);
    for (i, v) in [json!({"exposure": 0.7}), json!({"contrast": 1.3, "temp": 25.0}), json!({"gamma": [0.1, -0.05, 0.02, 0.03]})].into_iter().enumerate() {
        let before = f.steps();
        f.set(all[i % 4], v.clone());
        assert_eq!(f.steps(), before + 1, "one step");
        f.set(hand, v.clone());
        let want = f.pixel(hand, 3);
        assert!(far(want, plain) > 0.01, "{v} shows");
        for c in all {
            assert_eq!(f.pixel(c, 3), want, "{v} clip {c}");
        }
    }
    f.ok("grade", json!({"op": "set_curve", "targets": [f.addr(all[3])], "curve": "r", "points": [[0.0, 0.0], [0.4, 0.6], [1.0, 1.0]], "timeline": f.tl(all[3])}));
    f.ok("grade", json!({"op": "set_curve", "targets": [f.addr(hand)], "curve": "r", "points": [[0.0, 0.0], [0.4, 0.6], [1.0, 1.0]]}));
    f.ok("grade_node", json!({"op": "window_add", "node": f.addr(all[1]), "shape": "circle", "values": {"size": [0.9, 0.9], "softness": [0.4, 0.4, 0.4, 0.4]}}));
    f.ok("grade_node", json!({"op": "window_add", "node": f.addr(hand), "shape": "circle", "values": {"size": [0.9, 0.9], "softness": [0.4, 0.4, 0.4, 0.4]}}));
    let lut = call(&f.app, "lut", json!({"op": "list"})).unwrap()["luts"].as_array().and_then(|l| l.iter().find(|x| x["id"].as_str().is_some_and(|i| i.starts_with("builtin:")))).map(|x| x["id"].as_str().unwrap().to_string());
    if let Some(l) = &lut {
        f.ok("grade_node", json!({"op": "set", "node": f.addr(all[2]), "values": {"lut": l, "lut_mix": 0.5}}));
        f.ok("grade_node", json!({"op": "set", "node": f.addr(hand), "values": {"lut": l, "lut_mix": 0.5}}));
        assert_eq!(f.node(all[0]).lut, *l);
    }
    let want = f.pixel(hand, 3);
    for c in all {
        assert_eq!(f.pixel(c, 3), want, "clip {c}");
        assert_eq!(f.node(c).windows.len(), 1);
    }
    f.ok("grade_node", json!({"op": "set", "node": f.addr(all[2]), "values": {"label_color": "green"}}));
    assert!(all.iter().all(|c| f.node(*c).color == LabelColor::Green && f.node(*c).label == "Skin"));
    // a window that goes, goes everywhere; a reset is one everywhere
    let w = f.node(all[0]).windows[0].id;
    f.ok("grade_node", json!({"op": "window_remove", "window": format!("window:{w}")}));
    assert!(all.iter().all(|c| f.node(*c).windows.is_empty()));
    f.ok("grade", json!({"op": "reset", "node": f.addr(all[1])}));
    assert!(all.iter().all(|c| f.pixel(*c, 3) == plain), "{:?}", f.pixel(all[0], 3));
    f.valid();
    // what is of the place is of one clip: on and off, where it stands in the graph
    f.set(all[0], json!({"exposure": 1.0}));
    f.ok("grade_node", json!({"op": "set", "node": f.addr(all[0]), "values": {"enabled": false, "pos": [500.0, 70.0]}}));
    assert_eq!(f.pixel(all[0], 0), plain);
    assert!(far(f.pixel(all[1], 0), plain) > 0.05 && f.node(all[1]).pos != [500.0, 70.0]);
    // undone and done again as a whole
    f.set(all[3], json!({"exposure": -0.5}));
    f.ok("history", json!({"op": "undo"}));
    assert!(all.iter().all(|c| f.f(*c, "exposure") == 1.0));
    f.ok("history", json!({"op": "redo"}));
    assert!(all.iter().all(|c| f.f(*c, "exposure") == -0.5));
    // the answer names what changed elsewhere
    let o = f.set(all[0], json!({"exposure": 0.25}));
    let diff = o["diff"].to_string();
    assert!(all.iter().all(|c| diff.contains(&cid(*c))), "{diff}");
}
/// Nobody changes a locked one, whatever the command, and the refusal says how it is unlocked; what is of a place still goes.
#[test]
fn a_locked_node_is_not_changed() {
    let f = Film::new();
    f.shared();
    f.set(f.c[0], json!({"exposure": 0.5}));
    f.ok("grade_node", json!({"op": "lock", "node": f.addr(f.c[1])}));
    assert!([0, 1, 2, 4].iter().all(|i| f.node(f.c[*i]).locked), "in every place");
    let why = |e: String| assert!(e.contains("'Skin'") && e.contains("lock is on") && e.contains("op=lock") && e.contains("unlink"), "{e}");
    let a = f.addr(f.c[2]);
    why(f.no("param_set", json!({"target": a, "values": {"exposure": 0.1}})));
    why(f.no("grade", json!({"op": "set_curve", "targets": [a], "curve": "y", "points": [[0.0, 0.1], [1.0, 1.0]]})));
    why(f.no("grade_node", json!({"op": "window_add", "node": a, "shape": "circle"})));
    why(f.no("grade_node", json!({"op": "set", "node": a, "values": {"label": "Other"}})));
    why(f.no("grade", json!({"op": "reset", "node": a})));
    why(f.no("keyframe", json!({"op": "add", "target": a, "param": "exposure", "at": "0", "value": 1.0})));
    let e = f.no("grade_node", json!({"op": "rename", "node": a, "name": "Other"}));
    assert!(e.contains("lock is on"), "{e}");
    // its place
    f.ok("grade_node", json!({"op": "set", "node": a, "values": {"enabled": false, "pos": [9.0, 9.0]}}));
    f.ok("grade_node", json!({"op": "set", "node": a, "values": {"enabled": true}}));
    // and other nodes of the same clip
    let n = f.clip(f.c[0]).grade.as_ref().unwrap().nodes.iter().find(|n| n.shared.is_empty()).map(|n| n.id).unwrap();
    f.ok("param_set", json!({"target": format!("node:{}/{n}", f.c[0]), "values": {"exposure": 0.1}}));
    // a place can be added, and taken away
    f.ok("grade_node", json!({"op": "share", "shared": "Skin", "clips": [cid(f.c[3])]}));
    assert!(f.node(f.c[3]).locked && f.f(f.c[3], "exposure") == 0.5);
    f.ok("grade_node", json!({"op": "remove", "clip": cid(f.c[3]), "node": f.node(f.c[3]).id}));
    // unlocked, changed and locked again in one step
    let before = f.steps();
    f.ok("batch", json!({"ops": [{"tool": "grade_node", "args": {"op": "lock", "node": a, "on": false}}, {"tool": "param_set", "args": {"target": a, "values": {"exposure": 0.9}}}, {"tool": "grade_node", "args": {"op": "lock", "node": a}}]}));
    assert_eq!(f.steps(), before + 1);
    assert!([0, 1, 2, 4].iter().all(|i| f.node(f.c[*i]).locked && f.f(f.c[*i], "exposure") == 0.9));
    f.ok("grade_node", json!({"op": "lock", "node": f.addr(f.c[0]), "on": false}));
    f.set(f.c[4], json!({"exposure": 0.2}));
    assert!([0, 1, 2, 4].iter().all(|i| f.f(f.c[*i], "exposure") == 0.2));
    let own = f.ok("grade_node", json!({"op": "add", "clip": cid(f.c[3])}))["address"].clone();
    let e = f.no("grade_node", json!({"op": "lock", "node": own}));
    assert!(e.contains("not shared"), "{e}");
}
/// Its clip's own again: it looks as it did to the last bit, also one that is locked, and neither follows the other.
#[test]
fn an_unlinked_node_stays_as_it_is() {
    let f = Film::new();
    f.shared();
    f.set(f.c[0], json!({"exposure": 0.6, "saturation": 1.4}));
    f.ok("grade_node", json!({"op": "window_add", "node": f.addr(f.c[0]), "shape": "circle", "values": {"size": [0.9, 0.9]}}));
    f.ok("grade_node", json!({"op": "lock", "node": f.addr(f.c[0])}));
    let was = f.pixel(f.c[1], 5);
    let node = f.node(f.c[1]);
    f.ok("grade_node", json!({"op": "unlink", "node": f.addr(f.c[1])}));
    assert_eq!(f.pixel(f.c[1], 5), was);
    assert_eq!(f.node(f.c[1]), Node { shared: String::new(), shared_at: Time::ZERO, locked: false, ..node });
    // it is changed alone
    f.set(f.c[1], json!({"exposure": -1.0}));
    assert!(far(f.pixel(f.c[1], 5), was) > 0.05);
    assert!([0, 2, 4].iter().all(|i| f.pixel(f.c[*i], 5) == was && f.f(f.c[*i], "exposure") == 0.6));
    let own = f.pixel(f.c[1], 5);
    // and the others without it
    f.ok("grade_node", json!({"op": "lock", "node": f.addr(f.c[0]), "on": false}));
    f.set(f.c[2], json!({"exposure": 1.5}));
    assert_eq!(f.pixel(f.c[1], 5), own);
    assert!([0, 2, 4].iter().all(|i| f.f(f.c[*i], "exposure") == 1.5));
    let e = f.no("grade_node", json!({"op": "unlink", "node": f.addr(f.c[1])}));
    assert!(e.contains("not shared"), "{e}");
}
/// One name everywhere, of its own among the shared ones, and found by it.
#[test]
fn a_name_is_one_in_all() {
    let f = Film::new();
    f.shared();
    f.ok("grade_node", json!({"op": "rename", "node": f.addr(f.c[4]), "name": "Faces", "timeline": f.tl(f.c[4])}));
    assert!([0, 1, 2, 4].iter().all(|i| f.node(f.c[*i]).label == "Faces"));
    let e = f.no("grade_node", json!({"op": "share", "shared": "Skin", "clips": [cid(f.c[3])]}));
    assert!(e.contains("'Skin'") && e.contains("'Faces'"), "{e}");
    f.ok("grade_node", json!({"op": "set", "node": f.addr(f.c[0]), "values": {"label": "Base"}}));
    assert!([0, 1, 2, 4].iter().all(|i| f.node(f.c[*i]).label == "Base"));
    // another one: without a name it gets one, the same name is refused
    f.ok("grade_node", json!({"op": "add", "clip": cid(f.c[3])}));
    let o = f.ok("grade_node", json!({"op": "share", "node": f.addr(f.c[3])}));
    assert_eq!(o["shared"], "Shared 1");
    for a in [json!({"op": "rename", "node": f.addr(f.c[3]), "name": "Base"}), json!({"op": "set", "node": f.addr(f.c[3]), "values": {"label": "Base"}})] {
        let e = f.no("grade_node", a);
        assert!(e.contains("already"), "{e}");
    }
    let e = f.no("grade_node", json!({"op": "share", "node": f.addr(f.c[3]), "name": "Third"}));
    assert!(e.contains("Shared 1") && e.contains("rename"), "{e}");
}
/// Every place, by timeline, clip and version; of one node or of all.
#[test]
fn every_place_is_listed() {
    let f = Film::new();
    f.shared();
    f.ok("grade_version", json!({"op": "add", "clips": [cid(f.c[1])], "name": "Night"}));
    f.ok("grade_node", json!({"op": "add", "clip": cid(f.c[3]), "label": "Sky"}));
    f.ok("grade_node", json!({"op": "share", "node": f.addr(f.c[3])}));
    let o = f.ok("grade_node", json!({"op": "uses"}));
    let l = o["shared"].as_array().unwrap();
    assert_eq!(l.iter().map(|x| x["shared"].as_str().unwrap()).collect::<Vec<_>>(), ["Skin", "Sky"]);
    let skin = &l[0];
    assert_eq!((skin["clips"].as_u64(), skin["locked"].as_bool()), (Some(4), Some(false)));
    let got: std::collections::BTreeSet<(String, String, String, String)> =
        skin["uses"].as_array().unwrap().iter().map(|u| (u["timeline_name"].as_str().unwrap().into(), u["clip"].as_str().unwrap().into(), u["node"].as_str().unwrap().into(), u["version"].as_str().unwrap_or("").into())).collect();
    let mut want: std::collections::BTreeSet<_> = [0, 1, 2].iter().map(|i| ("Film".to_string(), cid(f.c[*i]), f.addr(f.c[*i]), String::new())).collect();
    want.insert(("Trailer".into(), cid(f.c[4]), f.addr(f.c[4]), String::new()));
    // (the first version of the clip has it too)
    want.insert(("Film".into(), cid(f.c[1]), f.addr(f.c[1]), "1".into()));
    assert_eq!(got, want);
    let one = f.ok("grade_node", json!({"op": "uses", "node": f.addr(f.c[0])}));
    assert_eq!(one["shared"].as_array().unwrap().len(), 1);
    assert_eq!(one["shared"][0], *skin);
    assert_eq!(f.ok("grade_node", json!({"op": "uses", "shared": "Sky"}))["shared"][0]["clips"], 1);
    for (c, n) in [(f.c[0], "Skin"), (f.c[3], "Sky")] {
        let o = f.ok("grade_node", json!({"op": "uses", "clip": cid(c)}));
        assert_eq!(o["shared"].as_array().unwrap().iter().map(|x| x["shared"].as_str().unwrap()).collect::<Vec<_>>(), [n]);
    }
    // a version that is not in use follows too, and looks like the others when it is chosen
    f.set(f.c[0], json!({"exposure": 0.8}));
    f.ok("grade_version", json!({"op": "select", "clips": [cid(f.c[1])], "index": 0}));
    assert_eq!(f.pixel(f.c[1], 0), f.pixel(f.c[2], 0));
    assert_eq!(f.f(f.c[1], "exposure"), 0.8);
    // read with the grade
    let g = f.ok("grade", json!({"op": "get", "clips": [cid(f.c[0])]}));
    let n = g["grades"][0]["nodes"].as_array().unwrap().iter().find(|n| n["label"] == "Skin").unwrap().clone();
    assert_eq!(n["shared"], "unlocked", "{n}");
}
/// Keyframes stand at the same distance from the heads of the clips; cuts, trims and moves of one clip change no picture of another.
#[test]
fn keyframes_are_shared_too() {
    let f = Film::new();
    // (a clip whose own time does not begin with its head)
    f.ok("trim", json!({"op": "ripple", "clip": cid(f.c[2]), "edge": "head", "delta": "5f"}));
    assert_ne!(f.clip(f.c[2]).key_origin, f.clip(f.c[0]).key_origin);
    f.shared();
    // (set in that clip, they stand at the same distance from the heads of the others)
    let head = f.clip(f.c[2]).start.secs();
    for (t, v) in [(0.0, 0.0), (1.0, 1.0)] {
        f.ok("keyframe", json!({"op": "add", "target": f.addr(f.c[2]), "param": "exposure", "at": head + t, "value": v}));
    }
    let ramp: Vec<[f32; 3]> = (0..50).map(|i| f.pixel(f.c[4], i)).collect();
    assert!(far(ramp[0], ramp[12]) > 0.02 && far(ramp[12], ramp[25]) > 0.02 && ramp[25] == ramp[49]);
    for c in [f.c[0], f.c[1], f.c[2]] {
        for i in [0, 7, 12, 24, 25, 40] {
            assert_eq!(f.pixel(c, i), ramp[i as usize], "clip {c} frame {i}");
        }
    }
    let others = |f: &Film| [0, 5, 13, 30].map(|i| f.pixel(f.c[0], i));
    let was = others(&f);
    // cut: either half goes on as it was, and is the node still
    let before: Vec<_> = (0..50).map(|i| f.pixel(f.c[1], i)).collect();
    let at = f.clip(f.c[1]).start + FrameRate::new(25, 1).from_frame(10);
    f.ok("edit", json!({"op": "split", "clips": [cid(f.c[1])], "at": format!("{}s", at.secs())}));
    assert_eq!(others(&f), was, "the cut changed another clip");
    let p = f.app.project();
    let s = p.seq(f.film).unwrap();
    let halves: Vec<Id> = s.video.iter().flat_map(|t| &t.clips).filter(|c| c.start >= f.clip(f.c[1]).start && c.start < f.clip(f.c[2]).start).map(|c| c.id).collect();
    assert_eq!(halves.len(), 2);
    for i in 0..50 {
        let (h, k) = if i < 10 { (halves[0], i) } else { (halves[1], i - 10) };
        assert_eq!(f.pixel(h, k), before[i as usize], "frame {i} after the cut");
    }
    assert!(halves.iter().all(|h| f.node(*h).shared == f.node(f.c[0]).shared));
    // a trim of its head
    f.ok("trim", json!({"op": "ripple", "clip": cid(f.c[2]), "edge": "head", "delta": "5f"}));
    assert_eq!(others(&f), was, "the trim changed another clip");
    assert_eq!(f.pixel(f.c[2], 0), before[5]);
    // a change of the keys in the trimmed one is one in all
    f.ok("keyframe", json!({"op": "clear", "target": f.addr(f.c[2]), "param": "exposure"}));
    f.set(f.c[2], json!({"exposure": 0.3}));
    assert!([f.c[0], f.c[4], halves[0], halves[1]].iter().all(|c| f.pixel(*c, 1) == f.pixel(f.c[2], 1)));
    f.valid();
}
/// What comes joins, whatever it was: copies of clips, applied grades, pasted nodes. What is kept outside of the clips is not linked.
#[test]
fn copies_join_and_stills_do_not() {
    let f = Film::new();
    f.shared();
    f.set(f.c[0], json!({"exposure": 0.5}));
    f.ok("still", json!({"op": "grab", "clip": cid(f.c[0]), "name": "Then"}));
    let then = f.pixel(f.c[0], 0);
    f.ok("grade", json!({"op": "save", "clip": cid(f.c[0]), "name": "Saved shared"}));
    // a copied node, kept for later, is the node of now when it is pasted
    f.ok("grade_node", json!({"op": "copy", "clip": cid(f.c[0]), "nodes": [f.node(f.c[0]).id]}));
    f.set(f.c[1], json!({"exposure": 1.2}));
    f.ok("grade_node", json!({"op": "paste", "clip": cid(f.c[3])}));
    assert_eq!((f.f(f.c[3], "exposure"), f.f(f.c[0], "exposure")), (1.2, 1.2));
    f.ok("grade", json!({"op": "copy", "clip": cid(f.c[2])}));
    f.ok("grade", json!({"op": "apply", "clips": [cid(f.c[5])], "timeline": f.tl(f.c[5])}));
    let o = f.ok("timeline", json!({"op": "duplicate", "timeline": f.tl(f.c[0]), "name": "Copy"}));
    let copy = num(&o["timeline"]);
    let third = f.app.project().seq(copy).unwrap().video[0].clips[2].id;
    f.set(third, json!({"exposure": -0.4}));
    assert!([0, 1, 2, 3, 4, 5].iter().all(|i| f.f(f.c[*i], "exposure") == -0.4));
    f.valid();
    // the still is the picture it was
    let id = f.ok("still", json!({"op": "list"}))["stills"][0]["id"].clone();
    f.ok("still", json!({"op": "apply", "id": id, "clips": [cid(f.c[1])]}));
    assert_eq!(f.pixel(f.c[1], 0), then);
    assert!(f.clip(f.c[1]).grade.as_ref().unwrap().nodes.iter().all(|n| n.shared.is_empty()));
    let saved = f.ok("grade", json!({"op": "saved"}));
    let path = saved["grades"].as_array().or(saved["saved"].as_array()).unwrap().iter().find(|g| g["name"].as_str().is_some_and(|n| n.starts_with("Saved shared"))).unwrap()["path"].as_str().unwrap().to_string();
    assert!(!std::fs::read_to_string(&path).unwrap().contains("\"shared\""));
    f.ok("grade", json!({"op": "load", "path": path, "clips": [cid(f.c[2])]}));
    assert_eq!(f.pixel(f.c[2], 0), then);
    f.ok("grade", json!({"op": "saved_remove", "path": path}));
    // a group: the node comes as it is and is the group's own
    let g = f.ok("grade_group", json!({"op": "add", "clips": [cid(f.c[0])], "name": "G"}))["group"].as_str().unwrap().to_string();
    f.ok("grade_group", json!({"op": "grade", "group": g, "side": "after"}));
    f.ok("grade_node", json!({"op": "copy", "clip": cid(f.c[3]), "nodes": [f.node(f.c[3]).id]}));
    f.ok("grade_node", json!({"op": "paste", "clip": g}));
    let p = f.app.project();
    assert!(p.groups.iter().flat_map(|g| g.graphs()).flat_map(|g| &g.nodes).all(|n| n.shared.is_empty()));
    assert!(p.groups.iter().flat_map(|g| g.graphs()).any(|g| g.nodes.len() == 2));
}
/// What cannot be shared is refused with the reason.
#[test]
fn what_is_refused_says_why() {
    let f = Film::new();
    let c = cid(f.c[0]);
    let e = f.no("grade_node", json!({"op": "share", "clip": c, "node": 1}));
    assert!(e.contains("no node") || e.contains("no grade"), "{e}");
    let first = f.ok("grade_node", json!({"op": "add", "clip": c}))["address"].as_str().unwrap().to_string();
    let mix = f.ok("grade_node", json!({"op": "add", "clip": c, "connect": "parallel"}));
    let _ = mix;
    let p = f.app.project();
    let m = p.seq(f.film).unwrap().clip(f.c[0]).unwrap().grade.as_ref().unwrap().nodes.iter().find(|n| n.kind == NodeType::Parallel).unwrap().id;
    let e = f.no("grade_node", json!({"op": "share", "node": format!("node:{}/{m}", f.c[0])}));
    assert!(e.contains("mixes") && e.contains("correctors"), "{e}");
    // a node of a group
    let g = f.ok("grade_group", json!({"op": "add", "clips": [cid(f.c[1])], "name": "G"}))["group"].as_str().unwrap().to_string();
    let n = f.ok("grade_group", json!({"op": "grade", "group": g, "side": "after"}))["nodes"][0].as_str().unwrap().to_string();
    let e = f.no("grade_node", json!({"op": "share", "node": n}));
    assert!(e.contains("group"), "{e}");
    // a locked track
    let e = {
        f.ok("grade_node", json!({"op": "share", "node": first}));
        let t = f.app.project().seq(f.film).unwrap().video[0].id;
        f.ok("track", json!({"op": "set", "track": format!("track:{t}"), "values": {"locked": true}}));
        let e = f.no("grade_node", json!({"op": "share", "node": first, "clips": [cid(f.c[2])]}));
        f.ok("track", json!({"op": "set", "track": format!("track:{t}"), "values": {"locked": false}}));
        e
    };
    assert!(e.contains("locked") && e.contains("track"), "{e}");
    // a parameter that is linked to something of its clip
    let e = f.no("param_set", json!({"target": first, "values": {"exposure": {"link": "clip.opacity"}}}));
    let _ = e;
    for a in [json!({"op": "share", "shared": "Nobody", "clips": [c]}), json!({"op": "uses", "shared": "Nobody"})] {
        let e = f.no("grade_node", a);
        assert!(e.contains("'Nobody'") && e.contains("Shared 1"), "{e}");
    }
}
/// A timeline of another size: what counts pixels is fitted, what does not is the same.
#[test]
fn another_frame_size() {
    let f = Film::sized([256, 144]);
    f.ok("grade_node", json!({"op": "add", "clip": cid(f.c[0]), "label": "Soft"}));
    f.ok("param_set", json!({"target": f.addr(f.c[0]), "values": {"blur": 4.0}}));
    f.ok("grade_node", json!({"op": "share", "node": f.addr(f.c[0]), "clips": [cid(f.c[1])]}));
    f.ok("grade_node", json!({"op": "share", "shared": "Soft", "clips": [cid(f.c[4])], "timeline": f.tl(f.c[4])}));
    let r = |c: Id| {
        let n = f.node(c);
        n.params.value(n.schema(), "blur", Time::ZERO)[0]
    };
    assert_eq!((r(f.c[0]), r(f.c[1]), r(f.c[4])), (4.0, 4.0, 8.0));
    f.set(f.c[4], json!({"blur": 10.0}));
    assert_eq!((r(f.c[0]), r(f.c[1]), r(f.c[4])), (5.0, 5.0, 10.0));
    // the size of one timeline changes: its own values follow, the others stay
    f.ok("timeline", json!({"op": "settings", "timeline": f.tl(f.c[4]), "values": {"size": [512, 288]}}));
    assert_eq!((r(f.c[0]), r(f.c[1]), r(f.c[4])), (5.0, 5.0, 20.0));
    f.set(f.c[0], json!({"blur": 2.0}));
    assert_eq!((r(f.c[0]), r(f.c[1]), r(f.c[4])), (2.0, 2.0, 8.0));
}
/// The file keeps it.
#[test]
fn it_is_in_the_file() {
    let f = Film::new();
    f.shared();
    f.set(f.c[0], json!({"exposure": 0.5}));
    f.ok("grade_node", json!({"op": "lock", "node": f.addr(f.c[0])}));
    let p = f.app.project();
    let text = serde_json::to_string(&*p).unwrap();
    let q: Project = serde_json::from_str(&text).unwrap();
    assert_eq!(q.sequences, p.sequences);
    // and a node of a clip's own has nothing of it
    let plain = serde_json::to_value(Node::default()).unwrap();
    assert!(["shared", "shared_at", "locked"].iter().all(|k| plain.get(k).is_none()), "{plain}");
}
