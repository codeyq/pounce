//! Gate V-6, run 11: another frame of the same shape moves clips with it, and their grade windows cover what they covered: nothing is said of them. What is
//! moved by itself, and frames of another shape, are said as before.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::sync::Arc;

fn ok(app: &App, tool: &str, a: Value) -> Value {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:alice", ..Ctx::none() }, tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
struct Rng(u64);
impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
    fn f(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.below(1000) as f64 / 1000.0
    }
}
/// A colour bar picture on V1 and a compound on V2, each with a window whose node is bright; `film` is the timeline that is resized, `outer` shows it.
struct Rig {
    app: Arc<App>,
    film: String,
    outer: String,
    clips: Vec<String>,
    shown: String,
    _home: Home,
}
fn rig() -> Rig {
    let _home = Home::new();
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "w", "rate": "25", "discard": true}));
    ok(&app, "timeline", json!({"op": "create", "name": "film", "rate": "25", "size": [1920, 1080], "video_tracks": 3}));
    let film = format!("timeline:{}", app.project().active_sequence);
    let mut clips = vec![];
    for t in ["V1", "V2"] {
        let o = ok(&app, "place", json!({"source": {"kind": "generator", "generator": "color_checker", "duration": 2}, "mode": "overwrite", "at": 0, "track": t}));
        clips.push(o["video"][0].as_str().unwrap().to_string());
    }
    ok(&app, "timeline", json!({"op": "create", "name": "outer", "rate": "25", "size": [1280, 720]}));
    let outer = format!("timeline:{}", app.project().active_sequence);
    let o = ok(&app, "place", json!({"source": {"kind": "compound", "timeline": film, "duration": 2}, "mode": "overwrite", "at": 0, "track": "V1"}));
    let shown = o["video"][0].as_str().unwrap().to_string();
    for (c, t) in clips.iter().map(|c| (c, &film)).chain([(&shown, &outer)]) {
        ok(&app, "timeline", json!({"op": "activate", "timeline": t}));
        ok(&app, "grade_node", json!({"op": "window_add", "clip": c, "shape": "circle", "values": {"center": [0.4, 0.5], "size": [0.2, 0.25]}}));
        let n = node(&app, c);
        ok(&app, "param_set", json!({"target": n, "values": {"exposure": 1.0}}));
    }
    ok(&app, "timeline", json!({"op": "activate", "timeline": film}));
    Rig { app, film, outer, clips, shown, _home }
}
fn node(app: &App, clip: &str) -> String {
    let id: Id = clip[5..].parse().unwrap();
    let p = app.project();
    let c = p.sequences.values().find_map(|s| s.clip(id)).unwrap();
    format!("node:{id}/{}", c.grade.as_ref().unwrap().nodes.iter().find(|n| !n.windows.is_empty()).unwrap().id)
}
fn window(app: &App, clip: &str) -> String {
    let id: Id = clip[5..].parse().unwrap();
    let p = app.project();
    format!("window:{}", p.sequences.values().find_map(|s| s.clip(id)).unwrap().grade.as_ref().unwrap().nodes.iter().flat_map(|n| &n.windows).next().unwrap().id)
}
fn said(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|w| w.contains("grade windows")).map(String::from).collect()
}
fn look(app: &App, timeline: &str) -> Vec<f64> {
    let o = ok(app, "frame_get", json!({"op": "frame", "at": 0.6, "timeline": timeline, "width": 1280, "format": "png", "stats": true}));
    fn numbers(v: &Value, out: &mut Vec<f64>) {
        match v {
            Value::Number(n) => out.push(n.as_f64().unwrap()),
            Value::Array(a) => a.iter().for_each(|v| numbers(v, out)),
            Value::Object(m) => m.iter().filter(|x| ["luma", "r", "g", "b", "mean"].contains(&x.0.as_str())).for_each(|x| numbers(x.1, out)),
            _ => {}
        }
    }
    let mut out = vec![];
    let s = o.get("stats").or(o["frames"].get(0).and_then(|f| f.get("stats"))).cloned().unwrap_or_else(|| panic!("{o}"));
    numbers(&s, &mut out);
    assert!(!out.is_empty(), "{s}");
    out
}
#[test]
fn the_same_shape_says_nothing_of_windows() {
    let r = rig();
    let app = &r.app;
    let mut rng = Rng(0x51_7c_c1_b7_27_22_0a_95);
    let mut bad: Vec<String> = vec![];
    let (mut moved, mut far) = (0, 0.0f64);
    for step in 0..36 {
        // where the clips are, what of it has keys, how their windows are
        let mut steps = 0;
        for c in r.clips.iter().chain([&r.shown]) {
            let pair = |rng: &mut Rng, a: f64, b: f64| json!([rng.f(a, b), rng.f(a, b)]);
            let mut v = json!({"position": pair(&mut rng, -200.0, 200.0), "zoom": pair(&mut rng, 0.5, 1.6), "rotation": rng.f(-40.0, 40.0), "anchor": pair(&mut rng, -100.0, 100.0)});
            match rng.below(5) {
                0 => v["flip_h"] = json!(true),
                1 => v["pitch"] = json!(rng.f(-20.0, 20.0)),
                2 => v["position"] = json!({"keys": [{"t": 0, "v": pair(&mut rng, -100.0, 100.0)}, {"t": 1, "v": pair(&mut rng, -100.0, 100.0)}]}),
                3 => v["zoom"] = json!({"keys": [{"t": 0, "v": [1, 1]}, {"t": 1, "v": pair(&mut rng, 0.6, 1.4)}]}),
                _ => {}
            }
            let tl = if c == &r.shown { &r.outer } else { &r.film };
            ok(app, "param_set", json!({"target": c, "values": v, "timeline": tl}));
            let w = match rng.below(3) {
                0 => json!({"center": {"keys": [{"t": 0, "v": [0.2, 0.3]}, {"t": 1, "v": [0.7, 0.6]}]}}),
                1 => json!({"rotation": rng.f(0.0, 90.0), "softness": [0.1, 0.1, 0.1, 0.1]}),
                _ => json!({"center": pair(&mut rng, 0.2, 0.8)}),
            };
            ok(app, "param_set", json!({"target": window(app, c), "values": w, "timeline": tl}));
            steps += 2;
        }
        let (one, two) = (look(app, &r.film), look(app, &r.outer));
        let before = app.project();
        let size = [[3840, 2160], [1280, 720], [960, 540], [640, 360], [2560, 1440]][rng.below(5) as usize];
        let (tool, a) = match step % 4 {
            0 => ("param_set", json!({"target": r.film, "values": {"size": size}})),
            1 => ("project_settings", json!({"op": "set", "values": {"timeline_size": size}})),
            2 => ("batch", json!({"ops": [{"tool": "param_set", "args": {"target": r.film, "values": {"size": size}}}, {"tool": "timeline", "args": {"op": "rename", "timeline": r.film, "name": "x"}}]})),
            _ => ("param_set", json!({"target": r.film, "values": {"size": size}, "dry_run": true})),
        };
        let o = ok(app, tool, a.clone());
        bad.extend(said(&o).into_iter().map(|w| format!("{tool} {a}: {w}")));
        if step % 4 != 3 {
            // the picture is the same, which is why nothing is said
            for (x, y, what) in [(&one, look(app, &r.film), "film"), (&two, look(app, &r.outer), "outer")] {
                let d = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
                far = far.max(d);
                assert!(x.len() == y.len() && d < 0.01, "{tool} {a}: {what} differs by {d}: {x:?} {y:?}");
            }
            app.engine.doc.undo();
            // the same, and a clip that is moved beside it: that is said, and no more than that
            let c = &r.clips[0];
            let o = ok(app, "batch", json!({"ops": [{"tool": "param_set", "args": {"target": r.film, "values": {"size": size}}}, {"tool": "param_set", "args": {"target": c, "values": {"position": [77, 33]}}}]}));
            let w = said(&o);
            let fits = w.len() == 1 && w[0].contains(c.as_str()) && w[0].contains("changed in position,");
            bad.extend((!fits).then(|| format!("{size:?} and a move: {w:?}")));
            moved += fits as usize;
            app.engine.doc.undo();
        }
        assert!(*app.project() == *before);
        // another shape is another thing: the windows follow, or are named
        let o = ok(app, "param_set", json!({"target": r.film, "values": {"size": [1080, 1920]}}));
        bad.extend(said(&o).into_iter().filter(|w| !w.contains("the shape of the frame") && !w.contains(r.shown.as_str())).map(|w| format!("another shape: {w}")));
        app.engine.doc.undo();
        for _ in 0..steps {
            app.engine.doc.undo();
        }
    }
    assert!(bad.is_empty(), "{}: {:#?}", bad.len(), &bad[..bad.len().min(8)]);
    assert!(moved > 20, "{moved} moves were said; the pictures differ by {far} at most");
}
