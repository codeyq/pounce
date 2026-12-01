//! The everyday edits as commands: what they say, what they refuse, that a rehearsal says the same as the edit, and that one undo takes all of
//! it back byte for byte.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::serialize::project_bytes;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn footage(p: &mut Project, name: &str, rate: FrameRate, frames: i64) -> Id {
    let d = rate.from_frame(frames);
    let info = MediaInfo {
        duration: d,
        video: vec![VideoStream { codec: "h264".into(), rate, duration: d, width: 1920, height: 1080, frames, par: 1.0, ..Default::default() }],
        audio: vec![AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() }],
        start_tc: Some(90_000),
        tc_rate: Some(rate),
        ..Default::default()
    };
    p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info, offline: true, ..Default::default() })
}
/// V1 and A1: a [0, 50) b [50, 100) gap c [125, 175), linked pairs with media on both sides.
struct Kit {
    app: Arc<App>,
    s: Id,
    m: [Id; 3],
    v: [Id; 3],
    a: [Id; 3],
}
fn kit() -> Kit {
    let mut p = Project::default();
    let m = [footage(&mut p, "clip 10.mov", R, 1000), footage(&mut p, "clip 2.mov", R, 600), footage(&mut p, "slow.mov", FrameRate::new(100, 1), 2000)];
    let (mut v, mut a) = ([0; 3], [0; 3]);
    let (mut cv, mut ca) = (vec![], vec![]);
    for (i, (at, src)) in [(0, 100), (50, 300), (125, 500)].into_iter().enumerate() {
        let link = p.new_id();
        let one = |p: &mut Project| Clip { id: p.new_id(), link, media: m[0], name: format!("c{i}"), start: f(at), dur: f(50), src_in: f(src), ..Default::default() };
        let (x, y) = (one(&mut p), one(&mut p));
        (v[i], a[i]) = (x.id, y.id);
        cv.push(Arc::new(x));
        ca.push(Arc::new(y));
    }
    let (t1, t2) = (p.new_id(), p.new_id());
    let s = p.add_sequence(Sequence {
        name: "EP01".into(),
        rate: R,
        width: 1920,
        height: 1080,
        video: vec![Arc::new(Track { id: t1, clips: cv, ..Default::default() })],
        audio: vec![Arc::new(Track { id: t2, kind: TrackKind::Audio, clips: ca, ..Default::default() })],
        ..Default::default()
    });
    p.active_sequence = s;
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, s, m, v, a }
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    fn no(&self, tool: &str, v: Value) -> String {
        let before = self.app.project();
        let e = match self.app.call(&Ctx::none(), tool, v.clone()) {
            Err(e) => format!("{e:#}"),
            Ok(o) => panic!("{tool} {v} went through: {}", o.json),
        };
        assert!(*self.app.project() == *before, "{tool} {v}: a refusal changed the project");
        e
    }
    /// Rehearsed, done, taken back: the same words, one step, the same bytes.
    fn once(&self, tool: &str, v: Value) -> Value {
        let before = self.app.project();
        let bytes = project_bytes(&before, None).unwrap();
        let mut d = v.clone();
        d["dry_run"] = json!(true);
        let dry = self.call(tool, d);
        assert!(*self.app.project() == *before, "{tool} {v}: the rehearsal changed the project");
        let o = self.call(tool, v.clone());
        assert_eq!(dry["diff"], o["diff"], "{tool} {v}: the rehearsal says something else");
        let after = self.app.project();
        let errors = pn_model::validate::validate(&after);
        assert!(errors.is_empty(), "{tool} {v}: {errors:?}");
        if *after == *before {
            return o;
        }
        assert!(o["diff"].as_object().is_some_and(|d| !d.is_empty()), "{tool} {v}: no words for it: {o}");
        // one step of it takes everything back
        self.app.engine.doc.undo();
        assert!(project_bytes(&self.app.project(), None).unwrap() == bytes, "{tool} {v}: undo");
        self.app.engine.doc.redo();
        assert!(*self.app.project() == *after, "{tool} {v}: redo");
        o
    }
    fn undo(&self) {
        self.app.engine.doc.undo();
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().seq(self.s).cloned().unwrap()
    }
    fn at(&self, id: Id) -> (i64, i64) {
        let s = self.seq();
        let c = s.clip(id).unwrap_or_else(|| panic!("clip {id} is gone"));
        (R.to_frame_round(c.start), R.to_frame_round(c.end()))
    }
    fn clip(&self, id: Id) -> Clip {
        (**self.seq().clip(id).unwrap()).clone()
    }
}
fn c(id: Id) -> String {
    format!("clip:{id}")
}

