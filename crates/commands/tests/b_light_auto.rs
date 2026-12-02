//! fx-light-auto: the threshold of glow, halation and light rays from the clip's own light where the effect stands, through the command and in pictures.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 320;
const H: u32 = 180;
/// Light of a place: a ground with discs, each of `share` of the picture together.
#[derive(Clone, Copy)]
struct Scene {
    ground: [f64; 3],
    disc: [f64; 3],
    /// Pixels of the radius of twelve discs.
    r: i32,
}
/// A dim room with lit things: nothing in it is brighter than the usual threshold of a picture for a display.
const LIT: Scene = Scene { ground: [0.05, 0.05, 0.05], disc: [0.45, 0.42, 0.36], r: 7 };
const LOW_KEY: Scene = Scene { ground: [0.004, 0.004, 0.004], disc: [0.05, 0.05, 0.05], r: 7 };
const SNOW: Scene = Scene { ground: [1.0, 1.0, 1.0], disc: [0.3, 0.3, 0.3], r: 7 };
/// Light of a scene far above white.
const SUN: Scene = Scene { ground: [0.18, 0.18, 0.18], disc: [2.0, 1.9, 1.7], r: 7 };

struct Rig {
    app: Arc<App>,
    dir: std::path::PathBuf,
    clip: String,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    fn new(name: &str, scene: Scene, space: &str) -> Rig {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/light_auto/{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let tf = pn_color::find_space(space).unwrap().space.tf;
        let px = (0..W * H).map(|i| {
            let (x, y) = ((i % W) as i32, (i / W) as i32);
            let (u, v) = (x % 80 - 40, y % 60 - 30);
            let l = if u * u + v * v <= scene.r * scene.r { scene.disc } else { scene.ground };
            [tf.encode(l[0]) as f32, tf.encode(l[1]) as f32, tf.encode(l[2]) as f32, 1.0]
        });
        let i = pn_media::Image { w: W, h: H, px: px.collect(), color_space: "srgb".into() };
        std::fs::write(dir.join("a.png"), pn_media::encode_image(&i, pn_media::ImageFormat::Png16, 1.0).unwrap()).unwrap();
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence {
            name: "T".into(),
            width: W,
            height: H,
            rate: FrameRate::new(25, 1),
            video: vec![Arc::new(Track { id: 5, ..Default::default() }), Arc::new(Track { id: 6, ..Default::default() })],
            ..Default::default()
        });
        let mut r = Rig { app: App::new(Engine::with(Document::new(p))), dir, clip: String::new() };
        let m = r.ok("media_import", json!({"paths": [r.dir.join("a.png")]}))["imported"][0]["id"].clone();
        r.ok("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": space}}));
        r.clip = r.ok("place", json!({"source": {"media": m, "duration": "4"}, "mode": "overwrite", "at": "0", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
        r
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        match self.app.call(&Ctx::none(), tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} should fail: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    fn add(&self, kind: &str, values: Value) -> String {
        self.ok("fx", json!({"op": "add", "target": self.clip, "type": kind, "values": values}))["fx"][0].as_str().unwrap().to_string()
    }
    fn seq(&self) -> SequenceRef {
        self.app.engine.doc.snapshot().active().unwrap().clone()
    }
    fn fx(&self, fx: &str) -> Effect {
        let id: Id = fx[3..].parse().unwrap();
        self.seq().video.iter().flat_map(|t| t.clips.iter().flat_map(|c| c.fx.iter().cloned()).chain(t.fx.iter().cloned()).collect::<Vec<_>>()).find(|e| e.id == id).unwrap()
    }
    /// The number that is told, at a time.
    fn told(&self, fx: &str, at: &str) -> f64 {
        let o = self.ok("param_get", json!({"target": fx, "params": ["threshold"], "at": at}));
        o["params"][0]["value"].as_f64().or_else(|| o["values"]["threshold"].as_f64()).or_else(|| o["automatic"]["threshold"].as_f64()).unwrap_or_else(|| panic!("{o}"))
    }
    fn picture(&self, t: f64) -> Vec<[f32; 4]> {
        let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(W, H) };
        self.app.engine.render_frame(&self.seq(), Time::from_secs(t), &o).unwrap().px
    }
}
/// 99th percentile of what changed, and by how much red and blue parted on average.
fn change(a: &[[f32; 4]], b: &[[f32; 4]]) -> (f32, f32) {
    let mut d: Vec<f32> = a.iter().zip(b).map(|(x, y)| (0..3).map(|k| (y[k] - x[k]).abs()).fold(0.0, f32::max)).collect();
    d.sort_by(f32::total_cmp);
    let mean = |k: usize| a.iter().zip(b).map(|(x, y)| y[k] - x[k]).sum::<f32>() / a.len() as f32;
    (d[d.len() * 99 / 100], mean(0) - mean(2))
}
fn far(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).flat_map(|(x, y)| (0..4).map(move |k| (x[k] - y[k]).abs())).fold(0.0, f32::max)
}

