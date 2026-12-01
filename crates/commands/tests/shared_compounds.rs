//! Gate V-6, run 15 (target/scratch/review15-agent/agent-use-15.md), F3: a copy of a timeline shows the same compounds as the first. That is said when it is made,
//! when something inside is changed, and where timelines are listed; compound op=split gives a timeline copies of its own.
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
fn id(s: &str) -> Id {
    s.rsplit(':').next().unwrap().parse().unwrap()
}
struct Film {
    app: Arc<App>,
    film: String,
    /// The compound in the film, the timeline inside, and the clips there.
    clip: String,
    inner: String,
    in_: Vec<String>,
}
fn solid(app: &App, tl: &str, c: [f32; 4]) -> String {
    ok(app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s", "params": {"color": c}}, "mode": "append", "timeline": tl}))["video"][0].as_str().unwrap().to_string()
}
impl Film {
    fn new() -> Film {
        let app = App::new(Engine::new());
        let film = ok(&app, "timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [128, 72]}))["timeline"].as_str().unwrap().to_string();
        let c: Vec<String> = [[0.4, 0.3, 0.2, 1.0], [0.2, 0.3, 0.5, 1.0], [0.1, 0.5, 0.2, 1.0]].map(|c| solid(&app, &film, c)).to_vec();
        let o = ok(&app, "compound", json!({"op": "create", "clips": [c[0], c[1]], "name": "opening"}));
        assert!(o["shown_in"].is_null() && !said(&o).iter().any(|w| w.contains("same")), "{o}");
        let (clip, inner) = (o["clip"].as_str().unwrap().to_string(), o["timeline"].as_str().unwrap().to_string());
        Film { in_: c[..2].to_vec(), app, film, clip, inner }
    }
    fn pixel(&self, timeline: &str, s: f64) -> [f32; 3] {
        let p = self.app.project();
        let q = p.seq(id(timeline)).unwrap().clone();
        let i = self.app.engine.picture(&pn_render::Plan::build(&p, &q, Time::from_secs(s), &pn_render::RenderOpts::new(16, 9))).unwrap().image;
        let q = i.px[16 * 4 + 8];
        [q[0], q[1], q[2]]
    }
    fn shows(&self, timeline: &str) -> Vec<Id> {
        let p = self.app.project();
        p.seq(id(timeline)).unwrap().tracks().flat_map(|t| &t.clips).filter(|c| c.is_nested()).map(|c| c.sequence).collect()
    }
    fn state(&self) -> String {
        serde_json::to_string(&*self.app.project()).unwrap()
    }
}
fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
    a.iter().zip(b).map(|(x, y)| (x - y).abs()).sum()
}
#[test]
fn a_copy_of_a_timeline_shows_the_same_compounds_and_that_is_said() {
    let f = Film::new();
    let app = &f.app;
    // as long as one timeline shows it, an edit inside is an edit of that
    let o = ok(app, "param_set", json!({"target": f.in_[0], "values": {"opacity": 90}, "timeline": f.inner}));
    assert!(o["shown_in"].is_null() && said(&o).is_empty(), "{o}");
    let mut copy = String::new();
    for dry in [true, false] {
        let o = ok(app, "timeline", json!({"op": "duplicate", "timeline": f.film, "name": "Vertical", "dry_run": dry}));
        says(&o, &["'Vertical' (timeline:", "shows the same", &f.inner, "'opening'", "1 clip in 'Film'", "op=split"]);
        let s = o["shown_in"].as_array().unwrap();
        assert!(s.len() == 1 && s[0]["timeline"] == f.film.as_str() && s[0]["shows"] == f.inner.as_str() && s[0]["clips"] == json!([f.clip]) && s[0]["why"] == "it shows the same timeline", "{o}");
        copy = o["timeline"].as_str().unwrap().to_string();
    }
    assert_eq!(f.shows(&copy), [id(&f.inner)]);
    // who shows it, wherever timelines are listed
    let l = ok(app, "project_get", json!({"fields": ["timelines"]}));
    let i = l["timelines"].as_array().unwrap().iter().find(|t| t["id"] == f.inner.as_str()).unwrap();
    assert!(i["shown_in"].as_array().unwrap().len() == 2 && i["shown_in"][0]["name"] == "Film" && i["shown_in"][1]["name"] == "Vertical", "{l}");
    assert!(l["timelines"].as_array().unwrap().iter().filter(|t| !t["shown_in"].is_null()).count() == 1);
    assert_eq!(ok(app, "timeline_get", json!({"timeline": f.inner}))["shown_in"], i["shown_in"]);
    assert!(ok(app, "timeline_get", json!({"timeline": f.film}))["shown_in"].is_null());
    // every change of the picture or the sound inside, whichever timeline is open
    let was = f.pixel(&f.film, 0.5);
    let node = ok(app, "grade_node", json!({"op": "add", "clip": f.in_[0], "timeline": f.inner}));
    says(&node, &[&f.inner, "is shown by", "'Film'", "'Vertical'"]);
    let changes: Vec<(&str, Value)> = vec![
        ("param_set", json!({"target": f.in_[0], "values": {"opacity": 50}})),
        ("fx", json!({"op": "add", "clips": [f.in_[0]], "type": "gaussian_blur"})),
        ("title", json!({"op": "add", "text": "t", "at": 0, "dur": 1})),
        ("edit", json!({"op": "swap", "clips": [f.in_[0], f.in_[1]]})),
        ("track", json!({"op": "set", "track": "V1", "values": {"muted": true}})),
        ("track", json!({"op": "set", "track": "V1", "values": {"muted": false}})),
        ("edit", json!({"op": "disable", "clips": [f.in_[1]]})),
        ("grade", json!({"op": "cdl_set", "clips": [f.in_[0]], "slope": [1.2, 1, 1]})),
        ("subtitle", json!({"op": "add", "text": "t", "at": 0, "dur": 1})),
        ("batch", json!({"ops": [{"tool": "param_set", "args": {"target": f.in_[0], "values": {"opacity": 40}, "timeline": f.inner}}, {"tool": "marker", "args": {"op": "add", "at": 0, "timeline": f.inner}}]})),
    ];
    for (n, (tool, a)) in changes.into_iter().enumerate() {
        let open = [&f.film, &copy, &f.inner][n % 3];
        ok(app, "timeline", json!({"op": "activate", "timeline": open}));
        for dry in [true, false] {
            let mut a = a.clone();
            a["dry_run"] = json!(dry);
            if tool != "batch" {
                a["timeline"] = json!(f.inner);
            }
            let o = ok(app, tool, a.clone());
            let s: Vec<&str> = o["shown_in"].as_array().unwrap_or_else(|| panic!("{tool} {a}: {o}")).iter().map(|x| x["name"].as_str().unwrap()).collect();
            assert_eq!(s, ["Film", "Vertical"], "{tool} {a}: {o}");
            assert!(said(&o).iter().any(|w| w.contains("changed as well") || w.contains("black")), "{tool} {a}: {o}");
        }
    }
    assert!(far(was, f.pixel(&f.film, 0.5)) > 0.02, "{was:?} {:?}", f.pixel(&f.film, 0.5));
    // what is neither seen nor heard there is nothing to tell
    for (tool, a) in [
        ("marker", json!({"op": "add", "at": 1, "name": "x"})),
        ("edit", json!({"op": "rename", "clips": [f.in_[0]], "name": "other"})),
        ("edit", json!({"op": "label", "clips": [f.in_[0]], "label": "teal"})),
        ("track", json!({"op": "set", "track": "V1", "values": {"name": "main", "height": 60, "locked": true}})),
        ("timeline", json!({"op": "rename", "name": "Opening"})),
        ("timeline", json!({"op": "set_range", "in": 0, "out": 1})),
    ] {
        let mut a = a.clone();
        a["timeline"] = json!(f.inner);
        let o = ok(app, tool, a.clone());
        assert!(o["shown_in"].is_null() && !said(&o).iter().any(|w| w.contains("as well")), "{tool} {a}: {o}");
    }
    // the film itself is nobody's inside
    let o = ok(app, "marker", json!({"op": "add", "at": 1, "timeline": f.film}));
    let p = ok(app, "param_set", json!({"target": f.clip, "values": {"opacity": 80}, "timeline": f.film}));
    assert!(o["shown_in"].is_null() && p["shown_in"].is_null(), "{o} {p}");
    // a person sees what is shown
    ok(app, "track", json!({"op": "set", "track": "V1", "values": {"locked": false}, "timeline": f.inner}));
    let o = as_(app, "person", "param_set", json!({"target": f.in_[0], "values": {"opacity": 30}, "timeline": f.inner})).unwrap();
    assert!(o["shown_in"].is_null() && said(&o).is_empty(), "{o}");
    let v = ok(app, "project", json!({"op": "validate"}));
    assert!(v["ok"] == true && !v.to_string().contains("share"), "{v}");
}
#[test]
fn a_timeline_gets_compounds_of_its_own() {
    let f = Film::new();
    let app = &f.app;
    let copy = ok(app, "timeline", json!({"op": "duplicate", "timeline": f.film, "name": "Vertical"}))["timeline"].as_str().unwrap().to_string();
    let (a, b) = (f.pixel(&f.film, 0.5), f.pixel(&copy, 0.5));
    assert!(far(a, b) < 1e-3);
    let before = f.state();
    let dry = ok(app, "compound", json!({"op": "split", "timeline": copy, "dry_run": true}));
    assert!(dry["split"].as_array().unwrap().len() == 1 && f.state() == before, "{dry}");
    let o = ok(app, "compound", json!({"op": "split", "timeline": copy}));
    assert!(o["split"][0]["of"] == f.inner.as_str() && o["split"][0]["name"] == "opening 2" && o["inside"].is_null() && said(&o).is_empty() && o["shown_in"].is_null(), "{o}");
    let own = o["split"][0]["timeline"].as_str().unwrap().to_string();
    assert!(f.shows(&copy) == [id(&own)] && f.shows(&f.film) == [id(&f.inner)] && far(b, f.pixel(&copy, 0.5)) < 1e-3);
    // the copy is whole: the same but for its numbers
    let p = app.project();
    let (x, y) = (p.seq(id(&f.inner)).unwrap(), p.seq(id(&own)).unwrap());
    let clips = |s: &Sequence| s.tracks().flat_map(|t| &t.clips).map(|c| (c.kind, c.start, c.dur, c.name.clone(), c.video.clone(), c.gen_params.clone())).collect::<Vec<_>>();
    assert!(clips(x) == clips(y) && x.video[0].clips[0].id != y.video[0].clips[0].id);
    // from now on each has its own
    let c = format!("clip:{}", y.video[0].clips[0].id);
    let o = ok(app, "param_set", json!({"target": c, "values": {"opacity": 30}, "timeline": own}));
    assert!(o["shown_in"].is_null() && said(&o).is_empty(), "{o}");
    assert!(far(b, f.pixel(&copy, 0.5)) > 0.05 && far(a, f.pixel(&f.film, 0.5)) < 1e-3);
    let e = no(app, "compound", json!({"op": "split", "timeline": copy}));
    assert!(e.contains("theirs alone already"), "{e}");
    // another copy: another name
    let third = ok(app, "timeline", json!({"op": "duplicate", "timeline": f.film, "name": "Third"}))["timeline"].clone();
    assert_eq!(ok(app, "compound", json!({"op": "split", "timeline": third}))["split"][0]["name"], "opening 3");
    // one that others show in the same timeline, with a name
    let o = ok(app, "edit", json!({"op": "duplicate", "clips": [f.clip], "dt": "10s", "timeline": f.film}));
    assert!(!said(&o).iter().any(|w| w.contains("same")), "in its own timeline that is nothing new: {o}");
    let again: Vec<Id> = app.project().seq(id(&f.film)).unwrap().tracks().flat_map(|t| &t.clips).filter(|c| c.is_nested() && c.id != id(&f.clip)).map(|c| c.id).collect();
    let o = ok(app, "compound", json!({"op": "split", "timeline": f.film, "clips": [format!("clip:{}", again[0])], "name": "ending"}));
    assert!(o["split"][0]["name"] == "ending" && f.shows(&f.film).iter().filter(|q| **q == id(&f.inner)).count() == 1, "{o}");
    for (a, why) in [
        (json!({"op": "split", "timeline": f.inner}), "none of these is a compound"),
        (json!({"op": "split", "timeline": f.film, "clips": ["clip:99999"]}), "99999"),
        (json!({"op": "split", "timeline": f.film, "force": true}), "does not take force"),
    ] {
        let e = no(app, "compound", a);
        assert!(e.contains(why), "{e}");
    }
}
/// Compounds inside of compounds, sound that is linked, multicam clips, locked tracks: all that is inside comes apart, or nothing does.
#[test]
fn what_is_inside_comes_apart_too() {
    let f = Film::new();
    let app = &f.app;
    // film: whole > opening > two clips
    let third = app.project().seq(id(&f.film)).unwrap().video[0].clips[1].id;
    let o = ok(app, "compound", json!({"op": "create", "clips": [f.clip, format!("clip:{third}")], "name": "whole", "timeline": f.film}));
    assert!(!said(&o).iter().any(|w| w.contains("same")), "what it shows was moved there: {o}");
    let whole = o["timeline"].as_str().unwrap().to_string();
    let copy = ok(app, "timeline", json!({"op": "duplicate", "timeline": f.film, "name": "Vertical"}))["timeline"].as_str().unwrap().to_string();
    // two levels down: both are told, and what is between
    let o = ok(app, "param_set", json!({"target": f.in_[0], "values": {"opacity": 50}, "timeline": f.inner}));
    let s: Vec<(String, String)> = o["shown_in"].as_array().unwrap().iter().map(|x| (x["name"].as_str().unwrap().into(), x["shows"].as_str().unwrap().into())).collect();
    assert!(s.contains(&("Film".into(), whole.clone())) && s.contains(&("Vertical".into(), whole.clone())) && s.contains(&("whole".into(), f.inner.clone())) && s.len() == 3, "{o}");
    says(&o, &["'opening'", "'Film'", "'Vertical'", "changed as well"]);
    let o = ok(app, "compound", json!({"op": "split", "timeline": copy}));
    assert!(o["split"][0]["of"] == whole.as_str() && o["inside"][0]["of"] == f.inner.as_str() && o["inside"].as_array().unwrap().len() == 1, "{o}");
    let mine = o["split"][0]["timeline"].as_str().unwrap().to_string();
    assert_eq!(f.shows(&mine), [id(o["inside"][0]["timeline"].as_str().unwrap())]);
    assert_eq!(f.shows(&whole), [id(&f.inner)]);
    let o = ok(app, "param_set", json!({"target": f.in_[0], "values": {"opacity": 60}, "timeline": f.inner}));
    assert!(o["shown_in"].is_null(), "nobody shares it any more: {o}");
    // what is inside is shared, the outside is not: only the inside is copied
    let t = ok(app, "timeline", json!({"op": "create", "name": "Trailer", "rate": "25", "size": [128, 72]}))["timeline"].as_str().unwrap().to_string();
    let o = ok(app, "place", json!({"source": {"kind": "compound", "timeline": f.inner}, "mode": "append", "timeline": t}));
    says(&o, &["'Trailer'", "shows the same", "'opening'", "in 'whole'"]);
    let o = ok(app, "compound", json!({"op": "split", "timeline": f.film}));
    assert!(o["split"] == json!([]) && o["inside"].as_array().unwrap().len() == 1 && o["inside"][0]["of"] == f.inner.as_str(), "{o}");
    assert!(f.shows(&f.film).contains(&id(&whole)) && f.shows(&whole) == [id(o["inside"][0]["timeline"].as_str().unwrap())] && f.shows(&t).contains(&id(&f.inner)), "{:?}", f.shows(&whole));
    // locked: nothing of it
    let u = ok(app, "timeline", json!({"op": "duplicate", "timeline": t, "name": "Trailer 2"}))["timeline"].as_str().unwrap().to_string();
    ok(app, "track", json!({"op": "set", "track": "V1", "values": {"locked": true}, "timeline": u}));
    let before = f.state();
    assert!(no(app, "compound", json!({"op": "split", "timeline": u})).contains("locked"));
    assert_eq!(f.state(), before);
    // undone, each is as it was
    ok(app, "track", json!({"op": "set", "track": "V1", "values": {"locked": false}, "timeline": u}));
    let before = f.state();
    ok(app, "compound", json!({"op": "split", "timeline": u}));
    ok(app, "history", json!({"op": "undo"}));
    let (x, y): (Value, Value) = (serde_json::from_str(&before).unwrap(), serde_json::from_str(&f.state()).unwrap());
    assert_eq!(x["sequences"], y["sequences"]);
}
/// One that moves into another compound shows what it showed: that others show it too is nothing new.
#[test]
fn what_moves_shows_what_it_showed() {
    let f = Film::new();
    ok(&f.app, "timeline", json!({"op": "duplicate", "timeline": f.film, "name": "Vertical"}));
    let third = f.app.project().seq(id(&f.film)).unwrap().video[0].clips[1].id;
    let o = ok(&f.app, "compound", json!({"op": "create", "clips": [f.clip, format!("clip:{third}")], "name": "whole", "timeline": f.film}));
    assert!(!said(&o).iter().any(|w| w.contains("same")) && o["shown_in"].is_null(), "{o}");
    assert_eq!(f.shows(o["timeline"].as_str().unwrap()), [id(&f.inner)]);
}
/// Picture and sound that belong together, and cameras: clips cut from one multicam timeline.
#[test]
fn sound_goes_with_the_picture() {
    let home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-shared-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wave: Vec<f32> = (0..96_000).map(|i| (i as f32 * 0.05).sin() * 0.2).collect();
    pn_media::write_wav(&dir.join("tone.wav"), 48_000, 1, 16, &wave).unwrap();
    let f = Film::new();
    let app = &f.app;
    let w = ok(app, "media_import", json!({"paths": [dir.join("tone.wav")]}))["imported"][0]["id"].clone();
    let t = ok(app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [128, 72]}))["timeline"].as_str().unwrap().to_string();
    let v = solid(app, &t, [0.3, 0.3, 0.3, 1.0]);
    let a = ok(app, "place", json!({"source": {"media": w}, "mode": "overwrite", "at": 0, "timeline": t}))["audio"][0].clone();
    ok(app, "edit", json!({"op": "link", "clips": [v, a], "timeline": t}));
    let o = ok(app, "compound", json!({"op": "create", "clips": [v, a], "name": "av", "timeline": t}));
    let (clip, sound) = (o["clip"].as_str().unwrap().to_string(), o["sound"].as_str().unwrap_or_else(|| panic!("{o}")).to_string());
    let copy = ok(app, "timeline", json!({"op": "duplicate", "timeline": t, "name": "T2"}))["timeline"].as_str().unwrap().to_string();
    let nested: Vec<Id> = app.project().seq(id(&copy)).unwrap().tracks().flat_map(|t| &t.clips).filter(|c| c.is_nested()).map(|c| c.id).collect();
    assert_eq!(nested.len(), 2);
    // a change of the sound inside is told, with both clips
    let x = app.project().seq(id(o["timeline"].as_str().unwrap())).unwrap().audio[0].clips[0].id;
    let c = ok(app, "param_set", json!({"target": format!("clip:{x}"), "values": {"volume": -6}, "timeline": o["timeline"]}));
    assert!(c["shown_in"][0]["clips"] == json!([clip, sound]) && c["shown_in"].as_array().unwrap().len() == 2, "{c}");
    let o = ok(app, "compound", json!({"op": "split", "timeline": copy, "clips": [format!("clip:{}", nested[0])]}));
    assert_eq!(o["split"][0]["clips"].as_array().unwrap().len(), 2, "{o}");
    let q = f.shows(&copy);
    assert!(q[0] == q[1] && q[0] != f.shows(&t)[0], "{q:?}");
    // two clips of it in one timeline, cut from one: they stay of one
    ok(app, "edit", json!({"op": "split", "at": 1, "timeline": copy}));
    let o = ok(app, "timeline", json!({"op": "duplicate", "timeline": copy, "name": "T3"}));
    let third = o["timeline"].as_str().unwrap().to_string();
    let o = ok(app, "compound", json!({"op": "split", "timeline": third}));
    assert!(o["split"].as_array().unwrap().len() == 1 && o["split"][0]["clips"].as_array().unwrap().len() == 4, "{o}");
    let _ = std::fs::remove_dir_all(dir);
    drop(home);
}
