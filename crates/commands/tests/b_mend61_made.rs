//! b-mend61 (judge 45a, 12 and 13): whatever the person takes over that an agent made names the agent, by every way of copying: from clip to clip, node by node,
//! by a still, by attributes, by the library, in a batch. What is the person's own names nobody.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use serde_json::{Value, json};

const PERSON: Ctx = Ctx { actor: "person", progress: &|_, _| {}, cancelled: &|| false };
fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&PERSON, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
type Way<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a dyn Fn(&Film) -> Result<()>);
/// A timeline of three clips of one picture: what `who` made (a), the person's own, untouched (b), and one that the person graded themselves with other values (c).
struct Film {
    k: Kit,
    a: String,
    b: String,
    c: String,
    node: u64,
    fx: String,
}
fn clip_of(p: &Project, id: &str) -> Clip {
    let n: u64 = id[5..].parse().unwrap();
    (**p.sequences.values().find_map(|s| s.clip(n)).unwrap_or_else(|| panic!("{id}"))).clone()
}
impl Film {
    fn new(name: &str, who: &str) -> Film {
        let k = empty(name);
        person(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": [128, 72]}));
        person(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": [128, 72]}));
        let f = k.dir.join("grey.png");
        let img = pn_media::Image { w: 64, h: 36, px: vec![[0.4, 0.4, 0.4, 1.0]; 64 * 36], color_space: "srgb".into() };
        std::fs::write(&f, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
        let m = person(&k, "media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        for _ in 0..3 {
            person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
        }
        let ids: Vec<String> = k.p().active().unwrap().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
        let [a, b, c] = [0, 1, 2].map(|i| ids[i].clone());
        let by = |tool: &str, v: Value| pn_gpu::autorelease(|| k.app.call(&Ctx { actor: who, ..Ctx::none() }, tool, v.clone())).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json;
        let node = by("grade_node", json!({"op": "add", "clip": a}))["node"].as_u64().unwrap();
        by("param_set", json!({"target": format!("node:{}/{node}", &a[5..]), "values": {"exposure": 2, "label": "Look"}}));
        by("grade_node", json!({"op": "window_add", "node": format!("node:{}/{node}", &a[5..]), "shape": "circle"}));
        by("fx", json!({"op": "add", "clips": [a], "type": "vignette"}));
        by("param_set", json!({"target": a, "values": {"rotation": 7}}));
        let fx = format!("fx:{}", clip_of(&k.p(), &a).fx[0].id);
        let own = person(&k, "grade_node", json!({"op": "add", "clip": c}))["node"].as_u64().unwrap();
        person(&k, "param_set", json!({"target": format!("node:{}/{own}", &c[5..]), "values": {"saturation": 40}}));
        let film = Film { k, a, b, c, node, fx };
        assert_eq!((film.agent(&film.a), film.agent(&film.b), film.agent(&film.c)), (who != "person", false, false), "{name}");
        film
    }
    /// The agent is named of what the film shows of this clip.
    fn agent(&self, id: &str) -> bool {
        let p = self.k.p();
        let c = clip_of(&p, id);
        let group = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
        c.by_ai.contains_key("t") || group.is_some_and(|g| g.by_ai.contains_key("t"))
    }
    fn go(&self, tool: &str, a: Value) -> Result<Value> {
        self.k.run_as(&PERSON, tool, a.clone()).map_err(|e| anyhow!("{tool} {a}: {e:#}"))
    }
    fn addr(&self) -> String {
        format!("node:{}/{}", &self.a[5..], self.node)
    }
    /// A node of the person's own on b, empty.
    fn own_node(&self) -> Result<String> {
        let n = self.go("grade_node", json!({"op": "add", "clip": self.b}))?["node"].as_u64().unwrap();
        Ok(format!("node:{}/{n}", &self.b[5..]))
    }
}
/// Every way: its name, the operations that it is of, and what the person does.
fn ways() -> Vec<Way<'static>> {
    vec![
        ("a grade, copied and applied", &[("grade", "copy"), ("grade", "apply")], &|f| {
            f.go("grade", json!({"op": "copy", "clip": f.a}))?;
            f.go("grade", json!({"op": "apply", "clips": [f.b]})).map(drop)
        }),
        ("a grade, copied, its clip gone, and applied", &[], &|f| {
            f.go("grade", json!({"op": "copy", "clip": f.a}))?;
            f.go("edit", json!({"op": "delete", "clips": [f.a]}))?;
            f.go("grade", json!({"op": "apply", "clips": [f.b]})).map(drop)
        }),
        ("a grade, applied from a clip", &[], &|f| f.go("grade", json!({"op": "apply", "from": f.a, "clips": [f.b]})).map(drop)),
        ("a grade, applied in a batch", &[], &|f| f.go("batch", json!({"ops": [{"tool": "grade", "args": {"op": "apply", "from": f.a, "clips": [f.b]}}, {"tool": "marker", "args": {"op": "add", "at": "0s", "name": "x"}}]})).map(drop)),
        ("a node, appended by a ripple", &[("grade", "ripple")], &|f| f.go("grade", json!({"op": "ripple", "mode": "append", "node": f.addr(), "clips": [f.b]})).map(drop)),
        ("a node, copied and pasted", &[("grade_node", "copy"), ("grade_node", "paste")], &|f| {
            f.go("grade_node", json!({"op": "copy", "node": f.addr()}))?;
            f.go("grade_node", json!({"op": "paste", "clip": f.b})).map(drop)
        }),
        ("the settings of a node, put onto another", &[("grade_node", "copy_to")], &|f| {
            let n = f.own_node()?;
            f.go("grade_node", json!({"op": "copy_to", "from": f.addr(), "targets": [n], "params": ["exposure"]})).map(drop)
        }),
        ("a window, copied and pasted", &[], &|f| {
            let n = f.own_node()?;
            let w = clip_of(&f.k.p(), &f.a).grade.unwrap().nodes.iter().flat_map(|n| &n.windows).next().unwrap().id;
            f.go("grade_node", json!({"op": "copy", "windows": [format!("window:{w}")]}))?;
            f.go("grade_node", json!({"op": "paste", "node": n})).map(drop)
        }),
        ("a node that clips share", &[("grade_node", "share")], &|f| {
            f.go("grade_node", json!({"op": "share", "node": f.addr(), "name": "Shared look"}))?;
            f.go("grade_node", json!({"op": "share", "shared": "Shared look", "clips": [f.b]})).map(drop)
        }),
        ("a preset of a node", &[("grade_node", "preset_save"), ("grade_node", "preset_apply")], &|f| {
            f.go("grade_node", json!({"op": "preset_save", "node": f.addr(), "name": "Mine", "params": ["exposure"]}))?;
            let n = f.own_node()?;
            f.go("grade_node", json!({"op": "preset_apply", "name": "Mine", "targets": [n]})).map(drop)
        }),
        ("a still, applied", &[("still", "grab"), ("still", "apply")], &|f| {
            let s = f.go("still", json!({"op": "grab", "clip": f.a}))?;
            f.go("still", json!({"op": "apply", "id": format!("still:{}", s["id"]), "clips": [f.b]})).map(drop)
        }),
        ("a still of a clip that is gone", &[], &|f| {
            let s = f.go("still", json!({"op": "grab", "clip": f.a}))?;
            f.go("edit", json!({"op": "delete", "clips": [f.a]}))?;
            f.go("still", json!({"op": "apply", "id": format!("still:{}", s["id"]), "clips": [f.b]})).map(drop)
        }),
        ("the nodes of a still", &[], &|f| {
            let s = f.go("still", json!({"op": "grab", "clip": f.a}))?;
            f.go("grade_node", json!({"op": "paste", "clip": f.b, "still": format!("still:{}", s["id"])})).map(drop)
        }),
        ("a look of the library", &[("grade", "save"), ("grade", "load")], &|f| {
            f.go("grade", json!({"op": "save", "clip": f.a, "memory": 4}))?;
            f.go("grade", json!({"op": "load", "clips": [f.b], "memory": 4})).map(drop)
        }),
        ("a look of the library, in a batch", &[], &|f| {
            f.go("grade", json!({"op": "save", "clip": f.a, "memory": 5}))?;
            f.go("batch", json!({"ops": [{"tool": "grade", "args": {"op": "load", "clips": [f.b], "memory": 5}}]})).map(drop)
        }),
        ("attributes: the grade", &[("edit", "copy"), ("edit", "paste_attributes")], &|f| {
            f.go("edit", json!({"op": "copy", "clips": [f.a]}))?;
            f.go("edit", json!({"op": "paste_attributes", "clips": [f.b], "what": ["grade"]})).map(drop)
        }),
        ("attributes: effects that are as they begin", &[], &|f| {
            f.go("edit", json!({"op": "copy", "clips": [f.a]}))?;
            f.go("edit", json!({"op": "paste_attributes", "clips": [f.b], "what": ["fx"]})).map(drop)
        }),
        ("attributes: where it lies", &[], &|f| {
            f.go("edit", json!({"op": "copy", "clips": [f.a]}))?;
            f.go("edit", json!({"op": "paste_attributes", "clips": [f.b], "what": ["transform"]})).map(drop)
        }),
        ("attributes of a clip that is gone", &[], &|f| {
            f.go("edit", json!({"op": "cut", "clips": [f.a]}))?;
            f.go("edit", json!({"op": "paste_attributes", "clips": [f.b], "what": ["transform", "grade"]})).map(drop)
        }),
        ("an effect, copied", &[("fx", "copy")], &|f| f.go("fx", json!({"op": "copy", "fxs": [f.fx], "clips": [f.b]})).map(drop)),
        ("an effect, taken over", &[("fx", "move")], &|f| f.go("fx", json!({"op": "move", "fxs": [f.fx], "clips": [f.b]})).map(drop)),
        ("a preset of an effect that the person kept", &[("library", "save")], &|f| {
            let o = f.go("library", json!({"op": "save", "from": f.fx, "name": "Mine"}))?;
            let key = o.to_string().split('"').find(|s| s.starts_with("own:")).map(str::to_string).ok_or_else(|| anyhow!("{o}"))?;
            f.go("fx", json!({"op": "add", "clips": [f.b], "type": key})).map(drop)
        }),
        ("a preset of sizing that the person kept", &[("sizing", "save"), ("sizing", "apply")], &|f| {
            f.go("sizing", json!({"op": "save", "name": "Mine", "clips": [f.a]})).or_else(|_| f.go("sizing", json!({"op": "save", "name": "Mine", "target": f.a})))?;
            f.go("sizing", json!({"op": "apply", "name": "Mine", "clips": [f.b]})).or_else(|_| f.go("sizing", json!({"op": "apply", "name": "Mine", "target": f.b}))).map(drop)
        }),
        ("a whole clip, copied and pasted", &[("edit", "paste")], &|f| {
            f.go("edit", json!({"op": "copy", "clips": [f.a]}))?;
            let o = f.go("edit", json!({"op": "paste", "at": "10s"}))?;
            let p = f.k.p();
            let new = p.active().unwrap().video[0].clips.last().unwrap().clone();
            ensure!(new.by_ai.contains_key("t"), "{o}: {:?}", new.by_ai);
            f.go("grade", json!({"op": "apply", "from": format!("clip:{}", new.id), "clips": [f.b]})).map(drop)
        }),
        ("the difference between two grades", &[("diff", "apply")], &|f| {
            let o = f.go("diff", json!({"op": "compare", "a": f.b, "b": f.a, "as": "json"}))?;
            f.go("diff", json!({"op": "apply", "patch": o["patch"], "to": f.b})).map(drop)
        }),
    ]
}
/// Operations whose name says that something is copied and that no way above is of: why they need none.
const OTHERWISE: &[(&str, &str, &str)] = &[
    ("edit", "duplicate", "whole clips: what is noted of them goes with them"),
    ("track", "duplicate", "whole tracks, with what is noted of them"),
    ("timeline", "duplicate", "whole timelines, with what is noted of them"),
    ("media_set", "duplicate", "whole media, with what is noted of them"),
    ("photo", "duplicate", "whole clips"),
    ("render", "duplicate", "whole jobs, with what is noted of them"),
    ("project", "copy", "whole timelines and media, with what is noted of them"),
    ("project", "paste", "whole timelines and media, with what is noted of them"),
    ("project", "save_copy", "a file of the project"),
    ("prefs", "preset_load", "settings of the application"),
    ("project_manager", "copy", "files of projects"),
    ("project_manager", "duplicate", "files of projects"),
    ("media_manage", "copy", "files of media"),
    ("library", "duplicate", "an entry of the library, by what it holds (b-mend57)"),
    ("library", "apply", "the library (b-mend57: b_mend57 what_an_agent_keeps_in_the_library…)"),
    ("lut", "apply", "the library (b-mend57)"),
    ("render_preset", "apply", "the library (b-mend57)"),
    ("project_template", "preset_apply", "the library (b-mend57)"),
    ("title", "template_apply", "the library (b-mend57)"),
    ("transition", "preset_apply", "the library (b-mend57)"),
    ("lens", "apply", "a profile of a lens, measured"),
    ("grade_node", "duplicate", "within one clip"),
    ("grade_node", "window_duplicate", "within one node"),
    ("grade_version", "share", "a version of the recording's grade: by_ai VERSION (b-mend55)"),
    ("grade_version", "unshare", "within one clip"),
    ("comp", "copy", "compositions are noted of the whole project"),
    ("comp", "paste", "compositions are noted of the whole project"),
    ("comp", "duplicate", "compositions are noted of the whole project"),
    ("gap", "copy", "nothing is in a gap"),
    ("gap", "paste", "nothing is in a gap"),
    ("trim", "ripple", "a cut"),
    ("edit", "ripple_delete", "a cut"),
    ("privacy", "apply", "what was found in the clip itself"),
    ("keywords", "apply", "words that media are found by"),
    ("media_location", "apply", "where files lie"),
    ("assemble", "apply", "a plan, made by a call of its own"),
    ("collab", "share", "a project for others"),
    ("collab", "unshare", "a project for others"),
    ("shared_bin", "add", "media of other projects"),
    ("photo", "paste", "tried in photos_are_pasted_with_who_made_them"),
    ("transition", "copy", "tried in a_transition_is_copied_with_who_made_it"),
];
#[test]
fn every_way_of_copying_names_who_made_it() {
    let _home = pn_base::Home::new();
    let mut bad = vec![];
    for (i, (name, _, go)) in ways().iter().enumerate() {
        let f = Film::new(&format!("b61-way-{i}"), "agent:t");
        let was = clip_of(&f.k.p(), &f.b);
        if let Err(e) = go(&f) {
            bad.push(format!("{name}: not tried: {e:#}"));
            continue;
        }
        let now = clip_of(&f.k.p(), &f.b);
        if (&was.grade, &was.fx, &was.video) == (&now.grade, &now.fx, &now.video) {
            bad.push(format!("{name}: not tried: the clip is as it was"));
            continue;
        }
        if !f.agent(&f.b) {
            bad.push(format!("{name}: the person's clip has what the agent made, and names {:?}", now.by_ai))
        }
        // what the person made themselves is theirs, whatever was copied beside it
        if f.agent(&f.c) {
            bad.push(format!("{name}: the person's own clip names the agent"))
        }
        assert!(!now.by_ai.get("t").is_some_and(|w| w.contains("cut")), "{name}: the agent cut nothing of it: {:?}", now.by_ai);
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// The same ways from a clip that the person made: nobody is named.
#[test]
fn what_the_person_copies_of_their_own_names_nobody() {
    let _home = pn_base::Home::new();
    let mut bad = vec![];
    for (i, (name, _, go)) in ways().iter().enumerate().filter(|(_, w)| w.0 != "a whole clip, copied and pasted") {
        let f = Film::new(&format!("b61-own-{i}"), "person");
        if let Err(e) = go(&f) {
            bad.push(format!("{name}: not tried: {e:#}"));
        } else if f.agent(&f.b) || f.agent(&f.c) {
            bad.push(format!("{name}: the person copied their own, and the clip names {:?}", clip_of(&f.k.p(), &f.b).by_ai))
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// What an agent made beside it names nobody who made something else: the person adds the same effect and types the same number.
#[test]
fn the_same_by_the_persons_own_hand_names_nobody() {
    let f = Film::new("b61-same", "agent:t");
    let n = f.own_node().unwrap();
    f.go("param_set", json!({"target": n, "values": {"exposure": 2}})).unwrap();
    f.go("fx", json!({"op": "add", "clips": [f.b], "type": "vignette"})).unwrap();
    f.go("param_set", json!({"target": f.b, "values": {"rotation": 7}})).unwrap();
    // their own look onto another clip of theirs, with the agent's clip in the same selection of a copy
    f.go("edit", json!({"op": "copy", "clips": [f.a, f.c]})).unwrap();
    f.go("edit", json!({"op": "paste", "at": "20s"})).unwrap();
    f.go("grade", json!({"op": "apply", "from": f.c, "clips": [f.b]})).unwrap();
    assert!(!f.agent(&f.b) && !f.agent(&f.c), "{:?}", clip_of(&f.k.p(), &f.b).by_ai);
    let p = f.k.p();
    let last = p.active().unwrap().video[0].clips.last().unwrap().clone();
    assert!(!last.by_ai.contains_key("t"), "a copy of the person's own clip: {:?}", last.by_ai);
}
/// Every operation that copies, by its name, is tried above, or it is said why it need not be. One that is added fails here.
#[test]
fn every_operation_that_copies_is_tried() {
    let tried: Vec<(&str, &str)> = ways().iter().flat_map(|w| w.1.iter().copied()).collect();
    let mut bad = vec![];
    for t in pn_commands::tools::all() {
        for op in t.ops.iter().filter(|o| o.split('_').any(|w| ["copy", "paste", "apply", "duplicate", "load", "ripple", "share", "unshare", "like"].contains(&w))) {
            if !tried.contains(&(t.name, op)) && !OTHERWISE.iter().any(|x| (x.0, x.1) == (t.name, *op)) {
                bad.push(format!("{} op={op}", t.name))
            }
        }
    }
    assert!(bad.is_empty(), "they copy by their names: put each into ways() or say in OTHERWISE why not:\n{}", bad.join("\n"));
    for (t, op) in tried.into_iter().chain(OTHERWISE.iter().map(|x| (x.0, x.1))) {
        assert!(pn_commands::find(t).is_some_and(|d| d.ops.contains(&op)), "there is no {t} op={op}");
    }
}
#[test]
fn a_transition_is_copied_with_who_made_it() {
    let f = Film::new("b61-transition", "person");
    f.k.ok("transition", json!({"op": "set", "edits": [format!("{}.head", f.b)], "type": "cross_dissolve", "dur": "6f"}));
    assert!(f.agent(&f.b) && !f.agent(&f.c));
    f.go("transition", json!({"op": "copy", "from": format!("{}.head", f.b), "edits": [format!("{}.head", f.c)]})).unwrap();
    assert!(clip_of(&f.k.p(), &f.c).head.is_some() && f.agent(&f.c), "{:?}", clip_of(&f.k.p(), &f.c).by_ai);
}
/// Photos: settings pasted from one that an agent edited (named, or copied before).
#[test]
fn photos_are_pasted_with_who_made_them() {
    let k = empty("b61-photo");
    person(&k, "project", json!({"op": "new", "name": "P"}));
    let mut files = vec![];
    for (i, l) in [0.3f32, 0.5, 0.6].iter().enumerate() {
        let f = k.dir.join(format!("p{i}.png"));
        let img = pn_media::Image { w: 64, h: 48, px: vec![[*l, *l, *l, 1.0]; 64 * 48], color_space: "srgb".into() };
        std::fs::write(&f, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
        files.push(f)
    }
    let m: Vec<Value> = person(&k, "media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|x| x["id"].clone()).collect();
    person(&k, "photo", json!({"op": "album", "name": "A", "ids": m}));
    let p = k.p();
    let album = p.sequences.values().find(|s| s.album).expect("the album").clone();
    let c: Vec<String> = album.video.iter().flat_map(|t| &t.clips).map(|c| format!("clip:{}", c.id)).collect();
    // how it lies in its frame alone, which has no number of its own
    k.ok("param_set", json!({"target": c[0], "values": {"rotation": 5}, "timeline": format!("timeline:{}", album.id)}));
    person(&k, "photo", json!({"op": "paste", "from": c[0], "ids": [c[1]], "what": ["frame"]}));
    let one = clip_of(&k.p(), &c[1]);
    assert!(one.video != Default::default() && one.by_ai.contains_key("t"), "the frame: {:?} {:?}", one.video, one.by_ai);
    person(&k, "history", json!({"op": "undo"}));
    k.ok("photo", json!({"op": "edit", "ids": [c[0]], "values": {"exposure": 1}}));
    let by = |i: usize| clip_of(&k.p(), &c[i]).by_ai;
    assert!(by(0).contains_key("t") && by(1).is_empty(), "{:?} {:?}", by(0), by(1));
    person(&k, "photo", json!({"op": "paste", "from": c[0], "ids": [c[1]]}));
    assert!(by(1).contains_key("t"), "pasted from a photo: {:?}", by(1));
    person(&k, "edit", json!({"op": "copy", "clips": [c[0]], "timeline": format!("timeline:{}", album.id)}));
    person(&k, "photo", json!({"op": "paste", "ids": [c[2]]}));
    assert!(by(2).contains_key("t"), "pasted after a copy: {:?}", by(2));
}