#[test]
fn gap_is_a_thing() {
    let k = kit();
    let o = k.call("gap", json!({"op": "list"}));
    assert_eq!((o["count"].as_i64(), o["gaps"][0]["gap"].as_str(), o["gaps"][0]["length_f"].as_i64()), (Some(2), Some("V1@100f"), Some(25)));
    assert_eq!(k.call("gap", json!({"op": "list", "longer": "26f"}))["count"], 0);
    let o = k.once("gap", json!({"op": "trim", "gaps": ["V1@110f"], "edge": "tail", "delta": "5f"}));
    assert_eq!((o["applied"].as_str(), o["length_f"].as_i64(), k.at(k.v[2]), k.at(k.a[2])), (Some("+5f"), Some(30), (130, 180), (130, 180)), "{o}");
    k.undo();
    let o = k.once("gap", json!({"op": "trim", "gaps": ["V1@110f"], "edge": "tail", "delta": "-40f"}));
    assert_eq!((o["clamped"].as_bool(), o["applied"].as_str(), o["requested"].as_str(), o["stopped_by"].as_str()), (Some(true), Some("-25f"), Some("-40f"), Some("the gap is closed")), "{o}");
    assert_eq!(k.at(k.v[2]), (100, 150));
    k.undo();
    // the clip beside it instead
    k.once("gap", json!({"op": "trim", "gaps": ["V1@100f"], "edge": "head", "delta": "10f", "ripple": false}));
    assert_eq!((k.at(k.v[1]), k.at(k.a[1]), k.at(k.v[2])), ((50, 110), (50, 110), (125, 175)));
    k.undo();
    k.once("gap", json!({"op": "set", "gaps": ["V1@100f"], "length": "1s"}));
    k.once("gap", json!({"op": "close", "gaps": ["V1@100f", "A1@100f"]}));
    assert_eq!((k.at(k.v[2]), k.at(k.a[2])), ((100, 150), (100, 150)));
    k.undo();
    let o = k.once("gap", json!({"op": "cut", "gaps": ["V1@100f"]}));
    assert_eq!((o["cut"]["length_f"].as_i64(), k.at(k.v[2])), (Some(25), (100, 150)));
    k.once("gap", json!({"op": "paste", "at": "50f"}));
    assert_eq!((k.at(k.v[0]), k.at(k.v[1]), k.at(k.a[2])), ((0, 50), (75, 125), (125, 175)));
    let e = k.no("gap", json!({"op": "close", "gaps": ["V1@10f"]}));
    assert!(e.contains("there is no gap at") && e.contains("the nearest is V1@50f"), "{e}");
    assert!(k.no("gap", json!({"op": "close", "gaps": ["V1"]})).contains("use \"V1@120f\""));
    k.call("edit", json!({"op": "copy", "clips": [c(k.v[0])]}));
    assert!(k.no("gap", json!({"op": "paste", "at": "0f"})).contains("does not hold a gap"));
    k.call("gap", json!({"op": "copy", "gaps": ["V1@50f"]}));
    let o = k.once("gap", json!({"op": "fill", "gaps": ["gap:V1@60f"], "source": {"media": format!("media:{}", k.m[0]), "in": "2s"}}));
    assert_eq!((o["video"].as_array().map(Vec::len), o["audio"].as_array().map(Vec::len)), (Some(1), Some(0)), "{o}");
    k.undo();
    assert!(k.no("gap", json!({"op": "fill", "gaps": ["V1@60f"]})).contains("fill needs source"));
    // a rehearsal leaves the clipboard alone
    k.call("gap", json!({"op": "copy", "gaps": ["V1@50f"]}));
    k.call("gap", json!({"op": "paste", "at": "0f"}));
}
#[test]
fn nudges_of_clips_cuts_and_sound() {
    let k = kit();
    k.once("nudge", json!({"op": "clips", "clips": [c(k.v[2])], "steps": -2, "step": "5f"}));
    assert_eq!((k.at(k.v[2]), k.at(k.a[2])), ((115, 165), (115, 165)));
    let o = k.once("nudge", json!({"op": "clips", "clips": [c(k.v[0])], "by": "-3f"}));
    assert_eq!((o["applied"].as_str(), o["clamped"].as_bool()), (Some("+0f"), Some(true)), "{o}");
    // the cut between a and b: both sides and their sound are one edit point
    let o = k.once("nudge", json!({"op": "cuts", "cuts": [c(k.v[0]) + ".tail", c(k.v[1]) + ".head", c(k.a[0]) + ".tail"], "by": "4f"}));
    assert_eq!((o["cuts"].as_array().unwrap().len(), k.at(k.v[0]), k.at(k.v[1]), k.at(k.a[0]), k.at(k.a[1])), (1, (0, 54), (54, 100), (0, 54), (54, 100)), "{o}");
    // the same as a roll by the same amount
    k.undo();
    k.call("trim", json!({"op": "roll", "clip": c(k.v[1]), "delta": "4f"}));
    assert_eq!((k.at(k.v[0]), k.at(k.a[1])), ((0, 54), (54, 100)));
    k.undo();
    k.once("nudge", json!({"op": "cuts", "cuts": [c(k.v[0]) + ".tail", c(k.v[1]) + ".tail"], "by": "-5f", "how": "ripple"}));
    assert_eq!((k.at(k.v[0]), k.at(k.v[1]), k.at(k.v[2]), k.at(k.a[2])), ((0, 45), (45, 90), (105, 155), (105, 155)));
    k.undo();
    let o = k.once("nudge", json!({"op": "cuts", "cuts": [c(k.v[0]) + ".tail"], "by": "9f", "how": "trim"}));
    assert_eq!((o["clamped"].as_bool(), o["cuts"][0]["applied"].as_str()), (Some(true), Some("+0f")), "{o}");
    // sound by less than a frame is announced
    let o = k.once("nudge", json!({"op": "sound", "clips": [c(k.a[2])], "by": "0.1f"}));
    assert_eq!((o["applied"].as_str(), o["sync_changed"][0]["sound_late_ms"].as_f64(), o["sync_changed"][0]["picture"].as_str()), (Some("+4.000ms"), Some(4.0), Some(c(k.v[2]).as_str())), "{o}");
    let o = k.once("nudge", json!({"op": "sound", "clips": [c(k.a[1])], "by": "480smp", "how": "slip"}));
    assert_eq!((o["sync_changed"][0]["sound_late_ms"].as_f64(), k.at(k.a[1])), (Some(10.0), (50, 100)), "{o}");
    let e = k.no("nudge", json!({"op": "clips", "clips": [c(k.v[2])], "by": "0.5f"}));
    assert!(e.contains("not a whole number of frames") && e.contains("op=sound"), "{e}");
    assert!(k.no("nudge", json!({"op": "sound", "clips": [c(k.v[2])], "by": "3ms"})).contains("is not sound"));
    assert!(k.no("nudge", json!({"op": "cuts", "cuts": ["clip:99999.head"], "by": "1f"})).contains("no clip:99999"));
    assert!(k.no("nudge", json!({"op": "cuts", "cuts": [c(k.v[0])], "by": "1f"})).contains("names no edge"));
    // repeated keys are one step
    let n = k.app.engine.doc.history().len();
    for _ in 0..4 {
        k.app.call(&Ctx { actor: "person", ..Ctx::none() }, "nudge", json!({"op": "cuts", "cuts": [c(k.v[1]) + ".head"], "by": "1f", "merge": true})).unwrap();
    }
    assert_eq!((k.app.engine.doc.history().len(), k.at(k.v[0]).1), (n + 1, 54));
}
/// Edit points that are moved together, by nudge and by a dynamic trim: each edge moves once, by as much as all can give.
#[test]
fn edit_points_that_move_together() {
    let k = kit();
    let e = |id: Id, edge: &str| json!({"clip": c(id), "edge": edge});
    // linked edges that are both named, and both sides of a cut
    for (mode, edits, by, want) in [
        ("ripple", json!([e(k.v[0], "tail"), e(k.a[0], "tail")]), -5, [(0, 45), (45, 95), (120, 170), (0, 45), (45, 95), (120, 170)]),
        ("ripple", json!([e(k.a[1], "head"), e(k.v[1], "head")]), 5, [(0, 50), (50, 95), (120, 170), (0, 50), (50, 95), (120, 170)]),
        ("roll", json!([e(k.v[0], "tail"), e(k.v[1], "head"), e(k.a[0], "tail")]), 4, [(0, 54), (54, 100), (125, 175), (0, 54), (54, 100), (125, 175)]),
        // (the side that makes room goes first, wherever it stands in the list)
        ("resize", json!([e(k.v[0], "tail"), e(k.v[1], "head")]), 4, [(0, 54), (54, 100), (125, 175), (0, 54), (54, 100), (125, 175)]),
        ("resize", json!([e(k.v[1], "head"), e(k.v[0], "tail")]), -4, [(0, 46), (46, 100), (125, 175), (0, 46), (46, 100), (125, 175)]),
        ("resize", json!([e(k.a[2], "tail"), e(k.v[2], "tail")]), 4, [(0, 50), (50, 100), (125, 179), (0, 50), (50, 100), (125, 179)]),
    ] {
        let all = |k: &Kit| [k.v, k.a].concat().iter().map(|i| k.at(*i)).collect::<Vec<_>>();
        let o = k.once("trim", json!({"op": "dynamic", "mode": mode, "edits": edits, "delta": format!("{by}f")}));
        assert_eq!((o["delta"]["f"].as_i64(), all(&k)), (Some(i64::abs(by)), want.to_vec()), "{mode} {o}");
        k.undo();
        let cuts: Vec<String> = edits.as_array().unwrap().iter().map(|x| format!("{}.{}", x["clip"].as_str().unwrap(), x["edge"].as_str().unwrap())).collect();
        let o = k.once("nudge", json!({"op": "cuts", "how": if mode == "resize" { "trim" } else { mode }, "cuts": cuts, "by": format!("{by}f")}));
        assert_eq!((o["cuts"][0]["applied"].as_str(), all(&k)), (Some(format!("{by:+}f").as_str()), want.to_vec()), "{mode} {o}");
        k.undo();
    }
    // the sound is cut later than the picture (a split edit): it goes along once, also when it is named
    k.app.engine.doc.edit("", "", |p| {
        for (i, start, len) in [(0, 0, 54), (1, 54, 46)] {
            let x = p.clip_mut(k.s, k.a[i])?;
            (x.start, x.dur, x.src_in) = (f(start), f(len), x.src_in + f(start) - x.start);
        }
        Ok(())
    }).unwrap();
    let four = [c(k.v[0]) + ".tail", c(k.v[1]) + ".head", c(k.a[0]) + ".tail", c(k.a[1]) + ".head"];
    k.once("nudge", json!({"op": "cuts", "cuts": four, "by": "3f"}));
    assert_eq!((k.at(k.v[0]), k.at(k.v[1]), k.at(k.a[0]), k.at(k.a[1])), ((0, 53), (53, 100), (0, 57), (57, 100)));
    k.undo();
    let edits = json!([e(k.v[0], "tail"), e(k.v[1], "head"), e(k.a[0], "tail"), e(k.a[1], "head")]);
    k.once("trim", json!({"op": "dynamic", "mode": "roll", "edits": edits, "delta": "3f"}));
    assert_eq!((k.at(k.v[0]), k.at(k.v[1]), k.at(k.a[0]), k.at(k.a[1])), ((0, 53), (53, 100), (0, 57), (57, 100)));
    // edits of tracks that are not linked, at one time: that time closes once, by what the shortest can give
    let k = kit();
    k.app.engine.doc.edit("", "", |p| {
        let x = Arc::new(Clip { id: p.new_id(), media: k.m[1], start: f(20), dur: f(30), src_in: f(563), ..Default::default() });
        let t = Track { id: p.new_id(), clips: vec![x], ..Default::default() };
        p.seq_mut(k.s)?.video.push(Arc::new(t));
        Ok(())
    }).unwrap();
    let x = k.seq().video[1].clips[0].id;
    assert_eq!(k.at(x), (20, 50));
    for (by, got) in [(-5, -5), (-40, -29)] {
        let edits = json!([e(k.v[0], "tail"), e(x, "tail")]);
        let o = k.once("trim", json!({"op": "dynamic", "mode": "ripple", "edits": edits, "delta": format!("{by}f")}));
        assert_eq!((k.at(k.v[0]).1, k.at(x).1, k.at(k.v[1]), k.at(k.a[2])), (50 + got, 50 + got, (50 + got, 100 + got), (125 + got, 175 + got)), "{o}");
        k.undo();
        let o = k.once("nudge", json!({"op": "cuts", "how": "ripple", "cuts": [c(k.v[0]) + ".tail", c(x) + ".tail"], "by": format!("{by}f")}));
        assert_eq!((k.at(k.v[0]).1, k.at(x).1, k.at(k.v[1]), k.at(k.a[2])), (50 + got, 50 + got, (50 + got, 100 + got), (125 + got, 175 + got)), "{o}");
        assert_eq!((o["cuts"][0]["applied"].as_str(), o["clamped"].as_bool()), (Some(format!("{got}f").as_str()), (by != got).then_some(true)), "{o}");
        k.undo();
        // the same of cuts that roll and of edges alone
        for how in ["roll", "trim"] {
            let o = k.once("nudge", json!({"op": "cuts", "how": how, "cuts": [c(k.v[2]) + ".tail", c(x) + ".tail"], "by": format!("{by}f")}));
            assert_eq!((k.at(x).1, k.at(k.v[2]).1, k.at(k.a[2]).1), (50 + got, 175 + got, 175 + got), "{how} {o}");
            k.undo();
        }
    }
    // at two times: what follows the second moves by both, and the one that has seven frames left stops both
    for (by, got) in [(5, 5), (40, 7)] {
        k.once("trim", json!({"op": "dynamic", "mode": "ripple", "edits": [e(k.v[1], "tail"), e(x, "tail")], "delta": format!("{by}f")}));
        assert_eq!((k.at(x).1, k.at(k.v[1]), k.at(k.v[2])), (50 + got, (50 + got, 100 + 2 * got), (125 + 2 * got, 175 + 2 * got)));
        k.undo();
        let o = k.once("nudge", json!({"op": "cuts", "how": "ripple", "cuts": [c(k.v[1]) + ".tail", c(x) + ".tail"], "by": format!("{by}f")}));
        assert_eq!((k.at(x).1, k.at(k.v[1]), k.at(k.v[2])), (50 + got, (50 + got, 100 + 2 * got), (125 + 2 * got, 175 + 2 * got)), "{o}");
        assert!(o["cuts"].as_array().unwrap().iter().all(|r| r["applied"] == format!("+{got}f")), "{o}");
        k.undo();
    }
    // two edges that each take a third one along, and are not each other's: it moves once; a ripple would open twice for it and is refused
    k.app.engine.doc.edit("", "", |p| {
        let link = p.new_id();
        let one = |p: &mut Project, at: i64, len: i64| Arc::new(Clip { id: p.new_id(), link, media: k.m[0], start: f(at), dur: f(len), src_in: f(100), ..Default::default() });
        let (v, w1, w2, s) = (one(p, 300, 48), one(p, 300, 20), one(p, 320, 28), one(p, 300, 50));
        let q = p.seq_mut(k.s)?;
        Arc::make_mut(&mut q.video[0]).clips.push(v);
        Arc::make_mut(&mut q.video[1]).clips.extend([w1, w2]);
        Arc::make_mut(&mut q.audio[0]).clips.push(s);
        Ok(())
    }).unwrap();
    let q = k.seq();
    let (third, w, s) = (q.video[0].clips[3].id, q.video[1].clips[2].id, q.audio[0].clips[3].id);
    for (tool, mut a) in [
        ("nudge", json!({"op": "cuts", "how": "trim", "cuts": [c(w) + ".tail", c(s) + ".tail"], "by": "-2f"})),
        ("trim", json!({"op": "dynamic", "mode": "resize", "edits": [e(w, "tail"), e(s, "tail")], "delta": "-2f"})),
        ("trim", json!({"op": "resize", "edits": [e(w, "tail"), e(s, "tail")], "delta": "-2f"})),
    ] {
        k.once(tool, a.clone());
        assert_eq!((k.at(third).1, k.at(w).1, k.at(s).1), (346, 346, 348), "{tool} {a}");
        k.undo();
        match a["op"].as_str().unwrap() {
            "cuts" => a["how"] = json!("ripple"),
            "dynamic" => a["mode"] = json!("ripple"),
            _ => a["op"] = json!("ripple"),
        }
        let said = k.no(tool, a);
        assert!(said.contains(&format!("clip:{third} would move twice")), "{said}");
    }
}
/// Several edges at once by `trim`: each once, by what all can give; the ways of one command for several are those for one.
#[test]
fn trims_of_several_edges() {
    let k = kit();
    let e = |id: Id, edge: &str| json!({"clip": c(id), "edge": edge});
    let all = |k: &Kit| [k.v, k.a].concat().iter().map(|i| k.at(*i)).collect::<Vec<_>>();
    let two = |x: &[(i64, i64)]| [x, x].concat();
    // a cut and an edge; the row of each, the amount of the first on top
    let o = k.once("trim", json!({"op": "resize", "edits": [e(k.v[0], "tail"), e(k.v[1], "head"), e(k.v[2], "head")], "delta": "-9f"}));
    assert_eq!(all(&k), two(&[(0, 41), (41, 100), (116, 175)]), "{o}");
    assert_eq!((o["requested_f"].as_i64(), o["applied_f"].as_i64(), o["clamped"].as_bool(), o["edits"].as_array().unwrap().len()), (Some(-9), Some(-9), Some(false), 3), "{o}");
    assert_eq!(o["edits"][2], json!({"clip": c(k.v[2]), "edge": "head", "requested_f": -9, "applied_f": -9, "clamped": false}));
    k.undo();
    // what stops one of them stops all, and who it is
    for (op, edits, by, got, why) in [
        ("resize", json!([e(k.v[0], "tail"), e(k.v[1], "head"), e(k.v[2], "head")]), -60, -25, format!("clip:{} on V1 is beside clip:{}", k.v[1], k.v[2])),
        ("roll", json!([e(k.v[0], "tail"), e(k.v[2], "tail")]), 60, 49, format!("clip:{} on V1 keeps at least one frame", k.v[1])),
        ("ripple", json!([e(k.v[0], "tail"), e(k.v[2], "tail")]), 900, 450, format!("the media of clip:{} on V1 ends there", k.v[2])),
    ] {
        let o = k.once("trim", json!({"op": op, "edits": edits, "delta": format!("{by}f")}));
        assert_eq!((o["applied_f"].as_i64(), o["clamped"].as_bool()), (Some(got), Some(true)), "{op} {o}");
        assert!(o["stopped_by"].as_str().unwrap().starts_with(&why), "{op} {why} {o}");
        k.undo();
    }
    // over what is beside it, as one edge does; to a place, from the first of them
    k.once("trim", json!({"op": "resize", "edits": [e(k.v[0], "tail"), e(k.v[2], "tail")], "delta": "20f", "overwrite": true}));
    assert_eq!(all(&k), two(&[(0, 70), (70, 100), (125, 195)]));
    k.undo();
    k.once("trim", json!({"op": "ripple", "edits": [e(k.v[1], "tail"), e(k.v[0], "tail")], "to": "90f"}));
    assert_eq!(all(&k), two(&[(0, 40), (40, 80), (105, 155)]));
    k.undo();
    // a head and a tail at one time on tracks that are not linked go against each other: both open it
    let o = k.once("trim", json!({"op": "ripple", "edits": [e(k.v[0], "tail"), e(k.a[1], "head")], "delta": "10f", "linked": false}));
    assert_eq!(all(&k), [(0, 60), (60, 110), (135, 185), (0, 50), (50, 110), (135, 185)], "{o}");
    assert_eq!((o["edits"][0]["applied_f"].as_i64(), o["edits"][1]["applied_f"].as_i64()), (Some(10), Some(-10)), "{o}");
    assert!(o["sync_changed"].is_null(), "{o}");
    k.undo();
    // one edge of a list is the command for one
    for (op, over) in [("resize", false), ("resize", true), ("ripple", false), ("roll", false)] {
        for edge in ["head", "tail"] {
            for by in [-7, 12, 200, -200] {
                let mut a = json!({"op": op, "clip": c(k.v[1]), "edge": edge, "delta": format!("{by}f")});
                if over {
                    a["overwrite"] = json!(true);
                }
                let one = k.call("trim", a.clone());
                let every = |k: &Kit| k.seq().tracks().flat_map(|t| t.clips.iter().map(|c| (c.id, c.start, c.dur, c.src_in)).collect::<Vec<_>>()).collect::<Vec<_>>();
                let at = every(&k);
                if one["applied_f"] != 0 {
                    k.undo();
                }
                a.as_object_mut().unwrap().retain(|n, _| n != "clip" && n != "edge");
                a["edits"] = json!([e(k.v[1], edge)]);
                let o = k.call("trim", a);
                assert_eq!((&o["applied_f"], &o["requested_f"], &o["clamped"], every(&k)), (&one["applied_f"], &one["requested_f"], &one["clamped"], at), "{op} {over} {edge} {by}");
                if one["applied_f"] != 0 {
                    k.undo();
                }
            }
        }
    }
    // repeated keys are one step, and what is asked twice is refused
    let n = k.app.engine.doc.position().0;
    for _ in 0..4 {
        k.app.call(&Ctx { actor: "person", ..Ctx::none() }, "trim", json!({"op": "resize", "edits": [e(k.v[0], "tail"), e(k.v[1], "head")], "delta": "1f", "merge": true})).unwrap();
    }
    assert_eq!((k.app.engine.doc.position().0, k.at(k.v[0]).1), (n + 1, 54));
    assert!(k.no("trim", json!({"op": "resize", "clip": c(k.v[0]), "edits": [e(k.v[0], "tail")], "delta": "1f"})).contains("not both"));
    let said = k.no("trim", json!({"op": "roll", "edits": [], "delta": "1f"}));
    assert!(said.contains("edits"), "{said}");
    assert!(k.no("trim", json!({"op": "ripple", "edits": [e(k.v[0], "tail")]})).contains("needs delta or to"));
}
#[test]
fn lengths_in_words_and_numbers() {
    let k = kit();
    let o = k.once("duration", json!({"op": "set", "clips": ["track:V1"], "length": "00:00:01:15"}));
    assert_eq!(o["clips"].as_array().unwrap().len(), 3, "{o}");
    assert_eq!((k.at(k.v[0]), k.at(k.v[1]), k.at(k.v[2]), k.at(k.a[2])), ((0, 40), (40, 80), (105, 145), (105, 145)));
    k.once("duration", json!({"op": "set", "clips": [c(k.v[0])], "by": "-0.4s"}));
    assert_eq!(k.at(k.v[0]), (0, 30));
    let o = k.once("duration", json!({"op": "set", "clips": [c(k.v[1])], "length": "80f", "keep": "source"}));
    assert_eq!((o["clips"][0]["now_f"].as_i64(), k.clip(k.v[1]).speed, k.clip(k.a[1]).speed), (Some(80), 0.5, 0.5), "{o}");
    let e = k.no("duration", json!({"op": "set", "clips": ["track:V1"], "length": "60s"}));
    assert!(e.contains("nothing was changed") && e.contains("can be at most 900 frames") && e.contains("can be at most 500 frames"), "{e}");
    let o = k.once("duration", json!({"op": "set", "clips": [c(k.v[0])], "length": "60s", "at_most": true}));
    assert_eq!((o["clamped"].as_bool(), o["clips"][0]["now_f"].as_i64(), o["clips"][0]["requested_f"].as_i64()), (Some(true), Some(900), Some(1500)), "{o}");
    let o = k.call("duration", json!({"op": "get", "clips": [c(k.v[2])]}));
    assert_eq!((o["clips"][0]["length"]["tc"].as_str(), o["clips"][0]["longest_f"].as_i64()), (Some("00:00:01:15"), Some(500)), "{o}");
    assert!(k.no("duration", json!({"op": "set", "clips": [c(k.v[0])], "length": "2s", "by": "1s"})).contains("not both"));
}
#[test]
fn replace_aligns_and_keeps() {
    let k = kit();
    let first = |id: Id, at: i64| R.to_frame(k.clip(id).source_time(f(at)));
    let o = k.once("replace", json!({"op": "clip", "clip": c(k.v[1]), "source": format!("media:{}", k.m[1]), "align": "playhead", "at": "60f", "source_at": "200f"}));
    assert_eq!((first(k.v[1], 60), first(k.a[1], 60), k.at(k.v[1]), o["video"][0].as_str()), (200, 200, (50, 100), Some(c(k.v[1]).as_str())), "{o}");
    k.once("replace", json!({"op": "clip", "clip": c(k.v[0]), "source": {"media": format!("media:{}", k.m[1]), "in": "10f", "out": "110f"}, "align": "fit"}));
    assert_eq!((k.clip(k.v[0]).speed, k.clip(k.a[0]).speed), (2.0, 2.0));
    // the timecode of the source
    k.once("replace", json!({"op": "clip", "clip": c(k.v[2]), "source": format!("media:{}", k.m[1]), "align": "playhead", "at": "125f", "source_at": "01:00:04:00"}));
    assert_eq!(first(k.v[2], 125), 100);
    let e = k.no("replace", json!({"op": "clip", "clip": c(k.v[2]), "source": format!("media:{}", k.m[1]), "align": "playhead", "at": "150f", "source_at": "3f"}));
    assert!(e.contains("3 of 25 frames before it"), "{e}");
    assert!(k.no("replace", json!({"op": "clip", "clip": c(k.v[2]), "source": format!("media:{}", k.m[1]), "align": "playhead"})).contains("source viewer does not show"));
    // keep nothing
    k.call("param_set", json!({"target": c(k.v[2]), "values": {"opacity": 40}}));
    k.once("replace", json!({"op": "clip", "clip": c(k.v[2]), "source": format!("media:{}", k.m[0]), "keep": []}));
    assert!(k.clip(k.v[2]).video.is_empty());
    // every use of an item
    let k = kit();
    let e = k.no("replace", json!({"op": "media", "media": format!("media:{}", k.m[0]), "with": format!("media:{}", k.m[2])}));
    assert!(e.contains("does not cover") && e.contains(&format!("{} uses 20.000 s to 22.000 s, the other has 20.000 s", c(k.v[2]))), "{e}");
    k.call("edit", json!({"op": "delete", "clips": [c(k.v[2])]}));
    let o = k.once("replace", json!({"op": "media", "media": format!("media:{}", k.m[0]), "with": format!("media:{}", k.m[1])}));
    assert_eq!((o["replaced"].as_i64(), k.clip(k.v[1]).media, k.clip(k.a[1]).src_in), (Some(4), k.m[1], f(300)), "{o}");
}
/// Forwards, backwards, fast, slow, ramped, frozen, nested: the frame that is found is the one the model shows, and the way back leads home.
#[test]
fn match_frame_both_ways() {
    let k = kit();
    k.call("speed", json!({"op": "set", "clips": [c(k.v[0])], "speed": 2, "ripple": false, "keep_duration": true}));
    k.call("speed", json!({"op": "set", "clips": [c(k.v[1])], "reverse": true, "ripple": false}));
    k.call("place", json!({"source": {"media": format!("media:{}", k.m[2]), "in": "0f", "out": "400f"}, "mode": "overwrite", "at": "200f"}));
    k.call("edit", json!({"op": "freeze", "clips": [c(k.v[2])], "at": "140f", "dur": "20f"}));
    let p = k.app.project();
    let s = k.seq();
    let mut found = 0;
    for t in &s.video {
        for cl in &t.clips {
            for n in [0, 1, 7, 20, 33] {
                let at = cl.start + f(n);
                if !cl.contains(at) {
                    continue;
                }
                let o = k.call("match_frame", json!({"op": "source", "clip": c(cl.id), "at": format!("{}f", R.to_frame(at))}));
                let m = p.media.get(&cl.media).unwrap();
                let r = m.info.video[0].rate;
                let want = r.to_frame(p.shown(cl, TrackKind::Video, at).t);
                assert_eq!((o["media"].as_str(), o["source_at"]["f"].as_i64()), (Some(format!("media:{}", cl.media).as_str()), Some(want)), "{o}");
                // back: this clip is among the places, at a frame that shows exactly that
                let b = k.call("match_frame", json!({"op": "timeline", "media": o["media"], "source_at": format!("{want}f")}));
                let hit = b["places"].as_array().unwrap().iter().find(|x| x["clip"] == json!(c(cl.id))).unwrap_or_else(|| panic!("{} at {n}: {b}", cl.id));
                assert_eq!(hit["exact"], true, "{hit}");
                let there = f(hit["at"]["f"].as_i64().unwrap());
                assert_eq!(r.to_frame(p.shown(cl, TrackKind::Video, there).t), want);
                assert!(there <= at, "the first moment that shows it");
                found += 1;
            }
        }
    }
    assert!(found > 20, "{found}");
    // the topmost picture without a name; the timecode of the source; elsewhere
    let o = k.call("match_frame", json!({"op": "source", "at": "0f"}));
    assert_eq!((o["source_at"]["f"].as_i64(), o["source_at"]["tc"].as_str()), (Some(100), Some("01:00:04:00")), "{o}");
    k.call("edit", json!({"op": "duplicate", "clips": [c(k.v[0])], "dt": "400f"}));
    let o = k.call("match_frame", json!({"op": "elsewhere", "clip": c(k.v[0]), "at": "10f"}));
    assert_eq!((o["count"].as_i64(), o["places"][0]["at"]["f"].as_i64()), (Some(1), Some(410)), "{o}");
    // uses: as a scan of the model
    let u = k.call("match_frame", json!({"op": "uses", "media": format!("media:{}", k.m[0])}));
    let scan: Vec<String> = k.app.project().sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).filter(|x| x.media == k.m[0]).map(|x| c(x.id)).collect();
    assert_eq!(u["uses"].as_array().unwrap().iter().map(|x| x["clip"].as_str().unwrap().to_string()).collect::<Vec<_>>(), scan);
    // through a compound clip, whose timeline is named in what uses it
    let o = k.call("compound", json!({"op": "create", "clips": [c(k.v[1]), c(k.a[1])], "name": "inner"}));
    let inner = o["clip"].clone();
    let o = k.call("match_frame", json!({"op": "source", "clip": inner, "at": "60f"}));
    assert_eq!((o["source_at"]["f"].as_i64(), o["through"][0]["name"].as_str()), (Some(300 + 49 - 10), Some("inner")), "{o}");
    let u = k.call("match_frame", json!({"op": "uses", "media": format!("media:{}", k.m[0])}));
    assert!(u["uses"].as_array().unwrap().iter().any(|x| x["nested_in"][0] == json!(format!("timeline:{}", k.s))), "{u}");
    assert!(k.no("match_frame", json!({"op": "source", "at": "1900f"})).contains("no footage"));
    assert!(k.no("match_frame", json!({"op": "timeline", "media": format!("media:{}", k.m[1]), "source_at": "100s"})).contains("outside of"));
}
#[test]
fn timelines_from_bins() {
    let k = kit();
    let bin = k.call("media_set", json!({"op": "bin_create", "name": "Day 1"}))["bin"].clone();
    let sub = k.call("media_set", json!({"op": "bin_create", "name": "Cam A", "parent": bin}))["bin"].clone();
    k.call("media_set", json!({"op": "bin_move", "ids": [format!("media:{}", k.m[0]), format!("media:{}", k.m[2])], "bin": bin}));
    k.call("media_set", json!({"op": "bin_move", "ids": [format!("media:{}", k.m[1])], "bin": sub}));
    let names = |o: &Value| o["media"].as_array().unwrap().iter().map(|m| pn_commands::id_of(m).unwrap()).collect::<Vec<_>>();
    // clip 2 before clip 10, what is in bins inside is found with bin:
    let o = k.once("timeline_build", json!({"op": "media", "text": "bin:\"day 1\"", "order": "name", "gap": "10f", "name": "string-out"}));
    assert_eq!(names(&o), [k.m[1], k.m[0], k.m[2]], "{o}");
    let p = k.app.project();
    let s = p.seq(pn_commands::id_of(&o["timeline"]).unwrap()).unwrap();
    assert_eq!((s.name.as_str(), p.active_sequence == s.id, s.video[0].clips.iter().map(|c| R.to_frame(c.start)).collect::<Vec<_>>()), ("string-out", true, vec![0, 610, 1620]));
    let o = k.call("timeline_build", json!({"op": "media", "bin": bin, "order": "duration", "descending": true, "activate": false}));
    assert_eq!(names(&o), [k.m[0], k.m[2]]);
    assert_ne!(k.app.project().active_sequence, pn_commands::id_of(&o["timeline"]).unwrap());
    let o = k.once("timeline_build", json!({"op": "media", "media": [format!("media:{}", k.m[1]), format!("media:{}", k.m[0])], "trim_ends": "20f", "transition": "cross_dissolve", "transition_length": "1s"}));
    assert_eq!((names(&o), o["notes"].as_array().unwrap().len()), (vec![k.m[1], k.m[0]], 0), "{o}");
    let o = k.once("timeline_build", json!({"op": "handles", "timeline": format!("timeline:{}", k.s), "handles": "12f"}));
    let s = k.app.project().seq(pn_commands::id_of(&o["timeline"]).unwrap()).cloned().unwrap();
    assert_eq!(s.video[0].clips.iter().map(|x| (R.to_frame(x.start), R.to_frame(x.dur), R.to_frame(x.src_in))).collect::<Vec<_>>(), [(0, 74, 88), (74, 74, 288), (148, 74, 488)]);
    assert!(k.no("timeline_build", json!({"op": "media"})).contains("needs media (ids), bin or text"));
    assert!(k.no("timeline_build", json!({"op": "media", "media": ["media:9999"]})).contains("no media:9999"));
}
#[test]
fn flags_are_many_and_found() {
    let k = kit();
    k.once("flag", json!({"op": "add", "ids": [format!("media:{}", k.m[0])], "colors": ["pink", "green", "pink"]}));
    k.once("flag", json!({"op": "add", "clips": [c(k.v[1])], "colors": ["blue"]}));
    let p = k.app.project();
    assert_eq!((p.media[&k.m[0]].flags.clone(), k.clip(k.v[1]).flags), (vec![LabelColor::Green, LabelColor::Pink], vec![LabelColor::Blue]));
    let found = |s: &str| k.call("select", json!({"clips": [s]}))["count"].as_i64().unwrap();
    assert_eq!((found("flag:pink"), found("flag:blue"), found("flag:any"), found("flag:teal"), found("track:V1 and not flag:blue")), (6, 1, 6, 0, 2));
    let o = k.call("media_get", json!({"text": "flag:pink flag:green"}));
    assert_eq!((o["total"].as_i64(), o["items"][0]["flags"].clone()), (Some(1), json!(["green", "pink"])));
    k.once("flag", json!({"op": "remove", "ids": [format!("media:{}", k.m[0])], "colors": ["pink"]}));
    let o = k.call("flag", json!({"op": "list"}));
    assert_eq!(o["flags"].as_array().unwrap().iter().map(|x| x["color"].as_str().unwrap()).collect::<Vec<_>>(), ["green", "blue"], "{o}");
    k.once("flag", json!({"op": "set", "clips": [c(k.v[1])], "colors": ["orange"]}));
    k.once("flag", json!({"op": "clear", "clips": [c(k.v[1])]}));
    assert!(k.no("flag", json!({"op": "add", "clips": [c(k.v[1])], "colors": ["mauve"]})).contains("unknown colour 'mauve'"));
    assert!(k.no("flag", json!({"op": "add", "colors": ["pink"]})).contains("name clips"));
}
#[test]
fn crops_by_side_percent_and_shape() {
    let k = kit();
    let crop = |id: Id| k.clip(id).video.value(schemas::clip_video(), "crop", Time::ZERO);
    k.once("crop", json!({"op": "set", "clips": [c(k.v[0])], "left": "10%", "top": "54px", "bottom": 20, "soft": 12}));
    assert_eq!(crop(k.v[0]), [192.0, 0.0, 54.0, 20.0]);
    k.once("crop", json!({"op": "set", "clips": [c(k.v[0])], "right": "25%", "stays": true}));
    assert_eq!(crop(k.v[0]), [192.0, 480.0, 54.0, 20.0]);
    let o = k.call("crop", json!({"op": "get", "clips": [c(k.v[0])]}));
    assert_eq!((o["clips"][0]["percent"]["right"].as_f64(), o["clips"][0]["stays"].as_bool(), o["clips"][0]["soft"].as_f64()), (Some(25.0), Some(true), Some(12.0)), "{o}");
    k.once("crop", json!({"op": "aspect", "clips": [c(k.v[0])], "ratio": "2.4:1"}));
    assert_eq!(crop(k.v[0]), [0.0, 0.0, 140.0, 140.0]);
    k.once("crop", json!({"op": "aspect", "clips": [c(k.v[0])], "ratio": "9:16", "x": 0}));
    assert_eq!(crop(k.v[0]), [0.0, 1920.0 - 607.5, 0.0, 0.0]);
    let e = k.no("crop", json!({"op": "set", "clips": [c(k.v[0])], "left": "40%"}));
    assert!(e.contains("nothing would be left"), "{e}");
    assert!(k.no("crop", json!({"op": "set", "clips": [c(k.v[0])], "left": "140%"})).contains("out of range: 0 to 1920 px"));
    assert!(k.no("crop", json!({"op": "set", "clips": [c(k.a[0])], "left": 1})).contains("is not a picture"));
    k.once("crop", json!({"op": "reset", "clips": [c(k.v[0])]}));
    assert!(k.clip(k.v[0]).video.is_empty());
    // animated: a key where it was asked for
    k.call("keyframe", json!({"op": "add", "target": c(k.v[0]), "param": "crop", "at": "0f", "value": [0, 0, 0, 0]}));
    k.once("crop", json!({"op": "set", "clips": [c(k.v[0])], "left": "50%", "at": "25f"}));
    let x = k.clip(k.v[0]).video;
    assert_eq!((x.keys("crop").unwrap().len(), x.value(schemas::clip_video(), "crop", f(25))[0]), (2, 960.0));
    assert!(k.no("crop", json!({"op": "set", "clips": [c(k.v[0])], "left": "5%", "at": "200f"})).contains("is not inside"));
}
#[test]
fn fades_are_set_to_the_playhead_and_refused_when_too_long() {
    let k = kit();
    k.once("fade", json!({"op": "set", "clips": [c(k.v[0])], "in": "12f", "out": "0.4s", "curve": "s_curve", "linked": false}));
    let x = k.clip(k.v[0]);
    assert_eq!((x.fade_in, x.fade_out, x.video.to_view(schemas::clip_video(), None)["fade_curve"].clone()), (f(12), f(10), json!("s_curve")));
    k.once("fade", json!({"op": "to_playhead", "clips": [c(k.v[1])], "edge": "out", "at": "80f"}));
    assert_eq!(k.clip(k.v[1]).fade_out, f(20));
    k.once("fade", json!({"op": "set", "clips": [c(k.a[0])], "in": "5f", "curve_in": "exponential", "curve_out": "linear"}));
    let e = k.no("fade", json!({"op": "set", "clips": [c(k.v[0])], "in": "45f"}));
    assert!(e.contains("fades of 45 and 10 frames do not fit, together they can have 50"), "{e}");
    assert!(k.no("fade", json!({"op": "set", "clips": [c(k.v[0])], "curve": "equal_power"})).contains("use linear, s_curve, exponential, logarithmic"));
    assert!(k.no("fade", json!({"op": "to_playhead", "clips": [c(k.v[0])], "edge": "in", "at": "90f"})).contains("is not inside"));
    k.once("fade", json!({"op": "clear", "clips": [c(k.v[0])], "edge": "in"}));
    assert_eq!((k.clip(k.v[0]).fade_in, k.clip(k.v[0]).fade_out), (Time::ZERO, f(10)));
}
/// First and last frame show exactly the parts; in between position and zoom follow the ease together.
#[test]
fn pan_and_zoom_from_part_to_part() {
    let k = kit();
    let s = k.seq();
    // where a point of the frame lies in the picture
    let part = |id: Id, n: i64| {
        let x = k.clip(id);
        let lt = x.local_time(x.start + f(n));
        let g = pn_render::geometry(&x, lt, 1920.0, 1080.0, &s, 1920, 1080);
        let at = |px: f64, py: f64| { let v = g.inv.apply([px, py, 1.0]); (v[0] / v[2] * 1920.0, v[1] / v[2] * 1080.0) };
        let (a, b) = (at(0.0, 0.0), at(1920.0, 1080.0));
        [a.0, a.1, b.0 - a.0, b.1 - a.1]
    };
    let near = |a: [f64; 4], b: [f64; 4]| assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.02), "{a:?} {b:?}");
    k.once("pan_zoom", json!({"op": "set", "clips": [c(k.v[0])], "start": {"x": "10%", "y": 100, "w": 960}, "end": {"zoom": 1.25, "cx": 0.6, "cy": 0.5}}));
    near(part(k.v[0], 0), [192.0, 100.0, 960.0, 540.0]);
    near(part(k.v[0], 49), [0.6 * 1920.0 - 768.0, 540.0 - 432.0, 1536.0, 864.0]);
    // the middle: zoom and position are half way of the ease
    let z = |n: i64| 1920.0 / part(k.v[0], n)[2];
    for n in 0..50 {
        let e = bezier_ease(0.42, 0.0, 0.58, 1.0, n as f32 / 49.0) as f64;
        assert!((z(n) - (2.0 + (1.25 - 2.0) * e)).abs() < 1e-3, "frame {n}: {} {e}", z(n));
    }
    k.once("pan_zoom", json!({"op": "swap", "clips": [c(k.v[0])]}));
    near(part(k.v[0], 49), [192.0, 100.0, 960.0, 540.0]);
    for (preset, a, b) in [("zoom_in", [0.0, 0.0, 1920.0, 1080.0], [160.0, 90.0, 1600.0, 900.0]), ("pan_right", [0.0, 90.0, 1600.0, 900.0], [320.0, 90.0, 1600.0, 900.0])] {
        k.once("pan_zoom", json!({"op": "set", "clips": [c(k.v[1])], "preset": preset, "amount": 1.2, "ease": "linear"}));
        near(part(k.v[1], 0), a);
        near(part(k.v[1], 49), b);
        let (m, g) = (part(k.v[1], 24), part(k.v[1], 25));
        // what only moves goes evenly; what is enlarged does so evenly in scale
        let (x, y) = if preset == "pan_right" { (m[0] + g[0], a[0] + b[0]) } else { (1920.0 / m[2] + 1920.0 / g[2], 1920.0 / a[2] + 1920.0 / b[2]) };
        assert!((x - y).abs() < 0.1, "{preset} {m:?} {g:?}");
    }
    // every ready-made move, from part to part, with every ease: zoom and position go along the same curve, every point on a straight line
    let whole = [0.0, 0.0, 1920.0, 1080.0];
    let (w, h) = (1920.0 / 1.25, 1080.0 / 1.25);
    let at = |x: f64, y: f64| [(1920.0 - w) * x, (1080.0 - h) * y, w, h];
    for (preset, a, b) in [
        ("zoom_in", whole, at(0.5, 0.5)),
        ("zoom_out", at(0.5, 0.5), whole),
        ("pan_left", at(1.0, 0.5), at(0.0, 0.5)),
        ("pan_right", at(0.0, 0.5), at(1.0, 0.5)),
        ("pan_up", at(0.5, 1.0), at(0.5, 0.0)),
        ("pan_down", at(0.5, 0.0), at(0.5, 1.0)),
        ("push_in_left", whole, at(0.0, 0.5)),
        ("push_in_right", whole, at(1.0, 0.5)),
    ] {
        for (ease, [x0, y0, x1, y1]) in [("linear", [0.0, 0.0, 1.0, 1.0]), ("ease_in", [0.42, 0.0, 1.0, 1.0]), ("ease_out", [0.0, 0.0, 0.58, 1.0]), ("ease_both", [0.42, 0.0, 0.58, 1.0])] {
            k.once("pan_zoom", json!({"op": "set", "clips": [c(k.v[1])], "preset": preset, "amount": 1.25, "ease": ease}));
            near(part(k.v[1], 0), a);
            near(part(k.v[1], 49), b);
            let (za, zb) = (1920.0 / a[2], 1920.0 / b[2]);
            for n in [7, 20, 24, 25, 33, 45] {
                let e = if ease == "linear" { n as f64 / 49.0 } else { bezier_ease(x0, y0, x1, y1, n as f32 / 49.0) as f64 };
                let p = part(k.v[1], n);
                assert!((1920.0 / p[2] - (za + (zb - za) * e)).abs() < 1e-3, "{preset} {ease} {n}: zoom");
                // where the middle of the frame looks, in the units of the zoomed picture
                let look = |q: [f64; 4]| [(q[0] + q[2] / 2.0 - 960.0) * 1920.0 / q[2], (q[1] + q[3] / 2.0 - 540.0) * 1920.0 / q[2]];
                for i in 0..2 {
                    assert!((look(p)[i] - (look(a)[i] + (look(b)[i] - look(a)[i]) * e)).abs() < 0.1, "{preset} {ease} {n}: position");
                }
            }
        }
    }
    // the ease of a move stays when none is asked for
    k.once("pan_zoom", json!({"op": "set", "clips": [c(k.v[1])], "preset": "pan_up"}));
    assert_eq!(k.clip(k.v[1]).video.keys("zoom").unwrap()[0].ease, [0.42, 0.0, 0.58, 1.0]);
    // parts of another shape stretch the picture, when that is allowed
    let o = k.once("pan_zoom", json!({"op": "set", "clips": [c(k.v[1])], "start": {"x": 100, "y": 50, "w": 900, "h": 900}, "end": {"x": "50%", "y": 0, "w": "25%", "h": "100%"}, "lock": false}));
    near(part(k.v[1], 0), [100.0, 50.0, 900.0, 900.0]);
    near(part(k.v[1], 49), [960.0, 0.0, 480.0, 1080.0]);
    assert_eq!(o["clips"][0]["end"]["w"], 480.0, "{o}");
    k.once("pan_zoom", json!({"op": "swap", "clips": [c(k.v[1])]}));
    near(part(k.v[1], 0), [960.0, 0.0, 480.0, 1080.0]);
    k.once("pan_zoom", json!({"op": "set", "clips": [c(k.v[1])], "preset": "pan_right", "amount": 1.2, "ease": "linear"}));
    // trimmed, the move stays on the picture
    let before = part(k.v[0], 20);
    k.call("trim", json!({"op": "resize", "clip": c(k.v[0]), "edge": "head", "delta": "10f"}));
    near(part(k.v[0], 10), before);
    let o = k.call("pan_zoom", json!({"op": "get", "clips": [c(k.v[1])]}));
    assert_eq!((o["clips"][0]["moves"].as_bool(), o["clips"][0]["start"]["w"].as_f64()), (Some(true), Some(1600.0)), "{o}");
    k.once("pan_zoom", json!({"op": "clear", "clips": [c(k.v[1])]}));
    assert!(k.clip(k.v[1]).video.is_empty());
    assert!(k.no("pan_zoom", json!({"op": "set", "clips": [c(k.v[1])], "start": {"w": 900, "h": 900}, "end": {"zoom": 1}})).contains("not the shape of the frame"));
    k.call("param_set", json!({"target": c(k.v[1]), "values": {"rotation": 4}}));
    assert!(k.no("pan_zoom", json!({"op": "set", "clips": [c(k.v[1])], "preset": "zoom_in"})).contains("is turned (rotation)"));
}
#[test]
fn speed_in_percent_fps_and_length() {
    let k = kit();
    let o = k.once("speed", json!({"op": "set", "clips": [c(k.v[0])], "percent": 50}));
    assert_eq!((k.at(k.v[0]), k.at(k.v[1]), k.clip(k.a[0]).speed, o["clips"][0]["length_f"].as_i64()), ((0, 100), (100, 150), 0.5, Some(100)), "{o}");
    k.once("speed", json!({"op": "set", "clips": [c(k.v[0])], "percent": -200}));
    assert_eq!((k.clip(k.v[0]).speed, k.clip(k.v[0]).reverse, k.at(k.v[0])), (2.0, true, (0, 25)));
    k.once("speed", json!({"op": "set", "clips": [c(k.v[0])], "duration": "3s"}));
    let x = k.clip(k.v[0]);
    assert_eq!((k.at(k.v[0]), x.reverse), ((0, 75), true));
    assert!((x.speed - 50.0 / 75.0).abs() < 1e-9);
    // 100 fps footage shown at 25 is a quarter
    let placed = k.call("place", json!({"source": {"media": format!("media:{}", k.m[2]), "in": "0f", "out": "400f"}, "mode": "append"}));
    let slow = pn_commands::id_of(&placed["video"][0]).unwrap();
    assert_eq!(k.clip(slow).dur, f(100));
    let o = k.once("speed", json!({"op": "set", "clips": [c(slow)], "fps": 25, "mode": "optical_flow"}));
    assert_eq!((k.clip(slow).speed, k.clip(slow).dur, k.clip(slow).retime, o["clips"][0]["percent"].as_f64()), (0.25, f(400), RetimeMode::OpticalFlow, Some(25.0)), "{o}");
    let e = k.no("speed", json!({"op": "set", "clips": [c(k.v[1])], "percent": 50, "fps": 12}));
    assert!(e.contains("give one"), "{e}");
    assert!(k.no("speed", json!({"op": "set", "clips": [c(k.v[1])], "percent": 0.5})).contains("within 1 % and 10000 %"));
    let e = k.no("speed", json!({"op": "set", "clips": [c(k.v[1])]}));
    assert!(e.contains("needs speed") && e.contains("percent, fps, duration"), "{e}");
    // the gap behind b is 25 frames: filled
    let k = kit();
    k.once("speed", json!({"op": "fit", "clips": [c(k.v[1])]}));
    assert_eq!((k.at(k.v[1]), k.at(k.a[1]), k.at(k.v[2])), ((50, 125), (50, 125), (125, 175)));
    assert!(k.no("speed", json!({"op": "fit", "clips": [c(k.v[2])]})).contains("name the time it should end at"));
    k.once("speed", json!({"op": "fit", "clips": [c(k.v[2])], "to": "225f"}));
    assert_eq!((k.at(k.v[2]), k.clip(k.v[2]).speed), ((125, 225), 0.5));
    // ramps keep the source and ripple; the sound follows
    for (name, want) in [("bullet", 20 + 40 + 20), ("flash_in", 5 + 30), ("hero", 10 + 25 + 10)] {
        let k = kit();
        let o = k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "preset": name, "smooth": 0}));
        assert_eq!((o["length_f"].as_i64(), k.at(k.v[0]), k.at(k.v[1]).0, k.at(k.a[0])), (Some(want), (0, want), want, (0, want)), "{name}: {o}");
        let (lo, hi) = k.clip(k.v[0]).source_range();
        assert!((lo - f(100)).abs() < f(1) && (hi - f(150)).abs() <= f(1), "{name}: {lo:?} {hi:?}");
    }
    let k = kit();
    k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "segments": [{"part": 0.5, "percent": 100}, {"part": 0.5, "percent": 25}]}));
    let x = k.clip(k.v[0]);
    let v = |n: i64| (x.source_time(f(n + 1)) - x.source_time(f(n))).0 as f64 / f(1).0 as f64;
    assert!((v(5) - 1.0).abs() < 0.02 && (v(60) - 0.25).abs() < 0.02, "{} {}", v(5), v(60));
    assert!(k.no("speed", json!({"op": "ramp", "clip": c(k.v[1]), "segments": [{"part": 0.5, "percent": 100}, {"part": 0.4, "percent": 25}]})).contains("add up to 0.900"));
    assert!(k.no("speed", json!({"op": "ramp", "clip": c(k.v[1])})).contains("preset or segments"));
}
#[test]
fn two_timelines_compared() {
    let k = kit();
    let o = k.call("timeline", json!({"op": "duplicate", "name": "v2"}));
    let b = o["timeline"].clone();
    let o = k.call("timeline_compare", json!({"a": format!("timeline:{}", k.s), "b": b}));
    assert_eq!((o["summary"].clone(), o["rows"].as_array().unwrap().len()), (json!({"same": 6}), 0), "{o}");
    k.call("timeline", json!({"op": "activate", "timeline": b}));
    let ids: Vec<String> = k.app.project().active().unwrap().video[0].clips.iter().map(|x| c(x.id)).collect();
    k.call("trim", json!({"op": "ripple", "clip": ids[0], "edge": "tail", "delta": "-10f"}));
    k.call("param_set", json!({"target": ids[1], "values": {"opacity": 40}}));
    k.call("edit", json!({"op": "delete", "clips": [ids[2]]}));
    k.call("place", json!({"source": {"media": format!("media:{}", k.m[1]), "out": "2s"}, "mode": "append"}));
    let o = k.call("timeline_compare", json!({"a": format!("timeline:{}", k.s)}));
    assert_eq!(o["summary"], json!({"added": 2, "look": 1, "moved": 2, "removed": 2, "trimmed": 2}), "{o}");
    let row = |w: &str| o["rows"].as_array().unwrap().iter().find(|r| r["change"].as_array().unwrap().iter().any(|x| x == w)).cloned().unwrap();
    assert_eq!((row("trimmed")["b"]["to_f"].as_i64(), row("look")["words"][0].as_str()), (Some(40), Some("opacity 100→40 %")), "{o}");
    assert!(k.no("timeline_compare", json!({"a": b})).contains("the same timeline"));
}
#[test]
fn the_pool_as_a_table() {
    let k = kit();
    let id = |i: usize| format!("media:{}", k.m[i]);
    let o = k.once("media_table", json!({"op": "set", "cells": [
        {"id": id(0), "column": "scene", "value": "12"}, {"id": id(1), "column": "scene", "value": "2"}, {"id": id(0), "column": "rating", "value": 4}, {"id": id(1), "column": "flags", "value": "pink, green"},
        {"id": id(2), "column": "field:mood", "value": "calm"}, {"id": id(2), "column": "keywords", "value": "sand, wind，Sand"}, {"id": id(2), "column": "good", "value": true}, {"id": id(1), "column": "name", "value": "second"}]}));
    assert_eq!(o["cells"], 8);
    let o = k.call("media_table", json!({"op": "rows", "columns": ["name", "scene", "rating", "flags", "field:mood", "used", "duration"], "sort": ["scene"]}));
    assert_eq!(o["columns"], json!(["id", "name", "scene", "rating", "flags", "field:mood", "used", "duration"]));
    assert_eq!(o["rows"], json!([[id(1), "second", "2", 0, ["green", "pink"], null, 0, 24.0], [id(0), "clip 10.mov", "12", 4, [], null, 6, 40.0], [id(2), "slow.mov", null, 0, [], "calm", 0, 20.0]]), "{o}");
    let order = |s: Value| k.call("media_table", json!({"op": "rows", "columns": ["name"], "sort": s}))["rows"].as_array().unwrap().iter().map(|r| r[0].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(order(json!(["-scene"])), [id(0), id(1), id(2)]);
    assert_eq!(order(json!(["-rating", "-duration"])), [id(0), id(1), id(2)]);
    assert_eq!(order(json!(["fps", "name"])), [id(0), id(1), id(2)]);
    assert_eq!(k.call("media_table", json!({"op": "rows", "text": "name:=second"}))["total"], 1);
    assert_eq!(k.call("media_table", json!({"op": "rows", "text": "name:=sec"}))["total"], 0);
    assert!(k.call("media_table", json!({"op": "columns"}))["own"].as_array().unwrap().contains(&json!("field:mood")));
    // all or nothing, and what comes from the file stays
    let e = k.no("media_table", json!({"op": "set", "cells": [{"id": id(0), "column": "notes", "value": "x"}, {"id": id(0), "column": "codec", "value": "y"}]}));
    assert!(e.contains("read from the file"), "{e}");
    assert!(k.no("media_table", json!({"op": "rows", "columns": ["colour"]})).contains("unknown column 'colour'"));
    assert!(k.no("media_table", json!({"op": "set", "cells": [{"id": id(0), "column": "rating", "value": 9}]})).contains("-1 (rejected) to 5"));
}
/// Playing as commands: what is played is what was asked for, what is off is told.
#[test]
fn playback_by_command() {
    let k = kit();
    let pb = &k.app.engine.playback;
    let o = k.call("playback", json!({"op": "range", "from": "10f", "to": "20f", "loop": true}));
    assert_eq!((o["playing"].as_bool(), o["loop"].as_bool(), o["range"][1]["f"].as_i64(), pb.range()), (Some(true), Some(true), Some(20), Some((f(10), f(20)))), "{o}");
    k.call("playback", json!({"op": "stop"}));
    k.call("timeline", json!({"op": "set_range", "in": "1s", "out": "2s"}));
    let o = k.call("playback", json!({"op": "range"}));
    assert_eq!((o["plays"][0]["f"].as_i64(), o["plays"][1]["f"].as_i64()), (Some(25), Some(50)));
    let o = k.call("playback", json!({"op": "around", "at": "10f", "pre": "1s", "post": "1s", "loop": false}));
    assert_eq!((o["plays"][0]["f"].as_i64(), o["plays"][1]["f"].as_i64(), o["clamped"].as_bool(), o["loop"].as_bool()), (Some(0), Some(35), Some(true), Some(false)), "{o}");
    k.call("playback", json!({"op": "stop"}));
    let o = k.call("playback", json!({"op": "bypass", "grades": true}));
    assert_eq!((o["bypass"].clone(), pb.view().no_grades, pb.view().no_fx), (json!({"grades": true, "effects": false, "compositions": false}), true, false));
    let o = k.call("playback", json!({"op": "bypass", "grades": false, "effects": true}));
    assert_eq!((o["bypass"].clone(), pb.view().no_grades, pb.view().no_fx), (json!({"grades": false, "effects": true, "compositions": true}), false, true));
    let o = k.call("playback", json!({"op": "bypass", "effects": false, "compositions": true}));
    assert_eq!((o["bypass"].clone(), pb.view().no_fx, pb.view().no_comps), (json!({"grades": false, "effects": false, "compositions": true}), false, true));
    k.call("playback", json!({"op": "bypass", "compositions": false}));
    let o = k.call("playback", json!({"op": "scrub", "on": false}));
    assert_eq!((o["scrub"].as_bool(), pb.scrubs(), k.app.engine.source.scrubs()), (Some(false), false, false));
    assert!(k.no("playback", json!({"op": "range", "from": "900f"})).contains("behind the end"));
    assert!(k.no("playback", json!({"op": "bypass"})).contains("needs grades, effects or compositions"));
    // nothing of it is an edit
    assert_eq!(k.app.engine.doc.history().len(), 2);
}
#[test]
fn names_of_stills() {
    let k = kit();
    k.call("marker", json!({"op": "add", "at": "10f", "name": "hero/shot", "color": "pink"}));
    k.call("marker", json!({"op": "add", "at": "60f", "name": "hero/shot", "color": "blue"}));
    k.call("marker", json!({"op": "add", "at": "70f", "name": "off", "enabled": false}));
    let o = k.call("still_export", json!({"op": "plan", "name": "{timeline}_{marker}"}));
    assert_eq!(o["stills"].as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap()).collect::<Vec<_>>(), ["EP01_hero_shot.png", "EP01_hero_shot_2.png"], "{o}");
    let o = k.call("still_export", json!({"op": "plan", "name": "{index:3}_{tc|file}_{clip}", "format": "exr", "color": "blue"}));
    assert_eq!(o["stills"][0]["name"], "001_00_00_02_10_c1.exr", "{o}");
    let o = k.call("still_export", json!({"op": "plan", "as": "clips", "clips": ["track:V1"], "which": "last", "name": "{clip}_{frame}"}));
    assert_eq!(o["stills"][2]["name"], "c2_174.png", "{o}");
    assert!(k.no("still_export", json!({"op": "plan", "name": "{nonsense}"})).contains("nonsense"));
    assert!(k.no("still_export", json!({"op": "markers"})).contains("'folder' is required"));
    assert!(k.no("still_export", json!({"op": "plan", "as": "times", "at": ["900f"]})).contains("behind the end"));
}

