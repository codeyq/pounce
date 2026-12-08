//! b-parts7, ai-provenance: an agent's look that goes by way of a file (a LUT, a correction, a timeline) or by an expression names the agent on what the person makes of it; what is
//! the person's own names nobody.
mod common;
use common::*;
use pn_commands::Ctx;
use pn_model::*;
use serde_json::{Value, json};

const PERSON: Ctx = Ctx { actor: "person", progress: &|_, _| {}, cancelled: &|| false };
fn go(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&PERSON, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn clip_of(p: &Project, id: &str) -> Clip {
    let n: u64 = id[5..].parse().unwrap();
    (**p.sequences.values().find_map(|s| s.clip(n)).unwrap_or_else(|| panic!("{id}"))).clone()
}
/// Three clips of one picture: what `who` graded (a), the person's own (b), one that the person graded themselves (c).
struct Film {
    k: Kit,
    a: String,
    b: String,
    c: String,
}
impl Film {
    fn new(name: &str, who: &str) -> Film {
        let k = empty(name);
        go(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": [128, 72]}));
        go(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": [128, 72]}));
        let f = k.dir.join("grey.png");
        let img = pn_media::Image { w: 64, h: 36, px: vec![[0.4, 0.4, 0.4, 1.0]; 64 * 36], color_space: "srgb".into() };
        std::fs::write(&f, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
        let m = go(&k, "media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        for _ in 0..3 {
            go(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
        }
        let ids: Vec<String> = k.p().active().unwrap().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
        let [a, b, c] = [0, 1, 2].map(|i| ids[i].clone());
        let by = |tool: &str, v: Value| k.run_as(&Ctx { actor: who, ..Ctx::none() }, tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"));
        by("grade", json!({"op": "cdl_set", "clips": [a], "slope": [1.4, 1.0, 0.7], "offset": [0.02, 0.0, -0.02], "power": [0.9, 1.0, 1.1], "sat": 1.3}));
        by("param_set", json!({"target": a, "values": {"rotation": 7}}));
        go(&k, "grade", json!({"op": "cdl_set", "clips": [c], "slope": [0.8, 0.9, 1.2], "offset": [0.0, 0.0, 0.0], "power": [1.0, 1.0, 1.0], "sat": 0.7}));
        let f = Film { k, a, b, c };
        assert!(!f.names(&f.b) && !f.names(&f.c));
        f
    }
    /// The agent is named of the colour of this clip.
    fn names(&self, id: &str) -> bool {
        clip_of(&self.k.p(), id).by_ai.get("t").is_some_and(|w| w.contains("colour"))
    }
}
/// Every way by a file: the look of a clip is written, and put onto another clip by the person.
fn ways() -> Vec<(&'static str, Box<dyn Fn(&Film, &str, &str)>)> {
    let lut = |f: &Film, of: &str, ext: &str| {
        let p = f.k.dir.join(format!("look.{ext}"));
        go(&f.k, "lut", json!({"op": "export", "clip": of, "path": p}));
        p
    };
    vec![
        ("a LUT as the look", Box::new(move |f, x, y| _ = go(&f.k, "lut", json!({"op": "look", "clips": [y], "lut": lut(f, x, "cube")})))),
        ("a LUT on a node", Box::new(move |f, x, y| _ = go(&f.k, "lut", json!({"op": "apply", "clips": [y], "lut": lut(f, x, "cube")})))),
        ("a LUT of another kind", Box::new(move |f, x, y| _ = go(&f.k, "lut", json!({"op": "apply", "clips": [y], "lut": lut(f, x, "clf")})))),
        (
            "a LUT that was copied elsewhere under another name",
            Box::new(move |f, x, y| {
                let to = f.k.dir.join("my own.cube");
                std::fs::copy(lut(f, x, "cube"), &to).unwrap();
                go(&f.k, "lut", json!({"op": "apply", "clips": [y], "lut": to}));
            }),
        ),
        (
            "a LUT of the library, by its name",
            Box::new(move |f, x, y| {
                go(&f.k, "lut", json!({"op": "import", "paths": [lut(f, x, "cube")]}));
                go(&f.k, "lut", json!({"op": "apply", "clips": [y], "lut": "look.cube"}));
            }),
        ),
        (
            "a LUT of a folder that came into the library",
            Box::new(move |f, x, y| {
                let d = f.k.dir.join("luts");
                std::fs::create_dir_all(&d).unwrap();
                std::fs::copy(lut(f, x, "cube"), d.join("of a folder.cube")).unwrap();
                go(&f.k, "lut", json!({"op": "import", "paths": [d]}));
                go(&f.k, "lut", json!({"op": "apply", "clips": [y], "lut": "of a folder.cube"}));
            }),
        ),
        (
            "a LUT that was made another kind of LUT",
            Box::new(move |f, x, y| {
                let to = f.k.dir.join("again.clf");
                go(&f.k, "lut", json!({"op": "convert", "lut": lut(f, x, "cube"), "path": to}));
                go(&f.k, "lut", json!({"op": "apply", "clips": [y], "lut": to}));
            }),
        ),
        (
            "a correction",
            Box::new(|f, x, y| {
                let p = f.k.dir.join("look.cdl");
                go(&f.k, "grade", json!({"op": "cdl_export", "clips": [x], "path": p}));
                go(&f.k, "grade", json!({"op": "cdl_import", "path": p, "clips": [y]}));
            }),
        ),
        (
            "a correction alone, in a batch",
            Box::new(|f, x, y| {
                let p = f.k.dir.join("look.cc");
                go(&f.k, "grade", json!({"op": "cdl_export", "clips": [x], "path": p}));
                go(&f.k, "batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1f", "name": "x"}}, {"tool": "grade", "args": {"op": "cdl_import", "path": p, "clips": [y]}}]}));
            }),
        ),
    ]
}
#[test]
fn an_agents_look_names_them_by_every_file() {
    let mut bad = vec![];
    for (i, (name, way)) in ways().iter().enumerate() {
        let _home = pn_base::Home::new();
        let f = Film::new(&format!("bp7-file-{i}"), "agent:t");
        let was = clip_of(&f.k.p(), &f.b);
        way(&f, &f.a, &f.b);
        assert!(clip_of(&f.k.p(), &f.b).grade != was.grade, "{name}: nothing was taken over");
        if !f.names(&f.b) {
            bad.push(format!("{name}: {:?}", clip_of(&f.k.p(), &f.b).by_ai))
        }
        assert!(!f.names(&f.c), "{name}: the person's own clip");
        // taken back with what was done
        while f.names(&f.b) {
            go(&f.k, "history", json!({"op": "undo"}));
        }
        assert!(clip_of(&f.k.p(), &f.b).grade.is_none(), "{name}");
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The same ways from what the person graded, in a film in which an agent graded another clip, and after an agent's file lay where the person's is written: nobody is named.
#[test]
fn the_persons_own_look_names_nobody_by_a_file() {
    for (i, (name, way)) in ways().iter().enumerate() {
        let _home = pn_base::Home::new();
        let f = Film::new(&format!("bp7-own-{i}"), "agent:t");
        way(&f, &f.c, &f.b);
        assert!(!f.names(&f.b), "{name}: {:?}", clip_of(&f.k.p(), &f.b).by_ai);
    }
    let _home = pn_base::Home::new();
    let f = Film::new("bp7-over", "agent:t");
    let p = f.k.dir.join("look.cube");
    go(&f.k, "lut", json!({"op": "export", "clip": f.a, "path": p}));
    go(&f.k, "lut", json!({"op": "export", "clip": f.c, "path": p, "overwrite": true}));
    go(&f.k, "lut", json!({"op": "apply", "clips": [f.b], "lut": p}));
    assert!(!f.names(&f.b), "{:?}", clip_of(&f.k.p(), &f.b).by_ai);
}
/// What an agent writes itself of the person's look is a file of the agent's.
#[test]
fn a_lut_that_an_agent_wrote_is_theirs() {
    let _home = pn_base::Home::new();
    let f = Film::new("bp7-agents", "person");
    let p = f.k.dir.join("look.cube");
    f.k.ok("lut", json!({"op": "export", "clip": f.c, "path": p}));
    go(&f.k, "lut", json!({"op": "apply", "clips": [f.b], "lut": p}));
    assert!(f.names(&f.b));
}
/// A timeline that leaves by a document and comes back, in this project or another one.
#[test]
fn a_timeline_that_comes_back_is_whose_it_was() {
    for ext in ["fcpxml", "edl", "otio"] {
        for who in ["agent:t", "person"] {
            let _home = pn_base::Home::new();
            let f = Film::new(&format!("bp7-cut-{ext}-{}", who.len()), who);
            let p = f.k.dir.join(format!("cut.{ext}"));
            go(&f.k, "interchange", json!({"op": "export", "path": p}));
            f.k.run_as(&PERSON, "project", json!({"op": "new", "name": "Other", "discard": true})).unwrap();
            go(&f.k, "interchange", json!({"op": "import", "path": p}));
            let q = f.k.p();
            let film: Vec<String> = q.sequences.values().flat_map(|s| by_ai::read(&q, s, (pn_base::Time::ZERO, s.duration()), &mut |_, _| {})).map(|x| x.0).collect();
            assert_eq!(film.iter().any(|w| w == "t"), who != "person", "{ext} {who}: {film:?}");
        }
    }
}
/// A value that follows an agent's by an expression is the agent's: at once, of what the agent changes there later, through a value between them, and when it becomes a value of
/// its own. One that follows the person's own names nobody.
#[test]
fn a_value_that_follows_an_agents_names_them() {
    let _home = pn_base::Home::new();
    let f = Film::new("bp7-links", "agent:t");
    let film = |f: &Film, id: &str| {
        let (p, c) = (f.k.p(), clip_of(&f.k.p(), id));
        let s = p.active().unwrap();
        by_ai::read(&p, s, (c.start, c.end()), &mut |_, _| {}).into_iter().filter(|x| x.0 == "t").map(|x| x.1).collect::<Vec<_>>()
    };
    let of = |id: &str| clip_of(&f.k.p(), id).by_ai.get("t").cloned().unwrap_or_default();
    // (the agent turned the clip: its picture is theirs)
    assert!(of(&f.a).contains("picture"));
    let link = |id: &str, to: &str| go(&f.k, "link", json!({"op": "set", "target": format!("{id}.rotation"), "expression": format!("@{to}.rotation * 2")}));
    // the person's own clip is followed: nobody
    go(&f.k, "param_set", json!({"target": f.c, "values": {"rotation": 3}}));
    link(&f.b, &f.c);
    assert!(of(&f.b).is_empty() && film(&f, &f.b).is_empty(), "{:?} {:?}", of(&f.b), film(&f, &f.b));
    // that one follows the agent's now: both
    link(&f.c, &f.a);
    assert!(of(&f.c).contains("picture"), "{:?}", of(&f.c));
    assert!(film(&f, &f.b).contains(&"picture".to_string()), "{:?}", film(&f, &f.b));
    go(&f.k, "history", json!({"op": "undo"}));
    assert!(of(&f.c).is_empty() && film(&f, &f.b).is_empty());
    // of what the agent does later
    f.k.ok("param_set", json!({"target": f.c, "values": {"rotation": 11}}));
    assert!(film(&f, &f.b).contains(&"picture".to_string()));
    go(&f.k, "history", json!({"op": "undo"}));
    // through a value between them that nobody touched since
    let g = Film::new("bp7-links-far", "person");
    let link_of = |id: &str, to: &str| go(&g.k, "link", json!({"op": "set", "target": format!("{id}.rotation"), "expression": format!("@{to}.rotation * 2")}));
    link_of(&g.b, &g.c);
    link_of(&g.c, &g.a);
    assert!(film(&g, &g.b).is_empty() && film(&g, &g.c).is_empty());
    g.k.ok("param_set", json!({"target": g.a, "values": {"rotation": 11}}));
    assert!(film(&g, &g.c).contains(&"picture".to_string()) && film(&g, &g.b).contains(&"picture".to_string()), "{:?} {:?}", film(&g, &g.c), film(&g, &g.b));
    // it becomes a value
    link(&f.b, &f.a);
    go(&f.k, "link", json!({"op": "remove", "target": format!("{}.rotation", f.b), "bake": true}));
    assert!(of(&f.b).contains("picture"), "{:?}", of(&f.b));
}
