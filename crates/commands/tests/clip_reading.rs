//! cm-override, cm-data-levels: how one clip reads its recording is of the clip. It goes where the clip goes (copies, parts, takes of it, other timelines),
//! is pasted and taken off by its name and by nothing else, is taken back in one step, stays when the file of the recording is another one, and is left
//! behind, with a word, when another recording takes its place that says something else of itself.
mod patches;
use patches::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::camera_rules::Reading;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn rd(space: &str, full: Option<bool>) -> Reading {
    Reading { space: space.into(), full, ..Default::default() }
}
struct Cut {
    r: Rig,
    nlog: Vec<V3>,
    own: Vec<V3>,
}
impl Cut {
    /// Two recordings, a clip of each, the first one read as N-Log with full range.
    fn new(name: &str) -> Cut {
        let r = Rig::new(name, 2);
        let own = r.shown(0);
        let nlog = rows(&reference()["spaces"]["nlog"]);
        assert!(apart(&own, &nlog) > 0.05);
        let c = Cut { r, nlog, own };
        c.person(json!({"op": "input", "clips": [c.r.clip(0)], "space": "nlog", "range": "full"}));
        c
    }
    /// Said by a person, who may say the levels of a picture of RGB too (the files of this kit are), where they mean nothing.
    fn person(&self, a: Value) {
        self.r.app.call(&Ctx { actor: "person", ..Ctx::none() }, "color_manage", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"));
    }
    fn input(&self, id: Id) -> Reading {
        self.r.app.project().active().unwrap().clip(id).unwrap().input.clone()
    }
    fn inputs(&self) -> Vec<Reading> {
        self.r.clips().iter().map(|c| c.input.clone()).collect()
    }
    fn steps(&self) -> usize {
        self.r.app.engine.doc.position().0
    }
    /// The answer with its warnings, as an agent gets it.
    fn said(&self, tool: &str, a: Value) -> String {
        let o = self.r.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        o.json.to_string()
    }
}
fn id(v: &Value) -> Id {
    v.as_str().unwrap_or_else(|| panic!("{v}")).rsplit(':').next().unwrap().parse().unwrap()
}
#[test]
fn it_goes_where_the_clip_goes() {
    let c = Cut::new("reading-goes");
    let (r, want) = (&c.r, rd("nlog", Some(true)));
    let first = r.clips()[0].id;
    // one step, and back and forth
    let n = c.steps();
    assert!(r.app.engine.doc.undo());
    assert_eq!(c.inputs(), [rd("", None), rd("", None)]);
    r.is(0, &c.own, "taken back");
    assert!(r.app.engine.doc.redo());
    assert_eq!((c.inputs(), c.steps()), (vec![want.clone(), rd("", None)], n));
    r.is(0, &c.nlog, "again");
    // both halves of a clip that is cut
    let o = r.ok("edit", json!({"op": "split", "clips": [format!("clip:{first}")], "at": "1"}));
    let right = id(&o["clips"][0]);
    assert_eq!((c.input(first), c.input(right)), (want.clone(), want.clone()), "split");
    // a duplicate, and a copy that is pasted
    r.ok("edit", json!({"op": "duplicate", "clips": [format!("clip:{first}")], "dt": 0, "dtrack": 1}));
    let dup = r.app.project().active().unwrap().video[1].clips[0].clone();
    assert_eq!(dup.input, want, "a duplicate");
    r.ok("edit", json!({"op": "copy", "clips": [format!("clip:{first}")]}));
    r.ok("edit", json!({"op": "paste", "at": "20", "mode": "overwrite"}));
    let all: Vec<Reading> = r.app.project().active().unwrap().video.iter().flat_map(|t| &t.clips).filter(|c| c.start >= Time::SECOND * 20).map(|c| c.input.clone()).collect();
    assert_eq!(all, std::slice::from_ref(&want), "a copy that is pasted");
    // into another timeline, inside of a compound clip
    let o = r.ok("compound", json!({"op": "create", "clips": [format!("clip:{first}")], "name": "C"}));
    let p = r.app.project();
    let inner: Vec<Reading> = p.sequences.values().filter(|s| s.id != p.active_sequence).flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).map(|c| c.input.clone()).collect();
    assert_eq!(inner, std::slice::from_ref(&want), "in a compound clip: {o}");
    // and through a file
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/input");
    let f = dir.join(format!("reading-{}.pounce", std::process::id()));
    r.ok("project", json!({"op": "save_as", "path": f}));
    let before: Vec<Reading> = p.sequences.values().flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).map(|c| c.input.clone()).collect();
    r.ok("project", json!({"op": "open", "path": f}));
    let q = r.app.project();
    let after: Vec<Reading> = q.sequences.values().flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).map(|c| c.input.clone()).collect();
    assert!(after == before && after.contains(&want), "{after:?}");
}
/// Takes of a clip are read each in its own way.
#[test]
fn a_take_has_its_own() {
    let c = Cut::new("reading-takes");
    let (r, want) = (&c.r, rd("nlog", Some(true)));
    r.ok("take", json!({"op": "add", "clip": r.clip(0), "media": [r.addr(1)]}));
    let mut seen = vec![];
    for _ in 0..4 {
        let k = r.clips()[0].clone();
        let first = k.media == r.media[0];
        assert_eq!(k.input, if first { want.clone() } else { rd("", None) });
        r.is(0, if first { &c.nlog } else { &c.own }, "the take that is shown");
        seen.push(first);
        r.ok("take", json!({"op": "next", "clips": [r.clip(0)]}));
    }
    assert!(seen.contains(&true) && seen.contains(&false), "{seen:?}");
    // said of the one that is shown alone
    let k = r.clips()[0].clone();
    r.ok("color_manage", json!({"op": "input", "clips": [r.clip(0)], "space": "slog3-sgamut3cine", "range": "auto"}));
    r.ok("take", json!({"op": "next", "clips": [r.clip(0)]}));
    assert_eq!(c.inputs()[0], if k.media == r.media[0] { rd("", None) } else { want.clone() });
    r.ok("take", json!({"op": "previous", "clips": [r.clip(0)]}));
    assert_eq!(c.inputs()[0], rd("slog3-sgamut3cine", None));
}
/// "input" is one of the attributes that are pasted and taken off; it is in no other one, and an agent is told that it was not pasted.
#[test]
fn it_is_pasted_by_its_name() {
    let c = Cut::new("reading-paste");
    let (r, want) = (&c.r, rd("nlog", Some(true)));
    let on = json!([r.clip(1)]);
    r.ok("edit", json!({"op": "copy", "clips": [r.clip(0)]}));
    let o = c.said("edit", json!({"op": "paste_attributes", "clips": on}));
    assert!(c.inputs()[1] == rd("", None) && o.contains("nlog, full range") && o.contains("what=[\\\"input\\\"]"), "{o}");
    for other in ["video", "grade", "pipeline", "effects", "fades", "transform", "lens"] {
        r.ok("edit", json!({"op": "paste_attributes", "clips": on, "what": [other]}));
        assert_eq!(c.inputs()[1], rd("", None), "{other}");
    }
    let n = c.steps();
    let o = c.said("edit", json!({"op": "paste_attributes", "clips": on, "what": ["input"]}));
    assert!(c.inputs() == [want.clone(), want.clone()] && c.steps() == n + 1 && !o.contains("was not pasted"), "{o}");
    r.is(1, &c.nlog, "pasted");
    assert!(r.app.engine.doc.undo());
    r.is(1, &c.own, "taken back");
    // one that reads as its medium does takes the other one's off
    assert!(r.app.engine.doc.redo());
    r.ok("color_manage", json!({"op": "input", "clips": [r.clip(0)], "space": "auto", "range": "auto"}));
    r.ok("edit", json!({"op": "copy", "clips": [r.clip(0)]}));
    r.ok("edit", json!({"op": "paste_attributes", "clips": on, "what": ["input"]}));
    assert_eq!(c.inputs()[1], rd("", None));
    // taken off
    c.person(json!({"op": "input", "clips": [r.clip(0), r.clip(1)], "space": "nlog", "range": "video"}));
    r.ok("edit", json!({"op": "remove_attributes", "clips": on, "what": ["video", "grade", "pipeline", "effects", "fades"]}));
    assert_eq!(c.inputs(), [rd("nlog", Some(false)), rd("nlog", Some(false))]);
    r.ok("edit", json!({"op": "remove_attributes", "clips": on, "what": ["input"]}));
    assert_eq!(c.inputs(), [rd("nlog", Some(false)), rd("", None)]);
    r.is(1, &c.own, "taken off");
    // a title is read by nobody
    let t = r.ok("place", json!({"source": {"kind": "title", "text": "T", "duration": "1s"}, "at": "0", "mode": "on_top"}));
    let t = t["video"][0].as_str().unwrap().to_string();
    r.ok("edit", json!({"op": "copy", "clips": [r.clip(0)]}));
    let _ = r.app.call(&Ctx::none(), "edit", json!({"op": "paste_attributes", "clips": [t], "what": ["input"]}));
    assert_eq!(c.input(id(&json!(t))), rd("", None));
}
/// Found by what it is read as: in a selector, in the answer about it, in the words of what was changed.
#[test]
fn it_is_what_is_said_of_the_clip() {
    let c = Cut::new("reading-said");
    let r = &c.r;
    let found = |s: &str| c.said("edit", json!({"op": "label", "clips": [s], "value": "teal", "dry_run": true}));
    assert!(found("space:nlog").contains(&r.clip(0)), "{}", found("space:nlog"));
    let o = c.said("color_manage", json!({"op": "input", "clips": [r.clip(1)], "space": "slog3-sgamut3cine", "range": "video"}));
    assert!(o.contains("read as") && o.contains("slog3-sgamut3cine"), "{o}");
    // a LUT of the clip begins at what it is read as
    let f = std::env::temp_dir().join(format!("pn-reading-{}.cube", std::process::id()));
    let o = r.ok("lut", json!({"op": "export", "clip": r.clip(0), "path": f, "overwrite": true}));
    assert_eq!(o["input"], "nlog", "{o}");
    let _ = std::fs::remove_file(f);
}
/// Another file for the recording, another recording for the clip.
#[test]
fn it_stays_with_its_recording() {
    let c = Cut::new("reading-relink");
    let (r, want) = (&c.r, rd("nlog", Some(true)));
    // the file of the recording is another one: the item is the same
    let p = r.app.project();
    let second = p.media[&r.media[1]].path.clone();
    r.ok("media_relink", json!({"op": "set", "id": r.addr(0), "path": second}));
    assert_eq!(c.inputs()[0], want);
    r.is(0, &c.nlog, "relinked");
    // another recording that says the same of itself, by replacing and by conforming
    let o = c.said("replace", json!({"op": "media", "media": r.addr(0), "with": r.addr(1)}));
    assert!(c.inputs()[0] == want && !o.contains("was read in its own way"), "{o}");
    assert!(r.app.engine.doc.undo());
    let o = c.said("conform", json!({"op": "link", "clip": r.clip(0), "media": r.addr(1), "by": "start"}));
    assert!(c.inputs()[0] == want && !o.contains("was read in its own way"), "{o}");
    assert!(r.app.engine.doc.undo());
    // one that says something else: it is read as that says, and this is said
    r.ok("color_manage", json!({"op": "input", "ids": [r.addr(1)], "space": "slog3-sgamut3cine"}));
    for (tool, a) in [("replace", json!({"op": "media", "media": r.addr(0), "with": r.addr(1)})), ("conform", json!({"op": "link", "clip": r.clip(0), "media": r.addr(1), "by": "start"}))] {
        let o = c.said(tool, a);
        assert!(c.inputs()[0] == rd("", None) && o.contains("was read in its own way (nlog, full range)"), "{tool}: {o}");
        r.is(0, &rows(&reference()["spaces"]["slog3-sgamut3cine"]), tool);
        assert!(r.app.engine.doc.undo());
        assert_eq!(c.inputs()[0], want, "{tool} taken back");
    }
    // where nothing was known of the one before, what was said of the clip is what there is
    r.app
        .engine
        .doc
        .edit("gone", "", |p| -> Result<()> {
            let m = p.media_mut(r.media[0])?;
            (m.info.color_space, m.offline) = (String::new(), true);
            Ok(())
        })
        .unwrap();
    r.ok("conform", json!({"op": "link", "clip": r.clip(0), "media": r.addr(1), "by": "start"}));
    assert_eq!(c.inputs()[0], want);
    // a source of another kind is read by itself
    let _: Arc<Project> = r.app.project();
    r.ok("replace", json!({"op": "clip", "clip": r.clip(0), "source": r.addr(1)}));
    assert_eq!(c.inputs()[0], rd("", None));
}
