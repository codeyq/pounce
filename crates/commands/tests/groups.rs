//! Gate V-6, run 14 (target/scratch/review14-agent/agent-use-14.md), N2: a group is a thing of the project. What uses it is said where it matters: in the list, in
//! the answer to a change of its grade, its name and its clips, when a timeline or clips are copied; and a timeline can have groups of its own.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn as_(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
#[track_caller]
fn ok(app: &App, tool: &str, a: Value) -> Value {
    as_(app, "agent:alice", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
#[track_caller]
fn no(app: &App, tool: &str, a: Value) -> String {
    match as_(app, "agent:alice", tool, a.clone()) {
        Ok(o) => panic!("{tool} {a}: {o}"),
        Err(e) => format!("{e:#}"),
    }
}
fn said(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}
#[track_caller]
fn says(o: &Value, words: &[&str]) {
    assert!(said(o).iter().any(|w| words.iter().all(|x| w.contains(x))), "{words:?} in {:?}", said(o));
}
struct Film {
    app: Arc<App>,
    /// Three clips, all in a group with a node after their own.
    clips: Vec<String>,
    film: String,
    group: String,
    node: String,
}
impl Film {
    fn new() -> Film {
        let app = App::new(Engine::new());
        let film = ok(&app, "timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [128, 72]}))["timeline"].as_str().unwrap().to_string();
        let clips: Vec<String> =
            (0..3).map(|_| ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s", "params": {"color": [0.4, 0.3, 0.2, 1.0]}}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()).collect();
        let group = ok(&app, "grade_group", json!({"op": "add", "clips": clips, "name": "Look"}))["group"].as_str().unwrap().to_string();
        let node = ok(&app, "grade_group", json!({"op": "grade", "group": group, "side": "after"}))["nodes"][0].as_str().unwrap().to_string();
        let o = ok(&app, "param_set", json!({"target": node, "values": {"exposure": 0.5}}));
        assert!(o["shown_in"].is_null() && said(&o).is_empty(), "only the film has it: {o}");
        Film { app, clips, film, group, node }
    }
    fn pixel(&self, timeline: &str) -> [f32; 3] {
        let p = self.app.project();
        let s = p.seq(timeline.trim_start_matches("timeline:").parse().unwrap()).unwrap().clone();
        let i = self.app.engine.picture(&pn_render::Plan::build(&p, &s, Time::ZERO, &pn_render::RenderOpts::new(16, 9))).unwrap().image;
        let q = i.px[16 * 4 + 8];
        [q[0], q[1], q[2]]
    }
    fn of(&self, timeline: &str) -> Vec<(String, Id)> {
        let p = self.app.project();
        let s = p.seq(timeline.trim_start_matches("timeline:").parse().unwrap()).unwrap();
        s.video.iter().flat_map(|t| &t.clips).map(|c| (format!("clip:{}", c.id), c.group)).collect()
    }
}
fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum()
}
/// The film of the report: a vertical version is made, its look is changed, and the film changes with it.
#[test]
fn a_copy_of_a_timeline_shares_the_groups_and_that_is_said() {
    let f = Film::new();
    let app = &f.app;
    let dry = ok(app, "timeline", json!({"op": "duplicate", "timeline": f.film, "name": "Vertical", "dry_run": true}));
    let o = ok(app, "timeline", json!({"op": "duplicate", "timeline": f.film, "name": "Vertical"}));
    let copy = o["timeline"].as_str().unwrap().to_string();
    for o in [&dry, &o] {
        says(o, &["3 clips in 'Vertical'", "share group:", "'Look'", "3 clips in 'Film' (timeline:", "op=split"]);
        let s = &o["shown_in"][0];
        assert!(s["timeline"] == f.film.as_str() && s["name"] == "Film" && s["group"] == f.group.as_str() && s["clips"] == json!(f.clips) && o["shown_in"].as_array().unwrap().len() == 1, "{o}");
    }
    // who has it, in every timeline, whichever is open
    for open in [&f.film, &copy] {
        ok(app, "timeline", json!({"op": "activate", "timeline": open}));
        let l = ok(app, "grade_group", json!({"op": "list"}));
        let g = &l["groups"][0];
        let u = g["used_in"].as_array().unwrap();
        assert!(u.len() == 2 && u[0]["timeline"] == f.film.as_str() && u[0]["clips"] == json!(f.clips) && u[1]["name"] == "Vertical" && u[1]["clips"].as_array().unwrap().len() == 3, "{l}");
        assert_eq!(g["clips"], json!(f.of(open).iter().map(|c| &c.0).collect::<Vec<_>>()), "those of the timeline that is asked about: {l}");
    }
    let x = ok(app, "grade", json!({"op": "get", "clip": f.of(&copy)[0].0, "timeline": copy}));
    assert_eq!(x["grades"][0]["group"]["shared_with"], json!([{"timeline": f.film, "name": "Film", "clips": 3}, {"timeline": copy, "name": "Vertical", "clips": 2}]), "{x}");
    // the look of the copy: the film changes, and every way to it says so
    let was = f.pixel(&f.film);
    let id = f.node.trim_start_matches("node:").split('/').nth(1).unwrap().to_string();
    let changes: Vec<(&str, Value)> = vec![
        ("param_set", json!({"target": f.node, "values": {"exposure": -0.5, "temp": -30}})),
        ("grade_node", json!({"op": "set", "clip": f.group, "node": id, "values": {"saturation": 0.8}})),
        ("grade_node", json!({"op": "window_add", "clip": f.group, "node": id, "shape": "circle"})),
        ("grade", json!({"op": "set_curve", "targets": [f.node], "curve": "y", "points": [[0, 0.02], [1, 0.9]]})),
        ("batch", json!({"ops": [{"tool": "param_set", "args": {"target": f.node, "values": {"tint": 12}}}, {"tool": "marker", "args": {"op": "add", "at": 0}}]})),
        ("lut", json!({"op": "apply", "lut": "builtin:teal_orange", "targets": [f.node]})),
    ];
    for (tool, a) in changes {
        let mut d = a.clone();
        d["dry_run"] = json!(true);
        for a in [d, a] {
            let o = match as_(app, "agent:alice", tool, a.clone()) {
                Ok(o) => o,
                // (looks have other names)
                Err(e) if tool == "lut" => {
                    let l = ok(app, "lut", json!({"op": "list"}))["looks"][0]["lut"].clone();
                    let mut a = a.clone();
                    a["lut"] = l;
                    let _ = e;
                    ok(app, tool, a)
                }
                Err(e) => panic!("{tool} {a}: {e:#}"),
            };
            says(&o, &["'Look' grades 3 clips in 'Film'", "changed as well", "op=split"]);
            let s = &o["shown_in"];
            assert!(s.as_array().unwrap().len() == 1 && s[0]["timeline"] == f.film.as_str() && s[0]["clips"].as_array().unwrap().len() == 3 && s[0]["why"] == "its group's grade was changed", "{tool}: {o}");
        }
    }
    assert!(far(was, f.pixel(&f.film)) > 0.02, "the film is another one now");
    // its name
    let o = ok(app, "grade_group", json!({"op": "rename", "group": f.group, "name": "Night"}));
    assert!(o["shown_in"][0]["timeline"] == f.film.as_str() && o["shown_in"][0]["why"] == "its group is called otherwise now" && said(&o).is_empty(), "{o}");
    // nothing more is found than before
    let v = ok(app, "project", json!({"op": "validate"}));
    assert!(v["ok"] == true && v["findings"].as_array().unwrap().iter().all(|x| !x.to_string().contains("group")), "{v}");
    // a person sees what is shown
    let o = as_(app, "person", "param_set", json!({"target": f.node, "values": {"exposure": 0.1}})).unwrap();
    assert!(o["shown_in"].is_null() && said(&o).is_empty(), "{o}");
}
/// A timeline gets groups of its own: the pictures stay, and what is changed from then on stays in it.
#[test]
fn a_timeline_gets_groups_of_its_own() {
    let f = Film::new();
    let app = &f.app;
    ok(app, "grade_node", json!({"op": "window_add", "clip": f.group, "node": f.node.split('/').nth(1).unwrap(), "shape": "circle"}));
    let other = ok(app, "grade_group", json!({"op": "add", "clips": [f.clips[2]], "name": "Other"}))["group"].as_str().unwrap().to_string();
    let copy = ok(app, "timeline", json!({"op": "duplicate", "timeline": f.film, "name": "Vertical"}))["timeline"].as_str().unwrap().to_string();
    let (film, vert) = (f.pixel(&f.film), f.pixel(&copy));
    assert!(far(film, vert) < 1e-3);
    // two groups cannot have one name
    assert!(no(app, "grade_group", json!({"op": "split", "timeline": copy, "name": "x"})).contains("2 groups"), "{:?}", f.of(&copy));
    let before = serde_json::to_string(&*app.project()).unwrap();
    let dry = ok(app, "grade_group", json!({"op": "split", "timeline": copy, "dry_run": true}));
    assert!(dry["split"].as_array().unwrap().len() == 2 && serde_json::to_string(&*app.project()).unwrap() == before, "{dry}");
    let o = ok(app, "grade_group", json!({"op": "split", "timeline": copy}));
    let v = o["split"].as_array().unwrap();
    assert!(v.len() == 2 && v[0]["of"] == f.group.as_str() && v[0]["name"] == "Look 2" && v[0]["clips"].as_array().unwrap().len() == 2 && v[1]["of"] == other.as_str() && v[1]["name"] == "Other 2", "{o}");
    assert!(said(&o).is_empty() && o["shown_in"].is_null(), "the look is the same: {o}");
    let node = v[0]["after"][0].as_str().unwrap().to_string();
    assert!(node.starts_with(&format!("node:{}/", v[0]["group"].as_str().unwrap().trim_start_matches("group:"))) && node != f.node && v[0]["before"] == json!([]), "{o}");
    let last = |n: &str| n.rsplit('/').next().unwrap().to_string();
    assert_ne!(last(&node), last(&f.node), "nodes of its own");
    let windows: Vec<Id> = app.project().groups.iter().flat_map(|g| g.post.iter()).flat_map(|g| &g.nodes).flat_map(|n| &n.windows).map(|w| w.id).collect();
    assert!(windows.len() == 2 && windows[0] != windows[1], "{windows:?}");
    assert!(far(f.pixel(&copy), vert) < 1e-3 && far(f.pixel(&f.film), film) < 1e-3);
    // from now on it is the copy's alone
    let o = ok(app, "param_set", json!({"target": node, "values": {"exposure": -1}}));
    assert!(o["shown_in"].as_array().unwrap().len() == 1 && o["shown_in"][0]["name"] == "Vertical" && said(&o).is_empty(), "{o}");
    let o = ok(app, "param_set", json!({"target": node, "values": {"exposure": -1.1}, "timeline": copy}));
    assert!(o["shown_in"].is_null() && said(&o).is_empty(), "{o}");
    assert!(far(f.pixel(&copy), vert) > 0.05 && far(f.pixel(&f.film), film) < 1e-3);
    let e = no(app, "grade_group", json!({"op": "split", "timeline": copy}));
    assert!(e.contains("theirs alone already"), "{e}");
    // some clips of a timeline, with a name
    let o = ok(app, "grade_group", json!({"op": "split", "timeline": f.film, "clips": [f.clips[0]], "name": "Opening"}));
    assert!(o["split"][0]["name"] == "Opening" && o["split"][0]["clips"] == json!([f.clips[0]]), "{o}");
    let g: Vec<Id> = f.of(&f.film).iter().map(|x| x.1).collect();
    assert!(g[0] != g[1] && format!("group:{}", g[1]) == f.group, "{g:?}");
    // all of them or none: a clip on a locked track
    let t = ok(app, "timeline_get", json!({"timeline": f.film}));
    let _ = t;
    let track = app.project().seq(f.film.trim_start_matches("timeline:").parse().unwrap()).unwrap().video[0].id;
    let third = ok(app, "timeline", json!({"op": "duplicate", "timeline": f.film, "name": "Third"}));
    assert!(!said(&third).is_empty());
    let o = ok(app, "grade_group", json!({"op": "split", "timeline": third["timeline"], "group": f.group}));
    assert!(o["split"].as_array().unwrap().len() == 1 && o["split"][0]["name"] == "Look 3", "{o}");
    ok(app, "track", json!({"op": "set", "track": format!("track:{track}"), "values": {"locked": true}, "timeline": f.film}));
    let before = serde_json::to_string(&*app.project()).unwrap();
    assert!(no(app, "grade_group", json!({"op": "split", "timeline": f.film})).contains("locked"));
    assert_eq!(serde_json::to_string(&*app.project()).unwrap(), before);
    for (a, why) in [(json!({"op": "split", "timeline": copy, "group": "group:99999"}), "no group:99999"), (json!({"op": "split", "timeline": copy, "group": other}), "no clip of these is in"), (json!({"op": "split", "clips": ["clip:99999"]}), "99999")] {
        let e = no(app, "grade_group", a);
        assert!(e.contains(why), "{e}");
    }
}
/// A clip that goes from one group to another, into one, out of one: its look changes, and with which values is said.
#[test]
fn a_clip_that_changes_its_group_changes_its_look() {
    let f = Film::new();
    let app = &f.app;
    // into a new one without a grade
    let o = ok(app, "grade_group", json!({"op": "add", "clips": [f.clips[0]], "name": "Other"}));
    let other = o["group"].as_str().unwrap().to_string();
    says(&o, &[&f.clips[0], "leaves", "'Look' (after: exposure 0.5", "for", "'Other' (no grade yet)", "its look changes"]);
    let n = ok(app, "grade_group", json!({"op": "grade", "group": other, "side": "before"}))["nodes"][0].as_str().unwrap().to_string();
    ok(app, "param_set", json!({"target": n, "values": {"saturation": 0.5, "temp": 20}}));
    // two at once into one that has a grade
    let o = ok(app, "grade_group", json!({"op": "add", "clips": [f.clips[1], f.clips[2]], "group": other, "dry_run": true}));
    says(&o, &["and 1 more leave", "'Look' (after: exposure 0.5", "'Other' (before: ", "saturation 0.5", "temp 20", "their looks change"]);
    // out of it: the last one takes the group with it
    let o = ok(app, "grade_group", json!({"op": "remove", "clips": [f.clips[0]]}));
    says(&o, &[&f.clips[0], "leaves", "'Other' (before: ", "gone with its grade", "its look changes"]);
    // and into one by itself
    let o = ok(app, "grade_group", json!({"op": "add", "clips": [f.clips[0]], "group": f.group}));
    says(&o, &[&f.clips[0], "is graded by", "'Look' too (after: exposure 0.5", "its look changes"]);
    // where nothing changes, nothing is said
    let o = ok(app, "grade_group", json!({"op": "add", "clips": [f.clips[0]], "group": f.group}));
    assert!(said(&o).is_empty(), "{o}");
    let (a, b) = (f.clips[0].clone(), f.clips[1].clone());
    ok(app, "grade_group", json!({"op": "remove", "clips": [a, b]}));
    let o = ok(app, "grade_group", json!({"op": "add", "clips": [a], "name": "Empty"}));
    assert!(said(&o).is_empty() && o["shown_in"].is_null(), "a group without a grade: {o}");
}
/// Copies of clips in another timeline are in the group too: paste, a move into a compound, a copy within the timeline.
#[test]
fn copies_in_another_timeline_share_the_group() {
    let f = Film::new();
    let app = &f.app;
    let t2 = ok(app, "timeline", json!({"op": "create", "name": "Trailer", "rate": "25", "size": [128, 72]}))["timeline"].as_str().unwrap().to_string();
    ok(app, "timeline", json!({"op": "activate", "timeline": f.film}));
    ok(app, "edit", json!({"op": "copy", "clips": [f.clips[0]], "timeline": f.film}));
    // in its own timeline that is nothing new
    let o = ok(app, "edit", json!({"op": "duplicate", "clips": [f.clips[0]], "dt": "10s", "timeline": f.film}));
    assert!(o["shown_in"].is_null() && !said(&o).iter().any(|w| w.contains("group")), "{o}");
    let o = ok(app, "edit", json!({"op": "paste", "at": 0, "timeline": t2}));
    says(&o, &["in 'Trailer'", "shares group:", "'Look'", "4 clips in 'Film'", "op=split"]);
    assert!(o["shown_in"][0]["timeline"] == f.film.as_str() && o["shown_in"][0]["why"] == "it is in the same group", "{o}");
    let o = ok(app, "edit", json!({"op": "duplicate", "clips": [f.clips[0]], "dt": "20s", "timeline": f.film}));
    assert!(o["shown_in"].is_null() && !said(&o).iter().any(|w| w.contains("group")), "it was shared before: {o}");
    let c2 = f.of(&t2)[0].0.clone();
    // one more of a timeline that has the group already
    let more = ok(app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1s"}, "mode": "append", "timeline": t2}))["video"][0].clone();
    let o = ok(app, "grade_group", json!({"op": "add", "clips": [more], "group": f.group, "timeline": t2}));
    says(&o, &["in 'Trailer'", "shares group:", "5 clips in 'Film'"]);
    ok(app, "edit", json!({"op": "delete", "clips": [more], "timeline": t2}));
    // put into a group that another timeline has
    ok(app, "grade_group", json!({"op": "remove", "clips": [c2], "timeline": t2}));
    let o = ok(app, "grade_group", json!({"op": "add", "clips": [c2], "group": f.group, "timeline": t2}));
    says(&o, &["shares group:", "5 clips in 'Film'"]);
    assert_eq!(o["shown_in"][0]["timeline"], f.film.as_str(), "{o}");
    ok(app, "grade_group", json!({"op": "split", "timeline": t2}));
    // clips that move into a compound are in their group as before
    let o = ok(app, "compound", json!({"op": "create", "clips": [f.clips[1]], "name": "inner", "timeline": f.film}));
    assert!(!said(&o).iter().any(|w| w.contains("share")), "{o}");
    // and a change of the group tells of the inside too
    let o = ok(app, "param_set", json!({"target": f.node, "values": {"exposure": 0.7}, "timeline": f.film}));
    says(&o, &["grades 1 clip in 'inner'"]);
    // many clips are counted
    let many: Vec<Value> = (0..30).map(|_| json!({"tool": "place", "args": {"source": {"kind": "generator", "generator": "solid", "duration": "1s"}, "mode": "append", "timeline": t2}})).collect();
    ok(app, "batch", json!({"ops": many}));
    let all: Vec<String> = f.of(&t2).into_iter().map(|c| c.0).collect();
    let o = ok(app, "grade_group", json!({"op": "add", "clips": all, "group": f.group, "timeline": t2}));
    assert!(said(&o).iter().any(|w| w.contains("31 clips in 'Trailer'") || w.contains("and 29 more") || w.contains("and 30 more")), "{o}");
    let o = ok(app, "param_set", json!({"target": f.node, "values": {"exposure": 0.8}, "timeline": f.film}));
    let t = o["shown_in"].as_array().unwrap().iter().find(|x| x["timeline"] == t2.as_str()).unwrap();
    assert!(t["of"].as_u64() >= Some(30) && t["clips"].as_array().unwrap().len() == 24, "{t}");
}
// ------------------------------------------------------------------ color-groups: collapse, versions, a change that goes to a group
/// The whole picture of the film at a time.
fn picture(f: &Film, t: f64) -> Vec<[f32; 4]> {
    let p = f.app.project();
    let s = p.seq(f.film.trim_start_matches("timeline:").parse().unwrap()).unwrap().clone();
    f.app.engine.picture(&pn_render::Plan::build(&p, &s, Time::from_secs(t), &pn_render::RenderOpts::new(64, 36))).unwrap().image.px
}
fn clip(f: &Film, i: usize) -> ClipRef {
    let id: Id = f.clips[i].trim_start_matches("clip:").parse().unwrap();
    f.app.project().sequences.values().find_map(|s| s.clip(id).cloned()).unwrap()
}
/// A group with everything before and after the clips: a window, keyframes, a curve, two nodes beside each other; clips with grades of their own.
fn rich() -> Film {
    let f = Film::new();
    let app = &f.app;
    let before = ok(app, "grade_group", json!({"op": "grade", "group": f.group, "side": "before"}))["nodes"][0].as_str().unwrap().to_string();
    ok(app, "param_set", json!({"target": before, "values": {"contrast": 1.4, "gain": {"r": 1.2}}}));
    ok(app, "grade", json!({"op": "set_curve", "targets": [before], "curve": "y", "points": [[0, 0], [0.4, 0.55], [1, 0.95]]}));
    ok(app, "grade_node", json!({"op": "window_add", "node": f.node, "shape": "circle", "values": {"center": [0.4, 0.5], "size": [0.3, 0.4]}}));
    // (its keyframes are those of every clip, from its head: a place on the timeline is that of the clip that lies there, see group_grades)
    ok(app, "keyframe", json!({"op": "add", "target": f.node, "param": "exposure", "at": 0.5, "value": 1}));
    ok(app, "param_set", json!({"target": f.node, "values": {"exposure": {"keys": [{"t": 0, "v": 0}, {"t": 1.5, "v": 1}]}}}));
    ok(app, "grade_node", json!({"op": "add", "clip": f.group, "node": f.node, "connect": "parallel"}));
    ok(app, "param_set", json!({"target": format!("node:{}/1", clip(&f, 0).id), "values": {"saturation": 0.4, "exposure": -0.3}}));
    ok(app, "grade", json!({"op": "look", "clips": [f.clips[0]], "lut": "builtin:teal_orange", "mix": 0.6}));
    ok(app, "keyframe", json!({"op": "add", "target": format!("node:{}/1", clip(&f, 1).id), "param": "hue", "at": 2.5, "value": 40.0}));
    ok(app, "keyframe", json!({"op": "add", "target": format!("node:{}/1", clip(&f, 1).id), "param": "hue", "at": 3.5, "value": -40.0}));
    f
}
const TIMES: [f64; 9] = [0.0, 0.5, 1.2, 1.96, 2.2, 3.0, 3.9, 4.4, 5.8];
#[test]
fn collapsed_clips_look_as_they_did() {
    let f = rich();
    let app = &f.app;
    // one of them has a camera transform of its own
    ok(app, "grade", json!({"op": "pipeline", "clips": [f.clips[1]], "mode": "bypass"}));
    // a second version of the first clip, that is not in use
    ok(app, "grade_version", json!({"op": "add", "clips": [f.clips[0]], "name": "warm"}));
    ok(app, "param_set", json!({"target": format!("node:{}/1", clip(&f, 0).id), "values": {"temp": 30.0}}));
    let warm: Vec<_> = TIMES.map(|t| picture(&f, t)).to_vec();
    ok(app, "grade_version", json!({"op": "select", "clips": [f.clips[0]], "index": 0}));
    let pipe = |i: usize| clip(&f, i).grade.as_ref().map(|g| g.pipeline.clone());
    let pipes = [pipe(0), pipe(1)];
    assert!(pipes[0] != pipes[1]);
    let was: Vec<_> = TIMES.map(|t| picture(&f, t)).to_vec();
    assert!(was[0] != warm[0] && was.windows(2).any(|w| w[0] != w[1]));
    let whole = app.project();
    let n = app.engine.doc.history().len();
    // one clip: the others stay in the group
    let o = ok(app, "grade_group", json!({"op": "collapse", "clips": [f.clips[0]]}));
    assert_eq!(o["collapsed"], json!([f.clips[0]]), "{o}");
    assert!(app.engine.doc.history().len() == n + 1 && clip(&f, 0).group == 0 && clip(&f, 1).group != 0);
    for (t, p) in TIMES.iter().zip(&was) {
        assert_eq!(&picture(&f, *t), p, "{t}");
    }
    // its other version too
    ok(app, "grade_version", json!({"op": "select", "clips": [f.clips[0]], "index": 1}));
    for (t, p) in TIMES.iter().zip(&warm) {
        assert_eq!(&picture(&f, *t), p, "{t}");
    }
    ok(app, "grade_version", json!({"op": "select", "clips": [f.clips[0]], "index": 0}));
    // its nodes are its own: a change of the group is no change of it
    ok(app, "param_set", json!({"target": f.node, "values": {"tint": 40.0}}));
    assert!(picture(&f, 0.5) == was[1] && picture(&f, 2.2) != was[4]);
    assert!(app.engine.doc.undo());
    // all of them, by the group: it is gone, everything is seen as it was
    let o = ok(app, "grade_group", json!({"op": "collapse", "group": f.group}));
    assert_eq!(o["collapsed"], json!([f.clips[1], f.clips[2]]), "{o}");
    assert!(app.project().groups.is_empty() && (0..3).all(|i| clip(&f, i).group == 0));
    assert!([pipe(0), pipe(1)] == pipes, "the camera transform of a clip is its own");
    for (t, p) in TIMES.iter().zip(&was) {
        assert_eq!(&picture(&f, *t), p, "{t}");
    }
    // ids are one's own
    let p = app.project();
    assert!(pn_model::validate::validate(&p).is_empty(), "{:?}", pn_model::validate::validate(&p));
    let ids: Vec<Id> = (0..3).flat_map(|i| clip(&f, i).grade.iter().flat_map(|g| g.nodes.iter().map(|n| n.id)).collect::<Vec<_>>()).collect();
    assert_eq!(ids.iter().collect::<std::collections::BTreeSet<_>>().len(), ids.len());
    while *app.project() != *whole {
        assert!(app.engine.doc.undo(), "undone, it is what it was");
    }
    // refused
    for (a, why) in [
        (json!({"op": "collapse", "group": "group:99999"}), "no group:99999"),
        (json!({"op": "collapse"}), "no clip of these is in a group"),
        (json!({"op": "collapse", "clips": ["clip:99999"]}), "99999"),
    ] {
        let e = no(app, "grade_group", a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
    ok(app, "track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    let e = no(app, "grade_group", json!({"op": "collapse", "group": f.group}));
    assert!(e.contains("locked"), "{e}");
}
/// A multicam clip that is seen with the grades of its angles: its own grade stays off, what the group does stays, and that is said.
#[test]
fn a_grade_that_is_off_stays_off() {
    let node = |id: Id, p: &str, v: f32| {
        let mut n = Node { id, ..Default::default() };
        n.params.set_f(schemas::node(), p, v).unwrap();
        n
    };
    let grade = |n: Node| Some(Arc::new(Grade { output: n.id, nodes: vec![n], ..Default::default() }));
    let mut p = Project { next_id: 100, ..Default::default() };
    p.groups.push(GradeGroup { id: 9, name: "G".into(), post: grade(node(3, "contrast", 1.4)), ..Default::default() });
    let c = Clip { id: 20, kind: ClipKind::Multicam, dur: Time::SECOND, group: 9, grade: grade(node(1, "exposure", 2.0)), grade_off: true, ..Default::default() };
    let s = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), width: 64, height: 36, video: vec![Arc::new(Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() })], ..Default::default() });
    assert_eq!(edit::collapse_groups(&mut p, s, &[20]).unwrap(), (vec![20], vec![20]));
    let c = p.seq(s).unwrap().clip(20).unwrap().clone();
    let g = c.grade.as_ref().unwrap();
    let on = |id: &str| g.nodes.iter().find(|n| n.params.find(id).is_some()).map(|n| n.enabled);
    assert!(c.group == 0 && !c.grade_off && p.groups.is_empty() && on("exposure") == Some(false) && on("contrast") == Some(true), "{g:?}");
}
/// A group without graphs is only left; a clip without a grade of its own gets the one of the group.
#[test]
fn what_is_collapsed_of_nothing() {
    let f = Film::new();
    let app = &f.app;
    let was = picture(&f, 1.0);
    assert!(clip(&f, 1).grade.is_none());
    ok(app, "grade_group", json!({"op": "collapse", "clips": [f.clips[0], f.clips[1]]}));
    assert!(picture(&f, 1.0) == was && picture(&f, 3.0) == was && clip(&f, 1).grade.as_ref().unwrap().nodes.len() == 1);
    let lone = ok(app, "grade_group", json!({"op": "add", "clips": [f.clips[2]], "name": "bare"}))["group"].as_str().unwrap().to_string();
    let grade = clip(&f, 2).grade.clone();
    ok(app, "grade_group", json!({"op": "collapse", "group": lone}));
    assert!(clip(&f, 2).group == 0 && clip(&f, 2).grade == grade && app.project().groups.is_empty());
}
/// Versions of a group: what all its clips are graded with changes with them, exactly, and each is one step.
#[test]
fn groups_have_versions() {
    let f = rich();
    let app = &f.app;
    let g = &f.group;
    let version = |a: Value| ok(app, "grade_version", a);
    let names = || version(json!({"op": "list", "clip": g}))["versions"].as_array().unwrap().iter().map(|v| (v["name"].as_str().unwrap().to_string(), v["current"] == true)).collect::<Vec<_>>();
    assert_eq!(names(), [("1".to_string(), true)]);
    let one: Vec<_> = TIMES.map(|t| picture(&f, t)).to_vec();
    let n = app.engine.doc.history().len();
    version(json!({"op": "add", "clip": g, "name": "Night"}));
    assert_eq!(names(), [("1".to_string(), false), ("Night".to_string(), true)]);
    assert!(TIMES.iter().zip(&one).all(|(t, p)| &picture(&f, *t) == p), "a new one begins as a copy");
    ok(app, "param_set", json!({"target": f.node, "values": {"tint": 30.0}}));
    ok(app, "grade_node", json!({"op": "add", "clip": g, "node": f.node}));
    let night: Vec<_> = TIMES.map(|t| picture(&f, t)).to_vec();
    assert!(night.iter().zip(&one).all(|(a, b)| a != b));
    assert_eq!(app.engine.doc.history().len(), n + 3);
    // to and fro: exactly
    for (a, want) in [(json!({"op": "select", "clip": g, "index": 0}), &one), (json!({"op": "select", "clips": [g], "step": 1}), &night), (json!({"op": "select", "clip": g, "step": 1}), &one), (json!({"op": "select", "clip": g, "step": -1}), &night)] {
        version(a.clone());
        for (t, p) in TIMES.iter().zip(want) {
            assert_eq!(&picture(&f, *t), p, "{a} at {t}");
        }
    }
    assert!(app.engine.doc.undo() && picture(&f, 0.5) == one[1]);
    assert!(app.engine.doc.redo() && picture(&f, 0.5) == night[1]);
    // what was changed in one is in it when another was chosen meanwhile
    ok(app, "param_set", json!({"target": f.node, "values": {"tint": -60.0}}));
    let green = picture(&f, 0.5);
    version(json!({"op": "select", "clip": g, "index": 0}));
    version(json!({"op": "select", "clip": g, "index": 1}));
    assert!(picture(&f, 0.5) == green && green != night[1]);
    // names and places
    version(json!({"op": "add", "clip": g}));
    assert_eq!(names().iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["1", "Night", "2"]);
    version(json!({"op": "rename", "clip": g, "index": 2, "name": "Dawn"}));
    version(json!({"op": "move", "clip": g, "index": 2, "to": 0}));
    assert_eq!(names(), [("Dawn".to_string(), true), ("1".to_string(), false), ("Night".to_string(), false)]);
    let e = no(app, "grade_version", json!({"op": "rename", "clip": g, "index": 0, "name": "Night"}));
    assert!(e.contains("a name of its own"), "{e}");
    // taken away: the one beside it comes into use, the last one stays
    version(json!({"op": "remove", "clip": g, "index": 0}));
    assert_eq!(names(), [("1".to_string(), true), ("Night".to_string(), false)]);
    assert_eq!(picture(&f, 0.5), one[1]);
    version(json!({"op": "remove", "clip": g, "index": 1}));
    let e = no(app, "grade_version", json!({"op": "remove", "clip": g, "index": 0}));
    assert!(e.contains("the last version stays"), "{e}");
    for (a, why) in [
        (json!({"op": "list", "clip": "group:99999"}), "no group:99999"),
        (json!({"op": "select", "clip": g, "index": 5}), "the group has 1"),
        (json!({"op": "select", "clips": [g, f.clips[0]], "index": 0}), "one group at a time"),
        (json!({"op": "rename", "clip": g, "index": 0}), "name"),
    ] {
        let e = no(app, "grade_version", a.clone());
        assert!(e.contains(why), "{a}: {e}");
    }
    // they are copied with their group, kept in the file, and their LUTs are the project's
    version(json!({"op": "add", "clip": g, "name": "Two"}));
    let o = ok(app, "grade_group", json!({"op": "split", "clips": [f.clips[0]]}));
    let copy = o["split"][0]["group"].as_str().unwrap();
    let v = version(json!({"op": "list", "clip": copy}));
    assert_eq!(v["versions"].as_array().unwrap().iter().map(|v| v["name"].as_str().unwrap()).collect::<Vec<_>>(), ["1", "Two"], "{v}");
    let mine: Id = copy.trim_start_matches("group:").parse().unwrap();
    let p = app.project();
    let nodes = |id: Id| -> std::collections::BTreeSet<Id> { p.groups.iter().find(|x| x.id == id).unwrap().graphs().flat_map(|g| g.nodes.iter().map(|n| n.id)).collect() };
    assert!(nodes(mine).is_disjoint(&nodes(g.trim_start_matches("group:").parse().unwrap())), "with nodes of their own");
    let again: Project = serde_json::from_value(serde_json::to_value(&*p).unwrap()).unwrap();
    assert_eq!(again.groups, p.groups);
}