/// The smaller of the usual value and three quarters of the light of the clip there; the number that is stored, told and in use is one, at every moment.
#[test]
fn the_threshold_is_the_smaller_of_the_usual_and_three_quarters_of_the_light() {
    for (name, scene, space, light) in [("lit", LIT, "rec709", 0.45), ("low", LOW_KEY, "rec709", 0.05), ("snow", SNOW, "rec709", 1.0), ("sun", SUN, "slog3-sgamut3cine", 2.0)] {
        let r = Rig::new(name, scene, space);
        for (kind, def) in [("glow", 0.7), ("halation", 0.65), ("light_rays", 0.6)] {
            let f = r.add(kind, json!({}));
            let usual = r.told(&f, "00:00:01:00");
            assert!((usual / def - if space == "rec709" { 1.0 } else { 12f64.powf(0.73) }).abs() < 0.01, "{name} {kind}: {usual}");
            let o = r.ok("fx", json!({"op": "measure", "fx": f}));
            let m = &o["measured"][0];
            let found = r.fx(&f).light.unwrap();
            assert!((found.light as f64 / light - 1.0).abs() < 0.03 && (m["light"].as_f64().unwrap() - found.light as f64).abs() < 1e-3, "{name} {kind}: {found:?} {o}");
            let want = usual.min(0.75 * found.light as f64);
            assert!((m["automatic"].as_f64().unwrap() - want).abs() < 2e-3, "{name} {kind}: {want} {o}");
            for at in ["00:00:00:00", "00:00:01:13", "00:00:03:24"] {
                assert!((r.told(&f, at) - want).abs() < 2e-3, "{name} {kind} at {at}: {} instead of {want}", r.told(&f, at))
            }
            assert_eq!(m["from"] == "the light of the clip", 0.75 * (found.light as f64) < usual, "{o}");
            // the number is the one in use
            let auto = r.picture(2.0);
            r.ok("param_set", json!({"target": f, "values": {"threshold": want}}));
            assert!(far(&auto, &r.picture(2.0)) < 3e-3, "{name} {kind}: {}", far(&auto, &r.picture(2.0)));
            r.ok("fx", json!({"op": "remove", "fx": f}));
        }
    }
}
/// What nothing happened to before is seen then; what is dark stays quiet, and no colour comes into it.
#[test]
fn a_lit_highlight_glows_and_a_low_key_picture_stays_quiet() {
    // what the roadmap calls not quiet: a 99th percentile of 0.031 (light rays at 0.8 on a portrait)
    const QUIET: f32 = 0.031;
    let mut loud = vec![];
    for kind in ["glow", "halation", "light_rays"] {
        let r = Rig::new(&format!("see-{kind}"), LIT, "rec709");
        let bare = r.picture(1.0);
        r.add(kind, json!({}));
        let (before, _) = change(&bare, &r.picture(1.0));
        r.ok("fx", json!({"op": "measure", "target": r.clip}));
        let (after, colour) = change(&bare, &r.picture(1.0));
        println!("SEEN {kind}: {before:.4} before, {after:.4} measured, colour {colour:+.4}");
        assert!(before < 0.011 && after > 0.03 && after > 8.0 * before, "{kind}: {before} {after}");
        // (halation is red by its nature)
        assert!(kind == "halation" || colour.abs() < 4e-3, "{kind}: {colour}");
        let r = Rig::new(&format!("quiet-{kind}"), LOW_KEY, "rec709");
        let bare = r.picture(1.0);
        r.add(kind, json!({}));
        r.ok("fx", json!({"op": "measure", "target": r.clip}));
        let (p99, _) = change(&bare, &r.picture(1.0));
        println!("QUIET {kind}: {p99:.4}");
        // (by the threshold alone it is at that limit for halation, and above it for light rays: what is dim counts less, `found_light::DIM`)
        if p99 >= QUIET {
            loud.push(format!("{kind}: {p99}"))
        }
    }
    assert!(loud.is_empty(), "{loud:?}");
}
/// After a regrade of an agent it is measured again before the step is made: one step, one revision; what it was comes back with the step.
#[test]
fn a_regrade_is_measured_again_in_its_own_step() {
    let r = Rig::new("again", LIT, "rec709");
    let f = r.add("glow", json!({}));
    r.ok("fx", json!({"op": "measure", "fx": f}));
    let first = r.fx(&f).light.unwrap();
    let steps = || r.app.engine.doc.history().len();
    let n = steps();
    let node = r.ok("grade_node", json!({"op": "add", "clip": r.clip}))["node"].clone();
    let node = node.as_str().map(str::to_string).unwrap_or_else(|| format!("node:{}/{node}", &r.clip[5..]));
    let o = r.ok("grade_node", json!({"op": "set", "node": node, "values": {"exposure": -1.0}}));
    assert_eq!(steps(), n + 2, "adding a node and setting it");
    let graded = r.fx(&f).light.unwrap();
    assert!((graded.light / first.light - 0.5).abs() < 0.06 && graded.of != first.of, "{first:?} {graded:?}");
    // the answer has the revision of that state: the next edit of whoever read it goes through
    assert_eq!(o["rev"].as_u64(), Some(r.app.engine.doc.revision()));
    r.ok("grade_node", json!({"op": "set", "node": node, "values": {"exposure": -0.5}, "expect_rev": o["rev"]}));
    r.ok("history", json!({"op": "undo", "count": 1}));
    assert_eq!(r.fx(&f).light, Some(graded));
    r.ok("history", json!({"op": "undo", "count": 2}));
    assert_eq!(r.fx(&f).light, Some(first));
    r.ok("history", json!({"op": "redo", "count": 2}));
    assert_eq!(r.fx(&f).light, Some(graded));
    // what does not change what the effect sees measures nothing: an effect behind it, its own values, another place
    let rev = |tool: &str, a: Value| {
        r.ok(tool, a);
        r.fx(&f).light.unwrap()
    };
    assert_eq!(rev("param_set", json!({"target": f, "values": {"intensity": 80}})), graded);
    assert_eq!(rev("fx", json!({"op": "add", "target": r.clip, "type": "vignette"})), graded);
    // an effect before it does
    let dim = r.ok("fx", json!({"op": "add", "target": r.clip, "type": "vignette", "values": {"amount": 100}, "index": 0}));
    let vignetted = r.fx(&f).light.unwrap();
    assert!(vignetted.of != graded.of && vignetted.light <= graded.light, "{dim} {vignetted:?}");
    // a batch is one step, with the light of its end
    let n = steps();
    r.ok("batch", json!({"ops": [{"tool": "grade_node", "args": {"op": "set", "node": node, "values": {"exposure": -2.0}}}, {"tool": "grade_node", "args": {"op": "set", "node": node, "values": {"exposure": 0.0}}}]}));
    assert_eq!(steps(), n + 1);
    assert!(r.fx(&f).light.unwrap().light > 1.8 * vignetted.light * 0.9, "{:?}", r.fx(&f).light);
    // reset forgets it, as do tracks
    r.ok("fx", json!({"op": "copy", "fx": f, "target": "track:V2"}));
    assert_eq!(r.seq().video[1].fx[0].light, None);
    r.ok("fx", json!({"op": "reset", "fx": f}));
    assert_eq!(r.fx(&f).light, None);
}
/// What a person does is seen at once and is one step; the number follows into that step, for 150 ms, else the old one stands and says so. The same for a drag. Nothing
/// is ever measured behind somebody's back: undo, redo and other drags stay as they are.
#[test]
fn a_persons_edit_is_seen_at_once_and_one_step_with_its_light() {
    let r = Rig::new("person", LIT, "rec709");
    let f = r.add("glow", json!({}));
    r.ok("fx", json!({"op": "measure", "fx": f}));
    let node = r.ok("grade_node", json!({"op": "add", "clip": r.clip}))["node"].clone();
    let node = node.as_str().map(str::to_string).unwrap_or_else(|| format!("node:{}/{node}", &r.clip[5..]));
    let doc = &r.app.engine.doc;
    let exposure = || r.ok("param_get", json!({"target": node, "params": ["exposure"]})).to_string();
    let stale = || {
        let c = r.seq().video[0].clips[0].clone();
        let e = r.fx(&f);
        e.light.unwrap().of != pn_model::found_light::FoundLight::of(&doc.snapshot(), &c, e.id)
    };
    let set = |v: f64| json!({"op": "set", "node": node, "values": {"exposure": v}});
    let person = |v: f64| r.app.call(&Ctx { actor: "person", ..Ctx::none() }, "grade_node", set(v)).unwrap();
    // what was not measured in time is measured all the same, into that step (nothing else happens meanwhile)
    let fresh_at_last = || {
        let t = std::time::Instant::now();
        while stale() {
            assert!(t.elapsed().as_secs() < 30, "it is never measured");
            std::thread::sleep(std::time::Duration::from_millis(5))
        }
    };
    // the passes of the window
    let passes = || {
        let t = std::time::Instant::now();
        while r.app.light_follows() {
            r.app.light_followed(false);
            std::thread::sleep(std::time::Duration::from_millis(4));
            assert!(t.elapsed().as_secs() < 5, "it waits for ever")
        }
        assert!(doc.gesture_base().is_none(), "the gesture is over");
    };
    let mut fresh = 0;
    for k in 0..6 {
        let (n, before) = (doc.history().len(), r.fx(&f).light.unwrap());
        let (state, shown) = (serde_json::to_vec(&*doc.snapshot()).unwrap(), exposure());
        person(if k % 2 == 0 { -1.0 } else { 0.5 });
        assert!(exposure() != shown, "it is seen at once");
        passes();
        let h = doc.history();
        assert_eq!((h.len(), h.last().unwrap().actor.as_str()), (n + 1, "person"));
        assert!(h.last().unwrap().label != "Measure light", "{h:?}");
        fresh += !stale() as u32;
        // in the end it is that of the grade, in this step
        fresh_at_last();
        let after = r.fx(&f).light.unwrap();
        assert!(after.of != before.of && ((after.light / before.light - 1.0).abs() > 0.2), "{before:?} {after:?}");
        let h = doc.history();
        assert_eq!((h.len(), h.last().unwrap().actor.as_str(), doc.gesture_base().is_none()), (n + 1, "person", true));
        assert!(h.last().unwrap().label != "Measure light", "{h:?}");
        // one press takes back the grade and its number, and what was redone is there again
        assert!(doc.undo() && serde_json::to_vec(&*doc.snapshot()).unwrap() == state);
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(doc.can_redo() && doc.redo(), "nothing was measured behind the undo");
    }
    println!("FRESH {fresh} of 6");
    // nobody waits at all: the step stands with the number of before, and gets its own
    let mut late = 0;
    for k in 0..8 {
        let n = doc.history().len();
        person(if k % 2 == 0 { -1.5 } else { 0.5 });
        r.app.light_followed(true);
        assert!(doc.gesture_base().is_none() && doc.history().len() == n + 1);
        late += stale() as u32;
        fresh_at_last();
        let h = doc.history();
        assert_eq!((h.len(), h.last().unwrap().actor.as_str()), (n + 1, "person"));
        assert!(h.last().unwrap().label != "Measure light", "{h:?}");
    }
    assert!(late > 0, "it was never late");
    // undone before the number is there: it stays undone, with the number of before
    let state = serde_json::to_vec(&*doc.snapshot()).unwrap();
    person(-3.0);
    assert!(doc.undo());
    passes_or_none(&r);
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert!(serde_json::to_vec(&*doc.snapshot()).unwrap() == state && doc.can_redo());
    // another drag that begins meanwhile is neither ended nor written into
    person(-2.0);
    doc.gesture_begin("Opacity");
    r.app.gesture_call(&Ctx { actor: "person", ..Ctx::none() }, "param_set", json!({"target": r.clip, "values": {"opacity": 70}})).unwrap();
    let mine = serde_json::to_vec(&*doc.snapshot()).unwrap();
    passes_or_none(&r);
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert!(doc.gesture_base().is_some() && serde_json::to_vec(&*doc.snapshot()).unwrap() == mine);
    doc.gesture_commit();
    r.ok("fx", json!({"op": "measure", "fx": f}));
    // a drag: one step, nothing measured while it goes on, the number at its end
    let (n, first) = (doc.history().len(), r.fx(&f).light.unwrap());
    let mut done = false;
    for k in 0..6 {
        doc.gesture_begin("Exposure");
        for v in [-0.3, -0.7, -4.5 - 0.1 * k as f64] {
            r.app.gesture_call(&Ctx { actor: "person", ..Ctx::none() }, "grade_node", set(v)).unwrap();
            assert_eq!(r.fx(&f).light, Some(first), "nothing is measured while it goes on");
        }
        if !r.app.light_follows_drag() {
            doc.gesture_commit()
        }
        passes();
        assert_eq!((doc.history().len(), doc.history().last().unwrap().label.as_str()), (n + 1, "Exposure"));
        done = !stale();
        let l = r.fx(&f).light.unwrap();
        assert!(!done || l.light < 0.5 * first.light, "{first:?} {l:?}");
        assert!(doc.undo() && r.fx(&f).light == Some(first));
        if done {
            break;
        }
    }
    assert!(done, "no drag was measured in 150 ms in six tries");
    // a drag that an agent's edit ended is not taken up again; the agent's step has the number
    doc.gesture_begin("Exposure");
    r.app.gesture_call(&Ctx { actor: "person", ..Ctx::none() }, "grade_node", set(-2.5)).unwrap();
    assert!(r.app.light_follows_drag());
    r.ok("param_set", json!({"target": r.clip, "values": {"opacity": 90}}));
    let rev = doc.revision();
    passes_or_none(&r);
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert_eq!((doc.revision(), stale()), (rev, false));
}
fn passes_or_none(r: &Rig) {
    for _ in 0..80 {
        r.app.light_followed(false);
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
}
/// A measurement that takes longer than a person waits: the step is made without it and says so, then it is put into that step. Not into another one, not
/// behind an undo, not into a drag that is open; what came in between is measured by itself.
#[test]
fn a_number_that_comes_late_goes_into_its_step() {
    let r = Rig::new("late", LIT, "rec709");
    let f = r.add("glow", json!({}));
    r.ok("fx", json!({"op": "measure", "fx": f}));
    let node = r.ok("grade_node", json!({"op": "add", "clip": r.clip}))["node"].clone();
    let node = node.as_str().map(str::to_string).unwrap_or_else(|| format!("node:{}/{node}", &r.clip[5..]));
    let doc = &r.app.engine.doc;
    let set = |v: f64| json!({"op": "set", "node": node, "values": {"exposure": v}});
    // the step of a person as it stands when nobody waited: the grade, and the light of before
    let step = |v: f64| {
        let light = r.fx(&f).light;
        doc.gesture_begin("Exposure");
        r.app.gesture_call(&Ctx { actor: "person", ..Ctx::none() }, "grade_node", set(v)).unwrap();
        doc.gesture_commit();
        assert_eq!(r.fx(&f).light, light);
        let (p, rev) = doc.now();
        (p, rev)
    };
    let put = |rev: u64, light: f32| {
        let id: Id = f[3..].parse().unwrap();
        let (sid, clip): (Id, Id) = (r.seq().id, r.clip[5..].parse().unwrap());
        doc.amend(rev, |p| {
            let of = pn_model::found_light::FoundLight::of(p, p.seq(sid).unwrap().clip(clip).unwrap(), id);
            p.clip_mut(sid, clip)?.fx.iter_mut().filter(|e| e.id == id).for_each(|e| e.light = Some(pn_model::found_light::FoundLight { light, of }));
            Ok(())
        })
        .unwrap()
    };
    let n = doc.history().len();
    let before = serde_json::to_vec(&*doc.snapshot()).unwrap();
    let (_, rev) = step(-1.0);
    assert!(put(rev, 0.25) && r.fx(&f).light.unwrap().light == 0.25);
    let h = doc.history();
    assert_eq!((h.len(), h.last().unwrap().label.as_str(), doc.revision() > rev), (n + 1, "Exposure", true), "one step, its own name");
    // one undo takes back both, redo brings both
    assert!(doc.undo() && serde_json::to_vec(&*doc.snapshot()).unwrap() == before);
    assert!(doc.redo() && r.fx(&f).light.unwrap().light == 0.25);
    // something else happened: nothing is written
    let (_, rev) = step(-2.0);
    r.ok("param_set", json!({"target": r.clip, "values": {"opacity": 90}}));
    let now = serde_json::to_vec(&*doc.snapshot()).unwrap();
    assert!(!put(rev, 0.1) && serde_json::to_vec(&*doc.snapshot()).unwrap() == now);
    // an undo: redo stays possible
    let (_, rev) = step(-3.0);
    assert!(doc.undo() && !put(rev, 0.1) && !put(doc.revision(), 0.1) && doc.can_redo());
    assert!(doc.redo());
    // a drag that is open
    let rev = doc.revision();
    doc.gesture_begin("Opacity");
    assert!(!put(rev, 0.1));
    doc.gesture_cancel();
}
/// A number of something else (a merge, an older version) is in use, says what it is, and the next edit measures it.
#[test]
fn a_number_of_something_else_says_so() {
    let r = Rig::new("else", LIT, "rec709");
    let f = r.add("glow", json!({}));
    r.ok("fx", json!({"op": "measure", "fx": f}));
    let light = r.fx(&f).light.unwrap();
    let id: Id = f[3..].parse().unwrap();
    let sid = r.seq().id;
    let clip: Id = r.clip[5..].parse().unwrap();
    r.app
        .engine
        .doc
        .edit("From elsewhere", "", |p| {
            p.clip_mut(sid, clip)?.fx.iter_mut().filter(|e| e.id == id).for_each(|e| e.light = Some(pn_model::found_light::FoundLight { light: 0.2, of: light.of ^ 1 }));
            Ok(())
        })
        .unwrap();
    assert!((r.told(&f, "00:00:01:00") - 0.15).abs() < 1e-3);
    let d = schemas::video_fx("glow").unwrap().def("threshold").unwrap();
    let a = pn_render::automatic::automatic(&r.app.engine.doc.snapshot(), &r.seq(), clip, pn_render::automatic::At::Effect(id), d, Time::ZERO).unwrap();
    assert!(a.measured && a.stale, "{a:?}");
    r.ok("param_set", json!({"target": f, "values": {"intensity": 70}}));
    assert_eq!(r.fx(&f).light, Some(light), "the next edit measures it");
}
/// The file keeps it; nonsense in a file is nothing.
#[test]
fn it_is_stored_with_the_clip() {
    let r = Rig::new("file", LIT, "rec709");
    let f = r.add("glow", json!({}));
    r.ok("fx", json!({"op": "measure", "fx": f}));
    let light = r.fx(&f).light.unwrap();
    let p = r.app.engine.doc.snapshot();
    let mut v = serde_json::to_value(&*p).unwrap();
    let back = pn_model::serialize::project_from_str(&v.to_string(), None).unwrap();
    let of = |p: &Project| p.active().unwrap().video[0].clips[0].fx[0].light;
    assert_eq!(of(&back), Some(light));
    fn find(v: &mut Value) -> bool {
        match v {
            Value::Object(o) if o.contains_key("light") && o.contains_key("type") => {
                o["light"]["light"] = json!(-3.0);
                true
            }
            Value::Object(o) => o.values_mut().any(find),
            Value::Array(a) => a.iter_mut().any(find),
            _ => false,
        }
    }
    assert!(find(&mut v));
    let back = pn_model::serialize::project_from_str(&v.to_string(), None).unwrap();
    assert_eq!(of(&back), None);
}
/// What has no light of its own is refused, with the reason.
#[test]
fn what_cannot_be_measured_says_why() {
    let r = Rig::new("no", LIT, "rec709");
    let blur = r.add("gaussian_blur", json!({}));
    assert!(r.no("fx", json!({"op": "measure", "fx": blur})).contains("gaussian_blur"));
    assert!(r.no("fx", json!({"op": "measure", "target": r.clip})).contains("there is no glow"));
    let t = r.ok("fx", json!({"op": "add", "target": "track:V1", "type": "glow"}))["fx"][0].as_str().unwrap().to_string();
    assert!(r.no("fx", json!({"op": "measure", "fx": t})).contains("effects of tracks"));
    assert!(r.no("fx", json!({"op": "measure", "target": "track:V1"})).contains("no light of its own"));
    let adj = r.ok("place", json!({"source": {"kind": "adjustment", "duration": "4"}, "mode": "overwrite", "at": "0", "track": "V2"}))["video"][0].as_str().unwrap().to_string();
    r.ok("fx", json!({"op": "add", "target": adj, "type": "glow"}));
    assert!(r.no("fx", json!({"op": "measure", "target": adj})).contains("adjustment clip"));
    // the threshold that was set stays, and it is said
    let g = r.add("glow", json!({"threshold": 0.9}));
    let o = r.ok("fx", json!({"op": "measure", "fx": g}));
    assert_eq!(o["measured"][0]["threshold"], "set", "{o}");
    assert!((r.told(&g, "00:00:01:00") - 0.9).abs() < 1e-6);
}