/// One file per marker, and each is the frame that is rendered there; what exists is not replaced unasked.
#[test]
fn stills_are_the_frames() {
    let mut p = Project::default();
    let g = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "smpte_bars".into(), dur: f(100), name: "bars".into(), ..Default::default() };
    let mut x = g.clone();
    (x.id, x.start, x.dur) = (p.new_id(), f(100), f(50));
    x.video.set_f(schemas::clip_video(), "rotation", 30.0).unwrap();
    let t = Track { id: p.new_id(), clips: vec![Arc::new(g), Arc::new(x)], ..Default::default() };
    let markers = [(10, "a"), (120, "b/c")].map(|(n, name)| Marker { id: p.new_id(), t: f(n), name: name.into(), ..Default::default() }).to_vec();
    let s = p.add_sequence(Sequence { name: "S".into(), rate: R, width: 320, height: 180, video: vec![Arc::new(t)], markers, ..Default::default() });
    p.active_sequence = s;
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("stills-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let call = |v: Value| app.call(&Ctx::none(), "still_export", v).map(|o| o.json);
    let want = |n: i64| {
        let p = app.project();
        let o = pn_render::RenderOpts { quality: pn_render::Quality::High, ..pn_render::RenderOpts::new(320, 180) };
        let plan = pn_render::Plan::build(&p, p.active().unwrap(), f(n), &o);
        // (files are worked out in 32 bits: files_exact.rs)
        pn_render::render_image_in(&pn_gpu::gpu().background, &plan, &|_: &pn_render::Need| None, pn_gpu::fmt::RGBA32F).unwrap().0
    };
    for (format, lsb) in [("png", 2.0 / 65535.0), ("tif", 2.0 / 65535.0), ("exr", 1e-3), ("dpx", 1.0 / 1023.0), ("jpg", 0.015)] {
        let o = call(json!({"op": "markers", "folder": dir, "format": format, "name": "{marker}_{frame}"})).unwrap();
        assert_eq!(o["count"], 2, "{o}");
        for (n, name) in [(10, "a_10"), (120, "b_c_120")] {
            let path = dir.join(format!("{name}.{format}"));
            let (img, w) = (pn_media::load_image(&path).unwrap_or_else(|e| panic!("{}: {e:#}", path.display())), want(n));
            assert_eq!((img.w, img.h), (320, 180));
            let each: Vec<f32> = img.px.iter().zip(&w.px).flat_map(|(a, b)| (0..3).map(move |i| (a[i].clamp(0.0, 1.0) - b[i].clamp(0.0, 1.0)).abs())).collect();
            // what is compressed is judged by its mean: it has its errors at the edges of the bars
            let off = if format == "jpg" { each.iter().sum::<f32>() / each.len() as f32 } else { each.iter().copied().fold(0.0, f32::max) };
            assert!(off <= lsb, "{format} {name}: off by {off}");
        }
    }
    // nothing is replaced, also not some of them
    let before = std::fs::metadata(dir.join("a_10.png")).unwrap().modified().unwrap();
    std::fs::remove_file(dir.join("b_c_120.png")).unwrap();
    let e = format!("{:#}", call(json!({"op": "markers", "folder": dir, "name": "{marker}_{frame}"})).unwrap_err());
    assert!(e.contains("1 of 2 files exist") && e.contains("a_10.png") && !dir.join("b_c_120.png").exists(), "{e}");
    assert_eq!(std::fs::metadata(dir.join("a_10.png")).unwrap().modified().unwrap(), before);
    call(json!({"op": "markers", "folder": dir, "name": "{marker}_{frame}", "overwrite": true})).unwrap();
    assert!(dir.join("b_c_120.png").exists());
    // it is no edit: rehearsed, it tells where it would write, and writes nothing
    let there = || std::fs::read_dir(&dir).unwrap().count();
    let n = there();
    let o = app.call(&Ctx::none(), "still_export", json!({"op": "markers", "folder": dir, "dry_run": true})).unwrap().json;
    assert!(o["done"] == false && o["into"][0]["path"] == json!(dir) && there() == n, "{o}");
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ at random
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 33) as usize % n.max(1)
    }
    fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
        v[self.below(v.len())]
    }
    fn frames(&mut self, a: i64, b: i64) -> String {
        format!("{}f", a + (self.next() >> 33) as i64 % (b - a).max(1))
    }
}
/// Random calls of every new command: a refusal changes nothing, a rehearsal says what the edit does, the project stays sound, linked sound
/// that was in sync stays so or is announced, every clip that goes is named, and the undo of it is the same bytes.
#[test]
fn random_calls_keep_the_promises() {
    let calls: usize = std::env::var("POUNCE_FUZZ_OPS").ok().and_then(|s| s.parse().ok()).unwrap_or(700);
    let (mut did, mut tally) = (0usize, std::collections::BTreeMap::<String, (usize, usize)>::new());
    let mut k = kit();
    let mut g = Rng(0x1234_5678_9abc_def1);
    for n in 0..calls {
        if n % 60 == 0 {
            k = kit();
            k.call("place", json!({"source": {"media": format!("media:{}", k.m[1]), "in": "50f", "out": "150f"}, "mode": "on_top", "at": "20f"}));
        }
        let s = k.seq();
        let all: Vec<(Id, TrackKind)> = s.tracks().flat_map(|t| t.clips.iter().map(move |c| (c.id, t.kind))).collect();
        if all.is_empty() {
            k = kit();
            continue;
        }
        let any = |g: &mut Rng| c(all[g.below(all.len())].0);
        let sound: Vec<Id> = all.iter().filter(|x| x.1 == TrackKind::Audio).map(|x| x.0).collect();
        let gaps = pn_model::edit::gaps_of(&s, &[]);
        let gap = |g: &mut Rng| gaps.get(g.below(gaps.len())).map_or("V1@100f".to_string(), |x| format!("{}@{}f", s.track_label(x.track), R.to_frame_round(x.from)));
        let ripple = g.below(3) > 0;
        let tracks = g.pick(&["sync", "same", "all"]);
        let (tool, args) = match g.below(18) {
            0 => ("gap", json!({"op": "trim", "gaps": [gap(&mut g)], "edge": g.pick(&["head", "tail"]), "delta": g.frames(-40, 40), "ripple": ripple, "ripple_tracks": tracks})),
            1 => ("gap", json!({"op": "set", "gaps": [gap(&mut g)], "length": g.frames(0, 60), "ripple_tracks": tracks})),
            2 => ("gap", json!({"op": "close", "gaps": [gap(&mut g), gap(&mut g)], "ripple_tracks": tracks})),
            3 => ("gap", json!({"op": "cut", "gaps": [gap(&mut g)]})),
            4 => ("gap", json!({"op": "paste", "at": g.frames(0, 200), "tracks": if ripple { json!(["V1"]) } else { json!([]) }})),
            17 => ("gap", json!({"op": "fill", "gaps": [gap(&mut g)], "source": {"media": format!("media:{}", k.m[g.below(3)]), "in": g.frames(0, 500), "out": g.frames(500, 600)}, "how": g.pick(&["trim", "speed"])})),
            5 => ("nudge", json!({"op": "clips", "clips": [any(&mut g)], "by": g.frames(-30, 30)})),
            6 => ("nudge", json!({"op": "cuts", "cuts": [any(&mut g) + g.pick(&[".head", ".tail"]), any(&mut g) + ".tail"], "by": g.frames(-9, 9), "how": g.pick(&["roll", "ripple", "trim"])})),
            7 if !sound.is_empty() => ("nudge", json!({"op": "sound", "clips": [c(sound[g.below(sound.len())])], "by": g.pick(&["0.1f", "-0.3f", "7ms", "-480smp", "2f"]), "how": g.pick(&["move", "slip"])})),
            8 | 9 => ("duration", json!({"op": "set", "clips": [any(&mut g), any(&mut g)], "length": g.frames(1, 90), "keep": g.pick(&["speed", "source"]), "ripple": ripple, "at_most": g.below(2) == 0})),
            10 => ("replace", json!({"op": "clip", "clip": any(&mut g), "source": format!("media:{}", k.m[g.below(3)]), "align": g.pick(&["head", "tail", "fit", "playhead"]), "at": g.frames(0, 200), "source_at": g.frames(0, 500), "keep": ["grade", "speed"]})),
            11 => ("speed", json!({"op": "set", "clips": [any(&mut g)], "percent": ([50, 200, -100, 33, 400, 80][g.below(6)]), "ripple": ripple})),
            12 => ("speed", json!({"op": "fit", "clips": [any(&mut g)]})),
            13 => ("speed", json!({"op": "ramp", "clip": any(&mut g), "preset": g.pick(&["bullet", "hero", "montage", "slow_in", "flash_out"])})),
            14 => ("fade", json!({"op": "set", "clips": [any(&mut g)], "in": g.frames(0, 30), "out": g.frames(0, 30)})),
            15 => ("pan_zoom", json!({"op": "set", "clips": [any(&mut g)], "preset": g.pick(&["zoom_in", "pan_up", "push_in_left"])})),
            _ => ("crop", json!({"op": "set", "clips": [any(&mut g)], "left": format!("{}%", g.below(60)), "right": format!("{}%", g.below(60)), "stays": ripple})),
        };
        let name = format!("{tool} {}", args["op"].as_str().unwrap_or(""));
        let t = tally.entry(name).or_default();
        t.0 += 1;
        let before = k.app.project();
        let Ok(dry) = k.app.call(&Ctx::none(), tool, { let mut d = args.clone(); d["dry_run"] = json!(true); d }) else {
            k.no(tool, args);
            continue;
        };
        assert!(dry.json["diff"].is_object() || dry.json["dry_run"] == json!(true));
        let o = k.once(tool, args.clone());
        let after = k.app.project();
        if *after == *before {
            continue;
        }
        t.1 += 1;
        did += 1;
        // sync: kept, or said
        let (a, b) = (before.seq(k.s).unwrap(), after.seq(k.s).unwrap());
        let was = pn_model::edit::out_of_sync(a);
        let said = o["sync_changed"].as_array().map_or(0, Vec::len);
        let stayed = o["ripple"]["stayed"].as_array().map_or(0, Vec::len);
        let lost: Vec<_> = pn_model::edit::out_of_sync(b).into_iter().filter(|x| !was.iter().any(|y| (y.0, y.1) == (x.0, x.1)) && a.clip(x.0).is_some() && a.clip(x.1).is_some()).collect();
        let speeds = |s: &Sequence, x: &(Id, Id, Time)| s.clip(x.0).map(|c| (c.speed.to_bits(), c.remap.len())) == s.clip(x.1).map(|c| (c.speed.to_bits(), c.remap.len()));
        // in sync before: of what plays backwards or along a ramp that is not asked here
        let known = |x: &(Id, Id, Time)| [x.0, x.1].iter().all(|i| a.clip(*i).is_some_and(|c| pn_model::edit::sync_origin(c).is_some()));
        let lost: Vec<_> = lost.into_iter().filter(|x| speeds(a, x) && known(x)).collect();
        assert!(lost.is_empty() || said > 0 || stayed > 0 || o["warnings"].is_array(), "{tool} {args}: sync lost without a word: {lost:?}\n{o}");
        // nothing goes without its name in the difference
        let words = o["diff"].to_string();
        for x in a.tracks().flat_map(|t| &t.clips).filter(|x| b.clip(x.id).is_none()) {
            assert!(words.contains(&c(x.id)), "{tool} {args}: clip {} went without a word: {words}", x.id);
        }
        if g.below(4) == 0 {
            k.undo();
        }
    }
    println!("{did} of {calls} calls changed the project: {tally:?}");
    assert!(did * 3 > calls, "too few calls did something: {tally:?}");
}
/// A copy of a timeline is called after it: copies that are all called "Copy" could not be told apart, nor named.
#[test]
fn copies_of_a_timeline_have_names() {
    let k = kit();
    let name = k.seq().name.clone();
    for n in [2, 3] {
        k.call("timeline", json!({"op": "duplicate", "timeline": format!("timeline:{}", k.s)}));
        assert!(k.app.project().sequences.values().any(|s| s.name == format!("{name} {n}")), "{:?}", k.app.project().sequences.values().map(|s| s.name.clone()).collect::<Vec<_>>());
    }
    k.call("timeline", json!({"op": "duplicate", "timeline": format!("timeline:{}", k.s), "name": "Other"}));
    assert!(k.app.project().sequences.values().any(|s| s.name == "Other"));
}
/// QA's attack on `edit-split`: two fades longer than their clip were made to fit without a word. Values that do not fit together are refused, with
/// what fits; both in one call are read together; a trim that leaves no room shortens them and says so.
#[test]
fn fades_that_do_not_fit_together_are_refused() {
    let k = kit();
    let set = |v: Value| json!({"target": c(k.v[0]), "values": v});
    let has = |k: &Kit| (k.clip(k.v[0]).fade_in, k.clip(k.v[0]).fade_out);
    let e = k.no("param_set", set(json!({"fade_in": "50f", "fade_out": "50f"})));
    assert!(e.contains("fade_out of 50 frames and fade_in of 50 frames do not fit into") && e.contains("which has 50 frames") && e.contains("fade_out can have 0 frames at most"), "{e}");
    let e = k.no("param_set", set(json!({"fade_out": "35f", "fade_in": "35f"})));
    assert!(e.contains("can have 15 frames at most"), "{e}");
    k.once("param_set", set(json!({"fade_in": "40f"})));
    let e = k.no("param_set", set(json!({"fade_out": "11f"})));
    assert!(e.contains("fade_out can have 10 frames at most; set both in one call to change both"), "{e}");
    k.once("param_set", set(json!({"fade_out": "10f"})));
    // both at once, in either order, whatever was there
    for (i, o) in [(10, 40), (40, 10), (0, 50), (50, 0), (25, 25)] {
        for v in [json!({"fade_in": format!("{i}f"), "fade_out": format!("{o}f")}), json!({"fade_out": format!("{o}f"), "fade_in": format!("{i}f")})] {
            k.call("param_set", set(v));
            assert_eq!(has(&k), (f(i), f(o)));
        }
    }
    // a trim on purpose
    let o = k.once("trim", json!({"op": "resize", "clip": c(k.v[0]), "edge": "tail", "to": "30f", "linked": false}));
    assert_eq!(has(&k), (f(25), f(5)));
    let said = o.to_string();
    assert!(said.contains("the fade-out of clip:") && said.contains("has 5 frames now, it had 25"), "{said}");
    // what is pasted onto a shorter one
    k.call("edit", json!({"op": "copy", "clips": [c(k.v[0])]}));
    k.call("trim", json!({"op": "resize", "clip": c(k.v[1]), "edge": "tail", "to": "70f", "linked": false}));
    let o = k.once("edit", json!({"op": "paste_attributes", "clips": [c(k.v[1])], "what": ["fades"]}));
    assert_eq!((k.clip(k.v[1]).fade_in, k.clip(k.v[1]).fade_out), (f(20), f(0)));
    assert!(o.to_string().contains("is 20 of 25 frames: the clip is too short for more"), "{o}");
}
/// A part of a fade is told where clips are listed, where fades are asked for, and by the difference of two states; a number makes it a whole one.
#[test]
fn a_part_of_a_fade_is_told() {
    let k = kit();
    k.call("param_set", json!({"target": c(k.v[0]), "values": {"fade_in": "24f"}}));
    k.call("edit", json!({"op": "split", "at": "10f", "clips": [c(k.v[0])]}));
    let o = k.call("fade", json!({"op": "get", "clips": [c(k.v[0])]}));
    assert!(o["clips"][0]["in_f"] == 10 && o["clips"][0]["in_of_f"] == 24, "{o}");
    let list = k.call("timeline_get", json!({})).to_string();
    assert!(list.contains("fade 10 of 24/0f") && list.contains("fade 14 of 24/0f"), "{list}");
    k.call("param_set", json!({"target": c(k.v[0]), "values": {"fade_in": "6f"}}));
    let x = k.clip(k.v[0]);
    assert!(x.fade_in == f(6) && x.fade_in_part == Beyond::default(), "{x:?}");
    // of a title: what animates in begins before the cut; another one begins here
    let o = k.call("place", json!({"source": {"kind": "title", "duration": "60f"}, "mode": "append", "track": "V1"}));
    let id = o["video"][0].as_str().unwrap().to_string();
    let at = k.clip(id.trim_start_matches("clip:").parse().unwrap()).start;
    let o = k.call("edit", json!({"op": "split", "at": format!("{}f", R.to_frame(at) + 20), "clips": [id]}));
    let right = o["clips"][0].as_str().or(o["right"][0].as_str()).unwrap_or_else(|| panic!("{o}")).to_string();
    let part = |k: &Kit| k.clip(right.trim_start_matches("clip:").parse().unwrap()).life;
    assert_eq!(part(&k), Beyond { before: f(20), after: Time::ZERO });
    k.call("param_set", json!({"target": right.replace("clip:", "title:"), "values": {"size": 70}}));
    assert_eq!(part(&k).before, f(20));
    k.call("param_set", json!({"target": right.replace("clip:", "title:"), "values": {"anim_in": "rise"}}));
    assert_eq!(part(&k), Beyond::default());
}
/// A transition that a cut fell into goes on in the next part; an edit that makes this part another one leaves it shorter, and the answer says so.
/// One that is set shorter is not told: it was asked for.
#[test]
fn a_transition_that_an_edit_leaves_shorter_is_told() {
    let k = kit();
    k.call("transition", json!({"op": "set", "clips": [c(k.v[1])], "edge": "head", "type": "cross_dissolve", "dur": "20f", "align": 0.5}));
    let o = k.once("edit", json!({"op": "split", "at": "55f", "clips": [c(k.v[1])], "linked": false}));
    assert!(!o.to_string().contains("frames now"), "{o}");
    assert_eq!(k.clip(k.v[1]).head.as_ref().unwrap().dur, f(20));
    let right = k.app.project().sequences[&k.s].video[0].clips[2].id;
    let o = k.once("trim", json!({"op": "slip", "clip": c(right), "delta": "3f", "linked": false}));
    assert_eq!(k.clip(k.v[1]).head.as_ref().unwrap().dur, f(10));
    assert!(o.to_string().contains("the cross_dissolve at the head of clip:") && o.to_string().contains("has 10 frames now, it had 20"), "{o}");
    let o = k.once("transition", json!({"op": "set", "clips": [c(k.v[1])], "edge": "head", "dur": "6f"}));
    assert_eq!(k.clip(k.v[1]).head.as_ref().unwrap().dur, f(6));
    assert!(!o.to_string().contains("frames now, it had"), "{o}");
}
